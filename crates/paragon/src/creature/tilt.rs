//! The body tilt of four-legged creatures, corpses and sleepers (issue #72): wolves, dogs, bears and deer lean with the
//! slope they stand on, and a creature that lies dying lies along it. lib-agent-2's reading of the engine (GOG exe):
//! the per-frame routine 0x006A7AE0 over the target 0x006A7520, DAOLib dev/PATHFINDING.md (the tilt section).
//!
//! - **Who:** a creature whose apr_base row has `TerrainFollowPitch` or `TerrainFollowRoll` over 0 (16/4/1 for wolves,
//!   dogs, deer; 20/5/1 for bears; 90/90/0 for spiders and rats), with its `TerrainFollowPrecision`. While it lies (its
//!   current animation row's `State` == 1, `GetAnimState` 0x005CA710 through `paragon_core::animation::rows`) the
//!   limits become max(limit, 60 degrees) and the precision 1.
//! - **The target:** each ground normal n gives q = ShortestArc(Z, n) * Rz(heading); the pitch is the elevation of q's
//!   forward axis, the roll the twist left once the yaw and pitch are peeled off (positive pitch nose up, positive roll
//!   right side down). Precision 0: the one normal at the creature. Precision 1: GroundHeight's normals at pos +-
//!   facing * PerSpace, from the creature's height up, the two (pitch, roll) pairs averaged; a missed ray gives 0 and
//!   0. Clamped to the limits.
//! - **What turns:** the model only, about its origin (the feet), pitch then roll after the yaw; the creature's facing,
//!   place and walk are untouched. Here the model's trees hang from a [`Body`] node under the creature
//!   (`spawn_creature`), and that node is turned.
//! - **The slew,** per axis: cur += sign(d) * min(w * k * dt, |d|), w = 180 (1 - t) + 720 t degrees a second, t =
//!   min(|d| / 180, 1); k by the mover's state (+0xB20): 0.2 running, 0.8 walking, 0.1 standing with a root-motion clip
//!   held, 1 otherwise (stopping and a standing turn too).
//!
//! - **When the target is taken:** only while the creature's placement mark is set
//!   (`paragon_core::animation::tilt::Tilt`): `MarkPlacementDirty` 0x0069EE60 from `Play` on a change of State, a new
//!   place, a new facing and `BuildModel`, which also makes the tilt snap.
//!
//! The current row is the body's recorded one (core's `PlayingRows`, on the creature's object), as the engine's is
//! AnimBase +0x13C (`UpdateTerrainTilt` 0x006A7520 reads `GetAnimState(GetPlayingAnimation())`, 0x006956B0): a movement
//! cycle sets it to row 0 in both (`PlayTransition` and `OnEnterMotionMode` call `SetCurrentAnimation(0, ..)`;
//! `ClipSet::play_movement` records row 0).

use crate::creature::clipset::ClipSet;
use crate::movement::ground::Ground;
use crate::scripting::install_data::InstallData;
use crate::scripting::rules;
use crate::vector::ToCore;
use crate::world::level::{Install, creature_spawn::DrawnAs, hero::Walker};
use bevy::ecs::system::{SystemParam, SystemState};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::animation::tilt as tilt_rules;
use paragon_core::animation::tilt::{Params, Tilt, limits_of, rate};
use paragon_data::tables::Tables;

/// apr_base's worksheet.
const APPEARANCES: i32 = 2;

pub struct TiltPlugin;

impl Plugin for TiltPlugin {
    fn build(&self, app: &mut App) {
        // The gate the tilt (and `walk`) read, `ThrottleUpdate` 0x006A5200 (add_plugins takes 16 in a tuple).
        app.add_plugins(crate::creature::update_gate::UpdateGatePlugin);
        // `UpdateBodyTilt` (0x006A7AE0) follows the movement (`UpdateMovement` 0x006BB890, with the root motion) in
        // `RefreshIsInParty` (0x006BD4D0): after the controller and the root motion have placed and turned the
        // creature, in the client pass.
        app.add_systems(
            crate::scripting::world_pass::ClientPass,
            tilt.after(crate::creature::update_gate::UpdateGateSet)
                .after(crate::creature::root_motion::RootMotionSet),
        );
    }
}

