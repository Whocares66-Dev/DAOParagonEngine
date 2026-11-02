//! The explore camera's two systems: `controls`, the player's turning, tilting, zooming and panning, and `place`, the
//! camera about its pivot over the walked creature, in the frame's order (`CameraControllerExplore::Update` 0x007714B0).
//!
//! The controls, the game's defaults: the wheel a tenth of z a notch; the right mouse held orbits
//! (and tilts close in), each through the engine's lag, 0.006 radians a mickey; A and D turn the
//! camera, ramping to 3 radians a second; W and S move the leader forward and back, Q and E strafe,
//! relative to the camera (in the tactical view too); the arrows pan the tactical view at 20 m/s. The keys are the
//! player's bindings, read as numbered inputs through the gate (input.rs).

use super::focus::PARTY_EASE;
use super::orbit::{MICKEY, ORBIT_RATE_MAX, PITCH_MAX, PITCH_MIN, TILT_KEY_RATE, hold_cursor, lag};
use super::tactical::{PAN_SPEED, View, Watched, edge_pan, ground_under, party_height, tactical_step};
use super::zoom::{ZOOM_KEY_RATE, ZOOM_STEP, ease_zoom, pending_zoom, view_switch};
use super::{
    CLOSE_FROM, CLOSE_RADIUS, FAR_RADIUS, FOV_CLOSE, FOV_TACTICAL, GameCamera, RESET_PITCH, TACTICAL_HEIGHT,
    TACTICAL_PITCH, axis, bone_under,
};
use crate::input::{KeyMessage, NumberedInput};
use bevy::camera_controller::free_camera::FreeCameraState;
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::window::{CursorOptions, PrimaryWindow};

