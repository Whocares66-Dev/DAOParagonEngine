//! The plots' contract: what a script, a player or a save can observe of the plots and the journal, each property asked at
//! the area's boundary (a flag read or set as a script command or a conversation does it, a new game, a save written and
//! loaded), with the exe's addresses. All are exact: flags, lists, orders and events.
//!
//! The game every test plays: the plots below entered as a new game enters the install's files, a talk table whose string
//! 999 is empty and every other id `text <id>`, `plottypes` with codex type 4 and tutorial type 13, and two plot scripts:
//! `plot_script`, which prints its event (type, flag, new value, old value, defined, entry type, GUID, owner) and answers
//! TRUE for flag 256 alone, and `silent_script`, which returns nothing.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{
    GET_CURRENT_EVENT, GET_EVENT_INTEGER, GET_EVENT_OBJECT, GET_EVENT_STRING, GET_EVENT_TYPE, INT_TO_STRING,
    OBJECT_TO_STRING, PRINT_STRING, SET_PARTY_PLOT_FLAG,
};
use crate::scripting::events::Scripts;
use crate::scripting::machine::{Op, Pair, Script};
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::World;
use crate::world::codex::{CODEX_GROUP_NAME_COLUMN, CODEX_GROUP_SET_COLUMN, CODEX_GROUP_TABLE, CODEX_UPDATED_EVENT};
use crate::world::game::Data;
use crate::world::plots::plot::{PLOT_TYPES, PlotData, PlotFile, PlotFlagData};
use crate::world::plots::told::PLOT_COMPLETED;

const QUEST: &str = "0A0A0A0A0A0A0A0A0A0A0A0A0A0A0A0A";
const PART: &str = "0B0B0B0B0B0B0B0B0B0B0B0B0B0B0B0B";
const GROUPED: &str = "0C0C0C0C0C0C0C0C0C0C0C0C0C0C0C0C";
const HEADING: &str = "0D0D0D0D0D0D0D0D0D0D0D0D0D0D0D0D";
const CODEX: &str = "0E0E0E0E0E0E0E0E0E0E0E0E0E0E0E0E";
const TUTORIAL: &str = "0F0F0F0F0F0F0F0F0F0F0F0F0F0F0F0F";
const PLAIN: &str = "1A1A1A1A1A1A1A1A1A1A1A1A1A1A1A1A";
const SILENT: &str = "1B1B1B1B1B1B1B1B1B1B1B1B1B1B1B1B";

/// The talk table's id whose text is empty: a flag of it files nothing.
const NO_TEXT: u32 = 999;
/// The plot types of the game below.
const CODEX_TYPE: i32 = 4;
const TUTORIAL_TYPE: i32 = 13;

/// The install: the talk table and `plottypes` (17 rows, ids their indexes; IsCodex on 4, IsTutorial on 13).
struct Install;

impl Data for Install {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        match (table, column) {
            (PLOT_TYPES, "IsCodex") => Some((row == CODEX_TYPE).into()),
            (PLOT_TYPES, "IsTutorial") => Some((row == TUTORIAL_TYPE).into()),
            _ => None,
        }
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
        (table == CODEX_GROUP_TABLE).then_some(17)
    }
    fn m2da_row_id(&self, table: i32, index: i32, _: &str) -> Option<i32> {
        (table == CODEX_GROUP_TABLE).then_some(index)
    }
    fn m2da_int_hashed(&self, table: i32, column: i32, row: i32) -> Option<i32> {
        match (table, column as u32) {
            (CODEX_GROUP_TABLE, CODEX_GROUP_SET_COLUMN) => Some((row == CODEX_TYPE).into()),
            (CODEX_GROUP_TABLE, CODEX_GROUP_NAME_COLUMN) => Some(7000 + row),
            _ => None,
        }
    }
    fn string(&self, id: i32) -> Option<String> {
        Some(if id as u32 == NO_TEXT {
            String::new()
        } else {
            format!("text {id}")
        })
    }
}

struct Table(HashMap<String, Arc<Script>>);

impl Scripts for Table {
    fn load(&mut self, name: &str) -> Option<Arc<Script>> {
        self.0.get(name).cloned()
    }
}

fn int(i: i32) -> Op {
    Op::Const(Value::Int(i))
}

fn action(command: u16, args: u8) -> Op {
    Op::Action { command, args }
}

