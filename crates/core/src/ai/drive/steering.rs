//! The player's steering as the exe computes it (`PlayerSteering`, #337): what it reads of the keys, how it turns its
//! direction, what it keeps from frame to frame and when it asks the drive again. The app's `drive_leader` reads the keys
//! and the camera and drives the leader by it.
//!
//! Read in DAOrigins.exe (GOG), with the address library's names:
//! - `PlayerSteering::ReadInput` 0x00763A00: each pressed way (W, S, E or D with the act button, Q or A with it) counts 1.0
//!   when the party runs (party +0x4A8), else the walk constant 0.5 (0x00AE7104); the result is (right - left, forward - back).
//! - `UpdateDirection` 0x00763CD0 normalizes it (keeping the length, +0x20), limits its turn (`LimitTurnRate` 0x00763850) and
//!   keeps it (+0x10) for the next frame; the length above 0.95 is the move's run flag (0x007636A0: `length > 0.95 &&
//!   !backward`; the backward flag +0x24 is only ever cleared).
//! - `LimitTurnRate` 0x00763850 turns the direction toward the new one by at most 360 degrees a second (0x00C0D5B0), unless
//!   the two are 100 degrees or more apart (0x00C0D5B4), or either is zero, or they are the same: then the new one at once.
//! - `ApplySteering` 0x007636A0 turns the direction into a heading by the camera's yaw (0x006C21C0); S is a direction 180
//!   degrees from the camera's way, so the creature runs toward the camera and never backward.

use crate::input::tables::NumberedInput;
use crate::math::Vec3;
use crate::math::angle::{HALF_TURN, RADIANS_PER_DEGREE, wrap_degrees};

/// The walk's scale of a pressed way (0x00AE7104); a run's is 1.0.
pub const WALK_SCALE: f32 = 0.5;
/// How fast the direction turns toward the new one, degrees a second (`s_maxTurnDegreesPerSecond`, 0x00C0D5B0).
pub const TURN_RATE: f32 = 360.0;
/// From this angle between the old direction and the new one the new one is taken at once, degrees (0x00C0D5B4).
pub const SNAP_ANGLE: f32 = 100.0;
/// The top of the range `ApplySteering` wraps the camera's yaw and the heading into: `Angle::Wrap(x, 0, [0x00AF2670])`
/// (0x007636A0: 0x00763712 pushes the float, 0x00763724 the zero).
pub const STEERING_WRAP_MAX: f32 = 360.0;
/// The bottom of that range, the `FLDZ` at 0x00763722.
pub const STEERING_WRAP_MIN: f32 = 0.0;
/// The length above which the steering's direction is made a unit vector (0x00B1CEEC, compared at 0x00763DCE).
pub const UNIT_LENGTH: f32 = 1e-6;

/// The effects' flags under which `ReadInput` reads no key (`TEST AL, 0x81` at 0x00763A1D, of `GetEffectsFlags` 0x00A64740):
/// `EFFECT_FLAG_DISABLE_MOVEMENT` and `EFFECT_FLAG_DISABLE_INPUT`.
pub const KEYS_DISABLED: i32 =
    crate::game::combat::attack::swing::FLAG_MOVEMENT_DISABLED | crate::game::effects::FLAG_DISABLE_INPUT;

/// `PlayerSteering::ReadInput` (0x00763A00): the keys' direction, (right - left, forward - back, 0), each way pressed worth
/// 1.0 when the party runs (party +0x4A8, `run`), else [`WALK_SCALE`]. `down` is `Input::IsDown` (0x00892340) of a numbered
/// input. Forward is `MoveCharacterForward` (2) or `LookAndRunForward` (6), back `MoveCharacterBackward` (3); right is
/// `MoveCharacterRight` (5), or `MoveCameraRight` (27) with `CameraControlMode` (14) down, left `MoveCharacterLeft` (4), or
/// `MoveCameraLeft` (26) with 14. Nothing (the zero its caller set, 0x00763CE9..0x00763CFA) where the controlled creature's
/// effects' flags hold either of [`KEYS_DISABLED`] (0x00763A1F).
/// Left out: its return where the creature has no party (`GetParty` 0x006A2CC0, 0x00763A2E): the game's party is there
/// whenever a creature is controlled.
pub fn read_input(down: impl Fn(NumberedInput) -> bool, run: bool, effects_flags: i32) -> Vec3 {
    if effects_flags & KEYS_DISABLED != 0 {
        return Vec3::ZERO;
    }
    let camera = down(NumberedInput::CameraControlMode);
    let forward = down(NumberedInput::MoveCharacterForward) || down(NumberedInput::LookAndRunForward);
    let back = down(NumberedInput::MoveCharacterBackward);
    let right = down(NumberedInput::MoveCharacterRight) || (down(NumberedInput::MoveCameraRight) && camera);
    let left = down(NumberedInput::MoveCharacterLeft) || (down(NumberedInput::MoveCameraLeft) && camera);
    let each = |on: bool| match (on, run) {
        (false, _) => 0.0,
        (true, true) => 1.0,
        (true, false) => WALK_SCALE,
    };
    Vec3::new(each(right) - each(left), each(forward) - each(back), 0.0)
}

/// `UpdateDirection`'s read (0x00763CD0): the keys' direction `wanted` as the steering takes it, with its length
/// (0x00763D99 to 0x00763DCA). Above [`UNIT_LENGTH`] it is `Vector3::Normalized` (0x00451A30, the call at 0x00763DE9),
/// which answers its (1, 0, 0) for a length up to a thousandth; at or under it the direction is kept as read (the jump
/// at 0x00763DDD). Any key direction puts the camera rig's trail back to the rigid yaw (rig +0 = 0, +4 = -1.0,
/// 0x00763D89..0x00763D92).
/// Left out: with no key direction the exe takes the analog axes instead (`ReadAnalogAxes` 0x00763C10, inputs 0 and 1 through
/// `Input::FloatValue` 0x008925B0, at 0x00763D2D), and one that is not zero, with `s_skipRamp` (0x00C371B9) clear, starts the
/// trail's 0.5 s countdown where there is none and the trail is off (0x00763D64..0x00763D82). Paragon's inputs carry no
/// float value for a numbered input, so the axes have no source here; [`super::steering_input`] and [`super::analog_axes`]
/// hold the rule for when one exists.
pub fn read_direction(wanted: Vec3, trail: &mut crate::camera::Trail) -> (Vec3, f32) {
    if wanted != Vec3::ZERO {
        trail.clear();
    }
    let length = wanted.length();
    let unit = if length > UNIT_LENGTH {
        wanted.normalized()
    } else {
        wanted
    };
    (unit, length)
}

