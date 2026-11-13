//! An emitter's births a step (`GraphicsStructures::ObjectNodeEmitter::ComputeSpawnCount`, 0x0053EC80), as a pure rule:
//! how many particles it spawns, from its kind, its birth rate and range, its carry and its burst's arming.

/// The draws the spawn count makes, on the emitter's stream (0x00C31994).
pub trait SpawnDraws {
    /// `RandomSignedUnitFloat` (0x0053DF30): -1 to 1, [`random_signed_unit_float`] of the stream's next bits.
    fn signed_unit(&mut self) -> f32;
    /// `RandomUnitFloat` (0x0053DEF0): 0 to 1, [`random_unit_float`] of the stream's next bits.
    fn unit(&mut self) -> f32;
}

/// What the spawn count reads of its emitter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpawnRates {
    /// The emitter's kind (+0x414): 0 at its birth rate, 1 a burst; any other spawns nothing.
    pub kind: u32,
    /// Births by the metre moved, not by the second (the blueprint's +0x130 bit 4).
    pub per_metre: bool,
    /// The birth rate (+0x33C).
    pub birth_rate: f32,
    /// The birth rate's range (+0x340).
    pub birth_rate_range: f32,
}

/// `RandomSignedUnitFloat`'s scale, 2 / 32767 (the double at 0x00AF7EB8, multiplied at 0x0053DF54).
const SIGNED_UNIT_SCALE: f64 = 6.103_701_895_199_438e-5;
/// `RandomSignedUnitFloat`'s offset (the double at 0x00ADE218, taken off at 0x0053DF5A).
const SIGNED_UNIT_OFFSET: f64 = 1.0;
/// `RandomUnitFloat`'s scale, 1 / 32767 (the double at 0x00AF7EB0, multiplied at 0x0053DF14).
const UNIT_SCALE: f64 = 1.0 / 32767.0;

/// `RandomSignedUnitFloat` (0x0053DF30) of the stream's next 15 bits (0 to 32767): the bits times 2 / 32767 less 1 as
/// the x87 carries them, rounded to a float once, at the store (0x0053DF60). -1 to 1.
pub fn random_signed_unit_float(bits: u32) -> f32 {
    (f64::from(bits) * SIGNED_UNIT_SCALE - SIGNED_UNIT_OFFSET) as f32
}

/// `RandomUnitFloat` (0x0053DEF0) of the stream's next 15 bits (0 to 32767): the bits times 1 / 32767 as the x87
/// carries them, rounded to a float at the store (0x0053DF1A). 0 to 1.
pub fn random_unit_float(bits: u32) -> f32 {
    (f64::from(bits) * UNIT_SCALE) as f32
}

/// 2^32, added to a negative count read as unsigned (the float at 0x00AE095C).
const UNSIGNED_SPAN: f64 = 4_294_967_296.0;

/// `CVTTSS2SI`: truncated toward zero, and a NaN or a value out of the `i32` range the indefinite integer, `i32::MIN`.
fn cvttss2si(x: f32) -> i32 {
    if x.is_nan() || !(-2_147_483_648.0..2_147_483_648.0).contains(&x) {
        i32::MIN
    } else {
        x as i32
    }
}

