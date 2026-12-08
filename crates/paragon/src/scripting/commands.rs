//! Each creature's current command carried out on its entity, step by step (`carry_out`, over core's
//! `paragon_core::game::carry_out::step_commands`, whose rule it is: moves, turns, waits, a conversation begun, a
//! placeable used, a command a load put back resumed, a deathblow begun); and the creature's combat or exploring stance
//! and its being drawn as active.

mod movement;
mod stance;
mod step;
mod visibility;

#[cfg(test)]
mod tests;

pub(crate) use movement::{ClientFrame, carry_out_frame};
pub(super) use movement::{clear_paths, hard_stops, setup_movement_paths, test_move};
pub(super) use stance::{StanceFrame, stance};
pub(crate) use step::{StepFrame, StepOutput, carry_out};
pub(crate) use visibility::{active_wanted, show_active};

use paragon_core::game::commands::CommandData;

/// The sub-actions a save takes of an object's command under way where the list alone does not say them: an
/// ExecuteEffect's pose, made of the effect shown (`executing_effect_subactions`); every other command's are its
/// list's.
pub(crate) fn live_of(
    world: &bevy::ecs::world::World,
) -> impl Fn(u32, &CommandData) -> Option<Vec<paragon_core::game::commands::Subaction>> + '_ {
    let script = world
        .contains_resource::<paragon_core::world::state::object_table::Objects>()
        .then(|| paragon_core::world::World::from_ecs(world));
    move |object, command| {
        if command.kind != paragon_core::game::commands::EXECUTE_EFFECT {
            return None;
        }
        paragon_core::game::effects::animation::executing_effect_subactions(script?, object) // 0x00743C70, the save's write of the sub-action
    }
}
