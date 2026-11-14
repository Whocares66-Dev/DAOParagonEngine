//! A walk through several places: the sub-action `CSSubActionHandler::MoveToMultiLocations` (52, 0x007A9BD0), which
//! `CommandMoveToMultiLocations` (type 22, 0x00673280; DAOLib dev/script_commands/commands.md) carries out, and the controller's
//! two path slots it uses for its look-ahead (`MovementController` +0x14 the primary path, +0x18 an alternate, +0x1C whether the
//! alternate is the one in use; DAOLib dev/PATHFINDING.md, "Two objects, not one"). One model: the sub-action runs the move update
//! (`MoveUpdate` 0x007A9130, the host's: walking, searching, the standing count) to its current place, and while the creature
//! walks to it and is not yet near, it has the update search the way from that place to the next into the alternate slot, so
//! that at the place the creature takes the searched path and walks on without standing for a search. At each place but the last
//! of a walk that does not loop it raises the script event 0x4F on the creature (index and count), so a script can act at each.
//!
//! The data it keeps is the sub-action's own (`CDataArrays`): ints 4 the count, 5 the current place, 6 the look-ahead's place;
//! flags 0 (the sub-action has begun), 3 (a new goal: search afresh), 4 (a search under way or a path to walk to its end), 14
//! (the look-ahead's path is ready), 15 (loop); floats 0 and 1 the band's most and least, 2 the arrival radius; vector 1 the place
//! the move update walks to, 4 the look-ahead's start, 5 + i the places.
//!
//! The host (the app's scripting/multi_move.rs) supplies the creature's place, the move update, the event, and the paths'
//! contents: see [`Mover`].
//!
//! Where Paragon already does what the controller's path rows do, they are cited here so the ledger counts them: the path is
//! `Walker::path` with `Walker::next` (`MovementPath::NextWaypoint` 0x00A625E0, `SetNextWaypoint` 0x00A625F0, `GetWaypoint`
//! 0x00A62620, `MovementController::GetWaypoint` 0x00A62FD0 and `GetNextWaypoint` 0x00A62FF0 are an index of it;
//! `ClearWaypoints` 0x00A62610 is `Walker::stop`'s `path.clear()`; `MovementController::GetPathPointCount` 0x006A95D0 is
//! `path.len()`), `Walker::drop_walk` and `Walker::stop` are `MovementPath::Clear` 0x00A62F30 and `Reset` 0x00A62890, whose clear
//! of the found byte (+0x9D) is the path being gone. The animation controller the movement controller drives (its inputs
//! `PushAnimInput` 0x00A63520 and `UpdateAnimController` 0x00A63CE0, its making `CreateAnimController` 0x00A639F0 and release
//! `ReleaseAnimController` 0x00A630C0) is Paragon's `Walker` fields read by the walk and transition systems directly, and the
//! animation events `MovementController::OnAnimEvent` 0x00A631F0 forwards to it (`MovementAnimController::OnAnimEvent` 0x00A6BFA0)
//! are handled on the `Walker` (movement/walk.rs, transition.rs), whenever the creature has a movement tree.

use crate::combat::melee_ring::within_band;
use crate::math::Vec2;
use crate::math::Vec3;

/// The move update's parameter flags of a sub-action's own walk: its walk part (bit 2) with the search (0x007A9BD0 passes 7).
pub const MOVE_WALK: u32 = 7;
/// The move update's parameter flags of the look-ahead's search: bit 8 (take vector 4, the current place, as the start) and bit
/// 1, without bit 2, so it searches and does not walk (0x007A9BD0 passes 9).
pub const MOVE_AHEAD: u32 = 9;
/// The script event the sub-action raises at a place (`EVENT_TYPE_...`, 0x4F).
pub const EVENT_REACHED: i32 = 0x4F;
/// The least arrival radius at a place the creature walks on from (the double at 0x00B03BE8 and the float at 0x00AE7538, both
/// 1.5): so a creature that goes on, or loops, turns toward the next place before it is quite on this one.
pub const PASS_RADIUS: f32 = 1.5;

/// The controller's two path slots (`MovementController` +0x14, +0x18, +0x1C; its constructor 0x00A632D0 makes the primary), `P`
/// the host's path (a route and the next waypoint to walk to: `Walker::path` and `Walker::next`). The creature walks the
/// current one.
#[derive(Debug)]
pub struct PathSlots<P> {
    primary: P,
    alternate: Option<P>,
    alternate_in_use: bool,
    current_is_alternate: bool,
}

