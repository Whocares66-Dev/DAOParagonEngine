//! The world made from a save: the hero, the plots, the inventory, the party's settings, the events.

use crate::save::savegame::saved_objects::{apply_creature, item_of, restore_quickbars, set_vars};
use bevy::prelude::*;
use daolib_sys::save::{Save, SavedCreature};
use paragon_core::scripting::commands::Functions;
use paragon_core::world::World;
use paragon_core::world::state::object::ObjectType;

/// The cheat flag the save carries (the version struct's SavegameCheatUsed 16007 = 0x3E87, which `SetCheatUsedFlag`
/// 0x00643570 sets on the game's save and nothing clears): the game goes on having used a cheat, and saves it so.
fn restore_cheat(world: &mut World, save: &Save) {
    world.interface_mut().cheat_used = save.cheat_used;
}

/// The player's map settings from the save's PlayerChar (`CCPlayer::LoadFromSavegame` 0x0069DBB0): with its MapZoom
/// (16295, `HasField` at 0x0069DC4C, 0x0069DC53 not taken) the zoom is set (0x0069DC81) and the legend from 16296 read
/// as a byte, any but 0 true (`setnz` at 0x0069DCAB, set at 0x0069DCB1). PLYR's template (54) holds both, so a save of
/// the original always has them; one of Paragon's own from before carries a new party's, which the load's own
/// `CreateParty` (0x0069D200) left.
fn restore_map_settings(world: &mut World, save: &Save) {
    world.interface_mut().map_zoom = save.map_zoom;
    world.interface_mut().legend_visible = save.map_legend;
}

/// The corpse decay's total time as the save kept it (SavegameCreatureTimeBeforeDecay, ms; what script command 702 set);
/// a save with none leaves the world's default.
fn restore_decay(world: &mut World, save: &Save) {
    if let Some(ms) = save.campaign.creature_time_before_decay {
        world.deaths_mut().decay.total_ms = f64::from(ms);
    }
}

/// The script world of a loaded game, made in the order of the game load's steps (`GameModeLoading::UpdateGameLoad`
/// 0x006C76F0): the module made (step 7) over the new game's world (the module's script and variables, the area lists);
/// the save's counters (step 5); the module's saved state (step 8: its variables, the journal, the world map, the plot
/// actions, the groups' hostility); the party made under its saved id (step 0xA); the hero (step 0xB); the party's read
/// (step 0x10: the lines seen, the pool, the leader, the plots, the inventory, the settings); and what later steps apply
/// held for them (the saved events, step 0x12; the selection, step 0x15). Scripts run where the exe runs them (a restored
/// creature's EQUIP), so the hero's see the plots as step 0xB has them: not yet read.
///
/// `now` is the host's clock (the scripts' `WorldClock::now`, the app's elapsed seconds), set before anything
/// is restored: what the save keeps as time left (effects, the queue's events) comes due from it, not
/// from 0, which a load into a running game would put in the past. `frame_clock` is the frame clock's total where the
/// app runs one (`EclipseGame` +0xB4), which the load's sample of the time played is taken on (`CCPlayer::LoadFromSave`);
/// none before the app's first frame. `talks` reads the journal's texts.
pub fn world_from_save(
    game: &std::path::Path,
    install: &daolib_sys::Index,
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
        &mut crate::scripting::ScriptCache::default(),
    )
}

