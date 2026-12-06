//! The command chain's requirements for the commands that move or turn their owner: MoveToLocation and its last turn,
//! MoveToMultiLocations, MoveToObject, UseObject's walk and the melee approach it shares, Fly, JumpToLocation,
//! JumpToObject and Turn, with the walk's own search and stop.
//!
//! Two benches drive them. The stage ([`Stage`]) is the world's update: each frame the client pass, then every object's
//! update ending with its command step; a walker on it is walked either by its move's own runs (not drawn) or by its
//! controller's update with the stage's clips (drawn, [`Stage::animate`]). The step bench runs one owner's command step
//! (`CCObject::StepCommands` 0x0073D320) at a time over a bare body ([`Bare`]), with a walk grid and the install's
//! tables where a case needs them, as the app's command system calls it. Both read what a script reads (the command
//! under way, its COMMAND_COMPLETE), where the owner stands and faces, and what the step asked of the body (a turn, a
//! weapon state, a safe spot, a use spot).
//!
//! This file holds the benches and the set-ups; the requirements are a file a kind of command under `walks/`: the
//! moves (and the walk's own rules), the turns, the jumps, the flight, and the use's walk with the moves to an object.

use super::step::completes;
use super::*;
use crate::ai::in_way::Blocked;
use crate::ai::movement::Motion;
use crate::ai::movement::movement_controller::MovementController;
use crate::ai::multi_move::{EVENT_REACHED, PASS_RADIUS};
use crate::ai::pathfinding::grid::WalkGrid;
use crate::game::NoTables;
use crate::game::carry_out::sub_actions::started;
use crate::game::carry_out::tests::step_with_tables;
use crate::game::carry_out::{
    ApproachMelee, ApproachRanged, Carrying, FLY_CLIP, FLY_DEFAULT_EVENT_FRACTION, FLY_MAX_DISTANCE,
    FLY_MEDIUM_TURN_DEGREES, FLY_SMALL_TURN_DEGREES, FLY_TURN_CLIP, FLY_TURN_MAX_DISTANCE, Fly, FlyClip, PointsWalk,
    Search, Searching, SubAction, Toward, Turning, Walk, fly, fly_at,
};
use crate::game::combat::attack::turn_toward::{
    FLAG_TURN_DISABLED, TURN_DISABLED, TURN_NO_WAY_SQUARED, TURN_TOWARD_DONE, TurnRun, turn_toward_run,
};
use crate::game::combat::attack::{FAILED, TARGET_DESTROYED};
use crate::game::combat::combat_data::CombatState;
use crate::game::commands::{
    FLAG_DEACTIVATE, FLAG_RUN, FLY, INVALID_DATA, JUMP_TO_OBJECT, MOVE_TO_POINTS, START_CONVERSATION,
    SUBACTION_MOVE_POINTS, USE_OBJECT, command_turn,
};
use crate::game::effects::EffectData;
use crate::math::Vec2;
use crate::scripting::commands::names::{COMMAND_WAIT, GET_LOCAL_OBJECT, SET_LOCAL_INT};
use crate::test_support::events;

mod flight;
mod jumps;
mod moves;
mod turns;
mod uses;

/// script.ldf's COMMAND_FAILED_INVALID_PATH: the move update's standing count fails a walk with it (0x007A9812).
const INVALID_PATH: i32 = -4;
/// script.ldf's COMMAND_FAILED_PATH_ACTION_REQUIRED: the move update's answer for a path barred by a shut door
/// (0x007A92F8).
const PATH_ACTION_REQUIRED: i32 = -9;
/// The flight's failure past its range or with no straight way (`CSSubActionHandler::Fly` 0x007A2B60, 0x007A2D8B).
const FLY_REFUSED: i32 = -4;
/// The reach a jump to a location asks its safe spot within, metres (the float at 0xAE72FC, pushed at 0x007A426F).
const JUMP_REACH: f32 = 20.0;
/// An AI level above 1, at which the move update's standing count runs (0x007A97DA).
const COUNTED_LEVEL: i32 = 3;
/// The step bench's update, milliseconds.
const BENCH_MS: f32 = 50.0;
/// An id no object has.
const GONE: u32 = 9_999;
/// script.ldf's EVENT_TYPE_USE, queued to a placeable used (`CSSubActionHandler::UseObject` 0x007A78F0).
const EVENT_TYPE_USE: i32 = 14;

