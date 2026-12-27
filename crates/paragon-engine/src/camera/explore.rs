//! The camera's frame: `update_camera`, the one system that runs the rig. In the explore and combat modes it hands
//! `paragon_core::camera::update` the frame's input, the followed creature, the party and the scene's answers
//! (`GameModeExplore::UpdateCamera` 0x0070B6C0: the controller's update, then the rig's); in every other mode it
//! updates the rig alone (`GameMode::UpdateCamera` 0x006942C0), after that mode's own system has placed it.
//!
//! The controls, the game's defaults: the wheel a tenth of the zoom a notch; the right mouse held orbits (and tilts
//! close in), each through the rig's lag, 0.006 radians a mickey; A and D turn the camera, with the turn rate ramping
//! by 3/s up to 1; the arrows pan the tactical view at 20 m/s. The keys are the player's bindings, read as numbered
//! inputs through the gate (input.rs).

use super::orbit::hold_cursor;
use super::tactical::ground_under;
use super::{CameraTarget, CameraZoomedIn, GameCamera, RoofTest};
use crate::input::KeyMessage;
use crate::scripting::install_data::{InstallData, as_data};
use crate::scripting::rules;
use crate::vector::ToCore;
use bevy::camera_controller::free_camera::FreeCameraState;
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use bevy::window::{CursorOptions, PrimaryWindow};
use paragon_core::camera::{Around, CollisionMode, Frame, Input, Member, Options, Party, Target, Told, wheel_notch};
use paragon_core::game::combat::{CreatureData, hostile_to_components};
use paragon_core::game::party::PartyData;
use paragon_core::gui::tutorials::send_training_event;
use paragon_core::input::bindings::NO_CURSOR_POINT;
use paragon_core::input::tables::NumberedInput;
use paragon_core::world::state::object::Object;
use paragon_core::world::state::object::model_state::ModelState;
use paragon_core::world::state::object::place::Place;
use paragon_core::world::state::object_table::Objects;

/// The input's side of a camera frame: the keys and buttons, the mouse's movement, the wheel's messages, the look latch
/// (stepped again by the tactical step's read) and the options.
#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct CameraInput<'w, 's> {
    keys: Res<'w, ButtonInput<KeyCode>>,
    inputs: Res<'w, crate::input::Inputs>,
    zooms: MessageReader<'w, 's, KeyMessage>,
    orbit: ResMut<'w, crate::input::controls::Orbit>,
    options: Res<'w, crate::input::controls::MouseOptions>,
    motion: Res<'w, AccumulatedMouseMotion>,
    pointer: crate::input::controls::Pointer<'w, 's>,
    windows: Query<'w, 's, &'static Window, With<PrimaryWindow>>,
    controller: Option<Res<'w, crate::input::controller::ControllerState>>,
    controller_config: Option<Res<'w, crate::input::controller::ControllerConfig>>,
}

/// The followed creature and what its height is read from.
#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct Followed<'w, 's> {
    walkers: Query<
        'w,
        's,
        (
            Entity,
            &'static Transform,
            Option<&'static crate::scripting::Draws>,
            Option<&'static crate::world::level::creature_spawn::ClipTree>,
        ),
        (
            With<crate::movement::follow::Controlled>,
            Without<crate::render::render_path::PathCamera>,
        ),
    >,
    children: Query<'w, 's, &'static Children>,
    names: Query<'w, 's, &'static Name>,
    /// The head's place brought up to date, as `GetHeight` reads it ([`crate::transforms::head_transform`]): the camera
    /// runs before the frame's propagation.
    transforms: bevy::transform::helper::TransformHelper<'w, 's>,
    install: Option<Res<'w, crate::world::level::Install>>,
    heights: Local<'s, HashMap<(i32, i32), f32>>,
    mod_camera: Option<ResMut<'w, paragon_plugin::camera::ModCameraDirector>>,
    saved_free_rig: Local<'s, Option<([f32; 4], paragon_core::math::Quat, f32)>>,
}

/// The script's zoom (`SetZoomLevel`, `ScriptCommand::SETCAMERAZOOM` 0x00666790) taken from the world's state for the
/// camera's frame ([`update_camera`]); the interface is marked changed only where there was one.
pub(super) fn take_script_zoom(mut interface: ResMut<paragon_core::gui::Interface>) -> Option<f32> {
    if interface.camera_zoom.is_some() {
        interface.camera_zoom.take()
    } else {
        None
    }
}

/// What the camera's frame reads of the rules' world besides the objects by their ids: the active party in order, each
/// with whether it is selected (`CollectActivePartyMembers` 0x00770E80), and the places of the active hostile targets
/// the party's members attack, which the tactical view alone takes (`TacticalStep` 0x00771060 returns before them
/// otherwise).
pub(super) struct CameraRules {
    collected: Vec<(u32, bool)>,
    hostile: Vec<paragon_core::math::Vec3>,
}

/// The Bevy resources and components read by [`camera_rules`]: the active party and selection, group hostility, and the
/// creatures' combat targets, standing, activity and positions.
#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct CameraRulesWorld<'w, 's> {
    active_party: Res<'w, paragon_core::world::ActiveParty>,
    party: Res<'w, paragon_core::game::party::PartyData>,
    hostility: Res<'w, paragon_core::world::creature::group_hostility::GroupHostility>,
    objects: Res<'w, paragon_core::world::state::object_table::Objects>,
    kinds: Query<'w, 's, &'static paragon_core::world::state::object::Object>,
    creatures: Query<'w, 's, &'static paragon_core::game::combat::CreatureData>,
    standings: Query<'w, 's, &'static paragon_core::world::state::standing::Standing>,
    activities: Query<'w, 's, &'static paragon_core::world::state::activity::Activity>,
    places: Query<'w, 's, &'static paragon_core::world::state::object::place::Place>,
}

impl CameraRulesWorld<'_, '_> {
    /// Whether `a` and `b` are hostile (`IsObjectHostile` 0x0064B900, core's `combat::hostile_to`).
    fn hostile_to(&self, a: u32, b: u32) -> bool {
        let (Some(ea), Some(eb)) = (self.objects.entity(a), self.objects.entity(b)) else {
            return false;
        };
        let (Ok(oa), Ok(ob)) = (self.kinds.get(ea), self.kinds.get(eb)) else {
            return false;
        };
        let (Ok(sa), Ok(sb)) = (self.standings.get(ea), self.standings.get(eb)) else {
            return false;
        };
        hostile_to_components(&self.hostility, (oa, sa), (ob, sb))
    }
}

/// The rules' world read for the camera's frame ([`CameraRules`]), the script's zoom handed on.
pub(super) fn camera_rules(
    In(zoom): In<Option<f32>>,
    world: CameraRulesWorld,
    mut targets: Local<HashSet<u32>>,
) -> (Option<f32>, CameraRules) {
    let controlled = paragon_core::game::party::selection::controlled(&world.party);
    let has_party = world
        .objects
        .entity(world.active_party.0)
        .and_then(|entity| world.kinds.get(entity).ok())
        .is_some();
    let collected =
        paragon_core::game::party::membership::collect_active_party_members(has_party.then_some(&*world.party));
    targets.clear();
    targets.extend(collected.iter().filter_map(|&(member, _)| {
        world
            .objects
            .entity(member)
            .and_then(|entity| world.creatures.get(entity).ok())?
            .combat
            .attack_target()
    }));
    let hostile = if targets.is_empty() {
        Vec::new()
    } else {
        targets
            .iter()
            .copied()
            .filter(|&target| world.hostile_to(controlled, target))
            .filter_map(|target| {
                let entity = world.objects.entity(target)?;
                world
                    .activities
                    .get(entity)
                    .ok()
                    .is_some_and(|activity| activity.active)
                    .then(|| world.places.get(entity).ok().map(|place| place.position))?
            })
            .collect()
    };
    (zoom, CameraRules { collected, hostile })
}

