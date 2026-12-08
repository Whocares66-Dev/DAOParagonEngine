use crate::{
    camera::camera_rig::CameraRig,
    math::{Quat, Vec3},
};

/// A pan of the stage's camera the movie asked for: its handler's, made on the game's rig.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StagePan {
    /// `HandleMessage_PanCameraLeftMessage` (0x00765990, [`handle_message_pan_camera_left_message`]).
    Left,
    /// `HandleMessage_PanCameraRightMessage` (0x007659E0, [`handle_message_pan_camera_right_message`]).
    Right,
}

impl StagePan {
    /// The pan's handler on the rig.
    pub fn apply(self, rig: &mut CameraRig) -> bool {
        match self {
            Self::Left => handle_message_pan_camera_left_message(rig),
            Self::Right => handle_message_pan_camera_right_message(rig),
        }
    }
}

/// The seconds a pan of the stage's camera takes: the `FLD1` at 0x007659B0 handed to `CameraRig::SetPosition`.
const PICKER_PAN_SECONDS: f32 = 1.0;

/// The ease kind of a pan of the stage's camera: the `PUSH 0x3` at 0x007659B9, `SetPosition`'s curve 3
/// ([`crate::camera::camera_rig::eased`]: fast first, stopping at the end).
const PICKER_PAN_EASE: u32 = 3;

fn pan_camera(rig: &mut CameraRig, right_side: bool) -> bool {
    let right = rig.orientation.x_axis();
    let (dx, dy, dz) = if right_side {
        (right.x, right.y, right.z)
    } else {
        (-right.x, -right.y, -right.z)
    };
    let [x, y, z, w] = rig.place;
    rig.set_position([x + dx, y + dy, z + dz, w], PICKER_PAN_SECONDS, PICKER_PAN_EASE);
    true
}

/// `GameModePartyPicker::HandleMessage_PanCameraLeftMessage` (0x00765990): the rig's final place (+0x70) less its
/// orientation's x axis (`Quaternion::GetXAxis` 0x004CBCE0 of +0x90, the camera's right, one metre for a unit
/// quaternion) is where the camera goes, over [`PICKER_PAN_SECONDS`] by ease [`PICKER_PAN_EASE`]
/// (`CameraRig::SetPosition` 0x006C45F0). The target is taken from the place now, so a pan under way is replaced by one
/// from where it has come to. Always handled (`MOV AL, 0x1` at 0x007659D5).
///
/// Left: the target's fourth lane. The exe's `SUBPS` (0x007659C7) takes the fourth float of `GetXAxis`'s buffer from
/// it, a stack slot that function never writes (it stores three floats); the place's own fourth lane is kept here.
/// Nothing reads it: `SetPosition`'s distance and the camera use x, y and z.
pub fn handle_message_pan_camera_left_message(rig: &mut CameraRig) -> bool {
    pan_camera(rig, false)
}

/// `GameModePartyPicker::HandleMessage_PanCameraRightMessage` (0x007659E0): the twin of
/// [`handle_message_pan_camera_left_message`], the x axis added (`ADDPS` at 0x00765A17) instead of taken away.
pub fn handle_message_pan_camera_right_message(rig: &mut CameraRig) -> bool {
    pan_camera(rig, true)
}

/// The stage camera's vertical field of view, in degrees: `s_fieldOfView` (0x00C0D710), given `SetFOV` at 0x007672F0.
const STAGE_FIELD_OF_VIEW: f32 = 30.0;
/// How far in front of the hero's clone the stage camera stands: `s_distanceNarrow` (0x00C0D704, loaded at 0x00767421).
const STAGE_DISTANCE_NARROW: f32 = 7.75;
/// The same from an aspect of [`STAGE_WIDE_ASPECT`] up: `s_distanceWide` (0x00C0D708, loaded at 0x00767450).
const STAGE_DISTANCE_WIDE: f32 = 7.0;
/// The aspect from which the wide distance is taken: the double 1.6 at 0x00B010F0 (the `FCOMP` at 0x00767443).
const STAGE_WIDE_ASPECT: f64 = 1.600000023841858;
/// The stage camera's step along the hero's right, (F.y, -F.x, 0): `s_sideOffset` (0x00C0D70C, loaded at 0x007674AD),
/// so it stands half a metre to the hero's left.
const STAGE_SIDE_OFFSET: f32 = -0.5;
/// The stage camera's height over the hero's clone: `s_heightOffset` (0x00C0D714, loaded at 0x0076749F).
const STAGE_HEIGHT_OFFSET: f32 = 2.5;
/// The height over the hero's clone the stage camera looks at: the float 0.75 at 0x00B0EB38 (loaded at 0x0076752B).
const STAGE_LOOK_HEIGHT: f32 = 0.75;

