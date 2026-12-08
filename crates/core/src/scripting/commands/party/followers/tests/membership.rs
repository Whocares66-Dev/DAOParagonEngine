use super::{newcomer, without_party};

use crate::game::party::membership::{
    ACTIVE, AVAILABLE, SUSPENDED, UNAVAILABLE, follower_state, in_party, in_pool, members, pool, set_follower_state,
};
use crate::game::party::tests_support::hero_and_follower;
use crate::scripting::commands::names::{
    ADD_TO_PARTY, GET_FOLLOWER_STATE, GET_PARTY_POOL_LIST, REMOVE_FROM_PARTY, SET_FOLLOWER_STATE, SET_GROUP_ID,
};
use crate::scripting::value::OBJECTS;
use crate::scripting::value::Value::{Int as I, Object as O};
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::test_support::call;
use crate::world::World;

/// AddToParty (0x0065E560) with the client's party: SetFollowerState(o, ACTIVE) (`PUSH 0x1` at 0x0065E5AF, CALL
/// 0x0063B9A0 at 0x0065E5B2): a creature outside the pool joins the pool and the active party, ACTIVE; a pool
/// member out of the active party (AVAILABLE) is brought back into it.
#[test]
fn add_to_party_0x0065e560_makes_an_active_member() {
    let (mut w, hero, f) = hero_and_follower();
    set_follower_state(&mut w, f, AVAILABLE);
    assert!(!in_party(&w, f));
    call(&mut w, hero, ADD_TO_PARTY, &[O(f), O(hero)]);
    assert_eq!(follower_state(&w, f), ACTIVE);
    let g = newcomer(&mut w, "g");
    call(&mut w, hero, ADD_TO_PARTY, &[O(g), O(hero)]);
    assert_eq!(follower_state(&w, g), ACTIVE);
    assert!(in_pool(&w, g));
    assert!(in_party(&w, g));
    assert_eq!(members(&w), [hero, f, g]);
}

/// 0x0065E560 acts on the first object popped (0x0065E56D into [ESP], passed at 0x0065E5AC); the second
/// (0x0065E58C, [ESP+4]) is never read: whatever it is, only the first joins, and the second is left as it was.
#[test]
fn add_to_party_0x0065e560_uses_the_first_object_only() {
    let mut w = World::default();
    let hero = w.hero();
    let g = newcomer(&mut w, "g");
    let h = newcomer(&mut w, "h");
    call(&mut w, hero, ADD_TO_PARTY, &[O(g), O(h)]);
    assert!(in_party(&w, g));
    assert!(!in_pool(&w, h));
    assert_eq!(follower_state(&w, h), 0);
    let k = newcomer(&mut w, "k");
    call(&mut w, hero, ADD_TO_PARTY, &[O(k), O(OBJECT_INVALID)]);
    assert!(in_party(&w, k));
    assert_eq!(members(&w), [hero, g, k]);
}

/// With no client party SetFollowerState is skipped: AddToParty (0x0065E560: the JZs at 0x0065E5A3 and 0x0065E5AA)
/// leaves a newcomer outside the pool and the party, RemoveFromParty (0x0065E5C0: 0x0065E5F3 and 0x0065E5FA) leaves
/// a member ACTIVE in the pool, and SetFollowerState's handler (0x0065E6E0: the JZs to 0x0065E9B9 at 0x0065E767 and
/// 0x0065E776) does both.
#[test]
fn party_state_commands_do_nothing_with_no_party() {
    let (mut w, hero, f) = hero_and_follower();
    let g = newcomer(&mut w, "g");
    without_party(&mut w);
    let pool_before = pool(&w);
    call(&mut w, hero, ADD_TO_PARTY, &[O(g), O(hero)]);
    call(&mut w, hero, REMOVE_FROM_PARTY, &[O(f)]);
    call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(AVAILABLE)]);
    call(&mut w, hero, SET_FOLLOWER_STATE, &[O(g), I(ACTIVE)]);
    assert_eq!(follower_state(&w, f), ACTIVE);
    assert!(in_pool(&w, f));
    assert_eq!(follower_state(&w, g), 0);
    assert!(!in_pool(&w, g));
    assert!(!in_party(&w, g));
    assert_eq!(pool(&w), pool_before);
}

