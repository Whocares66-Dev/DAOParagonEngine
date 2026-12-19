//! Facing requests and turns applied to the current frame.

use super::MovementController;
use crate::ai::movement::frame_step::Frame;
use crate::ai::movement::transition::{fast_turn, turns_left};
use crate::ai::movement::undrawn_step::UndrawnFrame;
use crate::ai::movement::{self, DesiredFacing, Motion, TURN_ANGLE, set_desired_facing};
use crate::ai::strafe;
use crate::game::Game;
use crate::math::Vec3;

impl<N> MovementController<N> {
    /// What `Commands::TurnEnd` (0x00746E10) does to a creature's controller before its shared end: `SetDesiredFacing`
    /// (0x00A638B0, CALL at 0x00746E49) of the zero vector, which only zeroes the desired facing (+0x8C..+0x94: the
    /// length test's first branch) and so drops the standing ask with it, then `SetState(0)` (0x00A63800, CALL at
    /// 0x00746E52): idle, with the speed, the drive and the move target zeroed where the state changes, and no stop
    /// clip left asked (as [`Self::drop_walk`]'s `SetState(0)`). Unlike `DropWalk` the path is not touched. Every
    /// turn's end runs it, whatever its status; the shared end's stop (`RequestStop` 0x00A63AC0) then finds the state 0
    /// and asks nothing.
    pub fn turn_end(&mut self) {
        self.desired_facing = Vec3::ZERO;
        self.turning = None;
        self.set_state(Motion::Idle);
        self.stop_pending = false;
    }

    /// Its facing, the engine's bearing in degrees (-180 to 180, 0 along +y, counter-clockwise): `Vector3::ToAngle`
    /// (0x004EE570) of its orientation, as the model's turn takes it.
    pub fn facing(&self) -> f32 {
        self.orientation.to_angle()
    }

    /// One call of `MovementController::SetDesiredFacing` (0x00A638B0) with `direction`, as a script's facing apply
    /// makes it (0x00655170, for an active creature): the desired facing (+0x90) is written whatever the state, cleared
    /// for a direction of no length; off the facing by more than [`TURN_ANGLE`], a controller standing idle (state 0)
    /// and free (not drawn, or no root-motion clip held) goes to the standing turn (`SetState(4)`, 0x00A6398D), and its
    /// clip's angle and side are answered. In any other state nothing more is done: a walk's follower writes its own
    /// desired facing over it at its next step (`FollowPath` 0x00A64350), a stop turns on toward it
    /// (`TurnTowardMovement` 0x00A63B20 reads +0x90 in state 3) and asks it again at its end (0x00A64591), a standing
    /// turn under way goes on to it. The call is made once: an idle controller held by a root-motion clip keeps the
    /// desired facing and never turns to it.
    pub fn set_desired_facing_once(
        &mut self,
        direction: Vec3,
        drawn: bool,
        root_clip_held: bool,
    ) -> Option<StandingTurn> {
        let set = self.record_desired_facing(direction, drawn, root_clip_held);
        match set {
            DesiredFacing::Turn(desired) => Some(self.enter_standing_turn(desired)),
            DesiredFacing::Held(_) | DesiredFacing::Faced(_) | DesiredFacing::Cleared => None,
        }
    }

    /// The standing ask ([`Self::turning`]) put to `SetDesiredFacing` (0x00A638B0, [`set_desired_facing`]) while the
    /// controller stands idle: the desired facing (+0x8C) written whatever comes of it; off by more than [`TURN_ANGLE`]
    /// with the controller free (not drawn, or no root-motion clip held) the standing turn begins (`SetState(4)`) and
    /// its clip's angle and side are answered, as `EnterTurnInPlace` (0x00A6AFF0) reads them from the anim input
    /// (`PushAnimInput` 0x00A63520: the desired facing at +0x20, the facing at +0x30): `Vector3::AngleBetween`
    /// (0x004D4C90) and the turn bit of `ComputeMoveFlags` (0x00A6A0B0). Held for a busy controller; dropped where
    /// faced or cleared.
    pub fn ask_turn(&mut self, drawn: bool, root_clip_held: bool) -> Option<StandingTurn> {
        let asked = self.turning?;
        let set = self.record_desired_facing(asked, drawn, root_clip_held);
        match set {
            DesiredFacing::Turn(desired) => Some(self.enter_standing_turn(desired)),
            DesiredFacing::Held(_) => None,
            DesiredFacing::Faced(_) | DesiredFacing::Cleared => {
                self.turning = None;
                None
            }
        }
    }