/// `plot_script`: prints the event's type, ints 1 to 5, string 0 and object 0; answers int 1 == 256.
fn plot_script() -> Script {
    let mut ops = vec![
        int(0),
        action(GET_CURRENT_EVENT, 0),
        action(GET_EVENT_TYPE, 1),
        action(INT_TO_STRING, 1),
        action(PRINT_STRING, 2),
    ];
    for index in 1..=5 {
        ops.extend([
            int(0),
            int(index),
            action(GET_CURRENT_EVENT, 0),
            action(GET_EVENT_INTEGER, 2),
            action(INT_TO_STRING, 1),
            action(PRINT_STRING, 2),
        ]);
    }
    ops.extend([
        int(0),
        int(0),
        action(GET_CURRENT_EVENT, 0),
        action(GET_EVENT_STRING, 2),
        action(PRINT_STRING, 2),
        int(0),
        int(0),
        action(GET_CURRENT_EVENT, 0),
        action(GET_EVENT_OBJECT, 2),
        action(OBJECT_TO_STRING, 1),
        action(PRINT_STRING, 2),
        int(1),
        action(GET_CURRENT_EVENT, 0),
        action(GET_EVENT_INTEGER, 2),
        int(256),
        Op::Equal(Pair::IntInt),
        Op::Retn,
    ]);
    Script::assemble("plot_script", ops)
}

/// `setter_script`: sets its own plot's flag 7 TRUE, with no script (SetPartyPlotFlag), and returns nothing.
fn setter_script() -> Script {
    Script::assemble(
        "setter_script",
        vec![
            int(0),
            int(1),
            int(7),
            Op::Const(Value::String(Arc::from(SILENT))),
            Op::Const(Value::Object(OBJECT_INVALID)),
            action(SET_PARTY_PLOT_FLAG, 5),
            Op::Retn,
        ],
    )
}

fn flag(id: i32, journal: u32) -> PlotFlagData {
    PlotFlagData {
        id,
        name: format!("FLAG_{id}"),
        journal,
        ..Default::default()
    }
}

fn ending(id: i32, journal: u32) -> PlotFlagData {
    PlotFlagData {
        ends_plot: true,
        ..flag(id, journal)
    }
}

fn assist(id: i32, tag: &str, advances: bool) -> PlotFlagData {
    PlotFlagData {
        assists: vec![(tag.into(), advances)],
        ..flag(id, NO_TEXT)
    }
}

/// A plot of these, its name the string id `name`.
fn plot(
    guid: &str,
    resref: &str,
    name: u32,
    entry_type: i32,
    parent: &str,
    script: &str,
    flags: Vec<PlotFlagData>,
) -> PlotData {
    PlotData {
        guid: guid.into(),
        resref: resref.into(),
        name,
        script: script.into(),
        entry_type,
        parent: parent.into(),
        flags,
        ..Default::default()
    }
}

/// The game's plots, each named by its own string id:
/// - "quest" (type 1, priority 0, name 10): 0 text 100; 1 ends, text 101; 2 no text; 3 text 103; 5 points at "door"; 6 stops
///   pointing at it; 256 defined. Its script `plot_script`.
/// - "part" (type 1, parent "quest"): 0 text 200; 1 ends, text 201.
/// - "grouped" (type 1, under the heading "heading"): 0 text 300.  "heading": type 14.
/// - "codex_art" (codex type, priority 0): 0 text 400; 1 text 401; 3 no text.
/// - "tutorial" (tutorial type): 0, 1, 2.
/// - "plain" (type 1, no script): 200 defined, 0 text 600, its file setting flag 0.
/// - "silent" (type 1, `silent_script`, which returns nothing): 7 no text, 256 defined.
fn plots() -> Vec<PlotData> {
    vec![
        plot(
            QUEST,
            "quest",
            10,
            1,
            "",
            "plot_script",
            vec![
                flag(0, 100),
                ending(1, 101),
                flag(2, NO_TEXT),
                flag(3, 103),
                assist(5, "door", true),
                assist(6, "door", false),
                flag(256, NO_TEXT),
            ],
        ),
        plot(PART, "part", 20, 1, "quest", "", vec![flag(0, 200), ending(1, 201)]),
        plot(GROUPED, "grouped", 30, 1, "heading", "", vec![flag(0, 300)]),
        plot(HEADING, "heading", 31, 14, "", "", Vec::new()),
        plot(
            CODEX,
            "codex_art",
            40,
            CODEX_TYPE,
            "",
            "",
            vec![flag(0, 400), flag(1, 401), flag(3, NO_TEXT)],
        ),
        plot(
            TUTORIAL,
            "tutorial",
            50,
            TUTORIAL_TYPE,
            "",
            "",
            vec![flag(0, 500), flag(1, 501), flag(2, 502)],
        ),
        PlotData {
            stored: [1, 0, 0, 0],
            ..plot(PLAIN, "plain", 60, 1, "", "", vec![flag(0, 600), flag(200, NO_TEXT)])
        },
        plot(
            SILENT,
            "silent",
            70,
            1,
            "",
            "silent_script",
            vec![flag(7, NO_TEXT), flag(256, NO_TEXT)],
        ),
    ]
}

