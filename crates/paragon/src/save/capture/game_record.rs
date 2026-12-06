//! The whole game captured for a save: the poses, vectors, commands and events kept.

use crate::save::capture::area_record::area_of;
use crate::save::capture::audio_state::keep_audio;
use crate::save::capture::object_records::{
    creature_of, decay_total, items_of, quest_of, script_variable_table_write_to_save,
};
use crate::save::savecommand::Live;
use crate::save::{savecommand, savegame};
use bevy::prelude::*;
use daolib_sys::save::{
    DataArrays, Save, SavedArea, SavedCampaign, SavedCommand, SavedEvent, SavedParty, SavedPlot, SavedScriptEvent,
    SavedSubaction,
};
use paragon_core::world::World;
use paragon_core::world::state::object::ObjectType;

/// The tests' [`capture_of_kind`]: a manual save's, with no tables.
#[cfg(test)]
pub fn capture(
    world: &World,
    base: Option<&Save>,
    tree: &savegame::SaveTree,
    fixtures: &crate::world::area::Fixtures,
    live: Live<'_>,
) -> Result<Save, String> {
    capture_of_kind(
        world,
        base,
        tree,
        fixtures,
        live,
        paragon_core::save::ask::SaveKind::Manual.number(),
        None,
    )
}

/// The game as it is, written as a save: the area the party is in from the script world, every other area the
/// save tree holds (those left, those of the save loaded) as the tree has it. `base` is the save it was loaded
/// from. `save_kind` is the proxy's kind of the save and `data` the install's tables (a post-campaign save's entry is the
/// table's: `paragon_core::world::transition::module_write_to_save_entry`).
pub fn capture_of_kind(
    world: &World,
    base: Option<&Save>,
    tree: &savegame::SaveTree,
    fixtures: &crate::world::area::Fixtures,
    live: Live<'_>,
    save_kind: i32,
    data: Option<&dyn paragon_core::world::game::Data>,
) -> Result<Save, String> {
    let hero = world.hero();
    let h = world.place(hero).ok_or("no hero")?;
    // `CCModule::WriteToSave` (0x005FEC00): the list, the area and the creature of the entry. None is not a save in play (a world
    // of no area list): the hero's area, the base's list and the place of the creature led, as before this port.
    let entry = paragon_core::world::transition::module_write_to_save_entry(
        world,
        save_kind,
        data.unwrap_or(&paragon_core::game::NoTables),
    );
    let lead = entry
        .as_ref()
        .and_then(|e| world.place(e.creature))
        .or_else(|| world.place(paragon_core::game::party::selection::controlled(world.party_state())))
        .unwrap_or(h);
    let here = world.get(h.area).map(|a| a.tag.clone()).unwrap_or_default();
    // The areas the script world has objects of: each as a saved struct, the list's in its order (`WriteNextAreaToSave`
    // 0x006FA5C0, the worker's step 3), any other by id; the base's others kept.
    let mut areas: Vec<SavedArea> = Vec::new();
    let mut area_objects = paragon_core::world::transition::areas_in_list_order(world);
    let mut others: Vec<u32> = world
        .ids()
        .into_iter()
        .filter(|id| !area_objects.contains(id) && world.get(*id).is_some_and(|o| o.kind == ObjectType::Area))
        .collect();
    others.sort_unstable();
    area_objects.extend(others);
    for id in area_objects {
        if let Some(mut a) = area_of(world, id, fixtures, live) {
            if let Some(before) = tree.area(&a.tag)
                && !a.whole
            {
                keep_audio(&mut a, &before);
            }
            areas.push(a);
        }
    }
    // The areas not loaded are the tree's: those left, and those of the save the game came from.
    for tag in tree.tags() {
        if !areas.iter().any(|a| a.tag.eq_ignore_ascii_case(&tag))
            && let Some(a) = tree.area(&tag)
        {
            areas.push(a);
        }
    }
    let module = world.script_state(world.module());
    let groups = world.saved_hostility_rows();
    // The journal's three lists (`Journal::WriteToSave` 0x006ED770).
    let journal_lists = world.plots().journal.write_to_save();
    let mut campaign = SavedCampaign {
        id: world.module(),
        resource: base.map(|b| b.campaign.resource.clone()).unwrap_or_default(),
        creature_time_before_decay: decay_total(world, base),
        vars: module
            // Only the changed ones, as for every object (`script_variable_table_write_to_save`).
            .map(|m| script_variable_table_write_to_save(&m.locals)) // CALL 0x005FEF26
            .unwrap_or_default(),
        entry_area: entry.as_ref().map_or(here, |e| e.area.clone()),
        entry_area_list: match &entry {
            Some(e) => e.area_list.clone(),
            None => base.map(|b| b.campaign.entry_area_list.clone()).unwrap_or_default(),
        },
        // The controlled character's place, not the hero's: an original save (Brecilian Forest, the
        // hero leading and Morrigan selected, SavegameSelectedCharacter 26306) keeps hers here, 0.8 m
        // from the hero's own record: `CCModule::WriteToSave` (0x005FEC00) writes the controlled creature's place (the player's
        // controlled creature, its position +0x120 and orientation +0x130) as the entry place.
        entry_position: lead.position.to_array(),
        entry_orientation: {
            let t = Quat::from_rotation_z(lead.facing().to_radians()) * Vec3::Y;
            [t.x, t.y, t.z]
        },
        groups,
        journal_active: journal_lists[0].iter().map(quest_of).collect(),
        journal_completed: journal_lists[1].iter().map(quest_of).collect(),
        journal_bare: journal_lists[2].iter().map(quest_of).collect(),
        // Every group of the journal's PlotGroups, in its order (the GROU list, 0x408D: `Journal::WriteToSave` 0x006ED770 writes
        // each of +0xA0, the loop at 0x006EE182 to 0x006EE23B, an unset Priority as its 0xFFFF).
        journal_groups: world
            .plots()
            .journal
            .groups
            .iter()
            .map(|g| daolib_sys::save::SavedJournalGroup {
                resref: g.resref.clone(),
                priority: g.priority,
                open_in_current: g.open_in_current,
                open_in_completed: g.open_in_completed,
            })
            .collect(),
        plot_actions: {
            let mut ids: Vec<i32> = world
                .plots()
                .actions
                .states
                .keys()
                .chain(world.plots().actions.counts.keys())
                .copied()
                .collect();
            ids.sort_unstable();
            ids.dedup();
            ids.into_iter()
                .map(|id| {
                    [
                        id,
                        world.plots().actions.states.get(&id).copied().unwrap_or(0),
                        world.plots().actions.counts.get(&id).copied().unwrap_or(-1),
                        i32::from(world.plots().actions.updated.contains(&id)),
                    ]
                })
                .collect()
        },
        plot_actions_enabled: world.plots().actions.enabled,
        plot_actions_set: Some(world.plots().actions.set),
        plot_destinations: world.plots().journal.destinations.clone(),
        journal_marked: world.plots().journal.active_quest.clone(),
        // The journal's story text (+0x1A4), written as 0x407F by `Journal::WriteToSave` (0x006ED770: `LEA EAX,[ESI+0x1a4] / PUSH
        // 0x407f / CALL 0x00630810` at 0x006EE249-0x006EE257), the current one, before the marked resref (0x407E, 0x006EE2B6).
        journal_story_text: (world.plots().journal.story_text != u32::MAX).then_some(world.plots().journal.story_text),
        journal_conversations: world.plots().journal.conversations.clone(),
        // The barks are the dialogue's (`capture_any` fills them).
        ambient_dialogs: Vec::new(),
        ..SavedCampaign::default()
    };
    // The world map's struct (`WorldMap::WriteToSave` 0x00700FE0, called by `CCModule::WriteToSave` 0x005FEC00).
    paragon_data::world_maps::write_saved_world_map(&world.world_map_for_save(), &mut campaign);
    let party_id = world.party();
    let pack: Vec<u32> = world.backpack(hero).to_vec();
    let (plot_items, backpack): (Vec<u32>, Vec<u32>) =
        pack.into_iter().partition(|id| world.item(*id).is_some_and(|i| i.plot));
    // The party's own part, as `CCParty::WriteToSave` (0x006343A0) writes it.
    let written = paragon_core::game::party::membership::write_to_save(world);
    let party = SavedParty {
        id: party_id,
        // The active party in its order, then the rest of the pool in the pool's: a load joins them in this order.
        pool: written
            .pool
            .iter()
            .filter_map(|&m| creature_of(world, m, false, live))
            .collect(),
        backpack: items_of(world, &backpack),
        plot_items: items_of(world, &plot_items),
        money: world.holdings(party_id).map_or(0, |p| p.purse.money),
        max_items: Some(world.max_slots(hero)), // CALL 0x007CA82B
        recipes: world.party_recipes().to_vec(),
        selected: written.selected,
        leader: written.leader,
        approval: written
            .approval
            .iter()
            .map(|r| (r.follower as i32, r.approval))
            .collect(),
        approval_desc: written
            .approval
            .iter()
            .filter_map(|r| r.description.map(|d| (r.follower as i32, d)))
            .collect(),
        picker_gui_status: written.picker_gui_status,
        hold_positions: Some(written.hold_positions),
        run_in_drive_mode: Some(written.run),
        quickbar_locked: Some(written.quickbar_locked),
        auto_level_default: Some(written.auto_level_default),
        backpack_sort: written.backpack_sort,
        quickbar_expand: written.quickbar_expand,
        stored_items: written
            .stored_items
            .iter()
            .map(|&(item, s)| daolib_sys::save::SavedStoredItem {
                item,
                owner: s.owner,
                slot: s.slot,
                weapon_set: s.weapon_set,
            })
            .collect(),
        new_items: written.new_items,
        // Every plot the manager holds, touched or not, save-only ones included (`PlotManager::WriteToSave` 0x0075CE00).
        plots: world
            .plots()
            .manager
            .write_to_save()
            .into_iter()
            .map(|(guid, words)| SavedPlot { guid, words })
            .collect(),
        // The plot manager's list (PLMR 0x4089, `PlotManager::WriteToSave` 0x0075CE00): the codex's Updated entries
        // (`GetUnreadCodexEntryNames` 0x006F1EE0).
        unread_codex: world.plots().journal.codex.get_unread_codex_entry_names(),
        seen_lines: written.seen_lines,
    };
    // The hero's own save carries its record's state as any member's does (0x006B2470).
    let hero_saved = creature_of(world, hero, true, live).ok_or("no hero")?;
    let area_tags = areas.iter().map(|a| a.tag.clone()).collect();
    // The first id pool's cursor: the last object id the world handed out (`WorldDatabase::WriteToSave` 0x004D5AD0).
    let mut next = world.id_cursors()[0];
    next = next.max(base.map_or(0, |b| b.last_object_id));
    let mut save = Save::from_parts(
        campaign,
        hero_saved,
        party,
        areas,
        area_tags,
        world.play_time() as i32,
        next,
    );
    // The id pool list, all three pools (`WorldDatabase::WriteToSave` 0x004D5AD0): a load puts each back. The `.das` writer
    // (native `save_write.inc`) does not take it from the model: it keeps its original's list and raises pool 0's last id.
    save.id_pools = world.world_database_write_to_save().to_vec();
    save.world_timer = world.world_timer();
    save.next_effect_id = paragon_core::game::effects::effect_counter(world);
    // The version struct's cheat byte (16007), which SetCheatUsedFlag (0x00643570) sets on the game's save.
    save.cheat_used = world.interface().cheat_used;
    // The player's map settings, PLYR's 16295 and 16296.
    save.map_zoom = world.interface().map_zoom;
    save.map_legend = world.interface().legend_visible;
    save.events = events_of(world);
    if let Some(base) = base {
        keep_stored_poses(&mut save, base, tree);
        // An imported hero's module history stands as the file had it.
        save.hero.module_names = base.hero.module_names.clone();
        save.hero.module_overrides = base.hero.module_overrides.clone();
        for c in &mut save.party.pool {
            if let Some(b) = base.party.pool.iter().find(|b| b.id == c.id) {
                c.module_names = b.module_names.clone();
                c.module_overrides = b.module_overrides.clone();
            }
        }
    }
    Ok(save)
}

