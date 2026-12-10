use crate::save::savegame::saved_objects::set_vars;
use bevy::prelude::*;
use paragon_assets::save::Save;
use paragon_core::gui::Interface;
use paragon_core::world::plots::saves::read_journal_from_save;
use paragon_core::world::state::{death_effect::Deaths, timer::WorldClock};
use paragon_core::world::{World, plots::Plots};

/// The save's version struct carries the cheat flag (16007), which SetCheatUsedFlag (0x00643570) sets.
pub(super) fn restore_cheat(interface: &mut Interface, save: &Save) {
    interface.cheat_used = save.cheat_used;
}

/// The corpse decay's total time as the save kept it (SavegameCreatureTimeBeforeDecay, ms; what script command 702
/// set); a save with none leaves the world's default.
pub(super) fn restore_decay(mut deaths: Mut<Deaths>, save: &Save) {
    if let Some(ms) = save.campaign.creature_time_before_decay {
        deaths.decay.total_ms = f64::from(ms);
    }
}

/// Step 7: the module made (`CCModule::CCModule` 0x00604410, the load request's module name into +0x230 at 0x006046DA)
/// under its saved id, as a new game makes it, so the campaign world carries the same name.
pub(super) fn module_made(
    game: &std::path::Path,
    install: &paragon_assets::Index,
    save: &Save,
    clocks: (f64, Option<f64>),
    profile: &std::path::Path,
) -> World {
    let mut world = crate::scripting::world_of_campaign_with_profile(game, install, profile);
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
pub(super) fn read_counters(world: &mut World, save: &Save) {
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
pub(super) fn read_module_state(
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
        read_journal_from_save(&mut f.game, journal);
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