/// What `PlayerSteering` keeps from frame to frame (`PlayerSteering` +0x10 to +0x38) and its "changed" flag (+0x25), which
/// decides whether `ApplySteering` (0x007636A0) asks `SteerDrive` again (0x00763CD0, 0x007636A0): the changed flag is set by
/// a kept direction that differs from this frame's, a backward flag (never set), a length (+0x20, before the direction was
/// made a unit) that differs, a camera yaw (+0x30, taken in `ApplySteering` unless free look holds it), a heading (+0x34) or a
/// facing (+0x38) that differs; `Update` (0x00764150) clears it after each frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlayerSteering {
    /// The direction kept (+0x10 to +0x18), a unit vector or zero.
    pub direction: Vec3,
    /// Its length before it was made a unit (+0x20).
    pub length: f32,
    /// The camera's yaw as the steering last took it (+0x30), degrees from 0 to 360.
    pub yaw: f32,
    pub heading: f32,
    pub facing: f32,
    pub changed: bool,
}

impl PlayerSteering {
    /// `PlayerSteering::LimitTurnRate` (0x00763850): the direction `new` (a unit vector, or zero) as the steering takes it
    /// after the kept one (+0x10), `dt` seconds on. `new` as it is where either is zero (the squared lengths' tests at
    /// 0x007638C6 and before), where their dot is at or under the cosine of [`SNAP_ANGLE`] (the degrees times the double
    /// at 0x00AF14C0, 0x007638F2; the compare at 0x0076390D) or 1 or more (0x0076391E). Else the kept one's `ToAngle`
    /// (0x004EE570) moved toward `new`'s by their difference wrapped into -180 to 180 (`Angle::Wrap`), by at most
    /// [`TURN_RATE`] x `dt` degrees, and made a direction again by `Vector3::FromAngle` (0x004EAE30). The exe also leaves
    /// `new` alone where the rate is 0 or less (0x0076385B); the rate is a constant above it.
    pub fn limit_turn_rate(&self, new: Vec3, dt: f32) -> Vec3 {
        let previous = self.direction;
        if new.length_squared() <= 0.0 || previous.length_squared() <= 0.0 {
            return new;
        }
        let dot = previous.dot(new);
        let snap = f64::from((f64::from(SNAP_ANGLE) * RADIANS_PER_DEGREE) as f32).cos() as f32;
        if dot <= snap || dot >= 1.0 {
            return new;
        }
        let from = previous.to_angle();
        let turn = wrap_degrees(new.to_angle() - from, -HALF_TURN, HALF_TURN);
        let most = TURN_RATE * dt;
        // 0x00763965 to 0x007639A3: a turn of 0 or less is held at `from - most`, a positive one at `from + most`.
        let angle = if turn <= 0.0 {
            (turn + from).max(from - most)
        } else {
            (from + turn).min(from + most)
        };
        Vec3::from_angle(angle)
    }

    /// `UpdateDirection`'s tail (0x00763CD0): the frame's direction and length kept, the flag set by a difference from the last.
    pub fn keep_direction(&mut self, direction: Vec3, length: f32) {
        self.changed |= direction != self.direction;
        self.changed |= self.length != length;
        self.direction = direction;
        self.length = length;
    }

    /// `ApplySteering` (0x007636A0), for a direction that is not zero: the camera's yaw in degrees (`GetYawDegrees` wrapped to 0
    /// to 360; `None` while free look holds the last), the heading the direction and the yaw make, the facing (the heading: the
    /// backward flag that would turn it 180 degrees is never set), and the drive asked for where anything changed or the
    /// creature is not driven (+0xB24). `run` is the length above 0.95 (0x00B1CEF0).
    pub fn apply_steering(&mut self, camera_yaw: Option<f32>, driven: bool) -> Option<super::Steer> {
        if let Some(yaw) = camera_yaw {
            // 0x007636A0: `Angle::Wrap(GetYawDegrees, 0, [0x00AF2670])` (360.0).
            let yaw = wrap_degrees(yaw, STEERING_WRAP_MIN, STEERING_WRAP_MAX);
            if self.yaw != yaw {
                self.yaw = yaw;
                self.changed = true;
            }
        }
        // The heading is wrapped into 0 to 360, not -180 to 180: `Angle::Wrap(ToAngle(+0x10) + yaw, 0, [0x00AF2670])`, the CALL at
        // 0x0076373B (0x004EDD70); the facing is the same value.
        let heading = wrap_degrees(
            self.direction.to_angle() + self.yaw,
            STEERING_WRAP_MIN,
            STEERING_WRAP_MAX,
        );
        if self.heading != heading {
            self.heading = heading;
            self.changed = true;
        }
        if self.facing != heading {
            self.facing = heading;
            self.changed = true;
        }
        (self.changed || !driven).then(|| super::Steer {
            heading,
            facing: heading,
            yaw: self.yaw,
            run: super::runs(self.length),
        })
    }

    /// `PlayerSteering::Update`'s stop (0x00764150, 0x00764190): the steering (its kept direction, +0x10 to +0x18) is nothing
    /// and the creature is driven (+0xB24). A creature walking a path that a click gave it is not (the drive's own flag, set
    /// by `Drive` 0x007A8E77), so keys let go do not stop it. The test is the state each frame, not the frame the keys went
    /// up: a frame the steering did not run (a conversation's, a pause) is made up when it does. `StopIfNoInput` (0x00763C90,
    /// from `GameModeExplore::OnPausedChanged` 0x0070B950 when the game goes on) makes the same test of the direction the
    /// last update kept.
    /// INFERRED (#169): the test of `g_clientExoApp` +0x100 beside it (0x00764186, the stop only where it is 0) is not read: that
    /// field is taken as 0.
    pub fn ends_drive(direction: Vec3, driven: bool) -> bool {
        direction == Vec3::ZERO && driven
    }
}

