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
    world.interface.cheat_used = save.cheat_used;
}

/// The player's map settings from the save's PlayerChar (`CCPlayer::LoadFromSavegame` 0x0069DBB0): with its MapZoom
/// (16295, `HasField` at 0x0069DC4C, 0x0069DC53 not taken) the zoom is set (0x0069DC81) and the legend from 16296 read
/// as a byte, any but 0 true (`setnz` at 0x0069DCAB, set at 0x0069DCB1). PLYR's template (54) holds both, so a save of
/// the original always has them; one of Paragon's own from before carries a new party's, which the load's own
/// `CreateParty` (0x0069D200) left.
fn restore_map_settings(world: &mut World, save: &Save) {
    world.map_zoom = save.map_zoom;
    world.legend_visible = save.map_legend;
}

/// The corpse decay's total time as the save kept it (SavegameCreatureTimeBeforeDecay, ms; what script command 702 set);
/// a save with none leaves the world's default.
fn restore_decay(world: &mut World, save: &Save) {
    if let Some(ms) = save.campaign.creature_time_before_decay {
        world.decay.total_ms = f64::from(ms);
    }
}

/// The script world of a loaded game: the new game's world (the module's script and variables, the
/// area lists) with the hero and the party under the save's ids and as it left them, the plots,
/// the module's variables and the groups' hostilities set from the save.
///
/// `now` is the host's clock (the scripts' `World::now`, the app's elapsed seconds), set before anything
/// is restored: what the save keeps as time left (effects, the queue's events) comes due from it, not
/// from 0, which a load into a running game would put in the past. `talks` reads the journal's texts.
pub fn world_from_save(
    game: &std::path::Path,
    install: &daolib_sys::Index,
    talks: &crate::conversation::dialogue::talks::Talks,
    save: &Save,
    now: f64,
) -> World {
    let _phase = daolib_sys::profile::phase("world_from_save");
    // A load constructs the module as a new game does (`CCModule::CCModule` 0x00604410, the load request's module name into
    // +0x230 at 0x006046DA), so the campaign world below carries the same name.
    let mut world = crate::scripting::world_of_campaign(game, install);
    world.now = now;
    world.restore_module_id(save.campaign.id); // CALL 0x006C7AB6 (UpdateGameLoad constructs the module)
    // The world timer and the time played go on from the save's (WorldTimer::Load, 0x00A36010, at the load's step 5).
    world.set_clocks(save.world_timer.0, save.world_timer.1, f64::from(save.seconds_played));
    crate::creature::character::embed_morph(save.hero.morph.clone());
    let (hero, party) = (world.hero(), world.party());
    world.rekey(hero, save.hero.id);
    world.rekey(party, save.party.id);
    // Each pool the save holds is put back into the pool its number picks (`WorldDatabase::ReadFromSave` 0x004D5D00, the
    // pool 0, 1 or 2 chosen at 0x004D5D88, 0x004D5D91 and 0x004D5DA0). A save without the list (a Paragon save from before
    // it was kept) has only pool 0's last id.
    if save.id_pools.is_empty() {
        world.number_from(save.last_object_id + 1); // IdPool::Load, CALL 0x004D5DA8
    }
    for &(group, last_id) in &save.id_pools {
        world.load_id_pool(group, last_id); // ReadFromSave, CALL 0x006C7971 in the load
    }
    // The effect counter (SavegameEffectStartingID 16626, load step 5), so new effects number on from the restored ones.
    paragon_core::game::effects::restore_effect_counter(&mut world, save.next_effect_id);
    restore_cheat(&mut world, save);
    restore_map_settings(&mut world, save);
    // The module's variables.
    let module = world.module();
    if let Some(m) = world.get_mut(module) {
        set_vars(&mut m.locals, &save.campaign.vars);
    }
    // The plots, and the conversation lines seen once.
    restore_plots(&mut world, &save.party);
    world.lines_spoken.extend(save.party.seen_lines.iter().copied());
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
        crate::scripting::plots::plot(install, &q.resref).is_none_or(|p| p.flags.iter().any(|f| texted(f.journal)))
    };
    // The plot manager's groups, made with the world (`world_of_campaign`, scripting/plots.rs `fill_journal`): the groups its
    // load adds, in the order it adds them, each with its name.
    let plot_manager_groups = std::mem::take(&mut world.journal.groups);
    world.journal = paragon_core::world::plots::journal::Journal {
        // The plot manager's codex, made with the world.
        codex: std::mem::take(&mut world.journal.codex),
        ..Default::default()
    };
    // The GROU list (0x408D) first: each group added with no name (`AddPlotGroup` 0x006F1DF0) and given its Priority,
    // open-in-current and open-in-completed values, `g_plotGroupLastId` raised as it goes (`Journal::ReadFromSave` 0x006F73B0 on; the
    // new journal above starts it unset, as the load's reset at 0x006F7326 does; `CCModule::ReadFromSave` calls it at 0x005FFAD4).
    for g in &save.campaign.journal_groups {
        world
            .journal
            .read_plot_group_from_save(&g.resref, g.priority, g.open_in_current, g.open_in_completed); // 0x005FFAD4
    }
    // The three lists replayed through the journal's own rules, then the marked quest (`Journal::ReadFromSave` 0x006F7290: the
    // active list through UpdateEntry, the completed one through UpdateEntry and CompletePlot, the third through AddEntry, and
    // SetActivePlot of the saved resref last, CALL 0x006F81F5; the lists' own fills at 0x006F77BA).
    {
        let data = crate::scripting::install_data::InstallData::new(install, Some(talks));
        let mut f = Functions::new(&mut world);
        f.data = Some(&data);
        paragon_core::world::plots::read_from_save(
            &mut f,
            save.campaign.journal_active.iter().filter(filed).map(fresh).collect(),
            save.campaign
                .journal_completed
                .iter()
                .filter(filed)
                .map(entry)
                .collect(),
            save.campaign.journal_bare.iter().map(entry).collect(),
            save.campaign.journal_story_text.unwrap_or(u32::MAX),
            &save.campaign.journal_marked,
        );
    }
    // Then the plot manager's load (`CCParty::Load` at 0x006C817E, a later step of `GameModeLoading::UpdateGameLoad` 0x006C76F0
    // than `CCModule::Load` at 0x006C7B83, whose journal read is all of the above; `PlotManager::LoadPlotResources` 0x0075DB80):
    // its groups added again in its order, a saved one named and its saved values kept, the others new after the saved ones.
    for g in &plot_manager_groups {
        world.journal.add_plot_group(&g.resref, g.name);
    }
    // The plot manager's unread codex list (PLMR 0x4089): the codex plots' stored flags replayed, the entries it names Updated.
    crate::scripting::plots::load_codex(&mut world, install, &save.party.unread_codex);
    let routes: Vec<_> = save
        .campaign
        .world_map_maps
        .iter()
        .map(|m| (m.tag.clone(), m.player.clone(), m.before.clone(), m.after.clone()))
        .collect();
    world.restore_world_map_routes(&routes);
    world.restore_world_map(
        &save.campaign.world_map,
        &save.campaign.world_map_secondary,
        save.campaign.world_map_gui,
        &save.campaign.world_map_pins,
        save.campaign.world_map_activated.as_deref(),
        &paragon_core::gui::worldmap::SavedPinDetails {
            flashing: save.campaign.world_map_flashing.clone(),
            names: save.campaign.world_map_pin_names.clone(),
            last_states: save.campaign.world_map_pin_last_states.clone(),
            last_pin_clicked: save.campaign.world_map_last_pin,
        },
    );
    // The destinations (field 0x4081, one `AddPlotDestination` per tag and GUID, 0x006F7F2D) as saved: a save holds the map as
    // `AddPlotDestination` built it (sorted by tag, each tag's GUIDs in the order pushed), so replaying it gives the same list.
    world.interface.plot_destinations = save.campaign.plot_destinations.clone();
    // The conversation records (0x4084) replayed from the oldest, the empty ones skipped (0x006F803D; the records restored at
    // 0x006F8045 on), within `Journal::ReadFromSave`, which `CCModule::ReadFromSave` calls at 0x005FFAD4.
    world
        .journal
        .read_conversations_from_save(&save.campaign.journal_conversations); // 0x005FFAD4
    restore_decay(&mut world, save);
    // A Paragon save from before the bar (no set saved) kept that build's default, false, not a script's choice: it
    // takes ArmyControl's constructor default instead (enabled, 0x006FD5C2).
    let set = save.campaign.plot_actions_set;
    // The plot actions' load (`ArmyControl::ReadFromSave` 0x006FDCF0) over the action list the control was made with
    // (`LoadArmyInfosFromGda` 0x006FDA30), so a saved action the list lacks is passed by and SetPlotActionSet builds the
    // shown list at once. DAOLib's record carries Updated as a byte with no word of its presence: it is read as present.
    let data = crate::scripting::install_data::InstallData::new(install, Some(talks));
    world.plot_actions.load_army_infos_from_gda(&data);
    world.plot_actions.army_control_read_from_save(
        &save.campaign.plot_actions,
        set.is_none() || save.campaign.plot_actions_enabled,
        set.unwrap_or(0),
    ); // CALL 0x005FF8B0 -> 0x006FDCF0
    // Which groups are hostile to which (`GroupHostility::Load` 0x0064C310).
    world.restore_hostility(&save.campaign.groups);
    let hero = world.hero();
    let party = world.party();
    // With the scripts: a restored creature's equipment delivers EQUIP at once to its script (0x00797D10 -> 0x006C16E0), and
    // player_core's handler puts a worn item set's bonus on it (#422).
    let mut cache = crate::scripting::ScriptCache::default();
    crate::scripting::with_world_functions(&mut world, install, &mut cache, Some(talks), |f| {
        let h = &save.hero;
        restore_hero(f, hero, h);
        // The pool: each member where it was, in the party or out of it.
        let mut barred = vec![(hero, h)];
        for m in &save.party.pool {
            let id = f.world.add_as(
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
                paragon_core::world::creature::set_sound_set::load_sound_set(f.world, id, &template.sound_set);
            }
            if let Some(template) = template
                && let Some(o) = f.world.get_mut(id)
            {
                // The template's head-morph name (`CAppearance::ReadFromGff3` 0x00748AE0, `SetMorphName` at 0x00748CB9),
                // the save's laid over it by `apply_creature`.
                o.creature.morph_name =
                    paragon_core::animation::character::set_morph_name(&template.head_morph).to_owned();
                o.script = template.script;
                o.locals = template.locals;
                o.state.extend(template.state);
                paragon_core::world::area::load_template_dialog(o, &template.dialog);
            }
            // Joining the pool first, so that its items go where a pool member's go.
            // The state as saved (SavegamePartyMembers); a record without one is the camp's, AVAILABLE.
            let state = if m.follower_state == 0 { 2 } else { m.follower_state };
            paragon_core::game::party::membership::restore_follower_state(f.world, id, state);
            apply_creature(f, id, m);
            barred.push((id, m));
            if let Some(o) = f.world.get_mut(id) {
                o.state.insert("humanoid", 1);
            }
        }
        restore_inventory(f, party, &save.party);
        // The quick bars, once the backpack their items are used from is back.
        for (id, c) in barred {
            restore_quickbars(f.world, id, c);
        }
        // The approvals (PRTY's APRV list), after the pool is placed: the follower's state in the world is the one copy.
        let approvals: Vec<(i32, i32, Option<u32>)> = save
            .party
            .approval
            .iter()
            .map(|&(id, level)| {
                let desc = save.party.approval_desc.iter().find(|d| d.0 == id).map(|d| d.1);
                (id, level, desc)
            })
            .collect();
        paragon_core::game::party::approval::restore_approval(f.world, &approvals);
        restore_party_settings(f.world, &save.party);
        // The selection is the raw id (`controlledIdAcrossLoad`, +0x208, -1 where the save has none: 0x00637EDD), and
        // `restore_selected` leaves what the joins selected for -1 (0x00638560). A leader the world lacks is no change:
        // `ForScript_SetPartyLeader` (called at 0x00637EDD) does nothing for a missing creature, and the field's default is
        // the current leader (0x00637ED3).
        let selected = if save.party.selected == 0 {
            paragon_core::scripting::value::OBJECT_INVALID
        } else {
            save.party.selected
        };
        let leader = if f.world.get(save.party.leader).is_some() {
            save.party.leader
        } else {
            f.world.party_state.leader
        };
        paragon_core::game::party::selection::restore_selected(f.world, selected, leader);
        // The party's names (`CCParty::Load` sets the hero through `SetHero` 0x00630240): the hero's first name, the dog's by
        // its background.
        paragon_core::game::party::names::set_hero(f.world, f.data, hero);
        // The party's tracking is not saved (party +0x414/+0x428/+0x42C): a load recomputes it through the restore's own
        // path. Each creature's restore (0x006BE980) calls SetFollowerState at 0x006BEAA1, and states 1 and 7 reach
        // 0x00637560, whose call at 0x006377AD recomputes; each ability is then re-added by AddAbility (0x0071EAC0),
        // whose call at 0x0071EB7F recomputes (DAOLib dev/COMBAT.md, "When 0x00631F30 runs", COMBAT.md:114 on, f437faf). Paragon restores members
        // and abilities directly, so the one refresh comes here, after both.
        f.refresh_survival();
        restore_events(f.world, save);
        // Before the window's log is up (a load at start): said on the console.
        for line in f.log.drain(..) {
            eprintln!("load: {line}");
        }
    });
    world
}

