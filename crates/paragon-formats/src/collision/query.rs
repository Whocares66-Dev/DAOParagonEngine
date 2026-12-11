//! Overlap and sweep queries over placed shapes and static physics.

use super::geometry::{
    minus, overlaps_capsule_box, overlaps_capsule_capsule, overlaps_capsule_triangle, overlaps_triangle_box,
    sweep_capsule_box, sweep_capsule_capsule, sweep_capsule_triangle,
};
use super::{
    Capsule, Kind, Pick, Point, Pose, Shape, ShapeHit, StaticPhysics, SweepHit, Triangle, TriangleMesh, apply, compose,
    local_pose_of, meets,
};

/// Returns a creature's capsule stood at a place, as the engine makes it for its overlap query (`0x006B1600`).
pub fn creature_capsule(feet: Point, radius: f32, height: f32, centre_above: f32) -> Capsule {
    let centre = feet[2] + centre_above;
    Capsule {
        p0: [feet[0], feet[1], centre - (height * 0.5)],
        p1: [feet[0], feet[1], centre + (height * 0.5)],
        radius,
    }
}

/// Returns a sphere as the overlap and sweep functions take it: a capsule of no length.
pub const fn sphere_at(centre: Point, radius: f32) -> Capsule {
    Capsule {
        p0: centre,
        p1: centre,
        radius,
    }
}

/// Returns the shape the engine sweeps in the camera's queries: a capsule from `from` to `0.1 m` above it.
pub fn swept_capsule(from: Point, radius: f32) -> Capsule {
    Capsule {
        p0: from,
        p1: [from[0], from[1], from[2] + 0.1],
        radius,
    }
}

fn turn(pose: Pose, v: Point) -> Point {
    let m = pose.rotation;
    [
        (m[0] * v[0]) + (m[1] * v[1]) + (m[2] * v[2]),
        (m[3] * v[0]) + (m[4] * v[1]) + (m[5] * v[2]),
        (m[6] * v[0]) + (m[7] * v[1]) + (m[8] * v[2]),
    ]
}

fn unturn(pose: Pose, v: Point) -> Point {
    let mut out = [0.0f32; 3];
    for column in 0..3 {
        out[column] =
            (pose.rotation[column] * v[0]) + (pose.rotation[3 + column] * v[1]) + (pose.rotation[6 + column] * v[2]);
    }
    out
}

fn unapply(pose: Pose, point: Point) -> Point {
    unturn(pose, minus(point, pose.translation))
}

/// Returns whether a capsule shares a point with a triangle mesh placed at `pose`.
pub fn overlaps_mesh(capsule: Capsule, mesh: &TriangleMesh, pose: Pose) -> bool {
    let local = Capsule {
        p0: unapply(pose, capsule.p0),
        p1: unapply(pose, capsule.p1),
        radius: capsule.radius,
    };
    mesh.triangles.iter().any(|&indices| {
        let (i0, i1, i2) = (indices[0] as usize, indices[1] as usize, indices[2] as usize);
        i0 < mesh.points.len()
            && i1 < mesh.points.len()
            && i2 < mesh.points.len()
            && overlaps_capsule_triangle(
                local,
                Triangle {
                    a: mesh.points[i0],
                    b: mesh.points[i1],
                    c: mesh.points[i2],
                },
            )
    })
}

fn mesh_meets_box(mesh: &TriangleMesh, pose: Pose, centre: Point, half_extents: Point) -> bool {
    mesh.triangles.iter().any(|&indices| {
        let (i0, i1, i2) = (indices[0] as usize, indices[1] as usize, indices[2] as usize);
        i0 < mesh.points.len()
            && i1 < mesh.points.len()
            && i2 < mesh.points.len()
            && overlaps_triangle_box(
                Triangle {
                    a: apply(pose, mesh.points[i0]),
                    b: apply(pose, mesh.points[i1]),
                    c: apply(pose, mesh.points[i2]),
                },
                centre,
                half_extents,
            )
    })
}

fn any_shape_met(
    physics: &StaticPhysics,
    capsule: Capsule,
    mask: u32,
    mesh_met: impl Fn(&TriangleMesh, Pose) -> bool,
) -> bool {
    for actor in &physics.actors {
        for shape in &actor.shapes {
            if !meets(shape.groups_mask[0], mask) {
                continue;
            }
            let pose = compose(actor.global_pose, shape.local_pose);
            let met = if shape.kind == Kind::Mesh {
                usize::try_from(shape.mesh)
                    .ok()
                    .and_then(|idx| physics.meshes.get(idx))
                    .is_some_and(|mesh| mesh_met(mesh, pose))
            } else {
                overlaps_shape(capsule, shape.kind, shape.dimensions, shape.radius, shape.height, pose)
            };
            if met {
                return true;
            }
        }
    }
    false
}

