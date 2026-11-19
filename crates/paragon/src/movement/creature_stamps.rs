//! The creatures' stamps on the walk grid (issue #130): when each creature's stamp is placed and lifted, the engine's
//! life events (DAOLib's dev/PATHFINDING.md section 12, lib-agent-2's reading of CCCreature::PlaceObstacle 0x006A3BC0 and
//! its callers). What a stamp writes is `walkgrid::stamps` (the grid's bytes are written there alone); this is the one
//! host system that says which creature has one, where and how.
//!
//! The engine places on each event: every position change (OnPositionChanged's tail lifts and places), StopMovement (the
//! stop that ends a walk, a hard stamp), AddToArea, SetActive, SetGhost, a revive, and lifts on a death (except
//! DecayBehaviour 2), a deactivation. This system reads each frame what those events leave, from the script world and the
//! walker (its place, its ghost flag, a StopMovement since the last frame: `MovementController::obstacle_due`), and places
//! the stamp again where one of them happened (`CreatureStamp::placed_again`), soft where the creature's state then is
//! walking or running (counters only), hard otherwise (kind 6, or 5 for a ghost); a creature that is dead or inactive has
//! none. Every event ends in "lift, then place if alive and active, at the place and in the state it has", so the stamp
//! is the events' own.
//!
//! Two faults of the engine's are deliberately not copied (DAOLib's dev/PATHFINDING.md section 12, :265 and :274, read
//! in full by lib-agent-2): Destroy and RemoveFromArea never lift, so a destroyed living creature leaves its stamp in the
//! area's grid until the grid is freed (and RemoveFromArea even re-places a standing one). Here a creature that is gone has
//! its stamp lifted. A third is ported, for parity, as a possible vanilla bug (issue #458): a bigger PersonalSpace set on a
//! placed stamp (`MovementPath::SetRadius` 0x00A62730, from SetupMovementPath) frees the record without a lift, so the next
//! lift clears the whole circle of the stamp it has, other creatures' kind-6 cells included ([`WalkGrid::set_radius`]); the
//! stamp keeps its old radius until the creature is next placed. Copied, being behaviour: a walk cancelled mid-way (ClearAllCommands sets the
//! state to 3 without StopMovement, 0x00A63AC0) leaves the stamp soft until the creature next moves (:271), as the state's
//! change places nothing. A DecayBehaviour 2 corpse (Broodmother, High Dragon) keeps its
//! stamp until it moves, as the engine's (the death handler does not lift it; the IsDead gate refuses the next).

use crate::scripting::install_data::InstallData;
use crate::scripting::{ScriptObject, ScriptWorld};
use crate::vector::ToCore;
use crate::world::level::hero::Walker;
use bevy::prelude::*;
use paragon_core::ai::pathfinding::CreatureStamp;
use paragon_core::world::game::Data;
use std::collections::{HashMap, HashSet};

/// The DecayBehaviour whose corpse keeps its obstacle: the death hook skips `LiftObstacle` for it (`CMP EAX, 2` at 0x006B3647).
const DECAY_KEPT: i32 = 2;

