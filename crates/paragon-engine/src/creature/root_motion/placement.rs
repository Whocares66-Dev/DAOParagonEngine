use super::frame::SteppedRecords;
use super::sync::sync_running;
use crate::movement::ground::Ground;
use crate::movement::walk::walk_system::{CapsuleStep, write_place};
use crate::scripting::install_data::{InstallData, as_data};
use crate::vector::{ToCore, ToGlam};
use crate::world::level::hero::Walker;
use bevy::ecs::system::SystemParam;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::ai::movement::controller::{OBSTACLE_REACH, capsule_included, walk_without_capsule};
use paragon_core::ai::movement::path_search::{MIN_RADIUS, RADIUS_FACTOR};
use paragon_core::ai::pathfinding::area_grids::AreaGrids;
use paragon_core::animation::sync_align::SyncAlign;
use paragon_core::game::combat::CreatureData;
use paragon_core::game::party::PartyData;
use paragon_core::math::Vec3 as CoreVec3;
use paragon_core::world::ActiveParty;
use paragon_core::world::area::creature_tree::SceneCreatures;
use paragon_core::world::game::Data;
use paragon_core::world::placement::{self, Controller, ControllerState, SafeProbe};
use paragon_core::world::properties::{is_dead_creature, set::CreatureProperties};
use paragon_core::world::state::{
    activity::Activity,
    death_effect::Deaths,
    effects_holder::Effects,
    movement_controller::MovementOff,
    object::{Object, ObjectType, model_state::ModelState, place::Place},
    object_table::Objects,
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
    deaths: Res<'w, Deaths>,
    area_grids: Res<'w, AreaGrids>,
    parts: Query<
        'w,
        's,
        (
            &'static Object,
            Option<&'static Place>,
            Option<&'static ModelState>,
            Option<&'static CreatureData>,
            Option<&'static CreatureProperties>,
            Option<&'static Activity>,
            Option<&'static Effects>,
            Option<&'static ScriptState>,
            Has<MovementOff>,
        ),
    >,
}

