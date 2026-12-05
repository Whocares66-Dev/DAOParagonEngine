//! The party's requirements: following, the party's tick, the click's move and the group move (`CCParty::Update`,
//! `PartyFollow`, `CCParty::MoveGroupTo`, `PlayerSteering::MoveToPoint`, the explore mode's move click). A
//! requirement's cases are the named rows of its test's table.

use super::*;
use crate::game::combat::attack::reach::per_space;
use crate::game::combat::combat_data::CombatState;
use crate::game::combat::perception::distance_2d;
use crate::game::commands::JUMP_TO_LOCATION;
use crate::game::commands::MOVE_TO_LOCATION;
use crate::game::commands::{CommandData, DEATHBLOW, FLAG_PLAYER, FLAG_REGOAL, FLAG_RUN, Location, PLAY_ANIMATION};
use crate::game::effects::EffectData;
use crate::game::effects::FLAG_DISABLE_INPUT;
use crate::game::party::follow::MOVE_DELAY;
use crate::game::party::follow::Motion;
use crate::game::party::follow::follow_update;
use crate::game::party::follow::get_follower_would_be_location;
use crate::game::party::follow::group_move;
use crate::game::party::follow::should_move;
use crate::game::party::follow::slot_of;
use crate::game::party::follow::*;
use crate::game::party::membership::set_follower_state;
use crate::game::party::selection::select_all;
use crate::game::party::selection::selection;
use crate::game::party::selection::set_selection;
use crate::gui::GameMode;
use crate::math::Vec2;
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::SET_LOCAL_INT;
use crate::test_support::creature;
use crate::test_support::trace::{Seen, Trace, seen};
use crate::test_support::world;
use crate::world::placement::SafeSearch;

/// A follower farther than this from the leader catches up (0x00AE1998), a metre more adding 1 / 2.5 m/s (0x0076050B).
const CATCH_UP_FROM: f32 = 2.0;
const CATCH_UP_PER: f32 = 2.5;
/// The sides flip at most this often, seconds (0x00C1CED0).
const FLIP_EVERY: f32 = 0.26;
/// A spot this near on the ground is not issued (0x00ADDC94).
const NEAR: f32 = 1.0;
/// A slot past the walking formation is this long (0x00AE7308).
const SLOT_LENGTH_PAST: f32 = 5.0;
/// GetSafeLocation's reach for a slot past the formation (0x00ADEF1C) and for an arrival slot (0x00AE7308).
const PAST_SLOTS_SAFE_REACH: f32 = 4.0;
const ARRIVAL_SAFE_REACH: f32 = 5.0;
/// script.ldf's EVENT_TYPE_INVENTORY_FULL (0x00631065).
const EVENT_INVENTORY_FULL: i32 = crate::scripting::event_types::inventory_full::KIND;
/// The sequence number the follow's ForScript_RemoveCommand is given (0x007610A4).
const FOLLOW_REMOVED_COMMAND: u64 = 20;
/// The distance of the follow's moves (0x00B1CE64).
const FOLLOW_MOVE_DISTANCE: f32 = 1e-6;
/// A click's same point is ignored this long, the real clock's milliseconds (0x0076404A).
const REPEAT_WITHIN_MS: u32 = 1000;
/// A click this near the walk's goal orders nothing, metres (0x00AE7D70).
const SAME_DESTINATION: f32 = 0.1;
/// Each group mover's start is put off this much more, milliseconds (0x006389F0).
const STAGGER_MS: i32 = 300;
/// The training step a move click answers (0x0070CAAB).
const TRAINING_MOVE: i32 = 0x431;
/// script.ldf's `EFFECT_FLAG_DISABLE_MOVEMENT`.
const DISABLE_MOVEMENT: i32 = 1;
/// Fixture: far enough behind the leader that a follower sets off, within its perception.
const BEHIND: Vec3 = Vec3::new(0.0, -20.0, 0.0);
/// Fixture: far enough behind the leader to be out of any perception range.
const FAR_BEHIND: Vec3 = Vec3::new(0.0, -80.0, 0.0);

/// A world with the hero at the origin facing +y (facing 0), exploring, and `n` followers in its
/// party, each perceived by it, at `at`.
fn party(n: usize, at: Vec3) -> (World, Vec<u32>) {
    let mut w = World::default();
    let hero = w.hero();
    let area = w.add(ObjectType::Area, "area", "", w.module(), Vec3::ZERO);
    w.put_in_area(hero, area);
    let mut followers = Vec::new();
    for i in 0..n {
        let f = w.add(ObjectType::Creature, &format!("f{i}"), "", area, at);
        set_follower_state(&mut w, f, ACTIVE);
        crate::test_support::creature_data_mut(w.get_mut(hero).unwrap())
            .perception
            .insert(f);
        followers.push(f);
    }
    (w, followers)
}

/// A creature in the hero's area at `at`, perceived by it, made a non-party follower (`AddNonPartyFollower`).
fn non_party(w: &mut World, tag: &str, at: Vec3) -> u32 {
    let hero = w.hero();
    let area = w.place(hero).unwrap().area;
    let o = w.add(ObjectType::Creature, tag, "", area, at);
    crate::test_support::creature_data_mut(w.get_mut(hero).unwrap())
        .perception
        .insert(o);
    crate::game::party::membership::add_non_party_follower(w, o);
    o
}

/// The script functions with the install's commands.gda add behaviours.
fn commands(w: &mut World) -> Functions<'_> {
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = Some(&crate::game::commands::queue::CommandsGda);
    f
}

/// The party's update where the controlled creature's turn runs it (`Turn::party_update`), as the world pass calls it.
fn follow(w: &mut World, seconds: f32) {
    let leader = controlled(w);
    if !crate::frame::turn_of(w, leader).is_some_and(|t| t.party_update()) {
        return;
    }
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = Some(&crate::game::commands::queue::CommandsGda);
    party_follow(&mut f.game, seconds, None);
}

/// [`follow`] over a walk grid of the test's own.
fn follow_with(w: &mut World, grid: &dyn crate::world::game::Data) {
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = Some(grid);
    party_follow(&mut f.game, 0.6, None);
}

/// What a creature is doing or is to do first: its kind, its place, whether it runs.
fn goal(w: &World, o: u32) -> Option<(i32, Vec3, bool)> {
    let o = w.orders(o)?;
    let c = o.current.as_ref().or(o.commands.front())?;
    Some((c.kind, c.location?.position, c.ints.first() == Some(&1)))
}

/// Within 1e-4 m on each axis.
fn near(a: Vec3, b: Vec3) -> bool {
    (a - b).to_array().iter().all(|d| d.abs() < 1e-4)
}

/// `get_follower_would_be_location` with a host-less `Functions` over `w`.
fn would_be_of(w: &mut World, o: u32, leader: u32, ground: Option<Ground>) -> Option<Vec3> {
    get_follower_would_be_location(&mut crate::scripting::delivery::functions(w).game, o, leader, ground)
}

/// `would_be_location` over `w` with `grid` as the host, the hero leading.
fn would_be_with(
    w: &mut World,
    grid: &dyn crate::world::game::Data,
    follower: u32,
    slot: i32,
    arrival: bool,
) -> Option<Vec3> {
    let leader = w.hero();
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = Some(grid);
    would_be_location(&mut f.game, follower, leader, slot, arrival, None)
}

/// The creature's party byte (+0xC95, `InPartyByte` 0x0069F140) set, as its update sets it for a party member.
fn party_byte(w: &mut World, o: u32) {
    crate::test_support::creature_data_mut(w.get_mut(o).unwrap())
        .timers
        .party_byte = true;
}

/// The creature put at `at`.
fn put(w: &mut World, o: u32, at: Vec3) {
    w.place_mut(o).unwrap().position = at;
}

/// The host's word that `o` walks a path ending at `destination` along `direction`.
fn walk_to(w: &mut World, o: u32, destination: Vec3, direction: Vec2) {
    w.party_state.motion.insert(o, Motion { destination, direction });
}

fn set_combat(w: &mut World, o: u32, state: CombatState) {
    crate::test_support::creature_data_mut(w.get_mut(o).unwrap())
        .combat
        .set_state(state);
}

/// Gives `o` an effect with these flags (`GetEffectsFlags` 0x00A64740 ORs them in).
fn disable(w: &mut World, o: u32, flags: i32) {
    w.effects_mut(o).unwrap().push(EffectData {
        flags,
        ..EffectData::default()
    });
}

/// A walk grid as `SlotLocation` asks it: the free spot `free_formation_spot` gives, whether the straight walk passes,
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
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn free_formation_spot(&self, _: Vec3, _: Vec3) -> Option<Vec3> {
        self.free
    }
    fn walk_straight(&self, from: Vec3, to: Vec3, _: crate::ai::pathfinding::Mover) -> Option<bool> {
        self.walked.set(Some((from, to)));
        Some(self.straight)
    }
    fn safe_search_beyond(
        &self,
        at: Vec3,
        min: f32,
        max: f32,
        _: &crate::world::placement::SafeProbe,
    ) -> Option<SafeSearch> {
        self.asked.set(Some((at, min, max)));
        Some(self.safe)
    }
}

/// `IsStillPerceived`'s room and ray answers for `CatchUpMembers`: clear, or every ray blocked.
fn clear(_: &World, _: u32, _: u32) -> bool {
    true
}

fn blocked(_: &World, _: u32, _: u32) -> bool {
    false
}

/// Scripts that have none: each event asked of one is logged as "no script {name} for event {kind} of {object}".
struct NoScripts;

impl crate::scripting::events::Scripts for NoScripts {
    fn load(&mut self, _: &str) -> Option<std::sync::Arc<crate::scripting::machine::Script>> {
        None
    }
}

/// `CCParty::Update` (0x00630F60) run by `seconds`.
fn party_update(w: &mut World, seconds: f32) {
    let mut scripts = NoScripts;
    let mut f = crate::scripting::delivery::functions(w);
    f.game.scripts = Some(&mut scripts);
    party_follow(&mut f.game, seconds, None);
}

/// A lone hero, controlled, its catch-up set, so a run of the follow update (its `ResetCatchUp`) shows.
fn lone_hero() -> (World, u32) {
    let (mut w, _) = party(0, Vec3::ZERO);
    let hero = w.hero();
    set_selection(&mut w, hero, false);
    w.party_state.catch_up.insert(hero, 2.0);
    (w, hero)
}

/// `should_move` with every personal space 0.5 m.
fn moves_with_half_metre_spaces(w: &mut World, follower: u32, leader: u32, slot: usize) -> bool {
    let data = crate::test_support::TableRows::default().float(
        crate::TABLE_APPEARANCE,
        "PerSpace",
        crate::test_support::ANY,
        0.5,
    );
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = Some(&data);
    should_move(f.game.world, f.game.tables(), follower, leader, slot)
}

/// `should_move` with a humanoid's personal space (0.35 m), slot 0, the hero leading.
fn moves(w: &mut World, follower: u32) -> bool {
    let leader = w.hero();
    let f = crate::world::game::human_spaces(w);
    should_move(f.game.world, f.game.tables(), follower, leader, 0)
}

/// A move to a location, not the player's, to the origin.
fn script_move() -> CommandData {
    CommandData {
        kind: MOVE_TO_LOCATION,
        ints: vec![0, 0],
        location: Some(Location::default()),
        ..CommandData::default()
    }
}

/// A move numbered `id`, the player's or not.
fn walk(id: u64, player: bool) -> CommandData {
    let mut c = CommandData {
        id,
        kind: MOVE_TO_LOCATION,
        ..CommandData::default()
    };
    c.set_flag(FLAG_PLAYER, player);
    c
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
    w.complete(f[0], crate::game::commands::SUCCESSFUL);
    assert!(w.finished(f[0]));
    let id = w.orders(f[0]).unwrap().current.as_ref().unwrap().id;
    (w, f[0], id)
}

/// A follower far behind a perceiving leader, playing an animation, with a static wait numbered `number` queued behind
/// it; the kinds of its queue after one plan.
fn queue_after_a_plan_with_a_static_wait_numbered(number: u64) -> Vec<i32> {
    let (mut w, f) = party(1, BEHIND);
    w.orders_mut(f[0]).unwrap().current = Some(CommandData {
        id: 7,
        kind: PLAY_ANIMATION,
        ..CommandData::default()
    });
    w.orders_mut(f[0]).unwrap().commands.push_back(CommandData {
        id: number,
        kind: crate::game::commands::WAIT,
        is_static: true,
        ..CommandData::default()
    });
    follow_update(&mut commands(&mut w).game, None);
    let o = w.orders(f[0]).unwrap();
    assert!(o.current.is_none(), "the new move's hard clear ends the animation");
    o.commands.iter().map(|c| c.kind).collect()
}

/// A world from [`party`] with the hero's orientation along +y, all selected and the sides free to swap.
fn group(n: usize, at: Vec3) -> (World, Vec<u32>) {
    let (mut w, f) = party(n, at);
    let hero = w.hero();
    w.place_mut(hero).unwrap().orientation = Vec3::new(0.0, 1.0, 0.0);
    w.party_state.follow.since_flip = 1.0;
    select_all(&mut w);
    (w, f)
}

/// The start delay a creature's first queued command keeps, if any (`MoveToLocation`'s int 0).
fn delay_of(w: &World, o: u32) -> Option<i32> {
    w.orders(o).unwrap().commands.front().map(|c| c.ints[MOVE_DELAY])
}

/// `QueueMoveToLocation`'s arguments with nothing set: walked, no distance, no delay, at the back, override 0 (no
/// clear).
fn plain_move() -> QueuedMove {
    QueuedMove {
        run: false,
        distance: 0.0,
        player: false,
        delay_ms: 0,
        front: false,
        is_static: false,
        player_issued: false,
        behaviour: 0,
        pushed: false,
        follow: false,
    }
}

/// A place 5 m east, facing 90 degrees.
fn east(w: &World, o: u32) -> Location {
    Location {
        area: w.place(o).unwrap().area,
        position: Vec3::new(5.0, 0.0, 0.0),
        facing: 90.0,
        orientation: None,
    }
}

fn queued(w: &World, o: u32) -> Vec<CommandData> {
    w.orders(o).unwrap().commands.iter().cloned().collect()
}

/// The events given to `o` since the last take, by kind.
fn raised_on(w: &mut World, o: u32) -> Vec<i32> {
    std::iter::from_fn(|| w.next_given())
        .filter(|q| q.event.target == o)
        .map(|q| q.event.kind)
        .collect()
}

/// A follower whose current command is the follow's move to (1, 1): walked, distance 1e-6, start delay 300, not the
/// player's, flags 3 and 6 clear. Every event raised so far taken off.
fn following(w: &mut World, o: u32) -> u64 {
    let area = w.place(o).unwrap().area;
    let mut c = CommandData {
        kind: MOVE_TO_LOCATION,
        ints: vec![0, 0, 300],
        floats: vec![FOLLOW_MOVE_DISTANCE],
        location: Some(Location {
            area,
            position: Vec3::new(1.0, 1.0, 0.0),
            facing: 0.0,
            orientation: None,
        }),
        ..CommandData::default()
    };
    c.set_flag(crate::ai::in_way::FLAG_FOLLOW, true);
    w.add_command(o, c);
    w.start_next(o, &crate::game::NoTables);
    while w.next_given().is_some() {}
    w.orders(o).unwrap().current.as_ref().unwrap().id
}

/// The click's call as `MoveGroupTo` (0x006389F0) makes it: distance 0, playerIssued 1.
fn click(w: &mut World, o: u32, spot: Location, run: bool, delay_ms: i32) {
    issue_move(&mut commands(w).game, o, spot, run, true, delay_ms);
}

fn current(w: &World, o: u32) -> CommandData {
    w.orders(o).unwrap().current.clone().unwrap()
}

/// A move click at `point` with the training mode waiting for 1073 and the tutorial's script marking the hero's
/// "moved": whether the tutorial's event ran.
fn click_tells_the_training(w: &mut World, point: Vec3) -> bool {
    use crate::scripting::machine::{Op, Script};
    use crate::scripting::value::Value;
    use std::sync::Arc;
    struct Tutorial(Arc<Script>);
    impl crate::scripting::events::Scripts for Tutorial {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            (name == crate::gui::tutorials::TUTORIAL_EVENT_SCRIPT).then(|| self.0.clone())
        }
    }
    let hero = w.hero();
    w.script_state_mut(hero).unwrap().locals.ints.remove("moved");
    w.interface.training_mode = 2;
    w.interface.tutorials.waiting = Some(crate::gui::tutorials::Waiting {
        step: 1,
        kind: TRAINING_MOVE,
        event: None,
    });
    let mut scripts = Tutorial(Arc::new(Script::assemble(
        crate::gui::tutorials::TUTORIAL_EVENT_SCRIPT,
        vec![
            Op::Const(Value::Int(1)),
            Op::Const(Value::String("moved".into())),
            Op::Const(Value::Object(hero)),
            Op::Action {
                command: SET_LOCAL_INT,
                args: 3,
            },
            Op::Retn,
        ],
    )));
    {
        let mut functions = commands(w);
        functions.game.scripts = Some(&mut scripts);
        move_click(&mut functions.game, point, None);
    }
    w.script_state(hero).unwrap().locals.ints.get("moved") == Some(&1)
}

