//! The creatures' stamps on the walk grid (issue #130): when each creature's stamp is placed and lifted, the engine's
//! life events (DAOLib's dev/PATHFINDING.md section 12, lib-agent-2's reading of CCCreature::PlaceObstacle 0x006A3BC0
//! and its callers). What a stamp writes is [`crate::ai::pathfinding::grid::WalkGrid`]'s (`place_creature`,
//! `lift_creature`: the grid's bytes are written there alone); this is the one rule that says which creature has one,
//! where and how. Position, movement, activity, ghost and life changes update the grid in the world pass so the next
//! creature can use it immediately. The frame sync ([`sync_stamps`]) handles the drawings' position
//! changes, pending controller stops and removal of drawings that left the scene.
//!
//! Walking and running creatures place soft stamps (counters only). Standing, turning and stopping creatures
//! place hard stamps (kind 6, or 5 for a ghost). Dead or inactive creatures cannot place new stamps.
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
//! 3 without StopMovement, 0x00A63AC0) leaves the stamp soft until the creature moves or a path search places it again, as the state's
//! change places nothing. A DecayBehaviour 2 corpse (Broodmother, High Dragon) keeps its stamp until it moves, as the
//! engine's (the death handler does not lift it; the IsDead gate refuses the next).

use crate::ai::movement::movement_controller::MovementController;
use crate::ai::pathfinding::CreatureStamp;
use crate::ai::pathfinding::area_grids::AreaGrids;
use crate::ai::pathfinding::grid::WalkGrid;
use crate::game::combat::CreatureData;
use crate::math::Vec2;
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

impl<'a> StampComponentsItem<'a, 'static> {
    fn of(world: &'a World, id: u32) -> Option<Self> {
        world
            .ecs()
            .get_entity(world.entity_of(id)?)
            .ok()?
            .get_components::<StampComponents>()
            .ok()
    }
}

/// A drawn creature's stamp inputs. The walker borrow ends before the next drawing is queried.
pub struct StampInput<'a, 's> {
    body: StampComponentsItem<'a, 's>,
    stopped: bool,
    soft: bool,
}

impl<'a, 's> StampComponentsItem<'a, 's> {
    /// Consume the stop request once, even if the creature has since died or become inactive.
    pub fn for_sync<N>(self, area: u32, mut walker: Option<&mut MovementController<N>>) -> Option<StampInput<'a, 's>> {
        if self.object.kind != ObjectType::Creature || self.place.area != area {
            return None;
        }
        Some(StampInput {
            body: self,
            stopped: walker.as_mut().is_some_and(|w| std::mem::take(&mut w.obstacle_due)),
            soft: walker.is_some_and(|w| w.stamps_soft()),
        })
    }

    // Whether the creature is dead (`CCCreature::IsDead` 0x006A3660: `health <= 0` alone, independent of
    // `SimulateDeath`). `CCCreature::PlaceObstacle` (0x006A3BC0) gates only on `!IsDead() && active`.
    fn is_dead(&self) -> bool {
        health_from_properties(self.properties) <= 0
    }

    // Whether the creature holds a valid `EFFECT_TYPE_SIMULATE_DEATH` effect (`HasSimulateDeath` 0x0079FD80).
    // `SEffectsHolder::OnDeath` (0x006B3620) lifts the obstacle once when applied (unless `DecayBehaviour == 2`).
    fn has_simulate_death(&self) -> bool {
        self.effects
            .is_some_and(|e| crate::game::effects::death::has_simulate_death(e))
    }

    fn stamp(&self, personal_space: f32, soft: bool) -> Option<CreatureStamp> {
        CreatureStamp::place_obstacle(
            self.is_dead(),
            self.activity.is_some_and(|a| a.active),
            CreatureStamp {
                position: self.place.position.xy(),
                personal_space,
                ghost: self.creature.is_some_and(|c| c.controller.is_ghost()),
                soft,
            },
        )
    }
}

/// MovementPath::LiftObstacle (0x00A627D0) removes a footprint from the creature's own area.
/// MeleeRingSpot needs to know whether one existed.
pub(crate) fn lift_obstacle(world: &mut World, id: u32) -> bool {
    world.walk_grid_of_mut(id).is_some_and(|grid| grid.lift_creature(id))
}

/// The death hook (0x006B3620) leaves the footprint of a DecayBehaviour 2 corpse in place.
pub(crate) fn lift_on_death(world: &mut World, tables: &dyn Data, id: u32) {
    if crate::game::combat::decay::behaviour(world, tables, id) != DECAY_KEPT {
        lift_obstacle(world, id);
    }
}

