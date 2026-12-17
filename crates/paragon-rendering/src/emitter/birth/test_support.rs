//! Shared helpers and constants for emitter birth unit tests.

use super::super::blueprint::{Emitter, SpawnVolume};
use super::super::orientation::Eye;
use super::super::particle::Particle;
use super::super::sim::{Lcg, Live, NodeFrame};
use super::super::test_frames::{from_scale_rotation_translation, state_before};
use super::{birth, object_node_emitter_birth};
use paragon_math::math::{Quat, Vec3};

/// A tent: the triangle (0, 1, 2) faces +z, (0, 3, 1) faces +y, and a trailing index makes no triangle.
pub(super) const TENT: [[f32; 3]; 4] = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
pub(super) const TENT_INDICES: [u16; 7] = [0, 1, 2, 0, 3, 1, 2];

/// A generator `steps` steps before the state `s`, so its `steps`-th draw is `s`'s.
pub(super) fn rewound(s: u32, steps: usize) -> Lcg {
    Lcg((0..steps).fold(s, |s, _| state_before(s)))
}

pub(super) fn flag_sets() -> impl Iterator<Item = (bool, bool, bool)> {
    (0..8).map(|i| (i & 1 != 0, i & 2 != 0, i & 4 != 0))
}

/// An emitter of speed `speed` +- `range`, with no spread, and a volume if given.
pub(super) fn emitting(speed: f32, range: f32, volume: Option<SpawnVolume>) -> (Emitter, Live) {
    let emitter = Emitter {
        life: 1.0,
        initial_speed: speed,
        initial_speed_range: range,
        spawn_volume: volume,
        ..Default::default()
    };
    let live = Live::of(&emitter);
    (emitter, live)
}

/// A node scaled by 2, turned a quarter about +x (so its z is -y), at (1, 2, 3).
pub(super) fn turned_node() -> NodeFrame {
    from_scale_rotation_translation(
        Vec3::new(2.0, 2.0, 2.0),
        Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
        Vec3::new(1.0, 2.0, 3.0),
    )
}

pub(super) fn born(
    (emitter, live): &(Emitter, Live),
    placed: Option<(Vec3, Vec3)>,
    now: NodeFrame,
    aim: Option<Vec3>,
    inherited: Vec3,
    random: &mut Lcg,
) -> (Vec3, Vec3) {
    let axes = (
        now.matrix.transform_vector(Vec3::X).normalized(),
        now.matrix.transform_vector(Vec3::Y).normalized(),
    );
    object_node_emitter_birth(
        emitter,
        live,
        Vec3::new(-5.0, 0.0, 5.0),
        placed,
        now,
        axes,
        aim,
        inherited,
        random,
    )
}

/// A sprite's birth (0x00552AF0) with no volume, no spread, no aim, on the identity.
pub(super) fn spawn(emitter: &Emitter, live: &Live, random: &mut Lcg) -> Particle {
    birth(
        emitter,
        live,
        Vec3::ZERO,
        None,
        Default::default(),
        Vec3::X,
        Vec3::Y,
        false,
        None,
        Vec3::ZERO,
        &Eye::default(),
        random,
    )
}
