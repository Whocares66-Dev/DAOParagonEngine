//! Owner-shape and spawn-volume sampling (`SampleSpawnVolume` 0x00560010 and its four shape classes: sphere
//! 0x0053E380, cylinder 0x0053E540, box 0x0053E790, mesh 0x0053F440).

use super::super::blueprint::{ShapeKind, SpawnVolume};
use super::super::sim::{Lcg, WorldShape};
use paragon_math::math::{Quat, Vec3};

/// A point on or in an owner's shape and its normal, as the attachment's sampler draws it (lib-agent-2's emat2 note):
/// on the surface `Physics::GetRandomPointAndNormalInShape`'s (0x0081D190), inside `Physics::GetRandomPointInShape`'s
/// (0x0081CE60), with no normal. Both draw on the emitters' stream; the direction is a draw of the engine's 162-vertex
/// table (GeodesicSphere::GetRandomVertex 0x00A3C9E0, its own generator shared by all samplers), not the emitter's
/// stream.
pub fn sample_shape(shape: &WorldShape, surface: bool, random: &mut Lcg) -> (Vec3, Vec3) {
    use paragon_physics::physics_actor::{
        WorldShape as Inside, get_random_point_and_normal_in_shape, get_random_point_in_shape,
    };
    let inside = match shape.kind {
        ShapeKind::Capsule => Inside::Capsule {
            p0: shape.a,
            p1: shape.b,
            radius: shape.radius,
        },
        ShapeKind::Sphere => Inside::Sphere {
            centre: shape.a,
            radius: shape.radius,
        },
        ShapeKind::Box => Inside::Box {
            centre: shape.a,
            half: shape.half,
            axes: shape.axes,
        },
        ShapeKind::Other => Inside::Other,
    };
    if !surface {
        let p = get_random_point_in_shape(&inside, || random.raw(), paragon_math::geodesic::random_direction);
        return (p, Vec3::ZERO);
    }
    get_random_point_and_normal_in_shape(&inside, || random.raw(), paragon_math::geodesic::random_direction)
}

/// The sphere's yaw span in degrees (the double at 0x00AF2658).
pub(super) const SPHERE_YAW_SPAN: f32 = 360.0;
/// The sphere's pitch span in degrees (the double at 0x00AF7ED8).
pub(super) const SPHERE_PITCH_SPAN: f32 = 180.0;

/// `GraphicsStructures::SpawnVolumeSphere::Sample` (0x0053E380): the radius (+0x4), times a draw u within (crowding the
/// centre); then a yaw of u * 360 and a pitch of u * 180 degrees (crowding the poles), each product rounded to a float,
/// turn unit z (`Quaternion::FromYawPitchRoll` 0x004EE200 with no roll, `RotateVector` 0x004CB6D0,
/// `Vector3::Normalized` 0x00451A30). The point is that unit vector times the radius; the normal is it, its negation
/// when inverted, or unit z without NormalsAsDirection.
pub(super) fn spawn_volume_sphere_sample(
    v: &SpawnVolume,
    random: &mut Lcg,
    as_direction: impl Fn(Vec3) -> Vec3,
) -> (Vec3, Vec3) {
    let mut r = v.radius;
    if v.within {
        r *= random.unit();
    }
    let yaw = random.unit() * SPHERE_YAW_SPAN;
    let pitch = random.unit() * SPHERE_PITCH_SPAN;
    let turn = Quat::from_yaw_pitch_roll(yaw, pitch, 0.0);
    let n = turn.rotate(Vec3::Z).normalized();
    (n * r, as_direction(n))
}

/// The share of the length the height spans each way (the double 0.5 at 0x00AE70F8).
pub(super) const CYLINDER_HALF: f32 = 0.5;

