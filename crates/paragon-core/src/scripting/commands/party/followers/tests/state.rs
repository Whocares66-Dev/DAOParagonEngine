use super::{newcomer, run, without_party};

use crate::game::party::follower_info::{for_script_get_follow_party_leader, for_script_set_follow_party_leader};
use crate::game::party::membership::{AVAILABLE, follower_state, members, pool};
use crate::game::party::tests_support::hero_and_follower;
use crate::scripting::commands::names::{
    ADD_TO_PARTY, GET_FOLLOW_PARTY_LEADER, GET_FOLLOWER_SUB_STATE, IS_FOLLOWER_LOCKED, REMOVE_FROM_PARTY,
    SET_FOLLOW_PARTY_LEADER, SET_FOLLOWER_LOCKED, SET_FOLLOWER_STATE, SET_FOLLOWER_SUB_STATE,
};
use crate::scripting::value::OBJECT_INVALID;
use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
use crate::test_support::call;
use crate::world::World;

/// The follower map's entry of `o`: (sub-state, locked, follows the leader), none without one.
fn entry(w: &World, o: u32) -> Option<(i32, bool, bool)> {
    crate::game::party::follower_info::record(w, o).map(|r| (r.sub_state, r.locked, r.follows_leader))
}

/// With no client party the follower map is neither read nor written, though the pool member's entry stays as it
/// was set: GetFollowerSubState (0x0065E9E0: the JZs at 0x0065EA18 and 0x0065EA1F skip 0x006328E0),
/// IsFollowerLocked (0x0065EAD0: 0x0065EB08 and 0x0065EB0F skip 0x006329B0) and GetFollowPartyLeader (0x0065EBC0:
/// 0x0065EBF8 and 0x0065EBFF skip 0x00632A80) push the 0 set up front (`XOR ESI,ESI` at 0x0065E9F5, 0x0065EAE5 and
/// 0x0065EBD5, not the backend's TRUE, for a following pool member and a creature with no entry alike);
/// SetFollowerSubState (0x0065EA50: 0x0065EAA3 and 0x0065EAAA skip 0x00632880), SetFollowerLocked (0x0065EB40:
/// 0x0065EB93 and 0x0065EB9A skip 0x00632950) and SetFollowPartyLeader (0x0065EC30: 0x0065EC83 and 0x0065EC8A skip
/// 0x00632A20) write nothing. The backend itself still answers as before (the follow's update reads it with no such
/// check).
#[test]
fn follower_map_commands_with_no_party_read_0_and_write_nothing() {
    let (mut w, hero, f) = hero_and_follower();
    let outside = newcomer(&mut w, "o");
    call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(3)]);
    call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(f), I(1)]);
    call(&mut w, hero, SET_FOLLOW_PARTY_LEADER, &[O(f), I(0)]);
    assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(3)]);
    assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(f)]), [I(1)]);
    assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(outside)]), [I(1)]);
    let hero_entry = entry(&w, hero);
    without_party(&mut w);
    let before = (pool(&w), members(&w), follower_state(&w, f));
    for o in [f, hero, outside, OBJECT_INVALID] {
        for command in [GET_FOLLOWER_SUB_STATE, IS_FOLLOWER_LOCKED, GET_FOLLOW_PARTY_LEADER] {
            assert_eq!(call(&mut w, hero, command, &[O(o)]), [I(0)], "{command} {o}");
        }
    }
    call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(9)]);
    call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(f), I(0)]);
    call(&mut w, hero, SET_FOLLOW_PARTY_LEADER, &[O(f), I(1)]);
    call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(hero), I(1)]);
    call(&mut w, hero, SET_FOLLOW_PARTY_LEADER, &[O(hero), I(0)]);
    assert_eq!(entry(&w, f), Some((3, true, false)));
    assert_eq!(entry(&w, hero), hero_entry);
    assert_eq!((pool(&w), members(&w), follower_state(&w, f)), before);
    assert!(for_script_get_follow_party_leader(&w, outside));
}

/// 0x0065EA50 with a client party hands the object popped first (0x0065EA6E) and the int popped second (0x0065EA8C)
/// to 0x00632880 (the CALL at 0x0065EAB5): the pool member's sub-state is the int as given, negative or large, the
/// last one set; only the creature named is written. 0x0065E9E0 only reads: asked twice it answers the same, and
/// the follower state and the pool stay.
#[test]
fn set_follower_sub_state_0x0065ea50_sets_the_int_as_given_with_a_party() {
    let (mut w, hero, f) = hero_and_follower();
    let before = (pool(&w), members(&w), follower_state(&w, f));
    for v in [7, -4, i32::MAX, 0, -7] {
        call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(v)]);
        for _ in 0..2 {
            assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(v)]);
        }
    }
    assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(hero)]), [I(0)]);
    assert_eq!((pool(&w), members(&w), follower_state(&w, f)), before);
}

