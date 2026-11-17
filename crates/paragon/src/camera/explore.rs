//! The explore camera's two systems: `controls`, the player's turning, tilting, zooming and panning, and `place`, the
//! camera about its pivot over the walked creature, in the frame's order (`CameraControllerExplore::Update` 0x007714B0).
//!
//! The controls, the game's defaults: the wheel a tenth of z a notch; the right mouse held orbits
//! (and tilts close in), each through the engine's lag, 0.006 radians a mickey; A and D turn the
//! camera, ramping to 3 radians a second; W and S move the leader forward and back, Q and E strafe,
//! relative to the camera (in the tactical view too); the arrows pan the tactical view at 20 m/s. The keys are the
//! player's bindings, read as numbered inputs through the gate (input.rs).

use super::orbit::hold_cursor;
use super::tactical::ground_under;
use super::{CameraPose, CameraReset, CameraTarget, GameCamera, bone_under};
use crate::coords::to_bevy;
use crate::input::KeyMessage;
use crate::scripting::install_data::InstallData;
use crate::vector::{ToCore, ToGlam};
use bevy::camera_controller::free_camera::FreeCameraState;
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::window::{CursorOptions, PrimaryWindow};
use paragon_core::camera::{
    View, Watched, ZoomInput, read_input_edge_pan, read_input_pan, read_input_rate, read_input_tilt, read_input_zoom,
    tactical_step, wheel_notch,
};
use paragon_core::input::tables::NumberedInput;

