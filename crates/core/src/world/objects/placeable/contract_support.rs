//! The placeables-and-plots area's one helper file: the set-up, the calls and the reads its requirements share (the
//! placeable's, the door's, the trap's, the plot manager's and the journal's), a section a subject. A requirement's file
//! adds nothing of its own here but through the area's keeper.
//!
//! One way to reach the game: [`functions`] gives a call into the game over a world with the game's data and scripts;
//! [`run_command`] runs a script command in such a call as a script's ACTION runs it; a rule is a method called on the
//! [`Functions`] [`functions`] gives. The sections' shorthands ([`doors`], [`call`], [`plot_game`]) are those two with
//! the section's install.

pub(crate) use super::Look;
pub(crate) use crate::scripting::commands::Functions;
pub(crate) use crate::scripting::events::{EventData, Scripts};
pub(crate) use crate::scripting::machine::{Machine, Op, Pair, Script};
pub(crate) use crate::scripting::value::{OBJECT_INVALID, Value};
pub(crate) use crate::world::World;
pub(crate) use crate::world::game::{Data, PlaceableTransition};
pub(crate) use crate::world::state::object::ObjectType;
pub(crate) use std::collections::HashMap;
pub(crate) use std::sync::Arc;

// The one way into the game.

/// A call into the game over `w`, with the game's data `data` and, where given, its scripts.
pub(crate) fn functions<'a>(
    w: &'a mut World,
    data: &'a dyn Data,
    scripts: Option<&'a mut dyn Scripts>,
) -> Functions<'a> {
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = Some(data);
    f.game.scripts = scripts;
    f
}

/// Script command `command` run by `caller` with `args` (the first on top) in the call `f`, as a script's ACTION runs it;
/// what it left on the stack.
pub(crate) fn run_command(f: &mut Functions<'_>, caller: u32, command: u16, args: &[Value]) -> Vec<Value> {
    let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
    ops.push(Op::Action {
        command,
        args: args.len() as u8,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("contract", ops));
    let mut machine = Machine::default();
    machine.caller = caller;
    machine.run(&script, f).unwrap();
    machine.stack().to_vec()
}

/// The events due to anyone, taken, of `kind`, in the order queued.
pub(crate) fn events(w: &mut World, kind: i32) -> Vec<EventData> {
    w.take_due_for_test()
        .into_iter()
        .map(|(_, e)| e)
        .filter(|e| e.kind == kind)
        .collect()
}

/// The events of `kind` queued and not yet due or taken, in the order queued.
pub(crate) fn queued(w: &World, kind: i32) -> Vec<EventData> {
    w.queue
        .iter()
        .filter(|q| q.1.event.kind == kind)
        .map(|q| q.1.event.clone())
        .collect()
}

// The placeables: a locked door's state table, a door and a chest of it, a user beside them, the walk grid under them.

/// The game's placeable_interactions rows the tables below use.
pub(crate) const OPEN: i32 = 1;
pub(crate) const CLOSE: i32 = 2;
pub(crate) const UNLOCK: i32 = 3;
pub(crate) const DESTROY: i32 = 4;

/// A door's states, as a locked door's table has them: locked (offers Unlock), closed (Open), open (Close, the sight
/// clear), and a state that offers nothing (destroyed).
pub(crate) const LOCKED: i32 = 0;
pub(crate) const CLOSED: i32 = 1;
pub(crate) const OPENED: i32 = 2;
pub(crate) const DESTROYED: i32 = 3;
/// The open state the variation of Open leads to (a door swung the other way).
pub(crate) const OPENED_AWAY: i32 = 4;
pub(crate) const STATES: i32 = 5;

/// The appearances of the tables: a door; a chest (not a door) with the same states; a door whose type is removed when
/// dead.
pub(crate) const DOOR: i32 = 1;
pub(crate) const CHEST: i32 = 2;
pub(crate) const REMOVED_DOOR: i32 = 3;

/// The game's events, script.ldf's numbers.
pub(crate) const EVENT_USE: i32 = 14;
pub(crate) const EVENT_TRAP_TRIGGERED: i32 = 16;

/// The install's tables for these placeables: placeable_types' BaseType and RemoveWhenDead, the state table above (Unlock
/// leads to closed, Open to opened or, with the variation, opened away, Close to closed; Destroy offered by the closed
/// state as its second action), the transitions (closed to opened does not loop, opened to closed loops, the rest none).
pub(crate) struct Doors;

/// [`Doors`]' one value.
pub(crate) const DOORS: Doors = Doors;

impl Data for Doors {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        match (table, column) {
            (93, "BaseType") => Some(i32::from(row == DOOR || row == REMOVED_DOOR)),
            (93, "RemoveWhenDead") => Some(i32::from(row == REMOVED_DOOR)),
            _ => None,
        }
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, table: i32, column: &str, _: i32, _: &str) -> Option<String> {
        // Every animation row is named, so the type's tree decides whether a clip loops (`AnimBase::IsAnimationLooping`
        // 0x00A5E966).
        (table == 0 && column == "AnimName").then(|| "clip".to_owned())
    }
    fn placeable_state(&self, appearance: i32, state: i32) -> Option<[i32; 7]> {
        if ![DOOR, CHEST, REMOVED_DOOR].contains(&appearance) {
            return None;
        }
        Some(match state {
            LOCKED => [UNLOCK, CLOSED, CLOSED, 0, 0, 0, 1],
            CLOSED => [OPEN, OPENED, OPENED_AWAY, DESTROY, DESTROYED, DESTROYED, 1],
            OPENED | OPENED_AWAY => [CLOSE, CLOSED, CLOSED, 0, 0, 0, 0],
            DESTROYED => [0, 0, 0, 0, 0, 0, 0],
            _ => return None,
        })
    }
    fn placeable_state_count(&self, appearance: i32) -> Option<i32> {
        self.placeable_state(appearance, 0).map(|_| STATES)
    }
    fn placeable_transition(&self, appearance: i32, from: i32, to: i32) -> Option<PlaceableTransition> {
        self.placeable_state_count(appearance)?;
        let loops = match (from, to) {
            (CLOSED, OPENED) => false,
            (OPENED, CLOSED) => true,
            _ => return None,
        };
        Some(PlaceableTransition {
            animation: 1,
            tree_loops: Some(Some(loops)),
        })
    }
}

