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

/// The area's triggers: each object and its outline on the ground, in the game's x and y.
#[derive(Resource, Default)]
pub struct Triggers(pub Vec<(u32, Vec<Vec2>)>);

pub struct InteractPlugin;

impl Plugin for InteractPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Triggers>().add_systems(
            Update,
            (
                cross_triggers,
                placeable_collisions.after(crate::scripting::run_scripts),
            ),
        );
    }
}

/// What `placeable_collisions` keeps between frames.
#[derive(Default)]
struct CollisionState {
    tracker: paragon_script::traps::PlaceableCollisions,
    /// Whether a placeable_types row has a non-zero EnableCollisionEvent, by row.
    enabled: std::collections::HashMap<i32, bool>,
}

/// EVENT_TYPE_PLACEABLE_COLLISION (77): the controlled creature, moving, entering a trigger box of a placeable whose
/// `placeable_types` row has a non-zero EnableCollisionEvent (`CCPlaceable::AddToScene` 0x0074F7A0 makes the boxes'
/// trigger twins, `PhysicsActor::CreateTriggerShapes` 0x00820120 with 0.2; `CPhysicsTriggerReport::OnTrigger` 0x007E96B0
/// -> `RaisePlaceableCollisionEvent` 0x0074DAA0). A per-frame overlap test of the creature's capsule with each box stands
/// for PhysX's trigger reports (INFERRED), and the rule on the overlaps is `paragon_script::traps::PlaceableCollisions`'.
/// The event is delivered at the next drain, `AIMaster::Update` coming before the physics step in the world pass, so this
/// runs after `run_scripts`. The creature's movement state is `World::moving` (the host keeps it as the walkers move).
/// Unpaused is the game's clock running and the world not held by a cutscene (INFERRED for the cutscene: no creature is
/// updated while it is).
fn placeable_collisions(
    time: Res<Time<Virtual>>,
    install: Option<Res<crate::world::level::Install>>,
    ground: Option<Res<crate::movement::ground::Ground>>,
    mut script: ResMut<ScriptWorld>,
    mut state: Local<CollisionState>,
) {
    let (Some(install), Some(ground)) = (install, ground) else {
        return;
    };
    let paused = time.is_paused() || script.0.world_held();
    let who = paragon_script::controlled(&script.0);
    let moving = script.0.moving.contains(&who);
    let mut overlapping = std::collections::HashSet::new();
    if !paused && let Some(feet) = script.0.get(who).map(|o| o.position) {
        let capsule = paragon_script::Functions::new(&mut script.bypass_change_detection().0).controller_of(who);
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
        overlapping = ground.trigger_overlaps(capsule, feet, &wanted);
    }
    for placeable in state.tracker.step(paused, who, moving, &overlapping) {
        paragon_script::traps::raise_collision(&mut script.0, placeable, who);
    }
}

/// Whether a point is inside an outline (the crossing rule).
fn inside(p: Vec2, outline: &[Vec2]) -> bool {
    let mut odd = false;
    let n = outline.len();
    for i in 0..n {
        let (a, b) = (outline[i], outline[(i + n - 1) % n]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            odd = !odd;
        }
    }
    odd
}

/// Each creature's crossings of the area's triggers and areas of effect, as ENTER and EXIT to each: the one record of
/// what a creature stands in and its diff (paragon_script's `creatures_moved`, the engine's 0x006AE100; DAOLib
/// dev/script_commands/aoe.md, "A creature walking in"), a trigger's test its outline here (0x00799130, an even-odd
/// crossing count in x and y).
fn cross_triggers(triggers: Res<Triggers>, mut world: ResMut<ScriptWorld>) {
    let ids: Vec<u32> = triggers.0.iter().map(|t| t.0).collect();
    let holds = |trigger: u32, at: [f32; 3]| {
        triggers
            .0
            .iter()
            .find(|t| t.0 == trigger)
            .is_some_and(|(_, outline)| inside(Vec2::new(at[0], at[1]), outline))
    };
    paragon_script::creatures_moved(&mut world.0, &ids, &holds);
}

/// A placeable used by `user`: a use-object order, as a click gives it (what the user was doing
/// cleared), carried out by its walk to the placeable and EVENT_TYPE_USE to its script. The order's
/// action (the command's int 0, which GetPlaceableAction reads as the use begins) is the one the
/// placeable's state controller offers for its state (`placeable_action`).
pub fn use_object(world: &mut ScriptWorld, install: &daolib_sys::Index, object: u32, user: u32) {
    if !world.0.get(object).is_some_and(interactive) {
        info!(
            "not interactive: {}",
            world.0.get(object).map_or("?", |o| o.tag.as_str())
        );
        return;
    }
    let action = world
        .0
        .get(object)
        .and_then(|o| placeable_action(install, &o.resref, o.state.get("placeable_state").copied().unwrap_or(0)))
        .unwrap_or(0);
    // The order runs EVENT_TYPE_PLACEABLE_ONCLICK (78) at once on the user's own script (lib-agent-2's
    // reading of Orders::UseObject), the event's target the placeable and its creator the user:
    // player_core passes it on to its target (SignalEvent(GetEventTarget(ev), ev)).
    let mut click = paragon_script::EventData::new(78);
    click.target = object;
    click.creator = user;
    click.objects = vec![object];
    let at = world.0.now;
    world.0.queue_to(
        user,
        paragon_script::Queued {
            at,
            event: click,
            script: None,
        },
    );
    world.0.clear_all_commands(user);
    world.0.add_command(
        user,
        paragon_script::CommandData {
            kind: paragon_script::USE_OBJECT,
            ints: vec![action],
            objects: vec![object],
            ..paragon_script::CommandData::default()
        },
    );
    info!("use order: {}", world.0.get(object).map_or("?", |o| o.tag.as_str()));
}

/// Whether an object can be used or selected: SetObjectInteractive (676) off makes it neither, as
/// a placeable's state with no actions does (a door's Dead row), but leaves it drawn (lib-agent-2,
/// SetPlaceableState at 0x0074F9D0).
fn interactive(o: &paragon_script::Object) -> bool {
    o.state.get("interactive").copied().unwrap_or(1) != 0
}

/// A placeable's use action in a state, by its template (sf-objects; see `use_object`).
fn placeable_action(install: &daolib_sys::Index, resref: &str, state: i32) -> Option<i32> {
    placeable_action_n(install, resref, state, 0)
}

/// A placeable's action `n` (0 the primary, 1 the secondary) in its present state: `CCPlaceable` slot 0x100
/// (0x0074C720), its state controller's row (+0x654, the state +0x658) through 0x00A3BAE0, Action0 or Action1. An
/// Action1 of 4 (Destroy) is 0 when the byte +0x2C4 is set; INFERRED (#169): +0x2C4 not read, taken as clear.
pub fn placeable_action_of(install: &daolib_sys::Index, o: &paragon_script::Object, n: u8) -> i32 {
    let state = o.state.get(paragon_script::PLACEABLE_STATE).copied().unwrap_or(0);
    placeable_action_n(install, &o.resref, state, n).unwrap_or(0)
}

fn placeable_action_n(install: &daolib_sys::Index, resref: &str, state: i32, n: u8) -> Option<i32> {
    let appearance = crate::world::area::placeable_appearance(install, resref)?;
    let controller = install
        .table_cell("placeable_types.gda", appearance, "StateController")
        .ok()?
        .text()?
        .to_ascii_lowercase();
    install
        .table_number(&format!("{controller}.gda"), state, &format!("Action{n}"))
        .ok()
        .map(|a| a as i32)
}