#[cfg(test)]
mod tests {
    use super::super::{runs, wrap};
    use super::*;
    use crate::camera::Trail;

    /// `PlayerSteering::Update` (0x00764150): the steering nothing ends a drive only while the creature is driven (+0xB24).
    #[test]
    fn keys_let_go_end_a_drive_only_while_driven() {
        assert!(PlayerSteering::ends_drive(Vec3::ZERO, true));
        assert!(!PlayerSteering::ends_drive(Vec3::ZERO, false));
        assert!(!PlayerSteering::ends_drive(Vec3::Y, true));
    }

    /// 0x00764174..0x00764190: any component of the kept direction (+0x10, +0x14, +0x18) not 0 takes `ApplySteering`
    /// (0x007641BC), driven or not: no stop.
    #[test]
    fn update_any_component_not_zero_steers_and_never_stops() {
        for direction in [Vec3::X, Vec3::Y, Vec3::Z, Vec3::new(0.0, 0.0, -1.0)] {
            for driven in [false, true] {
                assert!(!PlayerSteering::ends_drive(direction, driven), "{direction:?} {driven}");
            }
        }
    }

    /// `TEST AH, 0x44` / `JP` jumps on unordered: a NaN component is not zero, so it steers and does not stop.
    #[test]
    fn update_a_nan_component_is_not_zero() {
        for direction in [
            Vec3::new(f32::NAN, 0.0, 0.0),
            Vec3::new(0.0, f32::NAN, 0.0),
            Vec3::new(0.0, 0.0, f32::NAN),
        ] {
            assert!(!PlayerSteering::ends_drive(direction, true), "{direction:?}");
        }
    }

    /// `FCOM` holds -0.0 equal to 0.0: a direction of negative zeros is nothing, and a driven creature is stopped.
    #[test]
    fn update_negative_zeros_are_zero() {
        assert!(PlayerSteering::ends_drive(Vec3::new(-0.0, -0.0, -0.0), true));
        assert!(PlayerSteering::ends_drive(Vec3::new(-0.0, 0.0, -0.0), true));
        assert!(!PlayerSteering::ends_drive(Vec3::new(-0.0, -0.0, -0.0), false));
    }

    /// Only +0x10 to +0x18 are compared: the length kept (+0x20) does not decide the stop.
    #[test]
    fn update_the_length_does_not_decide_the_stop() {
        let mut kept = PlayerSteering::default();
        kept.keep_direction(Vec3::ZERO, 1.0);
        assert!(PlayerSteering::ends_drive(kept.direction, true));
        kept.keep_direction(Vec3::Y, 0.0);
        assert!(!PlayerSteering::ends_drive(kept.direction, true));
    }

    /// 0x0076416D before 0x00764172: the test reads the direction `UpdateDirection` has just kept, so the frame the keys go
    /// up a driven creature is stopped, though the direction kept before was not zero; and the frame they go down it steers.
    #[test]
    fn update_tests_the_direction_kept_this_frame() {
        let mut kept = PlayerSteering::default();
        kept.keep_direction(Vec3::Y, 1.0);
        kept.changed = false;
        let mut trail = Trail::default();
        let (unit, length) = read_direction(Vec3::ZERO, &mut trail);
        let direction = kept.limit_turn_rate(unit, 0.05);
        kept.keep_direction(direction, length);
        assert!(PlayerSteering::ends_drive(kept.direction, true));
        let (unit, length) = read_direction(Vec3::new(0.0, 1.0, 0.0), &mut trail);
        let direction = kept.limit_turn_rate(unit, 0.05);
        kept.keep_direction(direction, length);
        assert!(!PlayerSteering::ends_drive(kept.direction, true));
    }

    /// 0x007641B2, 0x007641C3: `Update` clears the changed flag (+0x25) after each frame, so the next frame like it, driven,
    /// asks no drive; a flag left set would ask it again every frame.
    #[test]
    fn update_the_changed_flag_cleared_each_frame_asks_no_drive_again() {
        let mut kept = PlayerSteering::default();
        kept.keep_direction(Vec3::Y, 1.0);
        assert!(kept.apply_steering(Some(30.0), false).is_some());
        kept.changed = false;
        kept.keep_direction(Vec3::Y, 1.0);
        assert!(kept.apply_steering(Some(30.0), true).is_none());
        // The flag not cleared: the same frame asks again.
        kept.changed = true;
        kept.keep_direction(Vec3::Y, 1.0);
        assert!(kept.apply_steering(Some(30.0), true).is_some());
    }

    /// 0x00763D89..0x00763D92: a key direction clears the trail (following off, countdown -1), on or counting down.
    #[test]
    fn a_key_direction_clears_the_trail() {
        let mut trail = Trail {
            following: true,
            wait: 0.25,
        };
        read_direction(Vec3::new(0.0, 0.5, 0.0), &mut trail);
        assert!(!trail.following);
        assert_eq!(trail.wait, -1.0);
        let mut trail = Trail {
            following: false,
            wait: 0.25,
        };
        read_direction(Vec3::new(-1.0, 0.0, 0.0), &mut trail);
        assert_eq!(trail.wait, -1.0);
    }

    /// 0x00763D97: no key direction leaves the trail as it was.
    #[test]
    fn no_key_direction_leaves_the_trail() {
        let on = Trail {
            following: true,
            wait: 0.25,
        };
        let mut trail = on;
        read_direction(Vec3::ZERO, &mut trail);
        assert_eq!(trail, on);
    }

