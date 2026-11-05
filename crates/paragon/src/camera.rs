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
mod focus;
mod near_fade;
mod orbit;
pub(crate) mod projection;
mod pull_in;
pub(crate) mod rig;
mod tactical;
mod zoom;

use crate::input::NumberedInput;
use bevy::prelude::*;
pub use rig::{CameraPose, CameraRig};

const CLOSE_RADIUS: f32 = 3.0;
const FAR_RADIUS: f32 = 20.0;
const CLOSE_FROM: f32 = 0.75;
/// `CameraControllerExplore::s_closeViewZoom` (0x00C0DFFC): the eased zoom (-1 to 1) under which the view is the tactical one
/// (`UpdateViewSwitch` 0x0076FBF0), which is [`CLOSE_FROM`] on the scene's 0 to 1.
const CLOSE_VIEW_ZOOM: f32 = 0.5;
const TACTICAL_PITCH: f32 = 45.0;
const RESET_PITCH: f32 = 85.0;
const TACTICAL_HEIGHT: f32 = 1.8;
const FOV_CLOSE: f32 = 60.0;
const FOV_TACTICAL: f32 = 42.5;
const SUBSTEP: f32 = 0.015;
/// The scene camera manager's longest step (0x00C038F4).
const MANAGER_STEP: f32 = 0.15;

/// The explore camera's state: one source of truth for the game's camera. The explore, zoom, orbit, tactical, focus and
/// pull-in parts keep their numbers here; what the camera shows is a [`CameraPose`] (`rig`) that the active [`CameraRig`]'s
/// system writes.
#[derive(Resource)]
pub struct GameCamera {
    on: bool,
    yaw: f32,
    /// The close view's pitch, radians from straight above.
    pitch: f32,
    /// The controller's zoom setting (-1 tactical to 1 close, the +0x48), and the scene's zoom eased toward it.
    zoom: f32,
    setting: f32,
    zoom_speed: f32,
    /// A script's zoom pending (SetZoomLevel; the controller's +0x50, -9999 none).
    zoom_pending: Option<f32>,
    /// The view flag (+0x90, `IsTacticalView` 0x0076EF10): the eased zoom was under `CLOSE_VIEW_ZOOM` at the last switch.
    tactical_view: bool,
    /// The close pitch kept as the view went out (+0x98, 65505 none), radians.
    pitch_kept: Option<f32>,
    /// The tactical view's pan over the ground (the game's x and y), as the view's tests last kept it.
    pan: Vec2,
    /// The pan the player's input asks for this frame (an arrow, the screen's edge or the middle button's grab, without the
    /// act button): the frame's `TacticalStep` goes to `PlayerPan` with it, and takes it.
    pan_wanted: Option<Vec2>,
    /// The controlled creature's place last frame (the controller's +0x80, written at the end of `UpdateFocus`).
    target_was: Option<Vec2>,
    /// `PullToParty`'s speed back toward the party (the controller's +0xEC), m/s.
    pull_party: f32,
    /// The pivot's height, eased to the creature's.
    height: f32,
    /// The party's height the tactical blend takes the focus to (the controller's +0xE8), eased; none until placed.
    party_z: Option<f32>,
    /// The orbit's yaw and pitch speeds, and the A/D turn's ramp.
    yaw_speed: f32,
    pitch_speed: f32,
    turn_ramp: f32,
    /// The window's cursor is hidden and held for the orbit (PlatformWin32's +0x5A).
    cursor_held: bool,
    /// The middle button's grab of the tactical view: the pixel it was pressed at and the pan then.
    grab: Option<(Vec2, Vec2)>,
    /// #34: the ease to the newly controlled creature: from where, how far through and how long.
    easing: Option<(Vec3, f32, f32)>,
    /// The ease's place as last stepped (the controller's +0x160): where a new ease begins while one runs
    /// (`BeginFocusEase` 0x007707D0).
    eased_at: Option<Vec3>,
    /// #151: the pull-in, metres from the orbit's place toward the pivot (+0x34), the release's
    /// speed (+0x38), and where the camera was last placed (+0x70).
    pull: f32,
    release: f32,
    placed: Option<Vec3>,
    /// The orbit's focus this frame (the controller's +0x70, written by `UpdateFocus` 0x00771250), the followed creature's
    /// place and the pan, or the ease; the roof fade's test (camera/cutoff.rs).
    focus: Option<Vec3>,
}

