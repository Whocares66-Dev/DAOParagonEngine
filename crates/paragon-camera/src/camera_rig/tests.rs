use super::*;

pub(super) fn kinds_and_keys(rig: &CameraRig) -> Vec<(u32, i32)> {
    rig.behaviours().iter().map(|b| (b.kind, b.key)).collect()
}

/// The position record `SetPosition` (0x006C45F0) filled: (target, start, progress, duration, ease).
pub(super) fn position_record(rig: &CameraRig) -> ([f32; 4], [f32; 4], f32, f32, u32) {
    match rig.find_behaviour(POSITION_BLEND, POSITION_KEY).map(|b| b.data) {
        Some(Data::Position {
            target,
            start,
            progress,
            duration,
            ease,
        }) => (target, start, progress, duration, ease),
        other => panic!("no position blend: {other:?}"),
    }
}

/// The field of view's scalar record (kind 5, key 3) as (from, to, progress, duration, ease), none when it is gone.
pub(super) fn fov_record(rig: &CameraRig) -> Option<(f32, f32, f32, f32, u32)> {
    match rig.find_behaviour(SCALAR_BLEND, FOV_KEY).map(|b| b.data) {
        Some(Data::Scalar {
            from,
            to,
            progress,
            duration,
            ease,
        }) => Some((from, to, progress, duration, ease)),
        None => None,
        other => panic!("not a scalar blend: {other:?}"),
    }
}

mod behaviours;
mod blends;
mod orbit_and_pull_in;
mod setters;
