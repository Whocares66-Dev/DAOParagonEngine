use crate::ai::ai_level;
use crate::game::combat::combat_state;
use crate::game::effects;
use crate::game::effects::hand_items;
use crate::gui::GameMode;
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use crate::world::creature::setters::set_is_statue;

impl Functions<'_> {
    // GetAILevel (0x00659DE0) and SetAILevel (0x00659E40), DAOLib dev/PARTY.md:519, :525: the level as
    // the engine chooses it (or the one a script pinned), -1 unlocking.
    pub(crate) fn get_ai_level(&self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        // The object found by `GetObjectById` (CALL 0x005D5BE0 at 0x00659E0B): an area, the module or the party is
        // none, and so is an id not there; the answer then stays -1 (`OR ESI, -1` at 0x00659E08, `JZ` at 0x00659E12).
        // Any other object answers the level its `CCObject` holds at +0x2B0 (0x00659E14), a placeable's, a trigger's or
        // an area of effect's as well as a creature's (`ai_level`).
        let v = if self.game.world.object(o).is_some() {
            ai_level::ai_level(self.game.world, o)
        } else {
            -1
        };
        m.push(Value::Int(v));
        Ok(())
    }

    pub(crate) fn set_ai_level(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let v = m.pop_int()?;
        // SETAILEVEL (0x00659E40) finds its object with `GetObjectById` (CALL 0x005D5BE0 at 0x00659E80): any class but
        // an area, the module or the party, which `set_ai_level` tests.
        ai_level::set_ai_level(self.game.world, o, v);
        Ok(())
    }

    /// SetCombatState (`ScriptCommand::SETCOMBATSTATE` 0x0065DD60): the object and the int popped; on a creature
    /// (`GetCreatureById`, `JZ` at 0x0065DDB6) `CCCreature::SetCombatState` (0x006AE0A0,
    /// [`crate::game::combat::combat_state::set_combat_state`]); anything else, nothing.
    pub(crate) fn set_combat_state(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let v = m.pop_int()?;
        combat_state::set_combat_state(&mut self.game, o, v);
        Ok(())
    }

    /// SetStealthEnabled (case 0x2F6 of `ScriptCommand::SetObjectProperty` 0x0066BE50; script command 758,
    /// `ClientScriptCommand::SETSTEALTHENABLED` 0x006D7840): the shared pops, then on a creature
    /// `CCCreature::SetStealthEnabled` (0x006A2400), which acts on a change of the stored int alone, or on any value
    /// while the game mode is 9, loading (0x006A244C); its hand items' effects follow (effects/hand_items.rs, the
    /// CALL at 0x006D78B2).
    pub(crate) fn set_stealth_enabled(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        let (o, v) = Self::pop_object_property_value(m, args)?;
        let loading = self.game.world.game_mode_controller().mode() == GameMode::Loading;
        let Some(c) = self.game.world.creature_mut(o) else {
            return Ok(());
        };
        let changed = loading || c.concealment.stealth_mode != v;
        c.concealment.stealth_mode = v;
        if changed {
            effects::set_stealth_enabled(self.game.world, o); // 0x006D78B2
        }
        Ok(())
    }

    /// SetCreatureIsStatue (case 0x282 of `ScriptCommand::SetObjectProperty` 0x0066BE50): the shared pops, then on a
    /// creature (the cast at 0x0066BEB8, `JZ` at 0x0066BEC2) `CCCreature::SetIsStatue` (0x0069F4A0) with whether the
    /// int is not 0: the byte +0xC94 (the update's statue block, creature_update.rs, is skipped), and on it the end of
    /// everything the creature is doing ([`set_is_statue`]).
    pub(crate) fn set_creature_is_statue(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        let (o, v) = Self::pop_object_property_value(m, args)?;
        let tables = self.game.tables();
        set_is_statue(self.game.world, tables, o, v != 0);
        Ok(())
    }

    /// SetCreatureIsGhost (case 0x283 of `ScriptCommand::SetObjectProperty` 0x0066BE50): the shared pops, then on a
    /// creature `CCCreature::SetGhost` (0x006BBFC0) with the int as given, which acts on a change of the stored int
    /// alone; its hand items' effects follow (effects/hand_items.rs).
    pub(crate) fn set_creature_is_ghost(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        let (o, v) = Self::pop_object_property_value(m, args)?;
        let Some(c) = self.game.world.creature_mut(o) else {
            return Ok(());
        };
        let changed = c.controller.ghost != v;
        c.controller.ghost = v;
        if changed {
            hand_items::ghost_changed(&mut self.game, o, v != 0);
        }
        Ok(())
    }
}
