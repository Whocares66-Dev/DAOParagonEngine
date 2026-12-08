//! Tests for `InitRoll`, `SpawnParticle` draw ordering, `SampleSpawnVolume` dispatch, and node scaling.

use super::super::blueprint::{Emitter, SpawnVolume};
use super::super::orientation::Eye;
use super::super::particle::Particle;
use super::super::sim::{Lcg, Live};
use super::super::test_frames::{after_draws, from_scale};
use super::birth;
use super::test_support::{TENT, TENT_INDICES, born, emitting, spawn};
use super::volume::{
    sample_volume, spawn_volume_box_sample, spawn_volume_cylinder_sample, spawn_volume_mesh_sample,
    spawn_volume_sphere_sample,
};
use paragon_math::math::{Vec2, Vec3};

/// A sprite particle's birth from `random`, with the given InitialRotation and its range.
fn born_with_roll(base: f32, range: f32, random: &mut Lcg) -> Particle {
    let emitter = Emitter {
        life: 1.0,
        initial_rotation: base,
        initial_rotation_range: range,
        ..Default::default()
    };
    spawn(&emitter, &Live::of(&emitter), random)
}

/// The draws a birth makes before its angle: speed, life, size and spin.
const DRAWS_BEFORE_ANGLE: usize = 4;

/// A seed whose angle draw, `rand`'s (s >> 16) & 0x7FFF, is `r`.
fn seed_drawing(r: u32) -> u32 {
    (0u32..)
        .find(|&seed| {
            let mut s = Lcg(seed);
            for _ in 0..DRAWS_BEFORE_ANGLE {
                s.raw();
            }
            s.raw() == r
        })
        .unwrap()
}

/// `MeshParticle::InitRoll` 0x005AC9A0: the angle is InitialRotation + (r * 2/32767 - 1) * InitialRotationRange for
/// one draw r, both ends reached.
#[test]
fn init_roll_draws_the_angle_about_initial_rotation() {
    let p = born_with_roll(0.5, 0.25, &mut Lcg(seed_drawing(0)));
    assert_eq!(p.angle, 0.25);
    let p = born_with_roll(0.5, 0.25, &mut Lcg(seed_drawing(32767)));
    assert_eq!(p.angle, 0.75);
    let p = born_with_roll(0.5, 0.25, &mut Lcg(seed_drawing(16384)));
    let s = 16384.0 * (2.0 / 32767.0) - 1.0;
    assert!((p.angle - (0.5 + s * 0.25)).abs() < 1e-6, "{}", p.angle);
    let mut random = Lcg::default();
    for _ in 0..200 {
        let a = born_with_roll(0.5, 0.25, &mut random).angle;
        assert!((0.25..=0.75).contains(&a), "{a}");
    }
}

/// `MeshParticle::InitRoll` 0x005AC9A0: a range of 0 gives InitialRotation exactly, and the draw is made all the
/// same: one draw whatever the range.
#[test]
fn init_roll_draws_once_whatever_the_range() {
    let mut none = Lcg::default();
    let p = born_with_roll(0.5, 0.0, &mut none);
    assert_eq!(p.angle, 0.5);
    let mut some = Lcg::default();
    born_with_roll(0.5, 0.25, &mut some);
    assert_eq!(none.0, some.0);
}

/// `SpawnParticle` 0x005525B0 (0x005525FE-0x0055268B): life + s * range, the bare life where that is 0 or less; the
/// inverse 1 / life whatever its sign; age 0.
#[test]
fn spawn_particle_draws_the_life_first() {
    let emitter = Emitter::default();
    let mut live = Live::of(&emitter);
    live.life = 2.0;
    live.life_range = 1.0;
    let mut reference = Lcg(7);
    let p = spawn(&emitter, &live, &mut Lcg(7));
    assert_eq!(p.inv_life, 1.0 / (2.0 + reference.signed_unit()));
    assert_eq!(p.age, 0.0);
    // A range taking it to 0 or less: the bare life.
    live.life_range = 100.0;
    let seed = (1..1000).find(|&s| 2.0 + Lcg(s).signed_unit() * 100.0 <= 0.0).unwrap();
    assert_eq!(spawn(&emitter, &live, &mut Lcg(seed)).inv_life, 0.5);
    // A negative bare life keeps its sign.
    live.life = -2.0;
    live.life_range = 0.0;
    assert_eq!(spawn(&emitter, &live, &mut Lcg(7)).inv_life, -0.5);
}

