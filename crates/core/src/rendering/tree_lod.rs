//! The trees' level-of-detail factor: `SpeedTree::SetCameraAndLodFactor` (0x0052E8F0) and the squared factor it keeps
//! (`SpeedTree::s_lodFactorSquared`, 0x00BF73F8), which every tree instance's near and far squared are multiplied by.
//!
//! The exe refreshes the factor only when a camera is applied (`Renderer::ApplyCamera` 0x004597D0 and
//! `ResolveVisibilityAndDraw` 0x00467050 call it with the frame's camera), so it keeps its last value across a frame
//! that applies none, a camera of kind 3 (the exe returns at 0x0052E90D), and while a movie is captured.
//!
//! With it, an instance's level-of-detail distances, the parts' alpha reference, the cut trees' alpha, the billboards'
//! light weight and the wind slot's tag (moved from the app's render/trees.rs, #392).

use crate::gui::GameMode;
use crate::math::{Quat, Vec3};

/// `EC::CExteriorChunk::BuildTreeForests` (0x005CBDE0), a tree node's place: where a room's tree node (`at`, `turn`, the
/// node's +0x10 and +0x20) is put in the world by its room's place and turn (the chunk's +0x20 and +0x30). The position
/// is the room's place plus the room's turn of the node's (`Quaternion::RotateVector` 0x004CB6D0 at 0x005CBF50, added at
/// 0x005CBF65) and the orientation the node's turn times the room's (`Quaternion::Multiply` 0x004CB640 at 0x005CBF6E,
/// the node's first, as `Multiply(out, node, room)`), what the instance's `SetPosition` (0x005CBF98) and `SetOrientation`
/// (0x005CBFA4) are given. Neither turn is normalised: the exe takes them as the file gives them.
pub fn build_tree_forests(room_at: Vec3, room_turn: Quat, at: Vec3, turn: Quat) -> (Vec3, Quat) {
    (room_at + room_turn.rotate(at), turn * room_turn)
}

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
    ///
    /// Rounded as the exe rounds it: fov / 60 degrees is stored as a float (0x0052E9F5), its reciprocal, capped, is
    /// stored as a float (0x0052EA16), times the detail factor stored as a float (0x0052EA22), and that squared.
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
            let share = (f64::from(fov) / SIXTY_DEGREES) as f32;
            let multiplier = 1.0 / f64::from(share);
            let capped = (if CAP > multiplier || multiplier.is_nan() {
                multiplier
            } else {
                CAP
            }) as f32;
            let factor = capped * self.detail;
            factor * factor
        };
    }
}

/// The double at 0x00AF6EA8 (255): `GetKindLod` (0x0052CE80) divides a part's GetLodValues alpha by it and the draws
/// (0x0052DE10, 0x00530C20) multiply it back by it to the renderer's alpha reference, a byte.
pub const ALPHA_REF_SCALE: f64 = 255.0;

/// `SpeedTreeModel::DrawLeafInstance` (0x0052DE10; `DrawInstance` 0x00530C20 the same for the branches and fronds): the
/// alpha reference (render state 9) a part is drawn with, from its GetLodValues alpha. `GetKindLod` (0x0052CEA2) stores
/// alpha / 255 as a float; the draw multiplies that by 255 (0x0052DE94) and stores it as an integer with the control
/// word set to truncate (0x0052DEA3 `OR 0xC00`, 0x0052DEB0 `FISTP`).
pub fn draw_leaf_instance_alpha_ref(alpha: f32) -> f32 {
    let stored = (f64::from(alpha) / ALPHA_REF_SCALE) as f32;
    (f64::from(stored) * ALPHA_REF_SCALE).trunc() as f32
}

/// The MeshTag's low 16 bits: the alpha reference or billboard fade, 0 to 1, in 1/65535 (a byte's alpha is whole
/// there: 65535 = 255 x 257).
pub fn lod_tag(value: f32) -> u32 {
    (value.clamp(0.0, 1.0) * 65535.0).round() as u32
}

