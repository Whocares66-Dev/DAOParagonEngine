//! The threat table's script commands' handlers, each a slot of the exe's `CVirtualMachineCommands` table.

use crate::scripting::commands::Functions;
use crate::scripting::commands::names::GET_THREAT_ENEMY;
use crate::scripting::machine::Machine;
use crate::scripting::value::{OBJECT_INVALID, Value};

impl Functions<'_> {
    // The threat table.
    // GetThreatTableSize 0x0066CBA0: handler (DAOLib dev/script_commands)
    pub(crate) fn get_threat_table_size(&mut self, m: &mut Machine) -> Result<(), String> {
        // The table's entries (+0xC60's vector at +0x10..+0x14, 0xC bytes each, 0x0066CBEF); 0 for anything
        // `GetCreatureById` (0x005D58C0, the `JZ` at 0x0066CBD9) finds no creature for, and for an empty table.
        let o = m.pop_object()?;
        let n = crate::game::combat::creature_data(self.game.world, o)
            .filter(|_| crate::game::combat::is_creature(self.game.world, o))
            .map_or(0, |c| c.combat.threat().len());
        m.push(Value::Int(n as i32));
        Ok(())
    }

    // GetThreatEnemy 0x0065A000 (ForScript_GetThreatEnemy 0x00740CC0: entry `index` of the table, 0xC bytes each, its object; -1 out of range)
    /// The handler of `GET_THREAT_ENEMY | GET_THREAT_VALUE_BY_INDEX`.
    pub(crate) fn get_threat_enemy(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        // GetThreatEnemy (200) and GetThreatValueByIndex (199, 0x0065A0A0 -> 0x00740D10): an index out of range
        // (unsigned, so a negative one too) reads the shared default entry 0x00C0CA74, {-1, 0.0, 0.0} in the
        // exe's data: no object, 0.0 (DAOLib dev/script_commands/threatsystem.md).
        let o = m.pop_object()?;
        let i = usize::try_from(m.pop_int()?).unwrap_or(usize::MAX);
        let entry = crate::game::combat::creature_data(self.game.world, o)
            .and_then(|c| c.combat.threat().at(i))
            .copied();
        m.push(match command {
            GET_THREAT_ENEMY => Value::Object(entry.map_or(OBJECT_INVALID, |e| e.enemy())),
            _ => Value::Float(entry.map_or(0.0, |e| e.hatred())),
        });
        Ok(())
    }

    // GetThreatValueByObjectID 0x0065A140 (ForScript_GetThreatValueByObjectID 0x00740FA0: `ThreatTable::FindEntryIndex`, then the entry's two floats added; 0.0 for none)
    pub(crate) fn get_threat_value_by_object_id(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let enemy = m.pop_object()?;
        // `ThreatTable::FindEntryIndex` (0x00740D70, called at 0x00740FB0) walks the whole table and answers the
        // last match: of two entries for one enemy, the later's value.
        let v =
            crate::game::combat::creature_data(self.game.world, o).map_or(0.0, |c| c.combat.threat().hatred_of(enemy));
        m.push(Value::Float(v));
        Ok(())
    }

    // UpdateThreatTable 0x00659EE0: handler (DAOLib dev/script_commands)
    pub(crate) fn update_threat_table(&mut self, m: &mut Machine) -> Result<(), String> {
        // UpdateThreatTable (0x00741D80, DAOLib dev/script_commands/threatsystem.md), on a
        // creature alone; the enemy is not checked (an invalid one is an entry too).
        let o = m.pop_object()?;
        let enemy = m.pop_object()?;
        let change = m.pop_float()?;
        if let Some(c) = crate::game::combat::creature_only_mut(self.game.world, o) {
            c.combat.threat_mut().change(enemy, change);
        }
        Ok(())
    }

    pub(crate) fn clear_threat_table(&mut self, m: &mut Machine) -> Result<(), String> {
        // ClearThreatTable (0x00673030): emptied (`ThreatTable::Resize` 0x00670BA0 to 0), no event.
        let o = m.pop_object()?;
        if let Some(c) = crate::game::combat::creature_only_mut(self.game.world, o) {
            c.combat.threat_mut().clear();
        }
        Ok(())
    }

    // ClearEnemyThreat 0x00659F80: handler (DAOLib dev/script_commands)
    pub(crate) fn clear_enemy_threat(&mut self, m: &mut Machine) -> Result<(), String> {
        // ClearEnemyThreat (0x00741900): the enemy's entry erased; the rest not sorted again.
        let o = m.pop_object()?;
        let enemy = m.pop_object()?;
        if let Some(c) = crate::game::combat::creature_only_mut(self.game.world, o) {
            c.combat.threat_mut().clear_enemy(enemy);
        }
        Ok(())
    }
}