/// `SpawnParticle` 0x005525B0 (0x00552685-0x005526E3): the spin (spin + s * range), then the size (1 + s * scale
/// range), both after the life.
#[test]
fn spawn_particle_draws_the_spin_then_the_size() {
    let emitter = Emitter::default();
    let mut live = Live::of(&emitter);
    live.life = 1.0;
    live.spin = 1.0;
    live.spin_range = 0.5;
    live.scale_range = 0.25;
    let mut reference = Lcg(11);
    reference.signed_unit();
    let spin = 1.0 + reference.signed_unit() * 0.5;
    let size = 1.0 + reference.signed_unit() * 0.25;
    let p = spawn(&emitter, &live, &mut Lcg(11));
    assert_eq!(p.spin, spin);
    assert_eq!(p.size, size);
}

/// `SpawnParticle` 0x005525B0 (0x005526EC-0x00552724): a random start frame is rand / 32767, drawn after the size;
/// none is 0 and draws nothing.
#[test]
fn spawn_particle_draws_the_start_frame_after_the_size() {
    let mut emitter = Emitter {
        flipbook_random_start_frame: true,
        ..Emitter::default()
    };
    let mut live = Live::of(&emitter);
    live.life = 1.0;
    let mut reference = Lcg(13);
    for _ in 0..3 {
        reference.signed_unit();
    }
    let frame = reference.unit();
    assert_eq!(spawn(&emitter, &live, &mut Lcg(13)).frame, frame);
    emitter.flipbook_random_start_frame = false;
    assert_eq!(spawn(&emitter, &live, &mut Lcg(13)).frame, 0.0);
}

/// `SpawnParticle` 0x005525B0: `Birth` 0x0053F980 draws the speed after the particle's own values (life, spin,
/// size), and `InitOrientation` 0x0057C520 the initial rotation last.
#[test]
fn spawn_particle_draws_the_speed_then_the_rotation_last() {
    let emitter = Emitter {
        initial_rotation: 1.0,
        initial_rotation_range: 0.5,
        ..Emitter::default()
    };
    let mut live = Live::of(&emitter);
    live.life = 1.0;
    live.speed = 2.0;
    live.speed_range = 1.0;
    let mut reference = Lcg(17);
    for _ in 0..3 {
        reference.signed_unit();
    }
    let speed = 2.0 + reference.signed_unit() * 1.0;
    let angle = 1.0 + reference.signed_unit() * 0.5;
    let p = spawn(&emitter, &live, &mut Lcg(17));
    assert_eq!(p.velocity, Vec3::Z * speed);
    assert_eq!(p.angle, angle);
}

/// A volume with every shape's fields set, of type `kind`.
fn any_volume(kind: u8, within: bool, as_direction: bool, invert: bool) -> SpawnVolume {
    SpawnVolume {
        kind,
        within,
        normals_as_direction: as_direction,
        invert_normals: invert,
        radius: 2.0,
        cylinder_length: 4.0,
        cylinder_axis: [0.0, 0.0, 1.0],
        box_min: [-1.0, -2.0, -3.0],
        box_max: [1.0, 4.0, 3.0],
        points: TENT.to_vec(),
        indices: TENT_INDICES.to_vec(),
    }
}

