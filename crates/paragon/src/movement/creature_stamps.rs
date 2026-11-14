//! The creatures' stamps on the walk grid (issue #130): when each creature's stamp is placed and lifted, the engine's
//! life events (DAOLib's dev/PATHFINDING.md section 12, lib-agent-2's reading of CCCreature::PlaceObstacle 0x006A3BC0 and
//! its callers). What a stamp writes is `walkgrid::stamps` (the grid's bytes are written there alone); this is the one
//! host system that says which creature has one, where and how.
//!
//! The engine places on each event: every position change (SetPosition's tail lifts and places), the stop that ends a walk
//! (a hard stamp), AddToArea, SetActive, SetGhost, a revive, and lifts on a death (except DecayBehaviour 2), a
//! deactivation. The state those events leave is what this system reads each frame, from the script world, and sets the
//! stamp to: a creature that is alive and active has a stamp at its place, soft while it walks or runs (counters only),
//! hard once it stands (kind 6, or 5 for a ghost); a creature that is dead or inactive has none. The result is the same
//! as the events' (every event ends in "lift, then place if alive and active, at the place and in the state it has"),
//! with the work done only for a creature whose place, state or ghost flag has changed since its stamp was made.
//!
//! Two faults of the engine's are deliberately not copied (DAOLib's dev/PATHFINDING.md section 12, :265 and :274, read
//! in full by lib-agent-2): Destroy and RemoveFromArea never lift, so a destroyed living creature leaves its stamp in the
//! area's grid until the grid is freed (and RemoveFromArea even re-places a standing one). Here a creature that is gone has
//! its stamp lifted. A third is ported, for parity, as a possible vanilla bug (issue #458): a bigger PersonalSpace set on a
//! placed stamp (`MovementPath::SetRadius` 0x00A62730, from SetupMovementPath) frees the record without a lift, so the next
//! lift clears the whole circle of the stamp it has, other creatures' kind-6 cells included ([`WalkGrid::set_radius`]); the
//! stamp keeps its old radius until the creature is next placed. Copied, being behaviour: a walk cancelled mid-way (ClearAllCommands sets the
//! state to 3 without StopMovement, 0x00A63AC0) leaves the stamp soft until the creature next moves (:271); only a walk
//! that arrives ends in the stop that places a hard one. A DecayBehaviour 2 corpse (Broodmother, High Dragon) keeps its
//! stamp until it moves, as the engine's (the death handler does not lift it; the IsDead gate refuses the next).

use crate::scripting::install_data::InstallData;
use crate::scripting::{ScriptObject, ScriptWorld};
use crate::vector::{ToCore, ToGlam};
use crate::world::level::Walker;
use bevy::prelude::*;
use paragon_core::Data;
use paragon_core::movement::walkgrid::CreatureStamp;
use std::collections::{HashMap, HashSet};

/// The DecayBehaviour whose corpse keeps its obstacle: the death hook skips `LiftObstacle` for it (`CMP EAX, 2` at 0x006B3647).
const DECAY_KEPT: i32 = 2;

/// The `ghost` state a creature's `SetCreatureIsGhost` (property 643) leaves: `creature+0xC90`.
pub fn is_ghost(o: &paragon_core::Object) -> bool {
    o.state.get("ghost").is_some_and(|&g| g != 0)
}

/// How near a walk's last point a creature stands for the walk to have arrived, in metres.
const ARRIVED: f32 = 0.25;

/// A creature's apr_base row: its PerSpace (the stamp's size) and its DecayBehaviour.
#[derive(Clone, Copy)]
pub struct Row {
    personal_space: f32,
    decay: i32,
}

/// What `sync` has cost (nanoseconds over frames, the slowest frame, and the stamps it placed), for the remote's debugging
/// (`paragon/stamps`): the frame cost of the model.
static COST: std::sync::Mutex<[u64; 4]> = std::sync::Mutex::new([0; 4]);

/// `{ frames, mean_us, max_us, placed }` of `sync`'s frames so far.
#[cfg(feature = "remote")]
pub fn cost() -> serde_json::Value {
    let c = COST.lock().map_or([0; 4], |c| *c);
    serde_json::json!({ "frames": c[0], "mean_us": c[1] as f64 / c[0].max(1) as f64 / 1000.0, "max_us": c[2] as f64 / 1000.0, "placed": c[3] })
}

