//! The party's requirements: following, the party's tick, the click's move and the group move (`CCParty::Update`,
//! `PartyFollow`, `CCParty::MoveGroupTo`, `PlayerSteering::MoveToPoint`, the explore mode's move click). A
//! requirement's cases are the named rows of its test's table.

use super::*;
use crate::game::combat::combat_data::CombatState;
use crate::game::commands::MOVE_TO_LOCATION;
use crate::game::commands::{CommandData, FLAG_PLAYER, FLAG_REGOAL, FLAG_RUN, Location, PLAY_ANIMATION};
use crate::game::party::follow::MOVE_DELAY;
use crate::game::party::follow::Motion;
use crate::game::party::follow::get_follower_would_be_location;
use crate::game::party::follow::group_move;
use crate::game::party::follow::should_move;
use crate::game::party::follow::*;
use crate::game::party::membership::set_follower_state;
use crate::game::party::selection::select_all;
use crate::game::party::selection::set_selection;
use crate::gui::GameMode;
use crate::math::Vec2;
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::test_support::creature;
use crate::test_support::world;
use crate::world::placement::SafeSearch;

mod catch_up;
mod follower_eligibility;
mod follower_orders;
mod formation;
mod group_movement;
mod jumps;
mod move_clicks;
mod party_tick;
mod player_orders;

/// The distance of the follow's moves (0x00B1CE64).
const FOLLOW_MOVE_DISTANCE: f32 = 1e-6;

/// Fixture: far enough behind the leader that a follower sets off, within its perception.
const BEHIND: Vec3 = Vec3::new(0.0, -20.0, 0.0);

/// Fixture: each follower's perception range, its template's load's (ranges.gda's PrimaryRange at class 9 as the game
/// ships it).
const FOLLOWER_RANGE: f32 = 30.0;

/// A world with the hero at the origin facing +y (facing 0), exploring, and `n` followers in its
/// party, each perceived by it, at `at`.
fn party(n: usize, at: Vec3) -> (World, Vec<u32>) {
    let (mut w, hero) = hero_alone();
    let area = w.place(hero).unwrap().area;
    let followers = (0..n)
        .map(|i| {
            let f = w.add(ObjectType::Creature, &format!("f{i}"), "", area, at);
            set_follower_state(&mut w, f, ACTIVE);
            w.creature_data_mut(hero).perception.insert(f);
            w.creature_data_mut(f).perception.set_range(FOLLOWER_RANGE);
            f
        })
        .collect();
    (w, followers)
}

/// A creature in the hero's area at `at`, perceived by it, made a non-party follower (`AddNonPartyFollower`).
fn non_party(w: &mut World, tag: &str, at: Vec3) -> u32 {
    let hero = w.hero();
    let area = w.place(hero).unwrap().area;
    let o = w.add(ObjectType::Creature, tag, "", area, at);
    w.creature_data_mut(hero).perception.insert(o);
    crate::game::party::membership::add_non_party_follower(&mut functions(w).game, o);
    o
}

fn follow_update(game: &mut crate::game::Game<'_>) {
    crate::game::party::follow::follow_update(game, &mut |_, _| false);
}

/// The script functions over `w` reading `tables`.
fn functions_with<'a>(w: &'a mut World, tables: &'a dyn crate::world::game::Data) -> Functions<'a> {
    let mut f = functions(w);
    f.game.tables = tables;
    f
}

/// The script functions with the install's commands.gda add behaviours.
fn commands(w: &mut World) -> Functions<'_> {
    functions_with(w, &crate::game::commands::queue::CommandsGda)
}

/// The party's update where the controlled creature's turn runs it (`Turn::party_update`), as the world pass calls it.
fn follow(w: &mut World, seconds: f32) {
    let leader = controlled(w.party_state());
    if !crate::frame::turn_of(w, leader).is_some_and(|t| t.party_update()) {
        return;
    }
    party_follow(&mut commands(w).game, seconds, &mut |_, _| false);
}

