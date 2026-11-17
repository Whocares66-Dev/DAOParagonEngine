//! The script commands' handlers of an object's name, tag, team and hostility, each a slot of the exe's `CVirtualMachineCommands` table.

use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use crate::world::objects::MAX_HEALTH;
use crate::world::objects::script_commands::{DOG_TAG, OBJECTS};
use crate::world::state::object::ObjectType;

impl Functions<'_> {
    pub(crate) fn get_team(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // GetTeam (COMMAND_GETTEAM 0x0066E570, over `CCArea::GetTeam` 0x0066E3D0): the current area's team of
        // one object type, in the order the objects joined it (`AddObjectToTeam` 0x00687980). The type is
        // `OBJECT_TYPE_*`'s highest set bit as the exe's own number (log2 + 1; creature 32 is its 6): a
        // combined mask asks for its highest type alone, a type of 0 or less for none. Team -1 is no team and
        // answers an empty array; nMembersType is optional (creatures).
        let team = m.pop_int()?;
        // GetTeam 808 (0x0066E570): the type is popped for more than 1 argument alone (`0066E5D6 CMP argc,1 / JLE`), else it
        // stays 6, the creature's number, OBJECT_TYPE_CREATURE (32) as a script's mask.
        let kind = if args > 1 {
            m.pop_int()?
        } else {
            1 << (crate::scripting::commands::GET_TEAM_DEFAULT_TYPE - 1)
        };
        let wanted = (kind > 0).then(|| 1 << kind.ilog2());
        // Only the module's current area's team (0x0066E638 CurrentArea, then CCArea::GetTeam 0x0066E3D0); none without one.
        let area = crate::game::party::selection::current_area(self.world); // CurrentArea called at 0x0066E631
        let mut ids: Vec<(i32, u32)> = if team == -1 || area.is_none() {
            Vec::new()
        } else {
            self.world
                .ids()
                .into_iter()
                .filter_map(|id| {
                    let o = self.world.get(id)?;
                    (Some(o.kind.bit()) == wanted
                        && Some(o.area) == area
                        && o.state.get("team").copied().unwrap_or(-1) == team)
                        .then(|| (o.state.get("team_seq").copied().unwrap_or(0), id))
                })
                .collect()
        };
        ids.sort_unstable();
        m.push(Value::array(
            OBJECTS,
            ids.into_iter().map(|(_, id)| Value::Object(id)).collect(),
        ));
        Ok(())
    }

    // IsObjectHostile 0x0065BA20 (ForScript_IsObjectHostile 0x0064BB40: both ids resolved as creatures, then IsCreatureHostile)
    pub(crate) fn is_object_hostile(&mut self, m: &mut Machine) -> Result<(), String> {
        // By their groups, as GetGroupHostility, unless the target's reaction is
        // overridden (SetReactionOverride): the same answer perception takes.
        let a = m.pop_object()?;
        let b = m.pop_object()?;
        let hostile = self.world.get(a).is_some()
            && self.world.get(b).is_some()
            && crate::game::combat::hostile_to(self.world, a, b);
        m.push(Value::Int(hostile.into()));
        Ok(())
    }

    // SetName 0x0066BA00: handler (DAOLib dev/script_commands)
    pub(crate) fn set_name(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let name = m.pop_string()?;
        // `GetObjectById` (0x005D5BE0, called at 0x0066BAA2): an area, the module or the party answers null as no
        // object does, and nothing is named (the `JZ` at 0x0066BAAB): `World::object_mut`.
        if let Some(o) = self.world.object_mut(o) {
            // `0066babf`: the object whose tag is exactly gen00fl_dog (a case-sensitive wstring compare) also gives
            // the party its dog's name (+0x48C, `PartyNames::dog`); the party always exists here (0x0066BACE).
            let is_dog = o.tag == DOG_TAG;
            o.strings.insert("name", name.to_string());
            if is_dog {
                self.world.party_state.names.dog = name.to_string();
            }
        }
        Ok(())
    }

    pub(crate) fn set_tag(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetTag (0x006693E0, objects.md): the object out of the module's tag index and
        // back in with the tag as given (World::retag, which registers it again). An empty tag does nothing
        // (the string's length tested at 0x0066949A), so a tag cannot be cleared; nor does an area, the module
        // or the party. The tag "player" is taken only by a creature whose CharType is 1 (`CCObject::SetTag`
        // 0x00696590: its slot 0x10's creature, `CMP byte [EDI+0x7D4], 1` at 0x006965B6, `World::is_hero`),
        // not by the world's hero as such: any other object keeps its old tag, put back in the index all the
        // same.
        let o = m.pop_object()?;
        let tag = m.pop_string()?;
        let Some(x) = self.world.object(o) else {
            return Ok(());
        };
        if tag.is_empty() {
            return Ok(());
        }
        let tag = if &*tag == "player" && !self.world.is_hero(o) {
            x.tag.clone()
        } else {
            tag.to_string()
        };
        self.world.retag(o, &tag);
        Ok(())
    }

    pub(crate) fn deprecated_get_max_health(&mut self, m: &mut Machine) -> Result<(), String> {
        // Deprecated_GetMaxHealth (0x0065A2C0, the object's slot +0x128; DAOLib
        // dev/script_commands/stats.md): a creature's health's total, truncated; a
        // placeable's maximum (+0x670, as SetMaxHealth keeps it); every other object, a
        // waypoint too, and no object, -1.
        let o = m.pop_object()?;
        let v = match self.world.get(o).map(|o| o.kind) {
            Some(ObjectType::Creature) => self
                .property(o, crate::game::combat::HEALTH, crate::world::properties::TOTAL)
                .map_or(0, |v| v as i32),
            Some(ObjectType::Placeable) => self
                .world
                .get(o)
                .map_or(0, |o| o.state.get(MAX_HEALTH).copied().unwrap_or(0)),
            _ => -1,
        };
        m.push(Value::Int(v));
        Ok(())
    }
}