/// The ghost word a creature's `SetCreatureIsGhost` (property 643) leaves: `creature+0xC90`.
pub fn is_ghost(o: &paragon_core::world::state::object::Object) -> bool {
    o.creature_data().is_some_and(|c| c.controller.is_ghost())
}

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
    mut world: ResMut<ScriptWorld>,
    shown: Option<Res<crate::world::level::ShownArea>>,
    install: Res<crate::world::level::Install>,
    mut creatures: Query<(&ScriptObject, Option<&mut Walker>)>,
    mut rows: Local<HashMap<i32, Row>>,
    mut seen: Local<HashSet<u32>>,
) {
    // The world's grid of the area shown; a creature's stamp moves no revision (`walk::keep_current`'s copy is of the level's
    // and the placeables' ground, which IsFree reads; it ignores the creatures').
    let world = &mut world.bypass_change_detection().0;
    if crate::movement::walk::shown_grid(world, shown.as_deref()).is_none() {
        return;
    }
    let started = std::time::Instant::now();
    let mut placed_now = 0;
    let data = InstallData::new(&install.0, None);
    seen.clear();
    for (object, mut walker) in &mut creatures {
        let id = object.0;
        let Some(o) = world.get(id) else { continue };
        if o.kind != paragon_core::world::state::object::ObjectType::Creature {
            continue;
        }
        seen.insert(id);
        let row = *rows.entry(o.appearance).or_insert_with(|| Row {
            personal_space: paragon_core::game::combat::attack::reach::per_space_of(&data, o.appearance),
            decay: data.decay_behaviour(o.appearance).unwrap_or(0),
        });
        let position = Vec2::new(o.position.x, o.position.y);
        let dead = world.creature_dead(id);
        // A stop since the last frame (`StopMovement` 0x006A9430's `PlaceObstacle`), taken whatever comes of it: the dead and
        // the inactive are refused by its gates.
        let stopped = walker
            .as_mut()
            .is_some_and(|w| std::mem::take(&mut w.bypass_change_detection().obstacle_due));
        // A creature playing dead (a held SimulateDeath) has its stamp lifted by the death hook (`SEffectsHolder_OnDeath` 0x006B3620,
        // `LiftObstacle`); INFERRED (#169): that a later move of it places none, as a dead creature's.
        let playing_dead = paragon_core::game::effects::death::has_simulate_death(o);
        let lying = dead || playing_dead;
        // The stamp `PlaceObstacle` (0x006A3BC0) would place now: its place, its ghost flag, soft while it walks or runs.
        let stands = CreatureStamp {
            position: position.core(),
            personal_space: row.personal_space,
            ghost: is_ghost(o),
            soft: walker.as_ref().is_some_and(|w| w.stamps_soft()),
        };
        // Its gates are `IsDead` and the active byte (+0x2C5) alone: a creature whose deactivation is pending (+0x421, on
        // its way out) is active still and places.
        let want = CreatureStamp::place_obstacle(dead, o.active, stands).filter(|_| !playing_dead);
        let Some(grid) = crate::movement::walk::shown_grid_mut(world, shown.as_deref()) else {
            return;
        };
        let placed = grid.creature_stamp(id).copied();
        let Some(want) = want else {
            // The death handler lifts (0x006B3620) unless the appearance's DecayBehaviour is 2; a later move lifts anyway
            // and the IsDead gate refuses the new stamp. SetActive off lifts.
            // The hook's DecayBehaviour test (0x006B364A) is all it asks: a creature playing dead keeps its stamp as a dead one.
            let kept = lying // CALL 0x007A1284
                && row.decay == DECAY_KEPT
                && placed.is_some_and(|p| p.position == position.core());
            if placed.is_some() && !kept {
                grid.lift_creature(id);
            }
            continue;
        };
        // SetupMovementPath's SetRadius (CALL at 0x006A2A89): the record grows with a bigger PersonalSpace, the stamp not moved.
        grid.set_radius(id, row.personal_space); // CALL 0x006A2A89
        // Placed again only by the life events, at the radius it has then: see `CreatureStamp::placed_again`.
        if CreatureStamp::placed_again(placed.as_ref(), &want, stopped) {
            grid.place_creature(id, want);
            placed_now += 1;
        }
    }
    let Some(grid) = crate::movement::walk::shown_grid_mut(world, shown.as_deref()) else {
        return;
    };
    let gone: Vec<u32> = grid.stamped_creatures().filter(|id| !seen.contains(id)).collect();
    for id in gone {
        grid.lift_creature(id);
    }
    if let Ok(mut c) = COST.lock() {
        let ns = started.elapsed().as_nanos() as u64;
        c[0] += 1;
        c[1] += ns;
        c[2] = c[2].max(ns);
        c[3] += placed_now;
    }
}
