//! Offscreen figure targets and readback shared by portraits and paperdolls.

use crate::render::material::character::DaoCharacter;
use bevy::camera::RenderTarget;
use bevy::camera::visibility::RenderLayers;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, PipelineCache, TextureDimension, TextureFormat, TextureUsages};
use bevy::render::view::{DebandDither, Tonemapping};
use bevy::window::PrimaryWindow;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Upper clamp for scaling portrait and paperdoll render targets with the game's UI scale factor.
const MAX_FIGURE_SCALE: f64 = 6.0;

/// Scales a base stage-pixel figure target (`base`) to match the game window's physical display density
/// (`ui_scale_factor`), clamped so it never drops below vanilla's `base` size or exceeds [`MAX_FIGURE_SCALE`].
pub(crate) fn scaled_figure_size(base: (u32, u32), ui_scale_factor: f64) -> (u32, u32) {
    let scale = if ui_scale_factor.is_finite() {
        ui_scale_factor.clamp(1.0, MAX_FIGURE_SCALE)
    } else {
        1.0
    };
    (
        ((f64::from(base.0) * scale).round() as u32).max(base.0),
        ((f64::from(base.1) * scale).round() as u32).max(base.1),
    )
}

/// Computes the current UI scale factor from the primary window, pillarbox, and user `UiScale`, matching the exact
/// physical pixel density of the game's Scaleform interface (falling back to `1.0` in headless/test worlds).
#[derive(SystemParam)]
pub(crate) struct DisplayScale<'w, 's> {
    window: Query<'w, 's, &'static Window, With<PrimaryWindow>>,
    render_resolution: Option<Res<'w, crate::render::render_scale::RenderResolution>>,
    pillarbox: Option<Res<'w, crate::render::pillarbox::Pillarbox>>,
    ui_scale: Option<Res<'w, paragon_plugin::gui::UiScale>>,
}

impl DisplayScale<'_, '_> {
    pub(crate) fn factor(&self) -> f64 {
        let Ok(window) = self.window.single() else {
            return 1.0;
        };
        let size = self.render_resolution.as_deref().map_or_else(
            || (window.physical_width(), window.physical_height()),
            |res| res.effective_size(window),
        );
        if size.0 == 0 || size.1 == 0 {
            return 1.0;
        }
        let (_, view) = self
            .pillarbox
            .as_deref()
            .map_or((0, size), |pillarbox| pillarbox.interface(size));
        self.ui_scale.as_deref().copied().unwrap_or_default().factor_for(view)
    }
}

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

/// Counts the figure's meshes (excluding attached VFX effect meshes) and reports whether all have their materials.
pub(crate) fn figure_meshes(
    root: Entity,
    children: &Query<&Children>,
    meshes: &Query<(), (With<Mesh3d>, Without<crate::render::vfx::start::EffectVisualMesh>)>,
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

/// Offscreen sRGB attachment storing the tone-mapped linear HDR render as sRGB bytes.
pub(crate) fn gamma_target(images: &mut Assets<Image>, width: u32, height: u32) -> Handle<Image> {
    let mut image = Image::new_uninit(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        TextureFormat::Rgba8UnormSrgb,
        default(),
    );
    image.texture_descriptor.usage |= TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC;
    images.add(image)
}

/// Camera components paired with [`gamma_target`]. The caller adds `Hdr` for a linear
/// `Rgba16Float` main pass.
pub(crate) fn figure_camera(image: &Handle<Image>, fov: f32, near: f32, far: f32) -> impl Bundle {
    (
        Camera3d::default(),
        RenderTarget::Image(image.clone().into()),
        Tonemapping::SomewhatBoringDisplayTransform,
        DebandDither::Enabled,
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

        assert_eq!(image.texture_descriptor.format, TextureFormat::Rgba8UnormSrgb);
        assert_eq!(*tonemapping, Tonemapping::SomewhatBoringDisplayTransform);
        assert_eq!(*dither, DebandDither::Enabled);
        assert!(
            image
                .texture_descriptor
                .usage
                .contains(TextureUsages::COPY_SRC | TextureUsages::RENDER_ATTACHMENT)
        );
    }

    #[test]
    fn scaled_figure_size_matches_game_ui_scale_and_clamps_bounds() {
        // 720p (scale 0.75) stays at vanilla floor.
        assert_eq!(scaled_figure_size((270, 459), 0.75), (270, 459));
        assert_eq!(scaled_figure_size((146, 146), 0.75), (146, 146));
        // 1440p (1.5x) and 4K (2.25x) scale proportionally to physical display pixels.
        assert_eq!(scaled_figure_size((270, 459), 1.5), (405, 689));
        assert_eq!(scaled_figure_size((146, 146), 1.5), (219, 219));
        assert_eq!(scaled_figure_size((270, 459), 2.25), (608, 1033));
        assert_eq!(scaled_figure_size((146, 146), 2.25), (329, 329));
        // Extreme / non-finite scales clamp safely.
        assert_eq!(scaled_figure_size((270, 459), 12.0), (1620, 2754));
        assert_eq!(scaled_figure_size((146, 146), f64::NAN), (146, 146));
    }
}
