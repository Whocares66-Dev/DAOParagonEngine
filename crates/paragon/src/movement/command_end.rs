//! `Commands::EndShared`'s movement and animation half (0x00746900), applied to the creatures' components: the rules are
//! `paragon_core::end_shared`'s, the script world records what each command's end asks (`World::command_ends`), and this
//! system, run after the commands and before the movement controller, writes it back.
//!
//! - The walker is stopped unless the keys drive it (`RequestStop` 0x00A63AC0 through [`Walker::stop`]), its move target dropped in
//!   the same branch (the inline `ClearMoveTarget` stores, 0x00746A0C-0x00746A4C); `SelectPrimaryPath` (0x00A632C0) always, which
//!   is nothing here: a walker has one path.
//! - The root motion's three ease flags are cleared (`animation +0xE8..+0xEA`), the clip it holds kept.
//! - `RootMotion::Reset` (0x00A65CF0) for SETPOSITION's safe branch (0x00655671): the clip let go.

use crate::creature::root_motion::RootMotion;
use crate::scripting::{ScriptObject, ScriptWorld};
use crate::world::level::Walker;
use bevy::prelude::*;

/// One creature's pending command ends applied (`EndShared` 0x00746900): the walker stopped unless driven, its move target
/// dropped, the root motion's ease flags cleared. The commands' system calls it right after `start_next` and before the next
/// command's start is carried out, as the exe ends a command before the next begins; the system below takes the rest.
pub(crate) fn apply_ends_of(
    world: &mut paragon_core::World,
    object: u32,
    walker: &mut Walker,
    motion: Option<&mut RootMotion>,
) {
    if !world.command_ends.iter().any(|e| e.object == object) {
        return;
    }
    world.command_ends.retain(|e| e.object != object);
    if paragon_core::end_shared::end_movement(walker.driven).stop {
        walker.stop_movement(true);
        walker.move_target = None;
    }
    if let Some(motion) = motion {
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
            if paragon_core::end_shared::end_movement(walker.driven).stop {
                walker.stop_movement(true);
                walker.move_target = None;
            }
            if let Some(mut motion) = motion {
                motion.clear_flags();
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
            paragon_core::LUNGE_MS,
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
