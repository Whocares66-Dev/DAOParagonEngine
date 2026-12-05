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

/// A script that pushes `args` (the first on top), calls `command` on them and returns.
fn command_script(command: u16, args: &[Value]) -> Arc<Script> {
    let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
    ops.push(Op::Action {
        command,
        args: args.len() as u8,
    });
    ops.push(Op::Retn);
    Arc::new(Script::assemble("contract", ops))
}

/// Script command `command` run by `caller` with `args` (the first on top) in the call `f`, as a script's ACTION runs it;
/// what it left on the stack.
pub(crate) fn run_command(f: &mut Functions<'_>, caller: u32, command: u16, args: &[Value]) -> Vec<Value> {
    let mut machine = Machine::default();
    machine.caller = caller;
    machine.run(&command_script(command, args), f).unwrap();
    machine.stack().to_vec()
}

/// Whether script command `command` run by `caller` with `args` in the call `f` fails the script.
pub(crate) fn command_fails(f: &mut Functions<'_>, caller: u32, command: u16, args: &[Value]) -> bool {
    let mut machine = Machine::default();
    machine.caller = caller;
    machine.run(&command_script(command, args), f).is_err()
}

/// Script command `command` run by `caller` with `args`, with the tables `data` where given (none loaded otherwise) and
/// no scripts; what it left on the stack.
pub(crate) fn call_with(
    w: &mut World,
    data: Option<&dyn Data>,
    caller: u32,
    command: u16,
    args: &[Value],
) -> Vec<Value> {
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = data;
    run_command(&mut f, caller, command, args)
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
    w.model_state_mut(p).unwrap().appearance = appearance;
    let o = w.get_mut(p).unwrap();
    if let Some(h) = o.placeable.as_mut() {
        h.durability.health = 1;
    }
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
    crate::world::interact::interactive(w.standing(p).unwrap())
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
    let area = w.place(p).unwrap().area;
    let grid = crate::ai::pathfinding::grid::WalkGrid::test_grid(vec![0u8; 100], 10);
    w.set_walk_grid(area, grid, Arc::new(types));
    w.set_active(p, true);
}

/// The kind and the placeable counter of the walk grid's cell under the placeable.
pub(crate) fn under(w: &World, p: u32) -> (u8, u8) {
    let o = w.place(p).unwrap();
    let g = w.walk_grid_of(p).unwrap();
    let (r, c) = g.point_cell(o.position.xy() + crate::math::Vec2::new(0.25, 0.25));
    (g.kind(r, c), g.placeable_count(r, c))
}

// The placeables' set-ups beyond the door install: a placeable as made, one standing in its area, the reads of its
// words, and the installs the requirements give (each named for what it holds).

pub(crate) use crate::math::{Vec2, Vec3};
pub(crate) use crate::world::state::object::Object;

/// A call into the game with no rules loaded (`g_rules` null): no tables and no scripts.
pub(crate) fn no_rules(w: &mut World) -> Functions<'_> {
    crate::scripting::delivery::functions(w)
}

/// The object `o`, to set a test's situation on it.
pub(crate) fn object(w: &mut World, o: u32) -> &mut Object {
    w.get_mut(o).unwrap()
}

/// The object `o`, as a reader finds it.
pub(crate) fn seen(w: &World, o: u32) -> &Object {
    w.get(o).unwrap()
}

/// The standing of `o`, to set a test's situation on it.
pub(crate) fn standing_of(w: &mut World, o: u32) -> &mut crate::world::state::standing::Standing {
    w.standing_mut(o).unwrap()
}

/// The standing of `o`, as a reader finds it.
pub(crate) fn seen_standing(w: &World, o: u32) -> &crate::world::state::standing::Standing {
    w.standing(o).unwrap()
}

/// The placeable's own words (`CCPlaceable`'s run-time state), to set a test's situation on them.
pub(crate) fn words(w: &mut World, p: u32) -> &mut super::Placeable {
    w.get_mut(p).unwrap().placeable.as_mut().unwrap()
}

/// An area of the module of `w`.
pub(crate) fn area_of(w: &mut World) -> u32 {
    w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO)
}

/// A placeable as made (`InitFields` 0x0074EA90's values, no template read), at the origin of `area`.
pub(crate) fn made_in(w: &mut World, area: u32) -> u32 {
    w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO)
}