/// `GraphicsStructures::SpawnVolumeCylinder::Sample` (0x0053E540): a height h = (u * 2 - 1) * length (+0x8) * 0.5 along
/// the axis (+0x10, unnormalised, so its length scales the height too); the radius (+0x4), times a second draw within;
/// then unit z x axis, normalised ((1, 0, 0) for an axis along z: `Vector3::Normalized` 0x00451A30), turned about the
/// axis as it is (not normalised: `Quaternion::FromAxisAngle` 0x004CBC40, `RotateVector` 0x004CB6D0) by 2u * pi, and
/// normalised again, is the side's normal n. The point is axis * h + n * r; the normal is n, its negation when
/// inverted, or unit z without NormalsAsDirection.
pub(super) fn spawn_volume_cylinder_sample(
    v: &SpawnVolume,
    random: &mut Lcg,
    as_direction: impl Fn(Vec3) -> Vec3,
) -> (Vec3, Vec3) {
    let axis = Vec3::from_array(v.cylinder_axis);
    let h = random.signed_unit() * v.cylinder_length * CYLINDER_HALF;
    let mut r = v.radius;
    if v.within {
        r *= random.unit();
    }
    let theta = random.unit() * std::f32::consts::TAU;
    let across = Vec3::Z.cross(axis).normalized();
    let turn = Quat::from_axis_angle(axis, theta);
    let n = turn.rotate(across).normalized();
    (axis * h + n * r, as_direction(n))
}