/// `ScriptCommand::ISHOSTILE` (0x0065BA20): two objects popped, `ForScript_IsObjectHostile(first, second)` (0x0064BB40: both
/// as creatures, then `IsCreatureHostile` 0x0064B900) pushed as an int.
#[cfg(test)]
mod is_object_hostile_tests {
    use crate::math::Vec3;
    use crate::scripting::commands::Functions;
    use crate::scripting::commands::names::{IS_OBJECT_HOSTILE, SET_REACTION_OVERRIDE};
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::Op;
    use crate::scripting::machine::Script;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value;
    use crate::test_support::{call, creature, world};
    use crate::world::World;
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    fn hostile(w: &mut World, a: u32, b: u32) -> Vec<Value> {
        let hero = w.hero();
        call(w, hero, IS_OBJECT_HOSTILE, &[Value::Object(a), Value::Object(b)])
    }

    fn set_override(w: &mut World, c: u32, v: i32) {
        let hero = w.hero();
        call(w, hero, SET_REACTION_OVERRIDE, &[Value::Object(c), Value::Int(v)]);
    }

    /// 0x0064B966..0x0064B980: with no override, the groups' table, either way round.
    #[test]
    fn is_object_hostile_0x0065ba20_answers_the_groups_hostility() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 5, Vec3::ZERO);
        let b = creature(&mut w, area, 6, Vec3::ZERO);
        assert_eq!(hostile(&mut w, a, b), [Value::Int(0)]);
        assert_eq!(hostile(&mut w, b, a), [Value::Int(0)]);
        w.set_hostile(5, 6, true);
        assert_eq!(hostile(&mut w, a, b), [Value::Int(1)]);
        assert_eq!(hostile(&mut w, b, a), [Value::Int(1)]);
    }

    /// The same group is never hostile, overrides or not: `CMP ESI, EDI` at 0x0064B948 sends it to the table, which
    /// holds no group hostile to itself.
    #[test]
    fn is_object_hostile_0x0065ba20_is_0_within_one_group_even_overridden() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 5, Vec3::ZERO);
        let c = creature(&mut w, area, 5, Vec3::ZERO);
        assert_eq!(hostile(&mut w, a, c), [Value::Int(0)]);
        set_override(&mut w, a, 1);
        set_override(&mut w, c, 1);
        assert_eq!(
            hostile(&mut w, a, c),
            [Value::Int(0)],
            "one group: the table, not the override"
        );
    }

    /// `GetCreatureById` (0x005D58C0) null on either side, tested at 0x0064B90C and 0x0064B914: 0 for no object, a
    /// placeable, an area or the module, even against a creature of a hostile group.
    #[test]
    fn is_object_hostile_0x0065ba20_is_0_for_anything_not_a_creature() {
        let (mut w, area) = world();
        w.set_hostile(5, 6, true);
        let a = creature(&mut w, area, 5, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.get_mut(p).unwrap().state.insert("group", 6);
        let module = w.module();
        for other in [p, area, module, OBJECT_INVALID, 0x7777] {
            assert_eq!(hostile(&mut w, a, other), [Value::Int(0)], "{other:#x}");
            assert_eq!(hostile(&mut w, other, a), [Value::Int(0)], "{other:#x}");
        }
    }

    /// 0x0064B938..0x0064B95F: creatures of different groups, either with an override, answer 1 only where either's
    /// override is 1; an override of 0 makes hostile groups 0, one of 1 makes friendly groups 1.
    #[test]
    fn is_object_hostile_0x0065ba20_lets_an_override_decide_between_groups() {
        let (mut w, area) = world();
        w.set_hostile(5, 6, true);
        let a = creature(&mut w, area, 5, Vec3::ZERO);
        let b = creature(&mut w, area, 6, Vec3::ZERO);
        let friend = creature(&mut w, area, 7, Vec3::ZERO);
        set_override(&mut w, b, 0);
        assert_eq!(hostile(&mut w, a, b), [Value::Int(0)]);
        assert_eq!(hostile(&mut w, b, a), [Value::Int(0)]);
        set_override(&mut w, a, 1);
        assert_eq!(hostile(&mut w, a, b), [Value::Int(1)], "either side's 1");
        assert_eq!(hostile(&mut w, b, a), [Value::Int(1)]);
        assert_eq!(
            hostile(&mut w, a, friend),
            [Value::Int(1)],
            "1 against a friendly group"
        );
        assert_eq!(hostile(&mut w, friend, a), [Value::Int(1)]);
    }

    /// IsObjectHostile over the cells given (the first popped first), above an int 5; the stack left, none where it fails.
    fn over(w: &mut World, cells: Vec<Value>) -> Option<Vec<Value>> {
        let mut ops = vec![Op::Const(Value::Int(5))];
        ops.extend(cells.into_iter().rev().map(Op::Const));
        ops.push(Op::Action {
            command: IS_OBJECT_HOSTILE,
            args: 2,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let ran = machine.run(&script, &mut Functions::new(w));
        ran.ok().map(|()| machine.stack().to_vec())
    }

    /// 0x0065BA31 then 0x0065BA51: two objects popped and one int pushed above what was there; a value not an object in
    /// either place fails the call (0x0065BA38, 0x0065BA58).
    #[test]
    fn is_object_hostile_0x0065ba20_pops_two_objects_and_pushes_an_int() {
        let (mut w, area) = world();
        w.set_hostile(5, 6, true);
        let a = creature(&mut w, area, 5, Vec3::ZERO);
        let b = creature(&mut w, area, 6, Vec3::ZERO);
        let stack = over(&mut w, vec![Value::Object(a), Value::Object(b)]).unwrap();
        assert_eq!(stack, [Value::Int(5), Value::Int(1)]);
        assert!(over(&mut w, vec![Value::Int(1), Value::Object(b)]).is_none());
        assert!(over(&mut w, vec![Value::Object(a), Value::Int(1)]).is_none());
    }
}
