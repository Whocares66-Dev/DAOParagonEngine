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
pub(super) use stance::{StanceFrame, apply_stance_system, stance, sync_stances};
pub(crate) use step::carry_out;
pub(crate) use visibility::{active_wanted, show_active};

pub(crate) use paragon_data::save::savecommand::live_of;
