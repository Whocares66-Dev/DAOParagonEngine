//! Camera targets, blending, and head-preset orbit.

use crate::camera::camera_rig::CameraRig;
use crate::gui::portrait::fit_distance;
use crate::math::angle::degrees_to_radians;
use crate::math::{Quat, Vec3};

/// The camera's vertical view in character creation, degrees (`s_fovChargen` 0x00C0FD7C, taken in game mode 0xB).
pub const FOV: f32 = 45.0;
/// The camera's pitch at each `UpdateCamera`, degrees (`s_pitchDegrees` 0x00C0FD80, stored to +0x164).
pub const PITCH: f32 = -10.0;
/// The camera's yaw, degrees (`s_yawDegrees` 0x00C0FD84).
const YAW: f32 = 180.0;
/// The subject's height in character creation, metres (the float at 0x00B219E0, `FLD` at 0x007B3AD0).
const SUBJECT_HEIGHT: f32 = 1.9;
/// How far the camera stands along its own x axis from the figure's middle in the whole-body preset, taken off the
/// place (`s_bodyShiftScale` 0x00C0FD68, mode 1 only): the camera 0.7 m to its right, the figure left of the middle.
const BODY_SHIFT: f32 = -0.7;
/// The head preset's distance from the head, metres (`s_headDistance` 0x00C0FD6C).
const HEAD_DISTANCE: f32 = 0.65;
/// The head preset's shift along the camera's x axis, taken off the place (`s_headSideOffset` 0x00C0FD70, mode 1 only).
const HEAD_SIDE_OFFSET: f32 = -0.19;
/// The head preset's height over the head's (`s_headHeightOffset` 0x00C0FD74).
const HEAD_HEIGHT_OFFSET: f32 = -0.05;
/// What the whole-body preset adds to the camera's height (`s_cameraHeightOffset` 0x00C38AF0: zeroed data that only
/// 0x007B3EDB reads).
const CAMERA_HEIGHT_OFFSET: f32 = 0.0;
/// A switch of preset blends over these seconds (the double at 0x00AF0C88, added to `s_cameraBlendExtraSeconds`
/// 0x00C38AEC, zeroed data nothing writes; `FADD` at 0x007B4CE5).
const BLEND_SECONDS: f32 = 4.0;
/// The blend does nothing once the current place is within this squared distance of the target (the float at
/// 0x00B217F0, `FCOMP` at 0x007B4CB4).
const ARRIVED_SQUARED: f32 = 1e-6;
/// The camera's pitch limits in the drag, degrees (the doubles at 0x00AFEE58 and 0x00AE7D48, 0x007B2523 and
/// 0x007B2542).
const PITCH_MIN: f32 = -60.0;
const PITCH_MAX: f32 = 10.0;
/// The head's preset (`Paperdoll.CameraMode`, the attribute at +0x144).
pub(super) const HEAD_PRESET: u8 = 1;

/// What `UpdateCamera` (0x007B38A0) works out for a preset: the place and the orientation the camera is going to
/// (+0x180, +0x1B0), and the point it turns about in the drag (+0x190: the head's place in preset 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    pub place: Vec3,
    pub orientation: Quat,
    pub pivot: Vec3,
}

/// The targets of a preset in mode 1 and character creation (`UpdateCamera` 0x007B38A0), from the paperdoll's place
/// (+0x130). The orientation is `FromYawPitchRoll` of the yaw and the pitch, which each call has just set back.
///
/// Preset 0: the pivot is the place raised by half the subject's height; the camera stands there, drawn back along the
/// orientation's y by the distance that fits the height ([`fit_distance`]) and shifted along its x.
///
/// Any other preset: the pivot is the head's place (`CCCreature::HeadTransform`); the camera has the paperdoll's own x
/// and y, not the head's, and the head's height with its offset, drawn back by the head's distance and shifted along x.
/// With no creature (`head` none) the exe leaves at once (the jump at the head of that branch): no target.
pub fn target_of(position: Vec3, preset: u8, head: Option<Vec3>) -> Option<Target> {
    if preset == 0 {
        return Some(body_target(position, BODY_SHIFT));
    }
    let pivot = head?;
    Some(drawn_back(
        position,
        pivot,
        pivot.z + HEAD_HEIGHT_OFFSET,
        HEAD_DISTANCE,
        HEAD_SIDE_OFFSET,
    ))
}

/// Preset 0's target in character creation (`UpdateCamera` 0x007B38A0), the camera shifted along its x by `side`:
/// `s_bodyShiftScale` ([`BODY_SHIFT`]) in the paperdoll's mode 1 and zero in any other (+0x140 against 1), where the
/// figure is in the middle of the view.
pub(super) fn body_target(position: Vec3, side: f32) -> Target {
    let half = SUBJECT_HEIGHT * 0.5;
    let pivot = Vec3::new(position.x, position.y, half + position.z);
    let height = CAMERA_HEIGHT_OFFSET + half + position.z;
    drawn_back(position, pivot, height, fit_distance(half, FOV), side)
}

