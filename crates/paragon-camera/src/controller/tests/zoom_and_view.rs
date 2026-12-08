//! The zoom and the view: the constructors, the zoom's change and a script's zoom, the view switch with the pitch
//! lock and the field of view, the reset behind the creature, the pivot's height and the focus with their eases,
//! the tests of the level and of the screen.

use super::super::*;
use super::rig_zoomed;
use crate::fixture::*;

/// Fixture: a frame shorter than the rig's substep, seconds.
const STEP: f32 = 0.01;
/// Fixture: a sphere radius from which the scene answers "met": every sphere, and the wide sphere alone
/// (between the 0.25 m of the narrow test and the 2.5 m of the wide one).
const EVERY_SPHERE: f32 = 0.0;
const WIDE_SPHERE_ONLY: f32 = 1.0;
/// Fixture: the client of the flat screen tests and of the tactical ones, pixels.
const FLAT_CLIENT: [f32; 2] = [800.0, 400.0];
const TACTICAL_CLIENT: [f32; 2] = [1600.0, 900.0];
/// Fixture: a creature's place far off any screen of these tests.
const FAR_OFF: Vec3 = Vec3::new(1000.0, 1000.0, 0.0);

/// A controller at `setting` with the view flag, the rig's blocked flag (+0x26) and the tactical block (+0x9E).
fn zoomed(setting: f32, tactical: bool, blocked: bool, tactical_blocked: bool) -> CameraController {
    CameraController {
        setting,
        tactical,
        blocked,
        tactical_blocked,
        ..CameraController::default()
    }
}

/// A stage whose scene answers "met" to spheres from that radius up and blocks its rays or not.
fn level(sphere_blocked_from: Option<f32>, ray_blocked: bool) -> Stage {
    let mut stage = Stage::with_scene();
    let scene = stage.scene_mut();
    scene.sphere_blocked_from = sphere_blocked_from;
    scene.ray_blocked = ray_blocked;
    stage
}

/// What `change` notches make of the setting at a `MouseZoomSensitivity`, as `ApplyZoomDelta` multiplies them.
fn notch(change: f32, sensitivity: f32) -> f32 {
    change * (sensitivity * ZOOM_STEP)
}

mod tactical_and_screen;
mod zoom_and_reset;