/// The events a move click queued, as (kind, creator, target), in order (no scripts given: `order_received`'s event
/// waits on the queue).
fn click_events(w: &mut World, point: Vec3) -> Vec<(i32, u32, u32)> {
    w.take_due_for_test();
    move_click(&mut commands(w).game, point, None);
    w.take_due_for_test()
        .into_iter()
        .map(|(_, e)| (e.kind, e.creator, e.target))
        .collect()
}

/// A click in a world of one follower, all selected: the controlled creature's order, if any.
fn clicked(w: &mut World, point: Vec3) -> Option<(i32, Vec3, bool)> {
    let hero = w.hero();
    w.orders_mut(hero).unwrap().commands.clear();
    move_click(&mut commands(w).game, point, None);
    goal(w, hero)
}

/// What a step of the party's tick shows: an event raised, or a follower holding an order (a command under way or
/// queued) by then.
#[derive(Clone, Debug, PartialEq)]
enum Tick {
    Event(Seen),
    Ordered(u32),
}

/// What the step left: the events raised since the last look, then each of `followers` holding an order.
fn tick_seen(w: &mut World, followers: &[u32]) -> Vec<Tick> {
    let mut out: Vec<Tick> = seen(w).into_iter().map(Tick::Event).collect();
    out.extend(
        followers
            .iter()
            .filter(|&&o| goal(w, o).is_some())
            .map(|&o| Tick::Ordered(o)),
    );
    out
}

// The party's tick.

/// When the controlled creature's own update runs, the party shall plan the followers at the update that brings the
/// time gathered since the last plan past 0.5 s. [CCParty::Update 0x00630F60: 0x00630FBA; the period 0x00B05774]
#[test]
fn the_party_plans_each_time_half_a_second_has_gathered() {
    // (case, each update's seconds, the update the plan comes at)
    let cases = [
        ("updates of 0.25 s", 0.25, 3),
        ("updates of 0.3 s", 0.3, 2),
        ("updates of 0.5 s: 0.5 s is not past it", 0.5, 2),
        ("updates of 0.6 s", 0.6, 1),
    ];
    for (case, seconds, at) in cases {
        eprintln!("case: {case}");
        let (mut w, f) = party(1, BEHIND);
        let trace = Trace::run(&mut w, |w| tick_seen(w, &f), |_| {}, 4, |w| follow(w, seconds));
        trace.within_updates(at, at, &Tick::Ordered(f[0]));
    }
}

/// When an item add has filled the backpack, the party shall deliver INVENTORY_FULL (85) to the module, from the
/// module, at the next plan's update, once. [CCParty::Update 0x00630F60: 0x00631005, 0x00631084; OnItemAdded
/// 0x006313DA]
#[test]
fn a_full_backpack_is_told_at_the_plans_update() {
    let (mut w, f) = party(1, BEHIND);
    let module = w.module();
    let full = Tick::Event(Seen::Delivered {
        to: module,
        kind: EVENT_INVENTORY_FULL,
        creator: module,
        ints: vec![],
    });
    let trace = Trace::run(
        &mut w,
        |w| tick_seen(w, &f),
        |w| w.party_state.inventory_full = true,
        6,
        |w| follow(w, 0.25),
    );
    trace.within_updates(3, 3, &full);
    trace.within_updates(3, 3, &Tick::Ordered(f[0]));
    assert_eq!(trace.count(&full), 1, "once");
}

/// When the party delivers INVENTORY_FULL, the event shall name no target, so the module's script reads -1 for it.
/// [CCParty::Update 0x00630F60: the creator at 0x0063106C, no +0x28 written; DeliverNow 0x00631084]
#[test]
fn a_full_backpacks_event_names_no_target() {
    let (mut w, _) = party(1, BEHIND);
    w.party_state.inventory_full = true;
    w.take_raised_now();
    let mut told = Vec::new();
    for _ in 0..3 {
        follow(&mut w, 0.25);
        told.extend(
            w.take_raised_now()
                .into_iter()
                .filter(|(_, e)| e.kind == EVENT_INVENTORY_FULL),
        );
    }
    let module = w.module();
    let [(to, e)] = &told[..] else { panic!("{told:?}") };
    assert_eq!(
        (*to, e.creator, e.target),
        (module, module, crate::scripting::value::OBJECT_INVALID)
    );
}

/// When the sides flip more than 0.26 s after the last flip, the party shall immediately give each follower its
/// neighbour's slot (0 and 1, 3 and 4, ...; 2 its own); a second flip gives them back. [0x0062EB50: 0x0062EB63,
/// 0x0062EB72, 0x0062EB7D; 0x00C1CED0; SlotLocation 0x00760614]
#[test]
fn a_flip_gives_each_follower_its_neighbours_slot() {
    // (case, seconds since the last flip, whether the sides swap)
    let cases = [
        ("past 0.26 s", FLIP_EVERY + 0.01, true),
        ("at 0.26 s", FLIP_EVERY, false),
        ("under 0.26 s", 0.1, false),
    ];
    for (case, since, swaps) in cases {
        let (mut w, f) = party(1, BEHIND);
        let hero = w.hero();
        let [own, neighbours] = [0, 1].map(|slot| would_be(&w, hero, slot, false, None).unwrap());
        w.party_state.follow.since_flip = since;
        flip_sides(&mut w);
        let spot = |w: &mut World| would_be_of(w, f[0], hero, None).unwrap();
        assert!(near(spot(&mut w), if swaps { neighbours } else { own }), "{case}");
        if swaps {
            w.party_state.follow.since_flip = since;
            flip_sides(&mut w);
            assert!(near(spot(&mut w), own), "{case}: a second flip swaps them back");
        }
    }
    // The neighbour of each slot, in both formations.
    let neighbour = [1, 0, 2, 4, 3, 6, 5, 8, 7, 10, 9];
    for (arrival, table) in [(false, WALKING), (true, ARRIVAL)] {
        for (slot, &other) in neighbour.iter().enumerate() {
            assert_eq!(
                slot_offset(slot, arrival, true),
                table[other],
                "slot {slot}, arrival {arrival}"
            );
            assert_eq!(
                slot_offset(slot, arrival, false),
                table[slot],
                "slot {slot}, arrival {arrival}"
            );
        }
    }
}

/// When the party's sides flip, the party shall plan the followers at the update that brings more than 1.0 s since the
/// flip, not before. [0x0062EB50: 0x0062EB7D]
#[test]
fn a_flip_puts_the_next_plan_off() {
    // (case, seconds since the last flip, the update of 0.25 s the plan comes at)
    let cases = [
        ("past 0.26 s: put off", FLIP_EVERY + 0.01, 5),
        ("at 0.26 s: no flip", FLIP_EVERY, 3),
        ("under 0.26 s: no flip", 0.1, 3),
    ];
    for (case, since, at) in cases {
        eprintln!("case: {case}");
        let (mut w, f) = party(1, BEHIND);
        w.party_state.follow.since_flip = since;
        let trace = Trace::run(&mut w, |w| tick_seen(w, &f), flip_sides, 6, |w| follow(w, 0.25));
        trace.within_updates(at, at, &Tick::Ordered(f[0]));
    }
}

/// When a command's drive forces a replan, the party shall plan the followers at the next update, however little time
/// it brings, and keep the sides. [ForceReplan 0x0062EB90; the drive 0x007A8E1F, 0x007A8F6D]
#[test]
fn a_replan_plans_at_the_next_update() {
    // (case, whether the sides were just flipped)
    for (case, flipped) in [("after a plan", false), ("after a flip", true)] {
        let (mut w, f) = party(1, BEHIND);
        let hero = w.hero();
        if flipped {
            w.party_state.follow.since_flip = FLIP_EVERY + 0.01;
            flip_sides(&mut w);
        }
        let before = would_be_of(&mut w, f[0], hero, None);
        let trace = Trace::run(&mut w, |w| tick_seen(w, &f), replan, 1, |w| follow(w, 0.01));
        trace.at_next_update(&Tick::Ordered(f[0]));
        assert_eq!(would_be_of(&mut w, f[0], hero, None), before, "{case}: the sides kept");
    }
}

/// When the controlled creature's own update does not run, the party shall never plan the followers.
/// [CCCreature::Update 0x006BE85A, 0x006BE876]
#[test]
fn the_tick_plans_only_in_the_controlled_creatures_update() {
    // (case, the statue flag that keeps its update from running the tick, whether the follower is sent)
    for (case, statue, sent) in [("a statue", 1, false), ("not a statue", 0, true)] {
        let (mut w, f) = party(1, BEHIND);
        let hero = w.hero();
        crate::test_support::creature_data_mut(w.get_mut(hero).unwrap())
            .statue
            .is_statue = statue != 0;
        follow(&mut w, 0.6);
        assert_eq!(goal(&w, f[0]).is_some(), sent, "{case}");
    }
}

/// At a plan's update, the party shall immediately run the follow (its catch-up reset showing it) only with more than
/// one active member or any id in the non-party list. [CCParty::Update 0x00630F60: 0x00630FCD, 0x00630FD2-0x00630FEA]
#[test]
fn the_follow_runs_only_with_someone_to_follow() {
    // (case, the world and the creature whose catch-up shows, whether the follow ran)
    let cases: [(&str, fn() -> (World, u32), bool); 3] = [
        ("the hero alone", lone_hero, false),
        (
            "a destroyed id in the non-party list",
            || {
                let (mut w, hero) = lone_hero();
                let gone = non_party(&mut w, "gone", Vec3::new(3.0, 0.0, 0.0));
                w.destroy(gone);
                (w, hero)
            },
            true,
        ),
        (
            "a second member, the party holding",
            || {
                let (mut w, f) = party(1, Vec3::new(0.0, -12.0, 0.0));
                let hero = w.hero();
                set_selection(&mut w, hero, false);
                w.party_state.hold = true;
                w.party_state.catch_up.insert(f[0], 2.0);
                (w, f[0])
            },
            true,
        ),
    ];
    for (case, make, ran) in cases {
        let (mut w, o) = make();
        party_update(&mut w, 1.0);
        assert_eq!(!w.party_state.catch_up.contains_key(&o), ran, "{case}");
    }
}

// Slots and spots.

/// When asked a follower's slot, the party shall immediately answer its active-party index less one (the head: the
/// leader's index less one), a non-party follower's after the party's, none for others. [GetFollowerSlot 0x00631D90:
/// 0x00631DAF, 0x00631DB3, 0x00631DBA, 0x00631DE4]
#[test]
fn a_followers_slot_is_its_place_in_the_lists() {
    // (case, the world, the follower and the leader asked about, the slot: -1 and below none)
    let cases: [(&str, fn() -> (World, u32, u32), i32); 14] = [
        (
            "the first member",
            || {
                let (w, f) = party(3, BEHIND);
                let h = w.hero();
                (w, f[0], h)
            },
            0,
        ),
        (
            "the third member",
            || {
                let (w, f) = party(3, BEHIND);
                let h = w.hero();
                (w, f[2], h)
            },
            2,
        ),
        (
            "the head, the third leading",
            || {
                let (w, f) = party(2, BEHIND);
                let h = w.hero();
                (w, h, f[1])
            },
            1,
        ),
        (
            "the head, the second leading",
            || {
                let (w, f) = party(2, BEHIND);
                let h = w.hero();
                (w, h, f[0])
            },
            0,
        ),
        (
            "a member, another leading",
            || {
                let (w, f) = party(3, BEHIND);
                (w, f[0], f[1])
            },
            0,
        ),
        (
            "a later member, another leading",
            || {
                let (w, f) = party(3, BEHIND);
                (w, f[2], f[1])
            },
            2,
        ),
        (
            "the head about itself",
            || {
                let (w, _) = party(1, BEHIND);
                let h = w.hero();
                (w, h, h)
            },
            -1,
        ),
        (
            "the head about a leader outside the party",
            || {
                let (mut w, _) = party(1, BEHIND);
                let h = w.hero();
                let area = w.place(h).unwrap().area;
                let stranger = w.add(ObjectType::Creature, "stranger", "", area, Vec3::ZERO);
                (w, h, stranger)
            },
            -2,
        ),
        (
            "a non-party follower after three members",
            || {
                let (mut w, _) = party(3, BEHIND);
                let mouse = non_party(&mut w, "mouse", Vec3::ZERO);
                let h = w.hero();
                (w, mouse, h)
            },
            3,
        ),
        (
            "a non-party follower after a destroyed one",
            || {
                let (mut w, _) = party(1, BEHIND);
                let gone = non_party(&mut w, "gone", Vec3::ZERO);
                let dog = non_party(&mut w, "dog", Vec3::ZERO);
                w.destroy(gone);
                let h = w.hero();
                (w, dog, h)
            },
            2,
        ),
        (
            "a destroyed id in the non-party list",
            || {
                let (mut w, _) = party(1, BEHIND);
                let gone = non_party(&mut w, "gone", Vec3::ZERO);
                non_party(&mut w, "dog", Vec3::ZERO);
                w.destroy(gone);
                let h = w.hero();
                (w, gone, h)
            },
            1,
        ),
        (
            "a pool member out of the active party",
            || {
                let (mut w, f) = party(0, BEHIND);
                let h = w.hero();
                let area = w.place(h).unwrap().area;
                let camp = w.add(ObjectType::Creature, "camp", "", area, Vec3::new(50.0, 0.0, 0.0));
                set_follower_state(&mut w, camp, crate::game::party::membership::AVAILABLE);
                assert!(f.is_empty());
                (w, camp, h)
            },
            -1,
        ),
        (
            "an active member joined after a pool member",
            || {
                let (mut w, _) = party(0, BEHIND);
                let h = w.hero();
                let area = w.place(h).unwrap().area;
                let camp = w.add(ObjectType::Creature, "camp", "", area, Vec3::new(50.0, 0.0, 0.0));
                set_follower_state(&mut w, camp, crate::game::party::membership::AVAILABLE);
                let a = w.add(ObjectType::Creature, "a", "", area, BEHIND);
                set_follower_state(&mut w, a, ACTIVE);
                (w, a, h)
            },
            0,
        ),
        (
            "a stranger",
            || {
                let (mut w, _) = party(1, BEHIND);
                let h = w.hero();
                let area = w.place(h).unwrap().area;
                let stranger = w.add(ObjectType::Creature, "stranger", "", area, Vec3::ZERO);
                (w, stranger, h)
            },
            -1,
        ),
    ];
    for (case, make, slot) in cases {
        let (w, follower, leader) = make();
        assert_eq!(slot_raw(&w, follower, leader), slot, "{case}");
        assert_eq!(slot_of(&w, follower, leader), usize::try_from(slot).ok(), "{case}");
    }
}

