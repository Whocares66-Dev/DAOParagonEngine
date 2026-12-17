use super::Parts;
use crate::conversation::cutscene::actor_realign::Realign;
use crate::math::{Quat, Vec3};
use std::f32::consts::{PI, TAU};

/// The yaw from the creature's `facing` (radians about z) and the pitch to the point `p` seen from `eye`.
pub fn angles(eye: Vec3, facing: f32, p: Vec3) -> (f32, f32) {
    let d = [p.x - eye.x, p.y - eye.y, p.z - eye.z];
    let atan2 = |y: f32, x: f32| f64::from(y).atan2(f64::from(x)) as f32;
    let yaw = (atan2(-d[0], d[1]) - facing + PI).rem_euclid(TAU) - PI;
    (yaw, atan2(d[2], d[0].hypot(d[1])))
}

/// `Lod::IsModelLevelAtMost2OrNull` (0x007C4970): whether `LookAt::Update` runs in full. `level` is the creature's
/// model level of detail (`GetModelLodLevel` 0x00695DE0: -1 for a model it has not, the dword at model +0x150
/// otherwise), none for no object (a null pointer, 0x007C4973). True for none; false when the level is above 2 (the
/// signed compare at 0x007C4982).
pub fn model_level_at_most_2_or_null(level: Option<i32>) -> bool {
    // 0x007C4970: CMP EAX, 2 (at 0x007C4982).
    level.is_none_or(|level| level <= 2)
}

/// What a look-at is doing (`LookAt` +0xDC): the mode `RecomputeTargetRotation` reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// 0: off.
    #[default]
    Off,
    /// 1: automatic, aimed at the target when there is one.
    Automatic,
    /// 2: returning to neutral (`ResetToNeutral` 0x006CAB90 runs one Apply in it).
    Returning,
}

/// The seconds `ResetToNeutral` (and `ResetToNeutralNoRestart` 0x006CAB40) hand their `Apply`: the float 0x461C3C00
/// (9999.0) it pushes at 0x006CABBB, long enough to snap every part.
pub(super) const RESET_TO_NEUTRAL_DT: f32 = 9999.0;
/// The `LookAt::Apply` tail's bound on the leftover rotation's x (the double 0x00B10B98: 0.0001, as
/// [`super::WRITE_THRESHOLD`]); the float x is compared with it in double (0x006CAA68).
pub(super) const RETURN_DONE_ABOVE: f32 = super::WRITE_THRESHOLD;
/// The lower bound on the leftover rotation's w (the double 0x00AFF3D0: 0.9999), compared in double (0x006CAA9A).
pub(super) const RETURN_DONE_W_MIN: f32 = 0.9999;
/// The upper bound on the leftover rotation's w (the double 0x00B10B90: 1.0001), compared in double (0x006CAA8D).
pub(super) const RETURN_DONE_W_MAX: f32 = 1.0001;

/// The limit of the aim's yaw and pitch in degrees (the floats at 0x00B10B8C and 0x00B00618: -90 and 90).
pub const AIM_LIMIT_DEGREES: f32 = 90.0;

/// An aim angle held to [-90, 90] as `RecomputeTargetRotation` (0x006CA2F9 to 0x006CA38C) holds it: at or under -90,
/// and a NaN (the unordered compare takes the `<=` branch, 0x006CA343), is -90; at or over 90 is 90.
pub fn clamp_degrees(degrees: f32) -> f32 {
    if degrees <= -AIM_LIMIT_DEGREES || degrees.is_nan() {
        -AIM_LIMIT_DEGREES
    } else if AIM_LIMIT_DEGREES <= degrees {
        AIM_LIMIT_DEGREES
    } else {
        degrees
    }
}

