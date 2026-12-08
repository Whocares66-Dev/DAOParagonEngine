use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use crate::tables::by_script;

impl Functions<'_> {
    // GetM2DARows 0x006549D0: handler (DAOLib dev/script_commands)
    pub(crate) fn get_m2da_rows(&self, m: &mut Machine, args: u8) -> Result<(), String> {
        let table = m.pop_int()?;
        // GetM2DARows 11: the string is popped only for more than 1 argument (0x00654A46).
        let file = (args >= 2).then(|| m.pop_string()).transpose()?;
        let rows = by_script::rows(self.game.tables(), table, file.as_deref().unwrap_or_default());
        m.push(Value::Int(rows.unwrap_or(0)));
        Ok(())
    }

    // GetM2DARowIdFromRowIndex (`ScriptCommand::GETM2DAROWIDFROMROWINDEX` 0x006543B0): the table (0x006543F1) and
    // the row's index (0x0065440D) popped, then the file name, which a call of 2 arguments has as the empty one
    // (`CMP argc,2 / JLE` at 0x0065441F, the default `Functions::call` puts under them). The table is found by
    // its number (FindTable 0x004DF580, 0x00654468), or for -1 by the name (FindTableByName 0x004E0590,
    // 0x0065447D), the host's `m2da_row_id`; its int getter by row index (slot +0x48, `CALL EDX` at 0x006544A0)
    // is asked the "ID" column (hash 0x66FBC936, paragon-formats' `gda::ID`). -1, the answer's
    // start (0x00654484), where there is no table (`JZ` at 0x00654488) or the getter writes none (no such row).
    // Left: the error codes, -639 for a failed pop (0x0065444F) and -638 for a failed push (0x006544C3): a
    // failed pop is the pop's `Err` here, the script's failure as the VM reports it, and `Machine::push` cannot
    // fail. The wide string's constructor and destructors (0x004C0D90, 0x004C0DB0) are the `Arc<str>`'s drop.
    pub(crate) fn get_m2da_row_id_from_row_index(&self, m: &mut Machine, args: u8) -> Result<(), String> {
        let table = m.pop_int()?;
        let index = m.pop_int()?;
        // GETM2DAROWIDFROMROWINDEX 0x006543B0: the file name is popped for more than 2 arguments alone (`0065441f CMP
        // argc,0x2 / JLE`), else it stays the empty name (constructed at 0x0065441A).
        let file = (args >= 3).then(|| m.pop_string()).transpose()?;
        let id = by_script::row_id(self.game.tables(), table, index, file.as_deref().unwrap_or_default());
        m.push(Value::Int(id.unwrap_or(-1)));
        Ok(())
    }
}