/// The hero's saved creature laid over the hero: its follower state, its record, its event script.
fn restore_hero(f: &mut Functions<'_>, hero: u32, h: &SavedCreature) {
    // The hero's follower state as saved (SavegamePartyMembers 16203, as any creature's: each creature's restore
    // calls SetFollowerState at 0x006BEAA1): UNAVAILABLE keeps it out of the active party, as Fort Drakon's rescue
    // and the Fade leave it (#240). A save without one leaves it ACTIVE.
    if h.follower_state != 0 {
        paragon_core::game::party::membership::restore_follower_state(f.world, hero, h.follower_state);
    }
    // Its active flag as saved, as any object's (`apply_creature`; the common object read 0x00698ED0, CCObject slot
    // 34, reads `SavegameObjectActive` 16201 for every kind, the hero's CRP1 too: DAOLib dev/SAVES.md): a hero the
    // area put out of play, the city gates' reserve standing in for it (#297), stays out after a load, unless it was saved
    // ACTIVE or LOCKED_ACTIVE, which the creature's read puts back in play (`load_from_struct_active`, 0x006BEA6D).
    apply_creature(f, hero, h);
    if let Some(o) = f.world.get_mut(hero) {
        o.script = if h.event_script.is_empty() {
            o.script.clone()
        } else {
            h.event_script.clone()
        };
        o.state.insert("humanoid", 1);
    }
}

