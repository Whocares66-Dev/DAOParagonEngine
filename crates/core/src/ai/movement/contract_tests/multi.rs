//! A walk through several places (`CSSubActionHandler::MoveToMultiLocations` 0x007A9BD0, sub-action 52, which
//! `CommandMoveToMultiLocations` 0x00673280 carries out): its first run, each run's walk and look-ahead, event 79 at a
//! place, the two paths (`CreateAlternatePath` 0x00A63240, `SelectPrimaryPath` 0x00A632C0, `AdoptAlternatePath`
//! 0x00A63210, `MovementPath::Free` 0x00A625B0), the path object's reset, its save, and its move update (0x007A9130).

use super::*;
use crate::ai::multi_move::{
    EVENT_REACHED, LOOP_FLAG, MOVE_AHEAD, MOVE_WALK, Mover as Walks, MultiMove, MultiMoveWalker, PASS_RADIUS,
    PLACES_FIRST_VECTOR, PathSlots, Points, SlotPath, deliver_reached, first_goals, reached_event,
};
use crate::game::commands::{CommandData, Location, MOVE_TO_POINTS, SUBACTION_MOVE_POINTS};

/// A place on the x axis.
fn x(v: f32) -> Vec3 {
    Vec3::new(v, 0.0, 0.0)
}

/// A MoveToPoints command through `places` on the x axis, the first place `first` (ints 1, 5 and 6), its loop flag.
fn points_command(places: &[f32], first: i32, looped: bool) -> CommandData {
    let mut flags = vec![false; LOOP_FLAG + 1];
    flags[LOOP_FLAG] = looped;
    CommandData {
        kind: MOVE_TO_POINTS,
        ints: vec![0, first, 0, 0, places.len() as i32, first, first],
        objects: vec![7],
        strings: vec!["s".into()],
        locations: places
            .iter()
            .map(|&p| Location {
                position: x(p),
                ..Location::default()
            })
            .collect(),
        flags,
        ..CommandData::default()
    }
}

/// A creature on a line walking at 0.4 a run, standing in for the move update: it walks to the goal and answers 1
/// within the radius and 0.05, as the exe's band, and takes the look-ahead's search as done at once.
struct Line {
    x: f32,
    slots: PathSlots<Vec<f32>>,
    reached: Vec<(usize, usize)>,
    aheads: Vec<f32>,
}

/// The line's step a run, metres.
const LINE_STEP: f32 = 0.4;
/// The band's own margin past the radius (`WithinBand` 0x007A3090: float 2 + 0.05).
const BAND_MARGIN: f32 = 0.05;

impl Line {
    fn new() -> Self {
        Line {
            x: 0.0,
            slots: PathSlots::new(Vec::new()),
            reached: Vec::new(),
            aheads: Vec::new(),
        }
    }
}

impl Walks for Line {
    type Path = Vec<f32>;
    fn slots(&mut self) -> &mut PathSlots<Vec<f32>> {
        &mut self.slots
    }
    fn here(&self) -> Vec3 {
        x(self.x)
    }
    fn move_update(&mut self, walk: &mut MultiMove, flags: u32) -> i32 {
        if flags == MOVE_AHEAD {
            self.aheads.push(walk.goal.x);
            self.slots.current().push(walk.goal.x);
            walk.searching = false;
            return 0;
        }
        walk.begun = true;
        walk.new_goal = false;
        walk.searching = false;
        let to = walk.goal.x - self.x;
        if to.abs() <= walk.radius + BAND_MARGIN {
            return 1;
        }
        self.x += LINE_STEP.min(to.abs()) * to.signum();
        0
    }
    fn place_stall(&mut self) {}
    fn raise_reached(&mut self, index: usize, count: usize) {
        self.reached.push((index, count));
    }
}

/// A walk through `places` on the line, its first run done.
fn on_line(places: &[f32], looped: bool) -> (MultiMove, Line) {
    let mut walk = MultiMove::new(places.iter().map(|&p| x(p)).collect(), 0, looped, 0.0, 0.0).unwrap();
    let mut line = Line::new();
    walk.first_run(&mut line, |p| p);
    (walk, line)
}

/// Runs until a run answers other than 0, at most `limit`: that answer.
fn run_to_end(walk: &mut MultiMove, line: &mut Line, limit: usize) -> Option<i32> {
    (0..limit).map(|_| walk.run(line)).find(|&a| a != 0)
}

/// One call of the move update as [`Script`] saw it.
#[derive(Clone, Debug, PartialEq)]
struct Call {
    flags: u32,
    goal: Vec3,
    ahead_from: Vec3,
    new_goal: bool,
    searching: bool,
    /// The alternate path was the current one (the primary holds 1.0, a fresh alternate nothing).
    on_alternate: bool,
}

/// A creature standing at `at`, its move update answering as scripted: the walk's (flags 7) from `walk_answers`, then 0,
/// leaving flag 4 as `flag4_after`; the look-ahead's (flags 9) from `ahead_answers`, then 0, setting flag 4 to
/// `ahead_flag4` where given.
struct Script {
    at: Vec3,
    slots: PathSlots<Vec<f32>>,
    walk_answers: Vec<i32>,
    ahead_answers: Vec<i32>,
    flag4_after: bool,
    ahead_flag4: Option<bool>,
    calls: Vec<Call>,
    reached: Vec<(usize, usize)>,
    placed: Option<Vec3>,
}

