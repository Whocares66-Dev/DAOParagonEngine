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
//!   second, t = min(|d| / 180, 1); k by the mover's state (+0xB20): 0.2 running, 0.8 walking, 0.1 standing with a
//!   root-motion clip held, 1 otherwise (stopping and a standing turn too).
//!
//! - **When the target is taken:** only while the creature's placement mark is set (`paragon_core::animation::tilt::Tilt`):
//!   `MarkPlacementDirty` 0x0069EE60 from `Play` on a change of State, a new place, a new facing and `BuildModel`, which also
//!   makes the tilt snap.
//!
//! INFERRED, not in the engine's reading: the current row is the clip set's last played row (`ClipSet::row`), where the
//! engine's is AnimBase +0x13C, which a movement cycle also sets.

use crate::creature::clipset::ClipSet;
use crate::creature::root_motion::RootMotion;
use crate::movement::ground::Ground;
use crate::scripting::install_data::InstallData;
use crate::vector::ToCore;
use crate::world::level::{DrawnAs, Install, Walker};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::animation::tilt as tilt_rules;
use paragon_core::animation::tilt::{Params, Tilt, limits_of, rate};

/// apr_base's worksheet.
const APPEARANCES: i32 = 2;

/// An appearance's height where its row gives none: the float at 0x00AFEBA0 that `CAppearance::SizeFromAprBase` (0x00748A40)
/// seeds the height with at 0x00748A51.
const DEFAULT_HEIGHT: f32 = 1.8;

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

/// The node under a creature that the model's trees hang from, and its tilt ([`Tilt`], with the creature's placement mark).
/// `seen_*` are what the creature had when the mark was last taken from it: `OnPositionChanged` and `OnOrientationChanged` mark
/// as the place or the facing is set, which here is a change seen between two frames.
#[derive(Component)]
pub struct Body {
    tilt: Tilt,
    seen_at: Option<Vec3>,
    seen_yaw: f32,
    seen_plays: u32,
}

impl Default for Body {
    /// A body as `BuildModel` makes it (0x006BE1E1: marked, to apply at once: the tilt snaps).
    fn default() -> Self {
        Self {
            tilt: Tilt::built(),
            seen_at: None,
            seen_yaw: 0.0,
            seen_plays: 0,
        }
    }
}

/// The appearance row's tilt limits and precision (the appearance cache's +0xA8, +0xAC, +0xB0, 0x006A7570), with its personal
/// space (`CCCreature::PersonalSpace` 0x006A21A0, the calls at 0x006A76D4 and 0x006A771E: [`paragon_core::per_space_of`]). The
/// height is the creature's own, by its gender's column, and is set where the target is found ([`height`]).
fn params(install: &daolib_sys::Index, data: &InstallData, row: i32) -> Params {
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
        space: paragon_core::per_space_of(Some(data), row),
        height: 0.0,
    }
}

/// How far above the creature the precision-1 rays start: its `GetHeight(0)` (slot 0x1B0, `CCCreature::GetHeight` 0x006A1A30,
/// the call at 0x006A7615 with the 0 pushed at 0x006A7603), [`paragon_core::get_height`]: its appearance's `Height`, or
/// `Height_F` for a female, 1.8 where the row has none. A drawn creature that is no object of the script world has no gender
/// to read: the row's `Height` over the same default.
fn height(world: &paragon_core::World, data: &InstallData, object: Option<u32>, row: i32) -> f32 {
    use paragon_core::Data;
    match object {
        Some(id) if world.get(id).is_some() => paragon_core::get_height(world, Some(data), id, true),
        _ => data
            .m2da_float(APPEARANCES, "Height", row, "")
            .unwrap_or(DEFAULT_HEIGHT),
    }
}

/// The (pitch, roll) in degrees of a creature at `at` with the orientation vector `orientation` (the object's +0x130),
/// clamped to its limits: the rule is core's; the normals are the physics scene's.
fn target(
    ground: &Ground,
    p: Params,
    at: Vec3,
    orientation: paragon_core::math::Vec3,
    limits: (f32, f32),
    precision: i32,
) -> (f32, f32) {
    tilt_rules::target(
        |a| {
            ground
                .ground_height(a.to_array())
                .map(|h| paragon_core::math::Vec3::from_array(h.normal))
        },
        p,
        at.core(),
        orientation,
        limits,
        precision,
    )
}

