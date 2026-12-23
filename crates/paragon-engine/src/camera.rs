//! The game's explore camera (issue #26), as lib-agent-2 read the engine's (the controller and its
//! scene camera; DAOLib src/dao/Camera.h and lib-agent-2's note of 2026-10-18, constants checked in
//! the exe). It orbits a pivot over the creature it follows (the party's leader): the creature's
//! place plus the tactical view's pan, raised by the creature's height (apr_base Height, eased),
//! which blends to 1.8 m toward the tactical view; the yaw the way from the pivot to the camera,
//! from +x toward +y, the pitch from straight above.
//!
//! The parts: `explore` is the frame's one system, which hands core's `paragon_core::camera::update` the input and the
//! scene and runs the rig; `orbit` and `tactical` hold what it calls of the window. The fades of what is within 0.25 m
//! of the camera and of the roofs above it are `near_fade`'s and `cutoff`'s. `rig` says which mode's camera work moves
//! the rig this frame and is the one place the scene camera's transform and field of view are written, from the rig;
//! `projection` is the game's projection, the pixel-aspect factor and the pick's segment. Here: the state
//! ([`GameCamera`]), the messages of the follow, the plugins and what several of the parts share.

use crate::vector::ToGlam;
pub mod cutoff;
pub mod explore;
pub mod near_fade;
mod orbit;
pub mod projection;
mod pull_in;
pub mod rig;
mod tactical;

use bevy::prelude::*;
pub use rig::CameraDriver;

use paragon_core::camera::{CameraController, CameraRig};

/// The game's one camera: the rig every mode moves and the explore controller that moves it in the explore and combat
/// modes (the game-mode controller's +0x5C and +0x60, made once a process by `GameModeController::Initialize`
/// 0x00641870), their rules and numbers in `paragon_core::camera`. What the scene's camera shows is the rig's place,
/// orientation and field of view (`rig`'s `apply_pose`).
#[derive(Resource, Default, Reflect)]
#[reflect(Resource)]
pub struct GameCamera {
    pub controller: CameraController,
    pub rig: CameraRig,
    /// Whether the game's camera is wanted, else the free camera of the level viewer.
    // A game made or loaded uses its explore camera. The level viewer starts with a free camera.
    on: bool,
    /// The window's cursor is hidden and held for the orbit (PlatformWin32's +0x5E).
    pub cursor_held: bool,
    /// The explore controller has placed the rig since the game's camera came on.
    placed: bool,
    /// A mode's camera work wrote the rig's pose this frame, so there is one to give the scene's camera.
    written: bool,
    /// Last focus published by the explore update, absent before its first target.
    focus: Option<paragon_core::math::Vec3>,
}

/// The last explore focus in this app, absent before the explore camera has a target.
pub fn focus(world: &World) -> Option<paragon_core::math::Vec3> {
    world.get_resource::<GameCamera>().and_then(|game| game.focus)
}

impl GameCamera {
    /// Whether the game's camera is wanted, else the free camera of the level viewer.
    pub fn is_on(&self) -> bool {
        self.on
    }

    /// The game's camera on, or the free one back (F with `PARAGON_DEBUG_CAMERA`, the remote control placing a camera,
    /// a game made or loaded).
    pub fn set_on(&mut self, on: bool) {
        self.on = on;
        if !on {
            self.placed = false;
        }
    }

    /// The remote control's setting of the view: a yaw and a pitch (radians) and the zoom (-1 tactical to 1 close),
    /// taken at once: the rig's records are cleared, so the next explore frame starts the orbit from these.
    #[cfg(feature = "remote")]
    pub fn set_view(&mut self, yaw: Option<f32>, pitch: Option<f32>, zoom: Option<f32>) {
        self.on = true;
        if let Some(zoom) = zoom {
            self.controller.set_setting(zoom);
        }
        let (yaw, pitch) = (
            yaw.unwrap_or(self.rig.yaw()),
            pitch.unwrap_or(self.rig.measured_pitch()),
        );
        self.rig.clear_behaviours();
        self.rig.set_yaw(yaw);
        self.rig.set_pitch(pitch);
        self.rig.set_zoom((self.controller.setting() + 1.0) / 2.0);
    }