impl Script {
    fn new(at: f32) -> Self {
        Script {
            at: x(at),
            slots: PathSlots::new(vec![1.0]),
            walk_answers: Vec::new(),
            ahead_answers: Vec::new(),
            flag4_after: false,
            ahead_flag4: None,
            calls: Vec::new(),
            reached: Vec::new(),
            placed: None,
        }
    }

    fn aheads(&self) -> Vec<&Call> {
        self.calls.iter().filter(|c| c.flags == MOVE_AHEAD).collect()
    }
}

impl Walks for Script {
    type Path = Vec<f32>;
    fn slots(&mut self) -> &mut PathSlots<Vec<f32>> {
        &mut self.slots
    }
    fn here(&self) -> Vec3 {
        self.at
    }
    fn move_update(&mut self, walk: &mut MultiMove, flags: u32) -> i32 {
        let on_alternate = self.slots.current().is_empty();
        let (goal, ahead_from, new_goal, searching) = (walk.goal, walk.ahead_from, walk.new_goal, walk.searching);
        self.calls.push(Call {
            flags,
            goal,
            ahead_from,
            new_goal,
            searching,
            on_alternate,
        });
        let next = |answers: &mut Vec<i32>| if answers.is_empty() { 0 } else { answers.remove(0) };
        if flags == MOVE_AHEAD {
            if let Some(f) = self.ahead_flag4 {
                walk.searching = f;
            }
            return next(&mut self.ahead_answers);
        }
        walk.begun = true;
        walk.new_goal = false;
        walk.searching = self.flag4_after;
        next(&mut self.walk_answers)
    }
    fn place_stall(&mut self) {
        self.placed = Some(self.at);
    }
    fn raise_reached(&mut self, index: usize, count: usize) {
        self.reached.push((index, count));
    }
}

/// A walk through `places` on the x axis, its first run done, for a scripted creature at `at`.
fn script(places: &[f32], looped: bool, at: f32) -> (MultiMove, Script) {
    let mut walk = MultiMove::new(places.iter().map(|&p| x(p)).collect(), 0, looped, 0.0, 0.0).unwrap();
    let mut s = Script::new(at);
    walk.first_run(&mut s, |p| p);
    (walk, s)
}

/// When a walk through places is made from its command, the multi-place walk shall immediately take every place, start
/// at the one asked and keep the loop flag. [CommandMoveToMultiLocations 0x00673280: int 1, flag 15; a command with no
/// places makes none]
#[test]
fn a_walk_starts_at_the_asked_place_and_keeps_its_loop() {
    let p = Points::of(&points_command(&[0.0, 1.0, 2.0], 2, true), 2).expect("a walk");
    assert_eq!((p.walk.places.len(), p.walk.current, p.walk.looped), (3, 2, true));
    let p = Points::of(&points_command(&[0.0, 1.0, 2.0], 0, false), 2).expect("a walk");
    assert_eq!((p.walk.current, p.walk.looped), (0, false));
    assert!(Points::of(&CommandData::default(), 2).is_none());
}

/// When a walk through n places reaches place i before the last, the multi-place walk shall immediately run event 79 on
/// the creature with (i, n). [MoveToMultiLocations 0x007A9BD0: 0x007AA0F7-0x007AA121; at the last place it ends with
/// the move update's answer, no event, 0x007A9E5D]
#[test]
fn a_walk_tells_the_script_at_each_place_but_the_last_and_ends_at_the_last() {
    let (mut walk, mut line) = on_line(&[3.0, 6.0, 9.0], false);
    assert_eq!(run_to_end(&mut walk, &mut line, 200), Some(1));
    assert_eq!(line.reached, vec![(0, 3), (1, 3)]);
    assert!(
        (line.x - 9.0).abs() <= LINE_STEP + BAND_MARGIN,
        "the creature ends at the last place, at {}",
        line.x
    );
    // The event: 0x4F on the creature, int 0 the place and int 1 the count.
    let e = reached_event(7, 1, 3);
    assert_eq!(
        (e.kind, e.creator, e.data.ints().to_vec()),
        (EVENT_REACHED, 7, vec![1, 3])
    );
}

/// When places are reached, the multi-place walk shall run each one's event 79 before the delivery returns, in this
/// order: the order reached, each from and to the creature. [MoveToMultiLocations 0x007A9BD0: 0x007AA0F7-0x007AA121]
#[test]
fn each_place_reached_runs_its_event_at_once_in_order() {
    let mut run = Vec::new();
    deliver_reached(vec![(0, 3), (1, 3)], 42, |event| run.push(event));
    assert_eq!(
        run.len(),
        2,
        "run before the delivery returned, none left for a later pass"
    );
    for (i, event) in run.iter().enumerate() {
        assert_eq!(
            (event.creator, event.target, event.data.ints().to_vec()),
            (42, 42, vec![i as i32, 3])
        );
    }
}

/// When a looped walk reaches its last place, the multi-place walk shall immediately run event 79 there too and make the
/// first place the next, never ending. [MoveToMultiLocations 0x007A9BD0: 0x007AA13C-0x007AA142]
#[test]
fn a_loop_goes_round_and_never_ends() {
    let (mut walk, mut line) = on_line(&[2.0, 4.0], true);
    assert_eq!(run_to_end(&mut walk, &mut line, 300), None);
    assert!(line.reached.len() >= 4, "{:?}", line.reached);
    assert_eq!(line.reached[..4], [(0, 2), (1, 2), (0, 2), (1, 2)]);
    let (mut walk, mut s) = script(&[5.0, 10.0], true, 10.0);
    walk.current = 1;
    assert_eq!(walk.run(&mut s), 0);
    assert_eq!((s.reached.clone(), walk.current), (vec![(1, 2)], 0));
}