/// The MeshTag's bits 16 to 21 for an instance's wind: which of the five winds it takes (`k` = the counter 0x00C31868
/// post-incremented, mod 5, in the constructor 0x00531D00 at 0x00531DEE) and the offset g_fWindMatrixOffset (the
/// instance's `rand() % 100`, +0x68, 0x005CBFB7; the matrix is picked by (index + offset) mod 6, so only its remainder
/// is kept).
pub fn wind_tag(k: u32, offset: u32) -> u32 {
    ((k % 5) << 16) | ((offset % 6) << 19)
}

/// MSVC's `rand()` after `srand(seed)`, the `n`th value (1-based): the generator 0x00531E33 seeds with the time.
pub fn msvc_rand(seed: u32, n: u32) -> u32 {
    let mut state = seed;
    let mut value = 0;
    for _ in 0..n {
        state = state.wrapping_mul(214_013).wrapping_add(2_531_011);
        value = (state >> 16) & 0x7fff;
    }
    value
}

/// The offset every instance of an area takes (DAOLib dev/TREES.md 5): each constructor calls `srand(time)` and draws
/// once, and `BuildTreeForests` (0x005CBFB7) draws the next, `% 100`, so it is the second value of the generator seeded
/// by the second, one for all instances made in it.
pub fn wind_offset(seconds: u32) -> u32 {
    msvc_rand(seconds, 2) % 100
}

/// The billboards' light-versus-camera weight, g_vLightDiffuse.w (`UpdateShaderConstants` 0x00530DB0,
/// 0x00530FE1..0x00531077): (1 - (L.x D.x + L.y D.y)) / 2, L the trees' light direction toward the sun and D the
/// camera's direction, both in the game's axes, only x and y used and neither normalised. 0 looking along the horizontal
/// pull toward the sun, 1 looking away. INFERRED (#169): that D is the camera's forward direction (the library's
/// `GetCamera(position, direction)`). The game's L follows the shadow light while the shadow maps update
/// (`ShadowMaps::Update` 0x00453A26); here it is the area's sun, which `LoadTrees` (0x005C8BEB) sets. Rounded as the
/// exe rounds it: L.y D.y + L.x D.x + 0 stored as a float (0x0053105B), plus 1, times [`BILLBOARD_WEIGHT_HALF`] stored as
/// a float (0x0053106F), taken from 1 (0x00531073).
///
/// The rest of `UpdateShaderConstants` and where it is: g_vLeafAngleScalars (0x00531387) is `tree_materials`'
/// `leaf_scalars`; `UpdateAlphaMultiplier` (0x00531231) is [`cut_alpha`]; the light's direction and colour (0x00530DC1)
/// are set once per material from the area's sun. Left: the eye's azimuth (0x00530F8D..0x00530FDB), which
/// dao_tree.wesl's `eye_angles` works out and uses only by its sine and cosine, so the wrap into [0, 2 pi) changes
/// nothing; the irradiance constants (`GetShaderMatrices` 0x00530DE8), there being no light probe for trees; and the
/// constants made of SpeedTreeRT.DLL's data that the baker does not write and dao_tree.wesl's material has no field
/// for: each part's diffuse scale (0x00530DF9..0x00530F4B, 0x00531307..0x00531364), the material ambient and
/// diffuse colours (0x00530E92, 0x00530F03, 0x0053126F..0x00531302), the leaf lighting adjustment (0x00531238) and the
/// billboards' normals, binormals and tangents (0x00531087..0x0053122B), whose place the billboard quad's own frame
/// takes.
pub fn billboard_weight(toward_sun: Vec3, forward: Vec3) -> f32 {
    let dot = (f64::from(toward_sun.y) * f64::from(forward.y) + f64::from(toward_sun.x) * f64::from(forward.x)) as f32;
    let half = ((f64::from(dot) + 1.0) * BILLBOARD_WEIGHT_HALF) as f32;
    1.0 - half
}

/// The double 0.5 at 0x00AE70F8 `UpdateShaderConstants` (0x00531069) halves the billboards' 1 + L.D by.
pub const BILLBOARD_WEIGHT_HALF: f64 = 0.5;

