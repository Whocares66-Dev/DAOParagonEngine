//! Using the world (issue #18): placeables used, triggers entered and left. A placeable is used
//! with E (the nearest within 2.5 m of the creature controlled, or of the camera with none): a use
//! order to it, as a click gives one, which walks it to the placeable and sends its script
//! EVENT_TYPE_USE (14) with it as creator (scripting/commands.rs, carry_out). A trigger is an outline
//! on the ground: a creature stepping inside sends the trigger's script EVENT_TYPE_ENTER (8),
//! stepping out EVENT_TYPE_EXIT (9), the creature the creator and target, as the scripts read them
//! (GetEventCreator in the .utt scripts); its height is not looked at.

use crate::movement::ground::{Ground, PhysicsStep};
use crate::scripting::rules;
use crate::world::level::Install;
use bevy::ecs::system::{Deferred, SystemBuffer, SystemMeta};
use bevy::ecs::world::DeferredWorld;
use bevy::prelude::*;
use paragon_core::game::party::{PartyData, selection::controlled};
use paragon_core::game::traps::{self, PlaceableShape, ShapePair, TriggerReports};
use paragon_core::world::placement;
use paragon_core::world::state::object::model_state::ModelState;
use paragon_core::world::state::object::place::Place;
use paragon_core::world::state::object::{Object, ObjectType};
use paragon_core::world::state::object_table::Objects;
use paragon_data::tables::Tables;
use std::collections::{HashMap, HashSet};

/// A placeable's place, for E.
#[derive(Component)]
pub struct Usable;

pub struct InteractPlugin;

impl Plugin for InteractPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<crate::movement::ground::PhysicsClockPlugin>() {
            app.add_plugins(crate::movement::ground::PhysicsClockPlugin);
        }
        app.add_systems(
            Update,
            (
                // The crossings of the frame's moves (`UpdateTriggerSet` 0x006AE100, from each `OnPositionChanged`).
                cross_triggers,
                trigger_report.run_if(|step: Option<Res<PhysicsStep>>| step.is_some_and(|s| s.substeps > 0)),
            )
                .chain()
                .after(crate::scripting::world_pass::world_frame)
                .before(crate::frame::ModeUpdateSet),
        );
    }
}

/// What `trigger_report` keeps between frames.
#[derive(Default)]
struct ReportState {
    previous: HashSet<ShapePair>,
    overlapping: HashSet<ShapePair>,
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
            }
        }
        reports.entered.sort_unstable();
        reports.staying.sort_unstable();
        std::mem::swap(&mut self.previous, &mut self.overlapping);
    }
}

#[derive(Default)]
struct PendingReports(TriggerReports);

impl SystemBuffer for PendingReports {
    fn apply(&mut self, _meta: &SystemMeta, world: &mut World) {
        deliver_reports(world, &self.0);
        self.0.entered.clear();
        self.0.staying.clear();
    }

    fn queue(&mut self, _meta: &SystemMeta, mut world: DeferredWorld) {
        if self.0.entered.is_empty() && self.0.staying.is_empty() {
            return;
        }
        let reports = std::mem::take(&mut self.0);
        world
            .commands()
            .queue(move |world: &mut World| deliver_reports(world, &reports));
    }
}

fn deliver_reports(world: &mut World, reports: &TriggerReports) {
    if !reports.entered.is_empty() || !reports.staying.is_empty() {
        rules::rules_mut(world).with_installed_tables(|f| traps::on_trigger(f.game.world, f.game.tables(), reports));
    }
}

