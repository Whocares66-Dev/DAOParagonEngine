//! The party's `ScriptCommand` handlers, by number.

use crate::scripting::commands::Functions;
use crate::scripting::commands::names::ADD_CREATURE_MONEY;
use crate::scripting::commands::names::ADD_NON_PARTY_FOLLOWER;
use crate::scripting::commands::names::ADD_TO_PARTY;
use crate::scripting::commands::names::ADJUST_FOLLOWER_APPROVAL;
use crate::scripting::commands::names::END_HEARTBEAT;
use crate::scripting::commands::names::GET_AUTO_LEVEL_FOLLOWERS;
use crate::scripting::commands::names::GET_CREATURE_MONEY;
use crate::scripting::commands::names::GET_FOLLOW_PARTY_LEADER;
use crate::scripting::commands::names::GET_FOLLOWER_APPROVAL;
use crate::scripting::commands::names::GET_FOLLOWER_SUB_STATE;
use crate::scripting::commands::names::GET_FOLLOWER_WOULD_BE_LOCATION;
use crate::scripting::commands::names::GET_MAIN_CONTROLLED;
use crate::scripting::commands::names::INIT_HEARTBEAT;
use crate::scripting::commands::names::IS_FOLLOWER_LOCKED;
use crate::scripting::commands::names::IS_PARTY_AI_ENABLED;
use crate::scripting::commands::names::REMOVE_FROM_PARTY;
use crate::scripting::commands::names::REMOVE_NON_PARTY_FOLLOWER;
use crate::scripting::commands::names::SET_CONTROLLABLE;
use crate::scripting::commands::names::SET_CREATURE_MONEY;
use crate::scripting::commands::names::SET_FOLLOW_PARTY_LEADER;
use crate::scripting::commands::names::SET_FOLLOWER_APPROVAL_DESCRIPTION;
use crate::scripting::commands::names::SET_FOLLOWER_APPROVAL_ENABLED;
use crate::scripting::commands::names::SET_FOLLOWER_LOCKED;
use crate::scripting::commands::names::SET_FOLLOWER_STATE;
use crate::scripting::commands::names::SET_FOLLOWER_SUB_STATE;
use crate::scripting::commands::names::SET_PARTY_LEADER;
use crate::scripting::commands::names::SET_PRIMARY_CONTROLLED;
use crate::scripting::machine::Machine;

impl Functions<'_> {
    pub(crate) fn state(&self, o: u32, key: &str, default: i32) -> i32 {
        self.world
            .get(o)
            .and_then(|o| o.state.get(key))
            .copied()
            .unwrap_or(default)
    }

    pub(super) fn set_state(&mut self, o: u32, key: &'static str, v: i32) {
        if let Some(o) = self.world.get_mut(o) {
            o.state.insert(key, v);
        }
    }

    /// A party function by its number (one `handles` lists).
    pub(crate) fn party_function(&mut self, m: &mut Machine, command: u16, args: u8) -> Result<(), String> {
        match command {
            GET_CREATURE_MONEY => self.get_creature_money(m),
            SET_CREATURE_MONEY => self.set_creature_money(m),
            ADD_CREATURE_MONEY => self.add_creature_money(m),
            GET_MAIN_CONTROLLED => self.get_main_controlled(m),
            SET_PRIMARY_CONTROLLED => self.set_primary_controlled(m),
            SET_PARTY_LEADER => self.set_party_leader(m),
            SET_CONTROLLABLE => self.set_controllable(m),
            GET_AUTO_LEVEL_FOLLOWERS => self.get_auto_level_followers(m),
            SET_FOLLOWER_STATE => self.set_follower_state_command(m),
            GET_FOLLOWER_SUB_STATE => self.get_follower_sub_state(m),
            IS_FOLLOWER_LOCKED => self.is_follower_locked(m),
            SET_FOLLOWER_SUB_STATE => self.set_follower_sub_state(m),
            SET_FOLLOWER_LOCKED => self.set_follower_locked(m),
            GET_FOLLOW_PARTY_LEADER => self.get_follow_party_leader(m),
            SET_FOLLOW_PARTY_LEADER => self.set_follow_party_leader(m),
            GET_FOLLOWER_APPROVAL => self.get_follower_approval(m),
            ADJUST_FOLLOWER_APPROVAL => self.adjust_follower_approval(m, args),
            SET_FOLLOWER_APPROVAL_ENABLED => self.set_follower_approval_enabled(m),
            SET_FOLLOWER_APPROVAL_DESCRIPTION => self.set_follower_approval_description(m),
            ADD_NON_PARTY_FOLLOWER => self.add_non_party_follower(m),
            REMOVE_NON_PARTY_FOLLOWER => self.remove_non_party_follower(m),
            ADD_TO_PARTY => self.add_to_party(m),
            REMOVE_FROM_PARTY => self.remove_from_party(m),
            GET_FOLLOWER_WOULD_BE_LOCATION => self.get_follower_would_be_location(m),
            IS_PARTY_AI_ENABLED => self.is_party_ai_enabled(m),
            INIT_HEARTBEAT => self.init_heartbeat(m),
            END_HEARTBEAT => self.end_heartbeat(m),
            _ => unreachable!("handles() lists only these"),
        }
    }
}