/// A placeable of `appearance` in `state` in an area, active and alive.
pub(crate) fn placeable(w: &mut World, area: u32, appearance: i32, state: i32) -> u32 {
    let p = w.add(ObjectType::Placeable, "p", "p", area, crate::math::Vec3::ZERO);
    let o = w.get_mut(p).unwrap();
    o.appearance = appearance;
    o.state.insert("health", 1);
    o.placeable.as_mut().unwrap().load(state);
    p
}

/// A world with an area, a placeable of `appearance` in `state` in it and a living creature a metre along +y of it:
/// (world, placeable, user).
pub(crate) fn stage(appearance: i32, state: i32) -> (World, u32, u32) {
    let (mut w, area) = crate::test_support::world();
    let p = placeable(&mut w, area, appearance, state);
    let user = w.add(
        ObjectType::Creature,
        "user",
        "user",
        area,
        crate::math::Vec3::new(0.0, 1.0, 0.0),
    );
    w.set_dead_for_test(user, false);
    (w, p, user)
}

/// A call into the game with [`Doors`]' tables and no scripts.
pub(crate) fn doors(w: &mut World) -> Functions<'_> {
    functions(w, &DOORS, None)
}

/// Script command `command` run with [`Doors`]' tables by no caller; what it left on the stack.
pub(crate) fn call(w: &mut World, command: u16, args: &[Value]) -> Vec<Value> {
    run_command(&mut doors(w), OBJECT_INVALID, command, args)
}

/// What GetPlaceableState answers of `p`.
pub(crate) fn state(w: &mut World, p: u32) -> Value {
    use crate::scripting::commands::names::GET_PLACEABLE_STATE;
    call(w, GET_PLACEABLE_STATE, &[Value::Object(p)]).pop().unwrap()
}

/// What GetPlaceableAction answers of `p`.
pub(crate) fn action_in_use(w: &mut World, p: u32) -> Value {
    use crate::scripting::commands::names::GET_PLACEABLE_ACTION;
    call(w, GET_PLACEABLE_ACTION, &[Value::Object(p)]).pop().unwrap()
}

/// SetPlaceableState(p, s).
pub(crate) fn set_state(w: &mut World, p: u32, s: i32) {
    use crate::scripting::commands::names::SET_PLACEABLE_STATE;
    call(w, SET_PLACEABLE_STATE, &[Value::Object(p), Value::Int(s)]);
}

/// SetPlaceableActionResult(p, action, success, variation).
pub(crate) fn action_result(w: &mut World, p: u32, action: i32, success: bool, variation: bool) {
    use crate::scripting::commands::names::SET_PLACEABLE_ACTION_RESULT;
    let args = [
        Value::Object(p),
        Value::Int(action),
        Value::Int(i32::from(success)),
        Value::Int(i32::from(variation)),
    ];
    call(w, SET_PLACEABLE_ACTION_RESULT, &args);
}

