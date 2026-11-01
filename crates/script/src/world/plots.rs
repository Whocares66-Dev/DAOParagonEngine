//! Plots (dev/plan.md, workstream 7): a plot's flags read and set as the engine does it, as
//! lib-agent-2 read it (DAOLib dev/PLOTS.md). A flag of 0 to 127 is stored, in the plot's four
//! 32-bit words, starting from the file's; one of 128 and up is defined: the plot's script
//! answers it. Reading a flag runs the script with `EVENT_TYPE_GET_PLOT` (28): always for a
//! defined flag, whose answer it is, and for a stored one only when the caller asks
//! (`nCallScript`), its answer ignored. Setting one runs it with `EVENT_TYPE_SET_PLOT` (27) the
//! same way, first, and it cannot veto; then a stored flag is kept and a defined one is not. The
//! script runs as the hero; its answer is what it returns, not 0, a script that returns nothing
//! counting as true.
//!
//! The plots come from the host by GUID or resref (`Data::plot`); a plot the host doesn't know is
//! kept by the name it was asked by, all its flags stored, and has no script to run.

use std::sync::Arc;

use crate::vm::events::EventData;
use crate::vm::functions::Functions;
use crate::vm::machine::Machine;
use crate::vm::value::Value;

/// script.ldf's `EVENT_TYPE_SET_PLOT` and `EVENT_TYPE_GET_PLOT`.
pub const SET_PLOT: i32 = 27;
pub const GET_PLOT: i32 = 28;

/// The first defined flag: one below it is stored, one at or above it the plot script's.
pub const FIRST_DEFINED: i32 = 128;

/// The m2da_base number of plottypes.
const PLOT_TYPES: i32 = 108;

/// How deep plot scripts may ask one another (a script asking its own defined flag with the
/// script called would never end; script.ldf warns of it).
const DEPTH: u32 = 16;

/// PlotEntryType 1 ("Plot") and 12 ("Chanters", plottypes): the plots the journal lists as quests. The Chanter's board's
/// quests are type 12 under the type 1 `lot100pt_chanter`, and a type 12 under a type 12 is its part
/// (`lot100pt_bandits2_sub`); vanilla lists all three after the board's quest is accepted (Eluvian's journal, 2026-10-21).
pub fn is_quest_type(entry_type: i32) -> bool {
    matches!(entry_type, 1 | 12)
}

/// A plot as its file has it (core's plot::Plot, through the host).
#[derive(Clone, Debug, Default)]
pub struct PlotData {
    /// 32 hex digits, as the scripts' `plt_*` constants and the conversations name it.
    pub guid: String,
    /// "aoa100pt_darkspawn_gens"; the file is plt_<resref>.plo.
    pub resref: String,
    /// Its name in the talk table (the journal's), u32::MAX for none.
    pub name: u32,
    /// The script that answers its events ("plot_core").
    pub script: String,
    /// Its PlotEntryType (a row of plottypes: 1 a quest, 3 to 11 and 16 codex entries, 14 a group).
    pub entry_type: i32,
    /// The parent plot's resref ("mnp_plot_group" for a quest under a group), "" for none, and its priority.
    pub parent: String,
    pub priority: i32,
    /// Its PlotAllowPausing (13023): a tutorial's popup may pause the game.
    pub allow_pausing: bool,
    /// Flags 0 to 127 as the file sets them: flag n is bit n % 32 of word n / 32.
    pub stored: [u32; 4],
    pub flags: Vec<PlotFlagData>,
}

/// One of a plot's flags.
#[derive(Clone, Debug, Default)]
pub struct PlotFlagData {
    pub id: i32,
    /// The scripts' constant for it, "AOA_DARKSPAWN_GENS_STARTED".
    pub name: String,
    pub reward: i32,
    /// Its journal text in the talk table, u32::MAX for none.
    pub journal: u32,
    /// Whether setting it ends the plot (its quest is done).
    pub ends_plot: bool,
    /// Its PlotAssistList (13019): the tags of the objects the map points to, with whether reaching one advances the plot.
    pub assists: Vec<(String, bool)>,
}

