//! Tests for sprite (`ObjectNodeEmitterSprite::SpawnParticle`) and ribbon joint
//! (`ObjectNodeEmitterSpriteLinked::SpawnParticle`) spawning.

use super::super::blueprint::Emitter;
use super::super::orientation::{Axes, Eye};
use super::super::particle::Particle;
use super::super::sim::{Lcg, Live};

use super::birth;
use super::test_support::{rewound, spawn};
use paragon_math::math::Vec3;

/// The generator whose next draw is 0 (the state 0): s is exactly -1.
fn drawing_zero() -> Lcg {
    rewound(0, 1)
}

/// The life is s * LifeRange + Life (0x00552B60-0x00552B86), its inverse stored (0x00552BAB).
#[test]
fn the_life_is_drawn_about_life() {
    let emitter = Emitter {
        life: 4.0,
        life_range: 1.0,
        ..Default::default()
    };
    let live = Live::of(&emitter);
    let p = spawn(&emitter, &live, &mut drawing_zero());
    assert_eq!(p.inv_life, 1.0 / 3.0, "a draw of 0 is Life - LifeRange");
    let seed = 0x0BAD_F00D;
    assert_eq!(spawn(&emitter, &live, &mut Lcg(seed)).inv_life, 0.22143006);
}

/// A drawn life at or below 0 is Life itself (0x00552B8C-0x00552B9D); a NaN is kept.
#[test]
fn a_life_at_or_below_zero_falls_back_to_life() {
    let emitter = Emitter {
        life: 1.0,
        life_range: 2.0,
        ..Default::default()
    };
    let mut live = Live::of(&emitter);
    assert_eq!(
        spawn(&emitter, &live, &mut drawing_zero()).inv_life,
        1.0,
        "1 - 2 is -1: Life"
    );
    live.life_range = 1.0;
    assert_eq!(
        spawn(&emitter, &live, &mut drawing_zero()).inv_life,
        1.0,
        "1 - 1 is 0: Life"
    );
    live.life_range = f32::NAN;
    assert!(
        spawn(&emitter, &live, &mut drawing_zero()).inv_life.is_nan(),
        "a NaN life is kept"
    );
}

/// The inverse is unguarded (`FDIVR` at 0x00552BAB): a Life of 0 is an infinite inverse, a negative one a negative
/// inverse.
#[test]
fn the_inverse_life_is_unguarded() {
    let emitter = Emitter::default();
    let mut live = Live::of(&emitter);
    live.life = 0.0;
    live.life_range = 0.0;
    assert_eq!(spawn(&emitter, &live, &mut Lcg::default()).inv_life, f32::INFINITY);
    live.life = -2.0;
    assert_eq!(spawn(&emitter, &live, &mut Lcg::default()).inv_life, -0.5);
}

/// The age is born 0 (0x00552BCB).
#[test]
fn a_particle_is_born_at_age_zero() {
    let emitter = Emitter {
        life: 3.0,
        life_range: 1.0,
        ..Default::default()
    };
    let live = Live::of(&emitter);
    assert_eq!(spawn(&emitter, &live, &mut Lcg(77)).age, 0.0);
}

fn drawn_emitter(random_frame: bool) -> Emitter {
    Emitter {
        life: 2.0,
        life_range: 1.0,
        initial_rotation_speed: 0.5,
        initial_rotation_speed_range: 0.25,
        scale_range: 0.5,
        initial_speed: 1.0,
        initial_speed_range: 1.0,
        initial_rotation: 0.3,
        initial_rotation_range: 0.2,
        flipbook_random_start_frame: random_frame,
        ..Default::default()
    }
}

