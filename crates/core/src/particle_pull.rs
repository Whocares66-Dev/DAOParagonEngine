//! A particle's pull toward its emitter's target (`SpriteParticle::Update` 0x0057BF30).

use crate::math::Vec3;
/// The direction of the pull from a particle toward its target, `delta` being the target less the particle. Past
/// 1e-6 m (the squared distance 1e-12 or more, 0x0057C19C) it is `delta` normalised; closer, it is the particle's own
/// velocity normalised by `Vector3::Normalized` (0x0057C1A8 calls 0x00451A30), which gives (1, 0, 0) for a velocity of
/// squared length 1e-6 or less.
pub fn target_pull_direction(delta: Vec3, velocity: Vec3) -> Vec3 {
    let unit = |v: Vec3| {
        let length = (v.x * v.x + v.y * v.y + v.z * v.z).sqrt();
        if length > 0.0 {
            Vec3::new(v.x / length, v.y / length, v.z / length)
        } else {
            Vec3::ZERO
        }
    };
    let squared = delta.x * delta.x + delta.y * delta.y + delta.z * delta.z;
    // SpriteParticle::Update 0x0057BF30: the test is on the squared distance, 1e-12 (0x0057C19C).
    if squared < 1e-12 {
        velocity.normalized()
    } else {
        unit(delta)
    }
}

#[cfg(test)]
// Contract of the pull toward a target, through core's public API.
mod particle_pull_tests {
    use crate::math::Vec3;
    use crate::particle_pull::target_pull_direction;

    /// SpriteParticle::Update 0x0057BF30: past the squared distance 1e-12 the pull goes along the line to the target
    /// (0x0057C19C); on the target it goes along the particle's velocity (0x0057C1A8).
    #[test]
    fn sprite_particle_update_0x0057bf30_pulls_along_the_velocity_on_the_target() {
        assert_eq!(
            target_pull_direction(Vec3::new(0.0, 2.0, 0.0), Vec3::new(1.0, 0.0, 0.0)),
            Vec3::new(0.0, 1.0, 0.0)
        );
        assert_eq!(
            target_pull_direction(Vec3::ZERO, Vec3::new(0.0, 3.0, 0.0)),
            Vec3::new(0.0, 1.0, 0.0)
        );
        // On the target with no velocity, Vector3::Normalized's (1, 0, 0) (0x00451A30, the squared length at most 1e-6).
        assert_eq!(target_pull_direction(Vec3::ZERO, Vec3::ZERO), Vec3::new(1.0, 0.0, 0.0));
    }
}
