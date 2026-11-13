//! A particle's birth (0x00552AF0, 0x0057C520, a ribbon's joint 0x00584A90, through 0x0053F980): where it is born, on the
//! emitter's move, in a spawn volume or on the owner's shapes, and the direction and speed it leaves with.

use crate::render::vfx::emitter::{Lcg, Live, Particle, WorldShape};
use bevy::math::Affine3A;
use bevy::prelude::*;
use daolib_sys::Emitter;

/// A point on or in an owner's shape and its normal, as the attachment's sampler draws it (SampleSurface
/// 0x0081D190, SampleInside 0x0081CE60; lib-agent-2's emat2 note). The direction is the engine's 162-vertex table's. A box is sampled axis-aligned, as the engine does; inside, a shape
/// gives no normal.
pub(crate) fn sample_shape(shape: &WorldShape, surface: bool, random: &mut Lcg) -> (Vec3, Vec3) {
    // The direction is a draw of the engine's 162-vertex table (GeodesicSphere::GetRandomVertex 0x00A3C9E0, its own
    // generator shared by all samplers), not the emitter's stream.
    let w = Vec3::from(paragon_core::geodesic::random_direction());
    match shape.kind {
        daolib_sys::ShapeKind::Capsule => {
            let (a, b, r) = (shape.a, shape.b, shape.radius);
            if surface {
                let u1 = random.u();
                let u2 = random.u();
                let x = a * u1 + b * (1.0 - u1) + w * (u2 * r);
                let d = b - a;
                if d.length_squared() <= 0.0 {
                    return (x, (x - a).normalize_or(Vec3::X));
                }
                let t = ((x - a).dot(d) / d.length_squared()).clamp(0.0, 1.0);
                let k = a + d * t;
                let n = (x - k).normalize_or(Vec3::X);
                (if (x - k).length() < r { k + n * r } else { x }, n)
            } else {
                let t = random.u();
                let h = random.u() * r;
                (a * (1.0 - t) + b * t + w * h, Vec3::ZERO)
            }
        }
        daolib_sys::ShapeKind::Sphere => {
            if surface {
                (shape.a + w * shape.radius, w)
            } else {
                (shape.a + w * (random.u() * shape.radius), Vec3::ZERO)
            }
        }
        daolib_sys::ShapeKind::Box => {
            let (c, h) = (shape.a, shape.half);
            if surface {
                let face = random.raw() % 6;
                let (s, t) = (random.signed(), random.signed());
                let sign = if face.is_multiple_of(2) { -1.0 } else { 1.0 };
                match face / 2 {
                    0 => (c + Vec3::new(sign * h.x, h.y * s, h.z * t), Vec3::X * sign),
                    1 => (c + Vec3::new(h.x * s, sign * h.y, h.z * t), Vec3::Y * sign),
                    _ => (c + Vec3::new(h.x * s, h.y * t, sign * h.z), Vec3::Z * sign),
                }
            } else {
                let (x, y, z) = (random.signed(), random.signed(), random.signed());
                (c + h * Vec3::new(x, y, z), Vec3::ZERO)
            }
        }
        daolib_sys::ShapeKind::Other => (shape.a, Vec3::ZERO),
    }
}

/// The sphere's yaw span in degrees (the double at 0x00AF2658, `FMUL` at 0x0053E420).
const SPHERE_YAW_SPAN: f64 = 360.0;
/// The sphere's pitch span in degrees (the double at 0x00AF7ED8, `FMUL` at 0x0053E436).
const SPHERE_PITCH_SPAN: f64 = 180.0;