/// A placeable as made, at the origin of an area of its own: (world, placeable).
pub(crate) fn made() -> (World, u32) {
    let mut w = World::default();
    let area = area_of(&mut w);
    let p = made_in(&mut w, area);
    (w, p)
}

/// A placeable as made with `appearance`, in an area of its own: (world, placeable).
pub(crate) fn made_of(appearance: i32) -> (World, u32) {
    let (mut w, p) = made();
    w.model_state_mut(p).unwrap().appearance = appearance;
    (w, p)
}

/// A placeable of `appearance` in `state`, active and alive (health 5), at the origin of an area of its own.
pub(crate) fn standing(w: &mut World, appearance: i32, state: i32) -> u32 {
    let area = area_of(w);
    let p = made_in(w, area);
    w.activity_mut(p).expect("the placeable").active = true;
    w.model_state_mut(p).unwrap().appearance = appearance;
    let o = object(w, p);
    if let Some(h) = o.placeable.as_mut() {
        h.durability.health = 5;
    }
    o.placeable.as_mut().unwrap().load(state);
    p
}

/// What `o` holds of a placeable's state (0 for what holds none).
pub(crate) fn stored(w: &World, o: u32) -> i32 {
    seen(w, o).placeable.as_ref().map_or(0, |p| p.state())
}

/// The action in use `o` holds (0 for what holds none).
pub(crate) fn in_use(w: &World, o: u32) -> i32 {
    seen(w, o).placeable.as_ref().map_or(0, |p| p.action_in_use())
}

/// Whether `o`'s non-looping transition is playing (+0x6CC).
pub(crate) fn transition_playing(w: &World, o: u32) -> bool {
    seen(w, o).placeable.as_ref().is_some_and(|p| p.transition_playing())
}

/// What `IsUsableNow` (0x00750F90) answers of `p`.
pub(crate) fn usable_now(w: &World, p: u32) -> bool {
    super::is_usable_now(seen(w, p), seen_standing(w, p))
}

/// The interactive byte (the constructor's 1 where nothing wrote it).
pub(crate) fn interactive_byte(w: &World, o: u32) -> Option<i32> {
    Some(i32::from(seen_standing(w, o).interaction.interactive))
}

/// The two action labels the pointer shows (`None`: never written).
pub(crate) fn labels(w: &World, p: u32) -> (Option<String>, Option<String>) {
    let o = seen(w, p);
    (
        o.placeable.as_ref().and_then(|h| h.labels.primary_action.text.clone()),
        o.placeable
            .as_ref()
            .and_then(|h| h.labels.secondary_action.text.clone()),
    )
}

/// When `o`'s destroy falls due, if one is queued, as the clock's seconds: the queue's millisecond less now's, from now.
pub(crate) fn destroy_due(w: &World, o: u32) -> Option<f64> {
    crate::world::destroy::due_at(w, o).map(|ms| w.clock().now + (ms - w.world_ms()) as f64 / 1000.0)
}

/// Whether `o` has a destroy pending (+0x2BD).
pub(crate) fn destroy_pending(w: &World, o: u32) -> bool {
    w.activity(o).expect("the placeable").destroy_pending
}

/// What GetPlaceableAction(o) answers, with no rules.
pub(crate) fn action_asked(w: &mut World, o: u32) -> Vec<Value> {
    use crate::scripting::commands::names::GET_PLACEABLE_ACTION;
    call_with(w, None, OBJECT_INVALID, GET_PLACEABLE_ACTION, &[Value::Object(o)])
}

/// A placeable's state rows by appearance and state, for the tables of a test.
pub(crate) fn rows() -> crate::test_support::Placeables {
    crate::test_support::Placeables::default()
}

/// statecnt_door's rows for appearance 1: Closed_Unlocked (0) OPEN to 2 or 4, Closed_Locked (1) UNLOCK to 0, Open (2)
/// and Open_2 (4) CLOSE to 0, Dead (3) no action.
pub(crate) fn door_rows() -> crate::test_support::Placeables {
    use crate::test_support::ANY;
    rows()
        .state(1, 0, [1, 2, 4, 0, 0, 0, 1])
        .state(1, 1, [3, 0, 0, 0, 0, 0, 1])
        .state(1, 2, [2, 0, 0, 0, 0, 0, 0])
        .state(1, 4, [2, 0, 0, 0, 0, 0, 0])
        .state(1, ANY, [0; 7])
}