    /// The orbit's yaw, radians (from +x toward +y, the way from the pivot to the camera).
    pub fn yaw(&self) -> f32 {
        self.rig.yaw()
    }

    /// Whether the explore camera is currently in overhead tactical view.
    pub fn is_tactical_view(&self) -> bool {
        self.controller.is_tactical_view()
    }

    /// Whether the explore camera has placed the rig at least once since turning on.
    pub fn is_placed(&self) -> bool {
        self.placed
    }

    #[cfg(test)]
    pub(crate) fn mark_placed_for_test(&mut self) {
        self.on = true;
        self.placed = true;
    }

    /// Current camera eye position in game coordinates (`+z` up).
    pub fn eye(&self) -> paragon_core::math::Vec3 {
        paragon_core::math::Vec3::new(self.rig.place[0], self.rig.place[1], self.rig.place[2])
    }

    /// Current camera forward heading in radians (`atan2(fwd.y, fwd.x)`).
    pub fn heading(&self) -> f32 {
        let fwd = self.rig.view_orientation().y_axis();
        fwd.y.atan2(fwd.x)
    }

    /// Current camera pitch in radians (`asin(fwd.z)`).
    pub fn pitch(&self) -> f32 {
        let fwd = self.rig.view_orientation().y_axis();
        fwd.z.clamp(-1.0, 1.0).asin()
    }

    /// Current vertical field of view in degrees.
    pub fn fov_degrees(&self) -> f32 {
        self.rig.fov
    }

    /// Where the rig is and the controller's focus, in the game's space, once the explore camera has placed the rig.
    pub(crate) fn eye_and_focus(&self) -> Option<(Vec3, Vec3)> {
        let [x, y, z, _] = self.rig.place;
        (self.on && self.placed).then(|| (Vec3::new(x, y, z), self.controller.focus().glam()))
    }

    /// The middle button's grab of the tactical view is under way (`IsPanDragging` 0x0076EF60).
    pub fn grabbing(&self) -> bool {
        self.controller.is_pan_dragging()
    }

    /// A mode's camera work puts the rig at `place` with `orientation` and a vertical field of view of `fov` degrees,
    /// at once, as the exe's modes do with `CameraRig::SetPosition` (0x006C45F0), `SetOrientation` (0x006C4EC0) and
    /// `SetFOV` (0x006C4B20) of 0 seconds.
    pub(crate) fn show(&mut self, place: paragon_core::math::Vec3, orientation: paragon_core::math::Quat, fov: f32) {
        self.rig.set_position([place.x, place.y, place.z, 0.0], 0.0, 0);
        self.rig.set_orientation(orientation, 0.0, false);
        self.rig.set_fov(fov, 0.0, 0);
        self.written = true;
    }

    /// A mode's camera work moved the rig itself this frame (the party picker's stage): its pose is given to the
    /// scene's camera.
    #[cfg(feature = "gui")]
    pub(crate) fn wrote_pose(&mut self) {
        self.written = true;
    }

    /// [`Self::show`] looking along `way` with no roll.
    pub(crate) fn show_looking(&mut self, place: paragon_core::math::Vec3, way: paragon_core::math::Vec3, fov: f32) {
        self.show(place, paragon_core::camera::camera_rig::looking_along(way), fov);
    }

    /// Fixture: the explore camera as having placed the rig at `eye`.
    #[cfg(test)]
    pub(crate) fn put_eye(&mut self, eye: Vec3) {
        self.rig.place = [eye.x, eye.y, eye.z, 0.0];
        self.placed = true;
    }

    /// Fixture: the explore camera as having placed the rig at `eye` about the focus `focus`.
    #[cfg(test)]
    pub(crate) fn put(&mut self, eye: Vec3, focus: Vec3) {
        use crate::vector::ToCore;
        self.rig.place = [eye.x, eye.y, eye.z, 0.0];
        self.controller.snap_to_target(focus.core());
        self.placed = true;
    }
}

