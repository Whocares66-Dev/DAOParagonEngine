use super::{newcomer, run};

use crate::ai::tactics::party_tactics::PartyTactics;
use crate::game::party::membership::{ACTIVE, AVAILABLE, follower_state, in_pool};
use crate::scripting::commands::names::{
    ADD_NON_PARTY_FOLLOWER, ADD_TACTIC_PRESET_ID, ADJUST_FOLLOWER_APPROVAL, GET_AUTO_LEVEL_FOLLOWERS,
    GET_FOLLOW_PARTY_LEADER, GET_FOLLOWER_APPROVAL, GET_FOLLOWER_STATE, GET_FOLLOWER_SUB_STATE, GET_MAIN_CONTROLLED,
    GET_NUM_TACTICS, GET_PARTY_LEADER, GET_PARTY_LIST, GET_PARTY_POOL_LIST, GET_PARTY_SIZE, GET_TACTIC_COMMAND,
    IS_CONTROLLED, IS_FOLLOWER, IS_FOLLOWER_LOCKED, IS_PARTY_AI_ENABLED, IS_TACTIC_ENABLED, REMOVE_FROM_PARTY,
    REMOVE_NON_PARTY_FOLLOWER, SET_CONTROLLABLE, SET_FOLLOW_PARTY_LEADER, SET_FOLLOWER_APPROVAL_DESCRIPTION,
    SET_FOLLOWER_APPROVAL_ENABLED, SET_FOLLOWER_LOCKED, SET_FOLLOWER_STATE, SET_FOLLOWER_SUB_STATE, SET_NUM_TACTICS,
    SET_PRIMARY_CONTROLLED,
};
use crate::scripting::value::OBJECTS;
use crate::scripting::value::Value;
use crate::scripting::value::Value::{Int as I, Object as O};
use crate::test_support::call;
use crate::world::World;

/// ISPARTYAIENABLED (0x0066AC60): `PartyTactics::Of` (0x007AD0D0) finds tactics for a pool member, active or at
/// camp, and its Enabled byte (+0x5C, read at 0x0066AC96) is pushed as 1 while the AI is on. A creature removed
/// from the pool has no tactics, so 0 though its AI was never switched off; joining again gives 1.
#[test]
fn ispartyaienabled_0x0066ac60_is_1_for_a_pool_member_with_ai_on() {
    let mut w = World::default();
    let hero = w.hero();
    let active = newcomer(&mut w, "a");
    let camp = newcomer(&mut w, "c");
    call(&mut w, hero, SET_FOLLOWER_STATE, &[O(active), I(ACTIVE)]);
    call(&mut w, hero, SET_FOLLOWER_STATE, &[O(camp), I(AVAILABLE)]);
    for o in [hero, active, camp] {
        assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(o)]), [I(1)], "creature {o}");
    }
    call(&mut w, hero, REMOVE_FROM_PARTY, &[O(active)]);
    assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(active)]), [I(0)]);
    call(&mut w, hero, SET_FOLLOWER_STATE, &[O(active), I(ACTIVE)]);
    assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(active)]), [I(1)]);
}

/// ISPARTYAIENABLED (0x0066AC60) pops one object (0x0066AC6F) and pushes one int (0x0066ACA5); asking changes
/// neither the switch nor the creature's place in the party.
#[test]
fn ispartyaienabled_0x0066ac60_pushes_one_int_and_changes_nothing() {
    let mut w = World::default();
    let hero = w.hero();
    let f = newcomer(&mut w, "f");
    call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(AVAILABLE)]);
    PartyTactics::of_mut(&mut w, f).unwrap().set_party_ai(false);
    let state = follower_state(&w, f);
    for _ in 0..2 {
        assert_eq!(run(&mut w, IS_PARTY_AI_ENABLED, 1, &[O(f), I(5)]).stack, [I(5), I(0)]);
    }
    assert!(!PartyTactics::of(&w, f).is_some_and(PartyTactics::party_ai));
    assert_eq!(follower_state(&w, f), state);
    assert!(in_pool(&w, f));
}