/// While the creature walks to a place, the multi-place walk shall search the way on from it to the next, so that at the
/// place the searched path is walked with no search to wait for. [MoveToMultiLocations 0x007A9BD0; CreateAlternatePath
/// 0x00A63240]
#[test]
fn the_next_leg_is_searched_before_the_place_is_reached() {
    let (mut walk, mut line) = on_line(&[5.0, 10.0, 15.0], false);
    while line.reached.is_empty() {
        assert_eq!(walk.run(&mut line), 0);
    }
    assert_eq!(line.aheads.first(), Some(&10.0));
    assert!(
        !walk.searching,
        "the searched path is walked as it is, no new search is due"
    );
}

/// When a walk through places runs first, the multi-place walk shall immediately place the standing count, set flags 3,
/// 4 and 14, make the goals and free the alternate. [MoveToMultiLocations 0x007A9BD0: 0x007A9C9C (vector 2 the
/// creature's place), 0x007A9CA1, 0x007A9D32, 0x007A9DB0]
#[test]
fn the_first_run_places_the_count_sets_its_flags_and_makes_the_goals() {
    let (_, s) = script(&[5.0, 10.0], false, 2.0);
    assert_eq!(s.placed, Some(x(2.0)));
    let mut walk = MultiMove::new(vec![x(5.0), x(10.0)], 0, false, 0.0, 0.0).unwrap();
    let mut s = Script::new(0.0);
    s.slots.create_alternate_path();
    walk.first_run(&mut s, |p| p + x(1.0));
    assert!(walk.new_goal && walk.searching && walk.ahead_ready);
    assert_eq!(walk.places, vec![x(6.0), x(11.0)]);
    assert!(!s.slots.has_alternate_path());
    assert_eq!(s.slots.current(), &vec![1.0], "the primary current");
    // Over a real walker: an earlier walk's place left in vector 2 is replaced, so a creature that then stands is counted
    // from its first walk part and fails after more than 1,000 ms of 100 ms updates, the eleventh.
    let here = x(2.0);
    let (mut w, mut walker, mut slots) = (
        World::default(),
        MovementController::<()>::default(),
        PathSlots::new(SlotPath::default()),
    );
    let mut stall = crate::game::combat::melee_ring::Stall::default();
    stall.placed(Vec2::new(40.0, 0.0));
    let mut mover = MultiMoveWalker {
        world: &mut w,
        ctx: walk_context(&nowhere),
        object: 1,
        here,
        walker: &mut walker,
        stall: &mut stall,
        slots: &mut slots,
        ms: 100.0,
        met: false,
        reached: Vec::new(),
    };
    two_places().first_run(&mut mover, |p| p);
    stall.restart();
    assert_eq!((0..100).position(|_| stall.stood(here.xy(), 100.0, true, 2)), Some(10));
}

/// When a walk through places runs first, the multi-place walk shall make each place's goal from floats 0 and 1 as the
/// data holds them, before they are clamped. [MoveToMultiLocations 0x007A9BD0: 0x007A9CC6, 0x007A9CD3, ClampRangeFloats
/// at 0x007A9D53; PlainApproachGoal 0x007A31C0]
#[test]
fn the_first_goals_take_the_floats_before_they_are_clamped() {
    let mut w = World::default();
    let grid = WalkGrid::new(Grid {
        columns: 20,
        rows: 20,
        cell_size: 0.5,
        padding: 0.25,
        cells: vec![0; 400],
        heights: vec![0; 400],
        ..Default::default()
    });
    w.set_walk_grid(
        crate::scripting::value::OBJECT_INVALID,
        grid,
        Arc::new(crate::world::objects::walk_patch::test_types::OneType::default()),
    );
    let ctx = walk_context(&nowhere);
    let places = [x(5.0)];
    // A float 1 below 0 puts the goal on the far side of the place, where no spot is safe.
    assert_eq!(
        first_goals(&mut w, &ctx, 1, Vec2::ZERO, &places, (1.0, -2.0)),
        vec![x(7.0)]
    );
    assert_eq!(
        first_goals(&mut w, &ctx, 1, Vec2::ZERO, &places, (1.0, 2.0)),
        vec![x(3.0)]
    );
}

/// When a walk through places is made, the multi-place walk shall make its arrival radius float 0 less float 1 after they
/// are clamped, never below 0. [MoveToMultiLocations 0x007A9BD0: 0x007A9D58-0x007A9DAB]
#[test]
fn the_arrival_radius_is_the_clamped_most_less_least() {
    struct Case {
        name: &'static str,
        most: f32,
        least: f32,
        radius: f32,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "3 less 1", most: 3.0, least: 1.0, radius: 2.0 },
        Case { name: "inverted: 0", most: 1.0, least: 3.0, radius: 0.0 },
        Case { name: "0.5 less 2: 0", most: 0.5, least: 2.0, radius: 0.0 },
        Case { name: "both below 0", most: -1.0, least: -2.0, radius: 0.0 },
        Case { name: "a least below 0", most: 2.0, least: -1.0, radius: 2.0 },
    ];
    for case in cases {
        let radius = MultiMove::new(vec![x(1.0)], 0, false, case.most, case.least)
            .unwrap()
            .radius;
        assert_eq!(radius, case.radius, "{}", case.name);
    }
}