/// What the player's controlled creature did to the camera's target, sent by the follow (`mark_controlled`) and the
/// double click: `SetTarget` with the reset flag (+0x25) and `SnapToTarget` (0x0076FCE0). `place` takes them in the
/// order they were sent.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub enum CameraTarget {
    /// A creature is followed that no creature was before (an area entered, a game made or loaded, a load's routine
    /// ended: `GameModeLoading::BeginFade` 0x006C60F0), or the game's camera came back on: the load-time placing behind
    /// it (`paragon_core::camera::settle`).
    Entered,
    /// Control switched to another creature (`FocusCameraOnObject` 0x00637220), the camera's creature having been at
    /// `from`: the camera moves to it rather than being reset behind it (#34).
    Switched { from: Vec3 },
    /// `SnapToTarget`: the focus at the controlled creature at once, the pan zeroed (0x0076EC00).
    Snap,
    /// Smooth shortest-arc orbit reset (yaw and pitch) behind the controlled creature's facing direction (console R3).
    CenterBehind,
    /// Toggle between overhead tactical camera and close over-the-shoulder view (controller D-Pad Down).
    ToggleTactical,
    /// `CameraRig::SetCollisionMode(0, true)` (0x006C2890) from a mode's enter (the loading mode's 0x006C596D,
    /// character creation's, the dialogue's 0x0068FEDB, the cutscene's 0x00692980, the death mode's 0x0076E0F0, the fly
    /// camera's 0x0076D4A0; [`paragon_core::gui::mode_effects::enter_clears_pull_in`]): the pull-in cleared, whether or
    /// not a creature is followed.
    ClearPullIn,
    /// `GameModeController::RequestCameraReset` (0x006949C0), from the movie mode's leave (0x006DBE20) and the cutscene
    /// mode's: the explore controller's reset byte set and nothing else, whatever the mode and whether or not a
    /// creature is followed; its next update in explore or combat resets the view behind the creature (`ResetBehind`
    /// 0x00770FF0). The rig is left as it is, where [`Self::Entered`]'s placing starts the orbit and the look-at on it
    /// at once: in a mode that places the rig itself (character creation's stage, #585) those turned the camera to the
    /// hero every frame.
    Reset,
}

/// A test of the roof cutoff the explore controller's update made (`UpdateRoofFade` 0x0076F5A0), sent in the order the
/// update made them: the camera's height over the focus it compares with the area's cutoff height (core's `Told::reset`
/// and `Told::rise`), and whether it is a reset's (`ResetBehind` 0x00770FF0), which sets the roofs' fade at once.
#[derive(Message, Clone, Copy, Debug)]
pub struct RoofTest {
    pub rise: f32,
    pub reset: bool,
}

/// The explore controller's update asked for the tutorial's zoom-in event (`TutorialControl::SendEvent(0x429, 0)`).
#[derive(Message, Clone, Copy, Debug)]
pub struct CameraZoomedIn;

/// The temporary camera shakes core's `EffectsManager::ApplyCameraShake` told, each started on the rig by the holder's
/// slot 0x48 ([`paragon_core::camera::CameraShake::apply_camera_shake_params`]) with the effect's duration (+0x2C) and
/// its own script floats (`CDataArrays::GetFloat` of the effect's arrays, not the engine's). The shake's step is the
/// rig's update's (`CameraRigShake::Update` 0x006C2440, at the end of `CameraRig::Update`).
fn start_told_shakes(
    mut shakes: MessageReader<paragon_core::game::effects::CameraShakeApplied>,
    mut game: ResMut<GameCamera>,
) {
    for shake in shakes.read() {
        let effect = &shake.effect;
        game.rig
            .shake
            .apply_camera_shake_params(effect.duration_ms, effect.script.floats());
    }
}

pub struct GameCameraPlugin;

