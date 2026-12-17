use super::*;

#[test]
fn moving_toward_the_target_is_forward_with_all_the_weight() {
    let st = strafe(0.5, 0.0);
    assert!(st.forward && !st.backward && st.s == 1.0 && !st.left && !st.right);
    assert_eq!(weights(st), [1.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
}

#[test]
fn a_sidestep_takes_the_side_leaf_alone_and_a_slant_both() {
    // Within 89 to 91 degrees, no forward nor backward flag and s 0: the side leaf alone.
    let left = strafe(90.0, -1.0);
    assert!(!left.forward && !left.backward && left.left && !left.right && left.s == 0.0);
    assert_eq!(weights(left), [0.0, 1.0, 0.0, 0.0, 0.0, 0.0]);
    let right = strafe(90.0, 1.0);
    assert_eq!(weights(right), [0.0, 0.0, 1.0, 0.0, 0.0, 0.0]);
    // 45 degrees to the right: half walkf, half walkfr.
    let slant = strafe(45.0, 1.0);
    assert_eq!(weights(slant), [0.5, 0.0, 0.5, 0.0, 0.0, 0.0]);
}

#[test]
fn moving_away_from_the_target_is_backward() {
    assert_eq!(weights(strafe(180.0, 0.0)), [0.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    // 135 degrees to the left: half walkb, half walkbl; to the right walkbr.
    assert_eq!(weights(strafe(135.0, -1.0)), [0.0, 0.0, 0.0, 0.5, 0.5, 0.0]);
    assert_eq!(weights(strafe(135.0, 1.0)), [0.0, 0.0, 0.0, 0.5, 0.0, 0.5]);
    // Under a degree or over 179 no side is read.
    assert!(!strafe(0.5, 1.0).right && !strafe(179.5, 1.0).right);
}

/// 0x00A6A0B0: 89 to 91 degrees is a pure strafe (s 0), the backward weight is (angle - 90) / 90 up to 179 and held
/// at 1 above it, and the sides are read only between 1 and 179 degrees.
#[test]
fn the_dead_zone_and_the_backward_weight_saturate_as_the_exe_has_them() {
    for (angle, forward, backward, weight) in [
        (0.5, true, false, 1.0),
        (1.0, true, false, 0.988_888_86),
        (1.000_000_1, true, false, 0.988_888_86),
        (45.0, true, false, 0.5),
        (88.0, true, false, 0.022_222_223),
        (89.0, false, false, 0.0),
        (90.0, false, false, 0.0),
        (91.0, false, false, 0.0),
        (135.0, false, true, 0.5),
        (179.0, false, true, 0.988_888_86),
        (179.5, false, true, 1.0),
        (f32::NAN, false, false, 0.0),
    ] {
        let st = strafe(angle, 1.0);
        assert_eq!((st.forward, st.backward, st.s), (forward, backward, weight), "{angle}");
    }
    assert!(strafe(88.9, 1.0).forward);
    let just_back = strafe(91.1, 1.0);
    assert!(just_back.backward && !just_back.forward);
    assert!(strafe(178.9, 1.0).right && !strafe(179.0, 1.0).right);
    for angle in [179.01, 180.0] {
        let st = strafe(angle, 1.0);
        assert!(st.backward && st.s == 1.0 && !st.left && !st.right);
    }
    // Exactly 1 degree is forward with s under 1 and no side read.
    let one = strafe(1.0, -1.0);
    assert!(!one.left && !one.right && one.s < 1.0);
    assert_eq!(weights(one), [one.s, 0.0, 0.0, 0.0, 0.0, 0.0]);
    // A NaN angle is the dead zone, s 0 and no side: every leaf 0.
    assert_eq!(weights(strafe(f32::NAN, 1.0)), [0.0; 6]);
}

/// `UpdateStrafeWeights` (0x00A6B9B0) by its flags, `s` 0.25.
#[test]
fn the_leaves_take_the_weights_the_flags_give() {
    // (backward, left, right, weights)
    let cases = [
        // 0x00A6BB6A..0x00A6BB71: forward with neither side flag stores 0 into both side leaves, whatever `s` is.
        (false, false, false, [0.25, 0.0, 0.0, 0.0, 0.0, 0.0]),
        // 0x00A6BA9D..0x00A6BACD: forward on the left, `walkfl` takes 1 - s and `walkfr` none.
        (false, true, false, [0.25, 0.75, 0.0, 0.0, 0.0, 0.0]),
        // 0x00A6BB77..0x00A6BB9C: forward on the right alone, `walkfr` takes 1 - s and `walkfl` none.
        (false, false, true, [0.25, 0.0, 0.75, 0.0, 0.0, 0.0]),
        // 0x00A6B9F8..0x00A6BA7D: backward, `walkb` takes s and the side the flags give 1 - s; no side, neither;
        // the forward leaves none.
        (true, true, false, [0.0, 0.0, 0.0, 0.25, 0.75, 0.0]),
        (true, false, true, [0.0, 0.0, 0.0, 0.25, 0.0, 0.75]),
        (true, false, false, [0.0, 0.0, 0.0, 0.25, 0.0, 0.0]),
        // 0x00A6BA0F, 0x00A6BA96: flag 0x10 is tested before 0x20, so with both the left leaf takes the side.
        (false, true, true, [0.25, 0.75, 0.0, 0.0, 0.0, 0.0]),
        (true, true, true, [0.0, 0.0, 0.0, 0.25, 0.75, 0.0]),
    ];
    let st = |backward: bool, left, right| Strafe {
        forward: !backward,
        backward,
        s: 0.25,
        left,
        right,
    };
    for (backward, left, right, leaves) in cases {
        assert_eq!(
            weights(st(backward, left, right)),
            leaves,
            "backward {backward}, left {left}, right {right}"
        );
    }
    // 0x00A6BB25..0x00A6BBC9: the backward flag gives `paramWalkForward` and `paramWalkBackward` 1 and 0 or 0 and
    // 1, so only the half it picks carries weight, with the same flags and `s` on either.
    for (left, right) in [(false, false), (true, false), (false, true), (true, true)] {
        let forward = weights(st(false, left, right));
        let backward = weights(st(true, left, right));
        assert_eq!(forward[3..], [0.0; 3]);
        assert_eq!(backward[..3], [0.0; 3]);
        assert_eq!(forward[..3], backward[3..]);
    }
}