impl<P: Default> PathSlots<P> {
    pub fn new(primary: P) -> Self {
        PathSlots {
            primary,
            alternate: None,
            alternate_in_use: false,
            current_is_alternate: false,
        }
    }

    /// The path in use (`MovementController` +0x10).
    pub fn current(&mut self) -> &mut P {
        match (&mut self.alternate, self.current_is_alternate) {
            (Some(alternate), true) => alternate,
            _ => &mut self.primary,
        }
    }

    /// `MovementController::CreateAlternatePath` (0x00A63240): the alternate made if there is none, and in use, and the
    /// current one. An alternate already there keeps what it holds.
    pub fn create_alternate_path(&mut self) {
        self.alternate.get_or_insert_with(P::default);
        self.alternate_in_use = true;
        self.current_is_alternate = true;
    }

    /// `MovementController::SelectPrimaryPath` (0x00A632C0): the primary the current one; the alternate and its in-use byte
    /// are left.
    pub fn select_primary_path(&mut self) {
        self.current_is_alternate = false;
    }

    /// `MovementController::HasAlternatePath` (0x007A23A0): an alternate that is in use.
    pub fn has_alternate_path(&self) -> bool {
        self.alternate_in_use && self.alternate.is_some()
    }

    /// `MovementController::AdoptAlternatePath` (0x00A63210): the alternate becomes the primary and the current one, and the
    /// old primary, freed and made afresh (`MovementPath::Free` 0x00A62880, `Reset` 0x00A62890), the alternate slot, not in use.
    /// With no alternate the exe's pointers go null; here nothing changes.
    pub fn adopt_alternate_path(&mut self) {
        if let Some(alternate) = self.alternate.take() {
            self.primary = alternate;
            self.alternate = Some(P::default());
            self.alternate_in_use = false;
            self.current_is_alternate = false;
        }
    }

    /// The alternate let go and not in use (the sub-action does it at its first run and when it ends with an answer: creature
    /// +0xA48 and +0xA4C, `MovementPath::Free`).
    pub fn free_alternate(&mut self) {
        self.alternate = None;
        self.alternate_in_use = false;
        self.current_is_alternate = false;
    }

    pub fn primary(&self) -> &P {
        &self.primary
    }
}

/// What the sub-action asks of the creature it moves.
pub trait Mover {
    type Path: Default;

    /// The creature's path slots.
    fn slots(&mut self) -> &mut PathSlots<Self::Path>;
    /// The creature's place (creature +0x120).
    fn here(&self) -> Vec3;
    /// `MoveUpdate` 0x007A9130 (the data, the step 0.05 at 0x00AF88AC, `flags`: [`MOVE_WALK`] or [`MOVE_AHEAD`]) for the
    /// sub-action's data `walk` (its vector 1 is [`MultiMove::goal`], its start vector 4 with flag 8 of `flags`): 0 going on, 1
    /// arrived, a failure's answer (-4, -9). It sets and clears the sub-action's flags 0, 3 and 4 as the walk goes
    /// (the search's answers, DAOLib dev/PATHFINDING.md, "Every walk's search").
    fn move_update(&mut self, walk: &mut MultiMove, flags: u32) -> i32;
    /// The event 0x4F on the creature's script (`CCObject::RunEventScript`), with int 0 the place reached and int 1 the count.
    fn raise_reached(&mut self, index: usize, count: usize);
}

/// The command's flag that makes the walk go round again from its last place: `CommandMoveToMultiLocations` (0x00673280)
/// sets flag 15 (`PUSH 0xf` at 0x0067341F, `CDataArrays::SetFlag` at 0x00673423) to its fourth argument, the script's
/// loop flag.
const LOOP_FLAG: usize = 15;

