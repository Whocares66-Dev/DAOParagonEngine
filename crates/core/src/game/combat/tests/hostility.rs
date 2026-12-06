//! Tests of which groups a creature is hostile to: the matrix and the reaction overrides.

use super::*;

/// `AIMaster::IsCreatureHostileToGroup` (0x0064B9E0): a creature that is not there (a null pointer, 0x0064B9E5) is
/// hostile to no group, whatever the matrix holds.
#[test]
fn a_missing_creature_is_hostile_to_no_group() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.set_group_hostility(0, 1, 1);
    assert!(!crate::game::combat::hostile_to_group(&w, 1, c + 1000));
    assert!(!crate::game::combat::hostile_to_group(&w, 0, c + 1000));
}

/// 0x0064B9FE: a creature is never hostile to its own group (+0x3C0), and that return comes before the override test at
/// 0x0064BA2B, so not even an override of 1 makes it so.
#[test]
fn a_creature_is_never_hostile_to_its_own_group_even_overridden() {
    let mut w = World::default();
    let c = creature_in_group(&mut w, 5);
    assert!(!crate::game::combat::hostile_to_group(&w, 5, c));
    call(&mut w, c, SET_REACTION_OVERRIDE, &[O(c), I(1)]);
    assert!(
        !crate::game::combat::hostile_to_group(&w, 5, c),
        "the own-group return precedes the override"
    );
    assert!(
        crate::game::combat::hostile_to_group(&w, 6, c),
        "the override answers any other group"
    );
}

/// Without an override the matrix answers for the pair whichever side is higher: the row of the higher group
/// (FindHostilityRow, 0x0064BA12) asked about the lower (IsHostileTo, 0x0064BA24).
#[test]
fn a_creature_takes_the_matrix_for_a_group_above_or_below_its_own() {
    let mut w = World::default();
    let c = creature_in_group(&mut w, 5);
    w.set_group_hostility(3, 5, 1);
    w.set_group_hostility(5, 9, 1);
    assert!(
        crate::game::combat::hostile_to_group(&w, 3, c),
        "a lower group: row 5 lists 3"
    );
    assert!(
        crate::game::combat::hostile_to_group(&w, 9, c),
        "a higher group: row 9 lists 5"
    );
    w.set_group_hostility(9, 5, 0);
    assert!(!crate::game::combat::hostile_to_group(&w, 9, c));
    assert!(crate::game::combat::hostile_to_group(&w, 3, c));
}

/// With no row for the higher group (FindHostilityRow null, 0x0064BA19) the answer stays the starting 0 (0x0064B9FC): a
/// pair the matrix does not hold is not hostile. A row lists only lower groups, so after a load row 5 listing 7 is
/// never asked about the pair (5, 7); row 7 listing 5 is.
#[test]
fn a_pair_the_matrix_lacks_is_not_hostile() {
    let mut w = World::default();
    let c = creature_in_group(&mut w, 5);
    assert!(!crate::game::combat::hostile_to_group(&w, 7, c));
    assert!(!crate::game::combat::hostile_to_group(&w, 2, c));
    w.restore_hostility(&[(5, vec![7]), (7, vec![2])]);
    assert!(!crate::game::combat::hostile_to_group(&w, 7, c));
    w.restore_hostility(&[(7, vec![5])]);
    assert!(crate::game::combat::hostile_to_group(&w, 7, c));
}

/// A reaction override (+0x3B8 set, 0x0064BA2B) replaces the matrix's answer with its value (+0x3BC, 0x0064BA34) both
/// ways: 0 against a hostile pair, 1 against a peaceful one, and the matrix again once ResetReaction takes it off.
#[test]
fn a_reaction_override_replaces_the_matrix_either_way() {
    let mut w = World::default();
    let c = creature_in_group(&mut w, 5);
    w.set_group_hostility(3, 5, 1);
    call(&mut w, c, SET_REACTION_OVERRIDE, &[O(c), I(0)]);
    assert!(
        !crate::game::combat::hostile_to_group(&w, 3, c),
        "0 beats a hostile matrix"
    );
    call(&mut w, c, SET_REACTION_OVERRIDE, &[O(c), I(1)]);
    assert!(
        crate::game::combat::hostile_to_group(&w, 4, c),
        "1 beats a peaceful matrix"
    );
    assert!(crate::game::combat::hostile_to_group(&w, 3, c));
    call(&mut w, c, crate::scripting::commands::names::RESET_REACTION, &[O(c)]);
    assert!(!crate::game::combat::hostile_to_group(&w, 4, c), "the matrix again");
    assert!(crate::game::combat::hostile_to_group(&w, 3, c));
}