/// Sets each drawn creature's stamp on the walk grid to what its life leaves it: see the module.
pub fn sync(
    grid: Option<ResMut<crate::movement::walk::Grid>>,
    world: Res<ScriptWorld>,
    install: Res<crate::world::level::Install>,
    creatures: Query<(&ScriptObject, Option<&Walker>)>,
    mut rows: Local<HashMap<i32, Row>>,
    mut seen: Local<HashSet<u32>>,
    mut ends: Local<HashMap<u32, (Vec2, bool)>>,
) {
    let Some(mut grid) = grid else { return };
    let started = std::time::Instant::now();
    let mut placed_now = 0;
    // The grid is changed every frame a creature moves: not a change the other readers of the resource need to be told of
    // (`walk::keep_current`'s copy is of the level's and the placeables' ground, which IsFree reads; it ignores stamps).
    let grid = &mut grid.bypass_change_detection().0;
    let data = InstallData::new(&install.0, None);
    seen.clear();
    for (object, walker) in &creatures {
        let id = object.0;
        let Some(o) = world.0.get(id) else { continue };
        if o.kind != paragon_core::ObjectType::Creature {
            continue;
        }
        seen.insert(id);
        let row = *rows.entry(o.appearance).or_insert_with(|| Row {
            personal_space: paragon_core::per_space_of(Some(&data), o.appearance),
            decay: data.decay_behaviour(o.appearance).unwrap_or(0),
        });
        let position = Vec2::new(o.position.x, o.position.y);
        let dead = world.0.creature_dead(id);
        let placed = grid.creature_stamp(id).copied();
        // A creature playing dead (a held SimulateDeath) has its stamp lifted by the death hook (`SEffectsHolder_OnDeath` 0x006B3620,
        // `LiftObstacle`); INFERRED (#169): that a later move of it places none, as a dead creature's.
        if dead || paragon_core::has_simulate_death(o) || !o.is_active() {
            // The death handler lifts (0x006B3620) unless the appearance's DecayBehaviour is 2; a later move lifts anyway
            // and the IsDead gate refuses the new stamp. SetActive off lifts.
            // The hook's DecayBehaviour test (0x006B364A) is all it asks: a creature playing dead keeps its stamp as a dead one.
            let kept = (dead || paragon_core::has_simulate_death(o)) // CALL 0x007A1284
                && row.decay == DECAY_KEPT
                && placed.is_some_and(|p| p.position == position.core());
            if placed.is_some() && !kept {
                grid.lift_creature(id);
            }
            continue;
        }
        // Soft while it walks or runs (state +0xB20 1 or 2, 0x006A3BDA): the walker has a path left to follow.
        let mut soft = walker.is_some_and(|w| w.is_walking());
        if soft {
            if let Some(end) = walker.and_then(|w| w.path.last()) {
                ends.insert(id, (end.xy().glam(), true));
            }
        } else if let Some((end, was_moving)) = ends.remove(&id)
            && placed.is_some_and(|p| p.soft && (was_moving || p.position == position.core()))
            && end.distance(position) > ARRIVED
        {
            // The walk was cut short (its command cleared before the path's end): the engine's state goes to 3 without the stop
            // that places a hard stamp, so the soft one stays until the creature next moves (:271).
            soft = true;
            ends.insert(id, (end, false));
        }
        // SetupMovementPath's SetRadius (CALL at 0x006A2A89): the record grows with a bigger PersonalSpace, the stamp not moved.
        grid.set_radius(id, row.personal_space); // CALL 0x006A2A89
        let want = CreatureStamp {
            position: position.core(),
            personal_space: row.personal_space,
            ghost: is_ghost(o),
            soft,
        };
        // A new PersonalSpace alone places nothing: the stamp is placed again only by the life events (a position change, a stop,
        // the ghost flag), at the radius it has then.
        let same = |p: CreatureStamp| p.position == want.position && p.ghost == want.ghost && p.soft == want.soft;
        if !placed.is_some_and(same) {
            grid.place_creature(id, want);
            placed_now += 1;
        }
    }
    let gone: Vec<u32> = grid.stamped_creatures().filter(|id| !seen.contains(id)).collect();
    for id in gone {
        grid.lift_creature(id);
        ends.remove(&id);
    }
    if let Ok(mut c) = COST.lock() {
        let ns = started.elapsed().as_nanos() as u64;
        c[0] += 1;
        c[1] += ns;
        c[2] = c[2].max(ns);
        c[3] += placed_now;
    }
}
