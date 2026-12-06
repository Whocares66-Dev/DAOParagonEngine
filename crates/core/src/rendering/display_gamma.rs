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

    /// 0x0053ABFC: the loop fills one entry for each byte of a channel, 0x100 of them.
    #[test]
    fn the_ramp_has_an_entry_for_each_byte() {
        assert_eq!(RAMP_LEN, 0x100);
        assert_eq!(apply_brightness_contrast_gamma(2.0).len(), 256);
    }

    /// 0x0053AB62..0x0053ABE8: entry i is 65535 * pow(i / 255, 1 / gamma). With gamma 2, entry 128 is
    /// 65535 * sqrt(128 / 255) = 46431.017; with gamma 1, entry 128 is within one of 257 * 128.
    #[test]
    fn an_entry_is_the_power_of_its_level_scaled_to_65535() {
        assert_eq!(apply_brightness_contrast_gamma(2.0)[128], 46431);
        assert!((32895..=32896).contains(&apply_brightness_contrast_gamma(1.0)[128]));
    }

    /// 0x0053ABF7: the control word's rounding bits are set to chop before the FISTP (0x0053AC0A), so with gamma 2
    /// entry 2, 65535 * sqrt(2 / 255) = 5803.877, is stored as 5803, not 5804.
    #[test]
    fn the_product_is_truncated_not_rounded() {
        assert_eq!(apply_brightness_contrast_gamma(2.0)[2], 5803);
    }

    /// 0x0053ABA1, 0x0053ABAC: the pivot 0.5 is taken off the power and put back, each a float's sum. With gamma 1, the
    /// level of byte 1 is the float 2^-8 + 2^-16 + 2^-24 + 2^-31; less 0.5 its last bit is under a float's reach and is
    /// lost, so the value is 2^-8 + 2^-16 + 2^-24 and its product with 65535, 257 - 2^-16 - 2^-24, is cut to 256.
    /// Without the round trip the product is 257 + 2^-16 - 2^-24 - 2^-31, which is cut to 257.
    #[test]
    fn the_power_goes_through_the_pivot_in_single_precision() {
        assert_eq!(apply_brightness_contrast_gamma(1.0)[1], 256);
    }

    /// pow(0, x) = 0 and pow(1, x) = 1, and the pivot's round trip keeps both: the ends of the ramp are 0 and 65535 for
    /// any gamma the option gives (0.5 to 3).
    #[test]
    fn the_ramp_runs_from_0_to_65535_at_any_gamma() {
        for gamma in [0.5, 0.75, 1.0, 2.0, 3.0] {
            let ramp = apply_brightness_contrast_gamma(gamma);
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

    /// A gamma above 1 brightens the middle of the ramp above the identity, and one below 1 darkens it.
    #[test]
    fn a_gamma_above_one_brightens_and_below_one_darkens() {
        let identity = apply_brightness_contrast_gamma(1.0);
        let bright = apply_brightness_contrast_gamma(2.0);
        let dark = apply_brightness_contrast_gamma(0.5);
        for (i, &entry) in identity.iter().enumerate().take(255).skip(1) {
            assert!(bright[i] > entry, "entry {i}");
            assert!(dark[i] < entry, "entry {i}");
        }
    }

    /// The entries never fall as the byte rises.
    #[test]
    fn the_ramp_never_falls() {
        for gamma in [0.5, 1.0, 1.7, 3.0] {
            let ramp = apply_brightness_contrast_gamma(gamma);
            assert!(ramp.windows(2).all(|pair| pair[0] <= pair[1]), "gamma {gamma}");
        }
    }
}