#[test]
fn followers_join_lead_and_approve() {
    let mut w = World::default();
    let hero = w.hero();
    let f = newcomer(&mut w, "follower");
    let party = |w: &mut World| call(w, hero, GET_PARTY_LIST, &[O(hero)]);
    assert_eq!(party(&mut w), [Value::array(OBJECTS, vec![O(hero)])]);
    // GETPARTYSIZE counts the same list.
    assert_eq!(call(&mut w, hero, GET_PARTY_SIZE, &[O(hero)]), [I(1)]);
    assert_eq!(call(&mut w, hero, IS_FOLLOWER, &[O(hero)]), [I(1)]);
    assert_eq!(call(&mut w, hero, IS_FOLLOWER, &[O(f)]), [I(0)]);
    // Not a member, still controlled (#34: SetSelection takes any creature); then back.
    call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(f)]);
    assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(f)]);
    assert_eq!(call(&mut w, hero, GET_PARTY_LEADER, &[]), [O(hero)]);
    call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(hero)]);
    assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(hero)]);
    // The hero is ACTIVE from the start (RewardXP's "is party member"); a follower INVALID
    // until set.
    assert_eq!(call(&mut w, hero, GET_FOLLOWER_STATE, &[O(hero)]), [I(ACTIVE)]);
    assert_eq!(call(&mut w, hero, GET_FOLLOWER_STATE, &[O(f)]), [I(0)]);
    call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(ACTIVE)]);
    assert_eq!(call(&mut w, hero, GET_FOLLOWER_STATE, &[O(f)]), [I(ACTIVE)]);
    assert_eq!(party(&mut w), [Value::array(OBJECTS, vec![O(hero), O(f)])]);
    call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(f)]);
    assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(f)]);
    assert_eq!(call(&mut w, hero, IS_CONTROLLED, &[O(f)]), [I(1)]);
    // Control doesn't move the leader (#34).
    assert_eq!(call(&mut w, hero, GET_PARTY_LEADER, &[]), [O(hero)]);
    // Leaving the party gives control back; it stays in the pool.
    call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(AVAILABLE)]);
    assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(hero)]);
    assert_eq!(
        call(&mut w, hero, GET_PARTY_POOL_LIST, &[]),
        [Value::array(OBJECTS, vec![O(hero), O(f)])]
    );
    // Disabled then enabled again, the record starts anew: approval 0 and no description (the approval's own
    // rules are setfollowerapprovalenabled's and adjustfollowerapproval's tests').
    call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
    call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(f), I(1234)]);
    call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(-30), I(1)]);
    call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(0)]);
    call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
    assert_eq!(call(&mut w, hero, GET_FOLLOWER_APPROVAL, &[O(f)]), [I(0)]);
    assert_eq!(crate::game::party::approval::approval_records(&w)[0].description, None);
    // Following outside the party: not for one in the pool; out of it, added and made
    // active. Removed, it stays active.
    assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(f)]), [I(0)]);
    call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(0)]);
    w.activity_mut(f).unwrap().active = false;
    assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(f)]), [I(1)]);
    assert!(w.activity(f).unwrap().active);
    assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(f)]), [I(0)]);
    call(&mut w, hero, REMOVE_NON_PARTY_FOLLOWER, &[O(f)]);
    assert!(w.party_state().membership.non_party().is_empty());
    assert!(w.activity(f).unwrap().active);
}

#[test]
fn sub_state_locked_following_and_control() {
    let mut w = World::default();
    let hero = w.hero();
    let a = newcomer(&mut w, "a");
    let b = newcomer(&mut w, "b");
    // Out of the pool, it has no follower entry: nothing is kept, the getters answer 0, and
    // GetFollowPartyLeader TRUE (Party.md).
    call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(a), I(4)]);
    call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(a), I(1)]);
    call(&mut w, hero, SET_FOLLOW_PARTY_LEADER, &[O(a), I(0)]);
    assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(a)]), [I(0)]);
    assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(a)]), [I(0)]);
    assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(a)]), [I(1)]);
    // In the pool, the sub-state and the lock round-trip.
    call(&mut w, hero, SET_FOLLOWER_STATE, &[O(a), I(AVAILABLE)]);
    call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(a), I(AVAILABLE)]);
    assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(a)]), [I(AVAILABLE)]);
    assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(a)]), [I(0)]);
    call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(a), I(1)]);
    assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(a)]), [I(1)]);
    // A new follower-map entry follows (#34: made with 1, 0x0063A0D5), in the party or not,
    // until told not to.
    assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(a)]), [I(1)]);
    call(&mut w, hero, SET_FOLLOWER_STATE, &[O(a), I(ACTIVE)]);
    call(&mut w, hero, SET_FOLLOWER_STATE, &[O(b), I(ACTIVE)]);
    assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(a)]), [I(1)]);
    call(&mut w, hero, SET_FOLLOW_PARTY_LEADER, &[O(a), I(0)]);
    assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(a)]), [I(0)]);
    // The primary controlled made uncontrollable gives control to the next controllable.
    call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(a)]);
    call(&mut w, hero, SET_CONTROLLABLE, &[O(b), I(0)]);
    call(&mut w, hero, SET_CONTROLLABLE, &[O(a), I(0)]);
    assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(hero)]);
    // SetPrimaryControlled makes it controllable again.
    call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(b)]);
    call(&mut w, hero, SET_CONTROLLABLE, &[O(hero), I(0)]);
    assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(b)]);
    assert_eq!(call(&mut w, hero, GET_AUTO_LEVEL_FOLLOWERS, &[]), [I(0)]);
}

