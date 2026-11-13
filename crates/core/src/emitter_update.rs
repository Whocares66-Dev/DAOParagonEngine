//! A sprite emitter's update (`ObjectNodeEmitterSprite<SpriteParticle>::Update` 0x00552CF0, which the linked emitter
//! inherits): whether it runs at all, and how its births are shared over the physics shapes it is bound to.

/// Whether a sprite emitter's update runs this frame (0x00552D00-0x00552D57). An emitter updated only when seen (blueprint
/// +0x131 bit 2) whose object was not seen runs nothing (0x00552D44), and neither does one whose opacity (+0x4E0) is 0 or
/// less, or a NaN (`FCOM` with 0, `TEST AH, 0x5; JP` at 0x00552D57: skipped where 0 is not below it): no motion frames, no
/// ageing, no births. The exe writes the float at +0x398 as 0 then (0x0055349C); its use is not read.
pub fn update_runs(update_only_when_visible: bool, seen: bool, opacity: f32) -> bool {
    (seen || !update_only_when_visible) && opacity > 0.0
}

/// One bound record's share of a step's births (0x00553212-0x00553284): `count` (the spawn count, 0x0053EC80) times the
/// shape's volume over the volume of all the bound shapes (+0x4D4, summed by `BindToPhysicsShapes` 0x005420F0) is added to
/// the record's carry (+4), and only a carry above 1 (`FLD1; FCOMPP`, `TEST AH, 0x5; JP` at 0x00553253: exactly 1 waits)
/// gives births: its whole part (`CVTTSS2SI`, 0x00553260), taken from it. Gives the new carry and the births. With no
/// bound volume (`total` 0 or less, which the exe would divide by) the share is nothing. The sum is the x87's, in doubles,
/// stored as a float once (0x0055323F).
pub fn shape_share(carry: f32, count: u32, volume: f32, total: f32) -> (f32, u32) {
    let part = if total > 0.0 {
        f64::from(volume) / f64::from(total)
    } else {
        0.0
    };
    let carry = (f64::from(count) * part + f64::from(carry)) as f32;
    if carry > 1.0 {
        let whole = carry as u32;
        ((f64::from(carry) - f64::from(whole)) as f32, whole)
    } else {
        (carry, 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 0x00552D44-0x00552D46: limited to updates when seen and not seen, the update runs nothing.
    #[test]
    fn an_emitter_updated_only_when_seen_does_not_run_unseen() {
        assert!(!update_runs(true, false, 1.0));
        assert!(update_runs(true, true, 1.0));
    }

    /// 0x00552D4C-0x00552D57: an opacity of 0 or less, or a NaN, runs nothing, even when seen.
    #[test]
    fn an_emitter_with_no_opacity_does_not_run() {
        for opacity in [0.0, -0.5, f32::NAN] {
            assert!(!update_runs(false, true, opacity), "opacity {opacity}");
            assert!(!update_runs(true, true, opacity), "opacity {opacity}");
        }
        assert!(update_runs(false, true, 0.01));
    }

    /// 0x00552D40-0x00552D57: not limited to updates when seen, it runs whether or not it is seen.
    #[test]
    fn an_emitter_not_limited_to_being_seen_runs_unseen() {
        assert!(update_runs(false, false, 1.0));
    }

    /// 0x00553212-0x00553284: count x volume / total added to the carry; only above 1 its whole part is born.
    #[test]
    fn a_shapes_share_is_its_volume_over_the_total() {
        // 4 x 3 / 4 = 3 > 1: 3 born, nothing carried.
        assert_eq!(shape_share(0.0, 4, 3.0, 4.0), (0.0, 3));
        // 0.5 + 5 x 1 / 2 = 3.0: 3 born.
        assert_eq!(shape_share(0.5, 5, 1.0, 2.0), (0.0, 3));
        // 0.25 + 2 x 1 / 4 = 0.75: none, carried.
        assert_eq!(shape_share(0.25, 2, 1.0, 4.0), (0.75, 0));
        // 0.5 + 3 x 1 / 2 = 2.0 > 1: the whole part, 2, taken from it.
        assert_eq!(shape_share(0.5, 3, 1.0, 2.0), (0.0, 2));
        // 0.4 + 3 x 1 / 1 = 3.4: 3 born, about 0.4 kept.
        let (carry, born) = shape_share(0.4, 3, 1.0, 1.0);
        assert_eq!(born, 3);
        assert!((carry - 0.4).abs() < 1e-6);
    }

    /// 0x00553253 (`FLD1; FCOMPP`, `TEST AH, 0x5; JP`): a carry of exactly 1 is not above 1 and waits.
    #[test]
    fn a_carry_of_exactly_one_waits() {
        assert_eq!(shape_share(0.0, 4, 1.0, 4.0), (1.0, 0));
        assert_eq!(shape_share(1.0, 0, 1.0, 4.0), (1.0, 0));
        assert_eq!(shape_share(1.0, 4, 1.0, 4.0), (0.0, 2));
    }
}