/// An object that has not moved keeps the pose the file stored. The script world holds a facing in degrees and a position
/// as `f32`, from which the quaternion and the vector are made again, a few units in the last place off the file's: within
/// [`POSE_EPSILON`] the stored bits are written back, so a save with no play gives back what it read (#373).
const POSE_EPSILON: f32 = 1e-4;

fn keep_pose(position: &mut [f32; 3], orientation: &mut [f32; 4], before: ([f32; 3], [f32; 4])) {
    let near = |a: &[f32], b: &[f32]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < POSE_EPSILON);
    if near(position, &before.0) {
        *position = before.0;
    }
    // The quaternion is the exe's own rule (`Place::saved_rotation`, `CCObject::SaveToStruct` 0x00697EE0), its tilt and a
    // placeable's roll included: only its rounding is put back.
    if near(orientation, &before.1) {
        *orientation = before.1;
    }
}

/// The vectors of a command's data (a move's target, a turn's direction) are made again from the script world's place and
/// facing, a unit in the last place off the file's: within [`POSE_EPSILON`] the stored ones stay.
fn keep_vectors(data: &mut DataArrays, before: &DataArrays) {
    let near = |a: &[f32; 3], b: &[f32; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < POSE_EPSILON);
    if data.vectors.len() == before.vectors.len() && data.vectors.iter().zip(&before.vectors).all(|(a, b)| near(a, b)) {
        data.vectors.clone_from(&before.vectors);
    }
}

/// A creature's, placeable's or trigger's commands: the vectors of those that are the file's still.
fn command_values(
    (current, queue, subs): (
        &mut Option<SavedCommand>,
        &mut [SavedCommand],
        &mut Option<Vec<SavedSubaction>>,
    ),
    (b_current, b_queue, b_subs): (&Option<SavedCommand>, &[SavedCommand], &Option<Vec<SavedSubaction>>),
) {
    // A command the world still holds as the file's restores to is written as the file has it: the data arrays of a command
    // are re-made in one shape per kind (`saved_from_command`), which a file's of another shape (a play-animation of 6 ints,
    // a floats array of 4) does not have. It is the file's when both translate to the same command.
    let same = |c: &SavedCommand, b: &SavedCommand| {
        *c == savecommand::saved_from_command(&savecommand::command_from_saved(b, 0, 0.0))
    };
    if let (Some(c), Some(b)) = (current, b_current)
        && c.kind == b.kind
    {
        keep_vectors(&mut c.data, &b.data);
        if same(c, b) {
            *c = b.clone();
        }
    }
    for (c, b) in queue.iter_mut().zip(b_queue) {
        if c.kind == b.kind {
            keep_vectors(&mut c.data, &b.data);
            if same(c, b) {
                *c = b.clone();
            }
        }
    }
    if let (Some(c), Some(b)) = (subs, b_subs) {
        for (c, b) in c.iter_mut().zip(b) {
            if c.kind == b.kind {
                keep_vectors(&mut c.data, &b.data);
                if savecommand::subaction_from_saved(c) == savecommand::subaction_from_saved(b) {
                    *c = b.clone();
                }
            }
        }
    }
}

fn keep_stored_poses(save: &mut Save, base: &Save, tree: &savegame::SaveTree) {
    // An event due at the same moment, to the millisecond or so of the clocks' rounding, keeps the file's day and time.
    // An event already due when the file was saved keeps its own moment (`World::load`, 0x0064AAD0), and one the file has
    // that is still overdue keeps the file's moment.
    let moment = |e: &SavedEvent| i64::from(e.day) * paragon_core::world::state::timer::DAY_MS + i64::from(e.time);
    let clock = |t: (i32, i32)| i64::from(t.0) * paragon_core::world::state::timer::DAY_MS + i64::from(t.1);
    let (was, now) = (clock(base.world_timer), clock(save.world_timer));
    // The script's own target is the entry's where the file had none, and the caller the script's creator (`World::load`):
    // an event that is the file's still is written as the file has it, with its none and its caller.
    let script = |e: &SavedEvent| {
        e.script.clone().map(|mut s| {
            if s.target == u32::MAX {
                s.target = e.target;
            }
            s
        })
    };
    for e in &mut save.events {
        let due = |b: &SavedEvent| {
            (moment(b) - moment(e)).abs() <= 5 || (moment(b) <= was && moment(e) <= now + 5 && moment(e) >= moment(b))
        };
        if let Some(b) = base
            .events
            .iter()
            .find(|b| (b.id, b.target) == (e.id, e.target) && script(b) == script(e) && due(b))
        {
            *e = b.clone();
        }
    }
    keep_pose(
        &mut save.hero.position,
        &mut save.hero.orientation,
        (base.hero.position, base.hero.orientation),
    );
    command_values(
        (
            &mut save.hero.current_command,
            &mut save.hero.commands,
            &mut save.hero.current_subactions,
        ),
        (
            &base.hero.current_command,
            &base.hero.commands,
            &base.hero.current_subactions,
        ),
    );
    for c in &mut save.party.pool {
        if let Some(b) = base.party.pool.iter().find(|b| b.id == c.id) {
            keep_pose(&mut c.position, &mut c.orientation, (b.position, b.orientation));
            command_values(
                (&mut c.current_command, &mut c.commands, &mut c.current_subactions),
                (&b.current_command, &b.commands, &b.current_subactions),
            );
        }
    }
    let entry = &mut save.campaign;
    let before = &base.campaign;
    if entry.entry_area.eq_ignore_ascii_case(&before.entry_area) {
        let near = |a: &[f32], b: &[f32]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < POSE_EPSILON);
        if near(&entry.entry_position, &before.entry_position) {
            entry.entry_position = before.entry_position;
        }
        if near(&entry.entry_orientation, &before.entry_orientation) {
            entry.entry_orientation = before.entry_orientation;
        }
    }
    for a in &mut save.areas {
        let Some(b) = tree.area(&a.tag) else {
            continue;
        };
        for c in &mut a.creatures {
            if let Some(b) = b.creatures.iter().find(|b| b.id == c.id) {
                keep_pose(&mut c.position, &mut c.orientation, (b.position, b.orientation));
                command_values(
                    (&mut c.current_command, &mut c.commands, &mut c.current_subactions),
                    (&b.current_command, &b.commands, &b.current_subactions),
                );
            }
        }
        for p in &mut a.placeables {
            if let Some(b) = b.placeables.iter().find(|b| b.id == p.id) {
                keep_pose(&mut p.position, &mut p.orientation, (b.position, b.orientation));
                command_values(
                    (&mut p.current_command, &mut p.commands, &mut p.current_subactions),
                    (&b.current_command, &b.commands, &b.current_subactions),
                );
            }
        }
        for s in &mut a.stores {
            if let Some(b) = b.stores.iter().find(|b| b.id == s.id)
                && s.position
                    .iter()
                    .zip(&b.position)
                    .all(|(x, y)| (x - y).abs() < POSE_EPSILON)
            {
                s.position = b.position;
            }
        }
        for w in &mut a.waypoints {
            if let Some(b) = b.waypoints.iter().find(|b| b.id == w.id) {
                keep_pose(&mut w.position, &mut w.orientation, (b.position, b.orientation));
            }
        }
    }
}

