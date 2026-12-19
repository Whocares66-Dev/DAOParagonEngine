use super::frame::{Creature, SteppedRecords};
use super::sync::sync_running;
use crate::movement::ground::Ground;
use crate::movement::walk::walk_system::{StepInput, step_and_snap, write_place};
use crate::scripting::install_data::{InstallData, as_data};
use crate::vector::{ToCore, ToGlam};
use crate::world::level::hero::Walker;
use bevy::ecs::system::SystemParam;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::ai::movement::controller::{OBSTACLE_REACH, capsule_included, walk_without_capsule};
use paragon_core::ai::pathfinding::area_grids::AreaGrids;
use paragon_core::animation::sync_align::SyncAlign;
use paragon_core::game::combat::CreatureData;
use paragon_core::game::party::PartyData;
use paragon_core::math::Vec3 as CoreVec3;
use paragon_core::world::ActiveParty;
use paragon_core::world::area::creature_tree::SceneCreatures;
use paragon_core::world::game::Data;
use paragon_core::world::placement::{self, Controller, ControllerState};
use paragon_core::world::properties::{is_dead_creature, set::CreatureProperties};
use paragon_core::world::state::{
    activity::Activity,
    death_effect::PendingDeath,
    effects_holder::Effects,
    movement_controller::MovementOff,
    object::{Object, ObjectType, model_state::ModelState, place::Place},
    object_table::{ObjectId, Objects},
    script_variables::ScriptState,
    timer::WorldClock,
};

/// The capsule metadata that stays fixed while this pass places creatures. Core still supplies the controller
/// eligibility, extents, and appearance rules; each sweep and snap reads the current positions from `Place`.
#[derive(Resource, Default)]
pub(super) struct CapsuleBodies {
    by_id: HashMap<u32, CapsuleBody>,
    in_order: Vec<u32>,
}

struct CapsuleBody {
    entity: Entity,
    capsule: Controller,
    has_controller: bool,
    stands: bool,
    included: bool,
    area: Option<u32>,
    clearance: f32,
    radius: f32,
    lift: f32,
    dead: bool,
    spawn_dead: bool,
}

impl CapsuleBody {
    fn without_capsule(&self, ground: Option<&Ground>, place: &Place, target: CoreVec3) -> Option<CoreVec3> {
        if self.stands || self.area.is_none() {
            return None;
        }
        let scene = crate::movement::walkgrid::SceneOf(ground);
        Some(
            walk_without_capsule(&scene, place, target, self.radius, self.lift, self.clearance)
                .unwrap_or(place.position),
        )
    }
}

#[derive(SystemParam)]
pub(super) struct CapsuleReaders<'w, 's> {
    objects: Res<'w, Objects>,
    party: Res<'w, PartyData>,
    active_party: Res<'w, ActiveParty>,
    area_grids: Res<'w, AreaGrids>,
    headers: Query<'w, 's, &'static Object>,
    creatures: Query<
        'w,
        's,
        (
            Entity,
            &'static ObjectId,
            &'static Object,
            Option<&'static Place>,
            Option<&'static ModelState>,
            &'static CreatureData,
            Option<&'static CreatureProperties>,
            Option<&'static Activity>,
            Option<&'static Effects>,
            Option<&'static ScriptState>,
            Has<MovementOff>,
            Has<PendingDeath>,
        ),
    >,
}

