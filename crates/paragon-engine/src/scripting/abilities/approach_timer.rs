//! Tick a creature’s approach countdown at its turn.

use crate::scripting::performer::Performer;
use bevy::prelude::*;

/// The approach's countdown of the creature whose turn it is (`CCCreature::TickApproachTimer` 0x006A2D10), run in the
/// host's part of its statue block ([`crate::scripting::world_pass::CreatureStatue`]): its one caller is the statue block of
/// `CCCreature::Update` (0x006BE7F5, after the threat table), so it ticks by the update's own milliseconds every turn
/// the block is reached, whatever the command is doing, and an approach armed in the turn's command step first ticks in
/// the next turn's. The countdown is the creature's (+0xCEC); here it is kept by the step that armed it: a walk's on
/// the performer, an attack's or a use's approach with its step on the list.
pub(in crate::scripting) fn tick_approach(
    time: Res<Time>,
    pass: Res<crate::scripting::world_pass::PassCreature>,
    slice: Res<paragon_core::ai::ai_slice::SliceState>,
    drawings: Query<&crate::scripting::Draws>,
    ids: Query<&paragon_core::world::state::object_table::ObjectId>,
    mut orders: Query<&mut paragon_core::game::commands::queue::Orders>,
    mut performers: Query<&mut Performer>,
) {
    let Some(entity) = pass.entity else { return };
    let Ok(draws) = drawings.get(entity) else { return };
    let Ok(object) = ids.get(draws.0) else { return };
    let frame_ms = time.delta_secs() * paragon_core::ai::ai_slice::MS_PER_SECOND;
    let update_ms = slice.update_ms(object.0, frame_ms);
    if let Ok(mut orders) = orders.get_mut(draws.0) {
        orders.sub_actions.tick_approach(update_ms);
    }
    if let Ok(mut performer) = performers.get_mut(entity) {
        performer.carrying.tick_approach(update_ms);
    }
}