impl Plugin for GameCameraPlugin {
    fn build(&self, app: &mut App) {
        if !app.world().contains_resource::<GameCamera>() {
            let on = crate::settings::Settings::in_world(app.world()).startup.game_camera();
            app.insert_resource(GameCamera { on, ..default() });
        }
        app.init_resource::<CameraDriver>()
            .init_resource::<projection::DesktopDisplaySize>()
            .init_resource::<projection::AspectCorrectionOption>()
            .init_resource::<projection::PixelAspect>()
            .init_resource::<projection::SceneClip>()
            .init_resource::<projection::SplitBlend>()
            .add_message::<CameraTarget>()
            .add_message::<RoofTest>()
            .add_message::<CameraZoomedIn>()
            .add_message::<paragon_core::game::effects::CameraShakeApplied>()
            .add_message::<paragon_core::game_modes::game_mode_controller::CutsceneMarkedFinished>()
            // The camera's frame is the mode's update's (`GameModeExplore::Update` 0x00712F90 steers the player, then
            // `GameMode::Update` 0x00694640 opens with `UpdateCamera`, before `LodManager::Update`), and `FrameUpdate`
            // (0x005D7560) gives the scene's camera the rig's pose as that update returns, before `FrameStep` and the
            // interface's update: after the world pass has placed the frame's creatures, the cut's step and the
            // dialogue's update have said whose camera work it is, and the steering has read the view it steers by.
            .configure_sets(
                Update,
                CameraUpdateSet
                    .in_set(crate::frame::ModeUpdateSet)
                    .after(crate::conversation::cutscene::CutsceneStepSet)
                    .after(crate::conversation::dialogue::DialogueUpdate)
                    .after(crate::movement::steer::drive_leader),
            )
            .configure_sets(
                Update,
                (
                    CameraSystems::Resolve,
                    CameraSystems::Write,
                    CameraSystems::Update,
                    CameraSystems::Apply,
                )
                    .chain()
                    .in_set(CameraUpdateSet),
            )
            // A mode that places the rig from the frame's posed clips does so after the animation, and the scene's
            // camera is given that pose before the transforms are propagated and Bevy reads the projection. The four
            // sets keep their order there, whichever of them holds systems, so what is ordered against one of them
            // in `PostUpdate` stands where it stood.
            .configure_sets(
                PostUpdate,
                (
                    CameraSystems::Resolve,
                    CameraSystems::Write.after(bevy::app::AnimationSystems),
                    CameraSystems::Update,
                    CameraSystems::Apply,
                )
                    .chain()
                    .before(TransformSystems::Propagate)
                    .before(bevy::camera::CameraUpdateSystems),
            )
            .add_systems(
                Update,
                (
                    // The effects' shakes are started in the mode's update (`CCObject::ApplyCameraShake` 0x00695FE0),
                    // where the player's steering runs too (`GameModeExplore::Update` 0x00712F90), before the rig's
                    // update steps them.
                    start_told_shakes.in_set(CameraUpdateSet).before(CameraSystems::Update),
                    // A switch of mode clears the rig, the mode that drives it is resolved and a conversation's pose
                    // kept or put back.
                    (
                        rig::hold_finished_cut,
                        explore::switch_mode,
                        rig::resolve_driver,
                        rig::keep_free_pose,
                        rig::keep_conversation_pose,
                    )
                        .chain()
                        .in_set(CameraSystems::Resolve),
                    // The rig is updated, with the explore controller before it in the explore and combat modes.
                    (
                        explore::take_script_zoom
                            .pipe(explore::camera_rules)
                            .pipe(explore::update_camera),
                        explore::on_zoom_changed,
                    )
                        .chain()
                        .in_set(CameraSystems::Update),
                    // The scene's camera takes the rig's pose and clip planes.
                    (
                        rig::apply_pose,
                        projection::apply_clip,
                        projection::frame_update_split_blend,
                    )
                        .chain()
                        .in_set(CameraSystems::Apply),
                    // The controller's fade follows the mode's update (`GameModeController::Update` 0x00641F90).
                    cutoff::advance_roof_fade
                        .in_set(CameraUpdateSet)
                        .after(CameraSystems::Apply),
                ),
            )
            .add_systems(
                PostUpdate,
                (
                    rig::apply_pose.in_set(CameraSystems::Apply),
                    projection::update_pixel_aspect.before(bevy::camera::CameraUpdateSystems),
                    projection::apply_pixel_aspect
                        .in_set(bevy::camera::CameraUpdateSystems)
                        .after(bevy::render::camera::camera_system)
                        .before(bevy::camera::visibility::VisibilitySystems::UpdateFrusta),
                ),
            );
        register_fade(app);
    }
}

