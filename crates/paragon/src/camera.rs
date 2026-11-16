//! The game's explore camera (issue #26), as lib-agent-2 read the engine's (the controller and its
//! scene camera; DAOLib src/dao/Camera.h and lib-agent-2's note of 2026-10-18, constants checked in
//! the exe). It orbits a pivot over the creature it follows (the party's leader): the creature's
//! place plus the tactical view's pan, raised by the creature's height (apr_base Height, eased),
//! which blends to 1.8 m toward the tactical view; the yaw the way from the pivot to the camera,
//! from +x toward +y, the pitch from straight above.
//!
//! The parts: `explore` is the frame's two systems, `controls` and `place`; `zoom`, `orbit`, `tactical`, `focus` and
//! `pull_in` hold what they call, each with its part of the reading. The fades of what is within 0.25 m of the camera and
//! of the roofs above it are `near_fade`'s and `cutoff`'s. `rig` says who shows the camera (the explore camera, a line's
//! shot, a cut's, the picker's or creation's stage, or the free camera) and is the one place its transform and field of
//! view are written; `projection` is the game's projection, the pixel-aspect factor and the pick's segment. Here: the state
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
mod zoom;

use bevy::prelude::*;
pub(crate) use orbit::release_cursor;
pub use rig::{CameraPose, CameraRig};

use paragon_core::camera::{Camera as CameraState, RESET_PITCH};

/// The explore camera's state: one source of truth for the game's camera, the rules and numbers in `paragon_core::camera`
/// (the app's resource derefs to them). The explore, zoom, orbit, tactical, focus and pull-in parts keep their numbers
/// there; what the camera shows is a [`CameraPose`] (`rig`) that the active [`CameraRig`]'s system writes.
#[derive(Resource, Deref, DerefMut)]
pub struct GameCamera(CameraState);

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
        Self(CameraState {
            // A game made or loaded is the game's: its explore camera (#180), the free one the level viewer's.
            on: ["PARAGON_NEW_GAME", "PARAGON_LOAD", "PARAGON_FOLLOW"]
                .iter()
                .any(|v| std::env::var_os(v).is_some()),
            pitch: RESET_PITCH.to_radians(),
            ..CameraState::default()
        })
    }
}

impl GameCamera {
    /// Whether the game's explore camera is wanted (the rig [`CameraRig::Explore`] or a mode's over it), else the free
    /// camera of the level viewer.
    pub fn is_on(&self) -> bool {
        self.on
    }

    /// The game's camera on, or the free one back (F with `PARAGON_DEBUG_CAMERA`, the remote control placing a camera, a
    /// game made or loaded).
    pub fn set_on(&mut self, on: bool) {
        self.on = on;
    }

    /// The remote control's setting of the view: a yaw and a pitch (radians) and the zoom (-1 tactical to 1 close), the
    /// zoom taken at once.
    #[cfg(feature = "remote")]
    pub fn set_view(&mut self, yaw: Option<f32>, pitch: Option<f32>, zoom: Option<f32>) {
        self.on = true;
        if let Some(yaw) = yaw {
            self.yaw = yaw;
        }
        if let Some(pitch) = pitch {
            self.pitch = pitch;
        }
        if let Some(zoom) = zoom {
            self.zoom = zoom.clamp(-1.0, 1.0);
            self.setting = self.zoom;
        }
    }

    /// The orbit's yaw, radians (from +x toward +y, the way from the pivot to the camera).
    pub fn yaw(&self) -> f32 {
        self.yaw
    }

    /// Where the camera was placed and the orbit's focus, in the game's space, while the explore camera is on.
    pub(crate) fn eye_and_focus(&self) -> Option<(Vec3, Vec3)> {
        self.on
            .then_some(self.placed.zip(self.focus))
            .flatten()
            .map(|(eye, focus)| (eye.glam(), focus.glam()))
    }

    /// The middle button's grab of the tactical view is under way ([`CameraState::is_pan_dragging`], 0x0076EF60).
    pub fn grabbing(&self) -> bool {
        self.is_pan_dragging()
    }
}