/// `GameModePartyPicker::SetStageCamera` (0x007672C0): the game's rig (the mode's +0x58, the game-mode controller's)
/// set on the stage at once. Its behaviours are cleared (`ClearBehaviours` 0x006C4410, so a pan asked for before the
/// stage stood is gone), its collision turned off with the pull-in cleared (`SetCollisionMode(0, true)` 0x006C2890 at
/// 0x007672DD, so no pull the explore view left draws the stage's camera toward the orbit's centre), its field of view
/// is [`STAGE_FIELD_OF_VIEW`] (`SetFOV` with no seconds), and it is placed from the hero's clone (`hero`: the place,
/// +0x120, and the orientation vector, +0x130, of the first entry whose hero byte +0x10 is set, 0x00767385). The
/// distance is [`STAGE_DISTANCE_NARROW`], or [`STAGE_DISTANCE_WIDE`] where the stage's view has an aspect (`aspect`,
/// the virtual +0x1C at 0x00767441 of the object `GetDword_0xC0` gives, none where there is none) of
/// [`STAGE_WIDE_ASPECT`] or more. The eye is `d F + P + side (F x Z) + (0, 0, height)` (0x00767515, `SetPosition` with
/// no seconds), and the rig is turned at once (`SetOrientation` 0x006C4EC0, rate 0) by the yaw and pitch of the unit
/// vector from its place to `P + (0, 0, 0.75)` (`Vector3::Normalized` 0x00451A30, `ToAngle` 0x004EE570, `Elevation`
/// 0x004EE5A0, `Quaternion::FromYawPitchRoll` 0x004EE200, roll 0).
///
/// Left: the rig's fourth lanes, left at 0; the stage with no hero entry (the origin, facing (1, 0, 0), 0x007672FE to
/// 0x0076731A). The one caller (`Update` 0x0076C720) builds the entries first (`BuildEntries` 0x0076C170), one for each
/// creature of the party's pool, the leader's marked the hero's, so the camera is never set without one.
pub fn set_stage_camera(rig: &mut CameraRig, hero: (Vec3, Vec3), aspect: Option<f32>) {
    rig.clear_behaviours();
    rig.set_collision_mode(crate::camera::CollisionMode::Off, true);
    rig.set_fov(STAGE_FIELD_OF_VIEW, 0.0, 0);
    let (place, facing) = hero;
    let distance = match aspect {
        Some(a) if f64::from(a) >= STAGE_WIDE_ASPECT => STAGE_DISTANCE_WIDE,
        _ => STAGE_DISTANCE_NARROW,
    };
    let right = Vec3::new(facing.y, -facing.x, 0.0);
    let eye = facing * distance + place + right * STAGE_SIDE_OFFSET + Vec3::new(0.0, 0.0, STAGE_HEIGHT_OFFSET);
    rig.set_position([eye.x, eye.y, eye.z, 0.0], 0.0, 0);
    let [x, y, z, _] = rig.place;
    let look = (place + Vec3::new(0.0, 0.0, STAGE_LOOK_HEIGHT) - Vec3::new(x, y, z)).normalized();
    rig.set_orientation(
        Quat::from_yaw_pitch_roll(look.to_angle(), look.elevation(), 0.0),
        0.0,
        false,
    );
}

#[cfg(test)]
#[path = "camera_tests.rs"]
mod tests;
