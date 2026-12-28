//! The renderer: the game's materials and shader families on the vanilla path, its frame effects and grade, shadows,
//! sky, trees, visual effects and the objects' glow.

pub mod arrows;
pub(crate) mod bink_picture;
pub mod cloth;
pub mod display_gamma;
pub(crate) mod distance_blur;
pub(crate) mod distortion_mask;
pub mod dof;
pub(crate) mod draw_order;
pub(crate) mod dynamic_mesh;
pub mod enhancements;
pub mod frame;
pub(crate) mod frame_draw;
pub(crate) mod frame_space;
pub mod glow;
pub mod grade;
pub mod gtao;
pub mod hdr_output;
pub mod lights;
pub(crate) mod mask_lights;
pub mod material;
pub(crate) mod material_fade;
#[cfg(windows)]
mod nrd;
pub mod occlusion;
pub mod pillarbox;
pub mod practical_lights;
pub(crate) mod pre_render;
mod ray_dynamic;
mod ray_scene;
pub mod render_path;
pub mod render_scale;
pub mod screenshot;
#[cfg(test)]
mod shader_validation;
pub mod shadow;
pub mod sky;
pub mod ssr;
pub mod state;
pub(crate) mod sun_glare;
pub(crate) mod sun_shafts;
pub mod super_resolution;
#[cfg(test)]
mod test_gpu;
pub mod trails;
pub mod trees;
pub mod vfx;
pub mod vignette;
pub(crate) mod volumetric_fog;

use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureFormat};

/// Maximum physical viewport width (`1920`) before resolution-adaptive half-res post-processing activates.
pub(crate) const HALF_RES_MAX_WIDTH: u32 = 1920;
/// Maximum physical viewport height (`1080`) before resolution-adaptive half-res post-processing activates.
pub(crate) const HALF_RES_MAX_HEIGHT: u32 = 1080;

/// Returns `true` when the physical viewport exceeds 1080p (`width > 1920 || height > 1080`).
pub(crate) fn should_half_res(size: UVec2) -> bool {
    size.x > HALF_RES_MAX_WIDTH || size.y > HALF_RES_MAX_HEIGHT
}

/// Returns the resolution-adaptive scratch target dimensions for a viewport of `size`:
/// half-resolution (rounded up, at least `1x1`) when [`should_half_res`] is true (`> 1080p`),
/// otherwise full viewport resolution (at least `1x1`).
pub(crate) fn half_res_for_viewport(size: UVec2) -> UVec2 {
    let clamped = size.max(UVec2::ONE);
    if should_half_res(clamped) {
        UVec2::new(clamped.x.div_ceil(2), clamped.y.div_ceil(2))
    } else {
        clamped
    }
}

/// [`Extent3d`] helper returning [`half_res_for_viewport`] for a 2D post-processing render target.
pub(crate) fn post_scratch_extent(size: Extent3d) -> Extent3d {
    let res = half_res_for_viewport(UVec2::new(size.width, size.height));
    Extent3d {
        width: res.x,
        height: res.y,
        depth_or_array_layers: 1,
    }
}

/// Core rendering subsystems shared by both the live renderer and headless schedule tests:
/// frame effects, vignette, pillarbox, screenshots, directional sun shadows, sky dome,
/// ground/flight arrows, and weapon/spell trails.
pub struct CoreRenderPlugin;

impl Plugin for CoreRenderPlugin {
    fn build(&self, app: &mut App) {
        pre_render::register(app);
        render_scale::register(app);
        app.add_plugins(super_resolution::SuperResolutionPlugin);
        frame::register(app);
        vignette::register(app);
        pillarbox::register(app);
        screenshot::register(app);
        shadow::register(app);
        sky::register(app);
        arrows::register(app);
        trails::register(app);
    }
}

/// A picture of the install as the texture drawn: as stored, at its own size, its mips made.
pub(crate) fn stored_image(picture: &paragon_assets::Picture) -> Image {
    crate::convert::with_mips(picture, TextureFormat::Rgba8Unorm, false, |_| {})
}

/// The texture [`stored_image`] makes of the bytes read of `file`; none, said once, where they cannot be read or
/// decoded.
pub(crate) fn stored_texture(
    file: &str,
    read: paragon_assets::Result<Vec<u8>>,
    images: &mut Assets<Image>,
) -> Option<Handle<Image>> {
    match read.and_then(|bytes| paragon_assets::Picture::decode(&bytes, false)) {
        Ok(picture) => Some(images.add(stored_image(&picture))),
        Err(e) => {
            warn!("{file}: {e}");
            None
        }
    }
}

/// The body of the WGSL function `name` in `shader`, from its `fn` to its closing brace at the line's start, for the
/// tests that read what a ported shader does.
#[cfg(test)]
pub(crate) fn shader_fn_body<'a>(shader: &'a str, name: &str) -> &'a str {
    let start = shader.find(&format!("fn {name}(")).expect("the function's entry");
    let end = start + shader[start..].find("\n}").expect("its body's end");
    &shader[start..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_res_gating_activates_only_above_1080p_and_rounds_up_odd_dimensions() {
        // <= 1080p stays 1:1 full resolution.
        for (w, h) in [(0, 0), (1, 1), (1280, 720), (1600, 900), (1920, 1080)] {
            let size = UVec2::new(w, h);
            assert!(!should_half_res(size), "{w}x{h} must stay full-res");
            assert_eq!(half_res_for_viewport(size), size.max(UVec2::ONE));
        }

        // > 1080p on either axis switches to half-res (rounding up odd dimensions).
        for ((w, h), (ew, eh)) in [
            ((1921, 1080), (961, 540)),
            ((1920, 1081), (960, 541)),
            ((1920, 1200), (960, 600)),
            ((2560, 1080), (1280, 540)),
            ((2560, 1440), (1280, 720)),
            ((2561, 1441), (1281, 721)),
            ((3840, 2160), (1920, 1080)),
        ] {
            let size = UVec2::new(w, h);
            assert!(should_half_res(size), "{w}x{h} must enable half-res");
            assert_eq!(half_res_for_viewport(size), UVec2::new(ew, eh));
            let ext = post_scratch_extent(Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            });
            assert_eq!(
                ext,
                Extent3d {
                    width: ew,
                    height: eh,
                    depth_or_array_layers: 1,
                }
            );
        }
    }
}
