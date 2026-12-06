//! The plot flag script commands' handlers (GetPartyPlotFlag, SetPartyPlotFlag, a plot's names), each a slot of the
//! exe's `CVirtualMachineCommands` table.

use crate::game::party::membership;
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use std::sync::Arc;

impl Functions<'_> {
    // GetPlotResRef 0x0065FD30 (ForScript_GetPlotResRef 0x0075F070, over PlotManager::FindPlot 0x0075E850, which takes
    // a GUID or a resref)
    pub(crate) fn get_plot_res_ref(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetPlotResRef: the plot's resref; "" for a plot not known (wrappers_h then
        // names it by what it was given).
        let plot = m.pop_string()?;
        let resref = self.plot(&plot).map(|p| p.resref.clone()).unwrap_or_default();
        m.push(Value::String(Arc::from(resref)));
        Ok(())
    }

    // GetPlotEntryName 0x00660390: handler (DAOLib dev/script_commands)
    pub(crate) fn get_plot_entry_name(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetPlotEntryName: the plot's name, its id in the talk table; -1 for none.
        let plot = m.pop_string()?;
        let name = self.plot(&plot).map_or(-1, |p| p.name as i32);
        m.push(Value::Int(name));
        Ok(())
    }

    // GetPlotFlagName 0x0065FFB0 (PlotManager::GetFlagName 0x0075F420)
    pub(crate) fn get_plot_flag_name(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetPlotFlagName: the flag's constant as the plot names it; "" for none.
        let plot = m.pop_string()?;
        let flag = m.pop_int()?;
        let name = self
            .plot(&plot)
            .and_then(|p| p.flag(flag).map(|f| f.name.clone()))
            .unwrap_or_default();
        m.push(Value::String(Arc::from(name)));
        Ok(())
    }

    // GetPartyPlotFlag 0x00660200: handler (DAOLib dev/script_commands)
    pub(crate) fn get_party_plot_flag(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // GetPartyPlotFlag(oParty, strPlot, nFlag, nCallScript): the object, the plot, the flag and nCallScript popped
        // in that order (0x00660255, 0x00660280, 0x006602BB, 0x006602D6), a failed pop the script's -639. The plot is
        // read from the client's party's plot manager (+0x210, 0x0066030D): `CClientExoApp::GetParty` (0x005D57C0),
        // else oParty's own `CCCreature::GetParty` (0x006A2CC0), which reads the same client party, so oParty decides
        // nothing. With no party nothing is read and FALSE is pushed (ESI zeroed at 0x00660233, the JZs at 0x00660300
        // and 0x0066030B). The plot script's GET_PLOT event is given the command's caller as its owner (`MOV
        // EDX,[EDI+0x8]` at 0x00660323), as SetPartyPlotFlag's is.
        m.pop_object()?;
        let plot = m.pop_string()?;
        let flag = m.pop_int()?;
        // GETPARTYPLOTFLAG 0x00660200: `006602c4 CMP dword ptr [ESP+0x50],0x3 / JLE 0x006602df` skips the pop.
        let call_script = (if args > 3 { m.pop_int()? } else { 0 }) != 0;
        let set =
            // CALL 0x0075EA60 at 0x00660337
            membership::get_party(self.game.world).is_some() && self.plot_flag(&plot, flag, m.caller, call_script);
        m.push(Value::Int(set.into())); // CALL 0x00A2D650 at 0x00660346
        Ok(())
    }

    pub(crate) fn set_party_plot_flag(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // SetPartyPlotFlag (0x0065FB90, DAOLib dev/script_commands/plotman.md): oParty is
        // not read while there is a party (there always is here); the plot event's object
        // 0 is the calling script's OBJECT_SELF; any non-zero value is TRUE (`setnz` at 0x0065FCDE). A plot the
        // party's plot manager doesn't know: nothing (the set refuses it). The fifth argument is popped by the exe only
        // where the instruction's count is above 4, else 0 (`Functions::call` puts the 0 in for a shorter call).
        m.pop_object()?;
        let plot = m.pop_string()?;
        let flag = m.pop_int()?;
        let value = m.pop_int()? != 0;
        // SETPARTYPLOTFLAG 0x0065FB90: `0065fc74 CMP dword ptr [ESP+0x54],0x5 / JL 0x0065fc8f`.
        let call_script = (if args >= 5 { m.pop_int()? } else { 0 }) != 0;
        self.set_plot_flag(&plot, flag, value, m.caller, call_script);
        Ok(())
    }
}