/// The camera's frame (see the module). The numbered inputs, through the gate (input.rs): `MoveCameraLeft`/`Right` (26,
/// 27), `ControlCamera<Up|Down|Left|Right>` (19 to 22), `ControlCameraZoomIn`/`Out` held (23, 24),
/// `ControlCameraIncreasePitch` and `DecreasePitch` (9, 10); the wheel's `CameraZoomInMessage` and
/// `CameraZoomOutMessage`, which the explore mode's handlers alone take (0x0070BD70, 0x0070BD90): in another mode the
/// notches are dropped.
///
/// The last of three piped steps: the script's zoom taken from the world's state ([`take_script_zoom`]), the party read
/// from the rules' world ([`camera_rules`]), then this, which reads the objects by their ids or through their drawings.
pub(super) fn update_camera(
    In((script_zoom, read)): In<(Option<f32>, CameraRules)>,
    time: Res<Time<crate::frame::Frame>>,
    mut input: CameraInput,
    platform: Res<crate::Platform>,
    mut cursor: Query<&mut CursorOptions, With<PrimaryWindow>>,
    ground: Option<Res<crate::movement::ground::Ground>>,
    cameras: Query<(&Camera, &GlobalTransform), With<crate::render::render_path::PathCamera>>,
    (table, party_data): (Res<Objects>, Res<PartyData>),
    (objects, places, models, creatures): (Query<&Object>, Query<&Place>, Query<&ModelState>, Query<&CreatureData>),
    (controller, interface): (
        Res<paragon_core::game_modes::game_mode_controller::GameModeController>,
        Res<paragon_core::gui::Interface>,
    ),
    (mut game, settings): (ResMut<GameCamera>, Option<Res<crate::settings::Settings>>),
    mut followed: Followed,
    (cutoff, clip): (Res<super::cutoff::Cutoff>, Res<super::projection::SceneClip>),
    mut free: Query<&mut FreeCameraState>,
    mut targets: MessageReader<CameraTarget>,
    (mut roofs, mut zoomed): (MessageWriter<RoofTest>, MessageWriter<CameraZoomedIn>),
    (mut waiting, mut party): (Local<Vec<CameraTarget>>, Local<Party>),
) {
    // What happened to the target waits for a creature to be followed; the pull-in's clear is the rig's alone
    // (`CameraRig::SetCollisionMode(0, true)` 0x006C2890 from a mode's enter, which asks for no target) and the reset's
    // request the controller's alone (`RequestCameraReset` 0x006949C0), each made as it is read.
    for &message in targets.read() {
        match message {
            CameraTarget::ClearPullIn => game.rig.set_collision_mode(CollisionMode::Off, true),
            CameraTarget::Reset => game.controller.request_reset(),
            _ => waiting.push(message),
        }
    }
    // F between the game's camera and the free one is the level viewer's: a debug switch, so a name typed in a field
    // does not take it.
    if settings.is_some_and(|s| s.diagnostics.debug_camera) && input.keys.just_pressed(KeyCode::KeyF) {
        let on = !game.is_on();
        game.set_on(on);
        if on {
            waiting.push(CameraTarget::Entered);
        }
    }
    for mut state in &mut free {
        if state.enabled == game.is_on() {
            state.enabled = !game.is_on();
        }
    }
    // SetZoomLevel's value (`ScriptCommand::SETCAMERAZOOM` 0x00666790) is the controller's, in whatever mode it comes.
    if let Some(zoom) = script_zoom {
        game.controller.set_script_zoom(zoom);
    }
    let explore = controller.mode().is_explore_or_combat();
    // Direct free-camera takeover by a mod (e.g., Photo Cam): bypass explore controller, apply pose & FOV directly,
    // hold/release OS cursor as requested, and restore exact prior rig pose + FOV on release.
    let free_pose = followed.mod_camera.as_deref().and_then(|d| match d.target() {
        Some(paragon_plugin::camera::CameraFocusTarget::Free(pose)) => Some(pose),
        _ => None,
    });
    if let Some(pose) = free_pose {
        if followed.saved_free_rig.is_none() {
            *followed.saved_free_rig = Some((game.rig.place, game.rig.orientation, game.rig.fov));
        }
        if let Some(d) = followed.mod_camera.as_deref_mut() {
            let _ = d.take_changed();
        }
        if game.cursor_held != pose.hold_cursor {
            hold_cursor(&mut game, pose.hold_cursor, platform.0, &mut cursor);
        }
        let fwd = paragon_core::math::Vec3::new(
            pose.heading.cos() * pose.pitch.cos(),
            pose.heading.sin() * pose.pitch.cos(),
            pose.pitch.sin(),
        );
        // Write the rig pose directly instead of calling `show_looking` (whose `set_orientation(..., 0.0, false)`
        // runs `update_blends(0.0)` and would invoke explore mode's active `LookAt` behaviour, overriding free-look
        // orientation back onto the selected character).
        game.rig.place = [pose.eye.x, pose.eye.y, pose.eye.z, 0.0];
        game.rig.orientation = paragon_core::camera::camera_rig::looking_along(fwd);
        game.rig.fov = pose.fov_degrees;
        game.written = true;
        // Drain any explore zoom messages so they don't accumulate while in free-cam.
        for _ in input.zooms.read() {}
        return;
    } else if let Some((place, orientation, fov)) = followed.saved_free_rig.take() {
        game.rig.place = place;
        game.rig.orientation = orientation;
        game.rig.fov = fov;
        game.written = true;
    }

    let look = explore && input.inputs.is_down(NumberedInput::CameraControlMode);
    let held = input.orbit.latched && look && game.is_on();
    if game.cursor_held != held {
        hold_cursor(&mut game, held, platform.0, &mut cursor);
    }
    let zoom_in = input.inputs.is_down(NumberedInput::ControlCameraZoomIn);
    let wheel: i32 = input
        .zooms
        .read()
        .map(|message| match message {
            KeyMessage::CameraZoomIn => wheel_notch(1, zoom_in),
            KeyMessage::CameraZoomOut => wheel_notch(-1, zoom_in),
            _ => 0,
        })
        .sum();
    if !game.is_on() {
        waiting.clear();
        return;
    }
    let dt = time.delta_secs();
    let place_of = |id| places.get(table.entity(id)?).ok();
    let find = |id| {
        let entity = table.entity(id)?;
        let object = objects.get(entity).ok()?;
        let place = places.get(entity).ok()?;
        let paragon_core::math::Vec3 { x, y, z } = place.position;
        object.kind.is_object().then_some([x, y, z, 0.0])
    };
    let make_around = || Around {
        scene: ground.as_deref().map(|g| g as &dyn paragon_core::camera::Sweeps),
        find: &find,
    };
    let game = &mut *game;
    // Explore target messages (`Entered`, `Switched`, `Snap`, `CenterBehind`, `ToggleTactical`) settle or retarget
    // the explore controller and rig. Never drain them while another mode owns the rig (e.g., an area-enter
    // conversation or cutscene that started before the controlled creature's drawing finished spawning): running
    // `settle` in `Dialog`/`Cutscene` after `switch_mode` called `clear_behaviours` would re-install explore's
    // `Orbit` and `LookAt` behaviours onto the rig, causing `CameraRig::set_orientation(..., 0.0, false)`'s
    // `update_blends(0.0)` to override every cutscene camera's orientation back onto the hero. `GameMode::Loading`
    // is still allowed to settle (`GameModeLoading::Enter` 0x006C5950 / `BeginFade` 0x006C60F0), because leaving
    // `Loading` runs `switch_mode` -> `clear_behaviours`.
    let accepts_targets = explore || controller.mode() == paragon_core::gui::GameMode::Loading;
    if explore || (accepts_targets && !waiting.is_empty()) {
        let controlled = paragon_core::game::party::selection::controlled(&party_data);
        let install = followed.install.as_deref();
        let data = InstallData::of(install.map(|i| &*i.0));
        let space_of = |id: u32| {
            let data = as_data(data.as_ref());
            paragon_core::game::combat::attack::reach::per_space_of(
                data.unwrap_or(&paragon_core::game::NoTables),
                table
                    .entity(id)
                    .and_then(|e| models.get(e).ok())
                    .map_or(0, |o| o.appearance),
            )
        };
        let pan = explore && input.inputs.is_down(NumberedInput::CameraPanMode);
        let pan_up = input.inputs.is_down(NumberedInput::ControlCameraUp);
        let pan_down = input.inputs.is_down(NumberedInput::ControlCameraDown);
        let pan_left = input.inputs.is_down(NumberedInput::ControlCameraLeft);
        let pan_right = input.inputs.is_down(NumberedInput::ControlCameraRight);
        let pan_input = explore && (pan || pan_up || pan_down || pan_left || pan_right);
        let mut mod_released = false;
        let mod_focus = followed.mod_camera.as_deref_mut().and_then(|director| {
            if pan_input && director.target().is_some() {
                director.release();
                mod_released = true;
            }
            let changed = director.take_changed();
            let desired_yaw = director.desired_yaw();
            let (target, creature) = match director.target()? {
                paragon_plugin::camera::CameraFocusTarget::Creature(id) => {
                    let place = place_of(id)?;
                    (
                        Target {
                            place: place.position,
                            forward: paragon_core::math::Vec3::from_angle(place.facing()),
                            height: 1.7,
                            space: space_of(id),
                        },
                        Some(id),
                    )
                }
                paragon_plugin::camera::CameraFocusTarget::Point(pos) => (
                    Target {
                        place: pos,
                        forward: paragon_core::math::Vec3::new(0.0, 1.0, 0.0),
                        height: 1.2,
                        space: 0.5,
                    },
                    None,
                ),
                paragon_plugin::camera::CameraFocusTarget::Free(_) => return None,
            };
            Some(ModFocus {
                target,
                changed,
                creature,
                desired_yaw,
            })
        });
        let target = mod_focus.map(|m| m.target).or_else(|| {
            followed.walkers.single().ok().map(|(walker, at, object, tree)| {
                // Its height (`UpdateTargetHeight` 0x007EEA70, core's `followed_height`): its apr_base row read from the
                // install (none before it is read), the row's height kept by row and gender, the `head` bone's height over its
                // model.
                let o = object.and_then(|d| objects.get(d.0).ok());
                let on_list = o.is_some_and(|o| interface.camera_followed.contains(&o.id));
                let sized = o
                    .zip(object)
                    .and_then(|(_, d)| creatures.get(d.0).ok())
                    .and_then(|c| c.appearance_height);
                let row = install
                    .and(object.and_then(|d| models.get(d.0).ok()))
                    .map_or(0, |m| m.appearance);
                let apr_height = || {
                    let install = install.expect("a row above 0 is read with the install");
                    let (appearance, gender) = tree.map_or((row, 0), |t| (t.appearance, t.gender));
                    *followed.heights.entry((appearance, gender)).or_insert_with(|| {
                        crate::world::level::creature_spawn::appearance_height(&install.0, appearance, gender)
                    })
                };
                let head = || {
                    crate::transforms::head_transform(walker, &followed.children, &followed.names, &followed.transforms)
                        .map(|head| crate::coords::to_game(head).z - at.translation.z)
                };
                let facing = at.rotation.to_euler(EulerRot::ZYX).0;
                let (sin, cos) = f64::from(facing).sin_cos();
                Target {
                    place: at.translation.core(),
                    forward: paragon_core::math::Vec3::new(-sin as f32, cos as f32, 0.0),
                    height: paragon_core::world::objects::followed_height(on_list, row, sized, apr_height, head),
                    space: space_of(controlled),
                }
            })
        });
        // The active party in order, each with whether it is selected (`CollectActivePartyMembers` 0x00770E80), and the
        // hostile targets, which only the tactical step at -1 reads (`KeepInView` 0x00770BB0 from `TacticalStep`
        // 0x00771060).
        let CameraRules { collected, hostile } = read;
        party.members.clear();
        party.members.extend(collected.iter().filter_map(|&(member, selected)| {
            Some(Member {
                place: place_of(member)?.position,
                selected,
                space: space_of(member),
            })
        }));
        party.hostile_targets = hostile;
        let window = input.windows.single().ok();
        let (x, y) = input.inputs.axis_pair(NumberedInput::CursorPosition);
        let pointer = &input.pointer;
        let under = |pixel: [i32; 2], z: f32| {
            let (camera, eye) = cameras.iter().find(|(c, _)| c.is_active)?;
            ground_under(camera, eye, pointer.logical(pixel[0], pixel[1]), z).map(ToCore::core)
        };
        let frame = Frame {
            input: Input {
                look,
                pan,
                latched: input.orbit.latched,
                mouse: [input.motion.delta.x.round() as i32, input.motion.delta.y.round() as i32],
                wheel,
                zoom_in,
                zoom_out: input.inputs.is_down(NumberedInput::ControlCameraZoomOut),
                turn_left: input.inputs.is_down(NumberedInput::MoveCameraLeft),
                turn_right: input.inputs.is_down(NumberedInput::MoveCameraRight),
                pitch_up: input.inputs.is_down(NumberedInput::ControlCameraIncreasePitch),
                pitch_down: input.inputs.is_down(NumberedInput::ControlCameraDecreasePitch),
                pan_up,
                pan_down,
                pan_left,
                pan_right,
                analog_yaw: input
                    .controller
                    .as_deref()
                    .zip(input.controller_config.as_deref())
                    .map_or(0.0, |(c, cfg)| c.camera_yaw(cfg)),
                analog_pitch: input
                    .controller
                    .as_deref()
                    .zip(input.controller_config.as_deref())
                    .map_or(0.0, |(c, cfg)| c.camera_pitch(cfg)),
                cursor: ([x, y] != <[i32; 2]>::from(NO_CURSOR_POINT)).then_some([x, y]),
                // The cursor against the client rectangle in logical pixels so `EDGE_PIXELS` works identically on HiDPI
                // displays (on 2x Retina, the rightmost logical cursor `width - 1` maps to `physical_width - 2`, which
                // missed `edge_pan`'s `> max - EDGE_PIXELS - 1` check when scaled to physical pixels).
                edge: input
                    .pointer
                    .position()
                    .zip(window)
                    .map(|(at, window)| (at.into(), [window.width(), window.height()])),
            },
            options: Options {
                sensitivity: input.options.sensitivity,
                zoom_sensitivity: input.options.zoom_sensitivity,
                invert_x: input.options.invert_x,
                invert_y: input.options.invert_y,
                edge_panning: input.options.edge_panning,
            },
            target,
            party: &party,
            // The near plane the scene camera has now (its in-front test, `ProjectToScreen` 0x00465BB0).
            near: clip.near,
            client: window.map_or([1920.0, 1080.0], |w| [w.width(), w.height()]),
            around: make_around(),
            ground_under: &under,
        };
        if let Some(target) = &frame.target {
            if mod_released {
                // Returning from a mod focus target (e.g. an enemy) to the controlled creature on
                // manual pan: re-anchor `self.pan` to the new target so the view holds steady.
                game.controller.target_changed(target, None);
            }
            if let Some(focus) = mod_focus.filter(|f| f.changed) {
                const MOD_FOCUS_SECS: f32 = 0.6;
                game.controller.focus_on(target, MOD_FOCUS_SECS);
                if let Some(yaw) = focus.resolve_yaw(party_data.membership.active(), &game.rig, frame.around.scene) {
                    game.controller.ease_yaw(&mut game.rig, yaw, MOD_FOCUS_SECS);
                }
            }
            for message in waiting.drain(..) {
                match message {
                    // Control switched (`FocusCameraOnObject` 0x0070B9B0, `SetTarget` 0x007EE840): `OnTargetChanged`.
                    // Skip while a mod owns camera focus so vanilla's tactical `pan` write does not fight
                    // or snap back after the mod's `focus_on` slide.
                    // In tactical view on controller (LB/RB, where there is no portrait double-click), smoothly pan
                    // focus over to the newly selected party member without rotating the camera.
                    CameraTarget::Switched { from } => {
                        if mod_focus.is_none() {
                            if game.controller.is_tactical_view()
                                && input
                                    .controller
                                    .as_deref()
                                    .is_some_and(crate::input::controller::ControllerState::is_gamepad)
                            {
                                game.controller.pan_to_target(target);
                            } else {
                                game.controller.target_changed(target, Some(from.core()));
                            }
                        }
                    }
                    // `SnapToTarget` (0x0076FCE0), the centring messages'.
                    CameraTarget::Snap => game.controller.snap_to_target(target.place),
                    // Console R3: smooth shortest-arc orbit recenter behind the controlled creature.
                    CameraTarget::CenterBehind => game.controller.smooth_reset_behind(&mut game.rig, target),
                    // Controller D-Pad Down: toggle between tactical overhead and over-the-shoulder close view.
                    CameraTarget::ToggleTactical => game.controller.toggle_tactical(&game.rig, &frame),
                    // Made as they were read, above: they never wait.
                    CameraTarget::ClearPullIn | CameraTarget::Reset => {}
                    // A creature is followed that none was (an area entered, a load): the load-time placing behind it
                    // (`GameModeLoading::Enter` 0x006C5950, `BeginFade` 0x006C60F0, `CCArea::ReadFromSave` 0x006882C0).
                    CameraTarget::Entered => {
                        let told =
                            paragon_core::camera::settle(&mut game.controller, &mut game.rig, &frame, cutoff.rooms());
                        tell_roof(&mut roofs, &told);
                        game.placed = true;
                        game.written = true;
                    }
                }
            }
        }
        if explore {
            let told = paragon_core::camera::update(&mut game.controller, &mut game.rig, &frame, dt);
            tell_roof(&mut roofs, &told);
            if told.read_again {
                // `TacticalStep`'s own `ReadInput` (0x00771060, 0x007EDC60): the latch stepped a second time with the
                // frame's mouse, in the tactical view, after the input's side stepped it once (controls.rs `read_look`).
                let both = input.inputs.is_down(NumberedInput::LookAndRunForward);
                let delta = input.motion.delta.into();
                input.orbit.look.read_input(look, frame.input.pan, both, true, delta);
            }
            if told.zoom_in {
                zoomed.write(CameraZoomedIn);
            }
            if frame.target.is_some() {
                game.placed = true;
                game.written = true;
                game.focus = Some(game.controller.focus());
            }
            return;
        }
    }
    if controller.mode().updates_camera_rig() {
        // Every mode whose `Update` calls `GameMode::Update` -> `UpdateCamera` (0x006942C0) steps the rig alone while
        // the explore controller stands as it was. `GameModeGUI::Update` (0x00717FA0) does not update the camera at
        // all (leaving the view frozen even when `pull_in` is non-zero after `ClearBehaviours`), and
        // `GameModePartyPicker::Update` (0x0076C720) updates the rig itself in its running phase (ui/picker_stage.rs).
        game.rig.update_around(dt, &make_around());
        if game.placed {
            game.written = true;
        }
    }
}

