//! One frame of a creature's movement controller: where the creature steps and which way it faces.
//!
//! A creature walks, runs, comes to a stop and turns where it stands by its movement controller, which is updated once
//! a frame: for a creature the player can see by the client pass (the app's walk), for one the player cannot see by its
//! own command steps (`update_undrawn`). Both take the same step, this file's: it moves the frame's position and turns
//! the frame's facing; the caller puts the creature there afterwards (its capsule and its orientation, or nothing while
//! a clip's root motion carries it).
//!
//! What it holds: nothing of its own. The state is the controller's ([`MovementController`]); a step is handed the
//! creature's [`Frame`] and writes the creature's new place and facing into it. A creature that is drawn also answers,
//! through [`StopClip`], how far its stop clip would carry it: the walk's stop is begun early by that much.
//!
//! What happens, in order ([`MovementController::step_frame`]):
//! 1. idle: nothing, and it says so;
//! 2. stopping, or turning where it stands: the frame's facing turns toward the desired facing and the speed is zero;
//! 3. moving as the keys drive it (`step_driven`): the speed eases toward the pace; the creature steps along the driven
//!    direction; with a move target its desired facing is toward the target; the facing turns;
//! 4. moving along a path (`follow`): the distance left to the path's end; for a drawn creature the stop clip's travel,
//!    under which the controller stops; the speed; one step along the path, never past a waypoint, onto the last one at
//!    the path's end, which stops it; the move direction and the desired facing the step leaves; the facing turns.
//!
//! In the exe: the first half of `MovementController::Update` 0x00A644E0 (to the call of `UpdateAnimController`
//! 0x00A63CE0), with `StepPosition` 0x00A63D50, `FollowPath` 0x00A64350, `UpdateSpeed` 0x00A635D0, `SlopeFactor` 0x00A63450,
//! `AdvanceAlongPath` 0x00A63F40 and `TurnTowardMovement` 0x00A63B20. The second half (the anim controller's update and the
//! ends of a stop and a standing turn) is the caller's: the controller's one update, `MovementController::update`
//! (frame_update.rs).

use crate::ai::movement::FollowPathInput;
use crate::ai::movement::Motion;
use crate::ai::movement::follow_path;
use crate::ai::movement::movement_controller::MovementController;
use crate::ai::movement::step_length;
use crate::ai::movement::step_position;
use crate::math::Vec2;
use crate::math::Vec3;

/// What one update of the controller is handed and writes back (the exe's `MoveUpdateFrame`, 0x0069F750): the
/// creature's place and facing, the ground under it, the time, and the speed it is to go at.
pub struct Frame<'a> {
    /// The update's time, whole milliseconds (the record's +0x30).
    pub ms: i32,
    /// Where the creature is; the step writes where it goes.
    pub position: Vec3,
    /// The creature's facing; the step writes the facing it turns to (the record's +0x10).
    pub orientation: Vec3,
    /// The ground's normal under the creature (the record's +0x20: `CCCreature::UpdateMovement` 0x006BB890 fills it from
    /// the ground cache; the command steps' record leaves it zero, 0x0069F750).
    pub ground_normal: Vec3,
    /// The speed the creature is to go at now (`GetSpeed` 0x00A63120): its table speed for its gait, the follow's
    /// catch-up added, times its movement-rate effects.
    pub pace: f32,
    /// Whether the creature is in combat: a run is slowed uphill only out of it (`SlopeFactor` 0x00A63450).
    pub in_combat: bool,
    /// Whether the creature is drawn (the controller's byte +0x74): a start clip held gives the pace at once
    /// (`UpdateSpeed` 0x00A635D0).
    pub drawn: bool,
    /// `DirectionToTarget` (0x00A63770) from a place, where the controller has a move target: the way to the target's
    /// strike point.
    pub aim: &'a dyn Fn(Vec3) -> Option<Vec3>,
}

/// What `FollowPath` (0x00A64350) asks a drawn creature's anim controller before it steps: how far its stop clip would
/// carry it, so that the walk's stop is begun that far before the path's end.
pub trait StopClip<N> {
    /// `MovementAnimController::StopTriggerGuard` (0x00A6ACF0): a quarter of the stop clip's travel; the travel left is
    /// asked only where the distance left is past it.
    fn stop_trigger_guard(&self, controller: &MovementController<N>) -> f32;
    /// `MovementController::StopClipTravelLeft` (0x00A636B0): the travel the stop clip would still carry the creature.
    fn stop_clip_travel_left(&self, controller: &MovementController<N>) -> f32;
}

