//! A particle's birth (0x00552AF0, 0x0057C520, a ribbon's joint 0x00584A90, through 0x0053F980): where it is born, on the
//! emitter's move, in a spawn volume or on the owner's shapes, and the direction and speed it leaves with.

use crate::render::vfx::emitter::{Lcg, Live, Particle, WorldShape};
use bevy::math::Affine3A;
use bevy::prelude::*;
use daolib_sys::Emitter;

/// A point on or in an owner's shape and its normal, as the attachment's sampler draws it (SampleSurface
/// 0x0081D190, SampleInside 0x0081CE60; lib-agent-2's emat2 note). The direction is the engine's 162-vertex table's. A box is sampled axis-aligned, as the engine does; inside, a shape
/// gives no normal, and the point is `Physics::GetRandomPointInShape`'s (0x0081CE60), drawn on the emitters' stream.
pub(crate) fn sample_shape(shape: &WorldShape, surface: bool, random: &mut Lcg) -> (Vec3, Vec3) {
    if !surface {
        use paragon_core::physics_actor::{WorldShape as Inside, get_random_point_in_shape};
        let inside = match shape.kind {
            daolib_sys::ShapeKind::Capsule => Inside::Capsule {
                p0: shape.a.to_array(),
                p1: shape.b.to_array(),
                radius: shape.radius,
            },
            daolib_sys::ShapeKind::Sphere => Inside::Sphere {
                centre: shape.a.to_array(),
                radius: shape.radius,
            },
            daolib_sys::ShapeKind::Box => Inside::Box {
                centre: shape.a.to_array(),
                half: shape.half.to_array(),
            },
            daolib_sys::ShapeKind::Other => Inside::Other,
        };
        let p = get_random_point_in_shape(&inside, || random.raw(), paragon_core::geodesic::random_direction);
        return (Vec3::from_array(p), Vec3::ZERO);
    }
    // The direction is a draw of the engine's 162-vertex table (GeodesicSphere::GetRandomVertex 0x00A3C9E0, its own
    // generator shared by all samplers), not the emitter's stream.
    let w = Vec3::from(paragon_core::geodesic::random_direction());
    match shape.kind {
        daolib_sys::ShapeKind::Capsule => {
            let (a, b, r) = (shape.a, shape.b, shape.radius);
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
        }
        daolib_sys::ShapeKind::Sphere => (shape.a + w * shape.radius, w),
        daolib_sys::ShapeKind::Box => {
            let (c, h) = (shape.a, shape.half);
            let face = random.raw() % 6;
            let (s, t) = (random.signed(), random.signed());
            let sign = if face.is_multiple_of(2) { -1.0 } else { 1.0 };
            match face / 2 {
                0 => (c + Vec3::new(sign * h.x, h.y * s, h.z * t), Vec3::X * sign),
                1 => (c + Vec3::new(h.x * s, sign * h.y, h.z * t), Vec3::Y * sign),
                _ => (c + Vec3::new(h.x * s, h.y * t, sign * h.z), Vec3::Z * sign),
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

/// The draw's scale to [0, 2] before the cylinder's height is centred (the double at 0x00AF7EB8, `FMUL` at 0x0053E580): it
/// holds 2/32767 as a float, widened, a little under the double 2/32767. The birth's spreads and speed are scaled by it
/// too (`FMUL` at 0x0053FB46, 0x0053FBFE and 0x0053FC77).
const SIGNED_SCALE: f64 = 6.103_701_889_514_923e-5;
/// What the height's draw is centred by (the double 1.0 at 0x00ADE218, `FSUB` at 0x0053E586), and the birth's draws
/// (`FSUB` at 0x0053FB4C, 0x0053FC04 and 0x0053FC7D); the sprite's spawn draws by the same 1 (`FLD1` at 0x00552B6C);
/// the sprite's angle draw (`FSUB` at 0x0057C564).
const SIGNED_SHIFT: f64 = 1.0;
/// The share of the length the height spans each way (the double 0.5 at 0x00AE70F8, `FMUL` at 0x0053E597).
const CYLINDER_HALF: f64 = 0.5;
/// A draw's scale to [0, 1] (the double at 0x00AF7EB0, loaded at 0x0053E5A1): it holds 1/32767 as a float, widened, a little
/// under the double 1/32767.
const CYLINDER_UNIT_SCALE: f64 = 3.051_850_944_757_461_5e-5;
/// Pi as a float, held as a double (0x00AF14C8, `FMUL` at 0x0053E60A): the turn about the axis is 2u times it.
const CYLINDER_PI: f64 = 3.141_592_741_012_573_2;

/// `GraphicsStructures::SpawnVolumeCylinder::Sample` (0x0053E540): a height h = (u * 2 - 1) * length (+0x8) * 0.5 along the
/// axis (+0x10, unnormalised, so its length scales the height too); the radius (+0x4), times a second draw within; then unit z
/// x axis, normalised ((1, 0, 0) for an axis along z: `Vector3::Normalized` 0x00451A30), turned about the axis as it is (not
/// normalised: `Quaternion::FromAxisAngle` 0x004CBC40, `RotateVector` 0x004CB6D0) by 2u * pi, and normalised again, is the
/// side's normal n. The point is axis * h + n * r; the normal is n, its negation when inverted, or unit z without
/// NormalsAsDirection.
fn spawn_volume_cylinder_sample(
    v: &daolib_sys::SpawnVolume,
    random: &mut Lcg,
    as_direction: impl Fn(Vec3) -> Vec3,
) -> (Vec3, Vec3) {
    use paragon_core::angle;
    let axis = v.cylinder_axis;
    let s = (f64::from(random.raw()) * SIGNED_SCALE - SIGNED_SHIFT) as f32;
    let h = (f64::from(s) * f64::from(v.cylinder_length) * CYLINDER_HALF) as f32;
    let mut r = v.radius;
    if v.within {
        r *= (f64::from(random.raw()) * CYLINDER_UNIT_SCALE) as f32;
    }
    let u = (f64::from(random.raw()) * CYLINDER_UNIT_SCALE) as f32;
    // `FADD ST0, ST0` (0x0053E608): the draw doubled, then times pi.
    let theta = (f64::from(u + u) * CYLINDER_PI) as f32;
    let across = angle::normalized(angle::cross(angle::UNIT_Z, axis));
    let turn = paragon_core::animation::quat::Quat::from_axis_angle(axis, theta);
    let n = Vec3::from_array(angle::normalized(turn.rotate(across)));
    (Vec3::from_array(axis) * h + n * r, as_direction(n))
}

/// A draw's scale to [0, 1] for the box's corner shares (the double 1/32767 at 0x00AF7EB0, loaded at 0x0053E7D3).
const BOX_UNIT_SCALE: f64 = 1.0 / 32767.0;
/// The reciprocal the box divides its draws by a third with (`MOV EAX, 0xaaaaaaab` at 0x0053E871 and 0x0053E9E5): the high
/// word of a draw times it is two thirds of the draw.
const BOX_THIRDS: u64 = 0xAAAA_AAAB;

/// The face a draw picks, the draw's remainder by six as 0x0053E871-0x0053E880 takes it: the high word of the product
/// shifted right by 2 is the sixth, which tripled and doubled (`LEA EDX, [EDX + EDX*0x2]`, `ADD EDX, EDX`) is taken off.
fn box_face_of(draw: u32) -> u32 {
    let sixth = ((u64::from(draw) * BOX_THIRDS) >> u32::BITS) as u32 >> 2; // `SHR EDX, 0x2` at 0x0053E878
    let half = sixth + sixth + sixth;
    draw - (half + half)
}

/// The axis a draw picks, the draw's remainder by three as 0x0053E9E5-0x0053E9F1 takes it: the high word shifted right by 1
/// is the third, which tripled (`LEA EAX, [EDX + EDX*0x2]`) is taken off.
fn box_axis_of(draw: u32) -> u32 {
    let third = ((u64::from(draw) * BOX_THIRDS) >> u32::BITS) as u32 >> 1;
    draw - (third + third + third)
}

/// `GraphicsStructures::SpawnVolumeBox::Sample` (0x0053E790): three draws place the point between the corners (+0x10 min,
/// +0x20 max; min + (max - min) * u, u = rand / 32767 as a float). Five draws always: the fourth picks a face rand % 6 (each
/// alike, whatever its area: -x, +x, -y, +y, -z, +z), and on the surface the point is moved onto it and the normal is its
/// outward unit (`Vector3::UnitX` 0x00451960, `UnitY` 0x004EDE20, `UnitZ` 0x0057C4F0); the invert is ignored there. Within,
/// the fifth picks an axis rand % 3, and the normal is that axis's unit toward its nearer face (+ when max - p <= p - min,
/// or unordered), negated when inverted. Without NormalsAsDirection the normal is unit z.
fn spawn_volume_box_sample(v: &daolib_sys::SpawnVolume, random: &mut Lcg) -> (Vec3, Vec3) {
    let (min, max) = (Vec3::from_array(v.box_min), Vec3::from_array(v.box_max));
    let mut p = Vec3::ZERO;
    for axis in 0..3 {
        let u = (f64::from(random.raw()) * BOX_UNIT_SCALE) as f32;
        p[axis] = ((f64::from(max[axis]) - f64::from(min[axis])) * f64::from(u) + f64::from(min[axis])) as f32;
    }
    let face = box_face_of(random.raw());
    let mut normal = Vec3::Z;
    if !v.within {
        // The jump table at 0x0053E88B (`CMP ECX, 0x4`, `JA` to +z at 0x0053E968).
        normal = match face {
            0 => {
                p.x = min.x;
                Vec3::NEG_X
            }
            1 => {
                p.x = max.x;
                Vec3::X
            }
            // 0x0053E8E2, case 2 of 0x0053E88B
            2 => {
                p.y = min.y;
                Vec3::NEG_Y
            }
            // 0x0053E919, case 3 of 0x0053E88B
            3 => {
                p.y = max.y;
                Vec3::Y
            }
            // 0x0053E934, case 4 of 0x0053E88B
            4 => {
                p.z = min.z;
                Vec3::NEG_Z
            }
            _ => {
                p.z = max.z;
                Vec3::Z
            }
        };
    }
    let pick = random.raw();
    if !v.normals_as_direction {
        return (p, Vec3::Z);
    }
    if !v.within {
        return (p, normal);
    }
    // `SUB ECX, 0x0` and `SUB ECX, 0x1` (0x0053E9F3, 0x0053E9FC): x, y, else z.
    let (lo, at, hi, unit) = match box_axis_of(pick) {
        0 => (min.x, p.x, max.x, Vec3::X),
        1 => (min.y, p.y, max.y, Vec3::Y),
        _ => (min.z, p.z, max.z, Vec3::Z),
    };
    // `FCOMPP` then `TEST AH, 0x41` (0x0053EA0D, 0x0053EA64, 0x0053EAAD): + unless max - p is above p - min.
    // The differences are taken on the x87 stack, unrounded.
    let (lo, at, hi) = (f64::from(lo), f64::from(at), f64::from(hi));
    let n = if !(hi - at > at - lo) { unit } else { -unit };
    (p, if v.invert_normals { -n } else { n })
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
    // The volume's class is the one `ReadSpawnVolume` (0x00590740) made from its type byte, taking 1 off it in turn (`SUB EAX,
    // 0x1` at 0x00590999, 0x005909AA and 0x005909B3, each `JZ` to a class): a sphere, then a cylinder, then a box; any other
    // type is a mesh.
    let mut rest = v.kind.wrapping_sub(1);
    if rest == 0 {
        return spawn_volume_sphere_sample(v, random, as_direction);
    }
    rest = rest.wrapping_sub(1);
    if rest == 0 {
        return spawn_volume_cylinder_sample(v, random, as_direction);
    }
    rest = rest.wrapping_sub(1);
    if rest == 0 {
        return spawn_volume_box_sample(v, random);
    }
    spawn_volume_mesh_sample(v, random, as_direction)
}

/// A draw's scale to [0, 1] for the mesh's weights (the double 1/32767 at 0x00AF7EB0, `FMUL` at 0x0053F4F2 and loaded at
/// 0x0053F71F).
const MESH_UNIT_SCALE: f64 = 1.0 / 32767.0;

/// `GraphicsStructures::SpawnVolumeMesh::Sample` (0x0053F440), the volume's own points (+0x4, count +0x8) and triangles
/// (+0x20..+0x24, three u16 each):
/// - within, with points: two draws pick points i and j, each rand % (count - 1) (the last never picked; one point is a
///   divide fault in the exe, here the surface's path), and a third u = rand / 32767 gives u * p[i] + (1 - u) * p[j]; the
///   normal is p[j] - p[i] normalised (`Vector3::Normalized` 0x00451A30, (1, 0, 0) for coincident points);
/// - else, with no triangle, the origin and unit z, with no draw;
/// - else a triangle rand % T, then three draws w1, w2, w3, each scaled by 1 / (w1 + w2 + w3) (that reciprocal a float);
///   the point is the weighed corners, and the normal the weighed vertex normals (+0x10), not normalised.
///
/// Without NormalsAsDirection the normal is unit z; inverted, it is negated.
fn spawn_volume_mesh_sample(
    v: &daolib_sys::SpawnVolume,
    random: &mut Lcg,
    as_direction: impl Fn(Vec3) -> Vec3,
) -> (Vec3, Vec3) {
    let unit = |random: &mut Lcg| (f64::from(random.raw()) * MESH_UNIT_SCALE) as f32;
    let points = &v.points;
    let n = points.len();
    if v.within && n > 1 {
        let i = (random.raw() as usize) % (n - 1);
        let j = (random.raw() as usize) % (n - 1);
        let t = unit(random);
        let (a, b) = (Vec3::from_array(points[j]), Vec3::from_array(points[i]));
        let direction = Vec3::from_array(paragon_core::angle::normalized((a - b).to_array()));
        return (b * t + a * (1.0 - t), as_direction(direction));
    }
    // Whole triples only (the byte span over 6, `IMUL` by 0x2AAAAAAB at 0x0053F5C7).
    let triangles: &[[u16; 3]] = v.indices.as_chunks().0;
    if triangles.is_empty() {
        return (Vec3::ZERO, Vec3::Z);
    }
    let tri = triangles[(random.raw() as usize) % triangles.len()];
    let (r1, r2, r3) = (unit(random), unit(random), unit(random));
    // The sum is taken on the x87 stack (w2 + w1, then + w3) and only its reciprocal stored as a float (0x0053F765-0x0053F781);
    // three zero draws give an infinite reciprocal and NaN weights, as there.
    let inverse = (1.0 / (f64::from(r2) + f64::from(r1) + f64::from(r3))) as f32;
    let (r1, r2, r3) = (r1 * inverse, r2 * inverse, r3 * inverse);
    let [a, b, c] = tri.map(|i| points.get(usize::from(i)).map_or(Vec3::ZERO, |p| Vec3::from_array(*p)));
    // The vertex normals it weighs are the post-load's (0x00561E30, 0x00561F3B-0x0056220A: the normalised sum of the unit
    // normals of the triangles at each vertex, (1, 0, 0) for a degenerate one). Vanilla's mesh volumes all leave
    // NormalsAsDirection off, so only a mod's take this.
    let [na, nb, nc] = tri.map(|i| vertex_normal(v, usize::from(i)));
    (a * r1 + b * r2 + c * r3, as_direction(na * r1 + nb * r2 + nc * r3))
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

/// A draw in [-1, 1] as the birth makes it (0x0053FB37-0x0053FB52, 0x0053FBEF-0x0053FC0A, 0x0053FC73-0x0053FC83): rand
/// times the double at 0x00AF7EB8, less the double at 0x00ADE218, rounded to a float. They are the cylinder's doubles.
fn birth_signed(random: &mut Lcg) -> f32 {
    (f64::from(random.raw()) * SIGNED_SCALE - SIGNED_SHIFT) as f32
}

/// `GraphicsStructures::ObjectNodeEmitter::Birth` (0x0053F980): a particle's place and velocity.
/// - With a spawn volume (the blueprint's +0x130 bit 0x40), its sample (`SampleSpawnVolume` 0x00560010) through the node's
///   matrix (+0x60, `MultiplyVector4` 0x004D3730 of (p, 1) over its w, 0x004D4650), its normal turned by the node's
///   orientation (+0x490, `Quaternion::RotateVector` 0x004CB6D0). Else the place given, and the direction given (here an
///   owner's shape's) or the matrix times (0, 0, 1, 0), not normalised (0x0053FA72-0x0053FA95): a scaled model's particles
///   fly the faster. The matrix at +0x60 is the node's world, scale and all (0x0055E9D0 makes the node's world with it).
/// - SpawnDirectionTracksTarget (+0x131 bit 0x80): the direction is replaced by (target (+0x380) - place) normalised
///   (`Vector3::Normalized` 0x00451A30, (1, 0, 0) for one at the place).
/// - The spreads, X then Y, each unless exactly 0 (a NaN spreads, `TEST AH, 0x44`/`JNP` at 0x0053FAE7, 0x0053FB9F): a draw s,
///   the angle the float s * spread, about the node's turned unit x, then y (`Vector3::RotateAboutAxis` 0x0053DFA0,
///   `paragon_core::angle::rotate_about_axis`).
/// - Left as Paragon has them: the node's orientation (+0x490) is the turn of its matrix `now`, and its turned unit x and y
///   the matrix's normalised columns, the same turn for a matrix of rotation and scale; the draws are the emitters' own
///   `Lcg`, not the exe's shared stream (0x00C31994), in the same order and number; the vectors' w lanes are not kept.
/// - The speed, a draw always: the float s * SpeedRange (+0x350) + Speed (+0x34C), the direction times it.
/// - InheritVelocityInsteadOfPos (+0x131 bit 0x08): plus the frame's move times the step's float reciprocal
///   (`DivideScalar` 0x004D47E0, `paragon_core::angle::divide_scalar`), the caller's `inherited`.
#[allow(clippy::too_many_arguments)]
fn object_node_emitter_birth(
    emitter: &Emitter,
    live: &Live,
    at: Vec3,
    placed: Option<(Vec3, Vec3)>,
    now: Affine3A,
    (x_axis, y_axis): (Vec3, Vec3),
    aim: Option<Vec3>,
    inherited: Vec3,
    random: &mut Lcg,
) -> (Vec3, Vec3) {
    let rotation = now.to_scale_rotation_translation().1;
    let (position, direction) = match (&emitter.spawn_volume, placed) {
        (Some(volume), _) => {
            let (p, n) = sample_volume(volume, random);
            (now.transform_point3(p), rotation * n)
        }
        // On an owner's shape: a point and the direction, both in the level's space.
        (None, Some((p, d))) => (p, d),
        (None, None) => (at, now.transform_vector3(Vec3::Z)),
    };
    use paragon_core::angle::{normalized, rotate_about_axis};
    let mut direction = aim.map_or(direction, |target| {
        Vec3::from_array(normalized((target - position).to_array()))
    });
    let mut spread = |direction: Vec3, axis: Vec3, by: f32| {
        let angle = birth_signed(random) * by;
        Vec3::from_array(rotate_about_axis(direction.to_array(), axis.to_array(), angle))
    };
    if live.spawn_spread.x != 0.0 {
        direction = spread(direction, x_axis, live.spawn_spread.x);
    }
    if live.spawn_spread.y != 0.0 {
        direction = spread(direction, y_axis, live.spawn_spread.y);
    }
    // `FMUL` then `FADD` on the x87 stack, stored once (0x0053FC87-0x0053FC97).
    let speed = (f64::from(birth_signed(random)) * f64::from(live.speed_range) + f64::from(live.speed)) as f32;
    (position, direction * speed + inherited)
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
    if linked {
        return object_node_emitter_sprite_linked_spawn_particle(
            emitter,
            live,
            at,
            placed,
            now,
            (x_axis, y_axis),
            aim,
            inherited,
            random,
        );
    }
    object_node_emitter_sprite_spawn_particle(emitter, live, at, placed, now, (x_axis, y_axis), aim, inherited, random)
}

/// `GraphicsStructures::ObjectNodeEmitterSpriteLinked<GraphicsStructures.SpriteParticle>::SpawnParticle` (0x00584A90): a
/// ribbon's joint. The UV counter's step (+0x528, modulo UVDistributionSize +0x2B0 when that is not 0, 0x00584AA6-0x00584AC3)
/// and the ring's full test (256 slots, `NextRingIndex` 0x00584920, the next tail at the head dropping the spawn,
/// 0x00584AC9) are `step_emitter`'s, in that order. Then:
/// - its life is Life (+0x344) alone, its inverse unguarded (`FDIVRP` at 0x00584AF2); its age 0;
/// - two draws of its own stream (0x00C32234), each the float s = rand * the double at 0x00AF7EB8 less 1 (`FLD1` at
///   0x00584AE7), then `FMUL` and `FADD` on the x87 stack, stored once: the spin, s * spin range (+0x360) + spin (+0x35C)
///   (0x00584B4D-0x00584B67), then the size, s * ScaleRange (+0x368) + 1 (0x00584B6A-0x00584B80);
/// - then its place and velocity (`Birth` 0x0053F980) with no direction given (`PUSH 0x0` at 0x00584B12): an owner's shape
///   gives its point, never its direction, which is the node's z;
/// - with a physics blueprint (+0x130 bit 1) its actor (`CreatePhysicsActor` 0x00554080), `step_emitter`'s body.
///
/// No angle, frame or axes are written: a joint has no InitOrientation. The node matrix's quaternion it makes
/// (`ToQuaternion` 0x004D33F0 at 0x00584BB8) goes to a local nothing reads.
#[allow(clippy::too_many_arguments)]
fn object_node_emitter_sprite_linked_spawn_particle(
    emitter: &Emitter,
    live: &Live,
    at: Vec3,
    placed: Option<(Vec3, Vec3)>,
    now: Affine3A,
    axes: (Vec3, Vec3),
    aim: Option<Vec3>,
    inherited: Vec3,
    random: &mut Lcg,
) -> Particle {
    let drawn = |random: &mut Lcg, range: f32, base: f32| {
        (f64::from(birth_signed(random)) * f64::from(range) + f64::from(base)) as f32
    };
    let spin = drawn(random, live.spin_range, live.spin);
    let size = drawn(random, live.scale_range, 1.0);
    let at = placed.map_or(at, |(p, _)| p);
    let (position, velocity) = object_node_emitter_birth(emitter, live, at, None, now, axes, aim, inherited, random);
    Particle {
        position,
        velocity,
        body: velocity,
        age: 0.0,
        inv_life: 1.0 / live.life,
        size,
        spin,
        angle: 0.0,
        frame: 0.0,
        axes: (Vec3::ZERO, Vec3::ZERO),
    }
}

/// `GraphicsStructures::ObjectNodeEmitterSprite<GraphicsStructures.SpriteParticle>::SpawnParticle` (0x00552AF0): a sprite
/// particle's birth. The caller's full test (256 at 0x00552AFE) is `step_emitter`'s. Its own draws come first, each the float
/// s = rand * the double at 0x00AF7EB8 less 1 (`FLD1` at 0x00552B6C), then `FMUL` and `FADD` on the x87 stack, stored once:
/// - the life, s * LifeRange (+0x348) + Life (+0x344), Life itself at or below 0 (a NaN kept: `FCOM`, `TEST AH, 1` at
///   0x00552B8C-0x00552B95), and its inverse stored unguarded (`FDIVR` at 0x00552BAB): a Life of 0 gives an infinite one;
/// - the spin, s * spin range (+0x360) + spin (+0x35C) (0x00552BF8-0x00552C04);
/// - the size, s * ScaleRange (+0x368) + 1 (0x00552C19-0x00552C23);
/// - the start frame, with FlipbookRandomStartFrame (blueprint +0x203), rand * the double at 0x00AF7EB0 (0x00552C5A), else 0;
///   the age 0.
///
/// Then the place and velocity (`Birth` 0x0053F980), and the orientation (`InitOrientation` 0x0057C520: its angle draw, its
/// axes). A physics emitter's actor (`CreatePhysicsActor` 0x00554080, blueprint +0x130 bit 1) is `step_emitter`'s body.
/// The exe's three streams (0x00C31A6C here, 0x00C31994 for `Birth`, 0x00C31FC4 for `InitOrientation`) are the emitter's one
/// `Lcg`, drawn in the exe's order.
#[allow(clippy::too_many_arguments)]
fn object_node_emitter_sprite_spawn_particle(
    emitter: &Emitter,
    live: &Live,
    at: Vec3,
    placed: Option<(Vec3, Vec3)>,
    now: Affine3A,
    (x_axis, y_axis): (Vec3, Vec3),
    aim: Option<Vec3>,
    inherited: Vec3,
    random: &mut Lcg,
) -> Particle {
    let drawn = |random: &mut Lcg, range: f32, base: f32| {
        (f64::from(birth_signed(random)) * f64::from(range) + f64::from(base)) as f32
    };
    let mut life = drawn(random, live.life_range, live.life);
    if life <= 0.0 {
        life = live.life;
    }
    let spin = drawn(random, live.spin_range, live.spin);
    let size = drawn(random, live.scale_range, 1.0);
    let frame = if emitter.flipbook_random_start_frame {
        (f64::from(random.raw()) * CYLINDER_UNIT_SCALE) as f32
    } else {
        0.0
    };
    let (position, velocity) =
        object_node_emitter_birth(emitter, live, at, placed, now, (x_axis, y_axis), aim, inherited, random);
    // The initial rotation last (`InitOrientation` 0x0057C520, after `Birth`).
    Particle {
        position,
        velocity,
        body: velocity,
        age: 0.0,
        inv_life: 1.0 / life,
        size,
        spin,
        angle: sprite_particle_init_orientation(emitter, random),
        frame,
        axes: (x_axis, y_axis),
    }
}

/// `GraphicsStructures::SpriteParticle::InitOrientation` (0x0057C520): the particle's angle (+0x70), one draw of its own
/// stream (0x00C31FC4): the float s = rand * the double at 0x00AF7EB8 less the double at 0x00ADE218, then s * the blueprint's
/// InitialRotationRange (+0x1A0) + InitialRotation (+0x19C) by `FMUL` and `FADD` on the x87 stack, stored once
/// (0x0057C550-0x0057C578). The blueprint's, not the live values: the caller pushes +0x310's floats (0x00552CAB-0x00552CD7).
///
/// Its axes A (+0x40), B (+0x50) and normal (+0x60) by the facing (+0x334, OrientationBehavior), turned about the normal by
/// the angle unless it is exactly 0, are the fill's to make from the angle (`axes_of` in `fill.rs`); the birth keeps for them
/// only the node's turned unit x and y (BillboardToEmitterZ's `GetXAxis`, `GetYAxis` of +0x490, the particle's `axes`).
fn sprite_particle_init_orientation(emitter: &Emitter, random: &mut Lcg) -> f32 {
    (f64::from(birth_signed(random)) * f64::from(emitter.initial_rotation_range) + f64::from(emitter.initial_rotation))
        as f32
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

    fn cylinder(axis: [f32; 3], within: bool, as_direction: bool, invert: bool) -> daolib_sys::SpawnVolume {
        daolib_sys::SpawnVolume {
            kind: 2,
            within,
            normals_as_direction: as_direction,
            invert_normals: invert,
            radius: 2.0,
            cylinder_length: 4.0,
            cylinder_axis: axis,
            ..Default::default()
        }
    }

    /// The draw `rand` gives at a state whose step is `s`.
    fn draw_of(s: u32) -> u32 {
        (s >> 16) & 0x7FFF
    }

    /// The cylinder's angle for a draw: (u + u) * pi, u = the draw scaled and rounded to a float (0x0053E5D9-0x0053E610).
    fn cylinder_angle(raw: u32) -> f32 {
        let u = (f64::from(raw) * CYLINDER_UNIT_SCALE) as f32;
        (f64::from(u + u) * CYLINDER_PI) as f32
    }

    /// 0x0053E5FC-0x0053E610: the angle is the last draw's u, doubled, times the double at 0x00AF14C8, which holds pi's
    /// float; about a unit z axis the normal is (cos, sin, 0) of it, and within the radius's draw comes before it.
    #[test]
    fn the_cylinders_angle_is_the_last_draw_doubled_times_pis_float() {
        assert_eq!(CYLINDER_PI, f64::from(std::f32::consts::PI), "pi's float, widened");
        let z = [0.0, 0.0, 1.0];
        for seed in [13u32, 2024, 0x5A5A_1234] {
            let mut expected = Lcg(seed);
            expected.raw();
            let theta = cylinder_angle(expected.raw());
            let (_, n) = sample_volume(&cylinder(z, false, true, false), &mut Lcg(seed));
            assert!((n - Vec3::new(theta.cos(), theta.sin(), 0.0)).length() < 1e-5, "{n}");
            let theta = cylinder_angle(expected.raw());
            let (_, n) = sample_volume(&cylinder(z, true, true, false), &mut Lcg(seed));
            assert!((n - Vec3::new(theta.cos(), theta.sin(), 0.0)).length() < 1e-5, "{n}");
        }
        // The greatest draw is a whole turn of pi's float, back at the start.
        assert_eq!(cylinder_angle(32767), std::f32::consts::TAU);
        let (_, n) = sample_volume(&cylinder(z, false, true, false), &mut Lcg(before(before(0x7FFF_0000))));
        assert!((n - Vec3::X).length() < 1e-5, "{n}");
    }

    /// 0x0053E549-0x0053E5E4: the height and the angle are two draws; within, the radius's draw comes between them.
    #[test]
    fn the_cylinder_draws_twice_and_once_more_within() {
        for seed in [1u32, 77, 0xCAFE_F00D] {
            let mut random = Lcg(seed);
            let mut expected = Lcg(seed);
            expected.raw();
            expected.raw();
            sample_volume(&cylinder([0.0, 0.0, 1.0], false, true, false), &mut random);
            assert_eq!(random.0, expected.0, "two draws on the side");
            let mut random = Lcg(seed);
            expected.raw();
            sample_volume(&cylinder([0.0, 0.0, 1.0], true, true, false), &mut random);
            assert_eq!(random.0, expected.0, "three draws within");
        }
    }

    /// 0x0053E577-0x0053E59D: the height is (rand * the double at 0x00AF7EB8 - 1) * length * 0.5, from -length/2 to
    /// +length/2; that double holds 2/32767 as a float.
    #[test]
    fn the_cylinders_first_draw_is_its_height_across_the_length() {
        assert_eq!(SIGNED_SCALE, f64::from((2.0f64 / 32767.0) as f32), "the float, widened");
        assert!(SIGNED_SCALE < 2.0 / 32767.0, "under the double 2/32767");
        let v = cylinder([0.0, 0.0, 1.0], false, true, false);
        let (p, _) = sample_volume(&v, &mut Lcg(before(0x0000_1234)));
        assert_eq!(p.z, -2.0, "a draw of 0 is the bottom");
        let (p, _) = sample_volume(&v, &mut Lcg(before(0x7FFF_0000)));
        assert_eq!(p.z, 2.0, "a draw of 32767 is the top");
        for seed in [3u32, 4096, 0x0BAD_CAFE] {
            let raw = draw_of(Lcg(seed).0.wrapping_mul(0x343FD).wrapping_add(0x269EC3));
            let s = (f64::from(raw) * SIGNED_SCALE - SIGNED_SHIFT) as f32;
            let h = (f64::from(s) * 4.0 * CYLINDER_HALF) as f32;
            let (p, _) = sample_volume(&v, &mut Lcg(seed));
            assert_eq!(p.z, h);
            assert!(p.z.abs() <= 2.0);
        }
    }

    /// 0x0053E5A1-0x0053E5D5: on the side the point is at the radius; within, the radius times a second draw's u, the draw
    /// times the double at 0x00AF7EB0, which holds 1/32767 as a float.
    #[test]
    fn within_the_cylinder_a_second_draw_scales_the_radius() {
        assert_eq!(
            CYLINDER_UNIT_SCALE,
            f64::from((1.0f64 / 32767.0) as f32),
            "the float, widened"
        );
        assert!(CYLINDER_UNIT_SCALE < 1.0 / 32767.0, "under the double 1/32767");
        for seed in [5u32, 600, 0x1357_9BDF] {
            let (p, _) = sample_volume(&cylinder([0.0, 0.0, 1.0], false, true, false), &mut Lcg(seed));
            assert!((p.truncate().length() - 2.0).abs() < 1e-5, "{p}");
            let mut expected = Lcg(seed);
            expected.raw();
            let r = 2.0 * (f64::from(expected.raw()) * CYLINDER_UNIT_SCALE) as f32;
            let (p, _) = sample_volume(&cylinder([0.0, 0.0, 1.0], true, true, false), &mut Lcg(seed));
            assert!((p.truncate().length() - r).abs() < 1e-5, "{p} against {r}");
        }
        // A radius draw of 0 puts the point on the axis.
        let (p, _) = sample_volume(
            &cylinder([0.0, 0.0, 1.0], true, true, false),
            &mut Lcg(before(before(0x0000_0042))),
        );
        assert_eq!(p.truncate(), Vec2::ZERO);
    }

    /// 0x0053E637-0x0053E68A: unturned (an angle draw of 0), the normal is unit z x axis normalised, and (1, 0, 0) for an
    /// axis along z, whose cross has no direction (`Vector3::Normalized` 0x00451A30).
    #[test]
    fn the_cylinders_unturned_normal_is_unit_z_across_the_axis() {
        let unturned = || Lcg(before(before(0x0000_5555)));
        for (axis, n) in [
            ([0.0, 0.0, 1.0], Vec3::X),
            ([0.0, 0.0, -3.0], Vec3::X),
            ([1.0, 0.0, 0.0], Vec3::Y),
            ([0.0, 3.0, 0.0], Vec3::NEG_X),
            ([3.0, 4.0, 7.0], Vec3::new(-0.8, 0.6, 0.0)),
        ] {
            let (_, got) = sample_volume(&cylinder(axis, false, true, false), &mut unturned());
            assert!((got - n).length() < 1e-6, "{axis:?}: {got}");
        }
    }

    /// 0x0053E69E-0x0053E6BD with 0x004CBC40 and 0x004CB6D0: the turn is about the axis as stored, not normalised, so a long axis
    /// turns the normal farther than its angle before the normalise; a unit axis turns it by the angle, square to the axis.
    #[test]
    fn the_cylinder_turns_about_its_unnormalised_axis() {
        // An angle draw of 8192: about a quarter turn.
        let raw = 8192;
        let theta = cylinder_angle(raw);
        let (s, c) = (theta * 0.5).sin_cos();
        // About (0, 0, 2) the quaternion is (0, 0, 2s, c): (1, 0, 0) goes to (1 - 8s^2, 4sc, 0), then normalised.
        let long = Vec3::new(1.0 - 8.0 * s * s, 4.0 * s * c, 0.0).normalize();
        let (_, n) = sample_volume(
            &cylinder([0.0, 0.0, 2.0], false, true, false),
            &mut Lcg(before(before(raw << 16))),
        );
        assert!((n - long).length() < 1e-5, "{n} against {long}");
        assert!(
            (n - Vec3::new(theta.cos(), theta.sin(), 0.0)).length() > 0.5,
            "not the unit axis's turn"
        );
        // About the unit axis it is the plain turn.
        let (_, n) = sample_volume(
            &cylinder([0.0, 0.0, 1.0], false, true, false),
            &mut Lcg(before(before(raw << 16))),
        );
        assert!((n - Vec3::new(theta.cos(), theta.sin(), 0.0)).length() < 1e-5, "{n}");
        // A slanted unit axis: the turned across, unit and square to the axis.
        let axis = Vec3::new(1.0, 2.0, 2.0) / 3.0;
        for seed in [9u32, 1000, 0x2468_ACE0] {
            let mut expected = Lcg(seed);
            expected.raw();
            let theta = cylinder_angle(expected.raw());
            let across = Vec3::Z.cross(axis).normalize();
            let turned = Quat::from_axis_angle(axis, theta) * across;
            let (_, n) = sample_volume(&cylinder(axis.to_array(), false, true, false), &mut Lcg(seed));
            assert!((n - turned).length() < 1e-5, "{n} against {turned}");
            assert!((n.length() - 1.0).abs() < 1e-5 && n.dot(axis).abs() < 1e-5);
        }
    }

    /// 0x0053E6C8-0x0053E71C: the point is axis * h + n * r, the axis's length scaling the height.
    #[test]
    fn the_cylinders_point_is_the_axis_times_the_height_plus_the_normal_times_the_radius() {
        // The top (a height draw of 32767) on an axis (0, 0, 3): 3 * 2 high.
        let (p, _) = sample_volume(
            &cylinder([0.0, 0.0, 3.0], false, true, false),
            &mut Lcg(before(0x7FFF_0000)),
        );
        assert!((p.z - 6.0).abs() < 1e-6, "{p}");
        let axis = [0.5, -1.0, 2.0];
        for seed in [11u32, 222, 0x0F0F_F0F0] {
            for within in [false, true] {
                let mut expected = Lcg(seed);
                let s = (f64::from(expected.raw()) * SIGNED_SCALE - SIGNED_SHIFT) as f32;
                let h = (f64::from(s) * 4.0 * CYLINDER_HALF) as f32;
                let r = if within {
                    2.0 * (f64::from(expected.raw()) * CYLINDER_UNIT_SCALE) as f32
                } else {
                    2.0
                };
                let (p, n) = sample_volume(&cylinder(axis, within, true, false), &mut Lcg(seed));
                let want = Vec3::from_array(axis) * h + n * r;
                assert!((p - want).length() < 1e-5, "{p} against {want}");
            }
        }
    }

    /// 0x0053E71F, 0x0053E752-0x0053E77F: without NormalsAsDirection the cylinder's normal is unit z, inverted or not, within
    /// or not; the flags are read after every draw, so the point and the draws are as with it.
    #[test]
    fn without_normals_as_direction_the_cylinders_normal_is_unit_z() {
        for invert in [false, true] {
            for within in [false, true] {
                for axis in [[1.0, 0.0, 0.0], [0.3, 0.4, 0.5]] {
                    let (mut plain, mut directed) = (Lcg(4242), Lcg(4242));
                    let (p, n) = sample_volume(&cylinder(axis, within, false, invert), &mut plain);
                    let (q, _) = sample_volume(&cylinder(axis, within, true, false), &mut directed);
                    assert_eq!(n, Vec3::Z);
                    assert_eq!(p, q);
                    assert_eq!(plain.0, directed.0);
                }
            }
        }
    }

    /// 0x0053E6C2-0x0053E6C5, 0x0053E71F-0x0053E725: with NormalsAsDirection and no invert the normal is the unit n, out
    /// from the axis.
    #[test]
    fn with_normals_as_direction_the_cylinders_normal_points_out_from_the_axis() {
        for seed in [21u32, 909, 0x1111_2222] {
            let (p, n) = sample_volume(&cylinder([0.0, 0.0, 1.0], false, true, false), &mut Lcg(seed));
            assert!((n.length() - 1.0).abs() < 1e-5, "{n}");
            assert_eq!(n.z, 0.0);
            assert!((p.truncate() / 2.0 - n.truncate()).length() < 1e-5, "{p} {n}");
        }
    }

    /// 0x0053E727-0x0053E746: with NormalsAsDirection and InvertNormals the normal is -n; the point is the same.
    #[test]
    fn the_cylinders_inverted_normal_is_negated_and_the_point_kept() {
        for axis in [[0.0, 0.0, 1.0], [1.0, 2.0, 2.0]] {
            for seed in [31337u32, 8, 0x7777_0001] {
                let (p, n) = sample_volume(&cylinder(axis, false, true, false), &mut Lcg(seed));
                let (q, m) = sample_volume(&cylinder(axis, false, true, true), &mut Lcg(seed));
                assert_eq!(p, q);
                assert_eq!(m, -n);
            }
        }
    }

    fn boxed(within: bool, as_direction: bool, invert: bool) -> daolib_sys::SpawnVolume {
        daolib_sys::SpawnVolume {
            kind: 3,
            within,
            normals_as_direction: as_direction,
            invert_normals: invert,
            box_min: [-1.0, -2.0, -3.0],
            box_max: [1.0, 4.0, 3.0],
            ..Default::default()
        }
    }

    /// A generator `steps` steps before the state `s`, so its `steps`-th draw is `s`'s.
    fn rewound(s: u32, steps: usize) -> Lcg {
        Lcg((0..steps).fold(s, |s, _| before(s)))
    }

    /// The point the box's first three draws give: min + (max - min) * u, u = rand / 32767 as a float (0x0053E7CF-0x0053E866).
    fn box_point(v: &daolib_sys::SpawnVolume, random: &mut Lcg) -> Vec3 {
        let mut p = Vec3::ZERO;
        for axis in 0..3 {
            let u = (f64::from(random.raw()) * BOX_UNIT_SCALE) as f32;
            let (lo, hi) = (f64::from(v.box_min[axis]), f64::from(v.box_max[axis]));
            p[axis] = ((hi - lo) * f64::from(u) + lo) as f32;
        }
        p
    }

    fn flag_sets() -> impl Iterator<Item = (bool, bool, bool)> {
        (0..8).map(|i| (i & 1 != 0, i & 2 != 0, i & 4 != 0))
    }

    /// 0x0053E799-0x0053E83A, 0x0053E9B4: five draws, whatever the flags.
    #[test]
    fn the_box_always_draws_five_times() {
        for seed in [1u32, 321, 0xFEED_BEEF] {
            let mut expected = Lcg(seed);
            (0..5).for_each(|_| {
                expected.raw();
            });
            for (within, as_direction, invert) in flag_sets() {
                let mut random = Lcg(seed);
                sample_volume(&boxed(within, as_direction, invert), &mut random);
                assert_eq!(
                    random.0, expected.0,
                    "within {within}, as direction {as_direction}, invert {invert}"
                );
            }
        }
    }

    /// 0x0053E7CF-0x0053E866: each coordinate is min + (max - min) * u of its own draw, x first; 0 is min, 32767 max.
    #[test]
    fn the_boxs_three_draws_place_the_point_between_its_corners() {
        let v = boxed(true, true, false);
        for seed in [2u32, 4000, 0x0ACE_0FBA] {
            let want = box_point(&v, &mut Lcg(seed));
            let (p, _) = sample_volume(&v, &mut Lcg(seed));
            assert_eq!(p, want);
            for axis in 0..3 {
                assert!(v.box_min[axis] <= p[axis] && p[axis] <= v.box_max[axis], "{p}");
            }
        }
        let (p, _) = sample_volume(&v, &mut rewound(0x0000_1234, 1));
        assert_eq!(p.x, -1.0, "a draw of 0 is the min");
        let (p, _) = sample_volume(&v, &mut rewound(0x7FFF_0000, 1));
        assert_eq!(p.x, 1.0, "a draw of 32767 is the max");
        let (p, _) = sample_volume(&v, &mut rewound(0x7FFF_0000, 2));
        assert_eq!(p.y, 4.0);
        let (p, _) = sample_volume(&v, &mut rewound(0x0000_0000, 3));
        assert_eq!(p.z, -3.0);
    }

    /// 0x0053E871-0x0053E96B: on the surface the fourth draw % 6 is the face, -x, +x, -y, +y, -z, +z, the point set on it
    /// (the other coordinates the draws') and the normal its outward unit (`UnitX` 0x00451960, `UnitY` 0x004EDE20, `UnitZ`
    /// 0x0057C4F0).
    #[test]
    fn on_the_boxs_surface_the_fourth_draw_picks_the_face_in_order() {
        let v = boxed(false, true, false);
        let faces = [
            (0, -1.0, Vec3::NEG_X),
            (0, 1.0, Vec3::X),
            (1, -2.0, Vec3::NEG_Y),
            (1, 4.0, Vec3::Y),
            (2, -3.0, Vec3::NEG_Z),
            (2, 3.0, Vec3::Z),
        ];
        for draw in [0u32, 1, 2, 3, 4, 5, 6, 11, 32767] {
            let (axis, bound, normal) = faces[(draw % 6) as usize];
            let state = (draw << 16) | 0x0000_9876;
            let mut drawn = rewound(state, 4);
            let inside = box_point(&v, &mut Lcg(drawn.0));
            let (p, n) = sample_volume(&v, &mut drawn);
            assert_eq!(n, normal, "draw {draw}");
            for k in 0..3 {
                assert_eq!(p[k], if k == axis { bound } else { inside[k] }, "draw {draw}, axis {k}");
            }
        }
    }

    /// 0x0053E9DB: on the surface the invert is not applied: the face's outward normal either way.
    #[test]
    fn on_the_boxs_surface_the_invert_is_ignored() {
        for seed in [6u32, 66, 0x6666_6666, 0x1234_0000] {
            let (p, n) = sample_volume(&boxed(false, true, false), &mut Lcg(seed));
            let (q, m) = sample_volume(&boxed(false, true, true), &mut Lcg(seed));
            assert_eq!((p, n), (q, m));
        }
    }

    /// 0x0053E848: within, the face draw is taken but the point stays where the three draws put it.
    #[test]
    fn within_the_box_the_face_draw_moves_nothing() {
        let v = boxed(true, true, false);
        for draw in 0u32..6 {
            let mut drawn = rewound((draw << 16) | 0x0000_4321, 4);
            let inside = box_point(&v, &mut Lcg(drawn.0));
            let (p, _) = sample_volume(&v, &mut drawn);
            assert_eq!(p, inside, "face draw {draw}");
        }
    }

    /// 0x0053E9E5-0x0053EAED: within, the fifth draw % 3 is the axis, and the normal its unit toward the nearer face: + when
    /// max - p <= p - min (a tie, or an unordered NaN, is +).
    #[test]
    fn within_the_box_the_fifth_draw_picks_the_axis_toward_the_nearer_face() {
        let v = boxed(true, true, false);
        for draw in [0u32, 1, 2, 3, 4, 5, 32767] {
            for low in [0x0000_0000u32, 0x0000_ABCD, 0x0000_FFFF] {
                let axis = (draw % 3) as usize;
                let (p, n) = sample_volume(&v, &mut rewound((draw << 16) | low, 5));
                let mut want = Vec3::ZERO;
                want[axis] = if v.box_max[axis] - p[axis] <= p[axis] - v.box_min[axis] {
                    1.0
                } else {
                    -1.0
                };
                assert_eq!(n, want, "draw {draw}, point {p}");
            }
        }
        let mut v_low = boxed(true, true, false);
        v_low.box_min = [-1.0, 0.0, 0.0];
        v_low.box_max = [1.0, 0.0, 0.0];
        // A flat box on y and z: there p - min = max - p = 0, a tie, so +.
        for (draw, n) in [(1u32, Vec3::Y), (2, Vec3::Z)] {
            let (_, got) = sample_volume(&v_low, &mut rewound(draw << 16, 5));
            assert_eq!(got, n, "a tie is +");
        }
        // An unordered comparison (a NaN corner) is + too.
        let mut v_nan = boxed(true, true, false);
        v_nan.box_min[0] = f32::NAN;
        let (_, got) = sample_volume(&v_nan, &mut rewound(0, 5));
        assert_eq!(got, Vec3::X);
    }

    /// 0x0053EAF0-0x0053EB18: within, the invert negates the axis normal; the point is the same.
    #[test]
    fn within_the_box_the_invert_negates_the_axis_normal() {
        for seed in [8u32, 88, 0x8888_0008] {
            let (p, n) = sample_volume(&boxed(true, true, false), &mut Lcg(seed));
            let (q, m) = sample_volume(&boxed(true, true, true), &mut Lcg(seed));
            assert_eq!(p, q);
            assert_eq!(m, -n);
            assert_eq!(n.abs().max_element(), 1.0);
        }
    }

    /// 0x0053EB24-0x0053EB54: without NormalsAsDirection the normal is unit z, within or not, inverted or not, and the point
    /// is as with it.
    #[test]
    fn without_normals_as_direction_the_boxs_normal_is_unit_z() {
        for seed in [10u32, 1010, 0x0000_0000, 0x5555_AAAA] {
            for (within, _, invert) in flag_sets() {
                let (p, n) = sample_volume(&boxed(within, false, invert), &mut Lcg(seed));
                let (q, _) = sample_volume(&boxed(within, true, invert), &mut Lcg(seed));
                assert_eq!(n, Vec3::Z);
                assert_eq!(p, q);
            }
        }
    }

    fn mesh(
        points: &[[f32; 3]],
        indices: &[u16],
        within: bool,
        as_direction: bool,
        invert: bool,
    ) -> daolib_sys::SpawnVolume {
        daolib_sys::SpawnVolume {
            kind: 0,
            within,
            normals_as_direction: as_direction,
            invert_normals: invert,
            points: points.to_vec(),
            indices: indices.to_vec(),
            ..Default::default()
        }
    }

    /// Four points, the last far off: within, it is never picked.
    const SPREAD: [[f32; 3]; 4] = [
        [0.0, 0.0, 0.0],
        [10.0, 0.0, 0.0],
        [0.0, 10.0, 0.0],
        [100.0, 100.0, 100.0],
    ];
    /// A tent: the triangle (0, 1, 2) faces +z, (0, 3, 1) faces +y, and a trailing index makes no triangle.
    const TENT: [[f32; 3]; 4] = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    const TENT_INDICES: [u16; 7] = [0, 1, 2, 0, 3, 1, 2];

    /// A draw as the mesh scales it: rand / 32767, rounded to a float.
    fn mesh_unit(random: &mut Lcg) -> f32 {
        (f64::from(random.raw()) * MESH_UNIT_SCALE) as f32
    }

    /// The surface's three weights after the triangle draw: each draw times the float 1 / (w2 + w1 + w3)
    /// (0x0053F6E6-0x0053F79F).
    fn mesh_weights(random: &mut Lcg) -> (f32, f32, f32) {
        let (a, b, c) = (mesh_unit(random), mesh_unit(random), mesh_unit(random));
        let inverse = (1.0 / (f64::from(b) + f64::from(a) + f64::from(c))) as f32;
        (a * inverse, b * inverse, c * inverse)
    }

    /// 0x0053F466-0x0053F54F: within, i and j are rand % (count - 1) and t a third draw; the point is t * p[i] + (1 - t) * p[j].
    #[test]
    fn within_the_mesh_three_draws_blend_two_points_short_of_the_last() {
        let v = mesh(&SPREAD, &[], true, true, false);
        for seed in [1u32, 13, 777, 0xABCD_0123, 0x7FFF_FFFF] {
            let mut expected = Lcg(seed);
            let i = expected.raw() as usize % 3;
            let j = expected.raw() as usize % 3;
            let t = mesh_unit(&mut expected);
            let mut random = Lcg(seed);
            let (p, _) = sample_volume(&v, &mut random);
            assert_eq!(random.0, expected.0, "three draws");
            let want = Vec3::from_array(SPREAD[i]) * t + Vec3::from_array(SPREAD[j]) * (1.0 - t);
            assert!((p - want).length() < 1e-5, "{p} against {want}");
            assert!(p.max_element() <= 10.0, "the last point is never picked");
        }
    }

    /// 0x0053F558-0x0053F5AB with 0x00451A30: within, the normal is p[j] - p[i] normalised, (1, 0, 0) for coincident points;
    /// inverted, negated.
    #[test]
    fn within_the_mesh_the_normal_runs_from_the_first_point_to_the_second() {
        let v = mesh(&SPREAD, &[], true, true, false);
        for seed in [2u32, 22, 0x1111_2222, 0x0F00_000F] {
            let mut expected = Lcg(seed);
            let i = expected.raw() as usize % 3;
            let j = expected.raw() as usize % 3;
            let d = Vec3::from_array(SPREAD[j]) - Vec3::from_array(SPREAD[i]);
            let want = if d == Vec3::ZERO { Vec3::X } else { d.normalize() };
            let (_, n) = sample_volume(&v, &mut Lcg(seed));
            assert!((n - want).length() < 1e-6, "{n} against {want}");
            let (_, m) = sample_volume(&mesh(&SPREAD, &[], true, true, true), &mut Lcg(seed));
            assert_eq!(m, -n);
        }
        // Points 0 and 1 drawn (j is the second draw, 1): the normal is +x.
        let (_, n) = sample_volume(&v, &mut rewound(1 << 16, 2));
        let first = draw_of(before(1 << 16)) as usize % 3;
        let want = (Vec3::from_array(SPREAD[1]) - Vec3::from_array(SPREAD[first])).normalize_or(Vec3::X);
        assert!((n - want).length() < 1e-6, "{n}");
        // Coincident points have no direction: (1, 0, 0).
        let same = [[1.0, 2.0, 3.0]; 3];
        for seed in [3u32, 33] {
            let (p, n) = sample_volume(&mesh(&same, &[], true, true, false), &mut Lcg(seed));
            assert_eq!(n, Vec3::X);
            assert!((p - Vec3::new(1.0, 2.0, 3.0)).length() < 1e-6);
        }
    }

    /// 0x0053F5B7-0x0053F5D5, 0x0053F91D-0x0053F969: with no triangle (no index, or fewer than three), the origin and unit
    /// z whatever the flags, and no draw; within with no point takes this path too.
    #[test]
    fn a_mesh_without_a_triangle_gives_the_origin_and_unit_z_with_no_draw() {
        for indices in [&[][..], &[0, 1][..]] {
            for (within, as_direction, invert) in flag_sets() {
                let points: &[[f32; 3]] = if within { &[] } else { &TENT };
                let mut random = Lcg(4321);
                let (p, n) = sample_volume(&mesh(points, indices, within, as_direction, invert), &mut random);
                assert_eq!((p, n), (Vec3::ZERO, Vec3::Z));
                assert_eq!(random.0, 4321, "no draw");
            }
        }
    }

    /// 0x0053F5DB-0x0053F740: on the surface the first draw is the triangle, rand % T with T the whole triples only, then three
    /// weight draws.
    #[test]
    fn on_the_mesh_the_first_draw_picks_a_whole_triangle() {
        let v = mesh(&TENT, &TENT_INDICES, false, true, false);
        for draw in [0u32, 1, 2, 3, 32767] {
            let tri = (draw % 2) as usize;
            let mut drawn = rewound((draw << 16) | 0x0000_0BAD, 1);
            let mut expected = Lcg(drawn.0);
            expected.raw();
            let (w1, w2, w3) = mesh_weights(&mut expected);
            let corner = |k: usize| Vec3::from_array(TENT[usize::from(TENT_INDICES[tri * 3 + k])]);
            let (p, _) = sample_volume(&v, &mut drawn);
            assert_eq!(drawn.0, expected.0, "four draws");
            let want = corner(0) * w1 + corner(1) * w2 + corner(2) * w3;
            assert!((p - want).length() < 1e-6, "draw {draw}: {p} against {want}");
            if tri == 0 {
                assert_eq!(p.z, 0.0, "the first triangle lies in z = 0");
            } else {
                assert_eq!(p.y, 0.0, "the second in y = 0");
            }
        }
    }

    /// 0x0053F6E6-0x0053F820: the weights are the draws times the float reciprocal of their sum; the point is the weighed
    /// corners, so within the triangle.
    #[test]
    fn the_meshs_weights_are_the_draws_over_their_sum() {
        let points = [[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [0.0, 8.0, 0.0]];
        let v = mesh(&points, &[0, 1, 2], false, false, false);
        for seed in [5u32, 55, 0x5050_5050, 0xFFFF_0000] {
            let mut expected = Lcg(seed);
            expected.raw();
            let (w1, w2, w3) = mesh_weights(&mut expected);
            assert!((w1 + w2 + w3 - 1.0).abs() < 1e-5);
            let (p, _) = sample_volume(&v, &mut Lcg(seed));
            let want =
                Vec3::from_array(points[0]) * w1 + Vec3::from_array(points[1]) * w2 + Vec3::from_array(points[2]) * w3;
            assert_eq!(p, want);
            assert!(p.x >= 0.0 && p.y >= 0.0 && p.x / 4.0 + p.y / 8.0 <= 1.0 + 1e-5, "{p}");
        }
    }

    /// 0x0053F829-0x0053F8F9: on the surface the normal is the weighed vertex normals (the post-load's, 0x00561E30), not
    /// normalised; inverted, negated.
    #[test]
    fn on_the_mesh_the_normal_is_the_weighed_vertex_normals_unnormalised() {
        // The first triangle's corners: 0 and 1 are shared with the +y face, so their normals are (0, 1, 1) / sqrt 2; 2's is +z.
        let shared = Vec3::new(0.0, std::f32::consts::FRAC_1_SQRT_2, std::f32::consts::FRAC_1_SQRT_2);
        let mut shorter = false;
        // The first start's triangle draw is 0; the others' as they come.
        for start in [rewound(0x0000_5A5A, 1).0, 60, 600, 0x6000_0006, 0x0123_4567] {
            let mut expected = Lcg(start);
            let tri = expected.raw() as usize % 2;
            let (w1, w2, w3) = mesh_weights(&mut expected);
            let normals = if tri == 0 {
                [shared, shared, Vec3::Z]
            } else {
                // The second triangle (0, 3, 1): 3's normal is +y.
                [shared, Vec3::Y, shared]
            };
            let want = normals[0] * w1 + normals[1] * w2 + normals[2] * w3;
            let (_, n) = sample_volume(&mesh(&TENT, &TENT_INDICES, false, true, false), &mut Lcg(start));
            assert!((n - want).length() < 1e-5, "{n} against {want}");
            shorter |= n.length() < 0.99;
            let (_, m) = sample_volume(&mesh(&TENT, &TENT_INDICES, false, true, true), &mut Lcg(start));
            assert_eq!(m, -n);
        }
        assert!(
            shorter,
            "a blend of unlike unit normals is shorter than 1, and is left so"
        );
    }

    /// 0x0053F552, 0x0053F823 to 0x0053F905: without NormalsAsDirection the normal is unit z, inverted or not, within or on
    /// the surface; the point is the same as with it.
    #[test]
    fn without_normals_as_direction_the_meshs_normal_is_unit_z() {
        for seed in [7u32, 70, 0x7070_0707] {
            for (within, _, invert) in flag_sets() {
                let (p, n) = sample_volume(&mesh(&TENT, &TENT_INDICES, within, false, invert), &mut Lcg(seed));
                let (q, _) = sample_volume(&mesh(&TENT, &TENT_INDICES, within, true, invert), &mut Lcg(seed));
                assert_eq!(n, Vec3::Z);
                assert_eq!(p, q);
            }
        }
    }

    /// An emitter of speed `speed` +- `range`, with no spread, and a volume if given.
    fn emitting(speed: f32, range: f32, volume: Option<daolib_sys::SpawnVolume>) -> (Emitter, Live) {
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
    fn turned_node() -> Affine3A {
        Affine3A::from_scale_rotation_translation(
            Vec3::splat(2.0),
            Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
            Vec3::new(1.0, 2.0, 3.0),
        )
    }

    fn born(
        (emitter, live): &(Emitter, Live),
        placed: Option<(Vec3, Vec3)>,
        now: Affine3A,
        aim: Option<Vec3>,
        inherited: Vec3,
        random: &mut Lcg,
    ) -> (Vec3, Vec3) {
        let axes = (
            now.transform_vector3(Vec3::X).normalize(),
            now.transform_vector3(Vec3::Y).normalize(),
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

    /// The birth's draw: rand * 2/32767 - 1 as a float.
    fn signed_of(random: &mut Lcg) -> f32 {
        (f64::from(random.raw()) * SIGNED_SCALE - SIGNED_SHIFT) as f32
    }

    /// 0x0053F9C4-0x0053FA58: with a volume, its sample through the node's matrix, the normal turned by its rotation
    /// alone; a volume wins over a place and direction given.
    #[test]
    fn a_volumes_sample_goes_through_the_nodes_matrix_and_its_normal_through_its_turn() {
        // A box of one point, (1, 0, 0), within, its normal as direction along the nearer face: + x (a tie).
        let volume = daolib_sys::SpawnVolume {
            kind: 3,
            within: true,
            normals_as_direction: true,
            box_min: [1.0, 0.0, 0.0],
            box_max: [1.0, 0.0, 0.0],
            ..Default::default()
        };
        let e = emitting(1.0, 0.0, Some(volume.clone()));
        for seed in [1u32, 99, 0x0BAD_F00D] {
            let (n, expected_draws) = {
                let mut r = Lcg(seed);
                let (_, n) = sample_volume(&volume, &mut r);
                r.raw();
                (n, r.0)
            };
            let mut random = Lcg(seed);
            let given = Some((Vec3::splat(9.0), Vec3::Y));
            let (p, v) = born(&e, given, turned_node(), None, Vec3::ZERO, &mut random);
            assert!(
                (p - Vec3::new(3.0, 2.0, 3.0)).length() < 1e-5,
                "(1, 0, 0) scaled by 2 and moved: {p}"
            );
            let turned = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2) * n;
            assert!((v - turned).length() < 1e-5, "{v} against {turned}: turned, not scaled");
            assert_eq!(random.0, expected_draws, "the volume's draws, then the speed's");
        }
    }

    /// 0x0053FA5A-0x0053FA6B: with no volume, the place given and the direction given, whatever the node's matrix.
    #[test]
    fn without_a_volume_the_given_place_and_direction_are_taken() {
        let e = emitting(1.5, 0.0, None);
        let (p, v) = born(
            &e,
            Some((Vec3::new(7.0, 8.0, 9.0), Vec3::X)),
            turned_node(),
            None,
            Vec3::ZERO,
            &mut Lcg(5),
        );
        assert_eq!(p, Vec3::new(7.0, 8.0, 9.0));
        assert_eq!(v, Vec3::X * 1.5);
    }

    /// 0x0053FA72-0x0053FA95: with no volume and no direction given, the node's z column, not normalised (a w of 0 is
    /// divided by as 1, 0x004D4650).
    #[test]
    fn without_a_direction_the_nodes_z_is_taken_unnormalised() {
        let e = emitting(1.5, 0.0, None);
        let (p, v) = born(&e, None, turned_node(), None, Vec3::ZERO, &mut Lcg(5));
        assert_eq!(p, Vec3::new(-5.0, 0.0, 5.0), "the place on the move");
        assert!(
            (v - Vec3::new(0.0, -2.0, 0.0) * 1.5).length() < 1e-5,
            "z turned to -y, twice as long: {v}"
        );
    }

    /// 0x0053FA9C-0x0053FAD5: tracking the target replaces the direction with the way to it normalised, (1, 0, 0) for a
    /// target at the place (`Vector3::Normalized` 0x00451A30), with a volume too.
    #[test]
    fn tracking_a_target_points_at_it_and_a_target_at_the_place_gives_unit_x() {
        let e = emitting(1.0, 0.0, None);
        let place = Vec3::new(1.0, 1.0, 1.0);
        let (_, v) = born(
            &e,
            Some((place, Vec3::Y)),
            Affine3A::IDENTITY,
            Some(Vec3::new(1.0, 1.0, 5.0)),
            Vec3::ZERO,
            &mut Lcg(3),
        );
        assert!((v - Vec3::Z).length() < 1e-6, "{v}");
        let (_, v) = born(
            &e,
            Some((place, Vec3::Y)),
            Affine3A::IDENTITY,
            Some(place),
            Vec3::ZERO,
            &mut Lcg(3),
        );
        assert_eq!(v, Vec3::X);
        // With an empty mesh volume (the origin, no draw) on a moved node: toward the target from the moved place.
        let volume = daolib_sys::SpawnVolume {
            kind: 0,
            ..Default::default()
        };
        let e = emitting(1.0, 0.0, Some(volume));
        let (p, v) = born(
            &e,
            None,
            Affine3A::from_translation(Vec3::new(0.0, 4.0, 0.0)),
            Some(Vec3::ZERO),
            Vec3::ZERO,
            &mut Lcg(3),
        );
        assert_eq!(p, Vec3::new(0.0, 4.0, 0.0));
        assert!((v - Vec3::NEG_Y).length() < 1e-6, "{v}");
    }

    /// 0x0053FADA-0x0053FB92: an X spread other than 0 draws s and turns the direction by s * spread about the node's x; a
    /// spread of 0 draws nothing, a NaN spreads.
    #[test]
    fn the_x_spread_turns_about_the_nodes_x_by_a_draw() {
        let mut e = emitting(1.0, 0.0, None);
        e.1.spawn_spread = Vec2::new(0.5, 0.0);
        for seed in [2u32, 2000, 0x2222_0000] {
            let mut expected = Lcg(seed);
            let a = signed_of(&mut expected) * 0.5;
            expected.raw();
            let mut random = Lcg(seed);
            let (_, v) = born(
                &e,
                Some((Vec3::ZERO, Vec3::Z)),
                Affine3A::IDENTITY,
                None,
                Vec3::ZERO,
                &mut random,
            );
            assert_eq!(random.0, expected.0, "the spread's draw and the speed's");
            let want = Vec3::new(0.0, -a.sin(), a.cos());
            assert!((v - want).length() < 1e-5, "{v} against {want}");
            let exact = paragon_core::angle::rotate_about_axis([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], a);
            assert_eq!(v.to_array(), exact, "by RotateAboutAxis (0x0053DFA0), the speed 1");
        }
    }

    /// 0x0053FADA-0x0053FAEA, 0x0053FB97-0x0053FBA2: a spread of exactly 0 draws nothing and turns nothing; a NaN spreads.
    #[test]
    fn a_zero_spread_draws_nothing_and_a_nan_one_spreads() {
        let mut e = emitting(1.0, 0.0, None);
        let mut random = Lcg(2);
        let (_, v) = born(
            &e,
            Some((Vec3::ZERO, Vec3::Z)),
            Affine3A::IDENTITY,
            None,
            Vec3::ZERO,
            &mut random,
        );
        assert_eq!(v, Vec3::Z, "not turned");
        let mut once = Lcg(2);
        once.raw();
        assert_eq!(random.0, once.0, "the speed's draw alone");
        e.1.spawn_spread = Vec2::new(0.0, -0.0);
        let mut random = Lcg(2);
        born(
            &e,
            Some((Vec3::ZERO, Vec3::Z)),
            Affine3A::IDENTITY,
            None,
            Vec3::ZERO,
            &mut random,
        );
        assert_eq!(random.0, once.0, "a spread of -0 is 0 too");
        e.1.spawn_spread = Vec2::new(f32::NAN, 0.0);
        let mut random = Lcg(2);
        born(
            &e,
            Some((Vec3::ZERO, Vec3::Z)),
            Affine3A::IDENTITY,
            None,
            Vec3::ZERO,
            &mut random,
        );
        once.raw();
        assert_eq!(random.0, once.0, "a NaN spread draws");
    }

    /// 0x0053FB97-0x0053FC48: the Y spread draws after the X and turns what the X left about the node's y.
    #[test]
    fn the_y_spread_turns_after_the_x() {
        let mut e = emitting(1.0, 0.0, None);
        e.1.spawn_spread = Vec2::new(0.4, 0.7);
        for seed in [4u32, 44, 0x4444_4444] {
            let mut expected = Lcg(seed);
            let a = signed_of(&mut expected) * 0.4;
            let b = signed_of(&mut expected) * 0.7;
            expected.raw();
            let mut random = Lcg(seed);
            let (_, v) = born(
                &e,
                Some((Vec3::ZERO, Vec3::Z)),
                Affine3A::IDENTITY,
                None,
                Vec3::ZERO,
                &mut random,
            );
            assert_eq!(random.0, expected.0, "three draws");
            // About y by b of (0, -sin a, cos a).
            let want = Vec3::new(a.cos() * b.sin(), -a.sin(), a.cos() * b.cos());
            assert!((v - want).length() < 1e-5, "{v} against {want}");
        }
        // Only the Y: about the node's y, here a turned node's (its y is +z).
        e.1.spawn_spread = Vec2::new(0.0, 0.7);
        let mut expected = Lcg(9);
        let b = signed_of(&mut expected) * 0.7;
        let (_, v) = born(
            &e,
            Some((Vec3::ZERO, Vec3::X)),
            turned_node(),
            None,
            Vec3::ZERO,
            &mut Lcg(9),
        );
        let want = Vec3::new(b.cos(), b.sin(), 0.0);
        assert!((v - want).length() < 1e-5, "{v} against {want}");
    }

    /// 0x0053FC73-0x0053FC83: a signed draw is rand times the double at 0x00AF7EB8 less 1, as a float: -1 for a draw of 0, 1
    /// for 32767. Seen through a speed of 0 +- 1 along z.
    #[test]
    fn the_births_signed_draw_spans_minus_one_to_one() {
        let e = emitting(0.0, 1.0, None);
        let speed_at = |state: u32| {
            let given = Some((Vec3::ZERO, Vec3::Z));
            born(&e, given, Affine3A::IDENTITY, None, Vec3::ZERO, &mut Lcg(before(state)))
                .1
                .z
        };
        assert_eq!(speed_at(0), -1.0);
        assert_eq!(speed_at(0x7FFF_0000), 1.0);
        assert_eq!(
            speed_at(0x1234_0000),
            (f64::from(0x1234u32) * SIGNED_SCALE - SIGNED_SHIFT) as f32
        );
    }

    /// 0x0053FD0B, 0x0053FD23: the place written out is the first branch's; the target, the spreads, the speed and the
    /// inheritance never move it.
    #[test]
    fn the_place_is_kept_through_the_direction_rules() {
        let mut e = emitting(2.0, 1.0, None);
        e.1.spawn_spread = Vec2::new(0.5, 0.25);
        let place = Vec3::new(-1.0, 4.0, 2.0);
        let (p, _) = born(
            &e,
            Some((place, Vec3::Y)),
            turned_node(),
            Some(Vec3::splat(9.0)),
            Vec3::ONE,
            &mut Lcg(7),
        );
        assert_eq!(p, place);
    }

    /// 0x0053FC4C-0x0053FCB3: the speed is s * range + speed, one draw always, the direction times it.
    #[test]
    fn the_speed_is_a_draw_times_the_range_plus_the_speed() {
        let e = emitting(3.0, 0.5, None);
        for seed in [6u32, 66, 0x6006_6006] {
            let mut expected = Lcg(seed);
            let s = signed_of(&mut expected);
            let speed = (f64::from(s) * 0.5 + 3.0) as f32;
            let mut random = Lcg(seed);
            let (_, v) = born(
                &e,
                Some((Vec3::ZERO, Vec3::new(0.0, 0.6, 0.8))),
                Affine3A::IDENTITY,
                None,
                Vec3::ZERO,
                &mut random,
            );
            assert_eq!(random.0, expected.0);
            assert_eq!(v, Vec3::new(0.0, 0.6, 0.8) * speed);
            assert!((2.5..=3.5).contains(&speed));
        }
        let e = emitting(3.0, 0.0, None);
        let mut random = Lcg(6);
        let (_, v) = born(
            &e,
            Some((Vec3::ZERO, Vec3::Z)),
            Affine3A::IDENTITY,
            None,
            Vec3::ZERO,
            &mut random,
        );
        let mut once = Lcg(6);
        once.raw();
        assert_eq!(random.0, once.0, "a range of 0 still draws");
        assert_eq!(v, Vec3::Z * 3.0);
    }

    /// 0x0053FCB8-0x0053FD11: the inherited move is added to the velocity after the speed; the place is not moved.
    #[test]
    fn the_inherited_velocity_is_added_after_the_speed() {
        let e = emitting(2.0, 0.0, None);
        let given = Some((Vec3::new(1.0, 2.0, 3.0), Vec3::Z));
        let (p, v) = born(
            &e,
            given,
            Affine3A::IDENTITY,
            None,
            Vec3::new(10.0, 0.0, 1.0),
            &mut Lcg(8),
        );
        assert_eq!(p, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(
            v,
            Vec3::new(10.0, 0.0, 3.0),
            "z * 2, plus the move, not scaled by the speed"
        );
        let (q, w) = born(&e, given, Affine3A::IDENTITY, None, Vec3::ZERO, &mut Lcg(8));
        assert_eq!((q, w), (p, Vec3::Z * 2.0));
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

    /// A volume with every shape's fields set, of type `kind`.
    fn any_volume(kind: u8, within: bool, as_direction: bool, invert: bool) -> daolib_sys::SpawnVolume {
        daolib_sys::SpawnVolume {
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
            ..Default::default()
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

    /// SpawnWithinVolume reaches the sampler's `within` (0x00560037-0x00560045): within a cylinder a second draw scales the
    /// radius, so it draws three times, not two, and the point is inside.
    #[test]
    fn spawn_within_volume_reaches_the_samplers_within() {
        let seed = 0x0BAD_F00D;
        let mut on = Lcg(seed);
        let (p, _) = sample_volume(&any_volume(2, true, false, false), &mut on);
        let mut off = Lcg(seed);
        let (q, _) = sample_volume(&any_volume(2, false, false, false), &mut off);
        let mut three = Lcg(seed);
        for _ in 0..3 {
            three.raw();
        }
        let mut two = Lcg(seed);
        two.raw();
        two.raw();
        assert_eq!((on.0, off.0), (three.0, two.0));
        assert!((q.truncate().length() - 2.0).abs() < 1e-4, "on the side: {q}");
        assert!(p.truncate().length() <= 2.0 + 1e-4, "within: {p}");
    }

    /// InvertVolumeNormals reaches the sampler's `invertNormals` (0x0056002A, pushed at 0x00560036): with NormalsAsDirection
    /// the normal is negated and the point and draws kept.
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

    /// NormalsAsDirection reaches the sampler's `normalsAsDirection` (0x0056002F, pushed at 0x00560035): without it every
    /// class's normal is unit z, whatever the invert; with it a sphere's surface normal is its point's direction.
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
        assert!((n - p / 2.0).length() < 1e-5, "{n} against {p}");
    }

    /// The sample comes back as the sampler wrote it, in the volume's space: on an identity node Birth (0x0053F980) is born
    /// at it, along its normal.
    #[test]
    fn the_sample_reaches_birth_untransformed() {
        let volume = any_volume(1, false, true, false);
        let e = emitting(1.0, 0.0, Some(volume.clone()));
        let seed = 0x0F0F_0F0F;
        let (p, n) = sample_volume(&volume, &mut Lcg(seed));
        let (q, v) = born(&e, None, Affine3A::IDENTITY, None, Vec3::ZERO, &mut Lcg(seed));
        assert_eq!(q, p);
        assert!((v - n).length() < 1e-6, "{v} against {n}");
    }

    /// A sprite's birth (0x00552AF0) with no volume, no spread, no aim, on the identity.
    fn spawn(emitter: &Emitter, live: &Live, random: &mut Lcg) -> Particle {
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
            random,
        )
    }

    /// The exe's s for a draw: rand * the double at 0x00AF7EB8 less 1, rounded to a float.
    fn s_of(raw: u32) -> f64 {
        f64::from((f64::from(raw) * SIGNED_SCALE - SIGNED_SHIFT) as f32)
    }

    /// The generator whose next draw is 0 (the state 0): s is exactly -1.
    fn drawing_zero() -> Lcg {
        Lcg(before(0))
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

    /// The inverse is unguarded (`FDIVR` at 0x00552BAB): a Life of 0 is an infinite inverse, a negative one a negative inverse.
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
        assert_eq!(spawn(&emitter, &live, &mut Lcg(seed)).size, size);
    }

    /// FlipbookRandomStartFrame: a fourth draw, rand * the double at 0x00AF7EB0 (0x00552C5A); else 0 and no draw.
    #[test]
    fn the_start_frame_is_a_fourth_draw_only_with_the_flag() {
        let seed = 0x0F0F_0F0F;
        let on = drawn_emitter(true);
        let mut expect = Lcg(seed);
        for _ in 0..3 {
            expect.raw();
        }
        let frame = (f64::from(expect.raw()) * CYLINDER_UNIT_SCALE) as f32;
        assert_eq!(spawn(&on, &Live::of(&on), &mut Lcg(seed)).frame, frame);
        // 32767 is at most 1.
        let top = (32767.0 * CYLINDER_UNIT_SCALE) as f32;
        assert!(top <= 1.0);

        let off = drawn_emitter(false);
        let mut random = Lcg(seed);
        assert_eq!(spawn(&off, &Live::of(&off), &mut random).frame, 0.0);
        // Three spawn draws, Birth's speed, InitOrientation's angle: five, the frame's not among them.
        let mut stepped = Lcg(seed);
        for _ in 0..5 {
            stepped.raw();
        }
        assert_eq!(random.0, stepped.0);
        let mut random = Lcg(seed);
        spawn(&on, &Live::of(&on), &mut random);
        stepped.raw();
        assert_eq!(random.0, stepped.0, "six with the flag");
    }

    /// The spawn's draws come before Birth's (0x00552C75), and InitOrientation's after it (0x00552CDC): the speed is the
    /// draw after the spawn's, the angle the last.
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
            assert_eq!(p.velocity, Vec3::new(0.0, 0.0, speed));
            assert_eq!(p.angle, angle);
        }
    }

    /// InitOrientation (0x0057C520): the angle is s * InitialRotationRange + InitialRotation, s the float rand * the double
    /// at 0x00AF7EB8 less the double at 0x00ADE218, the product and sum rounded once (0x0057C550-0x0057C578); the blueprint's
    /// values, whatever the live ones.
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
            let mut expect = Lcg(seed);
            for _ in 0..4 {
                expect.raw();
            }
            let raw = expect.raw();
            let s = f64::from((f64::from(raw) * SIGNED_SCALE - SIGNED_SHIFT) as f32);
            let angle = (s * f64::from(0.75f32) + f64::from(1.25f32)) as f32;
            assert_eq!(spawn(&emitter, &live, &mut Lcg(seed)).angle, angle, "the fifth draw");
        }
        // A fifth draw of 0 is s = -1: InitialRotation less the range.
        let mut seed = before(0);
        for _ in 0..4 {
            seed = before(seed);
        }
        let mut check = Lcg(seed);
        for _ in 0..4 {
            check.raw();
        }
        assert_eq!(check.raw(), 0);
        assert_eq!(spawn(&emitter, &live, &mut Lcg(seed)).angle, 0.5);
    }

    /// The angle's draw comes before the facing is read (0x0057C52C-0x0057C581): every facing, one above 4 too, draws it.
    #[test]
    fn every_facing_draws_the_angle() {
        let seed = 0x2468_1357;
        let mut stepped = Lcg(seed);
        for _ in 0..5 {
            stepped.raw();
        }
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
            Affine3A::IDENTITY,
            Vec3::X,
            Vec3::Y,
            true,
            None,
            Vec3::ZERO,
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
        assert_eq!(
            joint(&joint_emitter(), None, &mut Lcg(seed)).velocity,
            Vec3::new(0.0, 0.0, speed)
        );
    }

    /// Birth is told no direction is given (`PUSH 0x0` at 0x00584B12): a shape's point is taken, its direction never; the
    /// node's z is.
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

    /// No InitOrientation and no frame draw: no angle, frame or axes, and two draws before Birth's (one, its speed, with no
    /// spread), whatever the initial rotation and FlipbookRandomStartFrame.
    #[test]
    fn a_joint_has_no_angle_frame_or_axes() {
        let mut emitter = joint_emitter();
        emitter.initial_rotation = 1.0;
        emitter.initial_rotation_range = 0.5;
        emitter.flipbook_random_start_frame = true;
        let seed = 0x0F0F_0F0F;
        let mut random = Lcg(seed);
        let p = joint(&emitter, None, &mut random);
        assert_eq!((p.angle, p.frame, p.axes), (0.0, 0.0, (Vec3::ZERO, Vec3::ZERO)));
        let mut stepped = Lcg(seed);
        for _ in 0..3 {
            stepped.raw();
        }
        assert_eq!(random.0, stepped.0);
    }
}