    /// 0x00763D99..0x00763DCA: the length is that of the direction as read, not of the unit made from it.
    #[test]
    fn the_length_is_the_directions_as_read() {
        let mut trail = Trail::default();
        assert_eq!(read_direction(Vec3::new(0.0, 0.5, 0.0), &mut trail).1, 0.5);
        assert_eq!(read_direction(Vec3::new(-1.0, 0.0, 0.0), &mut trail).1, 1.0);
        let (_, length) = read_direction(Vec3::new(1.0, 1.0, 0.0), &mut trail);
        assert!((length - 2.0f32.sqrt()).abs() < 1e-6);
        assert_eq!(read_direction(Vec3::ZERO, &mut trail).1, 0.0);
    }

    /// 0x00763DCE..0x00763DF4: a direction longer than 1e-6 is made a unit vector by `Vector3::Normalized` (0x00451A30),
    /// whose own floor is a thousandth: between the two it answers (1, 0, 0), whatever the direction.
    #[test]
    fn the_direction_is_normalized_above_the_threshold() {
        let mut trail = Trail::default();
        let (unit, _) = read_direction(Vec3::new(0.5, 0.5, 0.0), &mut trail);
        assert!((unit.length() - 1.0).abs() < 1e-6);
        assert!((unit.x - unit.y).abs() < 1e-6);
        assert_eq!(read_direction(Vec3::new(0.0, 0.5, 0.0), &mut trail).0, Vec3::Y);
        let (unit, _) = read_direction(Vec3::new(0.0, UNIT_LENGTH * 2.0, 0.0), &mut trail);
        assert_eq!(
            unit,
            Vec3::X,
            "just above the threshold: Normalized's answer for one too short"
        );
    }

    /// The jump at 0x00763DDD: a direction no longer than 1e-6 is kept as read, not made zero.
    #[test]
    fn a_direction_under_the_threshold_is_kept_as_read() {
        let mut trail = Trail::default();
        let tiny = Vec3::new(0.0, UNIT_LENGTH / 2.0, 0.0);
        let (unit, length) = read_direction(tiny, &mut trail);
        assert_eq!(unit, tiny);
        assert!((length - UNIT_LENGTH / 2.0).abs() < 1e-9);
        assert_eq!(read_direction(Vec3::ZERO, &mut trail), (Vec3::ZERO, 0.0));
    }

    /// 0x00763E15..0x00763E31: a direction one float step from the kept one counts as changed (exact compare).
    #[test]
    fn a_direction_differing_by_one_float_step_is_a_change() {
        let mut kept = PlayerSteering::default();
        kept.keep_direction(Vec3::Y, 1.0);
        kept.changed = false;
        kept.keep_direction(Vec3::Y, 1.0);
        assert!(!kept.changed);
        kept.keep_direction(Vec3::new(0.0, f32::from_bits(1.0f32.to_bits() - 1), 0.0), 1.0);
        assert!(kept.changed);
    }

    /// 0x00763E2A..0x00763E4E: a length that differs, a NaN included, is a change.
    #[test]
    fn a_length_that_differs_or_is_nan_is_a_change() {
        let mut kept = PlayerSteering::default();
        kept.keep_direction(Vec3::Y, 1.0);
        kept.changed = false;
        kept.keep_direction(Vec3::Y, 0.5);
        assert!(kept.changed);
        kept.changed = false;
        kept.keep_direction(Vec3::Y, f32::NAN);
        assert!(kept.changed);
        kept.changed = false;
        kept.keep_direction(Vec3::Y, f32::NAN);
        assert!(kept.changed, "NaN against NaN differs too");
    }

    /// 0x00763E31, 0x00763E4E: the flag is only OR-ed: a frame like the last leaves it set.
    #[test]
    fn the_changed_flag_is_never_cleared_here() {
        let mut kept = PlayerSteering::default();
        kept.keep_direction(Vec3::Y, 1.0);
        assert!(kept.changed);
        kept.keep_direction(Vec3::Y, 1.0);
        assert!(kept.changed);
    }

    /// 0x00763E51..0x00763E54: the direction and length are kept as given each frame.
    #[test]
    fn the_direction_and_length_are_kept() {
        let mut kept = PlayerSteering::default();
        kept.keep_direction(Vec3::X, 0.5);
        assert_eq!((kept.direction, kept.length), (Vec3::X, 0.5));
        kept.keep_direction(Vec3::ZERO, 0.0);
        assert_eq!((kept.direction, kept.length), (Vec3::ZERO, 0.0));
    }

    /// 0x00763E07: the unit direction is eased from the kept one, at the turn rate, before it is kept.
    #[test]
    fn the_direction_is_eased_from_the_kept_one_before_it_is_kept() {
        let mut kept = PlayerSteering::default();
        kept.keep_direction(Vec3::Y, 1.0);
        let mut trail = Trail::default();
        let (unit, length) = read_direction(Vec3::new(1.0, 0.0, 0.0), &mut trail);
        let dt = 0.05;
        let eased = kept.limit_turn_rate(unit, dt);
        kept.keep_direction(eased, length);
        assert!((kept.direction.to_angle() + TURN_RATE * dt).abs() < 1e-3);
        assert_eq!(kept.length, 1.0);
    }

    /// `ApplySteering` asks the drive again on any change of what the steering keeps, a length alone included (the run and walk
    /// toggle with a key held), and only then while the creature is driven.
    #[test]
    fn the_drive_is_asked_again_when_only_the_length_changes() {
        let mut kept = PlayerSteering::default();
        // First frame: W held, running, the camera at yaw 10.
        kept.keep_direction(Vec3::Y, 1.0);
        let first = kept.apply_steering(Some(10.0), false).expect("not driven: asked");
        assert!(first.run);
        kept.changed = false;
        // The same frame again, driven: not asked.
        kept.keep_direction(Vec3::Y, 1.0);
        assert!(kept.apply_steering(Some(10.0), true).is_none());
        kept.changed = false;
        // The run toggled to a walk (length 0.5): the heading and yaw are the same, the gait is not.
        kept.keep_direction(Vec3::Y, 0.5);
        let walk = kept
            .apply_steering(Some(10.0), true)
            .expect("a length change asks again");
        assert!(!walk.run);
        kept.changed = false;
        // The camera turned: the yaw changes the heading.
        kept.keep_direction(Vec3::Y, 0.5);
        assert!(kept.apply_steering(Some(20.0), true).is_some());
        kept.changed = false;
        // Free look holds the yaw: the camera turning asks nothing.
        kept.keep_direction(Vec3::Y, 0.5);
        assert!(kept.apply_steering(None, true).is_none());
        kept.changed = false;
        // Released and pressed again between two asks, still driven (it stops): the direction differs from the zero kept.
        kept.keep_direction(Vec3::ZERO, 0.0);
        kept.changed = false;
        kept.keep_direction(Vec3::Y, 0.5);
        assert!(kept.apply_steering(Some(20.0), true).is_some());
    }

