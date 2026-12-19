//! Frame-to-frame smoothing of the shadow projection.

use paragon_math::math::Vec3;

/// The share of the way a map's bounds move to the frame's each frame (the float at 0x00BF2088).
pub const EASE: f32 = 0.35;

/// How far, squared, the camera may move in a frame before the maps' smoothing starts again (`s_cameraMoveThresholdSq`,
/// 25.0 at 0x00BF20D8: 5 m).
const CAMERA_JUMP_SQUARED: f32 = 25.0;
/// The least cosine of the camera's turn in a frame that keeps the smoothing (`s_cameraTurnThresholdCos`, 0.95 at
/// 0x00BF20DC).
const CAMERA_TURN_COSINE: f32 = 0.95;

/// `Renderer::ShadowMaps::SetCamera` (0x00452960): whether the view's camera, at `now` (its place and forward) after
/// `last`, jumped: moved more than 5 m or turned past the cosine 0.95. Then both partitions are invalidated
/// (`Partition::Invalidate` 0x004517F0), and the next fit takes the frame's bounds whole ([`fit_projection`] with no
/// last bounds) instead of easing in from the old view's. Both compares are ordered: an unordered distance sets C2 and
/// C0 together, which the parity jump at 0x004529F1 (`JNP` after `TEST AH,5`) does not take, and an unordered turn
/// sets C3 and C0, which skips the invalidation at 0x00452A2A. So a NaN place or facing keeps the smoothing.
pub fn camera_jumped(last: (Vec3, Vec3), now: (Vec3, Vec3)) -> bool {
    let (was_at, was_facing) = last;
    let (at, facing) = now;
    at.distance_squared(was_at) > CAMERA_JUMP_SQUARED || facing.dot(was_facing) < CAMERA_TURN_COSINE
}

/// A map's bounds in the sun's frame as last kept (the partition's +0x640 and +0x650), and whether any figure was in
/// them (+0x678).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CasterBounds {
    pub min: Vec3,
    pub max: Vec3,
    pub cast: bool,
}

/// `Renderer::ShadowMaps::Partition::FitProjection` (0x00453240), its bounds: when the last frame had casters (+0x678),
/// min and max move from the last frame's [`EASE`] of the way to this frame's (0x00453266 to 0x004532F5); else they are
/// this frame's as they are. What it returns is kept as the next frame's last (0x640 to 0x66C), its `cast` this frame's
/// (HasCasters 0x004517D0, at 0x0045342B).
pub fn fit_projection(last: Option<&CasterBounds>, now: CasterBounds) -> CasterBounds {
    match last {
        Some(was) if was.cast => CasterBounds {
            min: was.min + (now.min - was.min) * EASE,
            max: was.max + (now.max - was.max) * EASE,
            cast: now.cast,
        },
        _ => now,
    }
}

#[cfg(test)]
mod tests;
