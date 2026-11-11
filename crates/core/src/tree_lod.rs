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
