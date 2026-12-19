//! A plot flag read and set: the one door through which the story state changes. Scripts reach it through the script
//! commands (`GetPartyPlotFlag`, `SetPartyPlotFlag`), conversations through a line's condition and action, the
//! Chanter's board through an accepted quest, and the tutorial chain through itself.
//!
//! A set, in order ([`set_plot_flag`]):
//! 1. The plot is found by GUID or resref, exactly. An unknown plot, a plot known only from a save, or a flag the
//!    plot's file does not list: nothing at all happens.
//! 2. The old value is read: the stored bit, false for a defined flag.
//! 3. A stored flag: the plot script hears the set first (only when the caller asks, and the plot has one); it cannot
//!    stop it. A TRUE value then points the map at the flag's assist tags. The bit is stored. A defined flag: the
//!    script hears the set whatever the caller asked; nothing is stored.
//! 4. A TRUE value tells the journal (told.rs): the story text always, the rest only when the value changed.
//!
//! A read ([`plot_flag`]): a stored flag is its bit, read after the script when the caller asks for the
//! script; a defined flag is the script's answer, false for a plot with no script.
//!
//! The plot script ([`run_plot_script`]) runs at once on the controlled creature, with the event's strings
//! and integers saying which plot, which flag and what values.
//!
//! It stands for the exe's `PlotManager::SetPlotFlag` 0x0075F7E0 (to the store; its tail is told.rs'),
//! `PlotManager::GetPlotFlag` 0x0075EA60 and `Plots::RunPlotScript` 0x0075BEA0.

use std::sync::Arc;

use crate::game::Game;
use crate::scripting::event_types::plot_flag as slots;
use crate::scripting::events::EventData;
use crate::world::plots::plot::{FlagKind, PlotData};
use crate::world::plots::told;

/// script.ldf's `EVENT_TYPE_SET_PLOT`: what a plot script hears for a set.
pub const SET_PLOT: i32 = crate::scripting::event_types::plot_flag::SET_PLOT;
/// script.ldf's `EVENT_TYPE_GET_PLOT`: what a plot script hears for a read.
pub const GET_PLOT: i32 = crate::scripting::event_types::plot_flag::GET_PLOT;

/// How deep plot scripts may ask one another. The exe has no bound: a script asking its own defined flag with the
/// script called would overflow the stack (script.ldf warns of it). Past this depth a plot script is not run and
/// answers true, as one not run does.
const DEPTH: u32 = 16;

/// A script's answer where its run set no return value: `RunPlotScript`'s (0x0075BEA0) `result = -1`, kept where
/// `GetReturnInteger` (0x00A2D1B0) has no int to give, which lets the flag be.
const NO_ANSWER: i32 = -1;

/// The file of the plot a key names (GUID or resref, exactly), from the party's plot manager; none for an unknown
/// plot or one known only from a save.
pub(crate) fn plot(world: &crate::world::World, key: &str) -> Option<Arc<PlotData>> {
    world.plots().manager.plot(key).cloned()
}

/// A plot's flag as the game reads it (`PlotManager::GetPlotFlag` 0x0075EA60): false for an unknown plot; a plot
/// known only from a save answers its bit; a stored flag is its bit, read after the plot script when `run_script`
/// asks for it (0x0075ECF8 runs it, 0x0075ED3D reads the bit), the script's answer ignored; a defined flag is the
/// plot script's answer whatever `run_script` says, false for a plot with no script. `owner` is given the script as
/// the event's object 0.
pub fn plot_flag(game: &mut Game<'_>, key: &str, flag: i32, owner: u32, run_script: bool) -> bool {
    let Some(entry) = game.world.plots().manager.find(key) else {
        return false;
    };
    let guid = entry.guid().to_owned();
    let Some(plot) = entry.plot().cloned() else {
        return entry.flags().get(flag);
    };
    let has_script = !plot.script.is_empty();
    match FlagKind::of(flag) {
        FlagKind::Defined => has_script && run_plot_script(game, &plot, GET_PLOT, flag, false, false, owner),
        FlagKind::Stored => {
            if run_script && has_script {
                run_plot_script(game, &plot, GET_PLOT, flag, false, false, owner);
            }
            game.world.plots().manager.stored_flag(&guid, flag)
        }
    }
}

