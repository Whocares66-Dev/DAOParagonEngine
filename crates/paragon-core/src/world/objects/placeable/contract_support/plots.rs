//! Plot tables, scripts, flags, and world setup for the plot contracts.

use super::scripting::functions;
use crate::scripting::commands::Functions;
use crate::scripting::events::Scripts;
use crate::scripting::machine::{Op, Pair, Script};
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::World;
use crate::world::game::Data;
use crate::world::plots::flags::plot_flag;
use crate::world::plots::flags::set_plot_flag;
use crate::world::plots::plot::{PLOT_TYPES, PlotData, PlotFile, PlotFlagData};
use crate::world::plots::saves::load_plot_resources;
use std::collections::HashMap;
use std::sync::Arc;

pub(crate) const QUEST: &str = "0A0A0A0A0A0A0A0A0A0A0A0A0A0A0A0A";
pub(crate) const PART: &str = "0B0B0B0B0B0B0B0B0B0B0B0B0B0B0B0B";
pub(crate) const GROUPED: &str = "0C0C0C0C0C0C0C0C0C0C0C0C0C0C0C0C";
pub(crate) const HEADING: &str = "0D0D0D0D0D0D0D0D0D0D0D0D0D0D0D0D";
pub(crate) const CODEX: &str = "0E0E0E0E0E0E0E0E0E0E0E0E0E0E0E0E";
pub(crate) const TUTORIAL: &str = "0F0F0F0F0F0F0F0F0F0F0F0F0F0F0F0F";
pub(crate) const PLAIN: &str = "1A1A1A1A1A1A1A1A1A1A1A1A1A1A1A1A";
pub(crate) const SILENT: &str = "1B1B1B1B1B1B1B1B1B1B1B1B1B1B1B1B";

/// The talk table's id whose text is empty: a flag of it files nothing.
pub(crate) const NO_TEXT: u32 = 999;
/// The plot types of the game below.
pub(crate) const CODEX_TYPE: i32 = 4;
pub(crate) const TUTORIAL_TYPE: i32 = 13;

/// The install: the talk table and `plottypes` (17 rows, ids their indexes; IsCodex on 4, IsTutorial on 13).
pub(crate) struct Install;

