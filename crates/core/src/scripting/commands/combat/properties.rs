//! The creature property script commands' handlers (health, mana, stamina, attributes), each a slot of the exe's
//! `CVirtualMachineCommands` table.

use crate::game::combat;
use crate::game::combat::MANA_STAMINA;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{
    GET_CREATURE_MANA, GET_CREATURE_STAMINA, SET_CREATURE_MANA, SET_CREATURE_STAMINA,
};
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use crate::world::creature::life;
use crate::world::properties;
use crate::world::properties::{BASE, CURRENT, TOTAL};
use crate::world::state::object::ObjectType;

impl Functions<'_> {
    // Properties.
    pub(crate) fn get_health(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetHealth (0x0065A1E0, the object's slot +0x120; DAOLib dev/script_commands/stats.md): a creature's health's
        // current, truncated; a placeable's health (+0x66C, as SetPlaceableHealth keeps it); a waypoint's slot answers
        // 1; every other object, and no object, -1. IsDead (game.rs) answers from the same slot.
        let o = m.pop_object()?;
        properties::read_property_tables(self.game.world, self.game.tables());
        m.push(Value::Int(self.game.world.health_of(o)));
        Ok(())
    }

    pub(crate) fn set_max_health(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetMaxHealth (0x0065A330, its slot call at 0x0065A388, stats.md): the value sign-extended from its low 16
        // bits. A creature's slot (0x006AB5B0) sets its health's CURRENT, not its maximum (script.ldf's "maximum
        // health" is not what the exe does): within its minimum and its total, the base and modifier untouched, and
        // with no health-changed notification (`set_health`). A placeable's (0x00750F70) keeps it as its maximum
        // (+0x670), its health left as it is. Anything else, nothing: the plain CCObject's slot, which an item, a
        // trigger, a waypoint, an area of effect, a sound object and a visual effect inherit, is `Stub::NoOp_4`
        // (0x00455850, a bare `RET 0x4`). No object (0x0065A376), nothing.
        let o = m.pop_object()?;
        let n = i32::from(m.pop_int()? as i16);
        match self.game.world.get(o).map(|o| o.kind) {
            Some(ObjectType::Creature) => {
                properties::read_property_tables(self.game.world, self.game.tables());
                life::set_health(self.game.world, o, n); // slot +0x12C, 0x0065A388
            }
            Some(ObjectType::Placeable) => {
                if let Some(h) = self.game.world.placeable_mut(o) {
                    h.durability.max_health = n;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// The handler of `GET_CREATURE_MANA | GET_CREATURE_MAX_MANA | GET_CREATURE_STAMINA | GET_CREATURE_MAX_STAMINA`.
    pub(crate) fn get_creature_mana(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        // GetCreatureMana, GetCreatureMaxMana, GetCreatureStamina, GetCreatureMaxStamina
        // (0x0066CC30 and 0x0066CDC0, each pair one handler, stats.md): property 8's
        // current or total, truncated, whatever the class; -1 for anything not a creature.
        let o = m.pop_object()?;
        let kind = if matches!(command, GET_CREATURE_MANA | GET_CREATURE_STAMINA) {
            CURRENT
        } else {
            TOTAL
        };
        let v = if self.is_creature(o) {
            life::property(self.game.world, self.game.tables(), o, MANA_STAMINA, kind).map_or(0, |v| v as i32)
        } else {
            -1
        };
        m.push(Value::Int(v));
        Ok(())
    }

    /// The handler of `SET_CREATURE_MANA | SET_CREATURE_STAMINA | SET_CREATURE_MAX_MANA | SET_CREATURE_MAX_STAMINA`.
    pub(crate) fn set_creature_mana(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        // SetCreatureMana, SetCreatureStamina (one handler, 0x0066CD00, stats.md) and SetCreatureMaxMana,
        // SetCreatureMaxStamina (one handler, 0x0066CE90): property 8's current or base, on a creature alone
        // (`GetCreatureById` 0x005D58C0). Each calls the property's own setter (no `NotifyPropertyChanged`).
        let o = m.pop_object()?;
        let n = m.pop_int()? as f32;
        let kind = if matches!(command, SET_CREATURE_MANA | SET_CREATURE_STAMINA) {
            CURRENT
        } else {
            BASE
        };
        if self.is_creature(o) {
            properties::read_property_tables(self.game.world, self.game.tables());
            if let Some(x) = self.game.world.properties_mut(o) {
                x.set(MANA_STAMINA, kind, n);
            }
        }
        Ok(())
    }

    pub(crate) fn update_creature_property(&mut self, m: &mut Machine) -> Result<(), String> {
        // UpdateCreatureProperty (0x006699C0): pops the object, the property, the delta, then the value kind;
        // on a creature, kind 3 adds to the current and kind 4 to the modifier, each notified with the flag 1
        // ([`Self::update_property_flagged`]); any other kind is not updated.
        let o = m.pop_object()?;
        let p = m.pop_int()?;
        let delta = m.pop_float()?;
        let kind = m.pop_int()?;
        // `GetCreatureById` (0x005D58C0, called at 0x00669A30): anything not a creature is not updated.
        if let Some(kind) = crate::world::properties::PropertyValue::from_script(kind)
            .filter(|_| combat::is_creature(self.game.world, o))
        {
            life::update_property_flagged(&mut self.game, o, p, kind, delta, true);
        }
        Ok(())
    }

    pub(crate) fn get_creature_attribute(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetCreatureAttribute (0x0066D0A0 over GetCreatureProperty's helper 0x0066CF60, stats.md): the value truncated
        // (`_ftol2_sse` at 0x0066D0BB); -1 for anything not a creature (the `JZ` at 0x0066CFC3) or a value type outside
        // 1 to 4 (0x0066CFE9): the helper's -1.0 (0x00AE2E00) left as it is. GetCreatureProperty (0x0066D0E0) is the
        // same helper's float.
        let v = self.pop_creature_property_value(m)?;
        m.push(Value::Int(v as i32));
        Ok(())
    }

    pub(crate) fn clear_creature_properties(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // ClearCreatureProperties (0x0066BE50 into `CreatureProperties::ResetToDefaults` 0x00795C10 on the
        // stats' own set, +0x190, stats.md): each property of the main list (ids below 1000) given max(Min, 0)
        // within Max as its base and, a depletable, its current within its new total, as the template load
        // resets them (so health 1, DamageScale 1, Healing_Effect_Factor 100, not script.ldf's "all else 0").
        // The modifiers are kept, ids of 1000 and up untouched; no event, no notice. A creature alone.
        let (o, _) = Self::pop_object_property_value(m, args)?;
        properties::read_property_tables(self.game.world, self.game.tables());
        if combat::is_creature(self.game.world, o)
            && let Some(p) = self.game.world.properties_mut(o)
        {
            p.reset_to_defaults();
        }
        Ok(())
    }
}
