//! A creature that is not drawn is moved by its movement controller, one step at a time.
//!
//! A creature walks, turns and comes to a stop by its movement controller, which moves it a little each time it is
//! updated: along its path or the way it is driven, at a speed that eases toward its walk or its run, turning to face
//! its way. A creature the player can see has that update every frame, with its start, stop and turn clips. One the
//! player cannot see (hidden, in a room not shown, past the distance the scene shows) has no clips to play and no
//! capsule in the scene, yet it must still get where its commands send it: its own command steps update its
//! controller, on the creature's own clock, and put it where the controller says. That update is this file.
//!
//! What it holds: nothing of its own. The state is the controller's ([`MovementController`]); an update is handed the
//! creature's [`UndrawnFrame`] and writes the creature's new place into it.
//!
//! What happens, in order ([`MovementController::update_undrawn`]):
//! 1. a controller given a way and not yet moving sets off;
//! 2. the frame's step, the one a drawn creature takes too ([`MovementController::step_frame`]): nothing for a
//!    controller with no state, which says so; else the speed, one step along the path or the driven direction, the
//!    stop at the path's end, the turn toward the way, the move target or the facing asked;
//! 3. the creature takes the frame's facing;
//! 4. the ends: with no clip to wait for, a stop is over in the update that began it, and a standing turn once the
//!    creature faces the way asked.
//!
//! In the exe: `MovementController::Update` 0x00A644E0 for a controller whose drawn byte (+0x74) is clear: no anim
//! controller is updated between the step and the ends. Its callers for such a creature are the command steps:
//! `CSSubActionHandler::MoveUpdate` 0x007A9130 (the call at 0x007A950A, [`crate::game::carry_out`]'s move) and
//! `TurnToward` 0x007A51F0 (0x007A53D6, [`MovementController::turn_toward_update`]).
//!
//! Not here: what a drawn creature's update has between the step and the ends, the movement's animation
//! (`UpdateAnimController` 0x00A63CE0: the start, stop and turn clips and their root motion, the loops' weights), and the
//! capsule after it (`UpdateController` 0x006B6880). The app's walk system runs those around the same step
//! (crates/paragon/src/movement/walk/walk_system.rs).

use crate::ai::movement::Motion;
use crate::ai::movement::frame_step::Frame;
use crate::ai::movement::movement_controller::MovementController;
use crate::math::Vec3;

/// The creature this update moves is not drawn (the controller's byte +0x74 clear): no anim controller is asked.
const NOT_DRAWN: bool = false;

/// What a creature's command step hands its movement controller for one update (the exe's `MoveUpdateFrame`, as
/// `MoveUpdate` 0x007A9130 fills it at 0x007A9499): the creature's own timer step and its place. The record's ground
/// normal is left as its constructor made it, zero (0x0069F750), so the slope is asked of no ground.
pub struct UndrawnFrame<'a> {
    /// The creature's own timer step, whole milliseconds (the record's +0x30, from `ObjectTimer` +8).
    pub ms: i32,
    /// Where the creature is; the update writes where it goes.
    pub position: Vec3,
    /// The speed the creature is to go at now (`GetSpeed` 0x00A63120): its table speed for its gait, the follow's
    /// catch-up added, times its movement-rate effects.
    pub pace: f32,
    /// Whether the creature is in combat: a run is slowed uphill only out of it (`SlopeFactor` 0x00A63450).
    pub in_combat: bool,
    /// `DirectionToTarget` (0x00A63770) from a place, where the controller has a move target: the way to the
    /// target's strike point.
    pub aim: &'a dyn Fn(Vec3) -> Option<Vec3>,
}