/// `GraphicsStructures::ObjectNodeEmitter::ComputeSpawnCount` (0x0053EC80): the particles an emitter spawns this step,
/// `movement` being its move over the step and `dt` the step (a negative one taken as 0).
///
/// - A burst (kind 1) armed by an event spawns `rate + signed * range`, truncated, and is disarmed; unarmed, or of a
///   kind other than 0 or 1, nothing, the carry untouched.
/// - Kind 0 with a birth rate of 0 or less (or NaN) spawns nothing and clears the carry (0x0053EE0D).
/// - By the metre: the carry gains the move's length, a rate `rate + signed * range` is drawn and, above 0, the carry
///   times it is spawned, truncated, and the carry loses what was spawned over the rate; at 0 or less nothing.
/// - By the second with a range: `(rate + signed * range) * dt` spawns that many, truncated, at 1 or more; below 1,
///   one with that chance (`unit` at or under it).
/// - By the second with no range: the carry gains `dt` and the carry times the rate is spawned, truncated; once any
///   is, the carry is cleared, remainder and all.
///
/// The count is the exe's `int`: a NaN or overflowing product gives `i32::MIN`. `Math::FastSqrt` (0x0052CFF0) is
/// `RSQRTSS` with one Newton step, the processor's estimate and so a few ulps from the exact root, which is used here;
/// the x87's chains are kept in `f64`, rounded where the exe stores a float.
pub fn compute_spawn_count(
    rates: &SpawnRates,
    carry: &mut f32,
    armed: &mut bool,
    movement: [f32; 3],
    dt: f32,
    draws: &mut impl SpawnDraws,
) -> i32 {
    let dt = if dt < 0.0 { 0.0 } else { dt };
    let rate = rates.birth_rate;
    let range = rates.birth_rate_range;
    let drawn = |s: f32| f64::from(s) * f64::from(range) + f64::from(rate);
    match rates.kind {
        0 => {}
        1 if *armed => {
            let s = draws.signed_unit();
            *armed = false;
            return cvttss2si(drawn(s) as f32);
        }
        _ => return 0,
    }
    // 0x0053ECAB: a NaN rate falls with one of 0 or less.
    if rate <= 0.0 || rate.is_nan() {
        *carry = 0.0;
        return 0;
    }
    if rates.per_metre {
        let [x, y, z] = movement.map(f64::from);
        // 0x0053ECDE-0x0053ECEE: x's and y's squares summed, then z's added, stored as a float.
        let squared = (x * x + y * y + z * z) as f32;
        // FastSqrt answers 0 at 0 or less; a sum of squares is never below 0.
        let length = if squared > 0.0 || squared.is_nan() {
            squared.sqrt()
        } else {
            0.0
        };
        *carry += length;
        let r = drawn(draws.signed_unit()) as f32;
        // 0x0053ED2E: 0 or less, or NaN, spawns nothing and keeps the carry.
        if r <= 0.0 || r.is_nan() {
            return 0;
        }
        let n = cvttss2si((f64::from(*carry) * f64::from(r)) as f32);
        let spawned = if n < 0 {
            f64::from(n) + UNSIGNED_SPAN
        } else {
            f64::from(n)
        };
        *carry = (f64::from(*carry) - spawned / f64::from(r)) as f32;
        return n;
    }
    // 0x0053ED81: a range of exactly 0 takes the carry; any other, NaN too, draws.
    if range != 0.0 || range.is_nan() {
        let x = (drawn(draws.signed_unit()) * f64::from(dt)) as f32;
        // 0x0053EDA9: 1 or more, or NaN, is truncated.
        if x >= 1.0 || x.is_nan() {
            return cvttss2si(x);
        }
        return if x < draws.unit() { 0 } else { 1 };
    }
    *carry = (f64::from(*carry) + f64::from(dt)) as f32;
    let n = cvttss2si((f64::from(*carry) * f64::from(rate)) as f32);
    if n != 0 {
        *carry = 0.0;
    }
    n
}

/// The static friction every physics emitter's material is given (the float at 0x00AE7104, stored at 0x00550440).
pub const PARTICLE_STATIC_FRICTION: f32 = 0.5;

/// The contact material a physics emitter's particles are made of (`Physics::MaterialPrototype`, 0x0081CCF0, its first
/// three floats).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParticleMaterial {
    /// The emitter's friction (+0x3E4, the blueprint's +0x2A8; the prototype's +0x0).
    pub dynamic_friction: f32,
    /// [`PARTICLE_STATIC_FRICTION`], whatever the emitter (the prototype's +0x4).
    pub static_friction: f32,
    /// The emitter's bounciness (+0x3E0, the blueprint's +0x2A4; the prototype's +0x8).
    pub restitution: f32,
}

/// `GraphicsStructures::ObjectNodeEmitterSprite<SpriteParticle>::RegisterPhysics` (0x00550370), which a linked sprite
/// emitter shares: a physics emitter (the blueprint's +0x130 bit 0) registers a material of its friction, a static
/// friction of 0.5 and its bounciness with the physics world (slot +0x44); any other registers none. The material's
/// name, the emitter's own or "ObjectNodeEmitterSprite_%d" of its address where it has none, is plumbing.
pub fn register_physics(is_physics_emitter: bool, bounciness: f32, friction: f32) -> Option<ParticleMaterial> {
    is_physics_emitter.then_some(ParticleMaterial {
        dynamic_friction: friction,
        static_friction: PARTICLE_STATIC_FRICTION,
        restitution: bounciness,
    })
}

