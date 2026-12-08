//! The orbit, the pull-in and its release, the look-at and the rig's whole update: rules of one exe function each,
//! asked at the function that holds them.

use super::super::*;
use crate::fixture::{Asked, Stage};
use crate::{CLOSE_RADIUS, FAR_RADIUS};

/// Fixture: the orbit's centre, the place its behaviours leave the camera at (10 m from it along +y), the
/// orbit's one radius (close and far alike, so the zoom does not move the place) and a frame's seconds.
const CENTRE: Vec3 = Vec3::ZERO;
const RAW: Vec3 = Vec3::new(0.0, 10.0, 0.0);
const RADIUS: f32 = 10.0;
const DT: f32 = 0.1;
/// Fixture: a substep's seconds under the rig's 0.015, so one update is one substep.
const SHORT: f32 = 0.01;
/// Fixture: the close pitch handed to the orbit, which only the pitch blend reads.
const CLOSE_PITCH: f32 = 1.0;

fn close_to(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-5
}

fn near_point(a: Vec3, b: Vec3) -> bool {
    (a - b).length() < 1e-5
}

fn same_turn(a: Quat, b: Quat) -> bool {
    a.dot(b).abs() > 0.999_999
}

fn z_turn(degrees: f32) -> Quat {
    Quat::from_yaw_pitch_roll(degrees, 0.0, 0.0)
}

/// A rig as made, with an orbit record about [`CENTRE`]: an update leaves it at [`RADIUS`] along +x.
fn orbit_rig() -> CameraRig {
    let mut rig = CameraRig::default();
    rig.start_orbit(NO_OBJECT, Vec3::ZERO, RADIUS, RADIUS, CLOSE_PITCH, Some(CENTRE));
    rig
}

/// A rig whose orbit is about [`CENTRE`], the behaviours' place and the final place at [`RAW`], looking at the
/// centre, with a pull and a release speed.
fn pulled(pull: f32, release: f32) -> CameraRig {
    let mut rig = orbit_rig();
    rig.blended = lanes(RAW);
    rig.place = lanes(RAW);
    rig.orientation = looking_along(CENTRE - RAW);
    rig.pull_in = pull;
    rig.release_speed = release;
    rig
}

/// One substep of the orbit record alone.
fn orbit_step(rig: &mut CameraRig, h: f32) {
    let mut orbit = *rig.orbit().expect("an orbit");
    rig.update_orbit(h, &mut orbit, &Around::nothing());
    *rig.orbit_mut().expect("an orbit") = orbit;
}

mod orbit;
mod pull_in;
