//! The creature's requirements: its class list (+0x544), as SetClassRank writes it (`ForScript_SetClassRank`
//! 0x006B6120, which a save's load calls once for each saved entry, 0x006BEF48) and GetClassRank reads it.

use super::*;
use crate::scripting::commands::names::{GET_CLASS_RANK, SET_CLASS_RANK};

/// SetClassRank of `c`, each of `sets` (class, rank) in order.
fn set_ranks(w: &mut World, c: u32, sets: &[(i32, i32)]) {
    for &(class, rank) in sets {
        call(w, c, SET_CLASS_RANK, &[O(c), I(class), I(rank)]);
    }
}

/// `c`'s class list as a save writes it (SavegameCreatureClassRankList), in order.
fn class_list(w: &World, c: u32) -> Vec<(i32, i32)> {
    w.get(c).map(|o| o.creature.class_ranks.clone()).unwrap_or_default()
}

/// When a script sets a class's rank, the creature shall immediately hold its class list in this order: a held class
/// set in place, a 0 taking it out where it stands, a new class at the end.
/// [ForScript_SetClassRank 0x006B6120: the walk 0x006B61A8, push_back 0x006B620F, 0x006B6247, RemoveAt 0x006B627A, the
/// JZ at 0x006B61BF]
#[test]
fn set_class_rank_keeps_the_lists_order() {
    struct Case {
        name: &'static str,
        sets: &'static [(i32, i32)],
        list: &'static [(i32, i32)],
    }
    let case = |name, sets, list| Case { name, sets, list };
    let cases = [
        case(
            "new classes at the end",
            &[(4, 3), (5, 2), (1, 6)],
            &[(4, 3), (5, 2), (1, 6)],
        ),
        case(
            "a held class set in place",
            &[(4, 3), (5, 2), (6, 9), (5, 7)],
            &[(4, 3), (5, 7), (6, 9)],
        ),
        case(
            "a 0 takes it out where it stands",
            &[(4, 3), (5, 2), (6, 9), (5, 0)],
            &[(4, 3), (6, 9)],
        ),
        case(
            "a 0 on a class not held: nothing",
            &[(4, 3), (5, 2), (1, 0)],
            &[(4, 3), (5, 2)],
        ),
        case("a negative rank is a rank", &[(1, -2)], &[(1, -2)]),
        case(
            "taken out and given back: last",
            &[(4, 3), (5, 3), (4, 0), (4, 7)],
            &[(5, 3), (4, 7)],
        ),
    ];
    for c in cases {
        let (mut w, area) = world();
        let it = creature(&mut w, area, 0, Vec3::ZERO);
        set_ranks(&mut w, it, c.sets);
        assert_eq!(class_list(&w, it), c.list, "{}", c.name);
    }
}

/// When a script asks GetClassRank of a class, the creature shall immediately answer the rank of the class's first
/// entry, and 0 for a class it does not hold. [ForScript_GetClassRank 0x006B1560: the walk, Attribute +0x58 against the
/// class, +0x68 returned; 0 past the end]
#[test]
fn get_class_rank_answers_the_classs_rank_or_0() {
    struct Case {
        name: &'static str,
        class: i32,
        rank: i32,
    }
    let case = |name, class, rank| Case { name, class, rank };
    let cases = [case("a held class", 6, 3), case("a class not held", 9, 0)];
    for c in cases {
        let (mut w, area) = world();
        let it = creature(&mut w, area, 0, Vec3::ZERO);
        set_ranks(&mut w, it, &[(4, 7), (6, 3)]);
        assert_eq!(
            int(&mut w, it, GET_CLASS_RANK, &[O(it), I(c.class)]),
            c.rank,
            "{}",
            c.name
        );
    }
}

/// If SetClassRank names an object that is no creature, then the creature shall never write a class list.
/// [SetClassRank 0x0065F490 reaching ForScript_SetClassRank 0x006B6120 for a creature alone]
#[test]
fn set_class_rank_of_no_creature_writes_nothing() {
    let (mut w, area) = world();
    let p = placeable(&mut w, area, Vec3::ZERO);
    set_ranks(&mut w, p, &[(4, 3)]);
    assert!(class_list(&w, p).is_empty());
}
