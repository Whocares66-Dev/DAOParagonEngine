//! The world made from a save: the hero, the plots, the inventory, the party's settings, the events.

use crate::save::savegame::saved_objects::{apply_creature, item_of, restore_quickbars, set_vars};
use bevy::prelude::*;
use paragon_assets::save::{Save, SavedCreature, SavedParty};
use paragon_core::conversation::state::ConversationState;
use paragon_core::game::combat::CreatureData;
use paragon_core::game::items::ItemData;
use paragon_core::game::party::PartyData;
use paragon_core::gui::Interface;
use paragon_core::scripting::commands::Functions;
use paragon_core::world::World;
use paragon_core::world::plots::Plots;
use paragon_core::world::state::death_effect::Deaths;
use paragon_core::world::state::object::{Object, ObjectType};
use paragon_core::world::state::object_table::Objects;
use paragon_core::world::state::timer::WorldClock;

/// The save's version struct carries the cheat flag (16007), which SetCheatUsedFlag (0x00643570) sets.
fn restore_cheat(interface: &mut Interface, save: &Save) {
    interface.cheat_used = save.cheat_used;
}

/// The player's map settings from the save's PlayerChar (`CCPlayer::LoadFromSavegame` 0x0069DBB0): with its MapZoom
/// (16295, `HasField` at 0x0069DC4C, 0x0069DC53 not taken) the zoom is set (0x0069DC81) and the legend from 16296 read
/// as a byte, any but 0 true (`setnz` at 0x0069DCAB, set at 0x0069DCB1). PLYR's template (54) holds both, so a save of
/// the original always has them; one of Paragon's own from before carries a new party's, which the load's own
/// `CreateParty` (0x0069D200) left.
fn restore_map_settings(interface: &mut Interface, save: &Save) {
    interface.map_zoom = save.map_zoom;
    interface.legend_visible = save.map_legend;
}

/// The corpse decay's total time as the save kept it (SavegameCreatureTimeBeforeDecay, ms; what script command 702
/// set); a save with none leaves the world's default.
fn restore_decay(mut deaths: Mut<Deaths>, save: &Save) {
    if let Some(ms) = save.campaign.creature_time_before_decay {
        deaths.decay.total_ms = f64::from(ms);
    }
}

/// The script world of a loaded game, made in the order of the game load's steps (`GameModeLoading::UpdateGameLoad`
/// 0x006C76F0): the module made (step 7) over the new game's world (the module's script and variables, the area lists);
/// the save's counters (step 5); the module's saved state (step 8: its variables, the journal, the world map, the plot
/// actions, the groups' hostility); the party made under its saved id (step 0xA); the hero (step 0xB); the party's read
/// (step 0x10: the lines seen, the pool, the leader, the plots, the inventory, the settings); and what later steps
/// apply held for them (the saved events, step 0x12; the selection, step 0x15). Scripts run where the exe runs them (a
/// restored creature's EQUIP), so the hero's see the plots as step 0xB has them: not yet read.
///
/// `now` is the host's clock (the scripts' `WorldClock::now`, the app's elapsed seconds), set before anything
/// is restored: what the save keeps as time left (effects, the queue's events) comes due from it, not
/// from 0, which a load into a running game would put in the past. `frame_clock` is the frame clock's total where the
/// app runs one (`EclipseGame` +0xB4), which the load's sample of the time played is taken on
/// (`CCPlayer::LoadFromSave`); none before the app's first frame. `talks` reads the journal's texts.
pub fn world_from_save(
    game: &std::path::Path,
    install: &paragon_assets::Index,
    talks: &crate::conversation::dialogue::talks::Talks,
    save: &Save,
    now: f64,
    frame_clock: Option<f64>,
) -> World {
    world_from_save_running(
        game,
        install,
        talks,
        save,
        (now, frame_clock),
        &crate::scripting::ScriptCache::default(),
    )
}

/// [`world_from_save`], its scripts run from `cache`.
fn world_from_save_running(
    game: &std::path::Path,
    install: &paragon_assets::Index,
    talks: &crate::conversation::dialogue::talks::Talks,
    save: &Save,
    clocks: (f64, Option<f64>),
    cache: &crate::scripting::ScriptCache,
) -> World {
    let _phase = paragon_assets::profile::phase("world_from_save");
    let mut world = module_made(game, install, save, clocks);
    read_counters(&mut world, save);
    read_module_state(&mut world, install, talks, save);
    make_party(&mut world, save);
    read_hero(&mut world, install, talks, cache, save);
    read_party(&mut world, install, talks, cache, save);
    // What the load's later steps apply, held until them: the saved events (step 0x12) and the selection (step 0x15).
    let selected = match save.party.selected {
        0 => paragon_core::scripting::value::OBJECT_INVALID,
        id => id,
    };
    world.hold_for_game_load(saved_events(save), selected);
    world
}

/// Step 7: the module made (`CCModule::CCModule` 0x00604410, the load request's module name into +0x230 at 0x006046DA)
/// under its saved id, as a new game makes it, so the campaign world carries the same name.
fn module_made(
    game: &std::path::Path,
    install: &paragon_assets::Index,
    save: &Save,
    clocks: (f64, Option<f64>),
) -> World {
    let mut world = crate::scripting::world_of_campaign(game, install);
    let (now, frame_clock) = clocks;
    let mut clock = world.ecs_mut().resource_mut::<WorldClock>();
    clock.now = now;
    if let Some(total) = frame_clock {
        clock.set_frame_clock(total);
    }
    world.restore_module_id(save.campaign.id); // CALL 0x006C7AB6
    world
}

/// Step 5, the file parsed: the world timer (`WorldTimer::Load` 0x00A36010) with the time played (which the hero's
/// read, step 0xB, takes from the same save; nothing reads it between), the id pools, the effect counter and the
/// version struct's cheat flag.
fn read_counters(world: &mut World, save: &Save) {
    world.set_clocks(save.world_timer.0, save.world_timer.1, f64::from(save.seconds_played));
    // Each pool the save holds is put back into the pool its number picks (`WorldDatabase::ReadFromSave` 0x004D5D00,
    // the pool 0, 1 or 2 chosen at 0x004D5D88, 0x004D5D91 and 0x004D5DA0). A save without the list (a Paragon save from
    // before it was kept) has only pool 0's last id.
    if save.id_pools.is_empty() {
        world.number_from(save.last_object_id + 1); // IdPool::Load, CALL 0x004D5DA8
    }
    for &(group, last_id) in &save.id_pools {
        world.load_id_pool(group, last_id); // ReadFromSave, CALL 0x006C7971 in the load
    }
    // The effect counter (SavegameEffectStartingID 16626), so new effects number on from the restored ones.
    paragon_core::game::effects::restore_effect_counter(world, save.next_effect_id);
    restore_cheat(&mut world.ecs_mut().resource_mut::<Interface>(), save);
}