// The step bench.

/// The owner's command step at `now` (seconds) over a bare body, told the time since its last step as its timer is.
fn step(w: &mut World, host: &mut Bare, c: u32, now: f32) {
    step_with_tables(w, host, c, now, None)
}

/// The owner's command step at `now` with an update of [`BENCH_MS`], over `grid` where given and with the install's
/// tables `data` where given.
fn step_with(
    w: &mut World,
    host: &mut Bare,
    c: u32,
    now: f32,
    grid: Option<&mut WalkGrid>,
    data: Option<&dyn crate::world::game::Data>,
) {
    let mut run = |w: &mut World| {
        let mut f = crate::scripting::delivery::functions(w);
        f.game.tables = data;
        let mut cx = StepCx {
            game: &mut f.game,
            ctx: crate::ai::move_update::PathContext {
                scene: None,
                focus: None,
                safe_spot: &nowhere,
            },
            object: c,
            now,
            frame_ms: BENCH_MS,
            update_ms: BENCH_MS,
        };
        step_commands(&mut cx, host)
    };
    match grid {
        Some(grid) => crate::test_support::on_walk_grid(w, c, grid, run),
        None => run(w),
    }
}

/// [`step_with`] over `grid`, no tables.
fn step_on(w: &mut World, host: &mut Bare, c: u32, now: f32, grid: &mut WalkGrid) {
    step_with(w, host, c, now, Some(grid), None)
}

/// The COMMAND_COMPLETEs of `c` once the owner's next step's head has ended a finished command.
fn ended(w: &mut World, c: u32) -> Vec<(i32, i32)> {
    w.advance_step(&NoTables);
    completes(w, c)
}

/// The COMMAND_COMPLETEs of this step and the next: a failure ends in its own step, a success at the next.
fn ends_by_next(w: &mut World, c: u32) -> Vec<(i32, i32)> {
    let mut all = completes(w, c);
    all.extend(ended(w, c));
    all
}

/// An open walk grid of half-metre cells about the origin, its floor at height 0: 10 m by 10 m.
fn open_ground() -> WalkGrid {
    WalkGrid::new(crate::ai::pathfinding::grid::Grid {
        columns: 20,
        rows: 20,
        cell_size: 0.5,
        base: Vec2::new(-5.0, -5.0),
        padding: 0.25,
        cells: vec![0; 400],
        heights: vec![0; 400],
        ..Default::default()
    })
}

/// A world and a live creature at the origin of its area (the bare body's place): (world, area, creature).
fn live() -> (World, u32, u32) {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    set_health(&mut w, c, 10.0);
    (w, area, c)
}

/// `command` queued on `o`, the set-up's events taken.
fn queue(w: &mut World, o: u32, command: CommandData) {
    w.add_command(o, command);
    events(w);
}

/// A live creature at the origin with a move queued to within 1 m of a live creature at `at`: (world, mover, target).
fn following(at: Vec3) -> (World, u32, u32) {
    let (mut w, area, c) = live();
    let target = creature(&mut w, area, 0, at);
    set_health(&mut w, target, 10.0);
    queue(&mut w, c, move_to_object(target, 1.0, 0.0));
    (w, c, target)
}

/// A live creature at the origin with `command` queued.
fn mover(command: CommandData) -> (World, u32) {
    let (mut w, _, c) = live();
    queue(&mut w, c, command);
    (w, c)
}

/// The sub-actions on `c`'s list, the front first: the list a save writes.
fn steps(w: &World, c: u32) -> Vec<&SubAction> {
    w.orders(c)
        .map(|o| o.sub_actions.entries().iter().map(|e| &e.action).collect())
        .unwrap_or_default()
}

