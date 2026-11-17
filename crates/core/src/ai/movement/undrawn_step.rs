//! A creature that is not drawn is moved by its movement controller, one step at a time.
//!
//! A creature walks, turns and comes to a stop by its movement controller, which moves it a little each time it is
//! updated: along its path or the way it is driven, at a speed that eases toward its walk or its run, turning to face
//! its way. A creature the player can see has that update every frame, with its start, stop and turn clips. One the
//! player cannot see (hidden, in a room not shown, past the distance the scene shows) has no clips to play and no
//! capsule in the scene, yet it must still get where its commands send it: its own command steps update its
//! controller, on the creature's own clock, and put it where the controller says. That update is this file.
//!
//! What it holds: nothing of its own. The state is the controller's ([`MovementController`]); a step is handed the
//! creature's [`UndrawnFrame`] and writes the creature's new place into it.
//!
//! What happens, in order ([`MovementController::update_undrawn`]):
//! 1. a controller given a way and not yet moving sets off;
//! 2. a controller with no state does nothing, and says so;
//! 3. stopping or turning where it stands: the facing turns toward the desired facing and the speed is zero;
//! 4. moving along a path (`follow_path_undrawn`): the speed eases toward the creature's pace; the creature steps
//!    along the path, never past a waypoint in one step, onto the last one at the path's end, which stops it; the facing
//!    turns toward the way, or toward the move target;
//! 5. moving as it is driven (`step_driven_undrawn`): the same speed, a step along the driven direction, the same
//!    turn;
//! 6. the ends: with no clip to wait for, a stop is over in the update that began it, and a standing turn once the
//!    creature faces the way asked.
//!
//! In the exe: `MovementController::Update` 0x00A644E0 for a controller whose drawn byte (+0x74) is clear, with
//! `FollowPath` 0x00A64350, `StepPosition` 0x00A63D50, `TurnTowardMovement` 0x00A63B20, `UpdateSpeed` 0x00A635D0 and
//! `SlopeFactor` 0x00A63450. Its callers for such a creature are the command steps: `CSSubActionHandler::MoveUpdate`
//! 0x007A9130 (the call at 0x007A950A, [`crate::game::carry_out`]'s move) and `TurnToward` 0x007A51F0 (0x007A53D6,
//! [`MovementController::turn_toward_update`]).
//!
//! Not here: the same update for a creature that is drawn. It runs in the client pass
//! (`CCCreature::UpdateMovement` 0x006BB890), with the movement's animation between its steps
//! (`UpdateAnimController` 0x00A63CE0: the start, stop and turn clips and their root motion, the loops' weights) and
//! the capsule after it (`UpdateController` 0x006B6880). The app's walk system composes it from the same controller
//! methods (crates/paragon/src/movement/walk/walk_system.rs); it joins this file when the animation controller's
//! update and the capsule are behind a body trait.

