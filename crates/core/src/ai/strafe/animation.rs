/// The strafe's reading of the angle between the move direction and the facing (`ComputeMoveFlags`, 0x00A6A0B0): which
/// way it moves against the facing, the weight `s` the forward or backward leaf takes (the side leaf takes `1 - s`) and
/// the side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strafe {
    /// Flag 1 (moving forward: under 89 degrees).
    pub forward: bool,
    /// Flag 2 (moving backward: over 91 degrees).
    pub backward: bool,
    pub s: f32,
    /// Flag 0x10 (the cross product's z under 0), flag 0x20 (not under 0): only where the angle is between 1 and 179
    /// degrees.
    pub left: bool,
    pub right: bool,
}

/// The angle, degrees, under which the strafe moves forward (the float at 0x00B59ACC, compared at 0x00A6A170).
pub const STRAFE_FORWARD_UNDER: f32 = 89.0;
/// The angle over which it moves backward (the float at 0x00B59AC4, compared at 0x00A6A1A7).
pub const STRAFE_BACKWARD_OVER: f32 = 91.0;
/// The angle past which the backward leaf takes all and no side is read (the float at 0x00B59AC8, 0x00A6A1B0,
/// 0x00A6A1D3).
pub const STRAFE_BACK_FULL: f32 = 179.0;
/// The right angle the forward and backward weights are measured from and over (the double at 0x00B02CC0, 0x00A6A193
/// and 0x00A6A1C2).
pub const STRAFE_RIGHT_ANGLE: f64 = 90.0;

/// `ComputeMoveFlags`' strafing branch (0x00A6A14C..0x00A6A21C, [`crate::ai::movement::compute_move_flags`]): `angle`
/// the degrees between the move direction and the facing (`Vector3::AngleBetween`), `cross_z` the z of their cross
/// product (move direction x facing). Every test is the exe's as its `FCOM` falls: an angle that is not under 89 nor
/// over 91 (a NaN too) is the dead zone, and a side whose z is not under 0 (a NaN too, 0x00A6A209) is the right. The
/// weight's difference and quotient stay on the x87 stack against the double 90 and are rounded to a float once, at the
/// store to +0x4C (0x00A6A19B to 0x00A6A19D, 0x00A6A1C8 to 0x00A6A1CA, 0x00A6A1D0).
pub fn strafe(angle: f32, cross_z: f32) -> Strafe {
    let (mut forward, mut backward) = (false, false);
    let s = if angle < STRAFE_FORWARD_UNDER {
        forward = true;
        if angle >= 1.0 {
            ((STRAFE_RIGHT_ANGLE - f64::from(angle)) / STRAFE_RIGHT_ANGLE) as f32
        } else {
            1.0
        }
    } else if angle.partial_cmp(&STRAFE_BACKWARD_OVER) != Some(std::cmp::Ordering::Greater) {
        0.0
    } else {
        backward = true;
        if angle <= STRAFE_BACK_FULL {
            ((f64::from(angle) - STRAFE_RIGHT_ANGLE) / STRAFE_RIGHT_ANGLE) as f32
        } else {
            1.0
        }
    };
    let sided = angle < STRAFE_BACK_FULL && angle > 1.0;
    Strafe {
        forward,
        backward,
        s,
        left: sided && cross_z < 0.0,
        right: sided && cross_z.partial_cmp(&0.0) != Some(std::cmp::Ordering::Less),
    }
}

/// The six leaves of the combat movement tree, in the order `walkf`, `walkfl`, `walkfr`, `walkb`, `walkbl`, `walkbr`
/// (`UpdateStrafeWeights` 0x00A6B9B0): the half the backward flag (2) picks takes `s` on its straight leaf, `1 - s` on
/// its left leaf with flag 0x10 set, else `1 - s` on its right leaf with flag 0x20 set, and 0 on each side with neither
/// (0x00A6BB6A..0x00A6BB71 forward and 0x00A6BA4C..0x00A6BA61 backward store 0 into both sides; an angle of exactly 1
/// degree or a NaN one reads no side with `s` under 1). The other half's three leaves are 0.
pub fn weights(st: Strafe) -> [f32; 6] {
    let side = 1.0 - st.s;
    let left = if st.left { side } else { 0.0 };
    let right = if st.right && !st.left { side } else { 0.0 };
    if st.backward {
        [0.0, 0.0, 0.0, st.s, left, right]
    } else {
        [st.s, left, right, 0.0, 0.0, 0.0]
    }
}

#[cfg(test)]
mod tests;
