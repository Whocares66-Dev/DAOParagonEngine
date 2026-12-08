use super::{Dispatched, Scripts, dispatch};
use crate::game::commands::script_commands;
use crate::game::effects::suspend;
use crate::game::party::membership;
use crate::game::party::selection;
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

/// The party leaves its area for another: `CCArea::RemoveObject` (0x0068B050) queues `EVENT_TYPE_EXIT` (9) to the area
/// left, the creature its creator, for the controlled creature and it alone (its id against `[[app+0xD0]+0x5C]`'s,
/// 0x0069D2E0 at 0x0068B0F7..0x0068B115: the field `GetControlledCreatureId` 0x005D5CA0 reads, `party::controlled`; not
/// the hero, party+0x1F8), through the area's disabled-set gate (0x006800F0, `deliver`'s `gated`). Both kinds of
/// transition reach it:
/// - to another area list: the swap's first step (`GameModeLoading` state 4's 0x006C8800, state 1) takes each creature
///   of the party out of its area (0x006C8720, slot 0xFC), and its `AIMaster::Update` delivers the EXIT before the area
///   is saved;
/// - within the list (state 5's 0x006C8420, step 0xD): the arrival (0x006C73C0) adds each party creature to the new
///   area through slot 0xF8 (`CCCreature` 0x006B6BC0 -> `CCObject::SetLocation` 0x00696F90), which, the creature's area
///   being another, first takes it out of it through slot 0xFC (`CCCreature::RemoveFromArea` 0x006B6E60 ->
///   `CCObject::RemoveFromArea` 0x00697060 -> 0x0068B050), and then adds it (`CCArea::AddObject` 0x0068BF90, which
///   queues ENTER (8) to the new area the same way): EXIT then ENTER.
///
/// Paragon lets the area left go as it writes it (`savegame::leave_areas`), where the engine keeps an area of the list
/// in memory, so the EXIT is delivered here, before that, in both cases. The camp's script (`cam000ar_all_camps`)
/// clears `MAIN_PLOT_GENERIC_PARTY_AT_CAMP` on it, the flag its ENTER set; the party's other creatures are told of
/// nothing. Read 2026-10-25 in the GOG exe; the flag's clearing seen in Eluvian (camp, world map, forest).
pub fn controlled_exits_area(world: &mut World, scripts: &mut dyn Scripts, data: Option<&dyn Data>) -> Dispatched {
    let cleared = party_leaves_area(world);
    if !queue_controlled_exit(world) && !cleared {
        return Dispatched::default();
    }
    dispatch(world, scripts, data)
}

/// `GameModeLoading::RemovePartyFromArea` (0x006C8720): each creature of the party pool (party+0x244, walked in its
/// order at 0x006C8794; the hero, always in it, and the members not in the active party too: `PlaceParty` 0x006C73C0
/// walks the same list on the other path) taken out of its area (slot 0xFC, `CCCreature::RemoveFromArea` 0x006B6E60, at
/// 0x006C87CD): for one in an area (its slot 0xA0), `ForScript_ClearAllCommands(1, 0)` before the area's remove, so a
/// transition's use, or any order under way, ends with the area left (#299: the use of the fort's stairs stood as the
/// hero's command on the floor above). Nothing where the client has no party (`GetParty` 0x005D57C0, the JZ at
/// 0x006C8752). Whether anything was cleared.
fn party_leaves_area(world: &mut World) -> bool {
    if membership::get_party(world).is_none() {
        return false;
    }
    let mut cleared = false;
    for o in membership::pool(world) {
        cleared |= world.with_installed_tables(|f| {
            // `CCCreature::RemoveFromArea` (0x006B6E60, slot 0xFC, from 0x006C8720) up to the items' effects: the
            // barks, the path, the commands, the areas of effect.
            let cleared = script_commands::remove_from_area(&mut f.game, o);
            // Then the equipped items' effects taken off inside the same call, whether or not it was in an area
            // (`SetEquippedItemsEffectsActive(false)`, the CALL at 0x006B6F44, after the physics controller's
            // destruction).
            suspend::set_equipped_items_effects_active(&mut f.game, o, false);
            cleared
        });
    }
    cleared
}

/// `controlled_exits_area`'s EXIT: the area the controlled creature is in hears it ([`World::area_hears_exit`]); false
/// where nobody is controlled (0x0069D2E0 null) or the controlled creature is in no area (0x00697060 tests
/// `CCObject::Area` first).
pub(super) fn queue_controlled_exit(world: &mut World) -> bool {
    let controlled = selection::controlled(world.party_state());
    let Some(area) = world.place(controlled).map(|c| c.area) else {
        return false;
    };
    world.area_hears_exit(controlled, area)
}
