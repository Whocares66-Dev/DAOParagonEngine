use crate::game::effects::EffectData;
use crate::math::Vec3;
use crate::scripting::commands::effects::tests_support::{array_ids, held as with, put};
use crate::scripting::commands::names::{GET_EFFECTS, GET_HAS_EFFECTS};
use crate::scripting::value::OBJECT_INVALID;
use crate::scripting::value::Value::{self, Int as I, Object as O};
use crate::test_support::{call, creature, world};
use crate::world::World;

/// GetEffects(object, type, ability, creator, duration type, id): the ids of the effects it gives back, in
/// order.
fn get(w: &mut World, object: u32, kind: i32, ability: i32, creator: u32, duration_type: i32, id: i32) -> Vec<i32> {
    let caller = w.module();
    let cells = [O(object), I(kind), I(ability), O(creator), I(duration_type), I(id)];
    array_ids(&call(w, caller, GET_EFFECTS, &cells))
}

/// GetHasEffects(object, type, ability): the int pushed.
fn has(w: &mut World, object: u32, kind: i32, ability: i32) -> Vec<Value> {
    let caller = w.module();
    call(w, caller, GET_HAS_EFFECTS, &[O(object), I(kind), I(ability)])
}

fn holder(effects: Vec<EffectData>) -> (World, u32) {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    put(&mut w, c, effects);
    (w, c)
}

/// Pops 0x00673DA1 to 0x00673E57: object, type, ability, creator, duration type, id; each argument lands on its
/// own field (pushed into 0x00A64D10 and on to 0x00A64950 as type, creator, ability, id, duration type).
#[test]
fn get_effects_0x00673d70_pops_its_six_arguments_in_order() {
    let d = 77;
    let (mut w, c) = holder(vec![
        with(1, 1013, 5, d, 3),
        with(2, 1014, 5, d, 3),
        with(3, 1013, 6, d, 3),
        with(4, 1013, 5, 78, 3),
        with(5, 1013, 5, d, 2),
        with(6, 1013, 5, d, 3),
    ]);
    assert_eq!(get(&mut w, c, 1013, 5, d, 3, 6), [6]);
    assert_eq!(get(&mut w, c, 1013, 5, d, 3, -1), [1, 6]);
}

/// GetHasEffects pops object, type, ability and pushes one int.
#[test]
fn get_has_effects_0x00673d70_pops_object_type_ability_and_pushes_an_int() {
    let (mut w, c) = holder(vec![with(1, 1013, 5, OBJECT_INVALID, 3)]);
    assert_eq!(has(&mut w, c, 1013, 5), [I(1)]);
    assert_eq!(has(&mut w, c, 1013, 6), [I(0)]);
    assert_eq!(has(&mut w, c, 1014, 5), [I(0)]);
}

/// 0x00673DEC-0x00673DF5: an ability of -1 is taken as 0, which matches any (0x00A649EA); -2 is matched
/// exactly.
#[test]
fn get_effects_0x00673d70_ability_minus_one_and_zero_are_any_else_exact() {
    let (mut w, c) = holder(vec![
        with(1, 1013, 5, OBJECT_INVALID, 3),
        with(2, 1013, -2, OBJECT_INVALID, 3),
        with(3, 1013, -1, OBJECT_INVALID, 3),
    ]);
    assert_eq!(get(&mut w, c, 0, -1, OBJECT_INVALID, 0, -1), [1, 2, 3]);
    assert_eq!(get(&mut w, c, 0, 0, OBJECT_INVALID, 0, -1), [1, 2, 3]);
    assert_eq!(get(&mut w, c, 0, -2, OBJECT_INVALID, 0, -1), [2]);
    assert_eq!(has(&mut w, c, 0, -1), [I(1)]);
    let (mut w, c) = holder(vec![with(1, 1013, 5, OBJECT_INVALID, 3)]);
    assert_eq!(has(&mut w, c, 0, -2), [I(0)]);
}

/// Each filter that is not "any" matches its own field exactly: TEST EBP at 0x00A649B9, type 0 any; 0x00A649D1,
/// a creator of -1 (OBJECT_INVALID) any; 0x00A64A02, an id of -1 any; TEST EBX at 0x00A64A17, a duration type
/// of 0 any.
#[test]
fn get_effects_0x00673d70_each_filter_is_any_at_its_default_else_exact() {
    let (mut w, c) = holder(vec![with(1, 1013, 0, 7, 2), with(2, 1014, 0, 8, 3)]);
    let x = OBJECT_INVALID;
    let rows: [(&str, (i32, u32, i32, i32), &[i32]); 5] = [
        ("every filter any", (0, x, 0, -1), &[1, 2]),
        ("type", (1014, x, 0, -1), &[2]),
        ("creator", (0, 8, 0, -1), &[2]),
        ("id", (0, x, 0, 1), &[1]),
        ("duration type", (0, x, 3, -1), &[2]),
    ];
    for (filter, (kind, creator, duration_type, id), found) in rows {
        assert_eq!(get(&mut w, c, kind, 0, creator, duration_type, id), found, "{filter}");
    }
}