/// The look-at's aim: the quaternion its three controllers are given (`LookAt` +0x15C), and what it is rebuilt from.
/// `LookAt::InitState` (0x006C9F80): mode off, no target, the neutral the identity (the constructors, 0x006CA690 and
/// 0x006CA800), the aim dirty, the look-at enabled and the eye offset not kept.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aim {
    pub mode: Mode,
    /// +0x130 and +0x120: the target, a place; none is no target.
    pub(super) target: Option<Vec3>,
    /// +0x134: the quaternion aimed at with no target (`SetNeutralOffset` 0x006C9FE0).
    pub(super) neutral: Quat,
    /// +0x144: the aim is to be rebuilt.
    pub(super) dirty: bool,
    /// +0x15C.
    pub(super) rotation: Quat,
    /// +0x16C.
    pub enabled: bool,
    /// +0xE0: the creature's eyes (`SetEyePlacement` 0x006CA040).
    pub(super) eye: Vec3,
    /// +0x100: the creature's orientation there, +0x110: the eye offset rotation, and +0xF0 their product, which the
    /// aim is taken from (the target is turned by its inverse).
    pub(super) orientation: Quat,
    pub(super) offset: Quat,
    pub(super) reference: Quat,
    /// +0x16D: the offset is kept as it is, and not taken from the model's eye placement each update (`LookAt::Update`
    /// 0x006CAD80 passes none for it then). `GameModeDialog::ShowLine` (0x0068E6A0, 0x0068E6E4) sets it for a line's
    /// speaker and listener after clearing the offset; a conversation's end clears both (0x007F1071, 0x007F1083).
    pub(super) keep_offset: bool,
    /// `CCCreature` +0x76C: the creature updates its look-at (`UpdateLookAt` 0x0069EAF0; `SetLookAtEnabled`
    /// 0x0069EA50).
    pub(super) updating: bool,
}

impl Default for Aim {
    fn default() -> Self {
        Self {
            mode: Mode::Off,
            target: None,
            neutral: Quat::IDENTITY,
            dirty: true,
            rotation: Quat::IDENTITY,
            enabled: true,
            eye: Vec3::ZERO,
            orientation: Quat::IDENTITY,
            offset: Quat::IDENTITY,
            reference: Quat::IDENTITY,
            keep_offset: false,
            // `CCCreature::CCCreature` (0x006B9ED0) writes the byte 1 (`MOV byte ptr [ESI + 0x76C], 1`, 0x006BA383; the
            // 0x006BA385 the register named lies inside that instruction): it starts on.
            updating: true,
        }
    }
}

impl Aim {
    /// `SetNeutralOffset` (0x006C9FE0; `CCCreature::SetLookAtOffset` 0x0069EAC0 is the creature's call of it on its
    /// look-at): the neutral as a yaw and a pitch **in degrees** (roll 0), `Quaternion::FromYawPitchRoll` (0x004EE200),
    /// the aim to be rebuilt. It only aims while no slot has a target.
    pub fn set_neutral_offset(&mut self, yaw_degrees: f32, pitch_degrees: f32) {
        self.neutral = Quat::from_yaw_pitch_roll(yaw_degrees, pitch_degrees, 0.0);
        self.dirty = true;
    }

    /// Whether the aim has a target (+0x130).
    pub fn is_aimed(&self) -> bool {
        self.target.is_some()
    }

    /// `SetTargetPosition` (0x006CA100): the target's place, where given, and the aim to be rebuilt.
    pub fn set_target_position(&mut self, target: Option<Vec3>) {
        self.target = target;
        self.dirty = true;
    }

    #[cfg(test)]
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// `SetEyePlacement` (0x006CA040): each given part is stored (the eyes, the creature's orientation there, the eye
    /// offset rotation), the reference is the orientation times the offset, and the aim is to be rebuilt.
    pub fn set_eye_placement(&mut self, eye: Option<Vec3>, orientation: Option<Quat>, offset: Option<Quat>) {
        self.eye = eye.unwrap_or(self.eye);
        self.orientation = orientation.unwrap_or(self.orientation);
        self.offset = offset.unwrap_or(self.offset);
        self.reference = self.orientation * self.offset;
        self.dirty = true;
    }

    /// `ClearEyeOffsetRotation` (0x006CA130): `SetEyePlacement(null, null, UnitW)`, the offset put to no turn.
    pub fn clear_eye_offset_rotation(&mut self) {
        self.set_eye_placement(None, None, Some(Quat::IDENTITY));
    }

    /// The placement `LookAt::Update` (0x006CAD80) gives each frame from the creature's model (`GetObjectEyePlacement`
    /// 0x006CABF0, 0x006CAE34 to 0x006CAE5E): its eyes and orientation, and the offset the model's eye hook gives
    /// (`model_offset`; the identity where the hook gives none), which a kept offset does not take (the exe passes no
    /// offset then and the one it keeps is its local identity). Returns the forward the candidates are tested against:
    /// (0, 1, 0) turned by the orientation times that offset (0x006CAE6B, `Multiply` 0x004CB640 then `RotateVector`).
    pub fn place(&mut self, eye: Vec3, orientation: Quat, model_offset: Quat) -> Vec3 {
        let offset = (!self.keep_offset).then_some(model_offset);
        self.set_eye_placement(Some(eye), Some(orientation), offset);
        (orientation * offset.unwrap_or(Quat::IDENTITY)).rotate(Vec3::new(0.0, 1.0, 0.0))
    }