/// The walk at the front of `c`'s list (a walk to a place, to an object or to a use spot).
fn front_walk(w: &World, c: u32) -> Option<&Walk> {
    match steps(w, c).first()? {
        SubAction::MoveToLocation(step) => Some(&step.walk),
        SubAction::ApproachRanged(step) => Some(&step.walk),
        SubAction::ApproachMelee(step) => Some(&step.walk),
        _ => None,
    }
}

/// The path search the front walk of `c` has under way.
fn searching(w: &World, c: u32) -> Option<&Searching> {
    front_walk(w, c)?.searching.as_ref()
}

/// Whether the front walk of `c` walks a path.
fn walking(w: &World, c: u32) -> bool {
    front_walk(w, c).is_some_and(|k| k.moving)
}

/// The walk to a use spot at the front of `c`'s list once its path is walked.
fn use_walk(w: &World, c: u32) -> Option<&ApproachMelee> {
    match steps(w, c).first()? {
        SubAction::ApproachMelee(step) if step.walk.moving => Some(step),
        _ => None,
    }
}

/// [`use_walk`], to be changed: a case sets its countdown to the spot's next ask.
fn use_walk_mut(w: &mut World, c: u32) -> Option<&mut ApproachMelee> {
    match &mut w.orders_mut(c)?.sub_actions.entries_mut().first_mut()?.action {
        SubAction::ApproachMelee(step) if step.walk.moving => Some(step),
        _ => None,
    }
}

/// The walk to an object within a range at the front of `c`'s list.
fn follow_walk(w: &World, c: u32) -> Option<&ApproachRanged> {
    match steps(w, c).first()? {
        SubAction::ApproachRanged(step) => Some(step),
        _ => None,
    }
}

/// The walk through places at the front of `c`'s list.
fn points_walk(w: &World, c: u32) -> Option<&PointsWalk> {
    match steps(w, c).first()? {
        SubAction::MoveToMultiLocations(walk) => Some(walk),
        _ => None,
    }
}

/// Whether `c`'s move waits out its start's delay: the delay's wait at the front, the walk behind it.
fn waiting_to_set_off(w: &World, c: u32) -> bool {
    matches!(
        steps(w, c)[..],
        [SubAction::Wait { .. }, SubAction::MoveToLocation(_), ..]
    )
}

/// The talk on `c`'s list: its listener and whether its first run has waited.
fn talk_step(w: &World, c: u32) -> Option<(u32, bool)> {
    steps(w, c).into_iter().find_map(|s| match s {
        SubAction::Talk { target, waited } => Some((*target, *waited)),
        _ => None,
    })
}

/// A move to a location at the creature's own place (the origin), its location's orientation vector `way`, `delay` ms
/// before it sets off ([`crate::game::party::follow::MOVE_DELAY`]) and `flags` set.
fn move_here(way: Vec3, delay: i32, flags: &[usize]) -> CommandData {
    let mut command = CommandData {
        kind: MOVE_TO_LOCATION,
        ints: vec![0; crate::game::party::follow::MOVE_DELAY + 1],
        location: Some(Location {
            position: Vec3::ZERO,
            orientation: Some(way),
            ..Location::default()
        }),
        ..CommandData::default()
    };
    command.ints[crate::game::party::follow::MOVE_DELAY] = delay;
    for &flag in flags {
        command.set_flag(flag, true);
    }
    command
}

/// A move to `at` with no orientation (no turn follows, as `QueueMoveToLocation`'s moves), no delay and the floats
/// given (float 0 the most, float 1 the least).
fn move_order(at: Vec3, floats: &[f32]) -> CommandData {
    let mut command = move_here(Vec3::ZERO, 0, &[]);
    command.location = Some(
        Location {
            position: at,
            ..Location::default()
        }
        .unoriented(),
    );
    command.floats = floats.to_vec();
    command
}

