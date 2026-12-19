use crate::game::combat::attack::deathblow_start;
use crate::game::party::names;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{
    GET_ACTIVE_WEAPON_SET, GET_COMBAT_STATE, GET_COMBATANT_TYPE, GET_CREATURE_CAN_BE_TRACKED, GET_CREATURE_RACIAL_TYPE,
    GET_CREATURE_RANK, GET_CREATURE_TREASURE_CATEGORY, GET_PACKAGE, GET_PACKAGE_AI, GET_STEALTH_ENABLED,
    GET_WEAPONS_UNSHEATHED_STATUS, SET_CAN_CHANGE_EQUIPMENT, SET_CAN_USE_ITEM, SET_CREATURE_CAN_BE_TRACKED,
    SET_CREATURE_RANK,
};
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use crate::world::creature::appearance;
use crate::world::creature::setters::set_gender;
use crate::world::state::object::ObjectType;

impl Functions<'_> {
    pub(crate) fn get_background_defaults_index(&self, m: &mut Machine) -> Result<(), String> {
        // GetBackgroundDefaultsIndex (0x0066C500 over 0x0071BE90): race * 1000 + class * 100 + background, as the
        // party's hero set-up computes it (party/names.rs); -1 for anything not a creature or lacking stats.
        let o = m.pop_object()?;
        // Every `CCCreature` constructs `CCCreatureStats` (`CCCreature::InitMembers`); `CreatureProperties` starts
        // empty until mutated, so check ECS component presence rather than `!is_empty()`.
        let world = &*self.game.world;
        let v = if world.creature(o).is_some() && world.properties(o).is_some() {
            names::background_defaults_index(world, o)
        } else {
            -1
        };
        m.push(Value::Int(v));
        Ok(())
    }

    /// A creature's records written by `store`; nothing for an object that is no creature.
    fn set_creature_field(&mut self, o: u32, store: impl FnOnce(&mut crate::game::combat::CreatureData)) {
        if let Some(c) = self.game.world.creature_mut(o) {
            store(c);
        }
    }

    /// Reads an integer or boolean field of a creature (`GetCreatureById`, 0 for any other object except
    /// `GET_CREATURE_RACIAL_TYPE` which answers -1); `OBJECT_PROPERTY_GETTERS` pop via [`Self::pop_object_property`].
    pub(crate) fn get_creature_int(&self, m: &mut Machine, command: u16, args: u8) -> Result<(), String> {
        let o = Self::pop_getter_object(m, command, args)?;
        let default = if command == GET_CREATURE_RACIAL_TYPE { -1 } else { 0 };
        let v = self.game.world.creature(o).map_or(default, |c| match command {
            GET_WEAPONS_UNSHEATHED_STATUS => i32::from(c.combat.weapons_drawn()),
            GET_CREATURE_RACIAL_TYPE => c.identity.race,
            GET_ACTIVE_WEAPON_SET => c.gear.active_weapon_set,
            GET_COMBAT_STATE => c.combat.state().script_value(),
            GET_CREATURE_RANK => c.profile.rank,
            GET_PACKAGE => c.profile.package,
            GET_PACKAGE_AI => c.profile.package_ai,
            GET_COMBATANT_TYPE => c.profile.combatant,
            GET_STEALTH_ENABLED => c.concealment.stealth_mode,
            GET_CREATURE_TREASURE_CATEGORY => c.profile.treasure_category,
            GET_CREATURE_CAN_BE_TRACKED => c.concealment.trackable,
            _ => default,
        });
        m.push(Value::Int(v));
        Ok(())
    }

    /// Writes an integer or boolean field of a creature (`GetCreatureById`); `OBJECT_PROPERTY_SETTERS` pop via
    /// [`Self::pop_object_property_value`].
    pub(crate) fn set_creature_int(&mut self, m: &mut Machine, command: u16, args: u8) -> Result<(), String> {
        let (o, v) = Self::pop_setter_arguments(m, command, args)?;
        self.set_creature_field(o, |c| match command {
            SET_CREATURE_RANK => c.profile.rank = v,
            SET_CAN_USE_ITEM => c.gear.item_condition_result = v,
            SET_CREATURE_CAN_BE_TRACKED => c.concealment.trackable = v,
            SET_CAN_CHANGE_EQUIPMENT => c.gear.can_change_equipment = v != 0,
            _ => c.ally_marker.show_as_ally_on_map = v != 0,
        });
        Ok(())
    }

    /// GetCreatureGender (`ScriptCommand::GETCREATUREGENDER` 0x0065A400): the object popped; a creature's gender (its
    /// appearance's byte +0x50, the constructor's 0 where none was given), -1 for anything else and for no object.
    pub(crate) fn get_creature_gender(&self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let v = match self.game.world.get(o) {
            Some(x) if x.kind == ObjectType::Creature => appearance::gender(self.game.world.creature(o)),
            _ => -1,
        };
        m.push(Value::Int(v));
        Ok(())
    }

    /// SetCreatureGender (`ScriptCommand::SETCREATUREGENDER` 0x0065A470): the object and the int popped; on a
    /// creature (its cast, slot 0x10, null for any other kind) whose gender differs from the int as given (0x0065A50B),
    /// a copy of its appearance is given the gender and handed to SetAppearance (0x006C1400 at 0x0065A562), which
    /// rebuilds the model, and then `CCCreature::SetGender` (0x006A68C0 at 0x0065A56E) runs. The gender stored is 1
    /// where the number is not 1 to 3 (`CAppearance::SetGender` 0x00747B50, called at 0x0065A554 on the copy and again
    /// at 0x006A68CF). SetAppearance's own compare (0x006C147F) is of the copy's gender, clamped, against the
    /// creature's: a number out of range for a creature of gender 1 rebuilds unchanged.
    pub(crate) fn set_creature_gender(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let v = m.pop_int()?;
        if self.game.world.get(o).is_none() {
            return Ok(());
        }
        let held = appearance::gender(self.game.world.creature(o));
        let Some(c) = self.game.world.creature_mut(o) else {
            return Ok(());
        };
        if held == v {
            return Ok(());
        }
        let stored = appearance::set_gender(v);
        c.identity.gender = stored;
        // CALL 0x006C1400 at 0x0065A562
        crate::game::items::equipment::set_appearance(&mut self.game, o, held != stored);
        set_gender(self.game.world, o); // CALL 0x006A68C0 at 0x0065A56E
        Ok(())
    }

    /// SetCreatureRacialType (`ScriptCommand::SETCREATURERACIALTYPE` 0x0065A600): the object and the int popped; on a
    /// creature whose racial type differs, `CCCreature::SetRacialType` (0x006A7D50: any int, the stats' value, also
    /// written into the appearance record) and then SetAppearance with the creature's own appearance (CALL at
    /// 0x0065A67E): a new race keeps row and gender and is not a change of the model's parts; the model rebuilt from
    /// its own appearance is the host's, the scripts doing the rest (Chargen_SelectRace).
    pub(crate) fn set_creature_racial_type(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let v = m.pop_int()?;
        let Some(c) = self.game.world.creature_mut(o) else {
            return Ok(());
        };
        if c.identity.race == v {
            return Ok(());
        }
        c.identity.race = v;
        crate::game::items::equipment::set_appearance(&mut self.game, o, false); // CALL 0x006C1400 at 0x0065A67E
        Ok(())
    }

    /// IsHumanoid (`ScriptCommand::GETISHUMANOID` 0x00666450): the object popped; 1 where it is a creature whose
    /// appearance as it stands is a humanoid's (`ScriptBackend::ForScript_IsHumanoid` 0x006A25A0: apr_base's
    /// CombatModelTree contains "combat_humanoid"), so a hero whose race creation has just changed is answered for the
    /// new look.
    pub(crate) fn is_humanoid(&self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let v = i32::from(
            self.game.world.get(o).is_some() && deathblow_start::combat_humanoid(self.game.world, self.game.tables, o),
        );
        m.push(Value::Int(v));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::math::Vec3;
    use crate::scripting::commands::names::GET_BACKGROUND_DEFAULTS_INDEX;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value::{Int as I, Object as O};
    use crate::test_support::{call, world};
    use crate::world::properties::set::CreatureProperties;
    use crate::world::state::object::ObjectType;

    /// `GetBackgroundDefaultsIndex` (0x0066C500) returns `race * 1000 + class * 100 + background` for a creature even
    /// when its lazy `CreatureProperties` has never been mutated (`is_empty()`), and `-1` when the creature lacks
    /// `CreatureProperties` or is not a creature.
    #[test]
    fn get_background_defaults_index_handles_unwritten_creature_properties() {
        let (mut w, area) = world();
        let hero = w.hero();
        let fresh = w.add(ObjectType::Creature, "fresh", "fresh", area, Vec3::ZERO);
        assert!(w.properties(fresh).unwrap().is_empty());
        assert_eq!(call(&mut w, hero, GET_BACKGROUND_DEFAULTS_INDEX, &[O(fresh)]), [I(0)]);

        w.creature_mut(fresh).unwrap().identity.race = 3;
        assert!(w.properties(fresh).unwrap().is_empty());
        assert_eq!(
            call(&mut w, hero, GET_BACKGROUND_DEFAULTS_INDEX, &[O(fresh)]),
            [I(3_000)]
        );

        let entity = w.entity_of(fresh).unwrap();
        w.ecs_mut().entity_mut(entity).remove::<CreatureProperties>();
        assert_eq!(call(&mut w, hero, GET_BACKGROUND_DEFAULTS_INDEX, &[O(fresh)]), [I(-1)]);

        let plc = w.add(ObjectType::Placeable, "plc", "plc", area, Vec3::ZERO);
        assert_eq!(call(&mut w, hero, GET_BACKGROUND_DEFAULTS_INDEX, &[O(plc)]), [I(-1)]);
        assert_eq!(
            call(&mut w, hero, GET_BACKGROUND_DEFAULTS_INDEX, &[O(OBJECT_INVALID)]),
            [I(-1)]
        );
    }
}
