//! Using the world (issue #18): placeables used, triggers entered and left. A placeable is used
//! with E (the nearest within 2.5 m of the creature controlled, or of the camera with none): a use
//! order to it, as a click gives one, which walks it to the placeable and sends its script
//! EVENT_TYPE_USE (14) with it as creator (scripting/commands.rs, carry_out). A trigger is an outline
//! on the ground: a creature stepping inside sends the trigger's script EVENT_TYPE_ENTER (8),
//! stepping out EVENT_TYPE_EXIT (9), the creature the creator and target, as the scripts read them
//! (GetEventCreator in the .utt scripts); its height is not looked at.

use crate::scripting::ScriptWorld;
use bevy::prelude::*;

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
/// updated while it is).
fn placeable_collisions(
    install: Option<Res<crate::world::level::Install>>,
    ground: Option<Res<crate::movement::ground::Ground>>,
    mut script: ResMut<ScriptWorld>,
    mut state: Local<CollisionState>,
) {
    let (Some(install), Some(ground)) = (install, ground) else {
        return;
    };
    let paused = script.0.paused() || script.0.world_held();
    let who = paragon_core::game::party::selection::controlled(&script.0);
    let moving = script.0.moving.contains(&who);
    let mut overlapping = std::collections::HashSet::new();
    if !paused && let Some(feet) = script.0.get(who).map(|o| o.position) {
        let capsule = script.bypass_change_detection().0.with_installed_tables(|f| {
            paragon_core::world::placement::controller_of(f.game.world, f.game.tables(), who)
        });
        let CollisionState { enabled, .. } = &mut *state;
        let enabled = std::cell::RefCell::new(enabled);
        let world = &script.0;
        let wanted = |owner: u32| {
            let Some(o) = world.get(owner) else { return false };
            *enabled.borrow_mut().entry(o.appearance).or_insert_with(|| {
                install
                    .0
                    .table_cell("placeable_types.gda", o.appearance, "EnableCollisionEvent")
                    .ok()
                    .and_then(|c| c.number())
                    .is_some_and(|n| n != 0.0)
            })
        };
        overlapping = ground.trigger_overlaps(capsule, feet.to_array(), &wanted);
    }
    for placeable in state.tracker.step(paused, who, moving, &overlapping) {
        paragon_core::game::traps::raise_placeable_collision_event(&mut script.0, placeable, who);
    }
}

/// Each creature's crossings of the area's triggers and areas of effect, as ENTER and EXIT to each: the one record of
/// what a creature stands in and its diff (paragon_core's `creatures_moved`, the engine's 0x006AE100; DAOLib
/// dev/script_commands/aoe.md, "A creature walking in"), a trigger's test its outline (0x00799130, an even-odd crossing
/// count in x and y), the outlines the area's load gave the world (`World::triggers`).
fn cross_triggers(mut world: ResMut<ScriptWorld>) {
    paragon_core::game::combat::aoe::creatures_moved(&mut world.0);
}

/// A placeable used by `user`: a use-object order, as a click gives it (what the user was doing
/// cleared), carried out by its walk to the placeable and EVENT_TYPE_USE to its script. The order's
/// action (the command's int 0, which GetPlaceableAction reads as the use begins) is the one the
/// placeable's state controller offers for its state (`placeable_action`).
#[cfg_attr(not(feature = "remote"), allow(dead_code))] // the remote control's use (remote.rs); a click goes through the core's rules
pub fn use_object(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut crate::scripting::ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    object: u32,
    user: u32,
) {
    if !world.0.get(object).is_some_and(interactive) {
        info!(
            "not interactive: {}",
            world.0.get(object).map_or("?", |o| o.tag.as_str())
        );
        return;
    }
    let action = placeable_action_of(&world.0, install, object, 0);
    crate::input::controls::order_functions(world, install, cache, talks, |f| {
        paragon_core::world::interact::use_order(f, object, user, action)
    });
    info!("use order: {}", world.0.get(object).map_or("?", |o| o.tag.as_str()));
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