/// placeable_types' RemoveWhenDead: set for row `removed`, clear for every other.
pub(crate) fn removed_when_dead(removed: i32) -> crate::test_support::TableRows {
    crate::test_support::TableRows::default()
        .int(93, "RemoveWhenDead", removed, 1)
        .int(93, "RemoveWhenDead", crate::test_support::ANY, 0)
}

/// The install of the state change's requirements: appearances 1 (kept when dead) and 5 (removed when dead) have a
/// controller of four states, 0 offering Action0 1, 1 offering Action1 2, 2 offering nothing and 3 offering Action0 4
/// (Destroy); appearance 9 has none. The transitions [0][1] and [0][3] do not loop, [1][0] loops, the rest are none.
/// placeable_interactions (100): a row's StrRef is 10 times it, its DisabledStrRef 100 times it; a string's text is "s"
/// and its id.
pub(crate) struct FourStates;

impl Data for FourStates {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        match (table, column) {
            (93, "RemoveWhenDead") => Some(i32::from(row == 5)),
            (100, "StrRef") => Some(row * 10),
            (100, "DisabledStrRef") => Some(row * 100),
            _ => None,
        }
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
        // Every animation row has a name, so a model's tree decides (`AnimBase::IsAnimationLooping` 0x00A5E966).
        (table == 0 && column == "AnimName").then(|| format!("anim{row}"))
    }
    fn string(&self, id: i32) -> Option<String> {
        Some(format!("s{id}"))
    }
    fn placeable_state(&self, appearance: i32, state: i32) -> Option<[i32; 7]> {
        if appearance != 1 && appearance != 5 {
            return None;
        }
        match state {
            0 => Some([1, 0, 0, 0, 0, 0, 0]),
            1 => Some([0, 0, 0, 2, 0, 0, 0]),
            2 => Some([0; 7]),
            3 => Some([4, 0, 0, 0, 0, 0, 0]),
            _ => None,
        }
    }
    fn placeable_state_count(&self, appearance: i32) -> Option<i32> {
        (appearance == 1 || appearance == 5).then_some(4)
    }
    fn placeable_transition(&self, appearance: i32, from: i32, to: i32) -> Option<PlaceableTransition> {
        self.placeable_state_count(appearance)?;
        let loops = match (from, to) {
            (0, 1) | (0, 3) => false,
            (1, 0) => true,
            _ => return None,
        };
        Some(PlaceableTransition {
            animation: 30,
            tree_loops: Some(Some(loops)),
        })
    }
}

/// The install of how a transition's loop is decided: a controller of three states for appearance 1 (each offering
/// Action0 1); [0][1] row 20 whose tree node does not loop, [1][2] row 21 with no tree (the animation table's Type has
/// bit 0), [2][0] row 22 whose tree has no node (named, Type bit 0), [2][1] row 23 whose node loops (no AnimName).
/// placeable_types' RemoveWhenDead is set for row 5; apr_base's PerSpace is 0.5 at row 7.
pub(crate) struct Looping;

impl Data for Looping {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        match (table, column) {
            (93, "RemoveWhenDead") => Some(i32::from(row == 5)),
            (0, "Type") => Some(i32::from(matches!(row, 21..=23))),
            _ => None,
        }
    }
    fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
        (table == 2 && column == "PerSpace" && row == 7).then_some(0.5)
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
        (table == 0 && column == "AnimName" && row == 22).then(|| "named".to_owned())
    }
    fn placeable_state(&self, appearance: i32, state: i32) -> Option<[i32; 7]> {
        (appearance == 1 && (0..3).contains(&state)).then_some([1, 0, 0, 0, 0, 0, 0])
    }
    fn placeable_state_count(&self, appearance: i32) -> Option<i32> {
        (appearance == 1).then_some(3)
    }
    fn placeable_transition(&self, appearance: i32, from: i32, to: i32) -> Option<PlaceableTransition> {
        (appearance == 1).then_some(())?;
        let (animation, tree_loops) = match (from, to) {
            (0, 1) => (20, Some(Some(false))),
            (1, 2) => (21, None),
            (2, 0) => (22, Some(None)),
            (2, 1) => (23, Some(Some(true))),
            _ => return None,
        };
        Some(PlaceableTransition { animation, tree_loops })
    }
}