/// The node under a creature that the model's trees hang from, and its tilt ([`Tilt`], with the creature's placement
/// mark). `seen_*` are what the creature had when the mark was last taken from it: `OnPositionChanged` and
/// `OnOrientationChanged` mark as the place or the facing is set, which here is a change seen between two frames.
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

/// The appearance row's tilt limits and precision (the appearance cache's +0xA8, +0xAC, +0xB0, 0x006A7570), with its
/// personal space (`CCCreature::PersonalSpace` 0x006A21A0, the calls at 0x006A76D4 and 0x006A771E:
/// [`paragon_core::game::combat::attack::reach::per_space_of`]). The height is the creature's own, by its gender's
/// column, and is set where the target is found ([`height`]).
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
        space: paragon_core::game::combat::attack::reach::per_space_of(data, row),
        height: 0.0,
    }
}

/// How far above the creature the precision-1 rays start: its `GetHeight(0)` (slot 0x1B0, `CCCreature::GetHeight`
/// 0x006A1A30, the call at 0x006A7615 with the 0 pushed at 0x006A7603), [`paragon_core::world::objects::get_height`]:
/// its appearance's `Height`, or `Height_F` for a female, 1.8 where the row has none. A drawn creature that is no
/// object of the script world has no gender to read: the row's `Height` over the same default.
fn height(world: &paragon_core::world::World, data: &InstallData, object: Option<u32>, row: i32) -> f32 {
    use paragon_core::world::game::Data;
    match object {
        Some(id) if world.get(id).is_some() => paragon_core::world::objects::get_height(world, data, id, true),
        _ => paragon_core::world::area::height_from_apr_base(|column| data.m2da_float(APPEARANCES, column, row, ""), 0),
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

/// Each body's tilt, in the client pass. Exclusive: the creature's height is read from the rules' world (core's
/// `get_height`) where its target is found, inside the tilt's own step, so each body is held across its step
/// ([`rules::body_scope`]); what the step reads of its creature is read before.
fn tilt(
    world: &mut World,
    frame: &mut SystemState<Tilting>,
    mut known: Local<HashMap<i32, Params>>,
    mut states: Local<HashMap<i32, i32>>,
) {
    if !rules::has_rules(world) || !world.contains_resource::<Install>() || !world.contains_resource::<Ground>() {
        return;
    }
    let mode = rules::rules(world).game_mode_controller().mode();
    let install = world.resource::<Install>().0.clone();
    let data = InstallData::new(&install, None);
    let mut state_of = |row: i32| {
        *states
            .entry(row)
            .or_insert_with(|| paragon_core::animation::rows::get_anim_state(&data, row))
    };
    let bodies: Vec<(Entity, Carrier)> = {
        let Ok(f) = frame.get(world) else { return };
        let frame_dt = f.time.delta_secs();
        f.bodies
            .iter()
            .filter_map(|(body, parent)| {
                let (place, drawn, walker, clips, gate, object) = f.creatures.get(parent.parent()).ok()?;
                Some((
                    body,
                    Carrier {
                        place: *place,
                        drawn: drawn.0,
                        walker: walker.map(|w| (w.sound_state(), w.orientation)),
                        clips: clips
                            .and_then(|_| f.rows.of(parent.parent()))
                            .map(|r| (r.plays(), r.previous(), r.current())),
                        dt: crate::creature::update_gate::UpdateGate::dt(gate, frame_dt),
                        object: object.and_then(|d| d.id(world)),
                    },
                ))
            })
            .collect()
    };
    for (entity, carrier) in bodies {
        let Carrier {
            place,
            drawn,
            walker,
            clips,
            dt,
            object,
        } = carrier;
        let moved = rules::body_scope::<Body, _>(world, entity, |world, body| {
            // The marks the creature's setters make (0x006AA884, 0x006B60F1, 0x006A019C), taken as they are seen: a
            // play of an animation, a new place, a new facing. They are set as they happen, whether or not the update
            // is a full one.
            let yaw = place.rotation.to_euler(EulerRot::ZXY).0;
            if body.seen_at.is_some_and(|was| was != place.translation)
                || (body.seen_at.is_some() && body.seen_yaw != yaw)
            {
                body.tilt.mark_placement_dirty(false);
            }
            (body.seen_at, body.seen_yaw) = (Some(place.translation), yaw);
            if let Some((plays, previous_row, row)) = clips
                && plays != body.seen_plays
            {
                body.seen_plays = plays;
                // The animation left is the previous row; before a first play `GetPlayingAnimation` (0x006956B0, CALL
                // 0x006AA7E6) answers 0, the movement tree's id, whose State the exe reads like any row's (CALL
                // 0x006AA7EC).
                let old = state_of(previous_row);
                body.tilt.mark_placement_on_state_change(old, state_of(row));
            }
            // `UpdateBodyTilt` is slot 0x160's, behind `ThrottleUpdate` (0x006A5200; creature/update_gate.rs).
            let dt = dt?;
            // GetAnimState of the current row (0x005CA710).
            let lying = clips.is_some_and(|(_, _, row)| state_of(row) == paragon_core::animation::rows::STATE_LYING);
            let p = *known.entry(drawn).or_insert_with(|| params(&install, &data, drawn));
            let w = rules::rules(world);
            // By the mover's state (+0xB20, 0x006A7AED), 0 for a creature with no controller.
            let rate = rate(
                walker.map_or(tilt_rules::STATE_STANDING, |(state, _)| state),
                object
                    .and_then(|o| w.creature(o))
                    .is_some_and(|c| c.root_motion.is_root_motion_clip_held()),
            );
            let ground = world.resource::<Ground>();
            // The area is the ground's: a creature is only here with a level up.
            body.tilt.update(mode, true, rate, dt, || {
                let (limits, precision) = limits_of(&p, lying);
                // Limits of 0 hold any angle to 0 (0x006A78F4), so the ground is not probed for them; any other limit,
                // a negative one too, is the exe's clamp's to answer.
                if limits == (0.0, 0.0) {
                    (0.0, 0.0)
                } else {
                    let height = height(w, &data, object, drawn);
                    // The walker's orientation where it has one (its controller's), else its transform's.
                    let orientation = walker.map_or_else(|| crate::vector::orientation_of(place.rotation), |(_, o)| o);
                    target(
                        ground,
                        Params { height, ..p },
                        place.translation,
                        orientation,
                        limits,
                        precision,
                    )
                }
            })
        })
        .flatten();
        if let Some((pitch, roll)) = moved
            && let Some(mut at) = world.get_mut::<Transform>(entity)
        {
            at.rotation = Quat::from_rotation_x(pitch.to_radians()) * Quat::from_rotation_y(roll.to_radians());
        }
    }
}

/// What the tilt reads of the app: each body with its creature, and the frame's time.
#[derive(SystemParam)]
struct Tilting<'w, 's> {
    time: Res<'w, Time>,
    bodies: Query<'w, 's, (Entity, &'static ChildOf), (With<Body>, With<Transform>)>,
    creatures: Query<
        'w,
        's,
        (
            &'static Transform,
            &'static DrawnAs,
            Option<&'static Walker>,
            Option<&'static ClipSet>,
            Option<&'static crate::creature::update_gate::UpdateGate>,
            Option<&'static crate::scripting::Draws>,
        ),
        Without<Body>,
    >,
    rows: crate::creature::clipset::Rows<'w, 's>,
}

/// A body's creature as the tilt reads it: its place, its appearance row, its walker's state and orientation vector,
/// its clips' play count and rows (previous, current), the time its update runs with this frame (none where it is
/// throttled), its object.
struct Carrier {
    place: Transform,
    drawn: i32,
    walker: Option<(u8, paragon_core::math::Vec3)>,
    clips: Option<(u32, i32, i32)>,
    dt: Option<f32>,
    object: Option<u32>,
}