/// Returns whether a capsule shares a point with a solid sphere, box or capsule placed by a pose.
///
/// Returns `false` for [`Kind::Mesh`], [`Kind::Convex`], or [`Kind::Unknown`].
pub fn overlaps_shape(capsule: Capsule, kind: Kind, dimensions: Point, radius: f32, height: f32, pose: Pose) -> bool {
    match kind {
        Kind::Sphere => overlaps_capsule_capsule(capsule, sphere_at(pose.translation, radius)),
        Kind::Capsule => overlaps_capsule_capsule(
            capsule,
            Capsule {
                p0: apply(pose, [0.0, -height * 0.5, 0.0]),
                p1: apply(pose, [0.0, height * 0.5, 0.0]),
                radius,
            },
        ),
        Kind::Box => overlaps_capsule_box(
            Capsule {
                p0: unapply(pose, capsule.p0),
                p1: unapply(pose, capsule.p1),
                radius: capsule.radius,
            },
            dimensions,
        ),
        Kind::Unknown | Kind::Convex | Kind::Mesh => false,
    }
}

/// Returns whether a capsule overlaps a level's static shapes that `mask` meets, as `PhysicsScene::OverlapCapsule`
/// (`0x0082EC20`) asks.
///
/// A mesh shape counts only where a triangle touches the capsule and also meets the AABB the engine adds: centred
/// between the caps' centres, half sizes `(radius, radius, p1.z - p0.z)`.
pub fn overlaps_static(physics: &StaticPhysics, capsule: Capsule, mask: u32) -> bool {
    let centre = [
        (capsule.p0[0] + capsule.p1[0]) * 0.5,
        (capsule.p0[1] + capsule.p1[1]) * 0.5,
        (capsule.p0[2] + capsule.p1[2]) * 0.5,
    ];
    let half = [capsule.radius, capsule.radius, capsule.p1[2] - capsule.p0[2]];
    any_shape_met(physics, capsule, mask, |mesh, pose| {
        overlaps_mesh(capsule, mesh, pose) && mesh_meets_box(mesh, pose, centre, half)
    })
}

/// Returns whether a sphere overlaps a level's static shapes that `mask` meets, as `PhysicsScene::OverlapSphere`
/// (`0x0082E980`) asks.
pub fn overlaps_sphere(physics: &StaticPhysics, centre: Point, radius: f32, mask: u32) -> bool {
    let sphere = sphere_at(centre, radius);
    any_shape_met(physics, sphere, mask, |mesh, pose| overlaps_mesh(sphere, mesh, pose))
}

/// Returns whether a capsule overlaps a placeable's shapes that `mask` meets.
pub fn overlaps_placeable(shapes: &[Shape], placed: Pose, capsule: Capsule, mask: u32) -> bool {
    shapes.iter().any(|shape| {
        meets(shape.mask, mask)
            && overlaps_shape(
                capsule,
                shape.kind,
                shape.dimensions,
                shape.radius,
                shape.height,
                compose(placed, local_pose_of(shape)),
            )
    })
}

fn placed_hit(pose: Pose, local: SweepHit) -> SweepHit {
    SweepHit {
        t: local.t,
        point: apply(pose, local.point),
        normal: turn(pose, local.normal),
        starts_inside: local.starts_inside,
    }
}

/// Returns where a capsule moved by `motion` first touches a triangle mesh placed at `pose`.
pub fn sweep_mesh(capsule: Capsule, motion: Point, mesh: &TriangleMesh, pose: Pose) -> Option<SweepHit> {
    let local = Capsule {
        p0: unapply(pose, capsule.p0),
        p1: unapply(pose, capsule.p1),
        radius: capsule.radius,
    };
    let local_motion = unturn(pose, motion);
    let mut earliest: Option<SweepHit> = None;
    for &indices in &mesh.triangles {
        let (i0, i1, i2) = (indices[0] as usize, indices[1] as usize, indices[2] as usize);
        if i0 >= mesh.points.len() || i1 >= mesh.points.len() || i2 >= mesh.points.len() {
            continue;
        }
        let tri = Triangle {
            a: mesh.points[i0],
            b: mesh.points[i1],
            c: mesh.points[i2],
        };
        if let Some(hit) = sweep_capsule_triangle(local, local_motion, tri)
            && earliest.is_none_or(|e| hit.t < e.t)
        {
            earliest = Some(hit);
        }
    }
    earliest.map(|hit| placed_hit(pose, hit))
}