/// Where the model of [`Arrival`]'s appearance 1 has its two use-point nodes, in its own frame and order.
pub(crate) const MODEL_USE_POINTS: [Vec3; 2] = [Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 2.0, 0.5)];

/// The install of a model's arrival (`OnModelReady` 0x00751FB0): appearances 1 and 5 have a controller of three states,
/// 0 and 1 offering Action0 1 and 2 none; RemoveWhenDead is set for row 5 alone; placeable_interactions' row 1 is
/// labelled "Use" with no StrRef; every transition of appearance 1 into state 1 does not loop; appearance 1's model has
/// [`MODEL_USE_POINTS`].
pub(crate) struct Arrival;

impl Data for Arrival {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        (table == 93 && column == "RemoveWhenDead").then_some(i32::from(row == 5))
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
        (table == 100 && column == "Label" && row == 1).then(|| "Use".to_owned())
    }
    fn placeable_state(&self, appearance: i32, state: i32) -> Option<[i32; 7]> {
        if !matches!(appearance, 1 | 5) {
            return None;
        }
        match state {
            0 | 1 => Some([1, 0, 0, 0, 0, 0, 0]),
            2 => Some([0; 7]),
            _ => None,
        }
    }
    fn placeable_state_count(&self, appearance: i32) -> Option<i32> {
        matches!(appearance, 1 | 5).then_some(3)
    }
    fn placeable_transition(&self, appearance: i32, _: i32, to: i32) -> Option<PlaceableTransition> {
        (appearance == 1 && to == 1).then_some(PlaceableTransition {
            animation: 20,
            tree_loops: Some(Some(false)),
        })
    }
    fn use_points(&self, appearance: i32) -> Vec<Vec3> {
        if appearance == 1 {
            MODEL_USE_POINTS.to_vec()
        } else {
            Vec::new()
        }
    }
}

/// The model of `p` arrived (or failed to), with [`Arrival`]'s install.
pub(crate) fn arrive(w: &mut World, p: u32, failed: bool) {
    functions(w, &Arrival, None).on_model_ready(p, failed);
}

/// The install of the labels: appearance `a0 * 10 + a1` offers Action0 `a0` and Action1 `a1` in its one state.
/// placeable_interactions (100): row 1 has StrRef 11 and DisabledStrRef 12; row 2 has string references of 0 and its
/// label cells are the column's name and the row; row 3 has no cells; row 4 (Destroy) has StrRef 44. A string's text is
/// "s" and its id.
pub(crate) struct Interactions;

impl Data for Interactions {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        if table != 100 {
            return None;
        }
        match (row, column) {
            (1, "StrRef") => Some(11),
            (1, "DisabledStrRef") => Some(12),
            (2, _) => Some(0),
            (4, "StrRef") => Some(44),
            _ => None,
        }
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
        (table == 100 && row != 3).then(|| format!("{column}{row}"))
    }
    fn string(&self, id: i32) -> Option<String> {
        Some(format!("s{id}"))
    }
    fn placeable_state(&self, appearance: i32, _: i32) -> Option<[i32; 7]> {
        Some([appearance / 10, 0, 0, appearance % 10, 0, 0, 0])
    }
    fn placeable_state_count(&self, _: i32) -> Option<i32> {
        Some(1)
    }
}

/// The install of the interactive marker's answer: appearance `a0 * 100 + a1` offers Action0 `a0 + state` and Action1
/// `a1`, in four states.
pub(crate) struct Offers;

impl Data for Offers {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn placeable_state(&self, appearance: i32, state: i32) -> Option<[i32; 7]> {
        Some([appearance / 100 + state, 0, 0, appearance % 100, 0, 0, 0])
    }
    fn placeable_state_count(&self, _: i32) -> Option<i32> {
        Some(4)
    }
}

/// The install of the unlock's labels: every state offers Unlock as Action0 and nothing as Action1; placeable_interactions
/// has no StrRef, so a label is "?" and the name of the column read.
pub(crate) struct UnlockLabels;

