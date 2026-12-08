use super::{ObjectType, Vec3, World, hero_area, unlevelled};
use crate::ai::ai_level::{ai_level, for_script_set_ai_level, update_ai_level};
use crate::scripting::commands::names::SET_AI_LEVEL;
use crate::scripting::value::{OBJECT_INVALID, Value::Int as I, Value::Object as O};
use crate::test_support::call;

/// `JNZ` at 0x0064B48B: with the lock set, no level asked changes the one held or its list.
#[test]
fn for_script_set_ai_level_0x0064b480_the_lock_holds_every_level() {
    let mut w = World::default();
    let c = unlevelled(&mut w, 1)[0];
    for_script_set_ai_level(&mut w, c, 2);
    w.activity_mut(c).unwrap().ai_level.lock = true;
    for level in [0, 3, 4, -1] {
        for_script_set_ai_level(&mut w, c, level);
        assert_eq!(ai_level(&w, c), 2, "{level}");
        assert_eq!(w.slice().list(2), &[c], "{level}");
    }
}

/// `JNZ` at 0x0064B497: the level held asked again returns before `AIMaster::SetAILevel`, so the object keeps its
/// place in its list (SetAILevel itself would put it at the end).
#[test]
fn for_script_set_ai_level_0x0064b480_the_level_held_keeps_its_place() {
    let mut w = World::default();
    let ids = unlevelled(&mut w, 2);
    let (a, b) = (ids[0], ids[1]);
    for_script_set_ai_level(&mut w, a, 2);
    for_script_set_ai_level(&mut w, b, 2);
    assert_eq!(w.slice().list(2), &[a, b]);
    for_script_set_ai_level(&mut w, a, 2);
    assert_eq!(w.slice().list(2), &[a, b]);
    assert_eq!(ai_level(&w, a), 2);
}

/// The level held is +0x2B0, 0 for a placeable from its making (0x0074EF7A): 0 asked of a new one is the level
/// held, and its place on list 0 is kept.
#[test]
fn for_script_set_ai_level_0x0064b480_a_new_placeable_already_holds_0() {
    let (mut w, here) = crate::test_support::world();
    let p = w.add(ObjectType::Placeable, "p", "", here, Vec3::ZERO);
    let q = w.add(ObjectType::Placeable, "q", "", here, Vec3::ZERO);
    crate::ai::ai_slice::begin_frame(&mut w, 16.0, false);
    let before = w.slice().list(0).to_vec();
    assert!(before.contains(&p) && before.contains(&q));
    for_script_set_ai_level(&mut w, p, 0);
    assert_eq!(w.slice().list(0), before.as_slice());
    assert_eq!(ai_level(&w, p), 0);
}

/// 0x0064B4A1, ClearAILevel (CALL 0x0064B4A7): -1 takes the object off its list and leaves it at -1.
#[test]
fn for_script_set_ai_level_0x0064b480_minus_1_clears_the_level() {
    let mut w = World::default();
    let ids = unlevelled(&mut w, 2);
    let (a, b) = (ids[0], ids[1]);
    for_script_set_ai_level(&mut w, a, 3);
    for_script_set_ai_level(&mut w, b, 3);
    for_script_set_ai_level(&mut w, a, -1);
    assert_eq!(ai_level(&w, a), -1);
    assert_eq!(w.slice().list(3), &[b]);
}

/// `JMP 0x0064B400`: a new level of 0..=4 is stored, the object leaving its old list for the end of the new one.
#[test]
fn for_script_set_ai_level_0x0064b480_a_new_level_moves_to_the_end_of_its_list() {
    let mut w = World::default();
    let ids = unlevelled(&mut w, 2);
    let (a, b) = (ids[0], ids[1]);
    // The two alone, in their list's order (the controlled hero holds 4 too).
    let ours = |w: &World, level: usize| {
        w.slice()
            .list(level)
            .iter()
            .copied()
            .filter(|o| [a, b].contains(o))
            .collect::<Vec<_>>()
    };
    for_script_set_ai_level(&mut w, a, 1);
    for_script_set_ai_level(&mut w, b, 4);
    for_script_set_ai_level(&mut w, a, 4);
    assert_eq!(ai_level(&w, a), 4);
    assert!(ours(&w, 1).is_empty());
    assert_eq!(ours(&w, 4), [b, a]);
    assert_eq!(w.slice().list(4).last(), Some(&a), "at the end of the list");
    for_script_set_ai_level(&mut w, a, 0);
    assert_eq!(ours(&w, 0), [a]);
    assert_eq!(ours(&w, 4), [b]);
}

