//! Frame input, party, scene sweep trait, and options types passed into the camera update.

use crate::camera_rig::Around;
use paragon_math::math::{Vec2, Vec3};

/// What the physics scene answers the camera.
pub trait Sweeps {
    /// A capsule of `radius` (0.1 m tall) swept from `from` to `to` under `mask`: the first touch, if any
    /// (`World::SweepCapsuleNearest` 0x006490B0).
    fn camera_sweep(&self, from: Vec3, to: Vec3, radius: f32, mask: u32) -> Option<Vec3>;
    /// Whether the ray from `from` to `to` hits nothing under `mask` (`World::IsRayClear` 0x00648DA0).
    fn ray_clear(&self, from: Vec3, to: Vec3, mask: u32) -> bool;
    /// Whether a sphere of `radius` at `at` meets nothing under `mask` (`World::OverlapSphereNearest` 0x006493E0).
    fn sphere_clear(&self, at: Vec3, radius: f32, mask: u32) -> bool;
}

/// The camera's numbered inputs for a frame (`Input::RegisterActions` 0x006E30D0), as the explore and combat modes'
/// groups give them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Input {
    /// Input 14, the look button, and 16, the pan button, held.
    pub look: bool,
    pub pan: bool,
    /// The look latch ([`crate::look_latch::LookLatch`]): the hold has become a drag.
    pub latched: bool,
    /// The mouse's movement this frame, mickeys (inputs 11 and 12, and 17 and 18 for the pan).
    pub mouse: [i32; 2],
    /// The wheel's notches since the last update, in positive (the controller's +0x44: [`crate::wheel_notch`]).
    pub wheel: i32,
    /// Inputs 23 and 24, the zoom keys; 26 and 27, the turn keys; 9 and 10, the pitch keys; 19 to 22, the pan keys.
    pub zoom_in: bool,
    pub zoom_out: bool,
    pub turn_left: bool,
    pub turn_right: bool,
    pub pitch_up: bool,
    pub pitch_down: bool,
    pub pan_up: bool,
    pub pan_down: bool,
    pub pan_left: bool,
    pub pan_right: bool,
    /// Gamepad right-stick analog yaw/pitch rates (radians/sec normalized to controller scale).
    pub analog_yaw: f32,
    pub analog_pitch: f32,
    /// Input 43, the cursor's pixel, none where the input has no cursor.
    pub cursor: Option<[i32; 2]>,
    /// The cursor against the client rectangle for the screen's edge: its place and the client's size, pixels.
    pub edge: Option<([f32; 2], [f32; 2])>,
}

/// The client options the camera reads: `MouseSensitivity`, `MouseZoomSensitivity`, `InvertXAxis`, `InvertYAxis` and
/// `ScreenEdgePanning`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    pub sensitivity: f32,
    pub zoom_sensitivity: f32,
    pub invert_x: bool,
    pub invert_y: bool,
    pub edge_panning: bool,
}

/// The followed creature this frame: its place (+0x120), its forward (+0x130), its height (slot 108, asked with whether
/// it is on the followed list) and its personal space (slot +0x9C).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    pub place: Vec3,
    pub forward: Vec3,
    pub height: f32,
    pub space: f32,
}

/// A member of the active party (`CollectActivePartyMembers` 0x00770E80): its place, whether the selection holds it,
/// and its personal space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Member {
    pub place: Vec3,
    pub selected: bool,
    pub space: f32,
}

/// Who the tactical view's tests look at: the active party in its order, and the places of `IsHostileTargetInCentre`'s
/// creatures (0x00770A10: the members' attack targets that are active and hostile to the controlled creature).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Party {
    pub members: Vec<Member>,
    pub hostile_targets: Vec<Vec3>,
}

/// What a frame of the explore camera is given.
pub struct Frame<'a> {
    pub input: Input,
    pub options: Options,
    /// The followed creature, none where its id finds no creature.
    pub target: Option<Target>,
    pub party: &'a Party,
    /// The renderer camera's near plane and the client's size, for the tests of what is on the screen.
    pub near: f32,
    pub client: [f32; 2],
    pub around: Around<'a>,
    /// The ground under a pixel: the point of the horizontal plane at a height that the renderer camera's ray through
    /// the pixel meets (its unprojection, slot +0x44).
    pub ground_under: &'a dyn Fn([i32; 2], f32) -> Option<Vec2>,
}