    /// Fixture: the heading of a straight-ahead direction under a camera yaw of -90, wrapped into 0 to 360.
    const WRAPPED_HEADING: f32 = 270.0;
    /// Fixture: how close a float heading must come.
    const HEADING_TOLERANCE: f32 = 1e-3;

    /// `ApplySteering` (0x007636A0, the CALL at 0x0076373B): the camera's yaw and the heading are both kept from 0 to 360 degrees.
    #[test]
    fn apply_steering_wraps_the_yaw_and_the_heading_into_0_360() {
        let mut kept = PlayerSteering::default();
        kept.keep_direction(Vec3::Y, 1.0);
        let steer = kept.apply_steering(Some(-90.0), false).unwrap();
        assert_eq!(kept.yaw, 270.0);
        assert!(
            (steer.heading - WRAPPED_HEADING).abs() < HEADING_TOLERANCE,
            "{}",
            steer.heading
        );
        assert_eq!(steer.facing, steer.heading);
    }

    /// Fixture: a steering that keeps `direction` at `length`, asked once at `yaw` with the changed flag cleared after, as
    /// `Update` (0x00764150, 0x007641C3) clears it.
    fn settled(direction: Vec3, length: f32, yaw: f32) -> PlayerSteering {
        let mut kept = PlayerSteering::default();
        kept.keep_direction(direction, length);
        kept.apply_steering(Some(yaw), false);
        kept.changed = false;
        kept
    }

    /// 0x007636BF jumps to 0x00763712: with free look down the yaw (+0x30) keeps its last value, so a turned camera
    /// neither turns the heading nor sets the changed flag.
    #[test]
    fn apply_steering_free_look_keeps_the_last_yaw() {
        let mut kept = settled(Vec3::Y, 1.0, 40.0);
        assert!(kept.apply_steering(None, true).is_none());
        assert_eq!(kept.yaw, 40.0);
        assert!(!kept.changed);
        let steer = kept.apply_steering(None, false).unwrap();
        assert_eq!(steer.yaw, 40.0);
        assert!((steer.heading - 40.0).abs() < HEADING_TOLERANCE);
    }

    /// 0x007636FE..0x0076370A: a yaw that differs from +0x30 is stored and sets the changed flag (+0x25), one equal does not.
    #[test]
    fn apply_steering_a_yaw_that_differs_sets_the_changed_flag() {
        let mut kept = settled(Vec3::Y, 1.0, 40.0);
        kept.apply_steering(Some(40.0), true);
        assert!(!kept.changed);
        kept.apply_steering(Some(41.0), true);
        assert!(kept.changed);
        assert_eq!(kept.yaw, 41.0);
    }

    /// The yaw is wrapped before it is compared: 400 is the 40 kept, no change.
    #[test]
    fn apply_steering_the_yaw_is_compared_after_its_wrap() {
        let mut kept = settled(Vec3::Y, 1.0, 40.0);
        assert!(kept.apply_steering(Some(400.0), true).is_none());
        assert!(!kept.changed);
        assert_eq!(kept.yaw, 40.0);
    }

    /// 0x00763705: `TEST AH, 0x44` with `JNP` does not jump on unordered, so a NaN yaw is stored and is a change.
    #[test]
    fn apply_steering_a_nan_yaw_is_a_change() {
        let mut kept = settled(Vec3::Y, 1.0, 40.0);
        assert!(kept.apply_steering(Some(f32::NAN), true).is_some());
        assert!(kept.yaw.is_nan());
    }

    /// 0x00763712..0x00763740: the heading is `ToAngle(direction) + yaw` wrapped into 0..360: left (-x, 90) under 300 is 30.
    #[test]
    fn apply_steering_the_heading_is_the_direction_turned_by_the_yaw_wrapped() {
        let mut kept = PlayerSteering::default();
        kept.keep_direction(-Vec3::X, 1.0);
        let steer = kept.apply_steering(Some(300.0), false).unwrap();
        assert!((steer.heading - 30.0).abs() < HEADING_TOLERANCE, "{}", steer.heading);
        assert_eq!(kept.heading, steer.heading);
        let mut kept = PlayerSteering::default();
        kept.keep_direction(Vec3::X, 1.0);
        let steer = kept.apply_steering(Some(10.0), false).unwrap();
        assert!((steer.heading - 280.0).abs() < HEADING_TOLERANCE, "{}", steer.heading);
    }

    /// 0x0076374D..0x0076375C: a heading that differs from +0x34 sets the changed flag, the yaw alone unchanged.
    #[test]
    fn apply_steering_a_heading_that_differs_sets_the_changed_flag() {
        let mut kept = settled(Vec3::Y, 1.0, 40.0);
        kept.direction = -Vec3::X;
        let steer = kept.apply_steering(Some(40.0), true).expect("the heading changed");
        assert!((kept.heading - 130.0).abs() < HEADING_TOLERANCE);
        assert_eq!(steer.heading, kept.heading);
    }

    /// 0x0076379E..0x007637B3: the facing (+0x38) is the heading, stored with it.
    #[test]
    fn apply_steering_the_facing_is_the_heading() {
        let mut kept = PlayerSteering::default();
        kept.keep_direction(-Vec3::Y, 1.0);
        let steer = kept.apply_steering(Some(20.0), false).unwrap();
        assert!(
            (steer.heading - 200.0).abs() < HEADING_TOLERANCE,
            "S runs toward the camera: {}",
            steer.heading
        );
        assert_eq!(steer.facing, steer.heading);
        assert_eq!(kept.facing, kept.heading);
    }