/// RemoveFromParty (0x0065E5C0) with the client's party: SetFollowerState(o, 0) (`PUSH 0x0` at 0x0065E5FF, CALL
/// 0x0063B9A0 at 0x0065E602): a member not the sole one leaves the active party and the pool, its state 0; a pool
/// member outside the active party (AVAILABLE) leaves the pool too, state 0's `Remove` answering true for it.
#[test]
fn remove_from_party_0x0065e5c0_takes_a_member_out_of_party_and_pool() {
    for parked in [false, true] {
        let (mut w, hero, f) = hero_and_follower();
        if parked {
            set_follower_state(&mut w, f, AVAILABLE);
            assert!(in_pool(&w, f));
        }
        call(&mut w, hero, REMOVE_FROM_PARTY, &[O(f)]);
        assert!(!in_party(&w, f));
        assert!(!in_pool(&w, f));
        assert_eq!(follower_state(&w, f), 0);
        assert_eq!(members(&w), [hero]);
        assert_eq!(pool(&w), [hero]);
    }
}

/// 0x0065E5C0 through SetFollowerState's refusals: the hero never leaves the pool (`RemoveFromPartyPool`
/// 0x0063B8B0), and the active party's sole member stays in it (`CCParty::Remove` 0x006377E0).
#[test]
fn remove_from_party_0x0065e5c0_keeps_the_hero_and_the_sole_member() {
    let (mut w, hero, f) = hero_and_follower();
    call(&mut w, hero, REMOVE_FROM_PARTY, &[O(hero)]);
    assert!(in_pool(&w, hero));
    assert_eq!(pool(&w), [hero, f]);

    let mut w = World::default();
    let hero = w.hero();
    assert_eq!(members(&w), [hero]);
    call(&mut w, hero, REMOVE_FROM_PARTY, &[O(hero)]);
    assert_eq!(members(&w), [hero]);
    assert_eq!(pool(&w), [hero]);
    assert!(in_party(&w, hero));
}

/// SetFollowerState's handler (0x0065E6E0) pops the object (0x0065E732), then the state (0x0065E750), and with the
/// client's party calls `ScriptBackend::SetFollowerState` with both (CALL 0x0063B9A0 at 0x0065E9B4), the state as
/// given: ACTIVE puts a newcomer in the pool and the active party, AVAILABLE parks a member in the pool, and 0 then
/// takes it out of the pool.
#[test]
fn set_follower_state_0x0065e6e0_passes_the_state_as_given() {
    let mut w = World::default();
    let hero = w.hero();
    let g = newcomer(&mut w, "g");
    call(&mut w, hero, SET_FOLLOWER_STATE, &[O(g), I(ACTIVE)]);
    assert_eq!(follower_state(&w, g), ACTIVE);
    assert!(in_pool(&w, g));
    assert_eq!(members(&w), [hero, g]);
    call(&mut w, hero, SET_FOLLOWER_STATE, &[O(g), I(AVAILABLE)]);
    assert_eq!(follower_state(&w, g), AVAILABLE);
    assert!(in_pool(&w, g));
    assert!(!in_party(&w, g));
    call(&mut w, hero, SET_FOLLOWER_STATE, &[O(g), I(0)]);
    assert!(!in_pool(&w, g));
    assert_eq!(follower_state(&w, g), 0);
    assert_eq!(members(&w), [hero]);
}