/// [`world_from_save`], its scripts run from `cache`.
fn world_from_save_running(
    game: &std::path::Path,
    install: &daolib_sys::Index,
    talks: &crate::conversation::dialogue::talks::Talks,
    save: &Save,
    clocks: (f64, Option<f64>),
    cache: &mut crate::scripting::ScriptCache,
) -> World {
    let _phase = daolib_sys::profile::phase("world_from_save");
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
fn module_made(game: &std::path::Path, install: &daolib_sys::Index, save: &Save, clocks: (f64, Option<f64>)) -> World {
    let mut world = crate::scripting::world_of_campaign(game, install);
    let (now, frame_clock) = clocks;
    world.clock_mut().now = now;
    if let Some(total) = frame_clock {
        world.set_frame_clock(total);
    }
    world.restore_module_id(save.campaign.id); // CALL 0x006C7AB6
    world
}

/// Step 5, the file parsed: the world timer (`WorldTimer::Load` 0x00A36010) with the time played (which the hero's read,
/// step 0xB, takes from the same save; nothing reads it between), the id pools, the effect counter and the version
/// struct's cheat flag.
fn read_counters(world: &mut World, save: &Save) {
    world.set_clocks(save.world_timer.0, save.world_timer.1, f64::from(save.seconds_played));
    // Each pool the save holds is put back into the pool its number picks (`WorldDatabase::ReadFromSave` 0x004D5D00, the
    // pool 0, 1 or 2 chosen at 0x004D5D88, 0x004D5D91 and 0x004D5DA0). A save without the list (a Paragon save from before
    // it was kept) has only pool 0's last id.
    if save.id_pools.is_empty() {
        world.number_from(save.last_object_id + 1); // IdPool::Load, CALL 0x004D5DA8
    }
    for &(group, last_id) in &save.id_pools {
        world.load_id_pool(group, last_id); // ReadFromSave, CALL 0x006C7971 in the load
    }
    // The effect counter (SavegameEffectStartingID 16626), so new effects number on from the restored ones.
    paragon_core::game::effects::restore_effect_counter(world, save.next_effect_id);
    restore_cheat(world, save);
}

/// Step 8, `CCModule::Load` (0x00605430) through `CCModule::ReadFromSave` (0x005FF8B0): the module's variables, the
/// journal, the world map, the corpses' decay, the plot actions and the groups' hostility.
fn read_module_state(
    world: &mut World,
    install: &daolib_sys::Index,
    talks: &crate::conversation::dialogue::talks::Talks,
    save: &Save,
) {
    let module = world.module();
    if let Some(m) = world.script_state_mut(module) {
        set_vars(&mut m.locals, &save.campaign.vars);
    }
    // The journal, and the plot actions' states and counts.
    let entry = |q: &daolib_sys::save::SavedQuest| paragon_core::world::plots::journal::JournalEntry {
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
    // A save's journal does not say what the player has read: what was active is offered as new (as the game showed a save of
    // the original), what was finished is not.
    // A save that does keep the flag (the original's, and Paragon's since) restores it.
    let fresh = |q: &daolib_sys::save::SavedQuest| paragon_core::world::plots::journal::JournalEntry {
        updated: q.updated.unwrap_or(true),
        ..entry(q)
    };
    // The engine files a quest only on a flag whose journal text is a string, not empty (paragon-core's
    // `journal_flag`, LocString::HasText's gate, 0x004D1ED0, in the plot-flag set 0x0075F7E0), so a plot none of whose
    // flags has one is never in its journal. Paragon's own saves from before #317 kept such plots
    // (`gen00pt_generic_actions`, the `*_talked_to` ones, the promotional items' states), on which the journal's movie
    // made a group for each and froze: they are left out. An original save has none. The test is the plot's flags, not
    // the entry's saved text, which those saves also let an empty one replace; a plot the install does not have (an
    // add-in's not read) is kept, as an add-in's items are.
    let texted = |t: u32| t != u32::MAX && talks.string(t).is_some_and(|s| !s.is_empty());
    let filed = |q: &&daolib_sys::save::SavedQuest| {
        world
            .plots()
            .manager
            .plot(&q.resref)
            .is_none_or(|p| p.flags.iter().any(|f| texted(f.journal)))
    };
    // The journal as the save keeps it, replayed through the journal's own rules (`Journal::ReadFromSave` 0x006F7290, which
    // `CCModule::ReadFromSave` calls at 0x005FFAD4), then the plot manager's load (`CCParty::Load` at 0x006C817E, a later step
    // of `GameModeLoading::UpdateGameLoad` 0x006C76F0): the saved flags, and the codex unlocked from them.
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
        in_progress: save.campaign.journal_active.iter().filter(filed).map(fresh).collect(),
        completed: save
            .campaign
            .journal_completed
            .iter()
            .filter(filed)
            .map(entry)
            .collect(),
        orphans: save.campaign.journal_bare.iter().map(entry).collect(),
        destinations: save.campaign.plot_destinations.clone(),
        conversations: save.campaign.journal_conversations.clone(),
        story_text: save.campaign.journal_story_text.unwrap_or(u32::MAX),
        active_quest: save.campaign.journal_marked.clone(),
    };
    {
        let data = crate::scripting::install_data::InstallData::new(install, Some(talks));
        let mut f = paragon_core::scripting::delivery::functions(world);
        f.game.tables = Some(&data);
        f.read_journal_from_save(journal);
    }
    // The world map's struct (`WorldMap::ReadFromSave` 0x00701250, called by `CCModule::ReadFromSave` 0x005FF8B0 at
    // 0x005FFB01), then `ApplyLoadedMaps`' setting of the maps again.
    world.read_world_map_from_save(&paragon_data::world_maps::saved_world_map(&save.campaign));
    restore_decay(world, save);
    // A Paragon save from before the bar (no set saved) kept that build's default, false, not a script's choice: it
    // takes ArmyControl's constructor default instead (enabled, 0x006FD5C2).
    let set = save.campaign.plot_actions_set;
    // The plot actions' load (`ArmyControl::ReadFromSave` 0x006FDCF0) over the action list the control was made with
    // (`LoadArmyInfosFromGda` 0x006FDA30), so a saved action the list lacks is passed by and SetPlotActionSet builds the
    // shown list at once. DAOLib's record carries Updated as a byte with no word of its presence: it is read as present.
    let data = crate::scripting::install_data::InstallData::new(install, Some(talks));
    world.plots_mut().actions.load_army_infos_from_gda(&data);
    world.plots_mut().actions.army_control_read_from_save(
        &save.campaign.plot_actions,
        set.is_none() || save.campaign.plot_actions_enabled,
        set.unwrap_or(0),
    ); // CALL 0x005FF8B0 -> 0x006FDCF0
    // Which groups are hostile to which (`GroupHostility::Load` 0x0064C310). The exe clears the table only where the save
    // has the list (`GetStructListField` 0x4042 gives a block), a save without it keeping the module's own rows. Left:
    // the record gives an absent list and an empty one alike (an empty vector), so the table is made of the saved rows
    // in both cases; every save of the game's own writer has the list.
    world.restore_hostility(&save.campaign.groups);
}

/// Step 0xA: the party object made under its saved id (`CreateParty`), empty: each creature the load reads joins it by its
/// saved state, the hero first.
fn make_party(world: &mut World, save: &Save) {
    let party = world.party();
    world.rekey(party, save.party.id);
    paragon_core::game::party::membership::empty_for_load(world);
}

/// Step 0xB, `CCPlayer::LoadFromSavegame` (0x0069DBB0): the hero under its saved id, its head, its saved creature over it
/// (with the scripts: its equipment delivers EQUIP at once to its script, 0x00797D10 -> 0x006C16E0, and player_core's
/// handler puts a worn item set's bonus on it, #422), and the map settings.
fn read_hero(
    world: &mut World,
    install: &daolib_sys::Index,
    talks: &crate::conversation::dialogue::talks::Talks,
    cache: &mut crate::scripting::ScriptCache,
    save: &Save,
) {
    crate::creature::character::embed_morph(save.hero.morph.clone());
    let hero = world.hero();
    world.rekey(hero, save.hero.id);
    let hero = world.hero();
    crate::scripting::with_world_functions(world, install, cache, Some(talks), |f| {
        restore_hero(f, hero, &save.hero)
    });
    restore_map_settings(world, save);
}

/// Step 0x10, `CCParty::Load` (0x00637D50): the lines seen, the pool's creatures, the leader with the selection kept aside,
/// the plots (with the codex unlocked from them), the inventory and the quick bars, the approvals, the party's settings and
/// names.
fn read_party(
    world: &mut World,
    install: &daolib_sys::Index,
    talks: &crate::conversation::dialogue::talks::Talks,
    cache: &mut crate::scripting::ScriptCache,
    save: &Save,
) {
    world
        .conversation_state_mut()
        .lines_spoken
        .extend(save.party.seen_lines.iter().copied());
    let (hero, party) = (world.hero(), world.party());
    let saved_plots: Vec<_> = save.party.plots.iter().map(|p| (p.guid.clone(), p.words)).collect();
    crate::scripting::with_world_functions(world, install, cache, Some(talks), |f| {
        let h = &save.hero;
        // The pool: each member where it was, in the party or out of it.
        let mut barred = vec![(hero, h)];
        for m in &save.party.pool {
            let id = f.game.world.add_as(
                Some(m.id),
                ObjectType::Creature,
                &paragon_core::world::area::names(&m.template, &m.tag).1,
                &m.template,
                paragon_core::scripting::value::OBJECT_INVALID,
                paragon_core::math::Vec3::from_array(m.position),
            );
            let template = paragon_data::templates::template_script(install, &format!("{}.utc", m.template));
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
                // 0x00748CB9), the save's laid over it by `apply_creature`.
                if let Some(c) = f.game.world.creature_mut(id) {
                    c.morph_name = paragon_core::animation::character::set_morph_name(&template.head_morph).to_owned();
                }
                if let Some(o) = f.game.world.get_mut(id) {
                    paragon_core::world::area::load_template_dialog(o, &template.dialog);
                }
            }
            // Joining the pool first, so that its items go where a pool member's go.
            // The state as saved (SavegamePartyMembers); a record without one is the camp's, AVAILABLE.
            let state = if m.follower_state == 0 { 2 } else { m.follower_state };
            paragon_core::game::party::membership::set_follower_state(f.game.world, id, state);
            apply_creature(f, id, m);
            barred.push((id, m));
        }
        // The leader, as the party's read sets it (`ForScript_SetPartyLeader` called at 0x00637EDD; a leader the world lacks
        // is no change, the field's default being the current leader, 0x00637ED3). The selection (`controlledIdAcrossLoad`,
        // +0x208, -1 where the save has none) is kept aside until the party is placed (core's `save::game_load`).
        let leader = if f.game.world.get(save.party.leader).is_some() {
            save.party.leader
        } else {
            f.game.world.party_state().leader
        };
        paragon_core::game::party::selection::restore_selected(
            f.game.world,
            paragon_core::scripting::value::OBJECT_INVALID,
            leader,
        );
        f.load_plots_from_save(&saved_plots, &save.party.unread_codex);
        restore_inventory(f, party, &save.party);
        // The quick bars, once the backpack their items are used from is back.
        for (id, c) in barred {
            restore_quickbars(f.game.world, id, c);
        }
        // The approvals (PRTY's APRV list), after the pool is placed: the follower's state in the world is the one copy.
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
        // The party's names (`CCParty::Load` sets the hero through `SetHero` 0x00630240): the hero's first name, the dog's by
        // its background.
        paragon_core::game::party::names::set_hero(f.game.world, f.game.tables(), hero);
        // The party's tracking is not saved (party +0x414/+0x428/+0x42C): a load recomputes it through the restore's own
        // path. Each creature's restore (0x006BE980) calls SetFollowerState at 0x006BEAA1, and states 1 and 7 reach
        // 0x00637560, whose call at 0x006377AD recomputes; each ability is then re-added by AddAbility (0x0071EAC0),
        // whose call at 0x0071EB7F recomputes (DAOLib dev/COMBAT.md, "When 0x00631F30 runs", COMBAT.md:114 on, f437faf). Paragon restores members
        // and abilities directly, so the one refresh comes here, after both.
        paragon_core::game::combat::perception::refresh_survival(f.game.world, f.game.tables());
        // Before the window's log is up (a load at start): said on the console.
        for line in f.game.take_printed().into_iter() {
            eprintln!("load: {line}");
        }
    });
}

