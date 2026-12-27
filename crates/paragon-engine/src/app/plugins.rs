use super::window::{add_window_systems, background_window, window_size};
#[cfg(feature = "remote")]
use crate::remote;
use crate::{
    audio, camera, conversation, create_main_window, creature, frame, input, log_json, mods, movement, render,
    scripting, trace_spans, ui, world,
};
use bevy::app::PluginGroupBuilder;
use bevy::camera_controller::free_camera::FreeCameraPlugin;
use bevy::prelude::*;
use bevy::render::settings::Backends;
use std::path::PathBuf;

/// The engine's plugins and the window's: Bevy's (its audio left out, the log, the renderer on Vulkan, the
/// main window), the diagnostics asked for, Bevy's picking switched off, and the platform's systems over the window.
pub(super) fn add_engine_plugins(app: &mut App) {
    // PARAGON_FPS: the frame rate in the log, once a second; PARAGON_GPU: and each render pass's time on the GPU and
    // the CPU (Bevy's render diagnostics, which need the adapter's timestamp queries; the interface's own passes,
    // Ruffle's, are not among them).
    let settings = crate::settings::Settings::in_world(app.world());
    let frame_pacer = frame::fps_limit::FramePacer::from_settings(settings);
    let full_screen_style = super::full_screen::FullScreenStyle::from_settings(settings);
    let options = ui::options::load_from(settings.options_file.as_deref());
    let startup_size = window_size(&options, settings.startup.window_size.as_deref());
    let gpu_diagnostics = settings.diagnostics.gpu;
    let background = settings.startup.background();
    if settings.diagnostics.fps || gpu_diagnostics {
        app.add_plugins((
            bevy::diagnostic::FrameTimeDiagnosticsPlugin::default(),
            bevy::diagnostic::LogDiagnosticsPlugin::default(),
        ));
    }
    let default_plugins = DefaultPlugins
        .build()
        // audio_device.rs plays in its place and survives the output going (#221).
        .disable::<bevy::audio::AudioPlugin>();
    #[cfg(target_os = "macos")]
    let default_plugins = default_plugins
        // `gilrs-core` on macOS hard-requires `kIOHIDLocationIDKey` and drops Apple's synthetic USB Xbox
        // HID device (`GamePad-1`). `MacosGamepadPlugin` polls Apple's `GameController.framework` directly so
        // wired USB and Bluetooth Xbox/PlayStation/Switch controllers all work natively without duplicates.
        .disable::<bevy::gilrs::GilrsPlugin>();
    app.add_plugins(
        default_plugins
            .set(bevy::log::LogPlugin {
                filter: format!("{},ruffle_core=warn", bevy::log::DEFAULT_FILTER),
                // PARAGON_LOG_JSON=<file> and PARAGON_TRACE_SPANS=1 custom tracing layers.
                custom_layer: custom_log_layers,
                ..default()
            })
            // Limit Windows to Vulkan (#93 and dev/PERF_WINDOWS.md). Bevy's default makes a D3D12 device on
            // each adapter and an OpenGL context to compare them before taking Vulkan's: 0.4 s on a quiet machine, 4 to
            // 6 s when other games hold the GPU, which made the start 10 to 12 s in place of 5 to 6.
            .set(bevy::render::RenderPlugin {
                render_creation: bevy::render::settings::WgpuSettings {
                    backends: Some(if cfg!(target_os = "windows") {
                        Backends::VULKAN
                    } else {
                        Backends::from_env().unwrap_or(if cfg!(target_os = "macos") {
                            Backends::METAL
                        } else {
                            Backends::VULKAN
                        })
                    }),
                    // TEXADD_BORDER, which the game's states name (Sky.sta's smpCelestialBody, the shadow maps'): the
                    // pictures' samplers take it from their pass (render/state.rs's Sampler).
                    features: bevy::render::settings::WgpuFeatures::ADDRESS_MODE_CLAMP_TO_BORDER
                        | if gpu_diagnostics {
                            bevy::render::settings::WgpuFeatures::TIMESTAMP_QUERY
                        } else {
                            bevy::render::settings::WgpuFeatures::empty()
                        },
                    // A release build's flags in every profile, wgpu's own WGPU_VALIDATION=1 and WGPU_DEBUG=1 turning
                    // the checks on. wgpu's default follows debug_assertions, and a dev build then loads the Vulkan
                    // SDK's validation layer where one is installed: its memory grew about 220 MB a minute standing in
                    // one area at 1920x1200, 15.9 GB within the hour (#615).
                    instance_flags: bevy::render::settings::InstanceFlags::empty().with_env(),
                    // wgpu's default `MemoryHints::Performance` asks Vulkan/DX12 (`gpu-allocator`) for 128–256 MiB
                    // contiguous device slabs and 64–128 MiB host slabs with no smaller-block retry on OOM, causing
                    // premature `VK_ERROR_OUT_OF_DEVICE_MEMORY` crashes on area/save loads (#657, #658). `MemoryUsage`
                    // uses 8–64 MiB device / 4–32 MiB host slabs with zero steady-state render overhead (no-op on Metal).
                    memory_hints: bevy::render::settings::MemoryHints::MemoryUsage,
                    ..default()
                }
                .into(),
                ..default()
            })
            .set(WindowPlugin {
                primary_window: Some({
                    let window = create_main_window(startup_size, options.vsync());
                    // PARAGON_REMOTE, PARAGON_SCREENSHOT: an agent's instance never takes the person's focus.
                    if background { background_window(window) } else { window }
                }),
                ..default()
            }),
    )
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
    // These short schedules spend more time dispatching tiny jobs than they save by overlapping them.
    // Keep Bevy's ordering and deferred command barriers. Update, PostUpdate and ClientPass stay parallel.
    let run_inline = |schedule: &mut Schedule| {
        schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
    };
    app.edit_schedule(First, run_inline)
        .edit_schedule(PreUpdate, run_inline)
        .edit_schedule(StateTransition, run_inline)
        .edit_schedule(Last, run_inline);
    app.insert_resource(frame_pacer).insert_resource(full_screen_style);
    app.add_plugins(render::hdr_output::HdrOutputPlugin);
    #[cfg(target_os = "macos")]
    app.add_plugins(input::macos_gamepad::MacosGamepadPlugin);
    if gpu_diagnostics {
        app.add_plugins(bevy::render::diagnostic::RenderDiagnosticsPlugin);
    }
    add_window_systems(app, &options, startup_size, background);
}