/// `GraphicsStructures::SpawnVolumeSphere::Sample` (0x0053E380): the radius (+0x4), times a draw u within (crowding the
/// centre); then a yaw of u * 360 and a pitch of u * 180 degrees (crowding the poles), each product rounded to a float,
/// turn unit z (`Quaternion::FromYawPitchRoll` 0x004EE200 with no roll, `RotateVector` 0x004CB6D0, `Vector3::Normalized`
/// 0x00451A30). The point is that unit vector times the radius; the normal is it, its negation when inverted, or unit z
/// without NormalsAsDirection.
fn spawn_volume_sphere_sample(
    v: &daolib_sys::SpawnVolume,
    random: &mut Lcg,
    as_direction: impl Fn(Vec3) -> Vec3,
) -> (Vec3, Vec3) {
    use paragon_core::angle;
    let mut r = v.radius;
    if v.within {
        r *= random.u();
    }
    let yaw = (f64::from(random.u()) * SPHERE_YAW_SPAN) as f32;
    let pitch = (f64::from(random.u()) * SPHERE_PITCH_SPAN) as f32;
    let turn = paragon_core::animation::quat::Quat::from_yaw_pitch_roll(yaw, pitch, 0.0);
    let n = Vec3::from_array(angle::normalized(turn.rotate(angle::UNIT_Z)));
    (n * r, as_direction(n))
}

/// A point of an emitter's spawn volume and its normal, in the emitter's space, as each shape's
/// sampler draws them (slot 2, called from 0x00560010; lib-agent-2's reading): none of them is
/// uniform over its volume or surface, and the formulas are kept so. u is in [0, 1], s in
/// [-1, 1]; without NormalsAsDirection the normal is (0, 0, 1).
fn sample_volume(v: &daolib_sys::SpawnVolume, random: &mut Lcg) -> (Vec3, Vec3) {
    let as_direction = |n: Vec3| match (v.normals_as_direction, v.invert_normals) {
        (false, _) => Vec3::Z,
        (true, false) => n,
        (true, true) => -n,
    };
    match v.kind {
        1 => spawn_volume_sphere_sample(v, random, as_direction),
        // The cylinder's side (0x0053E540), centred on the node along its axis (unnormalized: its
        // length scales the height).
        2 => {
            let axis = Vec3::from_array(v.cylinder_axis);
            let h = (random.u() * 2.0 - 1.0) * v.cylinder_length * 0.5;
            let mut r = v.radius;
            if v.within {
                r *= random.u();
            }
            let theta = random.u() * std::f32::consts::TAU;
            let across = Vec3::Z.cross(axis);
            let across = if across.length_squared() <= 1e-6 {
                Vec3::X
            } else {
                across.normalize()
            };
            let n = (Quat::from_axis_angle(axis.normalize_or(Vec3::Z), theta) * across).normalize_or(Vec3::X);
            (n * r + axis * h, as_direction(n))
        }
        // The box (0x0053E790): a point within, or on a face drawn rand % 6 (each face alike,
        // whatever its area); within, the normal is the nearer face of a random axis.
        3 => {
            let (min, max) = (Vec3::from_array(v.box_min), Vec3::from_array(v.box_max));
            let mut p = Vec3::new(
                min.x + (max.x - min.x) * random.u(),
                min.y + (max.y - min.y) * random.u(),
                min.z + (max.z - min.z) * random.u(),
            );
            let mut face = Vec3::Z;
            // Five draws always (0x0053E7B0-0x0053E83A): the face's even within.
            let f = random.raw() % 6;
            if !v.within {
                let axis = (f / 2) as usize;
                let high = f % 2 == 1;
                p[axis] = if high { max[axis] } else { min[axis] };
                face = Vec3::ZERO;
                face[axis] = if high { 1.0 } else { -1.0 };
            }
            let k = random.raw();
            let normal = if !v.normals_as_direction {
                Vec3::Z
            } else if !v.within {
                // The invert is ignored on the surface, as read.
                face
            } else {
                let axis = (k % 3) as usize;
                let mut n = Vec3::ZERO;
                n[axis] = if max[axis] - p[axis] <= p[axis] - min[axis] {
                    1.0
                } else {
                    -1.0
                };
                if v.invert_normals { -n } else { n }
            };
            (p, normal)
        }
        // A mesh (0x0053F440), its own points: within, a point between two of them (the last never
        // picked); on its surface, a triangle drawn rand % T, at three draws' weights.
        _ => {
            let points = &v.points;
            let n = points.len();
            if v.within && n > 1 {
                let i = (random.raw() as usize) % (n - 1);
                let j = (random.raw() as usize) % (n - 1);
                let t = random.u();
                let (a, b) = (Vec3::from_array(points[j]), Vec3::from_array(points[i]));
                return (a * (1.0 - t) + b * t, as_direction((a - b).normalize_or(Vec3::Z)));
            }
            let triangles = v.indices.len() / 3;
            if triangles == 0 {
                return (Vec3::ZERO, Vec3::Z);
            }
            let tri = (random.raw() as usize) % triangles;
            let (r1, r2, r3) = (random.u(), random.u(), random.u());
            let sum = (r1 + r2 + r3).max(1e-6);
            let at = |k: usize| {
                points
                    .get(usize::from(v.indices[tri * 3 + k]))
                    .map_or(Vec3::ZERO, |p| Vec3::from_array(*p))
            };
            // The vertex normals it weighs are the post-load's (0x00561E30, 0x00561F3B-0x0056220A: the normalised sum
            // of the unit normals of the triangles at each vertex, (1, 0, 0) for a degenerate one; the cross's sign is
            // inferred). Vanilla's mesh volumes all leave NormalsAsDirection off, so only a mod's take this.
            let normal = |k: usize| vertex_normal(v, usize::from(v.indices[tri * 3 + k]));
            let weighed = normal(0) * r1 + normal(1) * r2 + normal(2) * r3;
            (
                (at(0) * r1 + at(1) * r2 + at(2) * r3) / sum,
                as_direction((weighed / sum).normalize_or(Vec3::Z)),
            )
        }
    }
}