/// Snapshot the controller metadata needed for this pass's root-motion and sync-align placement.
pub(super) fn read_capsules(
    readers: CapsuleReaders,
    stepped: Res<SteppedRecords>,
    aligns: Query<(&SyncAlign, Option<&Place>)>,
    clock: Res<WorldClock>,
    install: Option<Res<crate::world::level::Install>>,
    mut bodies: ResMut<CapsuleBodies>,
    mut active_areas: Local<Vec<u32>>,
) {
    let any_sync = aligns.iter().any(|(a, _)| sync_running(a));
    if clock.world_clocks_stopped() || (stepped.creatures.is_empty() && !any_sync) {
        if !bodies.in_order.is_empty() {
            bodies.by_id.clear();
            bodies.in_order.clear();
        }
        return;
    }
    active_areas.clear();
    for (c, ..) in &stepped.creatures {
        if let Ok((_, _, _, Some(place), ..)) = readers.creatures.get(c.held)
            && !active_areas.contains(&place.area)
        {
            active_areas.push(place.area);
        }
    }
    for (align, place) in &aligns {
        if sync_running(align)
            && let Some(place) = place
            && !active_areas.contains(&place.area)
        {
            active_areas.push(place.area);
        }
    }
    bodies.by_id.clear();
    bodies.in_order.clear();
    let data = InstallData::of(install.as_ref().map(|i| &*i.0));
    let tables = as_data(data.as_ref()).unwrap_or(&paragon_core::game::NoTables);
    let has_party = readers
        .objects
        .entity(readers.active_party.0)
        .is_some_and(|e| readers.headers.contains(e));
    // A creature may have changed areas since the last spatial tree rebuild.
    // Query its live Place directly, skipping items and other non-creature objects.
    for (
        entity,
        &ObjectId(id),
        object,
        place,
        model,
        creature,
        properties,
        activity,
        effects,
        script_state,
        movement_off,
        dying,
    ) in &readers.creatures
    {
        if !active_areas.is_empty() && !place.is_some_and(|p| active_areas.contains(&p.area)) {
            continue;
        }
        let area = place.map(|p| p.area).filter(|&a| {
            readers
                .objects
                .entity(a)
                .and_then(|e| readers.headers.get(e).ok())
                .is_some_and(|o| o.kind == ObjectType::Area)
        });
        let state = ControllerState {
            object: Some(object),
            place,
            model,
            creature: Some(creature),
            properties,
            activity,
            effects: effects.map(|e| &e.0),
            script_state,
            movement_enabled: !movement_off,
            in_area: area.is_some(),
            active_party: has_party && readers.party.membership.active().contains(&id),
            dying,
        };
        let has_controller = state.has_controller(tables);
        let body = CapsuleBody {
            entity,
            capsule: state.controller_for_move(tables),
            has_controller,
            stands: state.controller_stands(tables),
            included: capsule_included(&creature.controller, model),
            area: area.filter(|_| model.is_some()),
            clearance: area.map_or(0.0, |area| readers.area_grids.clearance(area)),
            radius: paragon_core::game::combat::attack::reach::per_space_of(tables, model.map_or(0, |m| m.appearance)),
            lift: paragon_core::world::objects::object_height(tables, object, place, model, Some(creature), None, true),
            dead: is_dead_creature(object, properties),
            spawn_dead: script_state.is_some_and(|o| {
                o.locals
                    .ints
                    .get(paragon_core::game::effects::death::SPAWN_DEAD)
                    .copied()
                    == Some(1)
            }),
        };
        bodies.by_id.insert(id, body);
        bodies.in_order.push(id);
    }
    // Snapping considers obstacles in object ID order, independent of ECS storage order.
    bodies.in_order.sort_unstable();
}

#[derive(SystemParam)]
pub(super) struct Placement<'w, 's> {
    pub(super) places: Query<'w, 's, &'static mut Place>,
    pub(super) ground: Option<Res<'w, Ground>>,
    pub(super) area_grids: Option<Res<'w, AreaGrids>>,
    pub(super) install: Option<Res<'w, crate::world::level::Install>>,
    bodies: Res<'w, CapsuleBodies>,
    scenes: Res<'w, SceneCreatures>,
    pub(super) objects: Res<'w, Objects>,
    motion: Query<
        'w,
        's,
        (
            Has<paragon_core::world::state::movement_controller::Moving>,
            Option<&'static paragon_core::world::state::movement_controller::MoveDirection>,
        ),
    >,
}

impl Placement<'_, '_> {
    /// The common placement in CCCreature::ApplyRootMotion (0x006A3150). Both directions of sync alignment
    /// change the destination, but MoveTo still measures the step from the root motion's origin along the path.
    pub(super) fn place_motion(
        &mut self,
        c: &Creature,
        mut walker: Option<Mut<'_, Walker>>,
        tables: &dyn Data,
        sweep: &mut Sweep,
        origin: CoreVec3,
        goal: Vec3,
        orientation: CoreVec3,
    ) -> Vec3 {
        let ground = self.ground.as_deref();
        let at = c.at.translation;
        let placed = if self.plain(c.object, c.held) {
            if self.spawn_dead(c.object) {
                if walker.is_some() {
                    turn_walker(walker.as_mut(), orientation);
                    self.write(c.held, None, orientation);
                }
                return at;
            }
            let placed = self.step_plain(c.object, c.held, at, goal);
            Some(placed)
        } else if let (Some(ground), Some(walker)) = (ground, walker.as_deref_mut()) {
            let facing = walker.orientation;
            walker.move_to(origin, at.core(), goal.core(), facing).map(|target| {
                let step = Move {
                    ground,
                    tables,
                    object: c.object,
                    at,
                    dt: c.dt,
                };
                step.feet(self, sweep, walker, target.glam().truncate())
            })
        } else {
            Some(goal)
        };
        turn_walker(walker.as_mut(), orientation);
        self.write(c.held, placed, orientation);
        placed.unwrap_or(at)
    }

    pub(super) fn write(&mut self, entity: Entity, position: Option<Vec3>, orientation: CoreVec3) {
        if let Ok(place) = self.places.get_mut(entity) {
            write_place(place, position, Some(orientation));
        }
    }

    pub(super) fn spawn_dead(&self, id: u32) -> bool {
        self.bodies.by_id.get(&id).is_some_and(|body| body.spawn_dead)
    }