impl PlotData {
    pub fn flag(&self, id: i32) -> Option<&PlotFlagData> {
        self.flags.iter().find(|f| f.id == id)
    }
}

/// Whether a stored flag is set in a plot's four words; false for a defined one.
pub fn stored(words: &[u32; 4], flag: i32) -> bool {
    (0..FIRST_DEFINED).contains(&flag) && (words[(flag / 32) as usize] >> (flag % 32)) & 1 != 0
}

fn store(words: &mut [u32; 4], flag: i32, value: bool) {
    if (0..FIRST_DEFINED).contains(&flag) {
        let bit = 1u32 << (flag % 32);
        let word = &mut words[(flag / 32) as usize];
        *word = if value { *word | bit } else { *word & !bit };
    }
}

impl Functions<'_> {
    /// A plot the host knows, by GUID or resref.
    pub(crate) fn plot(&self, plot: &str) -> Option<Arc<PlotData>> {
        self.data.and_then(|d| d.plot(plot))
    }

    /// The four words a plot's stored flags are in, the file's until a flag is set.
    fn words(&mut self, plot: &str) -> (Option<Arc<PlotData>>, String, [u32; 4]) {
        let data = self.plot(plot);
        let key = data.as_ref().map_or(plot, |p| p.guid.as_str()).to_ascii_lowercase();
        let words = self.world.plot_words(&key, data.as_ref().map_or([0; 4], |p| p.stored));
        (data, key, words)
    }

    /// A plot's flag as `GetPartyPlotFlag` reads it (0x0075EA60), and a conversation's check
    /// (which always calls the script): a defined flag is the plot script's answer, run whatever
    /// `call_script` says, false with no script; a stored flag is kept here, the script run first
    /// only with `call_script`, its answer ignored. `owner` is the conversation's owner, given the
    /// script as the event's object 0. A plot script that fails is logged and answers false.
    pub fn plot_flag(&mut self, plot: &str, flag: i32, owner: u32, call_script: bool) -> bool {
        let (data, _, words) = self.words(plot);
        let current = stored(&words, flag);
        let defined = flag >= FIRST_DEFINED;
        match data {
            Some(data) if defined || call_script => {
                let answer = self.ask_plot(&data, GET_PLOT, flag, 0, current, owner);
                if defined { answer } else { current }
            }
            _ => current,
        }
    }

    /// A plot's flag set as `SetPartyPlotFlag` sets it (0x0075F7E0), and a conversation's action
    /// (which always calls the script): the plot script told first, always for a defined flag
    /// (its old value 0) and with `call_script` for a stored one; it cannot veto. Then a stored
    /// flag is kept; a defined one has nowhere to be kept, setting it is its script's business.
    pub fn set_plot_flag(&mut self, plot: &str, flag: i32, value: bool, owner: u32, call_script: bool) {
        let (data, key, mut words) = self.words(plot);
        let defined = flag >= FIRST_DEFINED;
        let assists = data.as_ref().and_then(|d| d.flag(flag)).map(|f| f.assists.clone());
        // The old value comes from the call at 0x0075F93F (stored at 0x0075F947), before the script runs. The whole tail below
        // (the journal, the tutorial add, the plot destinations, the page chain) is one gate in the exe: the value set non-zero
        // and different from the old (the compare at 0x0075FC78, `je 0x0075FC7F`; DAOLib dev/PLOTS.md, #183).
        let old = stored(&words, flag);
        if let Some(data) = data.filter(|_| defined || call_script) {
            self.ask_plot(&data, SET_PLOT, flag, value.into(), old, owner);
            // The script may have set flags of its own plot meanwhile.
            words = self.world.plot_words(&key, data.stored);
        }
        store(&mut words, flag, value);
        self.world.set_plot_words(&key, words);
        if value && !old {
            self.journal_flag(&key, flag);
            self.tutorial_tail(&key, flag, owner, call_script);
            // The flag set TRUE gives the journal its plot destinations (0x0075FA9B to 0x0075FB59): each tag of its
            // assists is added with the plot's GUID, or taken away where reaching it advances the plot.
            for (tag, advances) in assists.into_iter().flatten() {
                let list = &mut self.world.interface.plot_destinations;
                let at = list.iter().position(|(t, _)| t.eq_ignore_ascii_case(&tag));
                if advances {
                    if let Some(at) = at {
                        list[at].1.retain(|g| *g != key);
                        if list[at].1.is_empty() {
                            list.remove(at);
                        }
                    }
                } else {
                    match at {
                        Some(at) if !list[at].1.contains(&key) => list[at].1.push(key.clone()),
                        Some(_) => {}
                        None => list.push((tag, vec![key.clone()])),
                    }
                }
            }
        }
    }

    /// `SetPlotFlag`'s tail (0x0076014A, tutorials.rs): a flag set TRUE of a plot of a tutorial type (plottypes' IsTutorial) adds
    /// its page when the option `ShowTutorials` is on; then, on or off, flag + 1 is set TRUE as well if the plot has it, which is
    /// the same call again, so setting the first flag adds every page.
    fn tutorial_tail(&mut self, plot: &str, flag: i32, owner: u32, call_script: bool) {
        let Some(data) = self.plot(plot) else { return };
        let is_tutorial = self
            .data
            .and_then(|d| d.m2da_int(PLOT_TYPES, "IsTutorial", data.entry_type, ""))
            .is_some_and(|n| n != 0);
        if !is_tutorial {
            return;
        }
        if self.world.interface.tutorials.show {
            let text = data.flag(flag).map_or(u32::MAX, |f| f.journal);
            let mode = self.world.interface.game_mode;
            self.world.interface.tutorials.add(
                crate::tutorials::Tutorial {
                    title: data.name,
                    text,
                    codex: data.resref.clone(),
                    allow_pausing: data.allow_pausing,
                },
                mode,
            );
        }
        if data.flag(flag + 1).is_some() {
            self.set_plot_flag(plot, flag + 1, true, owner, call_script);
        }
    }

    /// The journal as a plot flag's setting changes it (the engine files a quest when a flag with journal text is set: a quest
    /// plot's entry takes the flag's text, is marked updated, and a flag that ends the plot completes it). A part of a quest
    /// (its parent a quest too) stays in the active list, completed, until its parent completes; a quest of no parent goes to
    /// the completed list with its parts. Read from what the game's journal listed in a loaded save (Eluvian's journal
    /// tool); the rule for which flag's text an entry shows is the last one set, as a save's own `QEST` keeps.
    ///
    /// Only a flag whose journal text is there and not empty files or updates an entry (#317): SetPlotFlag (0x0075F7E0)
    /// reads the flag's PlotFlagJournal as text (Plots::GetFlagJournalText 0x0075C720, field 13004) and asks
    /// LocString::HasText (0x004D1ED0) of it (the string resolved, its byte +0x25, and its length non-zero) before each
    /// of the notice (0x0075FF20), the new entry (0x0075FF85, Journal::AddEntry 0x006F1CF0) and the update (0x0075FFD2,
    /// Journal::UpdateEntry 0x006F5040). The game's bookkeeping plots (`gen00pt_generic_actions`, the `*_talked_to`
    /// ones, `arl200pt_castle_combat`) are entry type 1 with text ids whose strings are empty, so its journal never
    /// lists them (Eluvian's journal in Lyna's Slot_9 at Redcliffe castle: every quest under a group, none of those). A
    /// flag that ends the plot completes an entry already listed whatever its text (0x007600A7 to 0x00760101;
    /// PlotFlagEndsPlot, 13005, read by Plots::GetFlagEndsPlot 0x0075C7D0).
    fn journal_flag(&mut self, plot: &str, flag: i32) {
        let Some(data) = self.plot(plot) else { return };
        if !is_quest_type(data.entry_type) {
            return;
        }
        let Some(f) = data.flag(flag) else {
            return;
        };
        let text = (f.journal != u32::MAX)
            .then(|| self.data.and_then(|d| d.string(f.journal as i32)))
            .flatten()
            .is_some_and(|t| !t.is_empty());
        let (parent, group) = match self.plot(&data.parent).filter(|p| is_quest_type(p.entry_type)) {
            Some(_) => (data.parent.clone(), String::new()),
            None => (String::new(), data.parent.clone()),
        };
        let journal = &mut self.world.journal;
        let done = journal
            .completed
            .iter()
            .any(|e| e.resref.eq_ignore_ascii_case(&data.resref));
        if done {
            return;
        }
        let listed = journal
            .active
            .iter()
            .position(|e| e.resref.eq_ignore_ascii_case(&data.resref));
        let at = match (listed, text) {
            (Some(at), true) => {
                journal.active[at].text = Some(f.journal);
                journal.active[at].updated = true;
                at
            }
            (Some(at), false) => at,
            (None, true) => {
                journal.active.push(crate::world::JournalEntry {
                    resref: data.resref.clone(),
                    parent,
                    group,
                    title: Some(data.name).filter(|n| *n != u32::MAX),
                    text: Some(f.journal),
                    updated: true,
                    ..Default::default()
                });
                journal.active.len() - 1
            }
            (None, false) => return,
        };
        if f.ends_plot {
            journal.active[at].completed = true;
            if journal.active[at].parent.is_empty() {
                let resref = journal.active[at].resref.clone();
                let (finished, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut journal.active)
                    .into_iter()
                    .partition(|e| e.resref == resref || e.parent.eq_ignore_ascii_case(&resref));
                journal.active = rest;
                journal.completed.extend(finished.into_iter().map(|mut e| {
                    e.completed = true;
                    e
                }));
            }
        }
    }

    /// Runs a plot's script on its event at once (0x0075BEA0): run as the hero (OBJECT_SELF),
    /// the event its current one, created by the hero and with no target (OBJECT_INVALID);
    /// string 0 the GUID and 1 the resref; int 1 the flag, 2 the new value, 3 the old, 4 whether
    /// it is defined, 5 the plot's entry type; object 0 the owner. Its answer: what it returns,
    /// not 0, nothing returned counting as true. With no hero nothing runs and the answer is
    /// true. Plot scripts asking one another are stopped at a depth the engine doesn't have.
    fn ask_plot(&mut self, plot: &PlotData, kind: i32, flag: i32, value: i32, old: bool, owner: u32) -> bool {
        if plot.script.is_empty() {
            return false;
        }
        if self.world.plot_depth >= DEPTH {
            self.log
                .push(format!("plot {}: flag {flag} asked {DEPTH} deep, not run", plot.resref));
            return false;
        }
        let hero = self.world.hero();
        if self.world.get(hero).is_none() {
            return true;
        }
        let defined = flag >= FIRST_DEFINED;
        let mut e = EventData::new(kind);
        e.creator = hero;
        e.strings = vec![plot.guid.clone(), plot.resref.clone()];
        e.ints = vec![
            0,
            flag,
            value,
            i32::from(old && !defined),
            defined.into(),
            plot.entry_type,
        ];
        e.objects = vec![owner];
        self.world.plot_depth += 1;
        let answer = self.run_for_answer(&plot.script, hero, e);
        self.world.plot_depth -= 1;
        match answer {
            Ok(answer) => answer != 0,
            Err(error) => {
                self.log
                    .push(format!("plot {} script {}: {error}", plot.resref, plot.script));
                false
            }
        }
    }

    /// Runs a script at once on an event for `caller`, and gives what it returns (-1 for
    /// nothing), as the engine's RunScript and GetRunScriptReturnValue do.
    pub(crate) fn run_for_answer(&mut self, name: &str, caller: u32, event: EventData) -> Result<i32, String> {
        let scripts = self.scripts.as_deref_mut().ok_or("no scripts to run")?;
        let stem = crate::vm::functions::script_stem(name);
        let script = scripts.load(stem).ok_or_else(|| format!("no script {stem}"))?;
        let mut inner = Functions {
            world: &mut *self.world,
            log: Vec::new(),
            event: Some(event),
            scripts: Some(scripts),
            data: self.data,
        };
        let mut machine = Machine::default();
        machine.caller = caller;
        let result = machine.run(&script, &mut inner);
        self.log.append(&mut inner.log);
        result.map_err(|e| e.to_string())?;
        Ok(machine.stack().first().and_then(Value::int).unwrap_or(-1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vm::events::Scripts;
    use crate::vm::machine::{Op, Pair, Script};
    use crate::vm::value::OBJECT_INVALID;
    use crate::world::{ObjectType, World};
    use std::collections::HashMap;

    const GUID: &str = "7F0D8B7B630644D3BB8DC50023550AB7";

    /// One plot, plt_test, whose flag 3 the file sets, run by "plot_test".
    struct OnePlot;

    impl crate::world::game::Data for OnePlot {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn plot(&self, plot: &str) -> Option<Arc<PlotData>> {
            (plot.eq_ignore_ascii_case(GUID) || plot.eq_ignore_ascii_case("test")).then(|| {
                Arc::new(PlotData {
                    guid: GUID.into(),
                    resref: "test".into(),
                    name: 77,
                    script: "plot_test".into(),
                    entry_type: 2,
                    parent: String::new(),
                    priority: 0,
                    allow_pausing: false,
                    stored: [1 << 3, 0, 0, 0],
                    flags: vec![PlotFlagData {
                        id: 256,
                        name: "TEST_DEFINED".into(),
                        reward: 9,
                        journal: u32::MAX,
                        ends_plot: false,
                        assists: Vec::new(),
                    }],
                })
            })
        }
    }

    struct Table(HashMap<String, Arc<Script>>);

    impl Scripts for Table {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            self.0.get(name).cloned()
        }
    }

    /// plot_test: prints its event's type, flag and new value; answers TRUE for flag 256 alone
    /// (`return GetEventInteger(ev, 1) == 256;`, the return slot below the code's own).
    fn plot_test() -> Script {
        let int = |i| Op::Const(Value::Int(i));
        let print = |index| {
            vec![
                int(0),
                int(index),
                Op::Action { command: 108, args: 0 },
                Op::Action { command: 113, args: 2 },
                Op::Action { command: 50, args: 1 },
                Op::Action { command: 2, args: 2 },
            ]
        };
        let mut ops = vec![
            int(0),
            Op::Action { command: 108, args: 0 },
            Op::Action { command: 111, args: 1 },
            Op::Action { command: 50, args: 1 },
            Op::Action { command: 2, args: 2 },
        ];
        ops.extend(print(1));
        ops.extend(print(2));
        // The GUID, string 0.
        ops.extend([
            int(0),
            int(0),
            Op::Action { command: 108, args: 0 },
            Op::Action { command: 119, args: 2 },
            Op::Action { command: 2, args: 2 },
        ]);
        ops.extend([
            int(1),
            Op::Action { command: 108, args: 0 },
            Op::Action { command: 113, args: 2 },
            int(256),
            Op::Equal(Pair::IntInt),
            Op::Retn,
        ]);
        Script::assemble("plot_test", ops)
    }

    fn setup() -> (World, Table) {
        let mut world = World::default();
        world.add(ObjectType::Creature, "owner", "owner", OBJECT_INVALID, [0.0; 3]);
        let scripts = Table([("plot_test".to_owned(), Arc::new(plot_test()))].into_iter().collect());
        (world, scripts)
    }

    /// A Chanter's quest (entry type 12) under the board's plot (type 1) and its own part: all three are listed once their flags
    /// with journal text are set, the part under the quest and the quest under the board.
    #[test]
    fn the_chanters_quests_are_listed_in_the_journal_under_their_parents() {
        struct Chanter;
        impl crate::world::game::Data for Chanter {
            fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
                None
            }
            fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
                None
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
            }
            fn string(&self, id: i32) -> Option<String> {
                (id == 9).then(|| "Find the bandits.".into())
            }
            fn plot(&self, plot: &str) -> Option<Arc<PlotData>> {
                let (entry_type, parent) = match plot {
                    "lot100pt_chanter" => (1, "lot_plot_group"),
                    "lot100pt_bandits2" => (12, "lot100pt_chanter"),
                    "lot100pt_bandits2_sub" => (12, "lot100pt_bandits2"),
                    "lot_plot_group" => (14, ""),
                    _ => return None,
                };
                Some(Arc::new(PlotData {
                    resref: plot.into(),
                    name: 5,
                    entry_type,
                    parent: parent.into(),
                    flags: vec![PlotFlagData {
                        id: 0,
                        name: "F".into(),
                        reward: 0,
                        journal: 9,
                        ends_plot: false,
                        assists: Vec::new(),
                    }],
                    ..PlotData::default()
                }))
            }
        }
        let mut world = World::default();
        let mut f = Functions::new(&mut world);
        f.data = Some(&Chanter);
        for plot in [
            "lot100pt_chanter",
            "lot100pt_bandits2",
            "lot100pt_bandits2_sub",
            "lot_plot_group",
        ] {
            f.journal_flag(plot, 0);
        }
        let listed: Vec<_> = f
            .world
            .journal
            .active
            .iter()
            .map(|e| (e.resref.as_str(), e.parent.as_str(), e.group.as_str()))
            .collect();
        assert_eq!(
            listed,
            [
                ("lot100pt_chanter", "", "lot_plot_group"),
                ("lot100pt_bandits2", "lot100pt_chanter", ""),
                ("lot100pt_bandits2_sub", "lot100pt_bandits2", ""),
            ]
        );
    }

    /// A quest plot's flag whose journal text is empty in the talk table files nothing (#317:
    /// `gen00pt_generic_actions`, the `*_talked_to` plots, each an entry of no group that the journal's movie made a
    /// group of, one per entry); a flag that ends the plot completes an entry already listed though its own text is
    /// empty (0x0075F7E0's gate, LocString::HasText 0x004D1ED0).
    #[test]
    fn a_flag_of_empty_text_files_no_quest() {
        struct Plots;
        impl crate::world::game::Data for Plots {
            fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
                None
            }
            fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
                None
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
            }
            fn string(&self, id: i32) -> Option<String> {
                Some(if id == 9 {
                    "Find the bandits.".into()
                } else {
                    String::new()
                })
            }
            fn plot(&self, plot: &str) -> Option<Arc<PlotData>> {
                let flag = |id, journal, ends_plot| PlotFlagData {
                    id,
                    name: "F".into(),
                    reward: 0,
                    journal,
                    ends_plot,
                    assists: Vec::new(),
                };
                let (parent, flags) = match plot {
                    "gen00pt_generic_actions" => ("", vec![flag(0, 16466, false)]),
                    "lot100pt_bandits" => ("lot_plot_group", vec![flag(0, 9, false), flag(1, 16466, true)]),
                    _ => return None,
                };
                Some(Arc::new(PlotData {
                    resref: plot.into(),
                    name: 5,
                    entry_type: 1,
                    parent: parent.into(),
                    flags,
                    ..PlotData::default()
                }))
            }
        }
        let mut world = World::default();
        let mut f = Functions::new(&mut world);
        f.data = Some(&Plots);
        f.journal_flag("gen00pt_generic_actions", 0);
        f.journal_flag("lot100pt_bandits", 1);
        assert!(f.world.journal.active.is_empty() && f.world.journal.completed.is_empty());
        f.journal_flag("lot100pt_bandits", 0);
        assert_eq!(f.world.journal.active.len(), 1);
        f.journal_flag("lot100pt_bandits", 1);
        let done: Vec<_> = f
            .world
            .journal
            .completed
            .iter()
            .map(|e| (e.resref.as_str(), e.text, e.completed))
            .collect();
        assert_eq!(done, [("lot100pt_bandits", Some(9), true)]);
        assert!(f.world.journal.active.is_empty());
    }

    #[test]
    fn stored_flags_start_from_the_file_and_are_kept() {
        let (mut world, mut scripts) = setup();
        let mut f = Functions::new(&mut world);
        f.data = Some(&OnePlot);
        f.scripts = Some(&mut scripts);
        let hero = f.world.hero();
        assert!(f.plot_flag(GUID, 3, hero, false));
        assert!(!f.plot_flag("test", 4, hero, false));
        // Set by resref, read by GUID: one plot.
        f.set_plot_flag("test", 4, true, hero, false);
        f.set_plot_flag(GUID, 3, false, hero, false);
        assert!(f.plot_flag(GUID, 4, hero, false));
        assert!(!f.plot_flag(GUID, 3, hero, false));
        // No script was run without being asked for.
        assert!(f.log.is_empty(), "{:?}", f.log);
    }

    #[test]
    fn the_plot_script_answers_defined_flags_and_hears_every_set() {
        let (mut world, mut scripts) = setup();
        let mut f = Functions::new(&mut world);
        f.data = Some(&OnePlot);
        f.scripts = Some(&mut scripts);
        let hero = f.world.hero();
        // A defined flag: the script's answer, TRUE for 256, FALSE for 257, the script run
        // whether or not the caller asks for it.
        assert!(f.plot_flag(GUID, 256, hero, true));
        assert!(!f.plot_flag(GUID, 257, hero, false));
        // A stored flag: the script runs only when asked for, its answer not taken.
        assert!(f.plot_flag(GUID, 3, hero, false));
        assert!(f.plot_flag(GUID, 3, hero, true));
        assert_eq!(
            f.log,
            ["28", "256", "0", GUID, "28", "257", "0", GUID, "28", "3", "0", GUID]
        );
        f.log.clear();
        // Setting a defined flag runs the script whatever is asked, and keeps nothing.
        f.set_plot_flag(GUID, 300, true, hero, false);
        assert_eq!(f.log, ["27", "300", "1", GUID]);
        f.log.clear();
        // Setting: the script hears it (27, the flag, the new value) before it is stored.
        f.set_plot_flag(GUID, 5, true, hero, true);
        assert_eq!(f.log, ["27", "5", "1", GUID]);
        assert!(f.plot_flag(GUID, 5, hero, false));
    }

    #[test]
    fn set_party_plot_flag_of_a_plot_not_known_does_nothing() {
        let (mut world, mut scripts) = setup();
        let hero = world.hero();
        let s = |t: &str| Op::Const(Value::String(t.into()));
        // SetPartyPlotFlag(OBJECT_INVALID, "nope", 6, TRUE, FALSE): oParty not read, the plot not
        // known: nothing kept.
        let ops = vec![
            Op::Const(Value::Int(0)),
            Op::Const(Value::Int(1)),
            Op::Const(Value::Int(6)),
            s("nope"),
            Op::Const(Value::Object(OBJECT_INVALID)),
            Op::Action { command: 661, args: 5 },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut f = Functions::new(&mut world);
        f.data = Some(&OnePlot);
        f.scripts = Some(&mut scripts);
        let mut machine = Machine::default();
        machine.caller = hero;
        machine.run(&script, &mut f).unwrap();
        assert!(!f.plot_flag("nope", 6, hero, false));
    }

    #[test]
    fn get_and_set_party_plot_flag_from_a_script() {
        let (mut world, mut scripts) = setup();
        let hero = world.hero();
        let party = world.party();
        let s = |t: &str| Op::Const(Value::String(t.into()));
        // SetPartyPlotFlag(party, GUID, 6, TRUE, FALSE); then print GetPartyPlotFlag(party, GUID,
        // 6, FALSE), GetPartyPlotFlag(party, GUID, 256, TRUE), GetPlotFlagName(GUID, 256),
        // GetPlotEntryName(GUID), GetPlotResRef(GUID), GetPlotGUID("test"), the reward.
        let mut ops = vec![
            Op::Const(Value::Int(0)),
            Op::Const(Value::Int(1)),
            Op::Const(Value::Int(6)),
            s(GUID),
            Op::Const(Value::Object(party)),
            Op::Action { command: 661, args: 5 },
        ];
        for (flag, call) in [(6, 0), (256, 1)] {
            ops.extend([
                Op::Const(Value::Int(0)),
                Op::Const(Value::Int(call)),
                Op::Const(Value::Int(flag)),
                s(GUID),
                Op::Const(Value::Object(party)),
                Op::Action { command: 660, args: 4 },
                Op::Action { command: 50, args: 1 },
                Op::Action { command: 2, args: 2 },
            ]);
        }
        ops.extend([
            Op::Const(Value::Int(0)),
            Op::Const(Value::Int(256)),
            s(GUID),
            Op::Action { command: 743, args: 2 },
            Op::Action { command: 2, args: 2 },
            Op::Const(Value::Int(0)),
            s(GUID),
            Op::Action { command: 665, args: 1 },
            Op::Action { command: 50, args: 1 },
            Op::Action { command: 2, args: 2 },
            Op::Const(Value::Int(0)),
            s(GUID),
            Op::Action { command: 742, args: 1 },
            Op::Action { command: 2, args: 2 },
            Op::Const(Value::Int(0)),
            s("test"),
            Op::Action { command: 853, args: 1 },
            Op::Action { command: 2, args: 2 },
            Op::Const(Value::Int(0)),
            Op::Const(Value::Int(256)),
            s(GUID),
            Op::Action { command: 181, args: 2 },
            Op::Action { command: 50, args: 1 },
            Op::Action { command: 2, args: 2 },
            Op::Retn,
        ]);
        let script = Arc::new(Script::assemble("test", ops));
        let mut f = Functions::new(&mut world);
        f.data = Some(&OnePlot);
        f.scripts = Some(&mut scripts);
        let mut machine = Machine::default();
        machine.caller = hero;
        machine.run(&script, &mut f).unwrap();
        assert_eq!(
            f.log,
            [
                "1",
                "28",
                "256",
                "0",
                GUID,
                "1",
                "TEST_DEFINED",
                "77",
                "test",
                GUID,
                "9"
            ]
        );
    }

    #[test]
    fn a_flag_set_again_does_not_run_the_tail() {
        // SetPlotFlag's whole tail (journal, plot destinations, tutorial add, page chain) is one gate: non-zero and changed
        // (0x0075FC78; #183).
        struct Assisting;
        impl crate::world::game::Data for Assisting {
            fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
                None
            }
            fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
                None
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
            }
            fn plot(&self, plot: &str) -> Option<Arc<PlotData>> {
                plot.eq_ignore_ascii_case("assisting").then(|| {
                    Arc::new(PlotData {
                        guid: "AB".into(),
                        resref: "assisting".into(),
                        flags: vec![PlotFlagData {
                            id: 0,
                            name: "F".into(),
                            journal: u32::MAX,
                            assists: vec![("npc".into(), false)],
                            ..PlotFlagData::default()
                        }],
                        ..PlotData::default()
                    })
                })
            }
        }
        let mut world = World::default();
        let mut f = Functions::new(&mut world);
        f.data = Some(&Assisting);
        f.set_plot_flag("assisting", 0, true, 0, false);
        assert_eq!(f.world.interface.plot_destinations.len(), 1);
        f.world.interface.plot_destinations.clear();
        f.set_plot_flag("assisting", 0, true, 0, false);
        assert!(f.world.interface.plot_destinations.is_empty());
        f.set_plot_flag("assisting", 0, false, 0, false);
        f.set_plot_flag("assisting", 0, true, 0, false);
        assert_eq!(f.world.interface.plot_destinations.len(), 1);
    }
}
