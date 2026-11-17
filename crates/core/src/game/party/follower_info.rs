//! `FollowerInfo`, the record the party keeps beside each pool member: sub-state, locked, follow-the-leader.

use crate::game::party::membership::in_pool;
use crate::world::World;

/// Whether a creature has an entry in the party's follower map (the exe's party+0x2A8, which
/// holds the sub-state, the lock and follow-the-leader): a member of the pool, whose adder
/// (0x0063A020) makes the entries and whose erase (0x0063B8B0, SetFollowerState INVALID) drops
/// them (DAOLib dev/PARTY.md).
pub(super) fn has_follower_entry(world: &World, o: u32) -> bool {
    in_pool(world, o)
}

/// `ScriptBackend::ForScript_SetFollowerSubState` (0x00632880): the follower map's entry of the creature (party+0x2A8, found
/// at 0x006328A7) has its sub-state (+4) made the value given, any int (0x006328D5); with no entry nothing is written and
/// none is made (0x006328C3). Called by the script command (0x0065EAB5) and by a creature's load (`CCCreature::LoadFromStruct`
/// 0x006BE980, 0x006BEC1B, after its follower state is restored, so a creature the save left outside the pool keeps none).
pub fn for_script_set_follower_sub_state(world: &mut World, o: u32, sub_state: i32) {
    if has_follower_entry(world, o)
        && let Some(c) = world.get_mut(o)
    {
        c.state.insert("follower_substate", sub_state); // 0x006328D5
    }
}

/// `ScriptBackend::ForScript_SetFollowerLocked` (0x00632950): the follower map's entry of the creature (party+0x2A8, found at
/// 0x00632977) has its locked byte (+8) made the flag given (0x006329A5); with no entry nothing is written and none is made
/// (0x00632993). Both callers pass a bool: the script command its int's `SETNZ` (0x0065EBA4), a creature's load
/// (`CCCreature::LoadFromStruct` 0x006BE980) its saved byte's (0x006BEC47, the CALL at 0x006BEC55, after its follower state is
/// restored).
pub fn for_script_set_follower_locked(world: &mut World, o: u32, locked: bool) {
    if has_follower_entry(world, o)
        && let Some(c) = world.get_mut(o)
    {
        c.state.insert("follower_locked", locked.into()); // 0x006329A5
    }
}

/// `ScriptBackend::ForScript_SetFollowPartyLeader` (0x00632A20): the follower map's entry of the creature (party+0x2A8, found
/// at 0x00632A47) has its follow-the-leader byte (+9) made the flag given (0x00632A75); with no entry nothing is written and
/// none is made (0x00632A63). Both callers pass a bool: the script command its int's non-zero, a creature's load
/// (`CCCreature::LoadFromStruct` 0x006BE980) its saved byte's (`SETNZ` at 0x006BEC7B, the CALL at 0x006BEC89, after its
/// follower state is restored).
pub fn for_script_set_follow_party_leader(world: &mut World, o: u32, follow: bool) {
    if has_follower_entry(world, o)
        && let Some(c) = world.get_mut(o)
    {
        c.state.insert("follow_party_leader", follow.into()); // 0x00632A75
    }
}

/// `ScriptBackend::ForScript_GetFollowPartyLeader` (0x00632A80): the follower map's entry of the creature (party+0x2A8, found
/// at 0x00632AAA) answers its follow-the-leader byte (+9, 0x00632AD4); with no entry, TRUE (`MOV BL,1` at 0x00632A92). Read by
/// the script command (0x0065EBC0) and by the follow's update (`PartyFollow::Update` 0x00760DC0).
pub fn for_script_get_follow_party_leader(world: &World, o: u32) -> bool {
    if !has_follower_entry(world, o) {
        return true; // 0x00632AE0
    }
    world
        .get(o)
        .and_then(|c| c.state.get("follow_party_leader"))
        .is_none_or(|&f| f != 0) // 0x00632AD4; an entry is made with it 1 (0x0063A0D5)
}

