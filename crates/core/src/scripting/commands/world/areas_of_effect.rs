//! The area-of-effect script commands' handlers (GetAOEFlags, SetAOEFlags, GetCreaturesInAOE, IsInAOE), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use crate::world::objects::script_commands::OBJECTS;

impl Functions<'_> {
    pub(crate) fn get_aoe_flags(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // GetAOEFlags (0x00668A20, the AOE cast's block at 0x00668CA7, aoe.md): the area of effect's +0x4DC;
        // 0 for anything else.
        let (o, _, _) = Self::pop_object_property(m, args)?;
        let flags = self
            .game
            .world
            .get(o)
            .and_then(|o| o.aoe.as_ref())
            .map_or(0, |a| a.flags);
        m.push(Value::Int(flags));
        Ok(())
    }

    pub(crate) fn set_aoe_flags(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // SetAOEFlags (0x0066BE50, at 0x0066C0EE): the int whole into +0x4DC; nothing for anything else.
        let (o, flags) = Self::pop_object_property_value(m, args)?;
        if let Some(a) = self.game.world.get_mut(o).and_then(|o| o.aoe.as_mut()) {
            a.flags = flags;
        }
        Ok(())
    }

    pub(crate) fn get_creatures_in_aoe(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetCreaturesInAOE (0x00672CC0 → 0x007E5E60): the area's creatures listed in the area of effect.
        let aoe = m.pop_object()?;
        let creatures = crate::game::combat::aoe::creatures_in(self.game.world, aoe);
        m.push(Value::array(
            OBJECTS,
            creatures.into_iter().map(Value::Object).collect(),
        ));
        Ok(())
    }

    pub(crate) fn is_in_aoe(&mut self, m: &mut Machine) -> Result<(), String> {
        // IsInAOE (0x0066E040, aoe.md): whether the creature's list of the areas of effect
        // it has entered, as their scans keep it (+0xBA8, 0x006AE2B0), holds the id; FALSE for
        // anything not a creature, and for an id that is no area of effect (not looked up).
        let creature = m.pop_object()?;
        let aoe = m.pop_object()?;
        m.push(Value::Int(
            crate::game::combat::aoe::listed(self.game.world, creature, aoe).into(),
        ));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::game::combat::aoe::AoeData;
    use crate::math::Vec3;

    use crate::scripting::value::Value;
    use crate::test_support::{creature, world};
    use crate::world::state::object::ObjectType;

    /// `ScriptCommand::SetObjectProperty` (0x0066BE50), case 0x14F: an area of effect (slot 0x0C) takes the int whole at
    /// +0x4DC (0x0066C109); a creature, which has no such slot, is given nothing and the script goes on.
    #[test]
    fn set_object_property_0x0066be50_aoe_flags_keeps_the_int_whole() {
        use crate::scripting::commands::names::SET_AOE_FLAGS;
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let aoe = w.add(ObjectType::AreaOfEffect, "e", "e", area, Vec3::ZERO);
        w.get_mut(aoe).unwrap().aoe = Some(AoeData::default());
        crate::test_support::call(&mut w, c, SET_AOE_FLAGS, &[Value::Object(aoe), Value::Int(0x1234)]);
        assert_eq!(w.get(aoe).unwrap().aoe.as_ref().unwrap().flags, 0x1234);
        assert!(crate::test_support::call(&mut w, c, SET_AOE_FLAGS, &[Value::Object(c), Value::Int(3)]).is_empty());
        assert!(w.get(c).unwrap().aoe.is_none());
    }
}