    /// The placement `Actor::RealignOrientation` (0x007D0850) gives a cut's head tracking each step: the eyes and the
    /// orientation from `GetModelPlacement` (0x007D07A0, the call at 0x007D091A), the model's eye offset `model_offset`
    /// passed only when the actor's flags say so ([`Realign::realign_orientation`], the dot of the offset with the one
    /// held, `Dot4` 0x004CB3B0), else none, which leaves the held offset (`SetEyePlacement` 0x006CA040, the call at
    /// 0x007D09A7).
    pub fn realign_placement(&mut self, eye: Vec3, orientation: Quat, model_offset: Quat, realign: &mut Realign) {
        let offset = realign
            .realign_orientation(model_offset.dot(self.offset))
            .then_some(model_offset);
        self.set_eye_placement(Some(eye), Some(orientation), offset);
    }

    /// A line's speaker or listener (`GameModeDialog::ShowLine` 0x0068E694 to 0x0068E6E4): the offset cleared and kept
    /// so.
    pub fn hold_clear_offset(&mut self) {
        self.clear_eye_offset_rotation();
        self.keep_offset = true;
    }

    /// A conversation's end for a participant (`Conversation::~Conversation` 0x007F1071, 0x007F1083): the offset
    /// cleared and no longer kept.
    pub fn release_offset(&mut self) {
        self.clear_eye_offset_rotation();
        self.keep_offset = false;
    }

    /// `RecomputeTargetRotation` (0x006CA250), when the aim is dirty: in automatic mode with a target, the direction
    /// from the eyes to it (`Vector3::Normalized` 0x00451A30, (1, 0, 0) under 1 mm) as a yaw and a pitch in degrees
    /// (`ToAngle`, `Elevation`) made one quaternion (`FromYawPitchRoll`), left-multiplied by the conjugate of the
    /// reference (0x006CA2D5 to 0x006CA2E6: the reference on the left) and normalized (`Quaternion::Normalize`
    /// 0x0068CB00); that product's yaw and pitch in degrees each held to [-90, 90] ([`clamp_degrees`]), and made a
    /// quaternion again; with no target the neutral; in any other mode the identity. Clears the dirty byte and returns
    /// the aim.
    pub fn recompute_target_rotation(&mut self) -> Quat {
        if !self.dirty {
            return self.rotation;
        }
        self.rotation = match (self.mode, self.target) {
            (Mode::Automatic, Some(t)) => {
                let eye = self.eye;
                let d = (t - eye).normalized();
                let aim = Quat::from_yaw_pitch_roll(d.to_angle(), d.elevation(), 0.0);
                let turned = (self.reference.conjugate() * aim).normalize();
                Quat::from_yaw_pitch_roll(clamp_degrees(turned.yaw()), clamp_degrees(turned.pitch()), 0.0)
            }
            (Mode::Automatic, None) => self.neutral,
            _ => Quat::IDENTITY,
        };
        self.dirty = false;
        self.rotation
    }

    /// `LookAt::Disable` (0x006C9E60): a look-at that is on (mode not 0) goes to returning (mode 2) and its aim is to
    /// be rebuilt, which is neutral (`RecomputeTargetRotation` makes the identity of any mode but 1). The next `Apply`
    /// turns the parts toward it.
    pub fn disable(&mut self) {
        if self.mode != Mode::Off {
            self.mode = Mode::Returning;
            self.dirty = true;
        }
    }

    /// The tail of `LookAt::Apply` (0x006CA990, 0x006CAA59 to 0x006CAAA7): in returning mode (2), once what the three
    /// parts left of the aim (`rest`, [`Parts::apply`]'s answer) is near neutral, its x under 0.0001 (the compare at
    /// 0x006CAA75, a signed one, not an absolute value, and the only component of the three xyz that is tested) and its
    /// w over 0.9999 and under 1.0001 (0x006CAA9A, 0x006CAA8D; the doubles at 0x00AFF3D0, 0x00B10B90, 0x00B10B98), the
    /// mode is 0, off: the parts stay where that `Apply` left them until the look-at is resumed. A NaN in either leaves
    /// the mode as it is (the unordered compare exits, 0x006CAA8D's JP, and 0x006CAA75's JNZ on C3). The x compare is
    /// made three times on the same two registers (0x006CAA6E, 0x006CAA77, 0x006CAA80): one test.
    pub fn finish_apply(&mut self, rest: Quat) {
        let (x, w) = (rest.x, rest.w);
        if self.mode == Mode::Returning && x < RETURN_DONE_ABOVE && RETURN_DONE_W_MIN < w && w < RETURN_DONE_W_MAX {
            self.mode = Mode::Off;
        }
    }

