//! The quickbar script commands' handlers (SetQuickslot, GetQuickslot, SetQuickslotBar, LockQuickslotBar), each a slot
//! of the exe's `CVirtualMachineCommands` table.

use crate::gui::quickbar::party_quickbar;
use crate::gui::quickbar::{QUICKBARS, set_quickslot};
use crate::scripting::commands::Functions;
use crate::scripting::commands::machine::helpers::opt_string;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;

impl Functions<'_> {
    pub(crate) fn set_quickslot(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // SetQuickslot (0x0066B690 to CCCreatureStats 0x0071F230): object, slot, ability, the item's tag.
        let o = m.pop_object()?;
        let slot = m.pop_int()?;
        let ability = m.pop_int()?;
        // SETQUICKSLOT 0x0066B690 (COMMAND_SETQUICKSLOT 748): the item's tag is popped for more than 3 arguments alone,
        // else it stays the empty string (`CMP argc,3 / JLE` at 0x0066B72A).
        let tag = opt_string(m, args, 4)?;
        set_quickslot(&mut self.game, o, slot, ability, &tag, "");
        Ok(())
    }

    pub(crate) fn get_quickslot(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetQuickslot (0x0066B800, ForScript_GetQuickslot 0x0071C620): the current bar's ability, 0 if none.
        let o = m.pop_object()?;
        let slot = m.pop_int()?;
        let ability = party_quickbar(self.game.world, o)
            .and_then(|b| b.slots.get(&(b.current, slot)).map(|v| v.ability))
            .unwrap_or(0);
        m.push(Value::Int(ability));
        Ok(())
    }

    pub(crate) fn set_quickslot_bar(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // SetQuickslotBar (0x0066BE50 case 0x148, 0x00719AE0): the current bar, when it differs and is below 5
        // (a signed test: a negative bar is stored).
        let (o, n) = Self::pop_object_property_value(m, args)?;
        if let Some(b) = party_quickbar(self.game.world, o)
            && n != b.current
            && n < QUICKBARS
        {
            b.current = n;
            // 0x00719B07.
            b.dirty = true;
        }
        Ok(())
    }

    pub(crate) fn lock_quickslot_bar(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // LockQuickslotBar (0x0066BE50 case 0x149, 0x00719AC0): locked when bLock > 0.
        let (o, lock) = Self::pop_object_property_value(m, args)?;
        if let Some(b) = party_quickbar(self.game.world, o) {
            b.locked = lock > 0;
        }
        Ok(())
    }
}
