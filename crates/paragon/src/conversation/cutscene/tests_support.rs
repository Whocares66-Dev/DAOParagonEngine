//! What the cutscene's tests share.

#[cfg(test)]
use crate::conversation::cutscene::SET_FOG;
use crate::conversation::cutscene::SKIP_MARKER;
use crate::vector::ToCore;
use crate::vector::ToGlam;
use bevy::prelude::*;
use daolib_sys::{CurveVertex, Cutscene, CutsceneAction, CutsceneActor, CutsceneCurve};
use paragon_core::conversation::cutscene::step;

/// A main-hand (slot 3) weapon with a sheathed node and, where `drawn_node`, a drawn one, in a world of its own.
pub(super) fn wielded_world(slot: i32, drawn_node: bool) -> (World, crate::world::level::Wielded) {
    let mut world = World::new();
    let holder = world.spawn_empty().id();
    let sheathed = world.spawn_empty().id();
    let drawn = drawn_node.then(|| (world.spawn_empty().id(), Transform::from_xyz(0.0, 1.0, 0.0)));
    let w = crate::world::level::Wielded {
        holder,
        slot,
        sheathed: (sheathed, Transform::from_xyz(0.0, 2.0, 0.0)),
        drawn,
    };
    (world, w)
}

/// `step::snap_to_walkmesh` over the app's vectors and the ground's own trace (a place as three floats).
pub(super) fn snap_to_walkmesh(place: Vec3, trace: impl Fn([f32; 3], f32) -> Option<f32>) -> Option<Vec3> {
    step::snap_to_walkmesh(place.core(), |p, range| trace(p.to_array(), range)).glam()
}

pub(super) fn vertex(time: f32, value: f32, transition: u8) -> CurveVertex {
    CurveVertex {
        time,
        value,
        transition,
        ..Default::default()
    }
}

pub(super) fn curve(base: f32, vertices: Vec<CurveVertex>) -> CutsceneCurve {
    CutsceneCurve { base, vertices }
}

/// Fixture: a follower pose's start, the actor's transition delay.
pub(super) const POSE_START: f32 = 1.5;

/// Fixture: the length of the actor's pose clip.
pub(super) const POSE_LENGTH: f32 = 2.0;

/// Fixture: the pose test's action start.
pub(super) const ACTION_START: f32 = 0.0;

/// Fixture: the pose test's action stop.
pub(super) const ACTION_STOP: f32 = 0.5;

/// Fixture: the pose test's cut length.
pub(super) const CUT_RUN_TIME: f32 = 10.0;

/// Fixture: the end of the pose test's step.
pub(super) const STEP_END: f32 = 4.0;

/// A cut of one SetFog action (46) live from 0 to 10 s, its fog on, and a skip marker at 5 s.
pub(super) fn fog_cut() -> Cutscene {
    Cutscene {
        run_time: 10.0,
        actors: vec![CutsceneActor {
            actions: vec![
                CutsceneAction {
                    kind_type: SET_FOG,
                    stop: 10.0,
                    fog: Some(daolib_sys::CutFog {
                        enabled: true,
                        intensity: 0.5,
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                CutsceneAction {
                    kind_type: SKIP_MARKER,
                    start: 5.0,
                    ..Default::default()
                },
            ],
            ..Default::default()
        }],
        ..Default::default()
    }
}