/// A new game: the plots entered as the install's files are (`Functions::load_plot_resources`), and the scripts.
fn game() -> (World, Table) {
    let mut world = World::default();
    let mut f = crate::scripting::delivery::functions(&mut world);
    f.game.tables = Some(&Install);
    f.load_plot_resources(plots().into_iter().map(|plot| PlotFile {
        resource: format!("{}.plo", plot.resref),
        plot: Arc::new(plot),
    }));
    let silent = Script::assemble("silent_script", vec![Op::Retn]);
    let scripts = Table(
        [
            ("plot_script".to_owned(), Arc::new(plot_script())),
            ("silent_script".to_owned(), Arc::new(silent)),
            ("setter_script".to_owned(), Arc::new(setter_script())),
        ]
        .into_iter()
        .collect(),
    );
    (world, scripts)
}

/// Functions over the game with the install and the scripts.
fn functions<'a>(world: &'a mut World, scripts: &'a mut Table) -> Functions<'a> {
    let mut f = crate::scripting::delivery::functions(world);
    f.game.tables = Some(&Install);
    f.game.scripts = Some(scripts);
    f
}

fn set(world: &mut World, key: &str, flag: i32, value: bool) {
    let mut scripts = Table(HashMap::new());
    functions(world, &mut scripts).set_plot_flag(key, flag, value, OBJECT_INVALID, false);
}

fn read(world: &mut World, key: &str, flag: i32) -> bool {
    let mut scripts = Table(HashMap::new());
    functions(world, &mut scripts).plot_flag(key, flag, OBJECT_INVALID, false)
}

fn resrefs(list: &[crate::world::plots::journal::JournalEntry]) -> Vec<&str> {
    list.iter().map(|e| e.resref.as_str()).collect()
}

fn queued(world: &World, kind: i32) -> Vec<crate::scripting::events::EventData> {
    world
        .queue
        .iter()
        .filter(|q| q.1.event.kind == kind)
        .map(|q| q.1.event.clone())
        .collect()
}

/// Property 1 (`SetPlotFlag` 0x0075F7E0's head, `FindFlagStruct` 0x0075C250, `FindPlot` 0x0075E850 and the map's find
/// 0x00A28B50): a stored flag the plot's file lists, set on a plot named by its GUID or its resref, each exactly, reads back
/// as set; an unknown plot, a GUID in another case, a plot known only from a save, or a flag the file does not list is set
/// to nothing at all.
#[test]
fn a_set_stores_only_a_listed_flag_of_a_plot_named_exactly() {
    let (mut w, _) = game();
    set(&mut w, QUEST, 0, true);
    set(&mut w, "quest", 3, true);
    assert!(read(&mut w, QUEST, 0) && read(&mut w, QUEST, 3) && read(&mut w, "quest", 0));
    let before = w.plots.write_to_save();
    let journal = w.journal.in_progress.clone();
    set(&mut w, &QUEST.to_ascii_lowercase(), 2, true);
    set(&mut w, "QUEST", 2, true);
    set(&mut w, "nothing", 2, true);
    set(&mut w, QUEST, 4, true);
    assert_eq!(w.plots.write_to_save(), before);
    assert_eq!(w.journal.in_progress, journal);
    assert!(
        !read(&mut w, &QUEST.to_ascii_lowercase(), 0),
        "a GUID in another case finds no plot"
    );
    w.plots.load(&[("SAVED".to_owned(), [1, 0, 0, 0])]);
    assert!(read(&mut w, "SAVED", 0), "a plot known only from a save reads its bit");
    set(&mut w, "SAVED", 1, true);
    assert!(!read(&mut w, "SAVED", 1), "and is never set");
}

