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
//! 0x00A63CE0), with `StepPosition` 0x00A63D50, `FollowPath` 0x00A64350, `UpdateSpeed` 0x00A635D0, `SlopeFactor`
//! 0x00A63450, `AdvanceAlongPath` 0x00A63F40 and `TurnTowardMovement` 0x00A63B20. The second half (the anim
//! controller's update and the ends of a stop and a standing turn) is the caller's: the controller's one update,
//! `MovementController::update` (frame_update.rs).

use crate::ai::movement::Motion;
use crate::ai::movement::STOP_RADIUS;
use crate::ai::movement::follow_path;
use crate::ai::movement::movement_controller::MovementController;
use crate::ai::movement::step_length;
use crate::ai::movement::step_position;
use crate::ai::movement::{FollowPathInput, transition};
use crate::ai::pathfinding::request_path::PathSearch;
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
    /// The ground's normal under the creature (the record's +0x20: `CCCreature::UpdateMovement` 0x006BB890 fills it
    /// from the ground cache; the command steps' record leaves it zero, 0x0069F750).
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

/// The clips a drawn creature's animation holds, as `MovementController::StopClipTravelLeft` (0x00A636B0) and
/// `MovementAnimController::StopTriggerGuard` (0x00A6ACF0) read them ([`MovementController::stop_clip_travel_left`],
/// [`MovementController::stop_trigger_guard`]): each clip as its end translation (the clip node's +0x20) and its gob
/// translation at the time asked (`AnimClip::GetGobTranslation`, none where the clip has no gob track).
pub trait StopClip {
    /// The clip on the row's node of the creature's active tree (`AnimBase::GetNodeById` 0x00A5E390), at its start;
    /// none where that tree has no node for the row (a creature in combat: the combat tree's `Transition` node is
    /// empty).
    fn row_clip(&self, row: i32) -> Option<(Vec3, Option<Vec3>)>;
    /// The root motion's clip (the animation set's +0xC0) at its own time (+0xBC); none where it holds none.
    fn root_clip(&self) -> Option<(Vec3, Option<Vec3>)>;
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
    pub fn step_frame(&mut self, frame: &mut Frame<'_>, stop_clip: Option<&dyn StopClip>) -> Option<Stepped> {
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

    /// A step along the path (`FollowPath` 0x00A64350): the distance left; for a drawn creature (the byte +0x74, tested
    /// at 0x00A64371; its caller gives the `stop_clip` only for one) the stop clip's travel left where the guard is
    /// under that distance (0x00A6438D); the speed toward the pace (`UpdateSpeed`); a step of that speed's length times
    /// the slope factor along the path ([`follow_path`]); the move direction and the desired facing it leaves; the stop
    /// at the path's end. The step keeps the creature's height between waypoints; reaching one puts the creature on it
    /// whole (0x00A640D2) and moves the path on (`AdvanceWaypoint` 0x00A63E10). Whether it stopped.
    fn follow(&mut self, frame: &mut Frame<'_>, stop_clip: Option<&dyn StopClip>) -> bool {
        let remaining = self.distance_to_end(frame.position);
        let clip = stop_clip.and_then(|clips| self.named_stop_clip(clips));
        let guard = clip.map(|(end, _)| transition::stop_trigger_guard(Some(end)));
        let travel_left = transition::stop_clip_travel_left(clip.is_some(), self.speed, clip);
        self.step_speed(true, frame.pace, frame.ms, frame.drawn);
        let length = step_length(self.speed, frame.ms);
        let slope_kept = self.slope;
        // `FollowPath`'s slope is asked along the creature's facing (the frame's +0x10, 0x00A64434).
        self.slope_factor(length, frame.ground_normal, frame.orientation, frame.in_combat);
        let slope = self.slope.unwrap_or(1.0);
        let first = self.path.first().copied();
        let walked_to = self.path.get(self.next).copied();
        // FollowPath writes the position (0x00A64476) before asking DirectionToTarget (0x00A6449C).
        let height = |passed: bool| walked_to.filter(|_| passed).map_or(frame.position.z, |w| w.z);
        let followed = follow_path(FollowPathInput {
            remaining,
            guard,
            travel_left,
            here: frame.position.xy(),
            path: &self.path,
            next: self.next,
            stop_radius: STOP_RADIUS,
            step: length,
            slope,
            previous: self.move_dir,
            // A path that starts away from the mover (the path's byte +8, tested at 0x00A64048) is never new to the
            // follower: its first point is walked to, the heading blended as on any other frame.
            fresh: !self.search.as_ref().is_some_and(PathSearch::starts_away_from_mover)
                && (self.followed != first || self.move_dir == Vec2::ZERO),
            target_direction: &|step| {
                self.move_target
                    .and_then(|_| (frame.aim)(step.position.extend(height(step.passed))))
            },
        });
        match followed.step {
            Some(step) => {
                self.followed = first;
                self.move_dir = step.move_dir;
                self.desired_facing = step.desired_facing.extend(0.0);
                self.slope = Some(step.slope);
                frame.position = step.position.extend(height(step.passed));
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