    /// `LookAt::Apply` (0x006CA990) once for each of `steps`, its length the dt, in order: the look steps a cut's head
    /// tracking takes in one update (`ActionHeadtracking::Update` 0x007D0D00, the CALL at 0x007D0E9A in its loop), or a
    /// creature's one of a frame. Each makes the aim, turns the parts and tests the return's end; an `Apply` of a
    /// look-at that is off (mode 0, the test at 0x006CA996) does nothing, so none follows a step that ended it.
    pub fn apply_steps(&mut self, parts: &mut Parts, steps: &[f32]) {
        for &dt in steps {
            if self.mode == Mode::Off {
                break;
            }
            let rest = parts.apply(self.recompute_target_rotation(), dt);
            self.finish_apply(rest);
        }
    }

    /// `Enable` (0x006CAB00, from `ResumeLookAt` 0x006A0040 and `ResetToNeutral`): a look-at not in mode 1 goes to mode
    /// 1 with the aim dirty, one `Apply` with a dt of 0 follows (0x006CAB24), and the three parts' turns are forgotten
    /// (the timers at +0x24, +0x68, +0xAC to -1.0: 0x006CAB29 to 0x006CAB3A). In mode 1 already it does nothing.
    pub fn enable(&mut self, parts: &mut Parts) {
        if self.mode != Mode::Automatic {
            self.mode = Mode::Automatic;
            self.dirty = true;
            parts.apply(self.recompute_target_rotation(), 0.0);
            parts.forget_turns();
        }
    }

    /// `ResetToNeutral` (0x006CAB90): when the look-at is on, the mode is Returning and the aim dirty (0x006CAB9C's
    /// test, skipped for mode 0); then one `Apply` (0x006CABBB) with a dt of 9999 s, which does nothing in mode 0 (the
    /// first test of `LookAt::Apply`, 0x006CA990: the parts stay as they are, so a part left turned is not snapped) and
    /// otherwise snaps every part to neutral with the aim a returning look-at has. The global enable `Apply` also tests
    /// (the byte 0x00C03944) is set in the data (1) and written by nothing, so it never stops it. The parts' turns are
    /// forgotten, the mode goes off, and an automatic look-at is enabled again (`Enable`, 0x006CAB00: `CMP EDI, 1` at
    /// 0x006CABC6 and the tail jump at 0x006CABE5, the state being 0 by then).
    pub fn reset_to_neutral(&mut self, parts: &mut Parts) {
        let was = self.mode;
        self.reset_to_neutral_no_restart(parts);
        if was == Mode::Automatic {
            self.enable(parts);
        }
    }

    /// `LookAt::ResetToNeutralNoRestart` (0x006CAB40): `ResetToNeutral` (above) without its tail: a look-at that is on
    /// has its mode Returning and the aim dirty (the `CMP [ESI + 0xDC], 0` test), one `Apply` (which does nothing in
    /// mode 0) snaps every part to neutral, the mode goes off and the parts' turns are forgotten (+0x24, +0x68, +0xAC
    /// at -1.0), and an automatic look-at is not enabled again.
    pub fn reset_to_neutral_no_restart(&mut self, parts: &mut Parts) {
        if self.mode != Mode::Off {
            self.mode = Mode::Returning;
            self.dirty = true;
            parts.apply(self.recompute_target_rotation(), RESET_TO_NEUTRAL_DT);
        }
        parts.forget_turns();
        self.mode = Mode::Off;
    }

    /// `CCCreature::SetLookAtEnabled` (0x0069EA50): turning it off, from on, returns the look-at to neutral; the byte
    /// is then set either way. While it is off the look-at is not updated at all (`UpdateLookAt` 0x0069EAF0), and
    /// turning it on does nothing else.
    pub fn set_look_at_enabled(&mut self, on: bool, parts: &mut Parts) {
        if self.updating && !on {
            self.reset_to_neutral(parts);
        }
        self.updating = on;
    }