/// `GraphicsStructures::SpawnVolumeBox::Sample` (0x0053E790): three draws place the point between the corners (+0x10
/// min, +0x20 max; min + (max - min) * u, u = rand / 32767 as a float). Five draws always: the fourth picks a face rand
/// % 6 (each alike, whatever its area: -x, +x, -y, +y, -z, +z), and on the surface the point is moved onto it and the
/// normal is its outward unit (`Vector3::UnitX` 0x00451960, `UnitY` 0x004EDE20, `UnitZ` 0x0057C4F0); the invert is
/// ignored there. Within, the fifth picks an axis rand % 3, and the normal is that axis's unit toward its nearer face
/// (+ when max - p <= p - min, or unordered), negated when inverted. Without NormalsAsDirection the normal is unit z.
pub(super) fn spawn_volume_box_sample(v: &SpawnVolume, random: &mut Lcg) -> (Vec3, Vec3) {
    let mut drawn = [0.0f32; 3];
    for ((p, min), max) in drawn.iter_mut().zip(v.box_min).zip(v.box_max) {
        *p = (max - min) * random.unit() + min;
    }
    let (min, max) = (Vec3::from_array(v.box_min), Vec3::from_array(v.box_max));
    let mut p = Vec3::from_array(drawn);
    let face = random.raw() % 6;
    let mut normal = Vec3::Z;
    if !v.within {
        // The jump table at 0x0053E88B (`CMP ECX, 0x4`, `JA` to +z at 0x0053E968).
        normal = match face {
            0 => {
                p.x = min.x;
                -Vec3::X
            }
            1 => {
                p.x = max.x;
                Vec3::X
            }
            // 0x0053E8E2, case 2 of 0x0053E88B
            2 => {
                p.y = min.y;
                -Vec3::Y
            }
            // 0x0053E919, case 3 of 0x0053E88B
            3 => {
                p.y = max.y;
                Vec3::Y
            }
            // 0x0053E934, case 4 of 0x0053E88B
            4 => {
                p.z = min.z;
                -Vec3::Z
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
    let (lo, at, hi, unit) = match pick % 3 {
        0 => (min.x, p.x, max.x, Vec3::X),
        1 => (min.y, p.y, max.y, Vec3::Y),
        _ => (min.z, p.z, max.z, Vec3::Z),
    };
    // + unless max - p is above p - min (0x0053EA0D): a NaN takes +.
    let above = matches!((hi - at).partial_cmp(&(at - lo)), Some(std::cmp::Ordering::Greater));
    let n = if above { -unit } else { unit };
    (p, if v.invert_normals { -n } else { n })
}

/// A point of an emitter's spawn volume and its normal, in the emitter's space, as each shape's
/// sampler draws them (slot 2, called from 0x00560010; lib-agent-2's reading): none of them is
/// uniform over its volume or surface, and the formulas are kept so. u is in [0, 1], s in
/// [-1, 1]; without NormalsAsDirection the normal is (0, 0, 1).
pub(super) fn sample_volume(v: &SpawnVolume, random: &mut Lcg) -> (Vec3, Vec3) {
    let as_direction = |n: Vec3| match (v.normals_as_direction, v.invert_normals) {
        (false, _) => Vec3::Z,
        (true, false) => n,
        (true, true) => -n,
    };
    // The volume's class is the one `ReadSpawnVolume` (0x00590740) made from its type byte, taking 1 off it in turn
    // (`SUB EAX, 0x1` at 0x00590999, 0x005909AA and 0x005909B3, each `JZ` to a class): a sphere, then a cylinder, then
    // a box; any other type is a mesh.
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

/// `GraphicsStructures::SpawnVolumeMesh::Sample` (0x0053F440), the volume's own points (+0x4, count +0x8) and triangles
/// (+0x20..+0x24, three u16 each):
/// - within, with points: two draws pick points i and j, each rand % (count - 1) (the last never picked; one point is a
///   divide fault in the exe, here the surface's path), and a third u = rand / 32767 gives u * p\[i\] + (1 - u) *
///   p\[j\]; the normal is p\[j\] - p\[i\] normalised (`Vector3::Normalized` 0x00451A30, (1, 0, 0) for coincident
///   points);
/// - else, with no triangle, the origin and unit z, with no draw;
/// - else a triangle rand % T, then three draws w1, w2, w3, each scaled by 1 / (w1 + w2 + w3) (that reciprocal a
///   float); the point is the weighed corners, and the normal the weighed vertex normals (+0x10), not normalised.
///
/// Without NormalsAsDirection the normal is unit z; inverted, it is negated.
pub(super) fn spawn_volume_mesh_sample(
    v: &SpawnVolume,
    random: &mut Lcg,
    as_direction: impl Fn(Vec3) -> Vec3,
) -> (Vec3, Vec3) {
    let points = &v.points;
    let n = points.len();
    if v.within && n > 1 {
        let i = (random.raw() as usize) % (n - 1);
        let j = (random.raw() as usize) % (n - 1);
        let t = random.unit();
        let (a, b) = (Vec3::from_array(points[j]), Vec3::from_array(points[i]));
        let direction = (a - b).normalized();
        return (b * t + a * (1.0 - t), as_direction(direction));
    }
    // Whole triples only (the byte span over 6, `IMUL` by 0x2AAAAAAB at 0x0053F5C7).
    let triangles: &[[u16; 3]] = v.indices.as_chunks().0;
    if triangles.is_empty() {
        return (Vec3::ZERO, Vec3::Z);
    }
    let tri = triangles[(random.raw() as usize) % triangles.len()];
    let (r1, r2, r3) = (random.unit(), random.unit(), random.unit());
    // Three zero draws give an infinite reciprocal and NaN weights, as the exe's (0x0053F765-0x0053F781).
    let inverse = 1.0 / (r2 + r1 + r3);
    let (r1, r2, r3) = (r1 * inverse, r2 * inverse, r3 * inverse);
    let [a, b, c] = tri.map(|i| point(v, i));
    // The vertex normals it weighs are the post-load's (0x00561E30, 0x00561F3B-0x0056220A: the normalised sum of the
    // unit normals of the triangles at each vertex, (1, 0, 0) for a degenerate one). Vanilla's mesh volumes all leave
    // NormalsAsDirection off, so skip the three triangle-list scans whenever NormalsAsDirection is false.
    let normal = if v.normals_as_direction {
        let [na, nb, nc] = tri.map(|i| vertex_normal(v, usize::from(i)));
        as_direction(na * r1 + nb * r2 + nc * r3)
    } else {
        Vec3::Z
    };
    (a * r1 + b * r2 + c * r3, normal)
}

/// A mesh volume's point `i`, the origin past its last.
fn point(v: &SpawnVolume, i: u16) -> Vec3 {
    v.points
        .get(usize::from(i))
        .map_or(Vec3::ZERO, |p| Vec3::from_array(*p))
}

/// A mesh volume's vertex normal, as the blueprint's post-load fills them (0x00561E30).
fn vertex_normal(v: &SpawnVolume, vertex: usize) -> Vec3 {
    // Each triangle's normal is made unit by `Vector3::Normalized` (0x00451A30, the call at 0x005620EE), and their sum
    // by it again (0x005621E8): a triangle with no area gives (1, 0, 0), as a vertex with no normal does.
    v.indices
        .as_chunks::<3>()
        .0
        .iter()
        .filter(|t| t.iter().any(|&i| usize::from(i) == vertex))
        .map(|&[a, b, c]| {
            (point(v, b) - point(v, a))
                .cross(point(v, c) - point(v, a))
                .normalized()
        })
        .fold(Vec3::ZERO, |sum, normal| sum + normal)
        .normalized()
}