/// Property 2 (0x0075FA03, 0x0075FA72, 0x0075FBA0; `SetPartyPlotFlag` 0x0065FBC9): the plot script hears a stored flag's set
/// with EVENT_TYPE_SET_PLOT (27), the old value in int 3, only when the caller asks for it, before the bit is stored, and
/// cannot stop the store.
#[test]
fn the_plot_script_hears_a_stored_set_first_only_when_asked() {
    let (mut w, mut scripts) = game();
    let mut f = functions(&mut w, &mut scripts);
    f.set_plot_flag(QUEST, 3, true, OBJECT_INVALID, true);
    // type, flag, new, old, defined, entry type, GUID, owner.
    assert_eq!(f.game.printed()[..7], ["27", "3", "1", "0", "0", "1", QUEST]);
    assert!(
        f.game.world.plots.stored_flag(QUEST, 3),
        "the script answered FALSE; the flag is stored all the same"
    );
    f.game.take_printed();
    f.set_plot_flag(QUEST, 3, false, OBJECT_INVALID, false);
    assert!(
        f.game.printed().is_empty(),
        "no script without the caller's asking: {:?}",
        f.game.take_printed()
    );
    assert!(!f.game.world.plots.stored_flag(QUEST, 3));
    f.set_plot_flag(QUEST, 3, true, OBJECT_INVALID, true);
    f.set_plot_flag(QUEST, 3, false, OBJECT_INVALID, true);
    assert_eq!(f.game.printed()[3], "0", "the old value of the first set");
    assert_eq!(
        f.game.printed()[8 + 3],
        "1",
        "the old value of the second, as it was before the store"
    );
}

/// Property 3 (0x0075EB5A, 0x0075EBE2, 0x0075F9C1, `RunPlotScript` 0x0075BFD9): a defined flag (128 and up) is the plot
/// script's answer, the script run whatever the caller asked, int 4 = 1 and int 3 = 0; a script that returns nothing
/// answers TRUE, a plot with no script FALSE; a set keeps nothing. A stored flag is read after its script runs (0x0075ECF8,
/// 0x0075ED3D).
#[test]
fn a_defined_flag_is_the_scripts_answer_and_is_never_kept() {
    let (mut w, mut scripts) = game();
    let before = w.plots.write_to_save();
    let mut f = functions(&mut w, &mut scripts);
    assert!(f.plot_flag(QUEST, 256, OBJECT_INVALID, false));
    assert_eq!(f.game.printed()[..5], ["28", "256", "0", "0", "1"]);
    f.game.take_printed();
    f.set_plot_flag(QUEST, 256, true, OBJECT_INVALID, false);
    assert_eq!(f.game.printed()[..5], ["27", "256", "1", "0", "1"]);
    assert!(
        f.plot_flag(SILENT, 256, OBJECT_INVALID, false),
        "nothing returned is TRUE"
    );
    assert!(!f.plot_flag(PLAIN, 200, OBJECT_INVALID, true), "no script is FALSE");
    assert_eq!(f.game.world.plots.write_to_save(), before);
    // A stored flag's GET script that sets the flag makes the read answer TRUE: the bit is read after the script.
    let silent = f.game.world.plots.plot(SILENT).cloned().unwrap();
    let setter = PlotData {
        script: "setter_script".into(),
        ..(*silent).clone()
    };
    f.game.world.plots.load_plot_resources([PlotFile {
        resource: "silent.plo".into(),
        plot: Arc::new(setter),
    }]);
    assert!(f.plot_flag(SILENT, 7, OBJECT_INVALID, true));
}

/// Property 4 (0x0075FBA9, 0x0075FC78): a flag set TRUE that was already TRUE files, alerts, completes and unlocks nothing
/// again; its destinations are added again. A flag set FALSE does nothing but the script and the store.
#[test]
fn a_flag_already_true_tells_the_player_nothing_again() {
    let (mut w, _) = game();
    set(&mut w, QUEST, 0, true);
    assert_eq!(w.interface.quest_banners.len(), 1);
    let journal = (w.journal.in_progress.clone(), w.journal.completed.clone());
    w.journal.in_progress[0].updated = false;
    set(&mut w, QUEST, 0, true);
    assert_eq!(w.interface.quest_banners.len(), 1);
    assert!(w.interface.quest_notices.is_empty());
    assert!(!w.journal.in_progress[0].updated);
    set(&mut w, QUEST, 5, true);
    set(&mut w, QUEST, 5, true);
    assert_eq!(w.journal.destinations, [("door".to_owned(), vec![QUEST.to_owned(); 2])]);
    set(&mut w, QUEST, 1, false);
    assert_eq!(
        w.journal.completed, journal.1,
        "an ending flag set FALSE completes nothing"
    );
    assert!(queued(&w, PLOT_COMPLETED).is_empty());
}

