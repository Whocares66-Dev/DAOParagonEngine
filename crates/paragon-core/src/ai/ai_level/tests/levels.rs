use super::{ObjectType, Vec3, World, all_lists, unlevelled};
use crate::ai::ai_level::{
    MAX_AI_LEVEL, ai_level, clear_ai_level, for_script_set_ai_level, set_ai_level, store_ai_level, update_ai_level,
    updated,
};
use crate::scripting::value::OBJECT_INVALID;

/// `CCObject::SetAILevel` 0x00699FC0 moves no list: `AIMaster::SetAILevel` (0x0064B400, slot 0x150 at 0x0064B467)
/// and `ClearAILevel` (0x0064B240, slot 0x150 at 0x0064B277) move the lists and store through it, the level held
/// and the list agreeing after each; the instance read's lone call (0x0069B18B) stores the level and appends to no
/// list.
#[test]
fn set_ai_level_0x00699fc0_the_store_itself_moves_no_list() {
    let mut w = World::default();
    let c = unlevelled(&mut w, 1)[0];
    for_script_set_ai_level(&mut w, c, 1);
    assert_eq!((ai_level(&w, c), w.slice().list(1)), (1, &[c][..]));
    for_script_set_ai_level(&mut w, c, 2);
    assert_eq!(ai_level(&w, c), 2);
    assert!(w.slice().list(1).is_empty());
    assert_eq!(w.slice().list(2), &[c]);
    for_script_set_ai_level(&mut w, c, -1);
    assert_eq!(ai_level(&w, c), -1);
    assert!(w.slice().list(2).is_empty());
    let read = crate::world::area::InstanceReactions {
        ai_level: Some(3),
        ..Default::default()
    };
    w.read_instance_reactions(c, &read);
    assert_eq!(ai_level(&w, c), 3);
    assert!(w.slice().list(3).is_empty(), "the store appends to no list");
}

/// The stored level (+0x2B0) has three writers: `CCObject`'s constructor (-1, 0x00699B0A), its copy (0x00751A3F)
/// and `CCObject::SetAILevel` (0x00699FC4), the body of slot +0x150, which `AIMaster::SetAILevel` (0x0064B467),
/// `ClearAILevel` (0x0064B27B) and `CCObject::ReadFields` (0x0069AAD0, the call at 0x0069B18B) call. The read
/// stores the instance's AILevel alone and sets the lock (+0x2B4, 0x0069B18D); what follows in the load,
/// `CCCreature::RestoreState` (0x006A8AC0) and the creature's placing, runs `UpdateAILevel`, whose
/// `ForScript_SetAILevel` (0x0064B480) returns at the lock, as a script's SetAILevel with a level does: the object
/// holds its level on no list while the lock stands.
#[test]
fn read_fields_0x0069aad0_leaves_a_locked_level_on_no_list() {
    let mut w = World::default();
    let c = unlevelled(&mut w, 1)[0];
    let read = crate::world::area::InstanceReactions {
        ai_level: Some(3),
        ..Default::default()
    };
    w.read_instance_reactions(c, &read);
    update_ai_level(&mut w, c);
    set_ai_level(&mut w, c, 2);
    assert_eq!(ai_level(&w, c), 3);
    assert!((0..5).all(|level| !w.slice().list(level).contains(&c)));
}

/// `AIMaster::ClearAILevel` (0x0064B240): an object at a level of 0..=4 is erased from that level's list
/// (`LevelList::Remove` 0x0064B210, CALL at 0x0064B263), the others on it keeping their order; it then stores -1
/// through slot 0x150 (CALL at 0x0064B27B): the object is no longer updated.
#[test]
fn clear_ai_level_0x0064b240_erases_the_object_from_its_list_in_order_and_leaves_it_at_minus_1() {
    let mut w = World::default();
    let ids = unlevelled(&mut w, 3);
    for &id in &ids {
        store_ai_level(&mut w, id, 2);
    }
    assert_eq!(w.slice().list(2), ids.as_slice());
    assert!(updated(&w, ids[1]));
    clear_ai_level(&mut w, ids[1]);
    assert_eq!(w.slice().list(2), &[ids[0], ids[2]]);
    assert!((0..5).all(|l| !w.slice().list(l).contains(&ids[1])));
    assert_eq!(ai_level(&w, ids[1]), -1);
    assert!(!updated(&w, ids[1]));
}

/// `LevelList::Remove` (0x0064B210) answers 1 whether or not the id was listed (MOV EAX,1 at 0x0064B22D), so
/// `ClearAILevel` (0x0064B240) stores -1 (the `JNZ` at 0x0064B26D never taken) for an object holding a level its
/// list does not have.
#[test]
fn clear_ai_level_0x0064b240_stores_minus_1_though_the_list_lacks_the_object() {
    let mut w = World::default();
    let ids = unlevelled(&mut w, 1);
    w.activity_mut(ids[0]).unwrap().ai_level.level = 1;
    assert!(w.slice().list(1).is_empty(), "held but not listed");
    clear_ai_level(&mut w, ids[0]);
    assert_eq!(ai_level(&w, ids[0]), -1);
}

/// `AIMaster::ClearAILevel` (0x0064B240) of an object holding a level outside 0..=4 (`CMP ESI, 4; JA` at
/// 0x0064B24D, unsigned, -1 included) returns 0 untouched: its level and every list stay as they were.
#[test]
fn clear_ai_level_0x0064b240_a_level_outside_0_to_4_changes_nothing() {
    let mut w = World::default();
    let ids = unlevelled(&mut w, 2);
    store_ai_level(&mut w, ids[1], 2);
    let before = all_lists(&w);
    clear_ai_level(&mut w, ids[0]);
    assert_eq!(ai_level(&w, ids[0]), -1);
    assert_eq!(all_lists(&w), before);
    w.activity_mut(ids[0]).unwrap().ai_level.level = MAX_AI_LEVEL + 1;
    clear_ai_level(&mut w, ids[0]);
    assert_eq!(ai_level(&w, ids[0]), MAX_AI_LEVEL + 1);
    assert_eq!(all_lists(&w), before);
}