impl Default for GameCamera {
    fn default() -> Self {
        Self {
            // A game made or loaded is the game's: its explore camera (#180), the free one the level viewer's.
            on: ["PARAGON_NEW_GAME", "PARAGON_LOAD", "PARAGON_FOLLOW"]
                .iter()
                .any(|v| std::env::var_os(v).is_some()),
            yaw: 0.0,
            pitch: RESET_PITCH.to_radians(),
            zoom: 1.0,
            setting: 1.0,
            zoom_speed: 0.0,
            zoom_pending: None,
            tactical_view: false,
            pitch_kept: None,
            pan: Vec2::ZERO,
            pan_wanted: None,
            target_was: None,
            pull_party: 0.0,
            height: 1.75,
            party_z: None,
            yaw_speed: 0.0,
            pitch_speed: 0.0,
            turn_ramp: 0.0,
            cursor_held: false,
            grab: None,
            easing: None,
            eased_at: None,
            pull: 0.0,
            release: 0.0,
            placed: None,
            focus: None,
        }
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
        self.on.then_some(self.placed.zip(self.focus)).flatten()
    }

    /// `IsTacticalView` (0x0076EF10): the view flag (+0x90), set as the eased zoom falls under [`CLOSE_VIEW_ZOOM`] at the
    /// view's switch (`view_switch`) and clear again from above it. The pan's and the middle button's grab's, the cursor's
    /// "panning", combat's tactical mode (0x0070B540), the tilt's and the pull-in's test.
    pub fn tactical(&self) -> bool {
        self.tactical_view
    }

    /// The middle button's grab of the tactical view is under way.
    pub fn grabbing(&self) -> bool {
        self.grab.is_some()
    }

    /// The scene's zoom s, 0 tactical to 1 close.
    fn scene(&self) -> f32 {
        (self.zoom + 1.0) / 2.0
    }

    /// The steps of the focus's ease (`StepFocusEase` 0x00771250's call, `VectorEase::Update` 0x0076F7F0): from where the
    /// ease began to the creature at `live`, by `SineEaseVector` (0x0076EE60). The place it is at is kept as the ease's
    /// (+0x160); it is given, as the focus, only while the ease goes on.
    fn step_ease(&mut self, live: Vec3, dt: f32) -> Option<Vec3> {
        let eased = self.easing.map(|(from, done, length)| {
            let done = done + dt;
            let s = (done / length).min(1.0);
            let curve = (1.0 + (std::f32::consts::PI * s - std::f32::consts::FRAC_PI_2).sin()) * 0.5;
            self.easing = (s < 1.0).then_some((from, done, length));
            from.lerp(live, curve)
        });
        self.eased_at = eased;
        eased.filter(|_| self.easing.is_some())
    }
}

/// The camera's flat forward: from the pivot away from the camera, the horizontal direction it looks along (the yaw is
/// the way from the pivot to the camera).
pub(crate) fn flat_forward(yaw: f32) -> Vec2 {
    -Vec2::new(yaw.cos(), yaw.sin())
}

/// The camera's flat right, the horizontal direction to its right.
pub(crate) fn flat_right(yaw: f32) -> Vec2 {
    let forward = flat_forward(yaw);
    Vec2::new(forward.y, -forward.x)
}

/// The direction from the pivot to the camera on the orbit, the game's axes: the pitch from straight above, the yaw from
/// +x toward +y.
pub(crate) fn orbit_direction(yaw: f32, pitch: f32) -> Vec3 {
    Vec3::new(pitch.sin() * yaw.cos(), pitch.sin() * yaw.sin(), pitch.cos())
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
}

/// The view was reset behind a creature this frame: the roof fade is set at once (0x00770FF0).
#[derive(Message, Clone, Copy, Debug)]
pub struct CameraReset;

pub struct GameCameraPlugin;

impl Plugin for GameCameraPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<GameCamera>()
            .init_resource::<CameraRig>()
            .init_resource::<CameraPose>()
            .init_resource::<projection::PixelAspect>()
            .add_message::<CameraTarget>()
            .add_message::<CameraReset>()
            .configure_sets(
                PostUpdate,
                (CameraSystems::Resolve, CameraSystems::Write, CameraSystems::Apply)
                    .chain()
                    .before(TransformSystems::Propagate),
            )
            .add_systems(
                Update,
                (
                    zoom::script_zoom.before(explore::controls),
                    explore::controls,
                    crate::movement::steer::drive_leader.before(crate::movement::walk::click_route),
                ),
            )
            .add_systems(
                PostUpdate,
                (
                    rig::resolve_rig.in_set(CameraSystems::Resolve),
                    (explore::place, crate::conversation::line_camera::dialogue_view)
                        .chain()
                        .in_set(CameraSystems::Write),
                    rig::apply_pose.in_set(CameraSystems::Apply),
                ),
            );
    }
}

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
                    crate::world::doors::fade_placeables,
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
    f32::from(i8::from(inputs.down(plus)) - i8::from(inputs.down(minus)))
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