/// Property 5 (0x0075FF85, 0x0075FFD2, `UpdateEntry` 0x006F5040, `AddEntry` 0x006F1CF0): a quest's first flag with text
/// lists it at the end of the quests in progress, updated, and the active quest if there was none; a later flag with text
/// replaces its text; a part whose quest is not listed waits unseen and is listed right after its quest; a quest under a
/// heading is filed under it, the heading numbered; a flag with no text lists nothing.
#[test]
fn a_quests_first_flag_with_text_files_it() {
    let (mut w, _) = game();
    set(&mut w, QUEST, 2, true);
    assert!(w.journal.in_progress.is_empty(), "no text, no entry");
    set(&mut w, PART, 0, true);
    assert!(w.journal.in_progress.is_empty());
    assert_eq!(resrefs(&w.journal.orphans), ["part"]);
    set(&mut w, QUEST, 0, true);
    assert_eq!(resrefs(&w.journal.in_progress), ["quest", "part"]);
    assert!(w.journal.orphans.is_empty());
    assert!(w.journal.in_progress.iter().all(|e| e.updated));
    assert_eq!(w.journal.active_quest, "quest");
    assert_eq!(w.journal.in_progress[0].text, Some(100));
    set(&mut w, QUEST, 3, true);
    assert_eq!(w.journal.in_progress[0].text, Some(103));
    set(&mut w, GROUPED, 0, true);
    let grouped = &w.journal.in_progress[2];
    assert_eq!((grouped.group.as_str(), grouped.parent.as_str()), ("heading", ""));
    assert_eq!(
        w.journal
            .groups
            .iter()
            .find(|g| g.resref == "heading")
            .unwrap()
            .priority,
        0
    );
    assert_eq!(w.journal.active_quest, "quest", "the first quest stays the active one");
}

/// Property 6 (`CompletePlot` 0x006F5380, 0x006F541B, 0x006F5652, 0x006F56FB..0x006F5726): an ending flag of a part marks it
/// and sends nothing; an ending flag of a quest with no parent moves it and every part under it, in their order, to the
/// completed quests with Updated cleared, clears the active quest that was it, and queues EVENT_TYPE_PLOT_COMPLETED to the
/// module with no delay, the quest's name as string 0.
#[test]
fn an_ending_flag_completes_a_quest_with_its_parts() {
    let (mut w, _) = game();
    set(&mut w, QUEST, 0, true);
    set(&mut w, PART, 0, true);
    set(&mut w, PART, 1, true);
    assert_eq!(resrefs(&w.journal.in_progress), ["quest", "part"]);
    assert!(w.journal.in_progress[1].completed);
    assert!(queued(&w, PLOT_COMPLETED).is_empty());
    let now = w.now;
    set(&mut w, QUEST, 1, true);
    assert!(w.journal.in_progress.is_empty());
    assert_eq!(resrefs(&w.journal.completed), ["quest", "part"]);
    assert!(w.journal.completed.iter().all(|e| !e.updated));
    assert!(w.journal.active_quest.is_empty());
    let events = queued(&w, PLOT_COMPLETED);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].strings, ["text 10"]);
    assert_eq!((events[0].creator, events[0].target), (w.module(), w.module()));
    assert!(
        w.queue
            .iter()
            .any(|q| q.1.event.kind == PLOT_COMPLETED && q.1.at == now)
    );
}

/// Property 7 (`UpdateCodexEntry` 0x006F42D0, 0x007601AB..0x007601C5): a codex plot's flag with text unlocks its article
/// with that text at the flag's number, unread, and queues event 100 to the module, int 0 = 1 on the first unlock and 0
/// after; a tutorial plot's first flag sets every following flag it lists, the ShowTutorials option on or off.
#[test]
fn a_codex_flag_unlocks_its_article_and_a_tutorial_flag_sets_the_rest() {
    let (mut w, _) = game();
    let article = |w: &World| w.journal.codex.groups[0].entries[0].clone();
    assert!(article(&w).locked);
    set(&mut w, CODEX, 1, true);
    set(&mut w, CODEX, 0, true);
    let unlocked = article(&w);
    assert!(!unlocked.locked && unlocked.updated);
    assert_eq!(unlocked.descriptions[..2], [400, 401]);
    let events = queued(&w, CODEX_UPDATED_EVENT);
    let firsts: Vec<i32> = events.iter().map(|e| e.ints[0]).collect();
    assert_eq!(firsts, [1, 0]);
    assert_eq!(events[0].strings, ["codex_art"]);
    w.interface.tutorials.show = false;
    set(&mut w, TUTORIAL, 0, true);
    assert!((0..=2).all(|flag| w.plots.stored_flag(TUTORIAL, flag)));
    assert!(w.interface.tutorials.entries.is_empty());
}

