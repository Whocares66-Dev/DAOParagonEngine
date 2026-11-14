//! A particle's pull toward its emitter's target (`SpriteParticle::Update` 0x0057BF30).

/// The direction of the pull from a particle toward its target, `delta` being the target less the particle. Past
/// 1e-6 m (the squared distance 1e-12 or more, 0x0057C19C) it is `delta` normalised; closer, it is the particle's own
/// velocity normalised by `Vector3::Normalized` (0x0057C1A8 calls 0x00451A30), which gives (1, 0, 0) for a velocity of
/// squared length 1e-6 or less.
pub fn target_pull_direction(delta: [f32; 3], velocity: [f32; 3]) -> [f32; 3] {
    let unit = |v: [f32; 3]| {
        let length = v.iter().map(|c| c * c).sum::<f32>().sqrt();
        if length > 0.0 { v.map(|c| c / length) } else { [0.0; 3] }
    };
    let squared: f32 = delta.iter().map(|c| c * c).sum();
    // SpriteParticle::Update 0x0057BF30: the test is on the squared distance, 1e-12 (0x0057C19C).
    if squared < 1e-12 {
        crate::math::angle::normalized(velocity)
    } else {
        unit(delta)
    }
}

#[cfg(test)]
// Contract of the pull toward a target, through core's public API.
mod particle_pull_tests {
    use crate::particle_pull::target_pull_direction;

    /// SpriteParticle::Update 0x0057BF30: past the squared distance 1e-12 the pull goes along the line to the target
    /// (0x0057C19C); on the target it goes along the particle's velocity (0x0057C1A8).
    #[test]
    fn sprite_particle_update_0x0057bf30_pulls_along_the_velocity_on_the_target() {
        assert_eq!(target_pull_direction([0.0, 2.0, 0.0], [1.0, 0.0, 0.0]), [0.0, 1.0, 0.0]);
        assert_eq!(target_pull_direction([0.0; 3], [0.0, 3.0, 0.0]), [0.0, 1.0, 0.0]);
        // On the target with no velocity, Vector3::Normalized's (1, 0, 0) (0x00451A30, the squared length at most 1e-6).
        assert_eq!(target_pull_direction([0.0; 3], [0.0; 3]), [1.0, 0.0, 0.0]);
    }
}
