//! The physics scene's own rules that need no scene (`Physics::PhysicsScene`): which segment
//! `Physics::PhysicsScene::RaycastAllSegment` (0x0082E420) casts at all. The host owns the scene and does the casting.

/// The squared length a segment must pass for `RaycastAllSegment` to cast it (the float at 0x00B26DD8, compared at
/// 0x0082E4B7).
pub const SEGMENT_MIN_SQUARED: f32 = 1e-6;

/// Whether `Physics::PhysicsScene::RaycastAllSegment` (0x0082E420) casts the segment from `from` to `to` at all: its
/// squared length is above [`SEGMENT_MIN_SQUARED`] (0x0082E4BD-0x0082E4C4), else nothing is cast and the hits stay as
/// they were. The ends' f32 differences (`SUBPS` at 0x0082E485) are squared and summed on the x87 stack and the sum
/// stored as an f32 (0x0082E4A9) before the compare: one rounding, as the f64 sum's here. An unordered compare (a NaN
/// length) takes the `JP` at 0x0082E4C0 and is cast. The length's own test against the same float (0x0082E4E4) then
/// always passes: a squared length above 1e-6 has a root above 1e-3.
pub fn raycast_all_segment_casts(from: [f32; 3], to: [f32; 3]) -> bool {
    let [x, y, z]: [f64; 3] = std::array::from_fn(|i| f64::from(to[i] - from[i]));
    let squared = (z * z + x * x + y * y) as f32;
    #[allow(clippy::neg_cmp_op_on_partial_ord)] // the exe's compare sends a NaN on to the cast
    let casts = !(squared <= SEGMENT_MIN_SQUARED);
    casts
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `RaycastAllSegment` 0x0082E420, which `World::CollectRayHits` 0x00648BD0 forwards to: a segment whose squared
    /// length is the float at 0x00B26DD8 or less is not cast (0x0082E4BD-0x0082E4C4); a longer one is.
    #[test]
    fn raycast_all_segment_casts_only_a_segment_of_squared_length_above_1e_6() {
        assert!(
            !raycast_all_segment_casts([1.0, 2.0, 3.0], [1.0, 2.0, 3.0]),
            "no length"
        );
        // 0.0005 long: squared 2.5e-7.
        assert!(!raycast_all_segment_casts([0.0; 3], [0.0005, 0.0, 0.0]));
        // 0.002 long: squared 4e-6.
        assert!(raycast_all_segment_casts([0.0; 3], [0.002, 0.0, 0.0]));
        assert!(raycast_all_segment_casts([0.0; 3], [0.0, -0.002, 0.0]));
        assert!(raycast_all_segment_casts([-3.0, 0.0, 0.0], [3.0, 0.0, 0.0]));
    }

    /// The compare is of the whole squared length, all three axes summed (0x0082E48D-0x0082E4A7): a difference of
    /// 0.0007 on one axis falls short alone (4.9e-7) and the three together pass (1.47e-6).
    #[test]
    fn raycast_all_segment_sums_the_three_axes_squares() {
        assert!(!raycast_all_segment_casts([0.0; 3], [0.0007, 0.0, 0.0]));
        assert!(!raycast_all_segment_casts([0.0; 3], [0.0, 0.0, 0.0007]));
        assert!(raycast_all_segment_casts([0.0; 3], [0.0007, 0.0007, 0.0007]));
    }

    /// A squared length that stores as the float itself is not cast (`TEST AH,0x41` at 0x0082E4BD: equal falls
    /// through to 0x0082E4C2), the next length up is, and a NaN length is unordered, takes the `JP` at 0x0082E4C0
    /// and is cast.
    #[test]
    fn raycast_all_segment_does_not_cast_at_the_float_and_casts_a_nan_length() {
        let squared = |d: f32| (f64::from(d) * f64::from(d)) as f32;
        // The longest length whose square stores as the float or less, found from 0.001 by single steps.
        let mut at = 0.001_f32;
        while squared(at) > SEGMENT_MIN_SQUARED {
            at = f32::from_bits(at.to_bits() - 1);
        }
        while squared(f32::from_bits(at.to_bits() + 1)) <= SEGMENT_MIN_SQUARED {
            at = f32::from_bits(at.to_bits() + 1);
        }
        let above = f32::from_bits(at.to_bits() + 1);
        assert!(!raycast_all_segment_casts([0.0; 3], [at, 0.0, 0.0]));
        assert!(raycast_all_segment_casts([0.0; 3], [above, 0.0, 0.0]));
        assert!(raycast_all_segment_casts([0.0; 3], [f32::NAN, 0.0, 0.0]));
    }
}