/// Step 8, `CCModule::Load` (0x00605430) through `CCModule::ReadFromSave` (0x005FF8B0): the module's variables, the
/// journal, the world map, the corpses' decay, the plot actions and the groups' hostility.
fn read_module_state(
    world: &mut World,
    install: &paragon_assets::Index,
    talks: &crate::conversation::dialogue::talks::Talks,
    save: &Save,
) {
    let module = world.module();
    if let Some(m) = world.script_state_mut(module) {
        set_vars(&mut m.locals, &save.campaign.vars);
    }
    // The journal, and the plot actions' states and counts. Every saved quest is filed as the save lists it, its
    // Updated false where the save lacks the field (`Journal::ReadFromSave` 0x006F7290: `bool updated = false`, read
    // only where `HasField(0x409C)`); the read tests no plot's flags.
    let entry = |q: &paragon_assets::save::SavedQuest| paragon_core::world::plots::journal::JournalEntry {
        resref: q.resref.clone(),
        parent: q.parent.clone(),
        group: q.group.clone(),
        completed: q.completed,
        title: q.title,
        text: q.text,
        updated: q.updated.unwrap_or(false),
        area: q.area.clone().unwrap_or_default(),
        offer_id: q.offer_id.clone().unwrap_or_default(),
    };
    // The journal as the save keeps it, replayed through the journal's own rules (`Journal::ReadFromSave` 0x006F7290,
    // which `CCModule::ReadFromSave` calls at 0x005FFAD4), then the plot manager's load (`CCParty::Load` at 0x006C817E,
    // a later step of `GameModeLoading::UpdateGameLoad` 0x006C76F0): the saved flags, and the codex unlocked from them.
    let journal = paragon_core::world::plots::saves::SavedJournal {
        groups: save
            .campaign
            .journal_groups
            .iter()
            .map(|g| paragon_core::world::plots::saves::SavedPlotGroup {
                resref: g.resref.clone(),
                priority: g.priority,
                open_in_current: g.open_in_current,
                open_in_completed: g.open_in_completed,
            })
            .collect(),
        in_progress: save.campaign.journal_active.iter().map(entry).collect(),
        completed: save.campaign.journal_completed.iter().map(entry).collect(),
        orphans: save.campaign.journal_bare.iter().map(entry).collect(),
        destinations: save.campaign.plot_destinations.clone(),
        conversations: save.campaign.journal_conversations.clone(),
        story_text: save.campaign.journal_story_text.unwrap_or(u32::MAX),
        active_quest: save.campaign.journal_marked.clone(),
    };
    let data = crate::scripting::install_data::InstallData::new(install, Some(talks));
    {
        let mut f = paragon_core::scripting::delivery::functions(world);
        f.game.tables = Some(&data);
        f.read_journal_from_save(journal);
    }
    // The world map's struct (`WorldMap::ReadFromSave` 0x00701250, called by `CCModule::ReadFromSave` 0x005FF8B0 at
    // 0x005FFB01), then `ApplyLoadedMaps`' setting of the maps again.
    world.read_world_map_from_save(&paragon_data::world_maps::saved_world_map(&save.campaign));
    restore_decay(world.ecs_mut().resource_mut::<Deaths>(), save);
    // A Paragon save from before the bar (no set saved) kept that build's default, false, not a script's choice: it
    // takes ArmyControl's constructor default instead (enabled, 0x006FD5C2).
    let set = save.campaign.plot_actions_set;
    // The plot actions' load (`ArmyControl::ReadFromSave` 0x006FDCF0) over the action list the control was made with
    // (`LoadArmyInfosFromGda` 0x006FDA30), so a saved action the list lacks is passed by and SetPlotActionSet builds
    // the shown list at once. DAOLib's record carries Updated as a byte with no word of its presence: it is read as
    // present.
    let actions = &mut world.ecs_mut().resource_mut::<Plots>().into_inner().actions;
    actions.load_army_infos_from_gda(&data);
    actions.army_control_read_from_save(
        &save.campaign.plot_actions,
        set.is_none() || save.campaign.plot_actions_enabled,
        set.unwrap_or(0),
    ); // CALL 0x005FF8B0 -> 0x006FDCF0
    // Which groups are hostile to which (`GroupHostility::Load` 0x0064C310). The exe clears the table only where the
    // save has the list (`GetStructListField` 0x4042 gives a block), a save without it keeping the module's own rows.
    // Left: the record gives an absent list and an empty one alike (an empty vector), so the table is made of the saved
    // rows in both cases; every save of the game's own writer has the list.
    world.restore_hostility(&save.campaign.groups);
}

/// Step 0xA: the party object made under its saved id (`CreateParty`), empty: each creature the load reads joins it by
/// its saved state, the hero first.
fn make_party(world: &mut World, save: &Save) {
    let party = world.party();
    world.rekey(party, save.party.id);
    paragon_core::game::party::membership::empty_for_load(world);
}

/// Step 0xB, `CCPlayer::LoadFromSavegame` (0x0069DBB0): the hero under its saved id, its head, its saved creature over
/// it (with the scripts: its equipment delivers EQUIP at once to its script, 0x00797D10 -> 0x006C16E0, and
/// player_core's handler puts a worn item set's bonus on it, #422), and the map settings.
fn read_hero(
    world: &mut World,
    install: &paragon_assets::Index,
    talks: &crate::conversation::dialogue::talks::Talks,
    cache: &crate::scripting::ScriptCache,
    save: &Save,
) {
    crate::creature::character::embed_morph(save.hero.morph.clone());
    let hero = world.hero();
    world.rekey(hero, save.hero.id);
    let hero = world.hero();
    crate::scripting::with_world_functions(world, install, cache, Some(talks), |f| {
        restore_hero(f, hero, &save.hero);
    });
    restore_map_settings(&mut world.ecs_mut().resource_mut::<Interface>(), save);
}