/// Returns where a capsule moved by `motion` first touches a solid sphere, box or capsule placed by a pose.
///
/// Returns `None` for no touch, and for [`Kind::Mesh`], [`Kind::Convex`], or [`Kind::Unknown`].
pub fn sweep_shape(
    capsule: Capsule,
    motion: Point,
    kind: Kind,
    dimensions: Point,
    radius: f32,
    height: f32,
    pose: Pose,
) -> Option<SweepHit> {
    match kind {
        Kind::Sphere => sweep_capsule_capsule(capsule, motion, sphere_at(pose.translation, radius)),
        Kind::Capsule => sweep_capsule_capsule(
            capsule,
            motion,
            Capsule {
                p0: apply(pose, [0.0, -height * 0.5, 0.0]),
                p1: apply(pose, [0.0, height * 0.5, 0.0]),
                radius,
            },
        ),
        Kind::Box => {
            let local = sweep_capsule_box(
                Capsule {
                    p0: unapply(pose, capsule.p0),
                    p1: unapply(pose, capsule.p1),
                    radius: capsule.radius,
                },
                unturn(pose, motion),
                dimensions,
            )?;
            Some(placed_hit(pose, local))
        }
        Kind::Unknown | Kind::Convex | Kind::Mesh => None,
    }
}

/// Returns every shape of a level that `mask` meets and a capsule moved by `motion` touches, each at its first touch,
/// in actor/shape order (unsorted by `t`).
pub fn sweep_all_static(physics: &StaticPhysics, capsule: Capsule, motion: Point, mask: u32) -> Vec<ShapeHit> {
    let mut hits = Vec::new();
    for (a, actor) in physics.actors.iter().enumerate() {
        for (s, shape) in actor.shapes.iter().enumerate() {
            if !meets(shape.groups_mask[0], mask) {
                continue;
            }
            let pose = compose(actor.global_pose, shape.local_pose);
            let hit = if shape.kind == Kind::Mesh {
                usize::try_from(shape.mesh)
                    .ok()
                    .and_then(|idx| physics.meshes.get(idx))
                    .and_then(|mesh| sweep_mesh(capsule, motion, mesh, pose))
            } else {
                sweep_shape(
                    capsule,
                    motion,
                    shape.kind,
                    shape.dimensions,
                    shape.radius,
                    shape.height,
                    pose,
                )
            };
            if let Some(hit) = hit {
                hits.push(ShapeHit {
                    hit,
                    bits0: shape.groups_mask[0],
                    actor: a as i32,
                    room: actor.room,
                    shape: s as i32,
                });
            }
        }
    }
    hits
}

/// Returns every shape of a placeable that `mask` meets and a capsule moved by `motion` touches.
pub fn sweep_all_placeable(
    shapes: &[Shape],
    placed: Pose,
    capsule: Capsule,
    motion: Point,
    mask: u32,
) -> Vec<ShapeHit> {
    let mut hits = Vec::new();
    for (s, shape) in shapes.iter().enumerate() {
        if !meets(shape.mask, mask) {
            continue;
        }
        if let Some(hit) = sweep_shape(
            capsule,
            motion,
            shape.kind,
            shape.dimensions,
            shape.radius,
            shape.height,
            compose(placed, local_pose_of(shape)),
        ) {
            hits.push(ShapeHit {
                hit,
                bits0: shape.mask,
                actor: -1,
                room: -1,
                shape: s as i32,
            });
        }
    }
    hits
}

/// Returns where a sphere of `radius` stands touching the hit picked from a sweep's list: `point + normal * radius`.
///
/// The explore camera's wrapper (`0x006490B0`): on a tie the earlier hit stays. Returns `None` for an empty slice, or
/// if the chosen hit's point or normal has a `NaN`.
pub fn picked_centre(hits: &[ShapeHit], start: Point, radius: f32, pick: Pick) -> Option<Point> {
    let first = hits.first()?;
    let squared = |h: &ShapeHit| -> f32 {
        let mut sum = 0.0f32;
        for axis in 0..3 {
            let d = h.hit.point[axis] - start[axis];
            sum += d * d;
        }
        sum
    };
    let mut chosen = first;
    let mut chosen_distance = squared(chosen);
    for candidate in &hits[1..] {
        let distance = squared(candidate);
        let better = match pick {
            Pick::Nearest => distance < chosen_distance,
            Pick::Farthest => distance > chosen_distance,
        };
        if better {
            chosen = candidate;
            chosen_distance = distance;
        }
    }
    let mut centre = [0.0f32; 3];
    for axis in 0..3 {
        if chosen.hit.point[axis].is_nan() || chosen.hit.normal[axis].is_nan() {
            return None;
        }
        centre[axis] = chosen.hit.point[axis] + (chosen.hit.normal[axis] * radius);
    }
    Some(centre)
}