/// The abilities table with every mode's `AutoCancel` bit 0 set and its `BlendTree` `t<mode>`, and the ground's height
/// as given.
struct Modes {
    ground: Option<f32>,
}

impl crate::world::game::Data for Modes {
    fn m2da_int(&self, table: i32, column: &str, _: i32, _: &str) -> Option<i32> {
        (table == crate::TABLE_ABILITIES && column == "AutoCancel").then_some(1)
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
        (table == crate::TABLE_ABILITIES && column == "BlendTree").then(|| format!("t{row}"))
    }
    fn ground_height(&self, _: Vec3) -> Option<f32> {
        self.ground
    }
}

/// The modes' tables with no ground.
const NO_GROUND: Modes = Modes { ground: None };

/// A live creature at the origin with a move to `at` of `floats` queued and auto-cancel mode 5 on.
fn moder(at: Vec3, floats: &[f32]) -> (World, u32) {
    let (mut w, c) = mover(move_order(at, floats));
    w.creature_data_mut(c).modal = vec![5];
    (w, c)
}

/// The trees the creature's modes were switched off with since last asked: the modes cancelled.
fn cancelled(w: &mut World, c: u32) -> Vec<String> {
    std::mem::take(&mut w.creature_data_mut(c).blend_tree_changes)
        .into_iter()
        .map(|t| t.tree)
        .collect()
}

/// Puts `c` in combat.
fn into_combat(w: &mut World, c: u32) {
    w.creature_data_mut(c).combat.set_state(CombatState::InCombat);
}

/// Data whose every placeable has a 20 m walk patch about it, so that a placeable on a door's cells covers the place a
/// path was barred at (`CCCreature::PathBlocker` 0x006A7E10's cover test).
struct Covering;

impl crate::world::game::Data for Covering {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn walk_patch(&self, _: i32, _: i32) -> Option<crate::ai::pathfinding::placeable_patch::WalkPatch> {
        Some(crate::ai::pathfinding::placeable_patch::WalkPatch {
            columns: 20,
            rows: 20,
            cell: 1.0,
            base: Vec2::new(-9.5, -9.5),
            padding: 0.0,
            cells: vec![0; 400],
        })
    }
}

static COVERING: Covering = Covering;

// The use's and the move to an object's walks.

/// A use of `target` with action 0 and float 5 `timeout`.
fn use_of(target: u32, timeout: f32) -> CommandData {
    CommandData {
        kind: USE_OBJECT,
        ints: vec![0],
        floats: vec![0.0, 0.0, 0.0, 0.0, 0.0, timeout],
        objects: vec![target],
        ..CommandData::default()
    }
}

/// A move to the placeable `target` with float 5 `timeout` (`MoveToObjectStart` 0x00746F00: sub-action 4 alone).
fn move_to_placeable(target: u32, timeout: f32) -> CommandData {
    CommandData {
        kind: MOVE_TO_OBJECT,
        ..use_of(target, timeout)
    }
}

/// A move to `target` within float 0 `range`, float 5 `timeout`.
fn move_to_object(target: u32, range: f32, timeout: f32) -> CommandData {
    CommandData {
        kind: MOVE_TO_OBJECT,
        floats: vec![range, 0.0, 0.0, 0.0, 0.0, timeout],
        objects: vec![target],
        ..CommandData::default()
    }
}

/// A body that answers a use spot at (2, 0).
fn spot_body() -> Bare {
    Bare {
        spot: Some(Vec2::new(2.0, 0.0)),
        ..Bare::default()
    }
}

/// A placeable that can be used (alive, its state's actions the default 0) at `at`, and a user of `kind` at the origin
/// with `command` toward it queued: (world, user, placeable).
fn use_fixture(kind: ObjectType, at: Vec3, command: impl Fn(u32) -> CommandData) -> (World, u32, u32) {
    let (mut w, area) = world();
    let user = w.add(kind, "u", "u", area, Vec3::ZERO);
    set_health(&mut w, user, 10.0);
    let target = w.add(ObjectType::Placeable, "p", "p", area, at);
    if let Some(h) = w.placeable_mut(target) {
        h.durability.health = 1;
    }
    queue(&mut w, user, command(target));
    (w, user, target)
}