/// Property 8 (0x0075FAB2, `AddPlotDestination` 0x006F6130, 0x006F58E0): a stored flag set TRUE whose assist entry advances
/// the plot points the map at the tag with the plot's GUID as its file spells it; one that does not takes the plot off it,
/// and a tag no plot points at leaves the map.
#[test]
fn an_assist_tag_points_the_map_at_the_plot() {
    let (mut w, _) = game();
    set(&mut w, QUEST, 5, true);
    assert_eq!(w.journal.destinations, [("door".to_owned(), vec![QUEST.to_owned()])]);
    set(&mut w, QUEST, 6, true);
    assert!(w.journal.destinations.is_empty());
}

/// Property 9 (`LoadPlotResources` 0x0075DB80, `WriteToSave` 0x0075CE00, `Load` 0x0075E300, 0x0075E78F): a save lists every
/// plot of the files, touched or not, and every GUID a loaded save brought that no file defines, each with its four words;
/// a load leaves a plot the save lacks at its file's words and unlocks the codex from the stored flags alone, text or not,
/// with no alert and no event, unread exactly where the save names the article.
#[test]
fn a_save_keeps_every_plot_and_a_load_unlocks_the_codex_from_the_flags() {
    let (mut w, mut scripts) = game();
    let listed: BTreeSet<String> = w.plots.write_to_save().into_iter().map(|(guid, _)| guid).collect();
    let files: BTreeSet<String> = plots().into_iter().map(|p| p.guid).collect();
    assert_eq!(listed, files);
    let mut f = functions(&mut w, &mut scripts);
    f.load_plots_from_save(
        &[
            (CODEX.to_owned(), [1 << 3, 0, 0, 0]),
            ("FROM_AN_ADD_IN".to_owned(), [7, 0, 0, 0]),
        ],
        &[],
    );
    let article = f.game.world.journal.codex.groups[0].entries[0].clone();
    assert!(!article.locked, "a flag with no text unlocks on a load");
    assert!(!article.updated);
    assert!(f.game.world.journal.codex.pending.is_empty());
    assert!(queued(f.game.world, CODEX_UPDATED_EVENT).is_empty());
    let saved: HashMap<String, [u32; 4]> = f.game.world.plots.write_to_save().into_iter().collect();
    assert_eq!(saved["FROM_AN_ADD_IN"], [7, 0, 0, 0]);
    assert_eq!(
        saved[PLAIN],
        [1, 0, 0, 0],
        "a plot the save lacks keeps its file's words"
    );
    f.load_plots_from_save(&[(CODEX.to_owned(), [1, 0, 0, 0])], &["codex_art".to_owned()]);
    assert!(f.game.world.journal.codex.groups[0].entries[0].updated);
}

/// Property 10 (`Journal::ReadFromSave` 0x006F7290 with `CompletePlot` 0x006F541B): a save whose completed quests hold a
/// part that moved with its quest loads with that part back among the quests in progress, Completed and Updated set.
#[test]
#[ignore = "pinned once the running game has shown it (plots page, property 10): it reads as a bug of the game"]
fn a_completed_part_is_back_in_progress_after_a_load() {
    let (mut w, mut scripts) = game();
    set(&mut w, QUEST, 0, true);
    set(&mut w, PART, 0, true);
    set(&mut w, QUEST, 1, true);
    let journal = crate::world::plots::saves::SavedJournal {
        completed: w.journal.completed.clone(),
        active_quest: String::new(),
        story_text: u32::MAX,
        ..Default::default()
    };
    let mut f = functions(&mut w, &mut scripts);
    f.read_journal_from_save(journal);
    assert_eq!(resrefs(&f.game.world.journal.completed), ["quest"]);
    assert_eq!(resrefs(&f.game.world.journal.in_progress), ["part"]);
    assert!(f.game.world.journal.in_progress[0].completed && f.game.world.journal.in_progress[0].updated);
}
