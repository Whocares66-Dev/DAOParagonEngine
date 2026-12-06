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

use super::*;
use crate::ai::in_way::Blocked;
use crate::ai::movement::Motion;
use crate::ai::movement::movement_controller::MovementController;
use crate::ai::multi_move::{EVENT_REACHED, PASS_RADIUS};
use crate::ai::pathfinding::grid::WalkGrid;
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

/// The COMMAND_COMPLETEs queued to `c`, taken: (type, result).
fn ends(w: &mut World, c: u32) -> Vec<(i32, i32)> {
    events(w)
        .into_iter()
        .filter(|e| e.0 == c && e.1 == COMMAND_COMPLETE)
        .map(|e| (e.3[0], e.3[1]))
        .collect()
}

/// The COMMAND_COMPLETEs of `c` once the owner's next step's head has ended a finished command.
fn ended(w: &mut World, c: u32) -> Vec<(i32, i32)> {
    w.advance_step(&crate::game::NoTables);
    ends(w, c)
}

/// The COMMAND_COMPLETEs of this step and the next: a failure ends in its own step, a success at the next.
fn ends_by_next(w: &mut World, c: u32) -> Vec<(i32, i32)> {
    let mut all = ends(w, c);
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

/// A live creature at the origin (the bare body's place) with `command` queued.
fn mover(command: CommandData) -> (World, u32) {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    set_health(&mut w, c, 10.0);
    w.add_command(c, command);
    events(&mut w);
    (w, c)
}

/// An object of `kind` (no creature) at the origin with `command` queued.
fn thing_with(kind: ObjectType, command: CommandData) -> (World, u32) {
    let (mut w, area) = world();
    let p = w.add(kind, "p", "p", area, Vec3::ZERO);
    w.add_command(p, command);
    events(&mut w);
    (w, p)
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
    w.add_command(user, command(target));
    events(&mut w);
    (w, user, target)
}

/// A live creature at the origin with a use of a new object of `kind` at `at` queued: (world, user, target).
fn using(kind: ObjectType, at: Vec3) -> (World, u32, u32) {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    set_health(&mut w, c, 10.0);
    let target = w.add(kind, "t", "t", area, at);
    w.add_command(c, use_of(target, 0.0));
    events(&mut w);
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
    let mut host = Bare {
        spot: Some(Vec2::new(2.0, 0.0)),
        ..Bare::default()
    };
    let mut grid = open_ground();
    let mut now = 0.0;
    while use_walk(&w, c).is_none() {
        assert!(now < 2.5 && !w.finished(c), "fixture: the walk begins");
        step_on(&mut w, &mut host, c, now, &mut grid);
        now += 0.05;
    }
    (w, c, p, host, grid, now)
}

/// When a creature's melee attack is at an object that is no creature (an attackable placeable), it shall walk to the
/// object's spot as a use does, drawing its weapons, and then prepare its blow; it does not fail for want of a ring.
/// [`CSSubActionHandler::ApproachMelee` 0x007AA560: a ring place only of a creature (`GetCreature`), else the target's
/// slot 0x98 (`CCPlaceable::MeleeRingSpot` 0x0074F240); `Commands::AttackStart` 0x00742FD0: sub-action 4 with int 2 1, then
/// sub-action 50]
#[test]
fn a_melee_attack_at_a_placeable_walks_to_its_spot() {
    let attack = |t: u32| CommandData {
        kind: crate::game::commands::ATTACK,
        objects: vec![t],
        ..CommandData::default()
    };
    let (w, c, p, _, _, _) = walking_to_placeable(attack);
    let walk = use_walk(&w, c).expect("the walk to the spot");
    assert_eq!((walk.target, walk.mode, walk.spot.xy()), (p, 1, Vec2::new(2.0, 0.0)));
    assert!(matches!(
        steps(&w, c)[..],
        [SubAction::ApproachMelee(_), SubAction::AttackPrepare(order)] if order.target == p
    ));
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

/// A live creature at the origin with a jump queued to `position` facing `orientation` in its own area (or in `area`
/// where given).
fn jumping_to_location(position: Vec3, orientation: Vec3, area: Option<u32>) -> (World, u32) {
    let (mut w, own) = world();
    let c = creature(&mut w, own, 0, Vec3::ZERO);
    set_health(&mut w, c, 10.0);
    w.add_command(
        c,
        CommandData {
            kind: JUMP_TO_LOCATION,
            location: Some(Location {
                area: area.unwrap_or(own),
                position,
                facing: 0.0,
                orientation: Some(orientation),
            }),
            ..CommandData::default()
        },
    );
    events(&mut w);
    (w, c)
}

/// [`jumping_to_location`] to a location in a second area: (world, creature, that area).
fn jumping_elsewhere(at: Vec3, orientation: Vec3) -> (World, u32, u32) {
    let (mut w, _) = world();
    let elsewhere = w.add(ObjectType::Area, "elsewhere", "elsewhere", w.module(), Vec3::ZERO);
    let own = w.place(w.hero()).unwrap().area;
    let c = creature(&mut w, own, 0, Vec3::ZERO);
    set_health(&mut w, c, 10.0);
    w.add_command(
        c,
        CommandData {
            kind: JUMP_TO_LOCATION,
            location: Some(Location {
                area: elsewhere,
                position: at,
                facing: 0.0,
                orientation: Some(orientation),
            }),
            ..CommandData::default()
        },
    );
    events(&mut w);
    (w, c, elsewhere)
}

/// A live creature at the origin with a jump queued to a new object of `kind` at `at` in its area: (world, creature,
/// target, area).
fn jumping(kind: ObjectType, at: Vec3) -> (World, u32, u32, u32) {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    set_health(&mut w, c, 10.0);
    let target = w.add(kind, "t", "t", area, at);
    w.add_command(
        c,
        CommandData {
            kind: JUMP_TO_OBJECT,
            objects: vec![target],
            ..CommandData::default()
        },
    );
    events(&mut w);
    (w, c, target, area)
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
        Some(way) => turn_toward_run(w, &crate::game::NoTables, c, way, facing),
        None => TurnRun::Done,
    }
}

// The conversation's walk.

/// A live creature at the origin with a conversation queued with a new placeable at `at` of interaction radius `radius`
/// and orientation `orientation`: (world, speaker, target).
fn talker(at: Vec3, radius: f32, orientation: Vec3) -> (World, u32, u32) {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    set_health(&mut w, c, 10.0);
    let t = w.add(ObjectType::Placeable, "t", "t", area, at);
    if let Some(h) = w.placeable_mut(t) {
        h.durability.health = 10;
    }
    let o = w.place_mut(t).unwrap();
    o.interaction_radius = radius;
    o.orientation = orientation;
    w.add_command(
        c,
        CommandData {
            kind: START_CONVERSATION,
            objects: vec![t],
            strings: vec!["d".to_string()],
            ..CommandData::default()
        },
    );
    events(&mut w);
    (w, c, t)
}

// Moves by an owner that is no creature.

/// When a move (to a location, through places, to an object, a flight) starts on an object that is no creature, the
/// owner's step shall end it with success at the next step, nothing moved. [MoveToLocationStart 0x00745661,
/// MoveToPointsStart 0x007457F7, MoveToObjectStart 0x00746F42, FlyStart 0x00742C60, StepCommands 0x0073D320]
#[test]
fn a_move_by_an_object_that_is_no_creature_ends_with_success_at_the_next_step() {
    // (case, the command, the command's type)
    let cases: [(&str, CommandData, i32); 4] = [
        (
            "a move to a location, flag 10 set",
            move_here(Vec3::X, 0, &[FLAG_DEACTIVATE]),
            MOVE_TO_LOCATION,
        ),
        ("a walk through places", through_points(), MOVE_TO_POINTS),
        ("a move to an object", move_to_object(GONE, 1.0, 0.0), MOVE_TO_OBJECT),
        ("a flight", fly_to(Vec3::new(0.0, 5.0, 0.0), Vec3::Y, true), FLY),
    ];
    for (case, command, kind) in cases {
        let (mut w, p) = thing_with(ObjectType::Placeable, command);
        step_on(&mut w, &mut Bare::default(), p, 0.0, &mut open_ground());
        assert!(steps(&w, p).is_empty(), "{case}: no sub-action");
        assert!(w.finished(p), "{case}");
        let place = w.place(p).unwrap();
        assert_eq!(place.position, Vec3::ZERO, "{case}");
        assert!(!w.activity(p).unwrap().deactivating, "{case}: flag 10 marks nothing");
        assert!(!place.placement.manual, "{case}");
        assert!(ends(&mut w, p).is_empty(), "{case}: not ended in its own step");
        assert_eq!(ended(&mut w, p), [(kind, SUCCESSFUL)], "{case}");
    }
}

/// When a creature's move to an object is started with an object 0 that names no object, the owner's step shall
/// immediately add no sub-action, so the move ends with success at the next step, nothing walked. [MoveToObjectStart
/// 0x00747082, StepCommands 0x0073D320]
#[test]
fn a_creatures_move_to_an_object_that_is_gone_ends_with_success_at_the_next_step() {
    let (mut w, c) = mover(move_to_object(GONE, 1.0, 0.0));
    step_on(&mut w, &mut Bare::default(), c, 0.0, &mut open_ground());
    assert!(steps(&w, c).is_empty(), "no walk");
    assert_eq!(ended(&mut w, c), [(MOVE_TO_OBJECT, SUCCESSFUL)]);
}

// A move to a location: its start, its walk's first run, its last turn.

/// When a move with a delay in its int 0 starts, its walk shall set off only after the owner's steps have waited out
/// the delay, the first walk's run coming at the step after the wait ran out. [MoveToLocationStart 0x007456B5 (the wait
/// first, sub-action 36), Wait 0x007A20C0, RunCurrentCommand 0x0073CB60]
#[test]
fn a_move_with_a_delay_sets_off_only_once_its_owner_has_waited_it_out() {
    /// The most steps of 50 ms the delay's wait of 300 ms takes, its first run's included.
    const DELAY_STEPS: usize = 7;
    // (case, the move's delay in ms): its sub-actions are the delay's wait, the walk and the turn
    let lists = [("a group move's member", 300), ("no delay", 0)];
    let (w, c) = mover(move_here(Vec3::X, 0, &[]));
    for (case, delay) in lists {
        let list = started(&w, &crate::game::NoTables, c, &move_here(Vec3::X, delay, &[]));
        let kinds: Vec<u32> = list.iter().map(|e| e.action.number()).collect();
        assert_eq!(kinds, [crate::game::commands::SUBACTION_WAIT, 14, 42], "{case}");
        assert!(
            matches!(list[0].action, SubAction::Wait { ms } if ms == delay),
            "{case}"
        );
    }
    // Waiting: the move under way, nothing walked, weapons and modes untouched; set off at the step after the wait.
    let delayed = |at: Vec3| {
        let mut command = move_order(at, &[]);
        command.ints[crate::game::party::follow::MOVE_DELAY] = 300;
        let (mut w, c) = mover(command);
        w.creature_data_mut(c).modal = vec![5];
        (w, c)
    };
    let wait_out = |w: &mut World, host: &mut Bare, c: u32| {
        let mut quiet = true;
        for i in 0..DELAY_STEPS {
            if !waiting_to_set_off(w, c) {
                return quiet;
            }
            quiet &= host.weapon_modes.is_empty() && cancelled(w, c).is_empty() && ends(w, c).is_empty();
            assert_eq!(
                w.under_way(c).map(|q| q.kind),
                Some(MOVE_TO_LOCATION),
                "under way while it waits"
            );
            // In combat by the time the delay is out: the mode is still the start's.
            into_combat(w, c);
            step_with(w, host, c, 10.0 + 0.05 * (i + 1) as f32, None, Some(&NO_GROUND));
        }
        panic!("the delay never ran out");
    };
    let (mut w, c) = delayed(Vec3::new(3.0, 0.0, 0.0));
    let mut host = Bare::default();
    step_with(&mut w, &mut host, c, 10.0, None, Some(&NO_GROUND));
    assert!(waiting_to_set_off(&w, c), "the walk put off");
    assert_eq!(
        w.orders(c).unwrap().sub_actions.entries()[0].length_ms,
        300,
        "the wait's length, its int 0"
    );
    assert!(wait_out(&mut w, &mut host, c), "nothing while it waits");
    step_with(&mut w, &mut host, c, 11.0, None, Some(&NO_GROUND));
    assert_eq!(host.weapon_modes, [2], "the start's mode, out of combat");
    assert_eq!(cancelled(&mut w, c), ["t5"]);
    // A delayed move whose owner is in its band arrives with neither once the delay is out.
    let (mut w, c) = delayed(Vec3::new(0.03, 0.0, 0.0));
    let mut host = Bare::default();
    step_with(&mut w, &mut host, c, 10.0, None, Some(&NO_GROUND));
    wait_out(&mut w, &mut host, c);
    step_with(&mut w, &mut host, c, 11.0, None, Some(&NO_GROUND));
    assert!(host.weapon_modes.is_empty() && cancelled(&mut w, c).is_empty());
    assert!(searching(&w, c).is_none() && !walking(&w, c));
    assert_eq!(ends_by_next(&mut w, c), [(MOVE_TO_LOCATION, SUCCESSFUL)]);
    // With no delay the walk runs in the start's step: with no grid its search fails at once.
    let (mut w, c) = mover(move_order(Vec3::new(3.0, 0.0, 0.0), &[]));
    step(&mut w, &mut Bare::default(), c, 10.0);
    assert!(!waiting_to_set_off(&w, c));
    assert!(w.under_way(c).is_none(), "the walk ran in the start's step");
}

/// When a move's walk first runs with its owner in its band (the floats clamped), the walk shall immediately answer
/// arrived: no path, no weapon state, no mode cancelled. [MoveToLocation 0x007A9B53..0x007A9B66, WithinBand 0x007A3090
/// (float 0 + 0.05, float 1 - 0.05), ClampRangeFloats 0x007A2270]
#[test]
fn a_moves_walk_whose_owner_is_in_its_band_arrives_without_a_walk() {
    // (case, the place, floats 0 and 1)
    let cases: [(&str, Vec3, &[f32]); 4] = [
        ("no floats: within 0.05", Vec3::new(0.04, 0.0, 0.0), &[]),
        ("at float 0", Vec3::new(3.0, 0.0, 0.0), &[3.0]),
        (
            "within float 0 + 0.05, past float 1",
            Vec3::new(0.0, 2.04, 0.0),
            &[2.0, 1.0],
        ),
        (
            "a negative float 0 clamped to 0 and raised to float 1",
            Vec3::new(0.5, 0.0, 0.0),
            &[-1.0, 0.5],
        ),
    ];
    for (case, at, floats) in cases {
        let (mut w, c) = moder(at, floats);
        let mut host = Bare::default();
        step_with(&mut w, &mut host, c, 0.0, None, Some(&NO_GROUND));
        assert!(
            searching(&w, c).is_none() && !walking(&w, c),
            "{case}: no search, no walk"
        );
        assert!(host.controller.path.is_empty(), "{case}");
        assert!(host.weapon_modes.is_empty(), "{case}: no weapon state");
        assert!(cancelled(&mut w, c).is_empty(), "{case}: no mode cancelled");
        assert_eq!(ends_by_next(&mut w, c), [(MOVE_TO_LOCATION, SUCCESSFUL)], "{case}");
    }
}

/// If a move's walk first runs with its owner outside its band and no walk grid, then the walk shall end its command
/// with a result other than success. [MoveToLocation 0x007A9B66, WithinBand 0x007A3090, MoveUpdate 0x007A9130]
#[test]
fn a_moves_walk_whose_owner_is_outside_its_band_with_no_ground_does_not_succeed() {
    // (case, the place, floats 0 and 1)
    let cases: [(&str, Vec3, &[f32]); 3] = [
        ("past 0.05 with no floats", Vec3::new(0.06, 0.0, 0.0), &[]),
        ("past float 0 + 0.05", Vec3::new(1.2, 0.0, 0.0), &[1.0]),
        ("nearer than float 1 - 0.05", Vec3::new(0.5, 0.0, 0.0), &[3.0, 1.0]),
    ];
    for (case, at, floats) in cases {
        let (mut w, c) = mover(move_order(at, floats));
        step(&mut w, &mut Bare::default(), c, 0.0);
        let ended = ends_by_next(&mut w, c);
        assert_eq!(ended.len(), 1, "{case}");
        assert_ne!(ended[0].1, SUCCESSFUL, "{case}: no way, so not arrived");
    }
}

/// When a move's walk sets off (its first run, outside its band), the body shall immediately be told the weapon state
/// of the mode its start stored, once: 2 (sheathe) out of combat, 1 (draw) in combat. [MoveToLocation 0x007A9B74..
/// 0x007A9B7E, GetMovementMode 0x00745250 called at 0x007456FB]
#[test]
fn a_moves_walk_that_sets_off_tells_the_body_the_starts_weapon_state_once() {
    // (case, in combat, the mode)
    let cases = [("out of combat: sheathe", false, 2), ("in combat: draw", true, 1)];
    for (case, combat, mode) in cases {
        let (mut w, c) = mover(move_order(Vec3::new(4.0, 0.0, 0.0), &[]));
        if combat {
            into_combat(&mut w, c);
        }
        let mut host = Bare::default();
        step(&mut w, &mut host, c, 0.0);
        assert_eq!(host.weapon_modes, [mode], "{case}");
    }
    // The later runs set none.
    let (mut w, c) = mover(move_order(Vec3::new(4.0, 0.0, 0.0), &[]));
    let mut grid = open_ground();
    let mut host = Bare::default();
    for i in 0..10 {
        step_on(&mut w, &mut host, c, i as f32 * 0.05, &mut grid);
    }
    assert_eq!(w.under_way(c).map(|q| q.kind), Some(MOVE_TO_LOCATION), "walking");
    assert_eq!(host.weapon_modes.len(), 1, "the first run's alone");
}

/// When a move's walk sets off, the owner's step shall immediately switch off the modes whose AutoCancel has bit 0, and
/// never again at the walk's later runs. [MoveToLocation 0x007A9B83..0x007A9B96 (CheckModalAbilities), 0x007A9A10]
#[test]
fn a_moves_walk_that_sets_off_switches_off_the_auto_cancel_modes_once() {
    let (mut w, c) = moder(Vec3::new(4.0, 0.0, 0.0), &[]);
    let mut grid = open_ground();
    let mut host = Bare::default();
    step_with(&mut w, &mut host, c, 0.0, Some(&mut grid), Some(&NO_GROUND));
    assert_eq!(cancelled(&mut w, c), ["t5"]);
    for i in 1..10 {
        step_with(&mut w, &mut host, c, i as f32 * 0.05, Some(&mut grid), Some(&NO_GROUND));
    }
    assert_eq!(w.under_way(c).map(|q| q.kind), Some(MOVE_TO_LOCATION));
    assert!(cancelled(&mut w, c).is_empty(), "the later runs cancel none");
}

/// When a move's walk sets off, its walk shall immediately go to the place on the ground (its z the ground's height),
/// brought float 1 toward the owner, with a band of float 0 less float 1. [MoveToLocation 0x007A9A6C (CCArea::
/// GroundHeight), 0x007A9AAF..0x007A9AEC, PlainApproachGoal 0x007A31C0]
#[test]
fn a_moves_walk_goes_to_its_place_on_the_ground_brought_float_1_toward_its_owner() {
    let (mut w, c) = mover(move_order(Vec3::new(4.0, 0.0, 7.0), &[2.0, 0.5]));
    let mut grid = open_ground();
    let mut host = Bare::default();
    let data = Modes { ground: Some(2.0) };
    for i in 0..50 {
        step_with(&mut w, &mut host, c, i as f32 * 0.05, Some(&mut grid), Some(&data));
        if walking(&w, c) {
            break;
        }
    }
    let walk = front_walk(&w, c).expect("the walk");
    assert_eq!(walk.asked, Some(Vec3::new(4.0, 0.0, 2.0)), "the place on the ground");
    let band = walk.band.expect("the walk's band");
    assert_eq!(band.goal, Vec2::new(3.5, 0.0), "brought float 1 toward the owner");
    assert!((band.float2 - 1.5).abs() < 1e-6, "float 0 - float 1: {}", band.float2);
}

/// When a move to an oriented location has walked or stood in its band, its last turn shall immediately hand the body
/// the orientation, the command under way. [MoveToLocationStart 0x00745764 (sub-action 42, vector 0 the command's
/// vector 1), MoveToLocation 0x007A9B66; with no orientation the move ends at the walk]
#[test]
fn a_move_that_arrives_turns_its_owner_to_the_locations_orientation() {
    // An arrived first run goes on to the turn.
    let (mut w, c) = mover(move_here(Vec3::X, 0, &[]));
    let mut host = Bare::default();
    host.controller.orientation = Vec3::Y;
    step(&mut w, &mut host, c, 0.0);
    assert!(searching(&w, c).is_none());
    assert_eq!(host.controller.turning, Some(Vec3::X), "an arrived first run");
    assert_eq!(w.under_way(c).map(|q| q.kind), Some(MOVE_TO_LOCATION));
    // A walk that arrives at a later run: (case, the location's orientation, the turn asked, whether finished)
    let cases = [
        ("oriented", Vec3::X, Some(Vec3::X), false),
        ("no orientation", Vec3::ZERO, None, true),
    ];
    for (case, orientation, turning, finished) in cases {
        let (mut w, c) = mover(move_here(orientation, 0, &[]));
        assert!(w.start_next(c, &crate::game::NoTables).is_some());
        let mut host = Bare::default();
        host.controller.orientation = Vec3::Y;
        // The walk set off and in its band about the creature's place: its next run arrives.
        for e in w.orders_mut(c).unwrap().sub_actions.entries_mut() {
            if let SubAction::MoveToLocation(step) = &mut e.action {
                step.walk.begun = true;
                step.walk.moving = true;
                step.walk.band = Some(crate::game::approach::Band::ranged(Vec2::ZERO, 1.0, 0.0));
            }
        }
        step(&mut w, &mut host, c, 10.0);
        assert_eq!(host.controller.turning, turning, "{case}");
        assert_eq!(w.finished(c), finished, "{case}");
        assert_eq!(
            crate::game::commands::current_command_type(&w, c),
            MOVE_TO_LOCATION,
            "{case}: current"
        );
        if finished {
            assert_eq!(ended(&mut w, c), [(MOVE_TO_LOCATION, SUCCESSFUL)], "{case}");
        }
    }
}

/// When a move with flag 10 (bDeactivateAtEnd) starts, the owner's step shall immediately mark its owner's deactivation
/// pending, so it answers inactive. [MoveToLocationStart 0x0074576D..0x00745780; without the flag the mark is left as
/// it was]
#[test]
fn a_move_with_its_deactivate_flag_marks_its_owners_deactivation_as_it_starts() {
    // (case, flag 10, the mark before, the mark after)
    let cases = [
        ("flag 10 sets it", true, false, true),
        ("no flag: not set", false, false, false),
        ("no flag: not cleared", false, true, true),
    ];
    for (case, flag, before, after) in cases {
        let flags: &[usize] = if flag { &[FLAG_DEACTIVATE] } else { &[] };
        let (mut w, c) = mover(move_here(Vec3::X, 0, flags));
        w.activity_mut(c).unwrap().deactivating = before;
        assert!(w.start_next(c, &crate::game::NoTables).is_some(), "{case}");
        let o = w.activity(c).unwrap();
        assert_eq!(o.deactivating, after, "{case}");
        if after {
            assert!(!o.is_active(), "{case}: inactive while it walks");
        }
    }
}

/// When a walk is made for a command, it shall run exactly where its data's flag 1 is set: a move to a location by its
/// command's flag 1, a use's walk always. [MoveToLocationStart 0x007456DE (a copy of the command's data),
/// UseObjectStart 0x007459C8 (SetFlag(1, 1))]
#[test]
fn a_walk_runs_exactly_where_its_data_sets_flag_1() {
    // (case, the command, whether it runs)
    let cases = [
        ("a move with the run flag", move_here(Vec3::X, 0, &[FLAG_RUN]), true),
        ("a move without it", move_here(Vec3::X, 0, &[]), false),
        ("a use", use_of(1, 0.0), true),
    ];
    for (case, command, runs) in cases {
        assert_eq!(crate::game::performing::run_flag(&command), runs, "{case}");
    }
}

/// When a conversation's walk first runs with the speaker within its band about the spot (PerSpace + 0.05), the walk
/// shall immediately answer arrived with no search and no weapon state, the talk following. [StartConversationStart
/// 0x00745556, MoveToLocation 0x007A9B66]
#[test]
fn a_conversations_walk_from_within_its_band_arrives_with_no_search() {
    // The spot is the target's place and its facing times (radius 1 + PerSpace 0.6): (0, 0.4), 0.4 from the speaker.
    let (mut w, c, t) = talker(Vec3::new(0.0, 2.0, 0.0), 1.0, Vec3::new(0.0, -1.0, 0.0));
    let mut host = Bare::default();
    host.controller.orientation = Vec3::X;
    step(&mut w, &mut host, c, 0.0);
    assert!(searching(&w, c).is_none(), "no search");
    assert!(
        matches!(steps(&w, c).first(), Some(SubAction::Turn(_) | SubAction::Talk { .. })),
        "the turn or the talk follows"
    );
    assert_eq!(talk_step(&w, c).map(|(target, _)| target), Some(t));
    assert!(host.weapon_modes.is_empty());
}

/// When a conversation's walk first runs with the speaker outside its band, the walk shall immediately search its way
/// and tell the body the weapon state of mode 0, the unset int 2. [StartConversationStart 0x00745556, SetWeaponState
/// 0x007A4FBD]
#[test]
fn a_conversations_walk_from_outside_its_band_searches_and_asks_weapon_state_0() {
    let (mut w, c, _) = talker(Vec3::new(0.0, 5.0, 0.0), 1.0, Vec3::new(0.0, -1.0, 0.0));
    let mut grid = open_ground();
    let mut host = Bare::default();
    step_on(&mut w, &mut host, c, 0.0, &mut grid);
    assert!(searching(&w, c).is_some() || walking(&w, c), "the walk's search");
    assert!(
        talk_step(&w, c).is_some_and(|(_, waited)| !waited),
        "the talk behind it, not begun"
    );
    assert_eq!(host.weapon_modes, [0]);
}

// A walk carried out on the stage.

/// When a creature that is not drawn walks to a place, its move's own runs shall carry it there: it arrives within 0.5
/// m, facing within a degree of the way it walked, and the move ends with success. [MoveUpdate 0x007A9130, 0x007A94EC
/// to 0x007A9521]
#[test]
fn a_walker_not_drawn_is_carried_to_its_place_by_its_moves_own_runs() {
    let (mut s, c) = walker(false);
    send(&mut s, c, GOAL);
    until_over(&mut s, c);
    let o = s.w.place(c).unwrap();
    assert!(away(&s, c, GOAL) < ARRIVED_WITHIN, "{:?}", o.position);
    assert!(
        o.orientation.angle_between(GOAL - START) < FACED_WITHIN,
        "{:?}",
        o.orientation
    );
    assert_eq!(s.completes(c), [(MOVE_TO_LOCATION, SUCCESSFUL)]);
}

/// Whenever a walker is drawn, its move's runs shall never move it: its controller's update in the client pass does,
/// which a body with no movement clips has none of. [MoveUpdate 0x007A94EC (the controller's drawn byte)]
#[test]
fn a_drawn_walker_is_never_moved_by_its_moves_runs() {
    let mut s = Stage::new();
    s.give_ground(open_field());
    let c = s.creature(START);
    s.data = Some(&WALKING);
    send(&mut s, c, GOAL);
    s.frames(20);
    assert_eq!(away(&s, c, START), 0.0);
    assert_eq!(s.current(c), MOVE_TO_LOCATION);
}

/// When a walker not drawn takes an attack target as its move target, the move's run that takes it shall turn the
/// walker toward the target in that same step. [MoveUpdate 0x007A9430 (SetMoveTarget) before the frame at 0x007A9494]
#[test]
fn a_walker_not_drawn_turns_toward_its_new_move_target_in_the_run_that_takes_it() {
    /// How far from east a facing still counts as east, and how far toward the foe one step's turn takes it at least
    /// (the foe lies about 30 degrees off the way).
    const EAST_WITHIN: f32 = 0.05;
    const TURNED_BY: f32 = 0.1;
    let (mut s, c) = walker(false);
    s.bodies.get_mut(&c).unwrap().strafes = true;
    let foe = s.creature(START + Vec3::new(1.5, 0.8, 0.0));
    s.w.place_mut(c).unwrap().orientation = Vec3::X;
    send(&mut s, c, START + Vec3::new(2.0, 0.0, 0.0));
    for _ in 0..MOST_FRAMES {
        if away(&s, c, START) > 0.6 {
            break;
        }
        s.frame(FRAME_MS);
    }
    let before = s.w.place(c).unwrap().orientation;
    assert!(before.y.abs() < EAST_WITHIN, "fixture: facing its way east: {before:?}");
    s.w.creature_data_mut(c).combat.set_attack_target(Some(foe));
    s.w.creature_data_mut(c).combat.set_state(CombatState::InCombat);
    let was = s.w.place(c).unwrap().position;
    for _ in 0..MOST_FRAMES {
        s.frame(FRAME_MS);
        if s.w.place(c).unwrap().position != was {
            break;
        }
    }
    let facing = s.w.place(c).unwrap().orientation;
    assert_eq!(
        s.bodies[&c].controller.move_target,
        Some(foe),
        "the foe is its move target"
    );
    assert!(
        facing.y > TURNED_BY,
        "it turned toward the foe in that step: {facing:?}"
    );
}

/// When a walk's run finds its walker in its band, the move shall stay under way in that step and end with success at
/// the owner's next step. [StepCommands 0x0073D320, WithinBand 0x007A964C; a drawn walker carried in by its one stop
/// clip, FollowPath 0x00A64350, EnterStop 0x00A6AD50]
#[test]
fn a_walk_that_arrives_ends_with_success_at_the_next_step() {
    for (case, drawn) in [("not drawn", false), ("drawn", true)] {
        let (mut s, c) = walker(drawn);
        send(&mut s, c, GOAL);
        until_finished(&mut s, c);
        assert_eq!(
            s.current(c),
            MOVE_TO_LOCATION,
            "{case}: arrived, the command not yet ended"
        );
        assert!(away(&s, c, GOAL) < ARRIVED_WITHIN, "{case}");
        if drawn {
            let stops = &s.clips[&c].stops;
            let [distance] = stops[..] else {
                panic!("one stop clip: {stops:?}");
            };
            assert!(
                distance > 0.0 && distance <= STOP_TRAVEL,
                "begun within its travel of the end: {distance}"
            );
        }
        assert!(complete_events(&mut s, c).is_empty(), "{case}");
        s.frame(FRAME_MS);
        assert_eq!((s.current(c), s.previous(c)), (0, MOVE_TO_LOCATION), "{case}");
        assert_eq!(s.completes(c), [(MOVE_TO_LOCATION, SUCCESSFUL)], "{case}");
    }
}

/// After a hard stop from outside the command drops a walker's path, the walk shall search its goal afresh and walk on,
/// its move ending with success at the place. [MovementController::HardStop 0x00A63AF0, MoveUpdate 0x007A9130]
#[test]
fn a_walk_whose_path_a_hard_stop_dropped_walks_on_to_its_place() {
    /// How far the walker is on its way when it is stopped, metres.
    const ON_ITS_WAY: f32 = 1.0;
    let (mut s, c) = walker(false);
    send(&mut s, c, GOAL);
    let mut frames = 0;
    while away(&s, c, START) < ON_ITS_WAY {
        s.frame(FRAME_MS);
        frames += 1;
        assert!(frames < MOST_FRAMES, "never on its way");
    }
    let controller = &mut s.bodies.get_mut(&c).unwrap().controller;
    controller.clear_path();
    controller.hard_stop();
    until_over(&mut s, c);
    assert!(away(&s, c, GOAL) < ARRIVED_WITHIN);
    assert_eq!(s.completes(c), [(MOVE_TO_LOCATION, SUCCESSFUL)]);
}

/// If a walker above AI level 1 moves under 2 cm an update for over two seconds of updates, then its move shall fail
/// with -4 and its walk be dropped. [MoveUpdate 0x007A97DA..0x007A9830, MoveToLocationEnd 0x00746D60, DropWalk
/// 0x006A2A20: no path, idle, no stop clip]
#[test]
fn a_walker_that_stands_for_two_seconds_fails_with_invalid_path_and_drops_its_walk() {
    /// The frames two seconds of standing take.
    const TWO_SECONDS: usize = (2000.0 / FRAME_MS) as usize;
    for (case, drawn) in [("not drawn", false), ("drawn", true)] {
        let (mut s, c) = walker(drawn);
        s.data = Some(&STANDING);
        send(&mut s, c, GOAL);
        let frames = stood_until_over(&mut s, c);
        assert!(
            frames > TWO_SECONDS,
            "{case}: not before two seconds of standing: {frames} frames"
        );
        assert_eq!(s.completes(c), [(MOVE_TO_LOCATION, INVALID_PATH)], "{case}");
        assert_eq!(away(&s, c, START), 0.0, "{case}");
        s.frame(FRAME_MS);
        let controller = &s.bodies[&c].controller;
        assert!(controller.path.is_empty(), "{case}");
        assert_eq!(controller.motion, Motion::Idle, "{case}");
        if drawn {
            assert!(s.clips[&c].stops.is_empty(), "{case}: no stop clip");
        }
    }
}

/// When a move with its deactivate flag has arrived and ended with success, its end shall leave the owner inactive;
/// the same move without the flag leaves it active. [MoveToLocationEnd 0x00746D60 (the byte +0x421 read before
/// EndShared 0x00746900)]
#[test]
fn a_move_with_its_deactivate_flag_leaves_its_owner_inactive_once_it_has_arrived() {
    // (case, drawn, flag 10, active after)
    let cases = [
        ("not drawn, flagged", false, true, false),
        ("not drawn, not flagged", false, false, true),
        ("drawn, flagged", true, true, false),
        ("drawn, not flagged", true, false, true),
    ];
    for (case, drawn, deactivate, active_after) in cases {
        let (mut s, c) = walker(drawn);
        send(&mut s, c, GOAL);
        s.w.orders_mut(c).unwrap().commands[0].set_flag(FLAG_DEACTIVATE, deactivate);
        until_over(&mut s, c);
        assert!(away(&s, c, GOAL) < ARRIVED_WITHIN, "{case}");
        assert_eq!(s.w.activity(c).unwrap().active, active_after, "{case}");
        assert_eq!(s.completes(c), [(MOVE_TO_LOCATION, SUCCESSFUL)], "{case}");
    }
}

/// If a walk's way is walled off but for a shut door, then the move shall fail with -9 and its COMMAND_COMPLETE name
/// the door as object 2, for a walker drawn or not. [MoveUpdate 0x007A92F8, SendCommandComplete 0x00743EE8, PathBlocker
/// 0x006A7E10]
#[test]
fn a_walk_barred_by_a_shut_door_fails_with_minus_nine_naming_the_door() {
    /// The grid's cell kinds of a wall and of a shut door (`ai/pathfinding/grid.rs`).
    const WALL: u8 = 8;
    const SHUT_DOOR: u8 = 7;
    /// The column of half-metre cells the wall stands on, and the rows of its door about the walker's line.
    const WALL_COLUMN: i32 = 14;
    const DOOR_ROWS: std::ops::RangeInclusive<i32> = 19..=21;
    /// The middle of the door's cells.
    const DOOR: Vec3 = Vec3::new(7.25, 10.25, 0.0);
    for (case, drawn) in [("not drawn", false), ("drawn", true)] {
        let (mut s, c) = walker(drawn);
        s.data = Some(&COVERING);
        let ground = s.w.walk_grid_mut(s.area).unwrap();
        for row in 0..40 {
            let kind = if DOOR_ROWS.contains(&row) { SHUT_DOOR } else { WALL };
            ground.set_kind(row, WALL_COLUMN, kind);
        }
        let door = s.w.add(ObjectType::Placeable, "door", "door", s.area, DOOR);
        send(&mut s, c, GOAL);
        until_over(&mut s, c);
        let ended = complete_events(&mut s, c);
        let [e] = ended.as_slice() else {
            panic!("{case}: {ended:?}");
        };
        assert_eq!(e.data.ints()[..2], [MOVE_TO_LOCATION, PATH_ACTION_REQUIRED], "{case}");
        assert_eq!(e.data.objects()[2], door, "{case}");
        assert!(away(&s, c, GOAL) > 1.0, "{case}: short of the wall");
    }
}

/// Whenever a creature stands in a drawn walker's way, the walker shall wait or search again short of it, its move
/// never failing with -9; once the creature is gone it arrives with success and no blocker. [MoveUpdate 0x007A95DF,
/// HandleCreaturesInTheWay 0x007A3810, ReactToCreatureInTheWay 0x007A3A20, PathBlocker 0x006A7E10]
#[test]
fn a_creature_in_a_drawn_walkers_way_holds_its_move_and_never_fails_it_with_minus_nine() {
    /// Where the creature in the way stands: on the walker's line, halfway.
    const IN_THE_WAY: Vec3 = Vec3::new(7.0, 10.0, 0.0);
    let (mut s, c) = walker(true);
    let blocker = s.creature(IN_THE_WAY);
    send(&mut s, c, GOAL);
    for _ in 0..MOST_FRAMES {
        if matches!(s.bodies[&c].carrying.blocked, Blocked::Waiting(_) | Blocked::Repath) {
            break;
        }
        s.frame(FRAME_MS);
    }
    let blocked = s.bodies[&c].carrying.blocked;
    assert!(
        matches!(blocked, Blocked::Waiting(_) | Blocked::Repath),
        "it waits or searches again: {blocked:?}"
    );
    assert!(away(&s, c, IN_THE_WAY) > 0.0 && s.w.place(c).unwrap().position.x < IN_THE_WAY.x);
    assert!(complete_events(&mut s, c).is_empty(), "its move goes on");
    s.w.destroy(blocker);
    until_over(&mut s, c);
    let ended = complete_events(&mut s, c);
    let [e] = ended.as_slice() else {
        panic!("{ended:?}");
    };
    assert_eq!(e.data.ints()[..2], [MOVE_TO_LOCATION, SUCCESSFUL]);
    assert_eq!(e.data.objects()[2], OBJECT_INVALID);
    assert!(away(&s, c, GOAL) < ARRIVED_WITHIN);
}

/// When a drawn walker's move ends with success, its stop shall play on until its stop clip has run out, then go idle;
/// a walker not drawn is idle when its path ends. [EndShared 0x00746900 (RequestStop 0x00A63AC0),
/// MovementController::Update 0x00A644E0 at 0x00A64589, 0x00A64580]
#[test]
fn a_drawn_walkers_stop_outlasts_its_move_until_its_stop_clip_has_run_out() {
    /// The frames the stop clip plays.
    const CLIP_FRAMES: usize = (STOP_LENGTH_MS as f32 / FRAME_MS) as usize;
    let (mut s, c) = walker(true);
    send(&mut s, c, GOAL);
    until_over(&mut s, c);
    assert_eq!(s.completes(c), [(MOVE_TO_LOCATION, SUCCESSFUL)]);
    assert_eq!(
        s.bodies[&c].controller.motion,
        Motion::Stopping,
        "the settle still plays"
    );
    let mut frames = 0;
    while s.bodies[&c].controller.motion == Motion::Stopping {
        s.frame(FRAME_MS);
        frames += 1;
        assert!(frames <= CLIP_FRAMES, "the stop never ended");
    }
    assert_eq!(s.bodies[&c].controller.motion, Motion::Idle);
    assert!(s.bodies[&c].controller.anim.held().is_none());
    let (mut s, c) = walker(false);
    send(&mut s, c, GOAL);
    until_over(&mut s, c);
    assert_eq!(s.bodies[&c].controller.motion, Motion::Idle, "not drawn");
}

/// When a script clears a drawn walker's move mid-way, the move's end shall drop the walk before the shared end's stop:
/// the walker stands where the clear found it, idle, with no stop clip. [MoveToLocationEnd 0x00746D60, DropWalk
/// 0x006A2A20, EndShared 0x00746900 (RequestStop 0x00A63AC0)]
#[test]
fn a_drawn_walk_cleared_mid_way_stops_where_it_is_with_no_stop_clip() {
    /// How far the walker is on its way when its move is cleared, metres.
    const ON_ITS_WAY: f32 = 1.5;
    let (mut s, c) = walker(true);
    send(&mut s, c, GOAL);
    while away(&s, c, START) < ON_ITS_WAY {
        s.frame(FRAME_MS);
    }
    let there = s.w.place(c).unwrap().position;
    s.clear(c, true);
    s.frames(3);
    assert_eq!(s.previous(c), MOVE_TO_LOCATION);
    assert_eq!(away(&s, c, there), 0.0, "it stands where the clear found it");
    assert_eq!(s.bodies[&c].controller.motion, Motion::Idle);
    assert!(s.clips[&c].stops.is_empty(), "no stop clip");
}

/// `AddCommand(OBJECT_SELF, CommandWait(1.0))`, then `SetLocalInt(OBJECT_SELF, "held",
/// GetCommandQueueSize(OBJECT_SELF))`.
fn queue_a_wait_and_count_the_queue() -> Vec<Op> {
    vec![
        Op::Const(I(0)),
        Op::Const(I(0)),
        Op::Const(I(0)),
        Op::Const(F(1.0)),
        Op::Action {
            command: COMMAND_WAIT,
            args: 1,
        },
        Op::SelfObject,
        Op::Action {
            command: ADD_COMMAND,
            args: 5,
        },
        Op::MovSp(-4),
        Op::SelfObject,
        Op::Action {
            command: GET_COMMAND_QUEUE_SIZE,
            args: 1,
        },
        Op::Const(Value::String("held".into())),
        Op::SelfObject,
        Op::Action {
            command: SET_LOCAL_INT,
            args: 3,
        },
    ]
}

/// When a move with its deactivate flag ends in the owner's step, the owner shall in this order: run its
/// COMMAND_COMPLETE, then deactivate, dropping what it queued. [StepCommands 0x0073D320, SendCommandComplete
/// 0x00743EFA, MoveToLocationEnd 0x00746D60, EndShared 0x00746900; success at the head and failure in the step]
#[test]
fn a_moves_immediate_end_runs_its_handler_before_it_deactivates_the_owner() {
    // (case, whether the walker stands, its result)
    let cases = [("arrives", false, SUCCESSFUL), ("stands and fails", true, INVALID_PATH)];
    for (case, stands, result) in cases {
        let (mut s, c) = walker(true);
        s.listen(c, on(COMMAND_COMPLETE, queue_a_wait_and_count_the_queue()));
        if stands {
            s.data = Some(&STANDING);
        }
        send(&mut s, c, GOAL);
        s.w.orders_mut(c).unwrap().commands[0].set_flag(FLAG_DEACTIVATE, true);
        let mut frames = 0;
        while s.ran(c, COMMAND_COMPLETE) == 0 {
            s.w.activity_mut(c).unwrap().ai_level.level = COUNTED_LEVEL;
            s.frame(FRAME_MS);
            frames += 1;
            assert!(frames < MOST_FRAMES, "{case}: the move never ended");
        }
        assert_eq!((s.seen(c, "i0"), s.seen(c, "i1")), (MOVE_TO_LOCATION, result), "{case}");
        assert_eq!(s.seen(c, "held"), 1, "{case}: its Wait queued as the handler ran");
        assert_eq!(s.seen(c, "prev"), MOVE_TO_LOCATION, "{case}");
        assert!(!s.w.activity(c).unwrap().active, "{case}: inactive after it");
        assert_eq!((s.current(c), s.waiting(c)), (0, vec![]), "{case}: the Wait dropped");
    }
}

// The walk through places.

/// When a walker through places comes within 1.5 m of each place but the last, the walk shall immediately run
/// REACHED_WAYPOINT (0x4F) on its own script. [MoveToMultiLocations 0x007A9BD0, RunEventScript at 0x007AA12D, the
/// radius 0x00B03BE8; creator itself, int 0 the index, int 1 the count]
#[test]
fn a_walker_through_places_tells_its_own_script_at_each_place_but_the_last() {
    /// Within this of a place the walker has not yet come: it is told well before it stands there.
    const TOLD_BEFORE: f32 = 1.0;
    /// The band's slack past its radius (`WithinBand` 0x007A3090, the double at 0x00AF70B0).
    const BAND_SLACK: f32 = 0.05;
    let (mut s, c) = walker(true);
    s.listen(c, Vec::new());
    walk_through(&mut s, c);
    let mut frames = 0;
    while s.ran(c, EVENT_REACHED) == 0 {
        s.frame(FRAME_MS);
        frames += 1;
        assert!(frames < MOST_FRAMES, "never told");
    }
    let from_first = away(&s, c, PLACES[0]);
    assert!(
        from_first > TOLD_BEFORE && from_first <= PASS_RADIUS + BAND_SLACK,
        "told as it comes within a metre and a half: {from_first}"
    );
    let creator = s.cmd(c, GET_LOCAL_OBJECT, &[O(c), Value::String("creator".into())]);
    assert_eq!(
        (s.seen(c, "kind"), creator),
        (EVENT_REACHED, vec![O(c)]),
        "on its own script, from itself"
    );
    assert_eq!((s.seen(c, "i0"), s.seen(c, "i1")), (0, PLACES.len() as i32));
    assert_eq!(s.seen(c, "cur"), MOVE_TO_POINTS, "the walk still under way");
    while s.ran(c, EVENT_REACHED) == 1 {
        s.frame(FRAME_MS);
        frames += 1;
        assert!(frames < MOST_FRAMES, "never told of the second");
    }
    assert_eq!((s.seen(c, "i0"), s.seen(c, "i1")), (1, PLACES.len() as i32));
    while s.current(c) != 0 {
        s.frame(FRAME_MS);
        frames += 1;
        assert!(frames < MOST_FRAMES, "the walk never ended");
    }
    assert_eq!(s.ran(c, EVENT_REACHED), PLACES.len() as i32 - 1, "none at the last");
    assert!(away(&s, c, PLACES[2]) < 0.5);
    assert_eq!(s.completes(c), [(MOVE_TO_POINTS, SUCCESSFUL)]);
}

/// If a waypoint's REACHED_WAYPOINT script clears its walk's commands, then the walk shall end once, with -2 and a
/// queued COMMAND_COMPLETE, and tell of no other place. [RunCurrentCommand 0x0073CC4B, ClearCurrentCommand 0x0073C730]
#[test]
fn a_waypoints_event_that_clears_its_walk_ends_it_once_with_minus_two() {
    let (mut s, c) = walker(true);
    // ClearAllCommands(OBJECT_SELF, TRUE).
    let clear = vec![
        Op::Const(I(1)),
        Op::SelfObject,
        Op::Action {
            command: CLEAR_ALL_COMMANDS,
            args: 2,
        },
    ];
    s.listen(c, on(EVENT_REACHED, clear));
    walk_through(&mut s, c);
    let mut frames = 0;
    while s.ran(c, EVENT_REACHED) == 0 {
        s.frame(FRAME_MS);
        frames += 1;
        assert!(frames < MOST_FRAMES, "never told");
    }
    assert_eq!((s.current(c), s.previous(c)), (0, MOVE_TO_POINTS));
    assert_eq!(s.ran(c, COMMAND_COMPLETE), 0, "its event queued, not run");
    s.frames(20);
    assert_eq!(s.ran(c, EVENT_REACHED), 1);
    assert_eq!(s.completes(c), [(MOVE_TO_POINTS, CLEARED)]);
}

/// When a creature's walk through places starts, the owner's step shall immediately put on its list a walk (sub-action
/// 52) carrying out that command through its places, ending nothing itself. [MoveToPointsStart 0x00745846, 0x0074584F]
#[test]
fn a_walk_through_places_starts_under_way_through_its_commands_places() {
    let (mut w, c) = mover(through_points());
    step_on(&mut w, &mut Bare::default(), c, 0.0, &mut open_ground());
    let current = w.orders(c).unwrap().current.clone().expect("under way");
    let walk = points_walk(&w, c).expect("the walk under way");
    assert_eq!((current.kind, current.id), (MOVE_TO_POINTS, walk.points.command));
    assert_eq!(walk.points.walk.places.len(), 2);
    let saved = w.orders(c).unwrap().sub_actions.saved(&current);
    assert_eq!(
        saved[0].kind, SUBACTION_MOVE_POINTS,
        "a save writes the walk as sub-action 52"
    );
    assert!(!w.finished(c));
    assert!(ends(&mut w, c).is_empty(), "the start ends nothing");
}

/// When a creature's walk through places starts, its walk shall immediately keep as its int 2 the movement mode: 1 in
/// combat (the state exactly 1) or with the template's WeaponsDrawn, else 2. [MoveToPointsStart 0x0074583A,
/// GetMovementMode 0x00745250, IsInCombat 0x006A2580]
#[test]
fn a_walk_through_places_keeps_the_movement_mode_as_its_int_2() {
    // (case, the combat state, WeaponsDrawn, the mode)
    let cases: [(&str, Option<i32>, bool, i32); 5] = [
        ("out of combat", None, false, 2),
        ("weapons drawn", None, true, 1),
        ("in combat", Some(1), false, 1),
        ("in combat, weapons drawn", Some(1), true, 1),
        ("a combat state other than 1", Some(2), false, 2),
    ];
    for (case, combat, drawn, mode) in cases {
        let (mut w, c) = mover(through_points());
        if let Some(state) = combat {
            w.creature_data_mut(c).combat.set_state(CombatState::from_script(state));
        }
        if drawn {
            w.creature_data_mut(c).combat.set_keeps_weapons_drawn(true);
        }
        step_on(&mut w, &mut Bare::default(), c, 0.0, &mut open_ground());
        let current = w.orders(c).unwrap().current.clone().expect("under way");
        let saved = w.orders(c).unwrap().sub_actions.saved(&current);
        assert_eq!(saved[0].data.ints()[2], mode, "{case}: the save's int 2");
        assert_eq!(points_walk(&w, c).expect("the walk").points.mode, mode, "{case}");
    }
}

/// When a soft clear comes while a walk (through places, to a use spot, to an object) is the front sub-action, the
/// clear shall immediately end the command with -2. [MoveToPointsStart 0x0074583F, MoveToObjectStart 0x00747093 (added
/// interruptible), ClearCurrentCommand 0x0073C730]
#[test]
fn a_soft_clear_ends_a_walk_under_way_with_minus_two() {
    let at = Vec3::new(3.0, 0.0, 0.0);
    // (case, the world and walker with its walk under way, the command's type)
    let through = || {
        let (mut w, c) = mover(through_points());
        step_on(&mut w, &mut Bare::default(), c, 0.0, &mut open_ground());
        (w, c)
    };
    let to_placeable = || {
        let (mut w, c, _) = use_fixture(ObjectType::Creature, at, |t| move_to_object(t, 1.0, 0.0));
        let mut host = Bare {
            spot: Some(Vec2::new(2.0, 0.0)),
            ..Bare::default()
        };
        step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
        (w, c)
    };
    let to_creature = || {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        set_health(&mut w, c, 10.0);
        let target = creature(&mut w, area, 0, at);
        set_health(&mut w, target, 10.0);
        w.add_command(c, move_to_object(target, 1.0, 0.0));
        events(&mut w);
        step_on(&mut w, &mut Bare::default(), c, 0.0, &mut open_ground());
        (w, c)
    };
    let cases: [(&str, &dyn Fn() -> (World, u32), i32); 3] = [
        ("a walk through places", &through, MOVE_TO_POINTS),
        ("a walk to a placeable's use spot", &to_placeable, MOVE_TO_OBJECT),
        ("a walk to a creature within a range", &to_creature, MOVE_TO_OBJECT),
    ];
    for (case, walking, kind) in cases {
        let (mut w, c) = walking();
        assert!(!w.finished(c), "{case}: under way");
        assert!(
            w.orders(c)
                .unwrap()
                .sub_actions
                .entries()
                .first()
                .is_some_and(|e| !e.uninterruptible),
            "{case}"
        );
        assert!(
            w.clear_current_command(&crate::game::NoTables, c, false, false),
            "{case}: a soft clear ends it"
        );
        assert!(w.orders(c).unwrap().current.is_none(), "{case}");
        assert_eq!(
            w.orders(c).unwrap().previous.as_ref().map(|q| q.kind),
            Some(kind),
            "{case}"
        );
        assert_eq!(ends(&mut w, c), [(kind, CLEARED)], "{case}");
    }
}

// The turns.

/// When a turn command starts on a creature facing elsewhere, the turn shall immediately hand the body its command's
/// vector 0 as the way to turn, the command staying under way. [TurnStart 0x00742200 (sub-action 42 on a copy of the
/// command's data), TurnToward 0x007A51F0]
#[test]
fn a_turn_hands_the_body_its_commands_vector_0_and_stays_under_way() {
    // (case, the command's vectors, the way handed)
    let cases = [
        ("one vector", vec![Vec3::X], Vec3::X),
        ("vector 0 of two", vec![-Vec3::X, Vec3::X], -Vec3::X),
    ];
    for (case, vectors, way) in cases {
        let (mut w, c) = turning_to(vectors);
        let mut host = Bare::default();
        step(&mut w, &mut host, c, 0.0);
        assert_eq!(host.controller.turning, Some(way), "{case}");
        assert_eq!(w.under_way(c).map(|q| q.kind), Some(TURN), "{case}");
        assert!(!w.finished(c), "{case}");
        assert!(ends(&mut w, c).is_empty(), "{case}");
    }
    // On the stage, a drawn creature: the way handed, the facing left to its own update.
    let mut s = Stage::new();
    let c = s.creature(Vec3::ZERO);
    let way = way(QUARTER);
    let before = off(&s, c, way);
    turn(&mut s, c, QUARTER);
    s.frames(3);
    assert_eq!(s.bodies[&c].controller.turning, Some(way));
    assert_eq!(off(&s, c, way), before, "drawn: not turned by the turn's runs");
    assert_eq!(s.current(c), TURN);
}

/// When a creature that is not drawn turns, the turn's own runs shall bring it round until it faces within a degree of
/// the way, and the command shall then end with success. [TurnToward 0x007A534A to 0x007A53E2]
#[test]
fn a_creature_not_drawn_is_brought_round_by_the_turns_own_runs() {
    /// The most frames the turn takes.
    const MOST_TURN_FRAMES: usize = 200;
    let mut s = Stage::new();
    let c = s.creature(Vec3::ZERO);
    crate::world::objects::scene::set_visible(
        &mut crate::scripting::delivery::functions(&mut s.w).game,
        c,
        false,
        0.0,
        0.0,
    );
    let way = way(QUARTER);
    assert!(off(&s, c, way) > TURN_TOWARD_DONE, "fixture: facing elsewhere");
    turn(&mut s, c, QUARTER);
    for _ in 0..MOST_TURN_FRAMES {
        s.frame(FRAME_MS);
        if s.current(c) == 0 {
            break;
        }
    }
    assert!(off(&s, c, way) <= TURN_TOWARD_DONE);
    assert_eq!(s.completes(c), [(TURN, SUCCESSFUL)]);
}

/// When a turn first runs with its creature within a degree of its way, the turn shall immediately answer done with
/// nothing asked of the body, so its command ends with success at the owner's next step. [TurnToward 0x007A52D3,
/// RunCurrentCommand 0x0073CB60, StepCommands 0x0073D320]
#[test]
fn a_turn_to_the_way_already_faced_is_over_at_the_next_step() {
    // A CommandTurn to the way faced.
    let mut s = Stage::new();
    let c = s.creature(Vec3::ZERO);
    let way = way(QUARTER);
    s.bodies.get_mut(&c).unwrap().controller.orientation = way;
    turn(&mut s, c, QUARTER);
    s.frame(FRAME_MS);
    assert_eq!(s.current(c), TURN, "under way for the step that started it");
    assert_eq!(s.bodies[&c].controller.turning, None, "nothing asked of the body");
    s.frame(FRAME_MS);
    assert_eq!(s.current(c), 0);
    assert_eq!(s.completes(c), [(TURN, SUCCESSFUL)]);
    assert_eq!(s.bodies[&c].controller.orientation, way);
    // A move by a creature standing at its place and facing its way: the walk's arrival and the turn in one step.
    let mut s = Stage::new();
    let c = s.creature(Vec3::ZERO);
    let faces = s.bodies[&c].controller.orientation;
    let here = Location {
        area: s.area,
        position: Vec3::ZERO,
        facing: faces.to_angle(),
        orientation: Some(faces),
    };
    s.w.add_command(
        c,
        CommandData {
            kind: MOVE_TO_LOCATION,
            location: Some(here),
            ..CommandData::default()
        },
    );
    s.frame(FRAME_MS);
    assert_eq!(s.current(c), MOVE_TO_LOCATION, "under way for the step that started it");
    s.frame(FRAME_MS);
    assert_eq!(s.current(c), 0);
    assert_eq!(s.completes(c), [(MOVE_TO_LOCATION, SUCCESSFUL)]);
    // On the step bench: the start ends nothing, the turn's done ends the command at the next step.
    let (mut w, c) = turning_to(vec![Vec3::Y]);
    let mut host = Bare::default();
    step(&mut w, &mut host, c, 0.0);
    assert_eq!(host.controller.turning, None);
    assert!(ends(&mut w, c).is_empty(), "the start ends nothing");
    step(&mut w, &mut host, c, 0.05);
    assert_eq!(ended(&mut w, c), [(TURN, SUCCESSFUL)]);
}

/// If a creature whose effects forbid it to turn is over a degree off its turn's way, then the turn shall fail its
/// command with -8, the creature facing as it did. [TurnToward 0x007A5301]
#[test]
fn a_creature_forbidden_to_turn_fails_its_turn_with_minus_eight() {
    let mut s = Stage::new();
    let c = s.creature(Vec3::ZERO);
    forbid_turning(&mut s.w, c);
    let way = way(QUARTER);
    let before = off(&s, c, way);
    turn(&mut s, c, QUARTER);
    s.frames(2);
    assert_eq!(s.completes(c), [(TURN, TURN_DISABLED)]);
    assert_eq!(off(&s, c, way), before);
    let (mut w, c) = turning_to(vec![Vec3::X]);
    forbid_turning(&mut w, c);
    step(&mut w, &mut Bare::default(), c, 0.0);
    assert_eq!(
        ends(&mut w, c),
        [(TURN, TURN_DISABLED)],
        "on the step bench, in the step that started it"
    );
}

/// If a turn's object is gone, then the turn shall fail its command with -1. [TurnToObject 0x007A69E0, 0x007A6A44]
#[test]
fn a_turn_to_an_object_gone_fails_its_command_with_minus_one() {
    let mut s = Stage::new();
    let c = s.creature(Vec3::ZERO);
    turn(&mut s, c, QUARTER);
    s.frame(FRAME_MS);
    assert_eq!(s.current(c), TURN, "turning");
    // As an interaction's turn to a partner destroyed after its walk.
    let front = &mut s.w.orders_mut(c).unwrap().sub_actions.entries_mut()[0];
    front.action = SubAction::Turn(Turning::new(Toward::Object(GONE)));
    s.frame(FRAME_MS);
    assert_eq!(s.completes(c), [(TURN, FAILED)]);
}

/// When a move's last turn runs, it shall answer done within a degree of the location's orientation vector as it is,
/// turning over it, or -8 over it if turning is forbidden. [Turn 0x007A6BA0, TurnToward 0x007A521F (no way under 1e-6
/// long), 0x007A5301, Vector3::Normalized 0x00451A30]
#[test]
fn a_moves_last_turn_is_done_within_a_degree_of_its_locations_orientation() {
    let east = oriented(Vec3::X);
    let half = TURN_TOWARD_DONE * 0.5;
    let twice = TURN_TOWARD_DONE * 2.0;
    let faced = Location {
        facing: 30.0,
        orientation: None,
        ..oriented(Vec3::ZERO)
    };
    // (case, the location, the creature's facing, whether forbidden to turn, the answer)
    let cases: Vec<(&str, Location, f32, bool, TurnRun)> = vec![
        (
            "tilted: its ground direction +x is -90",
            oriented(Vec3::new(0.6, 0.0, 1.6)),
            -90.0,
            false,
            TurnRun::Done,
        ),
        (
            "tilted, facing 0",
            oriented(Vec3::new(0.6, 0.0, 1.6)),
            0.0,
            false,
            TurnRun::Turning,
        ),
        ("made from a facing of 30", faced, 30.0, false, TurnRun::Done),
        ("made from a facing, facing 90", faced, 90.0, false, TurnRun::Turning),
        (
            "straight up: (1, 0, 0), -90",
            oriented(Vec3::Z),
            -90.0,
            false,
            TurnRun::Done,
        ),
        ("straight up, facing 0", oriented(Vec3::Z), 0.0, false, TurnRun::Turning),
        (
            "straight up, facing 90",
            oriented(Vec3::Z),
            90.0,
            false,
            TurnRun::Turning,
        ),
        (
            "straight up, facing 180",
            oriented(Vec3::Z),
            180.0,
            false,
            TurnRun::Turning,
        ),
        (
            "straight up, facing -88",
            oriented(Vec3::Z),
            -88.0,
            false,
            TurnRun::Turning,
        ),
        ("within the degree below", east, -90.0 - half, false, TurnRun::Done),
        ("within the degree above", east, -90.0 + half, false, TurnRun::Done),
        ("over the degree below", east, -90.0 - twice, false, TurnRun::Turning),
        ("over the degree above", east, -90.0 + twice, false, TurnRun::Turning),
        ("facing the other way", east, 90.0, false, TurnRun::Turning),
        ("forbidden, within the degree", east, -90.0 + half, true, TurnRun::Done),
        (
            "forbidden, over the degree",
            east,
            -90.0 + twice,
            true,
            TurnRun::Disabled,
        ),
    ];
    for (case, l, facing, forbidden, answer) in cases {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        if forbidden {
            forbid_turning(&mut w, c);
        }
        assert_eq!(turn_answer(&mut w, c, &l, facing), answer, "{case}");
    }
    assert_eq!(TURN_DISABLED, -8);
    // No way to turn to: done at once, whatever the facing.
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
    for v in [Vec3::ZERO, Vec3::new(1e-4, 0.0, 0.0), Vec3::new(0.0, 1e-4, 1e-4)] {
        assert!(v.length_squared() < TURN_NO_WAY_SQUARED);
        assert_eq!(oriented(v).turn(), None, "{v:?}");
        assert_eq!(
            turn_toward_run(&mut w, &crate::game::NoTables, c, v, 123.0),
            TurnRun::Done,
            "{v:?}"
        );
    }
    assert_eq!(Location::empty().turn(), None);
    assert_eq!(Location::empty().unoriented().turn(), None);
    assert_eq!(
        oriented(Vec3::new(0.0, 0.0, -0.01)).turn(),
        Some(Vec3::new(0.0, 0.0, -0.01)),
        "any length up or down"
    );
    assert_eq!(faced.turn(), Some(Vec3::from_angle(30.0)));
}

// The jumps.

/// When a jump to a location runs, it shall immediately put its owner on the safe spot, facing the location's vector as
/// it is, and end with success at the next step. [JumpToLocationStart 0x00742770, JumpToLocation 0x007A4100:
/// 0x007A42F1..0x007A4306, 0x007A4352; with no grid the location is the spot]
#[test]
fn a_jump_to_a_location_places_its_owner_in_the_step_that_starts_it() {
    let there = Vec3::new(3.0, 0.0, 0.0);
    let spot = Vec3::new(3.5, 0.5, 0.0);
    // (case, the location's orientation, the safe spot found over open ground (None: no grid), where it lands)
    let cases = [
        ("no grid: on the location", Vec3::X, None, there),
        ("on the safe spot found", Vec3::X, Some(spot), spot),
        (
            "an orientation not unit kept raw",
            Vec3::new(0.0, 2.0, 0.0),
            None,
            there,
        ),
    ];
    for (case, orientation, landing, lands) in cases {
        let (mut w, c) = jumping_to_location(there, orientation, None);
        let mut host = on_a_path(landing);
        match landing {
            Some(_) => step_on(&mut w, &mut host, c, 0.0, &mut open_ground()),
            None => step(&mut w, &mut host, c, 0.0),
        }
        let o = w.place(c).unwrap();
        assert_eq!((o.position, o.orientation), (lands, orientation), "{case}");
        assert!(searching(&w, c).is_none(), "{case}: a jump does not walk");
        assert_eq!(
            crate::game::commands::current_command_type(&w, c),
            JUMP_TO_LOCATION,
            "{case}: current in that step"
        );
        assert!(ends(&mut w, c).is_empty(), "{case}: the start ends nothing");
        assert_eq!(ended(&mut w, c), [(JUMP_TO_LOCATION, SUCCESSFUL)], "{case}");
    }
    // On the stage, from the script commands.
    const THERE: Vec3 = Vec3::new(4.0, 3.0, 0.0);
    let (mut s, c) = alone();
    s.bodies.get_mut(&c).unwrap().landing = Some(THERE);
    let place = Location {
        area: s.area,
        position: THERE,
        ..Location::empty()
    };
    let place = crate::game::commands::script_commands::location_value(place);
    let jump = s.cmd(c, COMMAND_JUMP_TO_LOCATION, &[place]).remove(0);
    s.give(c, &jump);
    s.frame(FRAME_MS);
    assert_eq!(s.w.place(c).unwrap().position, THERE);
    assert_eq!(s.current(c), JUMP_TO_LOCATION);
    s.frame(FRAME_MS);
    assert_eq!(s.completes(c), [(JUMP_TO_LOCATION, SUCCESSFUL)]);
}

/// When a jump to a location in another area runs, it shall immediately put its owner in that area at the location, the
/// orientation its vector raw, the pause played before the move. [JumpToLocation 0x007A42F3, 0x007A4325..0x007A4337
/// (slot 0xF8), 0x007A4352]
#[test]
fn a_jump_to_a_location_in_another_area_moves_its_owner_there() {
    let at = Vec3::new(3.0, -2.0, 0.0);
    for (case, way) in [("unit", Vec3::X), ("not unit, kept raw", Vec3::new(0.0, 2.0, 0.0))] {
        let (mut w, c, elsewhere) = jumping_elsewhere(at, way);
        step(&mut w, &mut Bare::default(), c, 0.0);
        let o = w.place(c).unwrap();
        assert_eq!((o.area, o.position, o.orientation), (elsewhere, at, way), "{case}");
        assert_eq!(
            crate::animation::play::pause_plays_told(&w),
            [c],
            "{case}: the pause played before the move"
        );
    }
}

/// If a jump to a location is refused (its owner dead, its location in no area, no safe spot), then its owner shall
/// stay where it stood, a dead one with no pause played. [JumpToLocation 0x007A41A0..0x007A41AD, 0x007A42A4,
/// 0x007A4375]
#[test]
fn a_refused_jump_to_a_location_leaves_its_owner_where_it_stood() {
    // (case, dead, the location's area (None: its own), over open ground, the result, the pause played)
    let cases: [(&str, bool, Option<u32>, bool, Option<i32>, bool); 3] = [
        ("dead", true, None, false, None, false),
        (
            "a location in no area: fails unplayed",
            false,
            Some(OBJECT_INVALID),
            false,
            Some(FAILED),
            false,
        ),
        (
            "no safe spot: fails, the path cleared",
            false,
            None,
            true,
            Some(FAILED),
            true,
        ),
    ];
    for (case, dead, area, ground, result, paused) in cases {
        let (mut w, c) = jumping_to_location(Vec3::new(3.0, 0.0, 0.0), Vec3::X, area);
        if dead {
            set_health(&mut w, c, 0.0);
        }
        let mut host = on_a_path(None);
        if ground {
            step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
            assert!(host.controller.path.is_empty(), "{case}: the path is cleared");
        } else {
            step(&mut w, &mut host, c, 0.0);
        }
        if let Some(result) = result {
            assert_eq!(ended(&mut w, c), [(JUMP_TO_LOCATION, result)], "{case}");
        }
        assert_eq!(w.place(c).unwrap().position, Vec3::ZERO, "{case}");
        assert_eq!(
            crate::animation::play::pause_plays_told(&w) == [c],
            paused,
            "{case}: the pause"
        );
    }
}

/// While the hero is in no area, its jump to a location shall stay under way, nothing played or moved. [JumpToLocation
/// 0x007A41B3..0x007A41D2]
#[test]
fn a_heros_jump_to_a_location_stays_under_way_while_it_is_in_no_area() {
    let (mut w, c) = jumping_to_location(Vec3::new(3.0, 0.0, 0.0), Vec3::X, None);
    w.creature_data_mut(c).profile.char_type = 1;
    w.put_in_area(c, GONE);
    step(&mut w, &mut Bare::default(), c, 0.0);
    assert!(ended(&mut w, c).is_empty(), "not ended");
    let place = w.place(c).unwrap();
    assert_eq!(
        w.orders(c).unwrap().current.as_ref().map(|q| q.kind),
        Some(JUMP_TO_LOCATION)
    );
    assert_eq!(place.position, Vec3::ZERO);
    assert!(
        crate::animation::play::pause_plays_told(&w).is_empty(),
        "no pause played"
    );
}

/// When a jump to a location passes its refusals, it shall in this order: play the pause, then ask the safe spot,
/// whether it lands or finds no spot. [JumpToLocation 0x007A41D5..0x007A41F5, then GetSafeLocation 0x007A426F]
#[test]
fn a_jump_to_a_location_plays_the_pause_before_it_asks_the_safe_spot() {
    // (case, over open ground with no spot, the result)
    let cases = [("lands", false, SUCCESSFUL), ("no safe spot", true, FAILED)];
    for (case, ground, result) in cases {
        let (mut w, c) = jumping_to_location(Vec3::new(3.0, 0.0, 0.0), Vec3::X, None);
        let mut host = Bare::default();
        if ground {
            step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
            assert!(host.jump_asked.take().is_some(), "{case}: the spot asked");
        } else {
            step(&mut w, &mut host, c, 0.0);
        }
        assert_eq!(ended(&mut w, c), [(JUMP_TO_LOCATION, result)], "{case}");
        assert_eq!(
            crate::animation::play::pause_plays_told(&w),
            [c],
            "{case}: played though no spot is found"
        );
    }
}

/// When a jump passes its refusals, it shall immediately let go of its owner's sync pair (its own rate and its
/// partner's), landing or not. [JumpToLocation 0x007A41F3 (CCCreature::Play 0x006AA83B), 0x007A42C0..0x007A42C7;
/// JumpToObject 0x007A3F5B..0x007A3F62]
#[test]
fn a_jump_lets_go_of_its_owners_sync_pair() {
    // (case, the result) for a jump to a location over open ground, the spot found or not.
    let cases = [
        ("no safe spot", None, FAILED),
        ("a landing", Some(Vec3::new(3.5, 0.5, 0.0)), SUCCESSFUL),
    ];
    for (case, landing, result) in cases {
        let (mut w, c) = jumping_to_location(Vec3::new(3.0, 0.0, 0.0), Vec3::X, None);
        let partner = paired(&mut w, c);
        let mut host = on_a_path(landing);
        step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
        assert_eq!(ended(&mut w, c), [(JUMP_TO_LOCATION, result)], "{case}");
        assert!(host.controller.path.is_empty(), "{case}: the path is cleared");
        assert!(!w.sync_rate_runs(c), "{case}: its own rate");
        assert!(!w.sync_rate_runs(partner), "{case}: its partner's rate");
    }
    let (mut w, c, _, _) = jumping(ObjectType::Waypoint, Vec3::new(3.0, -2.0, 0.0));
    let partner = paired(&mut w, c);
    step(&mut w, &mut Bare::default(), c, 0.0);
    assert_eq!(ended(&mut w, c), [(JUMP_TO_OBJECT, SUCCESSFUL)]);
    assert!(
        !w.sync_rate_runs(c) && !w.sync_rate_runs(partner),
        "a jump to an object"
    );
}

/// When a jump to a location asks its safe spot, it shall ask within 20 m of the location, reachable as its flag 0
/// says, the other creatures' discs tested. [JumpToLocation 0x007A426F..0x007A429C, 0x007A4178, 0x007A427B]
#[test]
fn a_jump_to_a_location_asks_its_safe_spot_within_20_m_as_its_flag_0_says() {
    let there = Vec3::new(3.0, 0.0, 0.0);
    for (case, reachable) in [("reachable", true), ("not reachable", false)] {
        let (mut w, c) = jumping_to_location(there, Vec3::X, None);
        w.orders_mut(c).unwrap().commands[0].flags = vec![reachable];
        let area = w.place(c).unwrap().area;
        let other = creature(&mut w, area, 0, Vec3::new(-3.0, -3.0, 0.0));
        set_health(&mut w, other, 10.0);
        w.activity_mut(other).unwrap().active = true;
        w.model_state_mut(other).unwrap().shown_in_room = true;
        let mut host = Bare::default();
        step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
        let (at, reach, asked_reachable, discs) = host.jump_asked.take().expect("the safe spot asked");
        assert_eq!((at, reach, asked_reachable), (there, JUMP_REACH, reachable), "{case}");
        assert!(discs.contains(&other), "{case}: the other creatures' discs");
    }
}

/// When a party member that is not the controlled creature jumps onto the controlled creature's spot (under 0.1 m in x
/// and y), the jump shall immediately put it at its formation place instead. [JumpToLocation 0x007A420F..0x007A426A]
#[test]
fn a_party_members_jump_onto_the_controlled_creatures_spot_lands_at_its_formation_place() {
    let mut w = World::default();
    let hero = w.hero();
    let area = w.add(ObjectType::Area, "area", "", w.module(), Vec3::ZERO);
    let on_it = Vec3::new(5.0, 5.0, 0.0);
    let h = w.place_mut(hero).unwrap();
    (h.area, h.position) = (area, on_it);
    let f = creature(&mut w, area, 0, Vec3::ZERO);
    set_health(&mut w, f, 10.0);
    crate::game::party::membership::set_follower_state(&mut w, f, crate::game::party::membership::ACTIVE);
    w.creature_data_mut(hero).perception.insert(f);
    w.creature_data_mut(f).timers.party_byte = true;
    assert_eq!(crate::game::party::selection::controlled(w.party_state()), hero);
    w.add_command(
        f,
        CommandData {
            kind: JUMP_TO_LOCATION,
            location: Some(Location {
                area,
                position: on_it,
                facing: 0.0,
                orientation: Some(Vec3::Y),
            }),
            ..CommandData::default()
        },
    );
    events(&mut w);
    let slot = crate::game::party::follow::place_in_party_formation(
        &mut crate::scripting::delivery::functions(&mut w).game,
        f,
        hero,
    )
    .expect("a slot");
    assert_ne!(slot, on_it);
    step(&mut w, &mut Bare::default(), f, 0.0);
    assert_eq!(ended(&mut w, f), [(JUMP_TO_LOCATION, SUCCESSFUL)]);
    assert_eq!(w.place(f).unwrap().position, slot);
}

/// The sync table with one row, ability 1's: its effects are sync.
const SYNC_ROWS: Tables = Tables {
    floats: &[(crate::game::sync::TABLE_SYNC_ABILITIES, "Percentage", 1, 0.5)],
    ..Tables::NONE
};

/// When a jump to a location lands, it shall immediately end its owner's sync effects, an effect that is not sync
/// kept. [JumpToLocation 0x007A42AA..0x007A42AD (EffectsHolder::RemoveSyncEffects)]
#[test]
fn a_jump_to_a_location_that_lands_ends_its_owners_sync_effects() {
    let (mut w, c) = jumping_to_location(Vec3::new(3.0, 0.0, 0.0), Vec3::X, None);
    let held = |id, ability| EffectData {
        id,
        kind: crate::game::sync::TYPE_GRABBED,
        duration_type: crate::game::effects::DURATION_TEMPORARY,
        ability,
        animation: 148,
        priority: 981,
        ..EffectData::default()
    };
    *w.effects_mut(c).unwrap() = vec![held(1, 1), held(2, 2)].into();
    step_with_tables(&mut w, &mut Bare::default(), c, 0.0, Some(&SYNC_ROWS));
    assert_eq!(ended(&mut w, c), [(JUMP_TO_LOCATION, SUCCESSFUL)]);
    let kept: Vec<i32> = w
        .effects(c)
        .unwrap()
        .iter()
        .filter(|e| !e.invalid)
        .map(|e| e.id)
        .collect();
    assert_eq!(kept, [2]);
}

/// When a jump to a location lands in its owner's own area, it shall immediately set the areas of effect its owner owns
/// at the place it landed. [JumpToLocation 0x007A4303..0x007A434D (CCCreature::ReattachAreasOfEffect)]
#[test]
fn a_jump_to_a_location_that_lands_carries_its_owners_areas_of_effect() {
    let there = Vec3::new(3.0, 0.0, 0.0);
    let (mut w, c) = jumping_to_location(there, Vec3::X, None);
    w.activity_mut(c).unwrap().active = true;
    let area = w.place(c).unwrap().area;
    let aoe = w.add(ObjectType::AreaOfEffect, "", "", area, Vec3::ZERO);
    w.insert_part(
        aoe,
        crate::game::combat::aoe::AoeData {
            shape: b'S',
            radius: 3.0,
            heartbeat_pending: false,
            owner: c,
            ..crate::game::combat::aoe::AoeData::default()
        },
    );
    step(&mut w, &mut Bare::default(), c, 0.0);
    assert_eq!(ended(&mut w, c), [(JUMP_TO_LOCATION, SUCCESSFUL)]);
    assert_eq!(w.place(c).unwrap().position, there);
    assert_eq!(w.place(aoe).unwrap().position, there);
}

/// When a jump to an object in its owner's area runs, it shall immediately put its owner at object 0, facing as it
/// faces, and end with success at the next step. [JumpToObjectStart 0x007426D0, JumpToObject 0x007A3C80:
/// 0x007A3F45..0x007A3FAB; with no grid the object's place is the spot]
#[test]
fn a_jump_to_an_object_places_its_owner_at_object_0_facing_as_it_faces() {
    let (first, second) = (Vec3::new(3.0, -2.0, 0.0), Vec3::new(-5.0, 2.0, 0.0));
    let turned = Vec3::new(0.0, -1.0, 0.0);
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    set_health(&mut w, c, 10.0);
    let objects: Vec<u32> = [first, second]
        .iter()
        .map(|&p| w.add(ObjectType::Waypoint, "wp", "wp", area, p))
        .collect();
    w.place_mut(objects[0]).unwrap().orientation = turned;
    w.add_command(
        c,
        CommandData {
            kind: JUMP_TO_OBJECT,
            objects,
            ..CommandData::default()
        },
    );
    events(&mut w);
    step(&mut w, &mut Bare::default(), c, 0.0);
    let o = w.place(c).unwrap();
    assert_eq!(
        (o.position, o.orientation),
        (first, turned),
        "object 0, its orientation"
    );
    assert!(searching(&w, c).is_none(), "a jump does not walk");
    assert!(ends(&mut w, c).is_empty(), "the start ends nothing");
    assert_eq!(ended(&mut w, c), [(JUMP_TO_OBJECT, SUCCESSFUL)]);
}

/// If a jump to an object is refused (to itself, a target in no area, no safe spot), then it shall fail with its result
/// and leave its owner where it stood, the path cleared where a spot was asked. [JumpToObject 0x007A3D0C..0x007A3D20
/// (-3), 0x007A3EE4..0x007A3EF2, 0x007A3F00..0x007A3F43]
#[test]
fn a_refused_jump_to_an_object_fails_and_leaves_its_owner_where_it_stood() {
    // (case, the refusal, the result)
    let cases: [(&str, &str, i32); 3] = [
        ("a jump to itself, no random draw", "itself", INVALID_DATA),
        ("a target in no area", "no area", FAILED),
        ("no safe spot, the path cleared", "no spot", FAILED),
    ];
    for (case, refusal, result) in cases {
        let (mut w, c, t, _) = jumping(ObjectType::Waypoint, Vec3::new(3.0, 0.0, 0.0));
        let mut host = on_a_path(None);
        let stream = *w.random();
        match refusal {
            "itself" => w.orders_mut(c).unwrap().commands[0].objects = vec![c],
            "no area" => {
                let module = w.module();
                w.put_in_area(t, module);
            }
            _ => {}
        }
        if refusal == "no spot" {
            step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
            assert!(host.controller.path.is_empty(), "{case}");
        } else {
            step(&mut w, &mut host, c, 0.0);
        }
        assert_eq!(ended(&mut w, c), [(JUMP_TO_OBJECT, result)], "{case}");
        assert_eq!(w.place(c).unwrap().position, Vec3::ZERO, "{case}");
        if refusal == "itself" {
            assert_eq!(*w.random(), stream, "{case}");
        }
    }
}

/// When a creature not controlled jumps to an object in another area, the jump shall immediately put it there at the
/// spot, its facing unchanged, and end with -2. [JumpToObject 0x007A3F75, 0x007A40B7..0x007A40C9,
/// CCCreature::RemoveFromArea 0x006B6E60 (ClearAllCommands at 0x006B6EB6)]
#[test]
fn a_jump_to_an_object_in_another_area_moves_its_owner_there_and_ends_cleared() {
    let at = Vec3::new(3.0, -2.0, 0.0);
    let (mut w, c, t, _) = jumping(ObjectType::Waypoint, at);
    let elsewhere = w.add(ObjectType::Area, "elsewhere", "elsewhere", w.module(), Vec3::ZERO);
    w.put_in_area(t, elsewhere);
    w.place_mut(t).unwrap().orientation = Vec3::new(0.0, -1.0, 0.0);
    let before = w.place(c).unwrap().orientation;
    step(&mut w, &mut Bare::default(), c, 0.0);
    assert_eq!(ended(&mut w, c), [(JUMP_TO_OBJECT, CLEARED)]);
    let o = w.place(c).unwrap();
    assert_eq!((o.area, o.position), (elsewhere, at));
    assert_eq!(o.orientation, before, "no orientation is set");
}

// The flight.

/// When a creature's flight starts toward a point off where it stands, the flight shall immediately play its clip, the
/// creature placed by hand; at its point facing its way it is done. [FlyStart 0x00742C30 (sub-action 47 on a copy of
/// the command's data), Fly 0x007A2B60]
#[test]
fn a_creatures_flight_plays_its_clip_toward_its_point() {
    let (mut w, c) = flier(fly_to(Vec3::new(0.0, 5.0, 0.0), Vec3::Y, true));
    fly_step(&mut w, &mut fly_body(), c, 2.0);
    assert!(!w.finished(c), "the flight plays");
    let place = w.place(c).unwrap();
    assert!(
        w.orders(c).unwrap().sub_actions.plays_animation(),
        "the clip's play is on the list"
    );
    assert!(place.placement.manual);
    // (case, the point, its vector 1, whether finished)
    let cases = [
        ("at its point facing its way: done", Vec3::ZERO, Vec3::Y, true),
        ("at its point turned away: it turns", Vec3::ZERO, Vec3::X, false),
    ];
    for (case, at, toward, finished) in cases {
        let (mut w, c) = flier(fly_to(at, toward, true));
        fly_step(&mut w, &mut fly_body(), c, 0.0);
        assert_eq!(w.finished(c), finished, "{case}");
        if finished {
            assert_eq!(ended(&mut w, c), [(FLY, SUCCESSFUL)], "{case}");
        }
    }
}

/// While a flight's clip plays, a soft clear shall leave the flight under way and a hard clear end it; the play clears
/// the body's desired facing. [Fly 0x007A3053 (the play added with byte 1), ClearCurrentCommand 0x0073C730,
/// ApplyAnimationPlacement 0x007A33CB]
#[test]
fn a_flights_clip_gives_way_to_a_hard_clear_only() {
    let (mut w, c) = flier(fly_to(Vec3::new(0.0, 5.0, 0.0), Vec3::Y, true));
    let mut host = fly_body();
    host.controller.desired_facing = Vec3::X;
    fly_step(&mut w, &mut host, c, 0.0);
    assert!(w.orders(c).unwrap().sub_actions.plays_animation(), "the clip plays");
    assert_eq!(host.controller.desired_facing, Vec3::ZERO);
    assert!(
        !w.clear_current_command(&crate::game::NoTables, c, false, false),
        "a soft clear leaves it"
    );
    assert!(
        w.clear_current_command(&crate::game::NoTables, c, true, false),
        "a hard clear ends it"
    );
}

/// If a creature's flight is past 30 m, or its flag 0 is clear with no straight way, then the flight shall fail with -4
/// in the step that starts it. [FlyStart 0x00742C86, Fly 0x007A2D19..0x007A2D8B, CanWalkStraight 0x00A46728]
#[test]
fn a_creatures_flight_past_its_range_or_with_no_straight_way_fails_in_its_first_step() {
    let to = Vec3::new(0.0, 3.0, 0.0);
    // (case, the command, over open ground, the failure)
    let cases = [
        (
            "past 30 m",
            fly_to(Vec3::new(0.0, FLY_MAX_DISTANCE + 1.0, 0.0), Vec3::Y, true),
            false,
            Some(FLY_REFUSED),
        ),
        (
            "flag 0 clear, no grid",
            fly_to(to, Vec3::Y, false),
            false,
            Some(FLY_REFUSED),
        ),
        (
            "flag 0 set, no grid: no walk test",
            fly_to(to, Vec3::Y, true),
            false,
            None,
        ),
        ("flag 0 clear over open ground", fly_to(to, Vec3::Y, false), true, None),
    ];
    for (case, command, ground, failure) in cases {
        let (mut w, c) = flier(command);
        if ground {
            step_on(&mut w, &mut Bare::default(), c, 0.0, &mut open_ground());
        } else {
            fly_step(&mut w, &mut fly_body(), c, 0.0);
        }
        match failure {
            Some(result) => {
                assert!(w.orders(c).unwrap().current.is_none(), "{case}: ended in its own step");
                assert_eq!(ends(&mut w, c), [(FLY, result)], "{case}");
            }
            None => assert!(!w.finished(c), "{case}: the flight plays"),
        }
    }
}

/// When the flight weighs its point, it shall answer -4 past 30 m on the ground, or with flag 0 clear and no straight
/// way on its creature's own area's grid, asked from the creature to the point. [Fly 0x007A2B60: 0x007A2C1A,
/// 0x007A2D19, 0x007A2D29..0x007A2D51; s_flyMaxDistance 0x00C0F6AC; CanWalkStraight 0x00A46710]
#[test]
fn the_flight_refuses_a_point_past_30_m_or_with_no_straight_way() {
    use crate::ai::pathfinding::Mover;
    let (w, c) = flyer(Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0));
    assert_eq!(
        fly_with(&w, c, &place(Vec3::new(0.0, 31.0, 0.0), 0.0), true, 1.0, true),
        Fly::Failed(FLY_REFUSED)
    );
    let none = |_: i32| None;
    assert_eq!(
        fly(FLY_MAX_DISTANCE + 0.5, 0.0, 0.0, 1.0, false, false, &|_| true, &none),
        Fly::Failed(FLY_REFUSED)
    );
    assert_eq!(
        clip_and_facing(fly_with(
            &w,
            c,
            &place(Vec3::new(FLY_MAX_DISTANCE, 0.0, 0.0), 0.0),
            true,
            1.0,
            true
        )),
        (FLY_CLIP, 0.0),
        "exactly 30 m is flown"
    );
    // The straight walk asked from the creature to the point, with flag 0 clear only.
    let (w, c) = flyer(Vec3::new(1.0, 2.0, 3.0), Vec3::new(0.0, 1.0, 0.0));
    let to = place(Vec3::new(1.0, 12.0, 0.0), 0.0);
    let asked = std::cell::RefCell::new(Vec::new());
    let refuse = |a: Vec3, b: Vec3| {
        asked.borrow_mut().push((a, b));
        false
    };
    assert_eq!(
        fly_at(&w, c, &to, false, 1.0, &refuse, &|_| true, &none),
        Fly::Failed(FLY_REFUSED)
    );
    assert_eq!(
        asked.borrow().as_slice(),
        [(Vec3::new(1.0, 2.0, 3.0), Vec3::new(1.0, 12.0, 0.0))]
    );
    asked.borrow_mut().clear();
    assert_eq!(
        clip_and_facing(fly_at(&w, c, &to, true, 1.0, &refuse, &|_| true, &none)),
        (FLY_TURN_CLIP, 0.0)
    );
    assert!(asked.borrow().is_empty(), "flag 0 set: no walk test");
    // The straight walk on the walk grid: none for no grid, the creature's own area's for a location of another.
    let mover = Mover {
        size: 0.5,
        class: 0,
        budget: None,
    };
    let (w, c) = flyer(Vec3::new(1.0, 2.0, 0.0), Vec3::new(0.0, 1.0, 0.0));
    let area = w.place(c).expect("the flyer").area;
    let no_grid = |a: Vec3, b: Vec3| w.can_walk_straight(area, a, b, true, true);
    assert_eq!(
        fly_at(&w, c, &to, false, 1.0, &no_grid, &|_| true, &none),
        Fly::Failed(FLY_REFUSED),
        "no grid"
    );
    let mut grid = WalkGrid::test_grid(vec![0u8; 100], 10);
    let (from, goal) = (grid.centre(4, 1), grid.centre(4, 8));
    let (mut w, c) = flyer(from, Vec3::new(0.0, 1.0, 0.0));
    let elsewhere = w.add(ObjectType::Area, "elsewhere", "elsewhere", w.module(), Vec3::ZERO);
    let to = Location {
        area: elsewhere,
        ..place(goal, 0.0)
    };
    let fly_on = |grid: &WalkGrid| {
        let walks = |a: Vec3, b: Vec3| grid.straight_walk(a, b, mover.size, mover.class, true, true);
        fly_at(&w, c, &to, false, 1.0, &walks, &|_| true, &none)
    };
    assert_eq!(
        clip_and_facing(fly_on(&grid)).0,
        FLY_TURN_CLIP,
        "a clear line on the creature's area's grid"
    );
    grid.set_kind(4, 4, 7);
    assert_eq!(fly_on(&grid), Fly::Failed(FLY_REFUSED), "a wall on it");
}