/// The hero's saved creature laid over the hero: its follower state, its record, its event script.
fn restore_hero(f: &mut Functions<'_>, hero: u32, h: &SavedCreature) {
    // The hero's follower state as saved (SavegamePartyMembers 16203, as any creature's: each creature's restore
    // calls SetFollowerState at 0x006BEAA1): UNAVAILABLE keeps it out of the active party, as Fort Drakon's rescue
    // and the Fade leave it (#240). A save without one leaves it outside the pool, which its `RestoreState` (0x006A8AC0)
    // then joins ACTIVE.
    let state = match h.follower_state {
        0 => paragon_core::game::party::membership::ACTIVE,
        saved => saved,
    };
    paragon_core::game::party::membership::set_follower_state(f.game.world, hero, state);
    // Its active flag as saved, as any object's (`apply_creature`; the common object read 0x00698ED0, CCObject slot
    // 34, reads `SavegameObjectActive` 16201 for every kind, the hero's CRP1 too: DAOLib dev/SAVES.md): a hero the
    // area put out of play, the city gates' reserve standing in for it (#297), stays out after a load, unless it was saved
    // ACTIVE or LOCKED_ACTIVE, which the creature's read puts back in play (`load_from_struct_active`, 0x006BEA6D).
    apply_creature(f, hero, h);
    if let Some(o) = f.game.world.script_state_mut(hero) {
        o.script = if h.event_script.is_empty() {
            o.script.clone()
        } else {
            h.event_script.clone()
        };
    }
}