/// What the player's controlled creature did to the camera's target, sent by the follow (`mark_controlled`) and the double
/// click: `SetTarget` with the reset flag (+0x25) and `SnapToTarget` (0x0076FCE0). `place` takes them in the order they
/// were sent.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub enum CameraTarget {
    /// A creature is followed that no creature was before (an area entered, a game made or loaded), or the game's camera
    /// came back on: the view is reset behind it (0x00770FF0).
    Entered,
    /// A load's routine ended and its area's load steps follow (`GameModeLoading::BeginFade` 0x006C60F0): the view is reset
    /// behind the controlled creature with its zoom synced and its eases ended (`Camera::begin_fade`).
    Faded,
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

/// The camera rig's shake (`paragon_core::camera::CameraShake`): started by the temporary camera shake effects the world
/// collected, advanced each frame. Its offset goes to the scene camera in the exe (`CClientExoApp::FrameUpdate` 0x005D7560,
/// slot 0x10), whose use of it is not read: nothing here draws it yet.
#[derive(Resource, Default, Deref, DerefMut)]
pub struct CameraShake(paragon_core::camera::CameraShake);

/// The temporary camera shakes the world's effects applied (`EffectsManager::ApplyCameraShake` 0x0079F300), each started on
/// the rig as `CCObject::ApplyCameraShake` (0x00695FE0, [`paragon_core::camera::CameraShake::apply_camera_shake`]) starts it.
/// The frame's step is the render clock's (`CameraRigShake::Update`, 0x006C2440).
fn apply_camera_shake(
    mut world: ResMut<crate::scripting::ScriptWorld>,
    mut shake: ResMut<CameraShake>,
    time: Res<Time<Real>>,
) {
    for (_, effect) in std::mem::take(&mut world.0.camera_shakes) {
        shake.apply_camera_shake(&effect);
    }
    shake.update(time.delta_secs());
}

pub struct GameCameraPlugin;

impl Plugin for GameCameraPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<GameCamera>()
            .init_resource::<CameraRig>()
            .init_resource::<CameraPose>()
            .init_resource::<CameraShake>()
            .init_resource::<projection::PixelAspect>()
            .init_resource::<projection::SceneClip>()
            .init_resource::<projection::SplitBlend>()
            .add_systems(PostUpdate, projection::apply_clip.before(TransformSystems::Propagate))
            .add_message::<CameraTarget>()
            .add_message::<CameraReset>()
            .configure_sets(
                PostUpdate,
                (CameraSystems::Resolve, CameraSystems::Write, CameraSystems::Apply)
                    .chain()
                    .before(TransformSystems::Propagate),
            )
            .init_resource::<crate::conversation::line_camera::LodOrigin>()
            // The mode's update after the world pass (`GameModeExplore::Update` 0x00712F90, `GameMode::Update` 0x00694640): the
            // player's steering (`UpdatePlayerSteering`, its orders first stepped next frame) and the camera's controller
            // and rig, the shake's step last in the rig's (`CameraRig::Update` 0x006C4C60 ends with `CameraRigShake::Update`).
            .configure_sets(Update, CameraUpdateSet.in_set(crate::frame::ModeUpdateSet))
            .add_systems(
                Update,
                (
                    zoom::script_zoom.before(explore::controls),
                    explore::controls,
                    explore::on_zoom_changed.after(explore::controls),
                    apply_camera_shake.after(explore::controls),
                )
                    .in_set(CameraUpdateSet),
            )
            .add_systems(
                Update,
                crate::movement::steer::drive_leader.in_set(crate::frame::ModeUpdateSet),
            )
            .add_systems(
                PostUpdate,
                (
                    rig::resolve_rig.in_set(CameraSystems::Resolve),
                    (explore::place, crate::conversation::line_camera::dialogue_view)
                        .chain()
                        .in_set(CameraSystems::Write),
                    (
                        rig::keep_conversation_pose,
                        rig::apply_pose,
                        projection::frame_update_split_blend,
                    )
                        .chain()
                        .in_set(CameraSystems::Apply),
                ),
            );
    }
}

/// The camera's controller and rig update in `Update` (`UpdateCamera`, `CameraRig::Update` 0x006C4C60), in [`crate::frame::ModeUpdateSet`];
/// what reads the camera after the rig (`LodManager::Update`) runs after it.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct CameraUpdateSet;

