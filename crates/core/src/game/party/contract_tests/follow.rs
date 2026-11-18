//! The party's requirements: following, the party's tick, the click's move and the group move (`CCParty::Update`,
//! `PartyFollow`, `CCParty::MoveGroupTo`, `PlayerSteering::MoveToPoint`, the explore mode's move click). A
//! requirement's cases are its test's named blocks.

use super::*;
use crate::game::combat::attack::reach::per_space;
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
use crate::game::party::tests_support::party_of;
use crate::gui::GameMode;
use crate::math::Vec2;
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::SET_LOCAL_INT;
use crate::test_support::creature;
use crate::test_support::trace::{Seen, Trace, seen};
use crate::test_support::world;

/// A follower farther than this from the leader catches up (0x00AE1998), a metre more adding 1 / 2.5 m/s (0x0076050B).
const CATCH_UP_FROM: f32 = 2.0;
const CATCH_UP_PER: f32 = 2.5;
/// The sides flip at most this often, seconds (0x00C1CED0).
const FLIP_EVERY: f32 = 0.26;
/// What the start distance adds to a slot's length, and again for a standing leader (0x00C0D230, 0x00AE7108).
const MARGIN: f32 = 2.0;
/// A spot this near on the ground is not issued (0x00ADDC94).
const NEAR: f32 = 1.0;
/// A movement direction shorter than this gives way to the facing (0x00B1CE68).
const UNIT: f32 = 0.99;
/// A slot past the walking formation is this long (0x00AE7308).
const SLOT_LENGTH_PAST: f32 = 5.0;
/// GetSafeLocation's reach for a slot past the formation (0x00ADEF1C) and for an arrival slot (0x00AE7308).
const PAST_SLOTS_SAFE_REACH: f32 = 4.0;
const ARRIVAL_SAFE_REACH: f32 = 5.0;
/// script.ldf's EVENT_TYPE_INVENTORY_FULL (0x00631065).
const EVENT_INVENTORY_FULL: i32 = 85;
/// The sequence number the follow's ForScript_RemoveCommand is given (0x007610A4).
const FOLLOW_REMOVED_COMMAND: u64 = 20;
/// The distance of the follow's moves (0x00B1CE64).
const FOLLOW_MOVE_DISTANCE: f32 = 1e-6;
/// A click's same point is ignored this long, seconds (0x0076404A).
const REPEAT_WITHIN: f64 = 1.0;
/// A click this near the walk's goal orders nothing, metres (0x00AE7D70).
const SAME_DESTINATION: f32 = 0.1;
/// Each group mover's start is put off this much more, milliseconds (0x006389F0).
const STAGGER_MS: i32 = 300;
/// The training step a move click answers (0x0070CAAB).
const TRAINING_MOVE: i32 = 0x431;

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
        crate::game::party::membership::set_follower_state(&mut w, f, ACTIVE);
        w.get_mut(hero).unwrap().creature.perception.insert(f);
        followers.push(f);
    }
    (w, followers)
}

/// The script functions with the install's commands.gda add behaviours.
fn commands(w: &mut World) -> Functions<'_> {
    let mut f = Functions::new(w);
    f.data = Some(&crate::game::commands::queue::CommandsGda);
    f
}

/// The party's update where the controlled creature's turn runs it (`Turn::party_update`), as the world pass calls it.
fn follow(w: &mut World, seconds: f32) {
    let leader = controlled(w);
    if !crate::frame::turn_of(w, leader).is_some_and(|t| t.party_update()) {
        return;
    }
    let mut f = Functions::new(w);
    f.data = Some(&crate::game::commands::queue::CommandsGda);
    party_follow(&mut f, seconds, None);
}

/// [`follow`] over a walk grid of the test's own.
fn follow_with(w: &mut World, grid: &dyn crate::world::game::Data) {
    let mut f = Functions::new(w);
    f.data = Some(grid);
    party_follow(&mut f, 0.6, None);
}

fn goal(w: &World, o: u32) -> Option<(i32, Vec3, bool)> {
    let o = w.get(o)?;
    let c = o.current.as_ref().or(o.commands.front())?;
    Some((c.kind, c.location?.position, c.ints.first() == Some(&1)))
}

fn near(a: Vec3, b: Vec3) -> bool {
    (a - b).to_array().iter().all(|d| d.abs() < 1e-4)
}

/// `get_follower_would_be_location` with a host-less `Functions` over `w`.
fn would_be_of(w: &mut World, o: u32, leader: u32, ground: Option<Ground>) -> Option<Vec3> {
    get_follower_would_be_location(&Functions::new(w), o, leader, ground)
}

/// `would_be_location` over `w` with `grid` as the host.
fn would_be_with(
    w: &mut World,
    grid: &dyn crate::world::game::Data,
    follower: u32,
    slot: i32,
    arrival: bool,
    ground: Option<Ground>,
) -> Option<Vec3> {
    let leader = w.hero();
    let mut f = Functions::new(w);
    f.data = Some(grid);
    would_be_location(&f, follower, leader, slot, arrival, ground)
}

/// The creature's party byte (+0xC95, `InPartyByte` 0x0069F140) set, as its update sets it for a party member.
fn party_byte(w: &mut World, o: u32) {
    w.get_mut(o).unwrap().creature.timers.party_byte = true;
}

/// A walk grid as `SlotLocation` asks it: the free spot `free_formation_spot` gives, whether the straight walk passes,
/// what GetSafeLocation writes, and what it was asked (the centre, minimum and maximum radius); and the straight walk's
/// start and goal as it was asked.
struct SlotGrid {
    free: Option<Vec3>,
    straight: bool,
    safe: crate::world::placement::SafeSearch,
    asked: std::cell::Cell<Option<(Vec3, f32, f32)>>,
    walked: std::cell::Cell<Option<(Vec3, Vec3)>>,
}