/// The camera at the paperdoll's x and y and at `height`, drawn back along the orientation's y by `back` and shifted
/// along its x by `side`, turning about `pivot`.
fn drawn_back(position: Vec3, pivot: Vec3, height: f32, back: f32, side: f32) -> Target {
    let orientation = Quat::from_yaw_pitch_roll(YAW, PITCH, 0.0);
    // `RotateVector` of (0, back, 0) taken off the place (0x004CB6D0), then `GetXAxis` times the shift (0x004CBCE0).
    let place = Vec3::new(position.x, position.y, height)
        - orientation.rotate(Vec3::new(0.0, back, 0.0))
        - orientation.x_axis() * side;
    Target {
        place,
        orientation,
        pivot,
    }
}

/// The paperdoll's camera: the rig (`CameraRig`) given the place and orientation the paperdoll computes, and the
/// paperdoll's own blend of them (GUIPaperdoll's fields +0x170/+0x1A0 current, +0x180/+0x1B0 target, +0x1C0 blending,
/// +0x1C8 seconds, +0x164 pitch).
#[derive(Clone, Debug, Default)]
pub struct PaperdollCamera {
    pub rig: CameraRig,
    /// The current place and orientation (what the paperdoll hands to the rig), once the first `UpdateCamera` has run.
    current: Option<(Vec3, Quat)>,
    target: Option<Target>,
    /// The seconds of the blend under way (None: not blending).
    blending: Option<f32>,
    /// The camera's pitch (degrees), [`PITCH`] at each `UpdateCamera`.
    pub pitch: f32,
}

impl PaperdollCamera {
    pub(super) fn with_initial_pitch() -> Self {
        Self {
            pitch: PITCH,
            ..Self::default()
        }
    }

    /// The rig is given a place and an orientation at once, as the paperdoll does (`SetPosition`, `SetOrientation` with
    /// 0 seconds).
    fn put(&mut self, place: Vec3, orientation: Quat) {
        self.rig.set_position([place.x, place.y, place.z, 0.0], 0.0, 0);
        self.rig.set_orientation(orientation, 0.0, true);
    }

    /// The place the rig holds, and the direction it looks along (its orientation's y axis).
    pub fn view(&self) -> (Vec3, Vec3) {
        let p = self.rig.place;
        (Vec3::new(p[0], p[1], p[2]), self.rig.orientation.y_axis())
    }

    /// Whether a blend to a new preset is under way.
    pub fn blending(&self) -> bool {
        self.blending.is_some()
    }

    /// `UpdateCamera`'s end in the paperdoll's mode 1 (0x007B38A0): the field of view at once; the first call puts the
    /// camera at its target, a later one begins the blend to it (the current place stays); the pitch is back at
    /// [`PITCH`].
    pub fn set_camera_target(&mut self, target: Target) {
        self.pitch = PITCH;
        self.rig.set_fov(FOV, 0.0, 0);
        self.target = Some(target);
        if self.current.is_none() {
            self.current = Some((target.place, target.orientation));
            self.blending = None;
            self.put(target.place, target.orientation);
        } else {
            self.blending = Some(0.0);
        }
    }

    /// The first call's state again, as the creation screen opens.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// The blend's step (`Update`, 0x007B4BB0): nothing while the current place is within [`ARRIVED_SQUARED`] of the
    /// target; else the seconds gain `dt`, and up to [`BLEND_SECONDS`] the current place and orientation go to the
    /// fraction elapsed over those seconds of the way to the target from where they are (`Vector3::Lerp` 0x005B0DB0,
    /// `Quaternion::Slerp` 0x004CBC10); past it they are the target and the blend ends.
    pub fn update(&mut self, dt: f32) {
        let (Some(target), Some(elapsed), Some((place, orientation))) = (self.target, self.blending, self.current)
        else {
            return;
        };
        if target.place.distance_squared(place) < ARRIVED_SQUARED {
            return;
        }
        let elapsed = elapsed + dt;
        let next = if elapsed <= BLEND_SECONDS {
            let fraction = elapsed / BLEND_SECONDS;
            self.blending = Some(elapsed);
            (
                place.lerp(target.place, fraction),
                orientation.slerp(target.orientation, fraction),
            )
        } else {
            self.blending = None;
            (target.place, target.orientation)
        };
        self.current = Some(next);
        self.put(next.0, next.1);
    }

    /// The drag's pitch (`HandleMessage_RotatePaperdollCameraMessage`, 0x007B2430): a blend under way ends and the rig
    /// is given the target; in the head preset (and only there) the pitch changes by `delta` degrees held between
    /// [`PITCH_MIN`] and [`PITCH_MAX`], made radians by the double at 0x00AF14C0 (`FMUL` at 0x007B2584), and the
    /// current orientation turns by it about its own x axis normalized (`FromAxisAngle` 0x004CBC40), the current place
    /// about the pivot, and the rig is given those.
    pub fn rotate(&mut self, preset: u8, delta: f32) {
        if self.blending.take().is_some()
            && let Some(target) = self.target
        {
            self.put(target.place, target.orientation);
        }
        let (Some((place, orientation)), Some(target), HEAD_PRESET) = (self.current, self.target, preset) else {
            return;
        };
        let delta = delta.clamp(PITCH_MIN - self.pitch, PITCH_MAX - self.pitch);
        self.pitch += delta;
        let turn = Quat::from_axis_angle(orientation.x_axis().normalized(), degrees_to_radians(delta));
        let next = (target.pivot + turn.rotate(place - target.pivot), turn * orientation);
        self.current = Some(next);
        self.put(next.0, next.1);
    }
}

#[cfg(test)]
#[path = "camera_tests.rs"]
mod tests;
