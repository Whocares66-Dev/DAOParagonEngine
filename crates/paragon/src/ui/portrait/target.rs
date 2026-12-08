//! Offscreen figure targets and readback shared by portraits and paperdolls.

use crate::render::frame_space::vanilla_gamma_enabled;
use crate::render::material::character::DaoCharacter;
use bevy::camera::RenderTarget;
use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, PipelineCache, TextureDimension, TextureFormat, TextureUsages};
use bevy::render::view::{DebandDither, Tonemapping};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The engine makes a portrait at once (CCCreature::UpdatePortrait 0x006AE2D0 calls PortraitRenderer::Render 0x007F46E0
/// and returns), so a member is never seen without one. Here the copy is drawn by Bevy, which compiles the pipelines a
/// new view or a new material needs in the background and draws nothing with them meanwhile: the picture is read once
/// the copy has been drawn for `SETTLE` frames and no pipeline has been waiting for `QUIET` frames running (seen at
/// Ostagar: 8 to 10 frames, where a fixed 200 kept a recruit's ring grey for 12 s and more, #166), and after `FRAMES`
/// whatever the pipelines.
const SETTLE: u32 = 8;
const QUIET: u32 = 4;
const FRAMES: u32 = 200;

/// The pipelines the render world has waiting to compile, as its last frame left them.
#[derive(Resource, Clone, Default)]
pub(crate) struct Compiling(Arc<AtomicUsize>);

impl Compiling {
    /// The pipelines waiting to compile as the render world's last frame left them.
    pub(crate) fn waiting(&self) -> usize {
        self.0.load(Ordering::Relaxed)
    }
}

/// Whether a copy dressed `frames` frames ago, the last `quiet` of them with no pipeline waiting, has been drawn
/// ([`SETTLE`], [`QUIET`], [`FRAMES`]).
pub(crate) fn drawn(frames: u32, quiet: u32) -> bool {
    frames >= FRAMES || (frames >= SETTLE && quiet >= QUIET)
}

/// Counts the figure's meshes and reports whether all have their materials.
pub(crate) fn figure_meshes(
    root: Entity,
    children: &Query<&Children>,
    meshes: &Query<(), With<Mesh3d>>,
    materials: &Query<&MeshMaterial3d<DaoCharacter>>,
    standards: &Query<(), With<MeshMaterial3d<StandardMaterial>>>,
) -> (usize, bool) {
    let mut count = 0;
    let mut settled = true;
    for mesh in children.iter_descendants(root).filter(|d| meshes.contains(*d)) {
        count += 1;
        settled &= materials.contains(mesh) || standards.contains(mesh);
    }
    (count, count != 0 && settled)
}

/// The camera's output contains sRGB bytes in either mode. In HDR the final blit encodes the linear,
/// tone-mapped image through the sRGB attachment. Vanilla gamma stores the shader output directly.
pub(crate) fn gamma_target(images: &mut Assets<Image>, width: u32, height: u32) -> Handle<Image> {
    let mut image = Image::new_uninit(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        target_format(vanilla_gamma_enabled()),
        default(),
    );
    image.texture_descriptor.usage |= TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC;
    images.add(image)
}

fn target_format(vanilla_gamma: bool) -> TextureFormat {
    if vanilla_gamma {
        TextureFormat::Rgba8Unorm
    } else {
        TextureFormat::Rgba8UnormSrgb
    }
}

/// Camera components paired with [`gamma_target`]. The caller adds `Hdr` in HDR mode for a linear
/// `Rgba16Float` main pass.
pub(crate) fn figure_camera(image: &Handle<Image>, fov: f32, near: f32, far: f32) -> impl Bundle {
    let (tonemapping, dither) = if vanilla_gamma_enabled() {
        (Tonemapping::None, DebandDither::Disabled)
    } else {
        (Tonemapping::SomewhatBoringDisplayTransform, DebandDither::Enabled)
    };
    (
        Camera3d::default(),
        RenderTarget::Image(image.clone().into()),
        tonemapping,
        dither,
        Projection::Perspective(PerspectiveProjection {
            fov: fov.to_radians(),
            near,
            far,
            ..default()
        }),
    )
}

/// The light from a figure's camera for the materials Bevy lights (the stand-ins), on the camera's layer alone.
pub(crate) fn stand_in_light(layer: usize) -> impl Bundle {
    (
        DirectionalLight {
            illuminance: 22000.0,
            shadow_maps_enabled: false,
            ..default()
        },
        RenderLayers::layer(layer),
    )
}

/// A picture read back from the GPU, its rows padded to the GPU's alignment (256 bytes), cut to `width` pixels a row of
/// `height` rows.
pub(crate) fn unpadded(padded: &[u8], width: u32, height: u32) -> Vec<u8> {
    let stride = (padded.len() / height as usize).max(1);
    let row = width as usize * 4;
    padded
        .chunks(stride)
        .flat_map(|padded_row| padded_row[..row.min(padded_row.len())].iter().copied())
        .collect()
}

pub(super) fn count_compiling(cache: Res<PipelineCache>, compiling: Res<Compiling>) {
    compiling.0.store(cache.waiting_pipelines().count(), Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn figure_output_matches_the_camera_working_space() {
        let mut images = Assets::<Image>::default();
        let target = gamma_target(&mut images, 16, 8);
        let image = images.get(&target).unwrap();
        let mut world = World::new();
        let camera = world.spawn(figure_camera(&target, 45.0, 0.1, 20.0));
        let tonemapping = camera.get::<Tonemapping>().unwrap();
        let dither = camera.get::<DebandDither>().unwrap();

        if vanilla_gamma_enabled() {
            assert_eq!(image.texture_descriptor.format, TextureFormat::Rgba8Unorm);
            assert_eq!(*tonemapping, Tonemapping::None);
            assert_eq!(*dither, DebandDither::Disabled);
        } else {
            assert_eq!(image.texture_descriptor.format, TextureFormat::Rgba8UnormSrgb);
            assert_eq!(*tonemapping, Tonemapping::SomewhatBoringDisplayTransform);
            assert_eq!(*dither, DebandDither::Enabled);
        }
        assert!(
            image
                .texture_descriptor
                .usage
                .contains(TextureUsages::COPY_SRC | TextureUsages::RENDER_ATTACHMENT)
        );
    }
}