/// When the flight weighs a point within 1e-6 of its creature on the ground and facing its bearing, it shall answer
/// done before any test of the way. [Fly 0x007A2C1A (z multiplied out), 0x007A2C96..0x007A2CC7]
#[test]
fn the_flight_is_done_at_its_point_facing_its_bearing() {
    // (case, the creature, its orientation, the place)
    let cases = [
        ("5 m above the point", Vec3::new(0.0, 0.0, 5.0), Vec3::Y, Vec3::ZERO),
        (
            "on it, the walk refused",
            Vec3::new(2.0, 3.0, 0.0),
            Vec3::Y,
            Vec3::new(2.0, 3.0, 0.0),
        ),
    ];
    for (case, at, facing, to) in cases {
        let (w, c) = flyer(at, facing);
        assert_eq!(fly_with(&w, c, &place(to, 0.0), false, 1.0, false), Fly::Done, "{case}");
    }
    assert_eq!(fly(0.0, 0.0, 10.0, 1.0, true, true, &|_| true, &|_| None), Fly::Done);
}

/// One case of the flight's clip: the ground distance, the angle off the bearing, the bearing, the personal space,
/// whether the creature has the band's turn clip, and the clip and facing played.
struct ClipCase(&'static str, f32, f32, f32, f32, bool, i32, f32);

/// When the flight plays, it shall choose its clip and facing: the flight's from 15 m, the plain turn beyond the
/// personal space or without the band's clip, else the turn by the angle's band (45, 120 degrees). [Fly
/// 0x007A2DC2..0x007A2F34, s_flyTurnMaxDistance 0x00C0F6A8, HasAnimation 0x00694E70]
#[test]
fn the_flights_clip_and_facing_follow_its_distance_and_angle() {
    let (small, medium) = (FLY_SMALL_TURN_DEGREES, FLY_MEDIUM_TURN_DEGREES);
    let cases = [
        ClipCase(
            "at 15 m: the flight",
            FLY_TURN_MAX_DISTANCE,
            100.0,
            10.0,
            50.0,
            true,
            FLY_CLIP,
            10.0,
        ),
        ClipCase("past 15 m: the flight", 20.0, 100.0, 10.0, 50.0, true, FLY_CLIP, 10.0),
        ClipCase(
            "at the personal space: the plain turn",
            2.0,
            100.0,
            10.0,
            2.0,
            true,
            FLY_TURN_CLIP,
            10.0,
        ),
        ClipCase(
            "past it: the plain turn",
            10.0,
            100.0,
            10.0,
            2.0,
            true,
            FLY_TURN_CLIP,
            10.0,
        ),
        ClipCase("10 degrees", 0.5, 10.0, 10.0, 1.0, true, 0x171, 40.0),
        ClipCase("45 degrees", 0.5, small, 10.0, 1.0, true, 0x120, 100.0),
        ClipCase("120 degrees", 0.5, medium, 10.0, 1.0, true, 0x120, 100.0),
        ClipCase("over 120 degrees", 0.5, medium + 1.0, 10.0, 1.0, true, 0x16F, 190.0),
        ClipCase(
            "0 degrees: the negative small turn",
            0.5,
            0.0,
            10.0,
            1.0,
            true,
            0x172,
            -20.0,
        ),
        ClipCase("-10 degrees", 0.5, -10.0, 10.0, 1.0, true, 0x172, -20.0),
        ClipCase("-45 degrees", 0.5, -small, 10.0, 1.0, true, 0x121, -80.0),
        ClipCase("-120 degrees", 0.5, -medium, 10.0, 1.0, true, 0x121, -80.0),
        ClipCase("under -120 degrees", 0.5, -medium - 1.0, 10.0, 1.0, true, 0x170, -170.0),
        ClipCase(
            "100 degrees, the facing turned",
            0.5,
            100.0,
            10.0,
            1.0,
            true,
            0x120,
            100.0,
        ),
        ClipCase(
            "without the band's clip",
            0.5,
            130.0,
            10.0,
            1.0,
            false,
            FLY_TURN_CLIP,
            10.0,
        ),
    ];
    for ClipCase(case, distance, angle, bearing, space, has_clip, clip, facing) in cases {
        let asked = std::cell::Cell::new(0);
        let has = |c: i32| {
            asked.set(c);
            has_clip
        };
        let played = fly(distance, angle, bearing, space, false, false, &has, &|_| None);
        assert_eq!(clip_and_facing(played), (clip, facing), "{case}");
    }
    // The clip asked of a creature without it is the band's.
    let asked = std::cell::Cell::new(0);
    let lacks = |c: i32| {
        asked.set(c);
        false
    };
    fly(0.5, 130.0, 10.0, 1.0, false, false, &lacks, &|_| None);
    assert_eq!(asked.get(), 0x16F);
    // The angle and the distance as the creature's place and orientation give them: counter-clockwise from the bearing.
    // (case, the creature, its orientation, the personal space, the clip, the facing where the case names it)
    let placed = [
        (
            "90 degrees left of the bearing",
            Vec3::ZERO,
            Vec3::new(-1.0, 0.0, 0.0),
            1.0,
            0x120,
            Some(90.0),
        ),
        (
            "90 degrees right of it",
            Vec3::ZERO,
            Vec3::new(1.0, 0.0, 0.0),
            1.0,
            0x121,
            Some(-90.0),
        ),
        (
            "5 m off on the ground, beyond a space of 4",
            Vec3::new(3.0, 4.0, 100.0),
            Vec3::Y,
            4.0,
            FLY_TURN_CLIP,
            None,
        ),
        (
            "5 m off on the ground, within a space of 6",
            Vec3::new(3.0, 4.0, 100.0),
            Vec3::Y,
            6.0,
            0x172,
            None,
        ),
    ];
    for (case, at, facing, space, clip, turned) in placed {
        let (w, c) = flyer(at, facing);
        let (played, faces) = clip_and_facing(fly_with(&w, c, &place(Vec3::ZERO, 0.0), true, space, true));
        assert_eq!(played, clip, "{case}");
        if let Some(turned) = turned {
            assert_eq!(faces, turned, "{case}");
        }
    }
    let (w, c) = flyer(Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0));
    let (clip, _) = clip_and_facing(fly_with(&w, c, &place(Vec3::ZERO, 90.0), true, 1.0, true));
    assert_eq!(clip, 0x121, "a bearing of 90, facing +y: 90 degrees right of it");
}

