//! The remote control's pictures: a screenshot, frames recorded, the camera read or placed, the cursor's pick.

use crate::remote::{bad, bevy_space, float3, game_space, param};
use crate::scripting::ScriptWorld;
use bevy::camera_controller::free_camera::FreeCameraState;
use bevy::prelude::*;
use bevy::remote::BrpResult;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use serde_json::{Value, json};

/// What the cursor's pick answers at `cursor` [x, y] in window pixels from the camera as placed, or along a ray given
/// as `origin` and `direction` in the game's axes (controls.rs
/// `cursor_pick`): `kind` object, ground or nothing, with the object's `id`, `tag` and `type` or the ground's `walkable`, and the `hits` the pick walked.
/// The camera's transform takes a frame to settle after `paragon/camera`.
pub(super) fn pick(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let from = match (float3(param(&params, "origin")), float3(param(&params, "direction"))) {
        (Some(origin), Some(direction)) => {
            let direction = Dir3::new(bevy_space(direction)).map_err(|_| bad("pick's direction is not a direction"))?;
            crate::input::controls::PickFrom::Ray(Ray3d::new(bevy_space(origin), direction))
        }
        _ => {
            let c = float3(param(&params, "cursor")).ok_or_else(|| bad("pick wants a cursor [x, y]"))?;
            crate::input::controls::PickFrom::Cursor(Vec2::new(c[0], c[1]))
        }
    };
    let (kind, id, walkable, hits) = crate::input::controls::pick_at(world, from).map_err(bad)?;
    let object = id.and_then(|id| {
        world
            .resource::<ScriptWorld>()
            .0
            .get(id)
            .map(|o| (o.tag.clone(), o.kind as i32))
    });
    Ok(
        json!({ "kind": kind, "id": id, "tag": object.as_ref().map(|o| o.0.clone()),
        "type": object.map(|o| o.1), "walkable": walkable, "hits": hits }),
    )
}

/// Saves the window's next frame to `path` (a PNG); the file appears a frame or two later.
pub(super) fn screenshot(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let path = param(&params, "path")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("screenshot wants a path"))?
        .to_owned();
    world
        .spawn(Screenshot::primary_window())
        .observe(save_to_disk(path.clone()));
    Ok(json!({ "path": path }))
}

/// Frames being saved for a video: where, how many a second, until when, and how many so far.
#[derive(Resource, Default)]
pub(super) struct Recording {
    prefix: String,
    every: f64,
    next: f64,
    until: f64,
    count: u32,
}

/// Saves the window's frames for `seconds` (default 10) at `fps` (default 15) as `<prefix>NNNNN.png`,
/// for making a video of (ffmpeg); the frames are written a frame or two after they are taken.
pub(super) fn record(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let prefix = param(&params, "prefix")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("record wants a prefix"))?
        .to_owned();
    let fps = param(&params, "fps").and_then(Value::as_f64).unwrap_or(15.0).max(1.0);
    let seconds = param(&params, "seconds").and_then(Value::as_f64).unwrap_or(10.0);
    let now = world.resource::<Time<Real>>().elapsed_secs_f64();
    *world.resource_mut::<Recording>() = Recording {
        prefix: prefix.clone(),
        every: 1.0 / fps,
        next: now,
        until: now + seconds,
        count: 0,
    };
    Ok(json!({ "prefix": prefix, "fps": fps, "seconds": seconds }))
}

pub(super) fn record_frames(mut commands: Commands, time: Res<Time<Real>>, mut recording: ResMut<Recording>) {
    let now = time.elapsed_secs_f64();
    if recording.prefix.is_empty() || now < recording.next {
        return;
    }
    if now > recording.until {
        info!("recorded {} frames as {}", recording.count, recording.prefix);
        recording.prefix.clear();
        return;
    }
    let path = format!("{}{:05}.png", recording.prefix, recording.count);
    commands.spawn(Screenshot::primary_window()).observe(save_to_disk(path));
    recording.count += 1;
    recording.next += recording.every;
}

/// Reads the camera, or with `position` and `target` (game coordinates) places it.
pub(super) fn camera(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    // With yaw, pitch (degrees) or zoom (the controller's setting, -1 tactical to 1 close, as Eluvian's camera zoom), the game's camera is set and
    // drives the camera; with a position and target, the camera is placed and the game's let go.
    if ["yaw", "pitch", "zoom"].iter().any(|k| param(&params, k).is_some()) {
        let degrees = |k: &str| param(&params, k).and_then(Value::as_f64).map(|v| v as f32);
        world.resource_mut::<crate::camera::GameCamera>().set_view(
            degrees("yaw").map(f32::to_radians),
            degrees("pitch").map(f32::to_radians),
            degrees("zoom"),
        );
        return Ok(json!({ "game": true }));
    }
    if param(&params, "position").is_some() {
        world.resource_mut::<crate::camera::GameCamera>().set_on(false);
    }
    let mut cameras = world.query_filtered::<
        (&mut Transform, &mut Projection, Option<&mut FreeCameraState>),
        With<crate::render::render_path::PathCamera>,
    >();
    let Some((mut at, mut projection, state)) = cameras.iter_mut(world).next() else {
        return Err(bad("no camera"));
    };
    // The vertical field of view, in degrees: as given, else where a position is given PARAGON_FOV or
    // the game's 60, so a placed camera never keeps the explore or a cut's camera's (#84).
    let fov = param(&params, "fov")
        .and_then(Value::as_f64)
        .map(|f| f as f32)
        .or_else(|| {
            param(&params, "position").is_some().then(|| {
                std::env::var("PARAGON_FOV")
                    .ok()
                    .and_then(|s| s.parse::<f32>().ok())
                    .unwrap_or(60.0)
            })
        });
    if let (Some(fov), Projection::Perspective(p)) = (fov, projection.as_mut()) {
        p.fov = fov.to_radians();
    }
    let fov_now = match projection.as_ref() {
        Projection::Perspective(p) => Some(p.fov.to_degrees()),
        _ => None,
    };
    if let (Some(p), Some(t)) = (float3(param(&params, "position")), float3(param(&params, "target"))) {
        *at = Transform::from_translation(bevy_space(p)).looking_at(bevy_space(t), Vec3::Y);
        if let Some(mut state) = state {
            let (yaw, pitch, _) = at.rotation.to_euler(EulerRot::YXZ);
            state.yaw = yaw;
            state.pitch = pitch;
        }
    }
    let forward = at.forward();
    Ok(json!({
        "position": game_space(at.translation),
        "forward": game_space(*forward),
        "fov": fov_now,
    }))
}