/// A mesh volume's vertex normal, as the blueprint's post-load fills them (0x00561E30).
fn vertex_normal(v: &daolib_sys::SpawnVolume, vertex: usize) -> Vec3 {
    let point = |i: u16| {
        v.points
            .get(usize::from(i))
            .map_or(Vec3::ZERO, |p| Vec3::from_array(*p))
    };
    let sum: Vec3 = v
        .indices
        .as_chunks::<3>()
        .0
        .iter()
        .filter(|t| t.iter().any(|&i| usize::from(i) == vertex))
        .map(|t| {
            (point(t[1]) - point(t[0]))
                .cross(point(t[2]) - point(t[0]))
                .normalize_or_zero()
        })
        .sum();
    sum.normalize_or(Vec3::X)
}

/// A particle's birth (0x00552AF0 and 0x0057C520 for a sprite, 0x00584A90 for a ribbon's joint,
/// both through 0x0053F980): at `at` on the emitter's move, or with a spawn volume at its sample
/// in the emitter's space; its direction the emitter's +z or the volume's normal, spread.
#[allow(clippy::too_many_arguments)]
pub(crate) fn birth(
    emitter: &Emitter,
    live: &Live,
    at: Vec3,
    placed: Option<(Vec3, Vec3)>,
    now: Affine3A,
    x_axis: Vec3,
    y_axis: Vec3,
    linked: bool,
    aim: Option<Vec3>,
    inherited: Vec3,
    random: &mut Lcg,
) -> Particle {
    // A sprite's own draws come before its place and direction (`SpawnParticle` 0x005525B0, 0x00552AF0: life, spin, size
    // and the start frame, then `Birth` 0x0053F980): a life of 0 or less after its range is the bare life, and its inverse
    // is taken whatever its sign (0x00552661). The start frame is rand / 32767 (0x0055271A).
    let own = (!linked).then(|| {
        let mut life = live.life + random.signed() * live.life_range;
        if life <= 0.0 {
            life = live.life;
        }
        let spin = live.spin + random.signed() * live.spin_range;
        let size = 1.0 + random.signed() * live.scale_range;
        let frame = if emitter.flipbook_random_start_frame {
            random.u()
        } else {
            0.0
        };
        (1.0 / life, spin, size, frame)
    });
    let rotation = now.to_scale_rotation_translation().1;
    let (position, direction) = match (&emitter.spawn_volume, placed) {
        (Some(volume), _) => {
            let (p, n) = sample_volume(volume, random);
            (now.transform_point3(p), rotation * n)
        }
        // On an owner's shape: a point and the direction, both in the level's space.
        (None, Some((p, d))) => (p, d),
        // The node's matrix times (0, 0, 1), not normalised (0x0053FA72-0x0053FA95; 0x004D4650 divides by w alone): a
        // scaled model's particles fly the faster. That the matrix at +0x60 holds the scale is inferred (0x0055E9D0 makes
        // the node's world with it).
        (None, None) => (at, now.transform_vector3(Vec3::Z)),
    };
    // SpawnDirectionTracksTarget (0x0053FAA0-0x0053FAC8), then the spreads, X first, a spread of 0 drawing nothing
    // (0x0053FADA, 0x0053FB97).
    let mut direction = aim.map_or(direction, |target| (target - position).normalize_or_zero());
    if live.spawn_spread.x != 0.0 {
        direction = Quat::from_axis_angle(x_axis, random.signed() * live.spawn_spread.x) * direction;
    }
    if live.spawn_spread.y != 0.0 {
        direction = Quat::from_axis_angle(y_axis, random.signed() * live.spawn_spread.y) * direction;
    }
    let velocity = direction * (live.speed + random.signed() * live.speed_range) + inherited;
    let Some((inv_life, spin, size, frame)) = own else {
        // A joint: Life alone (no range, no guard), no initial rotation, no axes set at birth.
        return Particle {
            position,
            velocity,
            body: velocity,
            age: 0.0,
            inv_life: 1.0 / live.life,
            size: 1.0 + random.signed() * live.scale_range,
            spin: live.spin + random.signed() * live.spin_range,
            angle: 0.0,
            frame: 0.0,
            axes: (Vec3::ZERO, Vec3::ZERO),
        };
    };
    // The initial rotation last (`InitOrientation` 0x0057C520, after `Birth`).
    Particle {
        position,
        velocity,
        body: velocity,
        age: 0.0,
        inv_life,
        size,
        spin,
        angle: emitter.initial_rotation + random.signed() * emitter.initial_rotation_range,
        frame,
        axes: (x_axis, y_axis),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_capsules_surface_points_lie_on_it() {
        let shape = WorldShape {
            kind: daolib_sys::ShapeKind::Capsule,
            a: Vec3::new(0.0, 0.0, 0.0),
            b: Vec3::new(0.0, 0.0, 1.0),
            radius: 0.25,
            half: Vec3::ZERO,
            volume: 1.0,
        };
        let mut random = Lcg::default();
        for _ in 0..200 {
            let (p, n) = sample_shape(&shape, true, &mut random);
            let k = Vec3::new(0.0, 0.0, p.z.clamp(0.0, 1.0));
            assert!(((p - k).length() - 0.25).abs() < 1e-4, "{p:?}");
            assert!((n.length() - 1.0).abs() < 1e-4);
        }
    }

    /// The generator's state whose next step is `s`: `(s - 0x269EC3) * 0x343FD^-1` modulo 2^32.
    fn before(s: u32) -> u32 {
        let a: u32 = 0x343FD;
        let mut inverse: u32 = a; // Newton's iteration for the inverse of an odd number modulo 2^32.
        for _ in 0..5 {
            inverse = inverse.wrapping_mul(2u32.wrapping_sub(a.wrapping_mul(inverse)));
        }
        s.wrapping_sub(0x269EC3).wrapping_mul(inverse)
    }

    fn sphere(within: bool, as_direction: bool, invert: bool) -> daolib_sys::SpawnVolume {
        daolib_sys::SpawnVolume {
            kind: 1,
            within,
            normals_as_direction: as_direction,
            invert_normals: invert,
            radius: 2.5,
            ..Default::default()
        }
    }

    /// Unit z turned by a yaw of `yaw` degrees about z after a pitch of `pitch` degrees about x.
    fn turned_z(yaw: f32, pitch: f32) -> Vec3 {
        let (sy, cy) = yaw.to_radians().sin_cos();
        let (sp, cp) = pitch.to_radians().sin_cos();
        Vec3::new(sy * sp, -cy * sp, cp)
    }

    /// 0x0053E3D1-0x0053E43C: on the surface, two draws, a yaw of u * 360 and a pitch of u * 180 degrees turning unit z;
    /// the point is that direction times the radius.
    #[test]
    fn the_spheres_surface_point_is_unit_z_turned_by_two_draws_times_the_radius() {
        let v = sphere(false, true, false);
        for seed in [1u32, 7, 12345, 0xDEAD_BEEF, 0x8000_0001] {
            let mut random = Lcg(seed);
            let mut expected = Lcg(seed);
            let yaw = (f64::from(expected.u()) * SPHERE_YAW_SPAN) as f32;
            let pitch = (f64::from(expected.u()) * SPHERE_PITCH_SPAN) as f32;
            let (p, n) = sample_volume(&v, &mut random);
            assert_eq!(random.0, expected.0, "two draws, no more");
            let d = turned_z(yaw, pitch);
            assert!((n - d).length() < 1e-5, "{n} against {d}");
            assert!((p - d * 2.5).length() < 1e-4, "{p}");
            assert!((p.length() - 2.5).abs() < 1e-4);
        }
    }

    /// 0x0053E3A1-0x0053E3CD: within, a first draw scales the radius, and the angles take the next two.
    #[test]
    fn within_the_sphere_a_first_draw_scales_the_radius() {
        let v = sphere(true, true, false);
        for seed in [1u32, 99, 0x1234_5678] {
            let mut random = Lcg(seed);
            let mut expected = Lcg(seed);
            let r = 2.5 * expected.u();
            let yaw = (f64::from(expected.u()) * SPHERE_YAW_SPAN) as f32;
            let pitch = (f64::from(expected.u()) * SPHERE_PITCH_SPAN) as f32;
            let (p, n) = sample_volume(&v, &mut random);
            assert_eq!(random.0, expected.0, "three draws");
            let d = turned_z(yaw, pitch);
            assert!((n - d).length() < 1e-5);
            assert!((p - d * r).length() < 1e-4, "{p} against {}", d * r);
        }
    }

    /// 0x0053E508-0x0053E533: without NormalsAsDirection the normal is unit z, inverted or not.
    #[test]
    fn without_normals_as_direction_the_spheres_normal_is_unit_z() {
        for invert in [false, true] {
            let mut random = Lcg(4242);
            let (_, n) = sample_volume(&sphere(false, false, invert), &mut random);
            assert_eq!(n, Vec3::Z);
        }
    }

    /// 0x0053E4D7: with NormalsAsDirection and no invert, the normal is the point's direction.
    #[test]
    fn the_spheres_normal_as_direction_points_out() {
        let mut random = Lcg(31337);
        let (p, n) = sample_volume(&sphere(false, true, false), &mut random);
        assert!((n.length() - 1.0).abs() < 1e-5);
        assert!((p / 2.5 - n).length() < 1e-5);
    }

    /// 0x0053E4DF-0x0053E4FE: inverted, the normal is the direction negated, toward the centre.
    #[test]
    fn the_spheres_inverted_normal_points_in() {
        let (mut a, mut b) = (Lcg(31337), Lcg(31337));
        let (p, n) = sample_volume(&sphere(false, true, true), &mut a);
        let (q, m) = sample_volume(&sphere(false, true, false), &mut b);
        assert_eq!(p, q, "the point does not depend on the invert");
        assert_eq!(n, -m);
        assert!((p / 2.5 + n).length() < 1e-5);
    }

    /// FromYawPitchRoll (0x004EE200) turns by yaw about z after pitch about x: a pitch draw of 0 leaves unit z whatever the
    /// yaw, one of 32767 (180 degrees) turns it to -z.
    #[test]
    fn the_spheres_pitch_draw_tilts_unit_z_and_the_yaw_only_turns_about_it() {
        let v = sphere(false, true, false);
        // The pitch's draw is 0: the state after its step has zero high bits.
        let mut random = Lcg(before(before(0x0000_1234)));
        let (p, n) = sample_volume(&v, &mut random);
        assert_eq!(n, Vec3::Z);
        assert_eq!(p, Vec3::new(0.0, 0.0, 2.5));
        // The pitch's draw is 32767.
        let mut random = Lcg(before(before(0x7FFF_0000)));
        let (_, n) = sample_volume(&v, &mut random);
        assert!((n - Vec3::NEG_Z).length() < 1e-5, "{n}");
        // A pitch draw of 16383 (about 90 degrees): the yaw turns the tipped direction about z, leaving its height.
        let pitch_state = 0x3FFF_0000u32;
        let yaw_state = before(pitch_state);
        let mut random = Lcg(before(yaw_state));
        let yaw = (f64::from(((yaw_state >> 16) & 0x7FFF) as f32 / 32767.0) * SPHERE_YAW_SPAN) as f32;
        let (_, n) = sample_volume(&v, &mut random);
        let pitch = (f64::from(16383.0f32 / 32767.0) * SPHERE_PITCH_SPAN) as f32;
        assert!((n - turned_z(yaw, pitch)).length() < 1e-5, "{n}");
        assert!((n.z - pitch.to_radians().cos()).abs() < 1e-5, "the yaw leaves z alone");
    }

    #[test]
    fn the_spawn_volumes_shapes() {
        let mut random = Lcg::default();
        let cylinder = daolib_sys::SpawnVolume {
            kind: 2,
            radius: 2.0,
            cylinder_length: 4.0,
            cylinder_axis: [0.0, 0.0, 1.0],
            ..Default::default()
        };
        let boxed = daolib_sys::SpawnVolume {
            kind: 3,
            normals_as_direction: true,
            box_min: [-1.0, -2.0, -3.0],
            box_max: [1.0, 2.0, 3.0],
            ..Default::default()
        };
        for _ in 0..100 {
            // On the side: at the radius, within half the length.
            let (p, n) = sample_volume(&cylinder, &mut random);
            assert!(
                (p.truncate().length() - 2.0).abs() < 1e-4 && p.z.abs() <= 2.0 + 1e-4,
                "{p}"
            );
            assert_eq!(n, Vec3::Z);
            // On a face, its normal that face's.
            let (p, n) = sample_volume(&boxed, &mut random);
            let face = n.abs().max_element();
            assert_eq!(face, 1.0);
            let axis = if n.x != 0.0 {
                0
            } else if n.y != 0.0 {
                1
            } else {
                2
            };
            let bound = if n[axis] > 0.0 {
                boxed.box_max[axis]
            } else {
                boxed.box_min[axis]
            };
            assert_eq!(p[axis], bound);
        }
    }

    /// A zero spread draws nothing; the box draws its face within.
    #[test]
    fn a_zero_spread_keeps_the_stream() {
        let emitter = Emitter {
            life: 1.0,
            ..Default::default()
        };
        let mut live = Live::of(&emitter);
        let a = Affine3A::IDENTITY;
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
            &mut random,
        );
        let plain = random.0;
        live.spawn_spread = Vec2::new(0.1, 0.1);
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
            &mut random,
        );
        let mut stepped = Lcg(plain);
        stepped.next();
        stepped.next();
        assert_eq!(random.0, stepped.0);
    }

    /// With no volume the direction is the node's matrix times z, not normalised: a scaled model's flies the faster.
    #[test]
    fn a_scaled_node_scales_the_speed() {
        let emitter = Emitter {
            life: 1.0,
            initial_speed: 2.0,
            ..Default::default()
        };
        let live = Live::of(&emitter);
        let a = Affine3A::from_scale(Vec3::splat(3.0));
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
            &mut random,
        );
        assert!((p.velocity.z - 6.0).abs() < 1e-5);
    }

    /// A sprite particle's birth from `random`, with the given InitialRotation and its range.
    fn born_with_roll(base: f32, range: f32, random: &mut Lcg) -> Particle {
        let emitter = Emitter {
            life: 1.0,
            initial_rotation: base,
            initial_rotation_range: range,
            ..Default::default()
        };
        let live = Live::of(&emitter);
        birth(
            &emitter,
            &live,
            Vec3::ZERO,
            None,
            Affine3A::IDENTITY,
            Vec3::X,
            Vec3::Y,
            false,
            None,
            Vec3::ZERO,
            random,
        )
    }

    /// The draws a birth makes before its angle: speed, life, size and spin.
    const DRAWS_BEFORE_ANGLE: usize = 4;

    /// A seed whose angle draw, `rand`'s (s >> 16) & 0x7FFF, is `r`.
    fn seed_drawing(r: u32) -> u32 {
        (0u32..)
            .find(|&seed| {
                let mut s = Lcg(seed);
                for _ in 0..DRAWS_BEFORE_ANGLE {
                    s.next();
                }
                s.raw() == r
            })
            .unwrap()
    }

    /// `MeshParticle::InitRoll` 0x005AC9A0: the angle is InitialRotation + (r * 2/32767 - 1) * InitialRotationRange for one
    /// draw r, both ends reached.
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

    /// `MeshParticle::InitRoll` 0x005AC9A0: a range of 0 gives InitialRotation exactly, and the draw is made all the same:
    /// one draw whatever the range.
    #[test]
    fn init_roll_draws_once_whatever_the_range() {
        let mut none = Lcg::default();
        let p = born_with_roll(0.5, 0.0, &mut none);
        assert_eq!(p.angle, 0.5);
        let mut some = Lcg::default();
        born_with_roll(0.5, 0.25, &mut some);
        assert_eq!(none.0, some.0);
    }

    /// Fixture: a sprite particle born at the origin with no volume, spread or aim, from the stream `seed`.
    fn sprite(emitter: &Emitter, live: &Live, seed: u32) -> Particle {
        birth(
            emitter,
            live,
            Vec3::ZERO,
            None,
            Affine3A::IDENTITY,
            Vec3::X,
            Vec3::Y,
            false,
            None,
            Vec3::ZERO,
            &mut Lcg(seed),
        )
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
        let p = sprite(&emitter, &live, 7);
        assert_eq!(p.inv_life, 1.0 / (2.0 + reference.signed()));
        assert_eq!(p.age, 0.0);
        // A range taking it to 0 or less: the bare life.
        live.life_range = 100.0;
        let seed = (1..1000).find(|&s| 2.0 + Lcg(s).signed() * 100.0 <= 0.0).unwrap();
        assert_eq!(sprite(&emitter, &live, seed).inv_life, 0.5);
        // A negative bare life keeps its sign.
        live.life = -2.0;
        live.life_range = 0.0;
        assert_eq!(sprite(&emitter, &live, 7).inv_life, -0.5);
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
        reference.signed();
        let spin = 1.0 + reference.signed() * 0.5;
        let size = 1.0 + reference.signed() * 0.25;
        let p = sprite(&emitter, &live, 11);
        assert_eq!(p.spin, spin);
        assert_eq!(p.size, size);
    }

    /// `SpawnParticle` 0x005525B0 (0x005526EC-0x00552724): a random start frame is rand / 32767, drawn after the size; none
    /// is 0 and draws nothing.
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
            reference.signed();
        }
        let frame = reference.next() / 32767.0;
        assert_eq!(sprite(&emitter, &live, 13).frame, frame);
        emitter.flipbook_random_start_frame = false;
        assert_eq!(sprite(&emitter, &live, 13).frame, 0.0);
    }

    /// `SpawnParticle` 0x005525B0: `Birth` 0x0053F980 draws the speed after the particle's own values (life, spin, size),
    /// and `InitOrientation` 0x0057C520 the initial rotation last.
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
            reference.signed();
        }
        let speed = 2.0 + reference.signed() * 1.0;
        let angle = 1.0 + reference.signed() * 0.5;
        let p = sprite(&emitter, &live, 17);
        assert_eq!(p.velocity, Vec3::Z * speed);
        assert_eq!(p.angle, angle);
    }
}