    fn record_desired_facing(&mut self, direction: Vec3, drawn: bool, root_clip_held: bool) -> DesiredFacing {
        let set = set_desired_facing(
            direction,
            self.orientation,
            self.motion == Motion::Idle,
            drawn,
            root_clip_held,
        );
        self.desired_facing = set.desired();
        set
    }

    fn enter_standing_turn(&mut self, desired: Vec3) -> StandingTurn {
        self.set_state(Motion::Turning);
        StandingTurn {
            degrees: self.orientation.angle_between(desired),
            left: turns_left(self.orientation, desired),
        }
    }

    /// The way `TurnTowardMovement` (0x00A63B20) turns the orientation this frame: none while idle (state 0,
    /// 0x00A63B9C), nor toward nothing; with a move target `aim`, `DirectionToTarget` (0x00A63770) of its strike point,
    /// in place of the desired facing (0x00A63B55); else the desired facing (+0x8C).
    pub fn turn_target(&self, aim: Option<Vec3>) -> Option<Vec3> {
        if self.motion == Motion::Idle {
            return None;
        }
        aim.or_else(|| (self.desired_facing != Vec3::ZERO).then_some(self.desired_facing))
    }

    /// The facing the frame's turn leaves (`TurnTowardMovement` 0x00A63B20 on the frame's orientation, +0x10 of the
    /// `MoveUpdateFrame`), where `MovementController::Update` (0x00A644E0) turns: in states 3 and 4 at once; in states
    /// 1 and 2 at the end of `StepPosition` (0x00A63D50) for a driven controller (+0xF4) or of `FollowPath`
    /// (0x00A64350, called only for a path with points, `GetPathPointCount`); none in state 0. Toward
    /// [`Self::turn_target`] of `aim` by the fast turn for the frame's `ms`.
    ///
    /// The turn goes to the frame, not to [`Self::orientation`]: the controller's own facing (+0xA0) is the copy the
    /// update made at its head, which the anim input carries for the rest of the update (`PushAnimInput` 0x00A63520)
    /// and `SetDesiredFacing` (0x00A638B0) compares with. The creature takes the frame's facing after the update
    /// (`SetOrientation` 0x00694CE0 at 0x006BBA45, or the root motion's `AddRotation` at 0x006BBB2A while a clip is
    /// held).
    pub fn frame_turn(&self, aim: Option<Vec3>, ms: i32) -> Option<Vec3> {
        let turns = match self.motion {
            Motion::Idle => false,
            Motion::Stopping | Motion::Turning => true,
            Motion::Moving => self.driven || !self.path.is_empty(),
        };
        let toward = self.turn_target(aim).filter(|_| turns)?;
        Some(fast_turn(self.orientation, toward, ms))
    }

    /// The standing turn's end (`MovementController::Update` 0x00A644E0, state 4, 0x00A645B3..0x00A645FD): with the
    /// desired facing zero (`IsZeroXYZ` 0x0062EA50) or faced within [`TURN_ANGLE`] (`Vector3::AngleBetween` 0x004D4C90
    /// of the frame's orientation, `facing`, the one this frame's turn left ([`Self::frame_turn`]), and +0x8C under the
    /// double at 0x00B596E0; a NaN angle goes on turning, the `JP` at 0x00A645DE), and the controller free,
    /// `SetState(0)`; the ask is answered and dropped. Free is the same test `SetDesiredFacing` makes: the byte +0x74
    /// clear (`drawn`, 0x00A645E0), or no root-motion clip held (the anim controller's +0x10 null or its +0xC0 zero,
    /// 0x00A645E6..0x00A645F7: `root_clip_held`). A creature not drawn ends its turn once faced, a clip held or not.
    pub fn end_turn_when_faced(&mut self, drawn: bool, root_clip_held: bool, facing: Vec3) {
        if self.motion == Motion::Turning
            && (!drawn || !root_clip_held)
            && (self.desired_facing == Vec3::ZERO || facing.angle_between(self.desired_facing) < TURN_ANGLE)
        {
            self.set_state(Motion::Idle);
            self.turning = None;
        }
    }

