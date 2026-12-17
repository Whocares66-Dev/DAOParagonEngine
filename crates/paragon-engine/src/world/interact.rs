//! Using the world (issue #18): placeables used, triggers entered and left. A placeable is used
//! with E (the nearest within 2.5 m of the creature controlled, or of the camera with none): a use
//! order to it, as a click gives one, which walks it to the placeable and sends its script
//! EVENT_TYPE_USE (14) with it as creator (scripting/commands.rs, carry_out). A trigger is an outline
//! on the ground: a creature stepping inside sends the trigger's script EVENT_TYPE_ENTER (8),
//! stepping out EVENT_TYPE_EXIT (9), the creature the creator and target, as the scripts read them
//! (GetEventCreator in the .utt scripts); its height is not looked at.

use crate::movement::ground::{Ground, GroundScene, PhysicsStep, PlaceableContact};
use crate::scripting::install_data::InstallData;
use crate::scripting::rules::{self, RulesReplaced};
use crate::world::level::Install;
use bevy::ecs::system::{Deferred, SystemBuffer, SystemMeta};
use bevy::ecs::world::DeferredWorld;
use bevy::prelude::*;
use paragon_core::game::combat::CreatureData;
use paragon_core::game::party::{PartyData, selection::controlled};
use paragon_core::game::traps::{self, ShapePair, TriggerReports};
use paragon_core::math::Vec3 as CoreVec3;
use paragon_core::world::ActiveParty;
use paragon_core::world::area::creature_tree::SceneCreatures;
use paragon_core::world::placement::{self, ControllerState};
use paragon_core::world::properties::set::CreatureProperties;
use paragon_core::world::state::activity::Activity;
use paragon_core::world::state::effects_holder::Effects;
use paragon_core::world::state::movement_controller::MovementOff;
use paragon_core::world::state::object::model_state::ModelState;
use paragon_core::world::state::object::place::Place;
use paragon_core::world::state::object::{Object, ObjectType};
use paragon_core::world::state::object_table::Objects;
use paragon_core::world::state::script_variables::ScriptState;
use std::collections::{HashMap, HashSet};

/// A placeable's place, for E.
#[derive(Component)]
pub struct Usable;

pub(crate) fn register(app: &mut App) {
    if !app.is_plugin_added::<crate::movement::ground::PhysicsClockPlugin>() {
        app.add_plugins(crate::movement::ground::PhysicsClockPlugin);
    }
    app.add_systems(
        Update,
        (
            // The crossings of the frame's moves (`UpdateTriggerSet` 0x006AE100, from each `OnPositionChanged`).
            cross_triggers,
            trigger_report.after(crate::movement::ground::placeable_shapes),
        )
            .chain()
            .in_set(crate::frame::WorldLiveSet)
            .after(crate::frame::WorldPassSet)
            .before(crate::frame::ModeUpdateSet),
    );
}

/// Maximum single-frame displacement squared (m^2) treated as continuous motion for trigger sweeps.
/// Larger jumps (e.g. `JumpToLocation`, `SetPosition`, `party_after_conversation`) are evaluated as overlap-only at
/// the destination so they cannot sweep a chord across unrelated traps or placeables.
const MAX_CONTINUOUS_SWEEP_SQ: f32 = 5.0 * 5.0;

/// Consecutive controller samples in one collision scene, rules world and controlled area.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct SweepObservation {
    generation: u64,
    sequence: u64,
}

/// Keep the last endpoint even on a fractional frame. A missed observation invalidates it
/// without removing the component or scanning inactive controllers.
#[derive(Component)]
#[component(storage = "SparseSet")]
struct ControllerSweepOrigin {
    position: [f32; 3],
    observed: SweepObservation,
}

/// What `trigger_report` keeps between frames.
#[derive(Default)]
struct ReportState {
    previous: HashSet<ShapePair>,
    overlapping: HashSet<ShapePair>,
    /// Pairs touched along a substep's motion that were no longer overlapping at the substep's end.
    swept: HashSet<ShapePair>,
    /// Non-zero linear velocities of moving placeables seen during the current substep.
    velocities: HashMap<ShapePair, CoreVec3>,
    observation: SweepObservation,
    /// Controlled creature's area at the previous physics step; changing areas resets cached positions and overlaps.
    last_area: Option<u32>,
    /// Active collision scene; replacing the scene (e.g. same-area save reload) resets cached positions and overlaps.
    scene: std::sync::Weak<GroundScene>,
    /// Reused per-frame active creature list to avoid allocating a `Vec` every tick.
    active_creatures: Vec<(u32, placement::Controller, [f32; 3], [f32; 3])>,
    /// Whether a placeable_types row has a non-zero EnableCollisionEvent, by row.
    enabled: HashMap<i32, bool>,
}

