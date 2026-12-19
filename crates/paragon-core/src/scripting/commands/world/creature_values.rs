//! The script commands' handlers of a creature's name, appearance, gore, death and properties, each a slot of the exe's
//! `CVirtualMachineCommands` table.

use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use crate::world::creature::life;
use crate::world::properties;
use crate::world::properties::PropertyValue;
use crate::world::state::object::ObjectType;
use std::sync::Arc;

impl Functions<'_> {
    // SetCreaturesGlobalMaxTimeBeforeDecay (0x00665630): the engine's global, stored as given (decay.rs).
    pub(crate) fn set_creatures_global_max_time_before_decay(&mut self, m: &mut Machine) -> Result<(), String> {
        self.game.world.deaths_mut().decay.total_ms = f64::from(m.pop_int()?);
        Ok(())
    }

    pub(crate) fn get_appearance_type(&self, m: &mut Machine) -> Result<(), String> {
        // GetAppearanceType (0x0065D6D0, DAOLib dev/script_commands/bio_appearance.md): a
        // creature's apr_base row, a placeable's placeable_types row, each a u16; -1 for
        // anything else and no object.
        let o = m.pop_object()?;
        let v = self
            .game
            .world
            .get(o)
            .zip(self.game.world.model_state(o))
            .map_or(-1, |(o, m)| match o.kind {
                ObjectType::Creature | ObjectType::Placeable => m.appearance & 0xFFFF,
                _ => -1,
            });
        m.push(Value::Int(v));
        Ok(())
    }

    // GetName 0x0066BBA0: handler (DAOLib dev/script_commands)
    pub(crate) fn get_name(&self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?; // CALL StackPopObject at 0x0066BBF2
        // The id is tried as an object (`GetObjectById` 0x005D5BE0 at 0x0066BC1D), then as an area
        // (`GetAreaById` 0x005D5960 at 0x0066BC4F), then as the module (`GetModuleById` 0x005D5910 at 0x0066BC7A);
        // none of them (the party, an id naming nothing) leaves the empty string the handler began with
        // (0x0066BBDA).
        let name = match self.game.world.get(o) {
            // `LocString::GetText` of the name attribute (`CCObject` +0xD4 at 0x0066BC33, `CCArea::areaName` +0x158 at
            // 0x0066BC58): inline literal text first, else talk-table lookup of strref, else ""
            // ([`TlkString::get_text`](crate::world::state::object::TlkString::get_text)).
            Some(x) if x.kind.is_object() || x.kind == ObjectType::Area => {
                x.name.get_text(|id| self.game.tables.string(id as i32))
            }
            // The module answers its name (`CCModule::ForScript_GetName` 0x0051B370, module +0x230, at 0x0066BC8A).
            Some(x) if x.kind == ObjectType::Module => self.game.world.module_lists().module_name.clone(),
            _ => String::new(),
        };
        m.push(Value::String(Arc::from(name))); // CALL StackPushString at 0x0066BCB7
        Ok(())
    }

    pub(crate) fn get_creature_gore_level(&self, m: &mut Machine) -> Result<(), String> {
        // GetCreatureGoreLevel (0x0065D5D0, bio_appearance.md): a creature's gore (its
        // appearance's +0x180); 0.0 for anything else. The exe answers 0.0 when the gore option is off:
        // the option is `ShowGore`, the client options' byte at +0x88 (`[0x00C32938]+0x88` read by
        // 0x00838210; registered with the id 0x4F7C9 just before `ShowTutorials`, +0x98: [I], strong;
        // bio_appearance.md): the host's `interface.show_gore`.
        let o = m.pop_object()?;
        let v = self.game.world.gore_level(o);
        m.push(Value::Float(v));
        Ok(())
    }

    pub(crate) fn set_creature_gore_level(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetCreatureGoreLevel (0x0065D650, bio_appearance.md): on a creature, within 0
        // and 1 (CAppearance::SetGore stores 1.0 for a NaN, 0x0065D6AD: its compare is unordered); the model's
        // blood is the host's to draw from it.
        let o = m.pop_object()?;
        let g = m.pop_float()?;
        self.game.world.set_gore(o, g); // CALL 0x00747C40 in 0x0065D650
        Ok(())
    }

    pub(crate) fn is_dead(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        // IsDead (0x0065A3A0 -> 0x00695300): the slot +0x120's health, GetHealth's, at or
        // below 0; an invalid object, 0. There is no dead flag.
        properties::read_property_tables(self.game.world, self.game.tables);
        m.push(Value::Int(self.game.world.is_dead(o).into()));
        Ok(())
    }

    /// Reads a creature's property value (1..=4), or `-1.0` for anything not a creature or unknown kind.
    pub(in crate::scripting::commands) fn pop_creature_property_value(
        &mut self,
        m: &mut Machine,
    ) -> Result<f32, String> {
        const PROPERTY_ATTRIBUTE_DAMAGE_SCALE: i32 = 12;
        let o = m.pop_object()?;
        let property = m.pop_int()?;
        let kind = m.pop_int()?;
        let known_kind = PropertyValue::from_script(kind).filter(|_| self.is_creature(o));
        Ok(match known_kind {
            Some(kind) => {
                let value = life::property(self.game.world, self.game.tables, o, property, kind).unwrap_or(-1.0);
                if property == PROPERTY_ATTRIBUTE_DAMAGE_SCALE && kind == PropertyValue::Total && value >= 0.0 {
                    self.game.world.mod_hooks().apply_damage_scale(value)
                } else {
                    value
                }
            }
            None => -1.0,
        })
    }

    pub(crate) fn get_creature_property(&mut self, m: &mut Machine) -> Result<(), String> {
        let v = self.pop_creature_property_value(m)?;
        m.push(Value::Float(v));
        Ok(())
    }

    pub(crate) fn get_creature_property_type(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetCreaturePropertyType (0x0066D120, over ForScript_GetCreaturePropertyType 0x0066C770: ids below 1000 the
        // creature's own store, 1000 to 1999 a second one, 2000 and up the party's, the property object's class
        // answering): the class of the property object the creature's store built from properties.gda's Type
        // (PROPERTY_TYPE_*: attribute 1, simple 2, depletable 3, derived 4); 0 for anything not a creature or a
        // property the store has not (properties.rs's rows; none with no tables at hand).
        let o = m.pop_object()?;
        let property = m.pop_int()?;
        let creature = self.is_creature(o);
        properties::read_property_tables(self.game.world, self.game.tables);
        let v = match self.game.world.property_kind(o, property) {
            Some(kind) if creature => kind.script_number(),
            _ => 0,
        };
        m.push(Value::Int(v));
        Ok(())
    }

    // SetCreatureProperty 0x00669890: handler (DAOLib dev/script_commands)
    pub(crate) fn set_creature_property(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let property = m.pop_int()?;
        let value = m.pop_float()?;
        let kind = m.pop_int()?;
        // Only a creature (`GetCreatureById` 0x005D58C0, the JZ at 0x00669907) and a kind of 1 to 4 (the jump
        // table's bound, `ADD EAX,-1; CMP EAX,3; JA` at 0x00669923) reach a setter: TOTAL and BASE `SetBase`, CURRENT
        // `SetCurrent`, MODIFIER `SetModifier`. Anything else writes nothing and notifies nothing.
        if let Some(kind) = PropertyValue::from_script(kind).filter(|_| self.is_creature(o)) {
            life::set_property(&mut self.game, o, property, kind, value);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::scripting::commands::names::GET_NAME;
    use crate::scripting::value::Value::{Object as O, String as S};
    use crate::test_support::{Strings, call_with_data, world};
    use std::sync::Arc;

    /// `GetName` (0x0066BBA0) calls `LocString::GetText` on `CCArea::areaName`, returning inline text when set and
    /// falling back to the talk-table strref otherwise.
    #[test]
    fn get_name_returns_inline_text_and_strref_for_area() {
        let (mut w, area) = world();
        let hero = w.hero();
        let strings = Strings::default().string(43, "Lothering");

        w.get_mut(area).unwrap().name.strref = Some(43);
        let (ran, stack) = call_with_data(&mut w, Some(&strings), hero, GET_NAME, &[O(area)], 1);
        assert!(ran.is_ok());
        assert_eq!(stack, [S(Arc::from("Lothering"))]);

        w.get_mut(area).unwrap().name.text = Some("Custom Keep".into());
        w.get_mut(area).unwrap().name.strref = Some(-1);
        let (ran, stack) = call_with_data(&mut w, Some(&strings), hero, GET_NAME, &[O(area)], 1);
        assert!(ran.is_ok());
        assert_eq!(stack, [S(Arc::from("Custom Keep"))]);
    }
}