impl SlotGrid {
    fn new(free: Option<Vec3>, straight: bool, safe: crate::world::placement::SafeSearch) -> Self {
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
    ) -> Option<crate::world::placement::SafeSearch> {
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

/// `CCParty::Update` (0x00630F60) run by `seconds`, the events it delivered as its log says.
fn party_update(w: &mut World, seconds: f32) -> Vec<String> {
    let mut scripts = NoScripts;
    let mut f = Functions::new(w);
    f.scripts = Some(&mut scripts);
    party_follow(&mut f, seconds, None);
    f.log
}

/// A lone hero, controlled, its catch-up set, so a run of the follow update (its `ResetCatchUp`) shows.
fn lone_hero() -> World {
    let (mut w, _) = party(0, Vec3::ZERO);
    let hero = w.hero();
    set_selection(&mut w, hero, false);
    w.party_state.catch_up.insert(hero, 2.0);
    w
}

/// Tables whose every appearance has this personal space (apr_base's `PerSpace`).
fn spaces(space: f32) -> crate::test_support::TableRows {
    crate::test_support::TableRows::default().float(
        crate::TABLE_APPEARANCE,
        "PerSpace",
        crate::test_support::ANY,
        space,
    )
}

/// `should_move` with every personal space 0.5 m.
fn moves_with_half_metre_spaces(w: &mut World, follower: u32, leader: u32, slot: usize) -> bool {
    let data = spaces(0.5);
    let mut f = Functions::new(w);
    f.data = Some(&data);
    should_move(&f, follower, leader, slot)
}

/// `should_move` with a humanoid's personal space (0.35 m).
fn moves(w: &mut World, follower: u32) -> bool {
    let leader = w.hero();
    should_move(&crate::world::game::human_spaces(w), follower, leader, 0)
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

/// A follower far behind a perceiving leader whose current move's walk is done, waiting for its step's end.
fn with_a_finished_move() -> (World, u32, u64) {
    let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
    w.add_command(f[0], script_move());
    w.start_next(f[0], None);
    w.complete(f[0], crate::game::commands::SUCCESSFUL);
    assert!(w.finished(f[0]));
    let id = w.get(f[0]).unwrap().current.as_ref().unwrap().id;
    (w, f[0], id)
}

/// A follower far behind a perceiving leader, playing an animation, with a static wait numbered `number` queued behind
/// it; the kinds of its queue after one plan.
fn queue_after_a_plan_with_a_static_wait_numbered(number: u64) -> Vec<i32> {
    let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
    let o = w.get_mut(f[0]).unwrap();
    o.current = Some(CommandData {
        id: 7,
        kind: PLAY_ANIMATION,
        ..CommandData::default()
    });
    o.commands.push_back(CommandData {
        id: number,
        kind: crate::game::commands::WAIT,
        is_static: true,
        ..CommandData::default()
    });
    follow_update(&mut commands(&mut w), None);
    let o = w.get(f[0]).unwrap();
    assert!(o.current.is_none(), "the new move's hard clear ends the animation");
    o.commands.iter().map(|c| c.kind).collect()
}

/// A world from [`party`] with the hero's orientation along +y, all selected and the sides free to swap.
fn group(n: usize, at: Vec3) -> (World, Vec<u32>) {
    let (mut w, f) = party(n, at);
    let hero = w.hero();
    w.get_mut(hero).unwrap().orientation = Vec3::new(0.0, 1.0, 0.0);
    w.party_state.follow.since_flip = 1.0;
    crate::game::party::selection::select_all(&mut w);
    (w, f)
}

fn delay_of(w: &World, o: u32) -> Option<i32> {
    w.get(o).unwrap().commands.front().map(|c| c.ints[MOVE_DELAY])
}

/// An effect whose flags disable the creature's input: `GetSelectionFiltered(0x81)` leaves it out.
fn disable_input(w: &mut World, o: u32) {
    w.get_mut(o).unwrap().effects.push(crate::game::effects::EffectData {
        flags: crate::game::effects::FLAG_DISABLE_INPUT,
        ..crate::game::effects::EffectData::default()
    });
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
        area: w.get(o).unwrap().area,
        position: Vec3::new(5.0, 0.0, 0.0),
        facing: 90.0,
        orientation: None,
    }
}

fn queued(w: &World, o: u32) -> Vec<CommandData> {
    w.get(o).unwrap().commands.iter().cloned().collect()
}

/// A follower whose current command is the follow's move to (1, 1): walked, distance 1e-6, start delay 300, not the
/// player's, flags 3 and 6 clear. Every event raised so far taken off.
fn following(w: &mut World, o: u32) -> u64 {
    let area = w.get(o).unwrap().area;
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
    w.start_next(o, None);
    while w.next_given().is_some() {}
    w.get(o).unwrap().current.as_ref().unwrap().id
}

/// The click's call as `MoveGroupTo` (0x006389F0) makes it: distance 0, playerIssued 1.
fn click(w: &mut World, o: u32, spot: Location, run: bool, delay_ms: i32) {
    issue_move(&mut commands(w), o, spot, run, true, delay_ms);
}

fn current(w: &World, o: u32) -> CommandData {
    w.get(o).unwrap().current.clone().unwrap()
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
        functions.scripts = Some(&mut scripts);
        move_click(&mut functions, point, None);
    }
    w.get(hero).unwrap().locals.ints.get("moved") == Some(&1)
}

/// The events a move click queued, as (kind, creator, target), in order (no scripts given: `order_received`'s event
/// waits on the queue).
fn click_events(w: &mut World, point: Vec3) -> Vec<(i32, u32, u32)> {
    w.take_due_for_test();
    move_click(&mut commands(w), point, None);
    w.take_due_for_test()
        .into_iter()
        .map(|(_, e)| (e.kind, e.creator, e.target))
        .collect()
}

/// A click in a world of one follower, all selected, the hero standing at the origin: its order, if any.
fn clicked(w: &mut World, point: Vec3) -> Option<(i32, Vec3, bool)> {
    let hero = w.hero();
    w.get_mut(hero).unwrap().commands.clear();
    move_click(&mut commands(w), point, None);
    goal(w, hero)
}

/// script.ldf's `EFFECT_FLAG_DISABLE_MOVEMENT`.
const DISABLE_MOVEMENT: i32 = 1;

/// Gives `o` an effect with these flags (`GetEffectsFlags` 0x00A64740 ORs them in).
fn disable(w: &mut crate::world::World, o: u32, flags: i32) {
    w.get_mut(o).unwrap().effects.push(EffectData {
        flags,
        ..EffectData::default()
    });
}

/// The start delay a creature's first queued command keeps, if any (`MoveToLocation`'s int 0).
fn ordered_delay(w: &crate::world::World, o: u32) -> Option<i32> {
    w.get(o).unwrap().commands.front().map(|c| c.ints[MOVE_DELAY])
}

/// A world whose hero leads one follower `distance` behind it, perceived.
fn leading(distance: f32) -> (World, u32) {
    let (mut w, hero) = hero_alone();
    let f = follower(&mut w, "f", ACTIVE);
    w.get_mut(f).unwrap().position = Vec3::new(0.0, -distance, 0.0);
    w.get_mut(hero).unwrap().creature.perception.insert(f);
    (w, f)
}

/// The follow's half-second plan, with the install's add behaviours.
fn plan(w: &mut World) {
    let mut f = Functions::new(w);
    f.data = Some(&crate::game::commands::queue::CommandsGda);
    party_follow(&mut f, 0.6, None);
}

/// The kind of what a creature is doing or is to do first, and whether the player gave it.
fn doing(w: &World, o: u32) -> Option<(i32, bool)> {
    let c = w.get(o)?;
    let d = c.current.as_ref().or(c.commands.front())?;
    Some((d.kind, d.player_issued))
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

/// When the controlled creature's own update runs, the party shall plan the followers at the update that brings the
/// time gathered since the last plan past 0.5 s, and at no update that leaves it at 0.5 s or under: with updates of
/// 0.25 s, within 3 updates and not before the third; and if an item add filled the backpack since, the party shall
/// deliver INVENTORY_FULL (85) to the module, from the module, at that same update, once. [CCParty::Update 0x00630F60:
/// 0x00630FBA, 0x00631005, 0x00631084; the period 0x00B05774]
#[test]
fn the_party_plans_each_time_half_a_second_has_gathered() {
    let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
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
    trace.within_updates(3, 3, &Tick::Ordered(f[0]));
    trace.within_updates(3, 3, &full);
    assert_eq!(trace.count(&full), 1, "once");
}

/// When the party's sides are flipped (a group move to a point behind the controlled creature) more than 0.26 s after
/// the last flip, the party shall immediately give each follower its neighbour's walking slot (0 and 1, 3 and 4, 5 and
/// 6, ...; 2 its own) and put the next plan off until more than 1.0 s of updates has gathered (with updates of 0.25 s,
/// the fifth, not before); a second flip shall swap them back; at 0.26 s or under since the last flip it shall change
/// neither the sides nor the plan's time. [0x0062EB50: 0x0062EB63, 0x0062EB72, 0x0062EB7D; 0x00C1CED0]
#[test]
fn a_flip_swaps_the_sides_and_puts_the_next_plan_off() {
    // (case, seconds since the last flip, whether the sides swap, the update the plan comes at)
    let cases = [
        ("past 0.26 s", FLIP_EVERY + 0.01, true, 5),
        ("at 0.26 s", FLIP_EVERY, false, 3),
        ("under 0.26 s", 0.1, false, 3),
    ];
    for (case, since, swaps, plan_at) in cases {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        let [own, neighbours] = [0, 1].map(|slot| would_be(&w, hero, slot, false, None).unwrap());
        w.party_state.follow.since_flip = since;
        let trace = Trace::run(&mut w, |w| tick_seen(w, &f), flip_sides, 6, |w| follow(w, 0.25));
        trace.within_updates(plan_at, plan_at, &Tick::Ordered(f[0]));
        let spot = |w: &mut World| get_follower_would_be_location(&Functions::new(w), f[0], hero, None).unwrap();
        assert!(near(spot(&mut w), if swaps { neighbours } else { own }), "{case}");
        if swaps {
            flip_sides(&mut w);
            assert!(near(spot(&mut w), own), "{case}: a second flip swaps them back");
        }
    }
}

/// When a command's drive forces a replan, the party shall plan the followers at the next update, however little time
/// it brings, a flip's put-off included, and keep the sides as they were. [ForceReplan 0x0062EB90; the drive
/// 0x007A8E1F, 0x007A8F6D]
#[test]
fn a_replan_plans_at_the_next_update() {
    // (case, whether the sides were just flipped)
    for (case, flipped) in [("after a plan", false), ("after a flip", true)] {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        if flipped {
            w.party_state.follow.since_flip = FLIP_EVERY + 0.01;
            flip_sides(&mut w);
        }
        let spot = |w: &mut World| get_follower_would_be_location(&Functions::new(w), f[0], hero, None);
        let before = spot(&mut w);
        let trace = Trace::run(&mut w, |w| tick_seen(w, &f), replan, 1, |w| follow(w, 0.01));
        trace.at_next_update(&Tick::Ordered(f[0]));
        assert_eq!(spot(&mut w), before, "{case}: the sides kept");
    }
}

/// When the party plans, places or is asked about a follower, the party shall immediately count its slot behind the
/// controlled creature as its index in the active party less one, the head member taking the controlled creature's
/// index less one, a non-party follower after the active party (the party's size - 1 + its index in the non-party list,
/// every id in it counted), and none (-1) for any other creature, a pool member out of the active party included.
/// [GetFollowerSlot 0x00631D90: 0x00631DAF, 0x00631DBA, 0x00631DE4]
#[test]
fn a_followers_slot_is_its_place_in_the_lists() {
    // Case: slots go by party order skipping the controlled.
    {
        let (mut w, f) = party(3, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        let mouse = w.add(ObjectType::Creature, "mouse", "", w.module(), Vec3::ZERO);
        crate::game::party::membership::add_non_party_follower(&mut w, mouse);
        assert_eq!(slot_of(&w, f[0], hero), Some(0));
        assert_eq!(slot_of(&w, f[2], hero), Some(2));
        assert_eq!(slot_of(&w, mouse, hero), Some(3));
        // Another in control: the hero at the head takes its place.
        set_selection(&mut w, f[1], false);
        assert_eq!(slot_of(&w, hero, f[1]), Some(1));
        assert_eq!(slot_of(&w, f[0], f[1]), Some(0));
        assert_eq!(slot_of(&w, f[2], f[1]), Some(2));
        assert!((slot_length(0) - 1.803).abs() < 1e-3 && (slot_length(3) - 4.272).abs() < 1e-3);
    }
    // Case: a camp member in the pool takes no slot.
    {
        // A save's camp companions are AVAILABLE (2), in the pool but not in the party: those before the active
        // followers by id (the pool is by id) leave them their slots 0 and 1.
        let mut w = World::default();
        let hero = w.hero();
        let area = w.add(ObjectType::Area, "area", "", w.module(), Vec3::ZERO);
        w.put_in_area(hero, area);
        let camp = w.add(ObjectType::Creature, "camp", "", area, Vec3::new(50.0, 0.0, 0.0));
        crate::game::party::membership::set_follower_state(&mut w, camp, crate::game::party::membership::AVAILABLE);
        let a = w.add(ObjectType::Creature, "a", "", area, Vec3::new(0.0, -20.0, 0.0));
        let b = w.add(ObjectType::Creature, "b", "", area, Vec3::new(0.0, -20.0, 0.0));
        for f in [a, b] {
            crate::game::party::membership::set_follower_state(&mut w, f, ACTIVE);
        }
        assert_eq!(slot_of(&w, a, hero), Some(0));
        assert_eq!(slot_of(&w, b, hero), Some(1));
        assert_eq!(slot_of(&w, camp, hero), None);
    }
    // Case: get follower slot gives a later member its index less one.
    {
        // The party [hero, f0, f1]: f0 and f1 at index 1 and 2, whoever leads.
        let (w, f) = party(2, Vec3::ZERO);
        let hero = w.hero();
        for leader in [hero, f[0], f[1]] {
            assert_eq!(slot_raw(&w, f[0], leader), 0);
            assert_eq!(slot_raw(&w, f[1], leader), 1);
        }
    }
    // Case: get follower slot gives the head the leaders index less one.
    {
        let (w, f) = party(2, Vec3::ZERO);
        let hero = w.hero();
        assert_eq!(slot_raw(&w, hero, f[0]), 0);
        assert_eq!(slot_raw(&w, hero, f[1]), 1);
        assert_eq!(slot_raw(&w, hero, hero), -1);
    }
    // Case: get follower slot gives the head minus two for a leader outside the party.
    {
        // IndexOfActiveMember (0x00631850) of a leader not in +0x234 is -1; 0x00631DB3 takes one off it.
        let (mut w, _) = party(1, Vec3::ZERO);
        let hero = w.hero();
        let area = w.get(hero).unwrap().area;
        let stranger = w.add(ObjectType::Creature, "stranger", "", area, Vec3::ZERO);
        assert_eq!(slot_raw(&w, hero, stranger), -2);
        assert_eq!(slot_of(&w, hero, stranger), None);
    }
    // Case: get follower slot counts every id before a non party follower.
    {
        // The party [hero, f0] (size 2); the list at +0x260 [gone, dog]: the dog at index 1 has 2 - 1 + 1.
        let (mut w, _) = party(1, Vec3::ZERO);
        let hero = w.hero();
        let area = w.get(hero).unwrap().area;
        let gone = w.add(ObjectType::Creature, "gone", "", area, Vec3::ZERO);
        let dog = w.add(ObjectType::Creature, "dog", "", area, Vec3::ZERO);
        for o in [gone, dog] {
            crate::game::party::membership::add_non_party_follower(&mut w, o);
        }
        w.destroy(gone);
        assert_eq!(slot_raw(&w, dog, hero), 2);
        assert_eq!(slot_of(&w, dog, hero), Some(2));
        // The id that names no creature has its own index's slot all the same: the exe asks nothing of the id.
        assert_eq!(slot_of(&w, gone, hero), Some(1));
    }
    // Case: get follower slot gives minus one in neither list.
    {
        let (mut w, _) = party(1, Vec3::ZERO);
        let hero = w.hero();
        let area = w.get(hero).unwrap().area;
        let stranger = w.add(ObjectType::Creature, "stranger", "", area, Vec3::ZERO);
        assert_eq!(slot_raw(&w, stranger, hero), -1);
        assert_eq!(slot_of(&w, stranger, hero), None);
    }
    // Case: get follower slot gives a stranger no slot.
    {
        let (mut w, area) = world();
        let hero = w.hero();
        w.get_mut(hero).unwrap().active = true;
        set_follower_state(&mut w, hero, 1);
        let member = creature(&mut w, area, 0, Vec3::new(2.0, 0.0, 0.0));
        set_follower_state(&mut w, member, 1);
        let stranger = creature(&mut w, area, 0, Vec3::new(5.0, 5.0, 0.0));
        let leader_at = w.get(hero).unwrap().position;
        assert_eq!(slot_of(&w, stranger, hero), None);
        assert_eq!(
            get_follower_would_be_location(&Functions::new(&mut w), stranger, hero, None),
            Some(leader_at)
        );
        assert_eq!(
            slot_of(&w, member, hero),
            Some(0),
            "the member behind the leader takes the first slot"
        );
    }
}

/// When a script asks a follower's would-be location, or the follow plans it, the party shall immediately answer, to
/// within 1e-4 m, the leader's place plus the follower's slot offset of the walking formation (0x00C0D240, x to the
/// right and y ahead), turned by the bearing alone of the leader's movement direction where that is 0.99 long or more,
/// else of its facing, each slot taking its neighbour's offset (0 and 1, 3 and 4, 5 and 6, ...; 2 its own) while the
/// sides are swapped, at the leader's height, and moved to the free ground the walk grid gives for a follower in an
/// area; and none for the leader asked about itself. [GetFollowerWouldBeLocation 0x00632640, WouldBeLocation
/// 0x00760810: 0x007608A1, 0x007608D6; SlotLocation 0x007605B0: 0x007605E2, 0x00760614; SlotOffsetLocation 0x00A38A40]
#[test]
fn a_followers_walking_spot_is_its_slot_about_the_leader() {
    // Case: get follower would be location the leader itself answers none.
    {
        let (mut w, _) = party(1, Vec3::ZERO);
        let hero = w.hero();
        w.get_mut(hero).unwrap().position = Vec3::new(3.0, 4.0, 0.0);
        assert_eq!(would_be_of(&mut w, hero, hero, None), None);
    }
    // Case: would be location turns the slot by the leaders movement direction.
    {
        let (mut w, f) = party(1, Vec3::ZERO);
        let hero = w.hero();
        w.get_mut(hero).unwrap().position = Vec3::new(10.0, 20.0, 1.0);
        w.party_state.motion.insert(
            hero,
            Motion {
                destination: Vec3::new(30.0, 20.0, 0.0),
                direction: Vec2::new(1.0, 0.0),
            },
        );
        let at = would_be_with(&mut w, &crate::game::commands::queue::CommandsGda, f[0], 0, false, None).unwrap();
        // Walking along +x: right is -y.
        let want = slot_offset_location(WALKING[0], Vec3::new(10.0, 20.0, 1.0), Vec3::new(1.0, 0.0, 0.0));
        assert!(near(at, want), "{at:?} {want:?}");
        let (x, y) = WALKING[0];
        assert!(near(at, Vec3::new(10.0 + y, 20.0 - x, 1.0)), "{at:?}");
    }
    // Case: would be location a short direction turns the slot by the orientation.
    {
        let (mut w, f) = party(1, Vec3::ZERO);
        let hero = w.hero();
        w.get_mut(hero).unwrap().orientation = Vec3::new(1.0, 0.0, 0.0);
        w.party_state.motion.insert(
            hero,
            Motion {
                destination: Vec3::new(0.0, 30.0, 0.0),
                direction: Vec2::new(0.0, UNIT - 0.01),
            },
        );
        let at = would_be_with(&mut w, &crate::game::commands::queue::CommandsGda, f[0], 0, false, None).unwrap();
        let (x, y) = WALKING[0];
        assert!(near(at, Vec3::new(y, -x, 0.0)), "{at:?}");
        // A direction of length 0.99 turns it.
        w.party_state.motion.get_mut(&hero).unwrap().direction = Vec2::new(0.0, UNIT);
        let at = would_be_with(&mut w, &crate::game::commands::queue::CommandsGda, f[0], 0, false, None).unwrap();
        let want = slot_offset_location(WALKING[0], Vec3::ZERO, Vec3::new(0.0, UNIT, 0.0));
        assert!(near(at, want), "{at:?}");
    }
    // Case: would be turns the slot by a short directions bearing alone.
    {
        let (mut w, _) = party(1, Vec3::ZERO);
        let hero = w.hero();
        w.party_state.motion.insert(
            hero,
            Motion {
                destination: Vec3::new(0.0, 20.0, 0.0),
                direction: Vec2::new(0.0, 0.995),
            },
        );
        let spot = would_be(&w, hero, 0, false, None).unwrap();
        assert!(near(spot, Vec3::new(WALKING[0].0, WALKING[0].1, 0.0)), "{spot:?}");
    }
    // Case: would be location the free ground is for a follower in an area.
    {
        let (mut w, f) = party(1, Vec3::ZERO);
        let free = Vec3::new(7.0, -2.0, 0.0);
        let ground = |_: Vec3, _: Vec3| Some(free);
        let grid = crate::game::commands::queue::CommandsGda;
        assert_eq!(would_be_with(&mut w, &grid, f[0], 0, false, Some(&ground)), Some(free));
        w.put_in_area(f[0], crate::scripting::value::OBJECT_INVALID);
        let at = would_be_with(&mut w, &grid, f[0], 0, false, Some(&ground)).unwrap();
        assert!(near(at, Vec3::new(WALKING[0].0, WALKING[0].1, 0.0)), "{at:?}");
    }
    // Case: get follower would be location takes the follower slot about the leader.
    {
        let (mut w, f) = party(2, Vec3::ZERO);
        let hero = w.hero();
        // The hero heads the party: f[0] slot 0, f[1] slot 1.
        assert_eq!(
            would_be_of(&mut w, f[0], hero, None),
            would_be(&w, hero, 0, false, None)
        );
        assert_eq!(
            would_be_of(&mut w, f[1], hero, None),
            would_be(&w, hero, 1, false, None)
        );
        let spot = would_be_of(&mut w, f[0], hero, None).unwrap();
        assert!(near(spot, Vec3::new(WALKING[0].0, WALKING[0].1, 0.0)), "{spot:?}");
        // The head member (the hero) about f[1], index 2 in the party: it takes f[1]'s slot, 2 - 1.
        assert_eq!(
            would_be_of(&mut w, hero, f[1], None),
            would_be(&w, f[1], 1, false, None)
        );
    }
    // Case: get follower would be location uses the walking formation.
    {
        let slot = (0..SLOTS)
            .find(|&s| WALKING[s] != ARRIVAL[s])
            .expect("the two tables differ");
        let (mut w, f) = party(slot + 1, Vec3::ZERO);
        let hero = w.hero();
        let spot = would_be_of(&mut w, f[slot], hero, None).unwrap();
        assert!(near(spot, would_be(&w, hero, slot, false, None).unwrap()), "{spot:?}");
        assert!(!near(spot, would_be(&w, hero, slot, true, None).unwrap()), "{spot:?}");
    }
    // Case: get follower would be location a non party follower follows the party.
    {
        let (mut w, _) = party(2, Vec3::ZERO);
        let hero = w.hero();
        let area = w.get(hero).unwrap().area;
        let dog = w.add(ObjectType::Creature, "dog", "", area, Vec3::ZERO);
        assert!(crate::game::party::membership::add_non_party_follower(&mut w, dog));
        // The party is the hero and two: the dog's slot is 3 - 1 + 0.
        assert_eq!(would_be_of(&mut w, dog, hero, None), would_be(&w, hero, 2, false, None));
    }
    // Case: get follower would be location answers the free ground spot.
    {
        let (mut w, f) = party(1, Vec3::ZERO);
        let hero = w.hero();
        let free = Vec3::new(7.0, -2.0, 0.0);
        let ground = |_: Vec3, _: Vec3| Some(free);
        assert_eq!(would_be_of(&mut w, f[0], hero, Some(&ground)), Some(free));
    }
    // Case: the formation turns with the leader and swaps sides.
    {
        let (mut w, _) = party(1, Vec3::ZERO);
        let hero = w.hero();
        // Standing, facing +y (0): slot 0 behind and to the left.
        let at = would_be(&w, hero, 0, false, None).unwrap();
        assert!(near(at, Vec3::new(-1.5, -1.0, 0.0)), "{at:?}");
        // Facing 90 (toward -x): ahead is -x, its right +y.
        w.get_mut(hero).unwrap().set_facing(90.0);
        let at = would_be(&w, hero, 2, false, None).unwrap();
        assert!(near(at, Vec3::new(2.5, 0.0, 0.0)), "{at:?}");
        // Moving along +x, whatever its facing: the way turns it.
        w.party_state.motion.insert(
            hero,
            Motion {
                destination: Vec3::new(10.0, 0.0, 0.0),
                direction: Vec2::new(1.0, 0.0),
            },
        );
        let at = would_be(&w, hero, 0, false, None).unwrap();
        assert!(near(at, Vec3::new(-1.0, 1.5, 0.0)), "{at:?}");
        // The sides swapped: slot 0 takes slot 1's offset; the arrival table its own.
        w.party_state.follow.since_flip = 1.0;
        flip_sides(&mut w);
        assert!(w.party_state.follow.swapped);
        let at = would_be(&w, hero, 0, false, None).unwrap();
        assert!(near(at, Vec3::new(-1.0, -1.5, 0.0)), "{at:?}");
        let at = would_be(&w, hero, 3, true, None).unwrap();
        assert!(near(at, Vec3::new(-1.0, -2.0, 0.0)), "{at:?}");
        // At most once in 0.26 s.
        flip_sides(&mut w);
        assert!(w.party_state.follow.swapped);
    }
    // Case: slot location swaps each slot with its neighbour while the sides are swapped.
    {
        let swapped = [1, 0, 2, 4, 3, 6, 5, 8, 7, 10, 9];
        for arrival in [false, true] {
            let table = if arrival { ARRIVAL } else { WALKING };
            for (slot, &other) in swapped.iter().enumerate() {
                assert_eq!(slot_offset(slot, arrival, true), table[other], "slot {slot}");
                assert_eq!(slot_offset(slot, arrival, false), table[slot], "slot {slot}");
            }
        }
    }
    // Case: slot location reads the walking table for a walk and the arrival table for an arrival.
    {
        for slot in 0..SLOTS {
            assert_eq!(slot_offset(slot, false, false), WALKING[slot], "slot {slot}");
            assert_eq!(slot_offset(slot, true, false), ARRIVAL[slot], "slot {slot}");
        }
    }
    // Case: slot location turns by the bearing alone and keeps the leaders z.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        party_byte(&mut w, f[0]);
        w.get_mut(hero).unwrap().position = Vec3::new(2.0, 3.0, 4.0);
        // Ahead +x, tilted up and longer than a unit: its right is -y.
        w.get_mut(hero).unwrap().orientation = Vec3::new(3.0, 0.0, 2.0);
        let fns = Functions::new(&mut w);
        let (x, y) = ARRIVAL[0];
        let spot = place_in_party_formation(&fns, f[0], hero).unwrap();
        assert!(near(spot, Vec3::new(2.0 + y, 3.0 - x, 4.0)), "{spot:?}");
    }
    // Case: slot location a walking slot asks no walk test nor safe place.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        let grid = SlotGrid::new(
            None,
            false,
            crate::world::placement::SafeSearch::Found(Vec3::new(9.0, 9.0, 0.0)),
        );
        follow_with(&mut w, &grid);
        let (kind, at, _) = goal(&w, f[0]).expect("a move to its slot");
        assert_eq!(kind, MOVE_TO_LOCATION);
        assert!(near(at, would_be(&w, hero, 0, false, None).unwrap()), "{at:?}");
        assert_eq!(grid.asked.get(), None);
    }
    // Case: slot offset location along y adds the offset as it stands.
    {
        let at = Vec3::new(10.0, 20.0, 3.0);
        let spot = slot_offset_location((1.5, -1.0), at, Vec3::new(0.0, 1.0, 0.0));
        assert!(near(spot, Vec3::new(11.5, 19.0, 3.0)), "{spot:?}");
    }
    // Case: slot offset location turns the offset by the bearing.
    {
        let at = Vec3::new(10.0, 20.0, 0.0);
        let (x, y) = (1.5, -1.0);
        let east = slot_offset_location((x, y), at, Vec3::new(1.0, 0.0, 0.0));
        assert!(near(east, Vec3::new(10.0 + y, 20.0 - x, 0.0)), "{east:?}");
        let south = slot_offset_location((x, y), at, Vec3::new(0.0, -1.0, 0.0));
        assert!(near(south, Vec3::new(10.0 - x, 20.0 - y, 0.0)), "{south:?}");
    }
    // Case: slot offset location takes the bearing alone.
    {
        let at = Vec3::new(10.0, 20.0, 0.0);
        let unit = slot_offset_location((1.5, -1.0), at, Vec3::new(1.0, 0.0, 0.0));
        for dir in [
            Vec3::new(5.0, 0.0, 0.0),
            Vec3::new(0.2, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 3.0),
        ] {
            let spot = slot_offset_location((1.5, -1.0), at, dir);
            assert!(near(spot, unit), "{dir:?}: {spot:?}");
        }
    }
    // Case: slot offset location keeps the offsets length.
    {
        let at = Vec3::new(10.0, 20.0, 0.0);
        let (x, y) = (3.0, -4.0);
        for dir in [
            Vec3::new(1.0, 1.0, 0.0),
            Vec3::new(-2.0, 0.5, 0.0),
            Vec3::new(0.3, -0.7, 0.0),
        ] {
            let spot = slot_offset_location((x, y), at, dir);
            let d = (spot.x - at.x).hypot(spot.y - at.y);
            assert!((d - 5.0).abs() < 1e-4, "{dir:?}: {d}");
        }
    }
    // Case: slot offset location keeps the points z.
    {
        let at = Vec3::new(10.0, 20.0, 7.0);
        let spot = slot_offset_location((1.5, -1.0), at, Vec3::new(0.0, 1.0, 5.0));
        assert_eq!(spot.z, 7.0);
    }
}

/// If a follower's slot is past the formation (past 10, or none), then the party shall immediately answer for its spot
/// the place GetSafeLocation finds about the leader's place from radius 0 out to 4 m, found or stopped, and the
/// leader's own place where it finds none. [WouldBeLocation 0x00760810: 0x00760819, 0x00760826, 0x0076092B; 0x00ADEF1C]
#[test]
fn a_slot_past_the_formation_is_a_safe_place_about_the_leader() {
    // Case: would be location a slot past the table is a safe place within 4 m of the leader.
    {
        let (mut w, f) = party(1, Vec3::ZERO);
        let hero = w.hero();
        w.get_mut(hero).unwrap().position = Vec3::new(2.0, 5.0, 0.0);
        let safe = Vec3::new(3.0, 6.0, 0.0);
        for slot in [SLOTS as i32, -1] {
            let grid = SlotGrid::new(None, true, crate::world::placement::SafeSearch::Found(safe));
            assert_eq!(would_be_with(&mut w, &grid, f[0], slot, false, None), Some(safe));
            assert_eq!(
                grid.asked.get(),
                Some((Vec3::new(2.0, 5.0, 0.0), 0.0, PAST_SLOTS_SAFE_REACH))
            );
        }
        let stopped = SlotGrid::new(None, true, crate::world::placement::SafeSearch::Stopped(safe));
        assert_eq!(
            would_be_with(&mut w, &stopped, f[0], SLOTS as i32, true, None),
            Some(safe)
        );
        // Slot 10 is still the table's.
        let grid = SlotGrid::new(None, true, crate::world::placement::SafeSearch::Found(safe));
        let at = would_be_with(&mut w, &grid, f[0], SLOTS as i32 - 1, false, None).unwrap();
        assert_ne!(at, safe);
        assert_eq!(grid.asked.get(), None);
    }
    // Case: would be location a search that writes nothing leaves the leaders place.
    {
        let (mut w, f) = party(1, Vec3::ZERO);
        let hero = w.hero();
        w.get_mut(hero).unwrap().position = Vec3::new(2.0, 5.0, 1.0);
        let nothing = SlotGrid::new(None, true, crate::world::placement::SafeSearch::Nothing);
        assert_eq!(
            would_be_with(&mut w, &nothing, f[0], SLOTS as i32, false, None),
            Some(Vec3::new(2.0, 5.0, 1.0))
        );
        assert_eq!(
            would_be_with(
                &mut w,
                &crate::game::commands::queue::CommandsGda,
                f[0],
                -1,
                false,
                None
            ),
            Some(Vec3::new(2.0, 5.0, 1.0))
        );
    }
    // Case: get follower would be location a stranger is placed safely about the leader.
    {
        let (mut w, _) = party(1, Vec3::ZERO);
        let hero = w.hero();
        w.get_mut(hero).unwrap().position = Vec3::new(2.0, 5.0, 0.0);
        let area = w.get(hero).unwrap().area;
        let stranger = w.add(ObjectType::Creature, "s", "", area, Vec3::ZERO);
        assert_eq!(
            would_be_of(&mut w, stranger, hero, None),
            Some(Vec3::new(2.0, 5.0, 0.0))
        );
        let safe = Vec3::new(4.0, 6.0, 0.0);
        let grid = SlotGrid::new(None, true, crate::world::placement::SafeSearch::Found(safe));
        let mut f = Functions::new(&mut w);
        f.data = Some(&grid);
        assert_eq!(get_follower_would_be_location(&f, stranger, hero, None), Some(safe));
        assert_eq!(
            grid.asked.get(),
            Some((Vec3::new(2.0, 5.0, 0.0), 0.0, PAST_SLOTS_SAFE_REACH))
        );
    }
}

