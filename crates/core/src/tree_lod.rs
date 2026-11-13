//! The trees' level-of-detail factor: `SpeedTree::SetCameraAndLodFactor` (0x0052E8F0) and the squared factor it keeps
//! (`SpeedTree::s_lodFactorSquared`, 0x00BF73F8), which every tree instance's near and far squared are multiplied by.
//!
//! The exe refreshes the factor only when a camera is applied (`Renderer::ApplyCamera` 0x004597D0 and
//! `ResolveVisibilityAndDraw` 0x00467050 call it with the frame's camera), so it keeps its last value across a frame
//! that applies none, a camera of kind 3 (the exe returns at 0x0052E90D), and while a movie is captured.

use crate::GameMode;

/// What the camera's fov turns into: 60 degrees in radians, the double at 0x00AF70A8.
const SIXTY_DEGREES: f64 = 1.047_196_745_872_497_6;
/// The cap on the fov's multiplier, the double at 0x00AF0C38.
const CAP: f64 = 3.0;

/// The tree level-of-detail state: the squared factor the trees are drawn by and what it is made of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TreeLodFactor {
    /// `s_lodFactorSquared` (0x00BF73F8, 1.0 as the exe starts).
    pub squared: f32,
    /// `g_treeLodFactor` (0x00BF22D8, 1.0 as the exe starts): the graphics detail's, set by `SetGraphicsDetailLevel`
    /// (0x00458EB0).
    pub detail: f32,
    /// The graphics object's slot 0xF8: whether the game renders.
    pub rendering_enabled: bool,
    /// `g_captureMovie` (0x00C31664, zero as the exe starts).
    pub capture_movie: bool,
}

impl Default for TreeLodFactor {
    fn default() -> Self {
        Self {
            squared: 1.0,
            detail: 1.0,
            rendering_enabled: true,
            capture_movie: false,
        }
    }
}