/// When a walk through places runs, the multi-place walk shall immediately make vector 1 the current place and run the
/// move update with flags 7. [MoveToMultiLocations 0x007A9BD0: 0x007A9E1B-0x007A9E46]
#[test]
fn each_run_walks_to_the_current_place_with_flags_7() {
    let (mut walk, mut s) = script(&[5.0, 10.0, 15.0], false, 0.0);
    walk.current = 1;
    walk.run(&mut s);
    assert_eq!((s.calls[0].flags, s.calls[0].goal), (MOVE_WALK, x(10.0)));
}

/// When the move update answers at the last place or with flag 4 still set, the multi-place walk shall immediately
/// answer it, raising no event and looking nowhere ahead. [MoveToMultiLocations 0x007A9BD0: 0x007A9E5D, 0x007A9E68,
/// 0x007A9F4D: an answer other than 0 frees the alternate]
#[test]
fn the_last_place_or_a_search_going_on_answers_the_move_updates_answer() {
    struct Case {
        name: &'static str,
        at: f32,
        current: usize,
        flag4_after: bool,
        answers: &'static [i32],
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "the last place", at: 10.0, current: 1, flag4_after: false, answers: &[0, 1] },
        Case { name: "still searching, on its place", at: 5.0, current: 0, flag4_after: true, answers: &[0, -9] },
    ];
    for case in cases {
        let (mut walk, mut s) = script(&[5.0, 10.0], false, case.at);
        walk.current = case.current;
        s.flag4_after = case.flag4_after;
        s.slots.create_alternate_path();
        s.slots.select_primary_path();
        s.walk_answers = case.answers.to_vec();
        assert_eq!(walk.run(&mut s), 0, "{}", case.name);
        assert!(s.slots.has_alternate_path(), "{}: 0 keeps it", case.name);
        assert_eq!(walk.run(&mut s), case.answers[1], "{}", case.name);
        assert!(!s.slots.has_alternate_path(), "{}", case.name);
        assert!(s.reached.is_empty() && s.aheads().is_empty(), "{}", case.name);
        assert_eq!(walk.current, case.current, "{}", case.name);
    }
}

/// When a walk that goes on comes within max(the radius, 1.5) of its place, the multi-place walk shall immediately take
/// the place as reached. [MoveToMultiLocations 0x007A9BD0: 0x007A9EC0]
#[test]
fn a_walk_that_goes_on_arrives_within_the_pass_radius() {
    struct Case {
        name: &'static str,
        place: f32,
        most: f32,
        reached: bool,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "just within 1.5", place: PASS_RADIUS - 0.1, most: 0.0, reached: true },
        Case { name: "just past 1.5", place: PASS_RADIUS + 0.1, most: 0.0, reached: false },
        Case { name: "a radius of 3 kept", place: 2.5, most: 3.0, reached: true },
    ];
    for case in cases {
        let mut walk = MultiMove::new(vec![x(case.place), x(10.0)], 0, false, case.most, 0.0).unwrap();
        let mut s = Script::new(0.0);
        walk.first_run(&mut s, |p| p);
        walk.run(&mut s);
        assert_eq!(s.reached == [(0, 2)], case.reached, "{}", case.name);
    }
}

/// If the move update answers other than 0 before the last place, then the multi-place walk shall immediately run event 79
/// for the place, however far, and go on to the next. [MoveToMultiLocations 0x007A9BD0: 0x007A9ED8-0x007AA0C3]
#[test]
fn a_failed_move_update_raises_the_event_and_goes_on() {
    let (mut walk, mut s) = script(&[10.0, 20.0, 30.0], false, 0.0);
    s.walk_answers = vec![-4];
    assert_eq!(walk.run(&mut s), 0);
    assert_eq!((s.reached.clone(), walk.current), (vec![(0, 3)], 1));
    assert!(s.aheads().is_empty());
}

/// When a place is reached with the move update's 0, the multi-place walk shall immediately adopt an alternate in use,
/// flag 4 set to flag 14, else set flags 3 and 4 to search afresh. [MoveToMultiLocations 0x007A9BD0:
/// 0x007AA158-0x007AA1C8; int 6 the new place; a failure adopts nothing]
#[test]
fn at_a_place_the_searched_alternate_is_adopted_or_the_next_searched_afresh() {
    let (mut walk, mut s) = script(&[5.0, 10.0, 15.0], false, 5.0);
    s.slots.create_alternate_path();
    s.slots.current().push(2.0);
    s.slots.select_primary_path();
    walk.ahead = 1;
    walk.ahead_ready = false;
    walk.searching = true;
    walk.new_goal = false;
    assert_eq!(walk.run(&mut s), 0);
    assert_eq!(
        (s.slots.primary().clone(), s.slots.current().clone()),
        (vec![2.0], vec![2.0])
    );
    assert!(!s.slots.has_alternate_path());
    assert!(!walk.searching && !walk.new_goal, "flag 4 is flag 14");
    assert_eq!((walk.current, walk.ahead), (1, 1));
    // No alternate in use: searched afresh.
    let (mut walk, mut s) = script(&[5.0, 10.0, 15.0], false, 5.0);
    assert_eq!(walk.run(&mut s), 0);
    assert!(walk.new_goal && walk.searching);
    assert_eq!((walk.current, walk.ahead), (1, 1));
    // A failure: the alternate is not adopted.
    let (mut walk, mut s) = script(&[5.0, 10.0, 15.0], false, 0.0);
    s.slots.create_alternate_path();
    s.slots.current().push(2.0);
    s.slots.select_primary_path();
    s.walk_answers = vec![-4];
    assert_eq!(walk.run(&mut s), 0);
    assert!(s.slots.has_alternate_path(), "not adopted after a failure");
    assert_eq!(s.slots.primary(), &vec![1.0]);
    assert!(walk.new_goal && walk.searching);
    assert_eq!((walk.current, walk.ahead), (1, 1));
}

