//! Placement and orientation of a rendered portrait's camera and figure.

use super::Pose;
use crate::math::{Quat, Vec3};

/// The bias PlaceCamera adds to the camera's distance before scaling it (`s_cameraDistanceBias` 0x00C39054, `FLD` at
/// 0x007F3393): 0.0.
const PORTRAIT_DISTANCE_BIAS: f32 = 0.0;

/// What PlaceCamera scales the biased distance by before dividing it by the view (the double 30.0 at 0x00AF7068, `FMUL`
/// at 0x007F33A0), so the camera stands 30 / [`PORTRAIT_FOV`] times the row's distance off the head.
const PORTRAIT_DISTANCE_SCALE: f64 = 30.0;

/// The portrait camera's view in degrees (`s_fovDegrees` 0x00C11C4C): the distance is divided by it (`FDIV` at
/// 0x007F33A6) and the camera is given it in radians (0x007F36A6-0x007F36C5).
pub const PORTRAIT_FOV: f32 = 10.0;

/// The portrait camera's near plane (the float at 0x00ADEEA8, the first argument of the camera's slot +0x18,
/// 0x007F36F7).
pub const PORTRAIT_NEAR: f32 = 0.15;

/// The portrait camera's far plane (the float at 0x00AE7534, the second argument of the camera's slot +0x18,
/// 0x007F36F7).
pub const PORTRAIT_FAR: f32 = 40.0;

/// Where `PortraitRenderer::PlaceCamera` (0x007F3130) puts the camera, in the portrait scene's frame (the game's axes,
/// the figure at its origin).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraPlace {
    /// The eye.
    pub eye: Vec3,
    /// The quaternion PlaceCamera hands the camera (slot +0x4, 0x007F36C5): the conjugate (0x007F353C) of the camera's
    /// turn, whose -Z is the way it looks and whose +Y is its up.
    pub view: Quat,
}

/// `PortraitRenderer::PlaceCamera` (0x007F3130), the camera, for a pose and the place of the figure's `head` node
/// (`CCCreature::HeadTransform` 0x006A1EF0), taken after the figure is turned ([`figure_facing`], 0x007F35CD before
/// 0x007F35D9); a figure with no such node leaves the buffer as PlaceCamera set it, the origin (0x007F356C-0x007F357C),
/// so `None` is the figure's own place. The distance D = ((bias + distance) * 30) / view (0x007F3393- 0x007F33B2) as a
/// float; R = (0, D, 0) turned by `FromYawPitchRoll(0, pitch, 0)` (0x004EE200, `RotateVector` 0x004CB6D0); the camera's
/// axes A = `FromYawPitchRoll(ToAngle(-R), -pitch, 0)` (0x004EE570, 0x007F3424); the eye R, plus A's X axis normalised
/// times the sideways adjust (`GetXAxis` 0x004CBCE0, 0x007F3429-0x007F3495), plus A's Z axis normalised times the up
/// adjust (`GetZAxis` 0x004CBD80, 0x007F348B-0x007F34E7), plus the head (0x007F35F9-0x007F3632); the camera's turn A
/// times `FromYawPitchRoll(0, 90, 0)` (`Multiply` 0x004CB640 at 0x007F350D), handed over conjugated (0x007F353C).
///
/// Left to the app or out: the row's reads are [`Pose::of_rows`]; the lights' two nodes take the pose's `light`
/// (0x007F3650- 0x007F3699), their own places read first (0x007F363C, 0x007F364E) and overwritten whole; the view and
/// the planes are [`PORTRAIT_FOV`], [`PORTRAIT_NEAR`] and [`PORTRAIT_FAR`]; the viewport (0x007F3732) is the render
/// target's size, which Bevy's camera takes from its target. Not ported, as shipped play does not reach them: a missing
/// portraits table (0x007F3154; Render 0x007F46E0 reads the same table first), a head transform whose w is not 1
/// (0x007F35E4; a node's place has w 1) and a renderer with no camera (0x007F36A0; Setup 0x007F3E20 makes it before
/// Render).
pub fn place_camera(pose: &Pose, head: Option<Vec3>) -> CameraPlace {
    let distance = ((f64::from(PORTRAIT_DISTANCE_BIAS) + f64::from(pose.distance)) * PORTRAIT_DISTANCE_SCALE
        / f64::from(PORTRAIT_FOV)) as f32;
    let back = Quat::from_yaw_pitch_roll(0.0, pose.pitch, 0.0).rotate(Vec3::new(0.0, distance, 0.0));
    let axes = Quat::from_yaw_pitch_roll((-back).to_angle(), -pose.pitch, 0.0);
    let mut eye = back;
    eye += axes.x_axis().normalized() * pose.x;
    eye += axes.z_axis().normalized() * pose.z;
    eye += head.unwrap_or(Vec3::ZERO);
    let turn = axes * Quat::from_yaw_pitch_roll(0.0, 90.0, 0.0);
    CameraPlace {
        eye,
        view: turn.conjugate(),
    }
}

/// The way PlaceCamera turns the portrait's figure (`CCObject::SetOrientation` 0x00694CE0 at 0x007F35CD): (sin(-r),
/// cos(-r), 0) of the rotation r in degrees, made radians by the double at 0x00AF14C0 and stored as a float
/// (0x007F358B) before `FSINCOS` (0x007F3593): `Vector3::FromAngle` (0x004EAE30) written out in place, the vector whose
/// bearing is r.
pub fn figure_facing(rotation: f32) -> Vec3 {
    Vec3::from_angle(rotation)
}

#[cfg(test)]
#[path = "camera_tests.rs"]
mod tests;