/// The arguments the party functions take (script.ldf).
pub(crate) fn handles(command: u16) -> bool {
    match command {
        GET_MAIN_CONTROLLED | GET_AUTO_LEVEL_FOLLOWERS => true, // GetMainControlled, GetAutoLevelFollowers
        IS_FOLLOWER_LOCKED | GET_FOLLOW_PARTY_LEADER => true,   // IsFollowerLocked, GetFollowPartyLeader
        // SetFollowerSubState, SetFollowerLocked, SetFollowPartyLeader, SetControllable
        SET_FOLLOWER_SUB_STATE | SET_FOLLOWER_LOCKED | SET_FOLLOW_PARTY_LEADER | SET_CONTROLLABLE => true,
        // GetCreatureMoney, SetPrimaryControlled, SetPartyLeader, GetFollowerSubState,
        // GetFollowerApproval, AddNonPartyFollower, RemoveNonPartyFollower,
        // GetFollowerWouldBeLocation, IsPartyAIEnabled, EndHeartbeat
        GET_CREATURE_MONEY
        | SET_PRIMARY_CONTROLLED
        | SET_PARTY_LEADER
        | GET_FOLLOWER_SUB_STATE
        | GET_FOLLOWER_APPROVAL
        | ADD_NON_PARTY_FOLLOWER
        | REMOVE_NON_PARTY_FOLLOWER
        | GET_FOLLOWER_WOULD_BE_LOCATION
        | IS_PARTY_AI_ENABLED
        | END_HEARTBEAT => true,
        REMOVE_FROM_PARTY => true, // RemoveFromParty, not in script.ldf (the exe's registration)
        ADD_TO_PARTY => true,      // AddToParty, not in script.ldf (the exe's registration)
        // SetFollowerState, SetFollowerApprovalEnabled, SetFollowerApprovalDescription,
        // InitHeartbeat
        SET_FOLLOWER_STATE | SET_FOLLOWER_APPROVAL_ENABLED | SET_FOLLOWER_APPROVAL_DESCRIPTION | INIT_HEARTBEAT => true,
        ADD_CREATURE_MONEY | SET_CREATURE_MONEY | ADJUST_FOLLOWER_APPROVAL => true, // AddCreatureMoney, SetCreatureMoney, AdjustFollowerApproval
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::combat::tests::call;
    use crate::game::party::approval::approval_records;
    use crate::game::party::approval::for_script_get_follower_approval;
    use crate::game::party::membership::ACTIVE;
    use crate::game::party::membership::AVAILABLE;
    use crate::game::party::membership::LOCKED_ACTIVE;
    use crate::game::party::membership::SUSPENDED;
    use crate::game::party::membership::UNAVAILABLE;
    use crate::game::party::membership::add_non_party_follower;
    use crate::game::party::membership::get_party;
    use crate::game::party::membership::is_non_party_follower;
    use crate::game::party::membership::set_follower_state;
    use crate::game::party::tests_support::approval_of;
    use crate::game::party::tests_support::approving;
    use crate::game::party::tests_support::hero_and_follower;
    use crate::gui::interface_queues::take_approval_notices;
    use crate::math::Vec3;
    use crate::scripting::commands::names::GET_FOLLOWER_STATE;
    use crate::scripting::commands::names::IS_FOLLOWER;
    use crate::scripting::commands::party::tests_support::tests::{adjust_approval_on, approving_follower, record_ids};
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value;
    use crate::scripting::value::Value::Int as I;
    use crate::scripting::value::Value::Object as O;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// GetFollowerState (0x0065E670) with a party pushes the state 0x00632810 answers (CALL at 0x0065E6B6, pushed at
    /// 0x0065E6C4): a follower's state as stored, whichever it is.
    #[test]
    fn get_follower_state_0x0065e670_pushes_a_followers_stored_state() {
        let (mut w, hero, f) = hero_and_follower();
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_STATE, &[O(f)]), [I(ACTIVE)]);
        for state in [AVAILABLE, UNAVAILABLE, SUSPENDED] {
            set_follower_state(&mut w, f, state);
            assert_eq!(call(&mut w, hero, GET_FOLLOWER_STATE, &[O(f)]), [I(state)]);
        }
    }

    /// 0x0065E670 with a party: the hero never given a state pushes ACTIVE (its making's entry); a state a script
    /// sets on the hero is what is pushed after.
    #[test]
    fn get_follower_state_0x0065e670_pushes_the_heros_active_then_what_is_set() {
        let (mut w, hero, _) = hero_and_follower();
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_STATE, &[O(hero)]), [I(ACTIVE)]);
        set_follower_state(&mut w, hero, UNAVAILABLE);
        assert_eq!(call(&mut w, hero, GET_FOLLOWER_STATE, &[O(hero)]), [I(UNAVAILABLE)]);
    }

    /// 0x0065E670 with a party: OBJECT_INVALID, an id that is no object, a creature never given a state and a
    /// follower whose entry INVALID erased each push 0 (FOLLOWER_STATE_INVALID).
    #[test]
    fn get_follower_state_0x0065e670_pushes_0_for_an_id_with_no_entry() {
        let (mut w, hero, f) = hero_and_follower();
        let stranger = w.add(ObjectType::Creature, "stranger", "", w.module(), Vec3::ZERO);
        set_follower_state(&mut w, f, 0);
        for o in [OBJECT_INVALID, 9999, stranger, f] {
            assert_eq!(call(&mut w, hero, GET_FOLLOWER_STATE, &[O(o)]), [I(0)]);
        }
    }

    /// 0x0065E670 with no party (`g_clientExoApp`+0xD0's +0x58 null, the JZ at 0x0065E6AF): 0x00632810 is not asked and
    /// the 0 in ESI (0x0065E685) is pushed, for the hero and a follower with a stored state alike.
    #[test]
    fn get_follower_state_0x0065e670_pushes_0_with_no_party() {
        let (mut w, hero, f) = hero_and_follower();
        set_follower_state(&mut w, f, AVAILABLE);
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        for o in [hero, f, OBJECT_INVALID] {
            assert_eq!(call(&mut w, hero, GET_FOLLOWER_STATE, &[O(o)]), [I(0)]);
        }
    }

    /// 0x0065E670 pops one object (0x0065E687) and pushes one int (0x0065E6C4): a value beneath its argument is left
    /// where it was, under the answer, with a party and without.
    #[test]
    fn get_follower_state_0x0065e670_pops_one_object_and_pushes_one_int() {
        let run = |w: &mut World, hero: u32, cells: &[Value]| {
            let mut ops: Vec<crate::scripting::machine::Op> = cells
                .iter()
                .rev()
                .cloned()
                .map(crate::scripting::machine::Op::Const)
                .collect();
            ops.push(crate::scripting::machine::Op::Action {
                command: GET_FOLLOWER_STATE,
                args: 1,
            });
            ops.push(crate::scripting::machine::Op::Retn);
            let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
            let mut machine = crate::scripting::machine::Machine::default();
            machine.caller = hero;
            let result = machine.run(&script, &mut Functions::new(w));
            (result, machine.stack().to_vec())
        };
        let (mut w, hero, f) = hero_and_follower();
        set_follower_state(&mut w, f, AVAILABLE);
        let (result, stack) = run(&mut w, hero, &[O(f), I(5)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5), I(AVAILABLE)]);
        let party = w.party();
        w.destroy(party);
        let (result, stack) = run(&mut w, hero, &[O(f), I(5)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5), I(0)]);
    }

    /// IsFollower (0x00660CF0) with a party pushes IsInParty's answer (0x00631830 at 0x00660D2E): 1 for a follower
    /// set ACTIVE or LOCKED_ACTIVE.
    #[test]
    fn is_follower_0x00660cf0_pushes_1_for_an_active_member() {
        let (mut w, hero, f) = hero_and_follower();
        assert_eq!(call(&mut w, hero, IS_FOLLOWER, &[O(f)]), [I(1)]);
        set_follower_state(&mut w, f, LOCKED_ACTIVE);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER, &[O(f)]), [I(1)]);
    }

    /// 0x00660CF0: the hero, never given a state, is ACTIVE from its making and so in the party.
    #[test]
    fn is_follower_0x00660cf0_pushes_1_for_the_hero() {
        let mut w = World::default();
        let hero = w.hero();
        assert_eq!(call(&mut w, hero, IS_FOLLOWER, &[O(hero)]), [I(1)]);
    }

    /// 0x00660CF0: a creature outside the active party (never given a state, INVALID, AVAILABLE, UNAVAILABLE,
    /// SUSPENDED) pushes 0.
    #[test]
    fn is_follower_0x00660cf0_pushes_0_for_a_creature_not_in_the_party() {
        let (mut w, hero, f) = hero_and_follower();
        let stranger = w.add(ObjectType::Creature, "stranger", "", w.module(), Vec3::ZERO);
        assert_eq!(call(&mut w, hero, IS_FOLLOWER, &[O(stranger)]), [I(0)]);
        for state in [0, AVAILABLE, UNAVAILABLE, SUSPENDED] {
            set_follower_state(&mut w, f, state);
            assert_eq!(call(&mut w, hero, IS_FOLLOWER, &[O(f)]), [I(0)], "{state}");
        }
    }

    /// 0x00660CF0: a non-party follower (party +0x260) set ACTIVE is not on the active list IsInParty searches
    /// (+0x234), so 0 is pushed.
    #[test]
    fn is_follower_0x00660cf0_pushes_0_for_a_non_party_follower() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "npf", "", w.module(), Vec3::ZERO);
        assert!(add_non_party_follower(&mut w, f));
        set_follower_state(&mut w, f, ACTIVE);
        assert!(is_non_party_follower(&w, f));
        assert_eq!(call(&mut w, hero, IS_FOLLOWER, &[O(f)]), [I(0)]);
    }

    /// 0x00660CF0 with no client party (`g_clientExoApp`+0xD0's +0x58 null, the JZs at 0x00660D20 and 0x00660D27):
    /// IsInParty is not asked and the 0 in ESI (0x00660CFD) is pushed, for the hero and an active follower alike.
    #[test]
    fn is_follower_0x00660cf0_pushes_0_with_no_party() {
        let (mut w, hero, f) = hero_and_follower();
        assert_eq!(call(&mut w, hero, IS_FOLLOWER, &[O(f)]), [I(1)]);
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        for o in [hero, f] {
            assert_eq!(call(&mut w, hero, IS_FOLLOWER, &[O(o)]), [I(0)]);
        }
    }

    /// 0x00660CF0: OBJECT_INVALID and an id that is no object push 0.
    #[test]
    fn is_follower_0x00660cf0_pushes_0_for_no_object() {
        let (mut w, hero, _) = hero_and_follower();
        for o in [OBJECT_INVALID, 9999] {
            assert_eq!(call(&mut w, hero, IS_FOLLOWER, &[O(o)]), [I(0)]);
        }
    }

    /// 0x00660CF0 pops one object (0x00660CFF) and pushes one int (0x00660D3C): the cell beneath is left under the
    /// answer, with a party and without.
    #[test]
    fn is_follower_0x00660cf0_pops_one_object_and_pushes_one_int() {
        let run = |w: &mut World, hero: u32, cells: &[Value]| {
            let mut ops: Vec<crate::scripting::machine::Op> = cells
                .iter()
                .rev()
                .cloned()
                .map(crate::scripting::machine::Op::Const)
                .collect();
            ops.push(crate::scripting::machine::Op::Action {
                command: IS_FOLLOWER,
                args: 1,
            });
            ops.push(crate::scripting::machine::Op::Retn);
            let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
            let mut machine = crate::scripting::machine::Machine::default();
            machine.caller = hero;
            let result = machine.run(&script, &mut Functions::new(w));
            (result, machine.stack().to_vec())
        };
        let (mut w, hero, f) = hero_and_follower();
        let (result, stack) = run(&mut w, hero, &[O(f), I(5)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5), I(1)]);
        let party = w.party();
        w.destroy(party);
        let (result, stack) = run(&mut w, hero, &[O(f), I(5)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5), I(0)]);
    }

    /// The journal's conversations: lines go to the newest record, none without one, the player's with speaker 0, and the
    /// 26th record lets the oldest go (Journal+0x19C = 25, 0x006F4A40).
    #[test]
    fn the_journal_keeps_25_conversations_newest_first() {
        let mut j = crate::world::plots::journal::Journal::default();
        j.add_conversation_line(5, 6);
        assert!(j.conversations.is_empty());
        j.begin_conversation();
        j.add_conversation_line(100, 7);
        j.add_player_line(8);
        assert_eq!(j.conversations, [vec![[100, 7, 0], [0, 8, 1]]]);
        for i in 0..30 {
            j.begin_conversation();
            j.add_conversation_line(i, i);
        }
        assert_eq!(j.conversations.len(), 25);
        assert_eq!(j.conversations[0], [[29, 29, 0]]);
        assert_eq!(j.conversations[24], [[5, 5, 0]]);
    }

    /// 0x0066112E-0x00661135: with no party, neither the approval nor a notice changes; the command answers 0.
    #[test]
    fn adjustfollowerapproval_0x006610d0_does_nothing_with_no_party() {
        let (mut w, _, f) = approving_follower();
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        let (r, _) = adjust_approval_on(&mut w, &[I(1), I(5), O(f)], 3);
        assert_eq!(r, Ok(()));
        assert_eq!(for_script_get_follower_approval(&w, f), 0);
        assert!(take_approval_notices(&mut w).is_empty());
    }

    /// 0x00661187 `XOR EAX,EAX`: once its values are popped the command answers 0 and pushes nothing, notice or not.
    #[test]
    fn adjustfollowerapproval_0x006610d0_returns_success_and_pushes_nothing() {
        let (mut w, _, f) = approving_follower();
        let (r, stack) = adjust_approval_on(&mut w, &[I(1), I(5), O(f)], 3);
        assert_eq!(r, Ok(()));
        assert!(stack.is_empty());
        let (r, stack) = adjust_approval_on(&mut w, &[I(0), I(5), O(OBJECT_INVALID)], 3);
        assert_eq!(r, Ok(()));
        assert!(stack.is_empty());
    }

    /// Runs GetFollowerApproval on a machine holding `stack` (its last cell on top), as the exe's handler is entered.
    fn get_approval_on(w: &mut World, stack: &[Value]) -> (Result<(), String>, Vec<Value>) {
        let mut m = Machine::default();
        for v in stack {
            m.push(v.clone());
        }
        let r = crate::scripting::machine::Host::call(
            &mut crate::scripting::commands::Functions::new(w),
            &mut m,
            GET_FOLLOWER_APPROVAL,
            1,
        );
        (r, m.stack().to_vec())
    }

    /// 0x0066119B-0x006611A4: the object's pop failing (an empty stack, an int where the object is) is 0xFFFFFD81, an error;
    /// nothing is pushed over what was there.
    #[test]
    fn getfollowerapproval_0x00661190_a_failed_pop_is_an_error_and_pushes_nothing() {
        let (mut w, _, _) = approving(30);
        let (r, stack) = get_approval_on(&mut w, &[]);
        assert!(r.is_err());
        assert!(stack.is_empty());
        let (r, _) = get_approval_on(&mut w, &[I(7)]);
        assert!(r.is_err());
    }

    /// 0x006611B3-0x006611BE: with no party the 0 set at 0x006611BA is pushed, though the follower's record holds 30.
    #[test]
    fn getfollowerapproval_0x00661190_answers_0_with_no_party() {
        let (mut w, _, f) = approving(30);
        assert_eq!(for_script_get_follower_approval(&w, f), 30);
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        let (r, stack) = get_approval_on(&mut w, &[O(f)]);
        assert_eq!(r, Ok(()));
        assert_eq!(stack, [I(0)]);
    }

    /// 0x006611C4: with a party the record's approval is pushed; a creature with no record, and an invalid id, answer 0.
    #[test]
    fn getfollowerapproval_0x00661190_answers_the_records_approval_or_0() {
        let (mut w, hero, f) = approving(-20);
        let other = w.add(ObjectType::Creature, "o", "", w.module(), Vec3::ZERO);
        assert_eq!(approval_of(&mut w, hero, f), [I(-20)]);
        assert_eq!(approval_of(&mut w, hero, other), [I(0)]);
        assert_eq!(approval_of(&mut w, hero, OBJECT_INVALID), [I(0)]);
    }

    /// Runs SetFollowerApprovalEnabled on a machine holding `stack` (its last cell on top), as the exe's handler is entered.
    fn set_approval_enabled_on(w: &mut World, stack: &[Value]) -> (Result<(), String>, Vec<Value>) {
        let mut m = Machine::default();
        for v in stack {
            m.push(v.clone());
        }
        let r = crate::scripting::machine::Host::call(
            &mut crate::scripting::commands::Functions::new(w),
            &mut m,
            SET_FOLLOWER_APPROVAL_ENABLED,
            2,
        );
        (r, m.stack().to_vec())
    }

    /// 0x006611FE-0x00661223: the object then the int; either pop failing is 0xFFFFFD81, an error, and no record is made.
    #[test]
    fn setfollowerapprovalenabled_0x006611f0_a_failed_pop_is_an_error_and_changes_nothing() {
        let mut w = World::default();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        let (r, _) = set_approval_enabled_on(&mut w, &[]);
        assert!(r.is_err());
        let (r, _) = set_approval_enabled_on(&mut w, &[O(f)]);
        assert!(r.is_err());
        // The int on top where the object is popped first.
        let (r, _) = set_approval_enabled_on(&mut w, &[O(f), I(1)]);
        assert!(r.is_err());
        assert!(record_ids(&w).is_empty());
    }

    /// 0x0066122B-0x00661232: with no party no record is made or deleted; the command answers 0.
    #[test]
    fn setfollowerapprovalenabled_0x006611f0_does_nothing_with_no_party() {
        let (mut w, _, f) = approving(30);
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        let (r, _) = set_approval_enabled_on(&mut w, &[I(0), O(f)]);
        assert_eq!(r, Ok(()));
        let (r, _) = set_approval_enabled_on(&mut w, &[I(1), O(g)]);
        assert_eq!(r, Ok(()));
        assert_eq!(record_ids(&w), [f as i32]);
        assert_eq!(for_script_get_follower_approval(&w, f), 30);
    }

    /// 0x00661248 `XOR EAX,EAX`: once both are popped the command answers 0 and pushes nothing, over the cells beneath.
    #[test]
    fn setfollowerapprovalenabled_0x006611f0_returns_success_and_pushes_nothing() {
        let mut w = World::default();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        let (r, stack) = set_approval_enabled_on(&mut w, &[I(5), I(1), O(f)]);
        assert_eq!(r, Ok(()));
        assert_eq!(stack, [I(5)]);
    }

    /// 0x006611D0-0x006611DE: once the object is popped exactly one int is pushed, over the cells beneath, and the command
    /// succeeds.
    #[test]
    fn getfollowerapproval_0x00661190_pushes_one_int_and_succeeds() {
        let (mut w, _, f) = approving(12);
        let (r, stack) = get_approval_on(&mut w, &[I(5), O(f)]);
        assert_eq!(r, Ok(()));
        assert_eq!(stack, [I(5), I(12)]);
    }

    /// Runs SetFollowerApprovalDescription on a machine holding `stack` (its last cell on top), as the exe's handler is
    /// entered.
    fn set_description_on(w: &mut World, stack: &[Value]) -> (Result<(), String>, Vec<Value>) {
        let mut m = Machine::default();
        for v in stack {
            m.push(v.clone());
        }
        let r = crate::scripting::machine::Host::call(
            &mut crate::scripting::commands::Functions::new(w),
            &mut m,
            SET_FOLLOWER_APPROVAL_DESCRIPTION,
            2,
        );
        (r, m.stack().to_vec())
    }

    /// 0x0066127F then 0x006612AB: the object is popped first, then the int; the handler pushes nothing.
    #[test]
    fn setfollowerapprovaldescription_0x00661250_pops_the_object_then_the_int() {
        let (mut w, _, f) = approving(0);
        let (r, stack) = set_description_on(&mut w, &[I(42), O(f)]);
        assert_eq!(r, Ok(()));
        assert!(stack.is_empty());
        assert_eq!(approval_records(&w), [(f as i32, 0, Some(42))]);
    }

    /// 0x00661288: either pop failing is 0xFFFFFD81, an error, and no description is written.
    #[test]
    fn setfollowerapprovaldescription_0x00661250_a_failed_pop_is_an_error_and_writes_nothing() {
        let (mut w, _, f) = approving(0);
        let (r, _) = set_description_on(&mut w, &[]);
        assert!(r.is_err());
        let (r, _) = set_description_on(&mut w, &[O(f)]);
        assert!(r.is_err());
        // The int on top where the object is popped first.
        let (r, _) = set_description_on(&mut w, &[O(f), I(42)]);
        assert!(r.is_err());
        assert_eq!(approval_records(&w), [(f as i32, 0, None)]);
    }

    /// 0x006612BA-0x006612C3: with no party nothing is written; the command answers 0.
    #[test]
    fn setfollowerapprovaldescription_0x00661250_writes_nothing_with_no_party() {
        let (mut w, _, f) = approving(30);
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        let (r, _) = set_description_on(&mut w, &[I(42), O(f)]);
        assert_eq!(r, Ok(()));
        assert_eq!(approval_records(&w), [(f as i32, 30, None)]);
    }
}