/// When the flight plays its clip, it shall switch the controller's collision off unless the clip has event 35. [Fly
/// 0x007A2F72..0x007A2F86]
#[test]
fn the_flight_switches_collision_off_unless_its_clip_has_event_35() {
    let clip = |collision_ms| FlyClip {
        collision_ms,
        impact_ms: -1,
        length_ms: 1000,
    };
    // (case, the clip's events, collision off)
    let cases = [
        ("no clip events", None, true),
        ("no event 35", Some(clip(-1)), true),
        ("event 35", Some(clip(100)), false),
    ];
    for (case, events, off) in cases {
        match fly(20.0, 0.0, 0.0, 1.0, false, false, &|_| true, &|_| events) {
            Fly::Play { no_collision, .. } => assert_eq!(no_collision, off, "{case}"),
            other => panic!("{case}: a flight plays, not {other:?}"),
        }
    }
}

/// When the flight plays its clip, its impact fraction shall be event 36's time over the clip's length where both are
/// there and the length above 0, else 0.7. [Fly 0x007A2FB0..0x007A2FC5, s_flyDefaultEventFraction 0x00C0F6B0]
#[test]
fn the_flights_impact_fraction_is_event_36s_time_over_the_clips_length() {
    let clip = |impact_ms, length_ms| FlyClip {
        collision_ms: 0,
        impact_ms,
        length_ms,
    };
    // (case, the clip's events, the fraction)
    let cases = [
        ("event 36 at 300 of 1000", Some(clip(300, 1000)), 0.3),
        ("no event 36", Some(clip(-1, 1000)), FLY_DEFAULT_EVENT_FRACTION),
        ("a length of 0", Some(clip(300, 0)), FLY_DEFAULT_EVENT_FRACTION),
        ("no clip events", None, FLY_DEFAULT_EVENT_FRACTION),
    ];
    for (case, events, fraction) in cases {
        match fly(20.0, 0.0, 0.0, 1.0, false, false, &|_| true, &|_| events) {
            Fly::Play { fraction: f, .. } => assert_eq!(f, fraction, "{case}"),
            other => panic!("{case}: a flight plays, not {other:?}"),
        }
    }
    // The events read are the chosen clip's, and the play carries the clip, the facing and the fraction.
    let asked = std::cell::Cell::new(0);
    let events = |c: i32| {
        asked.set(c);
        Some(FlyClip {
            collision_ms: 10,
            impact_ms: 250,
            length_ms: 1000,
        })
    };
    let played = fly(0.5, 10.0, 20.0, 1.0, false, false, &|_| true, &events);
    assert_eq!(
        played,
        Fly::Play {
            clip: 0x171,
            facing: 50.0,
            fraction: 0.25,
            no_collision: false,
        }
    );
    assert_eq!(asked.get(), 0x171);
}

