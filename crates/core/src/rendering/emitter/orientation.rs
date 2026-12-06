//! A sprite particle's facing (`SpriteParticle::InitOrientation` 0x0057C520, `SpriteParticle::UpdateOrientation`
//! 0x0057C7B0): its axes A (+0x40) and B (+0x50), the ways its quad's corners lie from its place, and the normal
//! (+0x60) they turn about, by the emitter's facing (blueprint +0x334, OrientationBehavior).

use crate::math::Quat;
use crate::math::Vec3;

/// The particles' update context, the first argument of InitOrientation and UpdateOrientation: the camera's place
/// (+0x00), forward (+0x10), up (+0x20) and right (+0x30), in the level's space.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Eye {
    pub at: Vec3,
    pub forward: Vec3,
    pub up: Vec3,
    pub right: Vec3,
}

/// A sprite particle's axes A (+0x40), B (+0x50) and the normal (+0x60) they turn about.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Axes {
    pub a: Vec3,
    pub b: Vec3,
    pub normal: Vec3,
}

/// The world's unit x and y and its z, the axes and normal facing 2 gives (InitOrientation 0x0057C61F-0x0057C63C).
pub const WORLD_AXES: Axes = Axes {
    a: Vec3::new(1.0, 0.0, 0.0),
    b: Vec3::new(0.0, 1.0, 0.0),
    normal: Vec3::Z,
};

/// OrientationBehavior 3, along the velocity: `CMP EBX, 0x3` at 0x0057C94C.
pub const FACING_VELOCITY: u32 = 3;

/// OrientationBehavior 4, along the world's z axis, the last facing: `CMP EAX, 0x4` at 0x0057C57E, `CMP EBX, 0x4` at
/// 0x0057C830.
pub const FACING_WORLD_Z_AXIS: u32 = 4;

/// `Vector3::NormalizedPair` (0x0057BDF0): `a` and `b` each scaled by the reciprocal square root of its squared length
/// (`RSQRTPS` at 0x0057BE58), unguarded: a zero vector is NaN.
pub fn normalized_pair(a: Vec3, b: Vec3) -> (Vec3, Vec3) {
    (a.normalized_unguarded(), b.normalized_unguarded())
}

/// `GraphicsStructures::SpriteParticle::InitOrientation` (0x0057C520), its axes after the angle's draw (which is the
/// birth's): by the facing,
/// - 0: A = -up, B = right, N = -forward (0x0057C58E-0x0057C5DA);
/// - 1: the node's turned x, y and z (`Quaternion::GetXAxis`, `GetYAxis`, `GetZAxis` of the frame,
///   0x0057C5DF-0x0057C61A);
/// - 2: the world's x, y and z (0x0057C61F-0x0057C63C);
/// - 3: (A, B) = NormalizedPair(-v, (-v) x forward), N = A x B (0x0057C641-0x0057C6AD);
/// - 4: (A, B) = NormalizedPair(-z, (-z) x (P - eye)), N = A x B (0x0057C6B2-0x0057C737);
/// - any other: left as they were (0x0057C587's default).
///
/// Then, unless the angle is exactly 0 (0x0057C748), A and B turned about N by it (`RotateAboutAxis` 0x0053DFA0,
/// 0x0057C761 and 0x0057C77F), not renormalised.
pub fn sprite_particle_init_orientation(
    facing: u32,
    eye: &Eye,
    position: Vec3,
    velocity: Vec3,
    node: [Vec3; 3],
    angle: f32,
    axes: &mut Axes,
) {
    match facing {
        0 => {
            *axes = Axes {
                a: (-eye.up),
                b: eye.right,
                normal: (-eye.forward),
            }
        }
        1 => {
            let [a, b, normal] = node;
            *axes = Axes { a, b, normal }
        }
        // Facing 2, flat to the world's z: the one left below facing 3.
        f if f < FACING_VELOCITY => *axes = WORLD_AXES,
        FACING_VELOCITY | FACING_WORLD_Z_AXIS => {
            let (d, other) = if facing == FACING_VELOCITY {
                ((-velocity), eye.forward)
            } else {
                ((-Vec3::Z), (position - eye.at))
            };
            let (a, b) = normalized_pair(d, d.cross(other));
            *axes = Axes {
                a,
                b,
                normal: a.cross(b),
            };
        }
        _ => {}
    }
    if angle != 0.0 {
        axes.a = axes.a.rotate_about_axis(axes.normal, angle);
        axes.b = axes.b.rotate_about_axis(axes.normal, angle);
    }
}