#[test]
fn tactics_rules() {
    let mut w = World::default();
    let hero = w.hero();
    let f = newcomer(&mut w, "f");
    let stranger = newcomer(&mut w, "s");
    call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(ACTIVE)]);
    call(&mut w, hero, SET_NUM_TACTICS, &[O(f), I(3), I(0)]);
    // A row is in use only with a target, a condition and a command (written as the screen writes them: the
    // scripts' write needs the tables).
    for (row, values) in [("0", ["1", "2", "3"]), ("1", ["1", "0", "3"])] {
        for (field, value) in ["Target", "Condition", "Command"].into_iter().zip(values) {
            crate::ai::tactics::screen::set_attribute(&mut w, f, &["TacticsList", row, field], value);
        }
    }
    assert_eq!(call(&mut w, hero, IS_TACTIC_ENABLED, &[O(f), I(1)]), [I(1)]);
    assert_eq!(call(&mut w, hero, IS_TACTIC_ENABLED, &[O(f), I(2)]), [I(0)]);
    // Off: no tactics counted, the rows kept.
    PartyTactics::of_mut(&mut w, f).unwrap().set_party_ai(false);
    assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(f)]), [I(0)]);
    assert_eq!(call(&mut w, hero, GET_NUM_TACTICS, &[O(f)]), [I(0)]);
    assert_eq!(call(&mut w, hero, IS_TACTIC_ENABLED, &[O(f), I(1)]), [I(1)]);
    PartyTactics::of_mut(&mut w, f).unwrap().set_party_ai(true);
    assert_eq!(call(&mut w, hero, GET_NUM_TACTICS, &[O(f)]), [I(3)]);
    // #34: one outside the pool has no tactics: 0 rows, nothing kept.
    call(&mut w, hero, SET_NUM_TACTICS, &[O(stranger), I(5), I(0)]);
    call(&mut w, hero, ADD_TACTIC_PRESET_ID, &[O(stranger), I(1)]);
    assert_eq!(call(&mut w, hero, GET_NUM_TACTICS, &[O(stranger)]), [I(0)]);
    assert_eq!(call(&mut w, hero, GET_TACTIC_COMMAND, &[O(stranger), I(1)]), [I(0)]);
    // Joining the pool, a new object: 4 rows, on; leaving it (INVALID), dropped; back, anew.
    call(&mut w, hero, SET_FOLLOWER_STATE, &[O(stranger), I(AVAILABLE)]);
    assert_eq!(call(&mut w, hero, GET_NUM_TACTICS, &[O(stranger)]), [I(4)]);
    assert_eq!(call(&mut w, hero, GET_NUM_TACTICS, &[O(hero)]), [I(4)]);
    call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(0)]);
    assert_eq!(call(&mut w, hero, GET_NUM_TACTICS, &[O(f)]), [I(0)]);
    assert_eq!(call(&mut w, hero, IS_TACTIC_ENABLED, &[O(f), I(1)]), [I(0)]);
    call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(ACTIVE)]);
    assert_eq!(call(&mut w, hero, GET_NUM_TACTICS, &[O(f)]), [I(4)]);
    assert_eq!(call(&mut w, hero, GET_TACTIC_COMMAND, &[O(f), I(1)]), [I(0)]);
}