// The use's walk and the move to an object.

/// When a creature's use of an object starts out of reach, it shall walk to the target's use spot (its band nothing
/// about it) and then use the target; within reach it uses it at once, EVENT_TYPE_USE queued. [UseObjectStart
/// 0x00745970..0x00745A6C, MeleeRingSpot 0x0069A0E0, UseObject 0x007A78F0]
#[test]
fn a_creatures_use_walks_to_the_use_spot_then_uses_the_target() {
    // A waypoint's spot is its own position, its height included.
    for (case, at) in [
        ("a waypoint", Vec3::new(3.0, 2.0, 1.5)),
        ("another waypoint", Vec3::new(-3.0, 2.5, 0.25)),
    ] {
        let (mut w, c, target) = using(ObjectType::Waypoint, at);
        let mut grid = open_ground();
        let walk = use_walk_begun(&mut w, c, &mut Bare::default(), &mut grid).expect("a walk to the spot");
        assert_eq!((walk.target, walk.spot), (target, at), "{case}");
        let followed = matches!(
            steps(&w, c)[..],
            [SubAction::ApproachMelee(_), SubAction::UseObject { target: used }] if *used == target
        );
        assert!(followed, "{case}: the use follows the walk");
        let band = front_walk(&w, c).and_then(|k| k.band).expect("the walk's band");
        assert_eq!((band.goal, band.float2), (at.xy(), 0.0), "{case}");
        assert!(!w.finished(c), "{case}: the use waits for the walk");
        assert!(ends(&mut w, c).is_empty(), "{case}: the start ends nothing");
    }
    // Within reach of a placeable: used at once with the command's action.
    let (mut w, c, target) = use_fixture(ObjectType::Creature, Vec3::new(0.0, 0.5, 0.0), |t| use_of(t, 0.0));
    step(&mut w, &mut Bare::default(), c, 0.0);
    assert!(use_walk(&w, c).is_none() && searching(&w, c).is_none(), "no walk");
    let uses: Vec<_> = events(&mut w).into_iter().filter(|e| e.1 == EVENT_TYPE_USE).collect();
    assert_eq!(uses.len(), 1);
    assert_eq!(w.placeable(target).unwrap().action_in_use(), 0);
    assert!(w.finished(c));
}