#[derive(Clone, Copy)]
struct ModFocus {
    target: Target,
    changed: bool,
    creature: Option<u32>,
    desired_yaw: Option<f32>,
}

impl ModFocus {
    fn resolve_yaw(
        &self,
        active_party: &[u32],
        rig: &paragon_core::camera::CameraRig,
        scene: Option<&dyn paragon_core::camera::Sweeps>,
    ) -> Option<f32> {
        if let Some(yaw) = self.desired_yaw {
            return Some(yaw);
        }
        let creature_id = self.creature?;
        let is_party = active_party.contains(&creature_id);
        Some(choose_focus_yaw(&self.target, is_party, rig, scene))
    }
}

/// Computes the orbit yaw (radians from `+X` toward `+Y`) when a mod focuses on a creature in close
/// view, matching `DAOTurnBased/src/game/Camera.cpp`:
/// - Party members: straight behind (`turn_behind(target.forward)`) so the player looks where their character faces.
/// - Enemies: behind offset by `0.70 rad` (~40 deg) to the enemy's right so its body does not hide its target,
///   probing the 6 `DAOTurnBased` candidate angles (behind-right, behind-left, behind, front-right, front-left, front)
///   against level/placeable geometry (`ray_clear` with mask `0x2C`) and picking the first unobstructed side.
fn choose_focus_yaw(
    target: &Target,
    is_party: bool,
    rig: &paragon_core::camera::CameraRig,
    scene: Option<&dyn paragon_core::camera::Sweeps>,
) -> f32 {
    use paragon_core::camera::{CLOSE_RADIUS, FAR_RADIUS, from_spherical, turn_behind};

    const VIEW_OFFSET: f32 = 0.70; // ~40 degrees (`DAOTurnBased` `kViewOffset`)
    const VIEW_GROUPS: u32 = 0x2C; // walkable/unwalkable ground + placeables (`kViewGroups`)

    let behind = turn_behind(target.forward);
    if is_party {
        return behind;
    }

    let pi = std::f32::consts::PI;
    let candidates = [
        behind + VIEW_OFFSET,      // behind-right
        behind - VIEW_OFFSET,      // behind-left
        behind,                    // straight behind
        behind + pi - VIEW_OFFSET, // front-right
        behind + pi + VIEW_OFFSET, // front-left
        behind + pi,               // straight in front
    ];
    let Some(scene) = scene else {
        return candidates[0];
    };
    let zoom = rig.zoom().clamp(0.0, 1.0);
    let radius = (zoom * CLOSE_RADIUS + (1.0 - zoom) * FAR_RADIUS).max(CLOSE_RADIUS);
    let pitch = rig.measured_pitch().clamp(0.25, 1.45);
    let head = target.place + paragon_core::math::Vec3::new(0.0, 0.0, target.height.max(1.2));
    for &yaw in &candidates {
        let eye = target.place + from_spherical(radius, yaw, pitch);
        if scene.ray_clear(head, eye, VIEW_GROUPS) {
            return yaw;
        }
    }
    candidates[0]
}