/// 0x0065EA50 on a creature outside the pool: 0x00632880 finds no entry and makes none (0x006328C3), so nothing is
/// kept for it and it is not brought into the pool.
#[test]
fn set_follower_sub_state_0x0065ea50_gives_a_creature_outside_the_pool_no_entry() {
    let mut w = World::default();
    let hero = w.hero();
    let f = newcomer(&mut w, "f");
    let before = (pool(&w), members(&w), follower_state(&w, f));
    assert!(call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(6)]).is_empty());
    assert_eq!(entry(&w, f), None);
    assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(0)]);
    assert_eq!((pool(&w), members(&w), follower_state(&w, f)), before);
}

/// A failed pop fails the script (-0x27F) and nothing is written: IsFollowerLocked (0x0065EAD0, StackPopObject at
/// 0x0065EAE7, `MOV EAX,0xFFFFFD81` at 0x0065EAF0) and GetFollowPartyLeader (0x0065EBC0, 0x0065EBD7, 0x0065EBE0)
/// with no object on top or a cell that is no object; SetFollowerLocked (0x0065EB40, the object at 0x0065EB5E, the
/// int at 0x0065EB7C, -0x27F at 0x0065EB67) and SetFollowPartyLeader (0x0065EC30, 0x0065EC4E, 0x0065EC6C,
/// 0x0065EC57) with no object on top, an int where the object goes, or no int beneath it: a lock set before stays
/// set.
#[test]
fn follower_map_commands_fail_the_script_without_their_arguments() {
    let (mut w, hero, f) = hero_and_follower();
    call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(f), I(1)]);
    let getter = [vec![], vec![I(f as i32)], vec![F(1.0)]];
    let setter = |v: i32| {
        [
            vec![],
            vec![I(f as i32), I(v)],
            vec![O(f)],
            vec![O(f), F(v as f32)],
            vec![I(v), O(f)],
        ]
    };
    for (command, args, cases) in [
        (IS_FOLLOWER_LOCKED, 1, getter.as_slice()),
        (GET_FOLLOW_PARTY_LEADER, 1, getter.as_slice()),
        (SET_FOLLOWER_LOCKED, 2, setter(1).as_slice()),
        (SET_FOLLOW_PARTY_LEADER, 2, setter(0).as_slice()),
    ] {
        for cells in cases {
            let ran = run(&mut w, command, args, cells);
            assert!(!ran.ok(), "{command} {cells:?}");
            assert_eq!(
                entry(&w, f).map(|e| (e.1, e.2)),
                Some((true, true)),
                "{command} {cells:?}"
            );
        }
    }
    assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(f)]), [I(1)]);
}

/// IsFollowerLocked (0x0065EAD0) and GetFollowPartyLeader (0x0065EBC0) pop their object alone and push one int over
/// the cell beneath it (StackPushInteger at 0x0065EB25 and 0x0065EC15), 0 or 1 (`MOVZX ESI,AL` at 0x0065EC0B).
#[test]
fn follower_map_getters_pop_the_object_alone() {
    let (mut w, hero, f) = hero_and_follower();
    call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(f), I(1)]);
    assert_eq!(run(&mut w, IS_FOLLOWER_LOCKED, 1, &[O(f), I(5)]).stack, [I(5), I(1)]);
    for (follow, answer) in [(false, 0), (true, 1)] {
        for_script_set_follow_party_leader(&mut w, f, follow);
        assert_eq!(
            run(&mut w, GET_FOLLOW_PARTY_LEADER, 1, &[O(f), I(5)]).stack,
            [I(5), I(answer)]
        );
    }
}

/// The setters answer 0 (`XOR EAX,EAX`) and push nothing, with a party and without one: their arguments are popped
/// and the cell beneath them stays. SetFollowerSubState (0x0065EABA), SetFollowerLocked (0x0065EBAE),
/// SetFollowPartyLeader (0x0065EC9E), AddToParty (0x0065E5B7), RemoveFromParty (0x0065E607) and SetFollowerState
/// (0x0065E9B9). The value SetFollowerLocked and SetFollowPartyLeader take is the int under the object, read back
/// by IsFollowerLocked and GetFollowPartyLeader, not the cell beneath it.
#[test]
fn follower_setters_pop_their_arguments_and_push_nothing() {
    let (mut w, hero, f) = hero_and_follower();
    for party in [true, false] {
        if !party {
            without_party(&mut w);
        }
        let g = newcomer(&mut w, "g");
        for (command, args, cells) in [
            (SET_FOLLOWER_SUB_STATE, 2, vec![O(f), I(4)]),
            (SET_FOLLOWER_LOCKED, 2, vec![O(f), I(1)]),
            (SET_FOLLOW_PARTY_LEADER, 2, vec![O(f), I(0)]),
            (ADD_TO_PARTY, 2, vec![O(g), O(hero)]),
            (REMOVE_FROM_PARTY, 1, vec![O(f)]),
            (SET_FOLLOWER_STATE, 2, vec![O(f), I(AVAILABLE)]),
        ] {
            let mut cells = cells;
            cells.push(I(5));
            let ran = run(&mut w, command, args, &cells);
            assert!(ran.ok(), "{command} {party}: {:?}", ran.result);
            assert_eq!(ran.stack, [I(5)], "{command} {party}");
            if party && command == SET_FOLLOWER_LOCKED {
                assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(f)]), [I(1)]);
            }
            if party && command == SET_FOLLOW_PARTY_LEADER {
                assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(f)]), [I(0)]);
            }
        }
    }
}