/// When the party places a member on its arrival slot (a jump to the controlled creature, a script's SetPosition or
/// JumpToLocation onto it, the far-behind jump), the party shall immediately give, to within 1e-4 m, the controlled
/// creature's place plus the member's slot offset of the arrival formation (0x00C0D2F0), turned by the bearing of the
/// controlled creature's orientation vector (the far-behind jump: of its movement direction or facing), on the party's
/// sides, at its height; for a member in an area moved to the free ground back toward it and, with no straight walk
/// from there to its place, to the place GetSafeLocation finds about it from both personal spaces out to 5 m (found or
/// stopped; kept where it finds none); none for a creature whose party byte is clear or the controlled creature; and a
/// spot asked by SetPosition or JumpToLocation 0.1 m or more (0.01 squared) from the controlled creature on the ground
/// is kept as asked. [PlaceInPartyFormation 0x006AA440, SlotLocation 0x007605B0: 0x00760699, 0x007606BC, 0x00760703,
/// 0x00760766, 0x007607CD; SETPOSITION 0x006555F9, JumpToLocation 0x007A426A]
#[test]
fn an_arrival_spot_is_the_arrival_slot_about_the_controlled_creature() {
    // Case: would be location an arrival slot takes the arrival formation and its reach.
    {
        let (mut w, f) = party(1, Vec3::ZERO);
        let straight = SlotGrid::new(None, true, crate::world::placement::SafeSearch::Nothing);
        let at = would_be_with(&mut w, &straight, f[0], 0, true, None).unwrap();
        assert!(near(at, Vec3::new(ARRIVAL[0].0, ARRIVAL[0].1, 0.0)), "{at:?}");
        // The arrival slot is tested for a straight walk to the leader's place; the walking slot is not.
        assert_eq!(straight.walked.get().map(|(_, to)| to), Some(Vec3::ZERO));
        straight.walked.set(None);
        let _ = would_be_with(&mut w, &straight, f[0], 0, false, None);
        assert_eq!(straight.walked.get(), None);
        let safe = Vec3::new(0.0, 3.0, 0.0);
        let blocked = SlotGrid::new(None, false, crate::world::placement::SafeSearch::Found(safe));
        assert_eq!(would_be_with(&mut w, &blocked, f[0], 0, true, None), Some(safe));
        // A follower in no area: neither the walk test nor the safe place.
        w.put_in_area(f[0], crate::scripting::value::OBJECT_INVALID);
        let at = would_be_with(&mut w, &blocked, f[0], 0, true, None).unwrap();
        assert!(near(at, Vec3::new(ARRIVAL[0].0, ARRIVAL[0].1, 0.0)), "{at:?}");
    }
    // Case: place in party formation answers none for a creature whose party byte is clear.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        let fns = Functions::new(&mut w);
        assert_eq!(place_in_party_formation(&fns, f[0], hero), None);
    }
    // Case: place in party formation answers none for the controlled creature.
    {
        let (mut w, _) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        party_byte(&mut w, hero);
        let fns = Functions::new(&mut w);
        assert_eq!(place_in_party_formation(&fns, hero, hero), None);
    }
    // Case: place in party formation puts each member on its arrival slot about the controlled creature.
    {
        let (mut w, f) = party(2, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        w.get_mut(hero).unwrap().position = Vec3::new(10.0, 20.0, 0.0);
        party_byte(&mut w, f[0]);
        party_byte(&mut w, f[1]);
        let fns = Functions::new(&mut w);
        let (x0, y0) = ARRIVAL[0];
        let (x1, y1) = ARRIVAL[1];
        assert!(near(
            place_in_party_formation(&fns, f[0], hero).unwrap(),
            Vec3::new(10.0 + x0, 20.0 + y0, 0.0)
        ));
        assert!(near(
            place_in_party_formation(&fns, f[1], hero).unwrap(),
            Vec3::new(10.0 + x1, 20.0 + y1, 0.0)
        ));
    }
    // Case: place in party formation turns the slot by the orientation vector not the walk.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        party_byte(&mut w, f[0]);
        // Facing +x: right is -y, so slot 0 (x -1 to the right, y -0.5 ahead) is at (-0.5, 1).
        w.get_mut(hero).unwrap().orientation = Vec3::new(1.0, 0.0, 0.0);
        w.party_state.motion.insert(
            hero,
            Motion {
                destination: Vec3::new(0.0, 30.0, 0.0),
                direction: Vec2::new(0.0, 1.0),
            },
        );
        let fns = Functions::new(&mut w);
        let (x, y) = ARRIVAL[0];
        assert!(near(
            place_in_party_formation(&fns, f[0], hero).unwrap(),
            Vec3::new(y, -x, 0.0)
        ));
    }
    // Case: place in party formation takes the neighbours side while the sides are swapped.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        party_byte(&mut w, f[0]);
        w.party_state.follow.swapped = true;
        let fns = Functions::new(&mut w);
        let (x, y) = ARRIVAL[1];
        assert!(near(
            place_in_party_formation(&fns, f[0], hero).unwrap(),
            Vec3::new(x, y, 0.0)
        ));
    }
    // Case: place in party formation keeps the controlled creatures z.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        w.get_mut(hero).unwrap().position = Vec3::new(0.0, 0.0, 3.0);
        party_byte(&mut w, f[0]);
        let fns = Functions::new(&mut w);
        assert_eq!(place_in_party_formation(&fns, f[0], hero).unwrap().z, 3.0);
    }
    // Case: place in party formation puts a non party follower after the party.
    {
        let (mut w, _) = party(2, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        let area = w.get(hero).unwrap().area;
        let dog = w.add(ObjectType::Creature, "dog", "", area, Vec3::new(5.0, 5.0, 0.0));
        crate::game::party::membership::add_non_party_follower(&mut w, dog);
        party_byte(&mut w, dog);
        let fns = Functions::new(&mut w);
        let (x, y) = ARRIVAL[2];
        assert!(near(
            place_in_party_formation(&fns, dog, hero).unwrap(),
            Vec3::new(x, y, 0.0)
        ));
    }
    // Case: place in party formation moves a blocked place to free ground.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        party_byte(&mut w, f[0]);
        let grid = SlotGrid::new(
            Some(Vec3::new(-0.5, -0.25, 0.0)),
            true,
            crate::world::placement::SafeSearch::Nothing,
        );
        let mut fns = Functions::new(&mut w);
        fns.data = Some(&grid);
        assert_eq!(
            place_in_party_formation(&fns, f[0], hero),
            Some(Vec3::new(-0.5, -0.25, 0.0))
        );
        assert_eq!(grid.asked.get(), None);
    }
    // Case: place in party formation takes a safe place about the leader with no straight walk.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        w.get_mut(hero).unwrap().position = Vec3::new(4.0, 4.0, 0.0);
        party_byte(&mut w, f[0]);
        let spaces = 2.0 * crate::game::combat::attack::reach::APPEARANCE_RADIUS;
        let found = Vec3::new(6.0, 4.0, 0.0);
        for (safe, want) in [
            (crate::world::placement::SafeSearch::Found(found), found),
            (crate::world::placement::SafeSearch::Stopped(found), found),
            (
                crate::world::placement::SafeSearch::Nothing,
                Vec3::new(4.0 + ARRIVAL[0].0, 4.0 + ARRIVAL[0].1, 0.0),
            ),
        ] {
            let grid = SlotGrid::new(None, false, safe);
            let mut fns = Functions::new(&mut w);
            fns.data = Some(&grid);
            assert!(
                near(place_in_party_formation(&fns, f[0], hero).unwrap(), want),
                "{safe:?}"
            );
            let (at, min, max) = grid.asked.get().unwrap();
            assert_eq!(at, Vec3::new(4.0, 4.0, 0.0));
            assert!((min - spaces).abs() < 1e-6, "{min}");
            assert_eq!(max, ARRIVAL_SAFE_REACH);
        }
    }
    // Case: place in party formation asks no grid for a creature in no area.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        party_byte(&mut w, f[0]);
        w.put_in_area(f[0], crate::scripting::value::OBJECT_INVALID);
        let elsewhere = crate::world::placement::SafeSearch::Found(Vec3::new(7.0, 7.0, 0.0));
        let grid = SlotGrid::new(Some(Vec3::new(9.0, 9.0, 0.0)), false, elsewhere);
        let mut fns = Functions::new(&mut w);
        fns.data = Some(&grid);
        let (x, y) = ARRIVAL[0];
        assert!(near(
            place_in_party_formation(&fns, f[0], hero).unwrap(),
            Vec3::new(x, y, 0.0)
        ));
        assert_eq!(grid.asked.get(), None);
    }
    // Case: place near controlled in formation replaces only a spot on the controlled creature.
    {
        let (mut w, f) = party(2, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        party_byte(&mut w, f[0]);
        party_byte(&mut w, hero);
        let fns = Functions::new(&mut w);
        let on = Vec3::new(0.05, 0.0, 7.0);
        let (x, y) = ARRIVAL[0];
        assert!(near(
            place_near_controlled_in_formation(&fns, f[0], on),
            Vec3::new(x, y, 0.0)
        ));
        let off = Vec3::new(0.1, 0.0, 0.0);
        assert_eq!(place_near_controlled_in_formation(&fns, f[0], off), off);
        assert_eq!(
            place_near_controlled_in_formation(&fns, f[1], on),
            on,
            "party byte clear"
        );
        assert_eq!(
            place_near_controlled_in_formation(&fns, hero, on),
            on,
            "the controlled creature"
        );
    }
    // Case: slot location an arrival slot with a straight walk keeps its spot.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        w.get_mut(hero).unwrap().position = Vec3::new(4.0, 4.0, 0.0);
        party_byte(&mut w, f[0]);
        let grid = SlotGrid::new(
            None,
            true,
            crate::world::placement::SafeSearch::Found(Vec3::new(9.0, 9.0, 0.0)),
        );
        let mut fns = Functions::new(&mut w);
        fns.data = Some(&grid);
        let (x, y) = ARRIVAL[0];
        let spot = place_in_party_formation(&fns, f[0], hero).unwrap();
        assert!(near(spot, Vec3::new(4.0 + x, 4.0 + y, 0.0)), "{spot:?}");
        assert_eq!(grid.asked.get(), None);
    }
    // Case: slot location the far behind jump takes a safe place about the leader with no straight walk.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -80.0, 0.0));
        let hero = w.hero();
        w.get_mut(hero).unwrap().position = Vec3::new(4.0, 4.0, 0.0);
        w.get_mut(hero).unwrap().creature.perception.forget_all();
        let safe = Vec3::new(6.0, 4.0, 0.0);
        let grid = SlotGrid::new(None, false, crate::world::placement::SafeSearch::Found(safe));
        follow_with(&mut w, &grid);
        let c = w.get(f[0]).unwrap().commands.front().expect("a jump");
        assert_eq!(c.kind, JUMP_TO_LOCATION);
        assert!(near(c.location.unwrap().position, safe));
        let (at, min, max) = grid.asked.get().unwrap();
        assert_eq!(at, Vec3::new(4.0, 4.0, 0.0));
        assert!(
            (min - 2.0 * crate::game::combat::attack::reach::APPEARANCE_RADIUS).abs() < 1e-6,
            "{min}"
        );
        assert_eq!(max, ARRIVAL_SAFE_REACH);
    }
    // Case: slot location the far behind jump keeps its slot with a straight walk.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -80.0, 0.0));
        let hero = w.hero();
        w.get_mut(hero).unwrap().creature.perception.forget_all();
        let grid = SlotGrid::new(
            None,
            true,
            crate::world::placement::SafeSearch::Found(Vec3::new(9.0, 9.0, 0.0)),
        );
        follow_with(&mut w, &grid);
        let c = w.get(f[0]).unwrap().commands.front().expect("a jump");
        assert_eq!(c.kind, JUMP_TO_LOCATION);
        assert!(near(
            c.location.unwrap().position,
            would_be(&w, hero, 0, true, None).unwrap()
        ));
        assert_eq!(grid.asked.get(), None);
    }
    // Case: slot location the walk test runs from the freed spot to the leaders place.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        w.get_mut(hero).unwrap().position = Vec3::new(4.0, 4.0, 0.0);
        party_byte(&mut w, f[0]);
        let free = Vec3::new(3.5, 3.75, 0.0);
        let grid = SlotGrid::new(Some(free), true, crate::world::placement::SafeSearch::Nothing);
        let mut fns = Functions::new(&mut w);
        fns.data = Some(&grid);
        assert_eq!(place_in_party_formation(&fns, f[0], hero), Some(free));
        assert_eq!(grid.walked.get(), Some((free, Vec3::new(4.0, 4.0, 0.0))));
    }
    // Case: slot location the far behind jump of a follower in no area asks no grid.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -80.0, 0.0));
        let hero = w.hero();
        w.get_mut(hero).unwrap().creature.perception.forget_all();
        w.put_in_area(f[0], crate::scripting::value::OBJECT_INVALID);
        let grid = SlotGrid::new(
            None,
            false,
            crate::world::placement::SafeSearch::Found(Vec3::new(9.0, 9.0, 0.0)),
        );
        follow_with(&mut w, &grid);
        let c = w.get(f[0]).unwrap().commands.front().expect("a jump");
        assert_eq!(c.kind, JUMP_TO_LOCATION);
        let (x, y) = ARRIVAL[0];
        assert!(near(c.location.unwrap().position, Vec3::new(x, y, 0.0)));
        assert_eq!(grid.walked.get(), None);
        assert_eq!(grid.asked.get(), None);
    }
}

/// When a creature is given a jump to an object, the commands shall immediately land it, to within 1e-3 m, by the
/// target's type: a party member (party byte set) sent to the controlled creature on its arrival slot, keeping its own
/// orientation; any other mover sent to a creature a random way (one draw of RandomSymmetric(360) degrees, +x turned
/// about z) at both personal spaces from it, facing it; on a placeable at its use point nearest it, facing it; on a
/// waypoint at its place with its orientation, nothing drawn; on any other object its personal space along the object's
/// orientation, facing it. [JumpToObject 0x007A3C80: 0x007A3D57, 0x007A3D8E, 0x007A3DA6, 0x007A3E00, 0x007A3E2D]
#[test]
fn a_jump_to_an_object_lands_by_the_objects_type() {
    // Case: a jump to the leader without the party byte lands at both personal spaces.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        let mut fns = Functions::new(&mut w);
        let (spot, _) = jump_spot(&mut fns, f[0], hero).unwrap();
        let want = per_space(&fns, hero) + per_space(&fns, f[0]);
        assert!((spot.x.hypot(spot.y) - want).abs() < 1e-3, "{spot:?}");
    }
    // Case: a jump to the leader lands on the followers arrival slot.
    {
        let (mut w, f) = party(2, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        party_byte(&mut w, f[0]);
        party_byte(&mut w, f[1]);
        let mut fns = Functions::new(&mut w);
        // Facing 0, standing: slot 0 is behind and to the left, slot 1 to the right (the arrival table).
        let (spot, facing) = jump_spot(&mut fns, f[0], hero).unwrap();
        assert!(near(spot, Vec3::new(-1.0, -0.5, 0.0)));
        assert_eq!(facing, None, "the mover keeps its own orientation");
        let (spot, facing) = jump_spot(&mut fns, f[1], hero).unwrap();
        assert!(near(spot, Vec3::new(1.0, -0.5, 0.0)));
        assert_eq!(facing, None);
        // The controlled creature sent to a member is no formation jump: both personal spaces from the member.
        let (spot, _) = jump_spot(&mut fns, hero, f[0]).unwrap();
        let away = (spot.x - 0.0).hypot(spot.y + 20.0);
        let want = per_space(&fns, hero) + per_space(&fns, f[0]);
        assert!((away - want).abs() < 1e-3, "{away} vs {want}");
    }
    // Case: a jump to a creature lands a random way at both personal spaces facing it.
    {
        let (mut w, f) = party(1, Vec3::ZERO);
        let area = w.get(f[0]).unwrap().area;
        let at = Vec3::new(3.0, 4.0, 1.0);
        let target = w.add(ObjectType::Creature, "t", "", area, at);
        let mut stream = w.random;
        let degrees = stream.symmetric(360);
        let mut fns = Functions::new(&mut w);
        let away = per_space(&fns, target) + per_space(&fns, f[0]);
        let (spot, facing) = jump_spot(&mut fns, f[0], target).unwrap();
        let radians = (f64::from(degrees) * crate::math::angle::RADIANS_PER_DEGREE) as f32;
        let way = Vec3::X.rotate_about_axis(Vec3::Z, radians);
        assert!(near(spot, way * away + at), "{spot:?}");
        assert_eq!(spot.z, at.z, "the way has no height");
        assert!(near(facing.unwrap(), (at - spot).normalized()));
        assert_eq!(fns.world.random, stream, "one draw of the symmetric stream");
        // The turn's start is unit x: with the angle 0 the way is +x.
        assert_eq!(Vec3::X.rotate_about_axis(Vec3::Z, 0.0), Vec3::X);
    }
    // Case: a jump to a placeable lands on its use point facing it.
    {
        let (mut w, f) = party(1, Vec3::ZERO);
        let area = w.get(f[0]).unwrap().area;
        let p = w.add(ObjectType::Placeable, "p", "", area, Vec3::new(2.0, 0.0, 0.0));
        w.get_mut(p).unwrap().creature.use_points = vec![Vec3::new(2.0, 2.0, 0.0), Vec3::new(9.0, 0.0, 0.0)];
        let mut fns = Functions::new(&mut w);
        assert_eq!(
            jump_spot(&mut fns, f[0], p),
            Some((Vec3::new(2.0, 2.0, 0.0), Some(Vec3::new(0.0, -1.0, 0.0))))
        );
    }
    // Case: a jump to a waypoint lands on it with its orientation.
    {
        let (mut w, f) = party(1, Vec3::ZERO);
        let area = w.get(f[0]).unwrap().area;
        let at = Vec3::new(-4.0, 6.0, 0.5);
        let wp = w.add(ObjectType::Waypoint, "wp", "", area, at);
        let turned = Vec3::new(0.6, -0.8, 0.0);
        w.get_mut(wp).unwrap().orientation = turned;
        let stream = w.random;
        let mut fns = Functions::new(&mut w);
        assert_eq!(jump_spot(&mut fns, f[0], wp), Some((at, Some(turned))));
        assert_eq!(fns.world.random, stream);
    }
    // Case: a jump to another object lands a personal space along its orientation facing it.
    {
        let (mut w, f) = party(1, Vec3::ZERO);
        let area = w.get(f[0]).unwrap().area;
        let at = Vec3::new(1.0, 1.0, 0.0);
        let item = w.add(ObjectType::Item, "i", "", area, at);
        w.get_mut(item).unwrap().orientation = Vec3::Y;
        let mut fns = Functions::new(&mut w);
        let space = per_space(&fns, f[0]);
        let (spot, facing) = jump_spot(&mut fns, f[0], item).unwrap();
        assert!(near(spot, Vec3::new(1.0, 1.0 + space, 0.0)), "{spot:?}");
        assert!(near(facing.unwrap(), Vec3::new(0.0, -1.0, 0.0)));
    }
}