/// When asked a follower's would-be location, the party shall immediately answer, to within 1e-4 m, the leader's place
/// plus its walking slot offset turned by the leader's bearing, at the leader's height. [GetFollowerWouldBeLocation
/// 0x00632640, WouldBeLocation 0x00760810: 0x007608A1, 0x007608D6; SlotLocation 0x007605B0: 0x007605E2]
#[test]
fn a_followers_walking_spot_is_its_slot_about_the_leader() {
    // (case, followers, the setup giving the creature asked about and its leader, the answer)
    let cases: [(&str, usize, fn(&mut World, &[u32]) -> (u32, u32), Option<Vec3>); 10] = [
        (
            "slot 0, the leader standing facing +y",
            1,
            |w, f| (f[0], w.hero()),
            Some(Vec3::new(-1.5, -1.0, 0.0)),
        ),
        ("slot 1", 2, |w, f| (f[1], w.hero()), Some(Vec3::new(1.5, -1.0, 0.0))),
        (
            "slot 2, the leader facing 90 (ahead -x)",
            3,
            |w, f| {
                let h = w.hero();
                w.place_mut(h).unwrap().set_facing(90.0);
                (f[2], h)
            },
            Some(Vec3::new(2.5, 0.0, 0.0)),
        ),
        (
            "the leader walking along +x: its place and height",
            1,
            |w, f| {
                let h = w.hero();
                put(w, h, Vec3::new(10.0, 20.0, 1.0));
                walk_to(w, h, Vec3::new(30.0, 20.0, 0.0), Vec2::new(1.0, 0.0));
                (f[0], h)
            },
            Some(Vec3::new(9.0, 21.5, 1.0)),
        ),
        (
            "a way of 0.99 turns it, not the orientation",
            1,
            |w, f| {
                let h = w.hero();
                w.place_mut(h).unwrap().orientation = Vec3::new(1.0, 0.0, 0.0);
                walk_to(w, h, Vec3::new(0.0, 30.0, 0.0), Vec2::new(0.0, 0.99));
                (f[0], h)
            },
            Some(Vec3::new(-1.5, -1.0, 0.0)),
        ),
        (
            "a way of 0.98 gives way to the orientation +x",
            1,
            |w, f| {
                let h = w.hero();
                w.place_mut(h).unwrap().orientation = Vec3::new(1.0, 0.0, 0.0);
                walk_to(w, h, Vec3::new(0.0, 30.0, 0.0), Vec2::new(0.0, 0.98));
                (f[0], h)
            },
            Some(Vec3::new(-1.0, 1.5, 0.0)),
        ),
        (
            "the sides swapped: slot 0 takes slot 1's",
            1,
            |w, f| {
                w.party_state.follow.since_flip = 1.0;
                flip_sides(w);
                (f[0], w.hero())
            },
            Some(Vec3::new(1.5, -1.0, 0.0)),
        ),
        (
            "a non-party follower after two members: slot 2",
            2,
            |w, _| {
                let dog = non_party(w, "dog", Vec3::ZERO);
                (dog, w.hero())
            },
            Some(Vec3::new(0.0, -2.5, 0.0)),
        ),
        ("the leader about itself", 1, |w, _| (w.hero(), w.hero()), None),
        (
            "a member in no area: the slot itself",
            1,
            |w, f| {
                w.put_in_area(f[0], crate::scripting::value::OBJECT_INVALID);
                (f[0], w.hero())
            },
            Some(Vec3::new(-1.5, -1.0, 0.0)),
        ),
    ];
    for (case, n, setup, want) in cases {
        let (mut w, f) = party(n, Vec3::ZERO);
        let (o, leader) = setup(&mut w, &f);
        let ground = |_: Vec3, _: Vec3| Some(Vec3::new(7.0, -2.0, 0.0));
        let in_area = w.place(o).unwrap().area != crate::scripting::value::OBJECT_INVALID;
        let got = would_be_of(&mut w, o, leader, None);
        match (got, want) {
            (Some(got), Some(want)) => assert!(near(got, want), "{case}: {got:?}"),
            (got, want) => assert_eq!(got, want, "{case}"),
        }
        // The walk grid's free ground, for a follower in an area.
        let free = would_be_of(&mut w, o, leader, Some(&ground));
        if want.is_some() && in_area {
            assert_eq!(free, Some(Vec3::new(7.0, -2.0, 0.0)), "{case}: the free ground");
        } else {
            assert_eq!(free, got, "{case}: no free ground asked");
        }
    }
    // The head member about the third: the third's slot 1 (2 - 1) about it.
    let (mut w, f) = party(2, Vec3::ZERO);
    let hero = w.hero();
    assert_eq!(
        would_be_of(&mut w, hero, f[1], None),
        would_be(&w, f[1], 1, false, None)
    );
    // A walking slot asks no straight walk and no safe place.
    let (mut w, f) = party(1, BEHIND);
    let hero = w.hero();
    let grid = SlotGrid::new(None, false, SafeSearch::Found(Vec3::new(9.0, 9.0, 0.0)));
    follow_with(&mut w, &grid);
    let (kind, at, _) = goal(&w, f[0]).expect("a move to its slot");
    assert_eq!(kind, MOVE_TO_LOCATION);
    assert!(near(at, would_be(&w, hero, 0, false, None).unwrap()), "{at:?}");
    assert_eq!((grid.asked.get(), grid.walked.get()), (None, None));
}