/// [`follow`] over a walk grid of the test's own.
fn follow_with(w: &mut World, grid: &dyn crate::world::game::Data) {
    party_follow(&mut functions_with(w, grid).game, 0.6, &mut |_, _| false);
}

/// What a creature is doing or is to do first: its kind, its place, whether it runs.
fn goal(w: &World, o: u32) -> Option<(i32, Vec3, bool)> {
    let o = w.orders(o)?;
    let c = o.current.as_ref().or(o.commands.front())?;
    Some((c.kind, c.location()?.position, c.flag(FLAG_RUN)))
}

/// Within 1e-4 m on each axis.
fn near(a: Vec3, b: Vec3) -> bool {
    (a - b).to_array().iter().all(|d| d.abs() < 1e-4)
}

/// `get_follower_would_be_location` with a host-less `Functions` over `w`.
fn would_be_of(w: &mut World, o: u32, leader: u32) -> Option<Vec3> {
    get_follower_would_be_location(&mut functions(w).game, o, leader)
}

/// `would_be_location` with a host-less `Functions` over `w`.
fn would_be(w: &mut World, follower: u32, leader: u32, slot: i32, arrival: bool) -> Option<Vec3> {
    would_be_location(&mut functions(w).game, follower, leader, slot, arrival)
}

/// A walk grid's NearestFree as a slot's free ground asks it (`SlotLocation` 0x007605B0 at 0x00760703), with
/// commands.gda's add behaviours: `found` answers each spot, and each ask is kept (the spot, the direction, the reach,
/// the mover's radius).
struct FreeGround<'a> {
    found: &'a dyn Fn(Vec3) -> SafeSearch,
    asked: std::cell::RefCell<Vec<(Vec3, Vec2, f32, f32)>>,
}

impl<'a> FreeGround<'a> {
    fn new(found: &'a dyn Fn(Vec3) -> SafeSearch) -> Self {
        Self {
            found,
            asked: Default::default(),
        }
    }
}

impl crate::world::game::Data for FreeGround<'_> {
    fn m2da_int(&self, table: i32, column: &str, row: i32, label: &str) -> Option<i32> {
        crate::world::game::Data::m2da_int(&crate::game::commands::queue::CommandsGda, table, column, row, label)
    }
    fn nearest_free(
        &self,
        _: &World,
        _: Option<&crate::ai::pathfinding::grid::WalkGrid>,
        at: Vec3,
        dir: Vec2,
        reach: f32,
        probe: &crate::world::placement::SafeProbe,
    ) -> Option<SafeSearch> {
        self.asked.borrow_mut().push((at, dir, reach, probe.half));
        Some((self.found)(at))
    }
}

/// The creature's party byte (+0xC95, `InPartyByte` 0x0069F140) set, as its update sets it for a party member.
fn party_byte(w: &mut World, o: u32) {
    w.creature_data_mut(o).timers.party_byte = true;
}

/// The creature put at `at`.
fn put(w: &mut World, o: u32, at: Vec3) {
    w.place_mut(o).unwrap().position = at;
}

/// The host's word that `o` walks a path ending at `destination` along `direction`.
fn walk_to(w: &mut World, o: u32, destination: Vec3, direction: Vec2) {
    w.insert_part(
        o,
        Motion {
            destination: Some(destination),
            path_goal: destination,
            direction,
        },
    );
}

fn set_combat(w: &mut World, o: u32, state: CombatState) {
    w.creature_data_mut(o).combat.set_state(state);
}

/// A walk grid as `SlotLocation` asks it: the free spot NearestFree finds, whether the straight walk passes,
/// what GetSafeLocation writes, and what it was asked (the centre, minimum and maximum radius); and the straight walk's
/// start and goal as it was asked.
struct SlotGrid {
    free: Option<Vec3>,
    straight: bool,
    safe: SafeSearch,
    asked: std::cell::Cell<Option<(Vec3, f32, f32)>>,
    walked: std::cell::Cell<Option<(Vec3, Vec3)>>,
}