/// A placeable, a trigger and an area of effect hold level 0 from their making (`SetAILevel(this, 0)` in
/// `CCPlaceable::InitFields` at 0x0074EF7A, 0x0079B20B and 0x007E6085), so `AIMaster::ClearAILevel` (0x0064B240),
/// alone or as ForScript_SetAILevel's -1 (0x0064B4A1: -1 is not the level held), takes each off list 0 and leaves
/// it at -1, where a later frame does not list it again.
#[test]
fn clear_ai_level_0x0064b240_takes_a_new_placeable_trigger_and_area_of_effect_off_level_0() {
    for by_script in [false, true] {
        let (mut w, here) = crate::test_support::world();
        let made: Vec<u32> = [ObjectType::Placeable, ObjectType::Trigger, ObjectType::AreaOfEffect]
            .into_iter()
            .map(|kind| w.add(kind, "o", "", here, Vec3::ZERO))
            .collect();
        crate::ai::ai_slice::begin_frame(&mut w, false, true);
        for &o in &made {
            assert_eq!(ai_level(&w, o), 0, "{o}");
            assert!(w.slice().list(0).contains(&o), "{o} made at level 0");
            if by_script {
                for_script_set_ai_level(&mut w, o, -1);
            } else {
                clear_ai_level(&mut w, o);
            }
            assert_eq!(ai_level(&w, o), -1, "{o}");
            assert!(!w.slice().list(0).contains(&o), "{o}");
        }
        crate::ai::ai_slice::begin_frame(&mut w, false, true);
        assert!(made.iter().all(|o| !w.slice().list(0).contains(o)));
    }
}

/// `AIMaster::SetAILevel` (0x0064B400) clears the level held before it lists the new one (CALL at 0x0064B420),
/// reading the same +0x2B0: a new placeable moved to level 2 leaves list 0, on which it was made.
#[test]
fn clear_ai_level_0x0064b240_set_ai_level_moves_a_new_placeable_off_level_0() {
    let (mut w, here) = crate::test_support::world();
    let p = w.add(ObjectType::Placeable, "p", "", here, Vec3::ZERO);
    crate::ai::ai_slice::begin_frame(&mut w, false, true);
    assert!(w.slice().list(0).contains(&p), "made at level 0");
    store_ai_level(&mut w, p, 2);
    assert!(!w.slice().list(0).contains(&p));
    assert_eq!(w.slice().list(2), &[p]);
    assert_eq!(ai_level(&w, p), 2);
}

/// `AIMaster::SetAILevel` (0x0064B400): `CMP EDI, 4; JA` at 0x0064B40C is unsigned, so a level above 4 and -1 alike
/// return 0 before anything is touched: the object keeps its level and its place, no list changes. A null object
/// (`TEST ESI, ESI; JZ` at 0x0064B414) returns 0 too.
#[test]
fn set_ai_level_0x0064b400_a_level_past_4_or_minus_1_or_no_object_changes_nothing() {
    let mut w = World::default();
    let ids = unlevelled(&mut w, 2);
    let (a, b) = (ids[0], ids[1]);
    store_ai_level(&mut w, a, 2);
    store_ai_level(&mut w, b, 2);
    let before = all_lists(&w);
    for level in [MAX_AI_LEVEL + 1, -1] {
        store_ai_level(&mut w, a, level);
        assert_eq!(ai_level(&w, a), 2);
        assert_eq!(all_lists(&w), before);
    }
    store_ai_level(&mut w, OBJECT_INVALID, 1);
    assert_eq!(all_lists(&w), before);
}

/// An object holding a level of 0..=4 is cleared from it first (`ClearAILevel`, CALL at 0x0064B420): it is listed
/// at the new level only, the rest of the old list keeping their order. It is appended to the end of the new
/// level's list (`AddUnique` 0x0064B451, a `push_back`), after those there in their order, and the level is stored
/// on it (slot 0x150, CALL at 0x0064B467).
#[test]
fn set_ai_level_0x0064b400_moves_the_object_to_the_end_of_the_new_list() {
    let mut w = World::default();
    let ids = unlevelled(&mut w, 3);
    let (a, b, c) = (ids[0], ids[1], ids[2]);
    for id in [a, b, c] {
        store_ai_level(&mut w, id, 1);
    }
    store_ai_level(&mut w, b, 3);
    assert_eq!(w.slice().list(1), &[a, c]);
    assert_eq!(w.slice().list(3), &[b]);
    assert_eq!(ai_level(&w, b), 3);
    store_ai_level(&mut w, a, 3);
    assert_eq!(w.slice().list(3), &[b, a]);
    assert_eq!(ai_level(&w, a), 3);
}

/// The only test of +0x2B0 is against -1 (0x0064B416): set to the level it holds, the object is cleared
/// (0x0064B420) and appended again (0x0064B451), so it goes to the end of its own list.
#[test]
fn set_ai_level_0x0064b400_the_level_held_set_again_goes_to_the_end() {
    let mut w = World::default();
    let ids = unlevelled(&mut w, 3);
    let (a, b, c) = (ids[0], ids[1], ids[2]);
    for id in [a, b, c] {
        store_ai_level(&mut w, id, 2);
    }
    store_ai_level(&mut w, a, 2);
    assert_eq!(w.slice().list(2), &[b, c, a]);
    assert_eq!(ai_level(&w, a), 2);
}
