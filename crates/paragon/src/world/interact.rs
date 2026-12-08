//! Using the world (issue #18): placeables used, triggers entered and left. A placeable is used
//! with E (the nearest within 2.5 m of the creature controlled, or of the camera with none): a use
//! order to it, as a click gives one, which walks it to the placeable and sends its script
//! EVENT_TYPE_USE (14) with it as creator (scripting/commands.rs, carry_out). A trigger is an outline
//! on the ground: a creature stepping inside sends the trigger's script EVENT_TYPE_ENTER (8),
//! stepping out EVENT_TYPE_EXIT (9), the creature the creator and target, as the scripts read them
//! (GetEventCreator in the .utt scripts); its height is not looked at.

use crate::scripting::rules;
use bevy::prelude::*;
use paragon_data::tables::Tables;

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
                cross_triggers.after(crate::scripting::world_pass::world_frame),
                trigger_report.after(crate::scripting::world_pass::world_frame),
            ),
        );
    }
}

/// What `trigger_report` keeps between frames.
#[derive(Default)]
struct ReportState {
    report: paragon_core::game::traps::TriggerReport,
    /// Whether a placeable_types row has a non-zero EnableCollisionEvent, by row.
    enabled: std::collections::HashMap<i32, bool>,
}

/// The physics scene's trigger report (`CPhysicsTriggerReport::OnTrigger` 0x007E96B0), both its branches from one
/// capsule: each creature of the controlled creature's area that has a controller, its capsule at
/// `REPORT_CAPSULE_SCALE` of the controller's radius and height about the same centre (the controller's kinematic
/// actor, the shape PhysX reports for), against each placeable's own boxes (the first branch: a trap on enter, a still
/// door's put-back on stay) and against the trigger twins of the placeables whose `placeable_types` row has a non-zero
/// EnableCollisionEvent (`CCPlaceable::AddToScene` 0x0074F7A0 makes them, `PhysicsActor::CreateTriggerShapes`
/// 0x00820120 with 0.2; the second branch: EVENT_TYPE_PLACEABLE_COLLISION, 77). Both under the mask last written over
/// the placeable's shapes (`Ground::box_overlaps`). The edges and the rules on them are paragon_core's
/// (`traps::TriggerReport`, `traps::on_trigger`).
///
/// The report is made on the frames the physics scene takes a substep (`PhysicsStep`, the scene's fixed 1/30 s step,
/// `PhysicsScene::Simulate` 0x0082CCC0), none while the world's clocks stand, the scene being paused then
/// (`SetWorldClocksStopped` 0x005D5540): an overlap test at the substep stands for PhysX's reports (INFERRED). The
/// events are delivered at the next drain, `AIMaster::Update` coming before the physics step in the world pass, so this
/// runs after the world's frame. Left: a placeable's spheres, capsules and meshes, which the first branch also meets,
/// and the vector the trap event carries (the placeable actor's velocity, zero for one not being moved: zero is given
/// always). Exclusive: the trap's events and the snap are rules over the whole world.
fn trigger_report(world: &mut World, mut state: Local<ReportState>) {
    use paragon_core::game::traps::{self, PlaceableShape};
    use paragon_core::world::placement;
    use paragon_core::world::state::object::ObjectType;
    if !rules::has_rules(world)
        || !world.contains_resource::<crate::world::level::Install>()
        || !world.contains_resource::<crate::movement::ground::Ground>()
    {
        return;
    }
    if world
        .get_resource::<crate::movement::ground::PhysicsStep>()
        .is_none_or(|step| step.substeps == 0)
    {
        return;
    }
    let w = rules::rules(world);
    let who = paragon_core::game::party::selection::controlled(w.party_state());
    let mut overlapping = std::collections::HashSet::new();
    if let Some(area) = w.place(who).map(|o| o.area) {
        let capsules: Vec<(u32, [f32; 3], placement::Controller)> =
            rules::rules_mut(world).with_installed_tables(|f| {
                let mut found = Vec::new();
                for id in f.game.world.ids() {
                    let Some(feet) = f
                        .game
                        .world
                        .get(id)
                        .filter(|o| o.kind == ObjectType::Creature)
                        .and(f.game.world.place(id))
                        .filter(|o| o.area == area)
                        .map(|o| o.position.to_array())
                    else {
                        continue;
                    };
                    if placement::has_controller(f.game.world, f.game.tables(), id) {
                        let whole = placement::controller_of(f.game.world, f.game.tables(), id);
                        found.push((id, feet, whole));
                    }
                }
                found
            });
        let ReportState { enabled, .. } = &mut *state;
        let enabled = std::cell::RefCell::new(enabled);
        let (install, ground) = (
            world.resource::<crate::world::level::Install>(),
            world.resource::<crate::movement::ground::Ground>(),
        );
        let w = rules::rules(world);
        let placeable = |owner: u32| w.get(owner).is_some_and(|o| o.kind == ObjectType::Placeable);
        let twinned = |owner: u32| {
            let Some(appearance) = w.model_state(owner).map(|m| m.appearance) else {
                return false;
            };
            *enabled.borrow_mut().entry(appearance).or_insert_with(|| {
                install
                    .0
                    .table_cell("placeable_types.gda", appearance, "EnableCollisionEvent")
                    .ok()
                    .and_then(|c| c.number())
                    .is_some_and(|n| n != 0.0)
            })
        };
        for (creature, feet, whole) in capsules {
            let report = placement::Controller {
                radius: whole.radius * traps::REPORT_CAPSULE_SCALE,
                height: whole.height * traps::REPORT_CAPSULE_SCALE,
                above: whole.above,
            };
            for (owner, number) in ground.box_overlaps(report, feet, 0.0, &placeable) {
                overlapping.insert((creature, owner, PlaceableShape::Own(number)));
            }
            for (owner, number) in ground.box_overlaps(report, feet, traps::TRIGGER_MARGIN, &twinned) {
                overlapping.insert((creature, owner, PlaceableShape::Twin(number)));
            }
        }
    }
    let reports = state.report.step(&overlapping);
    if !reports.entered.is_empty() || !reports.staying.is_empty() {
        rules::rules_mut(world).with_installed_tables(|f| traps::on_trigger(f.game.world, f.game.tables(), &reports));
    }
}