/// `GraphicsStructures::SpriteParticle::ApplyMovementSpread` (0x0057C340): a particle's velocity turned now and then.
/// Each update draws `unit` (0 to 1); only with the delay times the step (a float) at or above it (a NaN is neither,
/// and leaves the velocity: the `FCOMPP`'s C0 at 0x0057C397-0x0057C39E) is the velocity turned
/// about the particle's `first` axis by `signed * spread[0]`, then about its `second` by `signed * spread[1]`
/// ([`rotate_about_axis`](crate::angle::rotate_about_axis), the axes as they are), each turn and its draw made only for
/// a spread other than 0 (NaN included, 0x0057C3E5-0x0057C3ED, 0x0057C45B-0x0057C463). Each angle is the draw times the
/// spread, rounded to a float (0x0057C42C-0x0057C437).
pub fn apply_movement_spread(
    velocity: [f32; 3],
    first: [f32; 3],
    second: [f32; 3],
    delay: f32,
    spread: [f32; 2],
    dt: f32,
    draws: &mut impl SpawnDraws,
) -> [f32; 3] {
    let chance = draws.unit();
    // 0x0057C389-0x0057C39E: the delay's share of the step below the draw, or unordered with it, leaves the velocity
    // alone.
    let share = (f64::from(delay) * f64::from(dt)) as f32;
    if share.partial_cmp(&chance).is_none_or(std::cmp::Ordering::is_lt) {
        return velocity;
    }
    let mut v = velocity;
    for (axis, spread) in [(first, spread[0]), (second, spread[1])] {
        if spread != 0.0 {
            let angle = (f64::from(draws.signed_unit()) * f64::from(spread)) as f32;
            v = crate::angle::rotate_about_axis(v, axis, angle);
        }
    }
    v
}

/// How far off the contact a landed physics particle is put, along the reversed contact normal (the double at 0x00AE7FF0,
/// 0x005543E6).
const CONTACT_OFFSET: f64 = 0.01;