/// Read the controller from its drawing when it is not borrowed by the command step.
pub(crate) fn place_current_obstacle(world: &mut World, tables: &dyn Data, id: u32, motion: Option<super::Motion>) {
    if world.walk_grid_of(id).is_none() {
        return;
    }
    let space = crate::game::combat::attack::reach::per_space(world, tables, id);
    let soft = motion.or_else(|| tables.controller_motion(world, id)) == Some(super::Motion::Moving);
    place_obstacle(world, id, space, soft);
}

/// PlaceObstacle places a living active creature. If the gates refuse it, any old footprint stays.
pub(crate) fn place_obstacle(world: &mut World, id: u32, personal_space: f32, soft: bool) {
    if let Some(stamp) = StampComponentsItem::of(world, id).and_then(|body| body.stamp(personal_space, soft))
        && let Some(grid) = world.walk_grid_of_mut(id)
    {
        grid.place_creature(id, stamp);
    }
}

/// The sync's keeping from one frame to the next: the apr_base rows read so far, by appearance, and the creatures seen
/// in the frame (its set kept so its room is made once).
#[derive(Default)]
pub struct StampSync {
    rows: HashMap<i32, Row>,
    seen: HashSet<u32>,
    gone: Vec<u32>,
    /// Living active creatures currently holding `SimulateDeath` (`0x0079FD80`), with their last observed
    /// `(position, ghost)`. Preserves the one-shot lift performed by `SEffectsHolder::OnDeath` (`0x006B3620`) while
    /// they stay put, while letting a subsequent move, ghost change, or stop run `PlaceObstacle` (`0x006A3BC0`).
    simulated_death: HashMap<u32, (Vec2, bool)>,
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
                sync_stamps(
                    self,
                    grid,
                    data,
                    creatures
                        .into_iter()
                        .filter_map(|(id, walker)| StampComponentsItem::of(world, id)?.for_sync(area, walker)),
                )
            })
    }
}

/// Syncs stamps on a grid using the host's drawn creatures and their rule components in input order.
pub fn sync_stamps<'a, 's>(
    sync: &mut StampSync,
    grid: &mut WalkGrid,
    data: &dyn Data,
    creatures: impl IntoIterator<Item = StampInput<'a, 's>>,
) -> u64 {
    let mut placed_now = 0;
    sync.seen.clear();
    for StampInput { body, stopped, soft } in creatures {
        let id = body.object.id;
        sync.seen.insert(id);
        let appearance = body.model.appearance;
        let row = *sync.rows.entry(appearance).or_insert_with(|| Row {
            personal_space: crate::game::combat::attack::reach::per_space_of(data, appearance),
            decay: crate::game::combat::decay::behaviour_of(data, Some(body.model)),
        });
        let want = body.stamp(row.personal_space, soft);
        let placed = grid.creature_stamp(id).copied();
        let Some(want) = want else {
            sync.simulated_death.remove(&id);
            // The death handler lifts (0x006B3620) unless the appearance's DecayBehaviour is 2; a later move lifts
            // anyway and the IsDead gate refuses the new stamp. SetActive off lifts.
            let kept = row.decay == DECAY_KEPT
                && body.is_dead()
                && placed.is_some_and(|p| p.position == body.place.position.xy());
            if placed.is_some() && !kept {
                grid.lift_creature(id);
            }
            continue;
        };
        if body.has_simulate_death() {
            // `SEffectsHolder::OnDeath` (0x006B3620) lifts the obstacle once when `SimulateDeath` is applied, while
            // `CCCreature::PlaceObstacle` (0x006A3BC0) gates only on `!IsDead() && active`: keep an unstamped
            // creature unstamped while it stays put, and re-place it if a subsequent move, ghost change, or stop runs.
            let state = (want.position, want.ghost);
            let prev = sync.simulated_death.insert(id, state);
            let re_place = stopped || prev.is_some_and(|p| p != state);
            if placed.is_some() {
                if CreatureStamp::placed_again(placed.as_ref(), &want, stopped) {
                    grid.place_creature(id, want);
                    placed_now += 1;
                } else if grid.set_radius(id, row.personal_space) {
                    placed_now += 1;
                }
            } else if re_place {
                grid.place_creature(id, want);
                placed_now += 1;
            }
            continue;
        }
        sync.simulated_death.remove(&id);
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
    sync.simulated_death.retain(|id, _| sync.seen.contains(id));
    sync.gone
        .extend(grid.stamped_creatures().filter(|id| !sync.seen.contains(id)));
    for id in sync.gone.drain(..) {
        grid.lift_creature(id);
    }
    placed_now
}