/// SampleSpawnVolume (0x00560010) calls slot 2 of the volume's class, the one its type byte made (0x00590740): 1 a
/// sphere, 2 a cylinder, 3 a box, any other a mesh.
#[test]
fn the_sample_is_the_volumes_class_sampler() {
    let keep = |n: Vec3| n;
    for seed in [3u32, 0x1234_5678] {
        for within in [false, true] {
            let run = |kind: u8| sample_volume(&any_volume(kind, within, true, false), &mut Lcg(seed));
            let v = |kind| any_volume(kind, within, true, false);
            assert_eq!(run(1), spawn_volume_sphere_sample(&v(1), &mut Lcg(seed), keep));
            assert_eq!(run(2), spawn_volume_cylinder_sample(&v(2), &mut Lcg(seed), keep));
            assert_eq!(run(3), spawn_volume_box_sample(&v(3), &mut Lcg(seed)));
            for kind in [0u8, 4, 200, 255] {
                assert_eq!(
                    run(kind),
                    spawn_volume_mesh_sample(&v(kind), &mut Lcg(seed), keep),
                    "type {kind}"
                );
            }
        }
    }
}

/// SpawnWithinVolume reaches the sampler's `within` (0x00560037-0x00560045): within a cylinder a second draw scales
/// the radius, so it draws three times, not two, and the point is inside.
#[test]
fn spawn_within_volume_reaches_the_samplers_within() {
    let seed = 0x0BAD_F00D;
    let mut on = Lcg(seed);
    let (p, _) = sample_volume(&any_volume(2, true, false, false), &mut on);
    let mut off = Lcg(seed);
    let (q, _) = sample_volume(&any_volume(2, false, false, false), &mut off);
    let three = after_draws(seed, 3);
    let mut two = Lcg(seed);
    two.raw();
    two.raw();
    assert_eq!((on.0, off.0), (three.0, two.0));
    assert!((q.xy().length() - 2.0).abs() < 1e-4, "on the side: {q:?}");
    assert!(p.xy().length() <= 2.0 + 1e-4, "within: {p:?}");
}

/// InvertVolumeNormals reaches the sampler's `invertNormals` (0x0056002A, pushed at 0x00560036): with
/// NormalsAsDirection the normal is negated and the point and draws kept.
#[test]
fn invert_volume_normals_reaches_the_samplers_invert() {
    for kind in [1u8, 2, 0] {
        let seed = 0x5A5A_1234;
        let mut a = Lcg(seed);
        let (p, n) = sample_volume(&any_volume(kind, false, true, false), &mut a);
        let mut b = Lcg(seed);
        let (q, m) = sample_volume(&any_volume(kind, false, true, true), &mut b);
        assert_eq!((q, a.0), (p, b.0), "type {kind}");
        assert_eq!(m, -n, "type {kind}");
    }
}

/// NormalsAsDirection reaches the sampler's `normalsAsDirection` (0x0056002F, pushed at 0x00560035): without it
/// every class's normal is unit z, whatever the invert; with it a sphere's surface normal is its point's direction.
#[test]
fn normals_as_direction_reaches_the_samplers_normal_rule() {
    for kind in [0u8, 1, 2, 3] {
        for invert in [false, true] {
            for within in [false, true] {
                let (_, n) = sample_volume(&any_volume(kind, within, false, invert), &mut Lcg(41));
                assert_eq!(n, Vec3::Z, "type {kind}");
            }
        }
    }
    let (p, n) = sample_volume(&any_volume(1, false, true, false), &mut Lcg(41));
    assert!((n - p * 0.5).length() < 1e-5, "{n:?} against {p:?}");
}

/// The sample comes back as the sampler wrote it, in the volume's space: on an identity node Birth (0x0053F980) is
/// born at it, along its normal.
#[test]
fn the_sample_reaches_birth_untransformed() {
    let volume = any_volume(1, false, true, false);
    let e = emitting(1.0, 0.0, Some(volume.clone()));
    let seed = 0x0F0F_0F0F;
    let (p, n) = sample_volume(&volume, &mut Lcg(seed));
    let (q, v) = born(&e, None, Default::default(), None, Vec3::ZERO, &mut Lcg(seed));
    assert_eq!(q, p);
    assert!((v - n).length() < 1e-6, "{v:?} against {n:?}");
}