/// When the plan sends a follower the leader perceives, the party shall immediately give it a catch-up, the speed the
/// host adds to its run, of (d - 2) / 2.5 m/s to within 1e-5, d its distance from the leader in 3-D, where it is out of
/// combat (no combat data counting as out), more than 2 m away and off the screen, its catch-up before kept otherwise
/// and the leader's untouched, a follower whose move is done included; and at the start of each plan of a living
/// controlled creature, whatever the mode, and at each SetSelection, it shall zero the catch-up of every creature in
/// the active party and the non-party list, and never another creature's. [SetCatchUp 0x00760460, ResetCatchUp
/// 0x00760C60, PartyFollow::Update 0x00760E2E, 0x00761031; SetSelection 0x00636B91]
#[test]
fn a_follower_sent_off_the_screen_catches_up() {
    // Case: set catch up gives a far follower off the screen distance less 2 over 2 5.
    {
        let (mut w, f) = party(1, Vec3::new(5.0, -7.0, 0.0));
        let hero = w.hero();
        w.get_mut(hero).unwrap().position = Vec3::new(5.0, 5.0, 0.0);
        w.party_state.catch_up.insert(f[0], 9.0);
        set_catch_up(&mut w, hero, f[0]);
        let want = (12.0 - CATCH_UP_FROM) / CATCH_UP_PER;
        assert_eq!(w.party_state.catch_up.get(&f[0]), Some(&want));
        assert_eq!(want, 4.0);
    }
    // Case: set catch up takes a follower without combat data as out of combat.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -7.0, 0.0));
        let hero = w.hero();
        assert!(w.get(f[0]).unwrap().creature.combat.state().is_out());
        set_catch_up(&mut w, hero, f[0]);
        assert_eq!(w.party_state.catch_up.get(&f[0]), Some(&2.0));
    }
    // Case: set catch up measures the distance in 3d.
    {
        let (mut w, f) = party(1, Vec3::new(3.0, 0.0, 4.0));
        let hero = w.hero();
        set_catch_up(&mut w, hero, f[0]);
        assert!((w.party_state.catch_up[&f[0]] - (5.0 - 2.0) / 2.5).abs() < 1e-5);
        // Only the height apart: 3 m up is still more than 2 m.
        let (mut w, f) = party(1, Vec3::new(0.0, 0.0, 3.0));
        let hero = w.hero();
        set_catch_up(&mut w, hero, f[0]);
        assert!((w.party_state.catch_up[&f[0]] - (3.0 - 2.0) / 2.5).abs() < 1e-5);
    }
    // Case: set catch up gives a follower in combat none.
    {
        for state in [1, 2, -1] {
            let (mut w, f) = party(1, Vec3::new(0.0, -12.0, 0.0));
            let hero = w.hero();
            w.get_mut(f[0])
                .unwrap()
                .creature
                .combat
                .set_state(crate::game::combat::combat_data::CombatState::from_script(state));
            set_catch_up(&mut w, hero, f[0]);
            assert!(w.party_state.catch_up.is_empty(), "combat state {state}");
        }
    }
    // Case: set catch up gives a follower within 2 m none.
    {
        for at in [
            Vec3::new(0.0, -CATCH_UP_FROM, 0.0),
            Vec3::new(0.0, 0.0, CATCH_UP_FROM),
            Vec3::new(0.0, -1.9, 0.0),
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(f32::NAN, 0.0, 0.0),
        ] {
            let (mut w, f) = party(1, at);
            let hero = w.hero();
            set_catch_up(&mut w, hero, f[0]);
            assert!(w.party_state.catch_up.is_empty(), "{at:?}");
        }
        let (mut w, f) = party(1, Vec3::new(0.0, -2.5, 0.0));
        let hero = w.hero();
        set_catch_up(&mut w, hero, f[0]);
        assert!((w.party_state.catch_up[&f[0]] - 0.5 / 2.5).abs() < 1e-5);
    }
    // Case: set catch up asks whether the follower is on the screen.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -12.0, 0.0));
        let hero = w.hero();
        w.party_state.on_screen.insert(f[0]);
        set_catch_up(&mut w, hero, f[0]);
        assert!(w.party_state.catch_up.is_empty(), "the follower on the screen");
        let (mut w, f) = party(1, Vec3::new(0.0, -12.0, 0.0));
        let hero = w.hero();
        w.party_state.on_screen.insert(hero);
        set_catch_up(&mut w, hero, f[0]);
        assert!(
            (w.party_state.catch_up[&f[0]] - 4.0).abs() < 1e-5,
            "only the leader on the screen"
        );
    }
    // Case: set catch up leaves an earlier catch up where it gives none.
    {
        let (mut w, f) = party(3, Vec3::new(0.0, -12.0, 0.0));
        let hero = w.hero();
        w.party_state.on_screen.insert(f[0]);
        w.get_mut(f[1]).unwrap().position = Vec3::new(0.0, -1.0, 0.0);
        w.get_mut(f[2])
            .unwrap()
            .creature
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::InCombat);
        for &o in &f {
            w.party_state.catch_up.insert(o, 7.0);
            set_catch_up(&mut w, hero, o);
            assert_eq!(w.party_state.catch_up[&o], 7.0);
        }
    }
    // Case: set catch up writes only the followers catch up.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -12.0, 0.0));
        let hero = w.hero();
        w.get_mut(hero)
            .unwrap()
            .creature
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::InCombat);
        w.party_state.catch_up.insert(hero, 3.0);
        set_catch_up(&mut w, hero, f[0]);
        assert_eq!(w.party_state.catch_up[&hero], 3.0);
        assert!((w.party_state.catch_up[&f[0]] - 4.0).abs() < 1e-5);
        assert_eq!(w.party_state.catch_up.len(), 2);
    }
    // Case: reset catch up zeroes the active partys.
    {
        let (mut w, f) = party(2, Vec3::new(0.0, -12.0, 0.0));
        let members = members(&w);
        assert!(f.iter().all(|o| members.contains(o)));
        for &o in &members {
            w.party_state.catch_up.insert(o, 3.0);
        }
        reset_catch_up(&mut w);
        for o in members {
            assert!(!w.party_state.catch_up.contains_key(&o), "{o}");
        }
    }
    // Case: reset catch up zeroes the non party followers.
    {
        let (mut w, _) = party(1, Vec3::new(0.0, -12.0, 0.0));
        let area = w.get(w.hero()).unwrap().area;
        let dog = w.add(ObjectType::Creature, "dog", "", area, Vec3::new(3.0, 0.0, 0.0));
        crate::game::party::membership::add_non_party_follower(&mut w, dog);
        assert!(!members(&w).contains(&dog));
        w.party_state.catch_up.insert(dog, 2.0);
        reset_catch_up(&mut w);
        assert!(!w.party_state.catch_up.contains_key(&dog));
    }
    // Case: reset catch up leaves a creature in neither list.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -12.0, 0.0));
        let area = w.get(w.hero()).unwrap().area;
        let stranger = w.add(ObjectType::Creature, "stranger", "", area, Vec3::new(3.0, 0.0, 0.0));
        assert!(!members(&w).contains(&stranger) && !w.party_state.membership.non_party().contains(&stranger));
        w.party_state.catch_up.insert(stranger, 2.0);
        w.party_state.catch_up.insert(f[0], 2.0);
        reset_catch_up(&mut w);
        assert_eq!(w.party_state.catch_up.get(&stranger), Some(&2.0));
        assert!(!w.party_state.catch_up.contains_key(&f[0]));
    }
    // Case: reset catch up passes over an id that is no creature.
    {
        let (mut w, _) = party(1, Vec3::new(0.0, -12.0, 0.0));
        let area = w.get(w.hero()).unwrap().area;
        let gone = w.add(ObjectType::Creature, "gone", "", area, Vec3::new(3.0, 0.0, 0.0));
        let dog = w.add(ObjectType::Creature, "dog", "", area, Vec3::new(4.0, 0.0, 0.0));
        for o in [gone, dog] {
            crate::game::party::membership::add_non_party_follower(&mut w, o);
        }
        w.destroy(gone);
        for o in [gone, dog] {
            w.party_state.catch_up.insert(o, 2.0);
        }
        reset_catch_up(&mut w);
        assert_eq!(w.party_state.catch_up.get(&gone), Some(&2.0));
        assert!(!w.party_state.catch_up.contains_key(&dog));
    }
    // Case: follow update resets the catch up before the modes test.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -12.0, 0.0));
        let hero = w.hero();
        set_selection(&mut w, hero, false);
        let area = w.get(hero).unwrap().area;
        let stranger = w.add(ObjectType::Creature, "stranger", "", area, Vec3::new(3.0, 0.0, 0.0));
        w.party_state.catch_up.insert(f[0], 2.0);
        w.party_state.catch_up.insert(stranger, 2.0);
        w.game_mode_controller.set_mode_for_test(GameMode::Dialog);
        follow_update(&mut Functions::new(&mut w), None);
        assert!(!w.party_state.catch_up.contains_key(&f[0]));
        assert_eq!(w.party_state.catch_up.get(&stranger), Some(&2.0));
    }
    // Case: set selection resets only the listed catch up.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -12.0, 0.0));
        let area = w.get(w.hero()).unwrap().area;
        let stranger = w.add(ObjectType::Creature, "stranger", "", area, Vec3::new(3.0, 0.0, 0.0));
        w.party_state.catch_up.insert(f[0], 2.0);
        w.party_state.catch_up.insert(stranger, 2.0);
        set_selection(&mut w, f[0], false);
        assert!(!w.party_state.catch_up.contains_key(&f[0]));
        assert_eq!(w.party_state.catch_up.get(&stranger), Some(&2.0));
    }
    // Case: follow update sets the catch up before the commands tests.
    {
        let (mut w, follower, _) = with_a_finished_move();
        follow_update(&mut commands(&mut w), None);
        assert_eq!(
            w.party_state.catch_up.get(&follower),
            Some(&((20.0 - CATCH_UP_FROM) / CATCH_UP_PER))
        );
    }
    // Case: party follow update gives a finished move its catch up.
    {
        let (mut w, area) = world();
        let hero = w.hero();
        w.get_mut(hero).unwrap().active = true;
        set_follower_state(&mut w, hero, 1);
        let member = creature(&mut w, area, 0, Vec3::new(10.0, 0.0, 0.0));
        set_follower_state(&mut w, member, 1);
        w.get_mut(hero).unwrap().creature.perception.insert(member);
        let o = w.get_mut(member).unwrap();
        o.current = Some(CommandData {
            id: 7,
            kind: MOVE_TO_LOCATION,
            ..CommandData::default()
        });
        follow_update(&mut Functions::new(&mut w), None);
        let catch_up = w.party_state.catch_up.get(&member).copied();
        assert!(catch_up.is_some_and(|c| (c - 3.2).abs() < 1e-4), "{catch_up:?}");
        assert_eq!(
            w.get(member).unwrap().current.as_ref().map(|c| c.id),
            Some(7),
            "the finished move is left alone"
        );
    }
}

/// When the controlled creature's own update does not run, the party shall never plan the followers; and at a plan's
/// update the party shall run the follow (its catch-up reset showing it) only with more than one active member or any
/// id in the non-party list, one naming a destroyed creature included. [CCCreature::Update 0x006BE85A, CCParty::Update
/// 0x00630F60: 0x00630FCD, 0x00630FD2-0x00630FEA]
#[test]
fn the_tick_plans_only_in_the_controlled_creatures_update_with_someone_to_follow() {
    // Case: the follow runs in the controlled creatures update.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        w.get_mut(hero).unwrap().state.insert("statue", 1);
        follow(&mut w, 0.6);
        assert_eq!(w.party_state.follow.timer, 0.0);
        assert!(goal(&w, f[0]).is_none());
        w.get_mut(hero).unwrap().state.insert("statue", 0);
        follow(&mut w, 0.6);
        assert!(
            goal(&w, f[0]).is_some(),
            "its update runs: the follower is told to follow"
        );
    }
    // Case: party update does not run the follow for one member and an empty list.
    {
        // 0x00630FDA, 0x00630FEA: the follow update is not run, its ResetCatchUp neither; the timer still goes back to
        // 0.
        let mut w = lone_hero();
        let hero = w.hero();
        party_update(&mut w, 1.0);
        assert_eq!(w.party_state.catch_up.get(&hero), Some(&2.0));
        assert_eq!(w.party_state.follow.timer, 0.0);
    }
    // Case: party update runs the follow for any id in the non party list.
    {
        // Any id in the list at +0x260 counts, whatever it names (0x00630FD2-0x00630FEA): a non-party follower since
        // destroyed (its destructor leaves the list) still plans the follow. The list holds nothing but creatures
        // besides (`AddNonPartyFollower` 0x006342E0 refuses any other object and a pool member).
        let mut w = lone_hero();
        let hero = w.hero();
        let area = w.get(hero).unwrap().area;
        let gone = w.add(ObjectType::Creature, "gone", "", area, Vec3::new(3.0, 0.0, 0.0));
        crate::game::party::membership::add_non_party_follower(&mut w, gone);
        w.destroy(gone);
        party_update(&mut w, 1.0);
        assert!(!w.party_state.catch_up.contains_key(&hero));
    }
    // Case: party update runs the follow for a second member.
    {
        // GETPARTYSIZE (0x0062F9D0) above 1 (0x00630FCD), the non-party list empty. The party holds its positions, so
        // the follow update stops after its ResetCatchUp (0x00760E2E) and its SetCatchUp (0x00761031) gives no new one.
        let (mut w, f) = party(1, Vec3::new(0.0, -12.0, 0.0));
        let hero = w.hero();
        set_selection(&mut w, hero, false);
        w.party_state.hold = true;
        w.party_state.catch_up.insert(f[0], 2.0);
        party_update(&mut w, 1.0);
        assert!(!w.party_state.catch_up.contains_key(&f[0]));
    }
}

/// When a conversation ends, the party shall immediately put each active member but the controlled creature that no
/// longer perceives it (out of the member's own perception range, 30 m with none, or with every ray between their eyes
/// blocked) on its walking slot about it, a slot past the formation on the controlled creature's own place where the
/// host gives no walk grid, its position alone set; and never while the party holds its positions. [CatchUpMembers
/// 0x006326C0: 0x006326E7, 0x0063279B, 0x006327DA; IsStillPerceived 0x006A8D60; WouldBeLocation 0x00760826]
#[test]
fn a_conversations_end_places_the_members_out_of_sight() {
    // Case: catch up members moves nobody while the party holds.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -100.0, 0.0));
        w.party_state.hold = true;
        party_after_conversation(&mut w, None, &clear, &blocked);
        assert_eq!(w.get(f[0]).unwrap().position, Vec3::new(0.0, -100.0, 0.0));
        assert!(!w.placed.contains(&f[0]));
    }
    // Case: catch up members leaves the controlled creature where it is.
    {
        // f0 controlled, every ray blocked: the hero, a member, is put on its slot about f0; f0 itself is skipped
        // (0x00632747).
        let (mut w, f) = party(1, Vec3::new(0.0, -5.0, 0.0));
        let hero = w.hero();
        set_selection(&mut w, f[0], false);
        let want = would_be_of(&mut w, hero, f[0], None).unwrap();
        party_after_conversation(&mut w, None, &clear, &blocked);
        assert_eq!(w.get(f[0]).unwrap().position, Vec3::new(0.0, -5.0, 0.0));
        assert!(!w.placed.contains(&f[0]));
        assert!(near(w.get(hero).unwrap().position, want));
    }
    // Case: catch up members leaves a member that still perceives the leader.
    {
        // In its own range (30 m for a creature with none), in the same area, the ray clear: not moved.
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        party_after_conversation(&mut w, None, &clear, &clear);
        assert_eq!(w.get(f[0]).unwrap().position, Vec3::new(0.0, -20.0, 0.0));
        assert!(!w.placed.contains(&f[0]));
        // Past its own range though within the fixed 60 m: moved.
        let (mut w, f) = party(1, Vec3::new(0.0, -40.0, 0.0));
        party_after_conversation(&mut w, None, &clear, &clear);
        assert_ne!(w.get(f[0]).unwrap().position, Vec3::new(0.0, -40.0, 0.0));
    }
    // Case: catch up members puts a member out of sight on its walking slot.
    {
        let (mut w, f) = party(2, Vec3::new(0.0, -5.0, 0.0));
        let hero = w.hero();
        let area = w.get(f[0]).unwrap().area;
        let want: Vec<Vec3> = f.iter().map(|&o| would_be_of(&mut w, o, hero, None).unwrap()).collect();
        party_after_conversation(&mut w, None, &clear, &blocked);
        for (o, want) in f.iter().zip(want) {
            let o = w.get(*o).unwrap();
            assert!(near(o.position, want), "{:?} {want:?}", o.position);
            assert_eq!(o.area, area);
        }
        assert!(f.iter().all(|o| w.placed.contains(o)));
        assert_eq!(w.get(hero).unwrap().position, Vec3::ZERO);
    }
    // Case: catch up members visits a member past the table too.
    {
        // No slot limit on the loop (0x006326E7): the member at slot SLOTS is put on the leader's own place, as
        // GetFollowerWouldBeLocation answers past the table.
        let (mut w, f) = party(SLOTS + 1, Vec3::new(0.0, -5.0, 0.0));
        let last = f[SLOTS];
        assert_eq!(slot_of(&w, last, w.hero()), Some(SLOTS));
        party_after_conversation(&mut w, None, &clear, &blocked);
        assert_eq!(w.get(last).unwrap().position, Vec3::ZERO);
        assert!(w.placed.contains(&last));
    }
    // Case: catch up members asks the members own range and the ray.
    {
        let clear = |_: &crate::world::World, _: u32, _: u32| true;
        let (mut w, members) = party_of(2, Vec3::new(0.0, -20.0, 0.0));
        w.get_mut(members[1]).unwrap().position = Vec3::new(0.0, -40.0, 0.0);
        let area = w.get(members[1]).unwrap().area;
        crate::game::party::follow::party_after_conversation(&mut w, None, &clear, &clear);
        assert_eq!(
            w.get(members[0]).unwrap().position,
            Vec3::new(0.0, -20.0, 0.0),
            "in its range, in sight"
        );
        let moved = w.get(members[1]).unwrap().position;
        assert!(
            (moved.y - -40.0).abs() > 1.0,
            "40 m is past a 30 m range, though not past 60 m: {moved:?}"
        );
        assert_eq!(w.get(members[1]).unwrap().area, area);
        // The same member within its range but with no ray to the controlled creature.
        let (mut w, members) = party_of(1, Vec3::new(0.0, -20.0, 0.0));
        let blocked = |_: &crate::world::World, _: u32, _: u32| false;
        crate::game::party::follow::party_after_conversation(&mut w, None, &clear, &blocked);
        assert_ne!(w.get(members[0]).unwrap().position, Vec3::new(0.0, -20.0, 0.0));
    }
}

/// When the party plans, the party shall immediately send a follower only where its distance on the ground from the
/// leader's path's end (a walking leader) or place (a standing one) is at least its personal space + its slot's length
/// (the root of its walking offset's x² + y², 5 m past the formation) + 2 m, + 2 m more for a standing leader, exactly
/// at it included, whatever their heights and whether the leader perceives it. [ShouldMove 0x00760980:
/// 0x00760A06-0x00760AC2; GetSlotLength 0x00760520]
#[test]
fn a_follower_sets_off_past_its_start_distance() {
    // Case: the start distance.
    {
        // Slot 0, a humanoid (0.35): 6.15 m from a standing leader, 4.15 from a moving one's end.
        let (mut w, f) = party(1, Vec3::new(0.0, -6.1, 0.0));
        let hero = w.hero();
        assert!(!should_move(&crate::world::game::human_spaces(&mut w), f[0], hero, 0));
        w.get_mut(f[0]).unwrap().position = Vec3::new(0.0, -6.2, 0.0);
        assert!(should_move(&crate::world::game::human_spaces(&mut w), f[0], hero, 0));
        w.get_mut(f[0]).unwrap().position = Vec3::new(0.0, 0.0, 0.0);
        w.party_state.motion.insert(
            hero,
            Motion {
                destination: Vec3::new(0.0, 4.1, 0.0),
                direction: Vec2::new(0.0, 1.0),
            },
        );
        assert!(!should_move(&crate::world::game::human_spaces(&mut w), f[0], hero, 0));
        w.party_state.motion.get_mut(&hero).unwrap().destination = Vec3::new(0.0, 4.2, 0.0);
        assert!(should_move(&crate::world::game::human_spaces(&mut w), f[0], hero, 0));
    }
    // Case: should move measures the start distance on the ground.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -6.1, 100.0));
        let hero = w.hero();
        assert!(!should_move(&crate::world::game::human_spaces(&mut w), f[0], hero, 0));
        w.get_mut(f[0]).unwrap().position = Vec3::new(0.0, -6.2, -100.0);
        assert!(should_move(&crate::world::game::human_spaces(&mut w), f[0], hero, 0));
    }
    // Case: should move starts past its personal space the slots length and two margins.
    {
        // Slot 2's length is 2.5: standing 0.5 + 2.5 + 2 + 2 = 7, walking 0.5 + 2.5 + 2 = 5.
        assert_eq!(slot_length(2), 2.5);
        let standing = 0.5 + slot_length(2) + MARGIN + MARGIN;
        let (mut w, f) = party(1, Vec3::new(0.0, -(standing - 0.1), 0.0));
        let hero = w.hero();
        assert!(!moves_with_half_metre_spaces(&mut w, f[0], hero, 2));
        w.get_mut(hero).unwrap().creature.perception.forget_all();
        assert!(
            !moves_with_half_metre_spaces(&mut w, f[0], hero, 2),
            "unperceived, but near"
        );
        w.get_mut(hero).unwrap().creature.perception.insert(f[0]);
        w.get_mut(f[0]).unwrap().position = Vec3::new(0.0, -(standing + 0.1), 0.0);
        assert!(moves_with_half_metre_spaces(&mut w, f[0], hero, 2));
        // A walking leader, its path ending where it stands: 2 m less.
        w.party_state.motion.insert(
            hero,
            Motion {
                destination: Vec3::ZERO,
                direction: Vec2::new(0.0, 1.0),
            },
        );
        let walking = 0.5 + slot_length(2) + MARGIN;
        w.get_mut(f[0]).unwrap().position = Vec3::new(0.0, -(walking - 0.1), 0.0);
        assert!(!moves_with_half_metre_spaces(&mut w, f[0], hero, 2));
        w.get_mut(f[0]).unwrap().position = Vec3::new(0.0, -(walking + 0.1), 0.0);
        assert!(moves_with_half_metre_spaces(&mut w, f[0], hero, 2));
    }
    // Case: should move moves exactly at the start distance.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -7.0, 0.0));
        let hero = w.hero();
        assert!(moves_with_half_metre_spaces(&mut w, f[0], hero, 2));
    }
    // Case: get slot length is the walking offsets length.
    {
        for (slot, (x, y)) in WALKING.iter().enumerate() {
            assert_eq!(slot_length(slot), (x * x + y * y).sqrt(), "slot {slot}");
        }
        assert!((slot_length(0) - 1.802_775_6).abs() < 1e-6);
        assert_eq!(slot_length(2), 2.5);
        assert!((slot_length(3) - 4.272_001).abs() < 1e-5);
    }
    // Case: get slot length is a ground length.
    {
        for (slot, &(x, y)) in WALKING.iter().enumerate() {
            let ground = distance_2d(Vec3::ZERO, Vec3::new(x, y, 0.0));
            assert!((slot_length(slot) - ground).abs() < 1e-6, "slot {slot}");
            assert!(slot_length(slot) <= x.abs() + y.abs());
        }
    }
    // Case: get slot length is 5 past the formation.
    {
        for slot in [SLOTS, SLOTS + 1, 100] {
            assert_eq!(slot_length(slot), SLOT_LENGTH_PAST, "slot {slot}");
            assert_eq!(slot_length(slot), 5.0);
        }
        assert_ne!(slot_length(SLOTS - 1), SLOT_LENGTH_PAST);
    }
    // Case: party follow should move measures a walking leader from its paths end.
    {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -3.0, 0.0));
        let hero = w.hero();
        assert!(
            !should_move(&Functions::new(&mut w), members[0], hero, 0),
            "3 m behind a standing leader: within its room"
        );
        w.party_state.motion.insert(
            hero,
            Motion {
                destination: Vec3::new(0.0, 10.0, 0.0),
                direction: Vec2::new(0.0, 1.0),
            },
        );
        assert!(
            should_move(&Functions::new(&mut w), members[0], hero, 0),
            "13 m from where the leader walks to"
        );
    }
}