impl SlotGrid {
    fn new(free: Option<Vec3>, straight: bool, safe: SafeSearch) -> Self {
        Self {
            free,
            straight,
            safe,
            asked: std::cell::Cell::new(None),
            walked: std::cell::Cell::new(None),
        }
    }
}

impl crate::world::game::Data for SlotGrid {
    fn m2da_int(&self, table: i32, column: &str, row: i32, label: &str) -> Option<i32> {
        // commands.gda's add behaviours, as the follow's commands are queued with them.
        crate::world::game::Data::m2da_int(&crate::game::commands::queue::CommandsGda, table, column, row, label)
    }
    fn nearest_free(
        &self,
        _: &World,
        _: Option<&crate::ai::pathfinding::grid::WalkGrid>,
        _: Vec3,
        _: Vec2,
        _: f32,
        _: &crate::world::placement::SafeProbe,
    ) -> Option<SafeSearch> {
        Some(crate::test_support::found_or_nothing(self.free))
    }
    fn walk_straight(
        &self,
        _: Option<&crate::ai::pathfinding::grid::WalkGrid>,
        from: Vec3,
        to: Vec3,
        _: crate::ai::pathfinding::area_grids::PathfinderMover,
    ) -> Option<bool> {
        self.walked.set(Some((from, to)));
        Some(self.straight)
    }
    fn get_safe_location(
        &self,
        _: &World,
        _: Option<&crate::ai::pathfinding::grid::WalkGrid>,
        at: Vec3,
        ask: crate::ai::pathfinding::placement::SafeLocationAsk,
        _: &crate::world::placement::SafeProbe,
    ) -> Option<SafeSearch> {
        // `SlotLocation` and `WouldBeLocation` ask reachable 1, snap 0 (0x007607CD, 0x0076092B).
        assert!(ask.reachable && !ask.snap, "{ask:?}");
        self.asked.set(Some((at, ask.min_radius, ask.max_radius)));
        Some(self.safe)
    }
}

/// `should_move` with a humanoid's personal space (0.35 m), slot 0, the hero leading.
fn moves(w: &mut World, follower: u32) -> bool {
    let leader = w.hero();
    let f = crate::world::game::human_spaces(w);
    should_move(f.game.world, f.game.tables, follower, leader, 0)
}

/// A move to a location, not the player's, to the origin.
fn script_move() -> CommandData {
    CommandData {
        kind: MOVE_TO_LOCATION,
        vectors: Location::default().command_vectors(),
        ..CommandData::default()
    }
}

fn command(kind: i32) -> CommandData {
    CommandData {
        kind,
        ..CommandData::default()
    }
}

/// A follower far behind a perceiving leader whose current move's walk is done, waiting for its step's end.
fn with_a_finished_move() -> (World, u32, u64) {
    let (mut w, f) = party(1, BEHIND);
    w.add_command(f[0], script_move());
    w.start_next(f[0], &crate::game::NoTables);
    w.complete(&crate::game::NoTables, f[0], crate::game::commands::SUCCESSFUL);
    assert!(w.finished(f[0]));
    let id = w.orders(f[0]).unwrap().current.as_ref().unwrap().id;
    (w, f[0], id)
}

/// A world from [`party`] with the hero's orientation along +y, all selected and the sides free to swap.
fn group(n: usize, at: Vec3) -> (World, Vec<u32>) {
    let (mut w, f) = party(n, at);
    let hero = w.hero();
    w.place_mut(hero).unwrap().orientation = Vec3::new(0.0, 1.0, 0.0);
    w.party_state_mut().follow.since_flip = 1.0;
    select_all(&mut w);
    (w, f)
}

fn queued(w: &World, o: u32) -> Vec<CommandData> {
    w.orders(o).unwrap().commands.iter().cloned().collect()
}

fn current(w: &World, o: u32) -> CommandData {
    w.orders(o).unwrap().current.clone().unwrap()
}