/// `GraphicsStructures::PhysicsSpriteParticle::OnContact` (0x00554280): where a physics particle that touched something
/// lands, which its splat is spawned at (SpawnSplat 0x005405E0 reads the particle's place alone). It is the contact
/// point plus the reversed contact `normal` times 0.01, each product rounded to a float (0x005543DB-0x00554413). The
/// point and the normal are the caller's (BeginUpdate 0x0046E040, a contact record's +0x08 and +0x14).
///
/// Left: the mark to splat (+0x75, 0x0055428D) is the caller's here (the app ages the particle out and keeps the
/// landing). The turn of the particle's axes (+0x40, +0x50) and facing (+0x60) to the reversed normal
/// (0x00554291-0x005543D3) is never seen: the next UpdateParticles splats and removes the marked particle
/// (0x00552486-0x0055249A) before any fill. The w lane the `ADDPS` at 0x00554410 also sums has no reader. The actor's
/// release (ReleasePhysicsActor 0x00553F60, 0x0055441A) has no actor to free: a physics particle here is a sweep.
pub fn on_contact(point: [f32; 3], normal: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| point[i] + (f64::from(-normal[i]) * CONTACT_OFFSET) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `OnContact` 0x00554280 (0x005543DB-0x00554413): the particle goes at the contact point plus the reversed normal
    /// times 0.01.
    #[test]
    fn on_contact_puts_the_particle_off_the_point_against_the_normal() {
        assert_eq!(
            on_contact([1.0, 2.0, 3.0], [0.0, 0.0, -1.0]),
            [1.0, 2.0, 3.0 + 0.01_f32]
        );
        assert_eq!(on_contact([0.0, 0.0, 0.0], [1.0, 0.0, 0.0]), [-0.01, 0.0, 0.0]);
    }

    /// `OnContact` 0x00554280 (0x005543E6-0x00554407): each component of the offset is the reversed normal's times the
    /// double 0.01, rounded to a float, then added to the point.
    #[test]
    fn on_contact_rounds_each_offset_part_to_a_float_before_adding() {
        let normal = [-0.3_f32, -0.7, -0.9];
        let point = [10.0_f32, -20.0, 0.5];
        let expected: [f32; 3] = std::array::from_fn(|i| point[i] + (f64::from(-normal[i]) * CONTACT_OFFSET) as f32);
        assert_eq!(on_contact(point, normal), expected);
        // The double's product, not the float 0.01's.
        assert_eq!(
            on_contact([0.0; 3], [-0.3, 0.0, 0.0])[0],
            (0.3_f32 as f64 * CONTACT_OFFSET) as f32
        );
    }

    /// `OnContact` 0x00554280: a zero normal leaves the particle on the contact point.
    #[test]
    fn on_contact_with_no_normal_stays_on_the_point() {
        assert_eq!(on_contact([4.0, 5.0, 6.0], [0.0; 3]), [4.0, 5.0, 6.0]);
    }

    /// The draws given in order, and how many of each were made.
    #[derive(Default)]
    struct Draws {
        signed: Vec<f32>,
        unit: Vec<f32>,
        signed_made: usize,
        unit_made: usize,
    }

    impl SpawnDraws for Draws {
        fn signed_unit(&mut self) -> f32 {
            self.signed_made += 1;
            self.signed[self.signed_made - 1]
        }

        fn unit(&mut self) -> f32 {
            self.unit_made += 1;
            self.unit[self.unit_made - 1]
        }
    }

    #[test]
    fn an_emitter_that_is_not_physics_registers_no_material() {
        assert_eq!(register_physics(false, 0.5, 0.25), None);
    }

    #[test]
    fn a_physics_emitters_dynamic_friction_is_its_friction() {
        let m = register_physics(true, 0.75, 0.25).unwrap();
        assert_eq!(m.dynamic_friction, 0.25);
    }

    #[test]
    fn a_physics_emitters_static_friction_is_half_whatever_its_numbers() {
        for (bounciness, friction) in [(0.75, 0.25), (0.0, 0.0), (2.0, 3.0)] {
            let m = register_physics(true, bounciness, friction).unwrap();
            assert_eq!(m.static_friction, PARTICLE_STATIC_FRICTION);
        }
    }

    #[test]
    fn a_physics_emitters_restitution_is_its_bounciness() {
        let m = register_physics(true, 0.75, 0.25).unwrap();
        assert_eq!(m.restitution, 0.75);
    }

    #[test]
    fn a_physics_emitters_numbers_pass_unclamped() {
        let m = register_physics(true, -0.5, 1.5).unwrap();
        assert_eq!(
            m,
            ParticleMaterial {
                dynamic_friction: 1.5,
                static_friction: PARTICLE_STATIC_FRICTION,
                restitution: -0.5,
            }
        );
    }

    fn rates(kind: u32, per_metre: bool, birth_rate: f32, birth_rate_range: f32) -> SpawnRates {
        SpawnRates {
            kind,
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
            [0.0; 3],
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
                [1.0; 3],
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
                    [3.0, 4.0, 0.0],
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
            [0.0; 3],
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
            [3.0, 4.0, 0.0],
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
                [3.0, 4.0, 0.0],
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
            [0.0; 3],
            0.25,
            &mut draws,
        );
        assert_eq!(n, 3);
        let n = compute_spawn_count(
            &rates(0, false, 10.0, 4.0),
            &mut carry,
            &mut armed,
            [0.0; 3],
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
                [0.0; 3],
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
                [3.0, 4.0, 0.0],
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
            [0.0; 3],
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
            [0.0; 3],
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
        movement: [f32; 3],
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
            step(rates(1, false, 1.0, 4.5), 0.0, true, [0.0; 3], 0.5, &[-1.0], &[]),
            (-3, 0.0, false, 1, 0)
        );
    }

    #[test]
    fn by_the_metre_no_move_adds_nothing_and_short_moves_gather_into_a_long_ones_births() {
        // No move: the carry stays, and the signed draw is made even with no range.
        assert_eq!(
            step(rates(0, true, 1.0, 0.0), 0.5, false, [0.0; 3], 0.5, &[0.0], &[]),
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
                    [0.25, 0.0, 0.0],
                    0.5,
                    &mut draws,
                )
            })
            .collect();
        assert_eq!(counts, [0, 0, 0, 1]);
        assert_eq!(carry, 0.0);
        assert_eq!(
            step(rates(0, true, 1.0, 0.0), 0.0, false, [1.0, 0.0, 0.0], 0.5, &[0.0], &[]),
            (1, 0.0, false, 1, 0)
        );
    }

    #[test]
    fn by_the_second_with_a_range_exactly_one_is_a_count_and_zero_spawns_on_a_unit_draw_of_zero() {
        // (3 - 1) * 0.5 = 1: a count, with no unit draw.
        assert_eq!(
            step(rates(0, false, 3.0, 1.0), 0.0, false, [0.0; 3], 0.5, &[-1.0], &[]),
            (1, 0.0, false, 1, 0)
        );
        // (1 - 1) * 0.5 = 0: one against a unit draw of 0, none against any above.
        assert_eq!(
            step(rates(0, false, 1.0, 1.0), 0.0, false, [0.0; 3], 0.5, &[-1.0], &[0.0]),
            (1, 0.0, false, 1, 1)
        );
        assert_eq!(
            step(rates(0, false, 1.0, 1.0), 0.0, false, [0.0; 3], 0.5, &[-1.0], &[0.5]),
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
                [3.0, 4.0, 0.0],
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
            step(rates(0, false, 2.0, 1.0), 0.5, false, [0.0; 3], -1.0, &[1.0], &[0.25]),
            (0, 0.5, false, 1, 1)
        );
    }

    #[test]
    fn the_signed_draw_is_the_bits_times_two_over_32767_less_one_rounded_once() {
        assert_eq!(random_signed_unit_float(0), -1.0);
        assert_eq!(random_signed_unit_float(32767), 1.0);
        // 16383 * 2 / 32767 - 1 = -1 / 32767, which a float's division before the subtraction misses.
        assert_eq!(random_signed_unit_float(16383), (-1.0_f64 / 32767.0) as f32);
        assert_eq!(random_signed_unit_float(16384), (1.0_f64 / 32767.0) as f32);
    }

    #[test]
    fn the_unit_draw_is_the_bits_over_32767() {
        assert_eq!(random_unit_float(0), 0.0);
        assert_eq!(random_unit_float(32767), 1.0);
        assert_eq!(random_unit_float(16384), (16384.0_f64 / 32767.0) as f32);
    }

    const RIGHT_ANGLE: f32 = std::f32::consts::FRAC_PI_2;

    fn near(a: [f32; 3], b: [f32; 3]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6)
    }

    /// `ApplyMovementSpread` 0x0057C340 (0x0057C34C-0x0057C39E): one unit draw; the delay times dt below it leaves the
    /// velocity alone, with no other draw.
    #[test]
    fn apply_movement_spread_below_the_draw_leaves_the_velocity() {
        let mut draws = Draws {
            unit: vec![0.5],
            ..Draws::default()
        };
        let v = apply_movement_spread(
            [1.0, 2.0, 3.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 0.0],
            1.0,
            [1.0, 1.0],
            0.25,
            &mut draws,
        );
        assert_eq!(v, [1.0, 2.0, 3.0]);
        assert_eq!((draws.unit_made, draws.signed_made), (1, 0));
    }

    /// `ApplyMovementSpread` 0x0057C340 (0x0057C34C-0x0057C385): one unit draw a call, whether it turns or not, and
    /// with both spreads 0 no other.
    #[test]
    fn apply_movement_spread_makes_one_unit_draw_a_call() {
        for (delay, spread) in [(0.0, [1.0, 1.0]), (1.0, [1.0, 1.0]), (1.0, [0.0, 0.0])] {
            let mut draws = Draws {
                unit: vec![0.5],
                signed: vec![0.25, 0.25],
                ..Draws::default()
            };
            apply_movement_spread(
                [1.0, 2.0, 3.0],
                [0.0, 0.0, 1.0],
                [1.0, 0.0, 0.0],
                delay,
                spread,
                1.0,
                &mut draws,
            );
            assert_eq!(draws.unit_made, 1, "{delay} {spread:?}");
        }
    }

    /// `ApplyMovementSpread` 0x0057C340 (0x0057C397-0x0057C39E): a NaN delay times dt is unordered with the draw, the
    /// `FCOMPP`'s C0 set: the velocity is left, with no other draw.
    #[test]
    fn apply_movement_spread_with_a_nan_delay_leaves_the_velocity() {
        let mut draws = Draws {
            unit: vec![0.0],
            signed: vec![1.0, 1.0],
            ..Draws::default()
        };
        let v = apply_movement_spread(
            [1.0, 2.0, 3.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 0.0],
            f32::NAN,
            [1.0, 1.0],
            0.25,
            &mut draws,
        );
        assert_eq!(v, [1.0, 2.0, 3.0]);
        assert_eq!((draws.unit_made, draws.signed_made), (1, 0));
    }

    /// `ApplyMovementSpread` 0x0057C340 (0x0057C397-0x0057C39E): the delay times dt equal to the draw turns.
    #[test]
    fn apply_movement_spread_at_the_draw_turns() {
        let mut draws = Draws {
            unit: vec![0.5],
            signed: vec![1.0, 1.0],
            ..Draws::default()
        };
        let v = apply_movement_spread(
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 0.0],
            1.0,
            [RIGHT_ANGLE, 0.0],
            0.5,
            &mut draws,
        );
        assert!(near(v, [0.0, 1.0, 0.0]), "{v:?}");
        assert_eq!((draws.unit_made, draws.signed_made), (1, 1));
    }

    /// `ApplyMovementSpread` 0x0057C340: a delay of 0 turns on a draw of exactly 0.
    #[test]
    fn apply_movement_spread_with_no_delay_turns_on_a_zero_draw() {
        let mut draws = Draws {
            unit: vec![0.0],
            signed: vec![1.0],
            ..Draws::default()
        };
        let v = apply_movement_spread(
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 0.0],
            0.0,
            [RIGHT_ANGLE, 0.0],
            0.1,
            &mut draws,
        );
        assert!(near(v, [0.0, 1.0, 0.0]), "{v:?}");
    }

    /// `ApplyMovementSpread` 0x0057C340: the first axis's turn, then the second's on its result.
    #[test]
    fn apply_movement_spread_turns_about_the_first_axis_then_the_second() {
        let mut draws = Draws {
            unit: vec![0.0],
            signed: vec![1.0, 1.0],
            ..Draws::default()
        };
        // X about Z is Y; Y about X is Z. The other order would give Y.
        let v = apply_movement_spread(
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 0.0],
            1.0,
            [RIGHT_ANGLE, RIGHT_ANGLE],
            1.0,
            &mut draws,
        );
        assert!(near(v, [0.0, 0.0, 1.0]), "{v:?}");
    }

    /// `ApplyMovementSpread` 0x0057C340 (0x0057C3E5-0x0057C3ED, 0x0057C45B-0x0057C463): a spread of 0 neither turns nor
    /// draws; a NaN spread is not 0 and turns.
    #[test]
    fn apply_movement_spread_skips_a_zero_spread_and_turns_a_nan_one() {
        let mut draws = Draws {
            unit: vec![0.0],
            signed: vec![1.0],
            ..Draws::default()
        };
        let v = apply_movement_spread(
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.0, 1.0, 0.0],
            1.0,
            [0.0, RIGHT_ANGLE],
            1.0,
            &mut draws,
        );
        // About Y alone: X goes to -Z.
        assert!(near(v, [0.0, 0.0, -1.0]), "{v:?}");
        assert_eq!(draws.signed_made, 1);
        let mut draws = Draws {
            unit: vec![0.0],
            signed: vec![1.0],
            ..Draws::default()
        };
        let v = apply_movement_spread(
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.0, 1.0, 0.0],
            1.0,
            [f32::NAN, 0.0],
            1.0,
            &mut draws,
        );
        assert!(v.iter().all(|x| x.is_nan()), "{v:?}");
        assert_eq!(draws.signed_made, 1);
    }

    /// `ApplyMovementSpread` 0x0057C340 (0x0057C415-0x0057C437): the angle is the signed draw times the spread, rounded
    /// to a float.
    #[test]
    fn apply_movement_spread_angle_is_the_draw_times_the_spread_as_a_float() {
        let mut draws = Draws {
            unit: vec![0.0],
            signed: vec![0.5],
            ..Draws::default()
        };
        let v = apply_movement_spread(
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 0.0],
            1.0,
            [0.3, 0.0],
            1.0,
            &mut draws,
        );
        let angle = (0.5_f64 * f64::from(0.3_f32)) as f32;
        assert_eq!(
            v,
            crate::angle::rotate_about_axis([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], angle)
        );
    }
}