/// `CMP EDX, 4; JA` at 0x0064B4AF is unsigned: past 4, and a negative other than -1, change nothing.
#[test]
fn for_script_set_ai_level_0x0064b480_past_4_or_another_negative_changes_nothing() {
    let mut w = World::default();
    let c = unlevelled(&mut w, 1)[0];
    for_script_set_ai_level(&mut w, c, 3);
    for level in [5, 100, -2, i32::MIN, i32::MAX] {
        for_script_set_ai_level(&mut w, c, level);
        assert_eq!(ai_level(&w, c), 3, "{level}");
        assert_eq!(w.slice().list(3), &[c], "{level}");
    }
}

/// The lock is not the function's: it leaves it unset. The script command SetAILevel (0x00659E40) sets it after the
/// call whatever the call did, so a level past 4 pins the one held, and -1 unsets it.
#[test]
fn for_script_set_ai_level_0x0064b480_leaves_the_lock_to_the_script_command() {
    let mut w = World::default();
    let hero = w.hero();
    let c = unlevelled(&mut w, 1)[0];
    for_script_set_ai_level(&mut w, c, 2);
    assert!(!w.activity(c).unwrap().ai_level.lock);
    call(&mut w, hero, SET_AI_LEVEL, &[O(c), I(7)]);
    assert!(w.activity(c).unwrap().ai_level.lock);
    assert_eq!(ai_level(&w, c), 2);
    call(&mut w, hero, SET_AI_LEVEL, &[O(c), I(3)]);
    assert_eq!(ai_level(&w, c), 2, "pinned");
    call(&mut w, hero, SET_AI_LEVEL, &[O(c), I(-1)]);
    assert!(!w.activity(c).unwrap().ai_level.lock);
}

/// SETAILEVEL (0x00659E40) with -1: the lock cleared (0x00659E9E) and the object's own UpdateAILevel run (slot
/// 0x154 at 0x00659EA8). A pinned creature in the hero's area takes the level 1 the engine chooses; a pinned
/// placeable runs `CCPlaceable::UpdateAILevel` 0x0074D840 and takes the 1 a placeable in the controlled creature's
/// area is given; an item, whose slot 0x154 is `Stub::NoOp` (0x005BDCF0), is only unlocked and keeps its level.
#[test]
fn setailevel_0x00659e40_minus_1_unlocks_and_lets_the_object_choose() {
    struct Case {
        name: &'static str,
        kind: ObjectType,
        pinned: i32,
        after: i32,
    }
    let cases = [
        Case {
            name: "a creature chooses",
            kind: ObjectType::Creature,
            pinned: 4,
            after: 1,
        },
        Case {
            name: "a placeable chooses",
            kind: ObjectType::Placeable,
            pinned: 3,
            after: 1,
        },
        Case {
            name: "another class only unlocks",
            kind: ObjectType::Item,
            pinned: 2,
            after: 2,
        },
    ];
    for case in cases {
        let mut w = World::default();
        let hero = w.hero();
        let here = hero_area(&w);
        let o = w.add(case.kind, "o", "", here, Vec3::ZERO);
        if let Some(h) = w.placeable_mut(o) {
            h.durability.health = 1;
        }
        call(&mut w, hero, SET_AI_LEVEL, &[O(o), I(case.pinned)]);
        assert_eq!(ai_level(&w, o), case.pinned, "{}", case.name);
        assert!(w.activity(o).unwrap().ai_level.lock, "{}", case.name);
        call(&mut w, hero, SET_AI_LEVEL, &[O(o), I(-1)]);
        assert!(!w.activity(o).unwrap().ai_level.lock, "{}", case.name);
        assert_eq!(ai_level(&w, o), case.after, "{}", case.name);
    }
}