impl<N> MovementController<N> {
    /// One update of the controller of a creature that is not drawn (`MovementController::Update` 0x00A644E0 with
    /// the byte +0x74 clear). Whether the controller had a state to update: the answer the caller places the
    /// creature by.
    ///
    /// A way given and not yet set off sets off first: the exe's move update sets the moving state itself before it
    /// makes the frame (`SetMoving`, 0x007A93D0), where ours leaves it to whichever update steps the controller.
    pub fn update_undrawn(&mut self, undrawn: &mut UndrawnFrame<'_>) -> bool {
        let has_way = self.next < self.path.len() || self.driving().is_some();
        if has_way && self.motion != Motion::Moving {
            self.set_off();
        }
        let mut frame = Frame {
            ms: undrawn.ms,
            position: undrawn.position,
            orientation: self.orientation,
            ground_normal: Vec3::ZERO,
            pace: undrawn.pace,
            in_combat: undrawn.in_combat,
            drawn: NOT_DRAWN,
            aim: undrawn.aim,
        };
        if self.step_frame(&mut frame, None).is_none() {
            return false;
        }
        undrawn.position = frame.position;
        // The creature's facing is the frame's (the move update's `SetOrientation`).
        self.orientation = frame.orientation;
        self.end_stop_or_turn_undrawn();
        true
    }

    /// The update's tail for a creature not drawn (0x00A64575 on): a stop is over at once, the drawn byte being
    /// clear (0x00A64580), and its desired facing is asked again, which begins a standing turn where the stop left
    /// the creature off it; a standing turn is over once the creature faces the way asked.
    fn end_stop_or_turn_undrawn(&mut self) {
        // No clip is held for a creature that plays none.
        const CLIP_HELD: bool = false;
        if self.stop_over(NOT_DRAWN, CLIP_HELD) {
            self.end_stop(NOT_DRAWN, CLIP_HELD);
        } else {
            self.end_turn_when_faced(NOT_DRAWN, CLIP_HELD, self.orientation);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::UndrawnFrame;
    use crate::ai::movement::Motion;
    use crate::ai::movement::movement_controller::MovementController;
    use crate::math::Vec2;
    use crate::math::Vec3;

    /// The pace the tests' creature is to go at, metres a second.
    const PACE: f32 = 2.0;
    /// A step short enough that the creature stays between two waypoints, and one long enough to reach the next,
    /// milliseconds.
    const SHORT_MS: i32 = 50;
    const LONG_MS: i32 = 1000;
    /// The most updates a test waits for a walk or a turn to end.
    const MOST_UPDATES: usize = 200;
    /// How near a facing is to the one asked when a turn has ended, degrees (the controller's own one degree).
    const FACED_WITHIN: f32 = 1.0;

    /// No move target: the controller faces its way.
    static NO_TARGET: fn(Vec3) -> Option<Vec3> = |_| None;

    fn frame(position: Vec3, ms: i32) -> UndrawnFrame<'static> {
        UndrawnFrame {
            ms,
            position,
            pace: PACE,
            in_combat: false,
            aim: &NO_TARGET,
        }
    }

    /// A controller given a path from its first point, about to walk to its second.
    fn on_path(points: &[Vec3]) -> MovementController {
        MovementController {
            path: points.to_vec(),
            next: 1,
            ..MovementController::default()
        }
    }

    /// Updates of [`SHORT_MS`] from `at` until the controller is idle: where the creature ends.
    fn walk_out(w: &mut MovementController, mut at: Vec3) -> Vec3 {
        for _ in 0..MOST_UPDATES {
            let mut f = frame(at, SHORT_MS);
            if !w.update_undrawn(&mut f) {
                return at;
            }
            at = f.position;
        }
        panic!("the controller never came to rest: {:?} at {at:?}", w.motion);
    }

    /// 0x00A644E0: a controller with no state and no way answers that it updated nothing, and the frame is left.
    #[test]
    fn a_controller_with_no_way_has_nothing_to_update() {
        let mut w = MovementController::<()>::default();
        let mut f = frame(Vec3::X, SHORT_MS);
        assert!(!w.update_undrawn(&mut f));
        assert_eq!(f.position, Vec3::X);
    }

    /// A way given sets the controller off, and each update steps the creature along it by no more than its pace
    /// allows (`UpdateSpeed` 0x00A635D0, `StepLength` 0x00A63100), over the ground toward the waypoint.
    #[test]
    fn a_way_given_sets_the_controller_off_and_steps_it_toward_its_waypoint() {
        let mut w = on_path(&[Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0)]);
        let mut f = frame(Vec3::ZERO, SHORT_MS);
        assert!(w.update_undrawn(&mut f));
        assert_eq!(w.motion, Motion::Moving);
        let most = PACE * SHORT_MS as f32 / 1000.0;
        assert!(f.position.x > 0.0 && f.position.x <= most + 1e-6, "{:?}", f.position);
        assert_eq!((f.position.y, f.position.z), (0.0, 0.0));
    }

