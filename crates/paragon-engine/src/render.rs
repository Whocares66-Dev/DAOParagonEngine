//! The renderer: the game's materials and shader families on the vanilla path, its frame effects and grade, shadows,
//! sky, trees, visual effects and the objects' glow.

pub mod arrows;
pub mod cloth;
pub mod display_gamma;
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
pub mod light_halos;
pub mod lights;
pub mod material;
pub(crate) mod material_fade;
pub mod occlusion;
pub mod pillarbox;
pub mod render_path;
pub mod screenshot;
#[cfg(test)]
mod shader_validation;
pub mod shadow;
pub mod sky;
pub mod ssr;
pub mod state;
pub(crate) mod sun_shafts;
pub mod trails;
pub mod trees;
pub mod vfx;
pub mod vignette;

use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;

/// Core rendering subsystems shared by both the live renderer and headless schedule tests:
/// frame effects, vignette, pillarbox, screenshots, directional sun shadows, sky dome,
/// ground/flight arrows, and weapon/spell trails.
pub struct CoreRenderPlugin;

impl Plugin for CoreRenderPlugin {
    fn build(&self, app: &mut App) {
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
    crate::convert::with_mips(picture, TextureFormat::Rgba8Unorm, |_| {})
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