#[cfg(test)]
// The party's contracts: a follower's slot behind its leader (`CCParty::GetFollowerSlot` 0x00631D90) and the place the
// party asks for it (`GetFollowerWouldBeLocation` 0x00632640); when a follower sets off (`PartyFollow::ShouldMove`
// 0x00760980, `PartyFollow::Update` 0x00760DC0); and a player's group move (`CCParty::MoveGroupTo` 0x006389F0).
mod party_tests {
    use crate::game::party::membership::AVAILABLE;
    use crate::game::party::membership::set_follower_state;
    use crate::game::party::selection::selection;
    use crate::game::party::tests_support::party_of;
    use crate::math::Vec3;
    use crate::scripting::commands::Functions;
    use crate::scripting::commands::names::ADD_NON_PARTY_FOLLOWER;
    use crate::scripting::commands::names::SET_CONTROLLABLE;
    use crate::scripting::commands::names::SET_PARTY_LEADER;
    use crate::scripting::commands::names::SET_PRIMARY_CONTROLLED;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value::Int as I;
    use crate::scripting::value::Value::Object as O;
    use crate::test_support::call;
    use crate::test_support::creature;
    use crate::test_support::world;
    use crate::world::state::object::ObjectType;

    /// Runs AddNonPartyFollower on a machine holding `stack` (its last cell on top), as the exe's handler is entered.
    fn add_non_party_on(
        w: &mut crate::world::World,
        stack: &[crate::scripting::value::Value],
    ) -> (Result<(), String>, Vec<crate::scripting::value::Value>) {
        let mut m = crate::scripting::machine::Machine::default();
        for v in stack {
            m.push(v.clone());
        }
        let r = crate::scripting::machine::Host::call(&mut Functions::new(w), &mut m, ADD_NON_PARTY_FOLLOWER, 1);
        (r, m.stack().to_vec())
    }

