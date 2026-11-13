//! A sprite particle's facing (`SpriteParticle::InitOrientation` 0x0057C520, `SpriteParticle::UpdateOrientation`
//! 0x0057C7B0): its axes A (+0x40) and B (+0x50), the ways its quad's corners lie from its place, and the normal (+0x60)
//! they turn about, by the emitter's facing (blueprint +0x334, OrientationBehavior).

use crate::angle::{UNIT_Z, cross, rotate_about_axis, squared_length};
use crate::animation::quat::Quat;

/// The particles' update context, the first argument of InitOrientation and UpdateOrientation: the camera's place
/// (+0x00), forward (+0x10), up (+0x20) and right (+0x30), in the level's space.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Eye {
    pub at: [f32; 3],
    pub forward: [f32; 3],
    pub up: [f32; 3],
    pub right: [f32; 3],
}

/// A sprite particle's axes A (+0x40), B (+0x50) and the normal (+0x60) they turn about.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Axes {
    pub a: [f32; 3],
    pub b: [f32; 3],
    pub normal: [f32; 3],
}

/// The world's unit x and y and its z, the axes and normal facing 2 gives (InitOrientation 0x0057C61F-0x0057C63C).
pub const WORLD_AXES: Axes = Axes {
    a: [1.0, 0.0, 0.0],
    b: [0.0, 1.0, 0.0],
    normal: UNIT_Z,
};

fn neg(v: [f32; 3]) -> [f32; 3] {
    v.map(|c| -c)
}

fn sub([ax, ay, az]: [f32; 3], [bx, by, bz]: [f32; 3]) -> [f32; 3] {
    [ax - bx, ay - by, az - bz]
}

/// OrientationBehavior 2, flat to the world's z: the third entry of InitOrientation's jump table at 0x0057C798
/// (0x0057C7A0) and of UpdateOrientation's at 0x0057CB04 (0x0057CB0C).
pub const FACING_WORLD_Z: u32 = 2;

/// OrientationBehavior 3, along the velocity: `CMP EBX, 0x3` at 0x0057C94C.
pub const FACING_VELOCITY: u32 = 3;

/// OrientationBehavior 4, along the world's z axis, the last facing: `CMP EAX, 0x4` at 0x0057C57E, `CMP EBX, 0x4` at
/// 0x0057C830.
pub const FACING_WORLD_Z_AXIS: u32 = 4;

/// `Vector3::Normalized` (0x0057BEC0): `v` times the reciprocal square root of its squared length (summed as
/// [`squared_length`] sums it; `RSQRTSS` at 0x0057BEF1), unguarded: a zero vector is inf times 0, NaN.
fn normalized(v: [f32; 3]) -> [f32; 3] {
    let k = 1.0 / squared_length(v).sqrt();
    v.map(|c| c * k)
}

/// `Vector3::NormalizedPair` (0x0057BDF0): `a` and `b` each scaled by the reciprocal square root of its squared length
/// (`RSQRTPS` at 0x0057BE58), unguarded: a zero vector is NaN.
pub fn normalized_pair(a: [f32; 3], b: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    (normalized(a), normalized(b))
}

