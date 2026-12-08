//! The script commands' handlers that read a 2DA's cells and the talk table (GetM2DAInt, GetM2DAFloat, GetM2DAString,
//! GetM2DAResource, GetM2DAColumns, GetTlkTableString), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::scripting::commands::Functions;
use crate::scripting::commands::machine::helpers::opt_string;
use crate::scripting::commands::names::{GET_M2DA_FLOAT, GET_M2DA_INT, GET_M2DA_RESOURCE};
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use crate::tables::by_script;
use std::sync::Arc;

impl Functions<'_> {
    // GetM2DAString 0x00653EF0, GetM2DAResource 0x00654150, GetM2DAFloat 0x006547C0: handler (DAOLib
    // dev/script_commands)
    /// The handler of `GET_M2DA_STRING | GET_M2DA_RESOURCE | GET_M2DA_FLOAT | GET_M2DA_INT`.
    pub(crate) fn get_m2da_string(&self, m: &mut Machine, command: u16, args: u8) -> Result<(), String> {
        let table = m.pop_int()?;
        let popped = m.pop_string()?;
        let row = m.pop_int()?;
        // GetM2DAString 9, GetM2DAResource 13, GetM2DAFloat 138, GetM2DAInt 667: `CMP argc,3 / JLE` skips the file's
        // pop.
        let file = opt_string(m, args, 4)?;
        // The column is cut of spaces and tabs at its ends (`ECString::Trim` with 0x00ADEE0C: 0x0065404E in
        // GetM2DAString, 0x006542AB, 0x0065461E, 0x006548F0) and lowered (`String::ToLowerAscii` 0x004C3970) into the
        // CRC-32 the table's getter takes (0x004C1150); the host's column hash lowers it, the cut is here. A column
        // of only spaces and tabs, or none, makes the exe's `substr` throw: it is handed on as it was.
        let column = crate::trim(&popped, &crate::SPACE_AND_TAB).unwrap_or(&popped);
        // No table found (none of that number, or no rules loaded) is the command's own empty answer pushed
        // (0x0065424E, GetM2DAString's `JZ` at 0x0065400F: the lookup is skipped, not the push).
        let data = self.game.tables();
        m.push(match command {
            GET_M2DA_INT => Value::Int(by_script::int(data, table, column, row, &file).unwrap_or(0)),
            GET_M2DA_FLOAT => Value::Float(by_script::float(data, table, column, row, &file).unwrap_or(0.0)),
            GET_M2DA_RESOURCE => Value::Resource(Arc::from(
                by_script::string(data, table, column, row, &file).unwrap_or_default(),
            )),
            _ => Value::String(Arc::from(
                by_script::string(data, table, column, row, &file).unwrap_or_default(),
            )),
        });
        Ok(())
    }

    // GetM2DAColumns 0x00654AE0: handler (DAOLib dev/script_commands); 0 where the table is not there.
    pub(crate) fn get_m2da_columns(&self, m: &mut Machine) -> Result<(), String> {
        let table = m.pop_int()?;
        let columns = by_script::columns(self.game.tables(), table);
        m.push(Value::Int(columns.unwrap_or(0)));
        Ok(())
    }

    // GetTlkTableString 0x00654B50: the talk table's string of the id, empty where there is none (the lookup's
    // failure leaves the empty string the push reads, 0x00654C28).
    pub(crate) fn get_tlk_table_string(&self, m: &mut Machine) -> Result<(), String> {
        let id = m.pop_int()?;
        // The gender is popped and answers nothing: the exe makes one other than 0 or 1 a 0 (0x00654BFA, 0x00654C05)
        // and stores it as the table's current gender (+0x1C, 0x00654C17), but `CTlkTable::GetString` (0x004E4990) is
        // handed the id alone (its third argument the constant 0, 0x00654C1A) and walks its tables in order without
        // reading +0x1C; the hero's gender ordered those tables (`Talks::set_female`).
        m.pop_int()?;
        let s = self.game.tables().string(id);
        m.push(Value::String(Arc::from(s.unwrap_or_default())));
        Ok(())
    }
}