/// The override's whole dword is returned (0x0064BA34) and the one caller (0x006B8470) tests it `== 1`: any other value
/// is not hostile, even to a group the matrix holds hostile.
#[test]
fn only_an_override_of_one_is_hostile() {
    let mut w = World::default();
    let c = creature_in_group(&mut w, 5);
    w.set_group_hostility(3, 5, 1);
    for v in [2, -1, 256] {
        call(&mut w, c, SET_REACTION_OVERRIDE, &[O(c), I(v)]);
        assert!(!crate::game::combat::hostile_to_group(&w, 3, c), "override {v}");
        assert!(!crate::game::combat::hostile_to_group(&w, 4, c), "override {v}");
    }
}

/// A creature of `group`, for IsCreatureHostile's (0x0064B900) tests.
fn creature_in_group(w: &mut World, group: i32) -> u32 {
    let c = creature(w);
    w.standing_mut(c).unwrap().allegiance.group = group;
    c
}

/// 0x0064B90C, 0x0064B914: a side that is no creature (its pointer null) is never hostile, the groups' hostility aside;
/// two creatures of hostile groups are.
#[test]
fn is_creature_hostile_needs_two_creatures() {
    let mut w = World::default();
    let a = creature_in_group(&mut w, 0);
    let b = creature_in_group(&mut w, 1);
    assert!(crate::game::combat::hostile_to(&w, a, b));
    let area = w.place(a).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    w.standing_mut(p).unwrap().allegiance.group = 1;
    assert!(!crate::game::combat::hostile_to(&w, a, p));
    assert!(!crate::game::combat::hostile_to(&w, p, a));
    assert!(!crate::game::combat::hostile_to(&w, a, b + 1000));
    assert!(!crate::game::combat::hostile_to(&w, b + 1000, a));
}

/// 0x0064B95C: of different groups, an override of 0 and none on the other side is not hostile, hostile groups or not,
/// either way round; once ResetReaction takes it off, the matrix answers again.
#[test]
fn is_creature_hostile_an_override_of_zero_beats_hostile_groups() {
    let mut w = World::default();
    let a = creature_in_group(&mut w, 3);
    let b = creature_in_group(&mut w, 4);
    w.set_group_hostility(3, 4, 1);
    assert!(crate::game::combat::hostile_to(&w, a, b));
    call(&mut w, a, SET_REACTION_OVERRIDE, &[O(a), I(0)]);
    assert!(!crate::game::combat::hostile_to(&w, a, b));
    assert!(!crate::game::combat::hostile_to(&w, b, a));
    call(&mut w, a, crate::scripting::commands::names::RESET_REACTION, &[O(a)]);
    assert!(crate::game::combat::hostile_to(&w, a, b));
}

/// 0x0064B948: within one group the override is not asked (the jump to the matrix, 0x0064B966), and the matrix never
/// holds a group hostile to itself.
#[test]
fn is_creature_hostile_never_within_one_group_even_overridden() {
    let mut w = World::default();
    let a = creature_in_group(&mut w, 3);
    let b = creature_in_group(&mut w, 3);
    call(&mut w, a, SET_REACTION_OVERRIDE, &[O(a), I(1)]);
    call(&mut w, a, SET_REACTION_OVERRIDE, &[O(b), I(1)]);
    assert!(!crate::game::combat::hostile_to(&w, a, b));
    w.set_group_hostility(3, 3, 1);
    assert!(!crate::game::combat::hostile_to(&w, a, b));
}

/// 0x0064B94C, 0x0064B954: only an override value of exactly 1 is hostile; any other is not, even between friendly
/// groups and with the matrix holding them hostile.
#[test]
fn is_creature_hostile_only_an_override_of_one_counts() {
    let mut w = World::default();
    let a = creature_in_group(&mut w, 3);
    let b = creature_in_group(&mut w, 4);
    w.set_group_hostility(3, 4, 1);
    for v in [2, -1, 256] {
        call(&mut w, a, SET_REACTION_OVERRIDE, &[O(a), I(v)]);
        assert!(!crate::game::combat::hostile_to(&w, a, b), "override {v}");
    }
}