/// #34: the follower map's values a new entry starts with (0x0063A0D5/0x0063A0D9: follow 1, locked
/// 0; the sub-state 0), and the tactics object a creature gets with it (0x0063A100) or loses with
/// it (0x006A3710): both made anew when a creature joins the pool and when it leaves it.
pub(super) fn renew_follower_entry(world: &mut World, o: u32) {
    if let Some(c) = world.get_mut(o) {
        for key in ["follow_party_leader", "follower_substate", "follower_locked"] {
            c.state.remove(key);
        }
        crate::game::combat::tactics::fresh_tactics(&mut c.creature);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::combat::tests::call;
    use crate::game::party::membership::AVAILABLE;
    use crate::game::party::membership::follower_state;
    use crate::game::party::membership::members;
    use crate::game::party::membership::pool;
    use crate::game::party::membership::set_follower_state;
    use crate::game::party::tests_support::hero_and_follower;
    use crate::math::Vec3;
    use crate::scripting::commands::names::GET_FOLLOW_PARTY_LEADER;
    use crate::scripting::commands::names::GET_FOLLOWER_SUB_STATE;
    use crate::scripting::commands::names::IS_FOLLOWER_LOCKED;
    use crate::scripting::commands::names::SET_FOLLOW_PARTY_LEADER;
    use crate::scripting::commands::names::SET_FOLLOWER_LOCKED;
    use crate::scripting::commands::names::SET_FOLLOWER_STATE;
    use crate::scripting::commands::names::SET_FOLLOWER_SUB_STATE;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value::Int as I;
    use crate::scripting::value::Value::Object as O;
    use crate::world::state::object::ObjectType;

    /// SetFollowerSubState (0x00632880) on a pool member: its entry's sub-state (+4) is the value, which GetFollowerSubState
    /// (0x006328E0) answers (`MOV [EAX+4],ECX` at 0x006328D5).
    #[test]
    fn for_script_set_follower_sub_state_0x00632880_writes_a_pool_members_entry() {
        let (mut w, hero, f) = hero_and_follower();
        call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(3)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(3)]);
        // The hero is in the pool, so it has an entry too.
        call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(hero), I(2)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(hero)]), [I(2)]);
    }

    /// GetFollowerSubState (0x006328E0) on a pool member, the hero among them: its entry's sub-state, the last set
    /// (`MOV EAX,[EAX+4]` at 0x00632933).
    #[test]
    fn for_script_get_follower_sub_state_0x006328e0_answers_the_entrys_sub_state() {
        let (mut w, hero, f) = hero_and_follower();
        call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(6)]);
        call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(-2)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(-2)]);
        call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(hero), I(8)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(hero)]), [I(8)]);
    }

    /// A pool member never given a sub-state answers 0: its entry is made with 0 (AddToPool 0x0063A020).
    #[test]
    fn for_script_get_follower_sub_state_0x006328e0_a_new_entry_answers_0() {
        let (mut w, hero, f) = hero_and_follower();
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(0)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(hero)]), [I(0)]);
    }

    /// A creature never in the pool has no entry: 0 (the miss at 0x00632925, `MOV EAX,EBP` at 0x0063293F).
    #[test]
    fn for_script_get_follower_sub_state_0x006328e0_no_entry_answers_0() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        // Even a value on the creature itself is not an entry's.
        w.get_mut(f).unwrap().state.insert("follower_substate", 5);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(0)]);
    }

    /// A creature that left the pool (SetFollowerState INVALID: RemoveFromPartyPool 0x0063B8B0 erases its entry) answers 0,
    /// whatever its sub-state was.
    #[test]
    fn for_script_get_follower_sub_state_0x006328e0_after_leaving_the_pool_answers_0() {
        let (mut w, hero, f) = hero_and_follower();
        call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(4)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(0)]);
        assert!(!in_pool(&w, f));
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(0)]);
    }

    /// An object that is not a creature, the invalid id and an id naming nothing: no entry, 0 (0x00632925).
    #[test]
    fn for_script_get_follower_sub_state_0x006328e0_a_non_creature_answers_0() {
        let mut w = World::default();
        let hero = w.hero();
        let thing = w.add(ObjectType::Placeable, "p", "", w.module(), Vec3::ZERO);
        for o in [thing, OBJECT_INVALID, 9999] {
            assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(o)]), [I(0)]);
        }
    }

    /// The script command pushes the one int (StackPushInteger 0x00A2D650 at 0x0065EA34), entry or none.
    #[test]
    fn for_script_get_follower_sub_state_0x006328e0_pushes_one_int() {
        let (mut w, hero, f) = hero_and_follower();
        call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(1)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]).len(), 1);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(9999)]).len(), 1);
    }

    /// SetFollowerLocked (0x00632950) on a pool member, the hero among them: the entry's locked byte (+8) is the flag, set
    /// and cleared, which IsFollowerLocked (0x006329B0) answers (`MOV [EAX+8],CL` at 0x006329A5).
    #[test]
    fn for_script_set_follower_locked_0x00632950_writes_a_pool_members_entry() {
        let (mut w, hero, f) = hero_and_follower();
        for o in [f, hero] {
            call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(o), I(1)]);
            assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(o)]), [I(1)]);
            call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(o), I(0)]);
            assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(o)]), [I(0)]);
        }
    }

    /// The script command's int is a bool (`SETNZ` at 0x0065EBA4): any non-zero locks, as 1; 0 unlocks.
    #[test]
    fn for_script_set_follower_locked_0x00632950_the_commands_int_is_a_bool() {
        let (mut w, hero, f) = hero_and_follower();
        for v in [1, -1, 256, i32::MAX, i32::MIN] {
            call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(f), I(0)]);
            call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(f), I(v)]);
            assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(f)]), [I(1)], "{v}");
        }
    }

    /// A creature with no entry (outside the pool) gets nothing (`JZ` at 0x00632993): no flag is kept for it, so it still
    /// answers 0 once it joins the pool and its entry is made.
    #[test]
    fn for_script_set_follower_locked_0x00632950_writes_nothing_without_an_entry() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        for_script_set_follower_locked(&mut w, f, true);
        call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(f), I(1)]);
        assert!(!w.get(f).unwrap().state.contains_key("follower_locked"));
        assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(f)]), [I(0)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(AVAILABLE)]);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(f)]), [I(0)]);
    }

    /// Only +8 is written (0x006329A5): the entry's sub-state and follow-the-leader flag, the follower state and the pool
    /// stay as they were.
    #[test]
    fn for_script_set_follower_locked_0x00632950_leaves_sub_state_and_follow() {
        let (mut w, hero, f) = hero_and_follower();
        call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(7)]);
        call(&mut w, hero, SET_FOLLOW_PARTY_LEADER, &[O(f), I(0)]);
        let before = (pool(&w), members(&w), follower_state(&w, f));
        call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(f), I(1)]);
        assert_eq!((pool(&w), members(&w), follower_state(&w, f)), before);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(7)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(f)]), [I(0)]);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(f)]), [I(1)]);
    }

    /// A creature load (`CCCreature::LoadFromStruct` 0x006BE980) calls it (0x006BEC55) with the saved byte as a bool
    /// (0x006BEC47) after the saved follower state is restored (0x006BEAA1): kept for a creature put in the pool, none for one
    /// left outside.
    #[test]
    fn for_script_set_follower_locked_0x00632950_a_load_keeps_it_only_in_the_pool() {
        let mut w = World::default();
        let pooled = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let outside = w.add(ObjectType::Creature, "b", "", w.module(), Vec3::ZERO);
        set_follower_state(&mut w, pooled, AVAILABLE);
        for_script_set_follower_locked(&mut w, pooled, true);
        for_script_set_follower_locked(&mut w, outside, true);
        assert_eq!(w.get(pooled).unwrap().state.get("follower_locked"), Some(&1));
        assert_eq!(w.get(outside).unwrap().state.get("follower_locked"), None);
    }

    /// IsFollowerLocked (0x006329B0) on a pool member, the hero among them: its entry's locked byte (+8), the last written
    /// (`MOV AL,[EAX+8]` at 0x00632A01).
    #[test]
    fn for_script_is_follower_locked_0x006329b0_answers_the_entrys_locked_byte() {
        let (mut w, hero, f) = hero_and_follower();
        for o in [f, hero] {
            for_script_set_follower_locked(&mut w, o, true);
            assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(o)]), [I(1)]);
            for_script_set_follower_locked(&mut w, o, false);
            assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(o)]), [I(0)]);
        }
    }

    /// A pool member never locked answers 0: its entry is made with the locked byte 0 (AddToPool 0x0063A020).
    #[test]
    fn for_script_is_follower_locked_0x006329b0_a_new_entry_answers_0() {
        let (mut w, hero, f) = hero_and_follower();
        assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(f)]), [I(0)]);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(hero)]), [I(0)]);
    }

    /// A creature with no entry answers 0 (the miss at 0x006329ED, `MOV AL,BL` at 0x00632A0D): one never in the pool, even
    /// with a value on the creature itself, and one that was locked and then left the pool (its entry erased).
    #[test]
    fn for_script_is_follower_locked_0x006329b0_no_entry_answers_0() {
        let (mut w, hero, f) = hero_and_follower();
        let outside = w.add(ObjectType::Creature, "o", "", w.module(), Vec3::ZERO);
        w.get_mut(outside).unwrap().state.insert("follower_locked", 1);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(outside)]), [I(0)]);
        call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(f), I(1)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(0)]);
        assert!(!in_pool(&w, f));
        assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(f)]), [I(0)]);
        // Rejoining makes a fresh entry, unlocked.
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(AVAILABLE)]);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(f)]), [I(0)]);
    }

    /// An object that is not a creature, the invalid id and an id naming nothing: no entry, 0, one int pushed.
    #[test]
    fn for_script_is_follower_locked_0x006329b0_a_non_creature_answers_0() {
        let mut w = World::default();
        let hero = w.hero();
        let thing = w.add(ObjectType::Placeable, "p", "", w.module(), Vec3::ZERO);
        for o in [thing, OBJECT_INVALID, 9999] {
            assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(o)]), [I(0)]);
        }
    }

    /// Asking reads only: the locked byte, sub-state (+4) and follow flag (+9) stay, and no entry is made for a creature
    /// outside the pool.
    #[test]
    fn for_script_is_follower_locked_0x006329b0_is_a_pure_read() {
        let (mut w, hero, f) = hero_and_follower();
        call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(5)]);
        call(&mut w, hero, SET_FOLLOW_PARTY_LEADER, &[O(f), I(0)]);
        call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(f), I(1)]);
        for _ in 0..2 {
            assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(f)]), [I(1)]);
        }
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(5)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(f)]), [I(0)]);
        let outside = w.add(ObjectType::Creature, "o", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(outside)]);
        assert!(!w.get(outside).unwrap().state.contains_key("follower_locked"));
        assert!(!in_pool(&w, outside));
    }

    /// GetFollowPartyLeader (0x00632A80) on a pool member, the hero among them: its entry's follow byte (+9), the last
    /// written (`MOV AL,[EAX+9]` at 0x00632AD4), through the function and the script command alike.
    #[test]
    fn for_script_get_follow_party_leader_0x00632a80_answers_the_entrys_follow_byte() {
        let (mut w, hero, f) = hero_and_follower();
        for o in [f, hero] {
            for_script_set_follow_party_leader(&mut w, o, false);
            assert!(!for_script_get_follow_party_leader(&w, o));
            assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(o)]), [I(0)]);
            for_script_set_follow_party_leader(&mut w, o, true);
            assert!(for_script_get_follow_party_leader(&w, o));
            assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(o)]), [I(1)]);
        }
    }

    /// A pool member never given the flag answers 1: its entry is made with the byte 1 (0x0063A0D5).
    #[test]
    fn for_script_get_follow_party_leader_0x00632a80_a_new_entry_answers_1() {
        let (mut w, hero, f) = hero_and_follower();
        for o in [f, hero] {
            assert!(for_script_get_follow_party_leader(&w, o));
            assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(o)]), [I(1)]);
        }
    }

    /// No entry, TRUE (`MOV BL,1` at 0x00632A92, the miss at 0x00632AC6): a creature never in the pool though a 0 is stored on
    /// it, one that cleared its flag and left the pool, a placeable, the invalid id and one naming nothing.
    #[test]
    fn for_script_get_follow_party_leader_0x00632a80_no_entry_answers_1() {
        let (mut w, hero, f) = hero_and_follower();
        let outside = w.add(ObjectType::Creature, "o", "", w.module(), Vec3::ZERO);
        w.get_mut(outside).unwrap().state.insert("follow_party_leader", 0);
        for_script_set_follow_party_leader(&mut w, f, false);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(0)]);
        assert!(!in_pool(&w, f));
        let thing = w.add(ObjectType::Placeable, "p", "", w.module(), Vec3::ZERO);
        w.get_mut(thing).unwrap().state.insert("follow_party_leader", 0);
        for o in [outside, f, thing, OBJECT_INVALID, 9999] {
            assert!(for_script_get_follow_party_leader(&w, o), "{o}");
            assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(o)]), [I(1)], "{o}");
        }
    }

    /// Asking reads only: the follow byte, sub-state (+4) and locked byte (+8) stay, and no entry is made for a creature
    /// outside the pool.
    #[test]
    fn for_script_get_follow_party_leader_0x00632a80_is_a_pure_read() {
        let (mut w, hero, f) = hero_and_follower();
        call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(5)]);
        call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(f), I(1)]);
        call(&mut w, hero, SET_FOLLOW_PARTY_LEADER, &[O(f), I(0)]);
        let before = (pool(&w), members(&w), follower_state(&w, f));
        for _ in 0..2 {
            assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(f)]), [I(0)]);
        }
        assert_eq!((pool(&w), members(&w), follower_state(&w, f)), before);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(5)]);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(f)]), [I(1)]);
        let outside = w.add(ObjectType::Creature, "o", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(outside)]);
        assert!(!w.get(outside).unwrap().state.contains_key("follow_party_leader"));
        assert!(!in_pool(&w, outside));
    }

    /// SetFollowPartyLeader (0x00632A20) on a pool member, the hero among them: the entry's follow byte (+9) is the flag,
    /// cleared and set, which GetFollowPartyLeader (0x00632A80) answers (`MOV [EAX+9],CL` at 0x00632A75).
    #[test]
    fn for_script_set_follow_party_leader_0x00632a20_writes_a_pool_members_entry() {
        let (mut w, hero, f) = hero_and_follower();
        for o in [f, hero] {
            for_script_set_follow_party_leader(&mut w, o, false);
            assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(o)]), [I(0)]);
            for_script_set_follow_party_leader(&mut w, o, true);
            assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(o)]), [I(1)]);
            call(&mut w, hero, SET_FOLLOW_PARTY_LEADER, &[O(o), I(0)]);
            assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(o)]), [I(0)]);
        }
    }

    /// The script command's int is a bool: any non-zero follows, stored as 1; 0 does not.
    #[test]
    fn for_script_set_follow_party_leader_0x00632a20_the_commands_int_is_a_bool() {
        let (mut w, hero, f) = hero_and_follower();
        for v in [1, -1, 256, i32::MAX, i32::MIN] {
            call(&mut w, hero, SET_FOLLOW_PARTY_LEADER, &[O(f), I(0)]);
            call(&mut w, hero, SET_FOLLOW_PARTY_LEADER, &[O(f), I(v)]);
            assert_eq!(w.get(f).unwrap().state.get("follow_party_leader"), Some(&1), "{v}");
            assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(f)]), [I(1)], "{v}");
        }
    }

    /// No entry, nothing written and none made (`JZ` at 0x00632A63): a creature outside the pool, a placeable, the invalid
    /// id and one naming nothing still answer the default 1, and the creature, joining the pool, follows on its fresh entry.
    #[test]
    fn for_script_set_follow_party_leader_0x00632a20_writes_nothing_without_an_entry() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        let thing = w.add(ObjectType::Placeable, "p", "", w.module(), Vec3::ZERO);
        for o in [f, thing, OBJECT_INVALID, 9999] {
            for_script_set_follow_party_leader(&mut w, o, false);
            call(&mut w, hero, SET_FOLLOW_PARTY_LEADER, &[O(o), I(0)]);
            assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(o)]), [I(1)]);
        }
        for o in [f, thing] {
            assert!(!w.get(o).unwrap().state.contains_key("follow_party_leader"));
            assert!(!in_pool(&w, o));
        }
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(AVAILABLE)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(f)]), [I(1)]);
    }

    /// Only +9 is written (0x00632A75): the entry's sub-state (+4) and locked byte (+8), the follower state and the pool
    /// stay as they were, through the function and the script command alike.
    #[test]
    fn for_script_set_follow_party_leader_0x00632a20_leaves_sub_state_and_locked() {
        let (mut w, hero, f) = hero_and_follower();
        call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(7)]);
        call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(f), I(1)]);
        let before = (pool(&w), members(&w), follower_state(&w, f));
        for_script_set_follow_party_leader(&mut w, f, false);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(7)]);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(f)]), [I(1)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(f)]), [I(0)]);
        call(&mut w, hero, SET_FOLLOW_PARTY_LEADER, &[O(f), I(1)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(7)]);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(f)]), [I(1)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(f)]), [I(1)]);
        assert_eq!((pool(&w), members(&w), follower_state(&w, f)), before);
    }

    /// A creature load (`CCCreature::LoadFromStruct` 0x006BE980) calls it (0x006BEC89) with the saved byte as a bool
    /// (0x006BEC7B) after the saved follower state is restored: kept for a creature put in the pool, none for one left
    /// outside (which still answers the default 1).
    #[test]
    fn for_script_set_follow_party_leader_0x00632a20_a_load_keeps_it_only_in_the_pool() {
        let mut w = World::default();
        let hero = w.hero();
        let pooled = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let outside = w.add(ObjectType::Creature, "b", "", w.module(), Vec3::ZERO);
        set_follower_state(&mut w, pooled, AVAILABLE);
        for_script_set_follow_party_leader(&mut w, pooled, false);
        for_script_set_follow_party_leader(&mut w, outside, false);
        assert_eq!(w.get(pooled).unwrap().state.get("follow_party_leader"), Some(&0));
        assert_eq!(w.get(outside).unwrap().state.get("follow_party_leader"), None);
        assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(outside)]), [I(1)]);
    }

    /// Any int is stored as given: no clamp, no mapping (0x006328D1..0x006328D5).
    #[test]
    fn for_script_set_follower_sub_state_0x00632880_keeps_any_int() {
        let (mut w, hero, f) = hero_and_follower();
        for v in [-7, 0, 1000, i32::MAX, i32::MIN] {
            call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(v)]);
            assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(v)]);
        }
    }

    /// A creature with no entry (outside the pool) gets nothing (`JZ` at 0x006328C3): no sub-state is kept for it, so it
    /// still answers 0 once it joins the pool and its entry is made.
    #[test]
    fn for_script_set_follower_sub_state_0x00632880_writes_nothing_without_an_entry() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        for_script_set_follower_sub_state(&mut w, f, 5);
        assert!(!w.get(f).unwrap().state.contains_key("follower_substate"));
        call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(5)]);
        assert!(!w.get(f).unwrap().state.contains_key("follower_substate"));
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(0)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(AVAILABLE)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(0)]);
    }

    /// Only +4 is written (0x006328D5): the entry's lock and follow-the-leader flags stay as they were.
    #[test]
    fn for_script_set_follower_sub_state_0x00632880_leaves_lock_and_follow() {
        let (mut w, hero, f) = hero_and_follower();
        call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(f), I(1)]);
        call(&mut w, hero, SET_FOLLOW_PARTY_LEADER, &[O(f), I(0)]);
        call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(f), I(9)]);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER_LOCKED, &[O(f)]), [I(1)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOW_PARTY_LEADER, &[O(f)]), [I(0)]);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_SUB_STATE, &[O(f)]), [I(9)]);
    }

    /// A creature load (`CCCreature::LoadFromStruct` 0x006BE980) calls it (0x006BEC1B) after the saved follower state is
    /// restored (0x006BEAA1): a creature that state put in the pool keeps the saved sub-state, one it left outside keeps none.
    #[test]
    fn for_script_set_follower_sub_state_0x00632880_a_load_keeps_it_only_in_the_pool() {
        let mut w = World::default();
        let pooled = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let outside = w.add(ObjectType::Creature, "b", "", w.module(), Vec3::ZERO);
        set_follower_state(&mut w, pooled, AVAILABLE);
        for_script_set_follower_sub_state(&mut w, pooled, 4);
        for_script_set_follower_sub_state(&mut w, outside, 4);
        assert_eq!(w.get(pooled).unwrap().state.get("follower_substate"), Some(&4));
        assert_eq!(w.get(outside).unwrap().state.get("follower_substate"), None);
    }
}