/// `GraphicsStructures::SpriteParticle::InitOrientation` (0x0057C520), its axes after the angle's draw (which is the
/// birth's): by the facing,
/// - 0: A = -up, B = right, N = -forward (0x0057C58E-0x0057C5DA);
/// - 1: the node's turned x, y and z (`Quaternion::GetXAxis`, `GetYAxis`, `GetZAxis` of the frame, 0x0057C5DF-0x0057C61A);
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
    position: [f32; 3],
    velocity: [f32; 3],
    node: [[f32; 3]; 3],
    angle: f32,
    axes: &mut Axes,
) {
    match facing {
        0 => {
            *axes = Axes {
                a: neg(eye.up),
                b: eye.right,
                normal: neg(eye.forward),
            }
        }
        1 => {
            let [a, b, normal] = node;
            *axes = Axes { a, b, normal }
        }
        FACING_WORLD_Z => *axes = WORLD_AXES,
        FACING_VELOCITY | FACING_WORLD_Z_AXIS => {
            let (d, other) = if facing == FACING_VELOCITY {
                (neg(velocity), eye.forward)
            } else {
                (neg(UNIT_Z), sub(position, eye.at))
            };
            let (a, b) = normalized_pair(d, cross(d, other));
            *axes = Axes {
                a,
                b,
                normal: cross(a, b),
            };
        }
        _ => {}
    }
    if angle != 0.0 {
        axes.a = rotate_about_axis(axes.a, axes.normal, angle);
        axes.b = rotate_about_axis(axes.b, axes.normal, angle);
    }
}

