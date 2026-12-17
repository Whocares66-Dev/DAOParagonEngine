use super::{Dispatched, Scripts, dispatch};
use crate::game::commands::script_commands;
use crate::game::party::membership;
use crate::world::World;
use crate::world::game::Data;

/// The head of an object's step (`CCObject::StepCommands` 0x0073D320, the last call of `CCCreature::Update` at
/// 0x006BE958; `AIMaster::UpdateObjects` 0x0064B010 runs the steps after the drain, 0x0064AF00): a current command
/// whose sub-actions a past step finished (`World::complete` with success) and that nothing has cleared since is ended
/// with `ClearCurrentCommand(1, 1, 1, 0)` (0x0073D377): COMMAND_SUCCESSFUL, and, immediate, its COMMAND_COMPLETE run on
/// the object's script inside the end (0x00743DD0: `RunEventScript` 0x00698960 where the end's +0x4C is 1;
/// [`World::deliver_now`]), so what the handler queues is started by the same step (`StartNextCommand` 0x0073C7D0
/// follows the end, 0x0073D38B; here the host's runner, later in the frame). An object of no step (inactive, a held
/// update) keeps its command (`World::take_finished`). One object's head, at its turn in the world pass (the levels 4
/// to 0): the objects after it in the pass see what its COMMAND_COMPLETE did. The end's work is over `tables`.
pub fn end_finished_command(world: &mut World, tables: &dyn Data, id: u32) {
    let Some(command) = world.take_finished(id) else {
        return;
    };
    world.finish_command_owned(tables, id, command, crate::game::commands::SUCCESSFUL, true);
}

/// [`end_finished_command`] for every object in the pass's order so far, then the rest by id: what a test runs in place
/// of the whole loop ([`crate::world_update`]).
#[cfg(test)]
pub(crate) fn end_finished_commands(world: &mut World, tables: &dyn Data) {
    for id in world.update_order() {
        end_finished_command(world, tables, id);
    }
}

/// The area list swap's first step (`GameModeLoading::UpdateAreaListSwap` 0x006C8800, its `ListSwapPrepare`): the party
/// is taken out of its area (`RemovePartyFromArea` 0x006C8720, [`party_leaves_area`]) and the AI events are drained at
/// once (`AIMaster::Update(0)`, the call after it), so the area left hears the controlled creature's EXIT before it is
/// written to the save and let go. The camp's script (`cam000ar_all_camps`) clears `MAIN_PLOT_GENERIC_PARTY_AT_CAMP`
/// on it, the flag its ENTER set (#292).
///
/// Only the swap calls it. A transition within the list (`UpdateLightLoading` 0x006C8420) has no such step: there the
/// party leaves inside its placement (`PlaceParty` 0x006C73C0, each creature's `SetLocation` taking it out of the area
/// it is in first, [`crate::world::transition::place_party`]), after the world's reset, and nothing is drained until
/// the area's load steps.
pub fn controlled_exits_area(world: &mut World, scripts: &mut dyn Scripts, data: &dyn Data) -> Dispatched {
    if !party_leaves_area(world) {
        return Dispatched::default();
    }
    dispatch(world, scripts, data)
}

/// `GameModeLoading::RemovePartyFromArea` (0x006C8720): each creature of the party pool (party+0x244, walked in its
/// order at 0x006C8794; the hero, always in it, and the members not in the active party too: `PlaceParty` 0x006C73C0
/// walks the same list on the other path) taken out of its area by its slot 0xFC (`CCCreature::RemoveFromArea`
/// 0x006B6E60, at 0x006C87CD; [`script_commands::creature_remove_from_area`]): for one in an area,
/// `ForScript_ClearAllCommands(1, 0)` before the area's remove, so a transition's use, or any order under way, ends
/// with the area left (#299: the use of the fort's stairs stood as the hero's command on the floor above); the
/// controlled creature's EXIT queued to the area (`CCArea::RemoveObject` 0x0068B050, for it alone: its id against
/// `GetControlledCreature`'s, 0x0068B115; through the area's disabled-set gate); each in no area after. Nothing where
/// the client has no party (`GetParty` 0x005D57C0, the JZ at 0x006C8752). Whether anything was cleared or queued.
fn party_leaves_area(world: &mut World) -> bool {
    if membership::get_party(world).is_none() {
        return false;
    }
    let before = world.queue_len();
    let mut cleared = false;
    for o in membership::pool(world) {
        cleared |= world.with_installed_tables(|f| script_commands::creature_remove_from_area(f, o));
    }
    cleared || world.queue_len() != before
}
