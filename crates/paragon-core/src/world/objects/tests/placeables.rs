//! Placeable state as read by the calling object.

use super::{area_with, int, object, run};
use crate::math::Vec3;
use crate::scripting::commands::names::{GET_PLACEABLE_STATE, SET_PLACEABLE_STATE};
use crate::scripting::machine::Op;
use crate::scripting::value::Value;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// SETPLACEABLESTATE (0x0065EE60) resolves OBJECT_SELF to the script caller.
/// GETPLACEABLESTATE (0x0065F590) on the explicit door id observes the same change.
#[test]
fn a_placeables_script_can_change_its_own_state() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let door = world.add(ObjectType::Placeable, "door", "door", area, Vec3::ZERO);
    let observer = world.hero();
    let set = Op::Action {
        command: SET_PLACEABLE_STATE,
        args: 2,
    };
    let get = Op::Action {
        command: GET_PLACEABLE_STATE,
        args: 1,
    };
    let got = run(&mut world, door, vec![int(2), object(0), set, object(0), get.clone()]);
    assert_eq!(got, [Value::Int(2)]);
    assert_eq!(run(&mut world, observer, vec![object(door), get]), [Value::Int(2)]);
}
