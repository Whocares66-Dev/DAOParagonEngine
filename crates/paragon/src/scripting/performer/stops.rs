//! The performer's stops: a controller stopped hard, its state put to zero.

use crate::scripting::install_data::InstallData;
use crate::scripting::performer::Performer;
use bevy::prelude::*;

/// Whether the animation table's row has DisableLookAt set (`GdaTables::GetAnimDisableLookAt` 0x005CA660, read by
/// `CCCreature::ResumeLookAt` 0x006A0040): draw and sheathe, the damage and death rows and most reactions.
pub(crate) fn disables_look_at(install: &daolib_sys::Index, row: i32) -> bool {
    paragon_core::game::performing::disables_look_at(&InstallData::new(install, None), row)
}

/// The movement controller to idle at once, with no clip left: `MovementController::HardStop` 0x00A63AF0 (`SetState(0)`, then
/// `MovementAnimController::HardStop` 0x00A6BE10: `SetMode(1, 0)`, tree weights zeroed, leaf clips stopped). Here: the path
/// dropped, the motion idle, the start, stop or turn clip let go (`held`) and the clip's root motion ended: `SetMode(1, 0)`
/// enters idle, `OnEnterIdleMode` (0x00A6B6C0) calls `ClearTransition` (0x00A6B6ED), which resets the root motion
/// (`RootMotion::Reset` 0x00A65CF0, at 0x00A6A2D2) where its held clip is the controller's transition clip. A creature's death
/// does the same: `SEffectsHolder_OnDeath` (0x006B3620) calls `MovementController::HardStop` at 0x006B363B.
pub(crate) fn hard_stop(
    commands: &mut Commands,
    entity: Entity,
    performer: &mut Performer,
    walker: &mut crate::world::level::Walker,
) {
    stop_controller_hard(performer, walker);
    commands
        .entity(entity)
        .remove::<crate::creature::root_motion::RootMotion>();
}

/// `MovementController::SetState(0)` alone (0x00A63800): the controller idle with its target and speed zeroed, and the animation
/// controller told, which settles to its idle on its next update (`UpdateNoMotion` 0x00A6BCC0: a stop or turn clip held is
/// let go for the pause, a start not locked drops to a stop; `Walker::drop_walk`).
pub(crate) fn state_zero(performer: &mut Performer, walker: &mut crate::world::level::Walker) {
    performer.carrying.moving = false;
    walker.drop_walk();
}

/// [`hard_stop`] on the performer and walker alone (`MovementController::hard_stop`); the caller ends the clip's root motion
/// (`RootMotion` taken off). The path is dropped too: the exe's HardStop keeps it and the move sub-action sets the controller
/// moving again on its next run (`SetMoving`, 0x007A935F), where Paragon's walk system sets off from any path left at once.
pub(crate) fn stop_controller_hard(performer: &mut Performer, walker: &mut crate::world::level::Walker) {
    performer.carrying.moving = false;
    walker.clear_path();
    walker.hard_stop();
}

#[cfg(test)]
mod run_tests {
    use super::*;
    use crate::scripting::performer::tests_support::figure_of_row;

    /// 0x00A63D28: a new row (a shape taken) asks the hard stop (`HardStop` 0x00A63AF0), which leaves the controller idle with
    /// no path.
    #[test]
    fn only_a_new_appearance_row_stops_the_walk() {
        let mut performer = figure_of_row(1);
        assert!(
            performer.refigure(figure_of_row(9), |_, _| None),
            "a shape taken stops the walk"
        );
        let mut walker = crate::world::level::Walker {
            controller: paragon_core::ai::movement::movement_controller::MovementController {
                path: vec![paragon_core::math::Vec3::ZERO, paragon_core::math::Vec3::X],
                next: 1,
                motion: paragon_core::ai::movement::Motion::Moving,
                ..Default::default()
            },
            ..Default::default()
        };
        performer.carrying.moving = true;
        stop_controller_hard(&mut performer, &mut walker);
        assert!(!performer.carrying.moving && !walker.is_walking());
        assert_eq!(walker.motion, paragon_core::ai::movement::Motion::Idle);
    }
}
