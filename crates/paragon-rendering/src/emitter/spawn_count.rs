//! How many particles an emitter bears in a step (`ObjectNodeEmitter::ComputeSpawnCount` 0x0053EC80), and how a bound
//! emitter shares those births among the physics shapes it is bound to (the update's loop, 0x00553212-0x00553284).
//!
//! In order, each step: a burst armed by an animation event bears its drawn count once and is disarmed; a continuous
//! emitter bears by the second (a carry of time, or a drawn chance) or by the metre (a carry of distance); anything
//! else bears nothing. The count is an integer, so the arithmetic is the exe's `f32`, step by step, truncated toward
//! zero.

use super::blueprint::EmitType;
use paragon_math::math::Vec3;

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
    bits as f32 * paragon_math::random::SIGNED_UNIT_SCALE as f32 - 1.0
}

/// The unit draw of 15 random bits: the bits over 32767 (0x0053DEF0).
pub fn random_unit_float(bits: u32) -> f32 {
    bits as f32 * paragon_math::random::UNIT_SCALE as f32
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
    use crate::emitter::test_frames::Draws;

    /// Presimulation truncates the step count. Only sprites have a minimum
    /// (Update 0x00552CF0 and ObjectNodeEmitterMesh::Update 0x00583F80).
    #[test]
    fn presimulation_counts_whole_steps_with_a_minimum_for_sprites() {
        for (time, sprite, mesh) in [
            (0.01, 1, 0),
            (0.0667, 1, 1),
            (0.13, 1, 1),
            (0.2, 3, 3),
            (1.0, 15, 15),
            (2.0, 30, 30),
        ] {
            assert_eq!(presimulate_steps(time, true), sprite, "sprite {time}");
            assert_eq!(presimulate_steps(time, false), mesh, "mesh {time}");
        }
    }

    /// The bound shape's share accumulates by volume. Exactly one waits (0x00553212-0x00553284).
    #[test]
    fn a_shapes_share_waits_until_its_carry_exceeds_one() {
        for (carry, count, volume, total, expected) in [
            (0.0, 4, 3.0, 4.0, (0.0, 3)),
            (0.5, 5, 1.0, 2.0, (0.0, 3)),
            (0.25, 2, 1.0, 4.0, (0.75, 0)),
            (0.5, 3, 1.0, 2.0, (0.0, 2)),
            (0.0, 4, 1.0, 4.0, (1.0, 0)),
            (1.0, 0, 1.0, 4.0, (1.0, 0)),
            (1.0, 4, 1.0, 4.0, (0.0, 2)),
        ] {
            assert_eq!(
                shape_share(carry, count, volume, total),
                expected,
                "{count} at {volume}/{total}"
            );
        }
        let (carry, born) = shape_share(0.4, 3, 1.0, 1.0);
        assert_eq!(born, 3);
        assert!((carry - 0.4).abs() < 1e-6);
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
        // ComputeSpawnCount (0x0053EC80) returns a signed count, even when the range takes it below zero.
        for (rate, range, draw, carry, count) in [(5.0, 2.0, 0.75, 0.3, 6), (1.0, 4.5, -1.0, 0.0, -3)] {
            assert_eq!(
                step(rates(1, false, rate, range), carry, true, Vec3::ZERO, 0.5, &[draw], &[]),
                (count, carry, false, 1, 0)
            );
        }
    }

    #[test]
    fn an_unarmed_burst_or_another_kind_spawns_nothing_and_changes_nothing() {
        for (kind, armed) in [(1, false), (2, true), (7, false)] {
            assert_eq!(
                step(
                    rates(kind, false, 5.0, 2.0),
                    0.3,
                    armed,
                    Vec3::new(1.0, 1.0, 1.0),
                    0.5,
                    &[],
                    &[]
                ),
                (0, 0.3, armed, 0, 0)
            );
        }
    }

    #[test]
    fn a_rate_of_zero_or_less_or_nan_spawns_nothing_and_clears_the_carry() {
        for rate in [0.0, -1.0, f32::NAN] {
            for per_metre in [false, true] {
                assert_eq!(
                    step(
                        rates(0, per_metre, rate, 1.0),
                        0.3,
                        false,
                        Vec3::new(3.0, 4.0, 0.0),
                        0.5,
                        &[],
                        &[]
                    ),
                    (0, 0.0, false, 0, 0)
                );
            }
        }
    }

    #[test]
    fn a_negative_step_is_taken_as_zero() {
        let (n, carry, ..) = step(rates(0, false, 1.0, 0.0), 0.5, false, Vec3::ZERO, -1.0, &[], &[]);
        assert_eq!((n, carry), (0, 0.5));
    }

    #[test]
    fn by_the_metre_the_carry_gains_the_move_and_loses_what_is_spawned_over_the_rate() {
        // 0.25 + 5 metres at 2 a metre: 10.5, so 10, and 5.25 - 10 / 2 = 0.25 kept.
        assert_eq!(
            step(
                rates(0, true, 2.0, 1.0),
                0.25,
                false,
                Vec3::new(3.0, 4.0, 0.0),
                0.5,
                &[0.0],
                &[]
            ),
            (10, 0.25, false, 1, 0)
        );
    }

    #[test]
    fn by_the_metre_a_drawn_rate_of_zero_or_less_spawns_nothing_and_keeps_the_gained_carry() {
        for s in [-0.5, -1.0] {
            let (n, carry, ..) = step(
                rates(0, true, 1.0, 2.0),
                0.25,
                false,
                Vec3::new(3.0, 4.0, 0.0),
                0.5,
                &[s],
                &[],
            );
            assert_eq!((n, carry), (0, 5.25));
        }
    }

    /// ComputeSpawnCount (0x0053EC80) leaves the carry alone with a range.
    /// At one or more the count truncates. Below one a second draw decides, with ties spawning.
    #[test]
    fn a_ranged_rate_draws_a_chance_only_below_one() {
        let moved = Vec3::new(3.0, 4.0, 0.0);
        for (rate, range, dt, movement, carry, signed, chance, count) in [
            (10.0, 4.0, 0.25, Vec3::ZERO, 0.0, 0.5, None, 3),
            (10.0, 4.0, 0.375, Vec3::ZERO, 0.0, 0.5, None, 4),
            (10.0, 4.0, 0.25, moved, 0.3, 0.5, None, 3),
            (3.0, 1.0, 0.5, Vec3::ZERO, 0.0, -1.0, None, 1),
            (2.0, 1.0, 0.25, Vec3::ZERO, 0.0, 0.0, Some(0.5), 1),
            (2.0, 1.0, 0.25, Vec3::ZERO, 0.0, 0.0, Some(0.25), 1),
            (2.0, 1.0, 0.25, Vec3::ZERO, 0.0, 0.0, Some(0.75), 0),
            (2.0, 1.0, 0.25, moved, 0.3, 0.5, Some(0.0), 1),
            (2.0, 1.0, 0.25, moved, 0.3, 0.0, Some(0.75), 0),
            (2.0, 1.0, 0.25, moved, 0.3, 0.0, Some(0.25), 1),
            (1.0, 1.0, 0.5, Vec3::ZERO, 0.0, -1.0, Some(0.0), 1),
            (1.0, 1.0, 0.5, Vec3::ZERO, 0.0, -1.0, Some(0.5), 0),
            (2.0, 1.0, -1.0, Vec3::ZERO, 0.5, 1.0, Some(0.25), 0),
            (2.0, 1.0, -1.0, Vec3::ZERO, 0.5, 1.0, Some(0.0), 1),
        ] {
            assert_eq!(
                step(
                    rates(0, false, rate, range),
                    carry,
                    false,
                    movement,
                    dt,
                    &[signed],
                    chance.as_slice()
                ),
                (count, carry, false, 1, usize::from(chance.is_some())),
                "rate {rate} ± {range}, dt {dt}, draws {signed}, {chance:?}"
            );
        }
    }

    #[test]
    fn by_the_second_with_no_range_the_carry_spawns_and_is_cleared_once_any_is() {
        // 0.125 * 4 = 0.5: none, the carry kept.
        assert_eq!(
            step(rates(0, false, 4.0, 0.0), 0.0, false, Vec3::ZERO, 0.125, &[], &[]),
            (0, 0.125, false, 0, 0)
        );
        // 0.375 * 4 = 1.5: one, and the half's remainder dropped with the carry.
        assert_eq!(
            step(rates(0, false, 4.0, 0.0), 0.125, false, Vec3::ZERO, 0.25, &[], &[]),
            (1, 0.0, false, 0, 0)
        );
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
    fn the_unit_draw_is_the_bits_over_32767() {
        assert_eq!(random_unit_float(0), 0.0);
        assert_eq!(random_unit_float(32767), 1.0);
        assert_eq!(random_unit_float(16384), (16384.0_f64 / 32767.0) as f32);
    }
}