    /// Part of `CSSubActionHandler::TurnToward` (0x007A51F0), the movement controller's while the turn goes on: the way
    /// asked (`SetDesiredFacing` 0x00A638B0, the call at 0x007A5336) and, where the byte at the controller's +0x74 is
    /// clear (`CMP byte ptr [EDI+0x74], 0` at 0x007A534A), one `MovementController::Update` (0x00A644E0, the call at
    /// 0x007A53D6) on a copy of the creature's frame, whose facing the creature takes (`SetOrientation`, 0x007A53E2):
    /// answered for the caller to give the creature, none where no update ran.
    /// That byte is the creature's +0xAA4 (the controller sits at creature +0xA30), the one `CCCreature::SetVisible`
    /// stores its argument in (0x006AA8E2); the move update tests it too (0x007A94EC). A creature drawn has its
    /// controller stepped by its own update alone (the anim controller's, the app's walk), where the standing ask
    /// ([`Self::turning`]) is put to `SetDesiredFacing` ([`Self::ask_turn`]); one not drawn gets the ask and the step
    /// here, in the command's step. Every turn's run comes here: a turn command's (sub-actions 39, 40 and 42) and the
    /// turn to face of an attack or a use.
    ///
    /// The step is the controller's whole update of a creature not drawn ([`Self::update_undrawn`]), whatever its
    /// state, on the frame the exe copies (0x007A534E..0x007A53D1): the creature's update milliseconds (the frame's
    /// +0x30, `ObjectTimer` +8, whole), its place, its pace (`GetSpeed` 0x00A63120) and the way to its move target's
    /// strike point where it has one (`DirectionToTarget` 0x00A63770, in place of the desired facing):
    /// - from idle the ask has begun the standing turn (state 4, the angle over [`TURN_ANGLE`]), which turns by
    ///   `TurnTowardMovement` ([`fast_turn`]) and ends once the creature faces the way;
    /// - a stop the walk before the turn asked (state 3, `RequestStop` 0x00A63AC0 at the walk's arrival) turns the same
    ///   way and is over in this update (`SetState(0)` at the update's tail, a creature not drawn having no stop clip),
    ///   its own `SetDesiredFacing` asking the standing turn the next run begins. Nothing else updates the controller
    ///   of a creature not drawn once its walk is done, so the stop ends here or never;
    /// - a controller still moving (states 1 and 2) is stepped along its path or its drive, and turns as that step
    ///   turns it.
    ///
    /// A controller whose movement is off is asked the way and not updated (the update answers at its head for one not
    /// enabled, 0x00A644E0). Only the orientation is taken: the step's place is dropped, as the exe's is.
    ///
    /// The move target the exe sets between the ask and the step (`SetMoveTarget`, the call at 0x007A5345) is the
    /// caller's, which knows the turn's object.
    pub fn turn_toward_step(
        &mut self,
        game: &Game<'_>,
        object: u32,
        toward: Vec3,
        drawn: bool,
        ms: i32,
        combat_speed: bool,
    ) -> Option<Vec3> {
        // A creature not drawn holds no root-motion clip.
        const NO_CLIP_HELD: bool = false;

        self.turning = Some(toward);
        if drawn {
            return None;
        }
        self.set_desired_facing_once(toward, drawn, NO_CLIP_HELD); // 0x007A5336
        let world = &*game.world;
        if !world.movement_enabled(object) {
            return None;
        }
        let position = world.place(object)?.position;
        let pace = self
            .speed_column(combat_speed)
            .map_or(0.0, |column| movement::get_speed(world, game.tables, object, column));
        let target = self.move_target;
        let aim = |from: Vec3| target.map(|t| strafe::direction_to_target(from, strafe::aim_point(world, t, from)));
        let mut frame = UndrawnFrame {
            ms,
            position,
            pace,
            in_combat: combat_speed,
            aim: &aim,
        };
        self.update_undrawn(&mut frame); // 0x007A53D6
        Some(self.orientation)
    }