/// `GraphicsStructures::SpriteParticle::UpdateOrientation` (0x0057C7B0), after its movement spread
/// (`ApplyMovementSpread` 0x0057C340, the caller's here: called first, for a spread x or y, params +0x44 and +0x48, not
/// exactly 0, 0x0057C7D6-0x0057C7E8):
/// - the spin (+0x2C, revolutions a second) gains the spin's acceleration (params +0x34) times `dt` when that
///   acceleration is not exactly 0 (0x0057C7FC-0x0057C80E), stored once;
/// - the step's turn is spin * `dt` * [`TWO_PI`](super::particle::TWO_PI), added on the x87 stack to the angle (+0x70),
///   stored once (0x0057C811-0x0057C82A); the facings take the turn as a float (0x0057C8FF, and worked again at
///   0x0057C984-0x0057C990);
/// - then the axes by the facing (params +0x4):
///   - 0: A = -up and B = right (0x0057C840-0x0057C873); at an angle of exactly 0 that is all (0x0057C87E), else
///     N = -forward and A and B are turned about it by the whole angle (0x0057C884-0x0057C8DA) and made unit
///     (`NormalizedPair` 0x0057BDF0, 0x0057C8EC);
///   - 1 and 2: at a turn of exactly 0 nothing (0x0057C910), else A and B turned about N by the turn and made unit
///     (0x0057C916-0x0057C94A);
///   - 3 and 4: D the velocity made unit (`Vector3::Normalized` 0x0057BEC0, unguarded) or the world's z
///     (0x0057C94C-0x0057C980). At a turn of exactly 0 (0x0057C9A3) A and B are NormalizedPair(-D, (-D) x (P - eye))
///     and N is left (0x0057CA69-0x0057CAE5). Else A and B are turned about N by the turn (0x0057C9A9-0x0057C9E2), N
///     becomes D x (D x forward), not made unit (`Vector3::Cross` 0x00451AF0 twice, 0x0057CA02, 0x0057CA12, stored at
///     0x0057CA3D), A and B are turned by the quaternion from the old N to the new (`Quaternion::FromTo` 0x004EDF80,
///     `RotateVector` 0x004CB6D0, 0x0057CA22-0x0057CA5C), and made unit (0x0057C8EC);
///   - any other: nothing (0x0057C833).
///
/// A NaN angle or turn is not 0 (`TEST AH, 0x44` / `JNP`). The particle's byte +0x74, which skips the spread
/// (0x0057C7CC), is written by no spawn (0x00552AF0, 0x005525B0, 0x00584A90) and is not kept. The reciprocal square
/// roots of `Normalized` and `NormalizedPair` (`RSQRTSS` 0x0057BEF1, `RSQRTPS` 0x0057BE58) are the processor's 12-bit
/// estimates there, exact here.
pub fn sprite_particle_update_orientation(
    facing: u32,
    spin_acceleration: f32,
    dt: f32,
    eye: &Eye,
    position: Vec3,
    velocity: Vec3,
    spin: &mut f32,
    angle: &mut f32,
    axes: &mut Axes,
) {
    let turn = crate::rendering::emitter::particle::step_spin(spin, angle, spin_acceleration, dt);
    update_axes(facing, eye, position, velocity, *angle, turn, axes);
}

/// The axes a sprite's movement spread turns about, by its facing (`ApplyMovementSpread` 0x0057C340, its table at
/// 0x0057C4D0): for the screen, the emitter's Z and the world's Z, its A then B; along its velocity or the world's Z,
/// its normal then B; past the table, none (zero axes, which turn nothing).
pub fn spread_axes(facing: u32, axes: &Axes) -> (Vec3, Vec3) {
    match facing {
        0..FACING_VELOCITY => (axes.a, axes.b),
        FACING_VELOCITY | FACING_WORLD_Z_AXIS => (axes.normal, axes.b),
        _ => (Vec3::ZERO, Vec3::ZERO),
    }
}

