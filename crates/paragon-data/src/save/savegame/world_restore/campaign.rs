use crate::save::savegame::saved_objects::set_vars;
use paragon_core::gui::Interface;
use paragon_core::world::plots::saves::read_journal_from_save;
use paragon_core::world::state::{death_effect::Deaths, timer::WorldClock};
use paragon_core::world::{World, plots::Plots};
use paragon_formats::save::{NO_STRREF, Save, SavedQuest};

/// The save's version struct carries the cheat flag (16007), which SetCheatUsedFlag (0x00643570) sets.
pub(super) fn restore_cheat(interface: &mut Interface, save: &Save) {
    interface.cheat_used = save.version.cheat_used;
}

/// The corpse decay's total time as the save kept it (SavegameCreatureTimeBeforeDecay, ms; what script command 702
/// set); a save with none, or with the field unset, sets the default 60000 over whatever was there
/// (`CCModule::ReadFromSave` 0x005FF8B0).
pub(super) fn restore_decay(deaths: &mut Deaths, save: &Save) {
    deaths.decay.total_ms = save
        .campaign
        .creature_time_before_decay
        .map_or(paragon_core::game::combat::decay::TOTAL_MS, f64::from);
}

/// Step 7: set the host clocks and restore the module's saved id.
pub(super) fn prepare_module(world: &mut World, save: &Save, clocks: (f64, Option<f64>)) {
    let (now, frame_clock) = clocks;
    let mut clock = world.ecs_mut().resource_mut::<WorldClock>();
    clock.now = now;
    if let Some(total) = frame_clock {
        clock.set_frame_clock(total);
    }
    // GOG registers the module and maps before creating the party and hero. The new-game
    // objects already present here must not block those ids (ApplyLoadedMaps 0x00701120).
    world.unregister_world_map_objects();
    let claimed = |id| {
        save.campaign.id == id
            || save
                .campaign
                .world_map_maps
                .iter()
                .any(|m| m.id == Some(id) || m.pin_ids.contains(&Some(id)))
    };
    if claimed(world.party()) || claimed(world.hero()) {
        // Either placeholder can occupy the other's destination.
        for _ in 0..2 {
            if let Some(party) = &save.party {
                world.rekey(world.party(), party.id);
            }
            if let Some(hero) = save.hero.as_ref().and_then(|h| h.id) {
                world.rekey(world.hero(), hero);
            }
        }
    }
    world.restore_module_id(save.campaign.id);
}

/// Step 5, the file parsed: the world timer (`WorldTimer::Load` 0x00A36010) with the time played (which the hero's
/// read, step 0xB, takes from the same save; nothing reads it between), the id pools, the effect counter and the
/// version struct's cheat flag. Restore the story before the module runs scripts.
pub(super) fn read_counters(world: &mut World, save: &Save) {
    world.set_clocks(save.world_timer.0, save.world_timer.1, f64::from(save.seconds_played));
    // Each pool the save holds is put back into the pool its number picks (`WorldDatabase::ReadFromSave` 0x004D5D00,
    // the pool 0, 1 or 2 chosen at 0x004D5D88, 0x004D5D91 and 0x004D5DA0). A save without the list (a Paragon save from
    // before it was kept) has only pool 0's last id.
    if save.id_pools.is_empty() {
        world.number_from(save.last_object_id() + 1); // IdPool::Load, CALL 0x004D5DA8
    }
    for &(group, last_id) in &save.id_pools {
        world.load_id_pool(group, last_id); // ReadFromSave, CALL 0x006C7971 in the load
    }
    // The effect counter (SavegameEffectStartingID 16626), so new effects number on from the restored ones.
    paragon_core::game::effects::restore_effect_counter(world, save.next_effect_id_or_default());
    let interface = world.interface_mut();
    restore_cheat(interface, save);
    // ParseData (0x006488A0) supplies the tree that LogStoryEvent (0x00643BF0)
    // appends to, including events logged by scripts during the load itself.
    interface.story_so_far = save.story.clone().unwrap_or_default();
}

/// Step 8, `CCModule::Load` (0x00605430) through `CCModule::ReadFromSave` (0x005FF8B0): the module's variables, the
/// groups' hostility, the journal, the world map, the corpses' decay and the plot actions.
pub(super) fn read_module_state(world: &mut World, data: &dyn paragon_core::world::game::Data, save: &Save) {
    let module = world.module();
    if let Some(m) = world.script_state_mut(module) {
        set_vars(&mut m.locals, &save.campaign.vars);
    }
    // Which groups are hostile to which (`GroupHostility::Load` 0x0064C310), read after the variables and before the
    // journal (`CCModule::ReadFromSave` 0x005FF8B0): the table is cleared and made of the saved rows only where the
    // save has the list (`GetStructListField` 0x4042 gives a block); a save without it keeps the module's own rows.
    if let Some(groups) = &save.campaign.groups {
        world.restore_hostility(groups);
    }
    // The journal, and the plot actions' states and counts. Every saved quest is filed as the save lists it, its
    // Updated false where the save lacks the field (`Journal::ReadFromSave` 0x006F7290: `bool updated = false`, read
    // only where `HasField(0x409C)`); the read tests no plot's flags.
    let entry = |q: &SavedQuest| paragon_core::world::plots::journal::JournalEntry {
        resref: q.resref.clone(),
        parent: q.parent.clone(),
        group: q.group.clone(),
        completed: q.completed,
        title: q.title.filter(|&s| s != NO_STRREF),
        text: q.text.filter(|&s| s != NO_STRREF),
        updated: q.updated,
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
        story_text: save
            .campaign
            .journal_story_text
            .filter(|&s| s != NO_STRREF)
            .unwrap_or(u32::MAX),
        active_quest: save.campaign.journal_marked.clone(),
    };
    {
        let mut f = paragon_core::scripting::delivery::functions(world);
        f.game.tables = data;
        read_journal_from_save(&mut f.game, journal);
    }
    // The world map's struct (`WorldMap::ReadFromSave` 0x00701250, called by `CCModule::ReadFromSave` 0x005FF8B0 at
    // 0x005FFB01), then `ApplyLoadedMaps`' setting of the maps again.
    let mut map = crate::world_maps::saved_world_map(&save.campaign);
    // MapLocation::LoadFromSave (0x007F7090) tests LocString::GetText (0x004D1EB0)
    // before replacing the resource name. Preserve the id for future language changes.
    for pin in map.maps.iter_mut().flat_map(|m| &mut m.pins) {
        if let Some(name) = &pin.name
            && name.get_text(|id| data.string(id as i32)).is_empty()
        {
            pin.name = None;
        }
    }
    world.read_world_map_from_save(&map);
    restore_decay(&mut world.ecs_mut().resource_mut::<Deaths>(), save);
    // The plot actions' load (`ArmyControl::ReadFromSave` 0x006FDCF0) over the action list the control was made with
    // (`LoadArmyInfosFromGda` 0x006FDA30), so a saved action the list lacks is passed by and SetPlotActionSet builds
    // the shown list at once.
    let actions = &mut world.ecs_mut().resource_mut::<Plots>().into_inner().actions;
    actions.load_army_infos_from_gda(data);
    actions.army_control_read_from_save(
        &save.campaign.plot_actions,
        save.campaign.plot_actions_enabled,
        save.campaign.plot_actions_set,
    ); // CALL 0x005FF8B0 -> 0x006FDCF0
}
