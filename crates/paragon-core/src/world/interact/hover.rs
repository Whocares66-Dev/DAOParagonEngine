use super::can_glow;
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

/// `GameModeExplore::UpdateHoverObject` (0x0070D170), from the explore (and combat) mode's update: the hover object
/// after it, [`super::set_mouse_over`]'s `hovered`, for `hover` the hover object before it (the attribute `SetHoverObject`
/// 0x0070C040 keeps), `cursor` the object under the cursor (the mode's +0xCC) and `over_gui` the interface's slot 0x11C
/// (the pointer over it).
///
/// While a target is selected (`g_selectedTarget` 0x00C06794 not -1, `selected`) it returns at once (0x0070D17A) and
/// the hover stays as it was: the selected target as `SelectTarget` (0x0070D154) set it, or none once the mode's leave
/// (0x007115A8) has cleared it, the leave not clearing the selected target. Else `SetHoverObject` is handed, where the
/// cursor object is a creature (`GetCreatureById` 0x005D58C0) and the pointer is not over the interface: the creature
/// when its shown-in-room byte (+0x23C,
/// [`ModelState::shown_in_room`](crate::world::state::object::model_state::ModelState::shown_in_room)) is set, its
/// +0x70 holder's slot 0x6C (`CCObject::IsActive` 0x00699FA0,
/// [`Activity::is_active`](crate::world::state::activity::Activity::is_active)) answers true, and it is alive (slot
/// 0x1D0, `IsDead`) or has a lootable body bag (`HasLootableBodyBag` 0x006AB100,
/// [`crate::game::items::loot::lootable_body_bag`]); else none (0x0070D29A), the placeable test not reached. Its
/// interactive byte (+0x42C) is not asked. Where it is no creature, or the pointer is over the interface: a placeable
/// (`GetPlaceableById` 0x005D5B40) with the pointer not over the interface, +0x23C set, active, and its interactive
/// byte (+0x42C, [`interactive`]) set, as [`can_glow`]; else none.
///
/// The creature's two tests are asked a second time at 0x0070D209 to choose between its own id (+0x4, 0x0070D224) for a
/// corpse with a bag and the cursor id (0x0070D238): the creature was found by the cursor id, so both are the one id.
pub fn update_hover_object(
    world: &World,
    data: Option<&dyn Data>,
    selected: Option<u32>,
    hover: Option<u32>,
    cursor: Option<u32>,
    over_gui: bool,
) -> Option<u32> {
    if selected.is_some() {
        return hover;
    }
    let id = cursor?;
    let o = world.get(id)?;
    let shown_in_room = world.model_state(id)?.shown_in_room;
    if over_gui {
        return None;
    }
    match o.kind {
        ObjectType::Creature => (shown_in_room
            && world
                .activity(id)
                .is_some_and(crate::world::state::activity::Activity::is_active)
            && (!world.creature_dead(id)
                || crate::game::items::loot::lootable_body_bag(world, data.unwrap_or(&crate::game::NoTables), id)
                    .is_some()))
        .then_some(id),
        ObjectType::Placeable => can_glow(world, id, shown_in_room).then_some(id),
        _ => None,
    }
}
