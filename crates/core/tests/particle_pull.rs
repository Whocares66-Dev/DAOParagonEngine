//! Contract of the pull toward a target, through core's public API.

use paragon_core::particle_pull::target_pull_direction;

/// SpriteParticle::Update 0x0057BF30: past the squared distance 1e-12 the pull goes along the line to the target
/// (0x0057C19C); on the target it goes along the particle's velocity (0x0057C1A8).
#[test]
fn sprite_particle_update_0x0057bf30_pulls_along_the_velocity_on_the_target() {
    assert_eq!(target_pull_direction([0.0, 2.0, 0.0], [1.0, 0.0, 0.0]), [0.0, 1.0, 0.0]);
    assert_eq!(target_pull_direction([0.0; 3], [0.0, 3.0, 0.0]), [0.0, 1.0, 0.0]);
    assert_eq!(target_pull_direction([0.0; 3], [0.0; 3]), [0.0; 3]);
}
