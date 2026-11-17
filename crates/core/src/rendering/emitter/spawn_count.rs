//! How many particles an emitter bears in a step (`ObjectNodeEmitter::ComputeSpawnCount` 0x0053EC80), and how a bound
//! emitter shares those births among the physics shapes it is bound to (the update's loop, 0x00553212-0x00553284).
//!
//! In order, each step: a burst armed by an animation event bears its drawn count once and is disarmed; a continuous
//! emitter bears by the second (a carry of time, or a drawn chance) or by the metre (a carry of distance); anything else
//! bears nothing. The count is an integer, so the arithmetic is the exe's `f32`, step by step, truncated toward zero.

use super::blueprint::EmitType;
use crate::math::Vec3;

/// The draws a step's count and births make: `RandomSignedUnitFloat` (0x0053DF30) and `RandomUnitFloat` (0x0053DEF0).
/// The exe draws them from several shared streams; one generator gives the same distributions.
pub trait SpawnDraws {
    /// -1 to 1.
    fn signed_unit(&mut self) -> f32;
    /// 0 to 1.
    fn unit(&mut self) -> f32;
}

/// The signed draw of 15 random bits (0 to 32767): the bits times 2 / 32767, less 1 (0x0053DF30).
pub fn random_signed_unit_float(bits: u32) -> f32 {
    bits as f32 * crate::random::SIGNED_UNIT_SCALE as f32 - 1.0
}

/// The unit draw of 15 random bits: the bits over 32767 (0x0053DEF0).
pub fn random_unit_float(bits: u32) -> f32 {
    bits as f32 * crate::random::UNIT_SCALE as f32
}

/// What the count reads of its emitter: its emit type and its live rate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpawnRates {
    pub emit_type: EmitType,
    /// Births by the metre moved, not by the second (the blueprint's BirthrateInParticlesPerMeter).
    pub per_metre: bool,
    pub birth_rate: f32,
    pub birth_rate_range: f32,
}

/// A float truncated toward zero as `CVTTSS2SI` does: a NaN, or a value past the `i32` range, is `i32::MIN`.
fn truncate(x: f32) -> i32 {
    if x.is_nan() || !(-2_147_483_648.0..2_147_483_648.0).contains(&x) {
        i32::MIN
    } else {
        x as i32
    }
}

/// The births of one step (0x0053EC80): `movement` the node's move over the step, `dt` the step (a negative one is
/// taken as 0).
///
/// - A burst armed by an event bears `rate + signed * range`, truncated, and is disarmed; unarmed, or of a type that
///   never emits, nothing, the carry untouched.
/// - A continuous emitter with a rate of 0 or less (or NaN) bears nothing and its carry is cleared.
/// - By the metre: the carry gains the move's length; a rate `rate + signed * range` is drawn and, above 0, the carry
///   times it is borne, truncated, and the carry loses what was borne over that rate; at 0 or less nothing.
/// - By the second with a range: `(rate + signed * range) * dt` bears that many, truncated, at 1 or more; below 1, one
///   with that chance (a unit draw at or under it).
/// - By the second with no range: the carry gains `dt` and the carry times the rate is borne, truncated; once any is,
///   the carry is cleared whole, so at 30 steps a second a rate of 10 bears one every fourth step.
///
/// The count is the exe's `int`, and it can be negative (a burst or a per-metre draw whose range takes it below 0):
/// the caller reads it as the exe's loops do, unsigned.
pub fn compute_spawn_count(
    rates: &SpawnRates,
    carry: &mut f32,
    armed: &mut bool,
    movement: Vec3,
    dt: f32,
    draws: &mut impl SpawnDraws,
) -> i32 {
    let dt = if dt < 0.0 { 0.0 } else { dt };
    let (rate, range) = (rates.birth_rate, rates.birth_rate_range);
    match rates.emit_type {
        EmitType::Continuous => {}
        EmitType::Burst if *armed => {
            *armed = false;
            return truncate(draws.signed_unit() * range + rate);
        }
        EmitType::Burst | EmitType::Never => return 0,
    }
    // A NaN rate falls with one of 0 or less (0x0053ECAB).
    if rate <= 0.0 || rate.is_nan() {
        *carry = 0.0;
        return 0;
    }
    if rates.per_metre {
        *carry += movement.length();
        let r = draws.signed_unit() * range + rate;
        if r <= 0.0 || r.is_nan() {
            return 0;
        }
        let n = truncate(*carry * r);
        // The count read unsigned, as the exe's loop reads it (0x0053ED5A).
        *carry -= n as u32 as f32 / r;
        return n;
    }
    // A range of exactly 0 takes the carry; any other, NaN too, draws (0x0053ED81).
    if range != 0.0 || range.is_nan() {
        let x = (draws.signed_unit() * range + rate) * dt;
        if x >= 1.0 || x.is_nan() {
            return truncate(x);
        }
        return if x < draws.unit() { 0 } else { 1 };
    }
    *carry += dt;
    let n = truncate(*carry * rate);
    if n != 0 {
        *carry = 0.0;
    }
    n
}