/// A live creature at the origin with a use of a new object of `kind` at `at` queued: (world, user, target).
fn using(kind: ObjectType, at: Vec3) -> (World, u32, u32) {
    let (mut w, area, c) = live();
    let target = w.add(kind, "t", "t", area, at);
    queue(&mut w, c, use_of(target, 0.0));
    (w, c, target)
}

/// The use's walk stepped over `grid` until its path is walked, at most 50 updates: the walk.
fn use_walk_begun(w: &mut World, c: u32, host: &mut Bare, grid: &mut WalkGrid) -> Option<ApproachMelee> {
    for i in 0..50 {
        step_on(w, host, c, i as f32 * 0.05, grid);
        if let Some(u) = use_walk(w, c).cloned() {
            return Some(u);
        }
        if w.finished(c) {
            return None;
        }
    }
    None
}

/// A walk to a placeable at (3, 0) whose spot the body answers at (2, 0), its creature's command `command`, stepped
/// until its path is walked: the world, the walker, the placeable, the body, the grid and the time reached.
fn walking_to_placeable(command: impl Fn(u32) -> CommandData) -> (World, u32, u32, Bare, WalkGrid, f32) {
    let (mut w, c, p) = use_fixture(ObjectType::Creature, Vec3::new(3.0, 0.0, 0.0), command);
    let mut host = spot_body();
    let mut grid = open_ground();
    let mut now = 0.0;
    while use_walk(&w, c).is_none() {
        assert!(now < 2.5 && !w.finished(c), "fixture: the walk begins");
        step_on(&mut w, &mut host, c, now, &mut grid);
        now += 0.05;
    }
    (w, c, p, host, grid, now)
}

/// [`walking_to_placeable`] for a use.
fn use_walking() -> (World, u32, u32, Bare, WalkGrid, f32) {
    walking_to_placeable(|t| use_of(t, 0.0))
}

// The flight.

/// A creature at `at` whose orientation vector is `facing`, in a world of its own.
fn flyer(at: Vec3, facing: Vec3) -> (World, u32) {
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "c", w.module(), at);
    let o = w.place_mut(c).unwrap();
    o.position = at;
    o.orientation = facing;
    (w, c)
}

/// A place at `position` with the bearing `facing` (degrees).
fn place(position: Vec3, facing: f32) -> Location {
    Location {
        position,
        facing,
        orientation: None,
        ..Location::default()
    }
}

/// [`fly_at`] with the straight-walk test answered by `walks`, every turn clip had and no clip events.
fn fly_with(w: &World, c: u32, to: &Location, skip_walk_test: bool, personal_space: f32, walks: bool) -> Fly {
    fly_at(
        w,
        c,
        to,
        skip_walk_test,
        personal_space,
        &|_, _| walks,
        &|_| true,
        &|_| None,
    )
}

/// The clip and the facing of a flight that plays.
fn clip_and_facing(f: Fly) -> (i32, f32) {
    match f {
        Fly::Play { clip, facing, .. } => (clip, facing),
        other => panic!("a flight plays, not {other:?}"),
    }
}

/// A Fly command to `position` turned to `toward` (its vector 1), its flag 0 (skip the straight-walk test) as given.
fn fly_to(position: Vec3, toward: Vec3, skip_walk_test: bool) -> CommandData {
    CommandData {
        kind: FLY,
        flags: vec![skip_walk_test],
        location: Some(Location {
            position,
            orientation: Some(toward),
            ..Location::default()
        }),
        ..CommandData::default()
    }
}