/// What a frame's step did, beyond the frame it wrote.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stepped {
    /// The controller stopped at its path's end (state 3): by the stop clip's band (0x00A643E6) or on the last waypoint
    /// (0x00A644BC).
    pub stopped: bool,
    /// The facing the frame turned to, where the update turned it ([`MovementController::frame_turn`]).
    pub turned: Option<Vec3>,
}

impl<N> MovementController<N> {
    /// One frame's step of the controller (the first half of `MovementController::Update` 0x00A644E0): the frame's
    /// position and facing moved, the speed, the move direction and the desired facing set. Answers whether the
    /// controller had a state to update (none: idle) with what the step did.
    pub fn step_frame(&mut self, frame: &mut Frame<'_>, stop_clip: Option<&dyn StopClip<N>>) -> Option<Stepped> {
        let mut stopped = false;
        match self.motion {
            Motion::Idle => return None,
            Motion::Stopping | Motion::Turning => self.speed = 0.0,
            Motion::Moving => match self.driving() {
                Some(direction) => self.step_driven(frame, direction),
                None if !self.path.is_empty() => stopped = self.follow(frame, stop_clip),
                None => {}
            },
        }
        let turned = self.frame_turn(
            (frame.aim)(frame.position).filter(|_| self.move_target.is_some()),
            frame.ms,
        );
        if let Some(turned) = turned {
            frame.orientation = turned;
        }
        Some(Stepped { stopped, turned })
    }

    /// A step along the driven direction (`StepPosition` 0x00A63D50): the speed toward the pace, a step of its length
    /// times the slope factor along the direction, and with a move target the desired facing toward it from the place
    /// stepped to.
    fn step_driven(&mut self, frame: &mut Frame<'_>, direction: Vec2) {
        self.step_speed(true, frame.pace, frame.ms, frame.drawn);
        let length = step_length(self.speed, frame.ms);
        let step = self.slope_factor(length, frame.ground_normal, direction.extend(0.0), frame.in_combat);
        let (height, aim, has_target) = (frame.position.z, frame.aim, self.move_target.is_some());
        let stepped = step_position(frame.position.xy(), direction, step, |to| {
            has_target.then(|| aim(to.extend(height))).flatten()
        });
        if let Some(facing) = stepped.desired_facing {
            self.desired_facing = facing.extend(0.0);
        }
        frame.position = stepped.position.extend(height);
    }

    /// A step along the path (`FollowPath` 0x00A64350): the distance left; for a drawn creature (the byte +0x74, tested at
    /// 0x00A64371; its caller gives the `stop_clip` only for one) the stop clip's travel left where the guard is under that
    /// distance (0x00A6438D); the speed toward the pace (`UpdateSpeed`); a step of that
    /// speed's length times the slope factor along the path ([`follow_path`]); the move direction and the desired facing
    /// it leaves; the stop at the path's end. The step keeps the creature's height between waypoints; reaching one puts
    /// the creature on it whole (0x00A640D2) and moves the path on (`AdvanceWaypoint` 0x00A63E10). Whether it stopped.
    fn follow(&mut self, frame: &mut Frame<'_>, stop_clip: Option<&dyn StopClip<N>>) -> bool {
        let remaining = self.distance_to_end(frame.position);
        let (guard, travel_left) = match stop_clip {
            Some(clip) => (Some(clip.stop_trigger_guard(self)), clip.stop_clip_travel_left(self)),
            None => (None, 0.0),
        };
        self.step_speed(true, frame.pace, frame.ms, frame.drawn);
        let length = step_length(self.speed, frame.ms);
        let slope_kept = self.slope;
        // `FollowPath`'s slope is asked along the creature's facing (the frame's +0x10, 0x00A64434).
        self.slope_factor(length, frame.ground_normal, frame.orientation, frame.in_combat);
        let slope = self.slope.unwrap_or(1.0);
        let points: Vec<Vec2> = self.path.iter().map(|p| p.xy()).collect();
        let first = self.path.first().copied();
        let walked_to = self.path.get(self.next).copied();
        let target_direction = self.move_target.and_then(|_| (frame.aim)(frame.position));
        let followed = follow_path(FollowPathInput {
            remaining,
            guard,
            travel_left,
            here: frame.position.xy(),
            path: &points,
            next: self.next,
            // The path's stop radius (`MovementPath` +0x90): no writer of it is in the exe, and the object is made
            // without a clear; core's `aim_along_path` says so.
            stop_radius: 0.0,
            step: length,
            slope,
            previous: self.move_dir,
            fresh: self.followed != first || self.move_dir == Vec2::ZERO,
            target_direction,
        });
        match followed.step {
            Some(step) => {
                self.followed = first;
                self.move_dir = step.move_dir;
                self.desired_facing = step.desired_facing.extend(0.0);
                self.slope = Some(step.slope);
                let height = walked_to.filter(|_| step.passed).map_or(frame.position.z, |w| w.z);
                frame.position = step.position.extend(height);
                if step.passed {
                    self.pass_waypoint();
                }
            }
            // `SlopeFactor` is not called: the factor of the last frame that stepped stays.
            None => self.slope = slope_kept,
        }
        if followed.stop {
            self.stop_at_end();
        }
        followed.stop
    }
}

