//! Sine ease lookup table and blend progress easing curves for [`super::CameraRig`].

use std::{f64::consts::PI, sync::OnceLock};

/// The sine ease's table size less one: the table has 1001 entries (0x00AF16A8).
pub(super) const TABLE_STEPS: usize = 1000;

static SINE_EASE_TABLE: OnceLock<[f32; TABLE_STEPS + 1]> = OnceLock::new();

/// `Math::SineEaseLookup` (0x004EDF40): the table entry at `trunc(t x 1000)`, clamped to 0..=1000 (a negative t is
/// entry 0, above 1 is entry 1000). The exe's table (0x00AF16A8) is (1 - cos(pi i / 1000)) / 2 to ten decimal places
/// as floats (entry 1 is 0x3625959C): computed so here (half of 1e10 is 5e9), it is the exe's to the bit. The float to
/// int conversion is the exe's (0x004EDF4E `CVTTSS2SI`): a NaN or a value past the int range is the indefinite
/// 0x80000000, a negative index, which is entry 0 (0x004EDF59).
pub fn sine_ease_lookup(t: f32) -> f32 {
    // The double 1000 at 0x00AEBC00.
    let scaled = t * 1000.0;
    let converted = if scaled.is_nan() || !(-2_147_483_648.0..2_147_483_648.0).contains(&scaled) {
        i32::MIN
    } else {
        scaled as i32
    };
    let index = converted.clamp(0, TABLE_STEPS as i32) as usize;
    let table = SINE_EASE_TABLE.get_or_init(|| {
        std::array::from_fn(|i| (((1.0 - (PI * i as f64 / TABLE_STEPS as f64).cos()) * 5e9).round() / 1e10) as f32)
    });
    table[index]
}

/// A blend's progress p (0 to 1) eased by its kind (the three updaters' common switch).
pub fn eased(ease: u32, p: f32) -> f32 {
    match ease {
        1 => sine_ease_lookup(p),
        2 => p * 0.5 + sine_ease_lookup(p) * 0.5,
        3 => {
            let s = sine_ease_lookup(p * 0.5 + 0.5);
            (s - 0.5) + (s - 0.5)
        }
        _ => p,
    }
}
