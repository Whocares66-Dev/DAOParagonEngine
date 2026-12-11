//! The creatures' stamps on the walk grid (issue #130): when each creature's stamp is placed and lifted, the engine's
//! life events (DAOLib's dev/PATHFINDING.md section 12, lib-agent-2's reading of CCCreature::PlaceObstacle 0x006A3BC0
//! and its callers). What a stamp writes is [`crate::ai::pathfinding::grid::WalkGrid`]'s (`place_creature`,
//! `lift_creature`: the grid's bytes are written there alone); this is the one rule that says which creature has one,
//! where and how, run by the host once a frame after the world's pass over the creatures it draws
//! ([`StampSync::sync`]).
//!
//! The engine places on each event: every position change (OnPositionChanged's tail lifts and places), StopMovement
//! (the stop that ends a walk, a hard stamp), AddToArea, SetActive, SetGhost, a revive, and lifts on a death (except
//! DecayBehaviour 2), a deactivation. The sync reads each frame what those events leave, from the world and the
//! creature's movement controller (its place, its ghost flag, a StopMovement since the last frame:
//! [`MovementController::obstacle_due`]), and places the stamp again where one of them happened
//! ([`CreatureStamp::placed_again`]), soft where the creature's state then is walking or running (counters only), hard
//! otherwise (kind 6, or 5 for a ghost); a creature that is dead or inactive has none. Every event ends in "lift, then
//! place if alive and active, at the place and in the state it has", so the stamp is the events' own. That it is once a
//! frame and not inside the call that moves or stops the creature is Paragon's (the movement requirements' open item
//! W3).
//!
//! Three faults of the engine's are deliberately not copied (DAOLib's dev/PATHFINDING.md section 12, :265 and :274,
//! read in full by lib-agent-2): Destroy and RemoveFromArea never lift, so a destroyed living creature leaves its stamp
//! in the area's grid until the grid is freed (and RemoveFromArea even re-places a standing one); and
//! `MovementPath::SetRadius` (0x00A62730, from SetupMovementPath, issue #458) frees a placed creature's bit-record
//! without lifting on a `PersonalSpace` growth and fills the new buffer with `0xFF`, leaving the stamp stale at its old
//! radius and wiping overlapping creatures' kind-6 cells and ring counters on the next lift. Here a creature that is
//! gone has its stamp lifted, and a `PersonalSpace` change on a placed creature cleanly lifts its old footprint and
//! re-stamps at the new radius ([`crate::ai::pathfinding::grid::WalkGrid::set_radius`]) with zero corruption of
//! neighboring creatures' cells. Copied, being behaviour: a walk cancelled mid-way (ClearAllCommands sets the state to
//! 3 without StopMovement, 0x00A63AC0) leaves the stamp soft until the creature next moves (:271), as the state's
//! change places nothing. A DecayBehaviour 2 corpse (Broodmother, High Dragon) keeps its stamp until it moves, as the
//! engine's (the death handler does not lift it; the IsDead gate refuses the next).

use crate::ai::movement::movement_controller::MovementController;
use crate::ai::pathfinding::CreatureStamp;
use crate::ai::pathfinding::area_grids::AreaGrids;
use crate::ai::pathfinding::grid::WalkGrid;
use crate::game::combat::CreatureData;
use crate::world::World;
use crate::world::game::Data;
use crate::world::properties::{health_from_properties, set::CreatureProperties};
use crate::world::state::activity::Activity;
use crate::world::state::effects_holder::Effects;
use crate::world::state::object::model_state::ModelState;
use crate::world::state::object::place::Place;
use crate::world::state::object::{Object, ObjectType};
use std::collections::{HashMap, HashSet};

/// The DecayBehaviour whose corpse keeps its obstacle: the death hook skips `LiftObstacle` for it (`CMP EAX, 2` at
/// 0x006B3647).
const DECAY_KEPT: i32 = 2;

/// The ghost word a creature's `SetCreatureIsGhost` (property 643) leaves: `creature+0xC90`.
pub fn is_ghost(world: &World, creature: u32) -> bool {
    world.creature(creature).is_some_and(|c| c.controller.is_ghost())
}

/// A creature's apr_base row: its PerSpace (the stamp's size) and its DecayBehaviour.
#[derive(Clone, Copy)]
struct Row {
    personal_space: f32,
    decay: i32,
}

/// The rule components read when syncing a drawn creature's stamp.
#[derive(bevy_ecs::query::QueryData)]
pub struct StampComponents {
    pub object: &'static Object,
    pub place: &'static Place,
    pub model: &'static ModelState,
    pub properties: Option<&'static CreatureProperties>,
    pub activity: Option<&'static Activity>,
    pub effects: Option<&'static Effects>,
    pub creature: Option<&'static CreatureData>,
}

struct StampBody<'a> {
    object: &'a Object,
    place: &'a Place,
    model: &'a ModelState,
    properties: Option<&'a CreatureProperties>,
    activity: Option<&'a Activity>,
    effects: Option<&'a Effects>,
    creature: Option<&'a CreatureData>,
}

/// The sync's keeping from one frame to the next: the apr_base rows read so far, by appearance, and the creatures seen
/// in the frame (its set kept so its room is made once).
#[derive(Default)]
pub struct StampSync {
    rows: HashMap<i32, Row>,
    seen: HashSet<u32>,
    gone: Vec<u32>,
}