    /// 0x00661387, 0x006613BE: one object popped, one int pushed over the cell beneath.
    #[test]
    fn add_non_party_follower_0x00661370_pops_one_object_and_pushes_one_int() {
        let (mut w, area) = world();
        let dog = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
        let (r, stack) = add_non_party_on(&mut w, &[I(7), O(dog)]);
        assert_eq!(r, Ok(()));
        assert_eq!(stack, [I(7), I(1)]);
        assert_eq!(w.party_state.non_party, [dog]);
    }

    /// 0x00661390: the pop failing (an empty stack, an int where the object is) is 0xFFFFFD81, an error; nothing is pushed
    /// or listed.
    #[test]
    fn add_non_party_follower_0x00661370_a_failed_pop_is_an_error_and_adds_nothing() {
        let (mut w, area) = world();
        let dog = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
        let (r, stack) = add_non_party_on(&mut w, &[]);
        assert!(r.is_err());
        assert!(stack.is_empty());
        let (r, _) = add_non_party_on(&mut w, &[I(dog as i32)]);
        assert!(r.is_err());
        assert!(w.party_state.non_party.is_empty());
    }

    /// 0x006613A0-0x006613A7: with no party the backend is not called: the 0 set at 0x00661385 is pushed, the creature is
    /// not listed and stays inactive.
    #[test]
    fn add_non_party_follower_0x00661370_answers_0_and_adds_nothing_with_no_party() {
        let (mut w, area) = world();
        let dog = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
        w.get_mut(dog).unwrap().active = false;
        let party = w.party();
        w.destroy(party);
        assert_eq!(crate::game::party::membership::get_party(&w), None);
        let (r, stack) = add_non_party_on(&mut w, &[O(dog)]);
        assert_eq!(r, Ok(()));
        assert_eq!(stack, [I(0)]);
        assert!(w.party_state.non_party.is_empty());
        assert!(!w.get(dog).unwrap().is_active());
    }