/// When the party plans a follower past its start distance, the party shall immediately send it where it is in the
/// leader's area, alive, out of combat with no attack target, and idle, playing an animation, or on a move that is not
/// the player's (flag 6 read from the current move while it has sub-actions left, else from the queue's first);
/// otherwise only where the leader does not perceive it, neither is in combat and it is alive; and it shall send nobody
/// while the leader's command under way, not a queued one, is a Deathblow. [ShouldMove 0x00760980: 0x00760AFC,
/// 0x00760B06, 0x00760B93, 0x00760BC1, 0x00760C0C, 0x00760C53; LeaderPerceives 0x00760940]
#[test]
fn what_a_follower_is_doing_decides_whether_it_is_sent() {
    // Case: should move the leaders deathblow holds every follower.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        w.get_mut(hero).unwrap().creature.perception.forget_all();
        assert!(moves(&mut w, f[0]));
        w.get_mut(hero).unwrap().current = Some(CommandData {
            kind: DEATHBLOW,
            ..CommandData::default()
        });
        assert!(!moves(&mut w, f[0]));
    }
    // Case: party follow should move holds for the leaders head deathblow.
    {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        let deathblow = CommandData {
            kind: DEATHBLOW,
            ..CommandData::default()
        };
        w.get_mut(hero).unwrap().commands.push_back(deathblow.clone());
        assert!(
            should_move(&Functions::new(&mut w), members[0], hero, 0),
            "queued at the head, none begun"
        );
        w.get_mut(hero).unwrap().current = Some(CommandData {
            kind: MOVE_TO_LOCATION,
            ..CommandData::default()
        });
        assert!(
            should_move(&Functions::new(&mut w), members[0], hero, 0),
            "behind the command under way"
        );
        w.get_mut(hero).unwrap().current = Some(deathblow);
        assert!(!should_move(&Functions::new(&mut w), members[0], hero, 0), "under way");
    }
    // Case: should move moves an idle follower.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        assert!(moves(&mut w, f[0]));
    }
    // Case: should move moves a follower playing an animation.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let animation = CommandData {
            kind: PLAY_ANIMATION,
            ..CommandData::default()
        };
        w.get_mut(f[0]).unwrap().commands.push_back(animation.clone());
        assert!(moves(&mut w, f[0]), "queued");
        w.get_mut(f[0]).unwrap().commands.clear();
        w.get_mut(f[0]).unwrap().current = Some(animation);
        assert!(moves(&mut w, f[0]), "under way");
    }
    // Case: should move reads a moves player flag from the queue once its walk is done.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let walk = |id: u64, player: bool| {
            let mut c = CommandData {
                id,
                kind: MOVE_TO_LOCATION,
                ..CommandData::default()
            };
            c.set_flag(FLAG_PLAYER, player);
            c
        };
        w.get_mut(f[0]).unwrap().current = Some(walk(1, false));
        assert!(moves(&mut w, f[0]), "not the player's");
        w.get_mut(f[0]).unwrap().current = Some(walk(1, true));
        w.get_mut(f[0]).unwrap().sub_actions = crate::game::carry_out::SubActionList::under_way(false);
        assert!(!moves(&mut w, f[0]), "the player's, under way");
        w.get_mut(f[0]).unwrap().sub_actions = Default::default();
        w.get_mut(f[0]).unwrap().commands.push_back(walk(2, true));
        assert!(!moves(&mut w, f[0]), "its walk done: the queue's first is the player's");
        w.get_mut(f[0]).unwrap().commands[0] = walk(2, false);
        assert!(
            moves(&mut w, f[0]),
            "its walk done: the queue's first is not the player's"
        );
    }
    // Case: party follow should move lets a finished players move follow.
    {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -20.0, 0.0));
        let (hero, m) = (w.hero(), members[0]);
        let mut order = CommandData {
            id: 9,
            kind: MOVE_TO_LOCATION,
            ..CommandData::default()
        };
        order.set_flag(FLAG_PLAYER, true);
        w.get_mut(m).unwrap().current = Some(order);
        w.get_mut(m).unwrap().sub_actions = crate::game::carry_out::SubActionList::under_way(false);
        assert!(
            !should_move(&Functions::new(&mut w), m, hero, 0),
            "the player's move under way is left alone"
        );
        w.get_mut(m).unwrap().sub_actions = Default::default();
        assert!(
            should_move(&Functions::new(&mut w), m, hero, 0),
            "its walk done, the follower follows"
        );
    }
    // Case: should move another command moves only far behind.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        w.get_mut(f[0]).unwrap().current = Some(CommandData {
            kind: crate::game::commands::WAIT,
            ..CommandData::default()
        });
        assert!(!moves(&mut w, f[0]));
        w.get_mut(hero).unwrap().creature.perception.forget_all();
        assert!(moves(&mut w, f[0]));
    }
    // Case: should move a follower with combat data set moves only far behind.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        w.get_mut(f[0])
            .unwrap()
            .creature
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::from_script(2));
        assert!(!moves(&mut w, f[0]));
        w.get_mut(hero).unwrap().creature.perception.forget_all();
        assert!(moves(&mut w, f[0]));
    }
    // Case: party follow should move holds a follower with an attack target.
    {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -20.0, 0.0));
        let (hero, m) = (w.hero(), members[0]);
        let area = w.get(hero).unwrap().area;
        let foe = creature(&mut w, area, 0, Vec3::new(0.0, 30.0, 0.0));
        assert!(
            should_move(&Functions::new(&mut w), m, hero, 0),
            "idle and far: it follows"
        );
        w.get_mut(m).unwrap().creature.combat.set_attack_target(Some(foe));
        assert!(
            !should_move(&Functions::new(&mut w), m, hero, 0),
            "its target kept, idle"
        );
        w.get_mut(hero).unwrap().creature.perception.forget_all();
        assert!(
            should_move(&Functions::new(&mut w), m, hero, 0),
            "out of perception: jumped"
        );
    }
    // Case: should move far behind needs neither in combat and the follower alive.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        w.get_mut(hero).unwrap().creature.perception.forget_all();
        w.get_mut(f[0]).unwrap().current = Some(CommandData {
            kind: crate::game::commands::WAIT,
            ..CommandData::default()
        });
        assert!(moves(&mut w, f[0]));
        w.get_mut(hero)
            .unwrap()
            .creature
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::InCombat);
        assert!(!moves(&mut w, f[0]), "the leader in combat");
        w.get_mut(hero)
            .unwrap()
            .creature
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::Out);
        w.get_mut(f[0])
            .unwrap()
            .creature
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::InCombat);
        assert!(!moves(&mut w, f[0]), "the follower in combat");
        w.get_mut(f[0])
            .unwrap()
            .creature
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::Out);
        w.set_dead_for_test(f[0], true);
        assert!(!moves(&mut w, f[0]), "the follower dead");
    }
    // Case: should move a follower in another area moves only far behind.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        let other = w.add(ObjectType::Area, "other", "", w.module(), Vec3::ZERO);
        w.put_in_area(f[0], other);
        assert!(!moves(&mut w, f[0]));
        w.get_mut(hero).unwrap().creature.perception.forget_all();
        assert!(moves(&mut w, f[0]));
    }
    // Case: leader perceives a follower in its set.
    {
        let (w, f) = party(2, Vec3::new(0.0, -12.0, 0.0));
        let hero = w.hero();
        assert!(leader_perceives(&w, hero, f[0]));
        assert!(leader_perceives(&w, hero, f[1]));
    }
    // Case: leader perceives not a follower out of its set.
    {
        let (mut w, f) = party(2, Vec3::new(0.0, -12.0, 0.0));
        let hero = w.hero();
        w.get_mut(hero).unwrap().creature.perception.remove(f[0]);
        assert!(!leader_perceives(&w, hero, f[0]));
        assert!(leader_perceives(&w, hero, f[1]), "the other is still in it");
        w.get_mut(hero).unwrap().creature.perception.forget_all();
        assert!(!leader_perceives(&w, hero, f[1]));
    }
    // Case: leader perceives asks the leaders set.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -12.0, 0.0));
        let hero = w.hero();
        w.get_mut(hero).unwrap().creature.perception.forget_all();
        w.get_mut(f[0]).unwrap().creature.perception.insert(hero);
        assert!(
            !leader_perceives(&w, hero, f[0]),
            "only the follower perceives the leader"
        );
        assert!(leader_perceives(&w, f[0], hero), "the other way round");
    }
}

/// At each plan, in explore or combat mode, with a living controlled creature and the party not holding its positions,
/// the party shall immediately look at the active members in their order, then the non-party followers, each but the
/// controlled creature, active or not, and send one on a slot under 11, its follow byte on (a creature with no follower
/// record always following), that should move and is more than 1.0 m on the ground from its walking spot; and it shall
/// send nobody for a dead controlled creature, in another mode, or while holding. [PartyFollow::Update 0x00760DC0:
/// 0x00760E05, 0x00760E61-0x00760F53, 0x00760F7A-0x00760F97, 0x00760FA8, 0x00760FB5, 0x00761004; GetFollowPartyLeader
/// 0x00632A80]
#[test]
fn each_plan_serves_the_party_then_the_non_party_followers() {
    // Case: follow update does nothing for a dead leader.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        w.set_dead_for_test(hero, true);
        w.party_state.catch_up.insert(f[0], 2.0);
        follow_update(&mut commands(&mut w), None);
        assert_eq!(w.party_state.catch_up.get(&f[0]), Some(&2.0));
        assert_eq!(goal(&w, f[0]), None);
    }
    // Case: follow update orders the party then the non party followers but not the leader.
    {
        let (mut w, f) = party(2, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        let area = w.get(hero).unwrap().area;
        let mouse = w.add(ObjectType::Creature, "mouse", "", area, Vec3::new(0.0, -20.0, 0.0));
        w.get_mut(hero).unwrap().creature.perception.insert(mouse);
        crate::game::party::membership::add_non_party_follower(&mut w, mouse);
        follow_update(&mut commands(&mut w), None);
        let spot = |s: usize| Vec3::new(WALKING[s].0, WALKING[s].1, 0.0);
        assert_eq!(goal(&w, f[0]).map(|g| g.1), Some(spot(0)));
        assert_eq!(goal(&w, f[1]).map(|g| g.1), Some(spot(1)));
        assert_eq!(goal(&w, mouse).map(|g| g.1), Some(spot(2)));
        assert_eq!(goal(&w, hero), None);
    }
    // Case: a non party follower follows after the party.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let mouse = w.add(
            ObjectType::Creature,
            "mouse",
            "",
            w.get(f[0]).unwrap().area,
            Vec3::new(0.0, -20.0, 0.0),
        );
        let hero = w.hero();
        w.get_mut(hero).unwrap().creature.perception.insert(mouse);
        crate::game::party::membership::add_non_party_follower(&mut w, mouse);
        // SetFollowPartyLeader can't stop it: it has no follower entry.
        crate::game::party::follower_info::for_script_set_follow_party_leader(&mut w, mouse, false);
        follow(&mut w, 0.6);
        assert_eq!(goal(&w, mouse).unwrap().1, Vec3::new(1.5, -1.0, 0.0));
    }
    // Case: party follow update orders an inactive member too.
    {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -20.0, 0.0));
        w.get_mut(members[0]).unwrap().active = false;
        follow_update(&mut Functions::new(&mut w), None);
        let order = w.get(members[0]).unwrap().commands.front().map(|c| c.kind);
        assert_eq!(order, Some(MOVE_TO_LOCATION));
    }
    // Case: follow update gives slot 11 and past nothing.
    {
        let (mut w, _) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        let area = w.get(hero).unwrap().area;
        // The party is the hero and one: the j-th non-party follower's slot is 1 + j.
        let mice: Vec<u32> = (0..SLOTS)
            .map(|j| {
                let m = w.add(
                    ObjectType::Creature,
                    &format!("m{j}"),
                    "",
                    area,
                    Vec3::new(0.0, -20.0, 0.0),
                );
                w.get_mut(hero).unwrap().creature.perception.insert(m);
                crate::game::party::membership::add_non_party_follower(&mut w, m);
                m
            })
            .collect();
        assert_eq!(slot_of(&w, mice[SLOTS - 2], hero), Some(SLOTS - 1));
        assert_eq!(slot_of(&w, mice[SLOTS - 1], hero), Some(SLOTS));
        follow_update(&mut commands(&mut w), None);
        assert_eq!(goal(&w, mice[SLOTS - 2]).map(|g| g.0), Some(MOVE_TO_LOCATION));
        assert_eq!(goal(&w, mice[SLOTS - 1]), None);
    }
    // Case: follow update leaves a follower exactly 1 m from its slot.
    {
        let at = |y: f32| {
            // The leader walks along +y to (0, 20): slot 0 is at (-1.5, -1).
            let (mut w, f) = party(1, Vec3::new(-1.5, y, 0.0));
            let hero = w.hero();
            w.party_state.motion.insert(
                hero,
                Motion {
                    destination: Vec3::new(0.0, 20.0, 0.0),
                    direction: Vec2::new(0.0, 1.0),
                },
            );
            follow_update(&mut commands(&mut w), None);
            goal(&w, f[0]).map(|g| g.0)
        };
        assert_eq!(at(-1.0 - NEAR), None);
        assert_eq!(at(-1.0 - NEAR - 0.01), Some(MOVE_TO_LOCATION));
    }
    // Case: update leaves a follower near its spot on the ground.
    {
        // The leader walks along +y from the origin: slot 0 is at (-1.5, -1.0), far from the path's end.
        let moving = |at: Vec3| {
            let (mut w, f) = party(1, at);
            let hero = w.hero();
            w.party_state.motion.insert(
                hero,
                Motion {
                    destination: Vec3::new(0.0, 20.0, 0.0),
                    direction: Vec2::new(0.0, 1.0),
                },
            );
            follow(&mut w, 0.6);
            goal(&w, f[0]).map(|g| g.0)
        };
        assert_eq!(moving(Vec3::new(-1.5, -1.0 - NEAR + 0.1, 50.0)), None);
        assert_eq!(moving(Vec3::new(-1.5, -1.0 - NEAR - 0.5, 50.0)), Some(MOVE_TO_LOCATION));
    }
    // Case: follow update gives nothing with the follow flag off or the party holding.
    {
        let (mut w, f) = party(2, Vec3::new(0.0, -20.0, 0.0));
        crate::game::party::follower_info::for_script_set_follow_party_leader(&mut w, f[0], false);
        follow_update(&mut commands(&mut w), None);
        assert_eq!(goal(&w, f[0]), None);
        assert_eq!(goal(&w, f[1]).map(|g| g.0), Some(MOVE_TO_LOCATION));
        let (mut w, f) = party(2, Vec3::new(0.0, -20.0, 0.0));
        w.party_state.hold = true;
        follow_update(&mut commands(&mut w), None);
        assert_eq!((goal(&w, f[0]), goal(&w, f[1])), (None, None));
    }
    // Case: follow update gives nothing to a follower that should not move.
    {
        let (mut w, f) = party(2, Vec3::new(0.0, -20.0, 0.0));
        w.get_mut(f[0])
            .unwrap()
            .creature
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::InCombat);
        let hero = w.hero();
        assert!(!should_move(&commands(&mut w), f[0], hero, 0));
        follow_update(&mut commands(&mut w), None);
        assert_eq!(goal(&w, f[0]), None);
        assert_eq!(goal(&w, f[1]).map(|g| g.0), Some(MOVE_TO_LOCATION));
    }
    // Case: get follow party leader the follow update reads the heros flag.
    {
        let (mut w, f) = party(1, Vec3::ZERO);
        let hero = w.hero();
        w.get_mut(hero).unwrap().position = Vec3::new(0.0, -20.0, 0.0);
        w.get_mut(f[0]).unwrap().creature.perception.insert(hero);
        set_selection(&mut w, f[0], false);
        assert_eq!(controlled(&w), f[0]);
        crate::game::party::follower_info::for_script_set_follow_party_leader(&mut w, hero, false);
        follow_update(&mut commands(&mut w), None);
        assert_eq!(goal(&w, hero), None);
        crate::game::party::follower_info::for_script_set_follow_party_leader(&mut w, hero, true);
        follow_update(&mut commands(&mut w), None);
        assert!(goal(&w, hero).is_some());
    }
    // Case: get follow party leader the follow update leaves a member with it cleared.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        crate::game::party::follower_info::for_script_set_follow_party_leader(&mut w, f[0], false);
        follow_update(&mut commands(&mut w), None);
        assert_eq!(goal(&w, f[0]), None);
        crate::game::party::follower_info::for_script_set_follow_party_leader(&mut w, f[0], true);
        follow_update(&mut commands(&mut w), None);
        assert!(goal(&w, f[0]).is_some());
    }
    // Case: what stops the follow.
    {
        let far = Vec3::new(0.0, -20.0, 0.0);
        // The follow flag off; HoldPositions; a conversation (mode 4).
        let (mut w, f) = party(1, far);
        crate::game::party::follower_info::for_script_set_follow_party_leader(&mut w, f[0], false);
        follow(&mut w, 0.6);
        assert_eq!(goal(&w, f[0]), None);
        let (mut w, f) = party(1, far);
        w.party_state.hold = true;
        follow(&mut w, 0.6);
        assert_eq!(goal(&w, f[0]), None);
        let (mut w, f) = party(1, far);
        w.game_mode_controller.set_mode_for_test(GameMode::Dialog);
        follow(&mut w, 0.6);
        assert_eq!(goal(&w, f[0]), None);
        // Fighting (combat state), or on a player's order, it is left alone while perceived.
        let (mut w, f) = party(1, far);
        w.get_mut(f[0])
            .unwrap()
            .creature
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::InCombat);
        follow(&mut w, 0.6);
        assert_eq!(goal(&w, f[0]), None);
        let (mut w, f) = party(1, far);
        let mut order = CommandData {
            kind: MOVE_TO_LOCATION,
            ints: vec![0, 0],
            location: Some(Location::default()),
            flags: vec![false, false, false, false, false, false, true],
            ..CommandData::default()
        };
        w.add_command(f[0], order.clone());
        follow(&mut w, 0.6);
        assert_eq!(goal(&w, f[0]).unwrap().1, Vec3::ZERO);
        // A script's move under way is retargeted.
        let (mut w, f) = party(1, far);
        order.set_flag(FLAG_PLAYER, false);
        w.add_command(f[0], order);
        w.start_next(f[0], None);
        follow(&mut w, 0.6);
        assert_eq!(goal(&w, f[0]).unwrap().1, Vec3::new(-1.5, -1.0, 0.0));
        // Out of perception and fighting: not jumped either.
        let (mut w, f) = party(1, Vec3::new(0.0, -80.0, 0.0));
        w.get_mut(w.hero()).unwrap().creature.perception.forget_all();
        w.get_mut(f[0])
            .unwrap()
            .creature
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::InCombat);
        follow(&mut w, 0.6);
        assert_eq!(goal(&w, f[0]), None);
    }
    // Case: holding stops the follow but not a group move.
    {
        for perceived in [true, false] {
            let (mut w, f) = leading(20.0);
            let hero = w.hero();
            if !perceived {
                w.get_mut(hero).unwrap().creature.perception.forget_all();
            }
            w.party_state.hold = true;
            plan(&mut w);
            assert_eq!(doing(&w, f), None, "perceived {perceived}");
        }
        let (mut w, f) = leading(20.0);
        w.party_state.hold = true;
        crate::game::party::selection::select_all(&mut w);
        let mut fs = Functions::new(&mut w);
        fs.data = Some(&crate::game::commands::queue::CommandsGda);
        group_move(&mut fs, Vec3::new(10.0, 10.0, 0.0), true, None);
        assert_eq!(doing(&w, f).map(|d| d.0), Some(MOVE_TO_LOCATION));
    }
}

