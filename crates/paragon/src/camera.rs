//! The game's explore camera (issue #19), as DAOLib read the engine's (src/dao/Camera.h, the
//! CameraControllerExplore and its scene camera): it orbits a focus, the creature it follows (the
//! party's leader), in spherical coordinates about a pivot above it: the yaw the way from the focus
//! to the camera, from +x toward +y, and the pitch from straight above. A zoom of 1 is close behind
//! the creature, 3.8 m from the focus, its pitch the player's (65 to 125 degrees as tilted); a zoom
//! of 0 is the tactical view high above, 21.3 m, its pitch 45 degrees whatever the turning, the view
//! being tactical under a zoom of 0.5. On entering an area, or a creature drawn anew, it comes round
//! behind the creature.
//!
//! The right mouse button held turns it (and tilts it, close in), the wheel zooms, and in the
//! tactical view W, A, S and D move its focus over the ground (the game's own keys, as the game
//! pans; close in they are the leader's, not done yet). F gives the free camera back (the level
//! viewer's), as does the remote control placing the camera itself.
//!
//! The orbit's radius is linear in the zoom and tests no collision (lib-agent-2). Stand-ins, marked,
//! until the engine's own are read (asked of lib-agent-2): the pivot's height, the pitch's change at
//! the switch (at once here), and the rates of turning, zooming and panning.

use bevy::camera_controller::free_camera::FreeCameraState;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::prelude::*;

/// The orbit's radius about the pivot close in and in the tactical view (lib-agent-2: zoom x close +
/// (1 - zoom) x far, globals 98108 and 98107), and the tactical pitch. The 3.8 m and 21.3 m seen
/// from the focus are these with the pivot's height.
const CLOSE: f32 = 3.0;
const TACTICAL: f32 = 20.0;
const TACTICAL_PITCH: f32 = 45.0;
/// The close view's pitch limits, and where it starts.
const PITCH_MIN: f32 = 65.0;
const PITCH_MAX: f32 = 125.0;
const PITCH_START: f32 = 75.0;
/// Stand-ins: the pivot's height over the focus, and the rates.
const PIVOT: f32 = 1.6;
const TURN_PER_PIXEL: f32 = 0.006;
const ZOOM_PER_NOTCH: f32 = 0.1;
const ZOOM_EASE: f32 = 8.0;
const PAN_SPEED: f32 = 12.0;

/// The explore camera's state: whether it drives the camera, its yaw and close-in pitch (radians),
/// its zoom and the zoom it eases toward, its tactical focus's offset (the game's x and y), and the
/// creature it last came round behind.
#[derive(Resource)]
pub struct GameCamera {
    pub on: bool,
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
    pub zoom_goal: f32,
    pub pan: Vec2,
    behind_of: Option<Entity>,
}

impl Default for GameCamera {
    fn default() -> Self {
        Self {
            on: std::env::var_os("PARAGON_NEW_GAME").is_some() || std::env::var_os("PARAGON_FOLLOW").is_some(),
            yaw: 0.0,
            pitch: PITCH_START.to_radians(),
            zoom: 1.0,
            zoom_goal: 1.0,
            pan: Vec2::ZERO,
            behind_of: None,
        }
    }
}

impl GameCamera {
    fn tactical(&self) -> bool {
        self.zoom < 0.5
    }
}

pub struct GameCameraPlugin;

impl Plugin for GameCameraPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<GameCamera>()
            .add_systems(Update, controls)
            .add_systems(PostUpdate, place.before(TransformSystems::Propagate));
    }
}

/// The player's turning, tilting, zooming and panning; F between it and the free camera.
fn controls(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    mut game: ResMut<GameCamera>,
    mut free: Query<&mut FreeCameraState>,
) {
    if keys.just_pressed(KeyCode::KeyF) {
        game.on = !game.on;
        game.behind_of = None;
    }
    for mut state in &mut free {
        if state.enabled == game.on {
            state.enabled = !game.on;
        }
    }
    if !game.on {
        return;
    }
    let dt = time.delta_secs();
    if mouse.pressed(MouseButton::Right) {
        game.yaw -= motion.delta.x * TURN_PER_PIXEL;
        if !game.tactical() {
            game.pitch =
                (game.pitch + motion.delta.y * TURN_PER_PIXEL).clamp(PITCH_MIN.to_radians(), PITCH_MAX.to_radians());
        }
    }
    if scroll.delta.y != 0.0 {
        game.zoom_goal = (game.zoom_goal + scroll.delta.y.signum() * ZOOM_PER_NOTCH).clamp(0.0, 1.0);
    }
    let step = (game.zoom_goal - game.zoom) * (ZOOM_EASE * dt).min(1.0);
    game.zoom += step;
    if game.tactical() {
        // The camera's ground forward is toward the focus: the yaw's way reversed.
        let forward = -Vec2::new(game.yaw.cos(), game.yaw.sin());
        let right = Vec2::new(forward.y, -forward.x);
        let mut way = Vec2::ZERO;
        for (key, dir) in [
            (KeyCode::KeyW, forward),
            (KeyCode::KeyS, -forward),
            (KeyCode::KeyD, right),
            (KeyCode::KeyA, -right),
        ] {
            if keys.pressed(key) {
                way += dir;
            }
        }
        game.pan += way.normalize_or_zero() * PAN_SPEED * dt;
    } else {
        game.pan = Vec2::ZERO;
    }
}

/// The camera about its focus, the walked creature's place this frame: its own transform (in the
/// level's, the game's, axes under the level's root), after its walk has moved it, so that the
/// camera does not trail it by a frame.
fn place(
    mut game: ResMut<GameCamera>,
    walkers: Query<(Entity, &Transform), (With<crate::level::Player>, Without<Camera3d>)>,
    mut cameras: Query<&mut Transform, With<Camera3d>>,
) {
    if !game.on {
        return;
    }
    let Ok((walker, at)) = walkers.single() else { return };
    // Behind the creature when it is new (an area entered): the yaw from it to behind its back.
    if game.behind_of != Some(walker) {
        let facing = at.rotation.to_euler(EulerRot::ZYX).0;
        let forward = Vec2::new(-facing.sin(), facing.cos());
        game.yaw = (-forward.y).atan2(-forward.x);
        game.behind_of = Some(walker);
        game.pan = Vec2::ZERO;
    }
    let focus = at.translation + game.pan.extend(0.0);
    let pivot = focus + Vec3::Z * PIVOT;
    let distance = TACTICAL + (CLOSE - TACTICAL) * game.zoom;
    let pitch = if game.tactical() {
        TACTICAL_PITCH.to_radians()
    } else {
        game.pitch
    };
    let eye = pivot + distance * Vec3::new(pitch.sin() * game.yaw.cos(), pitch.sin() * game.yaw.sin(), pitch.cos());
    // Bevy's (x, y, z) is the game's (x, z, -y).
    let bevy = |p: Vec3| Vec3::new(p.x, p.z, -p.y);
    for mut camera in &mut cameras {
        *camera = Transform::from_translation(bevy(eye)).looking_at(bevy(pivot), Vec3::Y);
    }
}