/// The sub-action's data and its run.
#[derive(Clone, Debug)]
pub struct MultiMove {
    /// The places (vectors 5 and on), each as `PlainApproachGoal` (0x007A31C0) left it at the first run.
    pub places: Vec<Vec3>,
    /// Flag 15: after the last place the first again, for ever.
    pub looped: bool,
    /// Int 5, the place being walked to.
    pub current: usize,
    /// Int 6, the place the look-ahead searches to.
    pub ahead: usize,
    /// Flag 0: begun (the move update sets it once it has searched).
    pub begun: bool,
    /// Flag 3: a new goal, to be searched afresh.
    pub new_goal: bool,
    /// Flag 4: a search under way, or a path to walk to its end.
    pub searching: bool,
    /// Flag 14: the look-ahead's path is ready.
    pub ahead_ready: bool,
    /// Float 2: the arrival radius, the band's most less its least (not below 0).
    pub radius: f32,
    /// Vector 1: the place the move update walks to.
    pub goal: Vec3,
    /// Vector 4: where the look-ahead's search starts, the place being walked to.
    pub ahead_from: Vec3,
}

impl MultiMove {
    /// The sub-action as its command makes it (0x00673280): its places, the first (int 1, Paragon's copy of ints 5 and 6,
    /// which a load's resume sets), flag 15 the loop, floats 0 and 1 the band, which are answered beside it as the command
    /// gives them, for the first run's goals. None for a command with no place.
    pub fn of_command(command: &crate::CommandData) -> Option<(Self, (f32, f32))> {
        let places = command.locations.iter().map(|l| l.position).collect();
        let first = command.ints.get(1).copied().unwrap_or(0);
        let float = |i: usize| command.floats.get(i).copied().unwrap_or(0.0);
        let walk = Self::new(places, first, command.flag(LOOP_FLAG), float(0), float(1))?;
        Some((walk, (float(0), float(1))))
    }

    /// The sub-action's data as the command makes it (0x00673280: ints 5 and 6 the first place, lowered to the last when past it;
    /// a first place below 0 stays below 0, and the sub-action then reads vector 4 for it (`GetVector` at 0x007A9CF3), an
    /// element of the vector array that `SetCapacity` 0x0053F150 constructs and this command never sets, before it goes on to place 0;
    /// taken here as 0: INFERRED 0x007A9CF3) with `most` and `least` the floats 0 and 1.
    /// `places` are the command's own; the first run ([`MultiMove::first_run`]) gives each its approach goal.
    pub fn new(places: Vec<Vec3>, first: i32, looped: bool, most: f32, least: f32) -> Option<Self> {
        if places.is_empty() {
            return None;
        }
        let first = usize::try_from(first).unwrap_or(0).min(places.len() - 1);
        let (most, least) = crate::approach::clamp_range(most, least);
        Some(MultiMove {
            goal: places[first],
            places,
            looped,
            current: first,
            ahead: first,
            begun: false,
            new_goal: false,
            searching: false,
            ahead_ready: false,
            radius: (most - least).max(0.0),
            ahead_from: Vec3::ZERO,
        })
    }

    /// The first run (flag 0 clear, 0x007A9C3B..): flags 3, 4 and 14 set, and each place made its approach goal by `goal`
    /// (`PlainApproachGoal` 0x007A31C0 with the band's floats), the arrival radius `most - least` taken from the clamped floats
    /// ([`crate::approach::clamp_range`], `ClampRangeFloats` 0x007A2270) and the alternate path let go.
    pub fn first_run<M: Mover>(&mut self, mover: &mut M, mut goal: impl FnMut(Vec3) -> Vec3) {
        self.new_goal = true;
        self.searching = true;
        self.ahead_ready = true;
        for place in &mut self.places {
            *place = goal(*place);
        }
        mover.slots().free_alternate();
    }

    /// One run of the sub-action (0x007A9BD0): 0 to go on, 1 done (the last place passed), or the move update's failure.
    pub fn run<M: Mover>(&mut self, mover: &mut M) -> i32 {
        let count = self.places.len();
        let last = !self.looped && self.current + 1 == count;
        self.goal = self.places[self.current];
        let answer = mover.move_update(self, MOVE_WALK);
        if last || self.searching {
            return self.finish(mover, answer);
        }
        let place = self.places[self.current];
        let mut radius = self.radius;
        if (self.looped || self.current + 1 < count) && radius < PASS_RADIUS {
            radius = PASS_RADIUS;
        }
        let walking = answer == 0;
        let here = mover.here();
        if walking && !within_band(Vec2::new(here.x, here.y), Vec2::new(place.x, place.y), radius, 0.0) {
            return self.look_ahead(mover, answer);
        }
        // At the place: the script is told, and the next place is the one to walk to.
        mover.raise_reached(self.current, count);
        let mut next = self.current + 1;
        if self.looped && next == count {
            next = 0;
        }
        if next >= count {
            return 1;
        }
        self.current = next;
        if walking && mover.slots().has_alternate_path() {
            mover.slots().adopt_alternate_path();
            mover.slots().select_primary_path();
            self.searching = self.ahead_ready;
            return 0;
        }
        self.new_goal = true;
        self.searching = true;
        self.ahead = next;
        0
    }

