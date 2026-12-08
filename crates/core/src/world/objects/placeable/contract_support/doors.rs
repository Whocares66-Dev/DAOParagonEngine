//! Door and chest state tables, a staged user, and their script commands.

use super::fixtures::words;
use super::scripting::{functions, run_command};
use crate::scripting::commands::Functions;
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::World;
use crate::world::game::{Data, PlaceableTransition};
use crate::world::state::object::ObjectType;

/// The game's placeable_interactions rows the tables below use.
pub(crate) const OPEN: i32 = 1;
pub(crate) const CLOSE: i32 = 2;
pub(crate) const UNLOCK: i32 = 3;
pub(crate) const DESTROY: i32 = 4;

/// A door's states, as a locked door's table has them: locked (offers Unlock), closed (Open), open (Close, the sight
/// clear), and a state that offers nothing (destroyed).
pub(crate) const LOCKED: i32 = 0;
pub(crate) const CLOSED: i32 = 1;
pub(crate) const OPENED: i32 = 2;
pub(crate) const DESTROYED: i32 = 3;
/// The open state the variation of Open leads to (a door swung the other way).
pub(crate) const OPENED_AWAY: i32 = 4;
pub(crate) const STATES: i32 = 5;

/// The appearances of the tables: a door; a chest (not a door) with the same states; a door whose type is removed when
/// dead.
pub(crate) const DOOR: i32 = 1;
pub(crate) const CHEST: i32 = 2;
pub(crate) const REMOVED_DOOR: i32 = 3;

/// The game's events, script.ldf's numbers.
pub(crate) const EVENT_USE: i32 = 14;
pub(crate) const EVENT_TRAP_TRIGGERED: i32 = 16;

/// The install's tables for these placeables: placeable_types' BaseType and RemoveWhenDead, the state table above
/// (Unlock leads to closed, Open to opened or, with the variation, opened away, Close to closed; Destroy offered by the
/// closed state as its second action), the transitions (closed to opened does not loop, opened to closed loops, the
/// rest none).
pub(crate) struct Doors;

/// [`Doors`]' one value.
pub(crate) const DOORS: Doors = Doors;

impl Data for Doors {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        match (table, column) {
            (93, "BaseType") => Some(i32::from(row == DOOR || row == REMOVED_DOOR)),
            (93, "RemoveWhenDead") => Some(i32::from(row == REMOVED_DOOR)),
            _ => None,
        }
    }
    fn m2da_string(&self, table: i32, column: &str, _: i32, _: &str) -> Option<String> {
        // Every animation row is named, so the type's tree decides whether a clip loops (`AnimBase::IsAnimationLooping`
        // 0x00A5E966).
        (table == 0 && column == "AnimName").then(|| "clip".to_owned())
    }
    fn placeable_state(&self, appearance: i32, state: i32) -> Option<[i32; 7]> {
        if ![DOOR, CHEST, REMOVED_DOOR].contains(&appearance) {
            return None;
        }
        Some(match state {
            LOCKED => [UNLOCK, CLOSED, CLOSED, 0, 0, 0, 1],
            CLOSED => [OPEN, OPENED, OPENED_AWAY, DESTROY, DESTROYED, DESTROYED, 1],
            OPENED | OPENED_AWAY => [CLOSE, CLOSED, CLOSED, 0, 0, 0, 0],
            DESTROYED => [0, 0, 0, 0, 0, 0, 0],
            _ => return None,
        })
    }
    fn placeable_state_count(&self, appearance: i32) -> Option<i32> {
        self.placeable_state(appearance, 0).map(|_| STATES)
    }
    fn placeable_transition(&self, appearance: i32, from: i32, to: i32) -> Option<PlaceableTransition> {
        self.placeable_state_count(appearance)?;
        let loops = match (from, to) {
            (CLOSED, OPENED) => false,
            (OPENED, CLOSED) => true,
            _ => return None,
        };
        Some(PlaceableTransition {
            animation: 1,
            tree_loops: Some(Some(loops)),
        })
    }
}

/// A placeable of `appearance` in `state` in an area, active and alive.
pub(crate) fn placeable(w: &mut World, area: u32, appearance: i32, state: i32) -> u32 {
    let p = w.add(ObjectType::Placeable, "p", "p", area, crate::math::Vec3::ZERO);
    w.model_state_mut(p).unwrap().appearance = appearance;
    words(w, p).durability.health = 1;
    w.placeable_mut(p).unwrap().load(state);
    p
}

/// A world with an area, a placeable of `appearance` in `state` in it and a living creature a metre along +y of it:
/// (world, placeable, user).
pub(crate) fn stage(appearance: i32, state: i32) -> (World, u32, u32) {
    let (mut w, area) = crate::test_support::world();
    let p = placeable(&mut w, area, appearance, state);
    let user = w.add(
        ObjectType::Creature,
        "user",
        "user",
        area,
        crate::math::Vec3::new(0.0, 1.0, 0.0),
    );
    w.set_dead_for_test(user, false);
    (w, p, user)
}

/// A call into the game with [`Doors`]' tables and no scripts.
pub(crate) fn doors(w: &mut World) -> Functions<'_> {
    functions(w, &DOORS, None)
}

/// Script command `command` run with [`Doors`]' tables by no caller; what it left on the stack.
pub(crate) fn call(w: &mut World, command: u16, args: &[Value]) -> Vec<Value> {
    run_command(&mut doors(w), OBJECT_INVALID, command, args)
}

/// What GetPlaceableState answers of `p`.
pub(crate) fn state(w: &mut World, p: u32) -> Value {
    use crate::scripting::commands::names::GET_PLACEABLE_STATE;
    call(w, GET_PLACEABLE_STATE, &[Value::Object(p)]).pop().unwrap()
}

/// What GetPlaceableAction answers of `p`.
pub(crate) fn action_in_use(w: &mut World, p: u32) -> Value {
    use crate::scripting::commands::names::GET_PLACEABLE_ACTION;
    call(w, GET_PLACEABLE_ACTION, &[Value::Object(p)]).pop().unwrap()
}

/// SetPlaceableState(p, s).
pub(crate) fn set_state(w: &mut World, p: u32, s: i32) {
    use crate::scripting::commands::names::SET_PLACEABLE_STATE;
    call(w, SET_PLACEABLE_STATE, &[Value::Object(p), Value::Int(s)]);
}

/// SetPlaceableActionResult(p, action, success, variation).
pub(crate) fn action_result(w: &mut World, p: u32, action: i32, success: bool, variation: bool) {
    use crate::scripting::commands::names::SET_PLACEABLE_ACTION_RESULT;
    let args = [
        Value::Object(p),
        Value::Int(action),
        Value::Int(i32::from(success)),
        Value::Int(i32::from(variation)),
    ];
    call(w, SET_PLACEABLE_ACTION_RESULT, &args);
}