fn custom_log_layers(app: &mut App) -> Option<bevy::log::BoxedLayer> {
    use bevy::log::tracing_subscriber::Layer;
    let mut layers = Vec::new();
    if let Some(layer) = log_json::layer(app) {
        layers.push(layer);
    }
    if let Some(layer) = trace_spans::layer(app) {
        layers.push(layer);
    }
    if layers.is_empty() { None } else { Some(layers.boxed()) }
}

/// Core frame orchestration, mod host, scripting runtime, and save system.
pub(crate) struct ScriptingPlugins;

impl PluginGroup for ScriptingPlugins {
    fn build(self) -> PluginGroupBuilder {
        PluginGroupBuilder::start::<Self>()
            .add(mods::ModsHostPlugin)
            .add(scripting::ScriptPlugin)
            .add(frame::FrameOrderPlugin)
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
            .add(input::InputPlugin)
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
            .add(audio::gamesound::GameSoundPlugin(self.game_dir))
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
            .add(render::CoreRenderPlugin)
            .add(render::glow::GlowPlugin)
            .add(render::vfx::VfxPlugin)
            .add(render::display_gamma::DisplayGammaPlugin)
            .add(render::bink_picture::BinkPicturePlugin)
            .add(render::cloth::ClothPlugin)
            .add(render::trees::TreesPlugin)
            .add(render::lights::SceneLightsPlugin)
    }
}

/// The game's subsystem plugins. `ScriptingPlugins` registers the world-pass schedules
/// (`CreatureTwitch`, `CreatureStatue`, `CreatureStep`) before `MovementPlugin` adds systems to them.
pub(super) fn add_game_plugins(app: &mut App, game: &std::path::Path) {
    app.add_plugins((
        ScriptingPlugins,
        world::WorldPlugin,
        movement::MovementPlugin,
        creature::CreaturePlugin,
        ConversationPlugins,
        InputCameraPlugins,
        AudioPlugins::new(game.to_path_buf()),
        ui::UiPlugin,
        RenderPlugins,
    ));
    #[cfg(feature = "remote")]
    app.add_plugins(remote::ParagonRemotePlugin);
}