/// The animation table naming the flight's two clips, so that their play is a valid one (`GdaTables::HasAnimName`
/// 0x005CAAF0).
const FLY_ROWS: Tables = Tables {
    strings: &[
        (crate::tables::anim_base::ID, "AnimName", FLY_CLIP, "fly"),
        (crate::tables::anim_base::ID, "AnimName", FLY_TURN_CLIP, "fly_turn"),
    ],
    ..Tables::NONE
};

/// The seconds of a body's flight clips.
const FLY_SECONDS: f32 = 2.0;

/// A body with the flight's two clips.
fn fly_body() -> Bare {
    let mut body = Bare::default();
    body.clips.insert(FLY_CLIP, FLY_SECONDS);
    body.clips.insert(FLY_TURN_CLIP, FLY_SECONDS);
    body
}

/// [`step`] with the flight's clips named.
fn fly_step(w: &mut World, host: &mut Bare, c: u32, now: f32) {
    step_with_tables(w, host, c, now, Some(&FLY_ROWS))
}

/// A live creature at the origin facing +y with `command` queued.
fn flier(command: CommandData) -> (World, u32) {
    let (mut w, c) = mover(command);
    w.place_mut(c).unwrap().orientation = Vec3::Y;
    (w, c)
}

// The jumps.

/// A jump to `position` in `area` facing `orientation`.
fn jump_to(area: u32, position: Vec3, orientation: Vec3) -> CommandData {
    CommandData {
        kind: JUMP_TO_LOCATION,
        location: Some(Location {
            area,
            position,
            facing: 0.0,
            orientation: Some(orientation),
        }),
        ..CommandData::default()
    }
}

/// A live creature at the origin with a jump queued to `position` facing `orientation` in its own area (or in `area`
/// where given).
fn jumping_to_location(position: Vec3, orientation: Vec3, area: Option<u32>) -> (World, u32) {
    let (mut w, own, c) = live();
    queue(&mut w, c, jump_to(area.unwrap_or(own), position, orientation));
    (w, c)
}

/// A live creature at the origin with a jump queued to a new object of `kind` at `at` in its area: (world, creature,
/// target).
fn jumping(kind: ObjectType, at: Vec3) -> (World, u32, u32) {
    let (mut w, area, c) = live();
    let target = w.add(kind, "t", "t", area, at);
    queue(&mut w, c, jump_to_object(vec![target]));
    (w, c, target)
}

/// A jump to `objects`' first.
fn jump_to_object(objects: Vec<u32>) -> CommandData {
    CommandData {
        kind: JUMP_TO_OBJECT,
        objects,
        ..CommandData::default()
    }
}

/// `c` bound to a new creature, each one's sync record at a running rate: the partner.
fn paired(w: &mut World, c: u32) -> u32 {
    let area = w.place(c).unwrap().area;
    let partner = creature(w, area, 0, Vec3::new(9.0, 9.0, 0.0));
    w.sync_align_mut(c).unwrap().partner = Some(partner);
    let r = w.sync_align_mut(c).unwrap().record_mut();
    (r.creature, r.rate) = (Some(partner), 3.0);
    let r = w.sync_align_mut(partner).unwrap().record_mut();
    (r.creature, r.rate) = (Some(c), 3.0);
    assert!(w.sync_rate_runs(c) && w.sync_rate_runs(partner), "fixture: paired");
    partner
}

/// A body with a movement path under way, whose safe spot for a jump is `landing`.
fn on_a_path(landing: Option<Vec3>) -> Bare {
    let mut host = Bare {
        landing,
        ..Bare::default()
    };
    host.controller.path = vec![Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0)];
    host
}

// The walks on the stage.