    /// `AdvanceAlongPath` 0x00A63F40: a step never goes past a waypoint (what is left of it there is dropped), the
    /// creature is put on the waypoint whole, its height too (0x00A640D2), and the walk goes on to the next; a step
    /// between two waypoints keeps the creature's height.
    #[test]
    fn a_step_stops_at_a_waypoint_and_takes_its_height_and_a_step_between_two_keeps_the_creatures() {
        let corner = Vec3::new(0.5, 0.0, 1.0);
        let mut w = on_path(&[Vec3::ZERO, corner, Vec3::new(0.5, 10.0, 1.0)]);
        let mut f = frame(Vec3::ZERO, LONG_MS);
        assert!(w.update_undrawn(&mut f));
        assert_eq!(f.position, corner);
        assert_eq!(w.next, 2);
        let mut f = frame(corner, SHORT_MS);
        assert!(w.update_undrawn(&mut f));
        assert!(f.position.y > 0.0 && f.position.y < 10.0);
        assert_eq!(f.position.z, corner.z);
    }

    /// The path's end stops the controller (`SetState(3)`, 0x00A644BC), and with no clip to wait for the stop is
    /// over in the same update (0x00A64580): the creature stands on the last waypoint, idle, its speed zero.
    #[test]
    fn the_last_waypoint_reached_stops_the_controller_and_the_stop_is_over_in_that_update() {
        let end = Vec3::new(0.5, 0.0, 0.0);
        let mut w = on_path(&[Vec3::ZERO, end]);
        let mut f = frame(Vec3::ZERO, LONG_MS);
        assert!(w.update_undrawn(&mut f));
        assert_eq!(f.position, end);
        assert_eq!(w.next, w.path.len());
        assert_eq!((w.motion, w.speed), (Motion::Idle, 0.0));
    }

    /// A whole walk in short updates: the creature ends on the path's last waypoint, facing the way it walked
    /// (`TurnTowardMovement` 0x00A63B20 turns it toward its way each update).
    #[test]
    fn a_walk_ends_on_its_paths_last_waypoint_facing_the_way_it_went() {
        let end = Vec3::new(3.0, 0.0, 0.0);
        let mut w = on_path(&[Vec3::ZERO, end]);
        let at = walk_out(&mut w, Vec3::ZERO);
        assert!(at.xy().distance(end.xy()) < 1e-4, "{at:?}");
        assert!(
            w.orientation.angle_between(Vec3::X) < FACED_WITHIN,
            "{:?}",
            w.orientation
        );
    }

    /// A standing turn (state 4): each update turns the facing toward the desired facing by the fast turn's share,
    /// not at once, and the turn is over once the creature faces it (0x00A645B3 on).
    #[test]
    fn a_standing_turn_turns_by_steps_and_is_over_once_the_creature_faces_the_way() {
        let mut w = MovementController::<()>::default();
        let asked = -w.orientation;
        w.desired_facing = asked;
        w.set_state(Motion::Turning);
        let mut f = frame(Vec3::ZERO, SHORT_MS);
        assert!(w.update_undrawn(&mut f));
        assert_eq!(w.motion, Motion::Turning, "not round in one short update");
        assert_eq!(f.position, Vec3::ZERO, "a turn moves nobody");
        walk_out(&mut w, Vec3::ZERO);
        assert!(w.orientation.angle_between(asked) < FACED_WITHIN, "{:?}", w.orientation);
    }

    /// A driven controller steps along the direction it is driven in, not along a path (`StepPosition`
    /// 0x00A63D50), by no more than its pace allows.
    #[test]
    fn a_driven_controller_steps_along_the_direction_it_is_driven_in() {
        let mut w = MovementController::<()> {
            desired: Some(Vec2::Y),
            driven: true,
            move_dir: Vec2::Y,
            desired_facing: Vec3::Y,
            ..MovementController::default()
        };
        let mut f = frame(Vec3::ZERO, SHORT_MS);
        assert!(w.update_undrawn(&mut f));
        let most = PACE * SHORT_MS as f32 / 1000.0;
        assert!(f.position.y > 0.0 && f.position.y <= most + 1e-6, "{:?}", f.position);
        assert_eq!(f.position.x, 0.0);
    }
}