impl StampSync {
    /// Sets the stamp of each creature the host draws (`creatures`: its id, and its movement controller where it has
    /// one) on `area`'s walk grid to what its life leaves it (the module's head), then lifts the stamp of every
    /// creature on the grid that is not drawn. Nothing where `area` has no grid. Answers how many stamps it placed.
    pub fn sync<'c, N: 'c>(
        &mut self,
        world: &mut World,
        area: u32,
        data: &dyn Data,
        creatures: impl IntoIterator<Item = (u32, Option<&'c mut MovementController<N>>)>,
    ) -> u64 {
        world
            .ecs_mut()
            .resource_scope(|ecs, mut grids: bevy_ecs::change_detection::Mut<AreaGrids>| {
                let Some(grid) = grids.get_mut(area) else {
                    return 0;
                };
                let world = World::from_ecs(ecs);
                sync_stamps_inner(
                    self,
                    grid,
                    data,
                    creatures.into_iter().filter_map(|(id, walker)| {
                        let entity = ecs.get_entity(world.entity_of(id)?).ok()?;
                        let body = StampBody {
                            object: entity.get::<Object>()?,
                            place: entity.get::<Place>()?,
                            model: entity.get::<ModelState>()?,
                            properties: entity.get::<CreatureProperties>(),
                            activity: entity.get::<Activity>(),
                            effects: entity.get::<Effects>(),
                            creature: entity.get::<CreatureData>(),
                        };
                        Some((id, body, walker))
                    }),
                )
            })
    }
}

/// Syncs stamps on a grid using the host's drawn creatures and their rule components in input order.
pub fn sync_stamps<'a, 'c, N: 'c>(
    sync: &mut StampSync,
    grid: &mut WalkGrid,
    data: &dyn Data,
    creatures: impl IntoIterator<Item = (u32, StampComponentsItem<'a, 'a>, Option<&'c mut MovementController<N>>)>,
) -> u64 {
    sync_stamps_inner(
        sync,
        grid,
        data,
        creatures.into_iter().map(|(id, body, walker)| {
            (
                id,
                StampBody {
                    object: body.object,
                    place: body.place,
                    model: body.model,
                    properties: body.properties,
                    activity: body.activity,
                    effects: body.effects,
                    creature: body.creature,
                },
                walker,
            )
        }),
    )
}

fn sync_stamps_inner<'a, 'c, N: 'c>(
    sync: &mut StampSync,
    grid: &mut WalkGrid,
    data: &dyn Data,
    creatures: impl IntoIterator<Item = (u32, StampBody<'a>, Option<&'c mut MovementController<N>>)>,
) -> u64 {
    let mut placed_now = 0;
    sync.seen.clear();
    for (id, body, mut walker) in creatures {
        if body.object.kind != ObjectType::Creature {
            continue;
        }
        sync.seen.insert(id);
        let appearance = body.model.appearance;
        let row = *sync.rows.entry(appearance).or_insert_with(|| Row {
            personal_space: crate::game::combat::attack::reach::per_space_of(data, appearance),
            decay: data.decay_behaviour(appearance).unwrap_or(0),
        });
        let position = body.place.position.xy();
        let dead = health_from_properties(body.properties) <= 0;
        // A stop since the last frame (`StopMovement` 0x006A9430's `PlaceObstacle`), taken whatever comes of it:
        // the dead and the inactive are refused by its gates.
        let stopped = walker.as_mut().is_some_and(|w| std::mem::take(&mut w.obstacle_due));
        // A creature playing dead (a held SimulateDeath) has its stamp lifted by the death hook
        // (`SEffectsHolder_OnDeath` 0x006B3620, `LiftObstacle`); INFERRED (#169): that a later move of it places
        // none, as a dead creature's.
        let playing_dead = body
            .effects
            .is_some_and(|e| crate::game::effects::death::has_simulate_death(e));
        let lying = dead || playing_dead;
        // The stamp `PlaceObstacle` (0x006A3BC0) would place now: its place, its ghost flag, soft while it walks or
        // runs.
        let stands = CreatureStamp {
            position,
            personal_space: row.personal_space,
            ghost: body.creature.is_some_and(|c| c.controller.is_ghost()),
            soft: walker.as_ref().is_some_and(|w| w.stamps_soft()),
        };
        // Its gates are `IsDead` and the active byte (+0x2C5) alone: a creature whose deactivation is pending
        // (+0x421, on its way out) is active still and places.
        let want = CreatureStamp::place_obstacle(dead, body.activity.is_some_and(|a| a.active), stands)
            .filter(|_| !playing_dead);
        let placed = grid.creature_stamp(id).copied();
        let Some(want) = want else {
            // The death handler lifts (0x006B3620) unless the appearance's DecayBehaviour is 2; a later move lifts
            // anyway and the IsDead gate refuses the new stamp. SetActive off lifts. The hook's DecayBehaviour test
            // (0x006B364A) is all it asks: a creature playing dead keeps its stamp as a dead one.
            let kept = lying // CALL 0x007A1284
                    && row.decay == DECAY_KEPT
                    && placed.is_some_and(|p| p.position == position);
            if placed.is_some() && !kept {
                grid.lift_creature(id);
            }
            continue;
        };
        // Placed again by the life events, at the radius it has then: see `CreatureStamp::placed_again`.
        // When only PersonalSpace changed (e.g. shapeshift), `set_radius` cleanly lifts the old footprint and
        // re-stamps at the new radius without corrupting overlapping creatures' cells (fixing vanilla 0x00A62730,
        // issue #458).
        if CreatureStamp::placed_again(placed.as_ref(), &want, stopped) {
            grid.place_creature(id, want);
            placed_now += 1;
        } else if grid.set_radius(id, row.personal_space) {
            placed_now += 1;
        }
    }
    sync.gone
        .extend(grid.stamped_creatures().filter(|id| !sync.seen.contains(id)));
    for id in sync.gone.drain(..) {
        grid.lift_creature(id);
    }
    placed_now
}
