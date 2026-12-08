use super::{run, without_party};

use crate::game::party::tests_support::non_party_followers;
use crate::math::Vec3;
use crate::scripting::commands::names::REMOVE_NON_PARTY_FOLLOWER;
use crate::scripting::value::OBJECT_INVALID;
use crate::scripting::value::Value::{Int as I, Object as O};
use crate::test_support::call;
use crate::world::state::object::ObjectType;

/// RemoveNonPartyFollower (0x006613F3): one object popped, nothing pushed; the cell beneath stays. The pop failing
/// (0x006613FC: an empty stack, an int where the object is) is 0xFFFFFD81, an error; the list stays.
#[test]
fn remove_non_party_follower_0x006613e0_pops_one_object() {
    let (mut w, _, dogs) = non_party_followers(1);
    assert!(!run(&mut w, REMOVE_NON_PARTY_FOLLOWER, 1, &[]).ok());
    assert!(!run(&mut w, REMOVE_NON_PARTY_FOLLOWER, 1, &[I(dogs[0] as i32)]).ok());
    assert_eq!(w.party_state().membership.non_party(), dogs);
    let ran = run(&mut w, REMOVE_NON_PARTY_FOLLOWER, 1, &[O(dogs[0]), I(7)]);
    assert!(ran.ok(), "{:?}", ran.result);
    assert_eq!(ran.stack, [I(7)]);
    assert!(w.party_state().membership.non_party().is_empty());
}

/// 0x0066140B-0x00661412: with no party ForScript_RemoveNonPartyFollower is not called: the follower stays listed,
/// its LOD class and unavailable levels kept; the command answers 0.
#[test]
fn remove_non_party_follower_0x006613e0_removes_nothing_with_no_party() {
    use crate::rendering::model_lod_level::{LOD_CLASS_PARTY, forced_unavailable_levels};
    let (mut w, _, dogs) = non_party_followers(1);
    let dog = dogs[0];
    w.model_state_mut(dog).unwrap().unavailable_levels = forced_unavailable_levels(2);
    without_party(&mut w);
    let ran = run(&mut w, REMOVE_NON_PARTY_FOLLOWER, 1, &[O(dog)]);
    assert!(ran.ok(), "{:?}", ran.result);
    assert!(ran.stack.is_empty());
    assert_eq!(w.party_state().membership.non_party(), [dog]);
    let c = w.model_state(dog).unwrap();
    assert_eq!(c.lod_class, LOD_CLASS_PARTY);
    assert_eq!(c.unavailable_levels, forced_unavailable_levels(2));
}

/// 0x00631E19: a pool member, a placeable, OBJECT_INVALID and an id of nothing are not in the list: nothing
/// changes.
#[test]
fn remove_non_party_follower_0x006613e0_leaves_ids_not_listed() {
    let (mut w, hero, dogs) = non_party_followers(1);
    let thing = w.add(ObjectType::Placeable, "p", "", w.module(), Vec3::ZERO);
    let class = w.model_state(hero).unwrap().lod_class;
    for o in [hero, thing, OBJECT_INVALID, 9999] {
        assert!(call(&mut w, hero, REMOVE_NON_PARTY_FOLLOWER, &[O(o)]).is_empty(), "{o}");
        assert_eq!(w.party_state().membership.non_party(), dogs, "{o}");
    }
    assert_eq!(w.model_state(hero).unwrap().lod_class, class);
}