impl TreeLodFactor {
    /// `SetCameraAndLodFactor` (0x0052E8F0) for a camera: `fov` is the vertical angle in radians of the camera the trees
    /// follow (a camera of kind 0, 1 or 2 with a wrapped camera), `None` when no camera was chosen (kind 3, which
    /// returns at 0x0052E90D, a wrapped camera that is null, 0x0052E951, or a kind the exe has no camera for,
    /// 0x0052E94A). `mode` is `GetGameMode` (0x005D5E70): `Invalid` is its -1 for no mode controller.
    ///
    /// Unless a movie is being captured (0x0052E9A3) or no camera was chosen (0x0052E9AB) the squared factor is 1 when
    /// the game is not rendering (0x0052E9C3), else the detail factor squared in explore and combat (0x0052E9DC,
    /// 0x0052E9E1), else the detail factor times min(3, 1 / (fov / 60 degrees)), squared (0x0052EA0E: the cap holds when
    /// 3 is greater than the value or the comparison is unordered, so a zero fov, whose reciprocal is infinite, is 3, 0x0052E9EF).
    pub fn set_camera_and_lod_factor(&mut self, fov: Option<f32>, mode: GameMode) {
        if self.capture_movie {
            return;
        }
        let Some(fov) = fov else {
            return;
        };
        self.squared = if !self.rendering_enabled {
            1.0
        } else if matches!(mode, GameMode::Explore | GameMode::Combat) {
            self.detail * self.detail
        } else {
            let multiplier = 1.0 / (f64::from(fov) / SIXTY_DEGREES);
            let capped = if CAP > multiplier || multiplier.is_nan() {
                multiplier
            } else {
                CAP
            };
            let factor = (capped * f64::from(self.detail)) as f32;
            factor * factor
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn factor(detail: f32) -> TreeLodFactor {
        TreeLodFactor {
            detail,
            ..TreeLodFactor::default()
        }
    }

    /// SpeedTree::SetCameraAndLodFactor 0x0052E8F0, explore and combat (0x0052E9DC game mode 0, 0x0052E9E1 mode 1): the squared factor is the
    /// graphics detail's squared, whatever the camera's fov.
    #[test]
    fn set_camera_and_lod_factor_0x0052e8f0_in_explore_and_combat_is_the_detail_squared() {
        for mode in [GameMode::Explore, GameMode::Combat] {
            let mut lod = factor(1.5);
            lod.set_camera_and_lod_factor(Some(0.2), mode);
            assert_eq!(lod.squared, 2.25);
        }
    }

    /// 0x0052E8F0 in any other mode: min(3, 1 / (fov / 60 degrees)) times the detail, squared. A camera of 60 degrees changes
    /// nothing, 30 degrees doubles the factor, and 10 degrees is held by the cap (0x0052EA0E: the cap is kept when the
    /// reciprocal is not below 3).
    #[test]
    fn set_camera_and_lod_factor_0x0052e8f0_elsewhere_scales_by_the_capped_fov() {
        let mut lod = factor(1.0);
        lod.set_camera_and_lod_factor(Some(60f32.to_radians()), GameMode::Dialog);
        assert!((lod.squared - 1.0).abs() < 1e-5);
        lod.set_camera_and_lod_factor(Some(30f32.to_radians()), GameMode::Cutscene);
        assert!((lod.squared - 4.0).abs() < 1e-4);
        lod.set_camera_and_lod_factor(Some(10f32.to_radians()), GameMode::Cutscene);
        assert!((lod.squared - 9.0).abs() < 1e-4);
        let mut lod = factor(0.5);
        lod.set_camera_and_lod_factor(Some(30f32.to_radians()), GameMode::Gui);
        assert!((lod.squared - 1.0).abs() < 1e-4);
    }

    /// 0x0052E8F0 with a fov of zero: the reciprocal is infinite and the cap of 3 holds (0x0052EA0E, the divide at 0x0052E9EF), where a
    /// fov below zero keeps its negative reciprocal.
    #[test]
    fn set_camera_and_lod_factor_0x0052e8f0_a_zero_fov_takes_the_cap() {
        let mut lod = factor(1.0);
        lod.set_camera_and_lod_factor(Some(0.0), GameMode::Dialog);
        assert_eq!(lod.squared, 9.0);
    }

    /// 0x0052E8F0 with no game mode controller: `GetGameMode` (0x005D5E70) answers -1, which is neither mode 0 (0x0052E9DC)
    /// nor 1 (0x0052E9E1), so the fov's scale applies.
    #[test]
    fn set_camera_and_lod_factor_0x0052e8f0_an_unknown_mode_scales_by_the_fov() {
        let mut lod = factor(1.0);
        lod.set_camera_and_lod_factor(Some(30f32.to_radians()), GameMode::Invalid);
        assert!((lod.squared - 4.0).abs() < 1e-4);
    }

    /// 0x0052E8F0 while the game does not render (the graphics slot 0xF8, 0x0052E9C3): the factor is 1 whatever the detail
    /// or mode.
    #[test]
    fn set_camera_and_lod_factor_0x0052e8f0_without_rendering_is_one() {
        let mut lod = factor(1.5);
        lod.rendering_enabled = false;
        lod.set_camera_and_lod_factor(Some(30f32.to_radians()), GameMode::Cutscene);
        assert_eq!(lod.squared, 1.0);
    }

    /// 0x0052E8F0 keeps the factor it had while a movie is captured (0x0052E9A3), when no camera was chosen (0x0052E9AB: a
    /// camera of kind 3, 0x0052E90D, or kinds 0x0052E92E, 0x0052E93C, 0x0052E94A and a wrapped camera 0x0052E951 that give
    /// none), and refreshes it only when a camera is applied. The trees' SetCamera call (0x0052EA45) is the DLL's.
    #[test]
    fn set_camera_and_lod_factor_0x0052e8f0_keeps_the_last_factor_unless_a_camera_is_applied() {
        let mut lod = factor(1.0);
        lod.set_camera_and_lod_factor(Some(30f32.to_radians()), GameMode::Dialog);
        let held = lod.squared;
        lod.detail = 1.5;
        lod.set_camera_and_lod_factor(None, GameMode::Explore);
        assert_eq!(lod.squared, held);
        lod.capture_movie = true;
        lod.set_camera_and_lod_factor(Some(0.2), GameMode::Explore);
        assert_eq!(lod.squared, held);
        lod.capture_movie = false;
        lod.set_camera_and_lod_factor(Some(0.2), GameMode::Explore);
        assert_eq!(lod.squared, 2.25);
        assert_eq!(TreeLodFactor::default().squared, 1.0);
    }
}