impl ReportState {
    fn finish_step(&mut self, reports: &mut TriggerReports) {
        for &pair in &self.overlapping {
            if self.previous.contains(&pair) {
                reports.staying.push(pair);
            } else {
                reports.entered.push(pair);
                if let Some(&velocity) = self.velocities.get(&pair) {
                    reports.entered_velocities.insert(pair, velocity);
                }
            }
        }
        for &pair in &self.swept {
            if !self.previous.contains(&pair) && !self.overlapping.contains(&pair) {
                reports.entered.push(pair);
                if let Some(&velocity) = self.velocities.get(&pair) {
                    reports.entered_velocities.insert(pair, velocity);
                }
            }
        }
        reports.entered.sort_unstable();
        reports.staying.sort_unstable();
        self.swept.clear();
        self.velocities.clear();
        std::mem::swap(&mut self.previous, &mut self.overlapping);
    }
}

#[derive(Default)]
struct PendingReports(Vec<TriggerReports>);

impl SystemBuffer for PendingReports {
    fn apply(&mut self, _meta: &SystemMeta, world: &mut World) {
        deliver_reports(world, &self.0);
        self.0.clear();
    }

    fn queue(&mut self, _meta: &SystemMeta, mut world: DeferredWorld) {
        if self.0.is_empty() {
            return;
        }
        let reports = std::mem::take(&mut self.0);
        world
            .commands()
            .queue(move |world: &mut World| deliver_reports(world, &reports));
    }
}

fn deliver_reports(world: &mut World, reports: &[TriggerReports]) {
    if reports.is_empty() {
        return;
    }
    rules::rules_mut(world).with_installed_tables(|f| {
        for step in reports {
            if !step.entered.is_empty() || !step.staying.is_empty() {
                traps::on_trigger(f.world, f.tables, step);
            }
        }
    });
}