    /// The standing states' share of [`Self::turn_toward_step`] (states 3 and 4, which read no place, pace or move
    /// target) on a bare controller with no world. No command or carrier calls it: every turn in the game goes through
    /// [`Self::turn_toward_step`], and this is what the movement contract test of a standing creature's turn steps.
    pub fn turn_toward_update(&mut self, drawn: bool, toward: Vec3, ms: i32) {
        // A creature not drawn holds no root-motion clip.
        const NO_CLIP_HELD: bool = false;

        self.turning = Some(toward);
        if drawn {
            return;
        }
        self.set_desired_facing_once(toward, drawn, NO_CLIP_HELD); // 0x007A5336
        if !matches!(self.motion, Motion::Stopping | Motion::Turning) {
            return;
        }
        let mut frame = Frame {
            ms,
            // The states 3 and 4 read no place, and the one the update writes is dropped.
            position: Vec3::ZERO,
            orientation: self.orientation,
            ground_normal: Vec3::ZERO,
            pace: 0.0,
            in_combat: false,
            drawn,
            aim: &|_| None,
        };
        self.update(&mut frame, None); // 0x007A53D6
    }

    /// Part of `CSSubActionHandler::TurnToward` (0x007A51F0), the movement controller's where a run finds the creature
    /// within a degree of the way with the turn begun: the move target let go (`ClearMoveTarget` 0x00742D30, the call
    /// at 0x007A53FC) and the stop asked (`RequestStop` 0x00A63AC0, the call at 0x007A5403: a standing turn, state 4,
    /// goes idle at once; a controller moving, states 1 and 2, goes to its stop; idle and stopping are left). The
    /// standing ask ([`Self::turning`]) goes with it, the turn being done.
    pub fn turn_toward_done(&mut self) {
        self.clear_move_target();
        self.request_stop();
        self.turning = None;
    }
}