impl Data for UnlockLabels {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, column: &str, _: i32, _: &str) -> Option<String> {
        Some(column.to_owned())
    }
    fn placeable_state(&self, _: i32, _: i32) -> Option<[i32; 7]> {
        Some([UNLOCK, 0, 0, 0, 0, 0, 0])
    }
    fn placeable_state_count(&self, _: i32) -> Option<i32> {
        Some(1)
    }
}

/// The install of a chest that is given items: [`Offers`]' states (appearance 300 offers Unlock, 100 Open) and the item
/// template `sword` (base item 1, a stack of 1).
pub(crate) struct Chest;

impl Data for Chest {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn placeable_state(&self, appearance: i32, state: i32) -> Option<[i32; 7]> {
        Offers.placeable_state(appearance, state)
    }
    fn placeable_state_count(&self, appearance: i32) -> Option<i32> {
        Offers.placeable_state_count(appearance)
    }
    fn item_template(&self, resref: &str) -> Option<crate::game::items::ItemTemplate> {
        (resref == "sword").then(|| crate::game::items::ItemTemplate {
            base_item: 1,
            stack: 1,
            ..Default::default()
        })
    }
}

/// The object's valid innate effects of type 2, the interactive marker (`AddInteractiveEffect` 0x0069B900 adds one,
/// `RemoveInnateType2Effects` 0x0069B830 ends them).
pub(crate) fn markers(w: &World, o: u32) -> usize {
    use crate::game::effects::{DURATION_INNATE, shimmer::TYPE_INTERACTIVE_MARKER};
    let listed = w.effects(o).unwrap();
    listed
        .iter()
        .filter(|e| e.kind == TYPE_INTERACTIVE_MARKER && e.duration_type == DURATION_INNATE && !e.invalid)
        .count()
}

/// A stale interactive marker put on `o`: an innate effect of type 2 listed with no visual made.
pub(crate) fn stale_marker(w: &mut World, o: u32) {
    let marker = crate::game::effects::EffectData {
        id: 9001,
        kind: crate::game::effects::shimmer::TYPE_INTERACTIVE_MARKER,
        duration_type: crate::game::effects::DURATION_INNATE,
        ..Default::default()
    };
    *w.effects_mut(o).unwrap() = vec![marker].into();
}

/// The patches of the cover's requirements, by appearance, for state 0 alone: 1 a row of 9 one-metre cells along x,
/// based at (5, 0) with a padding of 0.25; 2 the same as a column; 3 a patch of no rows; 4 one of no columns.
pub(crate) struct Patches;

impl Data for Patches {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn walk_patch(&self, appearance: i32, state: i32) -> Option<crate::ai::pathfinding::placeable_patch::WalkPatch> {
        if state != 0 {
            return None;
        }
        let (columns, rows) = match appearance {
            1 => (9, 1),
            2 => (1, 9),
            3 => (9, 0),
            4 => (0, 9),
            _ => return None,
        };
        Some(crate::ai::pathfinding::placeable_patch::WalkPatch {
            columns,
            rows,
            cell: 1.0,
            base: Vec2::new(5.0, 0.0),
            padding: 0.25,
            cells: vec![0; (columns * rows).max(0) as usize],
        })
    }
}

/// The install of a model's groups mask and its type removed when dead.
pub(crate) struct Masked {
    pub(crate) mask: Option<u32>,
    pub(crate) removed_when_dead: bool,
}