    /// The run's end with the move update's answer: any answer but 0 lets the alternate path go.
    fn finish<M: Mover>(&mut self, mover: &mut M, answer: i32) -> i32 {
        if answer != 0 {
            mover.slots().free_alternate();
        }
        answer
    }

    /// While the creature walks and is not yet at the place: the move update searches from the place to the next into the
    /// alternate path, without walking, once per place (the look-ahead's place is the current when a search is due, the one
    /// before it when the last search is still to be taken up).
    fn look_ahead<M: Mover>(&mut self, mover: &mut M, answer: i32) -> i32 {
        let count = self.places.len();
        let mut ahead = self.ahead;
        let mut ready = self.ahead_ready;
        let mut fresh = false;
        let before = if ahead == 0 { count - 1 } else { ahead - 1 };
        if self.current == ahead {
            ahead += 1;
            fresh = true;
            if self.looped && ahead == count {
                ahead = 0;
            }
            ready = true;
            self.ahead_ready = true;
        } else if self.current != before || !ready {
            return self.finish(mover, answer);
        }
        if ahead >= count {
            return self.finish(mover, answer);
        }
        self.ahead = ahead;
        self.new_goal = fresh;
        self.searching = ready;
        mover.slots().create_alternate_path();
        self.ahead_from = self.places[self.current];
        self.goal = self.places[ahead];
        if mover.move_update(self, MOVE_AHEAD) != 0 {
            return answer;
        }
        self.ahead_ready = self.searching;
        self.searching = false;
        mover.slots().select_primary_path();
        0
    }
}

/// The event 0x4F a walk through places raises at a place (0x007A9BD0: `CCObject::RunEventScript` on the creature, its +4 the
/// creature, int 0 the place's index and int 1 the count), run at once as the exe does.
pub fn reached_event(object: u32, index: usize, count: usize) -> crate::EventData {
    let mut event = crate::EventData::new(EVENT_REACHED);
    event.creator = object;
    event.target = object;
    event.ints = vec![index as i32, count as i32];
    event
}

