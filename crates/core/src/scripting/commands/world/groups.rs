//! The script commands' handlers of groups and reactions (SetGroupId, the group hostility, ResetReaction, IsControlled), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use crate::world::state::object::ObjectType;

impl Functions<'_> {
    pub(crate) fn set_group_id(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetGroupId (0x0065BB00, reaction.md): a creature's change of group tells perception
        // who now differs in hostility (perception.rs); any other object's is a plain write.
        let o = m.pop_object()?;
        let group = m.pop_int()?;
        // The object found by `GetObjectById` (CALL 0x005D5BE0 at 0x0065BB3F): an area, the module or the party is none,
        // and nothing is written (`JZ` at 0x0065BB46).
        let Some(x) = self.game.world.object(o) else {
            return Ok(());
        };
        let (creature, old) = (
            x.kind == ObjectType::Creature,
            crate::game::combat::perception::group(self.game.world, o),
        );
        if creature && old == group {
            return Ok(());
        }
        if let Some(x) = self.game.world.get_mut(o) {
            x.state.insert("group", group);
        }
        if creature {
            crate::game::combat::perception::group_changed(self.game.world, o, old);
        }
        Ok(())
    }

    // IsControlled 0x00660C90: handler (DAOLib dev/script_commands)
    pub(crate) fn is_controlled(&mut self, m: &mut Machine) -> Result<(), String> {
        // #34: IsControlled (0x006316D0): in the party's selection, the controlled
        // creature or any other the player has selected with it (party.rs).
        let o = m.pop_object()?;
        m.push(Value::Int(
            crate::game::party::selection::selection(self.game.world)
                .contains(&o)
                .into(),
        ));
        Ok(())
    }

    // GetGroupHostility 0x0065B920: handler (DAOLib dev/script_commands)
    pub(crate) fn get_group_hostility(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetGroupHostility (0x0064B9A0, reaction.md): the matrix alone, overrides not
        // read; a group is never hostile to itself.
        let a = m.pop_int()?;
        let b = m.pop_int()?;
        m.push(Value::Int(self.game.world.hostile(a, b).into()));
        Ok(())
    }

    // SetGroupHostility 0x0065B9A0: handler (DAOLib dev/script_commands)
    pub(crate) fn set_group_hostility(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetGroupHostility (0x0064C060, reaction.md): nothing for a group with itself or where the value
        // is the hostility held (0 or 1, compared as the raw int); else 1 makes them hostile and any
        // other value (2 included, which no hostility equals) not, and perception is refreshed, in the
        // controlled creature's area alone (perception.rs).
        let a = m.pop_int()?;
        let b = m.pop_int()?;
        let value = m.pop_int()?;
        if a != b && i32::from(self.game.world.hostile(a, b)) != value {
            self.game.world.set_hostile(a, b, value == 1);
            crate::game::combat::perception::group_hostility_changed(self.game.world, a, b);
        }
        Ok(())
    }

    pub(crate) fn reset_reaction(&mut self, m: &mut Machine) -> Result<(), String> {
        // ResetReaction (0x0065BBE0, reaction.md): SetReactionOverride's (471, any object,
        // the raw int) undone on any object, its groups' hostility again. Neither tells
        // perception.
        let o = m.pop_object()?;
        if let Some(o) = self.game.world.get_mut(o) {
            o.state.remove("reaction_override");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::game::combat::tests::call;
    use crate::math::Vec3;
    use crate::scripting::commands::names::{GET_GROUP_ID, RESET_REACTION, SET_GROUP_ID, SET_REACTION_OVERRIDE};
    use crate::scripting::value::Value;
    use crate::scripting::value::Value::{Int as I, Object as O};
    use crate::world::World;
    use crate::world::creature::tests_support::GROUP_HOSTILE;
    use crate::world::creature::tests_support::GROUP_PC;
    use crate::world::creature::tests_support::set_group_hostility;
    use crate::world::state::object::ObjectType;

    use crate::scripting::commands::world::creature_tests_support::tests::{
        GROUP_FRIENDLY, group_hostility, hostility_fixture, pending_of,
    };

    /// `ScriptCommand::GETGROUPHOSTILITY` (0x0065B920) reads what SetGroupHostility last set: hostile answers 1, set back to not
    /// hostile answers 0, a default pair turned off answers 0.
    #[test]
    fn getgrouphostility_0x0065b920_follows_set_group_hostility() {
        let mut w = World::default();
        set_group_hostility(&mut w, 3, 6, 1);
        assert_eq!(group_hostility(&mut w, 3, 6), [I(1)]);
        set_group_hostility(&mut w, 3, 6, 0);
        assert_eq!(group_hostility(&mut w, 3, 6), [I(0)]);
        set_group_hostility(&mut w, GROUP_PC, GROUP_HOSTILE, 0);
        assert_eq!(group_hostility(&mut w, GROUP_PC, GROUP_HOSTILE), [I(0)]);
    }

    /// `ScriptCommand::GETGROUPHOSTILITY` (0x0065B920): a failed pop of the first group (`JNZ` 0x0065B938 not taken) or of the
    /// second (`JZ` 0x0065B958) fails the command (-0x27F, 0x0065B93A).
    #[test]
    fn getgrouphostility_0x0065b920_a_failed_pop_fails() {
        use crate::scripting::machine::{Machine, Op, Script};
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        for args in [[O(c), I(1)], [I(1), Value::Float(1.0)]] {
            let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
            ops.push(Op::Action {
                command: crate::scripting::commands::names::GET_GROUP_HOSTILITY,
                args: 2,
            });
            ops.push(Op::Retn);
            let script = std::sync::Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = c;
            assert!(
                machine
                    .run(&script, &mut crate::scripting::delivery::functions(&mut w))
                    .is_err()
            );
        }
    }

    /// `ScriptCommand::SETGROUPHOSTILITY` (0x0065B9A0) pops the first group (0x0065B9AE), the second (0x0065B9CD), then the
    /// value (0x0065B9E0), and hands them on in that order (0x0065B9FF..0x0065BA05); nothing is pushed.
    #[test]
    fn setgrouphostility_0x0065b9a0_pops_the_groups_then_the_value() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let left = call(
            &mut w,
            c,
            crate::scripting::commands::names::SET_GROUP_HOSTILITY,
            &[I(4), I(9), I(1)],
        );
        assert!(left.is_empty(), "{left:?}");
        assert!(w.hostile(4, 9));
        assert!(!w.hostile(9, 1));
        assert!(!w.hostile(4, 1));
    }

    /// `ScriptCommand::SETGROUPHOSTILITY` (0x0065B9A0): a failed pop of the first group, the second or the value fails the
    /// command (-0x27F, 0x0065B9B7) and sets nothing.
    #[test]
    fn setgrouphostility_0x0065b9a0_a_failed_pop_fails_and_sets_nothing() {
        use crate::scripting::machine::{Machine, Op, Script};
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let before = w.groups_set();
        for args in [
            [Value::Float(3.0), I(6), I(1)],
            [I(3), Value::Float(6.0), I(1)],
            [I(3), I(6), Value::Float(1.0)],
        ] {
            let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
            ops.push(Op::Action {
                command: crate::scripting::commands::names::SET_GROUP_HOSTILITY,
                args: 3,
            });
            ops.push(Op::Retn);
            let script = std::sync::Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = c;
            assert!(
                machine
                    .run(&script, &mut crate::scripting::delivery::functions(&mut w))
                    .is_err()
            );
            assert!(!w.hostile(3, 6));
            assert_eq!(w.groups_set(), before);
        }
    }

    /// `ScriptCommand::GETGROUPID` (0x0065BAA0) pops one object (0x0065BAAB) and pushes one int (0x0065BAE1): the group
    /// SetGroupId last gave the creature named, not the caller's.
    #[test]
    fn getgroupid_0x0065baa0_pushes_the_named_creatures_group() {
        let mut w = World::default();
        let caller = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let named = w.add(ObjectType::Creature, "n", "n", w.module(), Vec3::ZERO);
        call(&mut w, caller, SET_GROUP_ID, &[O(caller), I(3)]);
        call(&mut w, caller, SET_GROUP_ID, &[O(named), I(7)]);
        assert_eq!(call(&mut w, caller, GET_GROUP_ID, &[O(named)]), [I(7)]);
        call(&mut w, caller, SET_GROUP_ID, &[O(named), I(8)]);
        assert_eq!(call(&mut w, caller, GET_GROUP_ID, &[O(named)]), [I(8)]);
    }

    /// `ScriptCommand::GETGROUPID` (0x0065BAA0) only reads: asking twice answers the same and the group stays.
    #[test]
    fn getgroupid_0x0065baa0_reads_without_changing() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        call(&mut w, c, SET_GROUP_ID, &[O(c), I(9)]);
        for _ in 0..2 {
            assert_eq!(call(&mut w, c, GET_GROUP_ID, &[O(c)]), [I(9)]);
        }
        assert_eq!(w.get(c).unwrap().state.get("group"), Some(&9));
    }

    /// `ScriptCommand::SETGROUPID` (0x0065BB00) pops the object (0x0065BB0D), then the group (0x0065BB2C): the group goes to
    /// the object named, not to the caller, and nothing is pushed.
    #[test]
    fn setgroupid_0x0065bb00_pops_the_object_then_the_group() {
        let mut w = World::default();
        let caller = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let named = w.add(ObjectType::Creature, "n", "n", w.module(), Vec3::ZERO);
        let left = call(&mut w, caller, SET_GROUP_ID, &[O(named), I(6)]);
        assert!(left.is_empty(), "{left:?}");
        assert_eq!(w.get(named).unwrap().state.get("group"), Some(&6));
        assert_eq!(w.get(caller).unwrap().state.get("group"), None);
    }

    /// `CCCreature::ForScript_SetGroupId` (0x006B8450) stores a different group (+0x3C0, 0x006B8460), which GetGroupId reads.
    #[test]
    fn setgroupid_0x0065bb00_a_creature_takes_a_new_group() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        call(&mut w, c, SET_GROUP_ID, &[O(c), I(4)]);
        assert_eq!(call(&mut w, c, GET_GROUP_ID, &[O(c)]), [I(4)]);
        call(&mut w, c, SET_GROUP_ID, &[O(c), I(GROUP_FRIENDLY)]);
        assert_eq!(call(&mut w, c, GET_GROUP_ID, &[O(c)]), [I(GROUP_FRIENDLY)]);
    }

    /// A creature's change runs `OnGroupChanged` (CALL 0x006B8250 at 0x006B8466): its cached IsHostile is the party group's
    /// hostility to the new group, and the creature it perceives whose hostility to it changes is queued.
    #[test]
    fn setgroupid_0x0065bb00_a_change_runs_on_group_changed() {
        let (mut w, me, other) = hostility_fixture(GROUP_FRIENDLY);
        call(&mut w, other, SET_GROUP_ID, &[O(other), I(GROUP_HOSTILE)]);
        assert_eq!(
            w.get(other)
                .unwrap()
                .state
                .get(crate::game::combat::perception::IS_HOSTILE),
            Some(&1)
        );
        assert_eq!(pending_of(&w, other), [me]);
        call(&mut w, other, SET_GROUP_ID, &[O(other), I(GROUP_FRIENDLY)]);
        assert_eq!(
            w.get(other)
                .unwrap()
                .state
                .get(crate::game::combat::perception::IS_HOSTILE),
            Some(&0)
        );
    }

    /// `CCCreature::ForScript_SetGroupId` (0x006B8450) returns for the group held (`CMP`/`JZ` at 0x006B845A): no
    /// `OnGroupChanged`, so no cache written and nothing queued; a creature never grouped holds -1.
    #[test]
    fn setgroupid_0x0065bb00_the_group_held_changes_nothing() {
        let (mut w, me, other) = hostility_fixture(GROUP_FRIENDLY);
        call(&mut w, other, SET_GROUP_ID, &[O(other), I(GROUP_FRIENDLY)]);
        assert_eq!(
            w.get(other)
                .unwrap()
                .state
                .get(crate::game::combat::perception::IS_HOSTILE),
            None
        );
        assert!(pending_of(&w, other).is_empty());
        assert!(pending_of(&w, me).is_empty());
        let fresh = w.add(ObjectType::Creature, "f", "f", w.module(), Vec3::ZERO);
        call(&mut w, fresh, SET_GROUP_ID, &[O(fresh), I(-1)]);
        assert_eq!(
            w.get(fresh)
                .unwrap()
                .state
                .get(crate::game::combat::perception::IS_HOSTILE),
            None
        );
        assert_eq!(call(&mut w, fresh, GET_GROUP_ID, &[O(fresh)]), [I(-1)]);
    }

    /// Any other object takes the group as a plain write (`CCObject::ForScript_SetGroupId` 0x00699FF0): no cache, no queue.
    #[test]
    fn setgroupid_0x0065bb00_another_object_is_a_plain_write() {
        let (mut w, me, _) = hostility_fixture(GROUP_FRIENDLY);
        let area = w.get(me).unwrap().area;
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.get_mut(me).unwrap().creature.perception.insert(p);
        for g in [GROUP_HOSTILE, GROUP_HOSTILE] {
            call(&mut w, me, SET_GROUP_ID, &[O(p), I(g)]);
            assert_eq!(call(&mut w, me, GET_GROUP_ID, &[O(p)]), [I(g)]);
        }
        assert_eq!(
            w.get(p).unwrap().state.get(crate::game::combat::perception::IS_HOSTILE),
            None
        );
        assert!(pending_of(&w, me).is_empty());
    }

    /// An id naming nothing, an area, the module or the party (none an object to `GetObjectById` 0x005D5BE0) is left be
    /// (`JZ` at 0x0065BB46), and the command succeeds.
    #[test]
    fn setgroupid_0x0065bb00_no_object_found_changes_nothing() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        for id in [area, w.module(), w.party()] {
            assert!(call(&mut w, c, SET_GROUP_ID, &[O(id), I(5)]).is_empty());
            assert_eq!(w.get(id).unwrap().state.get("group"), None, "{id}");
        }
        assert!(call(&mut w, c, SET_GROUP_ID, &[O(0x7777_7777), I(5)]).is_empty());
        assert_eq!(w.get(c).unwrap().state.get("group"), None);
    }

    /// `ScriptCommand::SETGROUPID` (0x0065BB00): a failed pop of the object or of the group fails the command (-0x27F,
    /// 0x0065BB16) and writes nothing.
    #[test]
    fn setgroupid_0x0065bb00_a_failed_pop_fails_and_writes_nothing() {
        use crate::scripting::machine::{Machine, Op, Script};
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        for args in [[I(1), I(5)], [O(c), Value::Float(5.0)]] {
            let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
            ops.push(Op::Action {
                command: SET_GROUP_ID,
                args: 2,
            });
            ops.push(Op::Retn);
            let script = std::sync::Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = c;
            assert!(
                machine
                    .run(&script, &mut crate::scripting::delivery::functions(&mut w))
                    .is_err()
            );
            assert_eq!(w.get(c).unwrap().state.get("group"), None);
        }
    }

    /// `ScriptCommand::RESETREACTION` (0x0065BBE0) pops one object (0x0065BBEB) and pushes nothing: the override cleared is
    /// the named object's, not the caller's.
    #[test]
    fn resetreaction_0x0065bbe0_resets_the_named_object() {
        let (mut w, me, other) = hostility_fixture(GROUP_FRIENDLY);
        call(&mut w, me, SET_REACTION_OVERRIDE, &[O(me), I(1)]);
        call(&mut w, me, SET_REACTION_OVERRIDE, &[O(other), I(1)]);
        let left = call(&mut w, me, RESET_REACTION, &[O(other)]);
        assert!(left.is_empty(), "{left:?}");
        assert_eq!(w.get(other).unwrap().state.get("reaction_override"), None);
        assert_eq!(w.get(me).unwrap().state.get("reaction_override"), Some(&1));
    }

    /// The flag cleared (+0x3B8 = 0 at 0x0065BC12): a creature of a group not hostile, overridden hostile, is not hostile.
    #[test]
    fn resetreaction_0x0065bbe0_an_override_of_one_is_undone() {
        let (mut w, me, other) = hostility_fixture(GROUP_FRIENDLY);
        call(&mut w, me, SET_REACTION_OVERRIDE, &[O(other), I(1)]);
        call(&mut w, me, RESET_REACTION, &[O(other)]);
        assert!(!crate::game::combat::hostile_to(&w, me, other));
        assert!(!crate::game::combat::hostile_to_group(&w, GROUP_PC, other));
    }

    /// A creature of a hostile group, overridden not hostile, is hostile again: to the creature and to the group.
    #[test]
    fn resetreaction_0x0065bbe0_an_override_of_zero_is_undone() {
        let (mut w, me, other) = hostility_fixture(GROUP_HOSTILE);
        call(&mut w, me, SET_REACTION_OVERRIDE, &[O(other), I(0)]);
        assert!(!crate::game::combat::hostile_to(&w, me, other), "fixture: overridden");
        call(&mut w, me, RESET_REACTION, &[O(other)]);
        assert!(crate::game::combat::hostile_to(&w, me, other));
        assert!(crate::game::combat::hostile_to_group(&w, GROUP_PC, other));
    }

    /// Both the flag and the value go (0x0065BC12, 0x0065BC18): a later override is set afresh, and a reset of an object with
    /// none changes nothing.
    #[test]
    fn resetreaction_0x0065bbe0_clears_flag_and_value() {
        let (mut w, me, other) = hostility_fixture(GROUP_FRIENDLY);
        call(&mut w, me, RESET_REACTION, &[O(other)]);
        assert_eq!(w.get(other).unwrap().state.get("reaction_override"), None);
        assert!(!crate::game::combat::hostile_to(&w, me, other));
        call(&mut w, me, SET_REACTION_OVERRIDE, &[O(other), I(1)]);
        call(&mut w, me, RESET_REACTION, &[O(other)]);
        call(&mut w, me, SET_REACTION_OVERRIDE, &[O(other), I(1)]);
        assert!(crate::game::combat::hostile_to(&w, me, other));
        call(&mut w, me, RESET_REACTION, &[O(other)]);
        assert_eq!(w.get(other).unwrap().state.get("reaction_override"), None);
    }

    /// Whatever `GetObjectById` finds is reset, a placeable as a creature.
    #[test]
    fn resetreaction_0x0065bbe0_any_object_is_reset() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        call(&mut w, c, SET_REACTION_OVERRIDE, &[O(p), I(1)]);
        call(&mut w, c, RESET_REACTION, &[O(p)]);
        assert_eq!(w.get(p).unwrap().state.get("reaction_override"), None);
    }

    /// Nothing is called after the stores (0x0065BC1E): no one is queued and no cached IsHostile is written.
    #[test]
    fn resetreaction_0x0065bbe0_tells_no_one() {
        let (mut w, me, other) = hostility_fixture(GROUP_HOSTILE);
        call(&mut w, me, SET_REACTION_OVERRIDE, &[O(other), I(0)]);
        call(&mut w, me, RESET_REACTION, &[O(other)]);
        assert!(pending_of(&w, me).is_empty());
        assert!(pending_of(&w, other).is_empty());
        for id in [me, other] {
            assert_eq!(
                w.get(id)
                    .unwrap()
                    .state
                    .get(crate::game::combat::perception::IS_HOSTILE),
                None
            );
        }
    }

    /// An id naming nothing, an area, the module or the party is left be (`JZ` at 0x0065BC10) and the command succeeds;
    /// an object's override elsewhere stays.
    #[test]
    fn resetreaction_0x0065bbe0_no_object_found_changes_nothing() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        call(&mut w, c, SET_REACTION_OVERRIDE, &[O(c), I(1)]);
        for id in [area, w.module(), w.party(), 0x7777_7777] {
            assert!(call(&mut w, c, RESET_REACTION, &[O(id)]).is_empty(), "{id}");
        }
        assert_eq!(w.get(c).unwrap().state.get("reaction_override"), Some(&1));
    }

    /// `ScriptCommand::RESETREACTION` (0x0065BBE0): a failed object pop fails the command (-0x27F, 0x0065BBF4) and clears
    /// nothing.
    #[test]
    fn resetreaction_0x0065bbe0_a_failed_pop_fails_and_clears_nothing() {
        use crate::scripting::machine::{Machine, Op, Script};
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        call(&mut w, c, SET_REACTION_OVERRIDE, &[O(c), I(1)]);
        let ops = vec![
            Op::Const(I(1)),
            Op::Action {
                command: RESET_REACTION,
                args: 1,
            },
            Op::Retn,
        ];
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = c;
        assert!(
            machine
                .run(&script, &mut crate::scripting::delivery::functions(&mut w))
                .is_err()
        );
        assert_eq!(w.get(c).unwrap().state.get("reaction_override"), Some(&1));
    }
}
