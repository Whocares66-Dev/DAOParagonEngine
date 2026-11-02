//! The game's explore camera (issue #26), as lib-agent-2 read the engine's (the controller and its
//! scene camera; DAOLib src/dao/Camera.h and lib-agent-2's note of 2026-10-18, constants checked in
//! the exe). It orbits a pivot over the creature it follows (the party's leader): the creature's
//! place plus the tactical view's pan, raised by the creature's height (apr_base Height, eased),
//! which blends to 1.8 m toward the tactical view; the yaw the way from the pivot to the camera,
//! from +x toward +y, the pitch from straight above.
//!
//! The parts: `explore` is the frame's two systems, `controls` and `place`; `zoom`, `orbit`, `tactical`, `focus` and
//! `pull_in` hold what they call, each with its part of the reading. The fades of what is within 0.25 m of the camera and
//! of the roofs above it are `near_fade`'s and `cutoff`'s. Here: the state ([`GameCamera`]), the plugins and what several
//! of the parts share.

pub(crate) mod cutoff;
pub(crate) mod explore;
mod focus;
mod near_fade;
mod orbit;
mod pull_in;
mod tactical;
mod zoom;

use crate::input::NumberedInput;
use bevy::prelude::*;

const CLOSE_RADIUS: f32 = 3.0;
const FAR_RADIUS: f32 = 20.0;
const CLOSE_FROM: f32 = 0.75;
const TACTICAL_PITCH: f32 = 45.0;
const RESET_PITCH: f32 = 85.0;
const TACTICAL_HEIGHT: f32 = 1.8;
const FOV_CLOSE: f32 = 60.0;
const FOV_TACTICAL: f32 = 42.5;
const SUBSTEP: f32 = 0.015;
/// The scene camera manager's longest step (0x00C038F4).
const MANAGER_STEP: f32 = 0.15;

/// The explore camera's state.
#[derive(Resource)]
pub struct GameCamera {
    pub on: bool,
    pub yaw: f32,
    /// The close view's pitch, radians from straight above.
    pub pitch: f32,
    /// The controller's zoom setting (-1 tactical to 1 close), and the scene's zoom eased toward it.
    pub zoom: f32,
    pub zoom_goal: f32,
    zoom_speed: f32,
    /// A script's zoom pending (SetZoomLevel; the controller's +0x50, -9999 none).
    zoom_pending: Option<f32>,
    /// The view flag (+0x90): the eased zoom was under 0.5 at the last switch.
    tactical_view: bool,
    /// The close pitch kept as the view went out (+0x98, 65505 none), radians.
    pitch_kept: Option<f32>,
    /// The tactical view's pan over the ground (the game's x and y).
    pub pan: Vec2,
    /// The pan as the tactical view's tests last kept it (`place`): what the frame's input moved it from.
    pan_kept: Vec2,
    /// This frame's `TacticalStep` goes to `PlayerPan`: an arrow or the screen's edge, or the middle button, without the
    /// act button.
    panning: bool,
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
    behind_of: Option<Entity>,
    /// #34: a switch of control (follow.rs): where the camera's creature was, taken by `place`.
    switched_from: Option<Vec3>,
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
    /// The view was reset behind a creature this frame: the roof fade is set at once (0x00770FF0).
    pub(crate) reset: bool,
    /// Frames left in which a switch of control snaps rather than eases (`SnapToTarget` 0x0076FCE0, hud.rs).
    snap: u8,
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
            zoom_goal: 1.0,
            zoom_speed: 0.0,
            zoom_pending: None,
            tactical_view: false,
            pitch_kept: None,
            pan: Vec2::ZERO,
            pan_kept: Vec2::ZERO,
            panning: false,
            target_was: None,
            pull_party: 0.0,
            height: 1.75,
            party_z: None,
            yaw_speed: 0.0,
            pitch_speed: 0.0,
            turn_ramp: 0.0,
            cursor_held: false,
            grab: None,
            behind_of: None,
            switched_from: None,
            easing: None,
            eased_at: None,
            pull: 0.0,
            release: 0.0,
            placed: None,
            focus: None,
            reset: false,
            snap: 0,
        }
    }
}

impl GameCamera {
    /// Where the camera was placed and the orbit's focus, in the game's space, while the explore camera is on.
    pub(crate) fn eye_and_focus(&self) -> Option<(Vec3, Vec3)> {
        self.on.then_some(self.placed.zip(self.focus)).flatten()
    }

    /// The tactical view (the pan's and the middle button's grab's, `pan`): the scene's zoom short of the close view.
    pub fn tactical(&self) -> bool {
        self.scene() < CLOSE_FROM
    }

    /// The middle button's grab of the tactical view is under way.
    pub fn grabbing(&self) -> bool {
        self.grab.is_some()
    }

    /// The scene's zoom s, 0 tactical to 1 close.
    fn scene(&self) -> f32 {
        (self.zoom + 1.0) / 2.0
    }
}

pub struct GameCameraPlugin;

impl Plugin for GameCameraPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<GameCamera>()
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
                (explore::place, crate::conversation::line_camera::dialogue_view)
                    .chain()
                    .before(TransformSystems::Propagate),
            );
    }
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
                    crate::world::doors::fade_doors,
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
