//! The game's explore camera (issue #26), as lib-agent-2 read the engine's (the controller and its
//! scene camera; DAOLib src/dao/Camera.h and lib-agent-2's note of 2026-10-18, constants checked in
//! the exe). It orbits a pivot over the creature it follows (the party's leader): the creature's
//! place plus the tactical view's pan, raised by the creature's height (apr_base Height, eased),
//! which blends to 1.8 m toward the tactical view; the yaw the way from the pivot to the camera,
//! from +x toward +y, the pitch from straight above.
//!
//! The parts: `explore` is the frame's one system, which hands core's `paragon_core::camera::update` the input and the
//! scene and runs the rig; `orbit` and `tactical` hold what it calls of the window. The fades of what is within 0.25 m of
//! the camera and of the roofs above it are `near_fade`'s and `cutoff`'s. `rig` says which mode's camera work moves the
//! rig this frame and is the one place the scene camera's transform and field of view are written, from the rig;
//! `projection` is the game's projection, the pixel-aspect factor and the pick's segment. Here: the state
//! ([`GameCamera`]), the messages of the follow, the plugins and what several of the parts share.

use crate::vector::ToGlam;
pub(crate) mod cutoff;
pub(crate) mod explore;
pub(crate) mod near_fade;
mod orbit;
pub(crate) mod projection;
mod pull_in;
pub(crate) mod rig;
mod tactical;

use bevy::prelude::*;
pub(crate) use orbit::release_cursor;
pub use rig::CameraDriver;

use paragon_core::camera::{CameraController, CameraRig};

/// The game's one camera: the rig every mode moves and the explore controller that moves it in the explore and combat
/// modes (the game-mode controller's +0x5C and +0x60, made once a process by `GameModeController::Initialize` 0x00641870),
/// their rules and numbers in `paragon_core::camera`. What the scene's camera shows is the rig's place, orientation and
/// field of view (`rig`'s `apply_pose`).
#[derive(Resource)]
pub struct GameCamera {
    pub controller: CameraController,
    pub rig: CameraRig,
    /// Whether the game's camera is wanted, else the free camera of the level viewer.
    on: bool,
    /// The window's cursor is hidden and held for the orbit (PlatformWin32's +0x5E).
    pub cursor_held: bool,
    /// The explore controller has placed the rig since the game's camera came on.
    placed: bool,
    /// A mode's camera work wrote the rig's pose this frame, so there is one to give the scene's camera.
    written: bool,
}

/// The camera rig's focus as the explore update last set it ([`GameCamera`]'s `focus`), for the path search's far-goal byte
/// (`GameModes::DistanceToFocus2D` 0x007C4A10 reads the game modes' rig, `[[0x00C327EC]+0x114]+0x60`, slot 12, from anywhere):
/// none before the explore camera has run.
static FOCUS: std::sync::RwLock<Option<paragon_core::math::Vec3>> = std::sync::RwLock::new(None);

/// The camera rig's focus ([`FOCUS`]).
pub fn focus() -> Option<paragon_core::math::Vec3> {
    FOCUS.read().ok().and_then(|f| *f)
}

/// Sets the focus [`focus`] answers.
pub(crate) fn publish_focus(focus: Option<paragon_core::math::Vec3>) {
    if let Ok(mut f) = FOCUS.write() {
        *f = focus;
    }
}

impl Default for GameCamera {
    fn default() -> Self {
        Self {
            controller: CameraController::default(),
            rig: CameraRig::default(),
            // A game made or loaded is the game's: its explore camera (#180), the free one the level viewer's.
            on: ["PARAGON_NEW_GAME", "PARAGON_LOAD", "PARAGON_FOLLOW"]
                .iter()
                .any(|v| std::env::var_os(v).is_some()),
            cursor_held: false,
            placed: false,
            written: false,
        }
    }
}

impl GameCamera {
    /// Whether the game's camera is wanted, else the free camera of the level viewer.
    pub fn is_on(&self) -> bool {
        self.on
    }

