//! The creature's requirements: its class list (+0x544), as SetClassRank writes it (`ForScript_SetClassRank`
//! 0x006B6120, which a save's load calls once for each saved entry, 0x006BEF48) in save order.

use super::*;
use crate::scripting::commands::names::SET_CLASS_RANK;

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
        for &(class, rank) in c.sets {
            call(&mut w, it, SET_CLASS_RANK, &[O(it), I(class), I(rank)]);
        }
        assert_eq!(w.creature_data(it).class_ranks, c.list, "{}", c.name);
    }
}
