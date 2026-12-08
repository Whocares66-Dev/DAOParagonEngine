use crate::world::level::LevelBounds;
use crate::{camera, render};
use bevy::camera::Exposure;
use bevy::camera_controller::free_camera::FreeCamera;
use bevy::prelude::*;
use bevy::render::render_resource::TextureUsages;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};

pub(super) fn add_screenshot_system(app: &mut App) {
    if let Some(screenshot) = ScreenshotConfig::from_env() {
        app.insert_resource(screenshot);
    }
    app.add_systems(Update, screenshot_and_quit.run_if(resource_exists::<ScreenshotConfig>));
}

pub(super) fn spawn_camera(mut commands: Commands, bounds: Res<LevelBounds>) {
    let placed: Option<Vec<f32>> = std::env::var("PARAGON_CAMERA")
        .ok()
        .map(|s| s.split(',').filter_map(|v| v.trim().parse().ok()).collect());
    let (eye, target) = if let Some([x, y, z, tx, ty, tz]) = placed.as_deref() {
        (Vec3::new(*x, *y, *z), Vec3::new(*tx, *ty, *tz))
    } else {
        // From above the box's south side, looking at its middle.
        let centre = (bounds.min + bounds.max) / 2.0;
        let size = (bounds.max - bounds.min).max_element().max(10.0);
        (centre + Vec3::new(0.0, size * 0.6, size * 0.6), centre)
    };
    commands.spawn((
        // The depth buffer is read after the main pass by da_dof (dof.rs).
        Camera3d {
            depth_texture_usages: (TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING).into(),
            ..default()
        },
        // Exposure 1 (1 cd per m2 is 1.0): the game's lightmaps and colours mean what they say. The
        // rest of the camera is the render path's (render_path.rs).
        Exposure {
            ev100: (1.0f32 / 1.2).log2(),
        },
        render::render_path::PathCamera,
        // The game's vertical field of view, 60 degrees (DAOPhotoCam's play test through DAOLib's
        // dao::camera::FieldOfView; matched against a picture of the game, 2026-10-17).
        // PARAGON_FOV gives another, in degrees. Near 0.15 and far 4000, the game's in explore (its
        // projection read in play, DAOLib dao/Camera.cpp CurrentProjection); Bevy's depth is reversed
        // and infinite, so the far plane bounds only the frustum's culling.
        Projection::Perspective(PerspectiveProjection {
            fov: std::env::var("PARAGON_FOV")
                .ok()
                .and_then(|s| s.parse::<f32>().ok())
                .unwrap_or(60.0)
                .to_radians(),
            near: paragon_core::camera::AREA_NEAR,
            far: camera::projection::AREA_FAR,
            ..default()
        }),
        Transform::from_translation(eye).looking_at(target, Vec3::Y),
        FreeCamera {
            walk_speed: 10.0,
            run_speed: 40.0,
            ..default()
        },
    ));
}

/// Startup configuration for taking a screenshot and quitting (`PARAGON_SCREENSHOT`, `PARAGON_SCREENSHOT_DELAY`).
#[derive(Resource)]
struct ScreenshotConfig {
    path: String,
    delay: f32,
}

impl ScreenshotConfig {
    fn from_env() -> Option<Self> {
        std::env::var_os("PARAGON_SCREENSHOT")?;
        let path = std::env::var("PARAGON_SCREENSHOT").unwrap_or_default();
        let delay = std::env::var("PARAGON_SCREENSHOT_DELAY")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(8.0);
        Some(Self { path, delay })
    }
}

/// Saves a frame once the shaders have compiled (Bevy builds pipelines in the background and draws
/// nothing with one not ready: a frame taken early shows some materials and not others), then quits.
/// PARAGON_SCREENSHOT_DELAY is the wait in seconds, 8 unless said.
fn screenshot_and_quit(
    mut commands: Commands,
    time: Res<Time<Real>>,
    config: Res<ScreenshotConfig>,
    mut taken: Local<Option<f32>>,
    mut exit: MessageWriter<AppExit>,
) {
    let now = time.elapsed_secs();
    match *taken {
        None if now >= config.delay => {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(config.path.clone()));
            *taken = Some(now);
        }
        Some(at) if now >= at + 1.0 => {
            exit.write(AppExit::Success);
        }
        _ => {}
    }
}
