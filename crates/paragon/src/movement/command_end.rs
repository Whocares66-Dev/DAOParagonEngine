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
//! - The root motion's three ease flags are cleared (`animation +0xE8..+0xEA`), the clip it holds kept; an attack's end
//!   (`AttackEnd` 0x00746B30, `ClearRootMotionFlags` 0x006A3CD0) zeroes its end time (+0xE4) with them.
//! - `RootMotion::Reset` (0x00A65CF0) for SETPOSITION's safe branch (0x00655671): the clip let go.

use crate::creature::root_motion::RootMotion;
use crate::scripting::{ScriptObject, ScriptWorld};
use crate::world::level::hero::Walker;
use bevy::prelude::*;

/// One creature's pending command ends applied (`EndShared` 0x00746900): the walker stopped unless driven, its move target
/// dropped, the root motion's ease flags cleared. The commands' system calls it right after `start_next` and before the next
/// command's start is carried out, as the exe ends a command before the next begins; the system below takes the rest.
pub(crate) fn apply_ends_of(
    world: &mut paragon_core::world::World,
    object: u32,
    walker: &mut Walker,
    motion: Option<&mut RootMotion>,
) {
    if !world.command_ends.iter().any(|e| e.object == object) {
        return;
    }
    let attack = world
        .command_ends
        .iter()
        .any(|e| e.object == object && e.clear_root_motion_flags);
    let turn = world.command_ends.iter().any(|e| e.object == object && e.turn_end);
    let drop_walk = world.command_ends.iter().any(|e| e.object == object && e.drop_walk);
    world.command_ends.retain(|e| e.object != object);
    paragon_core::game::end_shared::end_controller(&mut walker.controller, drop_walk, turn);
    if let Some(motion) = motion {
        clear_root_motion(motion, attack);
    }
}

/// The root motion at a command's end: an attack's end (`Commands::AttackEnd` 0x00746B30) runs
/// `CCCreature::ClearRootMotionFlags` (0x006A3CD0), the flags and the end time zeroed, before `EndShared`; every end's
/// `EndShared` (0x00746AD3-0x00746AE1) clears the three flags.
fn clear_root_motion(motion: &mut RootMotion, attack: bool) {
    if attack {
        motion.clear_root_motion_flags();
    } else {
        motion.clear_flags();
    }
}

pub(crate) fn apply_command_ends(
    mut commands: Commands,
    mut world: ResMut<ScriptWorld>,
    mut creatures: Query<(Entity, &ScriptObject, &mut Walker, Option<&mut RootMotion>)>,
) {
    if world.0.command_ends.is_empty() && world.0.root_motion_resets.is_empty() {
        return;
    }
    let ends = std::mem::take(&mut world.bypass_change_detection().0.command_ends);
    let resets = std::mem::take(&mut world.bypass_change_detection().0.root_motion_resets);
    for (entity, object, mut walker, motion) in &mut creatures {
        if ends.iter().any(|e| e.object == object.0) {
            let turn = ends.iter().any(|e| e.object == object.0 && e.turn_end);
            let drop_walk = ends.iter().any(|e| e.object == object.0 && e.drop_walk);
            paragon_core::game::end_shared::end_controller(&mut walker.controller, drop_walk, turn);
            if let Some(mut motion) = motion {
                let attack = ends.iter().any(|e| e.object == object.0 && e.clear_root_motion_flags);
                clear_root_motion(&mut motion, attack);
            }
        } else if resets.contains(&object.0) && motion.as_deref().is_some_and(RootMotion::is_root_motion_clip_held) {
            // `RootMotion::Reset` (0x00A65CF5, the test of the held clip): a lunge, which holds none, is left running.
            commands.entity(entity).remove::<RootMotion>();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fixture: the creature's script object id.
    const OBJECT: u32 = 7;

    /// `Commands::AttackEnd` (0x00746B30) -> `CCCreature::ClearRootMotionFlags` (0x006A3CD0): an attack's end stops a lunge and
    /// zeroes its end time; a creature with no root motion (the null the vtable +0x60 answers, JZ 0x006A3CDF) is left as it was.
    #[test]
    fn an_attacks_end_clears_the_lunges_flags_and_end_time() {
        /// Fixture: a second creature, with no root motion.
        const STILL: u32 = 8;
        let mut app = App::new();
        app.add_systems(Update, apply_command_ends);
        let mut script = ScriptWorld::default();
        for object in [OBJECT, STILL] {
            script.0.command_ends.push(paragon_core::game::end_shared::CommandEnd {
                object,
                clear_root_motion_flags: true,
                turn_end: false,
                drop_walk: false,
                kind: paragon_core::game::commands::ATTACK,
                status: paragon_core::game::commands::SUCCESSFUL,
            });
        }
        app.insert_resource(script);
        let lunge = RootMotion::lunge(
            Vec3::ZERO,
            paragon_core::math::Vec3::Y,
            Vec3::X,
            paragon_core::game::combat::attack::swing::LUNGE_MS,
            1.0,
        );
        let creature = app
            .world_mut()
            .spawn((ScriptObject(OBJECT), Walker::default(), lunge))
            .id();
        let still = app.world_mut().spawn((ScriptObject(STILL), Walker::default())).id();
        app.update();
        let motion = app.world().get::<RootMotion>(creature).expect("the root motion kept");
        assert!(!motion.runs());
        assert_eq!(motion.end_ms(), 0);
        assert!(app.world().get::<RootMotion>(still).is_none());
    }

    /// `RootMotion::Reset` (0x00A65CF0, the held-clip test at 0x00A65CF5): SETPOSITION's safe reset leaves a swing's lunge, which
    /// holds no clip, running.
    #[test]
    fn root_motion_reset_leaves_a_lunge_that_holds_no_clip() {
        let mut app = App::new();
        app.add_systems(Update, apply_command_ends);
        let mut script = ScriptWorld::default();
        script.0.root_motion_resets.push(OBJECT);
        app.insert_resource(script);
        let lunge = RootMotion::lunge(
            Vec3::ZERO,
            paragon_core::math::Vec3::Y,
            Vec3::X,
            paragon_core::game::combat::attack::swing::LUNGE_MS,
            1.0,
        );
        assert!(!lunge.is_root_motion_clip_held());
        let creature = app
            .world_mut()
            .spawn((ScriptObject(OBJECT), Walker::default(), lunge))
            .id();
        app.update();
        assert!(app.world().entity(creature).contains::<RootMotion>());
    }
}