/// The axes' part of `SpriteParticle::UpdateOrientation` (0x0057C7B0, from 0x0057C82D): `angle` the particle's angle
/// after the step, `turn` the step's turn as a float.
fn update_axes(facing: u32, eye: &Eye, position: Vec3, velocity: Vec3, angle: f32, turn: f32, axes: &mut Axes) {
    match facing {
        0 => {
            axes.a = -eye.up;
            axes.b = eye.right;
            if angle == 0.0 {
                return;
            }
            axes.normal = -eye.forward;
            axes.a = axes.a.rotate_about_axis(axes.normal, angle);
            axes.b = axes.b.rotate_about_axis(axes.normal, angle);
        }
        // Facings 1 and 2, the emitter's z and the world's: those between facing 0 and facing 3.
        1..FACING_VELOCITY => {
            if turn == 0.0 {
                return;
            }
            axes.a = axes.a.rotate_about_axis(axes.normal, turn);
            axes.b = axes.b.rotate_about_axis(axes.normal, turn);
        }
        FACING_VELOCITY | FACING_WORLD_Z_AXIS => {
            let d = if facing == FACING_VELOCITY {
                velocity.normalized_unguarded()
            } else {
                Vec3::Z
            };
            if turn == 0.0 {
                let back = -d;
                (axes.a, axes.b) = normalized_pair(back, back.cross(position - eye.at));
                return;
            }
            axes.a = axes.a.rotate_about_axis(axes.normal, turn);
            axes.b = axes.b.rotate_about_axis(axes.normal, turn);
            let normal = d.cross(d.cross(eye.forward));
            let q = Quat::from_to(axes.normal, normal);
            axes.normal = normal;
            axes.a = q.rotate(axes.a);
            axes.b = q.rotate(axes.b);
        }
        _ => return,
    }
    (axes.a, axes.b) = normalized_pair(axes.a, axes.b);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rendering::emitter::particle::TWO_PI;

    /// An eye at (1, -5, 2) looking along +y, its up +z made twice as long (so a made-unit A shows), right +x.
    fn eye() -> Eye {
        Eye {
            at: Vec3::new(1.0, -5.0, 2.0),
            forward: Vec3::new(0.0, 1.0, 0.0),
            up: Vec3::new(0.0, 0.0, 2.0),
            right: Vec3::new(1.0, 0.0, 0.0),
        }
    }

    /// Axes no facing would give: long, off every axis.
    fn junk() -> Axes {
        Axes {
            a: Vec3::new(3.0, 1.0, -2.0),
            b: Vec3::new(0.5, -4.0, 1.0),
            normal: Vec3::new(7.0, 0.0, 7.0),
        }
    }

    /// The step every test here takes, in seconds.
    const DT: f32 = 0.5;

    /// The step's turn as the exe stores it for the facings: spin * dt * twoPi, rounded once.
    fn turn_of(spin: f32, dt: f32) -> f32 {
        (f64::from(spin) * f64::from(dt) * f64::from(TWO_PI)) as f32
    }

    /// A particle after one step: its axes, spin and angle, and the turn the step made.
    struct Stepped {
        axes: Axes,
        spin: f32,
        angle: f32,
        turn: f32,
    }

    /// One step of [`DT`] with no spin acceleration, from the angle `angle` at the spin `spin`.
    fn update(facing: u32, position: Vec3, velocity: Vec3, angle: f32, spin: f32, axes: Axes) -> Stepped {
        accelerated(facing, position, velocity, angle, spin, 0.0, axes)
    }

    /// One step of [`DT`] with the spin acceleration `acceleration`.
    fn accelerated(
        facing: u32,
        position: Vec3,
        velocity: Vec3,
        angle: f32,
        spin: f32,
        acceleration: f32,
        axes: Axes,
    ) -> Stepped {
        let (mut axes, mut spin, mut angle) = (axes, spin, angle);
        sprite_particle_update_orientation(
            facing,
            acceleration,
            DT,
            &eye(),
            position,
            velocity,
            &mut spin,
            &mut angle,
            &mut axes,
        );
        Stepped {
            axes,
            spin,
            angle,
            turn: turn_of(spin, DT),
        }
    }

    /// 0x0057C7FC-0x0057C80E: the spin gains acceleration * dt; an acceleration of exactly 0 leaves it, a -0 spin's
    /// sign with it.
    #[test]
    fn the_spin_gains_the_acceleration_times_dt_unless_it_is_0() {
        let at = Vec3::new(4.0, 2.0, 2.0);
        let v = Vec3::new(1.0, 0.0, 0.0);
        assert_eq!(accelerated(9, at, v, 0.0, 1.0, 2.0, junk()).spin, 2.0);
        assert_eq!(accelerated(9, at, v, 0.0, 1.5, 0.0, junk()).spin, 1.5);
        assert_eq!(accelerated(9, at, v, 0.0, 1.5, -0.0, junk()).spin, 1.5);
        let kept = accelerated(9, at, v, 0.0, -0.0, 0.0, junk()).spin;
        assert_eq!(kept.to_bits(), (-0.0f32).to_bits());
    }

    /// 0x0057C811-0x0057C82A: the angle gains spin * dt * twoPi, the spin the one after its acceleration, whatever the
    /// facing.
    #[test]
    fn the_angle_gains_the_turn_of_the_accelerated_spin_for_every_facing() {
        for facing in [0, 1, 2, FACING_VELOCITY, FACING_WORLD_Z_AXIS, 7] {
            let r = accelerated(
                facing,
                Vec3::new(4.0, 2.0, 2.0),
                Vec3::new(0.0, 0.0, 3.0),
                0.25,
                1.0,
                2.0,
                junk(),
            );
            assert_eq!(r.spin, 2.0, "facing {facing}");
            let want = (f64::from(0.25f32) + 2.0 * f64::from(DT) * f64::from(TWO_PI)) as f32;
            assert_eq!(r.angle, want, "facing {facing}");
        }
        assert_eq!(TWO_PI, std::f32::consts::TAU);
    }

    fn near(a: Vec3, b: Vec3) -> bool {
        let d = a - b;
        d.x.abs() < 1e-5 && d.y.abs() < 1e-5 && d.z.abs() < 1e-5
    }

    fn is_nan(v: Vec3) -> bool {
        v.to_array().iter().any(|c| c.is_nan())
    }

    /// 0x0057C840-0x0057C87E: facing 0 at an angle of exactly 0 writes A = -up and B = right as they are, not made
    /// unit, and leaves N.
    #[test]
    fn facing_0_at_angle_0_is_minus_up_and_right_unscaled_and_keeps_n() {
        let r = update(0, Vec3::new(4.0, 2.0, 2.0), Vec3::new(1.0, 0.0, 0.0), 0.0, 0.0, junk());
        assert_eq!(r.angle, 0.0);
        let axes = r.axes;
        assert_eq!(axes.a, Vec3::new(-0.0, -0.0, -2.0));
        assert_eq!(axes.b, Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(axes.normal, junk().normal);
    }

    /// 0x0057C884-0x0057C8EC: at a nonzero angle N = -forward and A, B are turned about it by the whole angle (not the
    /// step's turn), then made unit (NormalizedPair 0x0057BDF0).
    #[test]
    fn facing_0_turns_about_minus_forward_by_the_whole_angle_and_makes_unit() {
        let e = eye();
        let r = update(0, Vec3::new(4.0, 2.0, 2.0), Vec3::new(1.0, 0.0, 0.0), 0.7, 0.05, junk());
        let (axes, angle) = (r.axes, r.angle);
        assert!(
            (angle - (0.7 + r.turn)).abs() < 1e-5 && r.turn > 0.1,
            "{angle} {}",
            r.turn
        );
        assert_eq!(axes.normal, Vec3::new(-0.0, -1.0, -0.0));
        let n = Vec3::new(0.0, -1.0, 0.0);
        let want = normalized_pair(
            Vec3::new(0.0, 0.0, -2.0).rotate_about_axis(n, angle),
            e.right.rotate_about_axis(n, angle),
        );
        assert_eq!((axes.a, axes.b), want);
        // -z turned by the angle about -y, right-handed.
        assert!(near(axes.a, Vec3::new(angle.sin(), 0.0, -angle.cos())), "{:?}", axes.a);
        assert!((axes.a.length() - 1.0).abs() < 1e-5);
    }

    /// The tests against 0 are `TEST AH, 0x44` / `JNP` (0x0057C87E, 0x0057C910, 0x0057C9A3): a NaN angle (facing 0) or
    /// turn (the others) is not 0, so the axes are turned, to NaN; facing 0 has set N = -forward.
    #[test]
    fn a_nan_angle_or_turn_turns_the_axes_to_nan() {
        let r = update(0, Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0), f32::NAN, 0.0, junk());
        assert!(is_nan(r.axes.a) && is_nan(r.axes.b));
        assert_eq!(r.axes.normal, Vec3::new(-0.0, -1.0, -0.0));
        for facing in [1, 2, FACING_VELOCITY, FACING_WORLD_Z_AXIS] {
            let r = update(
                facing,
                Vec3::new(4.0, 2.0, 2.0),
                Vec3::new(1.0, 0.0, 0.0),
                0.0,
                f32::NAN,
                junk(),
            );
            assert!(is_nan(r.axes.a) && is_nan(r.axes.b), "facing {facing}");
        }
    }

    /// 0x0057C910: facings 1 and 2 at a turn of exactly 0 leave A, B and N as they were, not made unit.
    #[test]
    fn facings_1_and_2_at_turn_0_leave_the_axes() {
        for facing in [1, 2] {
            let r = update(facing, Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0), 2.0, 0.0, junk());
            assert_eq!(r.axes, junk(), "facing {facing}");
            assert_eq!(r.angle, 2.0);
        }
    }

    /// 0x0057C916-0x0057C94A: facings 1 and 2 turn A and B about the stored N by the step's turn, not the angle, made
    /// unit, N kept; the steps add up.
    #[test]
    fn facings_1_and_2_turn_by_the_step_about_the_stored_normal() {
        let start = Axes {
            a: Vec3::new(2.0, 0.0, 0.0),
            b: Vec3::new(0.0, 1.0, 0.0),
            normal: Vec3::Z,
        };
        for facing in [1, 2] {
            let r = update(facing, Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0), 100.0, 0.25, start);
            let (once, t) = (r.axes, r.turn);
            assert_eq!(
                (once.a, once.b),
                normalized_pair(
                    start.a.rotate_about_axis(Vec3::Z, t),
                    start.b.rotate_about_axis(Vec3::Z, t)
                ),
                "facing {facing}"
            );
            assert!(near(once.a, Vec3::new(t.cos(), t.sin(), 0.0)), "{:?}", once.a);
            assert!(near(once.b, Vec3::new(-t.sin(), t.cos(), 0.0)), "{:?}", once.b);
            assert_eq!(once.normal, Vec3::Z);
            let twice = update(facing, Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0), r.angle, 0.25, once).axes;
            assert!(
                near(twice.a, Vec3::new((2.0 * t).cos(), (2.0 * t).sin(), 0.0)),
                "{:?}",
                twice.a
            );
        }
    }

    /// InitOrientation (0x0057C520) then UpdateOrientation: a facing-2 particle born at angle 0 and stepped lies where
    /// one born at the angle it then has lies.
    #[test]
    fn a_turn_after_birth_matches_a_birth_at_that_angle() {
        let node = [Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 1.0, 0.0), Vec3::Z];
        let mut born = Axes::default();
        sprite_particle_init_orientation(2, &eye(), Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0), node, 0.0, &mut born);
        let r = update(2, Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0), 0.0, 0.125, born);
        assert_eq!(r.angle, r.turn);
        let turned = r.axes;
        let mut at = Axes::default();
        sprite_particle_init_orientation(2, &eye(), Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0), node, r.angle, &mut at);
        assert!(near(turned.a, at.a) && near(turned.b, at.b), "{turned:?} {at:?}");
    }

    /// 0x0057C94C-0x0057C980: D is the velocity made unit for facing 3, the world's z for facing 4 (the velocity
    /// unread).
    #[test]
    fn facings_3_and_4_take_d_from_the_velocity_or_world_z() {
        let at = Vec3::new(4.0, 2.0, 2.0);
        let three = update(FACING_VELOCITY, at, Vec3::new(0.0, 0.0, 5.0), 0.0, 0.0, junk()).axes;
        assert!(near(three.a, Vec3::new(0.0, 0.0, -1.0)), "{:?}", three.a);
        let sideways = update(FACING_VELOCITY, at, Vec3::new(5.0, 0.0, 0.0), 0.0, 0.0, junk()).axes;
        assert!(near(sideways.a, Vec3::new(-1.0, 0.0, 0.0)), "{:?}", sideways.a);
        let four = update(FACING_WORLD_Z_AXIS, at, Vec3::new(5.0, 0.0, 0.0), 0.0, 0.0, junk()).axes;
        assert!(near(four.a, Vec3::new(0.0, 0.0, -1.0)), "{:?}", four.a);
        // Facing 4 jumps past the velocity's normalising to UnitZ (JNZ at 0x0057C953 to 0x0057C96B): a zero velocity
        // gives the same axes.
        let still = update(FACING_WORLD_Z_AXIS, at, Vec3::ZERO, 0.0, 0.0, junk()).axes;
        assert_eq!((still.a, still.b), (four.a, four.b));
    }

    /// 0x0057CA69-0x0057CAE5: at a turn of exactly 0, (A, B) = NormalizedPair(-D, (-D) x (P - eye)), N untouched.
    #[test]
    fn facings_3_and_4_at_turn_0_face_the_way_from_the_eye_and_keep_n() {
        // P - eye = (3, 7, 0); (-z) x (3, 7, 0) = (7, -3, 0).
        let k = 1.0 / 58.0f32.sqrt();
        for facing in [FACING_VELOCITY, FACING_WORLD_Z_AXIS] {
            let axes = update(
                facing,
                Vec3::new(4.0, 2.0, 2.0),
                Vec3::new(0.0, 0.0, 3.0),
                1.0,
                0.0,
                junk(),
            )
            .axes;
            assert!(near(axes.a, Vec3::new(0.0, 0.0, -1.0)), "facing {facing}: {:?}", axes.a);
            assert!(
                near(axes.b, Vec3::new(7.0 * k, -3.0 * k, 0.0)),
                "facing {facing}: {:?}",
                axes.b
            );
            assert_eq!(axes.normal, junk().normal, "facing {facing}");
        }
    }

    /// 0x0057C9A9-0x0057CA64: at a nonzero turn A and B turn about the old N, N becomes D x (D x forward), and A and B
    /// are carried by FromTo(old N, new N) (0x004EDF80, RotateVector 0x004CB6D0), then made unit.
    #[test]
    fn facings_3_and_4_at_a_turn_carry_the_axes_to_the_new_normal() {
        let start = Axes {
            a: Vec3::new(1.0, 0.0, 0.0),
            b: Vec3::new(0.0, 1.0, 0.0),
            normal: Vec3::Z,
        };
        let r = update(
            FACING_WORLD_Z_AXIS,
            Vec3::new(4.0, 2.0, 2.0),
            Vec3::new(1.0, 0.0, 0.0),
            1.0,
            0.1,
            start,
        );
        let (axes, t) = (r.axes, r.turn);
        // z x (z x y) = z x (-x) = -y.
        assert_eq!(axes.normal, Vec3::Z.cross(Vec3::Z.cross(eye().forward)));
        assert!(near(axes.normal, Vec3::new(0.0, -1.0, 0.0)), "{:?}", axes.normal);
        let q = Quat::from_to(Vec3::Z, axes.normal);
        let want = normalized_pair(
            q.rotate(start.a.rotate_about_axis(Vec3::Z, t)),
            q.rotate(start.b.rotate_about_axis(Vec3::Z, t)),
        );
        assert_eq!((axes.a, axes.b), want);
        // The new normal is stored as crossed, not made unit (0x0057CA3D): a velocity off the forward's square leaves
        // it shorter than 1.
        let slant = update(FACING_VELOCITY, Vec3::ZERO, Vec3::new(0.0, 0.6, 0.8), 0.0, 0.1, start).axes;
        assert!((slant.normal.length() - 0.8).abs() < 1e-5, "{:?}", slant.normal);
        // Across the new normal, and unit.
        assert!(axes.a.dot(axes.normal).abs() < 1e-5 && axes.b.dot(axes.normal).abs() < 1e-5);
        assert!((axes.a.length() - 1.0).abs() < 1e-5 && (axes.b.length() - 1.0).abs() < 1e-5);
        // The turn about the old normal came first: A is not the plain carried x.
        assert!(!near(axes.a, q.rotate(Vec3::new(1.0, 0.0, 0.0))));
    }

    /// D along the forward: D x (D x forward) is zero and stored so as N; FromTo takes a vector that short as the x
    /// axis (NormalizedOrXAxis 0x004EDE50).
    #[test]
    fn a_velocity_along_the_forward_stores_a_zero_normal() {
        let start = Axes {
            a: Vec3::new(1.0, 0.0, 0.0),
            b: Vec3::new(0.0, 0.0, 1.0),
            normal: Vec3::new(0.0, 1.0, 0.0),
        };
        let r = update(FACING_VELOCITY, Vec3::ZERO, Vec3::new(0.0, 3.0, 0.0), 1.0, 0.1, start);
        let (axes, t) = (r.axes, r.turn);
        assert_eq!(axes.normal.length(), 0.0);
        assert_eq!(axes.normal.normalized_or_x_axis(), Vec3::new(1.0, 0.0, 0.0));
        let q = Quat::from_to(Vec3::new(0.0, 1.0, 0.0), Vec3::new(1.0, 0.0, 0.0));
        let want = normalized_pair(
            q.rotate(start.a.rotate_about_axis(start.normal, t)),
            q.rotate(start.b.rotate_about_axis(start.normal, t)),
        );
        assert_eq!((axes.a, axes.b), want);
    }

    /// No guard in the normalising (0x0057BEC0, 0x0057BDF0): facing 3 with no velocity, or facing 1 turning zero axes,
    /// gives NaN axes.
    #[test]
    fn a_zero_vector_made_unit_is_nan() {
        let still = update(FACING_VELOCITY, Vec3::new(4.0, 2.0, 2.0), Vec3::ZERO, 0.0, 0.0, junk()).axes;
        assert!(is_nan(still.a));
        let zero = Axes {
            normal: Vec3::Z,
            ..Axes::default()
        };
        let spun = update(1, Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0), 0.0, 0.25, zero).axes;
        assert!(is_nan(spun.a) && is_nan(spun.b));
        // Unturned they stay zero.
        assert_eq!(
            update(1, Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0), 0.0, 0.0, zero).axes,
            zero
        );
        let (a, b) = normalized_pair(Vec3::ZERO, Vec3::new(0.0, 2.0, 0.0));
        assert!(is_nan(a));
        assert_eq!(b, Vec3::new(0.0, 1.0, 0.0));
    }

    /// A facing above 4 changes no axis (JA 0x0057CAF6 at 0x0057C833); its spin and angle have stepped all the same.
    #[test]
    fn a_facing_above_4_changes_no_axis_but_spins() {
        for facing in [FACING_WORLD_Z_AXIS + 1, 9] {
            let r = accelerated(
                facing,
                Vec3::new(4.0, 2.0, 2.0),
                Vec3::new(1.0, 0.0, 0.0),
                0.0,
                1.0,
                1.0,
                junk(),
            );
            assert_eq!(r.axes, junk());
            assert_eq!(r.spin, 1.5);
            assert_eq!(r.angle, turn_of(1.5, DT));
        }
    }

    /// An eye at (1, -5, 2) looking along +y, up +z, right +x.
    const BIRTH_EYE: Eye = Eye {
        at: Vec3::new(1.0, -5.0, 2.0),
        forward: Vec3::new(0.0, 1.0, 0.0),
        up: Vec3::Z,
        right: Vec3::new(1.0, 0.0, 0.0),
    };

    /// The A and B `InitOrientation` (0x0057C520) gives a newborn under [`BIRTH_EYE`] by `facing`: at `at`, moving with
    /// `velocity`, at `angle`, its node's turned unit x and y `node` (their cross the node's z).
    fn born(facing: u32, at: Vec3, velocity: Vec3, angle: f32, node: (Vec3, Vec3)) -> (Vec3, Vec3) {
        let mut axes = Axes {
            a: node.0,
            b: node.1,
            normal: node.0.cross(node.1),
        };
        let node = [axes.a, axes.b, axes.normal];
        sprite_particle_init_orientation(facing, &BIRTH_EYE, at, velocity, node, angle, &mut axes);
        (axes.a, axes.b)
    }

    /// Whether a newborn's axes are near `a` and `b`.
    fn born_near((got_a, got_b): (Vec3, Vec3), a: Vec3, b: Vec3) -> bool {
        near(got_a, a) && near(got_b, b)
    }

    /// InitOrientation (0x0057C58E-0x0057C5DA), facing 0: A = -up (+0x20), B = right (+0x30), N = -forward (+0x10), A
    /// and B turned about N by the angle.
    #[test]
    fn a_screen_facing_newborn_is_minus_up_and_right_turned_about_minus_forward() {
        let e = BIRTH_EYE;
        let got = born(0, Vec3::new(3.0, 4.0, 5.0), Vec3::X, 0.7, (Vec3::ZERO, Vec3::ZERO));
        let n = -e.forward;
        assert!(
            born_near(
                got,
                (-e.up).rotate_about_axis(n, 0.7),
                e.right.rotate_about_axis(n, 0.7)
            ),
            "{got:?}"
        );
    }

    /// Facing 1 (0x0057C5DF-0x0057C61A): A, B and N the node's orientation's x, y and z axes, A and B turned about N.
    #[test]
    fn an_emitter_z_facing_newborn_takes_the_nodes_axes_turned_about_its_z() {
        // A node turned a quarter about +x: its x is +x, its y +z, its z -y.
        let (x, y, z) = (Vec3::X, Vec3::Z, -Vec3::Y);
        let got = born(1, Vec3::ZERO, Vec3::X, 0.4, (x, y));
        assert!(
            born_near(got, x.rotate_about_axis(z, 0.4), y.rotate_about_axis(z, 0.4)),
            "{got:?}"
        );
    }

    /// Facing 2 (0x0057C61F-0x0057C63C): the world's unit x and y, turned about its unit z.
    #[test]
    fn a_world_z_facing_newborn_is_the_worlds_x_and_y_turned_about_z() {
        let got = born(2, Vec3::ZERO, Vec3::X, -1.1, (Vec3::Y, Vec3::Z));
        let turned = |v: Vec3| v.rotate_about_axis(Vec3::Z, -1.1);
        assert!(born_near(got, turned(Vec3::X), turned(Vec3::Y)), "{got:?}");
    }

    /// Facing 3 (0x0057C641-0x0057C737): (A, B) = NormalizedPair(-v, (-v) x forward (+0x10)), N = A x B, A and B turned
    /// about N by the angle.
    #[test]
    fn a_velocity_facing_newborn_crosses_minus_its_velocity_with_the_forward() {
        let v = Vec3::new(0.0, 0.0, 3.0);
        // Off the eye's line: the forward, not the way to the eye, is what is crossed.
        let got = born(
            FACING_VELOCITY,
            Vec3::new(4.0, 2.0, 2.0),
            v,
            0.6,
            (Vec3::ZERO, Vec3::ZERO),
        );
        let (a, b) = normalized_pair(-v, (-v).cross(BIRTH_EYE.forward));
        let n = a.cross(b);
        assert!(
            born_near(got, a.rotate_about_axis(n, 0.6), b.rotate_about_axis(n, 0.6)),
            "{got:?}"
        );
    }

    /// Facing 4 (0x0057C6B2-0x0057C737): (A, B) = NormalizedPair(-Z, (-Z) x (P - eye)), N = A x B, A and B turned about
    /// N.
    #[test]
    fn a_world_z_axis_newborn_crosses_minus_z_with_the_way_from_the_eye() {
        let at = Vec3::new(4.0, 2.0, 2.0);
        let got = born(FACING_WORLD_Z_AXIS, at, Vec3::X, 0.9, (Vec3::ZERO, Vec3::ZERO));
        let (a, b) = normalized_pair(-Vec3::Z, (-Vec3::Z).cross(at - BIRTH_EYE.at));
        let n = a.cross(b);
        assert!(
            born_near(got, a.rotate_about_axis(n, 0.9), b.rotate_about_axis(n, 0.9)),
            "{got:?}"
        );
    }

    /// The turn is skipped only for an angle of exactly 0 (`TEST AH, 0x44` / `JNP` at 0x0057C748): a NaN turns, and
    /// RotateAboutAxis by a NaN is NaN.
    #[test]
    fn a_nan_angle_turns_the_newborns_axes() {
        let (a, b) = born(2, Vec3::ZERO, Vec3::X, f32::NAN, (Vec3::X, Vec3::Y));
        assert!(is_nan(Vec3::X.rotate_about_axis(Vec3::Z, f32::NAN)));
        assert!(is_nan(a) && is_nan(b), "{a:?} {b:?}");
    }

    /// An angle of exactly 0 leaves the facing's A and B (0x0057C74B).
    #[test]
    fn a_zero_angle_leaves_the_facings_axes() {
        let unturned = |facing| born(facing, Vec3::ZERO, Vec3::X, 0.0, (Vec3::X, Vec3::Z));
        assert_eq!(unturned(2), (Vec3::X, Vec3::Y));
        assert_eq!(unturned(1), (Vec3::X, Vec3::Z));
        assert_eq!(unturned(0), (-BIRTH_EYE.up, BIRTH_EYE.right));
    }
}