/// includeInvalid 0 (PUSH 0 at 0x00A64D39): an effect marked invalid (+0x48) is left out of both answers, even
/// asked for by its id.
#[test]
fn get_effects_0x00673d70_skips_invalid_effects() {
    let ended = EffectData {
        invalid: true,
        ..with(1, 1013, 0, OBJECT_INVALID, 3)
    };
    let (mut w, c) = holder(vec![ended, with(2, 1014, 0, OBJECT_INVALID, 3)]);
    assert_eq!(get(&mut w, c, 0, 0, OBJECT_INVALID, 0, -1), [2]);
    assert!(get(&mut w, c, 0, 0, OBJECT_INVALID, 0, 1).is_empty());
    assert_eq!(has(&mut w, c, 1013, 0), [I(0)]);
}

/// The AND chain 0x00A649B7-0x00A64A29: one filter that fails leaves the effect out, whatever the others.
#[test]
fn get_effects_0x00673d70_all_filters_must_match() {
    let (mut w, c) = holder(vec![
        with(1, 1013, 5, 7, 3),
        with(2, 1014, 5, 7, 3),
        with(3, 1013, 5, 8, 3),
        with(4, 1013, 5, 7, 2),
    ]);
    assert_eq!(get(&mut w, c, 1013, 5, 7, 3, -1), [1]);
}

/// The walk from index 0 up (0x00A64960): the list's order, and an array of type 0x53.
#[test]
fn get_effects_0x00673d70_keeps_the_holders_order() {
    let (mut w, c) = holder(vec![
        with(3, 1013, 0, OBJECT_INVALID, 3),
        with(1, 1013, 0, OBJECT_INVALID, 3),
        with(2, 1013, 0, OBJECT_INVALID, 3),
    ]);
    assert_eq!(get(&mut w, c, 0, 0, OBJECT_INVALID, 0, -1), [3, 1, 2]);
}

/// SBB/NEG at 0x00673F68: 1 for one match or more, 0 for none.
#[test]
fn get_has_effects_0x00673d70_is_one_for_any_match_zero_for_none() {
    let (mut w, c) = holder(vec![
        with(1, 1013, 0, OBJECT_INVALID, 3),
        with(2, 1013, 0, OBJECT_INVALID, 3),
    ]);
    assert_eq!(has(&mut w, c, 1013, 0), [I(1)]);
    assert_eq!(has(&mut w, c, 1015, 0), [I(0)]);
    let (mut w, c) = holder(vec![]);
    assert_eq!(has(&mut w, c, 0, 0), [I(0)]);
}

/// The pops at 0x00673DE5 to 0x00673E57 are made for GetHasEffects as for GetEffects, and the one
/// `CollectMatchingEffects` call (0x00673E8F) takes them: the creator, the duration type and the id filter
/// GetHasEffects' answer too.
#[test]
fn get_has_effects_0x00673d70_filters_by_creator_duration_type_and_id() {
    let (mut w, c) = holder(vec![with(1, 1013, 0, 77, 3), with(2, 1013, 0, 88, 2)]);
    let caller = w.module();
    let mut asks = |creator: u32, duration_type: i32, id: i32| {
        call(
            &mut w,
            caller,
            GET_HAS_EFFECTS,
            &[O(c), I(1013), I(0), O(creator), I(duration_type), I(id)],
        )
    };
    assert_eq!(asks(77, 0, -1), [I(1)]);
    assert_eq!(asks(99, 0, -1), [I(0)]);
    assert_eq!(asks(OBJECT_INVALID, 2, -1), [I(1)]);
    assert_eq!(asks(OBJECT_INVALID, 4, -1), [I(0)]);
    assert_eq!(asks(OBJECT_INVALID, 0, 2), [I(1)]);
    assert_eq!(asks(OBJECT_INVALID, 0, 5), [I(0)]);
    assert_eq!(asks(77, 2, -1), [I(0)]);
}

/// JZ at 0x00673E78: no such object, an empty array and 0, the command succeeding.
#[test]
fn get_effects_0x00673d70_no_target_gives_nothing() {
    let (mut w, c) = holder(vec![with(1, 1013, 0, OBJECT_INVALID, 3)]);
    for target in [9999, OBJECT_INVALID] {
        assert!(get(&mut w, target, 0, 0, OBJECT_INVALID, 0, -1).is_empty());
        assert_eq!(has(&mut w, target, 0, 0), [I(0)]);
    }
    assert_eq!(
        get(&mut w, c, 0, 0, OBJECT_INVALID, 0, -1),
        [1],
        "the effects held elsewhere stay unread"
    );
}

/// The target's own holder (slot 0x3C at 0x00673E81): another object's effects are not given.
#[test]
fn get_effects_0x00673d70_reads_only_the_targets_effects() {
    let (mut w, c) = holder(vec![with(1, 1013, 0, OBJECT_INVALID, 3)]);
    let area = w.place(c).unwrap().area;
    let d = creature(&mut w, area, 0, Vec3::ZERO);
    put(&mut w, d, vec![with(2, 1013, 0, OBJECT_INVALID, 3)]);
    assert_eq!(get(&mut w, c, 0, 0, OBJECT_INVALID, 0, -1), [1]);
    assert_eq!(get(&mut w, d, 0, 0, OBJECT_INVALID, 0, -1), [2]);
}
