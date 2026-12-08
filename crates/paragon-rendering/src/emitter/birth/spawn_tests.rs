//! Tests for sprite (`ObjectNodeEmitterSprite::SpawnParticle`) and ribbon joint
//! (`ObjectNodeEmitterSpriteLinked::SpawnParticle`) spawning.

use super::super::blueprint::Emitter;
use super::super::orientation::{Axes, Eye};
use super::super::particle::Particle;
use super::super::sim::{Lcg, Live};
use super::super::test_frames::{after_draws, assert_close};
use super::birth;
use super::test_support::{rewound, s_of, spawn};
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
    let raw = Lcg(seed).raw();
    let life = (s_of(raw) * 1.0 + 4.0) as f32;
    assert_eq!(spawn(&emitter, &live, &mut Lcg(seed)).inv_life, 1.0 / life);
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

/// The spin is the second draw: s * spin range + spin (0x00552BCE-0x00552C04).
#[test]
fn the_spin_is_the_second_draw() {
    let emitter = drawn_emitter(false);
    let live = Live::of(&emitter);
    let seed = 0x1357_9BDF;
    let mut expect = Lcg(seed);
    expect.raw();
    let spin = (s_of(expect.raw()) * 0.25 + 0.5) as f32;
    assert_eq!(spawn(&emitter, &live, &mut Lcg(seed)).spin, spin);
}

/// The size is the third draw: s * ScaleRange + 1 (0x00552C07-0x00552C23).
#[test]
fn the_size_is_the_third_draw() {
    let emitter = drawn_emitter(false);
    let live = Live::of(&emitter);
    let seed = 0x2468_ACE0;
    let mut expect = Lcg(seed);
    expect.raw();
    expect.raw();
    let size = (s_of(expect.raw()) * 0.5 + 1.0) as f32;
    assert_close!(spawn(&emitter, &live, &mut Lcg(seed)).size, size);
}

/// FlipbookRandomStartFrame: a fourth draw, rand * the double at 0x00AF7EB0 (0x00552C5A); else 0 and no draw.
#[test]
fn the_start_frame_is_a_fourth_draw_only_with_the_flag() {
    let seed = 0x0F0F_0F0F;
    let on = drawn_emitter(true);
    let mut expect = after_draws(seed, 3);
    let frame = (f64::from(expect.raw()) * paragon_math::random::UNIT_SCALE) as f32;
    assert_eq!(spawn(&on, &Live::of(&on), &mut Lcg(seed)).frame, frame);
    // 32767 is at most 1.
    let top = (32767.0 * paragon_math::random::UNIT_SCALE) as f32;
    assert!(top <= 1.0);

    let off = drawn_emitter(false);
    let mut random = Lcg(seed);
    assert_eq!(spawn(&off, &Live::of(&off), &mut random).frame, 0.0);
    // Three spawn draws, Birth's speed, InitOrientation's angle: five, the frame's not among them.
    let mut stepped = after_draws(seed, 5);
    assert_eq!(random.0, stepped.0);
    let mut random = Lcg(seed);
    spawn(&on, &Live::of(&on), &mut random);
    stepped.raw();
    assert_eq!(random.0, stepped.0, "six with the flag");
}

/// The spawn's draws come before Birth's (0x00552C75), and InitOrientation's after it (0x00552CDC): the speed is
/// the draw after the spawn's, the angle the last.
#[test]
fn the_spawn_draws_before_birth_and_orientation_after() {
    for random_frame in [false, true] {
        let emitter = drawn_emitter(random_frame);
        let live = Live::of(&emitter);
        let seed = 0x5555_AAAA;
        let mut expect = Lcg(seed);
        let life = (s_of(expect.raw()) * 1.0 + 2.0) as f32;
        expect.raw();
        expect.raw();
        if random_frame {
            expect.raw();
        }
        let speed = (s_of(expect.raw()) * 1.0 + 1.0) as f32;
        let angle = (s_of(expect.raw()) * f64::from(0.2f32) + f64::from(0.3f32)) as f32;
        let p = spawn(&emitter, &live, &mut Lcg(seed));
        assert_eq!(p.inv_life, 1.0 / life);
        assert_close!(p.velocity, Vec3::new(0.0, 0.0, speed));
        assert_close!(p.angle, angle);
    }
}

/// InitOrientation (0x0057C520): the angle is s * InitialRotationRange + InitialRotation, s the float rand * the
/// double at 0x00AF7EB8 less the double at 0x00ADE218, the product and sum rounded once (0x0057C550-0x0057C578);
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
    for seed in [7u32, 0x0BAD_F00D, 0x7FFF_FFFF] {
        let s = s_of(after_draws(seed, 4).raw());
        let angle = (s * f64::from(0.75f32) + f64::from(1.25f32)) as f32;
        assert_eq!(spawn(&emitter, &live, &mut Lcg(seed)).angle, angle, "the fifth draw");
    }
    // A fifth draw of 0 is s = -1: InitialRotation less the range.
    let seed = rewound(0, 5).0;
    assert_eq!(after_draws(seed, 4).raw(), 0);
    assert_eq!(spawn(&emitter, &live, &mut Lcg(seed)).angle, 0.5);
}

/// The angle's draw comes before the facing is read (0x0057C52C-0x0057C581): every facing, one above 4 too, draws
/// it.
#[test]
fn every_facing_draws_the_angle() {
    let seed = 0x2468_1357;
    let stepped = after_draws(seed, 5);
    for facing in [0u32, 1, 2, 3, 4, 5, 9] {
        let emitter = Emitter {
            life: 1.0,
            orientation_behavior: facing,
            initial_rotation_range: 1.0,
            ..Default::default()
        };
        let mut random = Lcg(seed);
        spawn(&emitter, &Live::of(&emitter), &mut random);
        assert_eq!(random.0, stepped.0, "facing {facing}");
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

/// The first draw is the spin: s * spin range + spin, rounded once (0x00584B27-0x00584B67).
#[test]
fn a_joints_first_draw_is_its_spin() {
    let seed = 0x1357_9BDF;
    let mut expect = Lcg(seed);
    let spin = (s_of(expect.raw()) * f64::from(0.25f32) + f64::from(0.5f32)) as f32;
    assert_eq!(joint(&joint_emitter(), None, &mut Lcg(seed)).spin, spin);
}

/// The second draw is the size: s * ScaleRange + 1, rounded once (0x00584B6A-0x00584B80).
#[test]
fn a_joints_second_draw_is_its_size() {
    let seed = 0x2468_ACE0;
    let mut expect = Lcg(seed);
    expect.raw();
    let size = (s_of(expect.raw()) * f64::from(0.5f32) + 1.0) as f32;
    assert_eq!(joint(&joint_emitter(), None, &mut Lcg(seed)).size, size);
}

/// Both draws come before Birth (0x00584B83): its speed is the third draw.
#[test]
fn a_joints_draws_come_before_birth() {
    let seed = 0x5555_AAAA;
    let mut expect = Lcg(seed);
    expect.raw();
    expect.raw();
    let speed = (s_of(expect.raw()) * 1.0 + 1.0) as f32;
    assert_close!(
        joint(&joint_emitter(), None, &mut Lcg(seed)).velocity,
        Vec3::new(0.0, 0.0, speed)
    );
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
    let stepped = after_draws(seed, 3);
    assert_eq!(random.0, stepped.0);
}
