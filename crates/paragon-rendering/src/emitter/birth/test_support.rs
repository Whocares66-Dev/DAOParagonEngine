//! Shared helpers and constants for emitter birth unit tests.

use super::super::blueprint::{Emitter, SpawnVolume};
use super::super::orientation::Eye;
use super::super::particle::Particle;
use super::super::sim::{Lcg, Live, NodeFrame};
use super::super::test_frames::{from_scale_rotation_translation, state_before};
use super::{birth, object_node_emitter_birth};
use paragon_math::math::{Quat, Vec3};

/// The x87's 1 the signed draws are centred by, and pi's float widened, as the tests compute their draws.
pub(super) const SIGNED_SHIFT: f64 = 1.0;
pub(super) const CYLINDER_PI: f64 = std::f32::consts::PI as f64;

/// A tent: the triangle (0, 1, 2) faces +z, (0, 3, 1) faces +y, and a trailing index makes no triangle.
pub(super) const TENT: [[f32; 3]; 4] = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
pub(super) const TENT_INDICES: [u16; 7] = [0, 1, 2, 0, 3, 1, 2];

/// The draw `rand` gives at a state whose step is `s`.
pub(super) fn draw_of(s: u32) -> u32 {
    (s >> 16) & 0x7FFF
}

/// A generator `steps` steps before the state `s`, so its `steps`-th draw is `s`'s.
pub(super) fn rewound(s: u32, steps: usize) -> Lcg {
    Lcg((0..steps).fold(s, |s, _| state_before(s)))
}

pub(super) fn flag_sets() -> impl Iterator<Item = (bool, bool, bool)> {
    (0..8).map(|i| (i & 1 != 0, i & 2 != 0, i & 4 != 0))
}

/// The exe's s for a draw: rand * the double at 0x00AF7EB8 less 1, rounded to a float.
pub(super) fn s_of(raw: u32) -> f64 {
    f64::from((f64::from(raw) * paragon_math::random::SIGNED_UNIT_SCALE - SIGNED_SHIFT) as f32)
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
