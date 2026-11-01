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
        app.init_resource::<Triggers>().add_systems(Update, cross_triggers);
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
