//! The player's steering as the exe computes it (`PlayerSteering`, #337): what it reads of the keys, how it turns its
//! direction, what it keeps from frame to frame and when it asks the drive again. The app's `drive_leader` reads the
//! keys and the camera and drives the leader by it.
//!
//! Read in DAOrigins.exe (GOG), with the address library's names:
//! - `PlayerSteering::ReadInput` 0x00763A00: each pressed way (W, S, E or D with the act button, Q or A with it) counts
//!   1.0 when the party runs (party +0x4A8), else the walk constant 0.5 (0x00AE7104); the result is (right - left,
//!   forward - back).
//! - `UpdateDirection` 0x00763CD0 normalizes it (keeping the length, +0x20), limits its turn (`LimitTurnRate`
//!   0x00763850) and keeps it (+0x10) for the next frame; the length above 0.95 is the move's run flag (0x007636A0:
//!   `length > 0.95 && !backward`; the backward flag +0x24 is only ever cleared).
//! - `LimitTurnRate` 0x00763850 turns the direction toward the new one by at most 360 degrees a second (0x00C0D5B0),
//!   unless the two are 100 degrees or more apart (0x00C0D5B4), or either is zero, or they are the same: then the new
//!   one at once.
//! - `ApplySteering` 0x007636A0 turns the direction into a heading by the camera's yaw (0x006C21C0); S is a direction
//!   180 degrees from the camera's way, so the creature runs toward the camera and never backward.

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

/// The effects' flags under which `ReadInput` reads no key (`TEST AL, 0x81` at 0x00763A1D, of `GetEffectsFlags`
/// 0x00A64740): `EFFECT_FLAG_DISABLE_MOVEMENT` and `EFFECT_FLAG_DISABLE_INPUT`.
pub const KEYS_DISABLED: i32 =
    crate::game::combat::attack::swing::FLAG_MOVEMENT_DISABLED | crate::game::effects::FLAG_DISABLE_INPUT;

/// `PlayerSteering::ReadInput` (0x00763A00): the keys' direction, (right - left, forward - back, 0), each way pressed
/// worth 1.0 when the party runs (party +0x4A8, `run`), else [`WALK_SCALE`]. `down` is `Input::IsDown` (0x00892340) of
/// a numbered input. Forward is `MoveCharacterForward` (2) or `LookAndRunForward` (6), back `MoveCharacterBackward`
/// (3); right is `MoveCharacterRight` (5), or `MoveCameraRight` (27) with `CameraControlMode` (14) down, left
/// `MoveCharacterLeft` (4), or `MoveCameraLeft` (26) with 14. Nothing (the zero its caller set, 0x00763CE9..0x00763CFA)
/// where the controlled creature's effects' flags hold either of [`KEYS_DISABLED`] (0x00763A1F). Left out: its return
/// where the creature has no party (`GetParty` 0x006A2CC0, 0x00763A2E): the game's party is there whenever a creature
/// is controlled.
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
/// 0x00763D89..0x00763D92). Left out: with no key direction the exe takes the analog axes instead (`ReadAnalogAxes`
/// 0x00763C10, inputs 0 and 1 through `Input::FloatValue` 0x008925B0, at 0x00763D2D), and one that is not zero, with
/// `s_skipRamp` (0x00C371B9) clear, starts the trail's 0.5 s countdown where there is none and the trail is off
/// (0x00763D64..0x00763D82). Paragon's inputs carry no float value for a numbered input, so the axes have no source
/// here; [`super::steering_input`] and [`super::analog_axes`] hold the rule for when one exists.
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