/// The player's turning, tilting, zooming and panning; F between it and the free camera. The numbered inputs, through
/// the gate (input.rs): `MoveCameraLeft`/`Right` (26, 27), `ControlCamera<Up|Down|Left|Right>` (19 to 22, the
/// `PanCamera*` actions'), `ControlCameraZoomIn`/`Out` held (23, 24: Page Down, Page Up), `ControlCameraIncreasePitch`
/// and `DecreasePitch` (9, 10: Home and End, bound in code); the wheel's `CameraZoomInMessage` and
/// `CameraZoomOutMessage` (the `ZoomIn` and `ZoomOut` actions' scroll).
pub(super) fn controls(
    time: Res<Time<Real>>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    inputs: Res<crate::input::Inputs>,
    mut zooms: MessageReader<crate::input::KeyMessage>,
    orbit: Res<crate::input::controls::Orbit>,
    (buttons, mouse_options, platform): (
        Res<crate::input::controls::MouseButtons>,
        Res<crate::input::controls::MouseOptions>,
        Res<crate::Platform>,
    ),
    mut cursor: Query<&mut CursorOptions, With<PrimaryWindow>>,
    (windows, pointer, ground): (
        Query<&Window, With<PrimaryWindow>>,
        crate::input::controls::Pointer,
        crate::movement::ground::RayScene,
    ),
    cameras: Query<(&Camera, &GlobalTransform), With<crate::render::render_path::PathCamera>>,
    motion: Res<AccumulatedMouseMotion>,
    dialogue: Res<crate::conversation::dialogue::Dialogue>,
    mut world: ResMut<crate::scripting::ScriptWorld>,
    mut game: ResMut<GameCamera>,
    (mut free, mut targets): (Query<&mut FreeCameraState>, MessageWriter<CameraTarget>),
    mut talking: Local<bool>,
) {
    // F between the game's camera and the free one is the level viewer's: a debug switch, so a name typed in a field does not
    // take it.
    if debug_camera() && keys.just_pressed(KeyCode::KeyF) {
        let on = !game.is_on();
        game.set_on(on);
        if on {
            targets.write(CameraTarget::Entered);
        }
    }
    for mut state in &mut free {
        if state.enabled == game.on {
            state.enabled = !game.on;
        }
    }
    // After a conversation the zoom is snapped to the setting (CAMERA.md "After a conversation", `GameModeDialog::Leave`).
    if std::mem::replace(&mut *talking, dialogue.is_playing()) && !*talking {
        game.snap_zoom();
    }
    // The camera's mouse inputs are allowed by the explore and combat modes' groups alone (CameraControlMode 14 and
    // CameraPanMode 16, input/tables.rs; the buttons themselves are read raw, for the swap of the buttons).
    let mode_allows = world.0.interface.game_mode.is_explore_or_combat();
    // The orbit: the act button held and latched (controls.rs); the window's cursor is hidden and held only for it
    // (ReadInput calls PlatformWin32's slot 13 in the act button's branch alone, 0x007EDFFB).
    let look = mode_allows && mouse.pressed(buttons.act);
    let held = orbit.latched && look && game.on;
    hold_cursor(&mut game, held, &platform.0, &mut cursor);
    if !game.on {
        return;
    }
    game.read_input_trail(orbit.latched);
    let dt = time.delta_secs().max(1e-4);
    let pitch_mickeys = game.read_input_pitch_mickeys(held, motion.delta.y);
    // The explore update's order (0x007714B0): the view's switch (0x0076FBF0), then the base update's input and zoom.
    // The zoom (Camera::zoom_frame reads the exe): a wheel notch a message, the keys held notches a second.
    // The wheel's notches count only while the zoom-in key is up (`AddWheelZoomIn` 0x007EDB60: both test input 23).
    let wheel: f32 = zooms
        .read()
        .map(|m| match m {
            KeyMessage::CameraZoomIn => wheel_notch(1.0, inputs.is_down(NumberedInput::ControlCameraZoomIn)),
            KeyMessage::CameraZoomOut => wheel_notch(-1.0, inputs.is_down(NumberedInput::ControlCameraZoomIn)),
            _ => 0.0,
        })
        .sum();
    let notches = read_input_zoom(
        wheel,
        inputs.is_down(NumberedInput::ControlCameraZoomIn),
        inputs.is_down(NumberedInput::ControlCameraZoomOut),
        pitch_mickeys,
        mouse_options.zoom_sensitivity,
        dt,
    );
    // `ApplyOrbit` (0x0076EFA0), the controller's (explore and combat alone): the orbit started anew after a switch of mode,
    // before the rig's steps of it that Paragon makes here (the zoom's ease, the lag of the turn and tilt).
    if mode_allows {
        game.apply_orbit(&mut world.0.interface.rig_orbit);
    }
    game.zoom_frame(
        ZoomInput {
            notches,
            sensitivity: mouse_options.zoom_sensitivity,
            dialogue: dialogue.is_playing(),
        },
        ground.sweeps(),
        dt,
    );
    // The orbit: the act button held past its latch (controls.rs: 30 mickeys, the motion before it dropped), the
    // frame's whole mickeys as rates (ReadInput 0x007EDC60, see the module).
    let rate = |d: f32| read_input_rate(d, mouse_options.sensitivity, dt);
    let mut rate_x = if held { rate(motion.delta.x) } else { 0.0 };
    let rate_y = rate(pitch_mickeys);
    // A and D while no drag is on and the mouse turns nothing (0x007EE26D-0x007EE3F9): the turn's rate itself, at once
    // 0.1 and growing 3 a second to 1, A's negative (the view turned left).
    // Tested A first, `if A .. else if D`: with both down A wins.
    let turning = if inputs.is_down(NumberedInput::MoveCameraLeft) {
        -1.0
    } else {
        f32::from(u8::from(inputs.is_down(NumberedInput::MoveCameraRight)))
    };
    if let Some(turn) = game.key_turn(turning, orbit.latched, dialogue.is_playing(), rate_x, dt) {
        rate_x = turn;
    }
    let [rate_x, rate_y] = read_input_tilt(
        [rate_x, rate_y],
        [mouse_options.invert_x, mouse_options.invert_y],
        inputs.is_down(NumberedInput::ControlCameraIncreasePitch),
        inputs.is_down(NumberedInput::ControlCameraDecreasePitch),
    );
    game.orbit_frame(rate_x, rate_y, dt);
    game.pan_wanted = None;
    // The tactical view's pan (`CameraControllerExplore::TacticalStep` 0x00771060 → `PlayerPan` 0x007703F0): only with the
    // setting all the way out (+0x48 <= +0x64), and never with the act button held. ReadInput's pan (0x007EDC60): the arrows (x -1 left, 1 right; y 1 up, -1 down); with none, the
    // screen's edge within ScreenEdgePanningPixels (DebugOptions, 1, 0x006F9140) where `ScreenEdgePanning` is on and the
    // middle button is up (0x007EE515-0x007EE5D6); either moves the pan along the camera's flattened forward and right at
    // 20 m/s (0x00C0E020), the diagonal not normalised. With neither, the middle button held grabs the ground: the point
    // of the plane through the focus under the pixel it was pressed at follows the pointer (`PlayerPan`'s unprojections
    // onto that plane, its anchor +0xE0 and offset +0xF0).
    if game.setting > -1.0 {
        game.grab = None;
        return;
    }
    let arrows = read_input_pan(
        inputs.is_down(NumberedInput::ControlCameraLeft),
        inputs.is_down(NumberedInput::ControlCameraRight),
        inputs.is_down(NumberedInput::ControlCameraUp),
        inputs.is_down(NumberedInput::ControlCameraDown),
    );
    let middle = mode_allows && mouse.pressed(MouseButton::Middle);
    let at = pointer.position();
    // The cursor's pixel as `PlayerPan` reads it (`AxisPair` of input 43, 0x00770546 and 0x0077076C).
    let (x, y) = inputs.axis_pair(NumberedInput::CursorPosition);
    game.pan_cursor = [x, y];
    let cursor = match (at, windows.single()) {
        (Some(at), Ok(window)) => Some((
            (at * window.scale_factor()).into(),
            window.physical_size().as_vec2().into(),
        )),
        _ => None,
    };
    let way = Vec2::from(read_input_edge_pan(
        arrows,
        mode_allows && mouse_options.edge_panning,
        middle,
        cursor,
    ));
    if look {
        game.grab = None;
        return;
    }
    // An arrows' or an edge's pan leaves a grab as it is (`PlayerPan` 0x007704AC: neither +0xE0 nor +0xF0 is written).
    if way != Vec2::ZERO {
        game.player_pan_arrows(way.into(), dt);
        return;
    }
    // With no pan `TacticalStep` goes to `KeepInView` (0x00770BB0), which ends the grab (0x00770C10) when the party is in
    // sight: `paragon_core::camera::tactical_step`.
    if !middle {
        return;
    }
    let (Some((camera, eye)), Some(focus)) = (cameras.iter().find(|(c, _)| c.is_active), game.focus.glam()) else {
        game.pan_wanted = Some(game.pan);
        return;
    };
    // The mouse's movement as the inputs 17 and 18 read it (the device's ints, input/bindings.rs), which ReadInput hands
    // the pan only once the button's hold is latched (0x007EDF58..0x007EE098): before that the pan is (0, 0).
    let moved = if orbit.latched {
        motion.delta.as_ivec2()
    } else {
        IVec2::ZERO
    };
    // Both points unprojected by the camera as it stands: the pan moved since the press moves both alike, so their
    // difference is the grab's whole offset from the pan it holds.
    game.player_pan_drag([x, y], [moved.x, moved.y], |[x, y]| {
        ground_under(camera, eye, pointer.logical(x, y), focus.z).map(|g| g.core())
    });
}