/// The player's turning, tilting, zooming and panning; F between it and the free camera. The numbered inputs, through
/// the gate (input.rs): `MoveCameraLeft`/`Right` (26, 27), `ControlCamera<Up|Down|Left|Right>` (19 to 22, the
/// `PanCamera*` actions'), `ControlCameraZoomIn`/`Out` held (23, 24: Page Down, Page Up), `ControlCameraIncreasePitch`
/// and `DecreasePitch` (9, 10: Home and End, bound in code); the wheel's `CameraZoomInMessage` and
/// `CameraZoomOutMessage` (the `ZoomIn` and `ZoomOut` actions' scroll).
#[allow(clippy::too_many_arguments)]
pub(super) fn controls(
    time: Res<Time<Real>>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    inputs: Res<crate::input::Inputs>,
    mut zooms: MessageReader<crate::input::KeyMessage>,
    orbit: Res<crate::input::controls::Orbit>,
    buttons: Res<crate::input::controls::MouseButtons>,
    mouse_options: Res<crate::input::controls::MouseOptions>,
    mut cursor: Query<&mut CursorOptions, With<PrimaryWindow>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    pointer: crate::input::controls::Pointer,
    cameras: Query<(&Camera, &GlobalTransform), With<crate::render::render_path::PathCamera>>,
    motion: Res<AccumulatedMouseMotion>,
    dialogue: Res<crate::conversation::dialogue::Dialogue>,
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
    // The orbit: the act button held and latched (controls.rs); the window's cursor is hidden and held only for it
    // (ReadInput calls PlatformWin32's slot 13 in the act button's branch alone, 0x007EDFFB).
    let look = mouse.pressed(buttons.act);
    let held = orbit.latched && look && game.on;
    hold_cursor(&mut game, held, &mut cursor);
    if !game.on {
        return;
    }
    let dt = time.delta_secs().max(1e-4);
    // The explore update's order (0x007714B0): the view's switch (0x0076FBF0), then the base update's input and zoom.
    let (zoom, goal, flag) = (game.zoom, game.zoom_goal, game.tactical_view);
    let (goal, flag, keep) = view_switch(zoom, goal, flag);
    game.zoom_goal = goal;
    game.tactical_view = flag;
    if keep && game.pitch_kept.is_none() {
        game.pitch_kept = Some(game.pitch);
    }
    // The zoom: a wheel notch a message adding one to the controller's +0x44 (0x0070BD70/0x0070BD90), the keys held
    // MouseZoomSensitivity x dt x 5 of them (ReadInput 0x007EE1E0-0x007EE250, 5.0 at 0x00B02CD0), and the setting moved
    // by those times the step MouseZoomSensitivity x 0.05 (`CameraControllerExplore::Update` 0x007714B0, 0.05 at
    // 0x00C0E008): a notch a tenth of z at the default 2. A script's pending zoom goes first and the input is dropped while
    // it lasts (0x007EEB70).
    // Not ported: OnZoomChanged's stop at 0.5 where the tactical view isn't clear (0x0076FAA0, 0x0076F380: never in a level
    // of rooms; elsewhere the sphere test #336 found Paragon's collision scene can't yet answer), and ClampZoom's tutorial
    // event 0x429 (0x007EE680: Paragon has no TutorialControl).
    let wheel: f32 = zooms
        .read()
        .map(|m| match m {
            KeyMessage::CameraZoomIn => 1.0,
            KeyMessage::CameraZoomOut => -1.0,
            _ => 0.0,
        })
        .sum();
    let keys_zoom = axis(
        &inputs,
        NumberedInput::ControlCameraZoomIn,
        NumberedInput::ControlCameraZoomOut,
    );
    let notches = wheel + keys_zoom * mouse_options.zoom_sensitivity * dt * ZOOM_KEY_RATE;
    if let Some(pending) = game.zoom_pending {
        let (setting, still) = pending_zoom(game.zoom_goal, pending, dt);
        game.zoom_goal = setting;
        game.zoom_pending = still;
    } else if notches != 0.0 && !dialogue.is_playing() {
        let step = mouse_options.zoom_sensitivity * ZOOM_STEP;
        game.zoom_goal = (game.zoom_goal + notches * step).clamp(-1.0, 1.0);
    }
    let was = game.zoom;
    let (mut zoom, mut speed) = (game.zoom, game.zoom_speed);
    ease_zoom(&mut zoom, &mut speed, game.zoom_goal, dt);
    game.zoom = zoom;
    game.zoom_speed = speed;
    game.update_pitch(was);
    // The orbit: the act button held past its latch (controls.rs: 30 mickeys, the motion before it dropped), the
    // frame's whole mickeys as rates (ReadInput 0x007EDC60, see the module).
    let mickey = MICKEY * mouse_options.sensitivity / dt;
    let rate = |d: f32| (d.round() * mickey).clamp(-ORBIT_RATE_MAX, ORBIT_RATE_MAX);
    let mut rate_x = if held { rate(motion.delta.x) } else { 0.0 };
    let mut rate_y = if held { rate(motion.delta.y) } else { 0.0 };
    // A and D while no drag is on and the mouse turns nothing (0x007EE26D-0x007EE3F9): the turn's rate itself, at once
    // 0.1 and growing 3 a second to 1, A's negative (the view turned left).
    // Tested A first, `if A .. else if D`: with both down A wins.
    let turning = if inputs.down(NumberedInput::MoveCameraLeft) {
        -1.0
    } else {
        f32::from(u8::from(inputs.down(NumberedInput::MoveCameraRight)))
    };
    if orbit.latched || turning == 0.0 || dialogue.is_playing() {
        game.turn_ramp = 0.0;
    } else if rate_x == 0.0 {
        let ramp = (game.turn_ramp * turning + 3.0 * dt).clamp(0.1, 1.0);
        game.turn_ramp = ramp * turning;
        rate_x = game.turn_ramp;
    }
    if mouse_options.invert_x {
        rate_x = -rate_x;
    }
    if mouse_options.invert_y {
        rate_y = -rate_y;
    }
    if inputs.down(NumberedInput::ControlCameraIncreasePitch) {
        rate_y += TILT_KEY_RATE;
    } else if inputs.down(NumberedInput::ControlCameraDecreasePitch) {
        rate_y -= TILT_KEY_RATE;
    }
    // The tilt is the close view's only.
    if game.scene() < CLOSE_FROM {
        rate_y = 0.0;
    }
    // The base update hands both on negated (0x007EEB70: the scene camera's +0x44 = -yaw, +0x48 = -tilt).
    let mut speed = game.yaw_speed;
    let turned = lag(&mut speed, -rate_x, dt);
    game.yaw_speed = speed;
    game.yaw += turned;
    let mut speed = game.pitch_speed;
    let tilted = lag(&mut speed, -rate_y, dt);
    game.pitch_speed = speed;
    game.pitch = (game.pitch + tilted).clamp(PITCH_MIN.to_radians(), PITCH_MAX.to_radians());
    game.panning = false;
    // The tactical view's pan (`CameraControllerExplore::TacticalStep` 0x00771060 → `PlayerPan` 0x007703F0): only with the
    // setting all the way out (+0x48 <= +0x64), and never with the act button held. ReadInput's pan (0x007EDC60): the arrows (x -1 left, 1 right; y 1 up, -1 down); with none, the
    // screen's edge within ScreenEdgePanningPixels (DebugOptions, 1, 0x006F9140) where `ScreenEdgePanning` is on and the
    // middle button is up (0x007EE515-0x007EE5D6); either moves the pan along the camera's flattened forward and right at
    // 20 m/s (0x00C0E020), the diagonal not normalised. With neither, the middle button held grabs the ground: the point
    // of the plane through the focus under the pixel it was pressed at follows the pointer (`PlayerPan`'s unprojections
    // onto that plane, its anchor +0xE0 and offset +0xF0).
    if game.zoom_goal > -1.0 {
        game.grab = None;
        return;
    }
    let forward = -Vec2::new(game.yaw.cos(), game.yaw.sin());
    let right = Vec2::new(forward.y, -forward.x);
    let mut way = Vec2::new(
        axis(
            &inputs,
            NumberedInput::ControlCameraRight,
            NumberedInput::ControlCameraLeft,
        ),
        axis(
            &inputs,
            NumberedInput::ControlCameraUp,
            NumberedInput::ControlCameraDown,
        ),
    );
    let middle = mouse.pressed(MouseButton::Middle);
    let at = pointer.position();
    if way == Vec2::ZERO
        && mouse_options.edge_panning
        && !middle
        && let (Some(at), Ok(window)) = (at, windows.single())
    {
        way = edge_pan(at * window.scale_factor(), window.physical_size().as_vec2());
    }
    if look {
        game.grab = None;
        return;
    }
    game.panning = way != Vec2::ZERO || middle;
    if way != Vec2::ZERO {
        game.grab = None;
        game.pan += (right * way.x + forward * way.y) * PAN_SPEED * dt;
        return;
    }
    if !(middle && orbit.latched) {
        game.grab = None;
        return;
    }
    let (Some(at), Some((camera, eye)), Some(focus)) = (at, cameras.iter().find(|(c, _)| c.is_active), game.focus)
    else {
        return;
    };
    let pan = game.pan;
    let (anchor, from) = *game.grab.get_or_insert((at, pan));
    // Both points unprojected by the camera as it stands: the pan moved since the press moves both alike, so their
    // difference is the grab's whole offset from where the press found the pan.
    if let (Some(a), Some(b)) = (
        ground_under(camera, eye, anchor, focus.z),
        ground_under(camera, eye, at, focus.z),
    ) {
        game.pan = from + (a - b);
    }
}