/// `ScriptBackend::ForScript_IsObjectHostile` (0x0064BB40): both ids resolved by `GetCreatureById` (0x005D58C0, a
/// creature only), then `IsCreatureHostile` (0x0064B900), as [`crate::game::combat::hostile_to`] answers it.
mod for_script_is_object_hostile_tests {
    use crate::game::combat::hostile_to;
    use crate::math::Vec3;
    use crate::scripting::commands::names::{RESET_REACTION, SET_REACTION_OVERRIDE};
    use crate::scripting::value::{OBJECT_INVALID, Value};
    use crate::test_support::{call, creature, world};
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    fn set_override(w: &mut World, c: u32, v: i32) {
        let hero = w.hero();
        call(w, hero, SET_REACTION_OVERRIDE, &[Value::Object(c), Value::Int(v)]);
    }

    /// `GetCreatureById` answers null for an id not held or an object whose type byte is not 6 (0x005D58C0), and
    /// `IsCreatureHostile` answers 0 for a null on either side (0x0064B90C, 0x0064B914), even against a hostile group.
    #[test]
    fn for_script_is_object_hostile_0x0064bb40_is_false_unless_both_are_creatures() {
        let (mut w, area) = world();
        w.set_group_hostility(5, 6, 1);
        let a = creature(&mut w, area, 5, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.standing_mut(p).unwrap().allegiance.group = 6;
        set_override(&mut w, a, 1);
        let module = w.module();
        for other in [p, area, module, OBJECT_INVALID, 0x7777] {
            assert!(!hostile_to(&w, a, other), "{other:#x}");
            assert!(!hostile_to(&w, other, a), "{other:#x}");
        }
    }

    /// 0x0064B938..0x0064B95F: different groups and either side overridden (+0x3B8 == 1): hostile only where either's
    /// value (+0x3BC) is 1, whatever the groups' table says.
    #[test]
    fn for_script_is_object_hostile_0x0064bb40_lets_either_override_decide_between_groups() {
        let (mut w, area) = world();
        w.set_group_hostility(5, 6, 1);
        let a = creature(&mut w, area, 5, Vec3::ZERO);
        let b = creature(&mut w, area, 6, Vec3::ZERO);
        let friend = creature(&mut w, area, 7, Vec3::ZERO);
        set_override(&mut w, b, 0);
        assert!(!hostile_to(&w, a, b), "an override of 0 beats hostile groups");
        set_override(&mut w, a, 1);
        assert!(hostile_to(&w, a, b), "either side's 1");
        assert!(hostile_to(&w, a, friend), "a 1 against a friendly group");
        assert!(hostile_to(&w, friend, a), "the override on the second side");
        set_override(&mut w, a, 2);
        assert!(!hostile_to(&w, a, friend), "only 1 exactly is hostile");
    }

    /// 0x0064B966..0x0064B980: no override on either side, the higher group's row asked of the lower; a reset override
    /// (ResetReaction) gives the table back.
    #[test]
    fn for_script_is_object_hostile_0x0064bb40_reads_the_groups_table_without_overrides() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 5, Vec3::ZERO);
        let b = creature(&mut w, area, 6, Vec3::ZERO);
        assert!(!hostile_to(&w, a, b));
        w.set_group_hostility(5, 6, 1);
        assert!(hostile_to(&w, a, b));
        set_override(&mut w, b, 0);
        assert!(!hostile_to(&w, a, b));
        let hero = w.hero();
        call(&mut w, hero, RESET_REACTION, &[Value::Object(b)]);
        assert!(hostile_to(&w, a, b), "the table again once the override is reset");
        w.set_group_hostility(6, 5, 0);
        assert!(
            !hostile_to(&w, a, b),
            "the pair is one entry whichever group is named first"
        );
    }

    /// The groups are sorted before the lookup (0x0064B922..0x0064B930) and the override tests are symmetric: either
    /// order of the two ids gives one answer.
    #[test]
    fn for_script_is_object_hostile_0x0064bb40_answers_the_same_either_way_round() {
        let (mut w, area) = world();
        w.set_group_hostility(3, 9, 1);
        let a = creature(&mut w, area, 9, Vec3::ZERO);
        let b = creature(&mut w, area, 3, Vec3::ZERO);
        let c = creature(&mut w, area, 4, Vec3::ZERO);
        set_override(&mut w, c, 1);
        for (x, y) in [(a, b), (a, c), (b, c)] {
            assert_eq!(hostile_to(&w, x, y), hostile_to(&w, y, x), "{x} {y}");
        }
        assert!(hostile_to(&w, a, b));
        assert!(hostile_to(&w, b, a));
    }
}
