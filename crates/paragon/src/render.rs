//! The renderer: the game's materials and shader families on the vanilla path, its frame effects and grade, shadows,
//! sky, trees, visual effects and the objects' glow.

pub(crate) mod arrows;
pub(crate) mod cloth;
pub(crate) mod display_gamma;
pub(crate) mod distortion_mask;
pub(crate) mod dof;
pub(crate) mod draw_order;
pub(crate) mod dynamic_mesh;
pub(crate) mod frame;
pub(crate) mod frame_draw;
pub(crate) mod frame_space;
pub(crate) mod glow;
pub(crate) mod grade;
pub(crate) mod lights;
pub(crate) mod material;
pub(crate) mod material_fade;
pub(crate) mod pillarbox;
pub(crate) mod render_path;
pub(crate) mod screenshot;
#[cfg(test)]
mod shader_validation;
pub(crate) mod shadow;
pub(crate) mod sky;
pub(crate) mod state;
pub(crate) mod trails;
pub(crate) mod trees;
pub(crate) mod vfx;
pub(crate) mod vignette;

use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;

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