    /// The game's camera on, or the free one back (F with `PARAGON_DEBUG_CAMERA`, the remote control placing a camera, a
    /// game made or loaded).
    pub fn set_on(&mut self, on: bool) {
        self.on = on;
        if !on {
            self.placed = false;
        }
    }

    /// The remote control's setting of the view: a yaw and a pitch (radians) and the zoom (-1 tactical to 1 close), taken at
    /// once: the rig's records are cleared, so the next explore frame starts the orbit from these.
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

    /// `IsTacticalView` (0x0076EF10).
    pub fn is_tactical_view(&self) -> bool {
        self.controller.is_tactical_view()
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

    /// A mode's camera work puts the rig at `place` with `orientation` and a vertical field of view of `fov` degrees, at
    /// once, as the exe's modes do with `CameraRig::SetPosition` (0x006C45F0), `SetOrientation` (0x006C4EC0) and `SetFOV`
    /// (0x006C4B20) of 0 seconds.
    pub(crate) fn show(&mut self, place: paragon_core::math::Vec3, orientation: paragon_core::math::Quat, fov: f32) {
        self.rig.set_position([place.x, place.y, place.z, 0.0], 0.0, 0);
        self.rig.set_orientation(orientation, 0.0, false);
        self.rig.set_fov(fov, 0.0, 0);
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

/// What the player's controlled creature did to the camera's target, sent by the follow (`mark_controlled`) and the double
/// click: `SetTarget` with the reset flag (+0x25) and `SnapToTarget` (0x0076FCE0). `place` takes them in the order they
/// were sent.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub enum CameraTarget {
    /// A creature is followed that no creature was before (an area entered, a game made or loaded, a load's routine ended:
    /// `GameModeLoading::BeginFade` 0x006C60F0), or the game's camera came back on: the load-time placing behind it
    /// (`paragon_core::camera::settle`).
    Entered,
    /// Control switched to another creature (`FocusCameraOnObject` 0x00637220), the camera's creature having been at
    /// `from`: the camera moves to it rather than being reset behind it (#34).
    Switched { from: Vec3 },
    /// `SnapToTarget`: the focus at the controlled creature at once, the pan zeroed (0x0076EC00).
    Snap,
    /// `CameraRig::SetCollisionMode(0, true)` (0x006C2890) from a mode's enter (the loading mode's 0x006C596D, character
    /// creation's, the dialogue mode's 0x0068FEDB; [`paragon_core::gui::mode_effects::enter_clears_pull_in`]): the pull-in cleared.
    ClearPullIn,
}

/// The view was reset behind a creature this frame: the roof fade is set at once (0x00770FF0).
#[derive(Message, Clone, Copy, Debug)]
pub struct CameraReset;

/// The explore controller's update asked for the tutorial's zoom-in event (`TutorialControl::SendEvent(0x429, 0)`).
#[derive(Message, Clone, Copy, Debug)]
pub struct CameraZoomedIn;

/// The temporary camera shakes the world's effects applied (`EffectsManager::ApplyCameraShake` 0x0079F300), each started on
/// the rig as `CCObject::ApplyCameraShake` (0x00695FE0, [`paragon_core::camera::CameraShake::apply_camera_shake`]) starts it.
/// The shake's step is the rig's update's (`CameraRigShake::Update` 0x006C2440, at the end of `CameraRig::Update`).
fn apply_camera_shake(
    mut shakes: MessageReader<paragon_core::game::effects::CameraShakeApplied>,
    mut game: ResMut<GameCamera>,
) {
    for shake in shakes.read() {
        game.rig.shake.apply_camera_shake(&shake.effect);
    }
}

/// The shakes the world's effects applied since the last frame, taken for [`apply_camera_shake`].
fn shakes_applied(world: &mut paragon_core::world::WorldState) -> Vec<paragon_core::game::effects::CameraShakeApplied> {
    std::mem::take(&mut world.camera_shakes)
}

pub struct GameCameraPlugin;

impl Plugin for GameCameraPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<GameCamera>()
            .init_resource::<CameraDriver>()
            .init_resource::<projection::PixelAspect>()
            .init_resource::<projection::SceneClip>()
            .init_resource::<projection::SplitBlend>()
            .add_systems(PostUpdate, projection::apply_clip.before(TransformSystems::Propagate))
            .add_message::<CameraTarget>()
            .add_message::<CameraReset>()
            .add_message::<CameraZoomedIn>()
            .add_message::<paragon_core::game::effects::CameraShakeApplied>()
            .configure_sets(
                PostUpdate,
                (
                    CameraSystems::Resolve,
                    CameraSystems::Write,
                    CameraSystems::Update,
                    CameraSystems::Apply,
                )
                    .chain()
                    .before(TransformSystems::Propagate),
            )
            .init_resource::<crate::conversation::line_camera::LodOrigin>()
            // The effects' shakes are started in the mode's update (`CCObject::ApplyCameraShake` 0x00695FE0), where the
            // player's steering runs too (`GameModeExplore::Update` 0x00712F90).
            .configure_sets(Update, CameraUpdateSet.in_set(crate::frame::ModeUpdateSet))
            .add_systems(
                Update,
                (crate::boundary::relay(shakes_applied), apply_camera_shake)
                    .chain()
                    .in_set(CameraUpdateSet),
            )
            .add_systems(
                Update,
                crate::movement::steer::drive_leader.in_set(crate::frame::ModeUpdateSet),
            )
            // The frame's camera, once the frame's creatures are where they are drawn: a switch of mode clears the rig, the
            // mode that drives it is resolved and a conversation's pose kept or put back; the modes that place the rig themselves do; the rig is
            // updated, with the explore controller before it in the explore and combat modes; the scene's camera takes
            // the rig's pose.
            .add_systems(
                PostUpdate,
                (
                    (explore::switch_mode, rig::resolve_driver, rig::keep_conversation_pose)
                        .chain()
                        .in_set(CameraSystems::Resolve),
                    crate::conversation::line_camera::shot_parties
                        .pipe(crate::conversation::line_camera::dialogue_view)
                        .in_set(CameraSystems::Write),
                    (
                        explore::take_script_zoom
                            .pipe(explore::camera_rules)
                            .pipe(explore::update_camera),
                        explore::on_zoom_changed,
                    )
                        .chain()
                        .in_set(CameraSystems::Update),
                    (rig::apply_pose, projection::frame_update_split_blend)
                        .chain()
                        .in_set(CameraSystems::Apply),
                ),
            );
    }
}

