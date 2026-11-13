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

pub(crate) mod cutoff;
pub(crate) mod explore;
pub(crate) mod near_fade;
mod orbit;
pub(crate) mod projection;
mod pull_in;
pub(crate) mod rig;
mod tactical;
mod zoom;

use crate::input::NumberedInput;
use bevy::prelude::*;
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
static FOCUS: std::sync::RwLock<Option<[f32; 3]>> = std::sync::RwLock::new(None);

/// The camera rig's focus ([`FOCUS`]).
pub fn focus() -> Option<[f32; 3]> {
    FOCUS.read().ok().and_then(|f| *f)
}

/// Sets the focus [`focus`] answers.
pub(crate) fn publish_focus(focus: Option<[f32; 3]>) {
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
            .map(|(eye, focus)| (Vec3::from(eye), Vec3::from(focus)))
    }

    /// The middle button's grab of the tactical view is under way.
    pub fn grabbing(&self) -> bool {
        self.grab.is_some()
    }
}

/// The camera's flat forward: from the pivot away from the camera, the horizontal direction it looks along (the rule is
/// core's).
pub(crate) fn flat_forward(yaw: f32) -> Vec2 {
    paragon_core::camera::flat_forward(yaw).into()
}

/// The camera's flat right, the horizontal direction to its right.
pub(crate) fn flat_right(yaw: f32) -> Vec2 {
    paragon_core::camera::flat_right(yaw).into()
}

/// The direction from the pivot to the camera on the orbit, the game's axes.
pub(crate) fn orbit_direction(yaw: f32, pitch: f32) -> Vec3 {
    paragon_core::camera::orbit_direction(yaw, pitch).into()
}

/// What the player's controlled creature did to the camera's target, sent by the follow (`mark_controlled`) and the double
/// click: `SetTarget` with the reset flag (+0x25) and `SnapToTarget` (0x0076FCE0). `place` takes them in the order they
/// were sent.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub enum CameraTarget {
    /// A creature is followed that no creature was before (an area entered, a game made or loaded), or the game's camera
    /// came back on: the view is reset behind it (0x00770FF0).
    Entered,
    /// Control switched to another creature (`FocusCameraOnObject` 0x00637220), the camera's creature having been at
    /// `from`: the camera moves to it rather than being reset behind it (#34).
    Switched { from: Vec3 },
    /// `SnapToTarget`: the focus at the controlled creature at once, the pan zeroed (0x0076EC00).
    Snap,
    /// `CameraRig::SetCollisionMode(0, true)` (0x006C2890) from the loading mode's enter (0x006C596D): the pull-in cleared.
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

/// `EffectsManager::ApplyCameraShake` (0x0079F300) hands `Camera::StartShake` (0x0079D4D0) the effect's length and its four
/// floats (frequency x and y, amplitude x and y: `CameraRig::StartShake` 0x006C2390; which float array they are read from is
/// INFERRED, the script's); the rig refuses one while another runs. The frame's step is the render clock's
/// (`CameraRigShake::Update`, 0x006C2440).
fn apply_camera_shake(
    mut world: ResMut<crate::scripting::ScriptWorld>,
    mut shake: ResMut<CameraShake>,
    time: Res<Time<Real>>,
) {
    for (_, effect) in std::mem::take(&mut world.0.camera_shakes) {
        let f = |i: usize| effect.floats.get(i).copied().unwrap_or(0.0);
        shake.start([f(0), f(1)], [f(2), f(3)], effect.duration);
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
    /// Whether the game is in a mode the near fade skips or the roofs show in: a conversation or a cutscene.
    pub(crate) fn on(&self) -> bool {
        self.cutscenes.playing.is_some() || self.dialogue.speaker(&self.world).is_some()
    }
}

/// A numbered input pair as an axis: 1 for the first down, -1 for the second, 0 for both or neither.
pub(super) fn axis(inputs: &crate::input::Inputs, plus: NumberedInput, minus: NumberedInput) -> f32 {
    f32::from(i8::from(inputs.is_down(plus)) - i8::from(inputs.is_down(minus)))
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
