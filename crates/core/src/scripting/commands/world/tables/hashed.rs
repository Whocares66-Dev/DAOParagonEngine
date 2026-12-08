use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use crate::tables::by_script;
use crate::world::objects::script_commands::HASHED_M2DA_NO_TABLE;

impl Functions<'_> {
    // GetHashedM2DAInt 0x00654700: the table (0x0065472D), the column's hash (0x0065474C) and the row's ID
    // (0x00654760) popped, the table's getter asked (row, hash) (0x0065479A); 0, the answer's start (0x00654725),
    // where the table is `HASHED_M2DA_NO_TABLE` (asked of no table, `JZ` at 0x0065476F), not found (0x00654782)
    // or has no such cell.
    // Left: the exe reaches its tables through the store's global (0x00C1D090, 0x00654771), and FindTable
    // (0x004DF580) loads a worksheet on its first use; here the tables are the host's `Data`. The getter's own
    // answer is dropped (nothing reads EAX after 0x0065479A), as `unwrap_or` drops it here. The error codes,
    // -639 for a failed pop (0x00654736) and -638 for a failed push (0x006547AC): a failed pop is the pop's
    // `Err`, the script's failure as the VM reports it, and `Machine::push` cannot fail.
    pub(crate) fn get_hashed_m2da_int(&self, m: &mut Machine) -> Result<(), String> {
        let table = m.pop_int()?;
        let hash = m.pop_int()?;
        let row = m.pop_int()?;
        let v = (table != HASHED_M2DA_NO_TABLE)
            .then(|| by_script::int_hashed(self.game.tables(), table, hash, row))
            .flatten();
        m.push(Value::Int(v.unwrap_or(0)));
        Ok(())
    }
}
