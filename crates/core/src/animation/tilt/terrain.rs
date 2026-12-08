//! Target tilt from the ground normals and appearance limits.

use crate::math::angle::degrees_to_radians;
use crate::math::{Quat, Vec3};

/// The limit corpses and sleepers take, degrees (`s_terrainTiltMinLimitDegrees`, the float at 0x00C021D8 that
/// `UpdateTerrainTilt` 0x006A7520 raises both limits to at 0x006A75A9).
pub const LYING: f32 = 60.0;

/// What an appearance's row gives the tilt.
#[derive(Clone, Copy, Debug, Default)]
pub struct Params {
    pub pitch: f32,
    pub roll: f32,
    pub precision: i32,
    pub space: f32,
    pub height: f32,
}

/// The (pitch, roll) a ground normal gives a creature of this orientation vector (the object's +0x130); the roll is
/// `Quaternion::Roll` (0x004EE420, [`Quat::roll`]).
pub fn sample(normal: Vec3, orientation: Vec3) -> (f32, f32) {
    sample_with_heading(normal, heading(orientation))
}

fn heading(orientation: Vec3) -> Quat {
    // The heading's turn about z: the orientation's bearing (`Vector3::ToAngle`, the call at 0x006A761C, degrees) times
    // the double at 0x00AF14C0 (0x006A7629), the radians `Quaternion::FromAxisAngle` takes about `Vector3::UnitZ`.
    Quat::from_axis_angle(Vec3::Z, degrees_to_radians(orientation.to_angle()))
}

fn sample_with_heading(normal: Vec3, heading: Quat) -> (f32, f32) {
    // `Quaternion::FromTo` (0x004EDF80) of `Vector3::UnitZ` and the normal, times that turn (`Multiply`), as
    // `UpdateTerrainTilt` (0x006A7520) builds it.
    let q = Quat::from_to(Vec3::Z, normal) * heading;
    (q.pitch(), q.roll())
}

/// The (pitch, roll) in degrees a creature at `at` of orientation vector `orientation` is to tilt to: its limits
/// (raised to [`LYING`] with a precision of 1 while it lies dying), by the normal `probe` finds under a point (the
/// physics scene's), clamped.
pub fn target(
    probe: impl Fn(Vec3) -> Option<Vec3>,
    p: Params,
    at: Vec3,
    orientation: Vec3,
    limits: (f32, f32),
    precision: i32,
) -> (f32, f32) {
    let (pitch, roll) = match precision {
        0 => probe(at).map_or((0.0, 0.0), |n| sample(n, orientation)),
        1 => {
            // The orientation vector times the personal space (`Vector3::Scale3` of +0x130, 0x006A7520), ahead and
            // behind.
            let forward = orientation.xy() * p.space;
            let lift = at.z + p.height;
            let (ahead, behind) = ((at.xy() + forward).extend(lift), (at.xy() - forward).extend(lift));
            // 0x006A7792 skips the rear GroundHeight call when the front ray misses.
            match probe(ahead).and_then(|a| probe(behind).map(|b| (a, b))) {
                Some((a, b)) => {
                    let heading = heading(orientation);
                    let (pa, ra) = sample_with_heading(a, heading);
                    let (pb, rb) = sample_with_heading(b, heading);
                    ((pa + pb) * 0.5, (ra + rb) * 0.5)
                }
                _ => (0.0, 0.0),
            }
        }
        _ => (0.0, 0.0),
    };
    (clamp_to_limit(pitch, limits.0), clamp_to_limit(roll, limits.1))
}

/// An angle held to ±`limit` as `UpdateTerrainTilt` (0x006A7520) does it, pitch at 0x006A78F4 and roll at 0x006A7953:
/// `v` is the angle where it is above `-limit`, else `-limit`; `limit` where `v` is not below it (a NaN `limit` too),
/// else the angle where it is above `-limit`, else `-limit`. A negative limit gives the limit itself (no panic, as
/// `f32::clamp` would), and a NaN angle gives `-limit`.
pub fn clamp_to_limit(angle: f32, limit: f32) -> f32 {
    let low = -limit;
    let v = if low < angle { angle } else { low };
    // Below the limit: the angle or -limit; not below it, or unordered with it (a NaN limit): the limit (0x006A792A's
    // JP).
    if v < limit { v } else { limit }
}

/// The limits and precision a creature tilts by: its appearance's, or while it lies dying at least [`LYING`] and
/// precision 1.
pub fn limits_of(p: &Params, lying: bool) -> ((f32, f32), i32) {
    if lying {
        ((p.pitch.max(LYING), p.roll.max(LYING)), 1)
    } else {
        ((p.pitch, p.roll), p.precision)
    }
}