    /// 0x007637BB..0x007637CA: the drive is asked where something changed or the creature is not driven, else not.
    #[test]
    fn apply_steering_asks_the_drive_on_a_change_or_when_not_driven() {
        let mut kept = settled(Vec3::Y, 1.0, 40.0);
        assert!(kept.apply_steering(Some(40.0), true).is_none());
        assert!(
            kept.apply_steering(Some(40.0), false).is_some(),
            "not driven: asked though unchanged"
        );
        kept.changed = true;
        assert!(
            kept.apply_steering(Some(40.0), true).is_some(),
            "changed: asked though driven"
        );
    }

    /// 0x007637EB..0x00763805: `SteerDrive` is given +0x34, +0x38 and +0x30 as this call left them.
    #[test]
    fn apply_steering_gives_the_drive_the_kept_heading_facing_and_yaw() {
        let mut kept = settled(Vec3::Y, 1.0, 40.0);
        kept.direction = Vec3::X;
        let steer = kept.apply_steering(Some(100.0), true).unwrap();
        assert_eq!(
            (steer.heading, steer.facing, steer.yaw),
            (kept.heading, kept.facing, kept.yaw)
        );
        assert_eq!(kept.yaw, 100.0);
        assert!((kept.heading - 10.0).abs() < HEADING_TOLERANCE);
    }

    /// 0x007637CC..0x007637E2: the run is the length (+0x20) above 0.95 (0x00B1CEF0), the bound itself a walk.
    #[test]
    fn apply_steering_runs_only_above_the_run_length() {
        use super::super::RUN_LENGTH;
        let above = f32::from_bits(RUN_LENGTH.to_bits() + 1);
        for (length, run) in [(RUN_LENGTH, false), (above, true), (0.5, false), (1.0, true)] {
            let mut kept = PlayerSteering::default();
            kept.keep_direction(Vec3::Y, length);
            assert_eq!(kept.apply_steering(Some(0.0), false).unwrap().run, run, "{length}");
        }
    }