    /// Whether the creature updates its look-at (`UpdateLookAt` 0x0069EAF0).
    pub fn is_updating(&self) -> bool {
        self.updating
    }
}

/// What the camera asks of the controlled creature's resting look (`GameModeExplore::UpdateLookAtOffset` 0x0070B7D0,
/// each frame from `UpdateCamera` 0x0070B6C0), as the (yaw, pitch) in degrees it hands `SetLookAtOffset`: the camera
/// rig's heading and pitch (`view` the way the rig looks, the quaternion at rig +0x90's yaw and pitch) minus the
/// creature's facing (`facing`, CCObject +0x130: `Vector3::ToAngle` 0x004EE570 = atan2(-x, y) and `Elevation`
/// 0x004EE5A0 = atan2(z, hypot(x, y))), each brought into -180..180 (`Angle::Wrap`). Both are 0 with no rig (`view`
/// none), under `FreeLookMode` (input 25), and when the yaw is more than 120 degrees off (double 0x00AFE6B8); the pitch
/// alone is 0 where the camera is above the roof cutoff (`above_roof_cutoff`: the explore controller's slot 0x38,
/// `CameraControllerExplore::IsCameraAboveRoofCutoff` 0x0076F6E0, the rig's place more than the area's cutoff height
/// over the orbit's focus; not the tactical view's flag, which is the slots 0x3C and 0x44). The rig quaternion's
/// `Quaternion::Yaw` (0x004EE310) is atan2(-2(xy - wz), 1 - 2(x^2 + z^2)) times 180/pi (the doubles -2.0 at 0x00AF2660
/// and 57.29578 at 0x00AF0E50), the y axis `GetYAxis` (0x004CBD30) gives, through `ToAngle`'s atan2(-x, y); `Pitch`
/// (0x004EE370) is the same axis' `Elevation`: `view` is that axis.
pub fn controlled_look_offset(
    view: Option<Vec3>,
    facing: Vec3,
    free_look: bool,
    above_roof_cutoff: bool,
) -> (f32, f32) {
    let Some(view) = view.filter(|_| !free_look) else {
        return (0.0, 0.0);
    };
    let pitch = crate::math::angle::wrap_degrees(
        view.elevation() - facing.elevation(),
        -crate::math::angle::HALF_TURN,
        crate::math::angle::HALF_TURN,
    );
    let yaw = crate::math::angle::wrap_degrees(
        view.to_angle() - facing.to_angle(),
        -crate::math::angle::HALF_TURN,
        crate::math::angle::HALF_TURN,
    );
    if yaw.abs() > 120.0 {
        return (0.0, 0.0);
    }
    (yaw, if above_roof_cutoff { 0.0 } else { pitch })
}

/// The dt `LookAt::Update` (0x006CAD80) applies an aimed automatic look-at with when its owner's model is above level
/// of detail 2, so it reaches neutral at once (0x006CADE8).
pub const FAR_SNAP_SECONDS: f32 = 9999.0;

/// What a creature's look-at does this frame before its target is chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LookStep {
    /// Nothing runs: the parts stay where they are.
    Hold,
    /// Applied toward neutral for [`FAR_SNAP_SECONDS`].
    Snap,
    /// Applied with no target: the aim eases to neutral.
    Neutral,
    /// The look-at runs and chooses its target.
    Run,
}

/// `CCCreature::UpdateLookAt` (0x0069EAF0) and the head of `LookAt::Update` (0x006CAD80), in the exe's order. The
/// creature's updating byte (+0x76C) is tested first, and with it zero nothing runs at all (the JZ at 0x0069EAFA,
/// before `LookAt::Update` is called at 0x0069EB16). Then a dead owner returns at once (0x006CADD3). An owner whose
/// model is above level of detail 2 is applied to neutral at once if it is automatic and aimed, else left (0x006CADE8).
/// Returning (mode 2) makes no placement, decision or candidate (they are in the mode 1 block, 0x006CADFD), so it
/// applies toward neutral.
pub fn update_look_at(updating: bool, dead: bool, far: bool, automatic_aimed: bool, returning: bool) -> LookStep {
    if !updating || dead {
        LookStep::Hold
    } else if far {
        if automatic_aimed {
            LookStep::Snap
        } else {
            LookStep::Hold
        }
    } else if returning {
        LookStep::Neutral
    } else {
        LookStep::Run
    }
}