/// When a use is given to an object that is no creature, it shall use the target from where it stands however far, with
/// no walk, and end with success at the next step. [UseObjectStart 0x0074596A, 0x00745A71]
#[test]
fn a_use_by_an_object_that_is_no_creature_uses_the_target_without_a_walk() {
    let (mut w, p, _) = use_fixture(ObjectType::Placeable, Vec3::new(4.0, 0.0, 0.0), |t| use_of(t, 0.0));
    step_on(&mut w, &mut Bare::default(), p, 0.0, &mut open_ground());
    assert!(use_walk(&w, p).is_none() && searching(&w, p).is_none(), "no walk");
    let uses = events(&mut w).into_iter().filter(|e| e.1 == EVENT_TYPE_USE).count();
    assert_eq!(uses, 1);
    assert!(w.finished(p));
    assert_eq!(ended(&mut w, p), [(USE_OBJECT, SUCCESSFUL)]);
}

/// When a creature's use asks its placeable's use spot, it shall ask with the user's personal space as the radius.
/// [UseObjectStart 0x0074597A..0x00745A02, CCCreature::PersonalSpace 0x006A21A0, ApproachMelee 0x007AA64E]
#[test]
fn a_creatures_use_asks_the_use_spot_with_its_personal_space() {
    let (mut w, c, _) = use_fixture(ObjectType::Creature, Vec3::new(3.0, 0.0, 0.0), |t| use_of(t, 0.0));
    let mut host = Bare {
        spot: Some(Vec2::new(2.0, 0.0)),
        ..Bare::default()
    };
    step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
    let space = crate::game::combat::attack::reach::per_space(&w, &crate::game::NoTables, c);
    assert_eq!(host.asked_radius.get(), Some(space));
    assert!(ends(&mut w, c).is_empty(), "the start ends nothing");
}