/// The party's inventory (`Inventory::Load` 0x00740790, the inventory's slot 0x70), handed to core's `inventory_load`: the
/// backpack, the plot items, the purse and the recipes.
fn restore_inventory(f: &mut Functions<'_>, party: u32, saved: &daolib_sys::save::SavedParty) {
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
/// `create_hero_from_chargen`): its template (the record's resref, `CreateHero` 0x0069D910) and its record laid over a new
/// hero, and for the whole import the save's party (`CCParty::LoadFromSave` 0x0062F320: the plot manager, its unread codex
/// list with it, and the inventory). Answers whether the hero was put in place.
#[cfg(feature = "gui")]
pub fn import_hero(
    world: &mut World,
    install: &daolib_sys::Index,
    talks: &crate::conversation::dialogue::talks::Talks,
    save: &Save,
    appearance_only: bool,
) -> bool {
    // A save read has the hero's record (`paragon_data::savegame` refuses one without SavegamePlayerCharChar); its party
    // list (16003, `GetPartyListStruct` 0x00642F60) it may lack.
    let saved = paragon_core::game_modes::chargen::cc_player::SavedHero {
        has_hero: true,
        has_party: save.has_party,
    };
    let mut cache = crate::scripting::ScriptCache::default();
    let load_hero = |w: &mut World, hero: u32| {
        // The record's template (`CreateHero` 0x0069D910 with the record), empty included.
        let template = paragon_core::game::party::player::hero_template(Some(&save.hero.template));
        if !crate::scripting::hero_template_script(w, install, hero, &template) {
            return false;
        }
        crate::scripting::with_world_functions(w, install, &mut cache, Some(talks), |f| {
            restore_hero(f, hero, &save.hero)
        });
        true
    };
    let mut cache = crate::scripting::ScriptCache::default();
    let saved_plots: Vec<_> = save.party.plots.iter().map(|p| (p.guid.clone(), p.words)).collect();
    let load_party = |w: &mut World| {
        crate::scripting::install_data::with_install_data(w, install, |f| {
            f.load_plots_from_save(&saved_plots, &save.party.unread_codex)
        });
        let party = w.party();
        crate::scripting::with_world_functions(w, install, &mut cache, Some(talks), |f| {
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
pub(crate) fn restore_party_settings(world: &mut World, p: &daolib_sys::save::SavedParty) {
    world.interface_mut().party_picker = p.picker_gui_status;
    // The party's settings as `CCParty::Load` (0x00637D50) reads them after the lines seen: AutoLevelDefault (16291),
    // QuickbarLocked (16292), HoldPositions (16293), RunInDriveMode (16294), QuickbarExpandValue (16310), the picker's
    // status (above) and the backpack's sort (16299); then the stored items (16288, the map at +0x434 keyed by item)
    // and the newly acquired items (16290: each item of that id, wherever it is, gets NewlyAcquired, +0x620).
    // Each flag only where the save has its field (a HasField gate before each: 0x00637FFE for AutoLevelDefault,
    // QuickbarLocked and HoldPositions, 0x006380DF for RunInDriveMode); else the party's value stays.
    if let Some(v) = p.auto_level_default {
        world.party_state_mut().auto_level_default = v;
    }
    if let Some(v) = p.quickbar_locked {
        world.party_state_mut().quickbar_locked = v;
    }
    if let Some(v) = p.hold_positions {
        world.party_state_mut().hold = v;
    }
    if let Some(v) = p.run_in_drive_mode {
        world.party_state_mut().run = v;
    }
    // `CCParty::Load` (0x00637D50) sets the quickbar's expand value only where the save has the field set (`HasField` and
    // not `IsFieldUnset` of 0x3FB6) and the backpack's sort mode only where its field is not unset (0x3FAB), else the
    // party keeps what it has. The record carries neither field's presence, so both are assigned: the same result, since
    // a load reads into a party just made, whose values are the 0 an absent field gives here.
    world.party_state_mut().quickbar_expand = p.quickbar_expand;
    world.party_state_mut().backpack_sort = p.backpack_sort;
    for s in &p.stored_items {
        let at = paragon_core::game::party::stored_items::StoredItem {
            owner: s.owner,
            slot: s.slot,
            weapon_set: s.weapon_set,
        };
        world.party_state_mut().stored_items.insert(s.item, at);
    }
    for &id in &p.new_items {
        if let Some(item) = world.item_mut(id) {
            item.newly_acquired = true;
        }
    }
}

/// The races table (`CRules::GetInt(5, race, 0x052BEA01)`, 0x0074A910), whose Appearance column `LoadFromStruct` derives a loaded
/// creature's original type from.
pub(super) const RACES_TABLE: i32 = 5;

/// The appearance's +0x54, the races table's index `LoadFromStruct` reads (0x0074A8FC): the value the constructor gives it (0x0074A440).
pub(super) const APPEARANCE_RACE_INDEX: i32 = 0;

/// The AI master's queue as the save keeps it (SavegameEventQueue), as core's [`World::load`] (`AIMaster::Load`
/// 0x0064AAD0), which keeps or deletes each record and queues it at its own due moment. An
/// event whose target isn't in the world (in an area not entered) stays queued, and is dropped when it
/// comes due with its target still absent, as the engine's ProcessEvent drops it (0x0064A9B5;
/// DAOLib dev/LOAD_EVENTS.md).
///
/// A plain entry (`EBAS`: ids 6, 7, 11, 12, 13, 16 and 27 are the ones seen, read by 0x0079BF60 from its five fields, whatever
/// the id) is an engine event with no data, delivered to its target's `EventHandler` (`AIMaster::ProcessEvent` 0x0064A8C0, slot 0xC8):
/// [`paragon_core::world::World::restore_plain_event`] says what each comes to (27 the creature's handler takes to the net layer at
/// 0x006A25D6 and nothing more; the placeable's handler 0x0074D030 and the item's
/// 0x00753B10 pass 6, 7, 12 and 13 by too, the item's using one of its stack up on 16 ([`paragon_core::world::World::stack_uses_due`]); the area's 0x0067F180 and the module's 0x005FF850 run a script only for an
/// event with data).
///
/// A script event's record (`SCE1`) comes with id 10 or 24 (0x0079C0C0). Id 10 is the script event, queued again for its
/// target; id 24 is the creature handler's own (0x006A25C0 at 0x006A2633), which places the creature of its data's object 0
/// (its SetLocation slot called at 0x006A26AF)
/// at its floats 0 to 2 in the receiver's area and runs no script ([`paragon_core::world::World::restore_location_event`]).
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

    /// `CAppearance::LoadFromStruct` (0x0074A890): a save with the appearance type and no original type has the original derived from
    /// the races table's Appearance column at the race (0x0074A910), the type itself where that is 0; a saved original of 0 is
    /// ignored (the `JZ` at 0x0074A965).
    #[test]
    fn the_original_appearance_is_derived_from_the_race_when_the_save_has_none() {
        /// Fixture: a race the save names, which the load does not use.
        const RACE: i32 = 3;
        /// Fixture: the races table's appearance for index `APPEARANCE_RACE_INDEX`.
        const RACE_APPEARANCE: i32 = 40;
        /// Fixture: the saved appearance type.
        const TYPE: i32 = 9;
        /// Fixture: a saved original type.
        const SAVED_ORIGINAL: i32 = 5;
        struct Races;
        impl paragon_core::world::game::Data for Races {
            fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
                (table == RACES_TABLE && column == "Appearance" && row == APPEARANCE_RACE_INDEX)
                    .then_some(RACE_APPEARANCE)
            }
            fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
                None
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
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
                appearance: daolib_sys::save::SavedAppearance {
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
    }

    /// The saved queue comes due from the loading world's clock, as far on as it was from the save's
    /// world timer; a script event keeps its data and script, a bare engine event is left out.
    #[test]
    fn a_saved_event_comes_due_as_far_from_the_load_as_from_the_save() {
        let mut save = Save::from_parts(
            Default::default(),
            Default::default(),
            Default::default(),
            Vec::new(),
            Vec::new(),
            0,
            0,
        );
        save.world_timer = (450_162, 2_000_000);
        let script = |kind| {
            Some(daolib_sys::save::SavedScriptEvent {
                kind,
                creator: 7,
                target: 9,
                script: "gen00pt_test".into(),
                data: daolib_sys::save::DataArrays {
                    floats: vec![1.013],
                    ..Default::default()
                },
            })
        };
        let event = |time, script| daolib_sys::save::SavedEvent {
            kind: "ESCR".into(),
            day: 450_162,
            time,
            caller: 7,
            target: 9,
            id: 10,
            script,
        };
        // (An ESCR entry always has its script: `CAIEvent::GetSaveStructType` 0x0079BDF0 answers ESCR for type 10 only, and a
        // plain event of any other id is now kept, not dropped.)
        save.events = vec![event(2_002_500, script(81))];
        let mut world = World::default();
        world.clock_mut().now = 50.0;
        world.set_clocks(save.world_timer.0, save.world_timer.1, 0.0);
        restore_events(&mut world, &save);
        assert_eq!(world.queue_len(), 1);
        world.clock_mut().now = 52.4;
        assert!(world.next_due().is_none());
        world.clock_mut().now = 52.6;
        let due = world.next_due().expect("due 2.5 s after the load");
        assert_eq!((due.event.kind, due.event.creator, due.event.target), (81, 7, 9));
        assert_eq!(due.event.data.floats(), vec![1.013]);
        assert_eq!(due.script.as_deref(), Some("gen00pt_test"));
    }

    /// An engine event 24 is loaded into the world's one queue (`AIMaster::Load` 0x0064AAD0) and written back with its id and
    /// data in queue order (`CAIEvent::WriteToSave` 0x0079BF10), beside the script events and as one list.
    #[test]
    fn an_engine_event_24_is_written_back_in_queue_order_with_its_data() {
        let mut save = Save::from_parts(
            Default::default(),
            Default::default(),
            Default::default(),
            Vec::new(),
            Vec::new(),
            0,
            0,
        );
        save.world_timer = (450_162, 2_000_000);
        let payload = |kind, floats: Vec<f32>, objects: Vec<u32>| {
            Some(daolib_sys::save::SavedScriptEvent {
                kind,
                creator: 7,
                target: 9,
                script: String::new(),
                data: daolib_sys::save::DataArrays {
                    floats,
                    objects,
                    ..Default::default()
                },
            })
        };
        let event = |id, time, script| daolib_sys::save::SavedEvent {
            kind: "ESCR".into(),
            day: 450_162,
            time,
            caller: 7,
            target: 9,
            id,
            script,
        };
        save.events = vec![
            event(10, 2_001_000, payload(81, vec![1.5], Vec::new())),
            event(24, 2_002_000, payload(1001, vec![1.0, 2.0, 3.0], vec![42])),
        ];
        let mut world = World::default();
        world.clock_mut().now = 50.0;
        world.set_clocks(450_162, 2_000_000, 0.0);
        restore_events(&mut world, &save);
        assert_eq!(world.queue_len(), 2, "one queue holds both");
        let written = crate::save::capture::game_record::events_of(&world);
        assert_eq!(written.len(), 2);
        assert_eq!((written[0].id, written[0].kind.as_str()), (10, "ESCR"));
        let (e, s) = (&written[1], written[1].script.as_ref().expect("its data"));
        assert_eq!((e.id, e.kind.as_str(), e.target), (24, "EBAS", 9));
        assert_eq!((e.day, e.time), (450_162, 2_002_000));
        assert_eq!((s.kind, s.creator, s.target), (1001, 7, 9));
        assert_eq!(
            (s.data.floats.as_slice(), s.data.objects.as_slice()),
            (&[1.0, 2.0, 3.0][..], &[42][..])
        );
    }

    /// When a save's queued script event is loaded and the game saved, the save shall immediately hold the event's lists
    /// as they were read, each in its order. [CScriptEvent::ReadFromSave 0x0069CDC0; CScriptEvent::WriteToSave 0x0069BF70
    /// writing its base with CDataArrays::WriteToSave 0x00A5AA60; CDataArrays has no quaternion setter, so that list is
    /// empty]
    #[test]
    fn a_saved_events_lists_are_written_back_as_read() {
        let mut save = Save::from_parts(
            Default::default(),
            Default::default(),
            Default::default(),
            Vec::new(),
            Vec::new(),
            0,
            0,
        );
        save.world_timer = (450_162, 2_000_000);
        let lists = daolib_sys::save::DataArrays {
            ints: vec![3, -1],
            floats: vec![1.5],
            bools: vec![1, 0, 1],
            objects: vec![42, 43],
            strings: vec!["s".into()],
            vectors: vec![[1.0, 2.0, 3.0], [0.0, 1.0, 0.0]],
            quaternions: Vec::new(),
        };
        save.events = vec![daolib_sys::save::SavedEvent {
            kind: "ESCR".into(),
            day: 450_162,
            time: 2_001_000,
            caller: 7,
            target: 9,
            id: 10,
            script: Some(daolib_sys::save::SavedScriptEvent {
                kind: 29,
                creator: 7,
                target: 9,
                script: String::new(),
                data: lists.clone(),
            }),
        }];
        let mut world = World::default();
        world.clock_mut().now = 50.0;
        world.set_clocks(450_162, 2_000_000, 0.0);
        restore_events(&mut world, &save);
        let written = crate::save::capture::game_record::events_of(&world);
        assert_eq!(written.len(), 1);
        assert_eq!(written[0].script.as_ref().expect("its data").data, lists);
    }

    /// A cheat used stays used (SetCheatUsedFlag 0x00643570, VERS 16007): the flag a save carries comes back on a load and
    /// goes into the next save, and a save written before the field existed (no key in its JSON) had none.
    #[test]
    fn the_cheat_flag_survives_a_save_and_a_load() {
        let mut save = Save::from_parts(
            Default::default(),
            Default::default(),
            Default::default(),
            Vec::new(),
            Vec::new(),
            0,
            0,
        );
        let mut world = World::default();
        restore_cheat(&mut world, &save);
        assert!(!world.interface().cheat_used);
        world.interface_mut().cheat_used = true;
        save.cheat_used = world.interface().cheat_used;
        let json = serde_json::to_string(&save).unwrap();
        let read: Save = serde_json::from_str(&json).unwrap();
        let mut again = World::default();
        restore_cheat(&mut again, &read);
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
        let mut save = Save::from_parts(
            Default::default(),
            Default::default(),
            Default::default(),
            Vec::new(),
            Vec::new(),
            0,
            0,
        );
        let mut world = World::default();
        restore_decay(&mut world, &save);
        assert_eq!(world.deaths().decay.total_ms, 60_000.0);
        save.campaign.creature_time_before_decay = Some(90_000);
        restore_decay(&mut world, &save);
        assert_eq!(world.deaths().decay.total_ms, 90_000.0);
    }

    /// The game load's steps in order (`GameModeLoading::UpdateGameLoad` 0x006C76F0): the hero is read at step 0xB, its
    /// equipment's EQUIP delivered at once to its script there (`OnItemEquipped` 0x006C16E0), and the party's plots only
    /// at step 0x10 (`CCParty::Load` 0x00637D50, the plot manager's load at 0x006C817E). A hero whose script reads a plot
    /// flag at its EQUIP finds it unset, though the save sets it and the loaded game has it set.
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
        let game = std::env::var("PARAGON_GAME")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|_| {
                std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins")
            });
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
        let mut cache = crate::scripting::ScriptCache::holding(Script::assemble(SCRIPT, ops));
        // The smallest save that shows the order: a hero wearing a chest piece (inventory slot 4), its script the test's,
        // and a party whose plot manager holds the plot with the flag set.
        let chest = daolib_sys::save::SavedItem {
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
        let party = daolib_sys::save::SavedParty {
            id: PARTY,
            plots: vec![daolib_sys::save::SavedPlot {
                guid: PLOT.into(),
                words: [1 << FLAG, 0, 0, 0],
            }],
            ..Default::default()
        };
        let campaign = daolib_sys::save::SavedCampaign {
            id: MODULE,
            ..Default::default()
        };
        let save = Save::from_parts(campaign, hero, party, Vec::new(), Vec::new(), 0, 0);
        let talks = crate::conversation::dialogue::talks::Talks::new(install.clone());
        let world = world_from_save_running(&game, &install, &talks, &save, (0.0, None), &mut cache);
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
}
