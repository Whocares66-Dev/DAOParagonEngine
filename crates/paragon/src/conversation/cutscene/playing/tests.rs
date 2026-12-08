use super::adapter::{plain_actor, plain_curve, step_times};
use super::sampling::{sample, travel_at};
use super::stepping::StepHost;
use crate::conversation::cutscene::{Acted, Playing};
use bevy::prelude::*;
use paragon_core::conversation::cutscene::{self as rules, step};
use paragon_core::math::Quat as CoreQuat;
use paragon_formats::cutscene::{Action, Curve, Cutscene, Kind};

use crate::conversation::cutscene::tests_support::{
    ACTION_START, ACTION_STOP, CUT_RUN_TIME, IDENTITY_TURN, Key, POSE_LENGTH, POSE_START, STEP_END, action_of, base,
    blank_action, blank_actor, blank_animation, blank_kind, camera_jump, curve as curve_of, cut_of, jump_to_camera,
    jump_to_place, orientation_keys, play, position_keys, stage_camera, stage_place, timed, unturned, vertex,
};
use crate::conversation::cutscene::{ORIENTATION, ORIENTATION_FOLLOWS_CURVE, POSITION};
use crate::vector::ToCore;
use crate::vector::ToGlam;
use paragon_core::conversation::cutscene::actor::DEFAULT_HEIGHT;
use paragon_formats::cutscene::{Actor, PlayAnimation};
use paragon_formats::stage::{Camera, Stage};

/// A curve's slope at a time: core's `slope_at` (`Curve::SlopeAt` 0x007D2760) over the file's vertices.
fn slope_at(curve: &Curve, time: f32) -> f32 {
    rules::curve::slope_at(&plain_curve(curve), time)
}

/// An actor as the step reads it.
fn plain(actor: &Actor) -> step::Actor {
    plain_actor(actor, None)
}

fn core_stage(stage: (Vec3, Quat)) -> (paragon_core::math::Vec3, CoreQuat) {
    (stage.0.core(), stage.1.core())
}

/// Where a position track puts its actor at a time (core's `step::track_position`, 0x007D0660).
fn position_at(actor: &Actor, track: &Action, time: f32, stage: (Vec3, Quat)) -> Vec3 {
    let c = Vec3::new(sample(track, 0, time), sample(track, 1, time), sample(track, 2, time));
    step::track_position(&plain(actor), c.core(), core_stage(stage)).glam()
}

/// How an orientation track turns its actor at a time (core's `step::track_orientation`, 0x007CF6B0).
fn orientation_at(actor: &Actor, track: &Action, time: f32, stage: (Vec3, Quat)) -> Quat {
    let angles = Vec3::new(sample(track, 0, time), sample(track, 1, time), sample(track, 2, time));
    step::track_orientation(&plain(actor), angles.core(), core_stage(stage)).glam()
}

/// The turn an orientation-follows-curve action gives (core's `step::heading_turn`).
fn heading_turn(velocity: Vec3, stage: (Vec3, Quat)) -> Quat {
    step::heading_turn(velocity.core(), core_stage(stage)).glam()
}

/// Fixture: a stage camera tagged "cam" at `position` turned `orientation`, its field of view 35, looking at
/// nothing.
fn stage_cam(position: [f32; 3], orientation: Quat) -> Camera {
    Camera {
        position,
        orientation: orientation.to_array(),
        ..stage_camera("cam")
    }
}

/// Fixture: the stage's local places "a" and "b".
const PLACE_A: [f32; 3] = [0.0, 4.0, 0.0];
const PLACE_B: [f32; 3] = [2.0, 4.0, 0.0];

/// A sampling host without stage data, model overlays or ground.
fn test_host<'a>(cut: &'a Cutscene, random: &'a std::cell::Cell<paragon_core::random::Randoms>) -> StepHost<'a> {
    StepHost {
        name: "t",
        cut,
        stage: (Vec3::ZERO, Quat::IDENTITY),
        stage_file: None,
        henchman: None,
        heights: &[],
        order: &[],
        ground: None,
        gad: Default::default(),
        overlays: &[],
        random,
    }
}

/// The pose `ActionJumpToCamera::PlaceStageCamera` (0x007DEAF0) gives actor 0's JumpToCamera action (tag "cam",
/// from 0 s), through the host's public `stage_camera`. `jumps` are the other actors' JumpToPlace (tag, start);
/// `heights` by actor.
fn place_stage_camera_pose(
    stage: (Vec3, Quat),
    camera: Camera,
    jumps: &[(&str, f32)],
    heights: &[f32],
) -> Option<step::JumpPose> {
    let action = |kind: Kind, start: f32| timed(kind, start, start + 1.0);
    let mut actors = vec![Actor {
        id: 1,
        actions: vec![action(jump_to_camera("cam"), 0.0)],
        ..blank_actor()
    }];
    for (n, &(tag, start)) in jumps.iter().enumerate() {
        actors.push(Actor {
            id: n as u32 + 2,
            actions: vec![action(jump_to_place(tag), start)],
            ..blank_actor()
        });
    }
    let cut = cut_of(0.0, actors);
    let file = Stage {
        places: vec![stage_place("a", PLACE_A, ""), stage_place("b", PLACE_B, "")],
        cameras: vec![camera],
    };
    let order: Vec<usize> = (0..cut.actors.len()).collect();
    let random = std::cell::Cell::new(paragon_core::random::Randoms::default());
    let host = StepHost {
        stage,
        stage_file: Some(&file),
        heights,
        order: &order,
        ..test_host(&cut, &random)
    };
    step::Host::stage_camera(&host, 0, 0)
}

/// Fixture: a stage away from the origin, turned a quarter about z.
fn turned_stage() -> (Vec3, Quat) {
    (
        Vec3::new(10.0, 2.0, 3.0),
        Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
    )
}

/// Fixture: a stage camera 4 m behind the stage's origin and 1.5 m up, its LookingAtType 2 (a pitch), LookingFrom
/// the place A, LookingAt the place B.
fn pitching_cam() -> Camera {
    Camera {
        looking_at_type: 2,
        looking_from: "a".into(),
        looking_at_primary: "b".into(),
        ..stage_cam([0.0, -4.0, 1.5], Quat::IDENTITY)
    }
}

/// The camera's pose as the stage puts it, before any look-at: S.p + R(S.q) c.p, S.q c.q.
fn stage_placed(stage: (Vec3, Quat), position: [f32; 3], orientation: Quat) -> (Vec3, Quat) {
    (stage.0 + stage.1 * Vec3::from_array(position), stage.1 * orientation)
}

mod camera;
mod stepping;
