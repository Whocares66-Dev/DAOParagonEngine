use crate::world::level::LevelBounds;
use crate::{camera, render, settings::Settings};
use bevy::camera::Exposure;
use bevy::camera_controller::free_camera::FreeCamera;
use bevy::prelude::*;
use bevy::render::render_resource::TextureUsages;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};

pub(super) fn add_screenshot_system(app: &mut App) {
    if Settings::in_world(app.world()).startup.screenshot.is_some() {
        app.add_systems(Update, screenshot_and_quit);
        if let Ok(test) = std::env::var("PARAGON_MOTION") {
            // Viewer-only motion test. No campaign or save transforms are touched.
            app.add_systems(PostUpdate, (move |time: Res<Time<Real>>,
                mut actors: Query<(&mut Transform, Has<FreeCamera>), Or<(With<FreeCamera>, With<crate::world::level::Player>)>>,
                mut bases: Local<std::collections::HashMap<bool, Vec3>>| {
                for (mut pose, camera) in &mut actors {
                    if (camera && test == "camera") || (!camera && test == "actor") {
                        let base = bases.entry(camera).or_insert(pose.translation);
                        pose.translation = *base + Vec3::X * (0.75*(time.elapsed_secs()*1.6).sin());
                    }
                }
            }).before(TransformSystems::Propagate));
        }
    }
}

pub(super) fn spawn_camera(mut commands: Commands, bounds: Res<LevelBounds>, settings: Option<Res<Settings>>) {
    let startup = settings.as_ref().map(|s| &s.startup);
    let (eye, target) = if let Some([x, y, z, tx, ty, tz]) = startup.and_then(|s| s.camera) {
        (Vec3::new(x, y, z), Vec3::new(tx, ty, tz))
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
            fov: startup.and_then(|s| s.fov).unwrap_or(60.0).to_radians(),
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

/// Saves a frame once the shaders have compiled (Bevy builds pipelines in the background and draws
/// nothing with one not ready: a frame taken early shows some materials and not others), then quits.
/// PARAGON_SCREENSHOT_DELAY is the wait in seconds, 8 unless said.
fn screenshot_and_quit(
    mut commands: Commands,
    time: Res<Time<Real>>,
    settings: Res<Settings>,
    mut taken: Local<Option<f32>>,
    mut sequence: Local<Option<(u32, u32)>>,
    mut exit: MessageWriter<AppExit>,
) {
    let Some((path, delay)) = &settings.startup.screenshot else {
        return;
    };
    let now = time.elapsed_secs();
    match *taken {
        None if now >= *delay => {
            // Optional short burst for detecting temporal artifacts. Keep
            // single-frame captures and their filenames unchanged by default.
            let (index, count) = sequence.get_or_insert_with(|| {
                let count = std::env::var("PARAGON_SCREENSHOT_FRAMES")
                    .ok()
                    .and_then(|n| n.parse::<u32>().ok())
                    .unwrap_or(1)
                    .clamp(1, 32);
                (0, count)
            });
            let mut output = std::path::PathBuf::from(path);
            if *index > 0 {
                let stem = output.file_stem().unwrap_or_default().to_string_lossy();
                let ext = output.extension().unwrap_or_default().to_string_lossy();
                output.set_file_name(format!("{stem}-{index:02}.{ext}"));
            }
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(output));
            *index += 1;
            if *index == *count {
                *taken = Some(now);
            }
        }
        Some(at) if now >= at + 1.0 => {
            exit.write(AppExit::Success);
        }
        _ => {}
    }
}