/// Each creature's crossings of the area's triggers and areas of effect, as ENTER and EXIT to each: the one record of
/// what a creature stands in and its diff (paragon_core's `creatures_moved`, the engine's 0x006AE100; DAOLib
/// dev/script_commands/aoe.md, "A creature walking in"), a trigger's test its outline (0x00799130, an even-odd crossing
/// count in x and y), the outlines the area's load gave the world (`World::trigger_outline`). Exclusive: the crossings'
/// events are rules over the whole world.
fn cross_triggers(world: &mut World) {
    if rules::has_rules(world) {
        paragon_core::game::combat::aoe::creatures_moved(rules::rules_mut(world));
    }
}

/// A placeable used by `user`: a use-object order, as a click gives it (what the user was doing
/// cleared), carried out by its walk to the placeable and EVENT_TYPE_USE to its script. The order's
/// action (the command's int 0, which GetPlaceableAction reads as the use begins) is the one the
/// placeable's state controller offers for its state (`placeable_action`).
#[cfg_attr(not(feature = "remote"), allow(dead_code))] // the remote control's use (remote.rs); a click goes through the core's rules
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

use paragon_core::world::interact::interactive;

/// A placeable's action `n` (0 the primary, 1 the secondary) in its present state: core's rule
/// (`paragon_core::world::objects::placeable::placeable_action`, `CCPlaceable::GetAction` 0x0074C720) over the
/// install's tables.
pub fn placeable_action_of(
    world: &paragon_core::world::World,
    install: &paragon_assets::Index,
    object: u32,
    n: usize,
) -> i32 {
    let data = crate::scripting::install_data::InstallData::new(install, None);
    paragon_core::world::objects::placeable::placeable_action(world, Some(&data), object, n)
}