/// The events waiting in the world's queue as the save keeps them: [`World::write_event_queue`]
/// (`AIMaster::WriteEventQueue` 0x0064A9D0) put in the save's records, a script event's seven lists whole
/// (`CScriptEvent::WriteToSave` 0x0069BF70, `CDataArrays::WriteToSave` 0x00A5AA60): its vectors its locations' positions.
pub(crate) fn events_of(world: &World) -> Vec<SavedEvent> {
    world
        .write_event_queue()
        .into_iter()
        .map(|w| SavedEvent {
            kind: if w.script_template { "ESCR" } else { "EBAS" }.into(),
            day: w.day,
            time: w.time,
            caller: w.caller,
            target: w.target,
            id: w.id,
            script: w.data.map(|q| {
                let e = &q.event;
                SavedScriptEvent {
                    kind: e.kind,
                    creator: e.creator,
                    target: e.target,
                    script: q.script.clone().unwrap_or_default(),
                    data: paragon_data::saved_effects::saved_arrays(&e.data),
                }
            }),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::save::capture::tests_support::party_world;
    use crate::save::capture::{read, write};
    use crate::vector::ToCore;
    use daolib_sys::save::{SavedPlaceable, SavedStore};

    /// A save of the original loaded into the script world and captured again keeps its hero, its party,
    /// its backpack and purse, its plots and what the area held (PARAGON_TEST_SAVE names the save).
    #[test]
    fn a_loaded_save_is_captured_again() {
        let game = std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins");
        let Some(name) = std::env::var("PARAGON_TEST_SAVE")
            .ok()
            .filter(|_| game.join("bin_ship").exists())
        else {
            return;
        };
        let Ok(savegame::LoadedGame { save, .. }) = savegame::open(&name) else {
            return;
        };
        let install = std::sync::Arc::new(
            daolib_sys::Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).expect("index"),
        );
        let talks = crate::conversation::dialogue::talks::Talks::new(install.clone());
        let mut world = savegame::world_restore::world_from_save(&game, &install, &talks, &save, 0.0, None);
        // The area as the host makes it: the hero in it, and the objects of the saved area as saved.
        let area = world.add(
            ObjectType::Area,
            &save.campaign.entry_area,
            &save.campaign.entry_area,
            2,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::adopt_party(&mut world, area);
        // The load's later steps: the saved events taken back, the saved selection applied (core's `save::game_load`).
        world.place_party_after_load(area, |_| {});
        // The selection and the leader, as the host restores them (savegame.rs).
        let known = |id: u32| if world.get(id).is_some() { id } else { world.hero() };
        let (selected, leader) = (known(save.party.selected), known(save.party.leader));
        paragon_core::game::party::selection::restore_selected(&mut world, selected, leader);
        let again = capture(
            &world,
            Some(&save),
            &savegame::SaveTree::of(save.clone()),
            &Default::default(),
            &|_, _| None,
        )
        .expect("capture");
        assert_eq!(again.hero.id, save.hero.id);
        assert_eq!(again.hero.equipment.len(), save.hero.equipment.len());
        assert_eq!(again.hero.stats.len(), save.hero.stats.len());
        let ids = |s: &Save| s.party.pool.iter().map(|m| m.id).collect::<Vec<_>>();
        let (mut a, mut b) = (ids(&again), ids(&save));
        a.sort_unstable();
        b.sort_unstable();
        assert_eq!(a, b);
        assert_eq!(
            again.party.backpack.len() + again.party.plot_items.len(),
            save.party.backpack.len() + save.party.plot_items.len()
        );
        assert_eq!(again.party.money, save.party.money);
        let lit = |s: &Save| s.party.plots.iter().filter(|p| p.words != [0; 4]).count();
        assert_eq!(lit(&again), lit(&save));
        assert_eq!(again.campaign.entry_area, save.campaign.entry_area);
        // The hero stands where the save left them, in the campaign's entry and the hero's own record.
        let apart = |a: [f32; 3], b: [f32; 3]| Vec3::from_array(a).distance(Vec3::from_array(b));
        assert!(
            apart(again.campaign.entry_position, save.campaign.entry_position) < 0.01,
            "entry {:?} captured as {:?}",
            save.campaign.entry_position,
            again.campaign.entry_position
        );
        assert!(
            apart(again.hero.position, save.hero.position) < 0.01,
            "hero {:?} captured as {:?}",
            save.hero.position,
            again.hero.position
        );
        // And through JSON.
        let path = std::env::temp_dir().join("paragon-capture-test.json");
        write(&again, &path).expect("write");
        let read = read(&path).expect("read");
        assert_eq!(read.hero, again.hero);
        let _ = std::fs::remove_file(path);
    }

    /// A world with a hero in an area, its world timer set to (`day`, `ms`) at `now` 10 and then run to `now` 10 + `run`.
    fn timer_world(day: i32, ms: i32, run: f64) -> World {
        let mut world = World::default();
        world.clock_mut().now = 10.0;
        world.set_clocks(day, ms, 0.0);
        let area = world.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        world.hero();
        paragon_core::game::party::membership::adopt_party(&mut world, area);
        world.clock_mut().now = 10.0 + run;
        world
    }

    /// The world timer a capture saves (`WorldTimer::Save` 0x00A35FD0's 16701 and 16702).
    fn saved_timer(world: &World) -> (i32, i32) {
        let tree = savegame::SaveTree::default();
        capture(world, None, &tree, &Default::default(), &|_, _| None)
            .expect("capture")
            .world_timer
    }

    /// `WorldTimer::Save` (0x00A35FD0) writes the day `WorldTime` reads at the save (16701): the day the timer has run
    /// into, not the one it was set at.
    #[test]
    fn save_0x00a35fd0_writes_the_timers_day() {
        let day_ms = paragon_core::world::state::timer::DAY_MS as i32;
        assert_eq!(saved_timer(&timer_world(450_280, 1_000, 2.0)).0, 450_280);
        assert_eq!(saved_timer(&timer_world(450_280, day_ms - 1_000, 2.0)).0, 450_281);
        assert_eq!(saved_timer(&timer_world(7, 0, 3.0 * 7_200.0)).0, 10);
    }

    /// `WorldTimer::Save` (0x00A35FD0) writes the milliseconds into the day `WorldTime` reads at the save (16702), below a
    /// day.
    #[test]
    fn save_0x00a35fd0_writes_the_timers_milliseconds_into_the_day() {
        let day_ms = paragon_core::world::state::timer::DAY_MS as i32;
        assert_eq!(saved_timer(&timer_world(450_280, 1_000, 2.5)).1, 3_500);
        assert_eq!(saved_timer(&timer_world(450_280, day_ms - 1_000, 2.0)).1, 1_000);
        assert_eq!(saved_timer(&timer_world(450_280, 0, 0.0)).1, 0);
    }

    /// `WorldTimer::Save` (0x00A35FD0) writes what `WorldTime` reads, so a held (frozen) timer saves the reading it was frozen
    /// at, however long the world has been held.
    #[test]
    fn save_0x00a35fd0_writes_a_frozen_timers_kept_reading() {
        let mut world = timer_world(450_280, 1_000, 2.0);
        world.set_held(true);
        world.tick(world.clock().now + 50.0);
        assert_eq!(saved_timer(&world), (450_280, 3_000));
    }

    /// The pair `WorldTimer::Save` (0x00A35FD0) writes is what `WorldTimer::Load` (0x00A36010) sets: a world loaded from it at
    /// any clock saves the same pair, and goes on from it.
    #[test]
    fn save_0x00a35fd0_writes_the_pair_a_load_goes_on_from() {
        let saved = saved_timer(&timer_world(450_280, 5_610_030, 2.0));
        assert_eq!(saved, (450_280, 5_612_030));
        let mut loaded = timer_world(saved.0, saved.1, 0.0);
        loaded.clock_mut().now = 900.0;
        loaded.set_clocks(saved.0, saved.1, 0.0);
        assert_eq!(saved_timer(&loaded), saved);
        loaded.clock_mut().now = 905.0;
        assert_eq!(saved_timer(&loaded), (450_280, 5_617_030));
    }

    /// A world whose party is in the loaded area `tst100ar`, of the list `al_tst` with `tst200ar` (not loaded), captured over
    /// `tree`: the areas the save holds.
    fn captured_areas(tree: &savegame::SaveTree) -> Vec<SavedArea> {
        let mut world = World::default();
        let area = world.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        world.set_area_lists([
            ("tst100ar".to_owned(), "al_tst".to_owned()),
            ("tst200ar".to_owned(), "al_tst".to_owned()),
        ]);
        paragon_core::game::party::membership::adopt_party(&mut world, area);
        world.enter(area);
        capture(&world, None, tree, &Default::default(), &|_, _| None)
            .expect("capture")
            .areas
    }

    /// A struct the tree held for an area, told from a fresh one by its count of areas of effect (a fresh one of an empty
    /// area has none).
    fn stale(tag: &str) -> SavedArea {
        SavedArea {
            tag: tag.into(),
            aoes: 7,
            ..Default::default()
        }
    }

    /// `CSAreaList::PrepareSaveStructs` (0x006FB3A0): a loaded area the save already holds has its old struct removed
    /// (`RemoveListElement` on a name match, 0x006FB6FF and 0x006FB784) and one fresh struct of its name added (0x006FB985):
    /// the save holds that name once, the struct written now.
    #[test]
    fn prepare_save_structs_0x006fb3a0_replaces_a_loaded_areas_old_struct() {
        let mut tree = savegame::SaveTree::default();
        tree.write(stale("tst100ar"));
        let areas = captured_areas(&tree);
        let of_name: Vec<&SavedArea> = areas
            .iter()
            .filter(|a| a.tag.eq_ignore_ascii_case("tst100ar"))
            .collect();
        assert_eq!(of_name.len(), 1);
        assert_eq!(of_name[0].aoes, 0);
    }

    /// `CSAreaList::PrepareSaveStructs` (0x006FB3A0): a loaded area the save does not hold yet gets a struct of its own (the
    /// list grown at 0x006FB817, the name set at 0x006FB985).
    #[test]
    fn prepare_save_structs_0x006fb3a0_adds_a_struct_for_a_loaded_area_new_to_the_save() {
        let areas = captured_areas(&savegame::SaveTree::default());
        assert_eq!(
            areas.iter().filter(|a| a.tag.eq_ignore_ascii_case("tst100ar")).count(),
            1
        );
    }

    /// `CSAreaList::PrepareSaveStructs` (0x006FB3A0): only the names of loaded areas are matched for removal (pushed where
    /// `GetAreaById` answers an area, 0x006FB4D6), so an area the save holds that is not loaded keeps its struct as it was.
    #[test]
    fn prepare_save_structs_0x006fb3a0_keeps_an_unloaded_areas_struct() {
        let mut tree = savegame::SaveTree::default();
        tree.write(stale("tst100ar"));
        tree.write(stale("tst300ar"));
        let areas = captured_areas(&tree);
        let kept: Vec<&SavedArea> = areas
            .iter()
            .filter(|a| a.tag.eq_ignore_ascii_case("tst300ar"))
            .collect();
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].aoes, 7);
    }

    /// `CSAreaList::PrepareSaveStructs` (0x006FB3A0): an entry of the list whose area is not loaded (`GetAreaById` null,
    /// 0x006FB4D6 and 0x006FB8A1) adds no struct.
    #[test]
    fn prepare_save_structs_0x006fb3a0_adds_nothing_for_an_unloaded_entry() {
        let areas = captured_areas(&savegame::SaveTree::default());
        assert!(!areas.iter().any(|a| a.tag.eq_ignore_ascii_case("tst200ar")));
    }

    /// `CSAreaList::PrepareSaveStructs` (0x006FB3A0): an area is matched by its name as a whole (`operator==` on the struct's
    /// field 1, 0x006FB6F1), so a struct of another area whose name only begins the same is kept.
    #[test]
    fn prepare_save_structs_0x006fb3a0_matches_the_whole_name() {
        let mut tree = savegame::SaveTree::default();
        tree.write(stale("tst100ar_b"));
        let areas = captured_areas(&tree);
        assert_eq!(areas.iter().filter(|a| a.tag == "tst100ar").count(), 1);
        assert!(areas.iter().any(|a| a.tag == "tst100ar_b" && a.aoes == 7));
    }

    /// A world with one area of the party's and one placeable in it, `plc_x` tagged `door`, captured: the placeable as saved.
    fn captured_placeable(set: impl Fn(&mut paragon_core::world::state::object::Object)) -> SavedPlaceable {
        captured_placed(|world, door| set(world.get_mut(door).unwrap()))
    }

    /// The placeable `captured_placeable` saves, set first by `set` given the world and the placeable's id.
    fn captured_placed(set: impl Fn(&mut World, u32)) -> SavedPlaceable {
        let mut world = World::default();
        let area = world.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::adopt_party(&mut world, area);
        // `World::add` takes the tag before the resref.
        let door = world.add(
            ObjectType::Placeable,
            "door",
            "plc_x",
            area,
            paragon_core::math::Vec3::ZERO,
        );
        set(&mut world, door);
        let tree = savegame::SaveTree::default();
        let save = capture(&world, None, &tree, &Default::default(), &|_, _| None).expect("capture");
        let area = save.areas.iter().find(|a| a.tag == "tst100ar").expect("the area");
        area.placeables
            .iter()
            .find(|p| p.tag == "door")
            .cloned()
            .expect("the placeable")
    }

    /// `CCObject::SaveToStruct` (0x00697EE0): field 4 is the object's position (+0x120) as it stands (0x00697F24 to
    /// 0x00697F2F).
    #[test]
    fn save_to_struct_0x00697ee0_writes_the_position_as_it_stands() {
        let saved = captured_placed(|w, door| {
            w.place_mut(door).unwrap().position = paragon_core::math::Vec3::new(4.0, -5.0, 6.0)
        });
        assert_eq!(saved.position, [4.0, -5.0, 6.0]);
    }

    /// `CCObject::SaveToStruct` (0x00697EE0): the immortal byte (+0x2C0, field 0x3F5C at 0x0069805A) and the plot byte
    /// (+0x2C4, field 0x3F7A at 0x00698085) are written each as it stands, and the resref (+0x1CC) as field 3 (0x006980CF).
    #[test]
    fn save_to_struct_0x00697ee0_writes_the_immortal_and_plot_bytes_and_the_resref() {
        let plain = captured_placeable(|_| {});
        assert_eq!(
            (plain.immortal, plain.plot, plain.template.as_str()),
            (false, false, "plc_x")
        );
        let immortal = captured_placed(|w, door| {
            w.standing_mut(door).unwrap().protection.immortal = 1;
        });
        assert_eq!((immortal.immortal, immortal.plot), (true, false));
        let plot = captured_placed(|w, door| {
            w.standing_mut(door).unwrap().protection.plot = true;
        });
        assert_eq!((plot.immortal, plot.plot), (false, true));
    }

    /// Commands, tactics, queued events and the clocks go into a save of Paragon's own and come back: a world restored
    /// from what another captured captures the same (save, load, save).
    #[test]
    fn commands_tactics_events_and_clocks_round_trip() {
        use paragon_core::{
            game::commands::{CommandData, WAIT},
            scripting::events::Queued,
        };
        let mut world = World::default();
        world.clock_mut().now = 40.0;
        world.set_clocks(450_280, 5_610_030, 4_241.0);
        world.clock_mut().now = 50.0;
        let hero = world.hero();
        let area = world.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::adopt_party(&mut world, area);
        let door = world.add(
            ObjectType::Placeable,
            "door",
            "door",
            area,
            Vec3::new(1.0, 2.0, 0.0).core(),
        );
        for (o, seconds) in [(hero, 1.5), (hero, 2.0), (door, 0.5)] {
            world.add_command(
                o,
                CommandData {
                    kind: WAIT,
                    floats: vec![seconds],
                    ..CommandData::default()
                },
            );
        }
        let walking = CommandData {
            kind: paragon_core::game::commands::MOVE_TO_LOCATION,
            ints: vec![1],
            flags: vec![false, true],
            location: Some(paragon_core::game::commands::Location {
                area,
                position: Vec3::new(3.0, 4.0, 0.0).core(),
                facing: 90.0,
                orientation: None,
            }),
            ..CommandData::default()
        };
        world.add_command(hero, walking);
        world.start_next(hero, &paragon_core::game::NoTables);
        // The hero joins the pool at a new game, which gives it its tactics (`EnsurePartyTactics` 0x006A9030).
        paragon_core::ai::tactics::party_tactics::PartyTactics::ensure(&mut world, hero);
        let tactics = crate::save::savecommand::tactics_of(&world, hero).expect("the hero has tactics");
        let tactics = daolib_sys::save::SavedTactics {
            enabled: false,
            preset_type: 2,
            preset_list: vec![4],
            entries: vec![daolib_sys::save::SavedTacticEntry {
                enabled: true,
                target: 1,
                condition: 2,
                command: 3,
                command_param: 4,
                target_object: 99,
                condition_object: 0,
                item_tag: "tag".into(),
                item_resref: "resref".into(),
            }],
            ..tactics
        };
        crate::save::savecommand::restore_tactics(&mut world, hero, &tactics);
        let mut event = paragon_core::scripting::events::EventData::new(1001);
        event.creator = hero;
        event.target = hero;
        event.data.set_ints(vec![5]);
        world.queue(Queued {
            at: world.world_ms() + 3_500,
            event,
            script: Some("gen00pt_test".into()),
        });
        let tree = savegame::SaveTree::default();
        let first = capture(&world, None, &tree, &Default::default(), &|_, _| None).expect("capture");
        assert_eq!(first.world_timer, (450_280, 5_620_030));
        assert_eq!(first.seconds_played, 4_251);
        // The move under way is saved under way with its list (`CCObject::SaveToStruct` 0x00697EE0 writes the action queue
        // whole), the queue behind it.
        assert_eq!(first.hero.commands.len(), 2, "the queue behind the move");
        assert!(first.hero.current_command.is_some());
        assert!(first.hero.current_subactions.as_ref().is_some_and(|l| !l.is_empty()));
        assert_eq!(first.hero.tactics.as_ref(), Some(&tactics));
        assert_eq!(first.events.len(), 1);
        assert_eq!((first.events[0].day, first.events[0].time), (450_280, 5_623_530));
        let placed = first.areas.iter().find(|a| a.tag == "tst100ar").expect("the area");
        assert_eq!(placed.placeables[0].commands.len(), 1);

        // Through JSON, then into a world with another clock: the same save again.
        let path = std::env::temp_dir().join("paragon-capture-roundtrip.json");
        write(&first, &path).expect("write");
        let read = read(&path).expect("read");
        let _ = std::fs::remove_file(path);
        assert_eq!(read.hero.commands, first.hero.commands);
        let mut again = World::default();
        again.clock_mut().now = 900.0;
        again.set_clocks(read.world_timer.0, read.world_timer.1, f64::from(read.seconds_played));
        let hero2 = again.hero();
        let area2 = again.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::adopt_party(&mut again, area2);
        crate::save::savecommand::restore_commands(
            &mut again,
            hero2,
            read.hero.current_command.as_ref(),
            &read.hero.commands,
            read.hero.current_subactions.as_deref(),
        );
        crate::save::savecommand::restore_tactics(&mut again, hero2, read.hero.tactics.as_ref().unwrap());
        savegame::world_restore::restore_events(&mut again, &read);
        again.clock_mut().now = 905.0;
        let second = capture(&again, None, &tree, &Default::default(), &|_, _| None).expect("capture");
        assert_eq!(
            second.world_timer,
            (450_280, 5_625_030),
            "the clock goes on from the save's"
        );
        assert_eq!(second.seconds_played, 4_256);
        // The command under way came back under way; nothing else changed.
        let kinds = |c: &daolib_sys::save::SavedCreature| {
            c.current_command
                .iter()
                .chain(&c.commands)
                .map(|c| (c.kind, c.data.clone()))
                .collect::<Vec<_>>()
        };
        assert_eq!(kinds(&second.hero), kinds(&first.hero));
        assert_eq!(second.hero.tactics, first.hero.tactics);
        assert_eq!(second.events.len(), 1);
        assert_eq!(second.events[0].script, first.events[0].script);
        // Due 3.5 s after the first capture; 5 s on in the second world it is overdue and not yet delivered, and keeps its
        // own due time: `AIMaster::WriteEventQueue` (0x0064A9D0) writes each node's day (+4) and milliseconds (+8) as they
        // stand (`CAIEvent::WriteBaseToSave` 0x0079BE40, fields 0x40F7 and 0x40F8 at 0x0079BE44 and 0x0079BE61), and
        // `AIMaster::Load` (0x0064AAD0) queues what it reads with that time unchanged.
        assert_eq!(
            (second.events[0].day, second.events[0].time),
            (first.events[0].day, first.events[0].time)
        );
    }

    /// The world's approval records, not the base save's, go into a save, through its JSON, and come back (#161).
    #[test]
    fn approval_round_trips() {
        let mut world = World::default();
        let area = world.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::adopt_party(&mut world, area);
        let id = world.add(
            ObjectType::Creature,
            "alistair",
            "alistair",
            area,
            Vec3::new(1.0, 2.0, 0.0).core(),
        );
        paragon_core::game::party::membership::set_follower_state(&mut world, id, 1);
        paragon_core::game::party::approval::restore_approval(
            &mut world,
            &[paragon_core::game::party::approval::ApprovalRecord {
                follower: id,
                approval: 37,
                description: Some(555),
            }],
        );
        let tree = savegame::SaveTree::default();
        let first = capture(&world, None, &tree, &Default::default(), &|_, _| None).expect("capture");
        assert_eq!(first.party.approval, vec![(id as i32, 37)]);
        assert_eq!(first.party.approval_desc, vec![(id as i32, 555)]);
        let path = std::env::temp_dir().join("paragon-capture-approval.json");
        write(&first, &path).expect("write");
        let read = read(&path).expect("read");
        let _ = std::fs::remove_file(path);
        assert_eq!(read.party.approval, first.party.approval);
        assert_eq!(read.party.approval_desc, first.party.approval_desc);
        let mut again = World::default();
        let area2 = again.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::adopt_party(&mut again, area2);
        let id2 = again.add(
            ObjectType::Creature,
            "alistair",
            "alistair",
            area2,
            Vec3::new(1.0, 2.0, 0.0).core(),
        );
        assert_eq!(id2, id);
        let records: Vec<paragon_core::game::party::approval::ApprovalRecord> = read
            .party
            .approval
            .iter()
            .map(|&(i, l)| paragon_core::game::party::approval::ApprovalRecord {
                follower: i as u32,
                approval: l,
                description: read.party.approval_desc.iter().find(|d| d.0 == i).map(|d| d.1),
            })
            .collect();
        paragon_core::game::party::approval::restore_approval(&mut again, &records);
        assert_eq!(
            paragon_core::game::party::approval::approval_records(&again),
            paragon_core::game::party::approval::approval_records(&world)
        );
    }

    /// The follower states (ACTIVE 1, AVAILABLE 2, LOCKEDACTIVE 7) and a creature's active modes go into a save of
    /// Paragon's own and come back as they were: save, JSON, load, save.
    #[test]
    fn follower_states_and_modes_round_trip() {
        let mut world = World::default();
        let area = world.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::adopt_party(&mut world, area);
        let states = [("sten", 1), ("morrigan", 2), ("wynne", 7)];
        for (tag, state) in states {
            let id = world.add(ObjectType::Creature, tag, tag, area, Vec3::new(1.0, 2.0, 0.0).core());
            paragon_core::game::party::membership::set_follower_state(&mut world, id, state);
            if tag == "sten" {
                world.creature_mut(id).unwrap().modal.extend([200, 201]);
            }
        }
        let tree = savegame::SaveTree::default();
        let first = capture(&world, None, &tree, &Default::default(), &|_, _| None).expect("capture");
        let of = |s: &Save, tag: &str| s.party.pool.iter().find(|m| m.tag == tag).cloned().expect(tag);
        for (tag, state) in states {
            assert_eq!(of(&first, tag).follower_state, state, "{tag}");
        }
        assert_eq!(of(&first, "sten").modal_abilities, vec![200, 201]);
        assert!(of(&first, "morrigan").modal_abilities.is_empty());
        assert!(of(&first, "wynne").in_party() && !of(&first, "morrigan").in_party());
        assert_eq!(first.hero.follower_state, 1);

        let path = std::env::temp_dir().join("paragon-capture-party.json");
        write(&first, &path).expect("write");
        let read = read(&path).expect("read");
        let _ = std::fs::remove_file(path);

        // Loaded as savegame.rs loads a member: the state and the modes, in a world of its own.
        let mut again = World::default();
        let area2 = again.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::adopt_party(&mut again, area2);
        for m in &read.party.pool {
            let id = again.add(
                ObjectType::Creature,
                &m.template,
                &m.tag,
                area2,
                paragon_core::math::Vec3::from_array(m.position),
            );
            paragon_core::game::party::membership::set_follower_state(&mut again, id, m.follower_state);
            again
                .creature_mut(id)
                .unwrap()
                .modal
                .extend(m.modal_abilities.iter().copied());
        }
        let second = capture(&again, None, &tree, &Default::default(), &|_, _| None).expect("capture");
        for (tag, state) in states {
            assert_eq!(of(&second, tag).follower_state, state, "{tag} again");
            assert_eq!(
                of(&second, tag).modal_abilities,
                of(&first, tag).modal_abilities,
                "{tag}"
            );
        }
        assert_eq!(
            paragon_core::game::party::membership::members(&again).len(),
            3,
            "the hero, Sten and Wynne"
        );
    }

    /// An event queued to object 9 a second on, of handler type `kind`, plain (an engine event) where `plain` is given.
    fn queue_event(world: &mut World, kind: i32, plain: Option<i32>) {
        let mut event = paragon_core::scripting::events::EventData::new(kind);
        event.creator = 7;
        event.target = 9;
        event.plain = plain;
        assert!(world.add_event_delta_time(9, 0, 1000, event, None));
    }

    fn saved_kinds(world: &World) -> Vec<(i32, String)> {
        events_of(world).into_iter().map(|e| (e.id, e.kind)).collect()
    }

    /// `CAIEvent::GetSaveStructType` (0x0079BDF0): type 10, the script event, takes the script template, ESCR (0x0079BE09),
    /// whether queued by a script or as a plain event of that type.
    #[test]
    fn a_type_10_event_is_saved_as_escr() {
        let mut world = World::default();
        queue_event(&mut world, 81, None);
        queue_event(
            &mut world,
            paragon_core::world::state::ai_master::SCRIPT_EVENT,
            Some(paragon_core::world::state::ai_master::SCRIPT_EVENT),
        );
        let escr = (paragon_core::world::state::ai_master::SCRIPT_EVENT, "ESCR".to_owned());
        assert_eq!(saved_kinds(&world), [escr.clone(), escr]);
    }

    /// Every other type takes the base template, EBAS (0x0079BE0F): one in the jump table's range (11, a destroy) and ones
    /// below and above it (3, 30: the JA at 0x0079BDF9).
    #[test]
    fn every_other_event_type_is_saved_as_ebas() {
        let mut world = World::default();
        for id in [11, 3, 30] {
            queue_event(&mut world, id, Some(id));
        }
        // The queue's order is not this function's: the ids are compared sorted.
        let mut got = saved_kinds(&world);
        got.sort();
        assert_eq!(
            got,
            [3, 11, 30].map(|id| (id, "EBAS".to_owned())),
            "all base, whatever the range"
        );
    }

    /// The location event (24) carries data yet takes EBAS: only type 10 is ESCR.
    #[test]
    fn the_location_event_is_saved_as_ebas_with_its_data() {
        let mut world = World::default();
        queue_event(
            &mut world,
            1001,
            Some(paragon_core::world::state::ai_master::LOCATION_EVENT),
        );
        let written = events_of(&world);
        assert_eq!(
            (written[0].id, written[0].kind.as_str()),
            (paragon_core::world::state::ai_master::LOCATION_EVENT, "EBAS")
        );
        assert!(written[0].script.is_some(), "its data kept");
    }

    /// A store goes into a save of Paragon's own and comes back as the engine's load gives it (#154): its money, marks
    /// and max price as left, the buy lists appended to the template's, its stock in place of the
    /// template's under the items' ids, an infinite item still so; save, JSON, load, save.
    #[test]
    fn a_store_round_trips() {
        let mut world = World::default();
        let area = world.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::adopt_party(&mut world, area);
        let store = world.add(
            ObjectType::Store,
            "store_tst",
            "store_tst",
            area,
            Vec3::new(4.0, 5.0, 0.0).core(),
        );
        world.insert_part(
            store,
            paragon_core::game::store::Store::from_fields(&paragon_core::game::store::StoreFields {
                markup: Some(150),
                markdown: Some(50),
                money: Some(400),
                max_buy_price: Some(900),
                will_not_buy: vec![5, 7],
                will_only_buy: Vec::new(),
            }),
        );
        let mut f = paragon_core::scripting::delivery::functions(&mut world);
        for (resref, stack, infinite) in [("gen_im_wep_sword", 1, false), ("gen_im_potion", 3, true)] {
            let item = paragon_core::game::items::saved::SavedItem {
                resref: resref.into(),
                stack,
                value: 70,
                props: paragon_core::game::items::ItemProps {
                    infinite,
                    ..Default::default()
                },
                ..Default::default()
            };
            paragon_core::game::items::saved::restore_item(
                &mut f.game,
                store,
                &item,
                paragon_core::game::items::saved::Holding::Pack,
            );
        }
        let tree = savegame::SaveTree::default();
        let first = capture(&world, None, &tree, &Default::default(), &|_, _| None).expect("capture");
        let placed = first.areas.iter().find(|a| a.tag == "tst100ar").expect("the area");
        assert_eq!(placed.stores.len(), 1);
        let s = &placed.stores[0];
        assert_eq!(
            (s.tag.as_str(), s.markup, s.markdown, s.gold, s.max_buy_price),
            ("store_tst", Some(150), Some(50), Some(400), Some(900))
        );
        assert_eq!(s.will_not_buy, [5, 7]);
        assert_eq!(s.items.len(), 2);
        assert!(s.items[1].infinite && s.items[1].stack == 3);

        let path = std::env::temp_dir().join("paragon-capture-store.json");
        write(&first, &path).expect("write");
        let read = read(&path).expect("read");
        let _ = std::fs::remove_file(path);
        let saved = read.areas.iter().find(|a| a.tag == "tst100ar").unwrap().stores[0].clone();
        assert_eq!(&saved, s);

        // Loaded as level.rs places a saved store: a new id, its template's values, then the save's over them.
        let mut again = World::default();
        let area2 = again.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::adopt_party(&mut again, area2);
        let store2 = again.add(
            ObjectType::Store,
            "store_tst",
            "store_tst",
            area2,
            paragon_core::math::Vec3::from_array(saved.position),
        );
        let template = paragon_core::game::store::StoreTemplate {
            fields: paragon_core::game::store::StoreFields {
                will_not_buy: vec![5],
                ..Default::default()
            },
            items: Vec::new(),
        };
        savegame::saved_objects::apply_store(
            &mut paragon_core::scripting::delivery::functions(&mut again),
            store2,
            Some(&template),
            &saved,
        );
        let d = again.store(store2).cloned().unwrap().fields();
        assert_eq!(
            (d.markup, d.markdown, d.money, d.max_buy_price),
            (Some(150), Some(50), Some(400), Some(900))
        );
        assert_eq!(
            d.will_not_buy,
            [5, 5, 7],
            "the template's row, then the save's appended (0x007EC0B0)"
        );
        let second = capture(&again, None, &tree, &Default::default(), &|_, _| None).expect("capture");
        let s2 = &second.areas.iter().find(|a| a.tag == "tst100ar").unwrap().stores[0];
        assert_eq!(s2.items, s.items, "the stock under the same ids");
        assert_eq!((s2.markup, s2.markdown, s2.gold), (s.markup, s.markdown, s.gold));
        assert_eq!(
            s2.will_not_buy,
            [5, 5, 7],
            "each load lists the template's rows once more"
        );
    }

    /// A store of `data` in an area, captured: its record, with `slots` set as a script's `SetMaxInventorySize` would.
    fn captured_store(data: paragon_core::game::store::StoreFields, slots: Option<i32>) -> SavedStore {
        let mut world = World::default();
        let area = world.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::adopt_party(&mut world, area);
        let store = world.add(
            ObjectType::Store,
            "store_tst",
            "store_tst",
            area,
            paragon_core::math::Vec3::ZERO,
        );
        world.insert_part(store, paragon_core::game::store::Store::from_fields(&data));
        if let Some(slots) = slots {
            world.set_max_slots(store, slots);
        }
        let tree = savegame::SaveTree::default();
        let save = capture(&world, None, &tree, &Default::default(), &|_, _| None).expect("capture");
        let placed = save.areas.iter().find(|a| a.tag == "tst100ar").expect("the area");
        placed.stores[0].clone()
    }

    /// 0x007EB546 / 0x007EB566: the markdown (+0x464) is written to 16150 and the markup (+0x454) to 16151, each its own.
    #[test]
    fn store_save_to_struct_0x007eb510_writes_markdown_and_markup_apart() {
        let s = captured_store(
            paragon_core::game::store::StoreFields {
                markup: Some(130),
                markdown: Some(40),
                ..Default::default()
            },
            None,
        );
        assert_eq!((s.markdown, s.markup), (Some(40), Some(130)));
    }

    /// 0x007EB581 / 0x007EB59C: the gold (+0x474) to 16152 and the most it pays (+0x478) to 16153, as they stand: -1 too.
    #[test]
    fn store_save_to_struct_0x007eb510_writes_gold_and_max_buy_price_as_they_stand() {
        let s = captured_store(
            paragon_core::game::store::StoreFields {
                money: Some(250),
                max_buy_price: Some(-1),
                ..Default::default()
            },
            None,
        );
        assert_eq!((s.gold, s.max_buy_price), (Some(250), Some(-1)));
        let s = captured_store(
            paragon_core::game::store::StoreFields {
                money: Some(-1),
                max_buy_price: Some(75),
                ..Default::default()
            },
            None,
        );
        assert_eq!((s.gold, s.max_buy_price), (Some(-1), Some(75)));
    }

    /// 0x007EB5A1 to 0x007EB632: WillNotBuy (16154) is the list resized to its count and each row set at its index: whole,
    /// in its order; empty, empty.
    #[test]
    fn store_save_to_struct_0x007eb510_writes_will_not_buy_whole_in_order() {
        let s = captured_store(
            paragon_core::game::store::StoreFields {
                will_not_buy: vec![9, 2, 5],
                ..Default::default()
            },
            None,
        );
        assert_eq!(s.will_not_buy, [9, 2, 5]);
        assert!(s.will_only_buy.is_empty());
        let s = captured_store(paragon_core::game::store::StoreFields::default(), None);
        assert!(s.will_not_buy.is_empty());
    }

    /// 0x007EB634 to 0x007EB6C5: WillOnlyBuy (16155), +0x490, written whole and in order, apart from WillNotBuy.
    #[test]
    fn store_save_to_struct_0x007eb510_writes_will_only_buy_apart() {
        let s = captured_store(
            paragon_core::game::store::StoreFields {
                will_not_buy: vec![1],
                will_only_buy: vec![8, 3],
                ..Default::default()
            },
            None,
        );
        assert_eq!(s.will_only_buy, [8, 3]);
        assert_eq!(s.will_not_buy, [1]);
    }

    /// 0x007EB6DF: the repository's own save (`ListItemLocation::SaveItemList` 0x007CA810) writes MaxItems (16226,
    /// 0x007CA840) after the stock: -1 for a store's (`Store::ReadFields` 0x007EBDD0), a script's limit where it set one.
    #[test]
    fn store_save_to_struct_0x007eb510_writes_the_repositorys_max_items() {
        let s = captured_store(paragon_core::game::store::StoreFields::default(), None);
        assert_eq!(s.max_items, Some(-1));
        let s = captured_store(paragon_core::game::store::StoreFields::default(), Some(20));
        assert_eq!(s.max_items, Some(20));
    }

    /// An area of effect goes into the save and comes back (#322): its fields as 0x007E4C70 writes them, captured,
    /// written and read; restored under its id as its load reads it (no first heartbeat, no effect linked); the creature
    /// standing in it, whose membership no save keeps, is listed again by its next crossing with ENTER.
    #[test]
    fn an_area_of_effect_round_trips() {
        let mut world = World::default();
        let area = world.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::adopt_party(&mut world, area);
        let aoe = world.add(ObjectType::AreaOfEffect, "", "", area, Vec3::new(4.0, 5.0, 0.5).core());
        let pad = world.add(
            ObjectType::Placeable,
            "pad",
            "pad",
            area,
            Vec3::new(4.0, 5.0, 0.5).core(),
        );
        world.place_mut(aoe).unwrap().set_facing(90.0);
        world.script_state_mut(aoe).unwrap().script = "bdn200ip_floor_pad".into();
        {
            let o = world.get_mut(aoe).unwrap();
            o.tag = "AOE_PRESSURE_PLATE_SQR_DWF".into();
            world.insert_part(
                aoe,
                paragon_core::game::combat::aoe::AoeData {
                    row: 10,
                    shape: b'R',
                    width: 1.5,
                    length: 1.5,
                    radius: 1.5f32.hypot(1.5) / 2.0,
                    creator: pad,
                    flags: 1,
                    owner: pad,
                    effect: 7,
                    heartbeat_pending: false,
                    ..Default::default()
                },
            );
        }
        let tree = savegame::SaveTree::default();
        let first = capture(&world, None, &tree, &Default::default(), &|_, _| None).expect("capture");
        let placed = first.areas.iter().find(|a| a.tag == "tst100ar").expect("the area");
        assert_eq!(placed.aoe_objects.len(), 1);
        let s = &placed.aoe_objects[0];
        assert_eq!(
            (
                s.id,
                s.row,
                s.shape,
                s.creator,
                s.flags,
                s.duration_type,
                s.event_script.as_str()
            ),
            (aoe, 10, b'R', pad, 1, 3, "bdn200ip_floor_pad")
        );

        let path = std::env::temp_dir().join("paragon-capture-aoe.json");
        write(&first, &path).expect("write");
        let read = read(&path).expect("read");
        let _ = std::fs::remove_file(path);
        let saved = read.areas.iter().find(|a| a.tag == "tst100ar").unwrap().aoe_objects[0].clone();
        assert_eq!(&saved, s);

        let mut again = World::default();
        let area2 = again.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::adopt_party(&mut again, area2);
        /// The install's persistent.gda (table 96, aoe.rs's `TABLE_PERSISTENT`) as far as the load reads it: row 10's Label,
        /// the floor plate's tag (seen in the running game, aoe.rs's `AoeData::shaped`).
        struct Persistent;
        impl paragon_core::world::game::Data for Persistent {
            fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
                None
            }
            fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
                None
            }
            fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
                (table == 96 && column == "Label" && row == 10).then(|| "AOE_PRESSURE_PLATE_SQR_DWF".to_owned())
            }
        }
        let mut f = paragon_core::scripting::delivery::functions(&mut again);
        f.game.tables = Some(&Persistent);
        let id = savegame::area_overlay::restore_aoe(&mut f, area2, &saved);
        assert_eq!(id, aoe);
        let o = again.get(id).unwrap();
        let place = again.place(id).unwrap();
        let a = again.aoe(id).unwrap();
        assert_eq!(
            (
                place.area,
                place.position.to_array(),
                again.script_state(id).unwrap().script.as_str(),
                o.tag.as_str()
            ),
            (
                area2,
                [4.0, 5.0, 0.5],
                "bdn200ip_floor_pad",
                "AOE_PRESSURE_PLATE_SQR_DWF"
            )
        );
        assert!((place.facing() - 90.0).abs() < 1e-3);
        assert_eq!(
            (a.row, a.shape, a.width, a.length, a.creator, a.flags),
            (10, b'R', 1.5, 1.5, pad, 1)
        );
        assert!((a.radius - 1.5f32.hypot(1.5) / 2.0).abs() < 1e-6);
        assert!(!a.heartbeat_pending && a.effect == -1);
        let second = capture(&again, None, &tree, &Default::default(), &|_, _| None).expect("capture");
        let s2 = &second.areas.iter().find(|a| a.tag == "tst100ar").unwrap().aoe_objects[0];
        // The facing through a quaternion and back: the same to a rounding.
        let unturned = daolib_sys::save::SavedAoe {
            orientation: s.orientation,
            ..s2.clone()
        };
        assert_eq!(&unturned, s);

        // A creature on it after the load: listed again by its crossing, with ENTER queued to the area of effect.
        let c = again.add(ObjectType::Creature, "c", "c", area2, Vec3::new(4.2, 5.1, 0.5).core());
        again.store_property(c, 7, paragon_core::world::properties::PropertyValue::Current, 50.0);
        paragon_core::game::combat::aoe::creatures_moved(&mut again);
        assert!(again.creature(c).unwrap().regions.contains(&id));
        assert!(
            again
                .pending_events()
                .iter()
                .any(|(to, q)| *to == id && q.event.kind == 8 && q.event.target == c)
        );
    }

    /// An item's effect record goes into the save and comes back (#318): a stored item's visual effect, captured,
    /// written and read, restored under its id into the record and not applied; the same item restored worn outside
    /// the weapons' slots has it replayed by the on-equip (holder slot 5, 0x006C1859).
    #[test]
    fn an_items_effect_record_round_trips() {
        let mut world = World::default();
        let area = world.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::adopt_party(&mut world, area);
        let store = world.add(
            ObjectType::Store,
            "store_tst",
            "store_tst",
            area,
            Vec3::new(4.0, 5.0, 0.0).core(),
        );
        world.insert_part(store, paragon_core::game::store::Store::default());
        let mut f = paragon_core::scripting::delivery::functions(&mut world);
        let boots = paragon_core::game::items::saved::SavedItem {
            resref: "gen_im_arm_boo".into(),
            stack: 1,
            ..Default::default()
        };
        let id = paragon_core::game::items::saved::restore_item(
            &mut f.game,
            store,
            &boots,
            paragon_core::game::items::saved::Holding::Pack,
        )
        .expect("item");
        let visual = paragon_core::game::effects::EffectData {
            id: 900,
            kind: 4,
            duration_type: 3,
            creator: id,
            script: paragon_core::game::data_arrays::DataArrays::from(paragon_core::game::data_arrays::Lists {
                ints: vec![77],
                ..paragon_core::game::data_arrays::Lists::default()
            }),
            ..Default::default()
        };
        world.effects_mut(id).unwrap().with_invalid_mut().push(visual.clone());
        let tree = savegame::SaveTree::default();
        let first = capture(&world, None, &tree, &Default::default(), &|_, _| None).expect("capture");
        let saved = first.areas.iter().find(|a| a.tag == "tst100ar").unwrap().stores[0].items[0].clone();
        assert_eq!(saved.effects.len(), 1);
        assert_eq!((saved.effects[0].id, saved.effects[0].kind), (900, 4));

        let path = std::env::temp_dir().join("paragon-capture-item-effects.json");
        write(&first, &path).expect("write");
        let read = read(&path).expect("read");
        let _ = std::fs::remove_file(path);
        let saved = read.areas.iter().find(|a| a.tag == "tst100ar").unwrap().stores[0].clone();

        // Into a store: back in the record under its id, not applied.
        let mut again = World::default();
        let area2 = again.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::adopt_party(&mut again, area2);
        let store2 = again.add(
            ObjectType::Store,
            "store_tst",
            "store_tst",
            area2,
            paragon_core::math::Vec3::from_array(saved.position),
        );
        savegame::saved_objects::apply_store(
            &mut paragon_core::scripting::delivery::functions(&mut again),
            store2,
            Some(&paragon_core::game::store::StoreTemplate::default()),
            &saved,
        );
        let item = again.effects(saved.items[0].id).expect("the item under its id");
        assert_eq!(item.with_invalid().len(), 1);
        assert_eq!(
            (item.with_invalid()[0].id, item.with_invalid()[0].script.ints().to_vec()),
            (900, vec![77])
        );
        let visual_orders = |w: &mut paragon_core::world::World| -> Vec<paragon_core::game::effects::visuals::Order> {
            w.take_told::<paragon_core::game::effects::visuals::VisualOrder>()
                .into_iter()
                .filter_map(|told| match told {
                    paragon_core::game::effects::visuals::VisualOrder::Visual(order) => Some(order),
                    _ => None,
                })
                .collect()
        };
        assert!(visual_orders(&mut again).is_empty());

        // Worn in the boots' slot: the on-equip replays it.
        let hero = again.hero();
        let worn = paragon_core::game::items::saved::SavedItem {
            effects: vec![visual],
            ..boots
        };
        let mut f = paragon_core::scripting::delivery::functions(&mut again);
        let w = paragon_core::game::items::saved::restore_item(
            &mut f.game,
            hero,
            &worn,
            paragon_core::game::items::saved::Holding::Slot { slot: 6, set: 0 },
        )
        .expect("worn");
        assert_eq!(
            visual_orders(&mut again),
            [paragon_core::game::effects::visuals::Order::Show {
                holder: w,
                id: 900,
                row: 77
            }]
        );
    }

    /// The party's settings a vanilla save keeps (`CCParty::Load` 0x00637D50 reads what `WriteToSave` 0x006343A0 writes) go
    /// into a save of Paragon's own and come back: the quick bar's lock and expansion, the backpack's sort, the auto level-up
    /// default, a member's own auto level-up (2, forced, is not a bool), the stored items and which items are newly
    /// acquired. Save, JSON, load, save: the same.
    #[test]
    fn the_partys_settings_round_trip() {
        let item = |id: u32, resref: &str| paragon_core::game::items::saved::SavedItem {
            id,
            resref: resref.into(),
            stack: 1,
            ..Default::default()
        };
        let pack = |world: &mut World| {
            let party = world.party();
            let mut f = paragon_core::scripting::delivery::functions(world);
            let new = paragon_core::game::items::saved::restore_item(
                &mut f.game,
                party,
                &item(0, "gen_im_new"),
                paragon_core::game::items::saved::Holding::Pack,
            );
            let old = paragon_core::game::items::saved::restore_item(
                &mut f.game,
                party,
                &item(0, "gen_im_old"),
                paragon_core::game::items::saved::Holding::Pack,
            );
            (new.unwrap(), old.unwrap())
        };
        let mut world = World::default();
        let area = world.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::adopt_party(&mut world, area);
        let hero = world.hero();
        let (new, old) = pack(&mut world);
        world.item_mut(new).unwrap().newly_acquired = true;
        world.party_state_mut().quickbar_locked = true;
        world.party_state_mut().quickbar_expand = 94.0;
        world.party_state_mut().backpack_sort = 1;
        world.party_state_mut().auto_level_default = true;
        let stored = paragon_core::game::party::stored_items::StoredItem {
            owner: hero,
            slot: 3,
            weapon_set: 1,
        };
        world.party_state_mut().stored_items.insert(old, stored);
        world
            .interface_mut()
            .quickbars
            .insert(hero, paragon_core::gui::quickbar::Quickbar::default());
        world.interface_mut().auto_level_up.insert(hero, 2);
        let tree = savegame::SaveTree::default();
        let first = capture(&world, None, &tree, &Default::default(), &|_, _| None).expect("capture");
        assert_eq!(first.party.new_items, vec![new], "only the item marked new");
        assert_eq!(first.hero.auto_level_up, 2);

        let path = std::env::temp_dir().join("paragon-capture-party-settings.json");
        write(&first, &path).expect("write");
        let read = read(&path).expect("read");
        let _ = std::fs::remove_file(path);
        let mut again = World::default();
        let area = again.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::adopt_party(&mut again, area);
        let party = again.party();
        {
            let mut f = paragon_core::scripting::delivery::functions(&mut again);
            for (id, resref) in [(new, "gen_im_new"), (old, "gen_im_old")] {
                paragon_core::game::items::saved::restore_item(
                    &mut f.game,
                    party,
                    &item(id, resref),
                    paragon_core::game::items::saved::Holding::Pack,
                );
            }
        }
        let hero = again.hero();
        savegame::saved_objects::restore_quickbars(&mut again, hero, &read.hero);
        savegame::world_restore::restore_party_settings(&mut again, &read.party);
        let second = capture(&again, None, &tree, &Default::default(), &|_, _| None).expect("capture");
        let settings = |p: &daolib_sys::save::SavedParty| {
            (
                p.quickbar_locked,
                p.quickbar_expand,
                p.backpack_sort,
                p.auto_level_default,
                p.stored_items.clone(),
                p.new_items.clone(),
            )
        };
        assert_eq!(settings(&second.party), settings(&first.party));
        assert_eq!(second.hero.auto_level_up, 2);
    }

    fn captured(world: &World) -> Save {
        let tree = savegame::SaveTree::default();
        capture(world, None, &tree, &Default::default(), &|_, _| None).expect("capture")
    }

    /// The saved selection (0x3F8E) is the controlled creature (`GetControlledCreatureId` at 0x0063463A), not the hero.
    #[test]
    fn the_saved_selection_is_the_controlled_creature() {
        let (mut world, ids) = party_world(&[("sten", 1)]);
        paragon_core::game::party::selection::set_selection(&mut world, ids[0], false);
        assert_eq!(captured(&world).party.selected, ids[0]);
    }

    /// With none ever controlled (a party a load has just made) the saved selection is -1 (0x0063462D), never the hero in
    /// its place.
    #[test]
    fn no_controlled_creature_saves_an_invalid_selection() {
        let (mut world, _) = party_world(&[("sten", 1)]);
        paragon_core::game::party::membership::empty_for_load(&mut world);
        let saved = captured(&world);
        assert_eq!(saved.party.selected, paragon_core::scripting::value::OBJECT_INVALID);
        assert_ne!(saved.party.selected, world.hero());
    }

    /// The pool list: the active party in its order (the leader moved to its head), the hero left out, then the pool's
    /// others; none twice.
    #[test]
    fn the_pool_is_the_active_party_in_order_then_the_rest() {
        let (mut world, ids) = party_world(&[("sten", 1), ("morrigan", 2), ("wynne", 1)]);
        // The leader set, the selection left (`restore_selected` with a saved -1).
        paragon_core::game::party::selection::restore_selected(
            &mut world,
            paragon_core::scripting::value::OBJECT_INVALID,
            ids[2],
        );
        let saved = captured(&world);
        let tags: Vec<&str> = saved.party.pool.iter().map(|m| m.tag.as_str()).collect();
        assert_eq!(tags, ["wynne", "sten", "morrigan"]);
    }

    /// The leader saved (0x3F96) is the party's leader.
    #[test]
    fn the_saved_leader_is_the_partys() {
        let (mut world, ids) = party_world(&[("sten", 1), ("wynne", 1)]);
        paragon_core::game::party::selection::restore_selected(
            &mut world,
            paragon_core::scripting::value::OBJECT_INVALID,
            ids[1],
        );
        assert_eq!(captured(&world).party.leader, ids[1]);
    }

    /// The stored items (0x3FA0) in the map's key order, each with its owner, slot and weapon set.
    #[test]
    fn stored_items_are_written_in_item_order() {
        let (mut world, _) = party_world(&[]);
        let hero = world.hero();
        for (item, slot) in [(30, 3), (10, 1), (20, 2)] {
            let stored = paragon_core::game::party::stored_items::StoredItem {
                owner: hero,
                slot,
                weapon_set: 1,
            };
            world.party_state_mut().stored_items.insert(item, stored);
        }
        let saved = captured(&world);
        let got: Vec<(u32, u32, u32, u32)> = saved
            .party
            .stored_items
            .iter()
            .map(|s| (s.item, s.owner, s.slot, s.weapon_set))
            .collect();
        assert_eq!(got, [(10, hero, 1, 1), (20, hero, 2, 1), (30, hero, 3, 1)]);
    }

    /// The new-item list (0x3FA2): the backpack's flagged items, then the plot items', the unflagged left out.
    #[test]
    fn new_items_are_the_backpacks_then_the_plot_items() {
        let (mut world, _) = party_world(&[]);
        let party = world.party();
        let item = |resref: &str| paragon_core::game::items::saved::SavedItem {
            resref: resref.into(),
            stack: 1,
            ..Default::default()
        };
        let [plot, pack, old] = {
            let mut f = paragon_core::scripting::delivery::functions(&mut world);
            ["gen_im_plot", "gen_im_new", "gen_im_old"].map(|r| {
                paragon_core::game::items::saved::restore_item(
                    &mut f.game,
                    party,
                    &item(r),
                    paragon_core::game::items::saved::Holding::Pack,
                )
                .unwrap()
            })
        };
        for (id, is_plot, new) in [(plot, true, true), (pack, false, true), (old, false, false)] {
            let data = world.item_mut(id).unwrap();
            data.plot = is_plot;
            data.newly_acquired = new;
        }
        assert_eq!(captured(&world).party.new_items, vec![pack, plot]);
    }

    /// The party's settings are saved as they stand.
    #[test]
    fn the_partys_settings_are_saved_as_they_stand() {
        let (mut world, _) = party_world(&[]);
        world.interface_mut().party_picker = 1;
        world.party_state_mut().backpack_sort = 2;
        world.party_state_mut().auto_level_default = true;
        world.party_state_mut().quickbar_locked = true;
        world.party_state_mut().hold = true;
        world.party_state_mut().run = true;
        world.party_state_mut().quickbar_expand = 40.0;
        let p = captured(&world).party;
        assert_eq!(p.picker_gui_status, 1);
        assert_eq!(p.backpack_sort, 2);
        assert_eq!(p.auto_level_default, Some(true));
        assert_eq!(p.quickbar_locked, Some(true));
        assert_eq!(p.hold_positions, Some(true));
        assert_eq!(p.run_in_drive_mode, Some(true));
        assert_eq!(p.quickbar_expand, 40.0);
    }

    /// The save's journal lists (`Journal::WriteToSave` 0x006ED770): the active entries keep Updated and the offer, the
    /// completed and the third list's write neither.
    #[test]
    fn only_active_journal_entries_save_updated_and_the_offer() {
        let (mut world, _) = party_world(&[]);
        let entry = |resref: &str| paragon_core::world::plots::journal::JournalEntry {
            resref: resref.into(),
            updated: true,
            offer_id: "offer".into(),
            ..Default::default()
        };
        world.plots_mut().journal.in_progress = vec![entry("a")];
        world.plots_mut().journal.completed = vec![entry("c")];
        world.plots_mut().journal.orphans = vec![entry("b")];
        let c = captured(&world).campaign;
        assert_eq!(c.journal_active[0].updated, Some(true));
        assert_eq!(c.journal_active[0].offer_id.as_deref(), Some("offer"));
        for q in [&c.journal_completed[0], &c.journal_bare[0]] {
            assert_eq!(q.updated, None, "{}", q.resref);
            assert_eq!(q.offer_id, None, "{}", q.resref);
        }
    }

    /// The marked quest (0x407E) is its resref, "" with none marked (0x006EE264-0x006EE2CF).
    #[test]
    fn the_marked_quest_is_saved_by_resref_or_empty() {
        let (mut world, _) = party_world(&[]);
        assert_eq!(captured(&world).campaign.journal_marked, "");
        world.plots_mut().journal.active_quest = "q1".into();
        assert_eq!(captured(&world).campaign.journal_marked, "q1");
    }

    /// The story text (0x407F) is the journal's current one (+0x1A4, 0x006EE249).
    #[test]
    fn the_story_text_saved_is_the_current_one() {
        let (mut world, _) = party_world(&[]);
        world.plots_mut().journal.story_text = 4242;
        assert_eq!(captured(&world).campaign.journal_story_text, Some(4242));
    }

    /// The plot groups (0x408D) in their order, each with its resref, its two open flags and its priority, an unset one
    /// as 0xFFFF.
    #[test]
    fn the_plot_groups_are_saved_in_order_with_their_values() {
        let (mut world, _) = party_world(&[]);
        world.plots_mut().journal.groups = vec![
            paragon_core::world::plots::journal::PlotGroup {
                resref: "g2".into(),
                name: 1,
                priority: 3,
                open_in_current: false,
                open_in_completed: true,
            },
            paragon_core::world::plots::journal::PlotGroup {
                resref: "g1".into(),
                name: 2,
                priority: paragon_core::world::plots::journal::PLOT_GROUP_UNSET,
                open_in_current: true,
                open_in_completed: false,
            },
        ];
        let got: Vec<_> = captured(&world)
            .campaign
            .journal_groups
            .iter()
            .map(|g| (g.resref.clone(), g.priority, g.open_in_current, g.open_in_completed))
            .collect();
        assert_eq!(
            got,
            [
                ("g2".to_owned(), 3, false, true),
                (
                    "g1".to_owned(),
                    paragon_core::world::plots::journal::PLOT_GROUP_UNSET,
                    true,
                    false
                )
            ]
        );
    }

    /// The conversation records (0x4084) in their order, each line its speaker, line and reply.
    #[test]
    fn the_conversation_records_are_saved_in_order() {
        let (mut world, _) = party_world(&[]);
        let records = vec![vec![[7, 8, 0], [0, 9, 1]], vec![[5, 6, 0]]];
        world.plots_mut().journal.conversations = records.clone();
        assert_eq!(captured(&world).campaign.journal_conversations, records);
    }

    /// The plot destinations (0x4081, `Journal::WriteToSave` 0x006EDD56 to 0x006EDEE6): each tag of the journal's map in the
    /// map's order (0x4082), with its GUIDs in theirs (0x4083).
    #[test]
    fn the_plot_destinations_are_saved_in_the_maps_order_with_their_guids() {
        let (mut world, _) = party_world(&[]);
        let destinations = vec![
            ("alpha".to_owned(), vec!["g2".to_owned(), "g1".to_owned()]),
            ("beta".to_owned(), vec!["g3".to_owned()]),
        ];
        world.plots_mut().journal.destinations = destinations.clone();
        assert_eq!(captured(&world).campaign.plot_destinations, destinations);
    }

    /// Each approval record: the follower's id, its approval and its description.
    #[test]
    fn approval_records_keep_id_value_and_description() {
        let (mut world, ids) = party_world(&[("sten", 2)]);
        paragon_core::game::party::approval::restore_approval(
            &mut world,
            &[paragon_core::game::party::approval::ApprovalRecord {
                follower: ids[0],
                approval: -12,
                description: Some(371),
            }],
        );
        let p = captured(&world).party;
        assert!(p.approval.contains(&(ids[0] as i32, -12)));
        assert!(p.approval_desc.contains(&(ids[0] as i32, 371)));
    }

    /// Fixture: how long after the world's time the door's destroy is due (milliseconds).
    const DESTROY_AFTER_MS: i32 = 1_500;

    /// A pending destroy (`DestroyObject`'s plain event 0xB) is in the save's event queue and comes back: on its object, or,
    /// for an object placed only after the load (an area's, under its saved id), on that object once it is added, and it
    /// stays in a save made before then.
    #[test]
    fn a_pending_destroy_survives_a_save() {
        let mut world = World::default();
        world.set_clocks(450_280, 5_610_030, 10.0);
        world.clock_mut().now = 50.0;
        let area = world.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::adopt_party(&mut world, area);
        let door = world.add(
            ObjectType::Placeable,
            "door",
            "door",
            area,
            Vec3::new(1.0, 2.0, 0.0).core(),
        );
        paragon_core::world::destroy::queue(&mut world, door, DESTROY_AFTER_MS);
        let tree = savegame::SaveTree::default();
        let first = capture(&world, None, &tree, &Default::default(), &|_, _| None).expect("capture");
        let destroy = first
            .events
            .iter()
            .find(|e| e.target == door)
            .expect("the door's destroy");
        assert_eq!(
            (destroy.id, destroy.script.is_none()),
            (paragon_core::world::destroy::DESTROY_EVENT, true)
        );

        // A world without the door yet, as a load is before its area's objects are placed.
        let mut again = World::default();
        again.clock_mut().now = 900.0;
        again.set_clocks(first.world_timer.0, first.world_timer.1, 10.0);
        let area = again.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::adopt_party(&mut again, area);
        savegame::world_restore::restore_events(&mut again, &first);
        let kept = capture(&again, None, &tree, &Default::default(), &|_, _| None).expect("capture");
        assert!(
            kept.events
                .iter()
                .any(|e| e.target == door && e.id == paragon_core::world::destroy::DESTROY_EVENT)
        );
        let placed = again.add_as(
            Some(door),
            ObjectType::Placeable,
            "door",
            "door",
            area,
            Vec3::new(1.0, 2.0, 0.0).core(),
        );
        assert_eq!(
            paragon_core::world::destroy::due_at(&again, placed),
            Some(again.world_ms() + i64::from(DESTROY_AFTER_MS)),
            "due as far on as it was"
        );
        again.clock_mut().now = 902.0;
        assert!(again.next_due().is_none(), "the destroy runs no script");
        assert!(again.get(door).is_none());
    }

    /// A world at a timer with nothing queued.
    fn event_world() -> World {
        let mut w = World::default();
        w.clock_mut().now = 50.0;
        w.set_clocks(450_162, 2_000_000, 0.0);
        w
    }

    /// An event with data a save would hold: `kind` from `creator` to `to`, due in 2 s, one of each array.
    fn data_event(w: &World, kind: i32, creator: u32, to: u32) -> paragon_core::scripting::events::Queued {
        let mut event = paragon_core::scripting::events::EventData::new(kind);
        event.creator = creator;
        event.target = to;
        event.data.set_ints(vec![3]);
        event.data.set_floats(vec![1.0, 2.0, 3.0]);
        event.data.set_objects(vec![42]);
        event.data.set_strings(vec!["s".into()]);
        paragon_core::scripting::events::Queued {
            at: w.world_ms() + 2_000,
            event,
            script: Some("gen00pt_test".into()),
        }
    }

    /// A script event (type 10) is written with its data (`CAIEvent::WriteToSave` 0x0079BF10: case 10 jumps to
    /// `WriteToSaveWithData` 0x0079BED0): its script record carries the event's kind, creator, target, script and arrays.
    #[test]
    fn write_to_save_0x0079bf10_a_script_event_is_written_with_its_data() {
        let mut w = event_world();
        let q = data_event(&w, 81, 7, 9);
        w.queue_restored(9, q);
        let written = events_of(&w);
        assert_eq!(written.len(), 1);
        let e = &written[0];
        assert_eq!(
            (e.id, e.target),
            (paragon_core::world::state::ai_master::SCRIPT_EVENT, 9)
        );
        let s = e.script.as_ref().expect("written with its data");
        assert_eq!(
            (s.kind, s.creator, s.target, s.script.as_str()),
            (81, 7, 9, "gen00pt_test")
        );
        assert_eq!(s.data.ints, vec![3]);
        assert_eq!(s.data.floats, vec![1.0, 2.0, 3.0]);
        assert_eq!(s.data.objects, vec![42]);
        assert_eq!(s.data.strings, vec!["s".to_owned()]);
    }

    /// An engine event 24 (0x18) takes the same case as 10 (0x0079BF22 -> 0x0079BF2E): written with its data, its floats
    /// and objects included.
    #[test]
    fn write_to_save_0x0079bf10_event_24_is_written_with_its_data() {
        let mut w = event_world();
        let q = data_event(&w, 1001, 7, 9);
        w.restore_location_event(9, q);
        let written = events_of(&w);
        assert_eq!(written.len(), 1);
        let s = written[0].script.as_ref().expect("written with its data");
        assert_eq!((s.kind, s.creator, s.target), (1001, 7, 9));
        assert_eq!(s.data.floats, vec![1.0, 2.0, 3.0]);
        assert_eq!(s.data.objects, vec![42]);
    }

    /// Every other type takes the default case (0x0079BF19 / 0x0079BF29, `WriteBaseToSave` 0x0079BE40): its base fields
    /// alone, no data record. The pending destroy (0xB) and the item's use (0x10) among them.
    #[test]
    fn write_to_save_0x0079bf10_any_other_type_is_written_without_data() {
        let mut w = event_world();
        let at = w.world_ms() + 2_000;
        assert!(w.restore_plain_event(paragon_core::world::destroy::DESTROY_EVENT, 7, 9, at));
        // 0x10: the item's use of its stack (`CCItem::EventHandler` 0x00753B10).
        assert!(w.restore_plain_event(0x10, 11, 12, at));
        let written = events_of(&w);
        assert_eq!(written.len(), 2);
        assert_eq!(
            (written[0].id, written[0].caller, written[0].target),
            (paragon_core::world::destroy::DESTROY_EVENT, 7, 9)
        );
        assert_eq!((written[1].id, written[1].caller, written[1].target), (0x10, 11, 12));
        assert!(written.iter().all(|e| e.script.is_none()), "base fields only");
    }

    /// Event 24 is written under its own id (the type at +0x14 is not changed before the write), not as a script event's 10,
    /// beside a script event that keeps 10.
    #[test]
    fn write_to_save_0x0079bf10_event_24_keeps_its_own_id() {
        let mut w = event_world();
        let script = data_event(&w, 81, 7, 9);
        w.queue_restored(9, script);
        let location = data_event(&w, 1001, 7, 9);
        w.restore_location_event(9, location);
        let ids: Vec<i32> = events_of(&w).iter().map(|e| e.id).collect();
        assert_eq!(
            ids,
            vec![
                paragon_core::world::state::ai_master::SCRIPT_EVENT,
                paragon_core::world::state::ai_master::LOCATION_EVENT
            ]
        );
    }
}
