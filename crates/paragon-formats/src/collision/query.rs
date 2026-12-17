//! Overlap and sweep queries over placed shapes and static physics.

use super::geometry::{
    minus, overlaps_capsule_box, overlaps_capsule_capsule, overlaps_capsule_triangle, sweep_capsule_box,
    sweep_capsule_capsule, sweep_capsule_triangle,
};
use super::{Capsule, Kind, Pick, Point, Pose, SweepHit, Triangle, TriangleMesh, apply};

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

/// `World::SweepCapsuleNearest` (`0x006490B0`): where a sphere of `radius` stands touching the hit picked from a
/// sweep's report, `point + normal * radius`. The first hit is the pick until a later one's distance from `start`
/// (its root taken, as a float) is strictly less (`Pick::Nearest`) or greater (`Pick::Farthest`); `None` for an empty
/// report or where the pick's point or normal has a `NaN` in x, the one component the exe tests.
pub fn picked_centre(hits: &[SweepHit], start: Point, radius: f32, pick: Pick) -> Option<Point> {
    let distance = |h: &SweepHit| {
        let [x, y, z] = std::array::from_fn(|axis| h.point[axis] - start[axis]);
        (y * y + x * x + z * z).sqrt()
    };
    let (first, rest) = hits.split_first()?;
    let (chosen, _) = rest.iter().fold((first, distance(first)), |(best, far), h| {
        let d = distance(h);
        let better = match pick {
            Pick::Nearest => d < far,
            Pick::Farthest => d > far,
        };
        if better { (h, d) } else { (best, far) }
    });
    if chosen.point[0].is_nan() || chosen.normal[0].is_nan() {
        return None;
    }
    Some(std::array::from_fn(|axis| {
        chosen.point[axis] + chosen.normal[axis] * radius
    }))
}