/// Each place reached this update raises its event 0x4F on the creature at once (`RunEventScript`, 0x007A9BD0), one after
/// another in the order reached, each through `run` as it is made: nothing is queued for a later pass.
pub fn deliver_reached(reached: Vec<(usize, usize)>, object: u32, mut run: impl FnMut(crate::EventData)) {
    for (index, count) in reached {
        run(reached_event(object, index, count));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A creature on a line walking at a fixed step, standing in for the move update: it walks to the sub-action's goal and
    /// answers 1 on arrival (within the radius and 0.05, as the exe's band), and takes the look-ahead's search as done at once.
    struct Line {
        x: f32,
        step: f32,
        slots: PathSlots<Vec<f32>>,
        reached: Vec<(usize, usize)>,
        aheads: Vec<f32>,
    }

    impl Line {
        fn new() -> Self {
            Line {
                x: 0.0,
                step: 0.4,
                slots: PathSlots::new(Vec::new()),
                reached: Vec::new(),
                aheads: Vec::new(),
            }
        }
    }

    impl Mover for Line {
        type Path = Vec<f32>;
        fn slots(&mut self) -> &mut PathSlots<Vec<f32>> {
            &mut self.slots
        }
        fn here(&self) -> Vec3 {
            Vec3::new(self.x, 0.0, 0.0)
        }
        fn move_update(&mut self, walk: &mut MultiMove, flags: u32) -> i32 {
            if flags == MOVE_AHEAD {
                // A search from the place to the next, kept in the alternate; it is ready.
                self.aheads.push(walk.goal.x);
                self.slots.current().push(walk.goal.x);
                walk.searching = false;
                return 0;
            }
            walk.begun = true;
            // The search of a new goal gives the path at once (answer 1 in the exe's terms), and walking begins.
            walk.new_goal = false;
            walk.searching = false;
            let to = walk.goal.x - self.x;
            if to.abs() <= walk.radius + 0.05 {
                return 1;
            }
            self.x += self.step.min(to.abs()) * to.signum();
            0
        }
        fn raise_reached(&mut self, index: usize, count: usize) {
            self.reached.push((index, count));
        }
    }

    fn walk(places: &[f32], looped: bool) -> (MultiMove, Line) {
        let places = places.iter().map(|x| Vec3::new(*x, 0.0, 0.0)).collect();
        let mut walk = MultiMove::new(places, 0, looped, 0.0, 0.0).unwrap();
        let mut line = Line::new();
        walk.first_run(&mut line, |p| p);
        (walk, line)
    }

    fn run_to_end(walk: &mut MultiMove, line: &mut Line, limit: usize) -> Option<i32> {
        for _ in 0..limit {
            let answer = walk.run(line);
            if answer != 0 {
                return Some(answer);
            }
        }
        None
    }

    /// A walk through places is done after the last, and a script is told at every place before it and not at the last
    /// (0x007A9BD0 returns the move update's answer at the last place without raising the event): the creature passes each
    /// place on the way.
    #[test]
    fn a_walk_tells_the_script_at_each_place_but_the_last_and_ends_at_the_last() {
        let (mut walk, mut line) = walk(&[3.0, 6.0, 9.0], false);
        assert_eq!(run_to_end(&mut walk, &mut line, 200), Some(1));
        assert_eq!(line.reached, vec![(0, 3), (1, 3)]);
        assert!(
            (line.x - 9.0).abs() < 1.6,
            "the creature ends at the last place, it is at {}",
            line.x
        );
    }

    /// A loop never ends: after the last place the first is the goal again, and the script is told at the last too.
    #[test]
    fn a_loop_goes_round_and_never_ends() {
        let (mut walk, mut line) = walk(&[2.0, 4.0], true);
        assert_eq!(run_to_end(&mut walk, &mut line, 300), None);
        assert!(line.reached.len() >= 4, "{:?}", line.reached);
        assert_eq!(line.reached[..4], [(0, 2), (1, 2), (0, 2), (1, 2)]);
    }

    /// The look-ahead searches the way to the next place while the creature walks to this one, so at the place it takes the
    /// searched path and has no search to wait for.
    #[test]
    fn the_next_leg_is_searched_before_the_place_is_reached() {
        let (mut walk, mut line) = walk(&[5.0, 10.0, 15.0], false);
        // Walk until the first place's event; the look-ahead has searched to the second place by then.
        while line.reached.is_empty() {
            assert_eq!(walk.run(&mut line), 0);
        }
        assert_eq!(line.aheads.first(), Some(&10.0));
        assert!(
            !walk.searching,
            "the searched path is walked as it is, no new search is due"
        );
    }

    /// The controller's alternate slot: adopted, it is the primary and the old primary's slot is empty and not in use.
    #[test]
    fn an_adopted_alternate_path_becomes_the_primary() {
        let mut slots = PathSlots::new(vec![1]);
        slots.create_alternate_path();
        slots.current().push(7);
        assert!(slots.has_alternate_path());
        slots.adopt_alternate_path();
        slots.select_primary_path();
        assert_eq!(slots.primary(), &vec![7]);
        assert!(!slots.has_alternate_path());
        slots.create_alternate_path();
        assert!(
            slots.current().is_empty(),
            "the slot left by the old primary is a fresh path"
        );
    }

    /// The arrival radius is the band's most less its least, never below 0.
    #[test]
    fn the_radius_is_the_bands_width() {
        let w = MultiMove::new(vec![Vec3::ZERO], 0, false, 3.0, 1.0).unwrap();
        assert_eq!(w.radius, 2.0);
        let w = MultiMove::new(vec![Vec3::ZERO], 0, false, 0.5, 2.0).unwrap();
        assert_eq!(w.radius, 0.0);
    }

    /// Event 0x4F (0x007A9BD0) runs its script at once for each place reached: the closure that runs it is called for each, in
    /// the order reached, before the delivery returns, with the creature as its creator and target and the place's index and
    /// the count as its ints.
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
            assert_eq!((event.creator, event.target), (42, 42));
            assert_eq!(event.ints, vec![i as i32, 3]);
        }
    }
}