/// 0x0065E6E0's telemetry branch (the pool join 'FJON' and leave 'FLEV' kinds) always ends at the call
/// (0x0065E9A8): a join and a leave by the script leave the party just as `ScriptBackend::SetFollowerState` alone
/// does.
#[test]
fn set_follower_state_0x0065e6e0_ends_as_set_follower_state_alone() {
    let ends = |states: &[i32], by_script: bool| {
        let mut w = World::default();
        let hero = w.hero();
        let g = newcomer(&mut w, "g");
        for &s in states {
            if by_script {
                call(&mut w, hero, SET_FOLLOWER_STATE, &[O(g), I(s)]);
            } else {
                set_follower_state(&mut w, g, s);
            }
        }
        (members(&w), pool(&w), follower_state(&w, g), in_pool(&w, g))
    };
    for states in [&[ACTIVE][..], &[ACTIVE, 0], &[AVAILABLE], &[ACTIVE, AVAILABLE, ACTIVE]] {
        assert_eq!(ends(states, true), ends(states, false), "states {states:?}");
    }
}

#[test]
fn unavailable_and_suspended_followers_stay_in_the_pool() {
    let mut w = World::default();
    let hero = w.hero();
    let jowan = newcomer(&mut w, "bhm100cr_jowan");
    let lily = newcomer(&mut w, "bhm200cr_lily");
    call(&mut w, hero, SET_FOLLOWER_STATE, &[O(jowan), I(ACTIVE)]);
    call(&mut w, hero, SET_FOLLOWER_STATE, &[O(lily), I(ACTIVE)]);
    // JOWAN_BETRAYED: both UNAVAILABLE, out of the party, in its pool still; one SUSPENDED
    // alike. LOADING (6) changes nothing; INVALID takes it out of the pool.
    call(&mut w, hero, SET_FOLLOWER_STATE, &[O(jowan), I(UNAVAILABLE)]);
    call(&mut w, hero, SET_FOLLOWER_STATE, &[O(lily), I(SUSPENDED)]);
    assert_eq!(members(&w), [hero]);
    assert_eq!(
        call(&mut w, hero, GET_PARTY_POOL_LIST, &[]),
        [Value::array(OBJECTS, vec![O(hero), O(jowan), O(lily)])]
    );
    call(&mut w, hero, SET_FOLLOWER_STATE, &[O(lily), I(6)]);
    assert_eq!(call(&mut w, hero, GET_FOLLOWER_STATE, &[O(lily)]), [I(SUSPENDED)]);
    call(&mut w, hero, SET_FOLLOWER_STATE, &[O(jowan), I(0)]);
    assert_eq!(pool(&w), [hero, lily]);
}

#[test]
fn a_follower_joining_the_active_party_takes_the_party_group() {
    // #68: Alistair's template is GROUP_NEUTRAL, WR_SetFollowerState's other states give
    // GROUP_FRIENDLY, and joining the active party (0x00637560) gives the party's group, so
    // what is hostile to the hero (the Wilds' wolves, group 4) is hostile to him and his AI
    // finds enemies to fight.
    let group = crate::game::combat::perception::group;
    let mut w = World::default();
    let hero = w.hero();
    let alistair = newcomer(&mut w, "gen00fl_alistair");
    w.set_group_hostility(0, 4, 1);
    call(&mut w, hero, SET_FOLLOWER_STATE, &[O(alistair), I(AVAILABLE)]);
    call(&mut w, hero, SET_GROUP_ID, &[O(alistair), I(2)]);
    assert!(!w.hostile(group(&w, alistair), 4));
    call(&mut w, hero, SET_FOLLOWER_STATE, &[O(alistair), I(ACTIVE)]);
    assert_eq!(group(&w, alistair), 0);
    assert!(w.hostile(group(&w, alistair), 4));
    // Already a member: a script's SetGroupId stands through ACTIVE again (the join skips a
    // creature already in the party's lists).
    call(&mut w, hero, SET_GROUP_ID, &[O(alistair), I(5)]);
    call(&mut w, hero, SET_FOLLOWER_STATE, &[O(alistair), I(ACTIVE)]);
    assert_eq!(group(&w, alistair), 5);
    // Out of the party again, the scripts' own group (FRIENDLY) is theirs to set.
    call(&mut w, hero, SET_GROUP_ID, &[O(alistair), I(2)]);
    call(&mut w, hero, SET_FOLLOWER_STATE, &[O(alistair), I(UNAVAILABLE)]);
    assert_eq!(group(&w, alistair), 2);
}