impl Data for Masked {
    fn m2da_int(&self, _: i32, column: &str, _: i32, _: &str) -> Option<i32> {
        (column == "RemoveWhenDead").then_some(i32::from(self.removed_when_dead))
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn placeable_groups_mask(&self, _: i32) -> Option<u32> {
        self.mask
    }
}

/// The walk-grid kinds of the patch requirements: a shut placeable's, an open one's, and the level's own under them
/// before any stamp.
pub(crate) const LEVEL_KIND: u8 = 0;

/// Where the patched placeables stand: over cell (4, 4) of a ten by ten grid of half-metre cells, their patch one cell.
pub(crate) const PATCHED_AT: Vec3 = Vec3::new(2.0, 2.0, 0.0);

/// A placeable type with a shut patch (state 0) and an open one (state 1), a door or not, removed when dead or not.
pub(crate) fn patched_types(
    door: bool,
    removed_when_dead: bool,
) -> crate::world::objects::walk_patch::test_types::OneType {
    use crate::ai::pathfinding::placeable_patch::WalkPatch;
    let one = |kind: u8| WalkPatch {
        columns: 1,
        rows: 1,
        cell: 0.5,
        base: Vec2::ZERO,
        padding: 0.25,
        cells: vec![kind],
    };
    crate::world::objects::walk_patch::test_types::OneType {
        patches: vec![one(SHUT_KIND), one(OPEN_KIND)],
        door,
        removed_when_dead,
    }
}

/// An open ten by ten walk grid of half-metre cells.
pub(crate) fn open_grid() -> crate::ai::pathfinding::grid::WalkGrid {
    crate::ai::pathfinding::grid::WalkGrid::test_grid(vec![0u8; 100], 10)
}

/// An area with an [`open_grid`] whose placeables are of [`patched_types`]: (world, area).
pub(crate) fn patched_area(door: bool, removed_when_dead: bool) -> (World, u32) {
    let mut w = World::default();
    let types = patched_types(door, removed_when_dead);
    let area = crate::world::objects::walk_patch::test_types::area_with_grid(&mut w, open_grid(), types);
    (w, area)
}

/// A living placeable of appearance 1 in `state` at [`PATCHED_AT`], made in no area.
pub(crate) fn unplaced(w: &mut World, state: i32) -> u32 {
    let p = w.add(ObjectType::Placeable, "p", "p", OBJECT_INVALID, PATCHED_AT);
    w.model_state_mut(p).unwrap().appearance = 1;
    let o = object(w, p);
    if let Some(h) = o.placeable.as_mut() {
        h.durability.health = 5;
    }
    o.placeable.as_mut().unwrap().load(state);
    p
}

/// The kind and the placeable counter of `area`'s grid cell under [`PATCHED_AT`].
pub(crate) fn cell_under(w: &World, area: u32) -> (u8, u8) {
    let g = w.walk_grid(area).unwrap();
    let (r, c) = g.point_cell(PATCHED_AT.xy() + Vec2::new(0.25, 0.25));
    (g.kind(r, c), g.placeable_count(r, c))
}

/// The class SetLocation as the script's command passes it (mode 0), to (1, 2, 0) in `area`.
pub(crate) fn place(w: &mut World, p: u32, area: u32) {
    crate::game::commands::script_commands::class_set_location(
        &mut crate::scripting::delivery::functions(w).game,
        p,
        area,
        Vec3::new(1.0, 2.0, 0.0),
        crate::game::commands::script_commands::SET_LOCATION_MODE_MOVE,
    );
}

/// The objects the SPAWN events queued go to.
pub(crate) fn spawns(w: &World) -> Vec<u32> {
    w.pending_events()
        .iter()
        .filter(|(_, q)| q.event.kind == 3)
        .map(|(to, _)| *to)
        .collect()
}

/// An item of `base` and stack 1 with no ability (200000, the shipped items' none), held by no one.
pub(crate) fn loose_item(w: &mut World, base: i32) -> u32 {
    let id = w.add(ObjectType::Item, "i", "i", OBJECT_INVALID, Vec3::ZERO);
    let t = crate::game::items::ItemTemplate {
        base_item: base,
        stack: 1,
        ability: -1,
        ..Default::default()
    };
    let mut data = crate::game::items::ItemData::of(&t);
    data.ability = 200_000;
    object(w, id).item = Some(data);
    id
}

/// An item of `base` put at the end of `holder`'s inventory.
pub(crate) fn held_item(w: &mut World, holder: u32, base: i32) -> u32 {
    let id = loose_item(w, base);
    w.holdings_mut(holder).unwrap().inventory.push(id);
    id
}

/// An item tagged `tag` put in `holder`'s inventory.
pub(crate) fn tagged_item(w: &mut World, holder: u32, tag: &str) {
    let item = w.add(ObjectType::Item, tag, "item", w.module(), Vec3::ZERO);
    w.holdings_mut(holder).unwrap().inventory.push(item);
}

/// placeable_types' TurnRate of every row (`ReadFields` 0x00750370 reads it by hash 0x5F75A070).
pub(crate) fn turn_rate(rate: f32) -> crate::test_support::TableRows {
    crate::test_support::TableRows::default().float(93, "TurnRate", crate::test_support::ANY, rate)
}

/// Whether `p` is turning toward its target facing (`CCPlaceable` +0x6E0).
pub(crate) fn turning(w: &World, p: u32) -> bool {
    seen(w, p).placeable.as_ref().is_some_and(|p| p.turning)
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

// The plots' situations: a world of named plots with the tables a case gives, and the reads of what a set told.

pub(crate) use crate::world::plots::journal::JournalEntry;

/// A world whose plot manager holds `plots`, entered as a new game enters the install's files (no codex sections).
pub(crate) fn plot_world(plots: impl IntoIterator<Item = PlotData>) -> World {
    let mut w = World::default();
    crate::test_support::enter_plots(&mut w, plots);
    w
}

/// SetPlotFlag(key, flag, value) as a rule with the tables `data`, no scripts, no script asked and no owner.
pub(crate) fn set_by(w: &mut World, data: &dyn Data, key: &str, flag: i32, value: bool) {
    functions(w, data, None).set_plot_flag(key, flag, value, OBJECT_INVALID, false);
}

/// GetPlotFlag(key, flag) as a rule with the tables `data`, no scripts, no script asked and no owner.
pub(crate) fn read_by(w: &mut World, data: &dyn Data, key: &str, flag: i32) -> bool {
    functions(w, data, None).plot_flag(key, flag, OBJECT_INVALID, false)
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
    w.plots.find(key).map(|e| e.guid().to_owned())
}

/// The four words of stored flags the plot manager holds for the plot found by `key`.
pub(crate) fn flag_words(w: &World, key: &str) -> Option<[u32; 4]> {
    w.plots.find(key).map(|e| e.flags().0)
}

/// The resrefs of the quests in progress, in order.
pub(crate) fn listed(w: &World) -> Vec<&str> {
    resrefs(&w.journal.in_progress)
}

/// The resrefs of the completed quests, in order.
pub(crate) fn done(w: &World) -> Vec<&str> {
    resrefs(&w.journal.completed)
}

/// The resrefs of the parts waiting for their quest (the third list), in order.
pub(crate) fn waiting(w: &World) -> Vec<&str> {
    resrefs(&w.journal.orphans)
}

/// The quest banners raised, by resref, in order.
pub(crate) fn banners(w: &World) -> Vec<&str> {
    w.told_iter::<crate::gui::QuestBanner>()
        .map(|b| b.resref.as_str())
        .collect()
}

/// The quest alerts raised, as (resref, name, completed), in order.
pub(crate) fn notices(w: &World) -> Vec<(&str, &str, bool)> {
    w.told_iter::<crate::gui::QuestNotice>()
        .map(|n| (n.resref.as_str(), n.name.as_str(), n.completed))
        .collect()
}

/// How many tutorial pages are queued.
pub(crate) fn pages(w: &World) -> usize {
    w.interface.tutorials.entries.len()
}

/// The map's destinations: each tag with the GUIDs pointing at it, in the map's order.
pub(crate) fn destinations(w: &World) -> Vec<(String, Vec<String>)> {
    w.journal.destinations.clone()
}

/// The strings of each EVENT_TYPE_PLOT_COMPLETED queued, in order.
pub(crate) fn completions(w: &World) -> Vec<Vec<String>> {
    let kind = crate::world::plots::told::PLOT_COMPLETED;
    queued(w, kind).into_iter().map(|e| e.data.strings().to_vec()).collect()
}

/// The codex article of `resref`, in whichever section holds it.
pub(crate) fn article(w: &World, resref: &str) -> crate::world::codex::CodexEntry {
    let groups = &w.journal.codex.groups;
    groups
        .iter()
        .flat_map(|g| &g.entries)
        .find(|e| e.resref == resref)
        .cloned()
        .unwrap()
}

/// A journal entry of `resref` filed under `group`.
pub(crate) fn entry(resref: &str, group: &str) -> JournalEntry {
    JournalEntry {
        resref: resref.into(),
        group: group.into(),
        ..Default::default()
    }
}

/// A journal entry of `resref` under the parent `parent`.
pub(crate) fn child(resref: &str, parent: &str) -> JournalEntry {
    JournalEntry {
        resref: resref.into(),
        parent: parent.into(),
        ..Default::default()
    }
}