/// When the plan sends a follower the leader perceives, the party shall immediately retarget its move under way in
/// place to its walking spot (the same command, flags 3 and 1 set, flag 6 cleared, its start delay kept, flag 3 set
/// even for the same spot), leave a current move whose walk is done alone, and otherwise remove its command numbered
/// 20, then queue a new running MoveToLocation to the spot, distance 1e-6, not the player's, the follow's flag 12 set,
/// whose commands.gda row hard-clears what it was doing (a static command kept). [PartyFollow::Update 0x00760DC0:
/// 0x00761038-0x007610D0; QueueMoveToLocation 0x0069EF30]
#[test]
fn a_perceived_follower_runs_to_its_spot() {
    // Case: follow update queues a running follow move for an idle follower.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        follow_update(&mut commands(&mut w), None);
        let o = w.get(f[0]).unwrap();
        let c = o.current.as_ref().or(o.commands.front()).unwrap();
        assert_eq!(c.kind, MOVE_TO_LOCATION);
        assert_eq!(c.location.unwrap().position, Vec3::new(WALKING[0].0, WALKING[0].1, 0.0));
        assert_eq!(c.floats[0], FOLLOW_MOVE_DISTANCE);
        assert!(c.flag(FLAG_RUN) && !c.flag(FLAG_PLAYER) && c.flag(crate::ai::in_way::FLAG_FOLLOW));
        assert!(!c.player_issued);
    }
    // Case: followers run to their slots every half second and are retargeted.
    {
        let (mut w, f) = party(2, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        follow(&mut w, 0.3);
        assert_eq!(goal(&w, f[0]), None, "not before 0.5 s");
        follow(&mut w, 0.3);
        assert_eq!(
            goal(&w, f[0]),
            Some((MOVE_TO_LOCATION, Vec3::new(-1.5, -1.0, 0.0), true))
        );
        assert_eq!(
            goal(&w, f[1]),
            Some((MOVE_TO_LOCATION, Vec3::new(1.5, -1.0, 0.0), true))
        );
        // Under way, it is retargeted in place as the leader moves on: the same command.
        w.start_next(f[0], None);
        let id = w.get(f[0]).unwrap().current.as_ref().unwrap().id;
        w.get_mut(hero).unwrap().position = Vec3::new(0.0, 10.0, 0.0);
        follow(&mut w, 0.6);
        let c = w.get(f[0]).unwrap().current.clone().unwrap();
        assert_eq!((c.id, c.location.unwrap().position), (id, Vec3::new(-1.5, 9.0, 0.0)));
        assert!(w.get(f[0]).unwrap().commands.is_empty());
        // Its walk done (the move finished, not yet ended by its next step): neither retargeted nor replaced
        // (0x0076104B).
        w.complete(f[0], crate::game::commands::SUCCESSFUL);
        w.get_mut(hero).unwrap().position = Vec3::new(0.0, 20.0, 0.0);
        follow(&mut w, 0.6);
        let c = w.get(f[0]).unwrap().current.clone().unwrap();
        assert_eq!((c.id, c.location.unwrap().position), (id, Vec3::new(-1.5, 9.0, 0.0)));
        assert!(w.finished(f[0]) && w.get(f[0]).unwrap().commands.is_empty());
        // Ended at its next step, the next plan gives it a new move.
        w.advance_step();
        follow(&mut w, 0.6);
        assert_eq!(
            goal(&w, f[0]),
            Some((MOVE_TO_LOCATION, Vec3::new(-1.5, 19.0, 0.0), true))
        );
        w.get_mut(f[0]).unwrap().commands.clear();
        w.get_mut(hero).unwrap().position = Vec3::new(0.0, 10.0, 0.0);
        // Within its start distance it is left to finish; a spot within 1 m isn't issued either.
        w.get_mut(f[0]).unwrap().position = Vec3::new(-1.5, 8.5, 0.0);
        w.get_mut(f[0]).unwrap().current = None;
        follow(&mut w, 0.6);
        assert_eq!(goal(&w, f[0]), None);
    }
    // Case: follow update retargets a move under way in place.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        w.add_command(f[0], script_move());
        w.start_next(f[0], None);
        let id = w.get(f[0]).unwrap().current.as_ref().unwrap().id;
        follow_update(&mut commands(&mut w), None);
        let o = w.get(f[0]).unwrap();
        let c = o.current.as_ref().unwrap();
        assert_eq!(c.id, id);
        assert_eq!(c.location.unwrap().position, Vec3::new(WALKING[0].0, WALKING[0].1, 0.0));
        assert!(c.flag(FLAG_REGOAL) && c.flag(FLAG_RUN) && !c.flag(FLAG_PLAYER));
        assert!(o.commands.is_empty());
    }
    // Case: follow update retarget keeps the moves start delay.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let mut walk = script_move();
        walk.ints = vec![0, 0, 300];
        walk.floats = vec![0.5];
        w.add_command(f[0], walk);
        w.start_next(f[0], None);
        follow_update(&mut commands(&mut w), None);
        let c = w.get(f[0]).unwrap().current.clone().unwrap();
        assert_eq!(c.location.unwrap().position, Vec3::new(WALKING[0].0, WALKING[0].1, 0.0));
        assert_eq!(c.ints[MOVE_DELAY], 300);
        assert_eq!(c.floats, vec![0.5]);
    }
    // Case: party follow update sets the regoal flag on a move under way even for the same spot.
    {
        let (mut w, area) = world();
        let hero = w.hero();
        w.get_mut(hero).unwrap().active = true;
        set_follower_state(&mut w, hero, 1);
        let member = creature(&mut w, area, 0, Vec3::new(10.0, 0.0, 0.0));
        set_follower_state(&mut w, member, 1);
        w.get_mut(hero).unwrap().creature.perception.insert(member);
        w.get_mut(member).unwrap().current = Some(CommandData {
            id: 7,
            kind: MOVE_TO_LOCATION,
            ..CommandData::default()
        });
        w.get_mut(member).unwrap().sub_actions = crate::game::carry_out::SubActionList::under_way(false);
        follow_update(&mut Functions::new(&mut w), None);
        let spot = |w: &crate::world::World| w.get(member).unwrap().current.as_ref().and_then(|c| c.location);
        let first = spot(&w).expect("retargeted in place");
        assert!(w.get(member).unwrap().current.as_ref().unwrap().flag(FLAG_REGOAL));
        // The move update takes the flag (0x007A9307); the next plan, for the same spot, sets it again.
        w.get_mut(member)
            .unwrap()
            .current
            .as_mut()
            .unwrap()
            .set_flag(FLAG_REGOAL, false);
        follow_update(&mut Functions::new(&mut w), None);
        assert_eq!(spot(&w), Some(first));
        assert!(w.get(member).unwrap().current.as_ref().unwrap().flag(FLAG_REGOAL));
    }
    // Case: follow update leaves a finished move alone.
    {
        let (mut w, follower, id) = with_a_finished_move();
        follow_update(&mut commands(&mut w), None);
        let o = w.get(follower).unwrap();
        let c = o.current.as_ref().unwrap();
        assert_eq!(c.id, id);
        assert_eq!(c.location.unwrap().position, Vec3::ZERO);
        assert!(!c.flag(FLAG_REGOAL));
        assert!(o.commands.is_empty());
    }
    // Case: follow update replaces a queued move not yet begun.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        w.add_command(f[0], script_move());
        let id = w.get(f[0]).unwrap().commands[0].id;
        follow_update(&mut commands(&mut w), None);
        let o = w.get(f[0]).unwrap();
        assert!(o.current.is_none());
        assert_eq!(o.commands.len(), 1);
        let c = &o.commands[0];
        assert_ne!(c.id, id);
        assert_eq!(c.location.unwrap().position, Vec3::new(WALKING[0].0, WALKING[0].1, 0.0));
        assert!(c.flag(crate::ai::in_way::FLAG_FOLLOW));
    }
    // Case: follow update removes the command numbered 20 before the new move.
    {
        assert_eq!(
            queue_after_a_plan_with_a_static_wait_numbered(FOLLOW_REMOVED_COMMAND),
            vec![MOVE_TO_LOCATION]
        );
        assert_eq!(
            queue_after_a_plan_with_a_static_wait_numbered(21),
            vec![crate::game::commands::WAIT, MOVE_TO_LOCATION]
        );
    }
    // Case: a new move hard clears what the creature was doing.
    {
        // QueueNewCommand(20, ..., override -1): commands.gda row 20's AddBehavior 2 (0x007610B7, 0x006ADF70).
        let (mut w, f) = party(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        // A follower playing an animation (ShouldMove lets it be moved): the animation ends -2, the move takes over.
        w.add_command(
            f[0],
            CommandData {
                kind: PLAY_ANIMATION,
                ..CommandData::default()
            },
        );
        w.start_next(f[0], None);
        follow(&mut w, 0.6);
        let o = w.get(f[0]).unwrap();
        assert!(o.current.is_none(), "the animation cleared");
        assert_eq!(
            goal(&w, f[0]),
            Some((MOVE_TO_LOCATION, Vec3::new(-1.5, -1.0, 0.0), true))
        );
        // The controlled creature waiting (the scripts' AI_SetPartyAllowedToAttack Wait) and a Wait queued behind:
        // a click's move clears both and is the only command left.
        for _ in 0..2 {
            w.add_command(
                hero,
                CommandData {
                    kind: crate::game::commands::WAIT,
                    floats: vec![1.0],
                    ..CommandData::default()
                },
            );
        }
        w.start_next(hero, None);
        set_selection(&mut w, hero, false);
        group_move(&mut commands(&mut w), Vec3::new(0.0, 30.0, 0.0), true, None);
        let o = w.get(hero).unwrap();
        assert!(o.current.is_none());
        assert_eq!(o.commands.len(), 1);
        assert_eq!(o.commands[0].kind, MOVE_TO_LOCATION);
        // A static command stays.
        w.get_mut(hero).unwrap().commands.clear();
        w.add_command(
            hero,
            CommandData {
                kind: crate::game::commands::WAIT,
                is_static: true,
                ..CommandData::default()
            },
        );
        w.party_state.follow.last_order = None;
        group_move(&mut commands(&mut w), Vec3::new(5.0, 30.0, 0.0), true, None);
        let kinds: Vec<i32> = w.get(hero).unwrap().commands.iter().map(|c| c.kind).collect();
        assert_eq!(kinds, vec![crate::game::commands::WAIT, MOVE_TO_LOCATION]);
    }
    // Case: a follower far behind is moved to its spot.
    {
        let (mut w, f) = leading(20.0);
        plan(&mut w);
        assert_eq!(doing(&w, f), Some((MOVE_TO_LOCATION, false)));
        let (mut w, f) = leading(20.0);
        let hero = w.hero();
        w.get_mut(hero).unwrap().creature.perception.forget_all();
        plan(&mut w);
        assert_eq!(doing(&w, f).map(|d| d.0), Some(JUMP_TO_LOCATION));
    }
}

/// When the plan sends a follower the leader does not perceive, the party shall immediately clear its commands hard (a
/// static one kept), turn it to the leader's orientation vector made unit in 3-D, and queue in front a jump to its
/// arrival spot in the leader's area asking a reachable place, its catch-up left unset. [PartyFollow::Update
/// 0x00760DC0: 0x007610D7-0x00761133]
#[test]
fn a_follower_out_of_perception_jumps_to_its_arrival_spot() {
    // Case: far behind it jumps to its arrival slot.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -80.0, 0.0));
        let hero = w.hero();
        w.get_mut(hero).unwrap().creature.perception.forget_all();
        w.get_mut(hero).unwrap().set_facing(30.0);
        let wait = CommandData {
            kind: crate::game::commands::WAIT,
            ..CommandData::default()
        };
        w.add_command(f[0], wait);
        w.start_next(f[0], None);
        follow(&mut w, 0.6);
        let o = w.get(f[0]).unwrap();
        assert!(o.current.is_none());
        assert!((o.facing() - 30.0).abs() < 1e-3);
        let c = o.commands.front().unwrap();
        assert_eq!(c.kind, JUMP_TO_LOCATION);
        assert!(
            c.flag(0),
            "the jump asks its safe spot reachable (QueueJumpToLocation's flag)"
        );
        let expected = would_be(&w, hero, 0, true, None).unwrap();
        assert!(near(c.location.unwrap().position, expected));
    }
    // Case: follow update jumps a follower out of perception to its arrival slot.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, -80.0, 0.0));
        let hero = w.hero();
        let area = w.get(hero).unwrap().area;
        w.get_mut(hero).unwrap().creature.perception.forget_all();
        w.get_mut(hero).unwrap().set_facing(30.0);
        let wait = |is_static| CommandData {
            kind: crate::game::commands::WAIT,
            is_static,
            ..CommandData::default()
        };
        w.add_command(f[0], wait(false));
        w.start_next(f[0], None);
        w.add_command(f[0], wait(false));
        w.add_command(f[0], wait(true));
        follow_update(&mut commands(&mut w), None);
        let leader_orientation = w.get(hero).unwrap().orientation;
        let o = w.get(f[0]).unwrap();
        assert!(o.current.is_none());
        assert_eq!(o.orientation, leader_orientation.normalized());
        let kinds: Vec<i32> = o.commands.iter().map(|c| c.kind).collect();
        assert_eq!(kinds, vec![JUMP_TO_LOCATION, crate::game::commands::WAIT]);
        assert!(o.commands[1].is_static);
        let jump = &o.commands[0];
        assert!(jump.flag(0) && !jump.is_static && !jump.player_issued);
        let at = jump.location.unwrap();
        assert_eq!(at.area, area);
        assert!(near(at.position, would_be(&w, hero, 0, true, None).unwrap()));
        assert_eq!(w.party_state.catch_up.get(&f[0]), None);
    }
    // Case: party follow update turns a jumped follower to the leaders vector.
    {
        let (mut w, area) = world();
        let hero = w.hero();
        w.get_mut(hero).unwrap().active = true;
        w.get_mut(hero).unwrap().orientation = Vec3::new(0.0, 3.0, 4.0);
        set_follower_state(&mut w, hero, 1);
        let member = creature(&mut w, area, 0, Vec3::new(40.0, 0.0, 0.0));
        set_follower_state(&mut w, member, 1);
        follow_update(&mut Functions::new(&mut w), None);
        let v = w.get(member).unwrap().orientation;
        assert!(
            (v.x).abs() < 1e-6 && (v.y - 0.6).abs() < 1e-6 && (v.z - 0.8).abs() < 1e-6,
            "{v:?}"
        );
    }
}