impl Data for Install {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        match (table, column) {
            (PLOT_TYPES, "IsCodex") => Some((row == CODEX_TYPE).into()),
            (PLOT_TYPES, "IsTutorial") => Some((row == TUTORIAL_TYPE).into()),
            (PLOT_TYPES, "GUILabel") => Some(7000 + row),
            _ => None,
        }
    }
    fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
        use crate::world::codex::CODEX_GROUP_TABLE;
        (table == CODEX_GROUP_TABLE).then_some(17)
    }
    fn m2da_row_id(&self, table: i32, index: i32, _: &str) -> Option<i32> {
        use crate::world::codex::CODEX_GROUP_TABLE;
        (table == CODEX_GROUP_TABLE).then_some(index)
    }
    fn m2da_int_hashed(&self, table: i32, column: i32, row: i32) -> Option<i32> {
        use crate::world::codex::{CODEX_GROUP_NAME_COLUMN, CODEX_GROUP_SET_COLUMN, CODEX_GROUP_TABLE};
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

/// The game's scripts by name.
pub(crate) struct Table(pub(crate) HashMap<String, Arc<Script>>);

impl Scripts for Table {
    fn load(&mut self, name: &str) -> Option<Arc<Script>> {
        self.0.get(name).cloned()
    }
}

pub(crate) fn int(i: i32) -> Op {
    Op::Const(Value::Int(i))
}

pub(crate) fn action(command: u16, args: u8) -> Op {
    Op::Action { command, args }
}

/// `plot_script`: prints the event's type, ints 1 to 5, string 0 and object 0; answers int 1 == 256.
pub(crate) fn plot_script() -> Script {
    use crate::scripting::commands::names::{
        GET_CURRENT_EVENT, GET_EVENT_INTEGER, GET_EVENT_OBJECT, GET_EVENT_STRING, GET_EVENT_TYPE, INT_TO_STRING,
        OBJECT_TO_STRING, PRINT_STRING,
    };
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
pub(crate) fn setter_script() -> Script {
    use crate::scripting::commands::names::SET_PARTY_PLOT_FLAG;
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

/// Flag `id` with the journal text `journal`.
pub(crate) fn flag(id: i32, journal: u32) -> PlotFlagData {
    PlotFlagData {
        id,
        name: format!("FLAG_{id}"),
        journal,
        ..Default::default()
    }
}

/// Flag `id`, ending its plot, with the journal text `journal`.
pub(crate) fn ending(id: i32, journal: u32) -> PlotFlagData {
    PlotFlagData {
        ends_plot: true,
        ..flag(id, journal)
    }
}

/// Flag `id` whose assist list names `tag`, advancing the plot or not.
pub(crate) fn assist(id: i32, tag: &str, advances: bool) -> PlotFlagData {
    PlotFlagData {
        assists: vec![(tag.into(), advances)],
        ..flag(id, NO_TEXT)
    }
}

/// A plot's fields as the area's plots give them.
pub(crate) struct PlotOf<'a> {
    pub(crate) guid: &'a str,
    pub(crate) resref: &'a str,
    /// The string id of its name.
    pub(crate) name: u32,
    pub(crate) entry_type: i32,
    pub(crate) parent: &'a str,
    pub(crate) script: &'a str,
}

/// A plot of these fields and flags.
pub(crate) fn plot(of: PlotOf<'_>, flags: Vec<PlotFlagData>) -> PlotData {
    PlotData {
        guid: of.guid.into(),
        resref: of.resref.into(),
        name: of.name,
        script: of.script.into(),
        entry_type: of.entry_type,
        parent: of.parent.into(),
        flags,
        ..Default::default()
    }
}

/// A plot of type 1 with no parent and no script.
pub(crate) fn quest_plot(guid: &str, resref: &str, name: u32, flags: Vec<PlotFlagData>) -> PlotData {
    let of = PlotOf {
        guid,
        resref,
        name,
        entry_type: 1,
        parent: "",
        script: "",
    };
    plot(of, flags)
}

/// The game's plots, each named by its own string id:
/// - "quest" (type 1, priority 0, name 10): 0 text 100; 1 ends, text 101; 2 no text; 3 text 103; 5 points at "door"; 6
///   stops pointing at it; 256 defined. Its script `plot_script`.
/// - "part" (type 1, parent "quest"): 0 text 200; 1 ends, text 201.
/// - "grouped" (type 1, under the heading "heading"): 0 text 300.  "heading": type 14.
/// - "codex_art" (codex type, priority 0): 0 text 400; 1 text 401; 3 no text.
/// - "tutorial" (tutorial type): 0, 1, 2.
/// - "plain" (type 1, no script): 200 defined, 0 text 600, its file setting flag 0.
/// - "silent" (type 1, `silent_script`, which returns nothing): 7 no text, 256 defined.
pub(crate) fn plots() -> Vec<PlotData> {
    let under = |guid, resref, name, entry_type, parent, script| PlotOf {
        guid,
        resref,
        name,
        entry_type,
        parent,
        script,
    };
    let quest = vec![
        flag(0, 100),
        ending(1, 101),
        flag(2, NO_TEXT),
        flag(3, 103),
        assist(5, "door", true),
        assist(6, "door", false),
        flag(256, NO_TEXT),
    ];
    vec![
        plot(under(QUEST, "quest", 10, 1, "", "plot_script"), quest),
        plot(
            under(PART, "part", 20, 1, "quest", ""),
            vec![flag(0, 200), ending(1, 201)],
        ),
        plot(under(GROUPED, "grouped", 30, 1, "heading", ""), vec![flag(0, 300)]),
        plot(under(HEADING, "heading", 31, 14, "", ""), Vec::new()),
        plot(
            under(CODEX, "codex_art", 40, CODEX_TYPE, "", ""),
            vec![flag(0, 400), flag(1, 401), flag(3, NO_TEXT)],
        ),
        plot(
            under(TUTORIAL, "tutorial", 50, TUTORIAL_TYPE, "", ""),
            vec![flag(0, 500), flag(1, 501), flag(2, 502)],
        ),
        PlotData {
            stored: [1, 0, 0, 0],
            ..quest_plot(PLAIN, "plain", 60, vec![flag(0, 600), flag(200, NO_TEXT)])
        },
        plot(
            under(SILENT, "silent", 70, 1, "", "silent_script"),
            vec![flag(7, NO_TEXT), flag(256, NO_TEXT)],
        ),
    ]
}

/// A new game: [`plots`] entered as the install's files are (`load_plot_resources`), and the scripts.
pub(crate) fn game() -> (World, Table) {
    let mut world = World::default();
    load_plot_resources(
        &mut plot_game(&mut world, None).game,
        plots().into_iter().map(|plot| PlotFile {
            resource: format!("{}.plo", plot.resref),
            plot: Arc::new(plot),
        }),
    );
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

/// A call into the game with [`Install`]'s tables and, where given, the scripts.
pub(crate) fn plot_game<'a>(world: &'a mut World, scripts: Option<&'a mut Table>) -> Functions<'a> {
    functions(world, &Install, scripts.map(|s| s as &mut dyn Scripts))
}

/// SetPlotFlag(key, flag, value) as a rule with no script asked and no owner.
pub(crate) fn set(world: &mut World, key: &str, flag: i32, value: bool) {
    let mut none = Table(HashMap::new());
    set_plot_flag(
        &mut plot_game(world, Some(&mut none)).game,
        key,
        flag,
        value,
        OBJECT_INVALID,
        false,
    );
}

/// GetPlotFlag(key, flag) as a rule with no script asked and no owner.
pub(crate) fn read(world: &mut World, key: &str, flag: i32) -> bool {
    let mut none = Table(HashMap::new());
    plot_flag(
        &mut plot_game(world, Some(&mut none)).game,
        key,
        flag,
        OBJECT_INVALID,
        false,
    )
}

/// A world whose plot manager holds `plots`, entered as a new game enters the install's files (no codex sections).
pub(crate) fn plot_world(plots: impl IntoIterator<Item = PlotData>) -> World {
    let mut w = World::default();
    crate::test_support::enter_plots(&mut w, plots);
    w
}

/// SetPlotFlag(key, flag, value) as a rule with the tables `data`, no scripts, no script asked and no owner.
pub(crate) fn set_by(w: &mut World, data: &dyn Data, key: &str, flag: i32, value: bool) {
    set_plot_flag(
        &mut functions(w, data, None).game,
        key,
        flag,
        value,
        OBJECT_INVALID,
        false,
    );
}

/// GetPlotFlag(key, flag) as a rule with the tables `data`, no scripts, no script asked and no owner.
pub(crate) fn read_by(w: &mut World, data: &dyn Data, key: &str, flag: i32) -> bool {
    plot_flag(&mut functions(w, data, None).game, key, flag, OBJECT_INVALID, false)
}

/// Flag `id` of no journal text, named `F<id>`.
pub(crate) fn bare_flag(id: i32) -> PlotFlagData {
    PlotFlagData {
        id,
        name: format!("F{id}"),
        journal: u32::MAX,
        ..Default::default()
    }
}

/// The GUID of the plot the plot manager finds by `key`.
pub(crate) fn found(w: &World, key: &str) -> Option<String> {
    w.plots().manager.find(key).map(|e| e.guid().to_owned())
}

/// The four words of stored flags the plot manager holds for the plot found by `key`.
pub(crate) fn flag_words(w: &World, key: &str) -> Option<[u32; 4]> {
    w.plots().manager.find(key).map(|e| e.flags().0)
}