/// Where the stage's walker starts and where it is sent.
const START: Vec3 = Vec3::new(5.0, 10.0, 0.0);
const GOAL: Vec3 = Vec3::new(9.0, 10.0, 0.0);
/// The walker's walking speed, metres a second: its appearance's `Game_WalkSpeed`, which `GetSpeed` (0x00A63120) reads.
const WALK_SPEED: f32 = 2.0;
/// The tables of a walker that walks at [`WALK_SPEED`].
const WALKING: Tables = Tables {
    floats: &[(
        crate::tables::apr_base::ID,
        "Game_WalkSpeed",
        crate::test_support::ANY,
        WALK_SPEED,
    )],
    ..Tables::NONE
};
/// The tables of a walker whose walking speed is 0: it never leaves its place.
const STANDING: Tables = Tables {
    floats: &[(
        crate::tables::apr_base::ID,
        "Game_WalkSpeed",
        crate::test_support::ANY,
        0.0,
    )],
    ..Tables::NONE
};
/// How near its place a walk that arrived has put its creature, metres: the search may move the goal to the nearest
/// free spot of the grid's half-metre cells.
const ARRIVED_WITHIN: f32 = 0.5;
/// How near the way it walked a creature faces at its walk's end, degrees.
const FACED_WITHIN: f32 = 1.0;
/// The most frames a case waits for a walk's end.
const MOST_FRAMES: usize = 400;

/// A walk grid of open ground, 20 m a side in half-metre cells.
fn open_field() -> WalkGrid {
    let side = 40;
    WalkGrid::test_grid(vec![0u8; (side * side) as usize], side)
}

/// A stage on open ground with a creature at [`START`] that walks at [`WALK_SPEED`]: drawn ([`Stage::animate`]) or
/// taken out of the scene.
fn walker(drawn: bool) -> (Stage, u32) {
    let mut s = Stage::new();
    s.give_ground(open_field());
    let c = s.creature(START);
    s.data = Some(&WALKING);
    if drawn {
        s.animate(c);
    } else {
        s.hide(c);
    }
    (s, c)
}

/// A move to `to` queued on `c`, with no facing asked there: a zero orientation vector, as a click's move has.
fn send(s: &mut Stage, c: u32, to: Vec3) {
    let location = Location {
        area: s.area,
        position: to,
        facing: 0.0,
        orientation: Some(Vec3::ZERO),
    };
    s.w.add_command(
        c,
        CommandData {
            kind: MOVE_TO_LOCATION,
            location: Some(location),
            ..CommandData::default()
        },
    );
}

/// Frames until `c` has no command under way, at most [`MOST_FRAMES`]: how many passed.
fn until_over(s: &mut Stage, c: u32) -> usize {
    for frame in 1..=MOST_FRAMES {
        s.frame(FRAME_MS);
        if s.current(c) == 0 {
            return frame;
        }
    }
    panic!("the command never ended: {:?}", s.w.place(c).unwrap().position);
}

/// Frames until `c`'s command is finished (its list run empty), at most [`MOST_FRAMES`].
fn until_finished(s: &mut Stage, c: u32) {
    for _ in 0..MOST_FRAMES {
        s.frame(FRAME_MS);
        if s.w.finished(c) {
            return;
        }
    }
    panic!("the command never finished");
}

/// The COMMAND_COMPLETE events queued to `c`, taken off the queue.
fn complete_events(s: &mut Stage, c: u32) -> Vec<EventData> {
    let mut events = s.queued();
    events.retain(|(to, e)| *to == c && e.kind == COMMAND_COMPLETE);
    events.into_iter().map(|(_, e)| e).collect()
}

/// How far `c` is from `from` over the ground, metres.
fn away(s: &Stage, c: u32, from: Vec3) -> f32 {
    s.w.place(c).unwrap().position.xy().distance(from.xy())
}

/// Frames of a walker that stands (no speed), its AI level kept above 1, until its move has ended: how many passed.
fn stood_until_over(s: &mut Stage, c: u32) -> usize {
    let mut frames = 0;
    while s.current(c) != 0 || frames == 0 {
        s.w.activity_mut(c).unwrap().ai_level.level = COUNTED_LEVEL;
        s.frame(FRAME_MS);
        frames += 1;
        assert!(frames < MOST_FRAMES, "the move never failed");
    }
    frames
}

