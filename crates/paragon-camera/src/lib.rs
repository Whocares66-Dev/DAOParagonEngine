//! The camera (issue #392): one camera for the whole game, as the exe has it. [`CameraRig`] is the camera itself, the
//! one every game mode moves; [`CameraController`] is the player's intent for the explore and combat camera; [`update`]
//! is a frame of those two modes (`GameModeExplore::UpdateCamera` 0x0070B6C0: the controller's update, then the rig's),
//! and [`settle`] the load-time placing behind the creature. Every other mode updates the rig alone
//! (`GameMode::UpdateCamera` 0x006942C0: [`CameraRig::update_around`]) and places it with the rig's setters.
//!
//! Places are the game's (x, y, z, z up), angles radians unless a name says degrees, and nothing here knows an engine,
//! a clock or a window: the host hands a frame's input, the followed creature, the party, the scene's answers and the
//! frame's seconds ([`Frame`]), and takes the rig's place, orientation and field of view. The frame's seconds are the
//! frame clock's, not the world's: the camera runs while the game is paused (`CClientExoApp::FrameUpdate` 0x005D7560).
//!
//! The zoom: the controller's setting z from -1 (tactical) to 1 (close), the rig's zoom s = (z + 1) / 2 eased toward
//! it, the orbit's radius s x 3 + (1 - s) x 20 m. The close view is s from 0.75 up; zooming out past it goes all the
//! way to the tactical view (s = 0), zooming in from there back to s = 0.75. Between, by t = 1 - s / 0.75, the pitch
//! goes to 45 degrees, the pivot's height to 1.8 m and the field of view from 60 to 42.5 degrees.

pub mod camera_rig;
mod constants;
#[cfg(test)]
mod contract;
#[cfg(test)]
mod contract_tests;
pub mod controller;
#[cfg(test)]
mod fixture;
pub mod look_latch;
mod projection;
#[cfg(test)]
mod tests;
mod types;

pub use camera_rig::{Around, CameraRig, CameraShake, CollisionMode, Trail};
pub use constants::{
    AREA_NEAR, CLOSE_RADIUS, CLOSE_VIEW_ZOOM, FAR_RADIUS, FOV_CLOSE, FOV_TACTICAL, MANAGER_STEP, MICKEY, NDC_HALF,
    ORBIT_RATE_MAX, PAN_SPEED, PITCH_MAX, PITCH_MIN, PULL_MASK, PULL_RADIUS, RESET_PITCH, ROOF_CUTOFF_DEFAULT,
    ROOF_CUTOFF_HEIGHTS, SETTLE_STEP, SHAKE_DEGREES, SUBSTEP, TACTICAL_HEIGHT, TACTICAL_PITCH, TILT_KEY_RATE,
    ZOOM_KEY_RATE, ZOOM_STEP,
};
pub use controller::{CameraController, Told};
pub use projection::{
    contains_point_with_margin, edge_pan, from_spherical, get_roof_cutoff_height, get_view_blend,
    is_camera_above_roof_cutoff, is_object_on_screen, on_screen, party_height, substeps, to_spherical, turn_behind,
    viewport_pixel, wheel_notch,
};
pub use types::{Frame, Input, Member, Options, Party, Sweeps, Target};

pub(crate) use constants::{
    BACK_FAR, CLOSE_PITCH_EASE, CLOSE_PITCH_EPSILON, FOCUS_EASE_MAX_DISTANCE, FOCUS_EASE_MIN_SECONDS,
    FOCUS_EASE_SECONDS, HOSTILE_MARGIN, KEY_TURN_GAIN, KEY_TURN_START, MEMBER_MARGIN, MIN_INPUT_STEP, MIN_WAY,
    NEAREST_START, NO_MARGIN, ORBIT_DAMP, ORBIT_GAIN, PAN_MIN_SQ, PARTY_EASE, PARTY_PULL, PARTY_SNAP, PULL_BACK_DOT,
    PULL_EPSILON, PULL_IN, RELEASE_BAND, RELEASE_GAIN, RELEASE_MAX, SELECTED_MARGIN, TACTICAL_RAY_MASK,
    TARGET_HEIGHT_EASE_SECONDS, TARGET_HEIGHT_SNAP, WIDE_SCALE, ZOOM_EASE_GAIN, ZOOM_EASE_MAX,
};
#[cfg(test)]
pub(crate) use paragon_math::math::Vec2;
pub(crate) use paragon_math::math::Vec3;
pub(crate) use projection::ScreenProjector;

/// `GameModeExplore::UpdateCamera` (0x0070B6C0, which combat inherits), a frame of the explore and combat modes'
/// camera: `CameraControllerExplore::Update` (0x007714B0), then `CameraRig::Update` (0x006C4C60), whose tactical sphere
/// test flags the controller. So the rig eases the zoom and runs the lag after the controller's whole update, on the rates
/// and the records the controller just handed it.
pub fn update(controller: &mut CameraController, rig: &mut CameraRig, frame: &Frame, dt: f32) -> Told {
    let told = controller.update(rig, frame, dt);
    if rig.update_around(dt, &frame.around) {
        controller.flag_blocked();
    }
    told
}

/// The load-time placing (`GameModeLoading::Enter` 0x006C5950 when the mode left was a conversation or a cutscene,
/// `GameModeLoading::BeginFade` 0x006C60F0, `CCArea::ReadFromSave` 0x006882C0), after the host's `SetTarget` of the
/// controlled creature: the reset byte, `SyncZoomToScene`, then both updates once with a step of 65505 s, so the camera
/// is behind the creature before the first frame.
///
/// The trail is off at that placing: the arrival hard-stops the controlled creature and clears its path (`PlaceParty`
/// 0x006C74C9), so its `CCCreature::UpdateMovement` (0x006BB890) answers false and clears the trail before `BeginFade`
/// runs; a trail kept from a click's walk to an exit or before a save load would swing the settled view round to where
/// the old camera stood (#475, #593).
pub fn settle(controller: &mut CameraController, rig: &mut CameraRig, frame: &Frame, room_level: bool) -> Told {
    rig.trail.clear();
    controller.request_reset();
    controller.sync_zoom_to_scene(rig, room_level, frame.target.as_ref().map(|t| t.place));
    update(controller, rig, frame, SETTLE_STEP)
}