/// The roof cutoff's tests a controller's update made (`UpdateRoofFade` 0x0076F5A0), in its order: a reset's
/// (`ResetBehind` 0x00770FF0), then the frame's, after `ApplyOrbit` (`CameraControllerExplore::Update` 0x007714B0).
fn tell_roof(roofs: &mut MessageWriter<RoofTest>, told: &Told) {
    if let Some(rise) = told.reset {
        roofs.write(RoofTest { rise, reset: true });
    }
    roofs.write(RoofTest {
        rise: told.rise,
        reset: false,
    });
}

/// `GameModeController::SwitchMode` (0x00641D30) on the rig, before the frame's camera work: the rig's behaviours are
/// cleared ahead of the new mode's enter (`ClearBehaviours` 0x006C4410 at 0x00641E7E), and the enter of explore or
/// combat retargets the camera (`GameModeExplore::RetargetCamera` 0x0070BDF0): `SetTarget` of the controlled creature
/// is the follow's messages, and `SyncZoomToScene` (0x0076FD70) puts the rig's zoom, which the clear zeroed, on the
/// setting. Made for each switch into a mode published since the last frame's camera work (`GameMode::has_enter`,
/// crate::modes), the game's start among them (`GameModeController::Initialize` 0x00641870 clears the rig), under the
/// mode published.
pub(super) fn switch_mode(
    mut switches: MessageReader<StateTransitionEvent<paragon_core::gui::GameMode>>,
    mode: Res<State<paragon_core::gui::GameMode>>,
    mut game: ResMut<GameCamera>,
    cutoff: Res<super::cutoff::Cutoff>,
    walkers: Query<
        &Transform,
        (
            With<crate::movement::follow::Controlled>,
            Without<crate::render::render_path::PathCamera>,
        ),
    >,
) {
    // Every message read, so none is seen again next frame.
    let entered = switches
        .read()
        .filter(|switch| switch.entered.is_some_and(paragon_core::gui::GameMode::has_enter))
        .count();
    if entered == 0 {
        return;
    }
    let game = &mut *game;
    game.rig.clear_behaviours();
    if mode.get().is_explore_or_combat() {
        let target = walkers.single().ok().map(|at| at.translation.core());
        game.controller
            .sync_zoom_to_scene(&mut game.rig, cutoff.rooms(), target);
    }
}

