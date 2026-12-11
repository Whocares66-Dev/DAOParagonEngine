//! The script commands' handlers of groups and reactions (SetGroupId, the group hostility, ResetReaction,
//! IsControlled), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::game::combat::perception;
use crate::game::party::selection;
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
        // The object found by `GetObjectById` (CALL 0x005D5BE0 at 0x0065BB3F): an area, the module or the party is
        // none, and nothing is written (`JZ` at 0x0065BB46).
        let Some(x) = self.game.world.object(o) else {
            return Ok(());
        };
        let (creature, old) = (x.kind == ObjectType::Creature, perception::group(self.game.world, o));
        if creature && old == group {
            return Ok(());
        }
        if let Some(x) = self.game.world.standing_mut(o) {
            x.allegiance.group = group;
        }
        if creature {
            perception::group_changed(self.game.world, o, old);
        }
        Ok(())
    }

    // IsControlled 0x00660C90: handler (DAOLib dev/script_commands)
    pub(crate) fn is_controlled(&self, m: &mut Machine) -> Result<(), String> {
        // #34: IsControlled (0x006316D0): in the party's selection, the controlled
        // creature or any other the player has selected with it (party.rs).
        let o = m.pop_object()?;
        let controlled = selection::selection(self.game.world).contains(&o)
            && !crate::ai::tactics::controlled::override_is_controlled(self.game.world, m.caller, o);
        m.push(Value::Int(controlled.into()));
        Ok(())
    }

    // GetGroupHostility 0x0065B920: handler (DAOLib dev/script_commands)
    pub(crate) fn get_group_hostility(&self, m: &mut Machine) -> Result<(), String> {
        // GetGroupHostility (0x0064B9A0, reaction.md): the matrix alone, overrides not
        // read; a group is never hostile to itself.
        let a = m.pop_int()?;
        let b = m.pop_int()?;
        m.push(Value::Int(self.game.world.hostile(a, b).into()));
        Ok(())
    }

    // SetGroupHostility 0x0065B9A0: handler (DAOLib dev/script_commands)
    pub(crate) fn set_group_hostility(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetGroupHostility (0x0064C060, reaction.md, `World::set_group_hostility`): nothing for a group with itself or
        // where the value is the hostility held (0 or 1, compared as the raw int); else 1 makes them hostile and any
        // other value (2 included, which no hostility equals) not, and perception is refreshed, in the controlled
        // creature's area alone (perception.rs).
        let a = m.pop_int()?;
        let b = m.pop_int()?;
        let value = m.pop_int()?;
        if self.game.world.set_group_hostility(a, b, value) {
            perception::group_hostility_changed(self.game.world, a, b);
        }
        Ok(())
    }

    pub(crate) fn reset_reaction(&mut self, m: &mut Machine) -> Result<(), String> {
        // ResetReaction (0x0065BBE0, reaction.md): SetReactionOverride's (471, any object,
        // the raw int) undone on any object, its groups' hostility again. Neither tells
        // perception.
        let o = m.pop_object()?;
        if let Some(o) = self.game.world.standing_mut(o) {
            o.allegiance.reset_reaction();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::math::Vec3;
    use crate::scripting::commands::names::{
        GET_GROUP_HOSTILITY, GET_GROUP_ID, RESET_REACTION, SET_GROUP_HOSTILITY, SET_GROUP_ID, SET_REACTION_OVERRIDE,
    };
    use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
    use crate::test_support::{call, creature, world};
    use crate::world::World;
    use crate::world::creature::tests_support::{GROUP_HOSTILE, GROUP_PC, set_group_hostility};
    use crate::world::state::object::ObjectType;

    /// Fixture: script.ldf's GROUP_FRIENDLY.
    const GROUP_FRIENDLY: i32 = 2;

    /// An area the hero stands in (inactive: it perceives no one), and two creatures in it, `me` of the player's group
    /// and `other` of `group`, each perceiving the other.
    fn hostility_fixture(group: i32) -> (World, u32, u32) {
        let (mut w, area) = world();
        let me = creature(&mut w, area, GROUP_PC, Vec3::ZERO);
        let other = creature(&mut w, area, group, Vec3::new(5.0, 0.0, 0.0));
        w.creature_data_mut(me).perception.replace([other]);
        w.creature_data_mut(other).perception.replace([me]);
        (w, me, other)
    }

    fn pending_of(w: &World, id: u32) -> Vec<u32> {
        w.creature_data(id).perception.pending().to_vec()
    }

    /// A creature of the module, for a command's caller.
    fn caller(w: &mut World) -> u32 {
        w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO)
    }

    /// `ScriptCommand::GETGROUPHOSTILITY` (0x0065B920) reads what SetGroupHostility last set: hostile answers 1, set
    /// back to not hostile answers 0, a default pair turned off answers 0.
    #[test]
    fn getgrouphostility_0x0065b920_follows_set_group_hostility() {
        let mut w = World::default();
        let c = caller(&mut w);
        for (a, b, value) in [(3, 6, 1), (3, 6, 0), (GROUP_PC, GROUP_HOSTILE, 0)] {
            set_group_hostility(&mut w, a, b, value);
            assert_eq!(
                call(&mut w, c, GET_GROUP_HOSTILITY, &[I(a), I(b)]),
                [I(value)],
                "{a} {b}"
            );
        }
    }

    /// A failed pop fails the command (-0x27F) and changes nothing: `ScriptCommand::GETGROUPHOSTILITY` (0x0065B920) of
    /// the first group (`JNZ` 0x0065B938 not taken, 0x0065B93A) or the second (`JZ` 0x0065B958);
    /// `ScriptCommand::SETGROUPHOSTILITY` (0x0065B9A0, 0x0065B9B7) of the first group, the second or the value;
    /// `ScriptCommand::SETGROUPID` (0x0065BB00, 0x0065BB16) of the object or the group; `ScriptCommand::RESETREACTION`
    /// (0x0065BBE0, 0x0065BBF4) of the object.
    #[test]
    fn group_commands_a_failed_pop_fails_and_changes_nothing() {
        let mut w = World::default();
        let c = caller(&mut w);
        call(&mut w, c, SET_REACTION_OVERRIDE, &[O(c), I(1)]);
        let hostility = w.saved_hostility_rows();
        for (case, command, cells) in [
            ("GetGroupHostility's first group", GET_GROUP_HOSTILITY, vec![O(c), I(1)]),
            (
                "GetGroupHostility's second group",
                GET_GROUP_HOSTILITY,
                vec![I(1), F(1.0)],
            ),
            (
                "SetGroupHostility's first group",
                SET_GROUP_HOSTILITY,
                vec![F(3.0), I(6), I(1)],
            ),
            (
                "SetGroupHostility's second group",
                SET_GROUP_HOSTILITY,
                vec![I(3), F(6.0), I(1)],
            ),
            (
                "SetGroupHostility's value",
                SET_GROUP_HOSTILITY,
                vec![I(3), I(6), F(1.0)],
            ),
            ("SetGroupId's object", SET_GROUP_ID, vec![I(1), I(5)]),
            ("SetGroupId's group", SET_GROUP_ID, vec![O(c), F(5.0)]),
            ("ResetReaction's object", RESET_REACTION, vec![I(1)]),
        ] {
            assert!(
                !crate::scripting::contract_tests::call(&mut w, c, command, &cells).ok(),
                "{case}"
            );
            assert_eq!(w.saved_hostility_rows(), hostility, "{case}");
            assert_eq!(w.standing(c).unwrap().allegiance.group, -1, "{case}");
            assert_eq!(w.standing(c).unwrap().allegiance.reaction_override(), Some(1), "{case}");
        }
    }

    /// `ScriptCommand::SETGROUPHOSTILITY` (0x0065B9A0) pops the first group (0x0065B9AE), the second (0x0065B9CD), then
    /// the value (0x0065B9E0), and hands them on in that order (0x0065B9FF..0x0065BA05); nothing is pushed.
    #[test]
    fn setgrouphostility_0x0065b9a0_pops_the_groups_then_the_value() {
        let mut w = World::default();
        let c = caller(&mut w);
        let left = call(&mut w, c, SET_GROUP_HOSTILITY, &[I(4), I(9), I(1)]);
        assert!(left.is_empty(), "{left:?}");
        assert!(w.hostile(4, 9));
        assert!(!w.hostile(9, 1));
        assert!(!w.hostile(4, 1));
    }

    /// `ScriptCommand::SETGROUPID` (0x0065BB00) pops the object (0x0065BB0D), then the group (0x0065BB2C): the group
    /// goes to the object named, not to the caller, and nothing is pushed; `CCCreature::ForScript_SetGroupId`
    /// (0x006B8450) stores a different group (+0x3C0, 0x006B8460). `ScriptCommand::GETGROUPID` (0x0065BAA0) pops one
    /// object (0x0065BAAB) and pushes one int (0x0065BAE1): the group SetGroupId last gave the creature named, not the
    /// caller's; it only reads, so asking twice answers the same.
    #[test]
    fn setgroupid_0x0065bb00_and_getgroupid_0x0065baa0_the_named_creatures_group() {
        let mut w = World::default();
        let caller = caller(&mut w);
        let named = w.add(ObjectType::Creature, "n", "n", w.module(), Vec3::ZERO);
        let left = call(&mut w, caller, SET_GROUP_ID, &[O(named), I(6)]);
        assert!(left.is_empty(), "{left:?}");
        assert_eq!(w.standing(named).unwrap().allegiance.group, 6);
        assert_eq!(w.standing(caller).unwrap().allegiance.group, -1);
        call(&mut w, caller, SET_GROUP_ID, &[O(caller), I(3)]);
        for group in [7, 8, GROUP_FRIENDLY] {
            call(&mut w, caller, SET_GROUP_ID, &[O(named), I(group)]);
            for _ in 0..2 {
                assert_eq!(call(&mut w, caller, GET_GROUP_ID, &[O(named)]), [I(group)]);
            }
            assert_eq!(w.standing(named).unwrap().allegiance.group, group);
        }
    }

    /// A creature's change runs `OnGroupChanged` (CALL 0x006B8250 at 0x006B8466): its cached IsHostile is the party
    /// group's hostility to the new group, and the creature it perceives whose hostility to it changes is queued.
    #[test]
    fn setgroupid_0x0065bb00_a_change_runs_on_group_changed() {
        let (mut w, me, other) = hostility_fixture(GROUP_FRIENDLY);
        call(&mut w, other, SET_GROUP_ID, &[O(other), I(GROUP_HOSTILE)]);
        assert!(w.creature_data(other).hostility.is_hostile);
        assert_eq!(pending_of(&w, other), [me]);
        call(&mut w, other, SET_GROUP_ID, &[O(other), I(GROUP_FRIENDLY)]);
        assert!(!w.creature_data(other).hostility.is_hostile);
    }

    /// `CCCreature::ForScript_SetGroupId` (0x006B8450) returns for the group held (`CMP`/`JZ` at 0x006B845A): no
    /// `OnGroupChanged`, so no cache written and nothing queued; a creature never grouped holds -1.
    #[test]
    fn setgroupid_0x0065bb00_the_group_held_changes_nothing() {
        let (mut w, me, other) = hostility_fixture(GROUP_FRIENDLY);
        call(&mut w, other, SET_GROUP_ID, &[O(other), I(GROUP_FRIENDLY)]);
        assert!(!w.creature_data(other).hostility.is_hostile);
        assert!(pending_of(&w, other).is_empty());
        assert!(pending_of(&w, me).is_empty());
        let fresh = w.add(ObjectType::Creature, "f", "f", w.module(), Vec3::ZERO);
        call(&mut w, fresh, SET_GROUP_ID, &[O(fresh), I(-1)]);
        assert!(!w.creature_data(fresh).hostility.is_hostile);
        assert_eq!(call(&mut w, fresh, GET_GROUP_ID, &[O(fresh)]), [I(-1)]);
    }

    /// Any other object takes the group as a plain write (`CCObject::ForScript_SetGroupId` 0x00699FF0): no cache, no
    /// queue.
    #[test]
    fn setgroupid_0x0065bb00_another_object_is_a_plain_write() {
        let (mut w, me, _) = hostility_fixture(GROUP_FRIENDLY);
        let area = w.place(me).unwrap().area;
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.creature_data_mut(me).perception.insert(p);
        for _ in 0..2 {
            call(&mut w, me, SET_GROUP_ID, &[O(p), I(GROUP_HOSTILE)]);
            assert_eq!(call(&mut w, me, GET_GROUP_ID, &[O(p)]), [I(GROUP_HOSTILE)]);
        }
        assert!(w.creature(p).is_none_or(|c| !c.hostility.is_hostile));
        assert!(pending_of(&w, me).is_empty());
    }

    /// An id naming nothing, an area, the module or the party (none an object to `GetObjectById` 0x005D5BE0) is left
    /// be, and the command succeeds: SetGroupId (`JZ` at 0x0065BB46) writes no group, ResetReaction (`JZ` at
    /// 0x0065BC10) clears no override, and an object's override elsewhere stays.
    #[test]
    fn setgroupid_0x0065bb00_and_resetreaction_0x0065bbe0_no_object_found_changes_nothing() {
        let mut w = World::default();
        let c = caller(&mut w);
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        call(&mut w, c, SET_REACTION_OVERRIDE, &[O(c), I(1)]);
        for id in [area, w.module(), w.party(), 0x7777_7777] {
            assert!(call(&mut w, c, SET_GROUP_ID, &[O(id), I(5)]).is_empty(), "{id}");
            if id != 0x7777_7777 {
                assert_eq!(w.standing(id).unwrap().allegiance.group, -1, "{id}");
            }
            assert!(call(&mut w, c, RESET_REACTION, &[O(id)]).is_empty(), "{id}");
        }
        assert_eq!(w.standing(c).unwrap().allegiance.group, -1);
        assert_eq!(w.standing(c).unwrap().allegiance.reaction_override(), Some(1));
    }

    /// `ScriptCommand::RESETREACTION` (0x0065BBE0) pops one object (0x0065BBEB) and pushes nothing: the override
    /// cleared is the named object's, not the caller's. Both the flag and the value go (0x0065BC12, 0x0065BC18): a
    /// creature of a group not hostile, overridden hostile, is not hostile; a later override is set afresh, and a reset
    /// of an object with none changes nothing.
    #[test]
    fn resetreaction_0x0065bbe0_clears_the_named_objects_flag_and_value() {
        let (mut w, me, other) = hostility_fixture(GROUP_FRIENDLY);
        call(&mut w, me, SET_REACTION_OVERRIDE, &[O(me), I(1)]);
        call(&mut w, me, SET_REACTION_OVERRIDE, &[O(other), I(1)]);
        let left = call(&mut w, me, RESET_REACTION, &[O(other)]);
        assert!(left.is_empty(), "{left:?}");
        assert_eq!(w.standing(other).unwrap().allegiance.reaction_override(), None);
        assert_eq!(w.standing(me).unwrap().allegiance.reaction_override(), Some(1));
        // The flag and the value cleared, with the caller not overridden itself.
        let (mut w, me, other) = hostility_fixture(GROUP_FRIENDLY);
        call(&mut w, me, SET_REACTION_OVERRIDE, &[O(other), I(1)]);
        call(&mut w, me, RESET_REACTION, &[O(other)]);
        assert!(!crate::game::combat::hostile_to(&w, me, other));
        assert!(!crate::game::combat::hostile_to_group(&w, GROUP_PC, other));
        call(&mut w, me, RESET_REACTION, &[O(other)]);
        assert_eq!(w.standing(other).unwrap().allegiance.reaction_override(), None);
        call(&mut w, me, SET_REACTION_OVERRIDE, &[O(other), I(1)]);
        assert!(crate::game::combat::hostile_to(&w, me, other));
    }

    /// A creature of a hostile group, overridden not hostile, is hostile again: to the creature and to the group.
    /// Nothing is called after the stores (0x0065BC1E): no one is queued and no cached IsHostile is written.
    #[test]
    fn resetreaction_0x0065bbe0_an_override_of_zero_is_undone_telling_no_one() {
        let (mut w, me, other) = hostility_fixture(GROUP_HOSTILE);
        call(&mut w, me, SET_REACTION_OVERRIDE, &[O(other), I(0)]);
        assert!(!crate::game::combat::hostile_to(&w, me, other), "fixture: overridden");
        call(&mut w, me, RESET_REACTION, &[O(other)]);
        assert!(crate::game::combat::hostile_to(&w, me, other));
        assert!(crate::game::combat::hostile_to_group(&w, GROUP_PC, other));
        assert!(pending_of(&w, me).is_empty());
        assert!(pending_of(&w, other).is_empty());
        for id in [me, other] {
            assert!(!w.creature_data(id).hostility.is_hostile);
        }
    }

    /// Whatever `GetObjectById` finds is reset, a placeable as a creature.
    #[test]
    fn resetreaction_0x0065bbe0_any_object_is_reset() {
        let mut w = World::default();
        let c = caller(&mut w);
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        call(&mut w, c, SET_REACTION_OVERRIDE, &[O(p), I(1)]);
        call(&mut w, c, RESET_REACTION, &[O(p)]);
        assert_eq!(w.standing(p).unwrap().allegiance.reaction_override(), None);
    }
}