/// When the player orders a group move to a point, the party shall immediately order the controlled creature to the
/// point, the player's, run as asked, and each other selected creature whose effects disable neither its movement nor
/// its input to its walking slot about the point, turned by the unit way from the controlled creature to the point ((1,
/// 0, 0) for a way of 1 mm or less, its orientation vector for none), on free ground toward the point, at the point's
/// height, to within 1e-4 m, each start put off min(slot + 1, movers) x 300 ms, 300 ms more for all when the controlled
/// creature is strictly farther from the point on the ground than the movers' last, a fifth of that while the
/// controlled creature's combat state is 1; a point strictly behind the controlled creature shall swap the sides first;
/// with no mover left it shall order nobody; and holding its positions shall not stop it. [MoveGroupTo 0x006389F0:
/// 0x00638A48, 0x00638A53, 0x00638A86, 0x00638A9F, 0x00638AD5, 0x00638B0D, 0x00638B4B-0x00638BDE,
/// 0x00638C83-0x00638CB7]
#[test]
fn a_group_move_sends_the_controlled_creature_and_the_selection() {
    // Case: a group move and the conversation end.
    {
        let (mut w, f) = party(2, Vec3::new(0.0, -100.0, 0.0));
        let hero = w.hero();
        // Only the controlled creature is selected: one order, the player's.
        group_move(&mut commands(&mut w), Vec3::new(0.0, 10.0, 0.0), true, None);
        let c = w.get(hero).unwrap().commands.front().unwrap().clone();
        assert!(c.flag(FLAG_PLAYER) && c.flag(FLAG_RUN) && c.ints[0] == 1);
        assert_eq!(goal(&w, f[0]), None);
        // The same point again within a second: nothing; another, all selected: each to its slot
        // about it, 300 ms more apart each.
        crate::game::party::selection::select_all(&mut w);
        group_move(&mut commands(&mut w), Vec3::new(0.0, 10.0, 0.0), false, None);
        assert_eq!(goal(&w, f[1]), None);
        group_move(&mut commands(&mut w), Vec3::new(0.0, 12.0, 0.0), false, None);
        assert_eq!(
            goal(&w, f[1]),
            Some((MOVE_TO_LOCATION, Vec3::new(1.5, 11.0, 0.0), false))
        );
        let delay = |w: &World, o: u32| w.get(o).unwrap().commands.front().unwrap().ints[MOVE_DELAY];
        assert_eq!((delay(&w, f[0]), delay(&w, f[1])), (300, 600));
        // The conversation's end puts those past 60 m on their slots.
        party_after_conversation(&mut w, None, &|_, _, _| true, &|_, _, _| true);
        assert!(near(w.get(f[0]).unwrap().position, Vec3::new(-1.5, -1.0, 0.0)));
        assert!(w.placed.contains(&f[0]));
    }
    // Case: a group move s delays.
    {
        let (mut w, f) = party(2, Vec3::new(0.0, 2.0, 0.0));
        let hero = w.hero();
        crate::game::party::selection::select_all(&mut w);
        // The members nearer the point than the controlled creature: 300 ms more each; in a fight
        // a fifth of it.
        w.get_mut(hero)
            .unwrap()
            .creature
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::InCombat);
        group_move(&mut commands(&mut w), Vec3::new(0.0, 10.0, 0.0), true, None);
        let delay = |w: &World, o: u32| w.get(o).unwrap().commands.front().unwrap().ints[MOVE_DELAY];
        assert_eq!((delay(&w, f[0]), delay(&w, f[1])), (120, 180));
        // A point within 0.1 m of the controlled creature's walk's goal (its path's end, B+0x30): nothing new.
        w.now = 5.0;
        w.party_state.motion.insert(
            hero,
            Motion {
                destination: Vec3::new(0.0, 10.0, 0.0),
                direction: Vec2::new(0.0, 1.0),
            },
        );
        w.get_mut(f[0]).unwrap().commands.clear();
        group_move(&mut commands(&mut w), Vec3::new(0.05, 10.0, 0.0), true, None);
        assert_eq!(goal(&w, f[0]), None);
    }
    // Case: move group to sends the controlled creature to the point at once.
    {
        let (mut w, _) = group(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        let point = Vec3::new(4.0, 10.0, 0.0);
        group_move(&mut commands(&mut w), point, false, None);
        let c = w.get(hero).unwrap().commands.front().unwrap().clone();
        assert_eq!(c.location.unwrap().position, point);
        assert!(c.flag(FLAG_PLAYER));
        assert!(!c.flag(FLAG_RUN));
        assert_eq!(c.ints[MOVE_DELAY], 0);
    }
    // Case: move group to swaps nothing for a point at a right angle.
    {
        let (mut w, _) = group(1, Vec3::new(0.0, -20.0, 0.0));
        group_move(&mut commands(&mut w), Vec3::new(5.0, 0.0, 0.0), true, None);
        assert!(!w.party_state.follow.swapped);
    }
    // Case: move group to turns the slots by the way to the point.
    {
        let (mut w, f) = group(1, Vec3::new(0.0, -20.0, 0.0));
        group_move(&mut commands(&mut w), Vec3::new(10.0, 0.0, 2.0), true, None);
        assert!(!w.party_state.follow.swapped);
        let (kind, spot, _) = goal(&w, f[0]).unwrap();
        assert_eq!(kind, MOVE_TO_LOCATION);
        assert!(near(spot, Vec3::new(9.0, 1.5, 2.0)), "{spot:?}");
        // MoveToLocation(spot, run, 0.0, 1, delay) at 0x00638CCE: the player's order, run as asked, distance 0.
        let c = w.get(f[0]).unwrap().commands.front().unwrap().clone();
        assert!(c.flag(FLAG_PLAYER) && c.flag(FLAG_RUN));
        assert_eq!(c.floats.first(), Some(&0.0));
    }
    // Case: move group to places the slots on the sides after the swap.
    {
        let (mut w, f) = group(1, Vec3::new(0.0, -20.0, 0.0));
        group_move(&mut commands(&mut w), Vec3::new(0.0, -10.0, 0.0), true, None);
        assert!(w.party_state.follow.swapped);
        // Going south, slot 1's (1.5, -1.0) is to the west and a metre short (north) of the point.
        let (_, spot, _) = goal(&w, f[0]).unwrap();
        assert!(near(spot, Vec3::new(-1.5, -9.0, 0.0)), "{spot:?}");
    }
    // Case: move group to adds no extra wait at the same distance.
    {
        let (mut w, f) = group(1, Vec3::new(0.0, 20.0, 0.0));
        group_move(&mut commands(&mut w), Vec3::new(0.0, 10.0, 0.0), true, None);
        assert_eq!(delay_of(&w, f[0]), Some(STAGGER_MS));
    }
    // Case: move group to measures the extra wait on the ground.
    {
        let (mut w, f) = group(1, Vec3::new(0.0, 20.0, 0.0));
        let hero = w.hero();
        w.get_mut(hero).unwrap().position = Vec3::new(0.0, 0.0, -50.0);
        group_move(&mut commands(&mut w), Vec3::new(0.0, 10.0, 0.0), true, None);
        assert_eq!(delay_of(&w, f[0]), Some(STAGGER_MS));
    }
    // Case: move group to puts the slots on free ground toward the point.
    {
        let (mut w, f) = group(2, Vec3::new(0.0, -20.0, 0.0));
        let point = Vec3::new(0.0, 10.0, 0.0);
        let asked = std::cell::RefCell::new(Vec::new());
        let ground = |spot: Vec3, toward: Vec3| {
            asked.borrow_mut().push((spot, toward));
            (spot.x < 0.0).then_some(Vec3::new(-0.5, 9.5, 0.0))
        };
        group_move(&mut commands(&mut w), point, true, Some(&ground));
        assert_eq!(goal(&w, f[0]).unwrap().1, Vec3::new(-0.5, 9.5, 0.0));
        let (x, y) = WALKING[1];
        assert!(near(goal(&w, f[1]).unwrap().1, Vec3::new(x, 10.0 + y, 0.0)));
        assert!(asked.borrow().iter().all(|&(_, toward)| toward == point));
        assert_eq!(asked.borrow().len(), 2);
    }
    // Case: move group to orders nobody with no mover left.
    {
        let (mut w, f) = group(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        disable_input(&mut w, hero);
        disable_input(&mut w, f[0]);
        group_move(&mut commands(&mut w), Vec3::new(0.0, 10.0, 0.0), true, None);
        assert!(w.get(hero).unwrap().commands.is_empty());
        assert_eq!(goal(&w, f[0]), None);
    }
    // Case: move group to orders the controlled creature though it is filtered out.
    {
        let (mut w, f) = group(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        disable_input(&mut w, hero);
        let point = Vec3::new(0.0, 10.0, 0.0);
        group_move(&mut commands(&mut w), point, true, None);
        assert_eq!(goal(&w, hero).map(|g| g.1), Some(point));
        assert_eq!(delay_of(&w, f[0]), Some(STAGGER_MS));
    }
    // Case: move group to takes a way under a millimetre as east.
    {
        let (mut w, f) = group(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        w.get_mut(hero).unwrap().position = Vec3::new(5.0, 5.0, 0.0);
        w.get_mut(hero).unwrap().orientation = Vec3::new(-1.0, 0.0, 0.0);
        let point = Vec3::new(5.0, 5.0005, 0.0);
        group_move(&mut commands(&mut w), point, true, None);
        assert!(w.party_state.follow.swapped);
        // Going east with the sides swapped, slot 1's (1.5, -1.0) is south of the point and a metre short (west) of it.
        let (_, spot, _) = goal(&w, f[0]).unwrap();
        assert!(near(spot, Vec3::new(point.x - 1.0, point.y - 1.5, 0.0)), "{spot:?}");
    }
    // Case: move group to takes the orientation for a point on its own spot.
    {
        let (mut w, f) = group(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        let at = Vec3::new(5.0, 5.0, 0.0);
        w.get_mut(hero).unwrap().position = at;
        w.get_mut(hero).unwrap().orientation = Vec3::new(-1.0, 0.0, 0.0);
        group_move(&mut commands(&mut w), at, true, None);
        assert!(!w.party_state.follow.swapped);
        // Going west, slot 0's (-1.5, -1.0) is south of the point and a metre short (east) of it.
        let (_, spot, _) = goal(&w, f[0]).unwrap();
        assert!(near(spot, Vec3::new(6.0, 3.5, 0.0)), "{spot:?}");
    }
    // Case: move group to gives the controlled creature no slot order.
    {
        let (mut w, _) = group(2, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        let point = Vec3::new(0.0, 10.0, 0.0);
        group_move(&mut commands(&mut w), point, true, None);
        let orders = &w.get(hero).unwrap().commands;
        assert_eq!(orders.len(), 1);
        assert_eq!(orders[0].location.unwrap().position, point);
        assert_eq!(orders[0].ints[MOVE_DELAY], 0);
    }
    // Case: move group to puts each start off by its slot up to the movers.
    {
        let (mut w, f) = group(3, Vec3::new(0.0, -20.0, 0.0));
        group_move(&mut commands(&mut w), Vec3::new(0.0, 10.0, 0.0), true, None);
        let delays = [f[0], f[1], f[2]].map(|o| delay_of(&w, o));
        assert_eq!(delays, [Some(STAGGER_MS), Some(2 * STAGGER_MS), Some(3 * STAGGER_MS)]);

        let (mut w, f) = group(3, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        crate::game::party::selection::set_selection_list(&mut w, &[hero, f[2]], true);
        group_move(&mut commands(&mut w), Vec3::new(0.0, 10.0, 0.0), true, None);
        assert_eq!(delay_of(&w, f[2]), Some(2 * STAGGER_MS));
        assert_eq!(goal(&w, f[0]), None);
    }
    // Case: move group to adds the extra wait for a controlled creature farther off.
    {
        let (mut w, f) = group(2, Vec3::new(0.0, 9.0, 0.0));
        group_move(&mut commands(&mut w), Vec3::new(0.0, 10.0, 0.0), true, None);
        assert_eq!(delay_of(&w, f[0]), Some(2 * STAGGER_MS));
        assert_eq!(delay_of(&w, f[1]), Some(3 * STAGGER_MS));
    }
    // Case: move group to waits a fifth while the controlled creature fights.
    {
        let (mut w, f) = group(1, Vec3::new(0.0, -20.0, 0.0));
        w.get_mut(f[0])
            .unwrap()
            .creature
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::InCombat);
        group_move(&mut commands(&mut w), Vec3::new(0.0, 10.0, 0.0), true, None);
        assert_eq!(delay_of(&w, f[0]), Some(STAGGER_MS));

        let (mut w, f) = group(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        w.get_mut(hero)
            .unwrap()
            .creature
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::InCombat);
        group_move(&mut commands(&mut w), Vec3::new(0.0, 10.0, 0.0), true, None);
        assert_eq!(delay_of(&w, f[0]), Some(STAGGER_MS / 5));
    }
    // Case: move group to leaves out the selected whose effects disable moving.
    {
        let (mut w, members) = party_of(3, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        select_all(&mut w);
        disable(&mut w, members[0], DISABLE_MOVEMENT);
        disable(&mut w, members[1], FLAG_DISABLE_INPUT);
        disable(&mut w, hero, FLAG_DISABLE_INPUT);
        group_move(&mut Functions::new(&mut w), Vec3::new(0.0, 10.0, 0.0), true, None);
        assert_eq!(ordered_delay(&w, members[0]), None, "held by its effect");
        assert_eq!(ordered_delay(&w, members[1]), None, "held by its effect");
        // Slot 2, the one mover left: min(3, 1) x 300 (of all four selected it would be 900); the movers' last
        // (itself) is farther from the point than the controlled creature (30 m to 10 m), so no extra.
        assert_eq!(ordered_delay(&w, members[2]), Some(300));
        assert!(ordered_delay(&w, hero).is_some(), "the controlled creature still goes");
    }
    // Case: move group to orders nobody when no mover is left.
    {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        select_all(&mut w);
        disable(&mut w, hero, DISABLE_MOVEMENT);
        disable(&mut w, members[0], FLAG_DISABLE_INPUT);
        group_move(&mut Functions::new(&mut w), Vec3::new(0.0, 10.0, 0.0), true, None);
        assert_eq!((ordered_delay(&w, hero), ordered_delay(&w, members[0])), (None, None));
    }
    // Case: move group to puts the groups extra wait by its last creature.
    {
        let (mut w, members) = party_of(2, Vec3::new(0.0, 8.0, 0.0));
        w.get_mut(members[1]).unwrap().position = Vec3::new(0.0, -5.0, 0.0);
        select_all(&mut w);
        assert_eq!(selection(&w).last(), Some(&members[1]));
        group_move(&mut Functions::new(&mut w), Vec3::new(0.0, 10.0, 0.0), true, None);
        let delay = |o: u32| {
            let c = w.get(o).unwrap();
            c.commands.front().map(|c| c.ints[MOVE_DELAY])
        };
        assert_eq!((delay(members[0]), delay(members[1])), (Some(300), Some(600)));
    }
    // Case: move group to swaps sides only behind.
    {
        let (mut w, _) = party_of(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        w.get_mut(hero).unwrap().position = Vec3::new(3.0, 0.0, 0.0);
        w.party_state.follow.since_flip = 1.0;
        group_move(&mut Functions::new(&mut w), Vec3::new(3.0, 0.0, 0.0), true, None);
        assert!(!w.party_state.follow.swapped, "its own spot");
        group_move(&mut Functions::new(&mut w), Vec3::new(3.0, -5.0, 0.0), true, None);
        assert!(w.party_state.follow.swapped, "behind it");
    }
}

/// When the player's move is given to a creature whose current command is a move to a location, the commands shall
/// immediately retarget that move in place to the new point, raising no event: made the player's, flag 1 the run, its
/// distance 0, flags 3 and 6 set (3 even for the same point), its start delay replaced; otherwise they shall queue a
/// new move at the back with the run, distance 0, flag 6 and the delay, not static, the player's, raising
/// PLAYER_COMMAND_ADDED on the creature, after commands.gda row 20's hard clear. [MoveToLocation 0x006ADF70:
/// 0x006ADF84, 0x006ADF95, 0x006ADFEE-0x006AE057, 0x006AE075]
#[test]
fn a_players_move_retargets_a_move_under_way_or_queues_one() {
    // Case: move to location retargets a current move in place.
    {
        let (mut w, f) = party(1, Vec3::ZERO);
        let id = following(&mut w, f[0]);
        let spot = east(&w, f[0]);
        click(&mut w, f[0], spot, true, 0);
        assert_eq!(current(&w, f[0]).id, id);
        assert_eq!(current(&w, f[0]).kind, MOVE_TO_LOCATION);
        assert!(queued(&w, f[0]).is_empty());
        assert!(w.next_given().is_none());
    }
    // Case: move to location gives the move the new point.
    {
        let (mut w, f) = party(1, Vec3::ZERO);
        following(&mut w, f[0]);
        let spot = east(&w, f[0]);
        click(&mut w, f[0], spot, true, 0);
        assert_eq!(
            current(&w, f[0]).location.map(|l| l.position),
            Some(Vec3::new(5.0, 0.0, 0.0))
        );
    }
    // Case: move to location makes the retargeted command the players.
    {
        let (mut w, f) = party(1, Vec3::ZERO);
        following(&mut w, f[0]);
        assert!(!current(&w, f[0]).player_issued);
        let spot = east(&w, f[0]);
        click(&mut w, f[0], spot, false, 0);
        assert!(current(&w, f[0]).player_issued);
    }
    // Case: move to location sets the run flag to its argument.
    {
        let (mut w, f) = party(1, Vec3::ZERO);
        following(&mut w, f[0]);
        let spot = east(&w, f[0]);
        click(&mut w, f[0], spot, true, 0);
        let c = current(&w, f[0]);
        assert!(c.flag(FLAG_RUN));
        assert_eq!(c.ints[0], 1);
        click(&mut w, f[0], spot, false, 0);
        let c = current(&w, f[0]);
        assert!(!c.flag(FLAG_RUN));
        assert_eq!(c.ints[0], 0);
    }
    // Case: move to location writes the distance over the follows.
    {
        let (mut w, f) = party(1, Vec3::ZERO);
        following(&mut w, f[0]);
        let spot = east(&w, f[0]);
        click(&mut w, f[0], spot, true, 0);
        assert_eq!(current(&w, f[0]).floats.first(), Some(&0.0));
    }
    // Case: move to location sets flag 3 even for the same point.
    {
        let (mut w, f) = party(1, Vec3::ZERO);
        following(&mut w, f[0]);
        let same = current(&w, f[0]).location.unwrap();
        assert!(!current(&w, f[0]).flag(FLAG_REGOAL));
        click(&mut w, f[0], same, true, 0);
        assert!(current(&w, f[0]).flag(FLAG_REGOAL));
    }
    // Case: move to location sets flag 6 to player issued.
    {
        let (mut w, f) = party(1, Vec3::ZERO);
        following(&mut w, f[0]);
        assert!(!current(&w, f[0]).flag(FLAG_PLAYER));
        let spot = east(&w, f[0]);
        click(&mut w, f[0], spot, true, 0);
        assert!(current(&w, f[0]).flag(FLAG_PLAYER));
    }
    // Case: move to location replaces the start delay.
    {
        let (mut w, f) = party(1, Vec3::ZERO);
        following(&mut w, f[0]);
        let spot = east(&w, f[0]);
        click(&mut w, f[0], spot, true, 600);
        assert_eq!(current(&w, f[0]).ints[MOVE_DELAY], 600);
        click(&mut w, f[0], spot, true, 0);
        assert_eq!(current(&w, f[0]).ints[MOVE_DELAY], 0);
    }
    // Case: move to location queues a new move otherwise.
    {
        let (mut w, f) = party(1, Vec3::ZERO);
        let spot = east(&w, f[0]);
        click(&mut w, f[0], spot, true, 600);
        let q = queued(&w, f[0]);
        assert_eq!(q.len(), 1);
        let m = &q[0];
        assert_eq!(m.kind, MOVE_TO_LOCATION);
        assert_eq!(m.location.map(|l| l.position), Some(Vec3::new(5.0, 0.0, 0.0)));
        assert!(m.flag(FLAG_RUN) && m.flag(FLAG_PLAYER) && !m.flag(crate::ai::in_way::FLAG_FOLLOW));
        assert_eq!((m.floats.first(), m.ints[MOVE_DELAY]), (Some(&0.0), 600));
        assert!(m.player_issued && !m.is_static);

        let wait = CommandData {
            kind: crate::game::commands::WAIT,
            floats: vec![1.0],
            ..CommandData::default()
        };
        let (mut w, f) = party(1, Vec3::ZERO);
        w.add_command(f[0], wait.clone());
        w.add_command(f[0], wait);
        w.start_next(f[0], None);
        let spot = east(&w, f[0]);
        click(&mut w, f[0], spot, false, 0);
        let o = w.get(f[0]).unwrap();
        assert!(o.current.is_none(), "the wait ended by the hard clear");
        assert_eq!(
            queued(&w, f[0]).iter().map(|c| c.kind).collect::<Vec<_>>(),
            vec![MOVE_TO_LOCATION]
        );
    }
    // Case: move to location raises player command added only when it queues.
    {
        let (mut w, f) = party(1, Vec3::ZERO);
        let spot = east(&w, f[0]);
        click(&mut w, f[0], spot, true, 0);
        let raised: Vec<(u32, i32)> = std::iter::from_fn(|| w.next_given())
            .map(|q| (q.event.target, q.event.kind))
            .collect();
        assert!(raised.contains(&(f[0], crate::game::commands::PLAYER_COMMAND_ADDED)));
        let (mut w, f) = party(1, Vec3::ZERO);
        following(&mut w, f[0]);
        let spot = east(&w, f[0]);
        click(&mut w, f[0], spot, true, 0);
        assert!(
            !std::iter::from_fn(|| w.next_given()).any(|q| q.event.kind == crate::game::commands::PLAYER_COMMAND_ADDED)
        );
    }
    // Case: move to location from a group move retargets the controlled creatures move.
    {
        let (mut w, _) = party(0, Vec3::ZERO);
        let hero = w.hero();
        let id = following(&mut w, hero);
        set_selection(&mut w, hero, false);
        group_move(&mut commands(&mut w), Vec3::new(0.0, 30.0, 0.0), true, None);
        let c = current(&w, hero);
        assert_eq!(c.id, id);
        assert_eq!(c.location.map(|l| l.position), Some(Vec3::new(0.0, 30.0, 0.0)));
        assert!(c.player_issued && c.flag(FLAG_PLAYER) && c.flag(FLAG_REGOAL));
        assert_eq!(c.floats.first(), Some(&0.0));
        assert!(queued(&w, hero).is_empty());
    }
    // Case: a move under way retargeted takes the new start delay with the new point (MoveToLocation 0x006ADF70,
    // SetInteger 0x006AE030).
    {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.add_command(
            c,
            CommandData {
                kind: MOVE_TO_LOCATION,
                ints: vec![0, 0, 300],
                ..CommandData::default()
            },
        );
        w.start_next(c, None);
        let spot = crate::game::commands::Location {
            area,
            position: Vec3::new(5.0, 0.0, 0.0),
            facing: 0.0,
            orientation: None,
        };
        issue_move(&mut Functions::new(&mut w), c, spot, true, true, 900);
        let current = w.get(c).unwrap().current.as_ref().unwrap();
        assert_eq!(current.ints[MOVE_DELAY], 900);
        assert_eq!(
            current.location.as_ref().map(|l| l.position),
            Some(Vec3::new(5.0, 0.0, 0.0))
        );
    }
}

/// When a move to a location is queued, the commands shall immediately hold a MoveToLocation to the place as vector 0
/// alone, with flag 1 and int 0 the run, float 0 the distance, the start delay, flags 6, 9 and 12 from their arguments
/// and no other flag set, filed in front or at the back as told, static and player-issued as told, a player's raising
/// PLAYER_COMMAND_ADDED on the creature, clearing by commands.gda's row 20 for override -1 (a queued non-static command
/// dropped, a static one kept) or by the override given; the click's move the player's with distance 0 and flag 12
/// clear, the follow's not the player's with distance 1e-6 and flag 12 set. [QueueMoveToLocation 0x0069EF30,
/// QueueNewCommand 0x0073D000, QueueCommand 0x0073CD10]
#[test]
fn a_queued_move_carries_what_it_was_given() {
    // Case: queue move to location queues a move to location.
    {
        let (mut w, f) = party(1, Vec3::ZERO);
        let spot = east(&w, f[0]);
        queue_move_to_location(&mut commands(&mut w), f[0], spot, plain_move());
        let q = queued(&w, f[0]);
        assert_eq!(q.len(), 1);
        assert_eq!(q[0].kind, MOVE_TO_LOCATION);
        assert_eq!(q[0].location.unwrap().position, Vec3::new(5.0, 0.0, 0.0));
    }
    // Case: queue move to location keeps the place as vector 0 alone.
    {
        let (mut w, f) = party(1, Vec3::ZERO);
        let spot = east(&w, f[0]);
        queue_move_to_location(&mut commands(&mut w), f[0], spot, plain_move());
        let c = &queued(&w, f[0])[0];
        assert_eq!(c.to_saved().data.vectors, vec![Vec3::new(5.0, 0.0, 0.0)]);
        assert_eq!(c.location.unwrap().turn(), None);
    }
    // Case: queue move to location keeps the run the distance and the delay.
    {
        let (mut w, f) = party(1, Vec3::ZERO);
        let spot = east(&w, f[0]);
        let m = QueuedMove {
            run: true,
            distance: 0.5,
            delay_ms: 250,
            ..plain_move()
        };
        queue_move_to_location(&mut commands(&mut w), f[0], spot, m);
        let c = &queued(&w, f[0])[0];
        assert!(c.flag(FLAG_RUN));
        assert_eq!(c.floats.first(), Some(&0.5));
        assert_eq!(c.ints[MOVE_DELAY], 250);
        let (mut w, f) = party(1, Vec3::ZERO);
        let spot = east(&w, f[0]);
        queue_move_to_location(&mut commands(&mut w), f[0], spot, plain_move());
        assert!(!queued(&w, f[0])[0].flag(FLAG_RUN));
    }
    // Case: queue move to location sets flags 6 9 and 12 from their arguments.
    {
        let (mut w, f) = party(1, Vec3::ZERO);
        let spot = east(&w, f[0]);
        let m = QueuedMove {
            player: true,
            pushed: true,
            follow: true,
            ..plain_move()
        };
        queue_move_to_location(&mut commands(&mut w), f[0], spot, m);
        let c = &queued(&w, f[0])[0];
        let set: Vec<usize> = (0..c.flags.len()).filter(|&i| c.flag(i)).collect();
        assert_eq!(
            set,
            vec![
                FLAG_PLAYER,
                crate::ai::in_way::FLAG_PUSHED,
                crate::ai::in_way::FLAG_FOLLOW
            ]
        );
        let (mut w, f) = party(1, Vec3::ZERO);
        let spot = east(&w, f[0]);
        queue_move_to_location(&mut commands(&mut w), f[0], spot, plain_move());
        let c = &queued(&w, f[0])[0];
        assert!((0..c.flags.len()).all(|i| !c.flag(i)));
    }
    // Case: queue move to location files it as queuenewcommand is told.
    {
        let wait = CommandData {
            kind: crate::game::commands::WAIT,
            ..CommandData::default()
        };
        let (mut w, f) = party(1, Vec3::ZERO);
        w.add_command(f[0], wait.clone());
        let spot = east(&w, f[0]);
        let m = QueuedMove {
            front: true,
            is_static: true,
            player_issued: true,
            ..plain_move()
        };
        queue_move_to_location(&mut commands(&mut w), f[0], spot, m);
        let q = queued(&w, f[0]);
        assert_eq!(
            q.iter().map(|c| c.kind).collect::<Vec<_>>(),
            vec![MOVE_TO_LOCATION, crate::game::commands::WAIT]
        );
        assert!(q[0].is_static && q[0].player_issued);
        let raised: Vec<(u32, i32)> = std::iter::from_fn(|| w.next_given())
            .map(|q| (q.event.target, q.event.kind))
            .collect();
        assert!(raised.contains(&(f[0], crate::game::commands::PLAYER_COMMAND_ADDED)));
        // At the back, not the player's: no event.
        let (mut w, f) = party(1, Vec3::ZERO);
        w.add_command(f[0], wait);
        let spot = east(&w, f[0]);
        queue_move_to_location(&mut commands(&mut w), f[0], spot, plain_move());
        let q = queued(&w, f[0]);
        assert_eq!(
            q.iter().map(|c| c.kind).collect::<Vec<_>>(),
            vec![crate::game::commands::WAIT, MOVE_TO_LOCATION]
        );
        assert!(!q[1].is_static && !q[1].player_issued);
        assert!(
            !std::iter::from_fn(|| w.next_given()).any(|q| q.event.kind == crate::game::commands::PLAYER_COMMAND_ADDED)
        );
    }
    // Case: queue move to location clears by its override.
    {
        let wait = |is_static| CommandData {
            kind: crate::game::commands::WAIT,
            is_static,
            ..CommandData::default()
        };
        let (mut w, f) = party(1, Vec3::ZERO);
        w.add_command(f[0], wait(false));
        w.add_command(f[0], wait(true));
        let spot = east(&w, f[0]);
        let m = QueuedMove {
            behaviour: -1,
            ..plain_move()
        };
        queue_move_to_location(&mut commands(&mut w), f[0], spot, m);
        let q = queued(&w, f[0]);
        assert_eq!(
            q.iter().map(|c| (c.kind, c.is_static)).collect::<Vec<_>>(),
            vec![(crate::game::commands::WAIT, true), (MOVE_TO_LOCATION, false)]
        );
        let (mut w, f) = party(1, Vec3::ZERO);
        w.add_command(f[0], wait(false));
        let spot = east(&w, f[0]);
        let m = QueuedMove {
            behaviour: 2,
            front: true,
            ..plain_move()
        };
        queue_move_to_location(&mut Functions::new(&mut w), f[0], spot, m);
        assert_eq!(
            queued(&w, f[0]).iter().map(|c| c.kind).collect::<Vec<_>>(),
            vec![MOVE_TO_LOCATION]
        );
    }
    // Case: queue move to location takes the clicks and the follows arguments.
    {
        let (mut w, f) = party(2, Vec3::ZERO);
        let spot = east(&w, f[0]);
        issue_move(&mut commands(&mut w), f[0], spot, true, true, 300);
        issue_move(&mut commands(&mut w), f[1], spot, true, false, 0);
        let click = &queued(&w, f[0])[0];
        assert!(click.player_issued && click.flag(FLAG_PLAYER) && !click.flag(crate::ai::in_way::FLAG_FOLLOW));
        assert_eq!((click.floats.first(), click.ints[MOVE_DELAY]), (Some(&0.0), 300));
        let follow = &queued(&w, f[1])[0];
        assert!(!follow.player_issued && !follow.flag(FLAG_PLAYER) && follow.flag(crate::ai::in_way::FLAG_FOLLOW));
        assert!(follow.flag(FLAG_RUN) && !follow.flag(crate::ai::in_way::FLAG_PUSHED));
        assert_eq!(follow.floats.first(), Some(&FOLLOW_MOVE_DISTANCE));
    }
    // Case: queue move to location is the players from a click not from the follow.
    {
        let (mut w, area) = world();
        let clicked = creature(&mut w, area, 1, Vec3::ZERO);
        let follower = creature(&mut w, area, 1, Vec3::new(1.0, 0.0, 0.0));
        /// Fixture: where both are sent.
        const SPOT: Vec3 = Vec3::new(5.0, 0.0, 0.0);
        let spot = crate::game::commands::Location {
            area,
            position: SPOT,
            facing: 0.0,
            orientation: None,
        };
        crate::game::party::follow::issue_move(&mut Functions::new(&mut w), clicked, spot, true, true, 0);
        crate::game::party::follow::issue_move(&mut Functions::new(&mut w), follower, spot, true, false, 0);
        let move_of = |w: &crate::world::World, o: u32| w.get(o).unwrap().commands.front().cloned().unwrap();
        assert!(move_of(&w, clicked).player_issued && move_of(&w, clicked).flag(FLAG_PLAYER));
        assert!(!move_of(&w, follower).player_issued && !move_of(&w, follower).flag(FLAG_PLAYER));
        let raised: Vec<(u32, i32)> = std::iter::from_fn(|| w.next_given())
            .map(|q| (q.event.target, q.event.kind))
            .collect();
        assert!(raised.contains(&(clicked, crate::game::commands::PLAYER_COMMAND_ADDED)));
        assert!(!raised.iter().any(|&(o, _)| o == follower));
    }
}

/// When the player clicks a move, the steering shall order nothing for a point under 0.1 m (0.01 squared) on the ground
/// from the last kept one within 1000 ms of it, keeping nothing; and otherwise keep the point and its time, and order
/// nothing more for a point under 0.1 m in 3-D of the controlled creature's walk's goal (its path's end, the origin for
/// a standing creature, so a click on its own spot moves it); an order shall run the controlled creature and each mover
/// whatever the run/walk toggle. [MoveToPoint 0x00764020: 0x0076404A, 0x0076406F, 0x00764108, 0x00764122, 0x00764131]
#[test]
fn a_click_repeated_or_on_the_walks_goal_orders_nothing() {
    // Case: move to point the same point within a second does nothing.
    {
        let (mut w, _) = group(1, Vec3::new(0.0, -20.0, 0.0));
        let p = Vec3::new(0.0, 10.0, 0.0);
        assert!(clicked(&mut w, p).is_some());
        w.now = REPEAT_WITHIN - 0.01;
        // 0.09 m off on the ground (0.0081 squared) and 5 m up: the same point.
        assert_eq!(clicked(&mut w, Vec3::new(0.09, 10.0, 5.0)), None);
        assert_eq!(w.party_state.follow.last_order, Some((0.0, p)));
    }
    // Case: move to point a new point or a second later is kept and ordered.
    {
        let (mut w, _) = group(1, Vec3::new(0.0, -20.0, 0.0));
        let p = Vec3::new(0.0, 10.0, 0.0);
        assert!(clicked(&mut w, p).is_some());
        // 0.2 m off within the second (0.04 squared, past the 0.01).
        w.now = 0.5;
        let q = Vec3::new(0.0, 10.2, 0.0);
        assert_eq!(clicked(&mut w, q).map(|g| g.1), Some(q));
        assert_eq!(w.party_state.follow.last_order, Some((0.5, q)));
        // The same point a second later.
        w.now = 0.5 + REPEAT_WITHIN;
        assert_eq!(clicked(&mut w, q).map(|g| g.1), Some(q));
        assert_eq!(w.party_state.follow.last_order, Some((0.5 + REPEAT_WITHIN, q)));
    }
    // Case: move to point a point at the walks goal orders nothing but is kept.
    {
        let (mut w, _) = group(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        let end = Vec3::new(0.0, 10.0, 0.0);
        w.party_state.motion.insert(
            hero,
            Motion {
                destination: end,
                direction: Vec2::new(0.0, 1.0),
            },
        );
        let near_end = Vec3::new(0.05, 10.0, 0.05);
        assert_eq!(clicked(&mut w, near_end), None);
        assert_eq!(w.party_state.follow.last_order, Some((0.0, near_end)));
        // Up 0.2 m: in three dimensions, past the 0.1 m.
        w.now = REPEAT_WITHIN;
        let above = Vec3::new(0.0, 10.0, SAME_DESTINATION * 2.0);
        assert_eq!(clicked(&mut w, above).map(|g| g.1), Some(above));
    }
    // Case: move to point a click runs whatever the toggle.
    {
        let (mut w, f) = group(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        w.party_state.run = false;
        assert_eq!(clicked(&mut w, Vec3::new(0.0, 10.0, 0.0)).map(|g| g.2), Some(true));
        let c = w.get(hero).unwrap().commands.front().unwrap().clone();
        assert!(c.flag(FLAG_RUN));
        assert_eq!(goal(&w, f[0]).map(|g| g.2), Some(true));
    }
    // Case: a move click on the spot still moves and tells the training.
    {
        use crate::scripting::machine::{Op, Script};
        use crate::scripting::value::Value;
        use std::sync::Arc;
        struct Tutorial(Arc<Script>);
        impl crate::scripting::events::Scripts for Tutorial {
            fn load(&mut self, name: &str) -> Option<Arc<Script>> {
                (name == crate::gui::tutorials::TUTORIAL_EVENT_SCRIPT).then(|| self.0.clone())
            }
        }
        let (mut w, f) = party(1, Vec3::new(0.0, 2.0, 0.0));
        let hero = w.hero();
        crate::game::party::selection::select_all(&mut w);
        w.interface.training_mode = 2;
        w.interface.tutorials.waiting = Some(crate::gui::tutorials::Waiting {
            step: 1,
            kind: TRAINING_MOVE,
            event: None,
        });
        // An idle creature has no path goal (B+0x30 zero, 0x00A62F30): it stands away from the origin, and the click is
        // there.
        w.get_mut(hero).unwrap().position = Vec3::new(3.0, 0.0, 0.0);
        let here = w.get(hero).unwrap().position;
        // SetLocalInt(hero, "moved", 1) (64): the tutorial script's mark.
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
        let mut functions = commands(&mut w);
        functions.scripts = Some(&mut scripts);
        move_click(&mut functions, here, None);
        assert!(goal(&w, f[0]).is_some());
        assert_eq!(w.get(hero).unwrap().locals.ints.get("moved"), Some(&1));
        // MoveToPoint answers 1 whatever it did (0x0076413D): the same click again, which the steering drops, still
        // tells the training.
        w.get_mut(hero).unwrap().locals.ints.remove("moved");
        w.get_mut(hero).unwrap().commands.clear();
        w.interface.tutorials.waiting = Some(crate::gui::tutorials::Waiting {
            step: 1,
            kind: TRAINING_MOVE,
            event: None,
        });
        let mut functions = commands(&mut w);
        functions.scripts = Some(&mut scripts);
        move_click(&mut functions, here, None);
        assert!(w.get(hero).unwrap().commands.is_empty(), "the repeat ordered nothing");
        assert_eq!(w.get(hero).unwrap().locals.ints.get("moved"), Some(&1));
    }
}

/// When the act button is released over walkable ground after a press (the press arming it whatever it held, the
/// release disarming it), with a living controlled creature, the explore mode shall immediately give the steering's
/// move, then raise ORDER_RECEIVED from the creature with no target (also for a click the steering drops), in this
/// order, then answer a training step waiting for 1073; a release with no press since shall only play the Click (row
/// 3); and with unwalkable ground, a dead controlled creature or none, it shall move nobody, raise no ORDER_RECEIVED
/// and answer no training step. [MoveCharacterToLocationMessage 0x0070C9A0, PreMoveCharacterToLocationMessage
/// 0x0070AAF0, MoveTo 0x0070BE80]
#[test]
fn a_move_click_moves_a_living_controlled_creature_then_tells_the_order_and_the_training() {
    // Case: move character to location an unarmed release only clicks.
    {
        let mut pressed = MovePressed::default();
        assert!(!pressed.release(), "unarmed: the Click, no move");
        assert!(!pressed.armed());
        // What it plays: `0070c9f6 PUSH 0x3` and the wide string at 0x00B05DAC.
        assert_eq!((CLICK_SOUND_INDEX, CLICK_SOUND), (3, "Click"));
    }
    // Case: move character to location the armed release disarms.
    {
        let mut pressed = MovePressed::default();
        pressed.press();
        assert!(pressed.release(), "armed: on to the move");
        assert!(!pressed.armed());
        assert!(!pressed.release(), "the second release: the Click");
        pressed.press();
        pressed.disarm();
        assert!(!pressed.release(), "disarmed by the input context: the Click");
    }
    // Case: pre move character to location a press arms whatever the byte held.
    {
        let mut pressed = MovePressed::default();
        pressed.press();
        assert!(pressed.armed(), "a press from clear arms");
        pressed.press();
        assert!(pressed.armed(), "a press from armed stays armed");
        assert!(pressed.release(), "the release after: on to the move");
        assert!(!pressed.armed());
    }
    // Case: pre move character to location a press after a disarm arms.
    {
        let mut pressed = MovePressed::default();
        pressed.press();
        pressed.disarm();
        pressed.press();
        assert!(pressed.release(), "re-armed: on to the move");
    }
    // Case: move character to location unwalkable ground is no move.
    {
        let at = Vec3::new(1.0, 2.0, 3.0);
        assert_eq!(move_destination(at, false), None);
        assert_eq!(move_destination(at, true), Some(at));
    }
    // Case: move character to location a dead creature tells the training nothing.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, 2.0, 0.0));
        let hero = w.hero();
        crate::game::party::selection::select_all(&mut w);
        w.set_dead_for_test(hero, true);
        assert!(!click_tells_the_training(&mut w, Vec3::new(0.0, 10.0, 0.0)));
        assert_eq!(goal(&w, hero), None);
        assert_eq!(goal(&w, f[0]), None);
    }
    // Case: move character to location no controlled creature does nothing.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, 2.0, 0.0));
        let hero = w.hero();
        w.party_state.selection.put(&[]);
        assert!(!click_tells_the_training(&mut w, Vec3::new(0.0, 10.0, 0.0)));
        assert_eq!(goal(&w, hero), None);
        assert_eq!(goal(&w, f[0]), None);
    }
    // Case: move character to location a living creature moves and tells the training.
    {
        let (mut w, f) = party(1, Vec3::new(0.0, 2.0, 0.0));
        let hero = w.hero();
        crate::game::party::selection::select_all(&mut w);
        let at = move_destination(Vec3::new(0.0, 10.0, 0.0), true).expect("walkable ground is the destination");
        assert!(click_tells_the_training(&mut w, at));
        assert_eq!(goal(&w, hero).map(|g| g.1), Some(at));
        assert!(goal(&w, f[0]).is_some());
    }
    // Case: move to no creature does nothing.
    {
        let (mut w, f) = group(1, Vec3::new(0.0, -20.0, 0.0));
        w.party_state.selection.put(&[]);
        let events = click_events(&mut w, Vec3::new(0.0, 10.0, 0.0));
        assert!(events.is_empty());
        assert_eq!(goal(&w, w.hero()), None);
        assert_eq!(goal(&w, f[0]), None);
    }
    // Case: move to a dead creature does nothing.
    {
        let (mut w, f) = group(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        w.set_dead_for_test(hero, true);
        let events = click_events(&mut w, Vec3::new(0.0, 10.0, 0.0));
        assert!(events.is_empty());
        assert_eq!(goal(&w, hero), None);
        assert_eq!(goal(&w, f[0]), None);
    }
    // Case: move to a living creature is moved to the point running.
    {
        let (mut w, _) = group(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        let p = Vec3::new(0.0, 10.0, 0.0);
        click_events(&mut w, p);
        let c = w.get(hero).unwrap().commands.front().unwrap().clone();
        assert_eq!(c.kind, MOVE_TO_LOCATION);
        assert_eq!(c.location.unwrap().position, p);
        assert!(c.flag(FLAG_PLAYER) && c.flag(FLAG_RUN));
    }
    // Case: move to the order is received even when the steering drops the click.
    {
        use crate::gui::explore_actions::ORDER_RECEIVED;
        let (mut w, _) = group(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        let p = Vec3::new(0.0, 10.0, 0.0);
        let received = (ORDER_RECEIVED, hero, crate::scripting::value::OBJECT_INVALID);
        assert!(click_events(&mut w, p).contains(&received));
        w.get_mut(hero).unwrap().commands.clear();
        w.get_mut(hero).unwrap().current = None;
        let again = click_events(&mut w, p);
        assert_eq!(goal(&w, hero), None, "the repeat ordered nothing");
        assert_eq!(again, [received]);
    }
    // Case: move to the move is queued before the order is received.
    {
        use crate::gui::explore_actions::ORDER_RECEIVED;
        let (mut w, _) = group(1, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        let kinds: Vec<i32> = click_events(&mut w, Vec3::new(0.0, 10.0, 0.0))
            .into_iter()
            .filter(|e| e.1 == hero || e.2 == hero)
            .map(|e| e.0)
            .collect();
        let added = kinds
            .iter()
            .position(|&k| k == crate::game::commands::PLAYER_COMMAND_ADDED);
        let received = kinds.iter().position(|&k| k == ORDER_RECEIVED);
        assert!(added.is_some() && received.is_some() && added < received, "{kinds:?}");
    }
}