#[cfg(test)]
impl GameCameraPlugin {
    /// The system that resolves whose camera work moves the rig, the first of the camera's frame.
    pub(crate) fn resolve_driver_system() -> std::any::TypeId {
        IntoSystem::into_system(rig::resolve_driver).system_type()
    }
    /// The system that gives the rig's pose to the scene's camera.
    pub(crate) fn apply_pose_system() -> std::any::TypeId {
        IntoSystem::into_system(rig::apply_pose).system_type()
    }
    /// The system that steps the controller's roof fade, the last of the camera's share of the mode's update.
    pub(crate) fn advance_roof_fade_system() -> std::any::TypeId {
        IntoSystem::into_system(cutoff::advance_roof_fade).system_type()
    }
}

/// The camera's share of the mode's update in `Update` ([`crate::frame::ModeUpdateSet`]): the shakes started, the
/// frame's camera ([`CameraSystems`]) and the roofs' fade stepped. What reads the camera after the mode's update
/// (`LodManager::Update`, the interface's views) runs after it.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct CameraUpdateSet;

/// The frame's camera in four steps, in the mode's update ([`CameraUpdateSet`]): the mode that drives the camera
/// resolved, that mode's system placing the rig, the rig's update, the rig's pose applied to the scene's camera.
///
/// The same four are sets of `PostUpdate` in the same order, after the animation and before the transforms are
/// propagated: a mode whose placing reads the frame's posed clips puts its system in `PostUpdate`'s `Write`, and the
/// pose it writes is applied by `PostUpdate`'s `Apply` the same frame.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CameraSystems {
    Resolve,
    Write,
    Update,
    Apply,
}

fn register_fade(app: &mut App) {
    app.init_resource::<cutoff::Cutoff>()
        .init_resource::<cutoff::RoofFade>()
        .init_resource::<cutoff::SceneCutoff>()
        .init_resource::<near_fade::NearFade>()
        .init_resource::<crate::render::material_fade::ActiveTileFades>()
        .configure_sets(
            PostUpdate,
            CameraFadeSystems
                .after(TransformSystems::Propagate)
                .before(bevy::asset::AssetEventSystems),
        )
        .add_systems(
            PostUpdate,
            (
                // Apply object alpha after the doors and placeables have read the model state.
                near_fade::fade_near.after(crate::world::doors::fade_placeables),
                (cutoff::fade_roofs, crate::render::material_fade::update_chunk_tiles).chain(),
            )
                .in_set(CameraFadeSystems),
        );
}