/// A plot's flag set as the game sets it (`PlotManager::SetPlotFlag` 0x0075F7E0), in the order the file's head
/// gives. `call_script` asks for the plot script on a stored flag; `owner` is given the script as the event's
/// object 0.
pub fn set_plot_flag(game: &mut Game<'_>, key: &str, flag: i32, value: bool, owner: u32, call_script: bool) {
    let Some(entry) = game.world.plots().manager.find(key) else {
        return;
    };
    let (guid, old) = (entry.guid().to_owned(), entry.flags().get(flag));
    let Some(plot) = entry.plot().cloned() else {
        return;
    };
    let Some(flag_data) = plot.flag(flag) else {
        return;
    };
    let has_script = !plot.script.is_empty();
    match FlagKind::of(flag) {
        FlagKind::Stored => {
            if call_script && has_script {
                run_plot_script(game, &plot, SET_PLOT, flag, value, old, owner);
            }
            if value {
                told::point_the_map(game, &plot.guid, &flag_data.assists);
            }
            game.world.plots_mut().manager.store(&guid, flag, value);
            if old != value {
                tracing::debug!(plot = %plot.resref, flag, name = %flag_data.name, old, value, owner, "plot flag changed");
            }
        }
        FlagKind::Defined => {
            if has_script {
                run_plot_script(game, &plot, SET_PLOT, flag, value, false, owner);
            }
        }
    }
    if value {
        told::tell_flag_set(game, key, &plot, flag_data, old);
    }
}

/// The plot's script run at once on an event (`Plots::RunPlotScript` 0x0075BEA0): on the controlled creature, which
/// is also the event's creator; string 0 the GUID and 1 the resref; int 1 the flag, 2 the new value, 3 the old, 4
/// whether the flag is defined, 5 the plot's entry type; object 0 the owner. Its answer: the integer it returned,
/// not 0; true when it returned none or could not run, and true with nothing run when there is no controlled
/// creature (0x0075BED9, 0x0075BEF4).
fn run_plot_script(
    game: &mut Game<'_>,
    plot: &PlotData,
    kind: i32,
    flag: i32,
    value: bool,
    old: bool,
    owner: u32,
) -> bool {
    if game.world.plot_depth().0 >= DEPTH {
        game.print(format!("plot {}: flag {flag} asked {DEPTH} deep, not run", plot.resref));
        return true;
    }
    let caller = crate::game::party::selection::controlled(game.world.party_state());
    if game.world.get(caller).is_none() {
        return true;
    }
    let mut event = EventData::from_creator(kind, caller);
    event.data.set(slots::GUID, plot.guid.clone());
    event.data.set(slots::RESREF, plot.resref.clone());
    event.data.set(slots::RESERVED, 0);
    event.data.set(slots::FLAG, flag);
    event.data.set(slots::VALUE, i32::from(value));
    event.data.set(slots::OLD, i32::from(old));
    event
        .data
        .set(slots::DEFINED, i32::from(FlagKind::of(flag) == FlagKind::Defined));
    event.data.set(slots::ENTRY_TYPE, plot.entry_type);
    event.data.set(slots::OWNER, owner);
    game.world.plot_depth_mut().0 += 1;
    let answer = run_for_answer(game, &plot.script, caller, event);
    game.world.plot_depth_mut().0 -= 1;
    match answer {
        Ok(answer) => answer != 0,
        Err(error) => {
            game.print(format!("plot {} script {}: {error}", plot.resref, plot.script));
            true
        }
    }
}