/// `OnZoomChanged`'s tutorial event (0x007EE680, past its clamp: 0x007EE6F8..0x007EE733): `TutorialControl::SendEvent(0x429, 0)` on
/// the module's control, which a training step waiting for it (the Fade's first, `genev_tutorial` session 1) takes as its end.
pub(super) fn on_zoom_changed(
    mut game: ResMut<GameCamera>,
    mut world: ResMut<crate::scripting::ScriptWorld>,
    install: Res<crate::world::level::Install>,
    mut cache: ResMut<crate::scripting::ScriptCache>,
    talks: Option<Res<crate::conversation::dialogue::Talks>>,
) {
    if game.take_zoom_event() {
        crate::scripting::with_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
            f.send_training_event(ZOOM_TRAINING_EVENT, None)
        });
    }
}

/// `EVENT_TYPE_TRAINING_ZOOM_IN` (script.ldf), the event number `OnZoomChanged` pushes (0x007EE72E).
const ZOOM_TRAINING_EVENT: i32 = 0x429;

/// F switches the game's camera and the free one only where `PARAGON_DEBUG_CAMERA` is set.
fn debug_camera() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("PARAGON_DEBUG_CAMERA").is_some())
}

/// The camera about its pivot over the walked creature, from its own transform this frame: the pose it works out goes to
/// [`CameraPose`], which the active rig shows or covers.
pub(crate) fn place(
    time: Res<Time<Real>>,
    install: Res<crate::world::level::Install>,
    world: Res<crate::scripting::ScriptWorld>,
    ground: crate::movement::ground::RayScene,
    mut game: ResMut<GameCamera>,
    walkers: Query<
        (
            Entity,
            &Transform,
            Option<&crate::scripting::ScriptObject>,
            Option<&crate::world::level::ClipTree>,
        ),
        (
            With<crate::movement::follow::Controlled>,
            Without<crate::render::render_path::PathCamera>,
        ),
    >,
    mut pose: ResMut<CameraPose>,
    (cutoff, clip): (Res<super::cutoff::Cutoff>, Res<super::projection::SceneClip>),
    windows: Query<&Window, With<PrimaryWindow>>,
    children: Query<&Children>,
    bones: Query<(&Name, &GlobalTransform)>,
    mut targets: MessageReader<CameraTarget>,
    mut resets: MessageWriter<CameraReset>,
    mut waiting: Local<Vec<CameraTarget>>,
    mut heights: Local<HashMap<(i32, i32), f32>>,
) {
    // What happened to the target waits for a creature to be followed; with the game's camera off, it does not matter.
    waiting.extend(targets.read().copied());
    if !game.on {
        waiting.clear();
        return;
    }
    let Ok((walker, at, object, tree)) = walkers.single() else {
        return;
    };
    let feet = at.translation.z;
    let live = at.translation;
    // Its height (0x007EEA70): CCCreature::GetHeight 0x006A1A30 asked whether it is on the follow list (the controller's
    // list +0x34, SetObjectFollowed 0x007EED00). Off it, its appearance's; on it, or with no appearance, its `head` bone's
    // height over its model, 1.75 with none. The list is core's `camera_followed`: a creature under an effect whose row has
    // CameraFollow (ApplyEffect 0x007A0ED7, removal 0x007A0947; GRABBED alone in effects.gda) or giving a deathblow at a
    // placement (0x00746440, 0x007473CA).
    let o = object.and_then(|o| world.0.get(o.0));
    let followed = object.is_some_and(|o| world.0.interface.camera_followed.contains(&o.0));
    // `paragon_core::world::objects::creature_get_height` chooses; the appearance's height is read only where it is asked.
    let appearance = o.filter(|o| o.appearance > 0 && !followed).map(|o| {
        let (appearance, gender) = tree.map_or((o.appearance, 0), |t| (t.appearance, t.gender));
        *heights
            .entry((appearance, gender))
            .or_insert_with(|| crate::world::level::appearance_height(&install.0, appearance, gender))
    });
    let head = if appearance.is_some() {
        None
    } else {
        bone_under(walker, "head", &children, &bones).map(|head| head.z - feet)
    };
    let tall = paragon_core::world::objects::creature_get_height(appearance, followed, head);
    // `GameModeExplore::RetargetCamera` (0x0070BDF0, slot 24, called by `Explore::Enter` 0x0070E820 and so by combat's 0x0076E5B0)
    // is `SetTarget(controlled)`, `SyncZoomToScene` (0x0076FD70), then `FlagSteeringReset` (0x0070AB00). The first is `mark_controlled`'s
    // message below (it follows the controlled creature every frame, so an enter finds the camera on it, as a `SetTarget` of the
    // creature it already has does nothing), the second is this system's every frame (the scene's zoom, the room level, the focus).
    // FlagSteeringReset sets the byte 0x00C371B8, which nothing clears (a reference scan: the writer and one reader), and while
    // it is set `PlayerSteering::UpdateDirection` (0x00763CD0, at 0x00763E5B) skips the idle leader's turn to the camera's way
    // (0x00763FFA): ported in movement/steer.rs (`steering_reset`), the turn gone from the first explore entered.
    // The party in order, each with whether it is selected (`CollectActivePartyMembers` 0x00770E80): the reset's and the
    // update's.
    let collected = paragon_core::camera::collect_active_party_members(&world.0);
    let members: Vec<(paragon_core::math::Vec3, bool)> = collected
        .iter()
        .filter_map(|&(m, selected)| Some((world.0.get(m)?.position, selected)))
        .collect();
    for target in waiting.drain(..) {
        match target {
            // #34: control switched (0x00637220's FocusCameraOnObject, SetTarget; `OnTargetChanged` 0x007709B0): the rule is
            // `Camera::target_switched`.
            CameraTarget::Switched { from } => game.target_switched(from.core(), live.core()),
            // `SnapToTarget` (0x0076FCE0).
            // The followed creature is the walker found above (`FindCreature` of the controller's target).
            CameraTarget::Snap => game.snap_to_target(live.core()),
            // `CameraRig::ClearPullIn` (0x006C2350), from `SetCollisionMode` (called by `GameModeLoading::Enter` at 0x006C596D).
            CameraTarget::ClearPullIn => game.clear_pull_in(), // CALL ClearPullIn 0x006C2350 at 0x006C289E
            // Reset behind the creature when it is new (an area entered), `Camera::target_entered`.
            CameraTarget::Entered => {
                game.target_entered(at.rotation.to_euler(EulerRot::ZYX).0, tall, &members);
                resets.write(CameraReset);
            }
            // `GameModeLoading::BeginFade` (0x006C60F0): the reset with the zoom synced and the eases ended,
            // `Camera::begin_fade`.
            CameraTarget::Faded => {
                game.begin_fade(at.rotation.to_euler(EulerRot::ZYX).0, tall, &members, live.core());
                resets.write(CameraReset);
            }
        }
    }
    // The controller's update runs only in explore and combat (`GameModeExplore::UpdateCamera` 0x0070B6C0, which combat
    // inherits, calls the explore controller's +0x1C); every other mode's (`GameMode::UpdateCamera` 0x006942C0: dialog,
    // cutscene, a screen, the picker, the dead, ...) updates the rig alone, so the explore camera stands as it was, its
    // eases and zoom held, until the game comes back to explore. The target's changes above still reach it.
    if !world.0.interface.game_mode.is_explore_or_combat() {
        return;
    }
    let dt = time.delta_secs();
    game.update_target_height(tall, dt);
    // The pivot's height: the switch's ramp while it runs, else the camera's (`GetPivotOffset` 0x0076F640).
    game.step_height_ramp(dt);
    // `SyncZoomToScene` (0x0076FD70) gives the controller its level's kind (+0x9D, `IsCurrentAreaRoomLevel`).
    game.room_level = cutoff.rooms();
    let t = game.toward_tactical();
    let height = game.get_pivot_offset();
    let radius = game.get_orbit_radius();
    let pitch = game.pitch;
    // The rig's field of view, as `UpdateFieldOfView` (0x0076F120, in `Camera::zoom_frame`) set it this frame.
    let fov = game.fov.to_radians();
    let size = windows
        .iter()
        .next()
        .map_or(Vec2::new(1920.0, 1080.0), |w| Vec2::new(w.width(), w.height()));
    let party: Vec<u32> = collected.iter().map(|&(m, _)| m).collect();
    let controlled = paragon_core::game::party::selection::controlled(&world.0);
    // The hostile targets are only the tactical view's (`TacticalStep` returns before them otherwise).
    let hostile_targets = if game.setting > -1.0 {
        Vec::new()
    } else {
        party
            .iter()
            .filter_map(|&m| world.0.get(m)?.creature.attack_target)
            .collect::<bevy::platform::collections::HashSet<_>>()
            .into_iter()
            .filter(|&t| paragon_core::game::combat::hostile_to(&world.0, controlled, t))
            .filter_map(|t| world.0.get(t).filter(|o| o.active))
            .map(|o| o.position)
            .collect()
    };
    // Each one's radius, `CCCreature::PersonalSpace` (0x006A21A0), the appearance's PerSpace (`PartyInView` 0x00770230).
    let data = InstallData::new(&install.0, None);
    let space_of = |id: u32| {
        paragon_core::game::combat::attack::per_space_of(Some(&data), world.0.get(id).map_or(0, |o| o.appearance))
    };
    let spaces = party
        .iter()
        .filter(|&&m| world.0.get(m).is_some())
        .map(|&m| space_of(m))
        .collect();
    let watched = Watched {
        members,
        spaces,
        hostile_targets,
    };
    game.step_party_height(&watched.members, dt);
    // The focus's height blended toward the party's as the view goes tactical (`UpdateFocus` 0x00771250).
    let focus_z = game.party_z.map_or(live.z, |z| live.z + (z - live.z) * t);
    let view = View {
        at: live.core(),
        height,
        radius,
        pitch,
        yaw: game.yaw,
        fov,
        // The near plane the scene camera has now (its in-front test, `ProjectToScreen` 0x00465BB0).
        near: clip.near,
        size: size.into(),
        focus_z,
        space: space_of(controlled),
    };
    tactical_step(&mut game, &view, &watched, ground.sweeps(), dt);
    // The rest of `UpdateFocus` (0x00771250): the ease's place, or the creature's with the pan and the party's height.
    let focus = game.update_focus(live.core(), dt);
    crate::camera::publish_focus(game.focus);
    let focus = focus.glam();
    // The explore update's last step before the rig's: a blocked tactical view lets go (`ReleaseBlockedTactical` 0x0076FBC0).
    game.release_blocked_tactical(ground.sweeps());
    let pivot = focus + Vec3::Z * height;
    // The orbit's place, the rig's trail with it (`CameraRig::UpdateOrbit` 0x006C2C20).
    let raw = game.update_orbit(pivot.core(), radius, dt);
    let eye = game.pull_in(ground.sweeps(), raw, pivot.core(), dt).glam();
    pose.set_explore(
        Transform::from_translation(to_bevy(eye)).looking_at(to_bevy(pivot), Vec3::Y),
        fov,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::controls::{MouseButtons, MouseOptions, Orbit};
    use paragon_core::camera::ease_zoom;
    use paragon_core::gui::GameMode;
    use std::time::{Duration, Instant};

    /// Fixture: the frame's length on the frame's clock.
    const FRAME: Duration = Duration::from_millis(50);

    /// The explore camera's `controls` in the explore mode with the orbit held, nothing pressed, and the world's clock
    /// paused: what the game's pause leaves (`FrameUpdate` 0x005D7560 jumps over `WorldTimer::Advance` alone, 0x005D757E).
    fn paused_app(start: Instant) -> App {
        let mut app = App::new();
        let mut world = crate::scripting::ScriptWorld::default();
        world.0.interface.game_mode = GameMode::Explore;
        world.0.interface.rig_orbit = true;
        let mut game = GameCamera::default();
        game.set_on(true);
        app.insert_resource(world)
            .insert_resource(game)
            .insert_resource(Time::<Real>::new(start))
            .insert_resource(crate::frame::world_clock())
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<crate::input::Inputs>()
            .init_resource::<Orbit>()
            .insert_resource(MouseButtons {
                act: MouseButton::Right,
                select: MouseButton::Left,
            })
            .insert_resource(MouseOptions {
                sensitivity: 1.0,
                invert_x: false,
                invert_y: false,
                zoom_sensitivity: 2.0,
                edge_panning: false,
            })
            .init_resource::<crate::Platform>()
            .init_resource::<AccumulatedMouseMotion>()
            .init_resource::<crate::conversation::dialogue::Dialogue>()
            .add_message::<KeyMessage>()
            .add_message::<CameraTarget>()
            .add_systems(Update, controls);
        app.world_mut().resource_mut::<Time<Virtual>>().pause();
        app
    }

    /// The camera's clock is the frame's, not the world's: `CClientExoApp::FrameUpdate` (0x005D7560) reads the frame
    /// clock's step (`EclipseGame` +0xB4, its slot 2, at 0x005D759B) whether or not the game is paused, and hands it to
    /// `GameModeController::Update` (0x00641F90), whose mode runs the controller and the rig with it
    /// (`GameModeExplore::UpdateCamera` 0x0070B6C0). So in a pause the zoom still eases to the setting, by the frame's
    /// seconds.
    #[test]
    fn frame_update_0x005d7560_the_zoom_eases_by_the_frames_clock_while_the_game_is_paused() {
        let start = Instant::now();
        let mut app = paused_app(start);
        {
            let mut game = app.world_mut().resource_mut::<GameCamera>();
            game.zoom = 1.0;
            game.setting = 0.6;
        }
        // The first update gives the frame's clock its start: a step of nothing, which the system floors.
        app.world_mut().resource_mut::<Time<Real>>().update_with_instant(start);
        app.update();
        let (mut zoom, mut speed) = {
            let game = app.world().resource::<GameCamera>();
            (game.zoom, game.zoom_speed)
        };
        app.world_mut()
            .resource_mut::<Time<Real>>()
            .update_with_instant(start + FRAME);
        app.update();
        assert_eq!(app.world().resource::<Time<Virtual>>().elapsed_secs(), 0.0);
        ease_zoom(&mut zoom, &mut speed, 0.6, FRAME.as_secs_f32());
        let game = app.world().resource::<GameCamera>();
        assert!(game.zoom < 1.0, "the zoom stood still under the pause");
        assert!((game.zoom - zoom).abs() < 1e-4, "{} against {zoom}", game.zoom);
    }
}