    /// Through the command, a creature already listed and a pool member both answer 0 and the list keeps one entry.
    #[test]
    fn add_non_party_follower_0x00661370_answers_0_for_one_listed_or_pooled() {
        let (mut w, area) = world();
        let hero = w.hero();
        let dog = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
        let f = creature(&mut w, area, 0, Vec3::new(4.0, 0.0, 0.0));
        set_follower_state(&mut w, f, AVAILABLE);
        assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(dog)]), [I(1)]);
        assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(dog)]), [I(0)]);
        assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(f)]), [I(0)]);
        assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(hero)]), [I(0)]);
        // GetCreatureById answers null for an object that is no creature (0x006342F8): the area.
        assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(area)]), [I(0)]);
        assert_eq!(w.party_state.non_party, [dog]);
    }

    /// `SetPartyLeader` (0x00636180, script command 625): the talk table's gender is set from the new leader, female when its gender
    /// byte is 2 (0x006361D5, `CTlkTable::SetGender`).
    #[test]
    fn set_party_leader_0x00636180_sets_the_talk_tables_gender_from_the_leader() {
        let (mut w, area) = world();
        let hero = w.hero();
        let woman = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        w.get_mut(woman).unwrap().state.insert("gender", 2);
        let man = creature(&mut w, area, 0, Vec3::new(2.0, 0.0, 0.0));
        w.get_mut(man).unwrap().state.insert("gender", 1);
        assert_eq!(w.party_state.talk_female, None);
        call(&mut w, hero, SET_PARTY_LEADER, &[O(woman)]);
        assert_eq!(w.party_state.talk_female, Some(true));
        assert_eq!(w.party_state.leader, woman);
        call(&mut w, hero, SET_PARTY_LEADER, &[O(man)]);
        assert_eq!(w.party_state.talk_female, Some(false));
    }

    /// Runs SetControllable on a machine holding `stack` (its last cell on top), as the exe's handler is entered.
    fn set_controllable_on(
        w: &mut crate::world::World,
        stack: &[crate::scripting::value::Value],
    ) -> (Result<(), String>, Vec<crate::scripting::value::Value>) {
        let mut m = crate::scripting::machine::Machine::default();
        for v in stack {
            m.push(v.clone());
        }
        let r = crate::scripting::machine::Host::call(&mut Functions::new(w), &mut m, SET_CONTROLLABLE, 2);
        (r, m.stack().to_vec())
    }

    /// 0x00660FFD-0x00661023: the object is popped first, the int second; either pop failing (0x00661006) is the error, and
    /// no creature's flag is written.
    #[test]
    fn setcontrollable_0x00660ff0_a_failed_pop_is_an_error_and_changes_nothing() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        // Nothing on the stack: the object's pop fails.
        let (r, _) = set_controllable_on(&mut w, &[]);
        assert!(r.is_err());
        // The object alone: the int's pop fails.
        let (r, _) = set_controllable_on(&mut w, &[O(c)]);
        assert!(r.is_err());
        assert!(!w.get(c).unwrap().state.contains_key("controllable"));
        // The int on top where the object is popped first: the object's pop fails.
        let (r, _) = set_controllable_on(&mut w, &[O(c), I(0)]);
        assert!(r.is_err());
        assert!(!w.get(c).unwrap().state.contains_key("controllable"));
    }

    /// 0x00661038-0x0066103D `CMP [ESP+4],0; SETNZ CL`: any non-zero int (-1, 2) makes the creature controllable, 0 does not.
    #[test]
    fn setcontrollable_0x00660ff0_any_non_zero_int_is_controllable() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let hero = w.hero();
        for v in [-1, 2, 1] {
            call(&mut w, hero, SET_CONTROLLABLE, &[O(c), I(0)]);
            assert_eq!(w.get(c).unwrap().state["controllable"], 0);
            call(&mut w, hero, SET_CONTROLLABLE, &[O(c), I(v)]);
            assert_eq!(w.get(c).unwrap().state["controllable"], 1, "int {v}");
        }
    }

    /// 0x0066102F-0x00661036: GetCreatureById finds no creature for a placeable or OBJECT_INVALID; nothing is written and the
    /// command still succeeds.
    #[test]
    fn setcontrollable_0x00660ff0_no_creature_does_nothing_and_succeeds() {
        let (mut w, area) = world();
        let door = w.add(ObjectType::Placeable, "door", "", area, Vec3::ZERO);
        let (r, _) = set_controllable_on(&mut w, &[I(0), O(door)]);
        assert_eq!(r, Ok(()));
        assert!(!w.get(door).unwrap().state.contains_key("controllable"));
        let (r, _) = set_controllable_on(&mut w, &[I(1), O(OBJECT_INVALID)]);
        assert_eq!(r, Ok(()));
    }

    /// 0x00661043: made uncontrollable, the controlled creature is deselected and the first living controllable member of the
    /// active party is selected (0x006A5F40); made controllable, only the flag changes and the selection stays.
    #[test]
    fn setcontrollable_0x00660ff0_uncontrollable_hands_control_on_controllable_only_sets_the_flag() {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        w.party_state.selection.clear();
        crate::game::party::selection::set_selection(&mut w, members[0], true);
        assert_eq!(crate::game::party::selection::controlled(&w), members[0]);
        call(&mut w, hero, SET_CONTROLLABLE, &[O(members[0]), I(1)]);
        assert_eq!(selection(&w), vec![members[0]], "controllable: the selection stays");
        call(&mut w, hero, SET_CONTROLLABLE, &[O(members[0]), I(0)]);
        assert_eq!(w.get(members[0]).unwrap().state["controllable"], 0);
        assert_eq!(crate::game::party::selection::controlled(&w), hero);
    }

    /// 0x00661048 `XOR EAX,EAX`: once both values are popped the command answers 0 and pushes nothing, creature or not.
    #[test]
    fn setcontrollable_0x00660ff0_returns_success_and_pushes_nothing() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let door = w.add(ObjectType::Placeable, "door", "", area, Vec3::ZERO);
        let (r, stack) = set_controllable_on(&mut w, &[I(1), O(c)]);
        assert_eq!(r, Ok(()));
        assert!(stack.is_empty());
        let (r, stack) = set_controllable_on(&mut w, &[I(1), O(door)]);
        assert_eq!(r, Ok(()));
        assert!(stack.is_empty());
    }

    /// Runs SetPrimaryControlled on a machine holding `stack` (its last cell on top), as the exe's handler is entered.
    fn set_primary_controlled_on(
        w: &mut crate::world::World,
        stack: &[crate::scripting::value::Value],
    ) -> (Result<(), String>, Vec<crate::scripting::value::Value>) {
        let mut m = crate::scripting::machine::Machine::default();
        for v in stack {
            m.push(v.clone());
        }
        let r = crate::scripting::machine::Host::call(&mut Functions::new(w), &mut m, SET_PRIMARY_CONTROLLED, 1);
        (r, m.stack().to_vec())
    }

    /// 0x0066105B-0x00661064: the object's pop failing (an empty stack, or an int where the object is) is 0xFFFFFD81, an
    /// error, and nothing is selected.
    #[test]
    fn setprimarycontrolled_0x00661050_a_failed_pop_is_an_error_and_changes_nothing() {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        let (r, _) = set_primary_controlled_on(&mut w, &[]);
        assert!(r.is_err());
        let (r, _) = set_primary_controlled_on(&mut w, &[I(members[0] as i32)]);
        assert!(r.is_err());
        assert_eq!(crate::game::party::selection::controlled(&w), hero);
    }

    /// 0x00661074-0x0066107D: with no party (GetParty answers 0) nothing is done: the flag is left and nobody is selected;
    /// the command still answers 0.
    #[test]
    fn setprimarycontrolled_0x00661050_does_nothing_with_no_party() {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
        let m0 = members[0];
        let hero = w.hero();
        call(&mut w, hero, SET_CONTROLLABLE, &[O(m0), I(0)]);
        let before = selection(&w);
        let party = w.party();
        w.destroy(party);
        assert_eq!(crate::game::party::membership::get_party(&w), None);
        let (r, _) = set_primary_controlled_on(&mut w, &[O(m0)]);
        assert_eq!(r, Ok(()));
        assert_eq!(w.get(m0).unwrap().state["controllable"], 0);
        assert_eq!(selection(&w), before);
    }

    /// 0x00661096 `ForScript_SetControllable(1)`: an uncontrollable creature is made controllable, a dead one too.
    #[test]
    fn setprimarycontrolled_0x00661050_makes_it_controllable_dead_or_alive() {
        let (mut w, members) = party_of(2, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        for &m0 in &members {
            call(&mut w, hero, SET_CONTROLLABLE, &[O(m0), I(0)]);
        }
        crate::test_support::set_health(&mut w, members[1], 0.0);
        call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(members[0])]);
        call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(members[1])]);
        assert_eq!(w.get(members[0]).unwrap().state["controllable"], 1);
        assert_eq!(w.get(members[1]).unwrap().state["controllable"], 1);
    }

    /// 0x006610B8-0x006610C2 `SetSelection(id, 0, 1)`: a living creature becomes the selection alone and is controlled; its
    /// click argument is 0, so no Click is played.
    #[test]
    fn setprimarycontrolled_0x00661050_selects_a_living_creature_without_a_click() {
        let (mut w, members) = party_of(2, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        crate::game::party::selection::set_selection(&mut w, hero, true);
        w.interface.sounds.clear();
        call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(members[1])]);
        assert_eq!(selection(&w), vec![members[1]]);
        assert_eq!(crate::game::party::selection::controlled(&w), members[1]);
        assert!(w.interface.sounds.is_empty(), "SetSelection's click argument is 0");
    }

    /// 0x006610B2-0x006610B6: a dead creature (slot 0x1D0 not 0) is not selected; whoever was controlled stays.
    #[test]
    fn setprimarycontrolled_0x00661050_a_dead_creature_is_not_selected() {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        crate::game::party::selection::set_selection(&mut w, hero, false);
        crate::test_support::set_health(&mut w, members[0], 0.0);
        call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(members[0])]);
        assert_eq!(selection(&w), vec![hero]);
        assert_eq!(crate::game::party::selection::controlled(&w), hero);
    }

    /// 0x006610C8 `XOR EAX,EAX`: once the object is popped the command answers 0 and pushes nothing, selected or not.
    #[test]
    fn setprimarycontrolled_0x00661050_returns_success_and_pushes_nothing() {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
        let (r, stack) = set_primary_controlled_on(&mut w, &[O(members[0])]);
        assert_eq!(r, Ok(()));
        assert!(stack.is_empty());
        crate::test_support::set_health(&mut w, members[0], 0.0);
        let (r, stack) = set_primary_controlled_on(&mut w, &[O(members[0])]);
        assert_eq!(r, Ok(()));
        assert!(stack.is_empty());
    }
}