/// A script run at once on an event for `caller`, answering what it returns, as the engine's `RunScriptWithEvent`
/// (0x00697310) and `CVirtualMachine::GetReturnInteger` (0x00A2D1B0) do: the return value is set only where the run
/// leaves exactly one cell more on the stack than it began with and that cell is an int (`RunScript` 0x00A31E70,
/// `after == count + 1` and the cell's tag Int; more cells are cut with no value), else [`NO_ANSWER`]. The event is
/// the caller's current one for the run, where `GetCurrentEvent` reads it.
fn run_for_answer(game: &mut Game<'_>, name: &str, caller: u32, event: EventData) -> Result<i32, String> {
    game.with_scripts(|game| -> Result<i32, String> {
        let scripts = game.scripts.as_deref_mut().ok_or("no scripts to run")?;
        let stem = crate::scripting::commands::script_stem(name);
        let script = scripts.load(stem).ok_or_else(|| format!("no script {stem}"))?;
        crate::scripting::delivery::nested(game, Some(event.clone()), |inner| {
            crate::scripting::events::run_event_for_answer(inner, &script, stem, caller, event)
        })
        .map(|answer| answer.unwrap_or(NO_ANSWER))
        .map_err(|error| error.to_string())
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::{GET_PLOT, SET_PLOT, plot_flag, set_plot_flag};
    use crate::scripting::commands::names::{
        GET_CURRENT_EVENT, GET_CURRENT_SCRIPT_NAME, GET_EVENT_TYPE, SET_LOCAL_INT, SET_LOCAL_STRING,
    };
    use crate::scripting::contract_tests::{action, i, s};
    use crate::scripting::delivery::ScriptHost;
    use crate::scripting::events::Scripts;
    use crate::scripting::machine::{Op, Script};
    use crate::scripting::value::OBJECT_INVALID;
    use crate::world::game::Data;
    use crate::world::plots::plot::{PlotData, PlotFile, PlotFlagData};

    /// `PlotManager::RunPlotScript` (`0x0075BEA0`): when `game.scripts` is `None` (`World::with_installed_tables`),
    /// `plot_flag` and `set_plot_flag` fall back to the world's installed `ScriptHost` and preserve script name casing.
    #[test]
    fn plot_flag_and_set_plot_flag_use_installed_script_host_when_game_scripts_is_none() {
        struct PlotScripts(Arc<Script>);

        impl Scripts for PlotScripts {
            fn load(&mut self, name: &str) -> Option<Arc<Script>> {
                name.eq_ignore_ascii_case(&self.0.name).then(|| Arc::clone(&self.0))
            }
        }

        struct Host(Arc<Script>);

        impl ScriptHost for Host {
            fn with(&self, run: &mut dyn FnMut(&mut dyn Scripts, &dyn Data)) {
                let mut scripts = PlotScripts(Arc::clone(&self.0));
                run(&mut scripts, &crate::game::NO_TABLES);
            }
        }

        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        w.script_state_mut(hero)
            .unwrap()
            .locals
            .ints
            .declare("event_kind".into(), 0);
        w.script_state_mut(hero)
            .unwrap()
            .locals
            .strings
            .declare("script_name".into(), String::new());
        w.plots_mut().manager.load_plot_resources([PlotFile {
            resource: "plt_test_plot.plo".into(),
            plot: Arc::new(PlotData {
                guid: "TESTGUID".into(),
                resref: "test_plot".into(),
                name: u32::MAX,
                script: "MyPlotScript".into(),
                flags: vec![
                    PlotFlagData {
                        id: 1,
                        name: "STORED_1".into(),
                        journal: u32::MAX,
                        ..Default::default()
                    },
                    PlotFlagData {
                        id: 128,
                        name: "DEFINED_128".into(),
                        journal: u32::MAX,
                        ..Default::default()
                    },
                ],
                ..Default::default()
            }),
        }]);

        let plot_script = Arc::new(Script::assemble(
            "myplotscript",
            vec![
                action(GET_CURRENT_EVENT, 0),
                action(GET_EVENT_TYPE, 1),
                s("event_kind"),
                Op::SelfObject,
                action(SET_LOCAL_INT, 3),
                action(GET_CURRENT_SCRIPT_NAME, 0),
                s("script_name"),
                Op::SelfObject,
                action(SET_LOCAL_STRING, 3),
                i(0), // return FALSE for defined flag read
                Op::Retn,
            ],
        ));
        w.set_script_host(Arc::new(Host(plot_script)));

        let defined = w.with_installed_tables(|game| plot_flag(game, "test_plot", 128, OBJECT_INVALID, false));
        assert!(!defined, "defined flag must run script via ScriptHost and return false");
        assert_eq!(
            w.script_state(hero).unwrap().locals.ints.get("event_kind").copied(),
            Some(GET_PLOT)
        );
        assert_eq!(
            w.script_state(hero)
                .unwrap()
                .locals
                .strings
                .get("script_name")
                .map(String::as_str),
            Some("MyPlotScript")
        );

        w.with_installed_tables(|game| set_plot_flag(game, "test_plot", 1, true, OBJECT_INVALID, true));
        assert_eq!(
            w.script_state(hero).unwrap().locals.ints.get("event_kind").copied(),
            Some(SET_PLOT)
        );
        assert!(w.with_installed_tables(|game| plot_flag(game, "test_plot", 1, OBJECT_INVALID, false)));
    }
}