/// One bound shape's share of a step's births (0x00553212-0x00553284): the count times the shape's volume over the
/// volume of all the bound shapes is added to the shape's carry, and only a carry above 1 bears its whole part, taken
/// from it (exactly 1 waits). Gives the new carry and the births. With no bound volume the share is nothing.
pub fn shape_share(carry: f32, count: u32, volume: f32, total: f32) -> (f32, u32) {
    let part = if total > 0.0 { volume / total } else { 0.0 };
    let carry = count as f32 * part + carry;
    if carry > 1.0 {
        let whole = carry as u32;
        (carry - whole as f32, whole)
    } else {
        (carry, 0)
    }
}

/// A presimulation's step, in seconds (the float at 0x00AF8A3C).
pub const PRESIMULATE_STEP: f32 = 0.0666;

/// The steps a presimulation of `time` seconds runs (0x00552DBA-0x00552DF2; the mesh emitter's 0x00584005-0x0058402C):
/// the time over [`PRESIMULATE_STEP`], truncated. A sprite emitter runs at least one; a mesh emitter none under one
/// step.
pub fn presimulate_steps(time: f32, at_least_one: bool) -> u32 {
    let whole = (time / PRESIMULATE_STEP) as u32;
    if at_least_one { whole.max(1) } else { whole }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rendering::emitter::test_frames::Draws;

    /// ObjectNodeEmitterMesh<MeshParticle>::Update 0x00583F80, 0x00584005-0x00584028: the time over the double 0.0666
    /// (0x00AF8A40), truncated, with no minimum: a time under one step runs none.
    #[test]
    fn object_node_emitter_mesh_update_0x00583f80_presimulates_the_whole_steps_of_its_time() {
        assert_eq!(presimulate_steps(0.01, false), 0);
        assert_eq!(presimulate_steps(0.0667, false), 1);
        // 0.2 / 0.0666 is 3.003, 0.13 / 0.0666 is 1.95: truncated, not rounded.
        assert_eq!(presimulate_steps(0.2, false), 3);
        assert_eq!(presimulate_steps(0.13, false), 1);
        assert_eq!(presimulate_steps(1.0, false), 15);
        assert_eq!(presimulate_steps(2.0, false), 30);
    }

    /// Update 0x00552CF0, 0x00552DE6-0x00552DF2 (`CMP EAX, ECX; JA`): the sprite's count is at least one, the mesh
    /// emitter's (0x00584028) is not.
    #[test]
    fn a_sprite_presimulation_runs_at_least_one_step() {
        assert_eq!(presimulate_steps(0.01, true), 1);
        assert_eq!(presimulate_steps(0.2, true), 3);
        assert_eq!(presimulate_steps(1.0, true), 15);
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

    fn rates(kind: u32, per_metre: bool, birth_rate: f32, birth_rate_range: f32) -> SpawnRates {
        SpawnRates {
            emit_type: EmitType::from_file(kind),
            per_metre,
            birth_rate,
            birth_rate_range,
        }
    }

    #[test]
    fn an_armed_burst_spawns_its_drawn_rate_truncated_and_is_disarmed() {
        let mut draws = Draws {
            signed: vec![0.75],
            ..Default::default()
        };
        let (mut carry, mut armed) = (0.3, true);
        let n = compute_spawn_count(
            &rates(1, false, 5.0, 2.0),
            &mut carry,
            &mut armed,
            Vec3::ZERO,
            0.5,
            &mut draws,
        );
        assert_eq!(n, 6);
        assert!(!armed);
        assert_eq!(carry, 0.3);
        assert_eq!((draws.signed_made, draws.unit_made), (1, 0));
    }

    #[test]
    fn an_unarmed_burst_or_another_kind_spawns_nothing_and_changes_nothing() {
        for (kind, was_armed) in [(1, false), (2, true), (7, false)] {
            let mut draws = Draws::default();
            let (mut carry, mut armed) = (0.3, was_armed);
            let n = compute_spawn_count(
                &rates(kind, false, 5.0, 2.0),
                &mut carry,
                &mut armed,
                Vec3::new(1.0, 1.0, 1.0),
                0.5,
                &mut draws,
            );
            assert_eq!(n, 0);
            assert_eq!(carry, 0.3);
            assert_eq!(armed, was_armed);
            assert_eq!((draws.signed_made, draws.unit_made), (0, 0));
        }
    }

    #[test]
    fn a_rate_of_zero_or_less_or_nan_spawns_nothing_and_clears_the_carry() {
        for rate in [0.0, -1.0, f32::NAN] {
            for per_metre in [false, true] {
                let mut draws = Draws::default();
                let (mut carry, mut armed) = (0.3, false);
                let n = compute_spawn_count(
                    &rates(0, per_metre, rate, 1.0),
                    &mut carry,
                    &mut armed,
                    Vec3::new(3.0, 4.0, 0.0),
                    0.5,
                    &mut draws,
                );
                assert_eq!(n, 0);
                assert_eq!(carry, 0.0);
                assert_eq!((draws.signed_made, draws.unit_made), (0, 0));
            }
        }
    }

    #[test]
    fn a_negative_step_is_taken_as_zero() {
        let mut draws = Draws::default();
        let (mut carry, mut armed) = (0.5, false);
        let n = compute_spawn_count(
            &rates(0, false, 1.0, 0.0),
            &mut carry,
            &mut armed,
            Vec3::ZERO,
            -1.0,
            &mut draws,
        );
        assert_eq!(n, 0);
        assert_eq!(carry, 0.5);
    }

    #[test]
    fn by_the_metre_the_carry_gains_the_move_and_loses_what_is_spawned_over_the_rate() {
        let mut draws = Draws {
            signed: vec![0.0],
            ..Default::default()
        };
        let (mut carry, mut armed) = (0.25, false);
        // 0.25 + 5 metres at 2 a metre: 10.5, so 10, and 5.25 - 10 / 2 = 0.25 kept.
        let n = compute_spawn_count(
            &rates(0, true, 2.0, 1.0),
            &mut carry,
            &mut armed,
            Vec3::new(3.0, 4.0, 0.0),
            0.5,
            &mut draws,
        );
        assert_eq!(n, 10);
        assert_eq!(carry, 0.25);
        assert_eq!((draws.signed_made, draws.unit_made), (1, 0));
    }

    #[test]
    fn by_the_metre_a_drawn_rate_of_zero_or_less_spawns_nothing_and_keeps_the_gained_carry() {
        for s in [-0.5, -1.0] {
            let mut draws = Draws {
                signed: vec![s],
                ..Default::default()
            };
            let (mut carry, mut armed) = (0.25, false);
            let n = compute_spawn_count(
                &rates(0, true, 1.0, 2.0),
                &mut carry,
                &mut armed,
                Vec3::new(3.0, 4.0, 0.0),
                0.5,
                &mut draws,
            );
            assert_eq!(n, 0);
            assert_eq!(carry, 5.25);
        }
    }

    #[test]
    fn by_the_second_with_a_range_one_or_more_is_truncated_with_no_second_draw() {
        let mut draws = Draws {
            signed: vec![0.5, 0.5],
            ..Default::default()
        };
        let (mut carry, mut armed) = (0.0, false);
        // (10 + 0.5 * 4) * 0.25 = 3; (10 + 0.5 * 4) * 0.375 = 4.5.
        let n = compute_spawn_count(
            &rates(0, false, 10.0, 4.0),
            &mut carry,
            &mut armed,
            Vec3::ZERO,
            0.25,
            &mut draws,
        );
        assert_eq!(n, 3);
        let n = compute_spawn_count(
            &rates(0, false, 10.0, 4.0),
            &mut carry,
            &mut armed,
            Vec3::ZERO,
            0.375,
            &mut draws,
        );
        assert_eq!(n, 4);
        assert_eq!((draws.signed_made, draws.unit_made), (2, 0));
    }

    #[test]
    fn by_the_second_with_a_range_below_one_spawns_one_when_at_or_over_the_unit_draw() {
        // (2 + 0 * 1) * 0.25 = 0.5 against draws of 0.5, 0.25 and 0.75.
        for (u, expected) in [(0.5, 1), (0.25, 1), (0.75, 0)] {
            let mut draws = Draws {
                signed: vec![0.0],
                unit: vec![u],
                ..Default::default()
            };
            let (mut carry, mut armed) = (0.0, false);
            let n = compute_spawn_count(
                &rates(0, false, 2.0, 1.0),
                &mut carry,
                &mut armed,
                Vec3::ZERO,
                0.25,
                &mut draws,
            );
            assert_eq!(n, expected);
            assert_eq!((draws.signed_made, draws.unit_made), (1, 1));
        }
    }

    #[test]
    fn by_the_second_with_a_range_the_carry_is_untouched() {
        for (s, u) in [(0.5, 0.0), (0.0, 0.75), (0.0, 0.25)] {
            let mut draws = Draws {
                signed: vec![s],
                unit: vec![u],
                ..Default::default()
            };
            let (mut carry, mut armed) = (0.3, false);
            compute_spawn_count(
                &rates(0, false, 2.0, 1.0),
                &mut carry,
                &mut armed,
                Vec3::new(3.0, 4.0, 0.0),
                0.25,
                &mut draws,
            );
            assert_eq!(carry, 0.3);
        }
    }

    #[test]
    fn by_the_second_with_no_range_the_carry_spawns_and_is_cleared_once_any_is() {
        let mut draws = Draws::default();
        let (mut carry, mut armed) = (0.0, false);
        // 0.125 * 4 = 0.5: none, the carry kept.
        let n = compute_spawn_count(
            &rates(0, false, 4.0, 0.0),
            &mut carry,
            &mut armed,
            Vec3::ZERO,
            0.125,
            &mut draws,
        );
        assert_eq!(n, 0);
        assert_eq!(carry, 0.125);
        // 0.375 * 4 = 1.5: one, and the half's remainder dropped with the carry.
        let n = compute_spawn_count(
            &rates(0, false, 4.0, 0.0),
            &mut carry,
            &mut armed,
            Vec3::ZERO,
            0.25,
            &mut draws,
        );
        assert_eq!(n, 1);
        assert_eq!(carry, 0.0);
        assert_eq!((draws.signed_made, draws.unit_made), (0, 0));
    }

    /// One step with the draws given: (count, carry after, armed after, signed draws made, unit draws made).
    fn step(
        rates: SpawnRates,
        carry: f32,
        armed: bool,
        movement: Vec3,
        dt: f32,
        signed: &[f32],
        unit: &[f32],
    ) -> (i32, f32, bool, usize, usize) {
        let mut draws = Draws {
            signed: signed.to_vec(),
            unit: unit.to_vec(),
            ..Default::default()
        };
        let (mut carry, mut armed) = (carry, armed);
        let n = compute_spawn_count(&rates, &mut carry, &mut armed, movement, dt, &mut draws);
        (n, carry, armed, draws.signed_made, draws.unit_made)
    }

    #[test]
    fn an_armed_burst_whose_range_takes_it_below_zero_spawns_a_negative_count() {
        // 1 - 1 * 4.5 = -3.5, truncated toward zero.
        assert_eq!(
            step(rates(1, false, 1.0, 4.5), 0.0, true, Vec3::ZERO, 0.5, &[-1.0], &[]),
            (-3, 0.0, false, 1, 0)
        );
    }

    #[test]
    fn by_the_metre_no_move_adds_nothing_and_short_moves_gather_into_a_long_ones_births() {
        // No move: the carry stays, and the signed draw is made even with no range.
        assert_eq!(
            step(rates(0, true, 1.0, 0.0), 0.5, false, Vec3::ZERO, 0.5, &[0.0], &[]),
            (0, 0.5, false, 1, 0)
        );
        // Four quarter metres at one a metre: none, none, none, then one, nothing kept.
        let mut draws = Draws {
            signed: vec![0.0; 4],
            ..Default::default()
        };
        let (mut carry, mut armed) = (0.0, false);
        let counts: Vec<i32> = (0..4)
            .map(|_| {
                compute_spawn_count(
                    &rates(0, true, 1.0, 0.0),
                    &mut carry,
                    &mut armed,
                    Vec3::new(0.25, 0.0, 0.0),
                    0.5,
                    &mut draws,
                )
            })
            .collect();
        assert_eq!(counts, [0, 0, 0, 1]);
        assert_eq!(carry, 0.0);
        assert_eq!(
            step(
                rates(0, true, 1.0, 0.0),
                0.0,
                false,
                Vec3::new(1.0, 0.0, 0.0),
                0.5,
                &[0.0],
                &[]
            ),
            (1, 0.0, false, 1, 0)
        );
    }

    #[test]
    fn by_the_second_with_a_range_exactly_one_is_a_count_and_zero_spawns_on_a_unit_draw_of_zero() {
        // (3 - 1) * 0.5 = 1: a count, with no unit draw.
        assert_eq!(
            step(rates(0, false, 3.0, 1.0), 0.0, false, Vec3::ZERO, 0.5, &[-1.0], &[]),
            (1, 0.0, false, 1, 0)
        );
        // (1 - 1) * 0.5 = 0: one against a unit draw of 0, none against any above.
        assert_eq!(
            step(rates(0, false, 1.0, 1.0), 0.0, false, Vec3::ZERO, 0.5, &[-1.0], &[0.0]),
            (1, 0.0, false, 1, 1)
        );
        assert_eq!(
            step(rates(0, false, 1.0, 1.0), 0.0, false, Vec3::ZERO, 0.5, &[-1.0], &[0.5]),
            (0, 0.0, false, 1, 1)
        );
    }

    #[test]
    fn by_the_second_with_a_range_a_count_of_one_or_more_leaves_the_carry() {
        // (10 + 0.5 * 4) * 0.25 = 3.
        assert_eq!(
            step(
                rates(0, false, 10.0, 4.0),
                0.3,
                false,
                Vec3::new(3.0, 4.0, 0.0),
                0.25,
                &[0.5],
                &[]
            ),
            (3, 0.3, false, 1, 0)
        );
    }

    #[test]
    fn a_negative_step_with_a_range_spawns_only_on_a_unit_draw_of_zero() {
        // The step taken as 0, x is 0 whatever the drawn rate.
        assert_eq!(
            step(rates(0, false, 2.0, 1.0), 0.5, false, Vec3::ZERO, -1.0, &[1.0], &[0.25]),
            (0, 0.5, false, 1, 1)
        );
    }

    #[test]
    fn the_unit_draw_is_the_bits_over_32767() {
        assert_eq!(random_unit_float(0), 0.0);
        assert_eq!(random_unit_float(32767), 1.0);
        assert_eq!(random_unit_float(16384), (16384.0_f64 / 32767.0) as f32);
    }
}
