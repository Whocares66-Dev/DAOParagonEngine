//! A cutscene shake's tables: the noise ([`paragon_core::cutscene::shake`], 0x00A3C530) times each of the action's three
//! curves at `start + k x 0.01` (0x007DA990, the loop 0x007DAB73..0x007DAC59, the multiply at 0x007DAC45).

use daolib_sys::CutsceneAction;

pub use paragon_core::cutscene::shake::*;

/// A shake's three tables, each the noise multiplied by one of its curves at `start + k x 0.01`; empty where it has fewer than three
/// curves or its noise type is one the engine makes no table of.
pub fn tables(x: &CutsceneAction) -> Vec<Vec<f32>> {
    let duration = x.stop - x.start;
    let Some(base) = noise(
        duration,
        x.shake_seed,
        x.shake_frequency,
        x.shake_noise_type,
        x.shake_correlated,
        x.shake_roughness,
        x.shake_ramp_in,
        x.shake_ramp_out,
    ) else {
        return Vec::new();
    };
    if x.curves.len() < 3 {
        return Vec::new();
    }
    x.curves
        .iter()
        .take(3)
        .map(|curve| {
            base.iter()
                .enumerate()
                .map(|(k, v)| v * curve.value_at(x.start + (k as f64 * DT) as f32))
                .collect()
        })
        .collect()
}