/// When the party turns a slot offset by a way, it shall immediately turn it by the way's bearing alone (x to the
/// right, y ahead), keeping its ground length and the place's height, to within 1e-4 m. [SlotOffsetLocation 0x00A38A40]
#[test]
fn a_slot_offset_turns_by_the_ways_bearing_alone() {
    let at = Vec3::new(10.0, 20.0, 3.0);
    // (case, the offset, the way, the spot)
    let cases = [
        (
            "along +y: as it stands",
            (1.5, -1.0),
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(11.5, 19.0, 3.0),
        ),
        (
            "along +x: its right is -y",
            (1.5, -1.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(9.0, 18.5, 3.0),
        ),
        (
            "along -y",
            (1.5, -1.0),
            Vec3::new(0.0, -1.0, 0.0),
            Vec3::new(8.5, 21.0, 3.0),
        ),
        (
            "a way 5 long",
            (1.5, -1.0),
            Vec3::new(5.0, 0.0, 0.0),
            Vec3::new(9.0, 18.5, 3.0),
        ),
        (
            "a way 0.2 long",
            (1.5, -1.0),
            Vec3::new(0.2, 0.0, 0.0),
            Vec3::new(9.0, 18.5, 3.0),
        ),
        (
            "a way tilted up",
            (1.5, -1.0),
            Vec3::new(1.0, 0.0, 3.0),
            Vec3::new(9.0, 18.5, 3.0),
        ),
        (
            "tilted up along +y: the height kept",
            (1.5, -1.0),
            Vec3::new(0.0, 1.0, 5.0),
            Vec3::new(11.5, 19.0, 3.0),
        ),
    ];
    for (case, offset, way, want) in cases {
        let spot = slot_offset_location(offset, at, way);
        assert!(near(spot, want), "{case}: {spot:?}");
    }
    for way in [
        Vec3::new(1.0, 1.0, 0.0),
        Vec3::new(-2.0, 0.5, 0.0),
        Vec3::new(0.3, -0.7, 0.0),
    ] {
        let spot = slot_offset_location((3.0, -4.0), at, way);
        let length = (spot.x - at.x).hypot(spot.y - at.y);
        assert!(
            (length - 5.0).abs() < 1e-4,
            "the offset's length along {way:?}: {length}"
        );
    }
}

/// If a follower's slot is past the formation (past 10, or none), then the party shall immediately answer a safe place
/// within 4 m of the leader, or the leader's place where none is found. [WouldBeLocation 0x00760810: 0x00760819,
/// 0x00760826, 0x0076092B; 0x00ADEF1C]
#[test]
fn a_slot_past_the_formation_is_a_safe_place_about_the_leader() {
    let (mut w, f) = party(1, Vec3::ZERO);
    let hero = w.hero();
    let leader_at = Vec3::new(2.0, 5.0, 1.0);
    put(&mut w, hero, leader_at);
    let safe = Vec3::new(3.0, 6.0, 0.0);
    let past = SLOTS as i32;
    // (case, what the search writes, the slot, arrival, the spot or (none) not the safe place, whether it was asked)
    let cases: [(&str, SafeSearch, i32, bool, Option<Vec3>, Option<bool>); 5] = [
        (
            "slot 11, a place found",
            SafeSearch::Found(safe),
            past,
            false,
            Some(safe),
            Some(true),
        ),
        (
            "no slot, a place found",
            SafeSearch::Found(safe),
            -1,
            false,
            Some(safe),
            Some(true),
        ),
        (
            "slot 11 arriving, the search stopped",
            SafeSearch::Stopped(safe),
            past,
            true,
            Some(safe),
            None,
        ),
        (
            "slot 11, nothing written",
            SafeSearch::Nothing,
            past,
            false,
            Some(leader_at),
            Some(true),
        ),
        (
            "slot 10 is the formation's",
            SafeSearch::Found(safe),
            past - 1,
            false,
            None,
            Some(false),
        ),
    ];
    for (case, search, slot, arrival, want, asked) in cases {
        let grid = SlotGrid::new(None, true, search);
        let at = would_be_with(&mut w, &grid, f[0], slot, arrival).unwrap();
        match want {
            Some(want) => assert_eq!(at, want, "{case}"),
            None => assert_ne!(at, safe, "{case}"),
        }
        if let Some(asked) = asked {
            let expected = asked.then_some((leader_at, 0.0, PAST_SLOTS_SAFE_REACH));
            assert_eq!(grid.asked.get(), expected, "{case}");
        }
    }
    let no_grid = would_be_with(&mut w, &crate::game::commands::queue::CommandsGda, f[0], -1, false);
    assert_eq!(no_grid, Some(leader_at), "no walk grid: the leader's place");
    // A stranger has no slot: the same rule, asked as a script asks it.
    let area = w.place(hero).unwrap().area;
    let stranger = w.add(ObjectType::Creature, "s", "", area, Vec3::ZERO);
    assert_eq!(would_be_of(&mut w, stranger, hero, None), Some(leader_at));
    let grid = SlotGrid::new(None, true, SafeSearch::Found(safe));
    let mut fns = crate::scripting::delivery::functions(&mut w);
    fns.game.tables = Some(&grid);
    assert_eq!(
        get_follower_would_be_location(&mut fns.game, stranger, hero, None),
        Some(safe)
    );
    assert_eq!(grid.asked.get(), Some((leader_at, 0.0, PAST_SLOTS_SAFE_REACH)));
}

/// When the party places a member on its arrival slot, it shall immediately give, to within 1e-4 m, the controlled
/// creature's place plus the arrival offset turned by its orientation's bearing, at its height. [PlaceInPartyFormation
/// 0x006AA440, SlotLocation 0x007605B0: 0x00760699; the arrival formation 0x00C0D2F0]
#[test]
fn an_arrival_spot_is_the_arrival_slot_about_the_controlled_creature() {
    // (case, the setup giving the member placed, its spot)
    let cases: [(&str, fn(&mut World, &[u32]) -> u32, Vec3); 7] = [
        (
            "slot 0 about (10, 20)",
            |w, f| {
                let h = w.hero();
                put(w, h, Vec3::new(10.0, 20.0, 0.0));
                f[0]
            },
            Vec3::new(9.0, 19.5, 0.0),
        ),
        (
            "slot 1 about (10, 20)",
            |w, f| {
                let h = w.hero();
                put(w, h, Vec3::new(10.0, 20.0, 0.0));
                f[1]
            },
            Vec3::new(11.0, 19.5, 0.0),
        ),
        (
            "turned by the orientation +x, not the walk along +y",
            |w, f| {
                let h = w.hero();
                w.place_mut(h).unwrap().orientation = Vec3::new(1.0, 0.0, 0.0);
                walk_to(w, h, Vec3::new(0.0, 30.0, 0.0), Vec2::new(0.0, 1.0));
                f[0]
            },
            Vec3::new(-0.5, 1.0, 0.0),
        ),
        (
            "by the bearing alone of a vector tilted and long",
            |w, f| {
                let h = w.hero();
                put(w, h, Vec3::new(2.0, 3.0, 4.0));
                w.place_mut(h).unwrap().orientation = Vec3::new(3.0, 0.0, 2.0);
                f[0]
            },
            Vec3::new(1.5, 4.0, 4.0),
        ),
        (
            "the sides swapped: slot 1's offset",
            |w, f| {
                w.party_state.follow.swapped = true;
                f[0]
            },
            Vec3::new(1.0, -0.5, 0.0),
        ),
        (
            "the height kept",
            |w, f| {
                let h = w.hero();
                put(w, h, Vec3::new(0.0, 0.0, 3.0));
                f[0]
            },
            Vec3::new(-1.0, -0.5, 3.0),
        ),
        (
            "a non-party follower after two members: slot 2",
            |w, _| non_party(w, "dog", Vec3::new(5.0, 5.0, 0.0)),
            Vec3::new(0.0, -1.0, 0.0),
        ),
    ];
    for (case, setup, want) in cases {
        let (mut w, f) = party(2, BEHIND);
        let hero = w.hero();
        let o = setup(&mut w, &f);
        party_byte(&mut w, o);
        let got = place_in_party_formation(&mut crate::scripting::delivery::functions(&mut w).game, o, hero);
        assert!(got.is_some_and(|g| near(g, want)), "{case}: {got:?}");
    }
}

/// If a creature's party byte is clear, or it is the controlled creature, then the party shall immediately give it no
/// arrival spot. [PlaceInPartyFormation 0x006AA440]
#[test]
fn no_arrival_spot_without_the_party_byte_or_for_the_controlled_creature() {
    let (mut w, f) = party(1, BEHIND);
    let hero = w.hero();
    party_byte(&mut w, hero);
    // (case, the creature)
    for (case, o) in [("the party byte clear", f[0]), ("the controlled creature", hero)] {
        assert_eq!(
            place_in_party_formation(&mut crate::scripting::delivery::functions(&mut w).game, o, hero),
            None,
            "{case}"
        );
    }
}

/// When a script's SetPosition or JumpToLocation sends a member under 0.1 m on the ground from the controlled creature,
/// the party shall immediately put it on its arrival slot instead. [SETPOSITION 0x006555F9, JumpToLocation 0x007A426A]
#[test]
fn a_spot_on_the_controlled_creature_is_replaced_by_the_arrival_slot() {
    let (mut w, f) = party(2, BEHIND);
    let hero = w.hero();
    party_byte(&mut w, f[0]);
    party_byte(&mut w, hero);
    let on = Vec3::new(0.05, 0.0, 7.0);
    let off = Vec3::new(0.1, 0.0, 0.0);
    // (case, the creature, the spot asked, the spot kept)
    let cases = [
        ("a member on it", f[0], on, Vec3::new(-1.0, -0.5, 0.0)),
        ("a member 0.1 m off", f[0], off, off),
        ("its party byte clear", f[1], on, on),
        ("the controlled creature", hero, on, on),
    ];
    let mut fns = crate::scripting::delivery::functions(&mut w);
    for (case, o, at, want) in cases {
        assert!(
            near(place_near_controlled_in_formation(&mut fns.game, o, at), want),
            "{case}"
        );
    }
}

/// When the party places a member in an area on its arrival slot, it shall immediately move it to free ground toward
/// the controlled creature and, with no straight walk back, to a safe place within 5 m. [SlotLocation 0x007605B0:
/// 0x007606BC, 0x00760703, 0x00760766, 0x007607CD; 0x00AE7308]
#[test]
fn an_arrival_spot_is_moved_to_free_ground_and_a_straight_walk() {
    let leader_at = Vec3::new(4.0, 4.0, 0.0);
    let slot = Vec3::new(3.0, 3.5, 0.0);
    let free = Vec3::new(3.5, 3.75, 0.0);
    let found = Vec3::new(6.0, 4.0, 0.0);
    let elsewhere = Vec3::new(9.0, 9.0, 0.0);
    let spaces = 2.0 * crate::game::combat::attack::reach::APPEARANCE_RADIUS;
    // (case, the free ground, a straight walk, what the search writes, in an area, the spot, the search asked, the walk
    // tested from)
    let cases: [(&str, Option<Vec3>, bool, SafeSearch, bool, Vec3, bool, Option<Vec3>); 6] = [
        (
            "free ground, a straight walk",
            Some(free),
            true,
            SafeSearch::Nothing,
            true,
            free,
            false,
            Some(free),
        ),
        (
            "its slot, a straight walk",
            None,
            true,
            SafeSearch::Found(elsewhere),
            true,
            slot,
            false,
            Some(slot),
        ),
        (
            "no straight walk: a place found",
            None,
            false,
            SafeSearch::Found(found),
            true,
            found,
            true,
            Some(slot),
        ),
        (
            "no straight walk: the search stopped",
            None,
            false,
            SafeSearch::Stopped(found),
            true,
            found,
            true,
            Some(slot),
        ),
        (
            "no straight walk: nothing written",
            None,
            false,
            SafeSearch::Nothing,
            true,
            slot,
            true,
            Some(slot),
        ),
        (
            "in no area: no grid asked",
            Some(elsewhere),
            false,
            SafeSearch::Found(found),
            false,
            slot,
            false,
            None,
        ),
    ];
    for (case, free, straight, search, in_area, want, asked, walked_from) in cases {
        let (mut w, f) = party(1, BEHIND);
        let hero = w.hero();
        put(&mut w, hero, leader_at);
        party_byte(&mut w, f[0]);
        if !in_area {
            w.put_in_area(f[0], crate::scripting::value::OBJECT_INVALID);
        }
        let grid = SlotGrid::new(free, straight, search);
        let mut fns = crate::scripting::delivery::functions(&mut w);
        fns.game.tables = Some(&grid);
        let got = place_in_party_formation(&mut fns.game, f[0], hero).unwrap();
        assert!(near(got, want), "{case}: {got:?}");
        assert_eq!(grid.walked.get(), walked_from.map(|from| (from, leader_at)), "{case}");
        match grid.asked.get() {
            Some((at, min, max)) => {
                assert!(asked, "{case}: asked");
                assert_eq!((at, max), (leader_at, ARRIVAL_SAFE_REACH), "{case}");
                assert!((min - spaces).abs() < 1e-6, "{case}: {min}");
            }
            None => assert!(!asked, "{case}: not asked"),
        }
    }
}

// Jumps.

/// When a party member is given a jump to the controlled creature, the commands shall immediately land it on its
/// arrival slot about it, keeping its own orientation, to within 1e-4 m. [JumpToObject 0x007A3C80: 0x007A3D57]
#[test]
fn a_members_jump_to_the_controlled_creature_lands_on_its_arrival_slot() {
    let (mut w, f) = party(2, BEHIND);
    let hero = w.hero();
    // (case, the member, its spot)
    for (case, o, want) in [
        ("slot 0", f[0], Vec3::new(-1.0, -0.5, 0.0)),
        ("slot 1", f[1], Vec3::new(1.0, -0.5, 0.0)),
    ] {
        party_byte(&mut w, o);
        let (spot, facing) = jump_spot(&mut crate::scripting::delivery::functions(&mut w).game, o, hero).unwrap();
        assert!(near(spot, want), "{case}: {spot:?}");
        assert_eq!(facing, None, "{case}: its own orientation kept");
    }
}

/// When a creature is given a jump to another creature, the commands shall immediately land it at both their personal
/// spaces from it, to within 1e-3 m. [JumpToObject 0x007A3C80: 0x007A3D8E]
#[test]
fn a_jump_to_a_creature_lands_at_both_personal_spaces() {
    // (case, the setup giving the mover and the target)
    let cases: [(&str, fn(&mut World, &[u32]) -> (u32, u32)); 2] = [
        ("a member without the party byte to the controlled creature", |w, f| {
            (f[0], w.hero())
        }),
        ("the controlled creature to a member", |w, f| {
            party_byte(w, f[0]);
            (w.hero(), f[0])
        }),
    ];
    for (case, setup) in cases {
        let (mut w, f) = party(1, BEHIND);
        let (mover, target) = setup(&mut w, &f);
        let to = w.place(target).unwrap().position;
        let mut fns = crate::scripting::delivery::functions(&mut w);
        let want =
            per_space(fns.game.world, fns.game.tables(), target) + per_space(fns.game.world, fns.game.tables(), mover);
        let (spot, _) = jump_spot(&mut fns.game, mover, target).unwrap();
        let away = (spot.x - to.x).hypot(spot.y - to.y);
        assert!((away - want).abs() < 1e-3, "{case}: {away} against {want}");
    }
    // A creature not the controlled one: one draw of RandomSymmetric(360) degrees turns +x about z; it faces the
    // target.
    let (mut w, f) = party(1, Vec3::ZERO);
    let area = w.place(f[0]).unwrap().area;
    let at = Vec3::new(3.0, 4.0, 1.0);
    let target = w.add(ObjectType::Creature, "t", "", area, at);
    let mut stream = w.random;
    let degrees = stream.symmetric(360);
    let mut fns = crate::scripting::delivery::functions(&mut w);
    let away =
        per_space(fns.game.world, fns.game.tables(), target) + per_space(fns.game.world, fns.game.tables(), f[0]);
    let (spot, facing) = jump_spot(&mut fns.game, f[0], target).unwrap();
    let radians = (f64::from(degrees) * crate::math::angle::RADIANS_PER_DEGREE) as f32;
    let way = Vec3::X.rotate_about_axis(Vec3::Z, radians);
    assert!(near(spot, way * away + at), "{spot:?}");
    assert_eq!(spot.z, at.z, "the way has no height");
    assert!(near(facing.unwrap(), (at - spot).normalized()));
    assert_eq!(fns.game.world.random, stream, "one draw of the symmetric stream");
}

/// When a creature is given a jump to an object that is no creature, the commands shall immediately land it by the
/// object's type, facing it, to within 1e-4 m. [JumpToObject 0x007A3C80: 0x007A3DA6, 0x007A3E00, 0x007A3E2D]
#[test]
fn a_jump_to_an_object_lands_by_its_type() {
    // (case, the setup giving the target, the spot, the facing, given the area and the mover; whether nothing is drawn)
    let cases: [(&str, fn(&mut World, u32, u32) -> (u32, Vec3, Vec3), bool); 3] = [
        (
            "a placeable: its nearest use point",
            |w, area, _| {
                let p = w.add(ObjectType::Placeable, "p", "", area, Vec3::new(2.0, 0.0, 0.0));
                w.get_mut(p).unwrap().placeable.as_mut().unwrap().use_points =
                    vec![Vec3::new(2.0, 2.0, 0.0), Vec3::new(9.0, 0.0, 0.0)];
                (p, Vec3::new(2.0, 2.0, 0.0), Vec3::new(0.0, -1.0, 0.0))
            },
            false,
        ),
        (
            "a waypoint: its place, its orientation",
            |w, area, _| {
                let at = Vec3::new(-4.0, 6.0, 0.5);
                let wp = w.add(ObjectType::Waypoint, "wp", "", area, at);
                w.place_mut(wp).unwrap().orientation = Vec3::new(0.6, -0.8, 0.0);
                (wp, at, Vec3::new(0.6, -0.8, 0.0))
            },
            true,
        ),
        (
            "an item: its personal space along its orientation",
            |w, area, mover| {
                let item = w.add(ObjectType::Item, "i", "", area, Vec3::new(1.0, 1.0, 0.0));
                w.place_mut(item).unwrap().orientation = Vec3::Y;
                let space = per_space(w, &crate::game::NoTables, mover);
                (item, Vec3::new(1.0, 1.0 + space, 0.0), Vec3::new(0.0, -1.0, 0.0))
            },
            false,
        ),
    ];
    for (case, setup, draws_nothing) in cases {
        let (mut w, f) = party(1, Vec3::ZERO);
        let area = w.place(f[0]).unwrap().area;
        let (target, want, facing) = setup(&mut w, area, f[0]);
        let stream = w.random;
        let mut fns = crate::scripting::delivery::functions(&mut w);
        let (spot, faces) = jump_spot(&mut fns.game, f[0], target).unwrap();
        assert!(near(spot, want), "{case}: {spot:?}");
        assert!(faces.is_some_and(|v| near(v, facing)), "{case}: {faces:?}");
        if draws_nothing {
            assert_eq!(fns.game.world.random, stream, "{case}: nothing drawn");
        }
    }
}

// The catch-up.

/// When the plan sends a follower the leader perceives, the party shall immediately set its catch-up to (d - 2) / 2.5
/// m/s to within 1e-5, d its 3-D distance, if over 2 m, off the screen and out of combat. [SetCatchUp 0x00760460,
/// PartyFollow::Update 0x00761031]
#[test]
fn a_follower_sent_off_the_screen_catches_up() {
    let noop: fn(&mut World, u32, u32) = |_, _, _| {};
    // (case, the follower's place, the setup given the leader and the follower, its catch-up, none keeping the 7.0 it
    // had)
    let cases: [(&str, Vec3, fn(&mut World, u32, u32), Option<f32>); 18] = [
        ("12 m behind", Vec3::new(0.0, -12.0, 0.0), noop, Some(4.0)),
        (
            "no combat data: out of combat",
            Vec3::new(0.0, -7.0, 0.0),
            noop,
            Some(2.0),
        ),
        (
            "5 m in 3-D",
            Vec3::new(3.0, 0.0, 4.0),
            noop,
            Some((5.0 - CATCH_UP_FROM) / CATCH_UP_PER),
        ),
        (
            "3 m above",
            Vec3::new(0.0, 0.0, 3.0),
            noop,
            Some((3.0 - CATCH_UP_FROM) / CATCH_UP_PER),
        ),
        (
            "2.5 m behind",
            Vec3::new(0.0, -2.5, 0.0),
            noop,
            Some(0.5 / CATCH_UP_PER),
        ),
        ("exactly 2 m behind", Vec3::new(0.0, -CATCH_UP_FROM, 0.0), noop, None),
        ("exactly 2 m above", Vec3::new(0.0, 0.0, CATCH_UP_FROM), noop, None),
        ("1.9 m behind", Vec3::new(0.0, -1.9, 0.0), noop, None),
        ("on the leader", Vec3::ZERO, noop, None),
        ("a place that is no number", Vec3::new(f32::NAN, 0.0, 0.0), noop, None),
        (
            "combat state 1",
            Vec3::new(0.0, -12.0, 0.0),
            |w, _, f| set_combat(w, f, CombatState::from_script(1)),
            None,
        ),
        (
            "combat state 2",
            Vec3::new(0.0, -12.0, 0.0),
            |w, _, f| set_combat(w, f, CombatState::from_script(2)),
            None,
        ),
        (
            "combat state -1",
            Vec3::new(0.0, -12.0, 0.0),
            |w, _, f| set_combat(w, f, CombatState::from_script(-1)),
            None,
        ),
        (
            "in combat",
            Vec3::new(0.0, -12.0, 0.0),
            |w, _, f| set_combat(w, f, CombatState::InCombat),
            None,
        ),
        (
            "on the screen",
            Vec3::new(0.0, -12.0, 0.0),
            |w, _, f| {
                w.party_state.on_screen.insert(f);
            },
            None,
        ),
        (
            "only the leader on the screen",
            Vec3::new(0.0, -12.0, 0.0),
            |w, l, _| {
                w.party_state.on_screen.insert(l);
            },
            Some(4.0),
        ),
        (
            "the leader in combat",
            Vec3::new(0.0, -12.0, 0.0),
            |w, l, _| set_combat(w, l, CombatState::InCombat),
            Some(4.0),
        ),
        ("1 m behind", Vec3::new(0.0, -1.0, 0.0), noop, None),
    ];
    for (case, at, setup, want) in cases {
        let (mut w, f) = party(1, at);
        let hero = w.hero();
        w.party_state.catch_up.insert(f[0], 7.0);
        w.party_state.catch_up.insert(hero, 3.0);
        setup(&mut w, hero, f[0]);
        set_catch_up(&mut w, hero, f[0]);
        let got = w.party_state.catch_up[&f[0]];
        assert!((got - want.unwrap_or(7.0)).abs() < 1e-5, "{case}: {got}");
        assert_eq!(w.party_state.catch_up[&hero], 3.0, "{case}: the leader's untouched");
        assert_eq!(w.party_state.catch_up.len(), 2, "{case}: no other written");
    }
    // Through the plan, a follower whose move is done included.
    let (mut w, follower, _) = with_a_finished_move();
    follow_update(&mut commands(&mut w).game, None);
    assert_eq!(
        w.party_state.catch_up.get(&follower),
        Some(&((20.0 - CATCH_UP_FROM) / CATCH_UP_PER))
    );
    let (mut w, area) = world();
    let hero = w.hero();
    w.activity_mut(hero).unwrap().active = true;
    set_follower_state(&mut w, hero, ACTIVE);
    let member = creature(&mut w, area, 0, Vec3::new(10.0, 0.0, 0.0));
    set_follower_state(&mut w, member, ACTIVE);
    crate::test_support::creature_data_mut(w.get_mut(hero).unwrap())
        .perception
        .insert(member);
    w.orders_mut(member).unwrap().current = Some(CommandData {
        id: 7,
        kind: MOVE_TO_LOCATION,
        ..CommandData::default()
    });
    follow_update(&mut crate::scripting::delivery::functions(&mut w).game, None);
    let catch_up = w.party_state.catch_up.get(&member).copied();
    assert!(catch_up.is_some_and(|c| (c - 3.2).abs() < 1e-4), "{catch_up:?}");
    assert_eq!(
        w.orders(member).unwrap().current.as_ref().map(|c| c.id),
        Some(7),
        "the done move left alone"
    );
}

/// At the start of each plan of a living controlled creature, and at each SetSelection, the party shall immediately
/// zero the catch-up of the active party and the non-party followers, and no other's. [ResetCatchUp 0x00760C60,
/// PartyFollow::Update 0x00760E2E; SetSelection 0x00636B91]
#[test]
fn the_catch_up_is_zeroed_at_each_plan_and_selection() {
    // (case, what is done)
    let cases: [(&str, fn(&mut World, &[u32])); 2] = [
        ("a plan, in a conversation", |w, _| {
            w.game_mode_controller.set_mode_for_test(GameMode::Dialog);
            follow_update(&mut crate::scripting::delivery::functions(w).game, None);
        }),
        ("SetSelection", |w, f| {
            set_selection(w, f[0], false);
        }),
    ];
    for (case, act) in cases {
        let (mut w, f) = party(2, Vec3::new(0.0, -12.0, 0.0));
        let hero = w.hero();
        let dog = non_party(&mut w, "dog", Vec3::new(3.0, 0.0, 0.0));
        let gone = non_party(&mut w, "gone", Vec3::new(4.0, 0.0, 0.0));
        w.destroy(gone);
        let area = w.place(hero).unwrap().area;
        let stranger = w.add(ObjectType::Creature, "stranger", "", area, Vec3::new(5.0, 0.0, 0.0));
        for o in [hero, f[0], f[1], dog, gone, stranger] {
            w.party_state.catch_up.insert(o, 2.0);
        }
        act(&mut w, &f);
        for o in [hero, f[0], f[1], dog] {
            assert!(!w.party_state.catch_up.contains_key(&o), "{case}: {o} zeroed");
        }
        for o in [gone, stranger] {
            assert_eq!(w.party_state.catch_up.get(&o), Some(&2.0), "{case}: {o} kept");
        }
    }
}

// After a conversation.

/// When a conversation ends, the party shall immediately put each active member that no longer perceives the controlled
/// creature on its walking slot about it, its position alone set. [CatchUpMembers 0x006326C0: 0x006326E7, 0x0063279B,
/// 0x006327DA; IsStillPerceived 0x006A8D60]
#[test]
fn a_conversations_end_places_the_members_out_of_sight() {
    // (case, the world and the member asked about, whether a ray reaches it, whether it is placed)
    let cases: [(&str, fn() -> (World, u32), bool, bool); 8] = [
        (
            "holding: nobody is placed",
            || {
                let (mut w, f) = party(1, Vec3::new(0.0, -100.0, 0.0));
                w.party_state.hold = true;
                (w, f[0])
            },
            false,
            false,
        ),
        (
            "within its 30 m range, a ray clear",
            || {
                let (w, f) = party(1, BEHIND);
                (w, f[0])
            },
            true,
            false,
        ),
        (
            "past its 30 m range, a ray clear",
            || {
                let (w, f) = party(1, Vec3::new(0.0, -40.0, 0.0));
                (w, f[0])
            },
            true,
            true,
        ),
        (
            "every ray blocked",
            || {
                let (w, f) = party(1, Vec3::new(0.0, -5.0, 0.0));
                (w, f[0])
            },
            false,
            true,
        ),
        (
            "the second of two, every ray blocked",
            || {
                let (w, f) = party(2, Vec3::new(0.0, -5.0, 0.0));
                (w, f[1])
            },
            false,
            true,
        ),
        (
            "past the formation: the controlled creature's place",
            || {
                let (w, f) = party(SLOTS + 1, Vec3::new(0.0, -5.0, 0.0));
                (w, f[SLOTS])
            },
            false,
            true,
        ),
        (
            "the controlled creature stays",
            || {
                let (mut w, f) = party(1, Vec3::new(0.0, -5.0, 0.0));
                set_selection(&mut w, f[0], false);
                (w, f[0])
            },
            false,
            false,
        ),
        (
            "the hero, about the member controlled",
            || {
                let (mut w, f) = party(1, Vec3::new(0.0, -5.0, 0.0));
                set_selection(&mut w, f[0], false);
                let h = w.hero();
                (w, h)
            },
            false,
            true,
        ),
    ];
    for (case, make, ray, placed) in cases {
        let (mut w, o) = make();
        let leader = controlled(&w);
        let (before, area) = {
            let c = w.place(o).unwrap();
            (c.position, c.area)
        };
        let want = would_be_of(&mut w, o, leader, None);
        let reaches: fn(&World, u32, u32) -> bool = if ray { clear } else { blocked };
        party_after_conversation(&mut w, None, &clear, &reaches);
        let after = w.place(o).unwrap();
        if placed {
            assert!(near(after.position, want.unwrap()), "{case}: {:?}", after.position);
            assert_eq!(after.area, area, "{case}");
            assert!(w.placed.contains(&o), "{case}");
        } else {
            assert_eq!(after.position, before, "{case}");
            assert!(!w.placed.contains(&o), "{case}");
        }
    }
}

// Whom the plan sends.

/// When the party plans, it shall immediately send a follower only at a ground distance of at least
/// its personal space + its slot's length + 2 m from the leader's path's end, 2 m more if it stands.
/// [ShouldMove 0x00760980: 0x00760A06-0x00760AC2; 0x00C0D230, 0x00AE7108]
#[test]
fn a_follower_sets_off_past_its_start_distance() {
    let walking = Some(Vec3::ZERO);
    // (case, the follower's place, where the walking leader's path ends, half-metre spaces, the slot, perceived, sent)
    let cases: [(&str, Vec3, Option<Vec3>, bool, usize, bool, bool); 14] = [
        (
            "a humanoid, slot 0, standing: 6.1 m",
            Vec3::new(0.0, -6.1, 0.0),
            None,
            false,
            0,
            true,
            false,
        ),
        (
            "a humanoid, slot 0, standing: 6.2 m",
            Vec3::new(0.0, -6.2, 0.0),
            None,
            false,
            0,
            true,
            true,
        ),
        (
            "a humanoid, slot 0, walking: 4.1 m to its end",
            Vec3::ZERO,
            Some(Vec3::new(0.0, 4.1, 0.0)),
            false,
            0,
            true,
            false,
        ),
        (
            "a humanoid, slot 0, walking: 4.2 m to its end",
            Vec3::ZERO,
            Some(Vec3::new(0.0, 4.2, 0.0)),
            false,
            0,
            true,
            true,
        ),
        (
            "6.1 m on the ground, 100 m above",
            Vec3::new(0.0, -6.1, 100.0),
            None,
            false,
            0,
            true,
            false,
        ),
        (
            "6.2 m on the ground, 100 m below",
            Vec3::new(0.0, -6.2, -100.0),
            None,
            false,
            0,
            true,
            true,
        ),
        (
            "slot 2, standing: 6.9 m",
            Vec3::new(0.0, -6.9, 0.0),
            None,
            true,
            2,
            true,
            false,
        ),
        (
            "slot 2, standing: 6.9 m, not perceived",
            Vec3::new(0.0, -6.9, 0.0),
            None,
            true,
            2,
            false,
            false,
        ),
        (
            "slot 2, standing: exactly 7 m",
            Vec3::new(0.0, -7.0, 0.0),
            None,
            true,
            2,
            true,
            true,
        ),
        (
            "slot 2, standing: 7.1 m",
            Vec3::new(0.0, -7.1, 0.0),
            None,
            true,
            2,
            true,
            true,
        ),
        (
            "slot 2, walking: 4.9 m",
            Vec3::new(0.0, -4.9, 0.0),
            walking,
            true,
            2,
            true,
            false,
        ),
        (
            "slot 2, walking: 5.1 m",
            Vec3::new(0.0, -5.1, 0.0),
            walking,
            true,
            2,
            true,
            true,
        ),
        (
            "slot 0, walking 10 m on: 13 m to its end",
            Vec3::new(0.0, -3.0, 0.0),
            Some(Vec3::new(0.0, 10.0, 0.0)),
            false,
            0,
            true,
            true,
        ),
        (
            "slot 0, standing: 3 m",
            Vec3::new(0.0, -3.0, 0.0),
            None,
            false,
            0,
            true,
            false,
        ),
    ];
    for (case, at, path_end, half, slot, perceived, sent) in cases {
        let (mut w, f) = party(1, at);
        let hero = w.hero();
        if let Some(end) = path_end {
            walk_to(&mut w, hero, end, Vec2::new(0.0, 1.0));
        }
        if !perceived {
            crate::test_support::creature_data_mut(w.get_mut(hero).unwrap())
                .perception
                .forget_all();
        }
        let got = if half {
            moves_with_half_metre_spaces(&mut w, f[0], hero, slot)
        } else {
            let spaces = crate::world::game::human_spaces(&mut w);
            should_move(spaces.game.world, spaces.game.tables(), f[0], hero, slot)
        };
        assert_eq!(got, sent, "{case}");
    }
}

/// When the party measures a slot, it shall immediately take the ground length of its walking offset, to within 1e-5 m,
/// and 5 m for a slot past the formation. [GetSlotLength 0x00760520; 0x00AE7308]
#[test]
fn a_slots_length_is_its_walking_offsets() {
    // (case, the slot, its length)
    let cases = [
        ("slot 0", 0, 1.802_775_6),
        ("slot 2", 2, 2.5),
        ("slot 3", 3, 4.272_001),
        ("slot 11", SLOTS, SLOT_LENGTH_PAST),
        ("slot 12", SLOTS + 1, SLOT_LENGTH_PAST),
        ("slot 100", 100, SLOT_LENGTH_PAST),
    ];
    for (case, slot, want) in cases {
        assert!((slot_length(slot) - want).abs() < 1e-5, "{case}: {}", slot_length(slot));
    }
    for (slot, &(x, y)) in WALKING.iter().enumerate() {
        let ground = distance_2d(Vec3::ZERO, Vec3::new(x, y, 0.0));
        assert!((slot_length(slot) - ground).abs() < 1e-6, "slot {slot}");
        assert_eq!(slot_length(slot), (x * x + y * y).sqrt(), "slot {slot}");
    }
    assert_ne!(slot_length(SLOTS - 1), SLOT_LENGTH_PAST);
}

/// When the party plans a follower past its start distance, it shall immediately send it if perceived and idle,
/// animating or on a move not the player's, else if unperceived; never if fighting or dead. [ShouldMove 0x00760980:
/// 0x00760B06, 0x00760B93, 0x00760BC1, 0x00760C0C, 0x00760C53]
#[test]
fn what_a_follower_is_doing_decides_whether_it_is_sent() {
    let noop: fn(&mut World, u32, u32) = |_, _, _| {};
    // (case, the setup given the leader and the follower, sent while perceived, sent while not perceived)
    let cases: [(&str, fn(&mut World, u32, u32), bool, bool); 15] = [
        ("idle", noop, true, true),
        (
            "an animation queued",
            |w, _, f| w.orders_mut(f).unwrap().commands.push_back(command(PLAY_ANIMATION)),
            true,
            true,
        ),
        (
            "an animation under way",
            |w, _, f| w.orders_mut(f).unwrap().current = Some(command(PLAY_ANIMATION)),
            true,
            true,
        ),
        (
            "a move not the player's",
            |w, _, f| w.orders_mut(f).unwrap().current = Some(walk(1, false)),
            true,
            true,
        ),
        (
            "the player's move under way",
            |w, _, f| {
                w.orders_mut(f).unwrap().current = Some(walk(1, true));
                w.orders_mut(f).unwrap().sub_actions = crate::game::carry_out::SubActionList::under_way(false);
            },
            false,
            true,
        ),
        (
            "the player's move done, nothing queued",
            |w, _, f| w.orders_mut(f).unwrap().current = Some(walk(9, true)),
            true,
            true,
        ),
        (
            "the player's move done, the queue's first the player's",
            |w, _, f| {
                w.orders_mut(f).unwrap().current = Some(walk(1, true));
                w.orders_mut(f).unwrap().commands.push_back(walk(2, true));
            },
            false,
            true,
        ),
        (
            "the player's move done, the queue's first not",
            |w, _, f| {
                w.orders_mut(f).unwrap().current = Some(walk(1, true));
                w.orders_mut(f).unwrap().commands.push_back(walk(2, false));
            },
            true,
            true,
        ),
        (
            "a wait under way",
            |w, _, f| w.orders_mut(f).unwrap().current = Some(command(crate::game::commands::WAIT)),
            false,
            true,
        ),
        (
            "combat state 2",
            |w, _, f| set_combat(w, f, CombatState::from_script(2)),
            false,
            true,
        ),
        (
            "an attack target",
            |w, l, f| {
                let area = w.place(l).unwrap().area;
                let foe = creature(w, area, 0, Vec3::new(0.0, 30.0, 0.0));
                crate::test_support::creature_data_mut(w.get_mut(f).unwrap())
                    .combat
                    .set_attack_target(Some(foe));
            },
            false,
            true,
        ),
        (
            "in another area",
            |w, _, f| {
                let other = w.add(ObjectType::Area, "other", "", w.module(), Vec3::ZERO);
                w.put_in_area(f, other);
            },
            false,
            true,
        ),
        (
            "in combat",
            |w, _, f| set_combat(w, f, CombatState::InCombat),
            false,
            false,
        ),
        (
            "dead",
            |w, _, f| {
                w.set_dead_for_test(f, true);
            },
            false,
            false,
        ),
        (
            "a wait under way, the leader in combat",
            |w, l, f| {
                w.orders_mut(f).unwrap().current = Some(command(crate::game::commands::WAIT));
                set_combat(w, l, CombatState::InCombat);
            },
            false,
            false,
        ),
    ];
    for (case, setup, if_perceived, if_not) in cases {
        for (perceived, sent) in [(true, if_perceived), (false, if_not)] {
            let (mut w, f) = party(1, BEHIND);
            let hero = w.hero();
            setup(&mut w, hero, f[0]);
            if !perceived {
                crate::test_support::creature_data_mut(w.get_mut(hero).unwrap())
                    .perception
                    .forget_all();
            }
            assert_eq!(moves(&mut w, f[0]), sent, "{case}, perceived {perceived}");
        }
    }
}

/// While the leader's command under way is a Deathblow, the party shall never send a follower; a Deathblow only queued
/// shall hold nobody. [ShouldMove 0x00760980: 0x00760AFC; GetCurrentCommandType 0x0073C600]
#[test]
fn a_leaders_deathblow_under_way_holds_the_followers() {
    // (case, the leader's setup, whether the follower is sent)
    let cases: [(&str, fn(&mut World, u32), bool); 3] = [
        (
            "a Deathblow under way",
            |w, l| w.orders_mut(l).unwrap().current = Some(command(DEATHBLOW)),
            false,
        ),
        (
            "a Deathblow queued, none begun",
            |w, l| w.orders_mut(l).unwrap().commands.push_back(command(DEATHBLOW)),
            true,
        ),
        (
            "a Deathblow queued behind a move under way",
            |w, l| {
                w.orders_mut(l).unwrap().current = Some(command(MOVE_TO_LOCATION));
                w.orders_mut(l).unwrap().commands.push_back(command(DEATHBLOW));
            },
            true,
        ),
    ];
    for (case, setup, sent) in cases {
        for perceived in [true, false] {
            let (mut w, f) = party(1, BEHIND);
            let hero = w.hero();
            setup(&mut w, hero);
            if !perceived {
                crate::test_support::creature_data_mut(w.get_mut(hero).unwrap())
                    .perception
                    .forget_all();
            }
            assert_eq!(moves(&mut w, f[0]), sent, "{case}, perceived {perceived}");
        }
    }
}

/// When the party asks whether the leader perceives a follower, it shall immediately answer whether the follower is in
/// the leader's own perception set. [LeaderPerceives 0x00760940]
#[test]
fn the_leader_perceives_whom_its_set_holds() {
    // (case, the setup given the hero and the two followers, the asker and the asked as indices of [hero, f0, f1], the
    // answer)
    let cases: [(&str, fn(&mut World, &[u32]), (usize, usize), bool); 6] = [
        ("in its set", |_, _| {}, (0, 1), true),
        (
            "the other taken out, it still in",
            |w, o| {
                crate::test_support::creature_data_mut(w.get_mut(o[0]).unwrap())
                    .perception
                    .remove(o[1]);
            },
            (0, 2),
            true,
        ),
        (
            "taken out of its set",
            |w, o| {
                crate::test_support::creature_data_mut(w.get_mut(o[0]).unwrap())
                    .perception
                    .remove(o[1]);
            },
            (0, 1),
            false,
        ),
        (
            "its set forgotten",
            |w, o| {
                crate::test_support::creature_data_mut(w.get_mut(o[0]).unwrap())
                    .perception
                    .forget_all();
            },
            (0, 2),
            false,
        ),
        (
            "only the follower perceives the leader",
            |w, o| {
                crate::test_support::creature_data_mut(w.get_mut(o[0]).unwrap())
                    .perception
                    .forget_all();
                crate::test_support::creature_data_mut(w.get_mut(o[1]).unwrap())
                    .perception
                    .insert(o[0]);
            },
            (0, 1),
            false,
        ),
        (
            "the follower asked of the leader",
            |w, o| {
                crate::test_support::creature_data_mut(w.get_mut(o[0]).unwrap())
                    .perception
                    .forget_all();
                crate::test_support::creature_data_mut(w.get_mut(o[1]).unwrap())
                    .perception
                    .insert(o[0]);
            },
            (1, 0),
            true,
        ),
    ];
    for (case, setup, (leader, follower), want) in cases {
        let (mut w, f) = party(2, Vec3::new(0.0, -12.0, 0.0));
        let ids = [w.hero(), f[0], f[1]];
        setup(&mut w, &ids);
        assert_eq!(leader_perceives(&w, ids[leader], ids[follower]), want, "{case}");
    }
}

/// At each plan, the party shall immediately send the active members in their order, then the non-party followers, each
/// to its walking slot, and never the controlled creature. [PartyFollow::Update 0x00760DC0: 0x00760E61-0x00760F53]
#[test]
fn each_plan_serves_the_party_then_the_non_party_followers() {
    let (mut w, f) = party(2, BEHIND);
    let hero = w.hero();
    let mouse = non_party(&mut w, "mouse", BEHIND);
    crate::game::party::follower_info::for_script_set_follow_party_leader(&mut w, mouse, false);
    w.activity_mut(f[1]).unwrap().active = false;
    follow_update(&mut commands(&mut w).game, None);
    let spot = |s: usize| Some(Vec3::new(WALKING[s].0, WALKING[s].1, 0.0));
    // (case, the creature, its spot, or none)
    let cases = [
        ("the first member", f[0], spot(0)),
        ("the second member, inactive", f[1], spot(1)),
        ("the non-party follower, no record to stop it", mouse, spot(2)),
        ("the controlled creature", hero, None),
    ];
    for (case, o, want) in cases {
        assert_eq!(goal(&w, o).map(|g| g.1), want, "{case}");
    }
}

/// At each plan, the party shall immediately send nobody for a dead controlled creature, in a mode other than explore
/// or combat, or while it holds its positions. [PartyFollow::Update 0x00760DC0: 0x00760E05, 0x00760F7A-0x00760F97]
#[test]
fn nobody_is_sent_for_a_dead_leader_another_mode_or_the_hold() {
    // (case, the setup, whether the follower's catch-up is kept)
    let cases: [(&str, fn(&mut World), bool); 4] = [
        (
            "a dead controlled creature",
            |w| {
                let h = w.hero();
                w.set_dead_for_test(h, true);
            },
            true,
        ),
        (
            "a conversation",
            |w| {
                w.game_mode_controller.set_mode_for_test(GameMode::Dialog);
            },
            false,
        ),
        ("holding, perceived", |w| w.party_state.hold = true, false),
        (
            "holding, not perceived",
            |w| {
                w.party_state.hold = true;
                let h = w.hero();
                crate::test_support::creature_data_mut(w.get_mut(h).unwrap())
                    .perception
                    .forget_all();
            },
            false,
        ),
    ];
    for (case, setup, kept) in cases {
        let (mut w, f) = party(1, BEHIND);
        w.party_state.catch_up.insert(f[0], 2.0);
        setup(&mut w);
        follow_update(&mut commands(&mut w).game, None);
        assert_eq!(goal(&w, f[0]), None, "{case}");
        assert_eq!(w.party_state.catch_up.contains_key(&f[0]), kept, "{case}: the catch-up");
    }
}

/// When the party plans, it shall immediately send a follower only on a slot under 11, its follow byte on, and more
/// than 1.0 m on the ground from its walking spot. [PartyFollow::Update 0x00760DC0: 0x00760FA8, 0x00760FB5, 0x00761004;
/// GetFollowPartyLeader 0x00632A80]
#[test]
fn a_follower_is_sent_on_a_slot_with_its_byte_on_away_from_its_spot() {
    /// The leader walking along +y to (0, 20): slot 0 is at (-1.5, -1).
    fn walking_party(at: Vec3) -> (World, u32, Option<u32>) {
        let (mut w, f) = party(1, at);
        let hero = w.hero();
        walk_to(&mut w, hero, Vec3::new(0.0, 20.0, 0.0), Vec2::new(0.0, 1.0));
        (w, f[0], None)
    }
    /// The hero and one member, the j-th of eleven non-party followers asked about.
    fn mice(j: usize) -> (World, u32, Option<u32>) {
        let (mut w, _) = party(1, BEHIND);
        let mice: Vec<u32> = (0..SLOTS)
            .map(|i| non_party(&mut w, &format!("m{i}"), BEHIND))
            .collect();
        (w, mice[j], None)
    }
    /// A member controlled and the hero 20 m behind it, the hero's follow byte as given.
    fn hero_behind(follows: bool) -> (World, u32, Option<u32>) {
        let (mut w, f) = party(1, Vec3::ZERO);
        let hero = w.hero();
        put(&mut w, hero, BEHIND);
        crate::test_support::creature_data_mut(w.get_mut(f[0]).unwrap())
            .perception
            .insert(hero);
        set_selection(&mut w, f[0], false);
        crate::game::party::follower_info::for_script_set_follow_party_leader(&mut w, hero, follows);
        (w, hero, None)
    }
    // (case, the world, the follower asked about and another, whether the follower is sent)
    let cases: [(&str, fn() -> (World, u32, Option<u32>), bool); 12] = [
        (
            "its follow byte off",
            || {
                let (mut w, f) = party(2, BEHIND);
                crate::game::party::follower_info::for_script_set_follow_party_leader(&mut w, f[0], false);
                (w, f[0], Some(f[1]))
            },
            false,
        ),
        (
            "its follow byte set back on",
            || {
                let (mut w, f) = party(1, BEHIND);
                crate::game::party::follower_info::for_script_set_follow_party_leader(&mut w, f[0], false);
                crate::game::party::follower_info::for_script_set_follow_party_leader(&mut w, f[0], true);
                (w, f[0], None)
            },
            true,
        ),
        (
            "the hero, another controlled, its byte off",
            || hero_behind(false),
            false,
        ),
        ("the hero, another controlled, its byte on", || hero_behind(true), true),
        ("slot 10", || mice(SLOTS - 2), true),
        ("slot 11", || mice(SLOTS - 1), false),
        (
            "exactly 1 m from its spot",
            || walking_party(Vec3::new(-1.5, -1.0 - NEAR, 0.0)),
            false,
        ),
        (
            "1.01 m from its spot",
            || walking_party(Vec3::new(-1.5, -1.0 - NEAR - 0.01, 0.0)),
            true,
        ),
        (
            "0.9 m on the ground, 50 m above",
            || walking_party(Vec3::new(-1.5, -1.0 - NEAR + 0.1, 50.0)),
            false,
        ),
        (
            "1.5 m on the ground, 50 m above",
            || walking_party(Vec3::new(-1.5, -1.0 - NEAR - 0.5, 50.0)),
            true,
        ),
        (
            "one that should not move",
            || {
                let (mut w, f) = party(2, BEHIND);
                set_combat(&mut w, f[0], CombatState::InCombat);
                (w, f[0], Some(f[1]))
            },
            false,
        ),
        (
            "a far follower, its byte on",
            || {
                let (w, f) = party(1, BEHIND);
                (w, f[0], None)
            },
            true,
        ),
    ];
    for (case, make, sent) in cases {
        let (mut w, o, other) = make();
        follow_update(&mut commands(&mut w).game, None);
        assert_eq!(goal(&w, o).map(|g| g.0), sent.then_some(MOVE_TO_LOCATION), "{case}");
        if let Some(other) = other {
            assert_eq!(
                goal(&w, other).map(|g| g.0),
                Some(MOVE_TO_LOCATION),
                "{case}: the other sent"
            );
        }
    }
}

// What a follower is given.

/// When the plan sends a follower the leader perceives with no move under way, the party shall immediately queue a
/// running MoveToLocation to its spot, distance 1e-6, not the player's, flag 12 set. [PartyFollow::Update 0x00760DC0:
/// 0x007610A4-0x007610D0; QueueMoveToLocation 0x0069EF30]
#[test]
fn a_perceived_follower_runs_to_its_spot() {
    // (case, the setup given the follower: the id of a command it had, if any)
    let cases: [(&str, fn(&mut World, u32) -> Option<u64>); 2] = [
        ("idle", |_, _| None),
        ("a move queued, not begun", |w, f| {
            w.add_command(f, script_move());
            Some(w.orders(f).unwrap().commands[0].id)
        }),
    ];
    for (case, setup) in cases {
        let (mut w, f) = party(1, BEHIND);
        let had = setup(&mut w, f[0]);
        follow_update(&mut commands(&mut w).game, None);
        let o = w.orders(f[0]).unwrap();
        assert!(o.current.is_none(), "{case}");
        assert_eq!(o.commands.len(), 1, "{case}");
        let c = &o.commands[0];
        assert_ne!(Some(c.id), had, "{case}: a new command");
        assert_eq!(c.kind, MOVE_TO_LOCATION, "{case}");
        assert_eq!(
            c.location.unwrap().position,
            Vec3::new(WALKING[0].0, WALKING[0].1, 0.0),
            "{case}"
        );
        assert_eq!(c.floats[0], FOLLOW_MOVE_DISTANCE, "{case}");
        assert!(
            c.flag(FLAG_RUN) && !c.flag(FLAG_PLAYER) && c.flag(crate::ai::in_way::FLAG_FOLLOW),
            "{case}"
        );
        assert!(!c.player_issued, "{case}");
    }
}

/// When the plan sends a follower, the party shall immediately remove its command numbered 20 and hard-clear what it
/// was doing, a static command kept. [PartyFollow::Update 0x00760DC0: 0x007610A4, 0x007610B7; commands.gda row 20]
#[test]
fn a_followers_new_move_clears_what_it_was_doing() {
    // (case, the number of a static wait queued behind an animation under way, the queue after)
    let cases = [
        (
            "the static wait numbered 20",
            FOLLOW_REMOVED_COMMAND,
            vec![MOVE_TO_LOCATION],
        ),
        (
            "a static wait numbered 21",
            21,
            vec![crate::game::commands::WAIT, MOVE_TO_LOCATION],
        ),
    ];
    for (case, number, queue) in cases {
        assert_eq!(queue_after_a_plan_with_a_static_wait_numbered(number), queue, "{case}");
    }
}

/// When the plan sends a follower whose move is under way, the party shall immediately retarget that move in place to
/// its spot, flags 3 and 1 set, flag 6 cleared, its start delay kept. [PartyFollow::Update 0x00760DC0:
/// 0x00761038-0x00761070]
#[test]
fn a_followers_move_under_way_is_retargeted_in_place() {
    // (case, the world and the follower, the spot, the start delay and distance kept)
    let cases: [(&str, fn() -> (World, u32), Vec3, Option<(i32, f32)>); 3] = [
        (
            "a script's move",
            || {
                let (mut w, f) = party(1, BEHIND);
                w.add_command(f[0], script_move());
                w.start_next(f[0], &crate::game::NoTables);
                (w, f[0])
            },
            Vec3::new(-1.5, -1.0, 0.0),
            None,
        ),
        (
            "a move with a start delay and a distance",
            || {
                let (mut w, f) = party(1, BEHIND);
                let mut c = script_move();
                c.ints = vec![0, 0, 300];
                c.floats = vec![0.5];
                w.add_command(f[0], c);
                w.start_next(f[0], &crate::game::NoTables);
                (w, f[0])
            },
            Vec3::new(-1.5, -1.0, 0.0),
            Some((300, 0.5)),
        ),
        (
            "the follow's own move, the leader gone on to (0, 10)",
            || {
                let (mut w, f) = party(2, BEHIND);
                follow(&mut w, 0.6);
                w.start_next(f[0], &crate::game::NoTables);
                let hero = w.hero();
                put(&mut w, hero, Vec3::new(0.0, 10.0, 0.0));
                (w, f[0])
            },
            Vec3::new(-1.5, 9.0, 0.0),
            None,
        ),
    ];
    for (case, make, want, kept) in cases {
        let (mut w, o) = make();
        let id = w.orders(o).unwrap().current.as_ref().unwrap().id;
        follow_update(&mut commands(&mut w).game, None);
        let c = current(&w, o);
        assert_eq!((c.id, c.location.unwrap().position), (id, want), "{case}");
        assert!(
            c.flag(FLAG_REGOAL) && c.flag(FLAG_RUN) && !c.flag(FLAG_PLAYER),
            "{case}"
        );
        assert!(w.orders(o).unwrap().commands.is_empty(), "{case}: nothing queued");
        if let Some((delay, distance)) = kept {
            assert_eq!(
                (c.ints[MOVE_DELAY], c.floats.clone()),
                (delay, vec![distance]),
                "{case}"
            );
        }
    }
    // Flag 3 set again for the same spot, once the move's update has taken it (0x007A9307).
    let (mut w, area) = world();
    let hero = w.hero();
    w.activity_mut(hero).unwrap().active = true;
    set_follower_state(&mut w, hero, ACTIVE);
    let member = creature(&mut w, area, 0, Vec3::new(10.0, 0.0, 0.0));
    set_follower_state(&mut w, member, ACTIVE);
    crate::test_support::creature_data_mut(w.get_mut(hero).unwrap())
        .perception
        .insert(member);
    w.orders_mut(member).unwrap().current = Some(command(MOVE_TO_LOCATION));
    w.orders_mut(member).unwrap().sub_actions = crate::game::carry_out::SubActionList::under_way(false);
    follow_update(&mut crate::scripting::delivery::functions(&mut w).game, None);
    let first = current(&w, member).location;
    assert!(first.is_some() && current(&w, member).flag(FLAG_REGOAL));
    w.orders_mut(member)
        .unwrap()
        .current
        .as_mut()
        .unwrap()
        .set_flag(FLAG_REGOAL, false);
    follow_update(&mut crate::scripting::delivery::functions(&mut w).game, None);
    assert_eq!(current(&w, member).location, first);
    assert!(current(&w, member).flag(FLAG_REGOAL));
}

/// When the plan finds a follower's move done but not yet ended, the party shall immediately leave it alone, neither
/// retargeted nor replaced, and send it at the plan after its end. [PartyFollow::Update 0x00760DC0: 0x0076104B]
#[test]
fn a_followers_done_move_is_left_until_it_ends() {
    let (mut w, follower, id) = with_a_finished_move();
    follow_update(&mut commands(&mut w).game, None);
    let c = current(&w, follower);
    assert_eq!((c.id, c.location.unwrap().position), (id, Vec3::ZERO));
    assert!(!c.flag(FLAG_REGOAL));
    assert!(w.orders(follower).unwrap().commands.is_empty());
    w.advance_step();
    follow_update(&mut commands(&mut w).game, None);
    assert_eq!(
        goal(&w, follower),
        Some((MOVE_TO_LOCATION, Vec3::new(-1.5, -1.0, 0.0), true))
    );
}

/// When the plan sends a follower the leader does not perceive, the party shall immediately clear its commands hard (a
/// static one kept) and queue in front a reachable jump to its arrival spot. [PartyFollow::Update 0x00760DC0:
/// 0x007610D7-0x00761133; QueueJumpToLocation]
#[test]
fn a_follower_out_of_perception_jumps_to_its_arrival_spot() {
    let (mut w, f) = party(1, FAR_BEHIND);
    let hero = w.hero();
    let area = w.place(hero).unwrap().area;
    crate::test_support::creature_data_mut(w.get_mut(hero).unwrap())
        .perception
        .forget_all();
    let wait = |is_static| CommandData {
        kind: crate::game::commands::WAIT,
        is_static,
        ..CommandData::default()
    };
    w.add_command(f[0], wait(false));
    w.start_next(f[0], &crate::game::NoTables);
    w.add_command(f[0], wait(false));
    w.add_command(f[0], wait(true));
    follow_update(&mut commands(&mut w).game, None);
    let o = w.orders(f[0]).unwrap();
    assert!(o.current.is_none());
    let kinds: Vec<i32> = o.commands.iter().map(|c| c.kind).collect();
    assert_eq!(kinds, vec![JUMP_TO_LOCATION, crate::game::commands::WAIT]);
    assert!(o.commands[1].is_static);
    let jump = &o.commands[0];
    assert!(
        jump.flag(0) && !jump.is_static && !jump.player_issued,
        "reachable, not static, not the player's"
    );
    let at = jump.location.unwrap();
    assert_eq!(at.area, area);
    assert!(near(at.position, would_be(&w, hero, 0, true, None).unwrap()));
    assert_eq!(w.party_state.catch_up.get(&f[0]), None);
    // The spot moved by the walk grid, as an arrival slot is (the leader at (4, 4): the slot (3, 3.5)).
    let leader_at = Vec3::new(4.0, 4.0, 0.0);
    let found = Vec3::new(6.0, 4.0, 0.0);
    // (case, a straight walk, in an area, the spot, the search asked)
    let cases = [
        ("no straight walk: the safe place", false, true, found, true),
        ("a straight walk: its slot", true, true, Vec3::new(3.0, 3.5, 0.0), false),
        (
            "in no area: its slot, no grid asked",
            false,
            false,
            Vec3::new(3.0, 3.5, 0.0),
            false,
        ),
    ];
    for (case, straight, in_area, want, asked) in cases {
        let (mut w, f) = party(1, FAR_BEHIND);
        let hero = w.hero();
        put(&mut w, hero, leader_at);
        crate::test_support::creature_data_mut(w.get_mut(hero).unwrap())
            .perception
            .forget_all();
        if !in_area {
            w.put_in_area(f[0], crate::scripting::value::OBJECT_INVALID);
        }
        let grid = SlotGrid::new(None, straight, SafeSearch::Found(found));
        follow_with(&mut w, &grid);
        let c = w.orders(f[0]).unwrap().commands.front().expect("a jump").clone();
        assert_eq!(c.kind, JUMP_TO_LOCATION, "{case}");
        assert!(near(c.location.unwrap().position, want), "{case}");
        assert_eq!(grid.asked.get().is_some(), asked, "{case}");
        if !in_area {
            assert_eq!(grid.walked.get(), None, "{case}");
        }
    }
}

/// When the plan jumps a follower the leader does not perceive, the party shall immediately turn it to the leader's
/// orientation vector made unit in 3-D, to within 1e-6. [PartyFollow::Update 0x00760DC0: 0x007610D7]
#[test]
fn a_jumped_follower_takes_the_leaders_orientation() {
    // (case, the leader's setup)
    let cases: [(&str, fn(&mut World, u32)); 2] = [
        ("facing 30", |w, l| {
            w.place_mut(l).unwrap().set_facing(30.0);
        }),
        ("a vector tilted up, 5 long", |w, l| {
            w.place_mut(l).unwrap().orientation = Vec3::new(0.0, 3.0, 4.0)
        }),
    ];
    for (case, setup) in cases {
        let (mut w, f) = party(1, FAR_BEHIND);
        let hero = w.hero();
        crate::test_support::creature_data_mut(w.get_mut(hero).unwrap())
            .perception
            .forget_all();
        setup(&mut w, hero);
        follow(&mut w, 0.6);
        let want = w.place(hero).unwrap().orientation.normalized();
        let got = w.place(f[0]).unwrap().orientation;
        assert!(
            (got - want).to_array().iter().all(|d| d.abs() < 1e-6),
            "{case}: {got:?}"
        );
    }
}

// The group move.

/// When the player orders a group move to a point, the party shall immediately order the controlled creature to the
/// point, the player's, run as asked, with no start delay, its only order. [MoveGroupTo 0x006389F0: 0x00638A48,
/// 0x00638A53]
#[test]
fn a_group_move_sends_the_controlled_creature_to_the_point() {
    // (case, the world, the point, run)
    let cases: [(&str, fn() -> World, Vec3, bool); 4] = [
        (
            "run, only it selected",
            || party(2, Vec3::new(0.0, -100.0, 0.0)).0,
            Vec3::new(0.0, 10.0, 0.0),
            true,
        ),
        (
            "walked, all selected",
            || group(2, BEHIND).0,
            Vec3::new(4.0, 10.0, 0.0),
            false,
        ),
        (
            "its input disabled",
            || {
                let (mut w, _) = group(1, BEHIND);
                let h = w.hero();
                disable(&mut w, h, FLAG_DISABLE_INPUT);
                w
            },
            Vec3::new(0.0, 10.0, 0.0),
            true,
        ),
        (
            "the party holding",
            || {
                let (mut w, _) = group(1, BEHIND);
                w.party_state.hold = true;
                w
            },
            Vec3::new(10.0, 10.0, 0.0),
            true,
        ),
    ];
    for (case, make, point, run) in cases {
        let mut w = make();
        let hero = w.hero();
        group_move(&mut commands(&mut w).game, point, run, None);
        let orders = queued(&w, hero);
        assert_eq!(orders.len(), 1, "{case}");
        let c = &orders[0];
        assert_eq!(c.location.unwrap().position, point, "{case}");
        assert!(c.flag(FLAG_PLAYER), "{case}");
        assert_eq!((c.flag(FLAG_RUN), c.ints[0]), (run, i32::from(run)), "{case}");
        assert_eq!(c.ints[MOVE_DELAY], 0, "{case}");
    }
    // Holding, a selected member is moved all the same.
    let (mut w, f) = group(1, BEHIND);
    w.party_state.hold = true;
    group_move(&mut commands(&mut w).game, Vec3::new(10.0, 10.0, 0.0), true, None);
    assert_eq!(goal(&w, f[0]).map(|g| g.0), Some(MOVE_TO_LOCATION));
    // Only the controlled creature selected: nobody else is ordered.
    let (mut w, f) = party(2, Vec3::new(0.0, -100.0, 0.0));
    group_move(&mut commands(&mut w).game, Vec3::new(0.0, 10.0, 0.0), true, None);
    assert_eq!((goal(&w, f[0]), goal(&w, f[1])), (None, None));
}

/// When the player orders a group move, the party shall immediately order each other selected mover to its walking slot
/// about the point, turned by the way to it, at its height, to within 1e-4 m. [MoveGroupTo 0x006389F0: 0x00638A86,
/// 0x00638A9F, 0x00638B4B-0x00638BDE]
#[test]
fn a_group_move_sends_each_mover_to_its_slot_about_the_point() {
    fn from(at: Vec3, orientation: Vec3) -> (World, Vec<u32>) {
        let (mut w, f) = group(1, BEHIND);
        let h = w.hero();
        put(&mut w, h, at);
        w.place_mut(h).unwrap().orientation = orientation;
        (w, f)
    }
    // (case, the world, the point, the follower asked about, its spot)
    let cases: [(&str, fn() -> (World, Vec<u32>), Vec3, usize, Vec3); 7] = [
        (
            "along +x, at the point's height",
            || group(1, BEHIND),
            Vec3::new(10.0, 0.0, 2.0),
            0,
            Vec3::new(9.0, 1.5, 2.0),
        ),
        (
            "along +y, slot 1",
            || group(2, BEHIND),
            Vec3::new(0.0, 12.0, 0.0),
            1,
            Vec3::new(1.5, 11.0, 0.0),
        ),
        (
            "at a right angle: the sides kept",
            || group(1, BEHIND),
            Vec3::new(5.0, 0.0, 0.0),
            0,
            Vec3::new(4.0, 1.5, 0.0),
        ),
        (
            "behind: the sides swapped first",
            || group(1, BEHIND),
            Vec3::new(0.0, -10.0, 0.0),
            0,
            Vec3::new(-1.5, -9.0, 0.0),
        ),
        (
            "a way of 1 mm or less: east, behind it facing -x",
            || from(Vec3::new(5.0, 5.0, 0.0), Vec3::new(-1.0, 0.0, 0.0)),
            Vec3::new(5.0, 5.0005, 0.0),
            0,
            Vec3::new(4.0, 3.5005, 0.0),
        ),
        (
            "its own spot: its orientation -x",
            || from(Vec3::new(5.0, 5.0, 0.0), Vec3::new(-1.0, 0.0, 0.0)),
            Vec3::new(5.0, 5.0, 0.0),
            0,
            Vec3::new(6.0, 3.5, 0.0),
        ),
        (
            "its own spot, from (3, 0): the sides kept",
            || from(Vec3::new(3.0, 0.0, 0.0), Vec3::new(0.0, 1.0, 0.0)),
            Vec3::new(3.0, 0.0, 0.0),
            0,
            Vec3::new(1.5, -1.0, 0.0),
        ),
    ];
    for (case, make, point, i, want) in cases {
        let (mut w, f) = make();
        group_move(&mut commands(&mut w).game, point, true, None);
        let (kind, spot, _) = goal(&w, f[i]).expect(case);
        assert_eq!(kind, MOVE_TO_LOCATION, "{case}");
        assert!(near(spot, want), "{case}: {spot:?}");
        let c = w.orders(f[i]).unwrap().commands.front().unwrap().clone();
        assert!(
            c.flag(FLAG_PLAYER) && c.flag(FLAG_RUN),
            "{case}: the player's, run as asked"
        );
        assert_eq!(c.floats.first(), Some(&0.0), "{case}: distance 0");
    }
    // On the free ground toward the point, the ground asked once a mover.
    let (mut w, f) = group(2, BEHIND);
    let point = Vec3::new(0.0, 10.0, 0.0);
    let asked = std::cell::RefCell::new(Vec::new());
    let ground = |spot: Vec3, toward: Vec3| {
        asked.borrow_mut().push((spot, toward));
        (spot.x < 0.0).then_some(Vec3::new(-0.5, 9.5, 0.0))
    };
    group_move(&mut commands(&mut w).game, point, true, Some(&ground));
    assert_eq!(goal(&w, f[0]).unwrap().1, Vec3::new(-0.5, 9.5, 0.0));
    assert!(near(
        goal(&w, f[1]).unwrap().1,
        Vec3::new(WALKING[1].0, 10.0 + WALKING[1].1, 0.0)
    ));
    assert!(asked.borrow().iter().all(|&(_, toward)| toward == point));
    assert_eq!(asked.borrow().len(), 2);
}

/// When the player orders a group move, the party shall immediately put each mover's start off min(slot + 1, movers) x
/// 300 ms, a fifth while the controlled creature fights; an effect-held one is no mover. [MoveGroupTo 0x006389F0:
/// 0x00638AD5, 0x00638B0D, 0x00638C83-0x00638CB7]
#[test]
fn a_group_moves_starts_are_put_off_by_slot() {
    // (case, the world, the start delays of the followers in order, none for no order; whether the controlled creature
    // is ordered)
    let cases: [(&str, fn() -> (World, Vec<u32>), &[Option<i32>], bool); 8] = [
        (
            "three movers",
            || group(3, BEHIND),
            &[Some(STAGGER_MS), Some(2 * STAGGER_MS), Some(3 * STAGGER_MS)],
            true,
        ),
        (
            "the third alone selected",
            || {
                let (mut w, f) = group(3, BEHIND);
                let h = w.hero();
                crate::game::party::selection::set_selection_list(&mut w, &[h, f[2]], true);
                (w, f)
            },
            &[None, None, Some(2 * STAGGER_MS)],
            true,
        ),
        (
            "a follower fighting: the whole",
            || {
                let (mut w, f) = group(1, BEHIND);
                set_combat(&mut w, f[0], CombatState::InCombat);
                (w, f)
            },
            &[Some(STAGGER_MS)],
            true,
        ),
        (
            "the controlled creature fighting: a fifth",
            || {
                let (mut w, f) = group(1, BEHIND);
                let h = w.hero();
                set_combat(&mut w, h, CombatState::InCombat);
                (w, f)
            },
            &[Some(STAGGER_MS / 5)],
            true,
        ),
        (
            "two held by their effects",
            || {
                let (mut w, f) = group(3, BEHIND);
                let h = w.hero();
                disable(&mut w, f[0], DISABLE_MOVEMENT);
                disable(&mut w, f[1], FLAG_DISABLE_INPUT);
                disable(&mut w, h, FLAG_DISABLE_INPUT);
                (w, f)
            },
            &[None, None, Some(STAGGER_MS)],
            true,
        ),
        (
            "the controlled creature's input disabled",
            || {
                let (mut w, f) = group(1, BEHIND);
                let h = w.hero();
                disable(&mut w, h, FLAG_DISABLE_INPUT);
                (w, f)
            },
            &[Some(STAGGER_MS)],
            true,
        ),
        (
            "no mover left: its movement and the follower's input",
            || {
                let (mut w, f) = group(1, BEHIND);
                let h = w.hero();
                disable(&mut w, h, DISABLE_MOVEMENT);
                disable(&mut w, f[0], FLAG_DISABLE_INPUT);
                (w, f)
            },
            &[None],
            false,
        ),
        (
            "no mover left: both inputs",
            || {
                let (mut w, f) = group(1, BEHIND);
                let h = w.hero();
                disable(&mut w, h, FLAG_DISABLE_INPUT);
                disable(&mut w, f[0], FLAG_DISABLE_INPUT);
                (w, f)
            },
            &[None],
            false,
        ),
    ];
    for (case, make, delays, ordered) in cases {
        let (mut w, f) = make();
        let hero = w.hero();
        group_move(&mut commands(&mut w).game, Vec3::new(0.0, 10.0, 0.0), true, None);
        let got: Vec<Option<i32>> = f.iter().map(|&o| delay_of(&w, o)).collect();
        assert_eq!(got, delays, "{case}");
        assert_eq!(goal(&w, hero).is_some(), ordered, "{case}: the controlled creature");
    }
}

/// When the controlled creature is farther on the ground from a group move's point than the movers' last, the party
/// shall immediately put every mover's start off 300 ms more (a fifth in a fight). [MoveGroupTo 0x006389F0: 0x00638B0D]
#[test]
fn a_group_moves_starts_wait_for_a_controlled_creature_farther_off() {
    // (case, the world, the start delays of the followers in order)
    let cases: [(&str, fn() -> (World, Vec<u32>), &[Option<i32>]); 5] = [
        (
            "farther than the movers' last",
            || group(2, Vec3::new(0.0, 9.0, 0.0)),
            &[Some(2 * STAGGER_MS), Some(3 * STAGGER_MS)],
        ),
        (
            "as far: nothing more",
            || group(1, Vec3::new(0.0, 20.0, 0.0)),
            &[Some(STAGGER_MS)],
        ),
        (
            "as far on the ground, 50 m apart in height",
            || {
                let (mut w, f) = group(1, Vec3::new(0.0, 20.0, 0.0));
                let h = w.hero();
                put(&mut w, h, Vec3::new(0.0, 0.0, -50.0));
                (w, f)
            },
            &[Some(STAGGER_MS)],
        ),
        (
            "the movers' last is the selection's last",
            || {
                let (mut w, f) = group(2, Vec3::new(0.0, 8.0, 0.0));
                put(&mut w, f[1], Vec3::new(0.0, -5.0, 0.0));
                assert_eq!(selection(&w).last(), Some(&f[1]));
                (w, f)
            },
            &[Some(STAGGER_MS), Some(2 * STAGGER_MS)],
        ),
        (
            "farther, fighting: a fifth",
            || {
                let (mut w, f) = group(2, Vec3::new(0.0, 2.0, 0.0));
                let h = w.hero();
                set_combat(&mut w, h, CombatState::InCombat);
                (w, f)
            },
            &[Some(2 * STAGGER_MS / 5), Some(3 * STAGGER_MS / 5)],
        ),
    ];
    for (case, make, delays) in cases {
        let (mut w, f) = make();
        group_move(&mut commands(&mut w).game, Vec3::new(0.0, 10.0, 0.0), true, None);
        let got: Vec<Option<i32>> = f.iter().map(|&o| delay_of(&w, o)).collect();
        assert_eq!(got, delays, "{case}");
    }
}

// The player's move.

/// When the player's move is given to a creature whose current command is a move to a location, the commands shall
/// immediately retarget that move in place to the point, the player's, raising no event. [MoveToLocation 0x006ADF70:
/// 0x006ADF84, 0x006ADF95, 0x006ADFEE-0x006AE057]
#[test]
fn a_players_move_retargets_a_move_under_way() {
    // (case, run, the start delay, to the point it already has)
    let cases = [
        ("run, put off 600 ms", true, 600, false),
        ("walked, no delay", false, 0, false),
        ("the same point", true, 0, true),
    ];
    for (case, run, delay, same) in cases {
        let (mut w, f) = party(1, Vec3::ZERO);
        let id = following(&mut w, f[0]);
        let before = current(&w, f[0]);
        assert!(
            !before.player_issued && !before.flag(FLAG_PLAYER) && !before.flag(FLAG_REGOAL),
            "{case}"
        );
        let spot = if same { before.location.unwrap() } else { east(&w, f[0]) };
        click(&mut w, f[0], spot, run, delay);
        let c = current(&w, f[0]);
        assert_eq!((c.id, c.kind), (id, MOVE_TO_LOCATION), "{case}: the same command");
        assert_eq!(c.location.map(|l| l.position), Some(spot.position), "{case}");
        assert!(
            c.player_issued && c.flag(FLAG_PLAYER) && c.flag(FLAG_REGOAL),
            "{case}: the player's, flag 3 set"
        );
        assert_eq!((c.flag(FLAG_RUN), c.ints[0]), (run, i32::from(run)), "{case}");
        assert_eq!((c.floats.first(), c.ints[MOVE_DELAY]), (Some(&0.0), delay), "{case}");
        assert!(queued(&w, f[0]).is_empty(), "{case}: nothing queued");
        assert!(w.next_given().is_none(), "{case}: no event");
    }
    // A group move's order to the controlled creature, and a move under way given a new delay.
    let (mut w, _) = party(0, Vec3::ZERO);
    let hero = w.hero();
    let id = following(&mut w, hero);
    set_selection(&mut w, hero, false);
    group_move(&mut commands(&mut w).game, Vec3::new(0.0, 30.0, 0.0), true, None);
    let c = current(&w, hero);
    assert_eq!(
        (c.id, c.location.map(|l| l.position)),
        (id, Some(Vec3::new(0.0, 30.0, 0.0)))
    );
    assert!(c.player_issued && c.flag(FLAG_PLAYER) && c.flag(FLAG_REGOAL));
    assert!(queued(&w, hero).is_empty());
    let (mut w, area) = world();
    let o = creature(&mut w, area, 0, Vec3::ZERO);
    w.add_command(
        o,
        CommandData {
            kind: MOVE_TO_LOCATION,
            ints: vec![0, 0, 300],
            ..CommandData::default()
        },
    );
    w.start_next(o, &crate::game::NoTables);
    let spot = Location {
        area,
        position: Vec3::new(5.0, 0.0, 0.0),
        facing: 0.0,
        orientation: None,
    };
    issue_move(
        &mut crate::scripting::delivery::functions(&mut w).game,
        o,
        spot,
        true,
        true,
        900,
    );
    let c = current(&w, o);
    assert_eq!(
        (c.ints[MOVE_DELAY], c.location.map(|l| l.position)),
        (900, Some(spot.position))
    );
}

/// When the player's move is given to a creature with no move under way, the commands shall immediately queue a new
/// MoveToLocation at the back, the player's, and raise PLAYER_COMMAND_ADDED on it. [MoveToLocation 0x006ADF70:
/// 0x006AE063, 0x006AE075]
#[test]
fn a_players_move_is_queued_otherwise() {
    // (case, the setup, run, the start delay)
    let cases: [(&str, fn(&mut World, u32), bool, i32); 2] = [
        ("idle", |_, _| {}, true, 600),
        (
            "waiting, a wait queued",
            |w, o| {
                let wait = CommandData {
                    kind: crate::game::commands::WAIT,
                    floats: vec![1.0],
                    ..CommandData::default()
                };
                w.add_command(o, wait.clone());
                w.add_command(o, wait);
                w.start_next(o, &crate::game::NoTables);
            },
            false,
            0,
        ),
    ];
    for (case, setup, run, delay) in cases {
        let (mut w, f) = party(1, Vec3::ZERO);
        setup(&mut w, f[0]);
        while w.next_given().is_some() {}
        let spot = east(&w, f[0]);
        click(&mut w, f[0], spot, run, delay);
        assert!(w.orders(f[0]).unwrap().current.is_none(), "{case}: nothing under way");
        let q = queued(&w, f[0]);
        assert_eq!(q.len(), 1, "{case}: the move alone");
        let m = &q[0];
        assert_eq!(
            (m.kind, m.location.map(|l| l.position)),
            (MOVE_TO_LOCATION, Some(spot.position)),
            "{case}"
        );
        assert!(m.flag(FLAG_PLAYER) && !m.flag(crate::ai::in_way::FLAG_FOLLOW), "{case}");
        assert_eq!(m.flag(FLAG_RUN), run, "{case}");
        assert_eq!((m.floats.first(), m.ints[MOVE_DELAY]), (Some(&0.0), delay), "{case}");
        assert!(m.player_issued && !m.is_static, "{case}");
        assert!(
            raised_on(&mut w, f[0]).contains(&crate::game::commands::PLAYER_COMMAND_ADDED),
            "{case}"
        );
    }
}

/// When a move to a location is queued, the commands shall immediately file a MoveToLocation with the place as vector 0
/// alone and the run, distance, delay and flags given, in front or behind as told. [QueueMoveToLocation 0x0069EF30,
/// QueueNewCommand 0x0073D000, QueueCommand 0x0073CD10]
#[test]
fn a_queued_move_carries_what_it_was_given() {
    use crate::ai::in_way::{FLAG_FOLLOW, FLAG_PUSHED};
    use crate::game::commands::{PLAYER_COMMAND_ADDED, WAIT};
    // (case, the move's arguments, a wait queued before, the kinds after, the flags set, the distance, the delay, the
    // player's event raised where it is asked)
    let cases: [(&str, QueuedMove, bool, &[i32], &[usize], f32, i32, Option<bool>); 5] = [
        (
            "nothing set",
            plain_move(),
            false,
            &[MOVE_TO_LOCATION],
            &[],
            0.0,
            0,
            None,
        ),
        (
            "run, 0.5 m, put off 250 ms",
            QueuedMove {
                run: true,
                distance: 0.5,
                delay_ms: 250,
                ..plain_move()
            },
            false,
            &[MOVE_TO_LOCATION],
            &[FLAG_RUN],
            0.5,
            250,
            None,
        ),
        (
            "flags 6, 9 and 12",
            QueuedMove {
                player: true,
                pushed: true,
                follow: true,
                ..plain_move()
            },
            false,
            &[MOVE_TO_LOCATION],
            &[FLAG_PLAYER, FLAG_PUSHED, FLAG_FOLLOW],
            0.0,
            0,
            None,
        ),
        (
            "in front, static, the player's",
            QueuedMove {
                front: true,
                is_static: true,
                player_issued: true,
                ..plain_move()
            },
            true,
            &[MOVE_TO_LOCATION, WAIT],
            &[],
            0.0,
            0,
            Some(true),
        ),
        (
            "at the back",
            plain_move(),
            true,
            &[WAIT, MOVE_TO_LOCATION],
            &[],
            0.0,
            0,
            Some(false),
        ),
    ];
    for (case, m, wait_before, kinds, flags, distance, delay, event) in cases {
        let (mut w, f) = party(1, Vec3::ZERO);
        if wait_before {
            w.add_command(f[0], command(WAIT));
        }
        while w.next_given().is_some() {}
        let spot = east(&w, f[0]);
        let (is_static, player_issued) = (m.is_static, m.player_issued);
        queue_move_to_location(&mut commands(&mut w).game, f[0], spot, m);
        let q = queued(&w, f[0]);
        assert_eq!(q.iter().map(|c| c.kind).collect::<Vec<_>>(), kinds, "{case}");
        let c = q.iter().find(|c| c.kind == MOVE_TO_LOCATION).unwrap();
        assert_eq!(
            c.to_saved().data.vectors(),
            vec![Vec3::new(5.0, 0.0, 0.0)],
            "{case}: the place alone"
        );
        assert_eq!(c.location.unwrap().turn(), None, "{case}");
        let set: Vec<usize> = (0..c.flags.len()).filter(|&i| c.flag(i)).collect();
        assert_eq!(set, flags, "{case}");
        assert_eq!(
            (c.floats.first(), c.ints[MOVE_DELAY]),
            (Some(&distance), delay),
            "{case}"
        );
        assert_eq!((c.is_static, c.player_issued), (is_static, player_issued), "{case}");
        if let Some(event) = event {
            assert_eq!(raised_on(&mut w, f[0]).contains(&PLAYER_COMMAND_ADDED), event, "{case}");
        }
    }
    // The click's move and the follow's.
    let (mut w, f) = party(2, Vec3::ZERO);
    while w.next_given().is_some() {}
    let spot = east(&w, f[0]);
    issue_move(&mut commands(&mut w).game, f[0], spot, true, true, 300);
    issue_move(&mut commands(&mut w).game, f[1], spot, true, false, 0);
    let click = &queued(&w, f[0])[0];
    assert!(click.player_issued && click.flag(FLAG_PLAYER) && !click.flag(FLAG_FOLLOW));
    assert_eq!((click.floats.first(), click.ints[MOVE_DELAY]), (Some(&0.0), 300));
    let follow = &queued(&w, f[1])[0];
    assert!(!follow.player_issued && !follow.flag(FLAG_PLAYER) && follow.flag(FLAG_FOLLOW));
    assert!(follow.flag(FLAG_RUN) && !follow.flag(FLAG_PUSHED));
    assert_eq!(follow.floats.first(), Some(&FOLLOW_MOVE_DISTANCE));
    let raised: Vec<(u32, i32)> = std::iter::from_fn(|| w.next_given())
        .map(|q| (q.event.target, q.event.kind))
        .collect();
    assert!(raised.contains(&(f[0], PLAYER_COMMAND_ADDED)));
    assert!(!raised.iter().any(|&(o, _)| o == f[1]), "the follow's raises nothing");
}

/// When a move is queued with override -1, the commands shall immediately clear by commands.gda's row 20: a queued
/// non-static command dropped, a static one kept; with another override, by that one. [QueueNewCommand 0x0073D000]
#[test]
fn a_queued_moves_override_clears_the_queue() {
    use crate::game::commands::WAIT;
    let wait = |is_static| CommandData {
        kind: WAIT,
        is_static,
        ..CommandData::default()
    };
    // (case, the waits queued (static or not), the override, in front, the queue after)
    let cases: [(&str, &[bool], i32, bool, &[(i32, bool)]); 2] = [
        (
            "override -1",
            &[false, true],
            -1,
            false,
            &[(WAIT, true), (MOVE_TO_LOCATION, false)],
        ),
        ("override 2, in front", &[false], 2, true, &[(MOVE_TO_LOCATION, false)]),
    ];
    for (case, waits, behaviour, front, after) in cases {
        let (mut w, f) = party(1, Vec3::ZERO);
        for &is_static in waits {
            w.add_command(f[0], wait(is_static));
        }
        let spot = east(&w, f[0]);
        let m = QueuedMove {
            behaviour,
            front,
            ..plain_move()
        };
        queue_move_to_location(&mut commands(&mut w).game, f[0], spot, m);
        let got: Vec<(i32, bool)> = queued(&w, f[0]).iter().map(|c| (c.kind, c.is_static)).collect();
        assert_eq!(got, after, "{case}");
    }
    // A click's move on the controlled creature: what it was doing ends, a static command stays.
    let (mut w, _) = party(1, BEHIND);
    let hero = w.hero();
    for _ in 0..2 {
        w.add_command(hero, wait(false));
    }
    w.start_next(hero, &crate::game::NoTables);
    set_selection(&mut w, hero, false);
    group_move(&mut commands(&mut w).game, Vec3::new(0.0, 30.0, 0.0), true, None);
    assert!(w.orders(hero).unwrap().current.is_none());
    assert_eq!(
        queued(&w, hero).iter().map(|c| c.kind).collect::<Vec<_>>(),
        vec![MOVE_TO_LOCATION]
    );
    w.orders_mut(hero).unwrap().commands.clear();
    w.add_command(hero, wait(true));
    w.party_state.follow.last_orders.clear();
    group_move(&mut commands(&mut w).game, Vec3::new(5.0, 30.0, 0.0), true, None);
    let kinds: Vec<i32> = queued(&w, hero).iter().map(|c| c.kind).collect();
    assert_eq!(kinds, vec![WAIT, MOVE_TO_LOCATION]);
}

// The click.

/// When the player clicks a move within 1000 ms of the real clock of the steered creature's last kept point and under
/// 0.1 m from it on the ground, the steering shall immediately order nothing and keep nothing; the world's own clock,
/// which stands in a pause, plays no part. [MoveToPoint 0x00764020: GetTickCount 0x00764040, 0x0076404A, 0x0076406F]
#[test]
fn a_click_repeated_within_a_second_orders_nothing() {
    let p = Vec3::new(0.0, 10.0, 0.0);
    let q = Vec3::new(0.0, 10.2, 0.0);
    // (case, the second click's real time in ms, its point, whether it is ordered, the tick and point kept)
    let cases = [
        (
            "0.09 m off on the ground and 5 m up, within",
            REPEAT_WITHIN_MS - 10,
            Vec3::new(0.09, 10.0, 5.0),
            false,
            (0, p),
        ),
        ("0.2 m off, within", 500, q, true, (500, q)),
        (
            "the same point 1 s later",
            REPEAT_WITHIN_MS,
            p,
            true,
            (REPEAT_WITHIN_MS, p),
        ),
    ];
    for (case, now, at, ordered, kept) in cases {
        let (mut w, _) = group(1, BEHIND);
        let hero = w.hero();
        let ms = std::sync::Arc::new(std::sync::atomic::AtomicI64::new(0));
        let clock = ms.clone();
        w.slice
            .set_clock(move || clock.load(std::sync::atomic::Ordering::Relaxed) * 1000);
        assert!(clicked(&mut w, p).is_some(), "{case}: the first click");
        // The world's clock does not move: a pause.
        ms.store(i64::from(now), std::sync::atomic::Ordering::Relaxed);
        assert_eq!(clicked(&mut w, at).map(|g| g.1), ordered.then_some(at), "{case}");
        assert_eq!(
            w.party_state.follow.last_orders.get(&hero),
            Some(&LastOrder {
                tick: kept.0,
                point: kept.1
            }),
            "{case}"
        );
    }
    // A group move's repeat alike.
    let (mut w, f) = party(2, Vec3::new(0.0, -100.0, 0.0));
    group_move(&mut commands(&mut w).game, p, true, None);
    select_all(&mut w);
    group_move(&mut commands(&mut w).game, p, false, None);
    assert_eq!(goal(&w, f[1]), None);
}

/// When the player clicks a point for a creature newly controlled, the steering shall order the move though another
/// creature was sent to that point within the second: each creature's steering keeps its own last order.
/// [PlayerSteering::MoveToPoint 0x00764020: lastMoveTick and lastMovePoint are the steering's own, made 0 at 0x00763650]
#[test]
fn a_click_repeats_only_the_same_creatures_last_order() {
    let p = Vec3::new(0.0, 10.0, 0.0);
    let (mut w, f) = group(1, BEHIND);
    w.slice.set_clock(|| 0);
    assert!(clicked(&mut w, p).is_some(), "the hero's click");
    set_selection(&mut w, f[0], false);
    w.orders_mut(f[0]).unwrap().commands.clear();
    group_move(&mut commands(&mut w).game, p, true, None);
    assert_eq!(
        goal(&w, f[0]).map(|g| g.1),
        Some(p),
        "the other creature's first order to the same point"
    );
}

/// When the player clicks a move under 0.1 m in 3-D from the controlled creature's walk's goal, the steering shall
/// immediately order nothing and keep the point. [MoveToPoint 0x00764020: 0x00764108, 0x00764122]
#[test]
fn a_click_on_the_walks_goal_orders_nothing() {
    let end = Vec3::new(0.0, 10.0, 0.0);
    // (case, the click's point, whether it is ordered)
    let cases = [
        ("0.05 m off on each axis", Vec3::new(0.05, 10.0, 0.05), false),
        ("0.2 m above", Vec3::new(0.0, 10.0, SAME_DESTINATION * 2.0), true),
    ];
    for (case, at, ordered) in cases {
        let (mut w, _) = group(1, BEHIND);
        let hero = w.hero();
        walk_to(&mut w, hero, end, Vec2::new(0.0, 1.0));
        assert_eq!(clicked(&mut w, at).map(|g| g.1), ordered.then_some(at), "{case}");
        assert_eq!(
            w.party_state.follow.last_orders.get(&hero).map(|o| o.point),
            Some(at),
            "{case}: kept"
        );
    }
    // A group move alike, past the repeat's second.
    let (mut w, f) = group(1, Vec3::new(0.0, 2.0, 0.0));
    let hero = w.hero();
    w.clock_mut().now = 5.0;
    walk_to(&mut w, hero, end, Vec2::new(0.0, 1.0));
    group_move(&mut commands(&mut w).game, Vec3::new(0.05, 10.0, 0.0), true, None);
    assert_eq!(goal(&w, f[0]), None);
}

/// When a click orders a move, the steering shall immediately run the controlled creature and each mover, whatever the
/// run/walk toggle. [MoveToPoint 0x00764020: 0x00764131]
#[test]
fn a_click_runs_whatever_the_toggle() {
    let (mut w, f) = group(1, BEHIND);
    let hero = w.hero();
    w.party_state.run = false;
    assert_eq!(clicked(&mut w, Vec3::new(0.0, 10.0, 0.0)).map(|g| g.2), Some(true));
    assert!(queued(&w, hero)[0].flag(FLAG_RUN));
    assert_eq!(goal(&w, f[0]).map(|g| g.2), Some(true));
}

/// When the act button is released, the explore mode shall immediately go on to the move only if a press armed it
/// since, the release disarming it; otherwise it plays the Click (row 3). [MoveCharacterToLocationMessage 0x0070C9A0,
/// PreMoveCharacterToLocationMessage 0x0070AAF0]
#[test]
fn a_release_moves_only_after_a_press() {
    // (case, the presses and disarms before the release, whether it goes on to the move)
    let cases: [(&str, fn(&mut MovePressed), bool); 6] = [
        ("no press", |_| {}, false),
        (
            "a press",
            |p| {
                p.press();
            },
            true,
        ),
        (
            "a press, released once already",
            |p| {
                p.press();
                assert!(p.release());
            },
            false,
        ),
        (
            "a press, then disarmed by the input context",
            |p| {
                p.press();
                p.disarm();
            },
            false,
        ),
        (
            "two presses",
            |p| {
                p.press();
                assert!(p.armed());
                p.press();
            },
            true,
        ),
        (
            "a press after a disarm",
            |p| {
                p.press();
                p.disarm();
                p.press();
            },
            true,
        ),
    ];
    for (case, before, moves) in cases {
        let mut pressed = MovePressed::default();
        before(&mut pressed);
        assert_eq!(pressed.release(), moves, "{case}");
        assert!(!pressed.armed(), "{case}: disarmed after");
    }
    assert_eq!((CLICK_SOUND_INDEX, CLICK_SOUND), (3, "Click"));
    // Unwalkable ground is no move.
    let at = Vec3::new(1.0, 2.0, 3.0);
    assert_eq!(
        (move_destination(at, false), move_destination(at, true)),
        (None, Some(at))
    );
}

/// When a move click reaches a living controlled creature, the explore mode shall immediately give the steering's move,
/// then raise ORDER_RECEIVED from it, also for a click the steering drops. [MoveCharacterToLocationMessage 0x0070C9A0,
/// MoveTo 0x0070BE80]
#[test]
fn a_move_click_moves_then_tells_the_order() {
    use crate::gui::explore_actions::ORDER_RECEIVED;
    let p = Vec3::new(0.0, 10.0, 0.0);
    let (mut w, _) = group(1, BEHIND);
    let hero = w.hero();
    let received = (ORDER_RECEIVED, hero, crate::scripting::value::OBJECT_INVALID);
    let events = click_events(&mut w, p);
    let c = queued(&w, hero)[0].clone();
    assert_eq!((c.kind, c.location.unwrap().position), (MOVE_TO_LOCATION, p));
    assert!(c.flag(FLAG_PLAYER) && c.flag(FLAG_RUN));
    let kinds: Vec<i32> = events
        .iter()
        .filter(|e| e.1 == hero || e.2 == hero)
        .map(|e| e.0)
        .collect();
    let added = kinds
        .iter()
        .position(|&k| k == crate::game::commands::PLAYER_COMMAND_ADDED);
    let told = kinds.iter().position(|&k| k == ORDER_RECEIVED);
    assert!(
        added.is_some() && told.is_some() && added < told,
        "in this order: {kinds:?}"
    );
    assert!(events.contains(&received));
    w.orders_mut(hero).unwrap().commands.clear();
    w.orders_mut(hero).unwrap().current = None;
    let again = click_events(&mut w, p);
    assert_eq!(goal(&w, hero), None, "the repeat ordered nothing");
    assert_eq!(again, [received], "the order told all the same");
}

/// If the controlled creature is dead or there is none, then a move click shall never move anybody, raise
/// ORDER_RECEIVED or answer the training. [MoveCharacterToLocationMessage 0x0070C9A0, MoveTo 0x0070BE80]
#[test]
fn a_move_click_without_a_living_controlled_creature_does_nothing() {
    // (case, the setup)
    let cases: [(&str, fn(&mut World)); 2] = [
        ("dead", |w| {
            let h = w.hero();
            w.set_dead_for_test(h, true);
        }),
        ("none", |w| {
            w.party_state.selection.put(&[]);
        }),
    ];
    for (case, setup) in cases {
        let (mut w, f) = group(1, Vec3::new(0.0, 2.0, 0.0));
        let hero = w.hero();
        setup(&mut w);
        assert!(
            click_events(&mut w, Vec3::new(0.0, 10.0, 0.0)).is_empty(),
            "{case}: no event"
        );
        assert!(
            !click_tells_the_training(&mut w, Vec3::new(0.0, 12.0, 0.0)),
            "{case}: no training"
        );
        assert_eq!((goal(&w, hero), goal(&w, f[0])), (None, None), "{case}: nobody moved");
    }
}

/// When a move click reaches a living controlled creature, the explore mode shall immediately answer a training step
/// waiting for 1073, also for a click the steering drops. [MoveCharacterToLocationMessage 0x0070C9A0: 0x0070CAAB;
/// MoveToPoint 0x0076413D]
#[test]
fn a_move_click_answers_the_training() {
    let (mut w, f) = group(1, Vec3::new(0.0, 2.0, 0.0));
    let hero = w.hero();
    // An idle creature has no path goal (B+0x30 zero, 0x00A62F30): standing away from the origin, a click on its spot
    // moves it.
    let here = Vec3::new(3.0, 0.0, 0.0);
    put(&mut w, hero, here);
    assert!(click_tells_the_training(&mut w, here), "a click on its own spot");
    assert!(goal(&w, f[0]).is_some());
    w.orders_mut(hero).unwrap().commands.clear();
    assert!(
        click_tells_the_training(&mut w, here),
        "the same click, dropped by the steering"
    );
    assert!(
        w.orders(hero).unwrap().commands.is_empty(),
        "the repeat ordered nothing"
    );
    let at = move_destination(Vec3::new(0.0, 10.0, 0.0), true).unwrap();
    w.clock_mut().now = 5.0;
    assert!(click_tells_the_training(&mut w, at), "a click elsewhere");
    assert_eq!(goal(&w, hero).map(|g| g.1), Some(at));
}