/// Step 0x10, `CCParty::Load` (0x00637D50): the lines seen, the pool's creatures, the leader with the selection kept
/// aside, the plots (with the codex unlocked from them), the inventory and the quick bars, the approvals, the party's
/// settings and names.
fn read_party(
    world: &mut World,
    install: &paragon_assets::Index,
    talks: &crate::conversation::dialogue::talks::Talks,
    cache: &crate::scripting::ScriptCache,
    save: &Save,
) {
    world
        .ecs_mut()
        .resource_mut::<ConversationState>()
        .lines_spoken
        .extend(save.party.seen_lines.iter().copied());
    let (hero, party) = (world.hero(), world.party());
    crate::scripting::with_world_functions(world, install, cache, Some(talks), |f| {
        let h = &save.hero;
        // The pool: each member where it was, in the party or out of it.
        let mut barred = Vec::with_capacity(save.party.pool.len() + 1);
        barred.push((hero, h));
        for m in &save.party.pool {
            let tag = if m.tag.is_empty() { &m.template } else { &m.tag };
            let id = f.game.world.add_as(
                Some(m.id),
                ObjectType::Creature,
                tag,
                &m.template,
                paragon_core::scripting::value::OBJECT_INVALID,
                paragon_core::math::Vec3::from_array(m.position),
            );
            let utc = format!("{}.utc", m.template);
            let template = paragon_data::templates::template_script(install, &utc);
            // CCObject's part of the template's read (`CCObject::ReadFields` 0x0069AAD0, from `CCCreature::ReadFields`
            // 0x006C06F0 in the template's load before the save's struct): GroupId, TeamId, Plot, Immortal, the name.
            paragon_data::fields::with_template_fields(install, &utc, &mut |s| {
                paragon_core::world::state::object::saved::read_fields(f.game.world, id, s);
            });
            // The template load's sound set (0x006C06F0), the save's laid over it by `apply_creature`.
            if let Some(template) = &template {
                paragon_core::world::creature::set_sound_set::load_sound_set(f.game.world, id, &template.sound_set);
            }
            if let Some(template) = template
                && let Some(s) = f.game.world.script_state_mut(id)
            {
                s.script = template.script;
                s.locals = template.locals;
                for (key, v) in template.state {
                    f.game
                        .world
                        .set_object_field(id, key, paragon_core::world::state::record::Value::Int(v));
                }
                // The template's head-morph name (`CAppearance::ReadFromGff3` 0x00748AE0, `SetMorphName` at
                // 0x00748CB9), the save's laid over it by `apply_creature`, and its perception range
                // (`CCCreatureStats::LoadFromTemplate` 0x0071F520), which no save holds.
                let ecs = f.game.world.ecs_mut();
                if let Some(entity) = ecs.resource::<Objects>().entity(id) {
                    if let Some(mut c) = ecs.get_mut::<CreatureData>(entity) {
                        c.morph_name =
                            paragon_core::animation::character::set_morph_name(&template.head_morph).to_owned();
                        if let Some(range) = template.perception_range {
                            c.perception.set_range(range);
                        }
                    }
                    if let Some(mut o) = ecs.get_mut::<Object>(entity) {
                        paragon_core::world::area::load_template_dialog(&mut o, &template.dialog);
                    }
                }
            }
            // Joining the pool first, so that its items go where a pool member's go.
            // The state as saved (SavegamePartyMembers); a record without one is the camp's, AVAILABLE.
            let state = if m.follower_state == 0 { 2 } else { m.follower_state };
            paragon_core::game::party::membership::set_follower_state(f.game.world, id, state);
            apply_creature(f, id, m);
            // The end of the member's `CCCreature::Load` (0x006ABDC0, from `CCParty::Load` at 0x00637E8E): `OnCreated`
            // (0x006C2010, slot 0x1D8 at 0x006AC060), its melee rings built among the rest (#589).
            paragon_core::world::creature::model_loaded::on_created(&mut f.game, id);
            barred.push((id, m));
        }
        // The leader, as the party's read sets it (`ForScript_SetPartyLeader` called at 0x00637EDD; a leader the world
        // lacks is no change, the field's default being the current leader, 0x00637ED3). The selection
        // (`controlledIdAcrossLoad`, +0x208, -1 where the save has none) is kept aside until the party is placed
        // (core's `save::game_load`).
        let leader = if f.game.world.get(save.party.leader).is_some() {
            save.party.leader
        } else {
            f.game.world.ecs().resource::<PartyData>().leader
        };
        paragon_core::game::party::selection::restore_selected(
            f.game.world,
            paragon_core::scripting::value::OBJECT_INVALID,
            leader,
        );
        restore_plots(f, &save.party);
        restore_inventory(f, party, &save.party);
        // The quick bars, once the backpack their items are used from is back.
        for (id, c) in barred {
            restore_quickbars(f.game.world, id, c);
        }
        // The approvals (PRTY's APRV list), after the pool is placed: the follower's state in the world is the one
        // copy.
        let approvals: Vec<paragon_core::game::party::approval::ApprovalRecord> = save
            .party
            .approval
            .iter()
            .map(|&(id, level)| paragon_core::game::party::approval::ApprovalRecord {
                follower: id as u32,
                approval: level,
                description: save.party.approval_desc.iter().find(|d| d.0 == id).map(|d| d.1),
            })
            .collect();
        paragon_core::game::party::approval::restore_approval(f.game.world, &approvals);
        restore_party_settings(f.game.world, &save.party);
        // The party's names (`CCParty::Load` sets the hero through `SetHero` 0x00630240): the hero's first name, the
        // dog's by its background.
        paragon_core::game::party::names::set_hero(f.game.world, f.game.tables(), hero);
        // The party's tracking is not saved (party +0x414/+0x428/+0x42C): a load recomputes it through the restore's
        // own path. Each creature's restore (0x006BE980) calls SetFollowerState at 0x006BEAA1, and states 1 and 7 reach
        // 0x00637560, whose call at 0x006377AD recomputes; each ability is then re-added by AddAbility (0x0071EAC0),
        // whose call at 0x0071EB7F recomputes (DAOLib dev/COMBAT.md, "When 0x00631F30 runs", COMBAT.md:114 on,
        // f437faf). Paragon restores members and abilities directly, so the one refresh comes here, after both.
        paragon_core::game::combat::perception::refresh_survival(f.game.world, f.game.tables());
        // Before the window's log is up (a load at start): said on the console.
        for line in f.game.take_printed() {
            eprintln!("load: {line}");
        }
    });
}

fn restore_plots(f: &mut Functions<'_>, party: &SavedParty) {
    let plots: Vec<_> = party.plots.iter().map(|p| (p.guid.clone(), p.words)).collect();
    f.load_plots_from_save(&plots, &party.unread_codex);
}