/// `GraphicsStructures::SpriteParticle::UpdateOrientation` (0x0057C7B0), its axes after the step's spin and angle (the
/// caller's): `angle` the particle's angle (+0x70) after it, `turn` the step's 2 pi * spin * dt. By the facing,
/// - 0: A = -up and B = right (0x0057C840-0x0057C873); at an angle of exactly 0 that is all (0x0057C87E), else
///   N = -forward and A and B are turned about it by the angle (0x0057C884-0x0057C8DA) and made unit (`NormalizedPair`
///   0x0057BDF0, 0x0057C8EC);
/// - 1 and 2: at a turn of exactly 0 nothing (0x0057C910), else A and B turned about N by the turn and made unit
///   (0x0057C916-0x0057C94A);
/// - 3 and 4: D the velocity made unit (`Vector3::Normalized` 0x0057BEC0, unguarded) or the world's z (0x0057C94C-0x0057C980).
///   At a turn of exactly 0 (the turn worked again, 0x0057C984-0x0057C9A3) A and B are NormalizedPair(-D, (-D) x (P - eye))
///   and N is left (0x0057CA69-0x0057CAE5). Else A and B are turned about N by the turn (0x0057C9A9-0x0057C9E2), N becomes
///   D x (D x forward) (`Vector3::Cross` 0x00451AF0 twice, 0x0057CA02, 0x0057CA12), A and B are turned by the quaternion
///   from the old N to the new (`Quaternion::FromTo` 0x004EDF80, `RotateVector` 0x004CB6D0, 0x0057CA22-0x0057CA5C), and
///   made unit (0x0057C8EC);
/// - any other: nothing (0x0057C833).
pub fn sprite_particle_update_orientation(
    facing: u32,
    eye: &Eye,
    position: [f32; 3],
    velocity: [f32; 3],
    angle: f32,
    turn: f32,
    axes: &mut Axes,
) {
    match facing {
        0 => {
            axes.a = neg(eye.up);
            axes.b = eye.right;
            if angle == 0.0 {
                return;
            }
            axes.normal = neg(eye.forward);
            axes.a = rotate_about_axis(axes.a, axes.normal, angle);
            axes.b = rotate_about_axis(axes.b, axes.normal, angle);
        }
        1 | FACING_WORLD_Z => {
            if turn == 0.0 {
                return;
            }
            axes.a = rotate_about_axis(axes.a, axes.normal, turn);
            axes.b = rotate_about_axis(axes.b, axes.normal, turn);
        }
        FACING_VELOCITY | FACING_WORLD_Z_AXIS => {
            let d = if facing == FACING_VELOCITY {
                normalized(velocity)
            } else {
                UNIT_Z
            };
            if turn == 0.0 {
                let back = neg(d);
                (axes.a, axes.b) = normalized_pair(back, cross(back, sub(position, eye.at)));
                return;
            }
            axes.a = rotate_about_axis(axes.a, axes.normal, turn);
            axes.b = rotate_about_axis(axes.b, axes.normal, turn);
            let normal = cross(d, cross(d, eye.forward));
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
    use crate::animation::quat::normalized_or_x_axis;

    /// An eye at (1, -5, 2) looking along +y, its up +z made twice as long (so a made-unit A shows), right +x.
    fn eye() -> Eye {
        Eye {
            at: [1.0, -5.0, 2.0],
            forward: [0.0, 1.0, 0.0],
            up: [0.0, 0.0, 2.0],
            right: [1.0, 0.0, 0.0],
        }
    }

    /// Axes no facing would give: long, off every axis.
    fn junk() -> Axes {
        Axes {
            a: [3.0, 1.0, -2.0],
            b: [0.5, -4.0, 1.0],
            normal: [7.0, 0.0, 7.0],
        }
    }

    fn update(facing: u32, position: [f32; 3], velocity: [f32; 3], angle: f32, turn: f32, axes: Axes) -> Axes {
        let mut axes = axes;
        sprite_particle_update_orientation(facing, &eye(), position, velocity, angle, turn, &mut axes);
        axes
    }

    fn length(v: [f32; 3]) -> f32 {
        squared_length(v).sqrt()
    }

    fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
        a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
    }

    fn near(a: [f32; 3], b: [f32; 3]) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() < 1e-5)
    }

    fn is_nan(v: [f32; 3]) -> bool {
        v.iter().any(|c| c.is_nan())
    }

    /// 0x0057C840-0x0057C87E: facing 0 at an angle of exactly 0 writes A = -up and B = right as they are, not made unit,
    /// and leaves N.
    #[test]
    fn facing_0_at_angle_0_is_minus_up_and_right_unscaled_and_keeps_n() {
        let axes = update(0, [4.0, 2.0, 2.0], [1.0, 0.0, 0.0], 0.0, 0.3, junk());
        assert_eq!(axes.a, [-0.0, -0.0, -2.0]);
        assert_eq!(axes.b, [1.0, 0.0, 0.0]);
        assert_eq!(axes.normal, junk().normal);
    }

    /// 0x0057C884-0x0057C8EC: at a nonzero angle N = -forward and A, B are turned about it by the whole angle (not the
    /// step's turn), then made unit (NormalizedPair 0x0057BDF0).
    #[test]
    fn facing_0_turns_about_minus_forward_by_the_whole_angle_and_makes_unit() {
        let e = eye();
        let axes = update(0, [4.0, 2.0, 2.0], [1.0, 0.0, 0.0], 0.7, 0.01, junk());
        assert_eq!(axes.normal, [-0.0, -1.0, -0.0]);
        let n = [0.0, -1.0, 0.0];
        let want = normalized_pair(
            rotate_about_axis([0.0, 0.0, -2.0], n, 0.7),
            rotate_about_axis(e.right, n, 0.7),
        );
        assert!(near(axes.a, want.0) && near(axes.b, want.1), "{axes:?}");
        // -z turned 0.7 about -y, right-handed.
        assert!(near(axes.a, [0.7f32.sin(), 0.0, -(0.7f32.cos())]), "{:?}", axes.a);
        assert!((length(axes.a) - 1.0).abs() < 1e-5);
    }

    /// The angle test is `!= 0` (0x0057C87E): a NaN angle turns, and the axes are NaN.
    #[test]
    fn facing_0_with_a_nan_angle_turns_to_nan() {
        let axes = update(0, [0.0; 3], [1.0, 0.0, 0.0], f32::NAN, 0.0, junk());
        assert!(is_nan(axes.a) && is_nan(axes.b));
    }

    /// 0x0057C910: facings 1 and 2 at a turn of exactly 0 leave A, B and N as they were, not made unit.
    #[test]
    fn facings_1_and_2_at_turn_0_leave_the_axes() {
        for facing in [1, 2] {
            assert_eq!(
                update(facing, [0.0; 3], [1.0, 0.0, 0.0], 2.0, 0.0, junk()),
                junk(),
                "facing {facing}"
            );
        }
    }

    /// 0x0057C916-0x0057C94A: facings 1 and 2 turn A and B about the stored N by the step's turn, not the angle, made
    /// unit, N kept; the steps add up.
    #[test]
    fn facings_1_and_2_turn_by_the_step_about_the_stored_normal() {
        let start = Axes {
            a: [2.0, 0.0, 0.0],
            b: [0.0, 1.0, 0.0],
            normal: UNIT_Z,
        };
        for facing in [1, 2] {
            let once = update(facing, [0.0; 3], [1.0, 0.0, 0.0], 100.0, 0.5, start);
            assert!(near(once.a, [0.5f32.cos(), 0.5f32.sin(), 0.0]), "{:?}", once.a);
            assert!(near(once.b, [-(0.5f32.sin()), 0.5f32.cos(), 0.0]), "{:?}", once.b);
            assert_eq!(once.normal, UNIT_Z);
            let twice = update(facing, [0.0; 3], [1.0, 0.0, 0.0], 100.0, 0.5, once);
            assert!(near(twice.a, [1.0f32.cos(), 1.0f32.sin(), 0.0]), "{:?}", twice.a);
        }
    }

    /// InitOrientation (0x0057C520) then UpdateOrientation: a facing-2 particle born at angle 0 and turned 0.4 lies where
    /// one born at 0.4 lies.
    #[test]
    fn a_turn_after_birth_matches_a_birth_at_that_angle() {
        let node = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], UNIT_Z];
        let mut born = Axes::default();
        sprite_particle_init_orientation(2, &eye(), [0.0; 3], [1.0, 0.0, 0.0], node, 0.0, &mut born);
        let turned = update(2, [0.0; 3], [1.0, 0.0, 0.0], 0.4, 0.4, born);
        let mut at = Axes::default();
        sprite_particle_init_orientation(2, &eye(), [0.0; 3], [1.0, 0.0, 0.0], node, 0.4, &mut at);
        assert!(near(turned.a, at.a) && near(turned.b, at.b), "{turned:?} {at:?}");
    }

    /// 0x0057C94C-0x0057C980: D is the velocity made unit for facing 3, the world's z for facing 4 (the velocity unread).
    #[test]
    fn facings_3_and_4_take_d_from_the_velocity_or_world_z() {
        let at = [4.0, 2.0, 2.0];
        let three = update(3, at, [0.0, 0.0, 5.0], 0.0, 0.0, junk());
        assert!(near(three.a, [0.0, 0.0, -1.0]), "{:?}", three.a);
        let sideways = update(3, at, [5.0, 0.0, 0.0], 0.0, 0.0, junk());
        assert!(near(sideways.a, [-1.0, 0.0, 0.0]), "{:?}", sideways.a);
        let four = update(4, at, [5.0, 0.0, 0.0], 0.0, 0.0, junk());
        assert!(near(four.a, [0.0, 0.0, -1.0]), "{:?}", four.a);
    }

    /// 0x0057CA69-0x0057CAE5: at a turn of exactly 0, (A, B) = NormalizedPair(-D, (-D) x (P - eye)), N untouched.
    #[test]
    fn facings_3_and_4_at_turn_0_face_the_way_from_the_eye_and_keep_n() {
        // P - eye = (3, 7, 0); (-z) x (3, 7, 0) = (7, -3, 0).
        let axes = update(4, [4.0, 2.0, 2.0], [1.0, 0.0, 0.0], 1.0, 0.0, junk());
        let k = 1.0 / 58.0f32.sqrt();
        assert!(near(axes.a, [0.0, 0.0, -1.0]), "{:?}", axes.a);
        assert!(near(axes.b, [7.0 * k, -3.0 * k, 0.0]), "{:?}", axes.b);
        assert_eq!(axes.normal, junk().normal);
    }

    /// 0x0057C9A9-0x0057CA64: at a nonzero turn A and B turn about the old N, N becomes D x (D x forward), and A and B
    /// are carried by FromTo(old N, new N) (0x004EDF80, RotateVector 0x004CB6D0), then made unit.
    #[test]
    fn facings_3_and_4_at_a_turn_carry_the_axes_to_the_new_normal() {
        let start = Axes {
            a: [1.0, 0.0, 0.0],
            b: [0.0, 1.0, 0.0],
            normal: UNIT_Z,
        };
        let axes = update(4, [4.0, 2.0, 2.0], [1.0, 0.0, 0.0], 1.0, 0.3, start);
        // z x (z x y) = z x (-x) = -y.
        assert!(near(axes.normal, [0.0, -1.0, 0.0]), "{:?}", axes.normal);
        let q = Quat::from_to(UNIT_Z, axes.normal);
        let want = normalized_pair(
            q.rotate(rotate_about_axis(start.a, UNIT_Z, 0.3)),
            q.rotate(rotate_about_axis(start.b, UNIT_Z, 0.3)),
        );
        assert_eq!((axes.a, axes.b), want);
        // Across the new normal, and unit.
        assert!(dot(axes.a, axes.normal).abs() < 1e-5 && dot(axes.b, axes.normal).abs() < 1e-5);
        assert!((length(axes.a) - 1.0).abs() < 1e-5 && (length(axes.b) - 1.0).abs() < 1e-5);
        // The turn about the old normal came first: A is not the plain carried x.
        assert!(!near(axes.a, q.rotate([1.0, 0.0, 0.0])));
    }

    /// D along the forward: D x (D x forward) is zero and stored so as N; FromTo takes a vector that short as the x axis
    /// (NormalizedOrXAxis 0x004EDE50).
    #[test]
    fn a_velocity_along_the_forward_stores_a_zero_normal() {
        let start = Axes {
            a: [1.0, 0.0, 0.0],
            b: [0.0, 0.0, 1.0],
            normal: [0.0, 1.0, 0.0],
        };
        let axes = update(3, [0.0; 3], [0.0, 3.0, 0.0], 1.0, 0.2, start);
        assert_eq!(length(axes.normal), 0.0);
        assert_eq!(normalized_or_x_axis(axes.normal), [1.0, 0.0, 0.0]);
        let q = Quat::from_to([0.0, 1.0, 0.0], [1.0, 0.0, 0.0]);
        let want = normalized_pair(
            q.rotate(rotate_about_axis(start.a, start.normal, 0.2)),
            q.rotate(rotate_about_axis(start.b, start.normal, 0.2)),
        );
        assert_eq!((axes.a, axes.b), want);
    }

    /// No guard in the normalising (0x0057BEC0, 0x0057BDF0): facing 3 with no velocity, or facing 1 turning zero axes,
    /// gives NaN axes.
    #[test]
    fn a_zero_vector_made_unit_is_nan() {
        let still = update(3, [4.0, 2.0, 2.0], [0.0; 3], 0.0, 0.0, junk());
        assert!(is_nan(still.a));
        let zero = Axes {
            normal: UNIT_Z,
            ..Axes::default()
        };
        let spun = update(1, [0.0; 3], [1.0, 0.0, 0.0], 0.0, 0.5, zero);
        assert!(is_nan(spun.a) && is_nan(spun.b));
        let (a, b) = normalized_pair([0.0; 3], [0.0, 2.0, 0.0]);
        assert!(is_nan(a));
        assert_eq!(b, [0.0, 1.0, 0.0]);
    }

    /// A facing above 4 changes no axis (JA 0x0057CAF6 at 0x0057C833).
    #[test]
    fn a_facing_above_4_changes_nothing() {
        for facing in [5, 9] {
            assert_eq!(
                update(facing, [4.0, 2.0, 2.0], [1.0, 0.0, 0.0], 1.0, 0.5, junk()),
                junk()
            );
        }
    }
}