use crate::ai::movement::FollowPathInput;
use crate::ai::movement::Motion;
use crate::ai::movement::follow_path;
use crate::ai::movement::movement_controller::MovementController;
use crate::ai::movement::step_length;
use crate::ai::movement::step_position;
use crate::ai::movement::transition::fast_turn;
use crate::math::Vec2;
use crate::math::Vec3;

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
    pub fn update_undrawn(&mut self, frame: &mut UndrawnFrame<'_>) -> bool {
        let has_way = self.next < self.path.len() || self.driving().is_some();
        if has_way && self.motion != Motion::Moving {
            self.set_off();
        }
        match (self.motion, self.driving()) {
            (Motion::Idle, _) => return false,
            (Motion::Stopping | Motion::Turning, _) => {
                self.turn_toward_movement_undrawn(frame);
                self.speed = 0.0;
            }
            (Motion::Moving, Some(direction)) => self.step_driven_undrawn(frame, direction),
            (Motion::Moving, None) if !self.path.is_empty() => self.follow_path_undrawn(frame),
            (Motion::Moving, None) => {}
        }
        self.end_stop_or_turn_undrawn();
        true
    }

    /// A step along the path (`FollowPath` 0x00A64350 with no anim controller to ask, so no stop clip's band,
    /// 0x00A6436B): the speed toward the pace (`UpdateSpeed`), a step of that speed's length along the path
    /// (`AdvanceAlongPath` 0x00A63F40 through [`follow_path`]), the move direction and the desired facing it leaves,
    /// the stop at the path's end, then the turn. The step moves over the ground and keeps the creature's height;
    /// reaching a waypoint puts the creature on it whole, height and all (0x00A640D2).
    fn follow_path_undrawn(&mut self, frame: &mut UndrawnFrame<'_>) {
        let remaining = self.distance_to_end(frame.position);
        self.step_speed(true, frame.pace, frame.ms, false);
        let length = step_length(self.speed, frame.ms);
        let slope_kept = self.slope;
        self.slope_factor(length, Vec3::ZERO, self.orientation, frame.in_combat);
        let slope = self.slope.unwrap_or(1.0);
        let points: Vec<Vec2> = self.path.iter().map(|p| p.xy()).collect();
        let first = self.path.first().copied();
        let walked_to = self.path.get(self.next).copied();
        let target_direction = self.move_target.and_then(|_| (frame.aim)(frame.position));
        let follow = follow_path(FollowPathInput {
            remaining,
            guard: None,
            travel_left: 0.0,
            here: frame.position.xy(),
            path: &points,
            next: self.next,
            // The path's stop radius (`MovementPath` +0x90): as the walk system gives it for a creature drawn.
            stop_radius: 0.0,
            step: length,
            slope,
            previous: self.move_dir,
            fresh: self.followed != first || self.move_dir == Vec2::ZERO,
            target_direction,
        });
        match follow.step {
            Some(followed) => {
                self.followed = first;
                self.move_dir = followed.move_dir;
                self.desired_facing = followed.desired_facing.extend(0.0);
                self.slope = Some(followed.slope);
                let height = walked_to.filter(|_| followed.passed).map_or(frame.position.z, |w| w.z);
                frame.position = followed.position.extend(height);
                if followed.passed {
                    self.pass_waypoint();
                }
            }
            // `SlopeFactor` is not called: the factor of the last update that stepped stays.
            None => self.slope = slope_kept,
        }
        if follow.stop {
            self.stop_at_end();
        }
        self.turn_toward_movement_undrawn(frame);
    }

    /// A step along the driven direction (`StepPosition` 0x00A63D50): the speed toward the pace, a step of its length
    /// times the slope factor along the direction, the desired facing turned to the move target where there is one,
    /// then the turn.
    fn step_driven_undrawn(&mut self, frame: &mut UndrawnFrame<'_>, direction: Vec2) {
        self.step_speed(true, frame.pace, frame.ms, false);
        let length = step_length(self.speed, frame.ms);
        let step = self.slope_factor(length, Vec3::ZERO, direction.extend(0.0), frame.in_combat);
        let (height, aim, has_target) = (frame.position.z, frame.aim, self.move_target.is_some());
        let stepped = step_position(frame.position.xy(), direction, step, |to| {
            has_target.then(|| aim(to.extend(height))).flatten()
        });
        if let Some(facing) = stepped.desired_facing {
            self.desired_facing = facing.extend(0.0);
        }
        frame.position = stepped.position.extend(height);
        self.turn_toward_movement_undrawn(frame);
    }

    /// The facing turned toward the way (`TurnTowardMovement` 0x00A63B20): toward the move target from the frame's
    /// place where the controller has one, else the desired facing; by the fast turn's share for the frame's time,
    /// never past it; nothing with no way to face.
    fn turn_toward_movement_undrawn(&mut self, frame: &UndrawnFrame<'_>) {
        let aim = self.move_target.and_then(|_| (frame.aim)(frame.position));
        if let Some(toward) = self.turn_target(aim) {
            self.orientation = fast_turn(self.orientation, toward, frame.ms);
        }
    }

    /// The update's tail for a creature not drawn (0x00A64575 on): a stop is over at once, the drawn byte being
    /// clear (0x00A64580), and its desired facing is asked again, which begins a standing turn where the stop left
    /// the creature off it; a standing turn is over once the creature faces the way asked.
    fn end_stop_or_turn_undrawn(&mut self) {
        const DRAWN: bool = false;
        // No clip is held for a creature that plays none.
        const CLIP_HELD: bool = false;
        if self.stop_over(DRAWN, CLIP_HELD) {
            self.end_stop(DRAWN, CLIP_HELD);
        } else {
            self.end_turn_when_faced(DRAWN, CLIP_HELD);
        }
    }
}