/// The hero's saved creature laid over the hero: its follower state, its record, its event script.
fn restore_hero(f: &mut Functions<'_>, hero: u32, h: &SavedCreature) {
    // The hero's follower state as saved (SavegamePartyMembers 16203, as any creature's: each creature's restore
    // calls SetFollowerState at 0x006BEAA1): UNAVAILABLE keeps it out of the active party, as Fort Drakon's rescue
    // and the Fade leave it (#240). A save without one leaves it outside the pool, which its `RestoreState`
    // (0x006A8AC0) then joins ACTIVE.
    let state = match h.follower_state {
        0 => paragon_core::game::party::membership::ACTIVE,
        saved => saved,
    };
    paragon_core::game::party::membership::set_follower_state(f.game.world, hero, state);
    // Its active flag as saved, as any object's (`apply_creature`; the common object read 0x00698ED0, CCObject slot
    // 34, reads `SavegameObjectActive` 16201 for every kind, the hero's CRP1 too: DAOLib dev/SAVES.md): a hero the
    // area put out of play, the city gates' reserve standing in for it (#297), stays out after a load, unless it was
    // saved ACTIVE or LOCKED_ACTIVE, which the creature's read puts back in play (`load_from_struct_active`,
    // 0x006BEA6D).
    apply_creature(f, hero, h);
    if !h.event_script.is_empty()
        && let Some(o) = f.game.world.script_state_mut(hero)
    {
        o.script.clone_from(&h.event_script);
    }
    // The end of the hero's `CCCreature::Load` (0x006ABDC0, from `LoadCreatureFromTemplate` at 0x0069D834) over the
    // saved record: `OnCreated` (0x006C2010, slot 0x1D8 at 0x006AC060), its melee rings built for the appearance the
    // record gave it, its drawn weapons and statue byte given again, a dead hero's marker (#589).
    paragon_core::world::creature::model_loaded::on_created(&mut f.game, hero);
}

/// The party's inventory (`Inventory::Load` 0x00740790, the inventory's slot 0x70), handed to core's `inventory_load`:
/// the backpack, the plot items, the purse and the recipes.
fn restore_inventory(f: &mut Functions<'_>, party: u32, saved: &SavedParty) {
    let backpack: Vec<_> = saved.backpack.iter().map(item_of).collect();
    let plot_items: Vec<_> = saved.plot_items.iter().map(item_of).collect();
    // DAOLib's record does not say whether the recipe list was there; each caller loads into a new party, whose list is
    // empty (`World::create_party`), so a list read as present leaves what an absent one would.
    paragon_core::game::items::saved::inventory_load(
        &mut f.game,
        party,
        &paragon_core::game::items::saved::SavedInventory {
            money: saved.money,
            max_items: saved.max_items,
            recipes: Some(&saved.recipes),
            backpack: &backpack,
            plot_items: &plot_items,
        },
    );
}

/// A saved hero put in creation's place (`CCPlayer::CreateHeroFromChargen` 0x0069DF10, core's
/// `create_hero_from_chargen`): its template (the record's resref, `CreateHero` 0x0069D910) and its record laid over a
/// new hero, and for the whole import the save's party (`CCParty::LoadFromSave` 0x0062F320: the plot manager, its
/// unread codex list with it, and the inventory). Answers whether the hero was put in place.
#[cfg(feature = "gui")]
pub fn import_hero(
    world: &mut World,
    install: &paragon_assets::Index,
    talks: &crate::conversation::dialogue::talks::Talks,
    save: &Save,
    appearance_only: bool,
) -> bool {
    // A save read has the hero's record (`paragon_data::savegame` refuses one without SavegamePlayerCharChar); its
    // party list (16003, `GetPartyListStruct` 0x00642F60) it may lack.
    let saved = paragon_core::game_modes::chargen::cc_player::SavedHero {
        has_hero: true,
        has_party: save.has_party,
    };
    let cache = crate::scripting::ScriptCache::default();
    let load_hero = |w: &mut World, hero: u32| {
        // The record's template (`CreateHero` 0x0069D910 with the record), empty included.
        let template = paragon_core::game::party::player::hero_template(Some(&save.hero.template));
        if !crate::scripting::hero_template_script(w, install, hero, &template) {
            return false;
        }
        crate::scripting::with_world_functions(w, install, &cache, Some(talks), |f| {
            restore_hero(f, hero, &save.hero);
        });
        true
    };
    let load_party = |w: &mut World| {
        crate::scripting::install_data::with_install_data(w, install, |f| {
            restore_plots(f, &save.party);
        });
        let party = w.party();
        crate::scripting::with_world_functions(w, install, &cache, Some(talks), |f| {
            restore_inventory(f, party, &save.party);
        });
    };
    paragon_core::game_modes::chargen::cc_player::create_hero_from_chargen(
        world,
        saved,
        appearance_only,
        load_hero,
        load_party,
    )
}

/// The party's own settings, its stored items and its newly acquired items, as `CCParty::Load` (0x00637D50) reads them
/// once the pool and the backpack are back.
pub(crate) fn restore_party_settings(world: &mut World, p: &paragon_assets::save::SavedParty) {
    let ecs = world.ecs_mut();
    ecs.resource_mut::<Interface>().party_picker = p.picker_gui_status;
    let party = ecs.resource_mut::<PartyData>().into_inner();
    // The party's settings as `CCParty::Load` (0x00637D50) reads them after the lines seen: AutoLevelDefault (16291),
    // QuickbarLocked (16292), HoldPositions (16293), RunInDriveMode (16294), QuickbarExpandValue (16310), the picker's
    // status (above) and the backpack's sort (16299); then the stored items (16288, the map at +0x434 keyed by item)
    // and the newly acquired items (16290: each item of that id, wherever it is, gets NewlyAcquired, +0x620).
    // Each flag only where the save has its field (a HasField gate before each: 0x00637FFE for AutoLevelDefault,
    // QuickbarLocked and HoldPositions, 0x006380DF for RunInDriveMode); else the party's value stays.
    if let Some(v) = p.auto_level_default {
        party.auto_level_default = v;
    }
    if let Some(v) = p.quickbar_locked {
        party.quickbar_locked = v;
    }
    if let Some(v) = p.hold_positions {
        party.hold = v;
    }
    if let Some(v) = p.run_in_drive_mode {
        party.run = v;
    }
    // `CCParty::Load` (0x00637D50) sets the quickbar's expand value only where the save has the field set (`HasField`
    // and not `IsFieldUnset` of 0x3FB6) and the backpack's sort mode only where its field is not unset (0x3FAB), else
    // the party keeps what it has. The record carries neither field's presence, so both are assigned: the same result,
    // since a load reads into a party just made, whose values are the 0 an absent field gives here.
    party.quickbar_expand = p.quickbar_expand;
    party.backpack_sort = p.backpack_sort;
    for s in &p.stored_items {
        let at = paragon_core::game::party::stored_items::StoredItem {
            owner: s.owner,
            slot: s.slot,
            weapon_set: s.weapon_set,
        };
        party.stored_items.insert(s.item, at);
    }
    for &id in &p.new_items {
        if let Some(entity) = ecs.resource::<Objects>().entity(id)
            && let Some(mut item) = ecs.get_mut::<ItemData>(entity)
        {
            item.newly_acquired = true;
        }
    }
}