/// While a creature walks to a place, the multi-place walk shall search ahead on the alternate with flags 9 from that
/// place to the next, flag 3 set. [MoveToMultiLocations 0x007A9BD0: 0x007A9FA1-0x007A9FD2, 0x007A9FE0-0x007AA05D;
/// vector 4 the current place; a loop wraps]
#[test]
fn a_fresh_look_ahead_searches_to_the_next_place_on_the_alternate() {
    let (mut walk, mut s) = script(&[5.0, 10.0, 15.0], false, 0.0);
    walk.ahead_ready = false;
    assert_eq!(walk.run(&mut s), 0);
    let a = s.aheads();
    assert_eq!(a.len(), 1);
    assert_eq!((a[0].flags, a[0].goal, a[0].ahead_from), (MOVE_AHEAD, x(10.0), x(5.0)));
    assert!(a[0].new_goal && a[0].searching && a[0].on_alternate);
    assert_eq!((walk.ahead, walk.ahead_from), (1, x(5.0)));
    assert!(!s.calls[0].on_alternate, "the walk's own update on the primary");
    // A loop's look-ahead wraps to the first place.
    let (mut walk, mut s) = script(&[5.0, 10.0], true, 0.0);
    walk.current = 1;
    walk.ahead = 1;
    walk.run(&mut s);
    assert_eq!((s.aheads()[0].goal, walk.ahead), (x(5.0), 0));
}

/// When the look-ahead stands on the place before the current, the multi-place walk shall search again without flag 3
/// only while flag 14 is set. [MoveToMultiLocations 0x007A9BD0: 0x007A9F29-0x007A9F47; any other look-ahead, or past a
/// walk's last place (0x007A9FD6), searches nothing]
#[test]
fn a_pending_look_ahead_searches_again_only_with_flag_14() {
    struct Case {
        name: &'static str,
        places: &'static [f32],
        looped: bool,
        current: usize,
        ahead: usize,
        ready: bool,
        searched: Option<f32>,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "the place before, flag 14 set", places: &[5.0, 10.0, 15.0], looped: false, current: 0, ahead: 1, ready: true, searched: Some(10.0) },
        Case { name: "the place before, flag 14 clear", places: &[5.0, 10.0, 15.0], looped: false, current: 0, ahead: 1, ready: false, searched: None },
        Case { name: "a loop: the place before 0 is the last", places: &[5.0, 10.0], looped: true, current: 1, ahead: 0, ready: true, searched: Some(5.0) },
        Case { name: "any other look-ahead", places: &[5.0, 10.0, 15.0], looped: false, current: 0, ahead: 2, ready: true, searched: None },
        Case { name: "at a walk's last place", places: &[5.0, 10.0], looped: false, current: 1, ahead: 1, ready: true, searched: None },
    ];
    for case in cases {
        let (mut walk, mut s) = script(case.places, case.looped, 0.0);
        (walk.current, walk.ahead, walk.ahead_ready) = (case.current, case.ahead, case.ready);
        assert_eq!(walk.run(&mut s), 0, "{}", case.name);
        let a = s.aheads();
        assert_eq!(a.first().map(|c| c.goal.x), case.searched, "{}", case.name);
        if case.searched.is_some() {
            assert!(!a[0].new_goal && a[0].searching, "{}: no flag 3", case.name);
        }
    }
}

/// When the look-ahead's search answers, the multi-place walk shall answer 0; on 0 it shall set flag 14 to flag 4, clear
/// flag 4 and select the primary, else leave the alternate current and in use. [MoveToMultiLocations 0x007A9BD0:
/// 0x007AA062-0x007AA0AC]
#[test]
fn the_look_aheads_answer_keeps_flag_4_in_flag_14_or_leaves_the_alternate_current() {
    let (mut walk, mut s) = script(&[5.0, 10.0, 15.0], false, 0.0);
    s.ahead_answers = vec![-9];
    assert_eq!(walk.run(&mut s), 0);
    assert!(s.slots.current().is_empty(), "the alternate is current");
    assert!(s.slots.has_alternate_path());
    for still in [true, false] {
        let (mut walk, mut s) = script(&[5.0, 10.0, 15.0], false, 0.0);
        s.ahead_flag4 = Some(still);
        assert_eq!(walk.run(&mut s), 0);
        assert_eq!((walk.ahead_ready, walk.searching), (still, false));
        assert_eq!(s.slots.current(), &vec![1.0]);
        assert!(s.slots.has_alternate_path());
    }
}