/// Another value goes through ForScript_SetAILevel (CALL at 0x00659EC0): 0..=4 stored on an unlocked object. The
/// command pushes nothing (0x00659ECF returns with the stack as popped), found object or not, -1 or not.
#[test]
fn setailevel_0x00659e40_a_level_is_stored_and_nothing_pushed() {
    let mut w = World::default();
    let hero = w.hero();
    for level in 0..=4 {
        let c = unlevelled(&mut w, 1)[0];
        assert!(call(&mut w, hero, SET_AI_LEVEL, &[O(c), I(level)]).is_empty());
        assert_eq!(ai_level(&w, c), level);
        assert_eq!(w.slice().list(level as usize).last(), Some(&c));
        assert!(call(&mut w, hero, SET_AI_LEVEL, &[O(c), I(-1)]).is_empty());
    }
    assert!(call(&mut w, hero, SET_AI_LEVEL, &[O(OBJECT_INVALID), I(2)]).is_empty());
}

/// 0x00659EC5: the lock is set after any value but -1, whatever was stored: past 4 stores nothing yet locks.
#[test]
fn setailevel_0x00659e40_any_other_value_locks() {
    let mut w = World::default();
    let hero = w.hero();
    for level in [2, 5, 100, -2] {
        let c = unlevelled(&mut w, 1)[0];
        call(&mut w, hero, SET_AI_LEVEL, &[O(c), I(level)]);
        assert!(w.activity(c).unwrap().ai_level.lock, "{level}");
    }
    let c = unlevelled(&mut w, 1)[0];
    call(&mut w, hero, SET_AI_LEVEL, &[O(c), I(9)]);
    assert_eq!(ai_level(&w, c), -1, "nothing stored");
    call(&mut w, hero, SET_AI_LEVEL, &[O(c), I(2)]);
    assert_eq!(ai_level(&w, c), -1, "the lock holds");
}

/// The first pin holds against a second and the engine's update (ForScript_SetAILevel's lock test, 0x0064B48B)
/// until -1.
#[test]
fn setailevel_0x00659e40_the_first_pin_holds_until_minus_1() {
    let mut w = World::default();
    let hero = w.hero();
    let here = hero_area(&w);
    let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
    call(&mut w, hero, SET_AI_LEVEL, &[O(c), I(0)]);
    call(&mut w, hero, SET_AI_LEVEL, &[O(c), I(3)]);
    update_ai_level(&mut w, c);
    assert_eq!(ai_level(&w, c), 0);
    call(&mut w, hero, SET_AI_LEVEL, &[O(c), I(-1)]);
    call(&mut w, hero, SET_AI_LEVEL, &[O(c), I(3)]);
    assert_eq!(ai_level(&w, c), 3);
}

/// `GetObjectById` (CALL 0x005D5BE0 at 0x00659E80) finds no area, module or party, and nothing for an unknown id
/// (JZ 0x00659E89): no level and no lock is given.
#[test]
fn setailevel_0x00659e40_an_id_get_object_by_id_misses_changes_nothing() {
    let mut w = World::default();
    let hero = w.hero();
    let module = w.module();
    let party = w.party();
    let area = w.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
    assert!(w.get(area).is_some());
    for o in [area, module, party] {
        if w.get(o).is_none() {
            continue; // a world that holds no such object has nothing to change
        }
        let before = ai_level(&w, o);
        for level in [2, -1] {
            call(&mut w, hero, SET_AI_LEVEL, &[O(o), I(level)]);
            assert_eq!(ai_level(&w, o), before, "{o} {level}");
            assert!(!w.activity(o).unwrap().ai_level.lock, "{o} {level}");
        }
    }
    assert!(call(&mut w, hero, SET_AI_LEVEL, &[O(9999), I(2)]).is_empty());
    assert!(w.get(9999).is_none());
}