/// A standing turn begun (state 4): the angle in degrees and the side its clip is chosen by (`EnterTurnInPlace`
/// 0x00A6AFF0).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StandingTurn {
    pub degrees: f32,
    pub left: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// A controller facing +y in `motion`.
    fn controller_in(motion: Motion) -> MovementController<()> {
        let mut c = MovementController {
            orientation: Vec3::Y,
            ..MovementController::default()
        };
        c.set_state(motion);
        c
    }

    /// Fixture: a frame's whole milliseconds.
    const MS: i32 = 33;

    /// A world of one creature in an area, at the origin.
    fn lone() -> (World, u32) {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let creature = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        (world, creature)
    }

    /// `TurnToward` (0x007A51F0) for a creature not drawn whose walk left it stopping (state 3): the run's update
    /// (0x007A53D6, `MovementController::Update` 0x00A644E0) turns it by the frame's share and ends the stop in that
    /// same update (`SetState(0)` for a controller whose +0x74 is clear); the next run begins the standing turn (state
    /// 4), and the runs after it turn the creature to the way and leave it idle. Each run answers the facing the
    /// creature takes (`SetOrientation`, 0x007A53E2).
    #[test]
    fn turn_toward_0x007a51f0_ends_the_stop_of_a_creature_not_drawn_and_turns_it() {
        let (mut world, creature) = lone();
        let game = Game::bare(&mut world);
        let mut c = controller_in(Motion::Stopping);
        let turned = c.turn_toward_step(&game, creature, Vec3::X, false, MS, false);
        assert_eq!(
            turned,
            Some(fast_turn(Vec3::Y, Vec3::X, MS)),
            "the stop turns toward the way"
        );
        assert_eq!(turned, Some(c.orientation));
        assert_eq!(c.motion, Motion::Idle, "the stop is over in the update that found it");
        assert_eq!(c.turning, Some(Vec3::X), "the standing turn is asked");
        c.turn_toward_step(&game, creature, Vec3::X, false, MS, false);
        assert_eq!(c.motion, Motion::Turning, "the next run begins the standing turn");
        let mut runs = 2;
        while c.motion != Motion::Idle {
            assert!(runs < 200, "the turn never ended: {:?}", c.orientation);
            c.turn_toward_step(&game, creature, Vec3::X, false, MS, false);
            runs += 1;
        }
        assert!(c.orientation.angle_between(Vec3::X) < TURN_ANGLE, "{:?}", c.orientation);
    }

    /// `TurnToward` (0x007A51F0) for a creature drawn (the byte +0x74 set, 0x007A534A): the way is asked and no update
    /// is run on it, whatever its state; its own update turns it.
    #[test]
    fn turn_toward_0x007a51f0_only_asks_a_creature_drawn() {
        let (mut world, creature) = lone();
        let game = Game::bare(&mut world);
        for motion in [Motion::Idle, Motion::Moving, Motion::Stopping, Motion::Turning] {
            let mut c = controller_in(motion);
            assert_eq!(
                c.turn_toward_step(&game, creature, Vec3::X, true, MS, false),
                None,
                "{motion:?}"
            );
            assert_eq!((c.orientation, c.motion), (Vec3::Y, motion), "{motion:?}");
            assert_eq!(c.turning, Some(Vec3::X), "{motion:?}");
        }
    }

    /// When a turn's run steps a creature not drawn that is still walking its path, the movement controller shall be
    /// updated as in any other state, and the creature shall take the facing that update leaves. [TurnToward
    /// 0x007A51F0: the update at 0x007A53D6 follows the test of +0x74 alone, whatever the state; `SetOrientation` at
    /// 0x007A53E2]
    #[test]
    fn turn_toward_0x007a51f0_steps_a_creature_not_drawn_that_is_still_walking() {
        let (mut world, creature) = lone();
        let game = Game::bare(&mut world);
        let mut c = controller_in(Motion::Moving);
        c.path = vec![Vec3::ZERO, Vec3::new(8.0, 0.0, 0.0)];
        c.next = 1;
        let turned = c.turn_toward_step(&game, creature, Vec3::X, false, MS, false);
        assert_eq!(turned, Some(c.orientation));
        assert!(
            c.orientation.angle_between(Vec3::X) < Vec3::Y.angle_between(Vec3::X),
            "the walk's step turned it toward its way: {:?}",
            c.orientation
        );
    }

    /// While a creature's movement controller is off, a turn's run shall ask the way of it and update nothing.
    /// [TurnToward 0x007A51F0: `SetDesiredFacing` at 0x007A5336 is called before the update, which answers at its head
    /// for a controller not enabled, 0x00A644E0]
    #[test]
    fn turn_toward_0x007a51f0_asks_and_does_not_update_a_controller_that_is_off() {
        let (mut world, creature) = lone();
        world.set_movement_enabled(creature, false);
        let game = Game::bare(&mut world);
        let mut c = controller_in(Motion::Stopping);
        assert_eq!(c.turn_toward_step(&game, creature, Vec3::X, false, MS, false), None);
        assert_eq!((c.orientation, c.motion), (Vec3::Y, Motion::Stopping));
        assert_eq!(c.desired_facing, Vec3::X, "the way is asked");
    }

    /// `TurnToward` (0x007A51F0) done after a turn begun: `ClearMoveTarget` (0x007A53FC) whatever the state, then
    /// `RequestStop` (0x00A63AC0 at 0x007A5403): state 4 to 0, states 1 and 2 to 3, states 0 and 3 left.
    #[test]
    fn turn_toward_0x007a51f0_done_clears_the_move_target_and_asks_the_stop() {
        for (from, to) in [
            (Motion::Turning, Motion::Idle),
            (Motion::Moving, Motion::Stopping),
            (Motion::Stopping, Motion::Stopping),
            (Motion::Idle, Motion::Idle),
        ] {
            let mut c = controller_in(from);
            c.take_move_target(Some(7));
            c.turning = Some(Vec3::X);
            c.turn_toward_done();
            assert_eq!((c.motion, c.move_target, c.turning), (to, None, None), "{from:?}");
        }
    }
}