/// When a use's walk runs, it shall clear the body's move target, the combat approach range never asked.
/// [UseObjectStart 0x007459D3 (SetFlag(2, 1)), MoveUpdate 0x007A93F6, ClearMoveTarget 0x00742D30]
#[test]
fn a_uses_walk_keeps_no_move_target() {
    let at = Vec3::new(1.2, 0.0, 0.0);
    let (mut w, c, _) = using(ObjectType::Waypoint, at);
    let area = w.place(c).unwrap().area;
    let foe = w.add(ObjectType::Creature, "foe", "", area, Vec3::new(0.0, 1.0, 0.0));
    w.creature_data_mut(c).combat.set_attack_target(Some(foe));
    into_combat(&mut w, c);
    let mut grid = open_ground();
    let mut host = Bare {
        strafes: true,
        ..Bare::default()
    };
    let mut now = 0.0;
    while use_walk(&w, c).is_none() {
        assert!(now < 2.5 && !w.finished(c), "the walk begins");
        step_on(&mut w, &mut host, c, now, &mut grid);
        now += 0.05;
    }
    assert_eq!(
        crate::ai::strafe::within_approach_range(&w, &crate::game::NoTables, c, at, false, false),
        Some(foe),
        "fixture: the range would answer the target"
    );
    host.controller.move_target = Some(foe);
    step_on(&mut w, &mut host, c, now, &mut grid);
    assert!(!w.finished(c), "the walk is under way");
    assert_eq!(host.controller.move_target, None);
}