/// When a walk through places is saved, the multi-place walk shall write sub-action 52: the command's data, its own
/// fields over it, core byte 0, untimed, flag 0 cleared. [AddSubAction 0x0073D4D0 from MoveToPointsStart 0x007457C0;
/// SubAction::Write 0x00743C70; SubAction 0x00742120; int 2 the start's mode]
#[test]
fn a_walk_is_saved_as_its_sub_action() {
    let command = points_command(&[5.0, 10.0, 15.0], 0, false);
    let (mut walk, _) = MultiMove::of_command(&command).expect("a walk");
    assert_eq!(walk.saved(&command, 0).kind, SUBACTION_MOVE_POINTS);
    let mut line = Line::new();
    walk.first_run(&mut line, |p| p);
    while line.reached.is_empty() {
        assert_eq!(walk.run(&mut line), 0);
    }
    let saved = walk.saved(&command, 1);
    assert_eq!(saved.kind, SUBACTION_MOVE_POINTS);
    assert!(!saved.flag, "AddSubAction's core byte, 0");
    assert_eq!(
        (
            saved.length_ms,
            saved.elapsed_ms,
            saved.last_ms,
            saved.interruptable,
            saved.delay_ms
        ),
        (0, 0, 0, 0, 0)
    );
    let ints = saved.data.ints();
    assert_eq!(
        (ints[2], ints[4], ints[5], ints[6]),
        (1, 3, 1, walk.ahead as i32),
        "mode, count, place, look-ahead"
    );
    assert_eq!(
        (saved.data.objects().to_vec(), saved.data.strings().to_vec()),
        (vec![7], vec!["s".to_string()]),
        "the command's data kept"
    );
    assert!(saved.data.is_flag_set(0) && !saved.data.is_flag_set(LOOP_FLAG));
    assert_eq!(
        (saved.data.floats()[2], saved.data.vectors()[1]),
        (walk.radius, walk.goal)
    );
    assert_eq!(saved.data.vectors()[PLACES_FIRST_VECTOR..], walk.places[..]);
    let flags = crate::game::carry_out::saved_subaction_flags(saved.kind, saved.data.flags());
    assert_eq!(flags[0], 0, "set up again on a load");
}

/// When a saved walk through places is loaded, the multi-place walk shall walk on from the place it was walking to (int
/// 5), with the start's mode. [SubAction::Read; MoveToMultiLocations 0x007A9BD0]
#[test]
fn a_loaded_walk_resumes_at_its_place() {
    let command = points_command(&[5.0, 10.0, 15.0], 0, false);
    let (mut walk, _) = MultiMove::of_command(&command).expect("a walk");
    let mut line = Line::new();
    walk.first_run(&mut line, |p| p);
    while line.reached.is_empty() {
        assert_eq!(walk.run(&mut line), 0);
    }
    let list = crate::game::carry_out::sub_actions::loaded(&command, vec![walk.saved(&command, 1)]);
    let Some(crate::game::carry_out::SubAction::MoveToMultiLocations(back)) = list.first().map(|e| &e.action) else {
        panic!("the walk through places comes back as its step");
    };
    assert_eq!((back.points.walk.current, back.points.mode), (1, 1));
}

/// Two slots with plain paths: the primary walking `primary` from index 1, the alternate (created and current)
/// `alternate` from index 1.
fn two_slots(primary: Vec<Vec3>, alternate: Vec<Vec3>) -> PathSlots<SlotPath> {
    let mut slots = PathSlots::new(SlotPath {
        path: primary,
        next: 1,
        ..SlotPath::default()
    });
    slots.create_alternate_path();
    slots.current().path = alternate;
    slots.current().next = 1;
    slots
}

/// When an alternate path is created, the multi-place walk shall immediately put it in use and make it current, fresh
/// where none was, kept as it is where one was. [internal; CreateAlternatePath 0x00A63240: 0x00A63268;
/// MovementPath::MovementPath 0x00A62B20; Reset 0x00A62890]
#[test]
fn creating_an_alternate_puts_it_in_use_and_current() {
    let fresh = SlotPath::default();
    assert!(fresh.path.is_empty() && fresh.next == 0 && fresh.search.is_none() && fresh.blocked == Blocked::Clear);
    let primary = SlotPath {
        path: vec![Vec3::ZERO, Vec3::X],
        next: 1,
        blocked: Blocked::Repath,
        ..Default::default()
    };
    let mut slots = PathSlots::new(primary);
    assert!(!slots.has_alternate_path());
    slots.create_alternate_path();
    assert!(slots.has_alternate_path());
    let made = slots.current();
    assert!(made.path.is_empty() && made.search.is_none());
    assert_eq!((made.next, made.blocked), (0, Blocked::Clear));
    made.path.push(Vec3::Y);
    made.next = 2;
    assert_eq!(
        (slots.primary().path.clone(), slots.primary().next),
        (vec![Vec3::ZERO, Vec3::X], 1),
        "written to the alternate"
    );
    slots.select_primary_path();
    assert_eq!(slots.current().path, vec![Vec3::ZERO, Vec3::X]);
    slots.create_alternate_path();
    assert_eq!(
        (slots.current().path.clone(), slots.current().next),
        (vec![Vec3::Y], 2),
        "one already there is kept"
    );
    slots.create_alternate_path();
    assert_eq!(
        (slots.current().path.clone(), slots.has_alternate_path()),
        (vec![Vec3::Y], true),
        "twice: nothing"
    );
}

/// When the primary path is selected, the multi-place walk shall immediately make it current, the alternate kept with its
/// waypoints and still in use. [internal; SelectPrimaryPath 0x00A632C0]
#[test]
fn selecting_the_primary_keeps_the_alternate_in_use() {
    let primary = vec![Vec3::ZERO, Vec3::X];
    let ahead = vec![x(2.0), x(3.0)];
    let mut slots = two_slots(primary.clone(), ahead.clone());
    slots.select_primary_path();
    assert_eq!(slots.current().path, primary);
    slots.current().next = 0;
    assert_eq!(slots.primary().next, 0, "the current path is the primary");
    assert!(slots.has_alternate_path());
    slots.select_primary_path();
    assert_eq!(slots.current().path, primary, "again: nothing");
    slots.create_alternate_path();
    assert_eq!((slots.current().path.clone(), slots.current().next), (ahead, 1));
    let mut lone = PathSlots::new(vec![1, 2]);
    lone.select_primary_path();
    assert_eq!((lone.current().clone(), lone.has_alternate_path()), (vec![1, 2], false));
}