/// The frame's camera in three steps, before the transforms are propagated: the rig resolved, the systems of each rig
/// writing the pose (only the active rig's writes), the pose applied to the camera.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CameraSystems {
    Resolve,
    Write,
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
                        crate::world::doors::update_door_collision,
                        crate::world::doors::fade_placeables,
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

/// The script world and what says whether a conversation or a cutscene is on.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct Scene<'w> {
    pub(crate) world: Res<'w, crate::scripting::ScriptWorld>,
    dialogue: Res<'w, crate::conversation::dialogue::Dialogue>,
    cutscenes: Res<'w, crate::conversation::cutscene::Cutscenes>,
}

impl Scene<'_> {
    /// Whether the game is in a mode the roofs show in: a conversation or a cutscene.
    pub(crate) fn on(&self) -> bool {
        self.cutscenes.playing.is_some() || self.dialogue.speaker(&self.world).is_some()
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

    /// The world, the rig's shake and a still render clock (its step 0), with the shake's system.
    fn app() -> App {
        let mut app = App::new();
        app.insert_resource(crate::scripting::ScriptWorld(paragon_core::world::World::default()))
            .init_resource::<CameraShake>()
            .init_resource::<Time<Real>>()
            .add_systems(Update, apply_camera_shake);
        app
    }

    /// Queues a temporary camera shake effect with its four floats and its length in seconds.
    fn shake_effect(app: &mut App, floats: [f32; 4], seconds: f32) {
        let effect = EffectData {
            floats: floats.to_vec(),
            duration: seconds,
            ..EffectData::default()
        };
        app.world_mut()
            .resource_mut::<crate::scripting::ScriptWorld>()
            .0
            .camera_shakes
            .push((1, effect));
    }

    fn shake(app: &mut App) -> Mut<'_, CameraShake> {
        app.world_mut().resource_mut::<CameraShake>()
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

    /// The rig's clock is the frame's, not the world's: `CClientExoApp::FrameUpdate` (0x005D7560) hands
    /// `GameModeController::Update` the frame clock's step (0x005D759B) whether or not the game is paused (the pause
    /// jumps over `WorldTimer::Advance` alone, 0x005D757E), and `CameraRig::Update` (0x006C4C60) ends with the shake's
    /// step by it (0x006C4E90): a shake goes on, and ends, while the game is paused.
    #[test]
    fn frame_update_0x005d7560_the_shake_runs_while_the_game_is_paused() {
        use std::time::{Duration, Instant};
        let mut app = app();
        app.insert_resource(crate::frame::world_clock());
        app.world_mut().resource_mut::<Time<Virtual>>().pause();
        let start = Instant::now();
        app.world_mut().resource_mut::<Time<Real>>().update_with_instant(start);
        shake_effect(&mut app, [2.0, 3.0, 0.5, 0.25], 0.2);
        app.update();
        assert!(shake(&mut app).running());
        for frame in 1..=5u32 {
            let at = start + Duration::from_millis(u64::from(frame) * 50);
            app.world_mut().resource_mut::<Time<Real>>().update_with_instant(at);
            app.update();
        }
        assert_eq!(app.world().resource::<Time<Virtual>>().elapsed_secs(), 0.0);
        assert!(!shake(&mut app).running(), "the shake stood still under the pause");
    }

    /// `StartCameraShake` (0x0079D4FA-0x0079D516) hands `CameraRig::StartShake` (0x006C2390) the floats in order: the first
    /// two the frequencies x and y, the last two the amplitudes x and y.
    #[test]
    fn the_four_floats_are_the_frequencies_then_the_amplitudes_in_order() {
        let mut app = app();
        shake_effect(&mut app, [2.0, 3.0, 0.5, 0.25], 1.0);
        app.update();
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
        app.update();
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
        app.update();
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
        app.update();
        shake(&mut app).update(0.1);
        shake_effect(&mut app, [5.0, 6.0, 9.0, 8.0], 2.0);
        app.update();
        assert!(
            app.world()
                .resource::<crate::scripting::ScriptWorld>()
                .0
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
        app.update();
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
        app.update();
        assert_eq!(shake(&mut app).offset(), Vec3::new(0.0, 0.25, 0.0).core());
        for _ in 0..10 {
            shake(&mut app).update(0.1);
        }
        assert!(!shake(&mut app).running(), "the first's 1 s, not the second's 2 s");
    }
}
