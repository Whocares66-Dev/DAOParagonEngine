//! `Commands::EndShared`'s movement and animation half (0x00746900), applied to the creatures' components: the rules are
//! `paragon_core::game::end_shared`'s, the script world records what each command's end asks (`World::command_ends`), and this
//! system, run after the commands and before the movement controller, writes it back.
//!
//! - A move that did not succeed first drops its walk (`Commands::MoveToLocationEnd` 0x00746D60, `CCCreature::DropWalk`
//!   0x006A2A20), so the stop after finds the state 0 and asks no stop clip; a turn's end (`Commands::TurnEnd`
//!   0x00746E10) first zeroes the desired facing and sets the state 0 (`paragon_core::game::end_shared::end_controller`).
//! - The walker is stopped unless the keys drive it (`RequestStop` 0x00A63AC0 through [`Walker::stop`]), its move target dropped in
//!   the same branch (the inline `ClearMoveTarget` stores, 0x00746A0C-0x00746A4C); `SelectPrimaryPath` (0x00A632C0) always, which
//!   is nothing here: a walker has one path.
//!
//! The root motion's flags are cleared by core where the end runs (the record is the creature's,
//! `CreatureData::root_motion`).

use crate::scripting::{ScriptObject, ScriptWorld};
use crate::world::level::hero::Walker;
use bevy::prelude::*;

/// One creature's pending command ends applied (`EndShared` 0x00746900): the walker stopped unless driven, its move target
/// dropped. The commands' system calls it right after `start_next` and before the next
/// command's start is carried out, as the exe ends a command before the next begins; the system below takes the rest.
pub(crate) fn apply_ends_of(world: &mut paragon_core::world::World, object: u32, walker: &mut Walker) {
    if !world.command_ends.iter().any(|e| e.object == object) {
        return;
    }
    let turn = world.command_ends.iter().any(|e| e.object == object && e.turn_end);
    let drop_walk = world.command_ends.iter().any(|e| e.object == object && e.drop_walk);
    world.command_ends.retain(|e| e.object != object);
    paragon_core::game::end_shared::end_controller(&mut walker.controller, drop_walk, turn);
}

pub(crate) fn apply_command_ends(mut world: ResMut<ScriptWorld>, mut creatures: Query<(&ScriptObject, &mut Walker)>) {
    if world.0.command_ends.is_empty() {
        return;
    }
    let ends = std::mem::take(&mut world.bypass_change_detection().0.command_ends);
    for (object, mut walker) in &mut creatures {
        if ends.iter().any(|e| e.object == object.0) {
            let turn = ends.iter().any(|e| e.object == object.0 && e.turn_end);
            let drop_walk = ends.iter().any(|e| e.object == object.0 && e.drop_walk);
            paragon_core::game::end_shared::end_controller(&mut walker.controller, drop_walk, turn);
        }
    }
}