fn lerp_point(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

/// The physics scene's trigger report (`CPhysicsTriggerReport::OnTrigger` 0x007E96B0), both its branches from one
/// capsule: each creature of the controlled creature's area that has a controller, its capsule at
/// `REPORT_CAPSULE_SCALE` of the controller's radius and height about the same centre (the controller's kinematic
/// actor, the shape PhysX reports for), against each placeable's own shapes (boxes, spheres, capsules, and meshes —
/// the first branch: a trap on enter with the placeable actor's linear velocity, a still door's put-back on stay) and
/// against the trigger twins of the placeables whose `placeable_types` row has a non-zero EnableCollisionEvent
/// (`CCPlaceable::AddToScene` 0x0074F7A0 makes them, `PhysicsActor::CreateTriggerShapes` 0x00820120 with 0.2; the
/// second branch: EVENT_TYPE_PLACEABLE_COLLISION, 77). Both under the mask last written over the placeable's shapes
/// (`Ground::placeable_contacts_into`). The edges and the rules on them are paragon_core's (`traps::TriggerReport`,
/// `traps::on_trigger`).
///
/// The report steps once per elapsed physics substep (`PhysicsStep`, the scene's fixed 1/30 s step,
/// `PhysicsScene::Simulate` 0x0082CCC0), interpolating each creature from its prior step position to its current
/// position and sweeping across each substep so thin-box crossings and multi-substep hitches still produce enter
/// edges. A world stop or cutscene hold rebases the controller positions without reporting gameplay contacts.
#[allow(clippy::too_many_arguments)]
fn trigger_report(
    install: Option<Res<Install>>,
    ground: Option<Res<Ground>>,
    step: Option<Res<PhysicsStep>>,
    party: Option<Res<PartyData>>,
    active_party: Option<Res<ActiveParty>>,
    objects: Option<Res<Objects>>,
    scene_creatures: Option<Res<SceneCreatures>>,
    rules_replaced: Option<Res<RulesReplaced>>,
    mut shapes: ReportShapes,
    mut state: Local<ReportState>,
    mut at_end: Local<Vec<PlaceableContact>>,
    mut swept_hits: Local<Vec<PlaceableContact>>,
    mut pending: Deferred<PendingReports>,
) {
    let (Some(install), Some(ground), Some(party), Some(objects)) = (install, ground, party, objects) else {
        return;
    };
    let who = controlled(&party);
    let area = objects
        .entity(who)
        .and_then(|e| shapes.places.get(e).ok())
        .map(|p| p.area);
    let scene_replaced = ground.replaces(&mut state.scene);
    let rules_changed = rules_replaced.is_some_and(|r| r.is_changed());
    if area != state.last_area || scene_replaced || rules_changed {
        state.previous.clear();
        state.observation.generation = state.observation.generation.wrapping_add(1);
        state.last_area = area;
    }
    let (substeps, paused) = step
        .filter(|s| !s.reports_paused)
        .map_or((0, true), |s| (s.substeps, false));
    let Some(area) = area else {
        if substeps > 0 {
            state.overlapping.clear();
            state.swept.clear();
            state.velocities.clear();
            let mut step_report = TriggerReports::default();
            state.finish_step(&mut step_report);
            if !step_report.entered.is_empty() || !step_report.staying.is_empty() {
                pending.0.push(step_report);
            }
        }
        return;
    };
    let Some(scene_creatures) = scene_creatures else {
        return;
    };
    let area_valid = objects
        .entity(area)
        .and_then(|e| shapes.objects.get(e).ok())
        .is_some_and(|o| o.kind == ObjectType::Area);
    let has_party = active_party
        .as_deref()
        .and_then(|p| objects.entity(p.0))
        .is_some_and(|e| shapes.objects.contains(e));
    let data = InstallData::new(&install.0, None);

    let previous = state.observation;
    let observed = SweepObservation {
        sequence: previous.sequence.wrapping_add(1),
        ..previous
    };
    let active_creatures = &mut state.active_creatures;
    active_creatures.clear();
    for &creature in scene_creatures.of(area) {
        let Some(entity) = objects.entity(creature) else {
            continue;
        };
        let Ok((
            object,
            place,
            model,
            creature_data,
            properties,
            activity,
            effects,
            script_state,
            movement_off,
            origin,
        )) = shapes.creatures.get_mut(entity)
        else {
            continue;
        };
        if object.kind != ObjectType::Creature || place.area != area {
            continue;
        }
        let cs = ControllerState {
            object: Some(object),
            place: Some(place),
            model,
            creature: creature_data,
            properties,
            activity,
            effects: effects.map(|e| &e.0),
            script_state,
            movement_enabled: !movement_off,
            in_area: area_valid,
            active_party: has_party && party.membership.active().contains(&creature),
            dying: false,
        };
        if !cs.has_controller(&data) {
            continue;
        }
        let curr = place.position.to_array();
        let prev = origin
            .as_deref()
            .filter(|last| last.observed == previous)
            .map(|last| last.position)
            .filter(|last| {
                let dx = curr[0] - last[0];
                let dy = curr[1] - last[1];
                let dz = curr[2] - last[2];
                dx * dx + dy * dy + dz * dz <= MAX_CONTINUOUS_SWEEP_SQ
            })
            .unwrap_or(curr);
        // Running fractional frames keep the last step's endpoint until it can be swept.
        // New controllers and teleports already have prev == curr. A pause rebases all controllers.
        let next = ControllerSweepOrigin {
            position: if substeps == 0 && !paused { prev } else { curr },
            observed,
        };
        if let Some(mut origin) = origin {
            *origin = next;
        } else {
            shapes.commands.entity(entity).try_insert(next);
        }
        if substeps == 0 {
            continue;
        }
        let whole = cs.controller(&data);
        let report = placement::Controller {
            radius: whole.radius * traps::REPORT_CAPSULE_SCALE,
            height: whole.height * traps::REPORT_CAPSULE_SCALE,
            above: whole.above,
        };
        active_creatures.push((creature, report, prev, curr));
    }

    state.observation = observed;

    let placeable = |owner| {
        objects
            .entity(owner)
            .and_then(|e| shapes.objects.get(e).ok())
            .is_some_and(|o| o.kind == ObjectType::Placeable)
    };
    for substep_idx in 0..substeps {
        let t0 = substep_idx as f32 / substeps as f32;
        let t1 = (substep_idx + 1) as f32 / substeps as f32;
        let ReportState {
            overlapping,
            swept,
            velocities,
            enabled,
            active_creatures,
            ..
        } = &mut *state;
        overlapping.clear();
        swept.clear();
        velocities.clear();
        let mut twinned = |owner| {
            let Some(model) = objects.entity(owner).and_then(|e| shapes.models.get(e).ok()) else {
                return false;
            };
            *enabled
                .entry(model.appearance)
                .or_insert_with(|| crate::movement::ground::has_collision_event(&install.0, model.appearance))
        };
        for &(creature, report, prev, curr) in active_creatures.iter() {
            let seg_start = lerp_point(prev, curr, t0);
            let seg_end = lerp_point(prev, curr, t1);
            ground.placeable_contacts_into(
                report,
                seg_start,
                seg_end,
                placeable,
                &mut twinned,
                &mut at_end,
                &mut swept_hits,
            );
            for contact in &*at_end {
                let pair = (creature, contact.owner, contact.shape);
                overlapping.insert(pair);
                let vel = CoreVec3::from_array(contact.velocity);
                if vel != CoreVec3::ZERO {
                    velocities.insert(pair, vel);
                }
            }
            for contact in &*swept_hits {
                let pair = (creature, contact.owner, contact.shape);
                swept.insert(pair);
                let vel = CoreVec3::from_array(contact.velocity);
                if vel != CoreVec3::ZERO {
                    velocities.entry(pair).or_insert(vel);
                }
            }
        }
        let mut step_report = TriggerReports::default();
        state.finish_step(&mut step_report);
        if !step_report.entered.is_empty() || !step_report.staying.is_empty() {
            pending.0.push(step_report);
        }
    }
}

type CreatureReportRow<'a> = (
    &'a Object,
    &'a Place,
    Option<&'a ModelState>,
    Option<&'a CreatureData>,
    Option<&'a CreatureProperties>,
    Option<&'a Activity>,
    Option<&'a Effects>,
    Option<&'a ScriptState>,
    Has<MovementOff>,
    Option<&'a mut ControllerSweepOrigin>,
);

