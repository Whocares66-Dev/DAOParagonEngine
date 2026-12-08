//! Movement flags derived from speed, facing, and strafe input.

use crate::ai::movement::Motion;
use crate::math::Vec3;
use std::cmp::Ordering;

/// What the anim controller's input holds when it reads its flags (`MovementAnimController::SetInput` 0x00A6B180,
/// filled by `MovementController::PushAnimInput` 0x00A63520): this frame's and the last frame's position heights (+0xE8
/// and +0x88, the z of the input's position and of the input `SetInput` kept), the move direction (+0xF0, the
/// controller's +0x80), the desired facing (+0x100, +0x90), the creature's facing (+0x110, +0xA0), the speed (+0x134,
/// the controller's speed times its slope factor) and whether the combat strafe reads it (+0x6F: the anim controller's
/// +0x6C with the controller's move target, +0xF8).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MoveInput {
    pub move_direction: Vec3,
    pub desired_facing: Vec3,
    pub facing: Vec3,
    pub speed: f32,
    pub z: f32,
    pub previous_z: f32,
    pub strafing: bool,
}

/// How far the input's height must move between two frames for bit 0x40 (the float at 0x00B59AB8, compared at
/// 0x00A6A287).
const HEIGHT_CHANGE: f32 = 1e-6;

/// The anim controller's flags (`MovementAnimController::ComputeMoveFlags` 0x00A6A0B0, its +0x40 for `Update`
/// 0x00A6BF00, which moves on bits 1, 2, 0x10 and 0x20) and the strafe's weight it leaves at +0x4C.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoveFlags {
    /// Bit 1: moving forward. Without the strafe the move direction against the desired facing is above 0; with it the
    /// angle between the move direction and the facing is under 89 degrees.
    pub forward: bool,
    /// Bit 2: moving backward. Without the strafe that dot is not above 0 (`walkb` and `pausewalkb`, row 86, which
    /// Paragon has no tree node for); with it the angle is over 91 degrees.
    pub backward: bool,
    /// Bit 4: the desired facing is not the facing (their dot under 1.0) and lies counter-clockwise of it (the z of
    /// facing x desired above 0).
    pub turn_left: bool,
    /// Bit 8: the desired facing is not the facing and that z is not above 0.
    pub turn_right: bool,
    /// Bit 0x10: strafing between 1 and 179 degrees with the z of move direction x facing under 0.
    pub strafe_left: bool,
    /// Bit 0x20: the same with that z not under 0.
    pub strafe_right: bool,
    /// Bit 0x40: moving without the strafe, the input's height moved more than [`HEIGHT_CHANGE`] since the last input.
    pub height_changed: bool,
    /// +0x4C: the strafe's forward or backward leaf weight (`s`, [`crate::ai::strafe::strafe`]); 1 unless the strafe
    /// set it.
    pub strafe_weight: f32,
}

impl MoveFlags {
    /// No bit: `Update`'s flags in the controller's states 0 and 3 (0x00A6BF22), and the constructor's +0x40 and +0x44
    /// (0x00A69F22, 0x00A69F28). The strafe's weight is kept apart (+0x4C) and is not part of the flags; it is
    /// `ComputeMoveFlags`'s 1 here.
    pub const NONE: Self = Self {
        forward: false,
        backward: false,
        turn_left: false,
        turn_right: false,
        strafe_left: false,
        strafe_right: false,
        height_changed: false,
        strafe_weight: 1.0,
    };

    /// Either turn bit (4 or 8): the run's lean is asked only while one is set, and its controller reset while none is
    /// (0x00A6B7A0, 0x00A69BD0).
    pub fn turning(&self) -> bool {
        self.turn_left || self.turn_right
    }

    /// Any of bits 1, 2, 0x10 and 0x20 (`Update` 0x00A6BF00 tests the flags against 0x33 at 0x00A6BF29): with one the
    /// anim controller runs `UpdateMotion` (0x00A6BD80), with none `UpdateNoMotion` (0x00A6BCC0). The turn bits and the
    /// height bit alone are no motion.
    pub fn moves(&self) -> bool {
        self.forward || self.backward || self.strafe_left || self.strafe_right
    }

    /// The strafe's reading as `UpdateStrafeWeights` (0x00A6B9B0, [`crate::ai::strafe::weights`]) takes it.
    pub fn strafe(&self) -> crate::ai::strafe::Strafe {
        crate::ai::strafe::Strafe {
            forward: self.forward,
            backward: self.backward,
            s: self.strafe_weight,
            left: self.strafe_left,
            right: self.strafe_right,
        }
    }
}

/// `MovementAnimController::ComputeMoveFlags` (0x00A6A0B0):
/// - The turn bits whatever the speed: where the dot of the facing and the desired facing (y, x, then z) is under 1.0,
///   bit 4 for a z of facing x desired above 0, else bit 8 (0x00A6A0BD..0x00A6A127). The strafe's weight is set to 1
///   (0x00A6A12E).
/// - Nothing more unless the speed is above 0 (0x00A6A131, so not for a NaN).
/// - Without the strafe: bit 1 where the move direction's dot with the desired facing is above 0, else bit 2; and bit
///   0x40 where the height moved (0x00A6A22A..0x00A6A294).
/// - With it: the angle between the move direction and the facing (`Vector3::AngleBetween` 0x004D4C90) and the z of
///   their cross product (`Vector3::Cross` 0x00451AF0) read by [`crate::ai::strafe::strafe`] (0x00A6A14C..0x00A6A21C).
pub fn compute_move_flags(input: &MoveInput) -> MoveFlags {
    let mut flags = MoveFlags::NONE;
    if input.facing.dot(input.desired_facing) < 1.0 {
        let turn_z = input.facing.cross(input.desired_facing).z;
        if turn_z > 0.0 {
            flags.turn_left = true;
        } else {
            flags.turn_right = true;
        }
    }
    if input.speed.partial_cmp(&0.0) != Some(Ordering::Greater) {
        return flags;
    }
    if input.strafing {
        let angle = input.move_direction.angle_between(input.facing);
        let side_z = input.move_direction.cross(input.facing).z;
        let st = crate::ai::strafe::strafe(angle, side_z);
        flags.forward = st.forward;
        flags.backward = st.backward;
        flags.strafe_weight = st.s;
        flags.strafe_left = st.left;
        flags.strafe_right = st.right;
    } else {
        if 0.0 < input.move_direction.dot(input.desired_facing) {
            flags.forward = true;
        } else {
            flags.backward = true;
        }
        flags.height_changed = (input.previous_z - input.z).abs() > HEIGHT_CHANGE;
    }
    flags
}

/// The flags `MovementAnimController::Update` (0x00A6BF00) acts on: none while the controller stands or stops (the anim
/// controller's +0x13C, the state `MovementController::SetState` 0x00A63800 tells it through
/// `MovementAnimController::SetState` 0x00A69C90, is 0 or 3: 0x00A6BF09..0x00A6BF22), else [`compute_move_flags`]'s.
/// The same flags are kept at +0x44 at the end of the update (0x00A6BF59) for the next frame's compare.
pub fn anim_move_flags(motion: Motion, input: &MoveInput) -> MoveFlags {
    match motion {
        Motion::Idle | Motion::Stopping => MoveFlags::NONE,
        Motion::Moving | Motion::Turning => compute_move_flags(input),
    }
}