/// When the alternate is adopted, the multi-place walk shall immediately make it the primary and current with its
/// waypoints and index, and leave the old primary emptied in the alternate slot, not in use. [internal;
/// AdoptAlternatePath 0x00A63210; MovementPath::Free 0x00A625B0; Reset 0x00A62890]
#[test]
fn adopting_the_alternate_makes_it_the_primary() {
    let ahead = vec![x(2.0), x(3.0)];
    let mut slots = two_slots(vec![Vec3::ZERO, Vec3::X, x(2.0)], ahead.clone());
    slots.adopt_alternate_path();
    assert_eq!((slots.primary().path.clone(), slots.primary().next), (ahead.clone(), 1));
    assert_eq!(slots.current().path, ahead);
    assert!(!slots.has_alternate_path(), "not adopted again until a new look-ahead");
    slots.create_alternate_path();
    let freed = slots.current();
    assert!(
        freed.path.is_empty() && freed.next == 0 && freed.search.is_none(),
        "none of the old route"
    );
    freed.path.push(x(9.0));
    assert_eq!(slots.current().path, vec![x(9.0)]);
    assert_eq!(
        (slots.primary().path.clone(), slots.primary().next),
        (ahead, 1),
        "the adopted primary as it was"
    );
    // A fresh alternate adopted has no waypoint index.
    let mut slots = PathSlots::new(SlotPath {
        path: vec![Vec3::ZERO, Vec3::X],
        next: 1,
        ..SlotPath::default()
    });
    slots.create_alternate_path();
    slots.adopt_alternate_path();
    assert_eq!(slots.primary().next, 0);
}

/// When the alternate is freed, the multi-place walk shall immediately take it out of use, the primary current and
/// untouched; freeing none changes nothing. [internal; MovementPath::Free 0x00A625B0: 0x00A625B9; HasAlternatePath
/// 0x007A23A0: 0x007A23AA]
#[test]
fn freeing_the_alternate_takes_it_out_of_use() {
    let mut slots = PathSlots::new(vec![1, 2]);
    slots.free_alternate();
    assert_eq!(
        (
            slots.has_alternate_path(),
            slots.primary().clone(),
            slots.current().clone()
        ),
        (false, vec![1, 2], vec![1, 2])
    );
    slots.create_alternate_path();
    slots.current().push(3);
    assert!(
        slots.has_alternate_path() && slots.has_alternate_path(),
        "asking twice changes nothing"
    );
    assert_eq!(slots.current(), &vec![3]);
    slots.free_alternate();
    slots.free_alternate();
    assert_eq!(
        (
            slots.has_alternate_path(),
            slots.primary().clone(),
            slots.current().clone()
        ),
        (false, vec![1, 2], vec![1, 2])
    );
}

/// A walker halfway along a three-point path whose search has answered 1 over an open grid.
fn walker_with_found_search(grid: &WalkGrid) -> MovementController {
    let mut search = None;
    let (a, b) = (grid.centre(10, 2).xy(), grid.centre(10, 17).xy());
    let answer = grid
        .request(
            &mut search,
            a,
            b,
            Mover::default(),
            Some(0),
            &|_| false,
            None,
            None,
            &mut crate::random::Randoms::default(),
        )
        .answer;
    assert!(
        matches!(
            answer,
            crate::ai::pathfinding::request_path::Answer::Path { done: true, .. }
        ),
        "{answer:?}"
    );
    MovementController {
        path: vec![Vec3::ZERO, Vec3::X, x(2.0)],
        next: 2,
        search,
        ..MovementController::default()
    }
}

/// When a walker's path is reset (its stop), the movement controller shall immediately drop every waypoint, make its
/// next index 0 and keep no search, so its next request searches afresh. [MovementPath::Reset 0x00A62890:
/// 0x00A628C5-0x00A62936; RequestPath 0x0073EAFD; StopMovement 0x006A9430]
#[test]
fn a_reset_path_has_no_waypoints_no_index_and_no_search() {
    let grid = WalkGrid::new(Grid {
        columns: 20,
        rows: 20,
        cell_size: 0.5,
        padding: 0.25,
        cells: vec![0; 400],
        heights: vec![0; 400],
        ..Default::default()
    });
    let mut walker = walker_with_found_search(&grid);
    assert!(
        walker
            .search
            .as_ref()
            .is_some_and(crate::ai::pathfinding::request_path::PathSearch::found)
    );
    walker.stop_movement(false);
    assert!(walker.path.is_empty() && walker.next == 0 && walker.search.is_none());
    let (a, b) = (grid.centre(4, 4).xy(), grid.centre(15, 15).xy());
    let again = grid
        .request(
            &mut walker.search,
            a,
            b,
            Mover::default(),
            Some(0),
            &|_| false,
            None,
            None,
            &mut crate::random::Randoms::default(),
        )
        .answer;
    assert_ne!(
        again,
        crate::ai::pathfinding::request_path::Answer::Found,
        "searched afresh"
    );
    // The waypoint held before the reset is the one it walks to after; the path itself is gone.
    let mut walker = on_path(&[Vec3::ZERO, Vec3::X, x(2.0)]);
    let held = walker.hold_at_waypoint();
    walker.stop_movement(false);
    assert_eq!((held, walker.hold_at_waypoint()), (Some(Vec3::X), None));
    let mut none = MovementController::<()>::default();
    none.stop_movement(false);
    assert!(
        none.path.is_empty() && none.next == 0 && none.search.is_none(),
        "no path: a fresh empty one"
    );
}

