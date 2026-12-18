use bevy::prelude::*;
pub(crate) use paragon_core::conversation::cutscene::curve::value_at;
use paragon_formats::cutscene::{Action, Kind};

/// An action's curve at a time; 0 for a curve it lacks.
pub(super) fn sample(action: &Action, curve: usize, time: f32) -> f32 {
    action.curves.get(curve).map_or(0.0, |c| value_at(c, time))
}

/// Sample both tracks at elapsed action time for `ApplyGadStep` (0x007D92E0),
/// independent of the animation's speed and start offset.
pub(super) fn travel_at(x: &Action, time: f32) -> (Option<[f32; 3]>, Option<[f32; 4]>) {
    let Kind::PlayAnimation(animation) = &x.kind else {
        return (None, None);
    };
    let local = time - x.start;
    (
        paragon_assets::sample_vector_keys(&animation.gad_positions, local, |k| (k.time, k.position)),
        paragon_assets::sample_rotation_keys(&animation.gad_orientations, local, |k| (k.time, k.orientation)),
    )
}

pub(in super::super) fn quat(q: [f32; 4]) -> Quat {
    let q = Quat::from_array(q);
    if q.length_squared() > 1e-6 {
        q.normalize()
    } else {
        Quat::IDENTITY
    }
}

/// Place a file pose on the stage, with the same zero-quaternion fallback for figures and cameras.
pub(in super::super) fn stage_pose(stage: (Vec3, Quat), position: [f32; 3], orientation: [f32; 4]) -> (Vec3, Quat) {
    (
        stage.0 + stage.1 * Vec3::from_array(position),
        stage.1 * quat(orientation),
    )
}
/// Whether an action is live at a time: within 1e-4 s of its interval.
pub(in super::super) fn live(action: &Action, t: f32) -> bool {
    paragon_core::conversation::cutscene::actor::live(action.start, action.stop, t)
}