/// The places a walk through places goes through, 3 m apart along the walker's line from where it starts.
const PLACES: [Vec3; 3] = [
    Vec3::new(8.0, 10.0, 0.0),
    Vec3::new(11.0, 10.0, 0.0),
    Vec3::new(14.0, 10.0, 0.0),
];

/// A walk through [`PLACES`] queued on `c`, not looping, from the first.
fn walk_through(s: &mut Stage, c: u32) {
    let area = s.area;
    s.w.add_command(
        c,
        CommandData {
            kind: MOVE_TO_POINTS,
            locations: PLACES
                .iter()
                .map(|&position| Location {
                    area,
                    position,
                    facing: 0.0,
                    orientation: None,
                })
                .collect(),
            ..CommandData::default()
        },
    );
}

/// A MoveToMultiLocations command (type 22, `CommandMoveToMultiLocations` 0x00673280) through two places.
fn through_points() -> CommandData {
    CommandData {
        kind: MOVE_TO_POINTS,
        ints: vec![0, 0, 0, 0, 2, 0, 0],
        locations: [2.0, 3.0]
            .iter()
            .map(|x| Location {
                position: Vec3::new(*x, 0.0, 0.0),
                ..Location::default()
            })
            .collect(),
        flags: vec![false; 16],
        ..CommandData::default()
    }
}

// The turns.

/// A script facing a quarter turn away from the way a new creature faces.
const QUARTER: f32 = 90.0;

/// The way CommandTurn's facing asks the creature to face.
fn way(facing: f32) -> Vec3 {
    command_turn(facing).vectors[0]
}

/// `AddCommand(c, CommandTurn(facing))`.
fn turn(s: &mut Stage, c: u32, facing: f32) {
    let command = s.cmd(c, COMMAND_TURN, &[F(facing)]).remove(0);
    s.give(c, &command);
}

/// The degrees between the way the creature's body faces and `way`.
fn off(s: &Stage, c: u32, way: Vec3) -> f32 {
    s.bodies[&c].controller.orientation.angle_between_unit_degrees(way)
}

/// A creature with the effect flag that forbids it to turn.
fn forbid_turning(w: &mut World, c: u32) {
    w.effects_mut(c).unwrap().push(EffectData {
        flags: FLAG_TURN_DISABLED,
        ..EffectData::default()
    });
}

/// A live creature at the origin with a turn command queued whose vectors are `vectors`.
fn turning_to(vectors: Vec<Vec3>) -> (World, u32) {
    mover(CommandData {
        kind: TURN,
        vectors,
        ..CommandData::default()
    })
}

/// A location of no area whose orientation vector is `v`.
fn oriented(v: Vec3) -> Location {
    Location {
        area: OBJECT_INVALID,
        position: Vec3::ZERO,
        facing: 0.0,
        orientation: Some(v),
    }
}

/// What the move's last turn (`Turn` 0x007A6BA0) answers for `c` facing `facing` toward `l`'s orientation.
fn turn_answer(w: &mut World, c: u32, l: &Location, facing: f32) -> TurnRun {
    match l.turn() {
        Some(way) => turn_toward_run(w, &NoTables, c, way, facing),
        None => TurnRun::Done,
    }
}

// The conversation's walk.

/// A live creature at the origin with a conversation queued with a new placeable at `at` of interaction radius `radius`
/// and orientation `orientation`: (world, speaker, target).
fn talker(at: Vec3, radius: f32, orientation: Vec3) -> (World, u32, u32) {
    let (mut w, area, c) = live();
    let t = w.add(ObjectType::Placeable, "t", "t", area, at);
    if let Some(h) = w.placeable_mut(t) {
        h.durability.health = 10;
    }
    let o = w.place_mut(t).unwrap();
    o.interaction_radius = radius;
    o.orientation = orientation;
    queue(
        &mut w,
        c,
        CommandData {
            kind: START_CONVERSATION,
            objects: vec![t],
            strings: vec!["d".to_string()],
            ..CommandData::default()
        },
    );
    (w, c, t)
}
