//! The creature property script commands' handlers (health, mana, stamina, attributes), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::game::combat::MANA_STAMINA;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{GET_CREATURE_MANA, GET_CREATURE_STAMINA};
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use crate::world::properties::{BASE, CURRENT, TOTAL};
use crate::world::state::object::ObjectType;

impl Functions<'_> {
    // Properties.
    pub(crate) fn get_health(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetHealth (0x0065A1E0, the object's slot +0x120; DAOLib
        // dev/script_commands/stats.md): a creature's health's current, truncated; a
        // placeable's health (+0x66C, as SetPlaceableHealth keeps it); a waypoint's slot
        // answers 1; every other object, and no object, -1.
        // IsDead (game.rs) answers from the same slot.
        let o = m.pop_object()?;
        crate::world::properties::read_property_tables(self.game.world, self.game.tables());
        m.push(Value::Int(self.game.world.health_of(o)));
        Ok(())
    }

    pub(crate) fn set_max_health(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetMaxHealth (0x0065A330, its slot call at 0x0065A388, stats.md): the value sign-extended from its low 16
        // bits. A creature's slot (0x006AB5B0) sets its health's CURRENT, not its maximum
        // (script.ldf's "maximum health" is not what the exe does): within its minimum and
        // its total, the base and modifier untouched, and with no health-changed notification
        // (`set_health`). A placeable's (0x00750F70) keeps it as
        // its maximum (+0x670), its health left as it is. Anything else, nothing: the plain CCObject's slot, which
        // an item, a trigger, a waypoint, an area of effect, a sound object and a visual effect inherit, is
        // `Stub::NoOp_4` (0x00455850, a bare `RET 0x4`). No object (0x0065A376), nothing.
        let o = m.pop_object()?;
        let n = i32::from(m.pop_int()? as i16);
        match self.game.world.get(o).map(|o| o.kind) {
            Some(ObjectType::Creature) => {
                crate::world::properties::read_property_tables(self.game.world, self.game.tables());
                crate::world::creature::life::set_health(self.game.world, o, n); // slot +0x12C, 0x0065A388
            }
            Some(ObjectType::Placeable) => {
                if let Some(o) = self.game.world.get_mut(o)
                    && let Some(h) = o.placeable.as_mut()
                {
                    h.durability.max_health = n;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// The handler of `SET_CREATURE_MAX_STAMINA | SET_CREATURE_MAX_MANA`.
    pub(crate) fn set_creature_max_stamina(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetCreatureMaxStamina, SetCreatureMaxMana (one handler, 0x0066CE90, stats.md):
        // property 8's SetBase, so the maximum is the value plus WIL's share and the
        // modifier; the current is pulled down to a lower total, not filled to a higher.
        // A creature alone (`GetCreatureById` 0x005D58C0, the `JZ` at 0x0066CED6). The handler calls the
        // property's own SetBase (slot +0x10, 0x0066CF3A), not `CCCreatureStats::SetBase` (0x0071B230): no
        // `NotifyPropertyChanged`, so a current pulled down to 0 raises no MANA_STAM_DEPLETED. The stats' dirty
        // byte (+0x1B0, 0x0066CF45), set only where the creature holds no property 8, is the mirror's, which
        // `refresh_creature_attribute` reads fresh.
        let o = m.pop_object()?;
        let n = m.pop_int()? as f32; // FILD at 0x0066CEEA
        if crate::game::combat::is_creature(self.game.world, o) {
            crate::world::properties::read_property_tables(self.game.world, self.game.tables());
            if let Some(x) = self.game.world.get_mut(o) {
                x.properties.set(MANA_STAMINA, BASE, n);
            }
        }
        Ok(())
    }

    /// The handler of `GET_CREATURE_MANA | GET_CREATURE_MAX_MANA | GET_CREATURE_STAMINA | GET_CREATURE_MAX_STAMINA`.
    pub(crate) fn get_creature_mana(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        // GetCreatureMana, GetCreatureMaxMana, GetCreatureStamina, GetCreatureMaxStamina
        // (0x0066CC30 and 0x0066CDC0, each pair one handler, stats.md): property 8's
        // current or total, truncated, whatever the class; -1 for anything not a creature.
        let o = m.pop_object()?;
        let kind = if command == GET_CREATURE_MANA || command == GET_CREATURE_STAMINA {
            CURRENT
        } else {
            TOTAL
        };
        let v = if crate::game::combat::is_creature(self.game.world, o) {
            crate::world::creature::life::property(self.game.world, self.game.tables(), o, MANA_STAMINA, kind)
                .map_or(0, |v| v as i32)
        } else {
            -1
        };
        m.push(Value::Int(v));
        Ok(())
    }

    /// The handler of `SET_CREATURE_MANA | SET_CREATURE_STAMINA`.
    pub(crate) fn set_creature_mana(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetCreatureMana, SetCreatureStamina (one handler, 0x0066CD00, stats.md): property
        // 8's current, within its minimum and its total; a creature alone (`GetCreatureById` 0x005D58C0, the
        // `JZ` at 0x0066CD46). The handler calls the property's own SetCurrent (slot +0x2C, 0x0066CDAA), not
        // `CCCreatureStats::SetCurrent` (0x0071B320): no `NotifyPropertyChanged`, so a current taken to 0 raises
        // no MANA_STAM_DEPLETED. The stats' dirty byte it sets (+0x1B0, 0x0066CDAC) is the mirror's, which
        // `refresh_creature_attribute` reads fresh.
        let o = m.pop_object()?;
        let n = m.pop_int()?;
        if crate::game::combat::is_creature(self.game.world, o) {
            crate::world::properties::read_property_tables(self.game.world, self.game.tables());
            if let Some(x) = self.game.world.get_mut(o) {
                x.properties.set(MANA_STAMINA, CURRENT, n as f32);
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
            .filter(|_| crate::game::combat::is_creature(self.game.world, o))
        {
            crate::world::creature::life::update_property_flagged(&mut self.game, o, p, kind, delta, true);
        }
        Ok(())
    }

    pub(crate) fn get_creature_attribute(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetCreatureAttribute (0x0066D0A0 over GetCreatureProperty's helper 0x0066CF60,
        // stats.md): the value truncated (`_ftol2_sse` at 0x0066D0BB); -1 for anything not a
        // creature (the `JZ` at 0x0066CFC3) or a value type outside 1 to 4 (0x0066CFE9): the
        // helper's -1.0 (0x00AE2E00) left as it is. GetCreatureProperty (0x0066D0E0) is the
        // same helper's float.
        let o = m.pop_object()?;
        let p = m.pop_int()?;
        let kind = m.pop_int()?;
        let v = match crate::world::properties::PropertyValue::from_script(kind)
            .filter(|_| crate::game::combat::is_creature(self.game.world, o))
        {
            Some(kind) => crate::world::creature::life::property(self.game.world, self.game.tables(), o, p, kind)
                .map_or(-1, |v| v as i32),
            None => -1,
        };
        m.push(Value::Int(v));
        Ok(())
    }

    pub(crate) fn clear_creature_properties(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // ClearCreatureProperties (0x0066BE50 into `CreatureProperties::ResetToDefaults` 0x00795C10 on the
        // stats' own set, +0x190, stats.md): each property of the main list (ids below 1000) given max(Min, 0)
        // within Max as its base and, a depletable, its current within its new total, as the template load
        // resets them (so health 1, DamageScale 1, Healing_Effect_Factor 100, not script.ldf's "all else 0").
        // The modifiers are kept, ids of 1000 and up untouched; no event, no notice. A creature alone.
        let (o, _) = Self::pop_object_property_value(m, args)?;
        crate::world::properties::read_property_tables(self.game.world, self.game.tables());
        if let Some(o) = self.game.world.get_mut(o).filter(|o| o.kind == ObjectType::Creature) {
            o.properties.reset_to_defaults();
        }
        Ok(())
    }
}