/// The races table (`CRules::GetInt(5, race, 0x052BEA01)`, 0x0074A910), whose Appearance column `LoadFromStruct`
/// derives a loaded creature's original type from.
pub(super) const RACES_TABLE: i32 = 5;

/// The AI master's queue as the save keeps it (SavegameEventQueue), as core's [`World::load`] (`AIMaster::Load`
/// 0x0064AAD0), which keeps or deletes each record and queues it at its own due moment. An
/// event whose target isn't in the world (in an area not entered) stays queued, and is dropped when it
/// comes due with its target still absent, as the engine's ProcessEvent drops it (0x0064A9B5;
/// DAOLib dev/LOAD_EVENTS.md).
///
/// A plain entry (`EBAS`: ids 6, 7, 11, 12, 13, 16 and 27 are the ones seen, read by 0x0079BF60 from its five fields,
/// whatever the id) is an engine event with no data, delivered to its target's `EventHandler` (`AIMaster::ProcessEvent`
/// 0x0064A8C0, slot 0xC8): [`paragon_core::world::World::restore_plain_event`] says what each comes to (27 the
/// creature's handler takes to the net layer at 0x006A25D6 and nothing more; the placeable's handler 0x0074D030 and the
/// item's 0x00753B10 pass 6, 7, 12 and 13 by too, the item's using one of its stack up on 16
/// ([`paragon_core::world::World::stack_uses_due`]); the area's 0x0067F180 and the module's 0x005FF850 run a script
/// only for an event with data).
///
/// A script event's record (`SCE1`) comes with id 10 or 24 (0x0079C0C0). Id 10 is the script event, queued again for
/// its target; id 24 is the creature handler's own (0x006A25C0 at 0x006A2633), which places the creature of its data's
/// object 0 (its SetLocation slot called at 0x006A26AF)
/// at its floats 0 to 2 in the receiver's area and runs no script
/// ([`paragon_core::world::World::restore_location_event`]).
pub fn saved_events(save: &Save) -> Vec<paragon_core::world::state::ai_master::ReadEvent> {
    save.events
        .iter()
        .map(|e| paragon_core::world::state::ai_master::ReadEvent {
            day: e.day,
            time: e.time,
            caller: e.caller,
            target: e.target,
            id: e.id,
            data: e.script.as_ref().map(|s| {
                let mut event = paragon_core::scripting::events::EventData::new(s.kind);
                event.creator = s.creator;
                // The event's own target, apart from the object it is delivered to (a perception event names another).
                event.target = s.target;
                // Every list of the event's base, as `CScriptEvent::ReadFromSave` (0x0069CDC0) reads them.
                event.data = paragon_data::saved_effects::core_arrays(&s.data);
                paragon_core::world::state::ai_master::ReadScriptEvent {
                    event,
                    script: (!s.script.is_empty()).then(|| s.script.clone()),
                }
            }),
        })
        .collect()
}