/// `OnZoomChanged`'s tutorial event (0x007EE680, past its clamp: 0x007EE6F8..0x007EE733):
/// `TutorialControl::SendEvent(0x429, 0)` on the module's control, which a training step waiting for it (the Fade's
/// first, `genev_tutorial` session 1) takes as its end. Delivery runs through a command because the tutorial script
/// can change any part of the world (core's `send_training_event`).
pub(super) fn on_zoom_changed(mut commands: Commands, mut zoomed: MessageReader<CameraZoomedIn>) {
    if zoomed.read().count() > 0 {
        commands.queue(|world: &mut World| {
            rules::with_game(world, |f| send_training_event(&mut f.game, ZOOM_TRAINING_EVENT, 0));
        });
    }
}

/// `EVENT_TYPE_TRAINING_ZOOM_IN` (script.ldf), the event number `OnZoomChanged` pushes (0x007EE72E).
const ZOOM_TRAINING_EVENT: i32 = 0x429;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::controls::{MouseButtons, MouseOptions, Orbit};
    use paragon_core::gui::GameMode;
    use std::time::{Duration, Instant};

    /// Fixture: the frame's length on the frame's clock.
    const FRAME: Duration = Duration::from_millis(50);

    /// The camera's frame in the explore mode with nothing pressed and no creature followed, and the world's clock
    /// paused: what the game's pause leaves (`FrameUpdate` 0x005D7560 jumps over `WorldTimer::Advance` alone,
    /// 0x005D757E).
    fn paused_app() -> App {
        let mut app = App::new();
        let mut world = paragon_core::world::World::default();
        world.game_mode_controller_mut().set_mode_for_test(GameMode::Explore);
        let mut game = GameCamera::default();
        game.set_on(true);
        rules::rules_into(app.world_mut(), world);
        app.insert_resource(game)
            .insert_resource(Time::<crate::frame::Frame>::default())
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
            .init_resource::<super::super::cutoff::Cutoff>()
            .init_resource::<super::super::projection::SceneClip>()
            .add_message::<KeyMessage>()
            .add_message::<CameraTarget>()
            .add_message::<RoofTest>()
            .add_message::<CameraZoomedIn>()
            .add_plugins(crate::modes::ModesPlugin)
            .add_systems(
                Update,
                (switch_mode, take_script_zoom.pipe(camera_rules).pipe(update_camera)).chain(),
            );
        app.world_mut().resource_mut::<Time<Virtual>>().pause();
        app
    }

    /// The frame clock's update at `at` (`FrameStep` 0x004025C0), the step the frame's update then reads.
    fn frame_step_at(app: &mut App, at: Instant) {
        crate::frame::step_frame_clock(&mut app.world_mut().resource_mut::<Time<crate::frame::Frame>>(), at);
    }

    /// The contract's property 11: the camera's clock is the frame's, not the world's. `CClientExoApp::FrameUpdate`
    /// (0x005D7560) reads the frame clock's step (`EclipseGame` +0xB4, its slot 2, at 0x005D759B) whether or not the
    /// game is paused, and hands it to `GameModeController::Update` (0x00641F90), whose mode runs the controller and
    /// the rig with it (`GameModeExplore::UpdateCamera` 0x0070B6C0; the rig's update ends with the shake's step,
    /// 0x006C4E90). So in a pause the zoom still eases toward the setting and a shake still runs out, by the frame's
    /// seconds. Exact: that they move at all under the pause; to a tolerance: by how much.
    #[test]
    fn frame_update_0x005d7560_the_zoom_and_the_shake_run_by_the_frames_clock_while_the_game_is_paused() {
        let start = Instant::now();
        let mut app = paused_app();
        // The first update gives the frame's clock its start (a step of nothing) and starts the orbit with the zoom on
        // the setting.
        frame_step_at(&mut app, start);
        app.update();
        {
            let mut game = app.world_mut().resource_mut::<GameCamera>();
            game.controller.set_setting(0.6);
            assert!(game.rig.shake.start([2.0, 3.0], [0.5, 0.25], 0.2));
        }
        let zoom = app.world().resource::<GameCamera>().rig.zoom();
        for frame in 1..=5u32 {
            frame_step_at(&mut app, start + FRAME * frame);
            app.update();
        }
        assert_eq!(app.world().resource::<Time<Virtual>>().elapsed_secs(), 0.0);
        let game = app.world().resource::<GameCamera>();
        // The rig's ease over the five frames' substeps: the speed grows by 20 x the gap a second, to 2 at most.
        let (mut eased, mut speed) = (zoom, 0.0f32);
        for _ in 0..5 {
            for h in paragon_core::camera::substeps(FRAME.as_secs_f32()) {
                let gap = eased - 0.8;
                speed = (speed + h * 20.0 * gap).min(2.0);
                eased -= (speed * h).min(gap);
            }
        }
        assert!(game.rig.zoom() < zoom, "the zoom stood still under the pause");
        assert!(
            (game.rig.zoom() - eased).abs() < 1e-4,
            "{} against {eased}",
            game.rig.zoom()
        );
        assert!(!game.rig.shake.running(), "the shake stood still under the pause");
    }

    /// A mode's enter clears the pull-in on the rig alone (`CameraRig::SetCollisionMode(0, true)` 0x006C2890,
    /// `ClearPullIn` 0x006C2350), asking for no creature: the camera's frame shall turn the collision off and clear the
    /// pull in the frame the clear is read, with no creature followed. [GameModeDead::Enter 0x0076E0F0;
    /// GameModeCutscene::Enter 0x00692980]
    #[test]
    fn a_modes_pull_in_clear_is_made_with_no_creature_followed() {
        let mut app = paused_app();
        app.update();
        crate::modes::enter_for_test(app.world_mut(), GameMode::Dead);
        app.world_mut()
            .resource_mut::<GameCamera>()
            .rig
            .set_collision_mode(CollisionMode::Close, false);
        app.world_mut().write_message(CameraTarget::ClearPullIn);
        app.update();
        let rig = &app.world().resource::<GameCamera>().rig;
        assert_eq!(rig.collision_mode(), CollisionMode::Off);
        assert_eq!(rig.pull_in(), 0.0);
    }

    /// Leaving a cutscene or a movie only asks the explore controller for a reset (`RequestCameraReset` 0x006949C0 sets
    /// the controller's reset byte and calls nothing on the rig): read in character creation's mode with a creature
    /// followed, the rig shall keep the place and the orientation creation's stage gave it and shall gain neither an
    /// orbit nor a look-at; the reset shall be made by the controller's first update back in explore (`ResetBehind`
    /// 0x00770FF0, whose roof test is a reset's). [#585: the cut's leave placed the camera behind the hero instead,
    /// and the look-at it started turned creation's camera to the hero every frame]
    #[test]
    fn request_camera_reset_0x006949c0_leaves_the_rig_alone_until_explore() {
        let mut app = paused_app();
        app.update();
        app.world_mut()
            .spawn((crate::movement::follow::Controlled, Transform::from_xyz(1.0, 2.0, 0.0)));
        crate::modes::enter_for_test(app.world_mut(), GameMode::CharGen);
        app.update();
        // Creation's preset 0 as vanilla's rig holds it on the first page.
        let (place, way) = (Vec3::new(-3.0638, -0.1690, 2.2891), Vec3::new(0.0, -0.9848, -0.1736));
        app.world_mut().resource_mut::<GameCamera>().show_looking(
            place.core(),
            way.core(),
            paragon_core::gui::paperdoll::FOV,
        );
        let shown = app.world().resource::<GameCamera>().rig.orientation;
        app.world_mut().write_message(CameraTarget::Reset);
        app.update();
        let rig = &app.world().resource::<GameCamera>().rig;
        assert!(!rig.has_orbit(), "the reset started an orbit");
        assert!(!rig.has_look_at(), "the reset started a look-at");
        assert_eq!(rig.orientation, shown);
        assert_eq!(rig.place, [place.x, place.y, place.z, 0.0]);
        app.world_mut().resource_mut::<Messages<RoofTest>>().clear();
        crate::modes::enter_for_test(app.world_mut(), GameMode::Explore);
        app.update();
        assert!(
            app.world_mut()
                .resource_mut::<Messages<RoofTest>>()
                .drain()
                .any(|test| test.reset),
            "the explore controller's update made no reset"
        );
    }

    /// When a switch into a mode is published, the camera shall clear the rig's behaviours in that frame, a forced
    /// re-entry of the mode and the game's start included; a frame with no switch, or a switch to no mode, shall never
    /// clear them. [SwitchMode 0x00641D30: ClearBehaviours 0x006C4410 at 0x00641E7E, past the null test at 0x00641E50;
    /// GameModeController::Initialize 0x00641870]
    #[test]
    fn a_switch_into_a_mode_clears_the_rigs_behaviours_in_its_frame() {
        use paragon_core::camera::camera_rig::{ORBIT, POSITION_KEY};
        let mut world = paragon_core::world::World::default();
        world.game_mode_controller_mut().set_mode_for_test(GameMode::Dialog);
        let mut app = App::new();
        rules::rules_into(app.world_mut(), world);
        app.init_resource::<GameCamera>()
            .init_resource::<super::super::cutoff::Cutoff>()
            .add_plugins(crate::modes::ModesPlugin)
            .add_systems(Update, switch_mode);
        let orbit = |app: &mut App| {
            app.world_mut()
                .resource_mut::<GameCamera>()
                .rig
                .add_behaviour(ORBIT, POSITION_KEY);
        };
        let has_orbit = |app: &App| app.world().resource::<GameCamera>().rig.has_orbit();
        orbit(&mut app);
        app.update();
        assert!(!has_orbit(&app), "the game's start");
        orbit(&mut app);
        app.update();
        assert!(has_orbit(&app), "no switch");
        for (case, mode, cleared) in [
            ("a switch into a mode", GameMode::Cutscene, true),
            ("a forced re-entry", GameMode::Cutscene, true),
            ("a switch to no mode", GameMode::Invalid, false),
        ] {
            orbit(&mut app);
            crate::modes::enter_for_test(app.world_mut(), mode);
            app.update();
            assert_eq!(!has_orbit(&app), cleared, "{case}");
            app.world_mut().resource_mut::<GameCamera>().rig.clear_behaviours();
        }
    }

    #[test]
    fn camera_rules_collects_active_party_and_active_hostile_targets() {
        use bevy::ecs::system::RunSystemOnce;
        use paragon_core::math::Vec3 as CoreVec3;
        use paragon_core::world::state::object::ObjectType;

        let mut core_world = paragon_core::world::World::default();
        let area = core_world.module();
        let hero = core_world.hero();
        let ally = core_world.add(ObjectType::Creature, "ally", "", area, CoreVec3::new(1.0, 0.0, 0.0));
        let hostile_foe = core_world.add(ObjectType::Creature, "foe", "", area, CoreVec3::new(5.0, 6.0, 0.0));
        let override_foe = core_world.add(
            ObjectType::Creature,
            "override_foe",
            "",
            area,
            CoreVec3::new(7.0, 8.0, 0.0),
        );
        let inactive_foe = core_world.add(
            ObjectType::Creature,
            "inactive_foe",
            "",
            area,
            CoreVec3::new(9.0, 10.0, 0.0),
        );
        let neutral = core_world.add(ObjectType::Creature, "neutral", "", area, CoreVec3::new(3.0, 4.0, 0.0));

        core_world.standing_mut(hero).unwrap().allegiance.group = 0;
        core_world.standing_mut(ally).unwrap().allegiance.group = 0;
        core_world.standing_mut(hostile_foe).unwrap().allegiance.group = 1;
        core_world.standing_mut(override_foe).unwrap().allegiance.group = 2;
        core_world
            .standing_mut(override_foe)
            .unwrap()
            .allegiance
            .set_reaction_override(1);
        core_world.standing_mut(inactive_foe).unwrap().allegiance.group = 1;
        core_world.activity_mut(inactive_foe).unwrap().active = false;
        core_world.standing_mut(neutral).unwrap().allegiance.group = 2;

        paragon_core::game::party::membership::join_new_game(&mut core_world);
        paragon_core::game::party::membership::set_follower_state(&mut core_world, ally, 1);
        paragon_core::game::party::selection::set_selection(&mut core_world, hero, false);
        core_world
            .creature_mut(hero)
            .unwrap()
            .combat
            .set_attack_target(Some(hostile_foe));
        core_world
            .creature_mut(ally)
            .unwrap()
            .combat
            .set_attack_target(Some(override_foe));

        let mut app = App::new();
        rules::rules_into(app.world_mut(), core_world);
        let (zoom, read) = app.world_mut().run_system_once_with(camera_rules, Some(0.5)).unwrap();
        assert_eq!(zoom, Some(0.5));
        assert_eq!(read.collected, vec![(hero, true), (ally, false)]);
        assert_eq!(read.hostile.len(), 2);
        assert!(read.hostile.contains(&CoreVec3::new(5.0, 6.0, 0.0)));
        assert!(read.hostile.contains(&CoreVec3::new(7.0, 8.0, 0.0)));

        // Inactive or non-hostile targets are excluded.
        let objects = app
            .world()
            .resource::<paragon_core::world::state::object_table::Objects>();
        let hero_entity = objects.entity(hero).unwrap();
        let ally_entity = objects.entity(ally).unwrap();
        app.world_mut()
            .get_mut::<paragon_core::game::combat::CreatureData>(hero_entity)
            .unwrap()
            .combat
            .set_attack_target(Some(inactive_foe));
        app.world_mut()
            .get_mut::<paragon_core::game::combat::CreatureData>(ally_entity)
            .unwrap()
            .combat
            .set_attack_target(Some(neutral));
        let (_, read) = app.world_mut().run_system_once_with(camera_rules, None).unwrap();
        assert!(read.hostile.is_empty());
    }

    /// Non-explore rig updates (`GameMode::UpdateCamera` 0x006942C0 -> `FrameUpdate` 0x005D7560) must mark the pose
    /// written once the camera has been placed so active shakes and FOV blends push to `PathCamera` instead of
    /// freezing on screen, while leaving `PathCamera` untouched before placement.
    #[test]
    fn non_explore_rig_update_pushes_shakes_and_fov_blends_only_when_placed() {
        let start = Instant::now();
        let mut app = paused_app();
        app.insert_resource(super::super::rig::CameraDriver::Explore)
            .add_systems(PostUpdate, super::super::rig::apply_pose);
        let initial_fov = 60.0_f32.to_radians();
        let camera = app
            .world_mut()
            .spawn((
                Transform::from_xyz(10.0, 20.0, 30.0),
                Projection::Perspective(PerspectiveProjection {
                    fov: initial_fov,
                    ..default()
                }),
                crate::render::render_path::PathCamera,
            ))
            .id();
        let pose = |app: &App| {
            let at = *app.world().get::<Transform>(camera).unwrap();
            let Projection::Perspective(p) = app.world().get::<Projection>(camera).unwrap() else {
                panic!("expected perspective projection");
            };
            (at, p.fov)
        };

        // Before placement (`game.placed == false`), non-explore rig updates must leave PathCamera untouched.
        frame_step_at(&mut app, start);
        crate::modes::enter_for_test(app.world_mut(), GameMode::Dialog);
        app.update();
        {
            let mut game = app.world_mut().resource_mut::<GameCamera>();
            assert!(!game.placed);
            assert!(game.rig.shake.start([5.0, 7.0], [1.0, 1.0], 2.0));
            game.rig.set_fov(40.0, 0.2, 0);
        }
        frame_step_at(&mut app, start + FRAME);
        app.update();
        let (unplaced_at, unplaced_fov) = pose(&app);
        assert_eq!(unplaced_at.translation, Vec3::new(10.0, 20.0, 30.0));
        assert!((unplaced_fov - initial_fov).abs() < 1e-6);

        // Once placed (`game.placed == true`), Dialog mode's rig update pushes shakes and FOV blends each frame.
        {
            let mut game = app.world_mut().resource_mut::<GameCamera>();
            game.put_eye(Vec3::new(0.0, -5.0, 2.0));
            game.rig.fov = 60.0;
            game.rig.set_fov(40.0, 0.2, 0);
            game.rig.shake = default();
            assert!(game.rig.shake.start([5.0, 7.0], [1.0, 1.0], 2.0));
        }
        frame_step_at(&mut app, start + FRAME * 2);
        app.update();
        let (dialog_at_1, dialog_fov_1) = pose(&app);
        assert!(
            dialog_fov_1 < initial_fov,
            "FOV blend must apply on frame 1 in Dialog mode"
        );
        frame_step_at(&mut app, start + FRAME * 3);
        app.update();
        let (dialog_at_2, dialog_fov_2) = pose(&app);
        assert!(
            dialog_fov_2 < dialog_fov_1,
            "FOV blend must keep advancing in Dialog mode"
        );
        assert_ne!(
            dialog_at_2.rotation, dialog_at_1.rotation,
            "camera shake must keep updating PathCamera rotation in Dialog mode"
        );

        // Non-explore branch with a pending CameraTarget message (Dead + ClearPullIn) must also push rig updates.
        crate::modes::enter_for_test(app.world_mut(), GameMode::Dead);
        app.update();
        {
            let mut game = app.world_mut().resource_mut::<GameCamera>();
            game.rig.shake = default();
            assert!(game.rig.shake.start([6.0, 4.0], [1.0, 1.0], 2.0));
        }
        app.world_mut().write_message(CameraTarget::ClearPullIn);
        frame_step_at(&mut app, start + FRAME * 4);
        app.update();
        let (dead_at_1, _) = pose(&app);
        app.world_mut().write_message(CameraTarget::ClearPullIn);
        frame_step_at(&mut app, start + FRAME * 5);
        app.update();
        let (dead_at_2, _) = pose(&app);
        assert_ne!(
            dead_at_2.rotation, dead_at_1.rotation,
            "camera shake must push to PathCamera through the non-explore CameraTarget branch"
        );
    }

    /// `GameModeGUI::Update` (0x00717FA0) does not call `GameMode::Update` or `UpdateCamera`. Opening the options or
    /// pause menu while backed against a wall (`pull_in > 0`) clears the orbit behaviour via `SwitchMode`
    /// (`ClearBehaviours` 0x006C4410), so stepping `CameraRig::Update` in `Gui` mode would compound `pull_in` toward
    /// the world origin every frame. The camera must remain frozen while in `GameMode::Gui`.
    #[test]
    fn gui_mode_freezes_camera_even_with_active_wall_pull_in() {
        struct WallBehind;
        impl paragon_core::camera::Sweeps for WallBehind {
            fn camera_sweep(
                &self,
                from: paragon_core::math::Vec3,
                to: paragon_core::math::Vec3,
                _radius: f32,
                _mask: u32,
            ) -> Option<paragon_core::math::Vec3> {
                Some(from + (to - from) * 0.3)
            }
            fn sphere_clear(&self, _at: paragon_core::math::Vec3, _radius: f32, _mask: u32) -> bool {
                true
            }
            fn ray_clear(&self, _from: paragon_core::math::Vec3, _to: paragon_core::math::Vec3, _mask: u32) -> bool {
                true
            }
        }

        let start = Instant::now();
        let mut app = paused_app();
        app.insert_resource(super::super::rig::CameraDriver::Explore)
            .add_systems(PostUpdate, super::super::rig::apply_pose);
        let camera = app
            .world_mut()
            .spawn((
                Transform::IDENTITY,
                Projection::Perspective(PerspectiveProjection::default()),
                crate::render::render_path::PathCamera,
            ))
            .id();

        // Simulate Explore mode with an orbit and a wall pulling the camera in (`pull_in > 0`).
        {
            let mut game = app.world_mut().resource_mut::<GameCamera>();
            let centre = paragon_core::math::Vec3::new(15.0, -22.0, 2.0);
            let eye = paragon_core::math::Vec3::new(15.0, -27.0, 4.5);
            game.put_eye(Vec3::new(eye.x, eye.y, eye.z));
            game.rig
                .start_orbit(0, paragon_core::math::Vec3::ZERO, 1.0, 5.0, 0.0, Some(centre));
            game.rig.set_collision_mode(CollisionMode::Close, false);
            let wall = WallBehind;
            let find = |_| None;
            let around = Around {
                scene: Some(&wall),
                find: &find,
            };
            game.rig.update_around(0.1, &around);
            assert!(game.rig.pull_in() > 0.5, "wall sweep must pull the camera in");
            // Simulate SwitchMode -> GameMode::Gui calling ClearBehaviours.
            game.rig.clear_behaviours();
        }

        frame_step_at(&mut app, start);
        crate::modes::enter_for_test(app.world_mut(), GameMode::Gui);
        app.update();
        let frozen_place = app.world().resource::<GameCamera>().rig.place;
        let frozen_transform = *app.world().get::<Transform>(camera).unwrap();

        for i in 1..=10 {
            frame_step_at(&mut app, start + FRAME * i);
            app.update();
            assert_eq!(
                app.world().resource::<GameCamera>().rig.place,
                frozen_place,
                "Gui mode must not move rig.place on frame {i} when pull_in > 0"
            );
            assert_eq!(
                *app.world().get::<Transform>(camera).unwrap(),
                frozen_transform,
                "Gui mode must keep PathCamera frozen on frame {i}"
            );
        }
    }

    #[test]
    fn mod_free_camera_ignores_active_look_at_and_restores_pose() {
        let mut app = paused_app();
        app.init_resource::<paragon_plugin::camera::ModCameraDirector>();
        // Settle the initial mode entry so `switch_mode` does not clear the seeded behaviours below.
        app.update();

        let saved_eye = [10.0, 20.0, 3.0, 0.0];
        let saved_fov = 60.0;
        let saved_orient =
            paragon_core::camera::camera_rig::looking_along(paragon_core::math::Vec3::new(0.0, -1.0, 0.0));
        {
            let mut game = app.world_mut().resource_mut::<GameCamera>();
            game.rig.place = saved_eye;
            game.rig.orientation = saved_orient;
            game.rig.fov = saved_fov;
            game.placed = true;
            // Seed explore mode's active Orbit + LookAt behaviours aimed at a hero at (10, 17, 2).
            game.rig.start_orbit(
                u32::MAX,
                paragon_core::math::Vec3::ZERO,
                1.0,
                5.0,
                0.0,
                Some(paragon_core::math::Vec3::new(10.0, 17.0, 2.0)),
            );
            game.rig.start_look_at(u32::MAX, [0.0; 4], Some([10.0, 17.0, 2.0, 0.0]));
            assert!(game.rig.has_orbit() && game.rig.has_look_at());
        }

        // Enter free-camera mode looking along +X (orthogonal to the hero) from a displaced position.
        let free_eye = paragon_core::math::Vec3::new(15.0, 25.0, 8.0);
        let free_heading = 0.0_f32; // +X
        let free_pitch = 0.25_f32;
        app.world_mut()
            .resource_mut::<paragon_plugin::camera::ModCameraDirector>()
            .set_free_view_for(
                "photo_cam",
                -100,
                paragon_plugin::camera::FreeCameraPose {
                    eye: free_eye,
                    heading: free_heading,
                    pitch: free_pitch,
                    fov_degrees: 45.0,
                    hold_cursor: false,
                },
            );
        app.update();

        let expected_fwd = paragon_core::math::Vec3::new(
            free_heading.cos() * free_pitch.cos(),
            free_heading.sin() * free_pitch.cos(),
            free_pitch.sin(),
        );
        {
            let game = app.world().resource::<GameCamera>();
            assert_eq!(game.rig.place, [free_eye.x, free_eye.y, free_eye.z, 0.0]);
            let actual_fwd = game.rig.orientation.y_axis();
            assert!(
                (actual_fwd - expected_fwd).length() < 1e-4,
                "free-cam orientation must not be overwritten by active LookAt (got {actual_fwd:?}, expected {expected_fwd:?})"
            );
            assert_eq!(game.rig.fov, 45.0);
            assert!(
                game.rig.has_orbit() && game.rig.has_look_at(),
                "free-cam must leave explore rig behaviours intact for clean restore"
            );
        }

        // Release free-camera mode and confirm the exact pre-session pose is restored.
        app.world_mut()
            .resource_mut::<paragon_plugin::camera::ModCameraDirector>()
            .release_for("photo_cam");
        crate::modes::enter_for_test(app.world_mut(), GameMode::Gui);
        app.update();
        let game = app.world().resource::<GameCamera>();
        assert_eq!(game.rig.place, saved_eye);
        assert_eq!(game.rig.orientation, saved_orient);
        assert_eq!(game.rig.fov, saved_fov);
    }

    /// A delayed `CameraTarget::Entered` arriving while `GameMode::Dialog` (or `Cutscene`) is already active — e.g., an
    /// area-enter conversation such as Wynne's camp collapse (`party_camp` line 359/360) starting before the controlled
    /// creature's drawing finished spawning — must NOT run `settle` inside `Dialog`/`Cutscene`. Running `settle` after
    /// `switch_mode` cleared behaviours would re-install explore's `Orbit` and `LookAt` onto the rig, causing every
    /// `GameCamera::show` (`set_orientation(..., 0.0, false)` -> `update_blends(0.0)`) to override the cutscene camera's
    /// orientation back onto the hero. Once the mode returns to `Explore`, the deferred `Entered` settles cleanly.
    #[test]
    fn camera_target_entered_in_dialog_does_not_install_look_at_and_settles_on_explore_return() {
        let mut app = paused_app();
        app.update();
        app.world_mut().spawn((
            crate::movement::follow::Controlled,
            Transform::from_xyz(141.0, 111.3, -1.2),
        ));
        crate::modes::enter_for_test(app.world_mut(), GameMode::Dialog);
        app.update();

        // Cutscene camera aimed east-south at Wynne, NOT at the hero.
        let eye = Vec3::new(141.19, 112.45, 0.46);
        let way = Vec3::new(0.102, -0.984, -0.146).normalize();
        app.world_mut()
            .resource_mut::<GameCamera>()
            .show_looking(eye.core(), way.core(), 21.875);
        let shown = app.world().resource::<GameCamera>().rig.orientation;

        // Delayed CameraTarget::Entered arrives while Dialog owns the rig.
        app.world_mut().write_message(CameraTarget::Entered);
        app.update();
        {
            let rig = &app.world().resource::<GameCamera>().rig;
            assert!(!rig.has_orbit(), "Entered during Dialog must not install Orbit");
            assert!(!rig.has_look_at(), "Entered during Dialog must not install LookAt");
            assert_eq!(rig.place, [eye.x, eye.y, eye.z, 0.0]);
            assert_eq!(rig.orientation, shown);
        }

        // Subsequent cutscene `show` calls keep the cutscene camera's exact orientation.
        app.world_mut()
            .resource_mut::<GameCamera>()
            .show_looking(eye.core(), way.core(), 21.875);
        assert_eq!(app.world().resource::<GameCamera>().rig.orientation, shown);

        // Returning to Explore drains the deferred Entered and settles behind the hero.
        app.world_mut().resource_mut::<Messages<RoofTest>>().clear();
        crate::modes::enter_for_test(app.world_mut(), GameMode::Explore);
        app.update();
        let rig = &app.world().resource::<GameCamera>().rig;
        assert!(rig.has_orbit() && rig.has_look_at());
        assert!(
            app.world_mut()
                .resource_mut::<Messages<RoofTest>>()
                .drain()
                .any(|test| test.reset),
            "deferred Entered must settle when returning to Explore"
        );
    }
}