/// The alpha multiplier of a tree with collision objects while the roofs fade (`UpdateAlphaMultiplier` 0x0052CC60:
/// max(cutoff 0x00BF73FC, 0.12 at 0x00AF6E98), for a model whose +0x1BC has bit 0x40000000, 0x0052CC84..0x0052CD3D).
pub fn cut_alpha(cutoff: f32) -> f32 {
    cutoff.max(0.12)
}

/// An instance's size for its levels of detail: the length of half its box times its scale
/// (UpdateBoundingSphere 0x0052E360 stores it at +0x110, which SetLodDistances reads at 0x0052E263; not the
/// .spt's size token, which is 100 for grass whose box is a few metres).
pub fn lod_size(half_extent: Vec3, scale: f32) -> f32 {
    (half_extent * scale).length()
}

/// An instance's near and far, between which its level of detail goes from 1 to 0 (0x0052E260):
/// its size ([`lod_size`]), between 2 and 30, takes near from 15 to 20 m and far from 35 to 120 m,
/// each times its draw distance's factor (near 0x00AF6E50: 1, 1.5, 2, 0.001; far 0x00AF6E60: 1,
/// 1.5, 2, 0.004). The graphics detail's factor is not in them: it is in [`TreeLodFactor`]'s squared factor.
///
/// Rounded as the exe rounds them: the share of the size is stored as a float (0x0052E2D8), and each distance is the
/// share times (most - least) plus the least, worked unrounded and stored as a float (0x0052E2F6, 0x0052E31C), before
/// its factor multiplies it (0x0052E2FC, 0x0052E322). The caller squares them (0x0052E32F, 0x0052E33A) into +0x118 and +0x11C.
pub fn lod_distances(size: f32, draw_distance: i32) -> (f32, f32) {
    let (near_factor, far_factor) = match draw_distance {
        1 => (1.5, 1.5),
        2 => (2.0, 2.0),
        3 => (0.001, 0.004),
        _ => (1.0, 1.0),
    };
    let t = f64::from((size.clamp(2.0, 30.0) - 2.0) / 28.0);
    let lerp = |least: f64, most: f64| (t * (most - least) + least) as f32;
    (
        // Near: between the least 15 and the most 20 (0x00BF73E0, 0x00BF73E4) by the size (0x0052E260), times the draw
        // distance's factor (0x00AF6E50).
        lerp(15.0, 20.0) * near_factor,
        // Far: between 35 and 120 (0x00BF73E8, 0x00BF73EC), times its factor (0x00AF6E60).
        lerp(35.0, 120.0) * far_factor,
    )
}

