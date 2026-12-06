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
        app.add_systems(
            Update,
            (
                // The crossings of the frame's moves (`UpdateTriggerSet` 0x006AE100, from each `OnPositionChanged`).
                cross_triggers.after(crate::scripting::world_pass::world_frame),
                placeable_collisions.after(crate::scripting::world_pass::world_frame),
                controller_triggers.after(placeable_collisions),
            ),
        );
    }
}

/// What `placeable_collisions` keeps between frames.
#[derive(Default)]
struct CollisionState {
    tracker: paragon_core::game::traps::PlaceableCollisions,
    /// Whether a placeable_types row has a non-zero EnableCollisionEvent, by row.
    enabled: std::collections::HashMap<i32, bool>,
}

/// EVENT_TYPE_PLACEABLE_COLLISION (77): the controlled creature, moving, entering a trigger box of a placeable whose
/// `placeable_types` row has a non-zero EnableCollisionEvent (`CCPlaceable::AddToScene` 0x0074F7A0 makes the boxes'
/// trigger twins, `PhysicsActor::CreateTriggerShapes` 0x00820120 with 0.2; `CPhysicsTriggerReport::OnTrigger` 0x007E96B0
/// -> `RaisePlaceableCollisionEvent` 0x0074DAA0). A per-frame overlap test of the creature's capsule with each box stands
/// for PhysX's trigger reports (INFERRED), and the rule on the overlaps is `paragon_core::game::traps::PlaceableCollisions`'.
/// The event is delivered at the next drain, `AIMaster::Update` coming before the physics step in the world pass, so this
/// runs after the world's frame. The creature's movement state is `World::moving` (the host keeps it as the walkers move).
/// Unpaused is the game not paused and the world not held by a cutscene (INFERRED for the cutscene: no creature is
/// updated while it is). Exclusive: the collision's event is a rule over the whole world.
fn placeable_collisions(world: &mut World, mut state: Local<CollisionState>) {
    if !rules::has_rules(world)
        || !world.contains_resource::<crate::world::level::Install>()
        || !world.contains_resource::<crate::movement::ground::Ground>()
    {
        return;
    }
    let w = rules::rules(world);
    let paused = w.paused() || w.world_held();
    let who = paragon_core::game::party::selection::controlled(w.party_state());
    let moving = w.moving(who);
    let mut overlapping = std::collections::HashSet::new();
    if !paused && let Some(feet) = w.place(who).map(|o| o.position) {
        let capsule = rules::rules_mut(world).with_installed_tables(|f| {
            paragon_core::world::placement::controller_of(f.game.world, f.game.tables(), who)
        });
        let CollisionState { enabled, .. } = &mut *state;
        let enabled = std::cell::RefCell::new(enabled);
        let (install, ground) = (
            world.resource::<crate::world::level::Install>(),
            world.resource::<crate::movement::ground::Ground>(),
        );
        let w = rules::rules(world);
        let wanted = |owner: u32| {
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
        overlapping = ground.box_overlaps(
            capsule,
            feet.to_array(),
            paragon_core::game::traps::TRIGGER_MARGIN,
            &wanted,
        );
    }
    for placeable in state.tracker.step(paused, who, moving, &overlapping) {
        paragon_core::game::traps::raise_placeable_collision_event(rules::rules_mut(world), placeable, who);
    }
}

/// The trigger report's controller half (`CPhysicsTriggerReport::OnTrigger` 0x007E96B0, its first branch): each
/// creature's controller capsule against the placeables' own shapes. On enter the placeable's trap is triggered
/// (EVENT_TYPE_TRAP_TRIGGERED, 16, the creature its object 0: `RaiseTrapTriggeredEvent` 0x0074F900); while it stays in
/// a door that is not moving the creature is put back through its snap (`OnPositionChanged(position, 1)`). The rules
/// and the edges are paragon_core's (`traps::controller_entered`, `controller_stays`, `ControllerTriggers`).
///
/// The overlaps are measured here, a per-frame test standing for PhysX's reports (INFERRED, as `placeable_collisions`'
/// is): every creature of the controlled creature's area that has a controller, its capsule at
/// `REPORT_CAPSULE_SCALE` of the controller's radius and height about the same centre (the controller's kinematic
/// actor, the shape PhysX reports for), against each box of each placeable's `.phy` whose own groups mask has
/// `PLACEABLE_MASK`. Left: a placeable's spheres, capsules and meshes, which the per-prop query does not answer (the
/// engine's report covers every shape), and the vector the event carries (the placeable actor's velocity, zero for
/// one not being moved: zero is given always). Exclusive: the trap's events and the snap are rules over the whole world.
fn controller_triggers(world: &mut World, mut tracker: Local<paragon_core::game::traps::ControllerTriggers>) {
    use paragon_core::game::traps;
    use paragon_core::world::placement;
    use paragon_core::world::state::object::ObjectType;
    if !rules::has_rules(world) || !world.contains_resource::<crate::movement::ground::Ground>() {
        return;
    }
    let w = rules::rules(world);
    let paused = w.paused() || w.world_held();
    let mut overlapping = std::collections::HashSet::new();
    let who = paragon_core::game::party::selection::controlled(w.party_state());
    if !paused && let Some(area) = w.place(who).map(|o| o.area) {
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
        let ground = world.resource::<crate::movement::ground::Ground>();
        let w = rules::rules(world);
        let wanted = |owner: u32| w.get(owner).is_some_and(|o| o.kind == ObjectType::Placeable);
        for (creature, feet, whole) in capsules {
            let report = placement::Controller {
                radius: whole.radius * traps::REPORT_CAPSULE_SCALE,
                height: whole.height * traps::REPORT_CAPSULE_SCALE,
                above: whole.above,
            };
            for (placeable, shape) in ground.box_overlaps(report, feet, 0.0, &wanted) {
                overlapping.insert((creature, placeable, shape));
            }
        }
    }
    let reports = tracker.step(paused, &overlapping);
    for (creature, placeable) in reports.entered {
        traps::controller_entered(
            rules::rules_mut(world),
            creature,
            placeable,
            paragon_core::math::Vec3::ZERO,
        );
    }
    if !reports.staying.is_empty() {
        rules::rules_mut(world).with_installed_tables(|f| {
            for (creature, placeable) in reports.staying {
                traps::controller_stays(f.game.world, f.game.tables(), creature, placeable);
            }
        });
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
    install: &daolib_sys::Index,
    cache: &mut crate::scripting::ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    object: u32,
    user: u32,
) {
    if !world.standing(object).is_some_and(interactive) {
        info!("not interactive: {}", world.get(object).map_or("?", |o| o.tag.as_str()));
        return;
    }
    let action = placeable_action_of(world, install, object, 0);
    crate::input::controls::order_functions(world, install, cache, talks, |f| {
        paragon_core::world::interact::use_order(f, object, user, action)
    });
    info!("use order: {}", world.get(object).map_or("?", |o| o.tag.as_str()));
}

use paragon_core::world::interact::interactive;

/// A placeable's action `n` (0 the primary, 1 the secondary) in its present state: core's rule
/// (`paragon_core::world::objects::placeable::placeable_action`, `CCPlaceable::GetAction` 0x0074C720) over the install's tables.
pub fn placeable_action_of(
    world: &paragon_core::world::World,
    install: &daolib_sys::Index,
    object: u32,
    n: usize,
) -> i32 {
    let data = crate::scripting::install_data::InstallData::new(install, None);
    paragon_core::world::objects::placeable::placeable_action(world, Some(&data), object, n)
}