#[derive(bevy::ecs::system::SystemParam)]
struct ReportShapes<'w, 's> {
    commands: Commands<'w, 's>,
    objects: Query<'w, 's, &'static Object>,
    places: Query<'w, 's, &'static Place>,
    models: Query<'w, 's, &'static ModelState>,
    creatures: Query<'w, 's, CreatureReportRow<'static>>,
}

/// Each creature's crossings of the area's triggers and areas of effect, as ENTER and EXIT to each: the one record of
/// what a creature stands in and its diff (paragon_core's `creatures_moved`, the engine's 0x006AE100; DAOLib
/// dev/script_commands/aoe.md, "A creature walking in"), a trigger's test its outline (0x00799130, an even-odd crossing
/// count in x and y), the outlines the area's load gave the world (`World::trigger_outline`). Core moves linked
/// areas of effect and queues the crossings together.
fn cross_triggers(
    mut commands: Commands,
    object_table: Option<Res<Objects>>,
    changed_creatures: Query<
        (&paragon_core::world::state::object_table::ObjectId, &Object),
        (
            With<CreatureData>,
            Or<(
                Changed<Place>,
                Changed<paragon_core::world::state::activity::Activity>,
                Changed<paragon_core::world::properties::set::CreatureProperties>,
                Changed<Object>,
            )>,
        ),
    >,
    changed_regions: Query<
        (),
        Or<(
            Changed<paragon_core::game::combat::aoe::AoeData>,
            Changed<paragon_core::world::objects::trigger::TriggerOutline>,
            (With<paragon_core::game::combat::aoe::AoeData>, Changed<Place>),
            (
                With<paragon_core::world::objects::trigger::TriggerOutline>,
                Changed<Place>,
            ),
        )>,
    >,
    removed_aoes: RemovedComponents<paragon_core::game::combat::aoe::AoeData>,
    removed_triggers: RemovedComponents<paragon_core::world::objects::trigger::TriggerOutline>,
) {
    if object_table.is_none() {
        return;
    }
    let regions_dirty = !changed_regions.is_empty() || !removed_aoes.is_empty() || !removed_triggers.is_empty();
    if regions_dirty {
        commands.queue(|world: &mut World| {
            paragon_core::game::combat::aoe::creatures_moved(rules::rules_mut(world));
        });
        return;
    }
    let changed_ids: Vec<u32> = changed_creatures
        .iter()
        .filter(|(_, o)| o.kind == ObjectType::Creature)
        .map(|(id, _)| id.0)
        .collect();
    if !changed_ids.is_empty() {
        commands.queue(move |world: &mut World| {
            paragon_core::game::combat::aoe::creatures_moved_subset(rules::rules_mut(world), &changed_ids);
        });
    }
}

/// A placeable used by `user`: a use-object order, as a click gives it (what the user was doing
/// cleared), carried out by its walk to the placeable and EVENT_TYPE_USE to its script. The order's
/// action (the command's int 0, which GetPlaceableAction reads as the use begins) is the one the
/// placeable's state controller offers for its state (`placeable_action`).
#[cfg(feature = "remote")]
pub fn use_object(
    world: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    cache: &crate::scripting::ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    object: u32,
    user: u32,
) {
    if !world.standing(object).is_some_and(interactive) {
        info!("not interactive: {}", world.get(object).map_or("?", |o| o.tag.as_str()));
        return;
    }
    let action = placeable_action_of(world, install, object, 0);
    crate::scripting::with_world_functions(world, install, cache, talks, |f| {
        paragon_core::world::interact::use_order(&mut f.game, object, user, action);
    });
    info!("use order: {}", world.get(object).map_or("?", |o| o.tag.as_str()));
}

#[cfg(feature = "remote")]
use paragon_core::world::interact::interactive;