/// What the model of `p` was last asked to show.
pub(crate) fn look(w: &World, p: u32) -> Option<Look> {
    w.get(p)
        .unwrap()
        .placeable
        .as_ref()
        .unwrap()
        .look()
        .map(|(_, look)| look)
}

/// Whether `p` is interactive (the byte at `CCObject` +0x25C; 1 when never written).
pub(crate) fn interactive(w: &World, p: u32) -> bool {
    w.get(p).unwrap().state.get("interactive").copied().unwrap_or(1) != 0
}

/// The kinds the tables' patches write: a shut state's (locked, closed) and an open one's.
pub(crate) const SHUT_KIND: u8 = 7;
pub(crate) const OPEN_KIND: u8 = 1;

/// The stage's area given an open walk grid, its placeables' patches by state: shut for locked and closed, open for the
/// rest; the placeable activated on it. The kind and the counter of the cell under the placeable are read with
/// [`under`].
pub(crate) fn on_grid(w: &mut World, p: u32, door: bool, removed_when_dead: bool) {
    use crate::ai::pathfinding::placeable_patch::WalkPatch;
    let one = |kind: u8| WalkPatch {
        columns: 1,
        rows: 1,
        cell: 0.5,
        base: crate::math::Vec2::ZERO,
        padding: 0.25,
        cells: vec![kind],
    };
    let types = crate::world::objects::walk_patch::test_types::OneType {
        patches: vec![
            one(SHUT_KIND),
            one(SHUT_KIND),
            one(OPEN_KIND),
            one(OPEN_KIND),
            one(OPEN_KIND),
        ],
        door,
        removed_when_dead,
    };
    let area = w.get(p).unwrap().area;
    let grid = crate::ai::pathfinding::grid::WalkGrid::test_grid(vec![0u8; 100], 10);
    w.set_walk_grid(area, grid, Arc::new(types));
    w.set_active(p, true);
}

/// The kind and the placeable counter of the walk grid's cell under the placeable.
pub(crate) fn under(w: &World, p: u32) -> (u8, u8) {
    let o = w.get(p).unwrap();
    let g = w.walk_grid_of(p).unwrap();
    let (r, c) = g.point_cell(o.position.xy() + crate::math::Vec2::new(0.25, 0.25));
    (g.kind(r, c), g.placeable_count(r, c))
}

// The plots: the install's plot types and talk table, the game's plots entered as a new game enters them, two plot
// scripts that print what they hear.

pub(crate) use crate::world::plots::plot::{PLOT_TYPES, PlotData, PlotFile, PlotFlagData};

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
/// - "quest" (type 1, priority 0, name 10): 0 text 100; 1 ends, text 101; 2 no text; 3 text 103; 5 points at "door"; 6 stops
///   pointing at it; 256 defined. Its script `plot_script`.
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

/// A new game: [`plots`] entered as the install's files are (`Functions::load_plot_resources`), and the scripts.
pub(crate) fn game() -> (World, Table) {
    let mut world = World::default();
    plot_game(&mut world, None).load_plot_resources(plots().into_iter().map(|plot| PlotFile {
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

/// A call into the game with [`Install`]'s tables and, where given, the scripts.
pub(crate) fn plot_game<'a>(world: &'a mut World, scripts: Option<&'a mut Table>) -> Functions<'a> {
    functions(world, &Install, scripts.map(|s| s as &mut dyn Scripts))
}

/// SetPlotFlag(key, flag, value) as a rule with no script asked and no owner.
pub(crate) fn set(world: &mut World, key: &str, flag: i32, value: bool) {
    let mut none = Table(HashMap::new());
    plot_game(world, Some(&mut none)).set_plot_flag(key, flag, value, OBJECT_INVALID, false);
}

/// GetPlotFlag(key, flag) as a rule with no script asked and no owner.
pub(crate) fn read(world: &mut World, key: &str, flag: i32) -> bool {
    let mut none = Table(HashMap::new());
    plot_game(world, Some(&mut none)).plot_flag(key, flag, OBJECT_INVALID, false)
}

/// The resrefs of a journal list, in its order.
pub(crate) fn resrefs(list: &[crate::world::plots::journal::JournalEntry]) -> Vec<&str> {
    list.iter().map(|e| e.resref.as_str()).collect()
}