/// When a walk to a placeable starts, it shall arm a countdown of float 5 only for a move to the placeable with float 5
/// above 0, a use's walk never. [UseObjectStart 0x007459A5 (fresh data), MoveToObjectStart 0x0074703F (a copy),
/// ApproachMelee 0x007AA6A8]
#[test]
fn a_walk_to_a_placeable_is_timed_only_by_a_moves_float_5() {
    let at = Vec3::new(3.0, 0.0, 0.0);
    // (case, the command, timed)
    let cases: [(&str, fn(u32) -> CommandData, bool); 3] = [
        ("a use with float 5", |t| use_of(t, 1.0), false),
        ("a move with float 5", |t| move_to_object(t, 1.0, 1.0), true),
        ("a move with float 5 at 0", |t| move_to_object(t, 1.0, 0.0), false),
    ];
    for (case, command, timed) in cases {
        let (mut w, c, _) = use_fixture(ObjectType::Creature, at, command);
        let mut host = Bare {
            spot: Some(Vec2::new(2.0, 0.0)),
            ..Bare::default()
        };
        step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
        assert!(!w.finished(c), "{case}: the walk is under way");
        assert_eq!(host.carrying.approach_timer.is_some(), timed, "{case}");
    }
}

/// When a creature's move to an object starts, it shall walk to a placeable's use spot using nothing, or follow a
/// creature within float 0's range. [MoveToObjectStart 0x0074709A (sub-action 4), 0x0074709E (sub-action 15)]
#[test]
fn a_creatures_move_to_an_object_walks_to_a_placeables_spot_or_follows_a_creature() {
    let at = Vec3::new(3.0, 0.0, 0.0);
    let (mut w, c, target) = use_fixture(ObjectType::Creature, at, |t| move_to_object(t, 1.0, 0.0));
    let mut host = Bare {
        spot: Some(Vec2::new(2.0, 0.0)),
        ..Bare::default()
    };
    let walk = use_walk_begun(&mut w, c, &mut host, &mut open_ground()).expect("a walk to the use spot");
    assert_eq!(walk.target, target);
    assert!(
        !steps(&w, c).iter().any(|s| matches!(s, SubAction::UseObject { .. })),
        "no use follows the walk"
    );
    assert!(follow_walk(&w, c).is_none(), "not the ranged approach");
    // A creature: followed within the range.
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    set_health(&mut w, c, 10.0);
    let target = creature(&mut w, area, 0, at);
    set_health(&mut w, target, 10.0);
    w.add_command(c, move_to_object(target, 1.0, 0.0));
    events(&mut w);
    step_on(&mut w, &mut Bare::default(), c, 0.0, &mut open_ground());
    assert!(!w.finished(c), "the approach is under way");
    let follow = follow_walk(&w, c).expect("the ranged approach");
    assert_eq!((follow.target, follow.range), (target, (1.0, 0.0)));
    assert!(use_walk(&w, c).is_none(), "no use spot's walk");
    assert!(
        searching(&w, c).is_none_or(|s| s.kind == Search::First),
        "a walk's first search"
    );
}

/// When a creature's walk to an object that is no placeable sets off (a move to an object's, its first run out of
/// range), the body shall immediately be told the weapon state of the mode the start stored, once: 2 (sheathe) out of
/// combat, 1 (draw) in combat; when its owner is in range already, the body shall be told none. [ApproachRanged
/// 0x007AA200: the in-range return before 0x007AA489, SetWeaponState at 0x007AA493; GetMovementMode 0x00745250 stored as
/// int 2 by MoveToObjectStart 0x0074705C]
#[test]
fn a_walk_to_a_creature_that_sets_off_tells_the_body_the_starts_weapon_state_once() {
    // (case, in combat, the target's place, the modes told)
    let cases: [(&str, bool, Vec3, &[i32]); 3] = [
        ("out of combat: sheathe", false, Vec3::new(4.0, 0.0, 0.0), &[2]),
        ("in combat: draw", true, Vec3::new(4.0, 0.0, 0.0), &[1]),
        ("in range: none", false, Vec3::new(0.5, 0.0, 0.0), &[]),
    ];
    for (case, combat, at, told) in cases {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        set_health(&mut w, c, 10.0);
        let target = creature(&mut w, area, 0, at);
        set_health(&mut w, target, 10.0);
        if combat {
            into_combat(&mut w, c);
        }
        w.add_command(c, move_to_object(target, 1.0, 0.0));
        events(&mut w);
        let mut grid = open_ground();
        let mut host = Bare::default();
        for i in 0..5 {
            step_on(&mut w, &mut host, c, i as f32 * 0.05, &mut grid);
        }
        assert_eq!(host.weapon_modes, told, "{case}");
    }
}

/// When a conversation's walk to a listener with no interaction radius sets off, the body shall immediately be told the
/// weapon state of the mode the start stored: 2 (sheathe) out of combat. [StartConversationStart 0x007452A0: GetMovementMode
/// 0x00745250 stored as the follow's int 2 at 0x007453D5; ApproachRanged 0x007AA493]
#[test]
fn a_conversations_walk_to_a_listener_tells_the_body_the_starts_weapon_state() {
    let (mut w, c, _) = talker(Vec3::new(8.0, 0.0, 0.0), 0.0, Vec3::ZERO);
    let mut host = Bare::default();
    step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
    assert!(follow_walk(&w, c).is_some(), "the walk to the listener is under way");
    assert_eq!(host.weapon_modes, [2]);
}

/// When a creature's move to a placeable starts within reach of it, the move shall end with success at the next step
/// with no EVENT_TYPE_USE. [MoveToObjectStart 0x0074709A, ApproachMelee 0x007AA749..0x007AA74F]
#[test]
fn a_creatures_move_to_a_placeable_in_reach_succeeds_using_nothing() {
    let (mut w, c, _) = use_fixture(ObjectType::Creature, Vec3::new(0.0, 0.5, 0.0), |t| {
        move_to_object(t, 1.0, 0.0)
    });
    let mut host = Bare {
        spot: Some(Vec2::new(0.0, 0.25)),
        ..Bare::default()
    };
    step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
    assert!(host.weapon_modes.is_empty(), "no weapon state");
    assert!(
        searching(&w, c).is_none() && use_walk(&w, c).is_none(),
        "no search, no walk"
    );
    w.advance_step(&crate::game::NoTables);
    let all = events(&mut w);
    assert!(all.iter().all(|e| e.1 != EVENT_TYPE_USE), "no EVENT_TYPE_USE");
    let ended: Vec<_> = all
        .iter()
        .filter(|e| e.0 == c && e.1 == COMMAND_COMPLETE)
        .map(|e| (e.3[0], e.3[1]))
        .collect();
    assert_eq!(ended, [(MOVE_TO_OBJECT, SUCCESSFUL)]);
}

// The melee approach to an object (sub-action 4).

/// The use's walk to a placeable dead since it began.
fn dead_since() -> Vec<(i32, i32)> {
    let (mut w, c, p, mut host, mut grid, now) = use_walking();
    if let Some(h) = w.placeable_mut(p) {
        h.durability.health = 0;
    }
    step_on(&mut w, &mut host, c, now, &mut grid);
    ended(&mut w, c)
}

/// The use's walk to a placeable moved to another area.
fn in_another_area() -> Vec<(i32, i32)> {
    let (mut w, c, p) = use_fixture(ObjectType::Creature, Vec3::new(3.0, 0.0, 0.0), |t| use_of(t, 0.0));
    w.place_mut(p).unwrap().area += 1;
    let mut host = Bare {
        spot: Some(Vec2::new(2.0, 0.0)),
        ..Bare::default()
    };
    step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
    ended(&mut w, c)
}

/// The use's walk whose later run has movement disabled.
fn movement_disabled_later() -> Vec<(i32, i32)> {
    let (mut w, c, _, mut host, mut grid, now) = use_walking();
    w.effects_mut(c).unwrap().push(EffectData {
        flags: crate::game::combat::attack::swing::FLAG_MOVEMENT_DISABLED,
        ..EffectData::default()
    });
    step_on(&mut w, &mut host, c, now, &mut grid);
    assert!(use_walk(&w, c).is_none());
    ended(&mut w, c)
}

/// The use's first run, finding no spot.
fn no_spot_first() -> Vec<(i32, i32)> {
    let (mut w, c, _) = use_fixture(ObjectType::Creature, Vec3::new(3.0, 0.0, 0.0), |t| use_of(t, 0.0));
    let mut host = Bare::default();
    step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
    assert!(host.weapon_modes.is_empty(), "before any weapon state");
    ended(&mut w, c)
}

/// The use's walk whose countdown to the spot's next ask has run out, finding none.
fn no_spot_again() -> Vec<(i32, i32)> {
    let (mut w, c, _, mut host, mut grid, now) = use_walking();
    use_walk_mut(&mut w, c).unwrap().renew_ms = 0;
    host.spot = None;
    step_on(&mut w, &mut host, c, now, &mut grid);
    ended(&mut w, c)
}