/// A placeable's action `n` (0 the primary, 1 the secondary) in its present state: core's rule
/// (`paragon_core::world::objects::placeable::placeable_action`, `CCPlaceable::GetAction` 0x0074C720) over the
/// install's tables.
#[cfg(feature = "remote")]
pub fn placeable_action_of(
    world: &paragon_core::world::World,
    install: &paragon_assets::Index,
    object: u32,
    n: usize,
) -> i32 {
    let data = crate::scripting::install_data::InstallData::new(install, None);
    paragon_core::world::objects::placeable::placeable_action(world, &data, object, n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::movement::ground::{TestPropShape, TestPropShapeKind};
    use paragon_core::game::traps::{PLACEABLE_MASK, PlaceableShape, TRAP_TRIGGERED};

    fn test_app(ground: Ground) -> (App, u32, u32, u32) {
        let dir = std::env::temp_dir().join(format!(
            "paragon_interact_test_{}_{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let install = std::sync::Arc::new(paragon_assets::Index::build(&dir, None, None).expect("empty index"));
        let _ = std::fs::remove_dir_all(&dir);

        let mut app = App::new();
        paragon_core::world::World::install(app.world_mut());
        let (area, hero, trap) = {
            let w = paragon_core::world::World::from_ecs_mut(app.world_mut());
            let module = w.module();
            let area = w.add(ObjectType::Area, "a", "a", module, CoreVec3::ZERO);
            let hero = w.add(
                ObjectType::Creature,
                "hero",
                "hero",
                area,
                CoreVec3::new(-3.0, 0.0, 0.0),
            );
            paragon_core::game::party::selection::set_selection(w, hero, false);
            let trap = w.add(ObjectType::Placeable, "trap", "trap", area, CoreVec3::ZERO);
            (area, hero, trap)
        };
        app.insert_resource(Install(install));
        app.insert_resource(ground);
        let mut step = PhysicsStep::default();
        step.substeps = 1;
        app.insert_resource(step);
        app.add_systems(Update, trigger_report);
        (app, area, hero, trap)
    }

    fn set_pos(app: &mut App, object: u32, pos: CoreVec3) {
        paragon_core::world::World::from_ecs_mut(app.world_mut())
            .place_mut(object)
            .unwrap()
            .position = pos;
    }

    fn trap_events(app: &App, trap: u32) -> Vec<(Vec<u32>, Vec<CoreVec3>)> {
        let w = paragon_core::world::World::from_ecs(app.world());
        w.pending_events()
            .into_iter()
            .filter(|(target, queued)| *target == trap && queued.event.kind == TRAP_TRIGGERED)
            .map(|(_, queued)| {
                (
                    queued.event.data.objects().to_vec(),
                    queued.event.data.vectors().to_vec(),
                )
            })
            .collect()
    }

    #[test]
    fn reusing_overlap_buffers_keeps_the_core_reports_and_their_order() {
        let mut state = ReportState::default();
        let mut core = traps::TriggerReport::default();
        let first = (1, 2, PlaceableShape::Own(0));
        let second = (1, 2, PlaceableShape::Twin(1));
        let third = (2, 3, PlaceableShape::Own(0));
        let mut reports = TriggerReports::default();
        for pairs in [[third, first].as_slice(), &[first, second], &[], &[second, first]] {
            state.overlapping.clear();
            state.overlapping.extend(pairs.iter().copied());
            let expected = core.step(&state.overlapping);
            state.finish_step(&mut reports);
            assert_eq!(reports, expected);
            reports.entered.clear();
            reports.staying.clear();
            reports.entered_velocities.clear();
        }
    }

    #[test]
    fn sphere_capsule_and_mesh_placeables_report_own_contacts_and_trigger_traps() {
        let ground = Ground::empty();
        let (mut app, _area, hero, trap) = test_app(ground.clone());
        // Sphere at (0, 0, 0.9), radius 0.6.
        ground.insert_test_prop(
            trap,
            [0.0, 0.0, 0.0],
            vec![TestPropShape {
                kind: TestPropShapeKind::Sphere(0.6),
                local_position: [0.0, 0.0, 0.9],
                mask: PLACEABLE_MASK,
                velocity: [0.0; 3],
                follows: None,
            }],
        );
        app.update();
        assert!(trap_events(&app, trap).is_empty(), "outside sphere");

        // Move hero into sphere.
        set_pos(&mut app, hero, CoreVec3::new(0.0, 0.0, 0.0));
        app.update();
        let events = trap_events(&app, trap);
        assert_eq!(events.len(), 1, "sphere contact must trigger trap");
        assert_eq!(events[0].0, [hero]);

        // Now test a mesh-only placeable (vertical quad at x = 5.0).
        let ground2 = Ground::empty();
        let (mut app2, _area, hero2, trap2) = test_app(ground2.clone());
        let quad = paragon_formats::collision::TriangleMesh {
            id: "quad".to_owned(),
            points: vec![[0.0, -1.0, 0.0], [0.0, 1.0, 0.0], [0.0, 1.0, 2.0], [0.0, -1.0, 2.0]],
            triangles: vec![[0, 1, 2], [0, 2, 3]],
        };
        ground2.insert_test_prop(
            trap2,
            [5.0, 0.0, 0.0],
            vec![TestPropShape {
                kind: TestPropShapeKind::Mesh(quad),
                local_position: [0.0; 3],
                mask: PLACEABLE_MASK,
                velocity: [0.0; 3],
                follows: None,
            }],
        );
        app2.update();
        set_pos(&mut app2, hero2, CoreVec3::new(5.0, 0.0, 0.0));
        app2.update();
        let events = trap_events(&app2, trap2);
        assert_eq!(events.len(), 1, "mesh-only contact must trigger trap");
        assert_eq!(events[0].0, [hero2]);

        // And a capsule-only placeable at x = 8.0.
        let ground3 = Ground::empty();
        let (mut app3, _area, hero3, trap3) = test_app(ground3.clone());
        ground3.insert_test_prop(
            trap3,
            [8.0, 0.0, 0.0],
            vec![TestPropShape {
                kind: TestPropShapeKind::Capsule {
                    radius: 0.4,
                    height: 1.0,
                },
                local_position: [0.0, 0.0, 0.9],
                mask: PLACEABLE_MASK,
                velocity: [0.0; 3],
                follows: None,
            }],
        );
        app3.update();
        set_pos(&mut app3, hero3, CoreVec3::new(8.0, 0.0, 0.0));
        app3.update();
        let events = trap_events(&app3, trap3);
        assert_eq!(events.len(), 1, "capsule-only contact must trigger trap");
        assert_eq!(events[0].0, [hero3]);
    }

    #[test]
    fn crossing_a_thin_box_triggers_at_steady_rate_and_across_multi_substep_hitch() {
        for substeps in [1u32, 4u32] {
            let ground = Ground::empty();
            let (mut app, _area, hero, trap) = test_app(ground.clone());
            // Very thin box at x = 0.0 (half-width 0.05 m).
            ground.insert_test_prop(
                trap,
                [0.0, 0.0, 0.0],
                vec![TestPropShape {
                    kind: TestPropShapeKind::Box([0.05, 2.0, 2.0]),
                    local_position: [0.0, 0.0, 1.0],
                    mask: PLACEABLE_MASK,
                    velocity: [0.0; 3],
                    follows: None,
                }],
            );
            // Frame 1: hero starts outside at x = -2.0.
            set_pos(&mut app, hero, CoreVec3::new(-2.0, 0.0, 0.0));
            app.world_mut().resource_mut::<PhysicsStep>().substeps = 1;
            app.update();
            assert!(trap_events(&app, trap).is_empty());

            // Frame 2: hero crosses cleanly from x = -2.0 to x = +2.0 (starting and ending outside the thin box).
            set_pos(&mut app, hero, CoreVec3::new(2.0, 0.0, 0.0));
            app.world_mut().resource_mut::<PhysicsStep>().substeps = substeps;
            app.update();
            let events = trap_events(&app, trap);
            assert_eq!(
                events.len(),
                1,
                "crossing thin box must emit an enter edge (substeps={substeps})"
            );
            assert_eq!(events[0].0, [hero], "substeps={substeps}");

            // Frame 3: staying outside at x = +2.0 emits nothing further.
            app.world_mut().resource_mut::<PhysicsStep>().substeps = 1;
            app.update();
            assert_eq!(
                trap_events(&app, trap).len(),
                1,
                "no duplicate trigger while outside (substeps={substeps})"
            );
        }
    }

    #[test]
    fn moving_placeable_delivers_actor_linear_velocity_to_trap_event() {
        let ground = Ground::empty();
        let (mut app, _area, hero, trap) = test_app(ground.clone());
        let prop = ground.insert_test_prop(
            trap,
            [0.0, 0.0, 0.0],
            vec![TestPropShape {
                kind: TestPropShapeKind::Box([0.5, 0.5, 1.0]),
                local_position: [0.0, 0.0, 1.0],
                mask: PLACEABLE_MASK,
                velocity: [0.0; 3],
                follows: Some("doorleaf".to_owned()),
            }],
        );
        // Hero stands at (1.0, 0.0, 0.0), initially clear of the box at x = 0.0.
        set_pos(&mut app, hero, CoreVec3::new(1.0, 0.0, 0.0));
        app.update();
        assert!(trap_events(&app, trap).is_empty());

        // Kinematic leaf moves +1.0 m along +X in 0.25 s => velocity (4.0, 0.0, 0.0), sweeping onto the hero.
        ground.set_node_pose_with_dt(prop, "doorleaf", Quat::IDENTITY, Vec3::new(1.0, 0.0, 0.0), 0.25);
        app.update();
        let events = trap_events(&app, trap);
        assert_eq!(events.len(), 1, "moving placeable must trigger trap");
        assert_eq!(events[0].0, [hero]);
        assert_eq!(events[0].1, [CoreVec3::new(4.0, 0.0, 0.0)]);
    }

    fn clocked_trap(frame: f32) -> (App, u32, u32) {
        let ground = Ground::empty();
        let (mut app, _area, hero, trap) = test_app(ground.clone());
        ground.insert_test_prop(
            trap,
            [0.0, 0.0, 0.0],
            vec![TestPropShape {
                kind: TestPropShapeKind::Box([0.05, 2.0, 2.0]),
                local_position: [0.0, 0.0, 1.0],
                mask: PLACEABLE_MASK,
                velocity: [0.0; 3],
                follows: None,
            }],
        );
        app.add_plugins(crate::movement::ground::PhysicsClockPlugin);
        let mut time = Time::<()>::default();
        time.advance_by(std::time::Duration::from_secs_f32(frame));
        app.insert_resource(time);
        (app, hero, trap)
    }

    fn observed_outside_trap() -> (App, u32, u32) {
        let (mut app, hero, trap) = clocked_trap(paragon_core::physics::physics_scene::MAX_TIMESTEP);
        set_pos(&mut app, hero, CoreVec3::X * -2.0);
        app.update();
        let entity = rules::rules(app.world()).entity_of(hero).unwrap();
        assert!(app.world().get::<ControllerSweepOrigin>(entity).is_some());
        (app, hero, trap)
    }

    fn assert_rebased(mut app: App, hero: u32, trap: u32) {
        set_pos(&mut app, hero, CoreVec3::X * 2.0);
        app.update();
        assert!(trap_events(&app, trap).is_empty());
        // Exactly five metres still counts as a continuous sweep.
        set_pos(&mut app, hero, CoreVec3::X * -3.0);
        app.update();
        assert_eq!(trap_events(&app, trap).len(), 1);
    }

    #[test]
    fn reacquiring_a_controller_does_not_sweep_across_its_absence() {
        let (mut app, hero, trap) = observed_outside_trap();
        rules::rules_mut(app.world_mut()).set_movement_enabled(hero, false);
        app.update();
        rules::rules_mut(app.world_mut()).set_movement_enabled(hero, true);
        assert_rebased(app, hero, trap);
    }

    #[test]
    fn missing_one_scene_observation_breaks_continuity() {
        let (mut app, hero, trap) = observed_outside_trap();
        let scene = app.world_mut().remove_resource::<SceneCreatures>().unwrap();
        app.init_resource::<SceneCreatures>();
        app.update();
        app.insert_resource(scene);
        assert_rebased(app, hero, trap);
    }

    #[test]
    fn recreated_controller_with_the_same_id_starts_at_its_own_feet() {
        let (mut app, hero, trap) = observed_outside_trap();
        let w = rules::rules_mut(app.world_mut());
        let area = w.place(hero).unwrap().area;
        w.destroy(hero).unwrap();
        assert_eq!(
            w.add_as(Some(hero), ObjectType::Creature, "hero", "hero", area, CoreVec3::ZERO),
            hero
        );
        paragon_core::game::party::selection::set_selection(w, hero, false);
        assert_rebased(app, hero, trap);
    }

    #[test]
    fn rules_replacement_breaks_continuity_even_if_the_scene_survives() {
        let (mut app, hero, trap) = observed_outside_trap();
        app.insert_resource(RulesReplaced(1));
        assert_rebased(app, hero, trap);
    }

    #[test]
    fn changing_controlled_areas_invalidates_origins_even_without_an_intervening_sample() {
        let (mut app, hero, trap) = observed_outside_trap();
        let w = rules::rules_mut(app.world_mut());
        let area = w.place(hero).unwrap().area;
        let other = w.add(ObjectType::Area, "other", "other", w.module(), CoreVec3::ZERO);
        w.place_mut(hero).unwrap().area = other;
        let scene = app.world_mut().remove_resource::<SceneCreatures>().unwrap();
        app.update();
        app.insert_resource(scene);
        rules::rules_mut(app.world_mut()).place_mut(hero).unwrap().area = area;
        assert_rebased(app, hero, trap);
    }

    #[test]
    fn rekey_keeps_the_continuous_sweep_on_the_same_entity() {
        let (mut app, hero, trap) = observed_outside_trap();
        let new_id = 12345;
        rules::rules_mut(app.world_mut()).rekey(hero, new_id);
        set_pos(&mut app, new_id, CoreVec3::X * 2.0);
        app.update();
        let events = trap_events(&app, trap);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].0, [new_id]);
    }

    #[test]
    fn running_fractional_frame_preserves_trap_sweep() {
        let (mut app, hero, trap) = clocked_trap(paragon_core::physics::physics_scene::MAX_TIMESTEP / 2.0);
        for (x, steps) in [(-2.0, 0), (-2.0, 1), (2.0, 0), (2.0, 1)] {
            assert!(trap_events(&app, trap).is_empty());
            set_pos(&mut app, hero, CoreVec3::new(x, 0.0, 0.0));
            app.update();
            assert_eq!(app.world().resource::<PhysicsStep>().substeps, steps);
        }
        let events = trap_events(&app, trap);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].0, [hero]);
    }

    #[test]
    fn cutscene_steps_scene_physics_under_pause_without_reporting_trap_crossings() {
        use paragon_core::physics::physics_scene::MAX_TIMESTEP;
        let (mut app, hero, trap) = clocked_trap(MAX_TIMESTEP);
        set_pos(&mut app, hero, CoreVec3::X * -2.0);
        app.update();

        let running = app.world_mut().remove_resource::<Time>().unwrap();
        app.insert_resource(Time::<()>::default());
        let mut real = Time::<Real>::default();
        real.advance_by(std::time::Duration::from_secs_f32(MAX_TIMESTEP));
        app.insert_resource(real);
        assert!(rules::rules_mut(app.world_mut()).set_paused(true, false));
        app.update();
        assert_eq!(app.world().resource::<PhysicsStep>().seconds(), 0.0);

        // Enter resumes the scene even if the game was already paused.
        rules::rules_mut(app.world_mut()).set_held(true);
        set_pos(&mut app, hero, CoreVec3::X * 2.0);
        app.update();
        assert_eq!(app.world().resource::<PhysicsStep>().seconds(), MAX_TIMESTEP);
        assert!(trap_events(&app, trap).is_empty());

        // A new stop after restarting the clocks pauses the scene again.
        let world = rules::rules_mut(app.world_mut());
        assert!(world.set_paused(false, false));
        assert!(world.set_paused(true, false));
        app.update();
        assert_eq!(app.world().resource::<PhysicsStep>().seconds(), 0.0);

        // Restarting the clocks still leaves the cut in control until it exits.
        assert!(rules::rules_mut(app.world_mut()).set_paused(false, false));
        app.insert_resource(running);
        set_pos(&mut app, hero, CoreVec3::X * -2.0);
        app.update();
        assert_eq!(app.world().resource::<PhysicsStep>().seconds(), MAX_TIMESTEP);
        assert!(trap_events(&app, trap).is_empty());

        rules::rules_mut(app.world_mut()).set_held(false);
        app.update();
        assert_eq!(app.world().resource::<PhysicsStep>().seconds(), MAX_TIMESTEP);
        assert!(trap_events(&app, trap).is_empty(), "no sweep across the cut on exit");
    }

    #[test]
    fn paused_move_refreshes_last_positions_without_sweeping_on_unpause() {
        use paragon_core::world::state::timer::WorldClock;
        let (mut app, hero, trap) = clocked_trap(paragon_core::physics::physics_scene::MAX_TIMESTEP);
        set_pos(&mut app, hero, CoreVec3::new(-2.0, 0.0, 0.0));
        app.update();
        assert_eq!(app.world().resource::<PhysicsStep>().substeps, 1);
        assert!(trap_events(&app, trap).is_empty());

        // Move across the thin box while paused (substeps == 0).
        set_pos(&mut app, hero, CoreVec3::new(2.0, 0.0, 0.0));
        app.world_mut()
            .resource_mut::<WorldClock>()
            .set_world_clocks_stopped(true);
        app.update();
        assert_eq!(app.world().resource::<PhysicsStep>().substeps, 0);
        assert!(trap_events(&app, trap).is_empty());

        // Unpause: must not sweep a chord from the pre-pause position.
        app.world_mut()
            .resource_mut::<WorldClock>()
            .set_world_clocks_stopped(false);
        app.update();
        assert_eq!(app.world().resource::<PhysicsStep>().substeps, 1);
        assert!(
            trap_events(&app, trap).is_empty(),
            "paused move must not sweep on unpause"
        );
    }

    #[test]
    fn same_area_scene_replacement_resets_report_state() {
        let ground1 = Ground::empty();
        let (mut app, _area, hero, trap) = test_app(ground1.clone());
        let thin_box = || {
            vec![TestPropShape {
                kind: TestPropShapeKind::Box([0.05, 2.0, 2.0]),
                local_position: [0.0, 0.0, 1.0],
                mask: PLACEABLE_MASK,
                velocity: [0.0; 3],
                follows: None,
            }]
        };
        ground1.insert_test_prop(trap, [0.0, 0.0, 0.0], thin_box());
        set_pos(&mut app, hero, CoreVec3::new(-2.0, 0.0, 0.0));
        app.update();
        assert!(trap_events(&app, trap).is_empty());

        // Simulate same-area save reload: new Ground scene and hero placed on opposite side of trap.
        let ground2 = Ground::empty();
        ground2.insert_test_prop(trap, [0.0, 0.0, 0.0], thin_box());
        app.insert_resource(ground2);
        set_pos(&mut app, hero, CoreVec3::new(2.0, 0.0, 0.0));
        app.update();
        assert!(
            trap_events(&app, trap).is_empty(),
            "same-area reload must not sweep from pre-reload position"
        );
    }

    #[test]
    fn teleport_across_thin_box_does_not_sweep_false_trigger() {
        let ground = Ground::empty();
        let (mut app, _area, hero, trap) = test_app(ground.clone());
        ground.insert_test_prop(
            trap,
            [0.0, 0.0, 0.0],
            vec![TestPropShape {
                kind: TestPropShapeKind::Box([0.05, 2.0, 2.0]),
                local_position: [0.0, 0.0, 1.0],
                mask: PLACEABLE_MASK,
                velocity: [0.0; 3],
                follows: None,
            }],
        );
        set_pos(&mut app, hero, CoreVec3::new(-10.0, 0.0, 0.0));
        app.update();
        assert!(trap_events(&app, trap).is_empty());

        // Scripted teleport across the trap (> MAX_CONTINUOUS_SWEEP).
        set_pos(&mut app, hero, CoreVec3::new(10.0, 0.0, 0.0));
        app.update();
        assert!(
            trap_events(&app, trap).is_empty(),
            "discontinuous teleport must be overlap-only at destination"
        );
    }
}
