//! The focus, its eases, the pan and the input's read: one exe function's rule a test, asked at the function that
//! holds it.

use super::super::*;
use super::rig_zoomed;
use crate::fixture::*;

/// Fixture: a frame at 60 a second, and a quarter second, whose pan step at 20 m/s is 5 m exactly.
const FRAME: f32 = 1.0 / 60.0;
const QUARTER: f32 = 0.25;
/// Fixture: a pull speed held from the frame before, m/s, under one frame's fall of 900 / 60.
const SPEED_HELD: f32 = 7.0;
/// Fixture: a drag's anchor and a cursor, pixels.
const ANCHOR: [i32; 2] = [100, 200];
const CURSOR: [i32; 2] = [7, 8];

/// The eye the on-screen tests look from, 2 m up, and the rig there, looking along +y.
fn eye() -> Vec3 {
    Vec3::new(0.0, 0.0, 2.0)
}

fn rig_seeing() -> CameraRig {
    let mut rig = rig_zoomed(-1.0);
    rig.place = [eye().x, eye().y, eye().z, 0.0];
    rig
}

/// A creature 30 m ahead of the eye at its height: the screen's centre.
fn creature() -> Target {
    target_at(Vec3::new(0.0, 30.0, 2.0))
}

/// A creature behind the eye: off the screen.
fn creature_behind() -> Target {
    target_at(Vec3::new(0.0, -30.0, 2.0))
}

/// The point at the creature's depth that the eye's camera projects to the pixel (x, y).
fn at_pixel(x: f32, y: f32) -> Vec3 {
    let half = (degrees_to_radians(FOV_CLOSE) / 2.0).tan();
    let depth = creature().place.y - eye().y;
    Vec3::new(
        eye().x + (x / CLIENT[0] * 2.0 - 1.0) * half * (CLIENT[0] / CLIENT[1]) * depth,
        eye().y + depth,
        eye().z + (1.0 - y / CLIENT[1] * 2.0) * half * depth,
    )
}

/// A controller whose focus ease and height ramp run, a fifth through, the ease's value at `current` and the
/// ramp's at 0.9.
fn easing_at(current: Vec3) -> CameraController {
    CameraController {
        focus_ease: VectorEase {
            from: Vec3::new(9.0, 9.0, 9.0),
            to: Vec3::ZERO,
            seconds: 0.5,
            elapsed: 0.1,
            current,
            active: true,
        },
        height_ramp: HeightRamp {
            from: 2.0,
            to: TALL,
            seconds: 0.5,
            elapsed: 0.1,
            current: 0.9,
            active: true,
        },
        ..CameraController::default()
    }
}

mod pan_and_keep;
mod step_and_input;
mod target_and_view;
