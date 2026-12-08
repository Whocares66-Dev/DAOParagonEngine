use bevy::prelude::*;
use paragon_formats::cutscene::{Action, Curve, Kind, Transition};

/// A curve's vertices each with the transition from it to the next, as the sampler and the step take them: (time,
/// value, type, control 1, control 2), none after the last (a Bezier of zero controls, which neither reads).
pub(super) fn keyed(curve: &Curve) -> impl Iterator<Item = (f32, f32, u8, [f32; 2], [f32; 2])> + '_ {
    let none = Transition::default();
    curve.vertices.iter().enumerate().map(move |(k, v)| {
        let t = curve.transitions.get(k).copied().unwrap_or(none);
        (
            v.time,
            v.value,
            t.kind,
            [t.control1.time, t.control1.value],
            [t.control2.time, t.control2.value],
        )
    })
}

/// A curve's value at a time on the cut's clock (`Curve::ValueAt` 0x007D2440): DAOLib's sampler through the shim
/// (`paragon_assets::curve_value_at`, DAOLib #184), the one part of the cut the shim still answers.
pub(crate) fn value_at(curve: &Curve, time: f32) -> f32 {
    let vertices = keyed(curve).map(
        |(time, value, transition, control1, control2)| paragon_assets::CurveVertex {
            time,
            value,
            transition,
            control1,
            control2,
        },
    );
    paragon_assets::curve_value_at(curve.base, vertices, time)
}

/// An action's curve at a time; 0 for a curve it lacks.
pub(super) fn sample(action: &Action, curve: usize, time: f32) -> f32 {
    action.curves.get(curve).map_or(0.0, |c| value_at(c, time))
}

/// How far an animation's travel (its cut's own GAD keys) has taken its actor at a time on the cut's clock: the keys
/// sampled at the time since the action's start (`ApplyGadStep` 0x007D92E0) by DAOLib's samplers through the shim
/// (core's `gad::PositionAt` and `OrientationAt`, the engine's 0x00A38DE0 and 0x00A38D20): the first key before the
/// first, the last after the last. None for no keys, and for an action of another type.
#[derive(Default)]
pub(super) struct GadKeys {
    positions: Vec<[f32; 4]>,
    orientations: Vec<[f32; 5]>,
}

impl GadKeys {
    pub(super) fn sample(&mut self, x: &Action, time: f32) -> (Option<[f32; 3]>, Option<[f32; 4]>) {
        let Kind::PlayAnimation(animation) = &x.kind else {
            return (None, None);
        };
        self.positions.clear();
        self.positions.extend(animation.gad_positions.iter().map(|k| {
            let [px, py, pz] = k.position;
            [k.time, px, py, pz]
        }));
        self.orientations.clear();
        self.orientations.extend(animation.gad_orientations.iter().map(|k| {
            let [qx, qy, qz, qw] = k.orientation;
            [k.time, qx, qy, qz, qw]
        }));
        let local = time - x.start;
        (
            paragon_assets::gad_keys_position_at(&self.positions, local),
            paragon_assets::gad_keys_orientation_at(&self.orientations, local),
        )
    }
}

#[cfg(test)]
pub(super) fn travel_at(x: &Action, time: f32) -> (Option<[f32; 3]>, Option<[f32; 4]>) {
    GadKeys::default().sample(x, time)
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