    /// Fixture: `Input::IsDown` answering true for the inputs given.
    fn held(keys: &[NumberedInput]) -> impl Fn(NumberedInput) -> bool + '_ {
        move |input| keys.contains(&input)
    }

    /// Fixture: what `ReadInput` gives for these keys running, with no effect flag.
    fn run_with(keys: &[NumberedInput]) -> Vec3 {
        read_input(held(keys), true, 0)
    }

    use NumberedInput::{
        CameraControlMode, LookAndRunForward, MoveCameraLeft, MoveCameraRight, MoveCharacterBackward,
        MoveCharacterForward, MoveCharacterLeft, MoveCharacterRight,
    };

    /// 0x00763A4B..0x00763A84: forward is input 2 or 6; 0x00763A8B: back is 3; 0x00763BEF: y is forward - back.
    #[test]
    fn read_input_forward_is_2_or_6_and_back_is_3() {
        assert_eq!(run_with(&[MoveCharacterForward]), Vec3::new(0.0, 1.0, 0.0));
        assert_eq!(run_with(&[LookAndRunForward]), Vec3::new(0.0, 1.0, 0.0));
        assert_eq!(
            run_with(&[MoveCharacterForward, LookAndRunForward]),
            Vec3::new(0.0, 1.0, 0.0),
            "one way, not two"
        );
        assert_eq!(run_with(&[MoveCharacterBackward]), Vec3::new(0.0, -1.0, 0.0));
        assert_eq!(run_with(&[MoveCharacterForward, MoveCharacterBackward]), Vec3::ZERO);
        assert_eq!(run_with(&[LookAndRunForward, MoveCharacterBackward]), Vec3::ZERO);
        assert_eq!(run_with(&[]), Vec3::ZERO);
    }

    /// 0x00763AA8, 0x00763B0C: right is input 5, left 4; 0x00763BFA: x is right - left.
    #[test]
    fn read_input_right_is_5_and_left_is_4() {
        assert_eq!(run_with(&[MoveCharacterRight]), Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(run_with(&[MoveCharacterLeft]), Vec3::new(-1.0, 0.0, 0.0));
        assert_eq!(run_with(&[MoveCharacterRight, MoveCharacterLeft]), Vec3::ZERO);
    }

    /// 0x00763ACA..0x00763AF9, 0x00763B29..0x00763B58: the camera keys (27, 26) strafe only with `CameraControlMode` (14).
    #[test]
    fn read_input_the_camera_keys_strafe_only_with_14_down() {
        assert_eq!(run_with(&[MoveCameraRight]), Vec3::ZERO);
        assert_eq!(run_with(&[MoveCameraLeft]), Vec3::ZERO);
        assert_eq!(run_with(&[CameraControlMode]), Vec3::ZERO, "14 alone moves nothing");
        assert_eq!(
            run_with(&[MoveCameraRight, CameraControlMode]),
            Vec3::new(1.0, 0.0, 0.0)
        );
        assert_eq!(
            run_with(&[MoveCameraLeft, CameraControlMode]),
            Vec3::new(-1.0, 0.0, 0.0)
        );
        assert_eq!(
            run_with(&[MoveCameraRight, MoveCharacterRight, CameraControlMode]),
            Vec3::new(1.0, 0.0, 0.0),
            "5 or 27: one way"
        );
        assert_eq!(
            run_with(&[MoveCameraLeft, MoveCharacterRight, CameraControlMode]),
            Vec3::ZERO
        );
    }

    /// 0x00763B60..0x00763BE5: a way pressed is 1.0 running (party +0x4A8), the walk constant (0x00AE7104) walking.
    #[test]
    fn read_input_a_way_counts_one_running_and_the_walk_scale_walking() {
        let keys = [MoveCharacterForward];
        assert_eq!(read_input(held(&keys), true, 0), Vec3::new(0.0, 1.0, 0.0));
        assert_eq!(read_input(held(&keys), false, 0), Vec3::new(0.0, WALK_SCALE, 0.0));
        let keys = [MoveCharacterBackward, MoveCharacterLeft];
        assert_eq!(
            read_input(held(&keys), false, 0),
            Vec3::new(-WALK_SCALE, -WALK_SCALE, 0.0)
        );
        assert_eq!(read_input(held(&[]), false, 0), Vec3::ZERO);
    }

    /// 0x00763A1D `TEST AL, 0x81`: DISABLE_MOVEMENT or DISABLE_INPUT reads no key; any other flag does not stop it.
    #[test]
    fn read_input_reads_nothing_under_the_disabling_flags() {
        let keys = [MoveCharacterForward, MoveCharacterRight];
        for flags in [
            crate::game::combat::attack::swing::FLAG_MOVEMENT_DISABLED,
            crate::game::effects::FLAG_DISABLE_INPUT,
            KEYS_DISABLED,
            -1,
        ] {
            assert_eq!(read_input(held(&keys), true, flags), Vec3::ZERO, "{flags:#x}");
        }
        assert_eq!(read_input(held(&keys), true, !KEYS_DISABLED), Vec3::new(1.0, 1.0, 0.0));
    }

    /// 0x00763BF7, 0x00763C02: only x and y are written; z stays the caller's zero, whatever is held.
    #[test]
    fn read_input_never_gives_a_z() {
        let all = [
            MoveCharacterForward,
            MoveCharacterBackward,
            MoveCharacterLeft,
            MoveCharacterRight,
            LookAndRunForward,
            CameraControlMode,
            MoveCameraLeft,
            MoveCameraRight,
        ];
        for n in 0..1usize << all.len() {
            let keys: Vec<_> = all
                .iter()
                .enumerate()
                .filter(|(i, _)| n & (1 << i) != 0)
                .map(|(_, k)| *k)
                .collect();
            for run in [false, true] {
                assert_eq!(read_input(held(&keys), run, 0).z, 0.0, "{keys:?}");
            }
        }
    }

    /// Each way is taken alone: a diagonal has both components at the gait's value.
    #[test]
    fn read_input_a_diagonal_has_both_ways_at_the_gaits_value() {
        let keys = [MoveCharacterForward, MoveCharacterRight];
        assert_eq!(
            read_input(held(&keys), false, 0),
            Vec3::new(WALK_SCALE, WALK_SCALE, 0.0)
        );
        assert_eq!(read_input(held(&keys), true, 0), Vec3::new(1.0, 1.0, 0.0));
        let keys = [LookAndRunForward, MoveCameraLeft, CameraControlMode];
        assert_eq!(read_input(held(&keys), true, 0), Vec3::new(-1.0, 1.0, 0.0));
    }

    /// `UpdateDirection` (0x00763CD0) then `ApplySteering` (0x007636A0): the read's length above 0.95 runs. Walking, even a
    /// diagonal (0.707) walks; running, one way (1.0) and a diagonal (1.41) run.
    #[test]
    fn the_length_decides_the_gait() {
        let one = [MoveCharacterForward];
        let diagonal = [MoveCharacterForward, MoveCharacterRight];
        assert!(!runs(read_input(held(&one), false, 0).length()));
        assert!(!runs(read_input(held(&diagonal), false, 0).length()));
        assert!(runs(read_input(held(&one), true, 0).length()));
        assert!(runs(read_input(held(&diagonal), true, 0).length()));
    }

    /// 0x00763D0A..0x00763D2D: a read made nothing by the disabling flags is no key direction, so the steering takes the
    /// analog axes instead ([`super::super::steering_input`]).
    #[test]
    fn a_disabled_read_leaves_the_analog_axes_to_steer() {
        let keys = [MoveCharacterForward];
        let stick = Vec3::new(0.25, 0.5, 0.0);
        let read = read_input(held(&keys), true, KEYS_DISABLED);
        assert_eq!(super::super::steering_input(read, stick), stick);
        let read = read_input(held(&keys), true, 0);
        assert_eq!(super::super::steering_input(read, stick), Vec3::new(0.0, 1.0, 0.0));
    }

    /// The steering's angles are `Vector3::ToAngle`'s (0x004EE570) and `FromAngle`'s (0x004EAE30): 0 along +y,
    /// counter-clockwise.
    #[test]
    fn angles_are_the_engines() {
        assert!(Vec3::Y.to_angle().abs() < 1e-4);
        assert!(((-Vec3::X).to_angle() - 90.0).abs() < 1e-4);
        assert!((Vec3::X.to_angle() + 90.0).abs() < 1e-4);
        assert!((Vec3::from_angle(90.0) - -Vec3::X).length() < 1e-5);
        assert!((wrap(270.0) + 90.0).abs() < 1e-4);
        // Angle::Wrap keeps the range's ends: -180 stays -180 (rem_euclid turned it into +180).
        assert_eq!(wrap(-180.0), -180.0);
        assert_eq!(wrap(180.0), 180.0);
    }

    /// Fixture: a steering whose kept direction is `direction`.
    fn kept(direction: Vec3) -> PlayerSteering {
        PlayerSteering {
            direction,
            ..PlayerSteering::default()
        }
    }

    #[test]
    fn a_turn_under_a_hundred_degrees_is_eased() {
        // 90 degrees to the right at 360 degrees a second: 18 degrees in 0.05 s.
        let eased = kept(Vec3::Y).limit_turn_rate(Vec3::X, 0.05);
        assert!((eased.to_angle() + 18.0).abs() < 1e-3, "{}", eased.to_angle());
        // A small turn is reached in one step.
        let near = Vec3::from_angle(-5.0);
        assert!((kept(Vec3::Y).limit_turn_rate(near, 0.05) - near).length() < 1e-5);
        // Left too.
        let left = kept(Vec3::Y).limit_turn_rate(-Vec3::X, 0.05);
        assert!((left.to_angle() - 18.0).abs() < 1e-3);
    }

    /// `GameModeExplore::UpdatePlayerSteering` (0x0070BE60, 0x0070BE69..0x0070BE74) hands its caller's frame time on unchanged:
    /// the turn a frame eases is [`TURN_RATE`] times that time, twice as far for a frame twice as long.
    #[test]
    fn the_frame_time_given_is_the_turns_elapsed_time() {
        for dt in [0.01, 0.02, 0.1] {
            let eased = kept(Vec3::Y).limit_turn_rate(Vec3::X, dt);
            assert!(
                (eased.to_angle() + TURN_RATE * dt).abs() < 1e-3,
                "{dt}: {}",
                eased.to_angle()
            );
        }
    }

    #[test]
    fn a_turn_of_a_hundred_degrees_or_more_snaps() {
        let new = Vec3::from_angle(100.0);
        assert!((kept(Vec3::Y).limit_turn_rate(new, 0.01) - new).length() < 1e-5);
        let back = -Vec3::Y;
        assert_eq!(kept(Vec3::Y).limit_turn_rate(back, 0.01), back);
        let under = Vec3::from_angle(99.0);
        assert!((kept(Vec3::Y).limit_turn_rate(under, 0.01).to_angle() - 3.6).abs() < 1e-3);
    }

    /// Fixture: how close an eased angle must come, degrees.
    const ANGLE_TOLERANCE: f32 = 1e-3;

    /// 0x00763898: a new direction that is zero is returned as it is, whatever is kept.
    #[test]
    fn limit_turn_rate_a_zero_new_direction_is_returned() {
        for previous in [Vec3::X, Vec3::Y, Vec3::from_angle(45.0)] {
            assert_eq!(kept(previous).limit_turn_rate(Vec3::ZERO, 0.05), Vec3::ZERO);
        }
    }

    /// 0x007638C6: with nothing kept the new direction is taken at once, however far it is from straight ahead.
    #[test]
    fn limit_turn_rate_with_nothing_kept_takes_the_new_direction() {
        let new = Vec3::from_angle(30.0);
        assert_eq!(kept(Vec3::ZERO).limit_turn_rate(new, 0.01), new);
    }

    /// 0x0076391E: the same direction (a dot of 1) is returned as it is.
    #[test]
    fn limit_turn_rate_the_same_direction_is_returned() {
        assert_eq!(kept(Vec3::Y).limit_turn_rate(Vec3::Y, 0.01), Vec3::Y);
        assert_eq!(kept(-Vec3::X).limit_turn_rate(-Vec3::X, 0.01), -Vec3::X);
    }

    /// 0x00763968: the difference is wrapped into -180..180, so the turn goes the short way across the seam: from 170
    /// toward -170 it turns +20, eased to 170 + 360 x 0.01.
    #[test]
    fn limit_turn_rate_turns_the_short_way_across_the_seam() {
        let eased = kept(Vec3::from_angle(170.0)).limit_turn_rate(Vec3::from_angle(-170.0), 0.01);
        let expected = 170.0 + TURN_RATE * 0.01;
        assert!(
            (eased.to_angle() - expected).abs() < ANGLE_TOLERANCE,
            "{}",
            eased.to_angle()
        );
        let eased = kept(Vec3::from_angle(-170.0)).limit_turn_rate(Vec3::from_angle(170.0), 0.01);
        let expected = -170.0 - TURN_RATE * 0.01;
        assert!(
            (eased.to_angle() - expected).abs() < ANGLE_TOLERANCE,
            "{}",
            eased.to_angle()
        );
    }

    /// 0x00763985..0x0076399F: a positive turn is held at from + rate x dt.
    #[test]
    fn limit_turn_rate_a_positive_turn_is_held_at_the_rate() {
        let eased = kept(Vec3::Y).limit_turn_rate(Vec3::from_angle(60.0), 0.05);
        assert!(
            (eased.to_angle() - TURN_RATE * 0.05).abs() < ANGLE_TOLERANCE,
            "{}",
            eased.to_angle()
        );
    }

    /// 0x007639CA..0x007639E6: a negative turn is held at from - rate x dt.
    #[test]
    fn limit_turn_rate_a_negative_turn_is_held_at_the_rate() {
        let eased = kept(Vec3::from_angle(20.0)).limit_turn_rate(Vec3::from_angle(-40.0), 0.05);
        let expected = 20.0 - TURN_RATE * 0.05;
        assert!(
            (eased.to_angle() - expected).abs() < ANGLE_TOLERANCE,
            "{}",
            eased.to_angle()
        );
    }

    /// A turn smaller than the step allowed reaches the new direction, either way, and goes no farther.
    #[test]
    fn limit_turn_rate_a_small_turn_reaches_the_new_direction_and_stops() {
        for target in [10.0, -10.0] {
            let eased = kept(Vec3::Y).limit_turn_rate(Vec3::from_angle(target), 0.1);
            assert!(
                (eased.to_angle() - target).abs() < ANGLE_TOLERANCE,
                "{target}: {}",
                eased.to_angle()
            );
        }
    }

    /// 0x004EAE30: the eased direction is `FromAngle`'s, a unit vector in x and y with z zero, whatever z the new one had
    /// (`ToAngle` 0x004EE570 reads only x and y).
    #[test]
    fn limit_turn_rate_the_eased_direction_is_from_angle() {
        let new = Vec3::new(-0.5, 0.5, 0.7).normalized();
        let eased = kept(Vec3::Y).limit_turn_rate(new, 0.05);
        assert_eq!(eased.z, 0.0);
        assert!((eased.length() - 1.0).abs() < 1e-6);
        assert!((eased - Vec3::from_angle(TURN_RATE * 0.05)).length() < 1e-5);
    }

    #[test]
    fn nothing_before_or_after_is_taken_at_once() {
        assert_eq!(kept(Vec3::ZERO).limit_turn_rate(Vec3::X, 0.01), Vec3::X);
        assert_eq!(kept(Vec3::X).limit_turn_rate(Vec3::ZERO, 0.01), Vec3::ZERO);
        assert_eq!(kept(Vec3::X).limit_turn_rate(Vec3::X, 0.01), Vec3::X);
    }
}
