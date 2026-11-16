//! The display gamma ramp the Gamma option sets (`GraphicsDriver::ApplyBrightnessContrastGamma`, 0x0053AB10): one table of
//! 256 entries for red, green and blue, which the device applies to the whole presented picture.

/// The entries of the ramp, one per byte of a channel (the loop's bound 0x100, 0x0053ABFC).
pub const RAMP_LEN: usize = 256;

/// `Graphics::GraphicsDriver::ApplyBrightnessContrastGamma` (0x0053AB10): the ramp for a gamma, entry i being
/// trunc(65535 * pow(i / 255, 1 / gamma)).
///
/// Both callers (`EclipseGame::Update` 0x00412EB0 and `CClientOptions::OnNotify` 0x005E3B80) pass brightness 0 and contrast
/// 0, so the exe's tan(contrast * pi / 6 + pi / 4) slope (tan of pi / 4 stored as a float is 1.0) and the brightness offset
/// leave pow(i / 255, 1 / gamma) as it is, and the clamp to [0, 1] never bites. The x87 runs at double precision (MSVC's
/// control word): i / 255, 1 / gamma and the power are each rounded to a float (0x0053AB82, 0x0053AB64, 0x0053AB93), and the
/// product with 65535 is truncated (the control word's rounding bits set to chop, 0x0053ABF7).
pub fn apply_brightness_contrast_gamma(gamma: f32) -> [u16; RAMP_LEN] {
    let inverse_gamma = (1.0 / f64::from(gamma)) as f32;
    std::array::from_fn(|i| {
        let level = (i as f64 / 255.0) as f32;
        let power = f64::from(level).powf(f64::from(inverse_gamma)) as f32;
        (f64::from(power) * 65535.0) as u16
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

    /// 0x0053AB82..0x0053AC0A: entry i is 65535 * pow(i / 255, 1 / gamma), truncated. With gamma 2, entry 128 is
    /// 65535 * sqrt(128 / 255) = 46431.01.
    #[test]
    fn an_entry_is_the_power_of_its_level_scaled_to_65535() {
        assert_eq!(apply_brightness_contrast_gamma(2.0)[128], 46431);
    }

    /// 0x0053ABF7: the control word's rounding bits are set to chop before FISTP, so 65535 * float(1 / 255) = 256.996 is
    /// stored as 256, not 257.
    #[test]
    fn the_product_is_truncated_not_rounded() {
        assert_eq!(apply_brightness_contrast_gamma(1.0)[1], 256);
    }

    /// pow(0, x) = 0 and pow(1, x) = 1: the ends of the ramp are 0 and 65535 for any gamma the option gives (0.5 to 3).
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
        for i in 1..255 {
            assert!(bright[i] > identity[i], "entry {i}");
            assert!(dark[i] < identity[i], "entry {i}");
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