/// The spawn volume's samplers (slot 2, called from 0x00560010) over a hundred draws: a cylinder's point lies on
/// its side, at the radius and within half the length, with the normal (0, 0, 1) without NormalsAsDirection; a
/// box's on a face, its normal that face's.
#[test]
fn the_spawn_volumes_shapes() {
    let mut random = Lcg::default();
    let cylinder = SpawnVolume {
        kind: 2,
        radius: 2.0,
        cylinder_length: 4.0,
        cylinder_axis: [0.0, 0.0, 1.0],
        ..Default::default()
    };
    let boxed = SpawnVolume {
        kind: 3,
        normals_as_direction: true,
        box_min: [-1.0, -2.0, -3.0],
        box_max: [1.0, 2.0, 3.0],
        ..Default::default()
    };
    for _ in 0..100 {
        // On the side: at the radius, within half the length.
        let (p, n) = sample_volume(&cylinder, &mut random);
        assert!((p.xy().length() - 2.0).abs() < 1e-4 && p.z.abs() <= 2.0 + 1e-4, "{p:?}");
        assert_eq!(n, Vec3::Z);
        // On a face, its normal that face's.
        let (p, n) = sample_volume(&boxed, &mut random);
        let face = n.x.abs().max(n.y.abs()).max(n.z.abs());
        assert_eq!(face, 1.0);
        let axis = if n.x != 0.0 {
            0
        } else if n.y != 0.0 {
            1
        } else {
            2
        };
        let bound = if n.to_array()[axis] > 0.0 {
            boxed.box_max[axis]
        } else {
            boxed.box_min[axis]
        };
        assert_eq!(p.to_array()[axis], bound);
    }
}

/// A zero spread draws nothing (`TEST AH, 0x44`/`JNP` at 0x0053FAE7, 0x0053FB9F); the box draws its face within:
/// the whole `birth` with spreads (0.1, 0.1) takes two draws more than with none.
#[test]
fn a_zero_spread_keeps_the_stream() {
    let emitter = Emitter {
        life: 1.0,
        ..Default::default()
    };
    let mut live = Live::of(&emitter);
    let a = Default::default();
    let mut random = Lcg::default();
    birth(
        &emitter,
        &live,
        Vec3::ZERO,
        None,
        a,
        Vec3::X,
        Vec3::Y,
        false,
        None,
        Vec3::ZERO,
        &Eye::default(),
        &mut random,
    );
    let plain = random.0;
    live.spawn_spread = (Vec2::new(0.1, 0.1)).to_array();
    let mut random = Lcg::default();
    birth(
        &emitter,
        &live,
        Vec3::ZERO,
        None,
        a,
        Vec3::X,
        Vec3::Y,
        false,
        None,
        Vec3::ZERO,
        &Eye::default(),
        &mut random,
    );
    let mut stepped = Lcg(plain);
    stepped.raw();
    stepped.raw();
    assert_eq!(random.0, stepped.0);
}

/// With no volume the direction is the node's matrix times z, not normalised (0x0053F980): through the whole
/// `birth`, a scaled model's flies the faster.
#[test]
fn a_scaled_node_scales_the_speed() {
    let emitter = Emitter {
        life: 1.0,
        initial_speed: 2.0,
        ..Default::default()
    };
    let live = Live::of(&emitter);
    let a = from_scale(Vec3::new(3.0, 3.0, 3.0));
    let mut random = Lcg::default();
    let p = birth(
        &emitter,
        &live,
        Vec3::ZERO,
        None,
        a,
        Vec3::X,
        Vec3::Y,
        false,
        None,
        Vec3::ZERO,
        &Eye::default(),
        &mut random,
    );
    assert!((p.velocity.z - 6.0).abs() < 1e-5);
}
