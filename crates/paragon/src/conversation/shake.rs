//! A cutscene shake's tables (0x007DA990, [`paragon_core::conversation::cutscene::shake::action_shake`]): the file's noise fields and curves
//! handed to core.

use paragon_core::conversation::cutscene::shake::{ShakeNoise, action_shake};
use paragon_formats::cutscene::{Action, Kind};

/// A shake's tables as its constructor makes them, one for each of its curves, each curve read at the action's start plus the
/// sample's time; none for an action that is no shake. The noise reseeds and draws the CRT stream of `random`, the world's
/// (core's `action_shake`).
pub fn tables(x: &Action, random: &mut paragon_core::random::Randoms) -> Vec<Vec<f32>> {
    let Kind::Shake(s) = &x.kind else {
        return Vec::new();
    };
    let shake = ShakeNoise {
        seed: s.seed,
        frequency: s.frequency,
        noise_type: s.noise,
        correlated: s.correlated,
        roughness: s.roughness,
        ramp_in: s.ramp_in,
        ramp_out: s.ramp_out,
    };
    action_shake(x.start, x.stop, x.curves.len(), &shake, random, |i, local| {
        crate::conversation::cutscene::value_at(&x.curves[i], x.start + local)
    })
}