/// The factor SetCameraAndLodFactor (0x0052E8F0) squares into near² and far² (0x00BF73F8) in the game modes 0 and 1,
/// which SetGraphicsDetailLevel (0x00458EB0) sets by VideoOptions.GraphicsDetailLevel: 0.5, 1, 1.2, 1.5
/// ([`TreeLodFactor::detail`]). Other modes also multiply by min(3, 60° / fov), in the host's `apply_tree_camera`.
pub fn lod_factor(detail: i32) -> f32 {
    match detail.clamp(0, 3) {
        0 => 0.5,
        1 => 1.0,
        2 => 1.2,
        _ => 1.5,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SetGraphicsDetailLevel 0x00458EB0: `g_treeLodFactor` (0x00BF22D8) is 0.5 at level 0 (0x00458FBA), 1 at 1
    /// (0x00458F7B), 1.5 at 3 (0x00458F4E) and 1.2 at the rest (0x00458F1A), for the level the maps were last given, so a
    /// level changed in play gives its factor at once; explore squares it into the trees' factor (0x0052E8F0).
    #[test]
    fn set_graphics_detail_level_0x00458eb0_gives_the_tree_factor_by_the_level() {
        let mut maps = crate::rendering::shadow_maps::ShadowMaps::at_start(&Default::default());
        for (level, want) in [(0, 0.5), (1, 1.0), (2, 1.2), (3, 1.5), (0, 0.5)] {
            maps.set_graphics_detail_level(level);
            assert_eq!(lod_factor(maps.detail()), want, "level {level}");
        }
        let mut lod = factor(lod_factor(0));
        lod.set_camera_and_lod_factor(Some(0.2), GameMode::Explore);
        assert_eq!(lod.squared, 0.25);
    }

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

    /// 0x0052E90D: a camera of kind 3 returns before anything, so the factor keeps its value (the caller passes no fov).
    #[test]
    fn set_camera_and_lod_factor_0x0052e8f0_a_camera_of_kind_3_keeps_the_factor() {
        let mut lod = factor(1.5);
        lod.squared = 0.7;
        lod.set_camera_and_lod_factor(None, GameMode::Explore);
        assert_eq!(lod.squared, 0.7);
    }

    /// 0x0052E951 (a kind-2 camera whose wrapped camera is null returns) and 0x0052E94A, 0x0052E9AB (another kind leaves
    /// the camera null and the factor is skipped): no camera chosen keeps the factor, in any mode and whether rendering.
    #[test]
    fn set_camera_and_lod_factor_0x0052e8f0_no_camera_chosen_keeps_the_factor() {
        for mode in [GameMode::Explore, GameMode::Dialog, GameMode::Invalid] {
            for rendering_enabled in [true, false] {
                let mut lod = TreeLodFactor {
                    squared: 0.3,
                    detail: 1.2,
                    rendering_enabled,
                    capture_movie: false,
                };
                lod.set_camera_and_lod_factor(None, mode);
                assert_eq!(lod.squared, 0.3);
            }
        }
    }

    /// 0x0052E9A3: while a movie is captured the factor keeps its value, whatever the camera, mode, detail or rendering.
    #[test]
    fn set_camera_and_lod_factor_0x0052e8f0_a_captured_movie_keeps_the_factor() {
        for mode in [GameMode::Explore, GameMode::Cutscene] {
            for rendering_enabled in [true, false] {
                let mut lod = TreeLodFactor {
                    squared: 0.3,
                    detail: 1.5,
                    rendering_enabled,
                    capture_movie: true,
                };
                lod.set_camera_and_lod_factor(Some(0.2), mode);
                assert_eq!(lod.squared, 0.3);
            }
        }
    }

    /// 0x0052EA0E: a reciprocal at or past the cap (0x00AF0C38) is the cap; one below it is kept, a negative fov's
    /// negative one too (its square is the detail's); an unordered comparison (a NaN fov) keeps the NaN.
    #[test]
    fn set_camera_and_lod_factor_0x0052e8f0_the_cap_holds_at_3_and_keeps_what_is_below() {
        let mut lod = factor(2.0);
        lod.set_camera_and_lod_factor(Some(10f32.to_radians()), GameMode::Dialog);
        assert_eq!(lod.squared, (CAP as f32 * 2.0) * (CAP as f32 * 2.0));
        lod.set_camera_and_lod_factor(Some(1e-6), GameMode::Dialog);
        assert_eq!(lod.squared, 36.0);
        lod.set_camera_and_lod_factor(Some(-SIXTY_DEGREES as f32), GameMode::Dialog);
        assert!((lod.squared - 4.0).abs() < 1e-5, "{}", lod.squared);
        lod.set_camera_and_lod_factor(Some(f32::NAN), GameMode::Dialog);
        assert!(lod.squared.is_nan());
    }

    /// 0x0052E9EF..0x0052EA38: fov / 60 degrees stored as a float, its reciprocal capped and stored as a float, times the
    /// detail stored as a float, squared as a float.
    #[test]
    fn set_camera_and_lod_factor_0x0052e8f0_rounds_as_the_exe_rounds() {
        for (fov, detail) in [(0.9f32, 1.2f32), (0.7, 0.5), (1.3, 1.5), (0.41, 1.0)] {
            let share = (f64::from(fov) / SIXTY_DEGREES) as f32;
            let capped = (1.0 / f64::from(share)).min(CAP) as f32;
            let product = capped * detail;
            let mut lod = factor(detail);
            lod.set_camera_and_lod_factor(Some(fov), GameMode::Cutscene);
            assert_eq!(lod.squared.to_bits(), (product * product).to_bits(), "fov {fov}");
        }
    }

    /// UpdateBoundingSphere 0x0052E360 (0x0052E42B..0x0052E479): the size is the root of the scaled half box's squares.
    #[test]
    fn update_bounding_sphere_0x0052e360_size_is_the_scaled_half_boxs_length() {
        assert_eq!(lod_size(Vec3::new(3.0, 4.0, 12.0), 1.0), 13.0);
        assert_eq!(lod_size(Vec3::new(3.0, 4.0, 0.0), 1.0), 5.0);
    }

    /// 0x0052E44A, 0x0052E45A..0x0052E46C: the box's height counts as its x and y do.
    #[test]
    fn update_bounding_sphere_0x0052e360_size_counts_the_height() {
        assert_eq!(lod_size(Vec3::new(0.0, 0.0, 5.0), 1.0), 5.0);
        assert_eq!(lod_size(Vec3::new(0.0, 3.0, 4.0), 1.0), 5.0);
        assert_eq!(lod_size(Vec3::new(3.0, 0.0, 4.0), 1.0), 5.0);
    }

    /// 0x0052E42B..0x0052E44A: the instance's scale multiplies each half before the root.
    #[test]
    fn update_bounding_sphere_0x0052e360_size_scales_with_the_instance() {
        let half = Vec3::new(3.0, 4.0, 12.0);
        assert_eq!(lod_size(half, 2.0), 26.0);
        assert_eq!(lod_size(half, 0.5), 6.5);
        assert_eq!(lod_size(half, 0.0), 0.0);
    }

    /// The size at +0x110 is what SetLodDistances (0x0052E260, read at 0x0052E263) takes: a size of 16 is halfway
    /// between 2 and 30, so near and far are halfway between 15 and 20 m and 35 and 120 m; doubled by the scale, 32, it
    /// is past 30 and they are the most. Below 2 they are the least.
    #[test]
    fn update_bounding_sphere_0x0052e360_size_sets_the_lod_distances() {
        let half = Vec3::new(0.0, 0.0, 16.0);
        assert_eq!(lod_distances(lod_size(half, 1.0), 0), (17.5, 77.5));
        assert_eq!(lod_distances(lod_size(half, 2.0), 0), (20.0, 120.0));
        assert_eq!(lod_distances(lod_size(half, 0.1), 0), (15.0, 35.0));
        assert_eq!(lod_distances(lod_size(half, 2.0), 2), (40.0, 240.0));
    }

    /// SetLodDistances 0x0052E260 (0x0052E275..0x0052E2A5): a size at or below 2 is 2, so near and far are the least,
    /// 15 and 35 m, times the draw distance's factors.
    #[test]
    fn set_lod_distances_0x0052e260_a_size_at_or_below_2_is_the_least() {
        for size in [2.0, 1.0, 0.0] {
            assert_eq!(lod_distances(size, 0), (15.0, 35.0));
        }
        assert_eq!(lod_distances(0.5, 1), (22.5, 52.5));
    }

    /// 0x0052E28D..0x0052E2B7: a size at or above 30 is 30, so near and far are the most, 20 and 120 m.
    #[test]
    fn set_lod_distances_0x0052e260_a_size_at_or_above_30_is_the_most() {
        for size in [30.0, 31.0, 1000.0] {
            assert_eq!(lod_distances(size, 0), (20.0, 120.0));
        }
        assert_eq!(lod_distances(50.0, 2), (40.0, 240.0));
    }

    /// 0x0052E2C1..0x0052E31C: between 2 and 30 the share (size - 2) / 28 takes near from 15 to 20 m and far from 35 to
    /// 120 m: a size of 16 is halfway, 9 a quarter of the way.
    #[test]
    fn set_lod_distances_0x0052e260_between_2_and_30_is_linear_in_the_size() {
        assert_eq!(lod_distances(16.0, 0), (17.5, 77.5));
        assert_eq!(lod_distances(9.0, 0), (16.25, 56.25));
    }

    /// The draw distance's factors (near 0x00AF6E50: 1, 1.5, 2, 0.001; far 0x00AF6E60: 1, 1.5, 2, 0.004), indexed by the
    /// byte at +0x116 (0x0052E2C7): at 3 near and far are scaled apart.
    #[test]
    fn set_lod_distances_0x0052e260_the_draw_distance_picks_the_factors() {
        assert_eq!(lod_distances(16.0, 0), (17.5, 77.5));
        assert_eq!(lod_distances(16.0, 1), (17.5 * 1.5, 77.5 * 1.5));
        assert_eq!(lod_distances(16.0, 2), (35.0, 155.0));
        let (near, far) = lod_distances(16.0, 3);
        assert_eq!(near.to_bits(), (17.5f32 * 0.001f32).to_bits());
        assert_eq!(far.to_bits(), (77.5f32 * 0.004f32).to_bits());
    }

    /// 0x0052E2D8: the share stored as a float; 0x0052E2F6, 0x0052E31C: share x (most - least) + least worked unrounded
    /// and stored once as a float; 0x0052E302, 0x0052E328: times the factor, stored as a float.
    #[test]
    fn set_lod_distances_0x0052e260_rounds_as_the_exe_rounds() {
        for size in [2.1f32, 3.3, 7.7, 12.345, 17.9, 23.456_7, 29.99] {
            let t = ((f64::from(size) - 2.0) / 28.0) as f32;
            let near = ((f64::from(t) * (20.0 - 15.0) + 15.0) as f32 * 1.5f32).to_bits();
            let far = ((f64::from(t) * (120.0 - 35.0) + 35.0) as f32 * 1.5f32).to_bits();
            let (n, f) = lod_distances(size, 1);
            assert_eq!((n.to_bits(), f.to_bits()), (near, far), "size {size}");
        }
    }

    /// 0x0052E32F..0x0052E33C: what the instance keeps (+0x118, +0x11C) is near and far each times itself, as floats.
    #[test]
    fn set_lod_distances_0x0052e260_keeps_near_and_far_squared() {
        let (near, far) = lod_distances(16.0, 0);
        assert_eq!((near * near, far * far), (306.25, 6006.25));
        let (near, far) = lod_distances(30.0, 2);
        assert_eq!((near * near, far * far), (1600.0, 57600.0));
    }

    #[test]
    fn cut_alpha_is_the_cutoff_at_least_0_12() {
        assert_eq!(cut_alpha(0.0), 0.12);
        assert_eq!(cut_alpha(0.5), 0.5);
    }

    /// 0x0053103C..0x00531077: 1 - f32((f32(L.y D.y + L.x D.x + 0) + 1) * 0.5), each float store where the exe has one.
    #[test]
    fn the_billboard_weight_is_rounded_as_the_exe_rounds_it() {
        let (l, d) = (Vec3::new(0.3, 0.7, 0.0), Vec3::new(0.11, -0.9, 0.0));
        let dot = (f64::from(l.y) * f64::from(d.y) + f64::from(l.x) * f64::from(d.x)) as f32;
        let half = ((f64::from(dot) + 1.0) * BILLBOARD_WEIGHT_HALF) as f32;
        assert_eq!(billboard_weight(l, d).to_bits(), (1.0 - half).to_bits());
        // A dot so small that 1 + it is 1 as a float: the weight is a half exactly.
        assert_eq!(
            billboard_weight(Vec3::new(1e-9, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0)),
            0.5
        );
    }

    /// 0x0053100D..0x00531024, 0x00531055: the exe copies x and y of both directions with z set to 0 (FLDZ), and adds
    /// 0 x 0 for the z term.
    #[test]
    fn the_billboard_weight_reads_only_x_and_y() {
        let flat = billboard_weight(Vec3::new(0.6, 0.0, 0.0), Vec3::new(0.5, 0.0, 0.0));
        assert_eq!(
            billboard_weight(Vec3::new(0.6, 0.0, 0.8), Vec3::new(0.5, 0.0, -0.9)),
            flat
        );
        // Straight up and straight down: no x or y, a half.
        assert_eq!(
            billboard_weight(Vec3::new(0.0, 0.0, 1.0), Vec3::new(0.0, 0.0, -1.0)),
            0.5
        );
    }

    /// 0x00530FEB, 0x00531028, 0x00531037: the normalised copies are not what the product reads; lengths count.
    #[test]
    fn the_billboard_weight_does_not_normalise() {
        // A light of length 0.5 along x, looked along: 1 - (0.5 + 1) / 2.
        assert_eq!(
            billboard_weight(Vec3::new(0.5, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0)),
            0.25
        );
        // A light with z, whose x and y are short of 1: (0.6, 0) . (1, 0) = 0.6, not 1.
        assert_eq!(
            billboard_weight(Vec3::new(0.6, 0.0, 0.8), Vec3::new(1.0, 0.0, 0.0)),
            1.0 - 0.8
        );
        // Both long: 2 x 2 = 4, 1 - 2.5.
        assert_eq!(
            billboard_weight(Vec3::new(2.0, 0.0, 0.0), Vec3::new(2.0, 0.0, 0.0)),
            -1.5
        );
    }

    /// Looking along the light's horizontal pull: 0, against it: 1, across: a half.
    #[test]
    fn the_billboard_weight_is_0_along_1_against_a_half_across() {
        let sun = Vec3::new(1.0, 0.0, 0.0);
        assert_eq!(billboard_weight(sun, sun), 0.0);
        assert_eq!(billboard_weight(sun, -sun), 1.0);
        assert_eq!(billboard_weight(sun, Vec3::new(0.0, 1.0, 0.0)), 0.5);
        assert_eq!(
            billboard_weight(Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.0, -1.0, 0.0)),
            1.0
        );
    }

    /// MSVC's generator after srand(1): 41, 18467, 6334; the area's offset is its second value mod 100. A byte's alpha
    /// survives the tag's 16 bits whole; the wind's bits sit above them.
    #[test]
    fn wind_tag_offset_and_generator() {
        assert_eq!(msvc_rand(1, 1), 41);
        assert_eq!(msvc_rand(1, 2), 18467);
        assert_eq!(msvc_rand(1, 3), 6334);
        assert_eq!(wind_offset(1), 18467 % 100);
        for byte in 0..=255u32 {
            let tag = lod_tag(byte as f32 / 255.0) | wind_tag(7, 13);
            assert_eq!((tag & 0xffff) as f32 / 65535.0 * 255.0, byte as f32);
            assert_eq!((tag >> 16) & 7, 2); // 7 % 5
            assert_eq!((tag >> 19) & 7, 1); // 13 % 6
        }
    }

    /// SpeedTreeInstance::SpeedTreeInstance 0x00531D00 (0x00531DEE..0x00531E0F): each instance's wind slot (+0x128) is
    /// the counter mod 5 before it is incremented, so instances made in turn take 0, 1, 2, 3, 4, 0, ...; the tag's
    /// offset bits do not touch it.
    #[test]
    fn speed_tree_instance_0x00531d00_takes_the_counter_mod_5_as_its_wind_slot() {
        let slots: Vec<u32> = (0..12u32).map(|counter| (wind_tag(counter, 0) >> 16) & 7).collect();
        assert_eq!(slots, [0, 1, 2, 3, 4, 0, 1, 2, 3, 4, 0, 1]);
        assert_eq!((wind_tag(7, 99) >> 16) & 7, 2);
        assert_eq!((wind_tag(u32::MAX, 0) >> 16) & 7, u32::MAX % 5);
    }

    /// 0x00531E33..0x00531E41: the constructor reseeds with the second and draws once, so BuildTreeForests' rand() % 100
    /// (0x005CBFB7) is the second value of that seed, not the first: srand(1) gives 41 then 18467, so 67, not 41.
    #[test]
    fn speed_tree_instance_0x00531d00_reseeds_so_the_forest_takes_the_seconds_second_draw() {
        assert_eq!(wind_offset(1), 67);
        assert_ne!(wind_offset(1), msvc_rand(1, 1) % 100);
        for seconds in [0u32, 5, 1_234_567, 1_700_000_000] {
            assert_eq!(wind_offset(seconds), msvc_rand(seconds, 2) % 100);
            assert!(wind_offset(seconds) < 100);
        }
    }

    fn near(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-5
    }

    fn near_quat(a: Quat, b: Quat) -> bool {
        a.to_array().iter().zip(b.to_array()).all(|(x, y)| (x - y).abs() < 1e-5)
    }

    /// 0x005CBF50 and 0x005CBF65: the node's place turned by the room's turn, plus the room's place. A quarter turn about Z
    /// takes (1, 0, 0) to (0, 1, 0).
    #[test]
    fn build_tree_forests_0x005cbde0_places_the_node_by_the_rooms_turn_and_place() {
        let s = std::f32::consts::FRAC_1_SQRT_2;
        let (at, _) = build_tree_forests(
            Vec3::new(10.0, 20.0, 30.0),
            Quat::from_xyzw(0.0, 0.0, s, s),
            Vec3::new(1.0, 0.0, 0.0),
            Quat::IDENTITY,
        );
        assert!(near(at, Vec3::new(10.0, 21.0, 30.0)), "{at:?}");
    }

    /// 0x005CBF6E: `Multiply(out, node, room)`, the node's turn times the room's. A quarter turn about Z (the node) times a
    /// quarter turn about X (the room) is (0.5, 0.5, 0.5, 0.5); the room's times the node's would be (0.5, -0.5, 0.5, 0.5).
    #[test]
    fn build_tree_forests_0x005cbde0_orients_the_node_by_its_turn_times_the_rooms() {
        let s = std::f32::consts::FRAC_1_SQRT_2;
        let room = Quat::from_xyzw(s, 0.0, 0.0, s);
        let node = Quat::from_xyzw(0.0, 0.0, s, s);
        let (_, turn) = build_tree_forests(Vec3::ZERO, room, Vec3::ZERO, node);
        assert!(near_quat(turn, Quat::from_xyzw(0.5, 0.5, 0.5, 0.5)), "{turn:?}");
        assert!(!near_quat(turn, Quat::from_xyzw(0.5, -0.5, 0.5, 0.5)));
    }

    /// Neither turn is normalised: a room turn of (0, 0, 1, 1), a quarter turn about Z of squared length 2, takes (1, 0, 0) to
    /// (-1, 2, 0) through RotateVector's matrix (0x004CB6D0), not to (0, 1, 0); a node turn of (0, 0, 1, 1) under the
    /// identity room stays (0, 0, 1, 1).
    #[test]
    fn build_tree_forests_0x005cbde0_takes_the_turns_as_given() {
        let long = Quat::from_xyzw(0.0, 0.0, 1.0, 1.0);
        let (at, _) = build_tree_forests(Vec3::ZERO, long, Vec3::new(1.0, 0.0, 0.0), Quat::IDENTITY);
        assert!(near(at, Vec3::new(-1.0, 2.0, 0.0)), "{at:?}");
        let (_, turn) = build_tree_forests(Vec3::ZERO, Quat::IDENTITY, Vec3::ZERO, long);
        assert!(near_quat(turn, long), "{turn:?}");
    }

    /// With the room at the origin and unturned, the node keeps its own place and turn.
    #[test]
    fn build_tree_forests_0x005cbde0_an_identity_room_leaves_the_node_as_it_is() {
        let at = Vec3::new(3.0, -4.0, 5.0);
        let turn = Quat::from_xyzw(0.1, 0.2, 0.3, 0.9);
        let (placed, turned) = build_tree_forests(Vec3::ZERO, Quat::IDENTITY, at, turn);
        assert!(near(placed, at));
        assert!(near_quat(turned, turn));
    }

    /// 0x005CBFB7: every instance's offset is rand() % 100 drawn right after its constructor reseeded the generator with the
    /// time (0x00531E33), so the second value of the generator seeded by the second: the same for every instance of one second.
    /// MSVC's generator gives 38 then 7719 after srand(0) and 41 then 18467 after srand(1).
    #[test]
    fn build_tree_forests_0x005cbde0_the_wind_offset_is_the_seconds_second_rand_mod_100() {
        assert_eq!(wind_offset(0), 19);
        assert_eq!(wind_offset(1), 67);
        for seconds in [2u32, 1_700_000_000, u32::MAX] {
            assert!(wind_offset(seconds) < 100);
        }
    }
}