/// SpawnParticle (0x00552AF0) draws life, spin, size, then optionally frame.
/// Birth (0x0053F980) draws speed and InitOrientation (0x0057C520) draws roll.
/// The product in each signed draw rounds before the subtraction (x87, 0x00865610).
/// Each pair starts from the same CRT seed. Only the last two draws shift.
#[test]
fn sprite_birth_draw_order_with_and_without_random_frames() {
    for (seed, random_frame, inverse, spin, size, frame, speed, angle, end) in [
        (
            0x1357_9BDF,
            false,
            0.40215272,
            0.28933835,
            0.9432203,
            0.0,
            1.2356334,
            0.35939515,
            0xD301_43CA,
        ),
        (
            0x1357_9BDF,
            true,
            0.40215272,
            0.28933835,
            0.9432203,
            0.6178167,
            1.2969756,
            0.22659078,
            0xA882_7B65,
        ),
        (
            0x2468_ACE0,
            false,
            0.38215363,
            0.72096163,
            1.3174689,
            0.0,
            1.3716849,
            0.1497574,
            0x8FEC_B3D7,
        ),
        (
            0x2468_ACE0,
            true,
            0.38215363,
            0.72096163,
            1.3174689,
            0.68584245,
            0.24878693,
            0.33645743,
            0x4BAA_9F3E,
        ),
        (
            0x0F0F_0F0F,
            false,
            0.997686,
            0.74050874,
            0.76313055,
            0.0,
            1.8270822,
            0.29480577,
            0xBE56_AD3A,
        ),
        (
            0x0F0F_0F0F,
            true,
            0.997686,
            0.74050874,
            0.76313055,
            0.9135411,
            0.97402877,
            0.35883358,
            0xD2D3_FF15,
        ),
        (
            0x5555_AAAA,
            false,
            0.49432015,
            0.39391005,
            0.898999,
            0.0,
            0.2545854,
            0.14399548,
            0x0E14_9519,
        ),
        (
            0x5555_AAAA,
            true,
            0.49432015,
            0.39391005,
            0.898999,
            0.12729271,
            0.21997738,
            0.14001587,
            0x0CCE_8378,
        ),
    ] {
        let emitter = drawn_emitter(random_frame);
        let mut rng = Lcg(seed);
        let p = spawn(&emitter, &Live::of(&emitter), &mut rng);
        assert_eq!(
            (p.inv_life, p.spin, p.size, p.frame),
            (inverse, spin, size, frame),
            "{seed:x}"
        );
        assert_eq!(p.velocity, Vec3::new(0.0, 0.0, speed), "{seed:x}");
        assert_eq!(p.angle, angle, "{seed:x}");
        assert_eq!(rng.0, end);
    }
}

/// InitOrientation (0x0057C520): the angle is s * InitialRotationRange + InitialRotation, s the float rand * the
/// double at 0x00AF7EB8 less the double at 0x00ADE218, each operation rounded to 24 bits (0x0057C550-0x0057C578);
/// the blueprint's values, whatever the live ones.
#[test]
fn the_angle_is_one_draw_about_the_initial_rotation() {
    let emitter = Emitter {
        life: 1.0,
        initial_rotation: 1.25,
        initial_rotation_range: 0.75,
        ..Default::default()
    };
    let live = Live::of(&emitter);
    for (seed, angle) in [
        (0x0000_0007, 1.2105167),
        (0x0BAD_F00D, 0.58226264),
        (0x7FFF_FFFF, 1.9332103),
    ] {
        assert_eq!(spawn(&emitter, &live, &mut Lcg(seed)).angle, angle, "{seed:x}");
    }
    let seed = rewound(0, 5).0;
    assert_eq!(spawn(&emitter, &live, &mut Lcg(seed)).angle, 0.5);
}

/// The angle's draw comes before the facing is read (0x0057C52C-0x0057C581): every facing, one above 4 too, draws
/// it.
#[test]
fn every_facing_draws_the_angle() {
    let seed = 0x2468_1357;
    let stepped = 0x6E21_3CE2;
    for facing in [0u32, 1, 2, 3, 4, 5, 9] {
        let emitter = Emitter {
            life: 1.0,
            orientation_behavior: facing,
            initial_rotation_range: 1.0,
            ..Default::default()
        };
        let mut random = Lcg(seed);
        spawn(&emitter, &Live::of(&emitter), &mut random);
        assert_eq!(random.0, stepped, "facing {facing}");
    }
}

