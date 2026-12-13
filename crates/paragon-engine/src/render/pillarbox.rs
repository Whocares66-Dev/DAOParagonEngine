//! The 16:9 pillarbox of conversations and cutscenes: on a window wider than 16:9, entering either mode gives the
//! area's camera and every interface movie a centred 16:9 rectangle, and leaving gives them the whole window back
//! (IGraphicsInternal slots 63 and 64, 0x005273B0 and 0x005274C0, called by GameModeDialog::Enter 0x0068FE4C and Leave
//! 0x0069110D, GameModeCutscene::Enter 0x006929B6 and Leave 0x006924A0). On a narrower window nothing changes: the
//! movies' own bars do that side (cutscene.rs's `Letterbox`).
//!
//! The rectangle is worked out once, on entering. A resize inside the mode gives the camera the whole window and leaves
//! the interface where it was, as slot 17 (0x00527A70) does.
//!
//! The sides are black: the game's clear is the camera's viewport's, and the back buffer around it stays black. A
//! Bevy camera's clear fills its whole target, with the area's colour behind a sky dome (level.rs), so the sides are
//! blacked after the main pass, where the frame effects will read them as the game's read its back buffer.

use crate::render::render_path::PathCamera;
use bevy::camera::{CameraOutputMode, ClearColorConfig, Viewport};
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::camera::ExtractedCamera;
use bevy::render::render_resource::{
    Buffer, BufferDescriptor, BufferUsages, Extent3d, Origin3d, TexelCopyBufferInfo, TexelCopyBufferLayout,
    TextureUsages,
};
use bevy::render::renderer::{RenderContext, RenderDevice, ViewQuery};
use bevy::render::view::ViewTarget;
use bevy::window::PrimaryWindow;
use paragon_core::gui::GameMode;

pub(crate) fn register(app: &mut App) {
    app.init_resource::<Pillarbox>().add_systems(
        Update,
        follow_modes
            .after(crate::frame::WorldPassSet)
            .before(crate::frame::InterfaceUpdateSet),
    );
    if let Some(render) = app.get_sub_app_mut(RenderApp) {
        render.add_systems(
            Core3d,
            black_sides
                .after(Core3dSystems::MainPass)
                .before(Core3dSystems::EarlyPostProcess),
        );
    }
}

/// Where the camera and the interface are drawn (core's `Pillarbox`), as the app's resource.
#[derive(Resource, Default, Debug)]
pub struct Pillarbox(pub paragon_core::app::pillarbox::Pillarbox);

impl std::ops::Deref for Pillarbox {
    type Target = paragon_core::app::pillarbox::Pillarbox;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for Pillarbox {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

fn follow_modes(
    mode: Res<State<paragon_core::gui::GameMode>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    render_resolution: Option<Res<crate::render::render_scale::RenderResolution>>,
    mut cameras: Query<&mut Camera, With<PathCamera>>,
    mut pillarbox: ResMut<Pillarbox>,
) {
    let Ok(window) = windows.single() else { return };
    let in_mode = matches!(*mode.get(), GameMode::Dialog | GameMode::Cutscene);
    let size = render_resolution.as_deref().map_or_else(
        || (window.physical_width(), window.physical_height()),
        |res| res.effective_size(window),
    );
    pillarbox.step(in_mode, size);
    let wanted = pillarbox
        .camera
        .map(|r| (UVec2::new(r.x, 0), UVec2::new(r.width, r.height)));
    for mut camera in &mut cameras {
        if camera.viewport.as_ref().map(|v| (v.physical_position, v.physical_size)) != wanted {
            camera.viewport = wanted.map(|(physical_position, physical_size)| Viewport {
                physical_position,
                physical_size,
                ..default()
            });
            // Bevy's last blit scissors to the viewport and clears the rest of the window with this.
            camera.output_mode = CameraOutputMode::Write {
                blend_state: None,
                clear_color: ClearColorConfig::Custom(Color::BLACK),
            };
        }
    }
}

/// A camera with a viewport: the frame outside it made black, from a buffer of zeros kept for the next frame.
fn black_sides(
    view: ViewQuery<(&ViewTarget, &ExtractedCamera)>,
    device: Res<RenderDevice>,
    mut zeros: Local<Option<Buffer>>,
    mut ctx: RenderContext,
) {
    let (target, camera) = view.into_inner();
    let Some(viewport) = camera.viewport.as_ref() else {
        return;
    };
    let frame = target.main_texture();
    let Some(texel) = frame.format().block_copy_size(None) else {
        return;
    };
    let size = frame.size();
    let (x, width) = (viewport.physical_position.x, viewport.physical_size.x);
    if !frame.usage().contains(TextureUsages::COPY_DST) || x + width > size.width {
        return;
    }
    let row = RenderDevice::align_copy_bytes_per_row((x.max(size.width - x - width) * texel) as usize) as u32;
    let needed = u64::from(row) * u64::from(size.height);
    if zeros.as_ref().is_none_or(|b| b.size() < needed) {
        *zeros = Some(device.create_buffer(&BufferDescriptor {
            label: Some("paragon pillarbox zeros"),
            size: needed,
            usage: BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        }));
    }
    let Some(zeros) = zeros.as_ref() else { return };
    let encoder = ctx.command_encoder();
    for (from, side) in [(0, x), (x + width, size.width - x - width)] {
        if side == 0 {
            continue;
        }
        let mut place = frame.as_image_copy();
        place.origin = Origin3d { x: from, y: 0, z: 0 };
        encoder.copy_buffer_to_texture(
            TexelCopyBufferInfo {
                buffer: zeros,
                layout: TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: None,
                },
            },
            place,
            Extent3d {
                width: side,
                height: size.height,
                depth_or_array_layers: 1,
            },
        );
    }
}

#[test]
fn ultrawide_camera_tracks_dialog_entry_and_exit_at_presentation() {
    use crate::frame::{FrameOrderPlugin, InterfacePhase, WorldPassSet};
    let mut app = App::new();
    paragon_core::world::World::install(app.world_mut());
    app.add_plugins((FrameOrderPlugin, crate::modes::ModesPlugin));
    register(&mut app);
    app.world_mut().spawn((
        PrimaryWindow,
        Window {
            resolution: (2560, 1080).into(),
            ..default()
        },
    ));
    app.world_mut().spawn((Camera::default(), PathCamera));
    app.add_systems(
        Update,
        (|world: &mut World| {
            let mode = match world.resource::<State<GameMode>>().get() {
                GameMode::Dialog => GameMode::Explore,
                _ => GameMode::Dialog,
            };
            crate::modes::enter_for_test(world, mode);
        })
        .in_set(WorldPassSet),
    );
    app.add_systems(
        Update,
        (|state: Res<State<GameMode>>, cameras: Query<&Camera, With<PathCamera>>| {
            let viewport = cameras.single().unwrap().viewport.as_ref();
            let rect = viewport.map(|v| (v.physical_position.x, v.physical_size.x));
            assert_eq!(rect, (*state.get() == GameMode::Dialog).then_some((320, 1920)));
        })
        .in_set(InterfacePhase::Present),
    );
    app.world_mut().run_schedule(Update);
    app.world_mut().run_schedule(Update);
}

#[cfg(test)]
impl Pillarbox {
    pub(crate) fn follow_modes_system() -> std::any::TypeId {
        IntoSystem::into_system(follow_modes).system_type()
    }
}