fn tilt(
    time: Res<Time>,
    install: Option<Res<Install>>,
    ground: Option<Res<Ground>>,
    world: Option<Res<crate::scripting::ScriptWorld>>,
    mut known: Local<HashMap<i32, Params>>,
    mut states: Local<HashMap<i32, i32>>,
    mut bodies: Query<(&mut Transform, &mut Body, &ChildOf)>,
    creatures: Query<
        (
            &Transform,
            &DrawnAs,
            Option<&Walker>,
            Option<&ClipSet>,
            Option<&crate::creature::update_gate::UpdateGate>,
            Option<&crate::creature::root_motion::RootMotion>,
            Option<&crate::scripting::ScriptObject>,
        ),
        Without<Body>,
    >,
) {
    let (Some(install), Some(ground), Some(world)) = (install, ground, world) else {
        return;
    };
    let mode = world.0.interface.game_mode;
    let data = InstallData::new(&install.0, None);
    let mut state_of = |row: i32| {
        *states
            .entry(row)
            .or_insert_with(|| paragon_core::animation::rows::get_anim_state(&data, row))
    };
    let frame_dt = time.delta_secs();
    for (mut at, mut body, parent) in &mut bodies {
        let Ok((place, drawn, walker, clips, gate, root_motion, object)) = creatures.get(parent.parent()) else {
            continue;
        };
        // The marks the creature's setters make (0x006AA884, 0x006B60F1, 0x006A019C), taken as they are seen: a play of an
        // animation, a new place, a new facing. They are set as they happen, whether or not the update is a full one.
        let yaw = place.rotation.to_euler(EulerRot::ZXY).0;
        if body.seen_at.is_some_and(|was| was != place.translation) || (body.seen_at.is_some() && body.seen_yaw != yaw)
        {
            body.tilt.mark_placement_dirty(false);
        }
        (body.seen_at, body.seen_yaw) = (Some(place.translation), yaw);
        if let Some(clips) = clips
            && clips.plays() != body.seen_plays
        {
            body.seen_plays = clips.plays();
            if let Some(new) = clips.row() {
                // The animation left is the previous row; before a first play `GetPlayingAnimation` (0x006956B0, CALL 0x006AA7E6)
                // answers 0, the movement tree's id, whose State the exe reads like any row's (CALL 0x006AA7EC).
                let old = state_of(
                    clips
                        .previous_row()
                        .unwrap_or(crate::creature::clipset::MOVEMENT_ANIMATION),
                );
                body.tilt.mark_placement_on_state_change(old, state_of(new));
            }
        }
        // `UpdateBodyTilt` is slot 0x160's, behind `ThrottleUpdate` (0x006A5200; creature/update_gate.rs).
        let Some(dt) = crate::creature::update_gate::UpdateGate::dt(gate, frame_dt) else {
            continue;
        };
        // GetAnimState of the current row (0x005CA710).
        let lying = clips
            .and_then(ClipSet::row)
            .is_some_and(|row| state_of(row) == paragon_core::animation::rows::STATE_LYING);
        let p = *known
            .entry(drawn.0)
            .or_insert_with(|| params(&install.0, &data, drawn.0));
        // By the mover's state (+0xB20, 0x006A7AED), 0 for a creature with no controller.
        let rate = rate(
            walker.map_or(tilt_rules::STATE_STANDING, |w| w.sound_state()),
            root_motion.is_some_and(RootMotion::is_root_motion_clip_held),
        );
        // The area is the ground's: a creature is only here with a level up.
        let moved = body.tilt.update(mode, true, rate, dt, || {
            let (limits, precision) = limits_of(&p, lying);
            // Limits of 0 hold any angle to 0 (0x006A78F4), so the ground is not probed for them; any other limit, a
            // negative one too, is the exe's clamp's to answer.
            if limits == (0.0, 0.0) {
                (0.0, 0.0)
            } else {
                let height = height(&world.0, &data, object.map(|o| o.0), drawn.0);
                // The walker's orientation where it has one (its controller's), else its transform's.
                let orientation =
                    walker.map_or_else(|| crate::vector::orientation_of(place.rotation), |w| w.orientation);
                target(
                    &ground,
                    Params { height, ..p },
                    place.translation,
                    orientation,
                    limits,
                    precision,
                )
            }
        });
        if let Some((pitch, roll)) = moved {
            at.rotation = Quat::from_rotation_x(pitch.to_radians()) * Quat::from_rotation_y(roll.to_radians());
        }
    }
}