/// A ribbon's joint (0x00584A90), born at the origin on the identity, `placed` on an owner's shape if any.
fn joint(emitter: &Emitter, placed: Option<(Vec3, Vec3)>, random: &mut Lcg) -> Particle {
    birth(
        emitter,
        &Live::of(emitter),
        Vec3::ZERO,
        placed,
        Default::default(),
        Vec3::X,
        Vec3::Y,
        true,
        None,
        Vec3::ZERO,
        &Eye::default(),
        random,
    )
}

fn joint_emitter() -> Emitter {
    Emitter {
        link_particles_together: true,
        life: 4.0,
        life_range: 1.0,
        initial_rotation_speed: 0.5,
        initial_rotation_speed_range: 0.25,
        scale_range: 0.5,
        initial_speed: 1.0,
        initial_speed_range: 1.0,
        ..Default::default()
    }
}

/// A joint's inverse life is 1 / Life alone, unguarded (`FDIVRP` at 0x00584AF2); its age 0 (0x00584B24).
#[test]
fn a_joints_life_is_life_alone_unguarded() {
    let mut emitter = joint_emitter();
    for seed in [1u32, 0x0BAD_F00D] {
        let p = joint(&emitter, None, &mut Lcg(seed));
        assert_eq!((p.inv_life, p.age), (0.25, 0.0), "no range");
    }
    emitter.life = 0.0;
    assert_eq!(joint(&emitter, None, &mut Lcg(3)).inv_life, f32::INFINITY);
    emitter.life = -2.0;
    assert_eq!(joint(&emitter, None, &mut Lcg(3)).inv_life, -0.5, "no fallback");
}

/// A ribbon joint (0x00584A90) skips the life draw. Spin and size come before speed.
#[test]
fn joint_birth_draws_spin_size_and_speed() {
    for (seed, spin, size, speed) in [
        (0x1357_9BDF, 0.6216544, 0.5786767, 0.88644063),
        (0x2468_ACE0, 0.65418714, 1.4419233, 1.6349376),
        (0x5555_AAAA, 0.5057451, 0.7878201, 0.797998),
    ] {
        let p = joint(&joint_emitter(), None, &mut Lcg(seed));
        assert_eq!(
            (p.spin, p.size, p.velocity),
            (spin, size, Vec3::new(0.0, 0.0, speed)),
            "{seed:x}"
        );
    }
}

/// Birth is told no direction is given (`PUSH 0x0` at 0x00584B12): a shape's point is taken, its direction never;
/// the node's z is.
#[test]
fn a_joint_on_a_shape_takes_its_point_not_its_direction() {
    let mut emitter = joint_emitter();
    emitter.initial_speed_range = 0.0;
    emitter.initial_speed = 2.0;
    let at = Vec3::new(3.0, -1.0, 4.0);
    let p = joint(&emitter, Some((at, Vec3::X)), &mut Lcg(9));
    assert_eq!(p.position, at);
    assert_eq!(p.velocity, Vec3::new(0.0, 0.0, 2.0));
}

/// No InitOrientation and no frame draw: no angle, frame or axes, and two draws before Birth's (one, its speed,
/// with no spread), whatever the initial rotation and FlipbookRandomStartFrame.
#[test]
fn a_joint_has_no_angle_frame_or_axes() {
    let mut emitter = joint_emitter();
    emitter.initial_rotation = 1.0;
    emitter.initial_rotation_range = 0.5;
    emitter.flipbook_random_start_frame = true;
    let seed = 0x0F0F_0F0F;
    let mut random = Lcg(seed);
    let p = joint(&emitter, None, &mut random);
    assert_eq!((p.angle, p.frame, p.axes), (0.0, 0.0, Axes::default()));
    let stepped = 0xA1AE_58C0;
    assert_eq!(random.0, stepped);
}