    pub(super) fn step_plain(&self, id: u32, entity: Entity, at: Vec3, goal: Vec3) -> Vec3 {
        let ground = self.ground.as_deref();
        let stepped = self
            .places
            .get(entity)
            .ok()
            .filter(|p| !p.placement.manual)
            .and_then(|p| {
                if goal == at {
                    return Some(at.core());
                }
                self.bodies.by_id.get(&id)?.without_capsule(ground, p, goal.core())
            });
        stepped.map_or_else(
            || {
                let z = ground.map_or(at.z, |g| g.walk_height(at.to_array(), [at.x, at.y]));
                paragon_core::ai::movement::plain_placement(goal.core(), z).glam()
            },
            ToGlam::glam,
        )
    }

    pub(super) fn plain(&self, id: u32, entity: Entity) -> bool {
        self.places.get(entity).is_ok_and(|p| p.placement.manual)
            || self.bodies.by_id.get(&id).is_some_and(|b| b.dead && !b.stands)
    }
}

pub(super) type Sweep = Vec<(CoreVec3, Controller)>;

/// The inputs common to the controller moves of root motion and sync alignment.
pub(super) struct Move<'a> {
    pub(super) ground: &'a Ground,
    pub(super) tables: &'a dyn Data,
    pub(super) object: u32,
    pub(super) at: Vec3,
    pub(super) dt: f32,
}

impl Move<'_> {
    pub(super) fn feet(&self, frame: &Placement, sweep: &mut Sweep, walker: &mut Walker, to: Vec2) -> Vec3 {
        let Some(body) = frame.bodies.by_id.get(&self.object) else {
            return self.at;
        };
        let Ok(place) = frame.places.get(body.entity) else {
            return self.at;
        };
        let move_direction =
            frame.motion.get(body.entity).ok().and_then(|(moving, direction)| {
                moving.then(|| direction.map_or(paragon_core::math::Vec2::ZERO, |d| d.0))
            });
        let input = StepInput {
            ground: self.ground,
            grid: frame.area_grids.as_deref().and_then(|g| g.get(place.area)),
            tables: self.tables,
            at: self.at,
            next: to,
            dt: self.dt,
            ground_normal: None,
            manual: place.placement.manual,
            in_area: body.area.is_some(),
            stands: body.stands,
            has_controller: body.has_controller,
            capsule: body.capsule,
            mover_feet: place.position,
            radius: body.radius,
            lift: body.lift,
            clearance: body.clearance,
            move_direction,
        };
        step_and_snap(
            &input,
            Some(place),
            walker,
            sweep,
            |out| {
                for &id in frame.scenes.of(place.area) {
                    if id == self.object {
                        continue;
                    }
                    let Some(other) = frame.bodies.by_id.get(&id).filter(|b| b.stands && b.included) else {
                        continue;
                    };
                    let Ok(at) = frame.places.get(other.entity) else {
                        continue;
                    };
                    // Earlier placements in this pass already wrote their new feet to Place.
                    let feet = at.position;
                    // The core controller's sweep only includes capsules within six metres of its target.
                    if at.area == place.area && (feet.x - to.x).hypot(feet.y - to.y) <= OBSTACLE_REACH {
                        out.push((feet, other.capsule));
                    }
                }
            },
            || {
                frame.bodies.in_order.iter().filter_map(|id| {
                    let other = &frame.bodies.by_id[id];
                    if *id == self.object || !other.has_controller {
                        return None;
                    }
                    let at = frame.places.get(other.entity).ok()?;
                    (at.area == place.area).then_some(placement::Placed {
                        controller: other.capsule,
                        feet: at.position,
                    })
                })
            },
        )
    }
}

pub(super) fn turn_walker(walker: Option<&mut Mut<'_, Walker>>, orientation: CoreVec3) {
    if let Some(walker) = walker
        && walker.orientation != orientation
    {
        walker.orientation = orientation;
    }
}

#[test]
fn capsule_snapshot_uses_live_areas_and_object_order() {
    let (mut world, _, moving) = super::tests::moving_creature();
    let rules = crate::scripting::rules::rules_mut(&mut world);
    let area = rules.add(ObjectType::Area, "arena", "", rules.module(), CoreVec3::ZERO);
    // Spawn in reverse ID order so an unordered ECS traversal cannot decide sweep order.
    let later = rules.add_as(Some(500), ObjectType::Creature, "later", "", area, CoreVec3::ZERO);
    let earlier = rules.add_as(Some(400), ObjectType::Creature, "earlier", "", area, CoreVec3::ZERO);
    assert!(moving < earlier && earlier < later);
    rules.add(ObjectType::Item, "item", "", area, CoreVec3::ZERO);
    rules.put_in_area(moving, area);
    world.init_resource::<CapsuleBodies>();
    world.run_system_cached(super::frame::step_records).unwrap();
    world.run_system_cached(read_capsules).unwrap();
    assert_eq!(world.resource::<CapsuleBodies>().in_order, [moving, earlier, later]);
    let rules = crate::scripting::rules::rules_mut(&mut world);
    rules.put_in_area(earlier, rules.module());
    world.run_system_cached(read_capsules).unwrap();
    assert_eq!(world.resource::<CapsuleBodies>().in_order, [moving, later]);
}
