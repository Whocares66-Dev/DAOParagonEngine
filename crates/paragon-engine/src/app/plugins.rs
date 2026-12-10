use super::window::{add_window_systems, window_size};
#[cfg(feature = "remote")]
use crate::remote;
use crate::{
    audio, camera, conversation, create_main_window, creature, frame, input, log_json, mods, movement, render, save,
    scripting, ui, world,
};
use bevy::app::PluginGroupBuilder;
use bevy::camera_controller::free_camera::FreeCameraPlugin;
use bevy::prelude::*;
use std::path::PathBuf;

/// PARAGON_GPU: Bevy's render diagnostics, added after the render plugins that they record into.
struct GpuDiagnostics;

impl Plugin for GpuDiagnostics {
    fn build(&self, app: &mut App) {
        if crate::settings::Settings::in_world(app.world()).diagnostics.gpu {
            app.add_plugins(bevy::render::diagnostic::RenderDiagnosticsPlugin);
        }
    }
}

/// The engine's plugins and the window's: Bevy's (its audio and gamepads left out, the log, the renderer on Vulkan, the
/// main window), the diagnostics asked for, Bevy's picking switched off, and the platform's systems over the window.
pub(super) fn add_engine_plugins(app: &mut App) {
    // PARAGON_FPS: the frame rate in the log, once a second; PARAGON_GPU: and each render pass's time on the GPU and
    // the CPU (Bevy's render diagnostics, which need the adapter's timestamp queries; the interface's own passes,
    // Ruffle's, are not among them).
    let settings = crate::settings::Settings::in_world(app.world());
    let options = ui::options::load_from(settings.options_file.as_deref());
    let startup_size = window_size(&options, settings.startup.window_size.as_deref());
    if settings.diagnostics.fps || settings.diagnostics.gpu {
        app.add_plugins((
            bevy::diagnostic::FrameTimeDiagnosticsPlugin::default(),
            bevy::diagnostic::LogDiagnosticsPlugin::default(),
        ));
    }
    app.add_plugins(
        DefaultPlugins
            .build()
            // audio_device.rs plays in its place and survives the output going (#221).
            .disable::<bevy::audio::AudioPlugin>()
            // The game's devices are the keyboard and the mouse (`RawInputWin32::Poll` 0x008804F0): no gamepad is
            // polled.
            .disable::<bevy::gilrs::GilrsPlugin>()
            .set(bevy::log::LogPlugin {
                // PARAGON_LOG_JSON=<file>: the log as JSON lines too, whole, for paragon/log (#86).
                custom_layer: log_json::layer,
                ..default()
            })
            // Vulkan, the backend wgpu has picked on Windows in every run (issue #93: all 876 logs kept), unless
            // WGPU_BACKEND names another. Bevy's default asks for every backend, and wgpu then makes a D3D12 device on
            // each adapter and an OpenGL context to compare them before taking Vulkan's: 0.4 s on a quiet machine, 4 to
            // 6 s when other games hold the GPU, which made the start 10 to 12 s in place of 5 to 6.
            .set(bevy::render::RenderPlugin {
                render_creation: bevy::render::settings::WgpuSettings {
                    backends: Some(bevy::render::settings::Backends::from_env().unwrap_or(
                        if cfg!(target_os = "macos") {
                            bevy::render::settings::Backends::METAL
                        } else {
                            bevy::render::settings::Backends::VULKAN
                        },
                    )),
                    // TEXADD_BORDER, which the game's states name (Sky.sta's smpCelestialBody, the shadow maps'): the
                    // pictures' samplers take it from their pass (render/state.rs's Sampler).
                    features: bevy::render::settings::WgpuFeatures::ADDRESS_MODE_CLAMP_TO_BORDER,
                    ..default()
                }
                .into(),
                ..default()
            })
            .set(WindowPlugin {
                primary_window: Some(create_main_window(startup_size, options.vsync())),
                ..default()
            }),
    )
    .add_plugins(GpuDiagnostics)
    // Bevy's picking (input.rs says why the cursor's pick is not one of its backends) is left with nothing to do: no
    // pointer input, no hover map, and the interface's nodes asked only under a marker no camera carries.
    .insert_resource(bevy::picking::PickingSettings {
        is_enabled: false,
        ..default()
    })
    .insert_resource(bevy::picking::input::PointerInputSettings {
        is_mouse_enabled: false,
        is_touch_enabled: false,
    })
    .insert_resource(bevy::ui::picking_backend::UiPickingSettings { require_markers: true });
    add_window_systems(app, &options, startup_size);
}

/// Core frame orchestration, mod host, scripting runtime, and save system.
pub(crate) struct ScriptingPlugins;

impl PluginGroup for ScriptingPlugins {
    fn build(self) -> PluginGroupBuilder {
        PluginGroupBuilder::start::<Self>()
            .add(mods::ModsHostPlugin)
            .add(scripting::ScriptPlugin)
            .add(save::saving::SavingPlugin)
            .add(frame::FrameOrderPlugin)
    }
}

/// Area transitions, triggers/interaction, doors, room visibility, and room animations.
pub(crate) struct WorldPlugins;

impl PluginGroup for WorldPlugins {
    fn build(self) -> PluginGroupBuilder {
        PluginGroupBuilder::start::<Self>()
            .add(world::transition::TransitionPlugin)
            .add(world::interact::InteractPlugin)
            .add(world::doors::DoorsPlugin)
            .add(world::rooms::RoomsPlugin)
            .add(world::room_anim::RoomAnimationPlugin)
    }
}

