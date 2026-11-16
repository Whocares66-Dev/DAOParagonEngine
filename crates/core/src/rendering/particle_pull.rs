//! A particle's pull toward its emitter's target (`SpriteParticle::Update` 0x0057BF30).

use crate::math::Vec3;

/// The squared distance to the target under which the pull goes along the particle's own velocity: the float at
/// 0x00AFA650 (1e-12, a distance of 1e-6 m), compared at 0x0057C193.
pub const ON_TARGET_SQUARED: f32 = 1e-12;

/// A squared length as `SpriteParticle::Update` (0x0057BF30) takes it on the x87: `x^2 + y^2`, then `+ z^2`, each
/// product and sum unrounded, the whole rounded once to a float at its store (the distance to the target,
/// 0x0057C169-0x0057C185; the velocity's at the hit test, 0x0057C2DF-0x0057C2F7).
pub fn squared_length_x87(v: Vec3) -> f32 {
    let [x, y, z] = v.to_array().map(f64::from);
    (x * x + y * y + z * z) as f32
}

/// The direction of the pull from a particle toward its target, `delta` being the target less the particle
/// (`SpriteParticle::Update` 0x0057BF30, 0x0057C16E to 0x0057C22D).
/// - With the squared distance under [`ON_TARGET_SQUARED`] (`FCOM`, `TEST AH, 0x5`, `JP` at 0x0057C193 to 0x0057C19C:
///   the jump is not taken with C0 alone), the particle's velocity made unit by the particles' own `Vector3::Normalized`
///   (0x0057BEC0, the call at 0x0057C1A8), which has no guard: a particle on its target with no velocity gets a NaN
///   direction, not (1, 0, 0).
/// - At it, over it, or with a squared distance that does not compare (a NaN sets C0 and C2 both, and the `JP` is
///   taken), `delta` times the reciprocal square root of that squared distance: a bare `RSQRTSS` (0x0057C209), the
///   processor's estimate with no Newton step and no test of the length, for which the exact value is used here.
pub fn target_pull_direction(delta: Vec3, velocity: Vec3) -> Vec3 {
    let squared = squared_length_x87(delta);
    if squared < ON_TARGET_SQUARED {
        velocity.normalized_unguarded() // CALL 0x0057BEC0 at 0x0057C1A8
    } else {
        let k = 1.0 / squared.sqrt();
        Vec3::new(k * delta.x, k * delta.y, k * delta.z)
    }
}

#[cfg(test)]
// Contract of the pull toward a target, through core's public API.
mod particle_pull_tests {
    use crate::math::Vec3;
    use crate::rendering::particle_pull::{ON_TARGET_SQUARED, target_pull_direction};

    /// 0x0057C209: past the squared distance 1e-12 the pull is the line to the target made unit, whatever the velocity.
    #[test]
    fn sprite_particle_update_0x0057bf30_pulls_along_the_line_to_a_target_away() {
        assert_eq!(
            target_pull_direction(Vec3::new(0.0, 2.0, 0.0), Vec3::new(1.0, 0.0, 0.0)),
            Vec3::new(0.0, 1.0, 0.0)
        );
        let far = target_pull_direction(Vec3::new(3.0, 0.0, -4.0), Vec3::ZERO);
        assert!((far - Vec3::new(0.6, 0.0, -0.8)).length() < 1e-6);
        // The threshold itself is away (the jump is taken on not below, 0x0057C19C).
        let edge = ON_TARGET_SQUARED.sqrt();
        if edge * edge >= ON_TARGET_SQUARED {
            let at_edge = target_pull_direction(Vec3::new(edge, 0.0, 0.0), Vec3::new(0.0, 5.0, 0.0));
            assert!((at_edge - Vec3::X).length() < 1e-6);
        }
    }

    /// 0x0057C1A8: on the target the pull goes along the particle's velocity, made unit by 0x0057BEC0.
    #[test]
    fn sprite_particle_update_0x0057bf30_pulls_along_the_velocity_on_the_target() {
        assert_eq!(
            target_pull_direction(Vec3::ZERO, Vec3::new(0.0, 3.0, 0.0)),
            Vec3::new(0.0, 1.0, 0.0)
        );
        let near = target_pull_direction(Vec3::new(1e-7, 0.0, 0.0), Vec3::new(0.0, 0.0, -2.0));
        assert!((near - Vec3::new(0.0, 0.0, -1.0)).length() < 1e-6);
    }

    /// 0x0057BEC0 has no guard: on the target with no velocity the direction is NaN, where `Vector3::Normalized`
    /// (0x00451A30) would give (1, 0, 0).
    #[test]
    fn sprite_particle_update_0x0057bf30_on_the_target_with_no_velocity_is_nan() {
        let d = target_pull_direction(Vec3::ZERO, Vec3::ZERO);
        assert!(d.x.is_nan() && d.y.is_nan() && d.z.is_nan());
    }

    /// 0x0057C193-0x0057C19C: a squared distance that does not compare sets C0 and C2 both, so the `JP` is taken to the
    /// line's branch (0x0057C203): the direction is the NaN line scaled, never the velocity.
    #[test]
    fn sprite_particle_update_0x0057bf30_a_nan_distance_takes_the_line_not_the_velocity() {
        let d = target_pull_direction(Vec3::new(f32::NAN, 0.0, 0.0), Vec3::new(0.0, 0.0, 2.0));
        assert!(d.x.is_nan() && d.y.is_nan() && d.z.is_nan(), "{d:?}");
    }
}
