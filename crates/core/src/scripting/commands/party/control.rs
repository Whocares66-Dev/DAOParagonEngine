//! The script commands' handlers of who the player controls and leads, the followers' auto level, the party AI and a creature's heartbeat, each a slot of the exe's `CVirtualMachineCommands` table.

use crate::game::party::membership::{for_script_set_party_leader, get_party, is_creature};
use crate::game::party::selection::{controlled, for_script_set_controllable, set_selection};
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::{OBJECT_INVALID, Value};

impl Functions<'_> {
    // Control and leadership.
    // GetMainControlled 0x00660AE0: handler (DAOLib dev/script_commands)
    pub(crate) fn get_main_controlled(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetControlled (0x00660AE0): `GetControlledCreatureId` (0x005D5CA0 at 0x00660AF9) only where the client has a
        // party (`g_clientExoApp`+0xD0 then its +0x58, the JZs at 0x00660AF1 and 0x00660AF7: `get_party`); with none,
        // the -1 set up front (`OR EAX,-1` at 0x00660AEC), OBJECT_INVALID.
        let o = if get_party(self.game.world).is_some() {
            controlled(self.game.world)
        } else {
            OBJECT_INVALID
        };
        m.push(Value::Object(o)); // CALL 0x00A2D980 at 0x00660B05
        Ok(())
    }

    pub(crate) fn set_primary_controlled(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetPrimaryControlled (0x00661050, DAOLib dev/script_commands/spells_combat.md):
        // SetControllable(TRUE) on it, then, if it is alive, CCParty::SetSelection(id, 0, 1)
        // (0x006368F0): the selection made it, so it is controlled (#34, party.rs's
        // `set_selection`: a party member only, AI levels given, queues kept, no
        // ON_SELECT). The leader is left (the switch only compares it, 0x00636B25: the
        // party-rules reading of #34). All of it only where the client has a party (`GetParty` 0x005D57C0 at
        // 0x00661074, the JZ at 0x0066107D: `get_party`); with none, nothing. The exe crashes on an invalid or
        // non-creature object (SetControllable's null `this`, 0x00661092); here nothing is done.
        let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x0066105B
        if get_party(self.game.world).is_some() && is_creature(self.game.world, o) {
            for_script_set_controllable(self.game.world, o, true); // CALL 0x006A5F40 at 0x00661096
            // The controllable byte (+0x7F9, 0x0066109F) was just set; the dead test is slot 0x1D0 (0x006610B2).
            if !self.game.world.creature_dead(o) {
                set_selection(self.game.world, o, false); // SetPrimaryControlled's call, 0x006610C2
            }
        }
        Ok(())
    }

    // SetPartyLeader 0x00661320: handler (DAOLib dev/script_commands)
    pub(crate) fn set_party_leader(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetPartyLeader (0x00636180, Party.md): the leader is any creature found, in the
        // active party or not; who the player controls does not change. Its move to the
        // front of the active party's stored list is done here, once (`move_to_front`, 0x00636216). The talk
        // table's gender is set from it (0x006361D5, called at 0x0066135A: female when the creature's gender is
        // 2), which the host's tables follow. Only where the client has a party (`GetParty` 0x005D57C0 at 0x0066134B,
        // the JZ at 0x00661352: `get_party`); with none, nothing.
        let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x00661333
        if get_party(self.game.world).is_some() {
            for_script_set_party_leader(self.game.world, o); // CALL 0x00636180 at 0x0066135A
        }
        Ok(())
    }

    // SetControllable 0x00660FF0: handler (DAOLib dev/script_commands)
    pub(crate) fn set_controllable(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetControllable (0x006A5F40, spells_combat.md): the flag on a creature alone. Made
        // uncontrollable, it is deselected (Deselect 0x00639DB0, as a death's: a sole
        // selected one gives way to the next character, or stays); only if nobody is then
        // controlled is the first member of the active party (in its order) controllable
        // and alive made the selection (0x00636C00), or none (-1: lib-agent-2-sel-start.md).
        let o = m.pop_object()?;
        let controllable = m.pop_int()? != 0;
        if !is_creature(self.game.world, o) {
            return Ok(());
        }
        for_script_set_controllable(self.game.world, o, controllable);
        Ok(())
    }

    // GetAutoLevelFollowers 0x00666300: handler (DAOLib dev/script_commands)
    pub(crate) fn get_auto_level_followers(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetAutoLevelFollowers (0x00666300): the party's AutoLevelDefault (+0x84, getter 0x00838210), 0 or 1.
        m.push(Value::Int(i32::from(self.game.world.party_state.auto_level_default)));
        Ok(())
    }

    // The heartbeat: kept on the creature; the host raises its events.
    // InitHeartbeat 0x00666380: handler (DAOLib dev/script_commands)
    pub(crate) fn init_heartbeat(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x00666395
        let interval = m.pop_float()?; // CALL 0x00A2F410 at 0x006663CC
        // `GetCreatureById` (0x005D58C0 at 0x006663B4): a creature alone; anything else, nothing (the JZ at 0x006663E3).
        if !is_creature(self.game.world, o) {
            return Ok(());
        }
        if let Some(c) = self.game.world.creature_mut(o) {
            // ForScript_InitHeartbeat (0x0069F440): the interval (+0xC98) and the accumulator (+0xC9C) = 0.
            c.heartbeat = Some(interval);
            c.timers.heartbeat_s = 0.0;
        }
        Ok(())
    }

    // EndHeartbeat 0x00666400: handler (DAOLib dev/script_commands)
    pub(crate) fn end_heartbeat(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x00666413
        // `GetCreatureById` (0x005D58C0 at 0x0066642F): a creature alone; anything else, nothing (the JZ at 0x00666436).
        if !is_creature(self.game.world, o) {
            return Ok(());
        }
        // ForScript_EndHeartbeat (0x0069F460): the interval (+0xC98) and the sum (+0xC9C) both 0.0; an interval of 0
        // never beats (the update's `> 0` test), which `None` is.
        if let Some(c) = self.game.world.creature_mut(o) {
            c.heartbeat = None;
            c.timers.heartbeat_s = 0.0;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {

    use crate::game::combat::tests::call;
    use crate::game::party::membership::leader;
    use crate::game::party::membership::members;
    use crate::game::party::membership::{ACTIVE, get_party};
    use crate::game::party::selection::selection;
    use crate::game::party::selection::{controlled, set_selection};
    use crate::game::party::tests_support::hero_and_follower;
    use crate::game::party::tests_support::tagged_follower;
    use crate::math::Vec3;
    use crate::scripting::commands::names::GET_PARTY_LEADER;
    use crate::scripting::commands::names::{
        END_HEARTBEAT, GET_AUTO_LEVEL_FOLLOWERS, GET_MAIN_CONTROLLED, INIT_HEARTBEAT, IS_PARTY_AI_ENABLED,
        SET_CONTROLLABLE, SET_FOLLOWER_STATE, SET_PARTY_LEADER, SET_PRIMARY_CONTROLLED,
    };
    use crate::scripting::machine::Machine;
    use crate::scripting::value::Value::Int as I;
    use crate::scripting::value::Value::Object as O;
    use crate::scripting::value::{OBJECT_INVALID, Value};
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// Runs SetPartyLeader on a machine holding `stack` (its last cell on top), as the exe's handler is entered.
    fn set_party_leader_on(w: &mut World, stack: &[Value]) -> (Result<(), String>, Vec<Value>) {
        let mut m = Machine::default();
        for v in stack {
            m.push(v.clone());
        }
        let r = crate::scripting::machine::Host::call(
            &mut crate::scripting::delivery::functions(w),
            &mut m,
            SET_PARTY_LEADER,
            1,
        );
        (r, m.stack().to_vec())
    }

    /// 0x00661333: one object is popped and nothing pushed; the cell beneath stays.
    #[test]
    fn set_party_leader_0x00661320_pops_one_object_and_pushes_nothing() {
        let mut w = World::default();
        let hero = w.hero();
        let a = tagged_follower(&mut w, "a", ACTIVE);
        let (r, stack) = set_party_leader_on(&mut w, &[I(7), O(a)]);
        assert_eq!(r, Ok(()));
        assert_eq!(stack, [I(7)]);
        assert_eq!(leader(&w), a);
        assert_eq!(members(&w), [a, hero]);
    }

    /// 0x0066133C: the pop failing (an empty stack, an int where the object is) is 0xFFFFFD81, an error; the leader stays.
    #[test]
    fn set_party_leader_0x00661320_a_failed_pop_is_an_error_and_changes_nothing() {
        let mut w = World::default();
        let hero = w.hero();
        let a = tagged_follower(&mut w, "a", ACTIVE);
        let (r, _) = set_party_leader_on(&mut w, &[]);
        assert!(r.is_err());
        let (r, _) = set_party_leader_on(&mut w, &[I(a as i32)]);
        assert!(r.is_err());
        assert_eq!(leader(&w), hero);
        assert_eq!(members(&w), [hero, a]);
        assert_eq!(w.party_state.talk_female, None);
    }

    /// 0x0066134B-0x00661352: with no party ForScript_SetPartyLeader is not called: leader, order and talk gender stay.
    #[test]
    fn set_party_leader_0x00661320_does_nothing_with_no_party() {
        use crate::gui::portrait::GENDER_FEMALE;
        let mut w = World::default();
        let hero = w.hero();
        let a = tagged_follower(&mut w, "a", ACTIVE);
        crate::test_support::creature_data_mut(w.get_mut(a).unwrap())
            .identity
            .gender = GENDER_FEMALE;
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        let (r, stack) = set_party_leader_on(&mut w, &[O(a)]);
        assert_eq!(r, Ok(()));
        assert!(stack.is_empty());
        assert_eq!(leader(&w), hero);
        assert_eq!(members(&w), [hero, a]);
        assert_eq!(w.party_state.talk_female, None);
    }

    /// 0x0066135A to 0x00636180: a creature outside the active party is made the leader too; the active list is not
    /// changed for it (VectorContains finds it not).
    #[test]
    fn set_party_leader_0x00661320_makes_a_creature_outside_the_party_leader() {
        let mut w = World::default();
        let hero = w.hero();
        let a = tagged_follower(&mut w, "a", ACTIVE);
        let outside = w.add(ObjectType::Creature, "o", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_PARTY_LEADER, &[O(outside)]);
        assert_eq!(leader(&w), outside);
        assert_eq!(members(&w), [hero, a]);
    }

    /// The talk gender follows each new leader: female for GENDER_FEMALE, else male.
    #[test]
    fn set_party_leader_0x00661320_sets_the_talk_gender_from_the_leader() {
        use crate::gui::portrait::GENDER_FEMALE;
        let mut w = World::default();
        let hero = w.hero();
        let a = tagged_follower(&mut w, "a", ACTIVE);
        let b = tagged_follower(&mut w, "b", ACTIVE);
        crate::test_support::creature_data_mut(w.get_mut(a).unwrap())
            .identity
            .gender = GENDER_FEMALE;
        crate::test_support::creature_data_mut(w.get_mut(b).unwrap())
            .identity
            .gender = 1;
        call(&mut w, hero, SET_PARTY_LEADER, &[O(a)]);
        assert_eq!(w.party_state.talk_female, Some(true));
        call(&mut w, hero, SET_PARTY_LEADER, &[O(b)]);
        assert_eq!(w.party_state.talk_female, Some(false));
    }

    /// JZ at 0x00636199 through the command: a placeable, OBJECT_INVALID or an id of nothing changes no leader, order or
    /// talk gender, and the command answers 0.
    #[test]
    fn set_party_leader_0x00661320_ignores_what_is_not_a_creature() {
        let mut w = World::default();
        let hero = w.hero();
        let a = tagged_follower(&mut w, "a", ACTIVE);
        let thing = w.add(ObjectType::Placeable, "p", "", w.module(), Vec3::ZERO);
        for o in [thing, OBJECT_INVALID, 9999] {
            let (r, _) = set_party_leader_on(&mut w, &[O(o)]);
            assert_eq!(r, Ok(()), "{o}");
            assert_eq!(leader(&w), hero, "{o}");
            assert_eq!(members(&w), [hero, a], "{o}");
            assert_eq!(w.party_state.talk_female, None, "{o}");
        }
    }

    /// Runs GetAutoLevelFollowers on a machine holding `stack` (its last cell on top), as the exe's handler is entered.
    fn auto_level_on(w: &mut World, stack: &[Value]) -> (Result<(), String>, Vec<Value>) {
        let mut m = Machine::default();
        for v in stack {
            m.push(v.clone());
        }
        let r = crate::scripting::machine::Host::call(
            &mut crate::scripting::delivery::functions(w),
            &mut m,
            GET_AUTO_LEVEL_FOLLOWERS,
            0,
        );
        (r, m.stack().to_vec())
    }

    /// 0x00666322: nothing is popped; one int is pushed over what the stack holds.
    #[test]
    fn get_auto_level_followers_0x00666300_pops_nothing_and_pushes_one_int() {
        let mut w = World::default();
        let (r, stack) = auto_level_on(&mut w, &[I(7), I(8)]);
        assert_eq!(r, Ok(()));
        assert_eq!(stack, [I(7), I(8), I(0)]);
    }

    /// 0x00666313, 0x0066631E: the party's AutoLevelDefault byte (+0x84), zero-extended: 1 set, 0 clear.
    #[test]
    fn get_auto_level_followers_0x00666300_pushes_the_auto_level_default() {
        let mut w = World::default();
        w.party_state.auto_level_default = false;
        assert_eq!(auto_level_on(&mut w, &[]).1, [I(0)]);
        w.party_state.auto_level_default = true;
        assert_eq!(auto_level_on(&mut w, &[]).1, [I(1)]);
    }

    /// Each call reads the byte then: a change between calls is answered by the next, and a call changes nothing.
    #[test]
    fn get_auto_level_followers_0x00666300_follows_each_change() {
        let mut w = World::default();
        let hero = w.hero();
        for on in [true, false, true] {
            w.party_state.auto_level_default = on;
            assert_eq!(call(&mut w, hero, GET_AUTO_LEVEL_FOLLOWERS, &[]), [I(on.into())]);
            assert_eq!(call(&mut w, hero, GET_AUTO_LEVEL_FOLLOWERS, &[]), [I(on.into())]);
            assert_eq!(w.party_state.auto_level_default, on);
        }
    }

    /// GetControlled (0x00660AE0) with a client party: the controlled creature (GetControlledCreatureId 0x005D5CA0 at
    /// 0x00660AF9), the selection's first, the one selected last.
    #[test]
    fn get_controlled_0x00660ae0_answers_the_controlled_creature() {
        let (mut w, hero, f) = hero_and_follower();
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(hero)]);
        set_selection(&mut w, f, false);
        assert_eq!(controlled(&w), f);
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(f)]);
        set_selection(&mut w, hero, false);
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(hero)]);
    }

    /// 0x00660AE0 with a client party and nobody selected: the party's -1, OBJECT_INVALID.
    #[test]
    fn get_controlled_0x00660ae0_answers_invalid_with_none_controlled() {
        let (mut w, hero, _) = hero_and_follower();
        w.party_state.selection.put(&[]);
        assert!(get_party(&w).is_some());
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(OBJECT_INVALID)]);
    }

    /// 0x00660AE0 with no client party (the JZs at 0x00660AF1 and 0x00660AF7 skip 0x005D5CA0): the -1 set up front
    /// (`OR EAX,-1` at 0x00660AEC), OBJECT_INVALID, though a creature is still selected.
    #[test]
    fn get_controlled_0x00660ae0_answers_invalid_with_no_party() {
        let (mut w, hero, f) = hero_and_follower();
        set_selection(&mut w, f, false);
        let party = w.party();
        w.destroy(party);
        assert_eq!(get_party(&w), None);
        assert_eq!(selection(&w), [f]);
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(OBJECT_INVALID)]);
    }

    /// 0x00660AE0 pops nothing and pushes one object (StackPushObject at 0x00660B05) over the cells beneath.
    #[test]
    fn get_controlled_0x00660ae0_pops_nothing_and_pushes_one_object() {
        let (mut w, hero, _) = hero_and_follower();
        let ops = vec![
            crate::scripting::machine::Op::Const(I(5)),
            crate::scripting::machine::Op::Const(I(6)),
            crate::scripting::machine::Op::Action {
                command: GET_MAIN_CONTROLLED,
                args: 0,
            },
            crate::scripting::machine::Op::Retn,
        ];
        let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
        let mut machine = crate::scripting::machine::Machine::default();
        machine.caller = hero;
        machine
            .run(&script, &mut crate::scripting::delivery::functions(&mut w))
            .unwrap();
        assert_eq!(machine.stack(), [I(5), I(6), O(hero)]);
    }

    /// 0x00660AE0 only reads: asked twice it answers the same, and the selection, the leader and the active party stay.
    #[test]
    fn get_controlled_0x00660ae0_changes_nothing() {
        let (mut w, hero, f) = hero_and_follower();
        set_selection(&mut w, f, false);
        let before = (selection(&w), leader(&w), members(&w));
        for _ in 0..2 {
            assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(f)]);
        }
        assert_eq!((selection(&w), leader(&w), members(&w)), before);
    }

    /// ISPARTYAIENABLED (0x0066AC60): the pushed int is the tactics' Enabled as it stands: 0 once the AI is switched off,
    /// 1 again once it is back on.
    #[test]
    fn ispartyaienabled_0x0066ac60_follows_the_ai_switch() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(ACTIVE)]);
        crate::ai::tactics::party_tactics::PartyTactics::of_mut(&mut w, f)
            .unwrap()
            .set_party_ai(false);
        assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(f)]), [I(0)]);
        assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(hero)]), [I(1)]);
        crate::ai::tactics::party_tactics::PartyTactics::of_mut(&mut w, f)
            .unwrap()
            .set_party_ai(true);
        assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(f)]), [I(1)]);
    }

    /// ISPARTYAIENABLED (0x0066AC60): with no tactics (`PartyTactics::Of` null: a creature outside the pool, a placeable,
    /// OBJECT_INVALID) the JZ at 0x0066AC91 keeps the 0 set at 0x0066AC6D.
    #[test]
    fn ispartyaienabled_0x0066ac60_is_0_without_tactics() {
        let mut w = World::default();
        let hero = w.hero();
        let stranger = w.add(ObjectType::Creature, "s", "", w.module(), Vec3::ZERO);
        let chest = w.add(ObjectType::Placeable, "chest", "", w.module(), Vec3::ZERO);
        for o in [stranger, chest, OBJECT_INVALID] {
            assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(o)]), [I(0)], "object {o}");
        }
    }

    #[test]
    fn init_heartbeat_keeps_the_interval_as_given() {
        // ForScript_InitHeartbeat (0x0069F440): FLD/FSTP of the float to +0xC98, with no clamp or rounding.
        let mut w = World::default();
        let hero = w.hero();
        let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        for interval in [2.5, 0.0, -3.0, 0.1] {
            call(&mut w, hero, INIT_HEARTBEAT, &[O(c), Value::Float(interval)]);
            assert_eq!(
                crate::test_support::creature_data(w.get(c).unwrap()).heartbeat,
                Some(interval)
            );
        }
    }

    #[test]
    fn init_heartbeat_resets_the_running_sum() {
        // FLDZ/FSTP to +0xC9C: the sum toward an earlier heartbeat is discarded.
        let mut w = World::default();
        let hero = w.hero();
        let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap()).heartbeat = Some(1.0);
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .timers
            .heartbeat_s = 0.9;
        call(&mut w, hero, INIT_HEARTBEAT, &[O(c), Value::Float(1.0)]);
        assert_eq!(
            crate::test_support::creature_data(w.get(c).unwrap()).timers.heartbeat_s,
            0.0
        );
    }

    #[test]
    fn init_heartbeat_makes_the_next_heartbeat_wait_a_whole_interval() {
        // With the sum reset, the update's heartbeat (0x006BE889) counts from 0: half an interval later the sum is
        // that half, not past the interval, where 0.9 + 0.5 would have fired and reset it.
        let mut w = World::default();
        let hero = w.hero();
        let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap()).heartbeat = Some(1.0);
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .timers
            .heartbeat_s = 0.9;
        call(&mut w, hero, INIT_HEARTBEAT, &[O(c), Value::Float(1.0)]);
        crate::game::creature_update::heartbeat(&mut w, c, 500.0);
        assert_eq!(
            crate::test_support::creature_data(w.get(c).unwrap()).timers.heartbeat_s,
            0.5
        );
    }

    /// InitHeartbeat (0x00666380) looks the id up with `GetCreatureById` (0x005D58C0 at 0x006663B4): a placeable, the
    /// module, OBJECT_INVALID and an id with no object find no creature, and the JZ at 0x006663E3 skips 0x0069F440.
    #[test]
    fn init_heartbeat_0x00666380_does_nothing_on_what_is_not_a_creature() {
        let mut w = World::default();
        let hero = w.hero();
        let chest = w.add(ObjectType::Placeable, "chest", "", w.module(), Vec3::ZERO);
        let module = w.module();
        for o in [chest, module, OBJECT_INVALID, 9999] {
            call(&mut w, hero, INIT_HEARTBEAT, &[O(o), Value::Float(2.0)]);
        }
        assert!(w.creature(chest).is_none() && w.creature(module).is_none());
    }

    /// EndHeartbeat (0x00666400) on a creature: ForScript_EndHeartbeat (0x0069F460) makes the interval 0, which the
    /// update's heartbeat (0x006BE889, `> 0` only) never counts toward: however long the update, no sum gathers.
    #[test]
    fn end_heartbeat_0x00666400_stops_the_creatures_heartbeat() {
        let mut w = World::default();
        let hero = w.hero();
        let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, INIT_HEARTBEAT, &[O(c), Value::Float(1.0)]);
        call(&mut w, hero, END_HEARTBEAT, &[O(c)]);
        assert!(
            crate::test_support::creature_data(w.get(c).unwrap())
                .heartbeat
                .is_none_or(|i| i == 0.0)
        );
        crate::game::creature_update::heartbeat(&mut w, c, 5000.0);
        assert_eq!(
            crate::test_support::creature_data(w.get(c).unwrap()).timers.heartbeat_s,
            0.0
        );
    }

    /// 0x0069F460's FSTP to +0xC9C: the sum gathered toward the next heartbeat is 0 after EndHeartbeat, so a heartbeat
    /// begun again counts from 0 (half an interval later the sum is that half).
    #[test]
    fn end_heartbeat_0x00666400_resets_the_running_sum() {
        let mut w = World::default();
        let hero = w.hero();
        let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, INIT_HEARTBEAT, &[O(c), Value::Float(1.0)]);
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .timers
            .heartbeat_s = 0.9;
        call(&mut w, hero, END_HEARTBEAT, &[O(c)]);
        assert_eq!(
            crate::test_support::creature_data(w.get(c).unwrap()).timers.heartbeat_s,
            0.0
        );
        call(&mut w, hero, INIT_HEARTBEAT, &[O(c), Value::Float(1.0)]);
        crate::game::creature_update::heartbeat(&mut w, c, 500.0);
        assert_eq!(
            crate::test_support::creature_data(w.get(c).unwrap()).timers.heartbeat_s,
            0.5
        );
    }

    /// 0x00666400 looks the id up with `GetCreatureById` (0x005D58C0 at 0x0066642F): a placeable, OBJECT_INVALID and an
    /// id with no object find no creature, and the JZ at 0x00666436 skips 0x0069F460.
    #[test]
    fn end_heartbeat_0x00666400_does_nothing_on_what_is_not_a_creature() {
        let mut w = World::default();
        let hero = w.hero();
        let chest = w.add(ObjectType::Placeable, "chest", "", w.module(), Vec3::ZERO);
        for o in [chest, OBJECT_INVALID, 9999] {
            call(&mut w, hero, END_HEARTBEAT, &[O(o)]);
        }
        assert!(w.creature(chest).is_none());
    }

    /// 0x00666400 pops one object (0x00666413) and pushes nothing (it returns 0 at 0x0066643F): a value beneath its
    /// argument stays on the stack, for a creature and for anything else.
    #[test]
    fn end_heartbeat_0x00666400_pops_one_object_and_pushes_nothing() {
        let run = |w: &mut World, hero: u32, cells: &[Value]| {
            let mut ops: Vec<crate::scripting::machine::Op> = cells
                .iter()
                .rev()
                .cloned()
                .map(crate::scripting::machine::Op::Const)
                .collect();
            ops.push(crate::scripting::machine::Op::Action {
                command: END_HEARTBEAT,
                args: 1,
            });
            ops.push(crate::scripting::machine::Op::Retn);
            let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
            let mut machine = crate::scripting::machine::Machine::default();
            machine.caller = hero;
            let result = machine.run(&script, &mut crate::scripting::delivery::functions(w));
            (result, machine.stack().to_vec())
        };
        let mut w = World::default();
        let hero = w.hero();
        let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        let chest = w.add(ObjectType::Placeable, "chest", "", w.module(), Vec3::ZERO);
        for o in [c, chest] {
            let (result, stack) = run(&mut w, hero, &[O(o), I(5)]);
            assert!(result.is_ok());
            assert_eq!(stack, [I(5)]);
        }
    }

    /// 0x00666380 pops the object (0x00666395) and then the float (0x006663CC) and pushes nothing (it returns 0 at
    /// 0x006663F4): a value beneath its two arguments stays on the stack, for a creature and for anything else.
    #[test]
    fn init_heartbeat_0x00666380_pops_object_then_float_and_pushes_nothing() {
        let run = |w: &mut World, hero: u32, cells: &[Value]| {
            let mut ops: Vec<crate::scripting::machine::Op> = cells
                .iter()
                .rev()
                .cloned()
                .map(crate::scripting::machine::Op::Const)
                .collect();
            ops.push(crate::scripting::machine::Op::Action {
                command: INIT_HEARTBEAT,
                args: 2,
            });
            ops.push(crate::scripting::machine::Op::Retn);
            let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
            let mut machine = crate::scripting::machine::Machine::default();
            machine.caller = hero;
            let result = machine.run(&script, &mut crate::scripting::delivery::functions(w));
            (result, machine.stack().to_vec())
        };
        let mut w = World::default();
        let hero = w.hero();
        let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        let chest = w.add(ObjectType::Placeable, "chest", "", w.module(), Vec3::ZERO);
        let (result, stack) = run(&mut w, hero, &[O(c), Value::Float(3.0), I(5)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5)]);
        assert_eq!(
            crate::test_support::creature_data(w.get(c).unwrap()).heartbeat,
            Some(3.0)
        );
        let (result, stack) = run(&mut w, hero, &[O(chest), Value::Float(3.0), I(5)]);
        assert!(result.is_ok());
        assert_eq!(stack, [I(5)]);
    }

    #[test]
    fn leader_control_and_party_ai() {
        let mut w = World::default();
        let hero = w.hero();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "", w.module(), Vec3::ZERO);
        let door = w.add(ObjectType::Placeable, "door", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(a), I(ACTIVE)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(b), I(ACTIVE)]);
        // SetPartyLeader: any creature leads, control unchanged; a placeable does not.
        let stranger = w.add(ObjectType::Creature, "s", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_PARTY_LEADER, &[O(stranger)]);
        assert_eq!(call(&mut w, hero, GET_PARTY_LEADER, &[]), [O(stranger)]);
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(hero)]);
        call(&mut w, hero, SET_PARTY_LEADER, &[O(door)]);
        assert_eq!(call(&mut w, hero, GET_PARTY_LEADER, &[]), [O(stranger)]);
        // SetPrimaryControlled: control, the lead left (#34: the switch only compares it); a
        // placeable changes nothing (the exe crashes); a dead member is made controllable, not
        // controlled.
        call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(a)]);
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(a)]);
        assert_eq!(call(&mut w, hero, GET_PARTY_LEADER, &[]), [O(stranger)]);
        call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(door)]);
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(a)]);
        w.set_dead_for_test(b, true);
        call(&mut w, hero, SET_CONTROLLABLE, &[O(b), I(0)]);
        call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(b)]);
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(a)]);
        assert!(
            crate::test_support::creature_data(w.get(b).unwrap())
                .control
                .controllable
        );
        // The controlled made uncontrollable: the first of the party controllable and alive
        // (the hero), not the dead.
        call(&mut w, hero, SET_CONTROLLABLE, &[O(a), I(0)]);
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(hero)]);
        // SetControllable on a placeable keeps nothing.
        call(&mut w, hero, SET_CONTROLLABLE, &[O(door), I(0)]);
        assert!(w.creature(door).is_none_or(|c| c.control.controllable));
        // IsPartyAIEnabled: a pool member's tactics' Enabled; FALSE for anything with no tactics.
        assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(a)]), [I(1)]);
        assert_eq!(call(&mut w, hero, IS_PARTY_AI_ENABLED, &[O(door)]), [I(0)]);
    }
}
