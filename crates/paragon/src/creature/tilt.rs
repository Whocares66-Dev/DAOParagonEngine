//! The body tilt of four-legged creatures, corpses and sleepers (issue #72): wolves, dogs, bears
//! and deer lean with the slope they stand on, and a creature that lies dying lies along it.
//! lib-agent-2's reading of the engine (GOG exe): the per-frame routine 0x006A7AE0 over the target
//! 0x006A7520, DAOLib dev/PATHFINDING.md (the tilt section).
//!
//! - **Who:** a creature whose apr_base row has `TerrainFollowPitch` or `TerrainFollowRoll` over 0
//!   (16/4/1 for wolves, dogs, deer; 20/5/1 for bears; 90/90/0 for spiders and rats), with its
//!   `TerrainFollowPrecision`. While it lies (its current animation row's `State` == 1, `GetAnimState` 0x005CA710 through
//!   `paragon_core::animation::rows`) the limits become max(limit, 60 degrees) and the precision 1.
//! - **The target:** each ground normal n gives q = ShortestArc(Z, n) * Rz(heading); the pitch is the
//!   elevation of q's forward axis, the roll the twist left once the yaw and pitch are peeled off
//!   (positive pitch nose up, positive roll right side down). Precision 0: the one normal at the
//!   creature. Precision 1: GroundHeight's normals at pos +- facing * PerSpace, from the creature's
//!   height up, the two (pitch, roll) pairs averaged; a missed ray gives 0 and 0. Clamped to the limits.
//! - **What turns:** the model only, about its origin (the feet), pitch then roll after the yaw; the
//!   creature's facing, place and walk are untouched. Here the model's trees hang from a [`Body`] node
//!   under the creature (`spawn_creature`), and that node is turned.
//! - **The slew,** per axis: cur += sign(d) * min(w * k * dt, |d|), w = 180 (1 - t) + 720 t degrees a
//!   second, t = min(|d| / 180, 1); k 0.2 running, 0.8 walking, 1 otherwise.
//!
//! INFERRED, not in the engine's reading: the target is taken every frame (the engine's only when a
//! dirty flag is set) and its rate w with it; the idle rate 0.1 while a root-motion clip plays is not
//! applied (1.0 is); the current row is the clip set's last played row (`ClipSet::row`), where the engine's is
//! AnimBase +0x13C, which a movement cycle also sets.

use crate::creature::clipset::ClipSet;
use crate::movement::ground::Ground;
use crate::scripting::install_data::InstallData;
use crate::world::level::{DrawnAs, Install, Walker};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::animation::tilt as tilt_rules;
use paragon_core::animation::tilt::{Params, limits_of, rate, step, weight};

/// apr_base's worksheet.
const APPEARANCES: i32 = 2;

pub struct TiltPlugin;

impl Plugin for TiltPlugin {
    fn build(&self, app: &mut App) {
        // The gate the tilt (and `walk`) read, `ThrottleUpdate` 0x006A5200 (add_plugins takes 16 in a tuple).
        app.add_plugins(crate::creature::update_gate::UpdateGatePlugin);
        // `UpdateBodyTilt` (0x006A7AE0) follows the movement (`UpdateMovement` 0x006BB890, with the root motion) in
        // `RefreshIsInParty` (0x006BD4D0): after the controller and the root motion have placed and turned the creature, and, as the
        // client pass, before the world's pass (`run_scripts`).
        app.add_systems(
            Update,
            tilt.after(crate::creature::update_gate::UpdateGateSet)
                .after(crate::creature::root_motion::RootMotionSet)
                .before(crate::scripting::run_scripts)
                .in_set(crate::frame::WorldPassSet),
        );
    }
}

/// The node under a creature that the model's trees hang from, and its tilt now (degrees).
#[derive(Component, Default)]
pub struct Body {
    pitch: f32,
    roll: f32,
}

fn params(install: &daolib_sys::Index, row: i32) -> Params {
    let cell = |column: &str| {
        install
            .worksheet_cell(APPEARANCES, row, column)
            .ok()
            .and_then(|c| c.number())
            .unwrap_or(0.0) as f32
    };
    Params {
        pitch: cell("TerrainFollowPitch"),
        roll: cell("TerrainFollowRoll"),
        precision: cell("TerrainFollowPrecision") as i32,
        space: cell("PerSpace"),
        height: cell("Height"),
    }
}

/// The (pitch, roll) in degrees of a creature at `at` heading `yaw`, clamped to its limits: the rule is core's, the normals
/// are the physics scene's.
fn target(ground: &Ground, p: Params, at: Vec3, yaw: f32, limits: (f32, f32), precision: i32) -> (f32, f32) {
    tilt_rules::target(
        |a| ground.probe(a).map(|h| h.normal),
        p,
        at.to_array(),
        yaw,
        limits,
        precision,
    )
}

#[allow(clippy::type_complexity)]
fn tilt(
    time: Res<Time>,
    install: Option<Res<Install>>,
    ground: Option<Res<Ground>>,
    mut known: Local<HashMap<i32, Params>>,
    mut lying_rows: Local<HashMap<i32, bool>>,
    mut bodies: Query<(&mut Transform, &mut Body, &ChildOf)>,
    creatures: Query<
        (
            &Transform,
            &DrawnAs,
            Option<&Walker>,
            Option<&ClipSet>,
            Option<&crate::creature::update_gate::UpdateGate>,
        ),
        Without<Body>,
    >,
) {
    let (Some(install), Some(ground)) = (install, ground) else {
        return;
    };
    let frame_dt = time.delta_secs();
    for (mut at, mut body, parent) in &mut bodies {
        let Ok((place, drawn, walker, clips, gate)) = creatures.get(parent.parent()) else {
            continue;
        };
        // `UpdateBodyTilt` is slot 0x160's, behind `ThrottleUpdate` (0x006A5200; creature/update_gate.rs).
        let Some(dt) = crate::creature::update_gate::UpdateGate::dt(gate, frame_dt) else {
            continue;
        };
        // GetAnimState of the current row (0x005CA710), kept per row.
        let lying = clips.and_then(ClipSet::row).is_some_and(|row| {
            *lying_rows
                .entry(row)
                .or_insert_with(|| paragon_core::animation::rows::is_lying(&InstallData::new(&install.0, None), row))
        });
        let p = *known.entry(drawn.0).or_insert_with(|| params(&install.0, drawn.0));
        let (limits, precision) = limits_of(&p, lying);
        let (wanted_pitch, wanted_roll) = if limits.0 > 0.0 || limits.1 > 0.0 {
            let yaw = place.rotation.to_euler(EulerRot::ZXY).0;
            target(&ground, p, place.translation, yaw, limits, precision)
        } else {
            (0.0, 0.0)
        };
        let rate = rate(
            walker.is_some_and(|w| w.speed > 0.01),
            walker.is_some_and(|w| w.running),
        );
        let (w_pitch, w_roll) = (weight(wanted_pitch - body.pitch), weight(wanted_roll - body.roll));
        let (pitch, roll) = (
            step(body.pitch, wanted_pitch, w_pitch, rate, dt),
            step(body.roll, wanted_roll, w_roll, rate, dt),
        );
        if pitch != body.pitch || roll != body.roll {
            body.pitch = pitch;
            body.roll = roll;
            at.rotation = Quat::from_rotation_x(pitch.to_radians()) * Quat::from_rotation_y(roll.to_radians());
        }
    }
}