/// The fades' systems, which what reads [`cutoff::SceneCutoff`] runs after: the near fade, the roofs', and the doors'
/// and placeables' (world/doors.rs).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct CameraFadeSystems;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vector::ToCore;
    use paragon_core::game::effects::EffectData;

    #[test]
    fn explore_focus_belongs_to_each_app() {
        let mut first = App::new();
        let mut second = App::new();
        assert_eq!(focus(first.world()), None);
        first.init_resource::<GameCamera>();
        second.init_resource::<GameCamera>();
        let target = paragon_core::math::Vec3::new(1.0, 2.0, 3.0);
        first.world_mut().resource_mut::<GameCamera>().focus = Some(target);
        assert_eq!(focus(first.world()), Some(target));
        assert_eq!(focus(second.world()), None);
        drop(first);
        let mut fresh = App::new();
        fresh.init_resource::<GameCamera>();
        assert_eq!(focus(fresh.world()), None);
    }

    /// The world and the game's camera, with the system that starts the shakes the world's effects told.
    fn app() -> App {
        let mut app = App::new();
        paragon_core::world::World::install(app.world_mut());
        app.init_resource::<GameCamera>()
            .add_message::<paragon_core::game::effects::CameraShakeApplied>()
            .add_systems(Update, start_told_shakes);
        app
    }

    /// Queues a temporary camera shake effect with its four floats and its length in seconds.
    fn shake_effect(app: &mut App, floats: [f32; 4], seconds: f32) {
        let effect = EffectData {
            duration_ms: (seconds * paragon_core::ai::ai_slice::MS_PER_SECOND) as i32,
            script: paragon_core::game::data_arrays::DataArrays::from(paragon_core::game::data_arrays::Lists {
                floats: floats.to_vec(),
                ..paragon_core::game::data_arrays::Lists::default()
            }),
            ..EffectData::default()
        };
        app.world_mut()
            .write_message(paragon_core::game::effects::CameraShakeApplied { holder: 1, effect });
    }

    fn shake(app: &mut App) -> Mut<'_, paragon_core::camera::CameraShake> {
        app.world_mut()
            .resource_mut::<GameCamera>()
            .map_unchanged(|game| &mut game.rig.shake)
    }

    /// A frame: the shakes started, and the rig's update of the shake with a step of nothing.
    fn frame(app: &mut App) {
        app.update();
        shake(app).update(0.0);
    }

    /// The offset after `dt` more of the shake, read with a step of 0.
    fn offset_after(app: &mut App, dt: f32) -> [f32; 3] {
        let mut s = shake(app);
        s.update(dt);
        s.update(0.0);
        s.offset().to_array()
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-6
    }

    /// `StartCameraShake` (0x0079D4FA-0x0079D516) hands `CameraRig::StartShake` (0x006C2390) the floats in order: the
    /// first two the frequencies x and y, the last two the amplitudes x and y. The floats are copied, not clamped,
    /// negated or swapped: negative and large ones reach the rig as given.
    #[test]
    fn the_four_floats_are_the_frequencies_then_the_amplitudes_in_order() {
        for [fx, fy, ax, ay] in [[2.0, 3.0, 0.5, 0.25], [-4.0, 7.0, -2.0, 30.0]] {
            let mut app = app();
            shake_effect(&mut app, [fx, fy, ax, ay], 1.0);
            frame(&mut app);
            assert!(shake(&mut app).running());
            // At time 0: sin 0 by amplitude x, cos 0 by amplitude y.
            assert_eq!(shake(&mut app).offset(), Vec3::new(0.0, ay, 0.0).core());
            let at = offset_after(&mut app, 0.1);
            assert!(close(at[0], (fx * 0.1).sin() * ax * 0.9), "{at:?}");
            assert!(close(at[1], (fy * 0.1).cos() * ay * 0.9), "{at:?}");
        }
    }

    /// The length is the effect's ms over 1000.0 (0x0079D4E8): an effect of 1500 ms, held as its 1.5 s, shakes for 1.5
    /// s, running at 1.375 s and over at 1.5 s.
    #[test]
    fn the_shake_lasts_the_effects_length_in_seconds() {
        let mut app = app();
        shake_effect(&mut app, [2.0, 3.0, 0.5, 0.25], 1500.0 / 1000.0);
        frame(&mut app);
        for _ in 0..11 {
            shake(&mut app).update(0.125);
        }
        assert!(shake(&mut app).running(), "still running at 1.375 s");
        shake(&mut app).update(0.125);
        assert!(!shake(&mut app).running(), "over at 1.5 s");
    }

    /// `StartShake`'s answer is dropped (0x0079D519 then RET): a shake asked for while one runs is lost, not kept for
    /// later, and the running one goes on as it was.
    #[test]
    fn a_shake_refused_while_one_runs_is_dropped() {
        let mut app = app();
        shake_effect(&mut app, [2.0, 3.0, 0.5, 0.25], 1.0);
        frame(&mut app);
        shake(&mut app).update(0.1);
        shake_effect(&mut app, [5.0, 6.0, 9.0, 8.0], 2.0);
        frame(&mut app);
        let at = offset_after(&mut app, 0.0);
        assert!(close(at[0], (2.0f32 * 0.1).sin() * 0.5 * 0.9), "{at:?}");
        assert!(close(at[1], (3.0f32 * 0.1).cos() * 0.25 * 0.9), "{at:?}");
        for _ in 0..10 {
            shake(&mut app).update(0.1);
        }
        assert!(!shake(&mut app).running());
        frame(&mut app);
        assert!(
            !shake(&mut app).running(),
            "the refused shake does not start once the first is over"
        );
    }

    /// Two shakes in one frame: each goes to `StartShake` in turn, so the first is taken and the second, met by a
    /// running shake, is refused.
    #[test]
    fn of_two_shakes_in_one_frame_the_first_is_taken() {
        let mut app = app();
        shake_effect(&mut app, [2.0, 3.0, 0.5, 0.25], 1.0);
        shake_effect(&mut app, [5.0, 6.0, 9.0, 8.0], 2.0);
        frame(&mut app);
        assert_eq!(shake(&mut app).offset(), Vec3::new(0.0, 0.25, 0.0).core());
        for _ in 0..10 {
            shake(&mut app).update(0.1);
        }
        assert!(!shake(&mut app).running(), "the first's 1 s, not the second's 2 s");
    }

    /// The game's camera plugin beside Bevy's transform and camera plugins, as the schedule tests build it.
    fn scheduled() -> App {
        let mut app = App::new();
        app.add_plugins((
            bevy::asset::AssetPlugin::default(),
            bevy::transform::TransformPlugin,
            bevy::camera::CameraPlugin,
            GameCameraPlugin,
        ));
        app
    }

    /// A pose a mode writes in `PostUpdate`'s `CameraSystems::Write` (e.g. a cut from Explore's 60° FOV to a dialog's
    /// 19.71° FOV) must be applied before Bevy's `CameraUpdateSystems`, so `Camera::clip_from_view()` reflects the new
    /// FOV on the very same frame rather than rendering one frame with stale explore FOV, and after the systems that
    /// write it.
    #[test]
    fn the_late_pose_is_applied_after_its_writers_and_before_bevy_camera_update_systems() {
        use crate::conversation::schedule_order::{id_of, order_of};
        fn camera_update_probe() {}
        fn late_writer_probe() {}
        let mut app = scheduled();
        app.add_systems(
            PostUpdate,
            (
                camera_update_probe.in_set(bevy::camera::CameraUpdateSystems),
                late_writer_probe.in_set(CameraSystems::Write),
            ),
        );
        let order = order_of(&mut app, PostUpdate);
        let at = |id: std::any::TypeId| order.iter().position(|t| *t == id).expect("registered in PostUpdate");
        let apply_pose = at(id_of(rig::apply_pose));
        let camera_update = at(id_of(camera_update_probe));
        let writer = at(id_of(late_writer_probe));
        assert!(
            writer < apply_pose,
            "a late writer ({writer}) must run before rig::apply_pose ({apply_pose})"
        );
        assert!(
            apply_pose < camera_update,
            "rig::apply_pose ({apply_pose}) must run before CameraUpdateSystems ({camera_update})"
        );
    }

    /// When the camera's frame is built, its steps shall all be systems of `Update`, in the order of the mode's
    /// update: the shakes started and the driver resolved, the rig updated, the rig's pose and clip planes given to
    /// the scene's camera, then the controller's roof fade. [GameMode::Update 0x00694640: UpdateCamera first;
    /// CClientExoApp::FrameUpdate 0x005D7560: the camera's pose after GameModeController::Update; that update's
    /// tail 0x00641F90: the roof fade advanced after the mode's update]
    #[test]
    fn the_cameras_frame_runs_in_update_in_the_modes_order() {
        use crate::conversation::schedule_order::{id_of, order_of};
        let mut app = scheduled();
        let order = order_of(&mut app, Update);
        let at = |id: std::any::TypeId| order.iter().position(|t| *t == id).expect("registered in Update");
        let steps = [
            ("resolve_driver", at(id_of(rig::resolve_driver))),
            ("keep_free_pose", at(id_of(rig::keep_free_pose))),
            ("on_zoom_changed", at(id_of(explore::on_zoom_changed))),
            ("apply_pose", at(id_of(rig::apply_pose))),
            ("apply_clip", at(id_of(projection::apply_clip))),
            (
                "frame_update_split_blend",
                at(id_of(projection::frame_update_split_blend)),
            ),
            ("advance_roof_fade", at(id_of(cutoff::advance_roof_fade))),
        ];
        for pair in steps.windows(2) {
            assert!(pair[0].1 < pair[1].1, "{} must run before {}", pair[0].0, pair[1].0);
        }
        let shakes = at(id_of(start_told_shakes));
        assert!(
            shakes < steps[2].1,
            "the shakes start before the rig's update steps them"
        );
    }
}