/// Snapshot the controller metadata needed for this pass's root-motion and sync-align placement.
pub(super) fn read_capsules(
    readers: CapsuleReaders,
    stepped: Res<SteppedRecords>,
    aligns: Query<&SyncAlign>,
    clock: Res<WorldClock>,
    install: Option<Res<crate::world::level::Install>>,
    mut bodies: ResMut<CapsuleBodies>,
) {
    if clock.world_held() || (!stepped.has_pose() && !aligns.iter().any(sync_running)) {
        if !bodies.in_order.is_empty() {
            bodies.by_id.clear();
            bodies.in_order.clear();
        }
        return;
    }
    bodies.by_id.clear();
    bodies.in_order.clear();
    let data = InstallData::of(install.as_ref().map(|i| &*i.0));
    let tables = as_data(data.as_ref()).unwrap_or(&paragon_core::game::NoTables);
    let has_party = readers
        .objects
        .entity(readers.active_party.0)
        .is_some_and(|e| readers.parts.contains(e));
    for (id, entity) in readers.objects.iter() {
        let Ok((object, place, model, creature, properties, activity, effects, script_state, movement_off)) =
            readers.parts.get(entity)
        else {
            continue;
        };
        if object.kind != ObjectType::Creature {
            continue;
        }
        let area = place.map(|p| p.area).filter(|&a| {
            readers
                .objects
                .entity(a)
                .and_then(|e| readers.parts.get(e).ok())
                .is_some_and(|(o, ..)| o.kind == ObjectType::Area)
        });
        let state = ControllerState {
            object: Some(object),
            place,
            model,
            creature,
            properties,
            activity,
            effects: effects.map(|e| &e.0),
            script_state,
            movement_enabled: !movement_off,
            in_area: area.is_some(),
            active_party: has_party && readers.party.membership.active().contains(&id),
            dying: readers.deaths.dying.iter().any(|d| d.creature == id),
        };
        let has_controller = state.has_controller(tables);
        let body = CapsuleBody {
            entity,
            capsule: state.controller(tables),
            has_controller,
            stands: state.controller_stands(tables),
            included: creature.is_some_and(|c| capsule_included(&c.controller, model)),
            area: area.filter(|_| model.is_some()),
            clearance: area.map_or(0.0, |area| readers.area_grids.clearance(area)),
            radius: paragon_core::game::combat::attack::reach::per_space_of(tables, model.map_or(0, |m| m.appearance)),
            lift: paragon_core::world::objects::object_height(tables, object, place, model, creature, true),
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
}

#[derive(SystemParam)]
pub(super) struct Placement<'w, 's> {
    pub(super) places: Query<'w, 's, &'static mut Place>,
    pub(super) ground: Option<Res<'w, Ground>>,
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
    pub(super) fn write(&mut self, entity: Entity, position: Option<Vec3>, orientation: CoreVec3) {
        if let Ok(place) = self.places.get_mut(entity) {
            write_place(place, position, Some(orientation));
        }
    }

    pub(super) fn spawn_dead(&self, id: u32) -> bool {
        self.bodies.by_id.get(&id).is_some_and(|body| body.spawn_dead)
    }

    pub(super) fn step_plain(&self, id: u32, entity: Entity, at: Vec3, goal: Vec3) -> Vec3 {
        let ground = self.ground.as_deref().and_then(Ground::walk);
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
            || self.bodies.by_id.get(&id).is_some_and(|b| b.dead && !b.has_controller)
    }
}

type Positions = HashMap<u32, CoreVec3>;

#[derive(Default)]
pub(super) struct Sweep {
    pub(super) positions: Positions,
    obstacles: Vec<(CoreVec3, Controller)>,
    probe: SafeProbe,
}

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
        let target = to.extend(self.at.z).core();
        if let Some(at) = body.without_capsule(Some(self.ground), place, target) {
            return at.glam();
        }
        sweep.obstacles.clear();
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
            let feet = sweep.positions.get(&id).copied().unwrap_or(at.position);
            // The core controller's sweep only includes capsules within six metres of its target.
            if at.area == place.area && (feet.x - to.x).hypot(feet.y - to.y) <= OBSTACLE_REACH {
                sweep.obstacles.push((feet, other.capsule));
            }
        }
        CapsuleStep {
            ground: self.ground,
            capsule: body.capsule,
            others: &sweep.obstacles,
            walker,
            dt: self.dt,
        }
        .move_to(self.at, to, place.placement.manual, |kept| {
            self.snap(frame, body, place, kept, &mut sweep.probe)
        })
    }

    /// The airborne branch of SnapToGround. Build the probe only if the ground position overlaps a shape.
    fn snap(
        &self,
        frame: &Placement,
        body: &CapsuleBody,
        place: &Place,
        mut feet: CoreVec3,
        probe: &mut SafeProbe,
    ) -> CoreVec3 {
        if !body.has_controller {
            return feet;
        }
        if let Some(z) = self.tables.ground_height(feet) {
            feet.z = z;
        }
        let placed = placement::Placed {
            feet,
            controller: body.capsule,
        };
        let others = || {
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
        };
        if !self
            .tables
            .capsule_overlaps(feet, body.capsule.radius, body.capsule.height, body.capsule.above)
            .unwrap_or(false)
            && !others().any(|other| {
                self.tables
                    .controllers_overlap(placed, other)
                    .unwrap_or_else(|| body.capsule.overlaps(feet, &other.controller, other.feet))
            })
        {
            return feet;
        }
        let toward = frame.motion.get(body.entity).ok().and_then(|(moving, direction)| {
            moving.then(|| {
                let flat = direction.map_or(paragon_core::math::Vec2::ZERO, |d| d.0);
                -CoreVec3::new(flat.x, flat.y, 0.0).normalized().xy()
            })
        });
        let reach = if toward.is_some() {
            placement::NEAREST_FREE_REACH
        } else {
            placement::SNAP_REACH
        };
        probe.half = (body.radius * RADIUS_FACTOR).max(MIN_RADIUS);
        probe.others.clear();
        probe.others.extend(others());
        probe.mover = Some(placement::Placed {
            controller: body.capsule,
            feet: place.position,
        });
        self.tables
            .snap_location(feet, reach, toward, probe)
            .flatten()
            .unwrap_or(feet)
    }
}

pub(super) fn turn_walker(walker: Option<&mut Mut<'_, Walker>>, orientation: CoreVec3) {
    if let Some(walker) = walker
        && walker.orientation != orientation
    {
        walker.orientation = orientation;
    }
}
