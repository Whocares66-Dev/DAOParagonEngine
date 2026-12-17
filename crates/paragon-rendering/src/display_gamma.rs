//! The display gamma ramp the Gamma option sets (`GraphicsDriver::ApplyBrightnessContrastGamma`, 0x0053AB10): one table
//! of 256 entries for red, green and blue, which the device applies to the whole presented picture.

/// The entries of the ramp, one per byte of a channel (the loop's bound 0x100, 0x0053ABFC).
pub const RAMP_LEN: usize = 256;

/// The top byte of a channel, which a level is a fraction of (the double at 0x00AF6EA8, `FDIV` 0x0053AB7C).
const LEVEL_TOP: f32 = 255.0;

/// The level the contrast slope turns about: taken off the power before the slope and put back after it (the double at
/// 0x00AE70F8, `FSUB` 0x0053ABA1 and `FADDP` 0x0053ABAC).
const PIVOT: f32 = 0.5;

/// The top entry of the ramp, which a value of 1 becomes (the double at 0x00AF7858, `FMUL` 0x0053ABE8).
const RAMP_TOP: f32 = 65535.0;

/// `Graphics::GraphicsDriver::ApplyBrightnessContrastGamma` (0x0053AB10): the ramp for a gamma, entry i being
/// trunc(65535 * ((pow(i / 255, 1 / gamma) - 0.5) + 0.5)), every step in single precision.
///
/// Single precision, because the exe's device is created without D3DCREATE_FPU_PRESERVE (2): its behaviour flags are
/// 0x40, or 0x20 with or without 0x10 (`D3DDriver::ChooseBehaviorFlags`, 0x00865610), and 4 (0x00865A36), handed to
/// `IDirect3D9::CreateDevice` at 0x00865D67, which leaves the x87 rounding each sum, product and quotient to 24 bits;
/// the exe's code never sets the precision back (only the C runtime's start calls `_controlfp`). So 1 / gamma
/// (0x0053AB62), i / 255 (0x0053AB7C), the power less the pivot (0x0053ABA1), the pivot put back (0x0053ABAC) and the
/// product with 65535 (0x0053ABE8) are each a float's, and the power's low bits under the pivot's are lost on the way.
/// The power itself is `_CIpow`'s (0x008E8C50), which takes its SSE2 path in double precision and is stored as a float
/// (0x0053AB93). The product is cut to a whole number, not rounded (the control word's rounding bits set to chop,
/// 0x0053ABF7, `FISTP` 0x0053AC0A).
///
/// Both callers (`EclipseGame::Update` 0x00412F1B and `CClientOptions::OnNotify` 0x005E3BCE) pass brightness 0 and
/// contrast 0, so neither is a parameter here: the slope tan(contrast * pi / 6 + pi / 4) (0x0053AB24 to 0x0053AB52) is
/// the tangent of pi / 4 as a float, which stored as a float is 1.0, and its product (0x0053ABAA) and the brightness
/// added (0x0053ABAE) change nothing. The clamp to [0, 1] (0x0053ABBF to 0x0053ABDD) never bites then: the power of a
/// level in [0, 1] is in [0, 1], and so is it after the pivot's round trip. The loop's unsigned fix-up (0x0053AB76) is
/// for a counter with its top bit set, which one that stops at 0x100 never has.
pub fn apply_brightness_contrast_gamma(gamma: f32) -> [u16; RAMP_LEN] {
    let inverse_gamma = 1.0 / gamma;
    std::array::from_fn(|i| {
        let level = i as f32 / LEVEL_TOP;
        let power = f64::from(level).powf(f64::from(inverse_gamma)) as f32;
        let value = (power - PIVOT) + PIVOT;
        (value * RAMP_TOP) as u16
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// pow(0, x) = 0 and pow(1, x) = 1, and the pivot's round trip keeps both: the ends of the ramp are 0 and 65535 for
    /// any gamma the option gives (0.5 to 3).
    #[test]
    fn the_ramp_runs_from_0_to_65535_at_any_gamma() {
        for gamma in [0.5, 0.75, 1.0, 1.7, 2.0, 3.0] {
            let ramp = apply_brightness_contrast_gamma(gamma);
            assert!(ramp.windows(2).all(|pair| pair[0] <= pair[1]), "gamma {gamma}");
            assert_eq!(ramp[0], 0, "gamma {gamma}");
            assert_eq!(ramp[255], 65535, "gamma {gamma}");
        }
    }

    /// Gamma 1: entry i is 257 * i or one below it, and the display's ramp[i] >> 8 is i: the identity.
    #[test]
    fn gamma_one_shows_each_byte_as_it_is() {
        let ramp = apply_brightness_contrast_gamma(1.0);
        for (i, &entry) in ramp.iter().enumerate() {
            let exact = 257 * i as u32;
            assert!(
                u32::from(entry) == exact || u32::from(entry) + 1 == exact,
                "entry {i}: {entry}"
            );
            assert_eq!(usize::from(entry >> 8), i);
        }
    }
}
