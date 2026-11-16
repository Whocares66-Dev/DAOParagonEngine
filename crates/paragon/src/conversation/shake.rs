//! A cutscene shake's tables (0x007DA990, [`paragon_core::conversation::cutscene::shake::action_shake`]): the file's noise fields and curves
//! handed to core.

use daolib_sys::CutsceneAction;

use paragon_core::conversation::cutscene::shake::{ShakeNoise, action_shake};

/// A shake's tables as its constructor makes them, one for each of its curves, each curve read at the action's start plus the
/// sample's time.
pub fn tables(x: &CutsceneAction) -> Vec<Vec<f32>> {
    let shake = ShakeNoise {
        seed: x.shake_seed,
        frequency: x.shake_frequency,
        noise_type: x.shake_noise_type,
        correlated: x.shake_correlated,
        roughness: x.shake_roughness,
        ramp_in: x.shake_ramp_in,
        ramp_out: x.shake_ramp_out,
    };
    action_shake(x.start, x.stop, x.curves.len(), &shake, |i, local| {
        x.curves[i].value_at(x.start + local)
    })
}