/// The physics scene's trigger report (`CPhysicsTriggerReport::OnTrigger` 0x007E96B0), both its branches from one
/// capsule: each creature of the controlled creature's area that has a controller, its capsule at
/// `REPORT_CAPSULE_SCALE` of the controller's radius and height about the same centre (the controller's kinematic
/// actor, the shape PhysX reports for), against each placeable's own boxes (the first branch: a trap on enter, a still
/// door's put-back on stay) and against the trigger twins of the placeables whose `placeable_types` row has a non-zero
/// EnableCollisionEvent (`CCPlaceable::AddToScene` 0x0074F7A0 makes them, `PhysicsActor::CreateTriggerShapes`
/// 0x00820120 with 0.2; the second branch: EVENT_TYPE_PLACEABLE_COLLISION, 77). Both under the mask last written over
/// the placeable's shapes (`Ground::box_overlaps_into`). The edges and the rules on them are paragon_core's
/// (`traps::TriggerReport`, `traps::on_trigger`).
///
/// The report is made on the frames the physics scene takes a substep (`PhysicsStep`, the scene's fixed 1/30 s step,
/// `PhysicsScene::Simulate` 0x0082CCC0), none while the world's clocks stand, the scene being paused then
/// (`SetWorldClocksStopped` 0x005D5540): an overlap test at the substep stands for PhysX's reports (INFERRED). The
/// events are delivered at the next drain, `AIMaster::Update` coming before the physics step in the world pass, so this
/// runs after the world's frame. Left: a placeable's spheres, capsules and meshes, which the first branch also meets,
/// and the vector the trap event carries (the placeable actor's velocity, zero for one not being moved: zero is given
/// always). The overlap query is read-only. The reports can queue events or snap creatures and are applied afterward.
fn trigger_report(
    world: &World,
    install: Option<Res<Install>>,
    ground: Option<Res<Ground>>,
    step: Option<Res<PhysicsStep>>,
    party: Option<Res<PartyData>>,
    objects: Option<Res<Objects>>,
    shapes: ReportShapes,
    mut state: Local<ReportState>,
    mut boxes: Local<Vec<(u32, u32)>>,
    mut pending: Deferred<PendingReports>,
) {
    let (Some(install), Some(ground), Some(party), Some(objects)) = (install, ground, party, objects) else {
        return;
    };
    if step.is_none_or(|step| step.substeps == 0) {
        return;
    }
    let ReportState {
        overlapping, enabled, ..
    } = &mut *state;
    overlapping.clear();
    let who = controlled(&party);
    if let Some(area) = objects
        .entity(who)
        .and_then(|e| shapes.places.get(e).ok())
        .map(|p| p.area)
    {
        let placeable = |owner| {
            objects
                .entity(owner)
                .and_then(|e| shapes.objects.get(e).ok())
                .is_some_and(|o| o.kind == ObjectType::Placeable)
        };
        let mut twinned = |owner| {
            let Some(model) = objects.entity(owner).and_then(|e| shapes.models.get(e).ok()) else {
                return false;
            };
            *enabled.entry(model.appearance).or_insert_with(|| {
                install
                    .0
                    .table_cell("placeable_types.gda", model.appearance, "EnableCollisionEvent")
                    .ok()
                    .and_then(|c| c.number())
                    .is_some_and(|n| n != 0.0)
            })
        };
        let w = rules::rules(world);
        w.with_tables(|tables| {
            let tables = tables.unwrap_or(&paragon_core::game::NoTables);
            for (creature, entity) in objects.iter() {
                let (Ok(object), Ok(place)) = (shapes.objects.get(entity), shapes.places.get(entity)) else {
                    continue;
                };
                if object.kind != ObjectType::Creature
                    || place.area != area
                    || !placement::has_controller(w, tables, creature)
                {
                    continue;
                }
                let whole = placement::controller_of(w, tables, creature);
                let report = placement::Controller {
                    radius: whole.radius * traps::REPORT_CAPSULE_SCALE,
                    height: whole.height * traps::REPORT_CAPSULE_SCALE,
                    above: whole.above,
                };
                let feet = place.position.to_array();
                ground.box_overlaps_into(report, feet, 0.0, &placeable, &mut boxes);
                for &(owner, number) in &*boxes {
                    overlapping.insert((creature, owner, PlaceableShape::Own(number)));
                }
                ground.box_overlaps_into(report, feet, traps::TRIGGER_MARGIN, &mut twinned, &mut boxes);
                for &(owner, number) in &*boxes {
                    overlapping.insert((creature, owner, PlaceableShape::Twin(number)));
                }
            }
        });
    }
    state.finish_step(&mut pending.0);
}

#[derive(bevy::ecs::system::SystemParam)]
struct ReportShapes<'w, 's> {
    objects: Query<'w, 's, &'static Object>,
    places: Query<'w, 's, &'static Place>,
    models: Query<'w, 's, &'static ModelState>,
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
        &Object,
        (
            With<paragon_core::world::state::object_table::ObjectId>,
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
    let dirty = !changed_regions.is_empty()
        || !removed_aoes.is_empty()
        || !removed_triggers.is_empty()
        || changed_creatures.iter().any(|o| o.kind == ObjectType::Creature);
    if dirty {
        commands.queue(|world: &mut World| {
            paragon_core::game::combat::aoe::creatures_moved(rules::rules_mut(world));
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
        paragon_core::world::interact::use_order(f, object, user, action);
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
    paragon_core::world::objects::placeable::placeable_action(world, Some(&data), object, n)
}

#[cfg(test)]
mod tests {
    use super::*;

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
        }
    }
}