/// The save's events put back in the queue at once, as the load's step 0x12 does (core's
/// `World::place_party_after_load`): for the tests that read a world made from a save without placing its party.
#[cfg(test)]
pub fn restore_events(world: &mut World, save: &Save) -> usize {
    world.load(saved_events(save))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::save::capture::game_record::events_of;
    use crate::save::test_support::empty_save;
    use paragon_assets::save::{DataArrays, SavedEvent, SavedScriptEvent};
    use paragon_core::game::party::stored_items::StoredItem;

    /// `CAppearance::LoadFromStruct` (0x0074A890): a save with the appearance type and no original type has the
    /// original derived from the races table's Appearance column at the appearance's +0x54 (0x0074A8FC, 0x0074A910),
    /// the creature's race as the save set it before (`CCCreature::SetRacialType` 0x006A7D50 stores it there), the type
    /// itself where that is 0; a saved original of 0 is ignored (the `JZ` at 0x0074A965).
    #[test]
    fn the_original_appearance_is_derived_from_the_race_when_the_save_has_none() {
        /// Fixture: the race the save names.
        const RACE: i32 = 3;
        /// Fixture: a race whose row has no Appearance.
        const NO_APPEARANCE_RACE: i32 = 4;
        /// Fixture: the races table's appearance at row `RACE`.
        const RACE_APPEARANCE: i32 = 40;
        /// Fixture: the saved appearance type.
        const TYPE: i32 = 9;
        /// Fixture: a saved original type.
        const SAVED_ORIGINAL: i32 = 5;
        struct Races;
        impl paragon_core::world::game::Data for Races {
            fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
                (table == RACES_TABLE && column == "Appearance" && row == RACE).then_some(RACE_APPEARANCE)
            }
        }
        let load = |race: i32, original: Option<i32>| {
            let mut world = World::default();
            let id = world.add(
                ObjectType::Creature,
                "c",
                "c",
                paragon_core::scripting::value::OBJECT_INVALID,
                paragon_core::math::Vec3::ZERO,
            );
            let saved = SavedCreature {
                race,
                appearance: paragon_assets::save::SavedAppearance {
                    kind: Some(TYPE),
                    original,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut f = paragon_core::scripting::delivery::functions(&mut world);
            f.game.tables = Some(&Races);
            apply_creature(&mut f, id, &saved);
            world.creature(id).unwrap().original_appearance
        };
        assert_eq!(load(RACE, None), Some(RACE_APPEARANCE));
        assert_eq!(load(RACE, Some(0)), Some(RACE_APPEARANCE));
        assert_eq!(load(RACE, Some(SAVED_ORIGINAL)), Some(SAVED_ORIGINAL));
        assert_eq!(
            load(NO_APPEARANCE_RACE, None),
            Some(TYPE),
            "a race whose row gives 0 keeps the type"
        );
    }

    /// The day of the saves' world timer in the event tests, and its milliseconds.
    const SAVED_DAY: i32 = 450_162;
    const SAVED_MS: i32 = 2_000_000;

    /// A queued event of `id` from 7 to 9, due at `time` of [`SAVED_DAY`], as a save holds it.
    fn saved_event(id: i32, time: i32, script: Option<SavedScriptEvent>) -> SavedEvent {
        SavedEvent {
            kind: "ESCR".into(),
            day: SAVED_DAY,
            time,
            caller: 7,
            target: 9,
            id,
            script,
        }
    }

    /// A script event's record of `kind` from 7 to 9 running `script` with the lists `data`.
    fn script_event(kind: i32, script: &str, data: DataArrays) -> SavedScriptEvent {
        SavedScriptEvent {
            kind,
            creator: 7,
            target: 9,
            script: script.into(),
            data,
        }
    }

    /// The events of `save` (its timer at [`SAVED_DAY`], [`SAVED_MS`]) restored into a world whose clock reads 50 s.
    fn restored(events: Vec<SavedEvent>) -> World {
        let mut save = empty_save();
        save.world_timer = (SAVED_DAY, SAVED_MS);
        save.events = events;
        let mut world = World::default();
        world.ecs_mut().resource_mut::<WorldClock>().now = 50.0;
        world.set_clocks(SAVED_DAY, SAVED_MS, 0.0);
        restore_events(&mut world, &save);
        world
    }

    /// The saved queue comes due from the loading world's clock, as far on as it was from the save's
    /// world timer; a script event keeps its data and script, a bare engine event is left out.
    #[test]
    fn a_saved_event_comes_due_as_far_from_the_load_as_from_the_save() {
        let floats = DataArrays {
            floats: vec![1.013],
            ..Default::default()
        };
        // (An ESCR entry always has its script: `CAIEvent::GetSaveStructType` 0x0079BDF0 answers ESCR for type 10 only,
        // and a plain event of any other id is now kept, not dropped.)
        let mut world = restored(vec![saved_event(
            10,
            2_002_500,
            Some(script_event(81, "gen00pt_test", floats)),
        )]);
        assert_eq!(world.queue_len(), 1);
        world.ecs_mut().resource_mut::<WorldClock>().now = 52.4;
        assert!(world.next_due().is_none());
        world.ecs_mut().resource_mut::<WorldClock>().now = 52.6;
        let due = world.next_due().expect("due 2.5 s after the load");
        assert_eq!((due.event.kind, due.event.creator, due.event.target), (81, 7, 9));
        assert_eq!(due.event.data.floats(), vec![1.013]);
        assert_eq!(due.script.as_deref(), Some("gen00pt_test"));
    }

    /// An engine event 24 is loaded into the world's one queue (`AIMaster::Load` 0x0064AAD0) and written back with its
    /// id and data in queue order (`CAIEvent::WriteToSave` 0x0079BF10), beside the script events and as one list.
    #[test]
    fn an_engine_event_24_is_written_back_in_queue_order_with_its_data() {
        let payload = |kind, floats: Vec<f32>, objects: Vec<u32>| {
            let data = DataArrays {
                floats,
                objects,
                ..Default::default()
            };
            Some(script_event(kind, "", data))
        };
        let world = restored(vec![
            saved_event(10, 2_001_000, payload(81, vec![1.5], Vec::new())),
            saved_event(24, 2_002_000, payload(1001, vec![1.0, 2.0, 3.0], vec![42])),
        ]);
        assert_eq!(world.queue_len(), 2, "one queue holds both");
        let written = events_of(&world);
        assert_eq!(written.len(), 2);
        assert_eq!((written[0].id, written[0].kind.as_str()), (10, "ESCR"));
        let (e, s) = (&written[1], written[1].script.as_ref().expect("its data"));
        assert_eq!((e.id, e.kind.as_str(), e.target), (24, "EBAS", 9));
        assert_eq!((e.day, e.time), (SAVED_DAY, 2_002_000));
        assert_eq!((s.kind, s.creator, s.target), (1001, 7, 9));
        assert_eq!(
            (s.data.floats.as_slice(), s.data.objects.as_slice()),
            (&[1.0, 2.0, 3.0][..], &[42][..])
        );
    }

    /// When a save's queued script event is loaded and the game saved, the save shall immediately hold the event's
    /// lists as they were read, each in its order. [CScriptEvent::ReadFromSave 0x0069CDC0; CScriptEvent::WriteToSave
    /// 0x0069BF70 writing its base with CDataArrays::WriteToSave 0x00A5AA60; CDataArrays has no quaternion setter, so
    /// that list is empty]
    #[test]
    fn a_saved_events_lists_are_written_back_as_read() {
        let lists = DataArrays {
            ints: vec![3, -1],
            floats: vec![1.5],
            bools: vec![1, 0, 1],
            objects: vec![42, 43],
            strings: vec!["s".into()],
            vectors: vec![[1.0, 2.0, 3.0], [0.0, 1.0, 0.0]],
            quaternions: Vec::new(),
        };
        let world = restored(vec![saved_event(
            10,
            2_001_000,
            Some(script_event(29, "", lists.clone())),
        )]);
        let written = events_of(&world);
        assert_eq!(written.len(), 1);
        assert_eq!(written[0].script.as_ref().expect("its data").data, lists);
    }

    /// A cheat used stays used (SetCheatUsedFlag 0x00643570, VERS 16007): the flag a save carries comes back on a load
    /// and goes into the next save, and a save written before the field existed (no key in its JSON) had none.
    #[test]
    fn the_cheat_flag_survives_a_save_and_a_load() {
        let mut save = empty_save();
        let mut world = World::default();
        restore_cheat(&mut world.ecs_mut().resource_mut::<Interface>(), &save);
        assert!(!world.interface().cheat_used);
        world.interface_mut().cheat_used = true;
        save.cheat_used = world.interface().cheat_used;
        let json = serde_json::to_string(&save).unwrap();
        let read: Save = serde_json::from_str(&json).unwrap();
        let mut again = World::default();
        restore_cheat(&mut again.ecs_mut().resource_mut::<Interface>(), &read);
        assert!(again.interface().cheat_used);
        // A save of Paragon's before the field: the key is absent.
        let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
        value.as_object_mut().unwrap().remove("cheat_used");
        let old: Save = serde_json::from_value(value).unwrap();
        assert!(!old.cheat_used);
    }

    /// The corpse decay's total time is the save's (command 702's value, 16499), the default where the save has none.
    #[test]
    fn the_saved_decay_total_is_restored() {
        let mut save = empty_save();
        let mut world = World::default();
        restore_decay(world.ecs_mut().resource_mut::<Deaths>(), &save);
        assert_eq!(world.deaths().decay.total_ms, 60_000.0);
        save.campaign.creature_time_before_decay = Some(90_000);
        restore_decay(world.ecs_mut().resource_mut::<Deaths>(), &save);
        assert_eq!(world.deaths().decay.total_ms, 90_000.0);
    }

    /// The game load's steps in order (`GameModeLoading::UpdateGameLoad` 0x006C76F0): the hero is read at step 0xB, its
    /// equipment's EQUIP delivered at once to its script there (`OnItemEquipped` 0x006C16E0), and the party's plots
    /// only at step 0x10 (`CCParty::Load` 0x00637D50, the plot manager's load at 0x006C817E). A hero whose script reads
    /// a plot flag at its EQUIP finds it unset, though the save sets it and the loaded game has it set.
    #[test]
    fn the_heros_equip_runs_before_the_partys_plots_are_read() {
        use paragon_core::scripting::commands::names::{
            GET_CURRENT_EVENT, GET_EVENT_TYPE, GET_PARTY_PLOT_FLAG, SET_LOCAL_INT,
        };
        use paragon_core::scripting::machine::{Op, Pair, Script};
        use paragon_core::scripting::value::Value;
        /// Fixture: the hero's event script, which the test gives it.
        const SCRIPT: &str = "test_reads_a_plot_at_equip";
        /// Fixture: a plot only the save names (the plot manager enters it as save-only, its flags as saved).
        const PLOT: &str = "00000000-0000-0000-0000-00000000f1a9";
        /// Fixture: the plot's flag the save sets, the first of its first word.
        const FLAG: i32 = 0;
        /// script.ldf's EVENT_TYPE_EQUIP.
        const EVENT_TYPE_EQUIP: i32 = 11;
        /// The hero's local the script writes, one its template declares (default_player's; SetLocalInt writes only a
        /// declared variable): the flag as the script read it, plus one, so 0 means the script never ran.
        const SEEN: &str = "CREATURE_COUNTER_1";
        /// Fixture: ids the save gives the hero, the party and the module, above what the campaign's world numbers.
        const HERO: u32 = 0x0100_0001;
        const PARTY: u32 = 0x0100_0002;
        const MODULE: u32 = 0x0100_0003;
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let game = std::env::var("PARAGON_GAME").map_or_else(
            |_| std::path::PathBuf::from(crate::GOG_INSTALL),
            std::path::PathBuf::from,
        );
        // On EQUIP: SetLocalInt(OBJECT_SELF, SEEN, GetPartyPlotFlag(OBJECT_SELF, PLOT, FLAG) + 1).
        let body = vec![
            Op::Const(Value::Int(FLAG)),
            Op::Const(Value::String(PLOT.into())),
            Op::SelfObject,
            Op::Action {
                command: GET_PARTY_PLOT_FLAG,
                args: 3,
            },
            Op::Const(Value::Int(1)),
            Op::Add(Pair::IntInt),
            Op::Const(Value::String(SEEN.into())),
            Op::SelfObject,
            Op::Action {
                command: SET_LOCAL_INT,
                args: 3,
            },
        ];
        let skipped: u32 = body.iter().map(Op::encoded_size).sum();
        let mut ops = vec![
            Op::Action {
                command: GET_CURRENT_EVENT,
                args: 0,
            },
            Op::Action {
                command: GET_EVENT_TYPE,
                args: 1,
            },
            Op::Const(Value::Int(EVENT_TYPE_EQUIP)),
            Op::Equal(Pair::IntInt),
            Op::Jz((Op::Jz(0).encoded_size() + skipped) as i32),
        ];
        ops.extend(body);
        ops.push(Op::Retn);
        let cache = crate::scripting::ScriptCache::holding(Script::assemble(SCRIPT, ops));
        // The smallest save that shows the order: a hero wearing a chest piece (inventory slot 4), its script the
        // test's, and a party whose plot manager holds the plot with the flag set.
        let chest = paragon_assets::save::SavedItem {
            template: "chest".into(),
            position: [4.0, 0.0, 0.0],
            stack: 1,
            ..Default::default()
        };
        let hero = SavedCreature {
            id: HERO,
            event_script: SCRIPT.into(),
            equipment: vec![chest],
            ..Default::default()
        };
        let party = paragon_assets::save::SavedParty {
            id: PARTY,
            plots: vec![paragon_assets::save::SavedPlot {
                guid: PLOT.into(),
                words: [1 << FLAG, 0, 0, 0],
            }],
            ..Default::default()
        };
        let campaign = paragon_assets::save::SavedCampaign {
            id: MODULE,
            ..Default::default()
        };
        let save = Save::from_parts(campaign, hero, party, Vec::new(), Vec::new(), 0, 0);
        let talks = crate::conversation::dialogue::talks::Talks::new(install.clone());
        let world = world_from_save_running(&game, &install, &talks, &save, (0.0, None), &cache);
        assert_eq!(
            world.script_state(HERO).and_then(|h| h.locals.ints.get(SEEN)).copied(),
            Some(1),
            "the hero's EQUIP ran with the plot not yet read"
        );
        assert!(
            world
                .plots()
                .manager
                .write_to_save()
                .contains(&(PLOT.to_owned(), [1 << FLAG, 0, 0, 0])),
            "the load reads the plot after"
        );
    }

    /// When a saved game is loaded, the hero and each member of the party's pool shall have their melee rings, so a foe
    /// can claim a place about them (#589: a hero loaded from a save had none, and every melee attack on it failed with
    /// no space in the ring). [`CCCreature::Load` 0x006ABDC0 calls `OnCreated` 0x006C2010 through slot 0x1D8 at
    /// 0x006AC060, from `LoadCreatureFromTemplate` at 0x0069D834 for the hero and from `CCParty::Load` at 0x00637E8E
    /// for the pool; `OnModelLoaded` 0x006C04C0 builds the rings at 0x006C058E]
    #[test]
    fn a_loaded_hero_and_its_party_have_melee_rings() {
        /// Fixture: ids the save gives the hero, a pool member, the party and the module, above what the campaign's
        /// world numbers.
        const HERO: u32 = 0x0100_0001;
        const MEMBER: u32 = 0x0100_0002;
        const PARTY: u32 = 0x0100_0003;
        const MODULE: u32 = 0x0100_0004;
        /// Fixture: a companion's template the install has.
        const MEMBER_TEMPLATE: &str = "gen00fl_alistair";
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let game = std::env::var("PARAGON_GAME").map_or_else(
            |_| std::path::PathBuf::from(crate::GOG_INSTALL),
            std::path::PathBuf::from,
        );
        let hero = SavedCreature {
            id: HERO,
            ..Default::default()
        };
        let member = SavedCreature {
            id: MEMBER,
            template: MEMBER_TEMPLATE.into(),
            tag: MEMBER_TEMPLATE.into(),
            ..Default::default()
        };
        let party = paragon_assets::save::SavedParty {
            id: PARTY,
            pool: vec![member],
            ..Default::default()
        };
        let campaign = paragon_assets::save::SavedCampaign {
            id: MODULE,
            ..Default::default()
        };
        let save = Save::from_parts(campaign, hero, party, Vec::new(), Vec::new(), 0, 0);
        let talks = crate::conversation::dialogue::talks::Talks::new(install.clone());
        let cache = crate::scripting::ScriptCache::default();
        let world = world_from_save_running(&game, &install, &talks, &save, (0.0, None), &cache);
        for (who, id) in [("the hero", HERO), ("the pool's member", MEMBER)] {
            assert!(
                paragon_core::game::combat::melee_ring::ring_centre(&world, id, 0).is_some(),
                "{who} has its melee rings"
            );
        }
    }

    /// `CCParty::Load` (0x00637D50) applies AutoLevelDefault, QuickbarLocked, HoldPositions and RunInDriveMode only
    /// where the save has the field: an absent one leaves the party's value, a present one (even false) sets it.
    #[test]
    fn party_load_applies_a_flag_only_where_the_save_has_it() {
        let mut world = World::default();
        world.party_state_mut().hold = true;
        world.party_state_mut().run = true;
        world.party_state_mut().quickbar_locked = true;
        let saved = paragon_assets::save::SavedParty {
            hold_positions: Some(false),
            run_in_drive_mode: None,
            quickbar_locked: None,
            auto_level_default: Some(true),
            ..Default::default()
        };
        restore_party_settings(&mut world, &saved);
        assert!(!world.party_state().hold, "present and false sets it");
        assert!(world.party_state().run, "absent leaves the party's value");
        assert!(world.party_state().quickbar_locked, "absent leaves the party's value");
        assert!(world.party_state().auto_level_default, "present and true sets it");
    }

    /// 0x006380CD-0x006380FD: RunInDriveMode present sets the party's run flag either way; the other three flags
    /// present and false clear what the party had.
    #[test]
    fn ccparty_load_0x00637d50_a_present_run_flag_sets_the_party_either_way() {
        let mut world = World::default();
        world.party_state_mut().run = true;
        world.party_state_mut().hold = true;
        world.party_state_mut().quickbar_locked = true;
        world.party_state_mut().auto_level_default = true;
        let saved = paragon_assets::save::SavedParty {
            run_in_drive_mode: Some(false),
            hold_positions: Some(false),
            quickbar_locked: Some(false),
            auto_level_default: Some(false),
            ..Default::default()
        };
        restore_party_settings(&mut world, &saved);
        assert!(!world.party_state().run);
        assert!(!world.party_state().hold);
        assert!(!world.party_state().quickbar_locked);
        assert!(!world.party_state().auto_level_default);
        let saved = paragon_assets::save::SavedParty {
            run_in_drive_mode: Some(true),
            ..Default::default()
        };
        restore_party_settings(&mut world, &saved);
        assert!(world.party_state().run);
    }

    /// 0x00638159-0x00638182: the picker's status is set from the save with no presence test, whatever the party had.
    #[test]
    fn ccparty_load_0x00637d50_the_pickers_status_is_always_taken() {
        let mut world = World::default();
        for status in [0, 1, 2] {
            world.interface_mut().party_picker = 5;
            let saved = paragon_assets::save::SavedParty {
                picker_gui_status: status,
                ..Default::default()
            };
            restore_party_settings(&mut world, &saved);
            assert_eq!(world.interface().party_picker, status);
        }
    }

    /// 0x006383F6-0x0063847E: each stored-item record goes into the map under its item (`operator[]`), a record of an
    /// item already there replacing its owner, slot and weapon set; the others stay.
    #[test]
    fn ccparty_load_0x00637d50_a_stored_item_record_is_put_or_replaced() {
        let mut world = World::default();
        let old = StoredItem {
            owner: 1,
            slot: 2,
            weapon_set: 0,
        };
        world.party_state_mut().stored_items.insert(10, old);
        world.party_state_mut().stored_items.insert(11, old);
        let record = |item, owner, slot, weapon_set| paragon_assets::save::SavedStoredItem {
            item,
            owner,
            slot,
            weapon_set,
        };
        let saved = paragon_assets::save::SavedParty {
            stored_items: vec![record(10, 7, 3, 1), record(12, 8, 4, 0)],
            ..Default::default()
        };
        restore_party_settings(&mut world, &saved);
        let at = |item| world.party_state().stored_items.get(&item).copied();
        assert_eq!(
            at(10),
            Some(StoredItem {
                owner: 7,
                slot: 3,
                weapon_set: 1
            })
        );
        assert_eq!(at(11), Some(old));
        assert_eq!(
            at(12),
            Some(StoredItem {
                owner: 8,
                slot: 4,
                weapon_set: 0
            })
        );
    }

    /// 0x006384D0-0x0063851C: each id of the newly-acquired list that `GetItemById` finds is marked NewlyAcquired; an
    /// id with no item, or one of an object that is no item, is passed over, and an item not listed keeps its mark off.
    #[test]
    fn ccparty_load_0x00637d50_marks_the_listed_items_newly_acquired() {
        use paragon_core::game::items::{ItemData, ItemTemplate};
        use paragon_core::math::Vec3;
        let mut world = World::default();
        let module = world.module();
        let item = |w: &mut World| {
            let i = w.add(ObjectType::Item, "i", "i", module, Vec3::ZERO);
            w.insert_part(i, ItemData::of(&ItemTemplate::default()));
            i
        };
        let (listed, unlisted) = (item(&mut world), item(&mut world));
        let creature = world.add(ObjectType::Creature, "c", "c", module, Vec3::ZERO);
        let saved = paragon_assets::save::SavedParty {
            new_items: vec![listed, creature, 0x7fff_0000],
            ..Default::default()
        };
        restore_party_settings(&mut world, &saved);
        let marked = |w: &World, i: u32| w.item(i).unwrap().newly_acquired;
        assert!(marked(&world, listed));
        assert!(!marked(&world, unlisted));
        assert!(world.item(creature).is_none());
    }
}
