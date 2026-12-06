//! A plot flag read and set: the one door through which the story state changes. Scripts reach it through the script
//! commands (`GetPartyPlotFlag`, `SetPartyPlotFlag`), conversations through a line's condition and action, the
//! Chanter's board through an accepted quest, and the tutorial chain through itself.
//!
//! A set, in order ([`Functions::set_plot_flag`]):
//! 1. The plot is found by GUID or resref, exactly. An unknown plot, a plot known only from a save, or a flag the
//!    plot's file does not list: nothing at all happens.
//! 2. The old value is read: the stored bit, false for a defined flag.
//! 3. A stored flag: the plot script hears the set first (only when the caller asks, and the plot has one); it cannot
//!    stop it. A TRUE value then points the map at the flag's assist tags. The bit is stored. A defined flag: the
//!    script hears the set whatever the caller asked; nothing is stored.
//! 4. A TRUE value tells the journal (told.rs): the story text always, the rest only when the value changed.
//!
//! A read ([`Functions::plot_flag`]): a stored flag is its bit, read after the script when the caller asks for the
//! script; a defined flag is the script's answer, false for a plot with no script.
//!
//! The plot script ([`Functions::run_plot_script`]) runs at once on the controlled creature, with the event's strings
//! and integers saying which plot, which flag and what values.
//!
//! It stands for the exe's `PlotManager::SetPlotFlag` 0x0075F7E0 (to the store; its tail is told.rs'),
//! `PlotManager::GetPlotFlag` 0x0075EA60 and `Plots::RunPlotScript` 0x0075BEA0.

use std::sync::Arc;

use crate::scripting::commands::Functions;
use crate::scripting::events::EventData;
use crate::scripting::machine::Machine;
use crate::world::plots::plot::{FlagKind, PlotData};

/// script.ldf's `EVENT_TYPE_SET_PLOT`: what a plot script hears for a set.
pub const SET_PLOT: i32 = 27;
/// script.ldf's `EVENT_TYPE_GET_PLOT`: what a plot script hears for a read.
pub const GET_PLOT: i32 = 28;

/// How deep plot scripts may ask one another. The exe has no bound: a script asking its own defined flag with the
/// script called would overflow the stack (script.ldf warns of it). Past this depth a plot script is not run and
/// answers true, as one not run does.
const DEPTH: u32 = 16;

/// A script's answer where its run set no return value: `RunPlotScript`'s (0x0075BEA0) `result = -1`, kept where
/// `GetReturnInteger` (0x00A2D1B0) has no int to give, which lets the flag be.
const NO_ANSWER: i32 = -1;