/// The camera's share of the mode's update in `Update` ([`crate::frame::ModeUpdateSet`]): the shakes started. What reads
/// the camera after the mode's update (`LodManager::Update`) runs after it.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct CameraUpdateSet;

/// The frame's camera in four steps, before the transforms are propagated: the mode that drives the camera resolved, that
/// mode's system placing the rig, the rig's update, the rig's pose applied to the scene's camera.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CameraSystems {
    Resolve,
    Write,
    Update,
    Apply,
}

pub struct CameraFadePlugin;

impl Plugin for CameraFadePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<cutoff::Cutoff>()
            .init_resource::<cutoff::RoofFade>()
            .init_resource::<cutoff::SceneCutoff>()
            .init_resource::<near_fade::NearFade>()
            .add_systems(
                PostUpdate,
                (
                    near_fade::fade_near,
                    cutoff::fade_roofs,
                    (
                        crate::world::doors::show_doors_for_scene,
                        crate::world::doors::placeable_alphas.pipe(crate::world::doors::fade_placeables),
                    )
                        .chain(),
                )
                    .in_set(CameraFadeSystems)
                    .after(TransformSystems::Propagate),
            );
    }
}

/// The fades' systems, which what reads [`cutoff::SceneCutoff`] runs after.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct CameraFadeSystems;