/// When a walker's waypoints are cleared, the movement controller shall immediately drop them all and its next index,
/// nothing left to hold, its movement state and stop left as they were. [MovementPath::ClearWaypoints 0x00A62610:
/// 0x00A62615; Clear 0x00A62F30; PathFollower::Reset 0x00A474A0]
#[test]
fn clearing_the_waypoints_drops_them_and_leaves_the_state() {
    let mut walker = on_path(&[Vec3::ZERO, Vec3::X, x(2.0)]);
    walker.next = 2;
    walker.set_state(Motion::Moving);
    walker.clear_path();
    assert!(walker.path.is_empty() && walker.next == 0 && walker.hold_at_waypoint().is_none());
    assert!(
        matches!(walker.motion, Motion::Moving) && !walker.stop_pending,
        "no stop asked"
    );
    walker.clear_path();
    assert!(walker.path.is_empty() && walker.next == 0, "again: nothing");
}

/// When a waypoint is passed, the movement controller shall immediately make the point after it the next, the follower
/// stepping toward the waypoint at that index. [AdvanceWaypoint 0x00A63E10; NextWaypoint 0x00A625E0; HoldAtWaypoint
/// 0x00A62BC0 reads alone; GetWaypoint 0x00A62FD0 in AdvanceAlongPath 0x00A63F40]
#[test]
fn a_passed_waypoint_makes_the_next_point_next() {
    let mut walker = on_path(&[Vec3::ZERO, Vec3::X, x(2.0)]);
    assert_eq!(walker.hold_at_waypoint(), Some(Vec3::X));
    assert_eq!((walker.next, walker.path.len()), (1, 3), "the read changes nothing");
    walker.pass_waypoint();
    assert_eq!(walker.next, 2);
    assert_eq!(MovementController::<()>::default().next, 0, "a new controller's index");
    let path = [Vec2::ZERO, Vec2::new(0.0, 4.0), Vec2::new(8.0, 4.0)];
    let advance = crate::ai::movement::aim_along_path(Vec2::ZERO, &path, 1, 0.0, 1.0, Vec2::X);
    assert_eq!(
        (advance.position, advance.direction, advance.passed, advance.done),
        (Vec2::new(0.0, 1.0), Vec2::Y, false, false)
    );
}

/// A walk through two places on the x axis, 5 and 9.
fn two_places() -> MultiMove {
    MultiMove::new(vec![x(5.0), x(9.0)], 0, false, 0.0, 0.0).expect("a walk")
}

/// One move update of `walk` with `flags` for creature 1 at `here` with no walk grid, its controller moving along a
/// path, its in-the-way state `blocked`: the answer and the controller after.
fn multi_update(walk: &mut MultiMove, here: Vec3, blocked: Blocked, flags: u32) -> (i32, MovementController) {
    let mut w = World::default();
    let mut walker = MovementController {
        motion: Motion::Moving,
        ..on_path(&[Vec3::ZERO, Vec3::X])
    };
    let mut stall = crate::game::combat::melee_ring::Stall::default();
    let mut slots = PathSlots::new(SlotPath::default());
    slots.current().blocked = blocked;
    let mut mover = MultiMoveWalker {
        world: &mut w,
        ctx: walk_context(&nowhere),
        object: 1,
        here,
        walker: &mut walker,
        stall: &mut stall,
        slots: &mut slots,
        ms: 33.0,
        met: false,
        reached: Vec::new(),
    };
    let answer = mover.move_update(walk, flags);
    (answer, walker)
}

/// When a walk through places' move update runs, the move update shall answer 0 while waiting, -4 stopped on no path,
/// and 1 stopped within the band. [MoveUpdate 0x007A9130: 0x007A9190, 0x007A9310, WithinBand 0x007A964C; the
/// look-ahead's flags 9 never walk]
#[test]
fn the_walks_move_update_waits_fails_or_arrives() {
    struct Case {
        name: &'static str,
        begun: bool,
        at_goal: bool,
        blocked: Blocked,
        flags: u32,
        answer: i32,
        motion: Motion,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "waiting out a creature in the way", begun: false, at_goal: false, blocked: Blocked::Waiting(300), flags: MOVE_WALK, answer: 0, motion: Motion::Moving },
        Case { name: "no path: stopped, -4", begun: false, at_goal: false, blocked: Blocked::Clear, flags: MOVE_WALK, answer: -4, motion: Motion::Stopping },
        Case { name: "within the band: stopped, 1", begun: true, at_goal: true, blocked: Blocked::Clear, flags: MOVE_WALK, answer: 1, motion: Motion::Stopping },
        Case { name: "the look-ahead never walks", begun: true, at_goal: true, blocked: Blocked::Clear, flags: MOVE_AHEAD, answer: 0, motion: Motion::Moving },
    ];
    for case in cases {
        let mut walk = two_places();
        walk.begun = case.begun;
        let here = if case.at_goal { walk.goal } else { Vec3::ZERO };
        let (answer, walker) = multi_update(&mut walk, here, case.blocked, case.flags);
        assert_eq!((answer, walker.motion), (case.answer, case.motion), "{}", case.name);
        if case.answer == -4 {
            assert!(walker.path.is_empty(), "{}", case.name);
        }
        if matches!(case.blocked, Blocked::Waiting(_)) {
            assert!(!walk.begun, "{}: nothing done", case.name);
        }
    }
}