impl Functions<'_> {
    /// The file of the plot a key names (GUID or resref, exactly), from the party's plot manager; none for an unknown
    /// plot or one known only from a save.
    pub(crate) fn plot(&self, key: &str) -> Option<Arc<PlotData>> {
        self.game.world.plots().manager.plot(key).cloned()
    }

    /// A plot's flag as the game reads it (`PlotManager::GetPlotFlag` 0x0075EA60): false for an unknown plot; a plot
    /// known only from a save answers its bit; a stored flag is its bit, read after the plot script when `run_script`
    /// asks for it (0x0075ECF8 runs it, 0x0075ED3D reads the bit), the script's answer ignored; a defined flag is the
    /// plot script's answer whatever `run_script` says, false for a plot with no script. `owner` is given the script as
    /// the event's object 0.
    pub fn plot_flag(&mut self, key: &str, flag: i32, owner: u32, run_script: bool) -> bool {
        let Some(entry) = self.game.world.plots().manager.find(key) else {
            return false;
        };
        let guid = entry.guid().to_owned();
        let Some(plot) = entry.plot().cloned() else {
            return entry.flags().get(flag);
        };
        let has_script = !plot.script.is_empty();
        match FlagKind::of(flag) {
            FlagKind::Defined => has_script && self.run_plot_script(&plot, GET_PLOT, flag, false, false, owner),
            FlagKind::Stored => {
                if run_script && has_script {
                    self.run_plot_script(&plot, GET_PLOT, flag, false, false, owner);
                }
                self.game.world.plots().manager.stored_flag(&guid, flag)
            }
        }
    }

    /// A plot's flag set as the game sets it (`PlotManager::SetPlotFlag` 0x0075F7E0), in the order the file's head
    /// gives. `call_script` asks for the plot script on a stored flag; `owner` is given the script as the event's
    /// object 0.
    pub fn set_plot_flag(&mut self, key: &str, flag: i32, value: bool, owner: u32, call_script: bool) {
        let Some(entry) = self.game.world.plots().manager.find(key) else {
            return;
        };
        let (guid, old) = (entry.guid().to_owned(), entry.flags().get(flag));
        let Some(plot) = entry.plot().cloned() else {
            return;
        };
        let Some(flag_data) = plot.flag(flag).cloned() else {
            return;
        };
        let has_script = !plot.script.is_empty();
        match FlagKind::of(flag) {
            FlagKind::Stored => {
                if call_script && has_script {
                    self.run_plot_script(&plot, SET_PLOT, flag, value, old, owner);
                }
                if value {
                    self.point_the_map(&plot.guid, &flag_data.assists);
                }
                self.game.world.plots_mut().manager.store(&guid, flag, value);
            }
            FlagKind::Defined => {
                if has_script {
                    self.run_plot_script(&plot, SET_PLOT, flag, value, false, owner);
                }
            }
        }
        if value {
            self.tell_flag_set(key, &plot, &flag_data, old);
        }
    }

    /// The plot's script run at once on an event (`Plots::RunPlotScript` 0x0075BEA0): on the controlled creature, which
    /// is also the event's creator; string 0 the GUID and 1 the resref; int 1 the flag, 2 the new value, 3 the old, 4
    /// whether the flag is defined, 5 the plot's entry type; object 0 the owner. Its answer: the integer it returned,
    /// not 0; true when it returned none or could not run, and true with nothing run when there is no controlled
    /// creature (0x0075BED9, 0x0075BEF4).
    pub(crate) fn run_plot_script(
        &mut self,
        plot: &PlotData,
        kind: i32,
        flag: i32,
        value: bool,
        old: bool,
        owner: u32,
    ) -> bool {
        if self.game.world.plot_depth >= DEPTH {
            self.game
                .print(format!("plot {}: flag {flag} asked {DEPTH} deep, not run", plot.resref));
            return true;
        }
        let caller = crate::game::party::selection::controlled(self.game.world.party_state());
        if self.game.world.get(caller).is_none() {
            return true;
        }
        let mut event = EventData::new(kind);
        event.creator = caller;
        event.data.set_strings(vec![plot.guid.clone(), plot.resref.clone()]);
        let defined = FlagKind::of(flag) == FlagKind::Defined;
        event
            .data
            .set_ints(vec![0, flag, value.into(), old.into(), defined.into(), plot.entry_type]);
        event.data.set_objects(vec![owner]);
        self.game.world.plot_depth += 1;
        let answer = self.run_for_answer(&plot.script, caller, event);
        self.game.world.plot_depth -= 1;
        match answer {
            Ok(answer) => answer != 0,
            Err(error) => {
                self.game
                    .print(format!("plot {} script {}: {error}", plot.resref, plot.script));
                true
            }
        }
    }

    /// A script run at once on an event for `caller`, answering what it returns, as the engine's `RunScriptWithEvent`
    /// (0x00697310) and `CVirtualMachine::GetReturnInteger` (0x00A2D1B0) do: the return value is set only where the run
    /// leaves exactly one cell more on the stack than it began with and that cell is an int (`RunScript` 0x00A31E70,
    /// `after == count + 1` and the cell's tag Int; more cells are cut with no value), else [`NO_ANSWER`]. The event is
    /// the caller's current one for the run, where `GetCurrentEvent` reads it.
    pub(crate) fn run_for_answer(&mut self, name: &str, caller: u32, event: EventData) -> Result<i32, String> {
        let scripts = self.game.scripts.as_deref_mut().ok_or("no scripts to run")?;
        let stem = crate::scripting::commands::script_stem(name);
        let script = scripts.load(stem).ok_or_else(|| format!("no script {stem}"))?;
        let (result, answer) = crate::scripting::delivery::nested(&mut self.game, Some(event.clone()), |inner| {
            let held = inner
                .game
                .world
                .script_state_mut(caller)
                .map(|o| o.current_event.replace(event));
            let mut machine = Machine::default();
            machine.caller = caller;
            let result = machine.run(&script, inner);
            if let (Some(held), Some(o)) = (held, inner.game.world.script_state_mut(caller)) {
                o.current_event = held;
            }
            let answer = match machine.stack() {
                [cell] => cell.int().unwrap_or(NO_ANSWER),
                _ => NO_ANSWER,
            };
            (result, answer)
        });
        result.map_err(|e| e.to_string())?;
        Ok(answer)
    }
}