/// What says whether a conversation or a cutscene is on.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct Scene<'w> {
    dialogue: Res<'w, crate::conversation::dialogue::Dialogue>,
    cutscenes: Res<'w, crate::conversation::cutscene::Cutscenes>,
}

impl Scene<'_> {
    /// Whether the game is in a mode the roofs show in: a conversation or a cutscene.
    pub(crate) fn on(&self) -> bool {
        self.cutscenes.playing.is_some() || self.dialogue.speaker().is_some()
    }
}

/// The first bone of a name under a creature, in any case.
pub(crate) fn bone_under(
    creature: Entity,
    name: &str,
    children: &Query<&Children>,
    bones: &Query<(&Name, &GlobalTransform)>,
) -> Option<Vec3> {
    children.iter_descendants(creature).find_map(|e| {
        let (n, at) = bones.get(e).ok()?;
        n.as_str()
            .eq_ignore_ascii_case(name)
            .then(|| crate::audio::mixer::to_game(at.translation()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vector::ToCore;
    use paragon_core::game::effects::EffectData;

    /// The world and the game's camera, with the system that starts the shakes after the relay of the world's shakes.
    fn app() -> App {
        let mut app = App::new();
        crate::scripting::rules::rules_into(app.world_mut(), paragon_core::world::World::default());
        app.init_resource::<GameCamera>()
            .add_message::<paragon_core::game::effects::CameraShakeApplied>()
            .add_systems(
                Update,
                (crate::boundary::relay(shakes_applied), apply_camera_shake).chain(),
            );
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
        crate::scripting::rules::rules_mut(app.world_mut())
            .camera_shakes
            .push(paragon_core::game::effects::CameraShakeApplied { holder: 1, effect });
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

    /// `StartCameraShake` (0x0079D4FA-0x0079D516) hands `CameraRig::StartShake` (0x006C2390) the floats in order: the first
    /// two the frequencies x and y, the last two the amplitudes x and y.
    #[test]
    fn the_four_floats_are_the_frequencies_then_the_amplitudes_in_order() {
        let mut app = app();
        shake_effect(&mut app, [2.0, 3.0, 0.5, 0.25], 1.0);
        frame(&mut app);
        assert!(shake(&mut app).running());
        assert_eq!(
            shake(&mut app).offset(),
            Vec3::new(0.0, 0.25, 0.0).core(),
            "at time 0: sin 0 by amplitude x, cos 0 by amplitude y"
        );
        let at = offset_after(&mut app, 0.1);
        assert!(close(at[0], (2.0f32 * 0.1).sin() * 0.5 * 0.9), "{at:?}");
        assert!(close(at[1], (3.0f32 * 0.1).cos() * 0.25 * 0.9), "{at:?}");
    }

    /// The floats are copied, not clamped, negated or swapped: negative and large ones reach the rig as given.
    #[test]
    fn the_floats_reach_the_rig_unclamped() {
        let mut app = app();
        shake_effect(&mut app, [-4.0, 7.0, -2.0, 30.0], 1.0);
        frame(&mut app);
        assert_eq!(shake(&mut app).offset(), Vec3::new(0.0, 30.0, 0.0).core());
        let at = offset_after(&mut app, 0.1);
        assert!(close(at[0], (-4.0f32 * 0.1).sin() * -2.0 * 0.9), "{at:?}");
        assert!(close(at[1], (7.0f32 * 0.1).cos() * 30.0 * 0.9), "{at:?}");
    }

    /// The length is the effect's ms over 1000.0 (0x0079D4E8): an effect of 1500 ms, held as its 1.5 s, shakes for 1.5 s,
    /// running at 1.375 s and over at 1.5 s.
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
        assert!(
            crate::scripting::rules::rules(app.world())
                .camera_shakes
                .is_empty()
        );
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

    /// Two shakes in one frame: each goes to `StartShake` in turn, so the first is taken and the second, met by a running
    /// shake, is refused.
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
}