/// The camera about its pivot over the walked creature, from its own transform this frame.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub(crate) fn place(
    time: Res<Time<Real>>,
    install: Res<crate::world::level::Install>,
    world: Res<crate::scripting::ScriptWorld>,
    ground: Option<Res<crate::movement::ground::Ground>>,
    mut game: ResMut<GameCamera>,
    walkers: Query<
        (
            Entity,
            &Transform,
            Option<&crate::scripting::ScriptObject>,
            Option<&crate::world::level::ClipTree>,
            Option<&crate::scripting::performer::Performer>,
        ),
        (
            With<crate::movement::follow::Controlled>,
            Without<crate::render::render_path::PathCamera>,
        ),
    >,
    mut cameras: Query<(&mut Transform, &mut Projection), With<crate::render::render_path::PathCamera>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    children: Query<&Children>,
    bones: Query<(&Name, &GlobalTransform)>,
    mut follows: Local<HashMap<i32, bool>>,
) {
    if !game.on {
        return;
    }
    let Ok((walker, at, object, tree, performer)) = walkers.single() else {
        return;
    };
    let feet = at.translation.z;
    let live = at.translation;
    // #34: control switched (0x00637220's FocusCameraOnObject, SetTarget; `OnTargetChanged` 0x007709B0), the view not
    // reset behind the new creature. In the tactical view the pan becomes the focus less the new creature's place, so
    // the view stays where it was; in the close view, within 15 m the pivot eases from the old creature over
    // max(0.3, 0.6 (1 - d / 15)) s (`BeginFocusEase` 0x007707D0), beyond it cuts.
    if let Some(from) = game.switched_from.take() {
        game.behind_of = Some(walker);
        if game.tactical()
            && let Some(focus) = game.focus
        {
            game.pan = (focus - at.translation).truncate();
            game.pan_kept = game.pan;
            game.easing = None;
        } else {
            // With an ease running it starts from the eased place (+0x160), not the old creature (0x007707D0).
            let from = game.eased_at.filter(|_| game.easing.is_some()).unwrap_or(from);
            let d = from.distance(at.translation);
            game.easing = (d < 15.0).then(|| (from, 0.0, (0.6 * (1.0 - d / 15.0)).max(0.3)));
        }
    }
    if game.snap > 0 {
        game.snap -= 1;
        game.easing = None;
        game.clear_pan();
    }
    // Its height (0x007EEA70): CCCreature::GetHeight 0x006A1A30 asked whether it is on the follow list (the controller's
    // list +0x34, SetObjectFollowed 0x007EED00). Off it, its appearance's; on it, or with no appearance, its `head` bone's
    // height over its model, 1.75 with none. The list is a creature under an effect whose row has CameraFollow (ApplyEffect
    // 0x007A0ED7, removal 0x007A0947; GRABBED alone in effects.gda) or giving a deathblow at a positional row (0x00746440,
    // 0x007473CA), found here from those, which last as long as its entries do.
    let o = object.and_then(|o| world.0.get(o.0));
    let followed = performer.is_some_and(crate::scripting::performer::Performer::camera_follows)
        || o.is_some_and(|o| {
            o.effects.iter().any(|e| {
                *follows.entry(e.kind).or_insert_with(|| {
                    install
                        .0
                        .worksheet_cell(136, e.kind, "CameraFollow")
                        .ok()
                        .and_then(|c| c.number())
                        .is_some_and(|f| f != 0.0)
                })
            })
        });
    let tall = match o.filter(|o| o.appearance > 0) {
        Some(o) if !followed => crate::world::level::appearance_height(
            &install.0,
            tree.map_or(o.appearance, |t| t.appearance),
            tree.map_or(0, |t| t.gender),
        ),
        _ => bone_under(walker, "head", &children, &bones).map_or(1.75, |head| head.z - feet),
    };
    // Reset behind the creature when it is new (an area entered): the yaw behind its facing, the
    // pitch lerp(45, 85, s), no pan; the zoom kept.
    if game.behind_of != Some(walker) {
        let facing = at.rotation.to_euler(EulerRot::ZYX).0;
        let forward = Vec2::new(-facing.sin(), facing.cos());
        game.yaw = (-forward.y).atan2(-forward.x);
        let s = game.scene();
        game.pitch = (TACTICAL_PITCH + (RESET_PITCH - TACTICAL_PITCH) * s).to_radians();
        game.clear_pan();
        game.target_was = None;
        game.focus = None;
        game.height = tall;
        game.behind_of = Some(walker);
        // The pull-in cleared (0x006C2350).
        game.pull = 0.0;
        game.release = 0.0;
        game.placed = None;
        game.reset = true;
        // The explore reset passes a step of 65505 s to the party's height (0x00770FF0, 0x00B07ECC): it snaps.
        game.party_z = None;
    }
    let dt = time.delta_secs();
    let d = tall - game.height;
    game.height += d.signum() * (d.abs() * dt / 0.15).min(d.abs());
    let t = game.toward_tactical();
    let s = game.scene();
    let height = game.height + (TACTICAL_HEIGHT - game.height) * t;
    let radius = s * CLOSE_RADIUS + (1.0 - s) * FAR_RADIUS;
    let pitch = game.pitch;
    let fov = (FOV_CLOSE + (FOV_TACTICAL - FOV_CLOSE) * t).to_radians();
    let size = windows
        .iter()
        .next()
        .map_or(Vec2::new(1920.0, 1080.0), |w| Vec2::new(w.width(), w.height()));
    let party = paragon_script::members_in_order(&world.0);
    let selected = paragon_script::selection(&world.0);
    let controlled = paragon_script::controlled(&world.0);
    let members: Vec<Vec3> = party
        .iter()
        .filter_map(|&m| world.0.get(m))
        .map(|o| Vec3::from(o.position))
        .collect();
    let watched = Watched {
        members: party
            .iter()
            .filter_map(|&m| Some((Vec3::from(world.0.get(m)?.position), selected.contains(&m))))
            .collect(),
        hostile_targets: party
            .iter()
            .filter_map(|&m| world.0.get(m)?.creature.attack_target)
            .collect::<bevy::platform::collections::HashSet<_>>()
            .into_iter()
            .filter(|&t| paragon_script::hostile_to(&world.0, controlled, t))
            .filter_map(|t| world.0.get(t).filter(|o| o.active))
            .map(|o| Vec3::from(o.position))
            .collect(),
    };
    // The party's height (0x00770030, each frame): toward the highest member's less the margin, never under the mean.
    if let Some(goal) = party_height(&members) {
        let z = game.party_z.unwrap_or(goal);
        let gap = goal - z;
        game.party_z = Some(z + gap.signum() * (gap.abs() / PARTY_EASE * dt).min(gap.abs()));
    }
    // The focus's height blended toward the party's as the view goes tactical (`UpdateFocus` 0x00771250).
    let focus_z = game.party_z.map_or(live.z, |z| live.z + (z - live.z) * t);
    let view = View {
        at: live,
        height,
        radius,
        pitch,
        yaw: game.yaw,
        fov,
        size,
        focus_z,
    };
    tactical_step(&mut game, &view, &watched, dt);
    // `StepFocusEase` (0x00771250's call, `VectorEase::Update` 0x0076F7F0): from where the ease began to the creature as it
    // stands, by `SineEaseVector` (0x0076EE60); while it runs that is the focus, with no pan or party's height.
    let eased = game.easing.map(|(from, done, length)| {
        let done = done + dt;
        let s = (done / length).min(1.0);
        let curve = (1.0 + (std::f32::consts::PI * s - std::f32::consts::FRAC_PI_2).sin()) * 0.5;
        game.easing = (s < 1.0).then_some((from, done, length));
        from.lerp(live, curve)
    });
    game.eased_at = eased;
    let focus = eased
        .filter(|_| game.easing.is_some())
        .unwrap_or((live.truncate() + game.pan).extend(focus_z));
    game.focus = Some(focus);
    game.target_was = Some(live.truncate());
    let pivot = focus + Vec3::Z * height;
    let raw = pivot + radius * Vec3::new(pitch.sin() * game.yaw.cos(), pitch.sin() * game.yaw.sin(), pitch.cos());
    let eye = game.pull_in(ground.as_deref(), raw, pivot, dt);
    // Bevy's (x, y, z) is the game's (x, z, -y).
    let bevy = |p: Vec3| Vec3::new(p.x, p.z, -p.y);
    for (mut camera, mut projection) in &mut cameras {
        *camera = Transform::from_translation(bevy(eye)).looking_at(bevy(pivot), Vec3::Y);
        if let Projection::Perspective(p) = projection.as_mut()
            && (p.fov - fov).abs() > 1e-4
        {
            p.fov = fov;
        }
    }
}