/// Creature locomotion and party follow.
pub(crate) struct MovementPlugins;

impl PluginGroup for MovementPlugins {
    fn build(self) -> PluginGroupBuilder {
        PluginGroupBuilder::start::<Self>()
            .add(movement::walk::WalkPlugin)
            .add(movement::follow::FollowPlugin)
    }
}

/// Creature animation, look-at, LOD, root motion, gore, face, tilt, clipset, and pose gating.
pub(crate) struct CreaturePlugins;

impl PluginGroup for CreaturePlugins {
    fn build(self) -> PluginGroupBuilder {
        PluginGroupBuilder::start::<Self>()
            .add(creature::lookat::LookAtPlugin)
            .add(creature::model_lod::ModelLodPlugin)
            .add(creature::clip_events::ClipEventsPlugin)
            .add(creature::root_motion::RootMotionPlugin)
            .add(creature::gore::GorePlugin)
            .add(creature::face::FacePlugin)
            .add(creature::tilt::TiltPlugin)
            .add(creature::clipset::ClipSetPlugin)
            .add(creature::pose_gate::PoseGatePlugin)
    }
}

/// Dialogue and cutscene playback.
pub(crate) struct ConversationPlugins;

impl PluginGroup for ConversationPlugins {
    fn build(self) -> PluginGroupBuilder {
        PluginGroupBuilder::start::<Self>()
            .add(conversation::dialogue::DialoguePlugin)
            .add(conversation::cutscene::CutscenePlugin)
    }
}

/// Camera controllers, camera fade, and keyboard/mouse input.
pub(crate) struct InputCameraPlugins;

impl PluginGroup for InputCameraPlugins {
    fn build(self) -> PluginGroupBuilder {
        PluginGroupBuilder::start::<Self>()
            .add(FreeCameraPlugin)
            .add(camera::GameCameraPlugin)
            .add(input::controls::ControlsPlugin)
            .add(input::InputPlugin)
            .add(input::cursor::CursorPlugin)
            .add(input::aim::AimPlugin)
            .add(camera::CameraFadePlugin)
    }
}

/// Audio output device, dialogue voice playback, and FMOD-style game sound mixer.
pub(crate) struct AudioPlugins {
    game_dir: PathBuf,
}

impl AudioPlugins {
    pub(crate) fn new(game_dir: PathBuf) -> Self {
        Self { game_dir }
    }
}

impl PluginGroup for AudioPlugins {
    fn build(self) -> PluginGroupBuilder {
        PluginGroupBuilder::start::<Self>()
            .add(audio::audio_device::AudioDevicePlugin)
            .add(audio::SoundPlugin)
            .add(audio::gamesound::GameSoundPlugin(self.game_dir))
    }
}

/// Non-Flash HUD, video playback, and loading screen.
pub(crate) struct UiPlugins;

impl PluginGroup for UiPlugins {
    fn build(self) -> PluginGroupBuilder {
        PluginGroupBuilder::start::<Self>()
            .add(ui::hud::HudPlugin)
            .add(ui::video::VideoPlugin)
            .add(ui::loadscreen::LoadScreenPlugin)
    }
}

/// Rendering passes, materials, post-processing, lighting, VFX, cloth, trails, and foliage.
pub(crate) struct RenderPlugins;

impl PluginGroup for RenderPlugins {
    fn build(self) -> PluginGroupBuilder {
        PluginGroupBuilder::start::<Self>()
            .add(render::distortion_mask::DistortionMaskPlugin)
            .add(render::dynamic_mesh::DynamicMeshPlugin)
            .add(render::enhancements::GraphicsEnhancementsPlugin)
            .add(render::gtao::GtaoPlugin)
            .add(render::occlusion::CreatureOcclusionPlugin)
            .add(render::material::DaoMaterialPlugin)
            .add(render::render_path::RenderPathPlugin)
            .add(render::draw_order::DrawOrderPlugin)
            .add(render::frame::FramePlugin)
            .add(render::vignette::VignettePlugin)
            .add(render::pillarbox::PillarboxPlugin)
            .add(render::screenshot::ScreenshotPlugin)
            .add(render::shadow::SunShadowPlugin)
            .add(render::sky::SkyPlugin)
            .add(render::glow::GlowPlugin)
            .add(render::vfx::VfxPlugin)
            .add(render::arrows::ArrowsPlugin)
            .add(render::display_gamma::DisplayGammaPlugin)
            .add(render::trails::TrailsPlugin)
            .add(render::cloth::ClothPlugin)
            .add(render::trees::TreesPlugin)
            .add(render::lights::SceneLightsPlugin)
    }
}

/// The game's subsystem plugin groups. `ScriptingPlugins` registers the world-pass schedules
/// (`CreatureTwitch`, `CreatureStatue`, `CreatureStep`) before `MovementPlugins` adds systems to them.
pub(super) fn add_game_plugins(app: &mut App, game: &std::path::Path) {
    app.add_plugins((
        ScriptingPlugins,
        WorldPlugins,
        MovementPlugins,
        CreaturePlugins,
        ConversationPlugins,
        InputCameraPlugins,
        AudioPlugins::new(game.to_path_buf()),
        UiPlugins,
        RenderPlugins,
    ));
    #[cfg(feature = "remote")]
    app.add_plugins(remote::ParagonRemotePlugin);
}