#[cfg(test)]
mod tests {
    use super::{Frame, StopClip};
    use crate::ai::movement::Motion;
    use crate::ai::movement::movement_controller::MovementController;
    use crate::math::Vec3;

    /// Fixture: the pace, metres a second, and a 30 Hz frame, whole milliseconds.
    const PACE: f32 = 2.0;
    const FRAME_MS: i32 = 33;
    /// Fixture: a stop clip that carries the creature 1.2 m, a quarter of which is its guard.
    const TRAVEL: f32 = 1.2;
    const GUARD: f32 = TRAVEL / 4.0;

    /// No move target: the controller faces its way.
    static NO_TARGET: fn(Vec3) -> Option<Vec3> = |_| None;

    /// A drawn creature's stop clip of [`TRAVEL`], none of it played yet.
    struct WholeStop;
    impl StopClip<()> for WholeStop {
        fn stop_trigger_guard(&self, _: &MovementController) -> f32 {
            GUARD
        }
        fn stop_clip_travel_left(&self, _: &MovementController) -> f32 {
            TRAVEL
        }
    }

    fn frame(position: Vec3) -> Frame<'static> {
        Frame {
            ms: FRAME_MS,
            position,
            orientation: Vec3::Y,
            ground_normal: Vec3::Z,
            pace: PACE,
            in_combat: false,
            drawn: true,
            aim: &NO_TARGET,
        }
    }

    fn walking_to(end: Vec3) -> MovementController {
        let mut w = MovementController {
            path: vec![Vec3::ZERO, end],
            next: 1,
            ..Default::default()
        };
        w.set_off();
        w
    }

    /// `MovementController::Update` (0x00A644E0): a controller with no state is not stepped, and says so (its `local_11`).
    #[test]
    fn an_idle_controller_takes_no_step() {
        let mut w = MovementController::<()>::default();
        let mut f = frame(Vec3::X);
        assert_eq!(w.step_frame(&mut f, None), None);
        assert_eq!((f.position, f.orientation), (Vec3::X, Vec3::Y));
    }

    /// `FollowPath` (0x00A64350, 0x00A643D5): a drawn creature whose stop clip would carry it farther than the path has
    /// left stops there (state 3), where one with no stop clip to ask walks on; a creature farther off than the clip's
    /// travel walks on with it too.
    #[test]
    fn a_drawn_creature_stops_where_its_stop_clip_would_carry_it_to_the_paths_end() {
        let near = Vec3::new(0.0, 1.0, 0.0);
        let mut w = walking_to(near);
        let stepped = w.step_frame(&mut frame(Vec3::ZERO), Some(&WholeStop)).expect("moving");
        assert!(stepped.stopped);
        assert_eq!(w.motion, Motion::Stopping);

        let mut w = walking_to(near);
        let stepped = w.step_frame(&mut frame(Vec3::ZERO), None).expect("moving");
        assert!(!stepped.stopped, "no stop clip: on to the waypoint");
        assert_eq!(w.motion, Motion::Moving);

        let far = Vec3::new(0.0, 5.0, 0.0);
        let mut w = walking_to(far);
        let mut f = frame(Vec3::ZERO);
        let stepped = w.step_frame(&mut f, Some(&WholeStop)).expect("moving");
        assert!(!stepped.stopped && f.position.y > 0.0, "{:?}", f.position);
    }

    /// The frame's turn (`TurnTowardMovement` 0x00A63B20) goes to the frame and is answered; the controller's own facing
    /// is the one the update began with.
    #[test]
    fn the_step_turns_the_frame_and_leaves_the_controllers_facing() {
        let mut w = walking_to(Vec3::new(5.0, 0.0, 0.0));
        let mut f = frame(Vec3::ZERO);
        let stepped = w.step_frame(&mut f, None).expect("moving");
        assert_eq!(stepped.turned, Some(f.orientation));
        assert_ne!(f.orientation, Vec3::Y, "turned toward +x");
        assert_eq!(w.orientation, Vec3::Y);
    }
}