/// What `PlayerSteering` keeps from frame to frame (`PlayerSteering` +0x10 to +0x38) and its "changed" flag (+0x25),
/// which decides whether `ApplySteering` (0x007636A0) asks `SteerDrive` again (0x00763CD0, 0x007636A0): the changed
/// flag is set by a kept direction that differs from this frame's, a backward flag (never set), a length (+0x20, before
/// the direction was made a unit) that differs, a camera yaw (+0x30, taken in `ApplySteering` unless free look holds
/// it), a heading (+0x34) or a facing (+0x38) that differs; `Update` (0x00764150) clears it after each frame.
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
    /// `PlayerSteering::LimitTurnRate` (0x00763850): the direction `new` (a unit vector, or zero) as the steering takes
    /// it after the kept one (+0x10), `dt` seconds on. `new` as it is where either is zero (the squared lengths' tests
    /// at 0x007638C6 and before), where their dot is at or under the cosine of [`SNAP_ANGLE`] (the degrees times the
    /// double at 0x00AF14C0, 0x007638F2; the compare at 0x0076390D) or 1 or more (0x0076391E). Else the kept one's
    /// `ToAngle` (0x004EE570) moved toward `new`'s by their difference wrapped into -180 to 180 (`Angle::Wrap`), by at
    /// most [`TURN_RATE`] x `dt` degrees, and made a direction again by `Vector3::FromAngle` (0x004EAE30). The exe also
    /// leaves `new` alone where the rate is 0 or less (0x0076385B); the rate is a constant above it.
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

    /// `UpdateDirection`'s tail (0x00763CD0): the frame's direction and length kept, the flag set by a difference from
    /// the last.
    pub fn keep_direction(&mut self, direction: Vec3, length: f32) {
        self.changed |= direction != self.direction;
        self.changed |= self.length != length;
        self.direction = direction;
        self.length = length;
    }

    /// `ApplySteering` (0x007636A0), for a direction that is not zero: the camera's yaw in degrees (`GetYawDegrees`
    /// wrapped to 0 to 360; `None` while free look holds the last), the heading the direction and the yaw make, the
    /// facing (the heading: the backward flag that would turn it 180 degrees is never set), and the drive asked for
    /// where anything changed or the creature is not driven (+0xB24). `run` is the length above 0.95 (0x00B1CEF0).
    pub fn apply_steering(&mut self, camera_yaw: Option<f32>, driven: bool) -> Option<super::Steer> {
        if let Some(yaw) = camera_yaw {
            // 0x007636A0: `Angle::Wrap(GetYawDegrees, 0, [0x00AF2670])` (360.0).
            let yaw = wrap_degrees(yaw, STEERING_WRAP_MIN, STEERING_WRAP_MAX);
            if self.yaw != yaw {
                self.yaw = yaw;
                self.changed = true;
            }
        }
        // The heading is wrapped into 0 to 360, not -180 to 180: `Angle::Wrap(ToAngle(+0x10) + yaw, 0, [0x00AF2670])`,
        // the CALL at 0x0076373B (0x004EDD70); the facing is the same value.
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

    /// `PlayerSteering::Update`'s stop (0x00764150, 0x00764190): the steering (its kept direction, +0x10 to +0x18) is
    /// nothing and the creature is driven (+0xB24). A creature walking a path that a click gave it is not (the drive's
    /// own flag, set by `Drive` 0x007A8E77), so keys let go do not stop it. The test is the state each frame, not the
    /// frame the keys went up: a frame the steering did not run (a conversation's, a pause) is made up when it does.
    /// `StopIfNoInput` (0x00763C90, from `GameModeExplore::OnPausedChanged` 0x0070B950 when the game goes on) makes the
    /// same test of the direction the last update kept, and that alone.
    pub fn ends_drive(direction: Vec3, driven: bool) -> bool {
        direction == Vec3::ZERO && driven
    }

    /// `PlayerSteering::Update`'s stop whole (0x00764150): [`Self::ends_drive`], and only while the world's clocks run
    /// (`CMP byte [g_clientExoApp+0x100], 0` at 0x00764197, the byte `SetWorldClocksStopped` 0x005D5540 keeps: a
    /// pause's and a script cutscene's): keys let go while the clocks are stopped do not stop the drive, which
    /// `StopIfNoInput` ends when the game goes on.
    pub fn update_ends_drive(direction: Vec3, driven: bool, clocks_stopped: bool) -> bool {
        !clocks_stopped && Self::ends_drive(direction, driven)
    }
}