/// The plot manager's stored flags (16400, `PlotManager::Load` 0x0075E300), by each plot's GUID.
fn restore_plots(world: &mut World, party: &daolib_sys::save::SavedParty) {
    for plot in &party.plots {
        world.restore_plot(&plot.guid, plot.words);
    }
}

/// The party's inventory (`Inventory::Load` 0x00740790, the inventory's slot 0x70), handed to core's `inventory_load`: the
/// backpack, the plot items, the purse and the recipes.
fn restore_inventory(f: &mut Functions<'_>, party: u32, saved: &daolib_sys::save::SavedParty) {
    let now = f.world.now;
    let backpack: Vec<_> = saved.backpack.iter().map(|i| item_of(i, now)).collect();
    let plot_items: Vec<_> = saved.plot_items.iter().map(|i| item_of(i, now)).collect();
    // DAOLib's record does not say whether the recipe list was there; each caller loads into a new party, whose list is
    // empty (`World::create_party`), so a list read as present leaves what an absent one would.
    paragon_core::game::items::saved::inventory_load(
        f,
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
    // A save the shim opened has the hero's record (`dl_save_open` refuses one without SavegamePlayerCharChar); its party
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
    let load_party = |w: &mut World| {
        restore_plots(w, &save.party);
        crate::scripting::plots::load_codex(w, install, &save.party.unread_codex);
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
    world.interface.party_picker = p.picker_gui_status;
    // The party's settings as `CCParty::Load` (0x00637D50) reads them after the lines seen: AutoLevelDefault (16291),
    // QuickbarLocked (16292), HoldPositions (16293), RunInDriveMode (16294), QuickbarExpandValue (16310), the picker's
    // status (above) and the backpack's sort (16299); then the stored items (16288, the map at +0x434 keyed by item)
    // and the newly acquired items (16290: each item of that id, wherever it is, gets NewlyAcquired, +0x620).
    // Each flag only where the save has its field (a HasField gate before each: 0x00637FFE for AutoLevelDefault,
    // QuickbarLocked and HoldPositions, 0x006380DF for RunInDriveMode); else the party's value stays.
    if let Some(v) = p.auto_level_default {
        world.party_state.auto_level_default = v;
    }
    if let Some(v) = p.quickbar_locked {
        world.party_state.quickbar_locked = v;
    }
    if let Some(v) = p.hold_positions {
        world.party_state.hold = v;
    }
    if let Some(v) = p.run_in_drive_mode {
        world.party_state.run = v;
    }
    world.party_state.quickbar_expand = p.quickbar_expand;
    world.party_state.backpack_sort = p.backpack_sort;
    for s in &p.stored_items {
        let at = paragon_core::game::party::stored_items::StoredItem {
            owner: s.owner,
            slot: s.slot,
            weapon_set: s.weapon_set,
        };
        world.party_state.stored_items.insert(s.item, at);
    }
    for &id in &p.new_items {
        if let Some(item) = world.get_mut(id).and_then(|o| o.item.as_mut()) {
            item.newly_acquired = true;
        }
    }
}

/// The races table (`CRules::GetInt(5, race, 0x052BEA01)`, 0x0074A910), whose Appearance column `LoadFromStruct` derives a loaded
/// creature's original type from.
pub(super) const RACES_TABLE: i32 = 5;

/// The appearance's +0x54, the races table's index `LoadFromStruct` reads (0x0074A8FC): the value the constructor gives it (0x0074A440).
pub(super) const APPEARANCE_RACE_INDEX: i32 = 0;

/// The AI master's queue as the save keeps it (SavegameEventQueue), handed to core's [`World::load`] (`AIMaster::Load`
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
pub fn restore_events(world: &mut World, save: &Save) {
    let records = save
        .events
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
                event.ints = s.data.ints.clone();
                event.floats = s.data.floats.clone();
                event.objects = s.data.objects.clone();
                event.strings = s.data.strings.clone();
                paragon_core::world::state::ai_master::ReadScriptEvent {
                    event,
                    script: (!s.script.is_empty()).then(|| s.script.clone()),
                }
            }),
        });
    let queued = world.load(records);
    let skipped = save.events.len() - queued;
    if queued + skipped > 0 {
        info!("load: {queued} events queued again from the save, {skipped} engine events not restored");
    }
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
            let mut f = Functions::new(&mut world);
            f.data = Some(&Races);
            apply_creature(&mut f, id, &saved);
            world.get(id).unwrap().creature.original_appearance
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
        world.now = 50.0;
        world.set_clocks(save.world_timer.0, save.world_timer.1, 0.0);
        restore_events(&mut world, &save);
        assert_eq!(world.queue_len(), 1);
        world.now = 52.4;
        assert!(world.next_due().is_none());
        world.now = 52.6;
        let due = world.next_due().expect("due 2.5 s after the load");
        assert_eq!((due.event.kind, due.event.creator, due.event.target), (81, 7, 9));
        assert_eq!(due.event.floats, vec![1.013]);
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
        world.now = 50.0;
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
        assert!(!world.interface.cheat_used);
        world.interface.cheat_used = true;
        save.cheat_used = world.interface.cheat_used;
        let json = serde_json::to_string(&save).unwrap();
        let read: Save = serde_json::from_str(&json).unwrap();
        let mut again = World::default();
        restore_cheat(&mut again, &read);
        assert!(again.interface.cheat_used);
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
        assert_eq!(world.decay.total_ms, 60_000.0);
        save.campaign.creature_time_before_decay = Some(90_000);
        restore_decay(&mut world, &save);
        assert_eq!(world.decay.total_ms, 90_000.0);
    }
}