/// The use's walk whose target moved, finding no spot.
fn moved_no_spot() -> Vec<(i32, i32)> {
    let (mut w, c, p, mut host, mut grid, now) = use_walking();
    w.place_mut(p).unwrap().position = Vec3::new(3.0, 2.0, 0.0);
    host.spot = None;
    step_on(&mut w, &mut host, c, now, &mut grid);
    ended(&mut w, c)
}

/// A move to a placeable whose countdown has run out, its spot taken again or not.
fn out_of_time(regoals: bool) -> Vec<(i32, i32)> {
    let (mut w, c, _, mut host, mut grid, now) = walking_to_placeable(|t| move_to_placeable(t, 5.0));
    host.carrying
        .approach_timer
        .as_mut()
        .expect("the countdown")
        .countdown_ms = 0;
    if regoals {
        use_walk_mut(&mut w, c).unwrap().renew_ms = 0;
        host.spot = Some(Vec2::new(2.0, 1.0));
    }
    step_on(&mut w, &mut host, c, now, &mut grid);
    ended(&mut w, c)
}

/// The use's walker that stands until the move update's standing count ends it.
fn stands() -> Vec<(i32, i32)> {
    let (mut w, c, _, mut host, mut grid, mut now) = use_walking();
    w.activity_mut(c).unwrap().ai_level.level = COUNTED_LEVEL;
    while w.orders(c).unwrap().current.is_some() {
        assert!(now < 10.0, "the standing count ends the walk");
        step_on(&mut w, &mut host, c, now, &mut grid);
        now += 0.05;
    }
    ended(&mut w, c)
}

/// A later run of a move to a door in reach, its spot asked again and none found.
fn door_in_reach() -> Vec<(i32, i32)> {
    in_reach_later(true)
}

/// A later run of a move to a placeable within 1.0 of the walker, its spot due again and none to find; a door's or not.
fn in_reach_later(door: bool) -> Vec<(i32, i32)> {
    let (mut w, c, p, mut host, mut grid, now) = walking_to_placeable(|t| move_to_placeable(t, 0.0));
    w.place_mut(p).unwrap().position = Vec3::new(0.5, 0.0, 0.0);
    if door && let Some(h) = w.placeable_mut(p) {
        h.base_type = Some(1);
    }
    use_walk_mut(&mut w, c).unwrap().renew_ms = 0;
    host.spot = None;
    step_on(&mut w, &mut host, c, now, &mut grid);
    ended(&mut w, c)
}

/// A use of a live placeable whose own spot is none (the body finds none).
fn placeable_without_a_spot() -> Vec<(i32, i32)> {
    let (mut w, c, p) = using(ObjectType::Placeable, Vec3::new(3.0, 0.0, 0.0));
    if let Some(h) = w.placeable_mut(p) {
        h.durability.health = 1;
    }
    step_on(&mut w, &mut Bare::default(), c, 0.0, &mut open_ground());
    ended(&mut w, c)
}

/// A use of a dead object of `kind`.
fn dead_target(kind: ObjectType) -> Vec<(i32, i32)> {
    let (mut w, c, _) = using(kind, Vec3::new(3.0, 0.0, 0.0));
    let mut host = Bare {
        spot: Some(Vec2::new(2.0, 0.0)),
        ..Bare::default()
    };
    step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
    assert!(
        searching(&w, c).is_none() && use_walk(&w, c).is_none(),
        "{kind:?}: nothing walked"
    );
    ended(&mut w, c)
}

/// If the melee approach to an object is refused (a target dead or elsewhere -7, movement disabled -8, no spot -5, out
/// of time -10, a walker standing -4), then it shall end its command with that result. [ApproachMelee 0x007AA560:
/// 0x007AA5D3..0x007AA5DC, 0x007AA875, 0x007AA713, 0x007AA96E, 0x007AAA25..0x007AAA44; ApproachTargetValid 0x007A59C0]
#[test]
fn a_refused_melee_approach_to_an_object_ends_its_command_with_its_result() {
    // (case, the walk refused, the command's type and result)
    let cases: [(&str, &dyn Fn() -> Vec<(i32, i32)>, (i32, i32)); 15] = [
        (
            "an item, health -1",
            &|| dead_target(ObjectType::Item),
            (USE_OBJECT, TARGET_DESTROYED),
        ),
        (
            "a trigger, health -1",
            &|| dead_target(ObjectType::Trigger),
            (USE_OBJECT, TARGET_DESTROYED),
        ),
        (
            "a store, health -1",
            &|| dead_target(ObjectType::Store),
            (USE_OBJECT, TARGET_DESTROYED),
        ),
        (
            "a placeable at health 0",
            &|| dead_target(ObjectType::Placeable),
            (USE_OBJECT, TARGET_DESTROYED),
        ),
        (
            "a target in another area",
            &in_another_area,
            (USE_OBJECT, TARGET_DESTROYED),
        ),
        (
            "a target dead since the walk began",
            &dead_since,
            (USE_OBJECT, TARGET_DESTROYED),
        ),
        (
            "movement disabled at a later run",
            &movement_disabled_later,
            (USE_OBJECT, TURN_DISABLED),
        ),
        (
            "no spot at the first run",
            &no_spot_first,
            (USE_OBJECT, crate::game::swing::NO_SPACE),
        ),
        (
            "a placeable whose own spot is none",
            &placeable_without_a_spot,
            (USE_OBJECT, crate::game::swing::NO_SPACE),
        ),
        (
            "no spot when it is asked again",
            &no_spot_again,
            (USE_OBJECT, crate::game::swing::NO_SPACE),
        ),
        (
            "no spot for a target moved",
            &moved_no_spot,
            (USE_OBJECT, crate::game::swing::NO_SPACE),
        ),
        (
            "a door in reach, asked again, none",
            &door_in_reach,
            (MOVE_TO_OBJECT, crate::game::swing::NO_SPACE),
        ),
        (
            "a move's countdown run out",
            &|| out_of_time(false),
            (MOVE_TO_OBJECT, crate::game::approach::TIMEOUT),
        ),
        (
            "run out as it takes a new spot",
            &|| out_of_time(true),
            (MOVE_TO_OBJECT, crate::game::approach::TIMEOUT),
        ),
        ("a walker that stands", &stands, (USE_OBJECT, INVALID_PATH)),
    ];
    for (case, refused, result) in cases {
        assert_eq!(refused(), [result], "{case}");
    }
}

/// When the melee approach's later run finds its walker within 1.0 of a placeable that is no door, it shall answer
/// arrived before its spot is asked again, so the move ends with success. [ApproachMelee 0x007AA893..0x007AA8D7]
#[test]
fn a_melee_approachs_later_run_in_reach_of_a_placeable_arrives_before_asking_its_spot() {
    assert_eq!(in_reach_later(false), [(MOVE_TO_OBJECT, SUCCESSFUL)]);
}

/// When the melee approach's walk sets off, the body shall immediately be told the weapon state of the start's int 2 (1
/// in combat, else 2), once. [ApproachMelee 0x007AA75D..0x007AA76E, 0x007AA7A5 (the band the spot's alone), 0x007AA684
/// (movement disabled not asked at the first run); GetMovementMode 0x00745250 stored at 0x00745A1B]
#[test]
fn a_melee_approach_that_sets_off_tells_the_body_its_weapon_state_once() {
    for (case, combat, mode) in [("out of combat", false, 2), ("in combat", true, 1)] {
        let (mut w, c, _) = use_fixture(ObjectType::Creature, Vec3::new(3.0, 0.0, 0.0), |t| use_of(t, 0.0));
        if combat {
            into_combat(&mut w, c);
        }
        let mut host = Bare {
            spot: Some(Vec2::new(2.0, 0.0)),
            ..Bare::default()
        };
        let mut grid = open_ground();
        step_on(&mut w, &mut host, c, 0.0, &mut grid);
        assert_eq!(host.weapon_modes, [mode], "{case}");
        let mut now = 0.05;
        while use_walk(&w, c).is_none() {
            assert!(now < 2.5 && !w.finished(c), "{case}: the walk begins");
            step_on(&mut w, &mut host, c, now, &mut grid);
            now += 0.05;
        }
        step_on(&mut w, &mut host, c, now, &mut grid);
        assert_eq!(host.weapon_modes, [mode], "{case}: the first run's alone");
        assert_eq!(
            front_walk(&w, c).and_then(|k| k.band).expect("the band").float2,
            0.0,
            "{case}"
        );
    }
    // The first run with movement disabled goes on to its walk.
    let (mut w, c, _) = use_fixture(ObjectType::Creature, Vec3::new(3.0, 0.0, 0.0), |t| use_of(t, 0.0));
    w.effects_mut(c).unwrap().push(EffectData {
        flags: crate::game::combat::attack::swing::FLAG_MOVEMENT_DISABLED,
        ..EffectData::default()
    });
    let mut host = Bare {
        spot: Some(Vec2::new(2.0, 0.0)),
        ..Bare::default()
    };
    step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
    assert!(w.orders(c).unwrap().current.is_some(), "the command goes on");
    assert!(searching(&w, c).is_some() || use_walk(&w, c).is_some(), "its walk");
}

/// While the melee approach walks, it shall ask its spot again only once 1500 ms of updates have run out or its target
/// has moved, its walk going on with what is left otherwise. [ApproachMelee 0x007AA6E6, 0x007AA71D, 0x007AA8DD..
/// 0x007AA92D; ApproachGoalMoved 0x007A50F0; USE_SPOT_RENEW_MS]
#[test]
fn a_melee_approach_asks_its_spot_again_only_once_1500_ms_ran_out_or_its_target_moved() {
    let (mut w, c, _, mut host, mut grid, now) = use_walking();
    let walk = use_walk(&w, c).expect("the walk");
    assert_eq!(walk.seen, Vec2::new(3.0, 0.0), "the target's place kept");
    assert!(walk.renew_ms <= crate::game::approach::USE_SPOT_RENEW_MS && walk.renew_ms > 0);
    assert_eq!(walk.spot.xy(), Vec2::new(2.0, 0.0));
    let left = walk.renew_ms;
    // No spot to find: an ask would fail the walk.
    host.spot = None;
    step_on(&mut w, &mut host, c, now, &mut grid);
    assert!(w.orders(c).unwrap().current.is_some(), "nothing asked");
    assert_eq!(
        use_walk(&w, c).expect("the walk").renew_ms,
        left - BENCH_MS as i32,
        "one update's milliseconds off"
    );
}

/// When the melee approach asks its spot again, it shall take a spot more than 0.1 m from its own as the new goal, and
/// within 0.1 m keep its goal, its countdown back at 1500 ms. [ApproachMelee 0x007AA976..0x007AA9A4]
#[test]
fn a_melee_approach_takes_a_spot_asked_again_as_its_goal_only_past_a_tenth() {
    let (mut w, c, _, mut host, mut grid, now) = use_walking();
    use_walk_mut(&mut w, c).unwrap().renew_ms = 0;
    host.spot = Some(Vec2::new(2.05, 0.0));
    step_on(&mut w, &mut host, c, now, &mut grid);
    assert!(searching(&w, c).is_none(), "no new search for 0.05 m");
    let u = use_walk(&w, c).expect("the walk goes on");
    assert_eq!(u.spot.xy(), Vec2::new(2.0, 0.0));
    assert_eq!(u.renew_ms, crate::game::approach::USE_SPOT_RENEW_MS);
    let (mut w, c, _, mut host, mut grid, now) = use_walking();
    use_walk_mut(&mut w, c).unwrap().renew_ms = 0;
    host.spot = Some(Vec2::new(2.0, 1.0));
    step_on(&mut w, &mut host, c, now, &mut grid);
    assert!(!w.finished(c));
    let goal = searching(&w, c)
        .map(|s| s.goal.xy())
        .or(use_walk(&w, c).map(|u| u.spot.xy()));
    assert_eq!(goal, Some(Vec2::new(2.0, 1.0)), "the new spot is the goal");
}

/// When the move update answers -9 with the melee approach's own target as the blocker, the approach shall ask its spot
/// again and walk on, on every such -9; a retry that finds no spot fails with -5. [ApproachMelee 0x007AA7D1..
/// 0x007AA862, 0x007AA822, 0x007AA846]
#[test]
fn a_melee_approach_barred_by_its_own_target_asks_its_spot_again_each_time() {
    // A wall of blocked cells across column 12 (x 1.25), its middle rows a shut door (kind 7), the placeable on the
    // door.
    let barred = || {
        let mut g = open_ground();
        for row in 0..20 {
            g.set_kind(row, 12, if (9..=11).contains(&row) { 7 } else { 8 });
        }
        g
    };
    let run = |spot_on_retry: Option<Vec2>| {
        let (mut w, c, p) = use_fixture(ObjectType::Creature, Vec3::new(1.25, 0.25, 0.0), |t| use_of(t, 0.0));
        let mut host = Bare {
            spot: Some(Vec2::new(2.0, 0.25)),
            ..Bare::default()
        };
        let mut grid = barred();
        let mut retries = 0;
        for i in 0..60 {
            step_with(&mut w, &mut host, c, i as f32 * 0.05, Some(&mut grid), Some(&COVERING));
            let respot = match steps(&w, c).first() {
                Some(SubAction::ApproachMelee(step)) => step
                    .walk
                    .searching
                    .as_ref()
                    .filter(|s| s.calls == 0 && s.kind == Search::Respot)
                    .map(|_| step.renew_ms),
                _ => None,
            };
            if let Some(renew_ms) = respot {
                assert_eq!(renew_ms, crate::game::approach::USE_SPOT_RENEW_MS);
                retries += 1;
                host.spot = spot_on_retry;
            }
            if w.finished(c) {
                break;
            }
        }
        (w, c, p, retries)
    };
    let (mut w, c, p, retries) = run(Some(Vec2::new(2.0, 0.25)));
    assert_eq!(w.path_blocker(c), Some(p), "the target bars the path");
    assert!(retries >= 2, "asked again on each -9: {retries}");
    assert!(ended(&mut w, c).is_empty(), "the walk goes on");
    let (mut w, c, _, retries) = run(None);
    assert_eq!(retries, 1);
    assert_eq!(ended(&mut w, c), [(USE_OBJECT, crate::game::swing::NO_SPACE)]);
}

// The walk's own rules.

/// When a creature waits for one in its way with time left, the body's movement shall immediately drop its walk: idle,
/// no path, no speed, no stop clip, no stamp; a wait run out drops nothing. [CCCreature::UpdateMovement 0x006BB8E7,
/// DropWalk 0x006A2A20]
#[test]
fn a_wait_for_a_creature_in_the_way_with_time_left_drops_the_walk() {
    let goal = Vec3::new(2.0, 0.0, 0.0);
    let walking = || MovementController::<()> {
        motion: Motion::Moving,
        speed: 1.5,
        path: vec![Vec3::ZERO, Vec3::X, goal],
        next: 1,
        ..Default::default()
    };
    // (case, the wait's time left, whether dropped)
    for (case, left, drops) in [("time left", 100, true), ("run out", 0, false)] {
        let mut carrying = Carrying {
            blocked: Blocked::Waiting(left),
            ..Carrying::default()
        };
        let mut walker = walking();
        assert_eq!(carrying.movement_tick(&mut walker, 16), drops, "{case}");
        if drops {
            assert_eq!(walker.motion, Motion::Idle, "{case}");
            assert!(walker.path.is_empty(), "{case}");
            assert_eq!(walker.speed, 0.0, "{case}");
            assert!(!walker.stop_pending, "{case}: no stop clip");
            assert!(!walker.obstacle_due, "{case}: no stamp");
        } else {
            assert_eq!((walker.motion, walker.path.len()), (Motion::Moving, 3), "{case}");
        }
    }
}

/// When a walk's path search is fresh, it shall ask the body's stop only for a walk not yet begun: a retarget, a
/// re-goal, a re-path and a use's retry keep the walker's movement. [MoveUpdate 0x007A9130 (StopMovement(!flag 0)
/// 0x006A9430)]
#[test]
fn only_a_new_walks_search_asks_the_bodys_stop() {
    // (case, the search, whether it asks the stop)
    let cases = [
        ("a new walk's", Search::First, true),
        ("a retarget", Search::Retarget, false),
        ("a re-goal", Search::Regoal, false),
        ("a re-path", Search::Repath, false),
        ("a use's retry", Search::Respot, false),
    ];
    for (case, kind, asks) in cases {
        assert_eq!(kind.asks_stop(), asks, "{case}");
    }
}
