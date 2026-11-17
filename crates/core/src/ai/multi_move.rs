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
//! The host supplies the creature's place, the move update, the event, and the paths' contents: see [`Mover`]. The move update
//! over the controller, its slots and the walk grid is [`MultiMoveWalker`]; the creature's command step
//! ([`crate::game::carry_out::step_commands`]) runs it once an update over its [`Points`] and delivers the events.
//!
//! Where Paragon already does what the controller's path rows do, they are cited here so the ledger counts them: the path is
//! `Walker::path` with `Walker::next` (`MovementPath::NextWaypoint` 0x00A625E0, `SetNextWaypoint` 0x00A625F0, `GetWaypoint`
//! 0x00A62620, `MovementController::GetWaypoint` 0x00A62FD0 and `GetNextWaypoint` 0x00A62FF0 are an index of it;
//! `ClearWaypoints` 0x00A62610 is `Walker::stop`'s `path.clear()`; `MovementController::GetPathPointCount` 0x006A95D0 is
//! `path.len()`), `Walker::drop_walk` and `Walker::stop` are `MovementPath::Clear` 0x00A62F30 and `Reset` 0x00A62890, whose clear
//! of the found byte (+0x9D) is the path being gone. The animation controller the movement controller drives (its inputs
//! `PushAnimInput` 0x00A63520 and `UpdateAnimController` 0x00A63CE0, its making `CreateAnimController` 0x00A639F0 and release
//! `ReleaseAnimController` 0x00A630C0) is Paragon's `Walker` fields read by the walk and transition systems directly, and the
//! animation events `MovementController::OnAnimEvent` 0x00A631F0 forwards to it (`MovementAnimController::OnAnimEvent` 0x00A6BFA0),
//! only while the creature is drawn ([`crate::ai::movement::on_anim_event`]), are handled on the `Walker` (movement/walk.rs,
//! transition.rs), whenever the creature has a movement tree.

use crate::ai::in_way::Blocked;
use crate::ai::move_update::{PathCall, PathContext, mover_of, plain_goal, request_path};
use crate::ai::movement::movement_controller::MovementController;
use crate::ai::pathfinding::grid::WalkGrid;
use crate::ai::pathfinding::request_path::Answer;
use crate::game::approach::{decides_run_or_walk, fighting};
use crate::game::combat::melee_ring::within_band;
use crate::game::performing::runs;
use crate::math::Vec2;
use crate::math::Vec3;
use crate::world::World;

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
#[derive(Clone, Debug)]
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
    /// Vector 2, the standing count's last place, made the creature's place (creature +0x120..+0x128, `SetVector(2, ..)` at
    /// 0x007A9C9C in the sub-action's first run), so the first walk part compares with where the walk began.
    fn place_stall(&mut self);
    /// The event 0x4F on the creature's script (`CCObject::RunEventScript`), with int 0 the place reached and int 1 the count.
    fn raise_reached(&mut self, index: usize, count: usize);
}

/// The command's flag that makes the walk go round again from its last place: `CommandMoveToMultiLocations` (0x00673280)
/// sets flag 15 (`PUSH 0xf` at 0x0067341F, `CDataArrays::SetFlag` at 0x00673423) to its fourth argument, the script's
/// loop flag.
pub(crate) const LOOP_FLAG: usize = 15;

/// The first place among the sub-action's vectors: vector 5 + i is place i (0x00673280, the command's layout it copies).
const PLACES_FIRST_VECTOR: usize = 5;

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
    pub fn of_command(command: &crate::game::commands::CommandData) -> Option<(Self, (f32, f32))> {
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
        let (most, least) = crate::game::approach::clamp_range(most, least);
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

    /// The sub-action as a save keeps it (`SubAction::Write` 0x00743C70), for the command `command` it carries out and the
    /// weapon-state argument `mode` its start asked. `Commands::MoveToPointsStart` (0x007457C0) makes it a copy of the
    /// command's data (`CDataArrays_copy`) with integer 2 the mode (`GetMovementMode` 0x00745250,
    /// [`crate::ai::drive::creature_movement_mode`]) and adds it as type 0x34 with the core byte (+4) and Length (+0x14) 0
    /// (`AddSubAction(0x34, data, 0, 0, 0)`, 0x0073D4D0); its runs since have written the rest of its data, which is this
    /// walk's: ints 5 (the place walked to) and 6 (the look-ahead's), flags 0, 3, 4 and 14, float 2 (the arrival radius),
    /// vectors 1 (the goal), 4 (the look-ahead's start) and 5 + i (the places, each its approach goal once begun). Length 0
    /// leaves TimeIndex 0: the runner (0x0073CB60) adds the elapsed ms only where Length > 0. The writer then clears flag 0
    /// (`saved_subaction_flags`), so a load sets the walk up again from its int 5 (DAOLib dev/SAVES.md, "Moves ... always set
    /// up again"). The move update's own scratch beyond these, which that set-up writes afresh, is not modelled.
    pub fn saved(&self, command: &crate::game::commands::CommandData, mode: i32) -> crate::game::commands::Subaction {
        fn put<T: Clone + Default>(array: &mut Vec<T>, index: usize, value: T) {
            if array.len() <= index {
                array.resize(index + 1, T::default());
            }
            array[index] = value;
        }
        let data = command.to_saved().data;
        let mut ints = data.ints;
        let mut flags: Vec<bool> = data.flags.iter().map(|f| *f != 0).collect();
        let mut floats = data.floats;
        let mut vectors = data.vectors;
        put(&mut ints, 2, mode);
        put(&mut ints, 5, self.current as i32);
        put(&mut ints, 6, self.ahead as i32);
        put(&mut flags, 0, self.begun);
        put(&mut flags, 3, self.new_goal);
        put(&mut flags, 4, self.searching);
        put(&mut flags, 14, self.ahead_ready);
        put(&mut flags, LOOP_FLAG, self.looped);
        put(&mut floats, 2, self.radius);
        put(&mut vectors, 1, self.goal);
        put(&mut vectors, 4, self.ahead_from);
        for (i, place) in self.places.iter().enumerate() {
            put(&mut vectors, PLACES_FIRST_VECTOR + i, *place);
        }
        crate::game::commands::Subaction {
            kind: crate::game::commands::SUBACTION_MOVE_POINTS,
            ints,
            flags,
            floats,
            objects: data.objects,
            strings: data.strings,
            vectors,
            ..crate::game::commands::Subaction::default()
        }
    }

    /// The first run (flag 0 clear, 0x007A9C3B..): vector 2 the creature's place ([`Mover::place_stall`]), flags 3, 4 and 14
    /// set, and each place made its approach goal by `goal`
    /// (`PlainApproachGoal` 0x007A31C0 with the band's floats), the arrival radius `most - least` taken from the clamped floats
    /// ([`crate::game::approach::clamp_range`], `ClampRangeFloats` 0x007A2270) and the alternate path let go.
    pub fn first_run<M: Mover>(&mut self, mover: &mut M, mut goal: impl FnMut(Vec3) -> Vec3) {
        mover.place_stall();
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
pub fn reached_event(object: u32, index: usize, count: usize) -> crate::scripting::events::EventData {
    let mut event = crate::scripting::events::EventData::new(EVENT_REACHED);
    event.creator = object;
    event.target = object;
    event.ints = vec![index as i32, count as i32];
    event
}

/// Each place reached this update raises its event 0x4F on the creature at once (`RunEventScript`, 0x007A9BD0), one after
/// another in the order reached, each through `run` as it is made: nothing is queued for a later pass.
pub fn deliver_reached(
    reached: Vec<(usize, usize)>,
    object: u32,
    mut run: impl FnMut(crate::scripting::events::EventData),
) {
    for (index, count) in reached {
        run(reached_event(object, index, count));
    }
}

/// The move's flag that starts the search from vector 4, the look-ahead's, and not from the creature (`TEST byte ptr
/// [EBP + 0x14], 0x8` at 0x007A91EF in `CSSubActionHandler::MoveUpdate` 0x007A9130).
const FROM_LOOK_AHEAD: u32 = 8;

/// The move update's parameter bit that runs its walk part (0x007A93D5): the look-ahead's search ([`MOVE_AHEAD`]) has it
/// clear and does not walk.
const WALK_PART: u32 = 2;

/// One path slot of the controller (`MovementPath`): its waypoints and the next to walk to, its search between RequestPath's
/// calls, and the in-the-way state the path object carries.
#[derive(Clone, Debug, Default)]
pub struct SlotPath {
    pub path: Vec<Vec3>,
    pub next: usize,
    /// The slot's search ([`crate::ai::pathfinding::request_path::PathSearch`]), cleared with its path (`MovementPath::Clear`).
    pub search: Option<crate::ai::pathfinding::request_path::PathSearch>,
    pub blocked: Blocked,
}

impl SlotPath {
    /// The slot's path cleared with its search (`MovementPath::Free` 0x00A625B0, `Reset` 0x00A62890).
    fn clear(&mut self) {
        self.path.clear();
        self.next = 0;
        self.search = None;
    }
}

/// The move update of a walk through places for its creature, one run of the sub-action (0x007A9BD0): the creature's
/// controller, its standing count and its two path slots, over the world, the walk grid and the area.
///
/// Between runs the controller holds the current slot's path (its `path` and `next`); for a run the host puts it into the slot
/// and takes it back after, so that the slot the controller's +0x10 names is the one walked, as in the exe, and a path is never
/// held twice. The in-the-way state lives on the path object (`[creature+0xA40]` is the current path's +0), so it moves with its
/// slot too.
pub struct MultiMoveWalker<'a, N> {
    pub world: &'a mut World,
    pub ctx: PathContext<'a>,
    pub grid: Option<&'a mut WalkGrid>,
    pub object: u32,
    /// The creature's place (creature +0x120).
    pub here: Vec3,
    pub walker: &'a mut MovementController<N>,
    pub stall: &'a mut crate::game::combat::melee_ring::Stall,
    pub slots: &'a mut PathSlots<SlotPath>,
    /// The update's milliseconds, for the standing count.
    pub ms: f32,
    /// The in-the-way pass met the controlled creature on a follow move (0x007A3810's 2): the update answers 1.
    pub met: bool,
    /// The places the script is told of this run (index, count).
    pub reached: Vec<(usize, usize)>,
}

impl<N> MultiMoveWalker<'_, N> {
    /// `MoveUpdate` 0x007A9130 before `FilterMoveResult` (0x007A3190), which [`Mover::move_update`] applies to every answer.
    fn update(&mut self, walk: &mut MultiMove, flags: u32) -> i32 {
        let here = self.here;
        let blocked = self.slots.current().blocked;
        // State 4, waiting for a creature in the way: 0 at the update's head (0x007A9190), no search, no walk.
        if matches!(blocked, Blocked::Waiting(_)) {
            return 0;
        }
        // State 2 searches afresh, as flag 3 (0x007A9219).
        let repath = blocked == Blocked::Repath;
        let fresh = walk.new_goal || repath;
        if fresh || !walk.begun || walk.searching {
            let begun = walk.begun;
            if fresh {
                let slot = self.slots.current();
                // A new goal, not a re-path, starts the standing count again (int 1 = 0, flag 8 = 1, 0x007A9250).
                if !repath {
                    self.stall.restart();
                }
                // `HoldAtWaypoint` 0x00A62BC0, `MovementPath::Free` 0x00A625B0 and `Reset` 0x00A62890: the slot's path afresh;
                // then `StopMovement(!begun)` 0x006A9430: the path cleared, and the controller's stop asked only before the
                // sub-action has begun (a walk under way is not set to stopping).
                slot.clear();
                // The blocked state settles for 200 ms after a fresh search (0x007A92A1-0x007A92A7, while
                // `s_reactToBlockersInCombat` is 1, as in the image).
                slot.blocked.searched();
                if !begun {
                    self.walker.stop_movement(true);
                }
            }
            // Without flag 3, `MovementPath::Cancel` 0x00A62960 acts only on a path whose +0x18 is 2, which nothing sets: the
            // search goes on with its ends.
            // A path this search has given grows by this call (the answers 2 and 3 keep flag 4 set, 0x007A9130).
            let growing = !fresh && !self.slots.current().path.is_empty();
            let from = if flags & FROM_LOOK_AHEAD != 0 {
                walk.ahead_from
            } else {
                here
            };
            let goal = walk.goal;
            // The command's flag 1, for the run decided on the path the call gives (#277).
            let flag = self.run_flag();
            let slot = self.slots.current();
            let answer = match self.grid.as_deref_mut() {
                Some(g) => {
                    let call = PathCall {
                        object: self.object,
                        follower: slot.next,
                        level: self.walker.model_lod,
                        from: from.xy(),
                        to: goal.xy(),
                    };
                    request_path(self.world, &self.ctx, g, &mut slot.search, call)
                }
                None => Answer::NoPath,
            };
            walk.new_goal = false;
            match answer {
                // Answer 4: still searching (flags 0 and 4 set, 0x007A9471); the walker's state is left as it is.
                Answer::Searching => {
                    walk.searching = true;
                    walk.begun = true;
                    // Vector 2, the standing count's last place, is the creature's place (0x007A9460).
                    self.stall.placed(here.xy());
                    return 0;
                }
                // 5 or 8: `StopMovement(true)`, -4.
                Answer::NoPath => {
                    slot.clear();
                    self.walker.stop_movement(true);
                    return -4;
                }
                // 6: flag 4 set, `HoldAtWaypoint` and `StopMovement(false)`: the slot's path cleared, -9.
                Answer::Barred(_) => {
                    walk.searching = true;
                    slot.clear();
                    return -9;
                }
                // 1 at the head: the path found before stands, flag 4 cleared.
                Answer::Found => walk.searching = false,
                // 2 and 3 of a path already given: the path as this call leaves it, the slot's next waypoint index kept
                // (`crate::ai::movement::grown_path_next`).
                Answer::Path { points, done } if growing => {
                    walk.searching = !done;
                    if points.len() > 1 {
                        // The index is kept, so only a controller that is not moving decides run or walk again (0x007A935F).
                        let moving = self.walker.is_moving(
                            self.world.movement_enabled(self.object),
                            crate::world::objects::scene::controller_drawn(self.world, self.object),
                        );
                        if decides_run_or_walk(false, moving) {
                            self.walker.running =
                                runs(flag, fighting(self.world, self.object), points[0], goal, &points);
                        }
                        slot.next = crate::ai::movement::grown_path_next(slot.next, points.len());
                        slot.path = points;
                    }
                }
                // 1 clears flag 4; 2, 3 and 7 walk with it set, the later calls making the path longer.
                Answer::Path { points, done } => {
                    walk.searching = !done;
                    // `SetMoving` (0x007A935F) where the path's next waypoint index is 0 or the controller is not moving: a path
                    // given afresh has the index 0 (`MovementPath::NextWaypoint` 0x00A625E0 reads the follower's +0x88, which a new
                    // path starts at), so run or walk is decided on every fresh path (#277, `crate::game::performing::runs`).
                    // `IsLongPath`'s start and goal are the walk's own (`SetStart` 0x00A62990, `SetGoal` 0x00A629C0 in
                    // `RequestPath` 0x0073EA80), the goal the search's.
                    let moving = self.walker.is_moving(
                        self.world.movement_enabled(self.object),
                        crate::world::objects::scene::controller_drawn(self.world, self.object),
                    );
                    if decides_run_or_walk(true, moving) {
                        self.walker.running = runs(flag, fighting(self.world, self.object), points[0], goal, &points);
                    }
                    slot.next = 1.min(points.len());
                    slot.path = points;
                }
            }
        }
        // The walk part runs only with bit 2 of the flags (0x007A93D5): the look-ahead's search does not walk.
        if flags & WALK_PART == 0 {
            return 0;
        }
        walk.begun = true;
        if self.met {
            return 1;
        }
        // Within the band of vector 1 and float 2 (`WithinBand` 0x007A964C): stopped (`StopMovement(true)`), 1.
        let band = crate::game::approach::Band {
            goal: walk.goal.xy(),
            float2: walk.radius,
        };
        if band.holds(here.xy()) {
            self.stop_current();
            return 1;
        }
        // The standing count (0x007A9785-0x007A9851): stood too long, stopped, -4.
        let quick = crate::game::approach::quick_stall(self.world, self.object);
        let level = crate::ai::ai_level::ai_level(self.world, self.object);
        if self.stall.stood(here.xy(), self.ms, quick, level) {
            self.stop_current();
            return -4;
        }
        0
    }

    /// The command's flag 1, the run decided on a path found (#277, [`crate::game::performing::run_flag`]).
    fn run_flag(&self) -> bool {
        self.world
            .get(self.object)
            .and_then(|o| o.current.as_ref())
            .is_some_and(crate::game::performing::run_flag)
    }

    /// `StopMovement(true)`: the current path cleared and the controller's stop asked.
    fn stop_current(&mut self) {
        self.slots.current().clear();
        self.walker.stop_movement(true);
    }
}

impl<N> Mover for MultiMoveWalker<'_, N> {
    type Path = SlotPath;

    fn slots(&mut self) -> &mut PathSlots<SlotPath> {
        self.slots
    }

    fn here(&self) -> Vec3 {
        self.here
    }

    fn move_update(&mut self, walk: &mut MultiMove, flags: u32) -> i32 {
        let answer = self.update(walk, flags);
        crate::game::commands::queue::filter_move_result(self.world, self.ctx.data, self.object, answer)
    }

    fn place_stall(&mut self) {
        self.stall.placed(self.here.xy());
    }

    fn raise_reached(&mut self, index: usize, count: usize) {
        self.reached.push((index, count));
    }
}

/// The first run's goals (flag 0 clear): each place made its approach goal (`PlainApproachGoal` 0x007A31C0 with floats 1 and
/// 0, [`plain_goal`]) from where the creature stands; with no walk grid the places as they are. `range` is floats 0 and 1 as
/// the data holds them: the exe reads them (0x007A9CC6, 0x007A9CD3) before `ClampRangeFloats` (0x007A9D53) clamps them.
pub fn first_goals(
    world: &mut World,
    ctx: &PathContext<'_>,
    grid: Option<&WalkGrid>,
    object: u32,
    here: Vec2,
    places: &[Vec3],
    range: (f32, f32),
) -> Vec<Vec3> {
    let Some(grid) = grid else {
        return places.to_vec();
    };
    let mut f = crate::scripting::commands::Functions::new(world);
    f.data = ctx.data;
    let probe = f.safe_probe(object, false);
    let mover = mover_of(ctx.data, f.world, object);
    places
        .iter()
        .map(|&p| plain_goal(ctx, grid, &probe, mover, p, here, range))
        .collect()
}

/// A walk through several places under way: its command, the sub-action's data and the controller's path slots.
#[derive(Clone, Debug)]
pub struct Points {
    pub command: u64,
    pub walk: MultiMove,
    pub slots: PathSlots<SlotPath>,
    /// Floats 0 and 1 (the band's most and least) as the command gives them, for the first run's goals.
    pub range: (f32, f32),
    /// Int 2, the weapon-state argument the start stored (`Commands::MoveToPointsStart` 0x007457C0), which a save writes.
    pub mode: i32,
}

impl Points {
    /// The sub-action as the command makes it (0x00673280, [`MultiMove::of_command`]), with the controller's path slots and
    /// `mode`, its int 2. None for a command with no place.
    pub fn of(command: &crate::game::commands::CommandData, mode: i32) -> Option<Self> {
        let (walk, range) = MultiMove::of_command(command)?;
        Some(Points {
            command: command.id,
            walk,
            slots: PathSlots::new(SlotPath::default()),
            range,
            mode,
        })
    }

    /// The sub-action as a save keeps it (`SubAction::Write` 0x00743C70, [`MultiMove::saved`]), where `command` is the one this
    /// walk carries out; none for another.
    pub fn saved(&self, command: &crate::game::commands::CommandData) -> Option<crate::game::commands::Subaction> {
        (command.id == self.command).then(|| self.walk.saved(command, self.mode))
    }
}

#[cfg(test)]
mod tests {
    /// A walk through places takes every place the command holds and starts at the one asked, so a load's resume (which sets
    /// int 1 from the saved int 5) walks on from that place, and the loop flag (15) carries into the sub-action (0x00673280).
    #[test]
    fn a_walk_starts_at_the_asked_place_and_keeps_its_loop() {
        let command = |first: i32, looped: bool| {
            let mut flags = vec![false; LOOP_FLAG + 1];
            flags[LOOP_FLAG] = looped;
            crate::game::commands::CommandData {
                kind: crate::game::commands::MOVE_TO_POINTS,
                ints: vec![0, first, 0, 0, 3, first, first],
                locations: (0..3)
                    .map(|i| crate::game::commands::Location {
                        position: Vec3::new(i as f32, 0.0, 0.0),
                        ..crate::game::commands::Location::default()
                    })
                    .collect(),
                flags,
                ..crate::game::commands::CommandData::default()
            }
        };
        let p = Points::of(&command(2, true), 2).expect("a walk");
        assert_eq!(p.walk.places.len(), 3);
        assert_eq!(p.walk.current, 2);
        assert!(p.walk.looped);
        let p = Points::of(&command(0, false), 2).expect("a walk");
        assert_eq!(p.walk.current, 0);
        assert!(!p.walk.looped);
        assert!(Points::of(&crate::game::commands::CommandData::default(), 2).is_none());
    }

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
        fn place_stall(&mut self) {}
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

    /// A walk under way is saved as the exe's sub-action 52 (`SubAction::Write` 0x00743C70 of what `MoveToPointsStart`
    /// 0x007457C0 added): the command's data with int 2 the start's mode and the walk's own fields over it, the core byte and
    /// Length 0; the writer clears flag 0, and a load of it walks on from the place it was walking to (int 5).
    #[test]
    fn a_walk_is_saved_as_its_sub_action_and_resumes_at_its_place() {
        let command = crate::game::commands::CommandData {
            kind: crate::game::commands::MOVE_TO_POINTS,
            // CommandMoveToMultiLocations (0x00673280): int 4 the count, ints 5 and 6 the first place (Paragon's int 1 too).
            ints: vec![0, 0, 0, 0, 3, 0, 0],
            locations: [5.0, 10.0, 15.0]
                .iter()
                .map(|x| crate::game::commands::Location {
                    position: Vec3::new(*x, 0.0, 0.0),
                    ..crate::game::commands::Location::default()
                })
                .collect(),
            flags: vec![false; 16],
            ..crate::game::commands::CommandData::default()
        };
        let (mut walk, _) = MultiMove::of_command(&command).expect("a walk");
        let mut line = Line::new();
        walk.first_run(&mut line, |p| p);
        while line.reached.is_empty() {
            assert_eq!(walk.run(&mut line), 0);
        }
        let saved = walk.saved(&command, 1);
        assert_eq!(saved.kind, crate::game::commands::SUBACTION_MOVE_POINTS);
        assert!(!saved.flag, "AddSubAction's core byte, 0");
        assert_eq!((saved.length_ms, saved.elapsed_ms), (0, 0));
        assert_eq!(saved.ints[2], 1, "int 2: the start's GetMovementMode");
        assert_eq!(saved.ints[4], 3, "int 4: the command's count, copied");
        assert_eq!(saved.ints[5], 1, "past the first place, walking to the second");
        assert_eq!(saved.ints[6], walk.ahead as i32);
        assert!(saved.flags[0], "begun");
        assert!(!saved.flags[LOOP_FLAG]);
        assert_eq!(saved.floats[2], walk.radius);
        assert_eq!(saved.vectors[1], walk.goal);
        assert_eq!(saved.vectors[PLACES_FIRST_VECTOR..], walk.places[..]);
        let flags = crate::game::carry_out::saved_subaction_flags(saved.kind, &saved.flags);
        assert_eq!(flags[0], 0, "set up again on a load");
        // Read back, the walk goes on from the place it was walking to, with the start's mode.
        let (list, _) = crate::game::carry_out::sub_actions::loaded(&command, vec![saved]);
        let Some(crate::game::carry_out::SubAction::MoveToMultiLocations(back)) = list.first().map(|e| &e.action)
        else {
            panic!("the walk through places comes back as its step");
        };
        assert_eq!((back.points.walk.current, back.points.mode), (1, 1));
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

    /// A creature standing at `at`, its move update answering as scripted: the walk's (flags 7) from `walk_answers`, then
    /// 0, leaving flag 4 as `flag4_after`; the look-ahead's (flags 9) from `ahead_answers`, then 0, setting flag 4 to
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
                at: Vec3::new(at, 0.0, 0.0),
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

    impl Mover for Script {
        type Path = Vec<f32>;
        fn slots(&mut self) -> &mut PathSlots<Vec<f32>> {
            &mut self.slots
        }
        fn here(&self) -> Vec3 {
            self.at
        }
        fn move_update(&mut self, walk: &mut MultiMove, flags: u32) -> i32 {
            let on_alternate = self.slots.current().is_empty();
            self.calls.push(Call {
                flags,
                goal: walk.goal,
                ahead_from: walk.ahead_from,
                new_goal: walk.new_goal,
                searching: walk.searching,
                on_alternate,
            });
            if flags == MOVE_AHEAD {
                if let Some(f) = self.ahead_flag4 {
                    walk.searching = f;
                }
                return if self.ahead_answers.is_empty() {
                    0
                } else {
                    self.ahead_answers.remove(0)
                };
            }
            walk.begun = true;
            walk.new_goal = false;
            walk.searching = self.flag4_after;
            if self.walk_answers.is_empty() {
                0
            } else {
                self.walk_answers.remove(0)
            }
        }
        fn place_stall(&mut self) {
            self.placed = Some(self.at);
        }
        fn raise_reached(&mut self, index: usize, count: usize) {
            self.reached.push((index, count));
        }
    }

    /// A walk through `places` on the x axis, its first run done with the places as they are, for a creature at `at`.
    fn script(places: &[f32], looped: bool, at: f32) -> (MultiMove, Script) {
        let places = places.iter().map(|x| Vec3::new(*x, 0.0, 0.0)).collect();
        let mut walk = MultiMove::new(places, 0, looped, 0.0, 0.0).unwrap();
        let mut s = Script::new(at);
        walk.first_run(&mut s, |p| p);
        (walk, s)
    }

    fn x(v: f32) -> Vec3 {
        Vec3::new(v, 0.0, 0.0)
    }

    /// The first run sets vector 2, the standing count's last place, to the creature's place (0x007A9C9C).
    #[test]
    fn the_first_run_places_the_standing_count_at_the_creature() {
        let (_, s) = script(&[5.0, 10.0], false, 2.0);
        assert_eq!(s.placed, Some(x(2.0)));
    }

    /// The first run sets flags 3, 4 and 14, makes each place its approach goal and lets the alternate path go (0x007A9CA1,
    /// 0x007A9D32, 0x007A9DB0).
    #[test]
    fn the_first_run_sets_its_flags_makes_the_goals_and_frees_the_alternate() {
        let places = vec![x(5.0), x(10.0)];
        let mut walk = MultiMove::new(places, 0, false, 0.0, 0.0).unwrap();
        let mut s = Script::new(0.0);
        s.slots.create_alternate_path();
        walk.first_run(&mut s, |p| p + x(1.0));
        assert!(walk.new_goal && walk.searching && walk.ahead_ready);
        assert_eq!(walk.places, vec![x(6.0), x(11.0)]);
        assert!(!s.slots.has_alternate_path());
        assert_eq!(s.slots.current(), &vec![1.0], "the primary current");
    }

    /// The arrival radius is float 0 less float 1 after `ClampRangeFloats`, never below 0 (0x007A9D58-0x007A9DAB).
    #[test]
    fn the_arrival_radius_is_the_clamped_most_less_least() {
        let radius = |most, least| MultiMove::new(vec![x(1.0)], 0, false, most, least).unwrap().radius;
        assert_eq!(radius(3.0, 1.0), 2.0);
        assert_eq!(radius(1.0, 3.0), 0.0);
        assert_eq!(radius(-1.0, -2.0), 0.0);
        assert_eq!(radius(2.0, -1.0), 2.0);
    }

    /// Each run sets vector 1 to the current place and runs the move update with flags 7 (0x007A9E1B-0x007A9E46).
    #[test]
    fn each_run_walks_to_the_current_place_with_flags_7() {
        let (mut walk, mut s) = script(&[5.0, 10.0, 15.0], false, 0.0);
        walk.current = 1;
        walk.run(&mut s);
        assert_eq!(s.calls[0].flags, MOVE_WALK);
        assert_eq!(s.calls[0].goal, x(10.0));
    }

    /// At the last place of a walk that does not loop the run answers the move update's answer, raising no event; any
    /// answer but 0 frees the alternate path (0x007A9E5D, 0x007A9F4D).
    #[test]
    fn the_last_place_answers_the_updates_answer_and_a_failure_frees_the_alternate() {
        let (mut walk, mut s) = script(&[5.0, 10.0], false, 10.0);
        walk.current = 1;
        s.slots.create_alternate_path();
        s.slots.select_primary_path();
        s.walk_answers = vec![0, 1];
        assert_eq!(walk.run(&mut s), 0);
        assert!(s.slots.has_alternate_path(), "0 keeps it");
        assert_eq!(walk.run(&mut s), 1);
        assert!(!s.slots.has_alternate_path());
        assert!(s.reached.is_empty(), "no event at the last place");
        assert!(s.aheads().is_empty());
    }

    /// While flag 4 is set after the update the run answers the update's answer, with no event and no look-ahead, a creature
    /// on its place too (0x007A9E68).
    #[test]
    fn a_run_still_searching_answers_the_updates_answer() {
        let (mut walk, mut s) = script(&[5.0, 10.0], false, 5.0);
        s.flag4_after = true;
        s.slots.create_alternate_path();
        s.slots.select_primary_path();
        assert_eq!(walk.run(&mut s), 0);
        assert!(s.slots.has_alternate_path());
        s.walk_answers = vec![-9];
        assert_eq!(walk.run(&mut s), -9);
        assert!(!s.slots.has_alternate_path());
        assert!(s.reached.is_empty() && s.aheads().is_empty());
        assert_eq!(walk.current, 0);
    }

    /// A walk that goes on tests its arrival within at least 1.5 ([`PASS_RADIUS`], 0x007A9EC0), a larger radius as it is.
    #[test]
    fn a_walk_that_goes_on_arrives_within_the_pass_radius() {
        let (mut walk, mut s) = script(&[PASS_RADIUS - 0.1, 10.0], false, 0.0);
        walk.run(&mut s);
        assert_eq!(s.reached, vec![(0, 2)]);
        let (mut walk, mut s) = script(&[PASS_RADIUS + 0.1, 10.0], false, 0.0);
        walk.run(&mut s);
        assert!(s.reached.is_empty());
        let mut walk = MultiMove::new(vec![x(2.5), x(10.0)], 0, false, 3.0, 0.0).unwrap();
        let mut s = Script::new(0.0);
        walk.first_run(&mut s, |p| p);
        walk.run(&mut s);
        assert_eq!(s.reached, vec![(0, 2)], "float 2 of 3 is kept");
    }

    /// An update answer that is not 0 raises the event 0x4F at the place even far from it, and the walk goes on to the next
    /// (0x007A9ED8 to 0x007AA0C3).
    #[test]
    fn a_failed_update_raises_the_event_and_goes_on() {
        let (mut walk, mut s) = script(&[10.0, 20.0, 30.0], false, 0.0);
        s.walk_answers = vec![-4];
        assert_eq!(walk.run(&mut s), 0);
        assert_eq!(s.reached, vec![(0, 3)]);
        assert_eq!(walk.current, 1);
        assert!(s.aheads().is_empty());
    }

    /// The event raised at a place is 0x4F on the creature, int 0 the place and int 1 the count (0x007AA0F7-0x007AA121).
    #[test]
    fn the_event_at_a_place_is_0x4f_with_its_index_and_count() {
        let e = reached_event(7, 1, 3);
        assert_eq!(e.kind, EVENT_REACHED);
        assert_eq!(e.creator, 7);
        assert_eq!(e.ints, vec![1, 3]);
    }

    /// After the last place of a loop the first is the next (0x007AA13C-0x007AA142); the run answers 0.
    #[test]
    fn a_loop_goes_from_its_last_place_to_its_first() {
        let (mut walk, mut s) = script(&[5.0, 10.0], true, 10.0);
        walk.current = 1;
        assert_eq!(walk.run(&mut s), 0);
        assert_eq!(s.reached, vec![(1, 2)]);
        assert_eq!(walk.current, 0);
    }

    /// At a place with the update's 0 and an alternate path in use, the alternate is adopted and the primary selected,
    /// flag 4 set to flag 14, and the run answers 0 (0x007AA158-0x007AA191).
    #[test]
    fn at_a_place_the_searched_alternate_is_adopted() {
        let (mut walk, mut s) = script(&[5.0, 10.0, 15.0], false, 5.0);
        s.slots.create_alternate_path();
        s.slots.current().push(2.0);
        s.slots.select_primary_path();
        walk.ahead = 1;
        walk.ahead_ready = false;
        walk.searching = true;
        walk.new_goal = false;
        assert_eq!(walk.run(&mut s), 0);
        assert_eq!(s.slots.primary(), &vec![2.0]);
        assert_eq!(s.slots.current(), &vec![2.0]);
        assert!(!s.slots.has_alternate_path());
        assert!(!walk.searching, "flag 4 is flag 14");
        assert!(!walk.new_goal);
        assert_eq!((walk.current, walk.ahead), (1, 1));
    }

    /// At a place with no alternate in use, or with an update answer not 0, flags 3 and 4 are set and int 6 is the new place
    /// (0x007AA1A8-0x007AA1C8); an alternate is not adopted after a failure (0x007AA158).
    #[test]
    fn at_a_place_with_no_alternate_the_next_is_searched_afresh() {
        let (mut walk, mut s) = script(&[5.0, 10.0, 15.0], false, 5.0);
        assert_eq!(walk.run(&mut s), 0);
        assert!(walk.new_goal && walk.searching);
        assert_eq!((walk.current, walk.ahead), (1, 1));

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

    /// Walking and not near the place, a look-ahead on the current place moves to the next, sets flag 14 and searches with
    /// flag 3 set (0x007A9FA1-0x007A9FD2); a loop's look-ahead wraps to the first place.
    #[test]
    fn a_fresh_look_ahead_searches_to_the_next_place() {
        let (mut walk, mut s) = script(&[5.0, 10.0, 15.0], false, 0.0);
        walk.ahead_ready = false;
        assert_eq!(walk.run(&mut s), 0);
        let a = s.aheads();
        assert_eq!(a.len(), 1);
        assert_eq!((a[0].goal, a[0].ahead_from), (x(10.0), x(5.0)));
        assert!(a[0].new_goal && a[0].searching);
        assert_eq!(walk.ahead, 1);

        let (mut walk, mut s) = script(&[5.0, 10.0], true, 0.0);
        walk.current = 1;
        walk.ahead = 1;
        walk.run(&mut s);
        assert_eq!(s.aheads()[0].goal, x(5.0));
        assert_eq!(walk.ahead, 0);
    }

    /// A look-ahead on the place before the current (wrapping below 0) searches again, without flag 3, only with flag 14
    /// set; any other look-ahead does nothing and the run answers the update's answer (0x007A9F29-0x007A9F47).
    #[test]
    fn a_pending_look_ahead_searches_again_only_with_flag_14() {
        let (mut walk, mut s) = script(&[5.0, 10.0, 15.0], false, 0.0);
        walk.ahead = 1;
        walk.ahead_ready = true;
        walk.run(&mut s);
        let a = s.aheads();
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].goal, x(10.0));
        assert!(!a[0].new_goal && a[0].searching);

        let (mut walk, mut s) = script(&[5.0, 10.0, 15.0], false, 0.0);
        walk.ahead = 1;
        walk.ahead_ready = false;
        assert_eq!(walk.run(&mut s), 0);
        assert!(s.aheads().is_empty());

        let (mut walk, mut s) = script(&[5.0, 10.0], true, 0.0);
        walk.current = 1;
        walk.ahead = 0;
        walk.ahead_ready = true;
        walk.run(&mut s);
        assert_eq!(s.aheads()[0].goal, x(5.0), "the place before 0 is the last");

        let (mut walk, mut s) = script(&[5.0, 10.0, 15.0], false, 0.0);
        walk.ahead = 2;
        walk.ahead_ready = true;
        assert_eq!(walk.run(&mut s), 0);
        assert!(s.aheads().is_empty());
    }

    /// No look-ahead searches past the last place of a walk that does not loop (0x007A9FD6): at the last place none runs.
    #[test]
    fn no_look_ahead_runs_past_the_last_place() {
        let (mut walk, mut s) = script(&[5.0, 10.0], false, 0.0);
        walk.current = 1;
        walk.ahead = 1;
        walk.run(&mut s);
        assert!(s.aheads().is_empty());
    }

    /// The look-ahead's search makes the alternate current, starts from the current place (vector 4), goes to the
    /// look-ahead's place (vector 1) and runs the update with flags 9 (0x007A9FE0-0x007AA05D).
    #[test]
    fn the_look_ahead_searches_on_the_alternate_with_flags_9() {
        let (mut walk, mut s) = script(&[5.0, 10.0, 15.0], false, 0.0);
        walk.run(&mut s);
        let a = s.aheads()[0].clone();
        assert_eq!(a.flags, MOVE_AHEAD);
        assert!(a.on_alternate);
        assert_eq!((a.ahead_from, a.goal), (x(5.0), x(10.0)));
        assert_eq!(walk.ahead_from, x(5.0));
        assert!(!s.calls[0].on_alternate, "the walk's own update on the primary");
    }

    /// A look-ahead search answering anything but 0 makes the run answer the first update's 0, the alternate left current
    /// and in use (0x007AA062-0x007AA07C).
    #[test]
    fn a_failed_look_ahead_answers_0_on_the_alternate() {
        let (mut walk, mut s) = script(&[5.0, 10.0, 15.0], false, 0.0);
        s.ahead_answers = vec![-9];
        assert_eq!(walk.run(&mut s), 0);
        assert!(s.slots.current().is_empty(), "the alternate is current");
        assert!(s.slots.has_alternate_path());
    }

    /// A look-ahead search answering 0 sets flag 14 to flag 4, clears flag 4, selects the primary and answers 0
    /// (0x007AA07F-0x007AA0AC).
    #[test]
    fn a_look_ahead_answering_0_keeps_flag_4_in_flag_14_and_selects_the_primary() {
        for still in [true, false] {
            let (mut walk, mut s) = script(&[5.0, 10.0, 15.0], false, 0.0);
            s.ahead_flag4 = Some(still);
            assert_eq!(walk.run(&mut s), 0);
            assert_eq!(walk.ahead_ready, still);
            assert!(!walk.searching);
            assert_eq!(s.slots.current(), &vec![1.0]);
            assert!(s.slots.has_alternate_path());
        }
    }

    /// A MoveToPoints command through three places on the x axis, with an object and a string in its data.
    fn points_command() -> crate::game::commands::CommandData {
        crate::game::commands::CommandData {
            kind: crate::game::commands::MOVE_TO_POINTS,
            ints: vec![0, 0, 0, 0, 3, 0, 0],
            objects: vec![7],
            strings: vec!["s".into()],
            locations: [5.0, 10.0, 15.0]
                .iter()
                .map(|x| crate::game::commands::Location {
                    position: Vec3::new(*x, 0.0, 0.0),
                    ..crate::game::commands::Location::default()
                })
                .collect(),
            flags: vec![false; 16],
            ..crate::game::commands::CommandData::default()
        }
    }

    /// `AddSubAction` (0x0073D4D0) stores the type its caller passes at +0: `MoveToPointsStart` (0x007457C0) passes 0x34, so
    /// the walk's record is sub-action 52.
    #[test]
    fn add_sub_action_0x0073d4d0_stores_the_type_the_start_passes() {
        let command = points_command();
        let (walk, _) = MultiMove::of_command(&command).expect("a walk");
        assert_eq!(
            walk.saved(&command, 0).kind,
            crate::game::commands::SUBACTION_MOVE_POINTS
        );
    }

    /// `AddSubAction` (0x0073D4D0) stores the data its caller passes at +0x1C as it is: `MoveToPointsStart` passes a copy of
    /// the command's data, so the record holds the command's ints, objects and strings.
    #[test]
    fn add_sub_action_0x0073d4d0_keeps_the_data_the_start_passes() {
        let command = points_command();
        let (walk, _) = MultiMove::of_command(&command).expect("a walk");
        let saved = walk.saved(&command, 0);
        assert_eq!(saved.ints[4], 3);
        assert_eq!(saved.objects, vec![7]);
        assert_eq!(saved.strings, vec!["s".to_string()]);
    }

    /// `AddSubAction` (0x0073D4D0) stores the caller's byte at +4: `MoveToPointsStart` passes 0, so the walk's core byte is
    /// clear.
    #[test]
    fn add_sub_action_0x0073d4d0_stores_the_core_byte_the_start_passes() {
        let command = points_command();
        let (walk, _) = MultiMove::of_command(&command).expect("a walk");
        assert!(!walk.saved(&command, 0).flag);
    }

    /// `AddSubAction` (0x0073D4D0) stores the caller's Length at +0x14: `MoveToPointsStart` passes 0, an untimed record
    /// whose TimeIndex the runner (0x0073CB60) never moves, even after the walk has run.
    #[test]
    fn add_sub_action_0x0073d4d0_stores_the_length_the_start_passes() {
        let command = points_command();
        let (mut walk, _) = MultiMove::of_command(&command).expect("a walk");
        let mut line = Line::new();
        walk.first_run(&mut line, |p| p);
        for _ in 0..5 {
            walk.run(&mut line);
        }
        let saved = walk.saved(&command, 0);
        assert_eq!((saved.length_ms, saved.elapsed_ms), (0, 0));
    }

    /// The record's other fields are as `SubAction::SubAction` (0x00742120) cleared them: no TimeIndex, LastTimeIndex,
    /// interruptible byte or delay.
    #[test]
    fn add_sub_action_0x0073d4d0_leaves_the_records_other_fields_zero() {
        let command = points_command();
        let (walk, _) = MultiMove::of_command(&command).expect("a walk");
        let saved = walk.saved(&command, 0);
        assert_eq!(
            (saved.elapsed_ms, saved.last_ms, saved.interruptable, saved.delay_ms),
            (0, 0, 0, 0)
        );
    }

    /// Two slots with plain paths: the primary walking `primary` from index 1, the alternate (created and current) `alternate`
    /// from index 1.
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

    /// `AdoptAlternatePath` (0x00A63210): the primary (+0x14) is the object the alternate (+0x18) was, its route and next
    /// waypoint as the look-ahead left them.
    #[test]
    fn adopt_alternate_path_0x00a63210_makes_the_alternate_the_primary() {
        let ahead = vec![Vec3::new(2.0, 0.0, 0.0), Vec3::new(3.0, 0.0, 0.0)];
        let mut slots = two_slots(vec![Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0)], ahead.clone());
        slots.adopt_alternate_path();
        assert_eq!(slots.primary().path, ahead);
        assert_eq!(slots.primary().next, 1);
    }

    /// `AdoptAlternatePath` (0x00A63210): the current path (+0x10) is the adopted one, which is now the primary, with no
    /// `SelectPrimaryPath` needed; what is written to the current path is written to the primary.
    #[test]
    fn adopt_alternate_path_0x00a63210_makes_the_adopted_path_current() {
        let ahead = vec![Vec3::new(2.0, 0.0, 0.0), Vec3::new(3.0, 0.0, 0.0)];
        let mut slots = two_slots(vec![Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0)], ahead.clone());
        slots.adopt_alternate_path();
        assert_eq!(slots.current().path, ahead);
        slots.current().next = 0;
        assert_eq!(slots.primary().next, 0, "the current path is the primary");
    }

    /// `CreateAlternatePath` (0x00A63240) sets the in-use byte (+0x1C): the alternate is had (`HasAlternatePath` 0x007A23A0).
    #[test]
    fn create_alternate_path_0x00a63240_puts_the_alternate_in_use() {
        let mut slots = PathSlots::new(vec![1]);
        assert!(!slots.has_alternate_path());
        slots.create_alternate_path();
        assert!(slots.has_alternate_path());
    }

    /// `CreateAlternatePath` (0x00A63240) with no alternate makes one with `MovementPath::MovementPath` (0x00A62B20), which
    /// clears it and `Reset`s it: no route, next 0, no search.
    #[test]
    fn create_alternate_path_0x00a63240_makes_a_fresh_alternate() {
        let mut slots = PathSlots::new(SlotPath {
            path: vec![Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0)],
            next: 1,
            ..SlotPath::default()
        });
        slots.create_alternate_path();
        let made = slots.current();
        assert!(made.path.is_empty());
        assert_eq!(made.next, 0);
        assert!(made.search.is_none());
    }

    /// `CreateAlternatePath` (0x00A63240) makes the alternate the current path (+0x10): what is written to the current one
    /// goes to the alternate, and the primary is as it was.
    #[test]
    fn create_alternate_path_0x00a63240_makes_the_alternate_current() {
        let primary = vec![Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0)];
        let mut slots = PathSlots::new(SlotPath {
            path: primary.clone(),
            next: 1,
            ..SlotPath::default()
        });
        slots.create_alternate_path();
        slots.current().path = vec![Vec3::new(5.0, 0.0, 0.0)];
        slots.current().next = 1;
        assert_eq!(slots.primary().path, primary);
        assert_eq!(slots.primary().next, 1);
        slots.select_primary_path();
        assert_eq!(slots.current().path, primary, "the written path was the alternate");
    }

    /// `CreateAlternatePath` (0x00A63240) with an alternate already there (+0x18 not null, 0x00A63268) makes none: the
    /// alternate keeps its route and next waypoint and is current again after the primary was selected.
    #[test]
    fn create_alternate_path_0x00a63240_keeps_an_alternate_already_there() {
        let ahead = vec![Vec3::new(2.0, 0.0, 0.0), Vec3::new(3.0, 0.0, 0.0)];
        let mut slots = two_slots(vec![Vec3::ZERO], ahead.clone());
        slots.select_primary_path();
        slots.create_alternate_path();
        assert_eq!(slots.current().path, ahead);
        assert_eq!(slots.current().next, 1);
        assert!(slots.has_alternate_path());
    }

    /// `CreateAlternatePath` (0x00A63240) again on an alternate in use and current changes nothing: the same alternate, still
    /// current and in use.
    #[test]
    fn create_alternate_path_0x00a63240_twice_changes_nothing() {
        let ahead = vec![Vec3::new(2.0, 0.0, 0.0), Vec3::new(3.0, 0.0, 0.0)];
        let mut slots = two_slots(vec![Vec3::ZERO], ahead.clone());
        slots.create_alternate_path();
        assert!(slots.has_alternate_path());
        assert_eq!(slots.current().path, ahead);
        assert_eq!(slots.current().next, 1);
        assert_eq!(slots.primary().path, vec![Vec3::ZERO]);
    }

    /// `SelectPrimaryPath` (0x00A632C0, +0x10 = +0x14): with the alternate current, the primary is current after it; what
    /// is written to the current path goes to the primary.
    #[test]
    fn select_primary_path_0x00a632c0_makes_the_primary_current() {
        let primary = vec![Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0)];
        let mut slots = two_slots(primary.clone(), vec![Vec3::new(2.0, 0.0, 0.0)]);
        slots.select_primary_path();
        assert_eq!(slots.current().path, primary);
        slots.current().next = 0;
        assert_eq!(slots.primary().next, 0, "the current path is the primary");
    }

    /// `SelectPrimaryPath` (0x00A632C0) writes only +0x10: the alternate (+0x18) keeps its route and next waypoint, and its
    /// in-use byte (+0x1C) stays set, so it is still had (`HasAlternatePath` 0x007A23A0) and current again once created.
    #[test]
    fn select_primary_path_0x00a632c0_leaves_the_alternate_and_its_in_use_byte() {
        let ahead = vec![Vec3::new(2.0, 0.0, 0.0), Vec3::new(3.0, 0.0, 0.0)];
        let mut slots = two_slots(vec![Vec3::ZERO], ahead.clone());
        slots.select_primary_path();
        assert!(slots.has_alternate_path());
        slots.create_alternate_path();
        assert_eq!(slots.current().path, ahead);
        assert_eq!(slots.current().next, 1);
    }

    /// `SelectPrimaryPath` (0x00A632C0) with the primary already current changes nothing, and again changes nothing.
    #[test]
    fn select_primary_path_0x00a632c0_with_the_primary_current_changes_nothing() {
        let mut slots = PathSlots::new(vec![1, 2]);
        slots.select_primary_path();
        assert_eq!(slots.current(), &mut vec![1, 2]);
        assert_eq!(slots.primary(), &vec![1, 2]);
        assert!(!slots.has_alternate_path());
        let mut slots = two_slots(vec![Vec3::ZERO], vec![Vec3::new(2.0, 0.0, 0.0)]);
        slots.select_primary_path();
        slots.select_primary_path();
        assert_eq!(slots.current().path, vec![Vec3::ZERO]);
        assert!(slots.has_alternate_path());
    }

    /// `AdoptAlternatePath` (0x00A63210) clears the in-use byte (+0x1C): the alternate slot it leaves is not had
    /// (`HasAlternatePath` 0x007A23A0), so the sub-action (0x007A9BD0) does not adopt again until a new look-ahead.
    #[test]
    fn adopt_alternate_path_0x00a63210_leaves_no_alternate_in_use() {
        let mut slots = two_slots(vec![Vec3::ZERO], vec![Vec3::new(2.0, 0.0, 0.0)]);
        assert!(slots.has_alternate_path());
        slots.adopt_alternate_path();
        assert!(!slots.has_alternate_path());
    }

    /// `MovementPath::Free` (0x00A625B0) then `Reset` (0x00A62890) on the old primary, which goes to the alternate slot: it
    /// holds nothing of the old primary, no waypoint, no next, no search. `CreateAlternatePath` (0x00A63240) keeps the slot
    /// there, so it shows what the slot holds.
    #[test]
    fn adopt_alternate_path_0x00a63210_leaves_the_old_primary_emptied_in_the_alternate_slot() {
        let mut slots = two_slots(
            vec![Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0)],
            vec![Vec3::new(2.0, 0.0, 0.0), Vec3::new(3.0, 0.0, 0.0)],
        );
        slots.adopt_alternate_path();
        slots.create_alternate_path();
        let freed = slots.current();
        assert!(freed.path.is_empty());
        assert_eq!(freed.next, 0);
        assert!(freed.search.is_none());
    }

    /// The next look-ahead after an adoption (`CreateAlternatePath` 0x00A63240 on the slot left by 0x00A63210) starts
    /// empty and is the current path, and what it is given leaves the adopted primary as it was.
    #[test]
    fn a_look_ahead_after_adopt_alternate_path_0x00a63210_starts_empty_beside_the_primary() {
        let ahead = vec![Vec3::new(2.0, 0.0, 0.0), Vec3::new(3.0, 0.0, 0.0)];
        let mut slots = two_slots(vec![Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0)], ahead.clone());
        slots.adopt_alternate_path();
        slots.create_alternate_path();
        assert!(slots.has_alternate_path());
        assert!(slots.current().path.is_empty());
        slots.current().path = vec![Vec3::new(4.0, 0.0, 0.0)];
        assert_eq!(slots.primary().path, ahead);
        assert_eq!(slots.primary().next, 1);
    }

    /// `MovementPath::Free` (0x00A625B0) of a slot with no path object (+0x14 null) does nothing (0x00A625B9): a slot never
    /// given one, or one already freed, stays as it is, the primary untouched and no alternate appearing.
    #[test]
    fn movement_path_free_0x00a625b0_of_no_path_changes_nothing() {
        let mut slots = PathSlots::new(vec![1, 2]);
        slots.free_alternate();
        assert!(!slots.has_alternate_path());
        assert_eq!(slots.primary(), &vec![1, 2]);
        assert_eq!(slots.current(), &mut vec![1, 2]);
        slots.create_alternate_path();
        slots.current().push(3);
        slots.free_alternate();
        slots.free_alternate();
        assert!(!slots.has_alternate_path());
        assert_eq!(slots.primary(), &vec![1, 2]);
        assert_eq!(slots.current(), &mut vec![1, 2]);
    }

    /// `MovementPath::Free` (0x00A625B0) destroys the slot's whole path object: none of the old route's waypoints is left,
    /// so what the slot is given next is all it holds. Here the old primary, freed and `Reset` (0x00A62890) by
    /// `AdoptAlternatePath` (0x00A63210) into the alternate slot.
    #[test]
    fn movement_path_free_0x00a625b0_leaves_none_of_the_old_route() {
        let mut slots = two_slots(
            vec![Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0), Vec3::new(2.0, 0.0, 0.0)],
            vec![Vec3::new(5.0, 0.0, 0.0), Vec3::new(6.0, 0.0, 0.0)],
        );
        slots.adopt_alternate_path();
        slots.create_alternate_path();
        slots.current().path.push(Vec3::new(9.0, 0.0, 0.0));
        assert_eq!(slots.current().path, vec![Vec3::new(9.0, 0.0, 0.0)]);
    }

    /// `MovementPath::NextWaypoint` (0x00A625E0): the index as last set, 1 for a path given, then as the walk advances it
    /// (`AdvanceWaypoint` 0x00A63E10).
    #[test]
    fn next_waypoint_0x00a625e0_is_the_index_as_set() {
        let mut walker = MovementController::<()> {
            path: vec![Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0), Vec3::new(2.0, 0.0, 0.0)],
            next: 1,
            ..Default::default()
        };
        assert_eq!(walker.next, 1);
        walker.pass_waypoint();
        assert_eq!(walker.next, 2);
    }

    /// `MovementPath::NextWaypoint` (0x00A625E0) with no path object (+0x14 null) is 0 (0x00A625E3): a new controller's, a
    /// cleared path's, a stopped walker's, and a fresh path's that `Reset` (0x00A62890) made.
    #[test]
    fn next_waypoint_0x00a625e0_of_no_path_is_zero() {
        let mut walker = MovementController::<()>::default();
        assert_eq!(walker.next, 0);
        walker.path = vec![Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0), Vec3::new(2.0, 0.0, 0.0)];
        walker.next = 2;
        walker.clear_path();
        assert_eq!(walker.next, 0);
        walker.path = vec![Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0)];
        walker.next = 1;
        walker.stop_movement(false);
        assert_eq!(walker.next, 0);
        let mut slots = PathSlots::new(SlotPath {
            path: vec![Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0)],
            next: 1,
            ..SlotPath::default()
        });
        slots.create_alternate_path();
        slots.adopt_alternate_path();
        assert_eq!(
            slots.primary().next,
            0,
            "the adopted fresh alternate has no waypoint index"
        );
    }

    /// `MovementPath::NextWaypoint` (0x00A625E0) only reads: a reader of it (`HoldAtWaypoint` 0x00A62BC0) leaves the path and
    /// the index as they were.
    #[test]
    fn next_waypoint_0x00a625e0_changes_nothing() {
        let walker = MovementController::<()> {
            path: vec![Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0), Vec3::new(2.0, 0.0, 0.0)],
            next: 1,
            ..Default::default()
        };
        assert_eq!(walker.hold_at_waypoint(), Some(Vec3::new(1.0, 0.0, 0.0)));
        assert_eq!(walker.next, 1);
        assert_eq!(walker.path.len(), 3);
    }

    /// `MovementPath::ClearWaypoints` (0x00A62610, through `MovementPath::Clear` 0x00A62F30): every waypoint is dropped
    /// (`Pathfinding::Path::ClearWaypoints` 0x00A48440 resizes the waypoints to 0).
    #[test]
    fn clear_waypoints_0x00a62610_drops_them_all() {
        let mut walker = MovementController::<()> {
            path: vec![Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0), Vec3::new(2.0, 0.0, 0.0)],
            ..Default::default()
        };
        walker.clear_path();
        assert!(walker.path.is_empty());
    }

    /// `MovementPath::ClearWaypoints` (0x00A62610) resets the path's follower with the waypoints (`PathFollower::Reset`
    /// 0x00A474A0): nothing of the old follow is left, no waypoint to hold and a walk on the cleared path from its beginning.
    #[test]
    fn clear_waypoints_0x00a62610_resets_the_follower() {
        let mut walker = MovementController::<()> {
            path: vec![Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0), Vec3::new(2.0, 0.0, 0.0)],
            next: 2,
            ..Default::default()
        };
        walker.clear_path();
        assert_eq!(walker.next, 0);
        assert_eq!(walker.hold_at_waypoint(), None, "nothing is left to hold");
    }

    /// `MovementPath::ClearWaypoints` (0x00A62610) touches only the path: a moving walker is still moving, no stop asked
    /// (`Clear` 0x00A62F30 calls no `RequestStop` and sets no state).
    #[test]
    fn clear_waypoints_0x00a62610_leaves_the_movement_state() {
        let mut walker = MovementController::<()>::default();
        walker.set_state(crate::ai::movement::Motion::Moving);
        walker.path = vec![Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0)];
        walker.next = 1;
        walker.clear_path();
        assert!(matches!(walker.motion, crate::ai::movement::Motion::Moving));
        assert!(!walker.stop_pending);
    }

    /// `MovementPath::ClearWaypoints` (0x00A62610) with no path object (+0x14 null) does nothing (0x00A62615): the walker
    /// stays pathless, its index 0, and clearing again changes nothing.
    #[test]
    fn clear_waypoints_0x00a62610_of_no_path_changes_nothing() {
        let mut walker = MovementController::<()>::default();
        walker.clear_path();
        assert!(walker.path.is_empty());
        assert_eq!(walker.next, 0);
        walker.clear_path();
        assert!(walker.path.is_empty());
        assert_eq!(walker.next, 0);
        assert_eq!(walker.hold_at_waypoint(), None);
    }

    /// `MovementPath::GetWaypoint` (0x00A62620): an index inside the path gives that waypoint's x, y and z exactly
    /// (`Pathfinding::Path::GetWaypoint` 0x00A47620, copied by `Vector3::CopyXYZ` 0x004D4580).
    #[test]
    fn a_waypoint_in_range_is_the_point_at_its_index() {
        let walker = MovementController::<()> {
            path: vec![
                Vec3::new(1.0, 2.0, 3.0),
                Vec3::new(4.0, 5.0, 6.0),
                Vec3::new(7.0, 8.0, 9.0),
            ],
            ..Default::default()
        };
        assert_eq!(walker.path.first().copied(), Some(Vec3::new(1.0, 2.0, 3.0)));
        assert_eq!(walker.path.get(1).copied(), Some(Vec3::new(4.0, 5.0, 6.0)));
        assert_eq!(walker.path.get(2).copied(), Some(Vec3::new(7.0, 8.0, 9.0)));
    }

    /// An index at or past the point count gives no waypoint (the exe's `Vector3::Zero`, 0x00A4764A).
    #[test]
    fn a_waypoint_past_the_path_is_none() {
        let walker = MovementController::<()> {
            path: vec![Vec3::new(1.0, 2.0, 3.0), Vec3::new(4.0, 5.0, 6.0)],
            ..Default::default()
        };
        assert_eq!(walker.path.get(2), None);
        assert_eq!(walker.path.get(5), None);
    }

    /// A path with no points gives no waypoint at any index, 0 included (the count 0 with no array, 0x00A4762F).
    #[test]
    fn an_empty_path_has_no_waypoint() {
        let walker = MovementController::<()>::default();
        assert_eq!(walker.path.first(), None);
        assert_eq!(walker.path.get(1), None);
    }

    /// Reading a waypoint leaves the path and the next-waypoint index as they were.
    #[test]
    fn reading_a_waypoint_changes_nothing() {
        let walker = MovementController::<()> {
            path: vec![Vec3::new(1.0, 2.0, 3.0), Vec3::new(4.0, 5.0, 6.0)],
            next: 1,
            ..Default::default()
        };
        let before = walker.path.clone();
        assert_eq!(walker.path.first().copied(), Some(Vec3::new(1.0, 2.0, 3.0)));
        assert_eq!(walker.path.get(walker.next).copied(), Some(Vec3::new(4.0, 5.0, 6.0)));
        assert_eq!(walker.path, before);
        assert_eq!(walker.next, 1);
    }

    /// `MovementController::GetWaypoint` (0x00A62FD0) as `AdvanceAlongPath` (0x00A63F40) reads it: the step goes toward the
    /// controller's waypoint at its next index, not the path's first or last.
    #[test]
    fn the_follower_steps_toward_the_waypoint_at_its_next_index() {
        let walker = MovementController::<()> {
            path: vec![Vec3::ZERO, Vec3::new(0.0, 4.0, 0.0), Vec3::new(8.0, 4.0, 0.0)],
            next: 1,
            ..Default::default()
        };
        let path: Vec<Vec2> = walker.path.iter().map(|p| p.xy()).collect();
        let advance =
            crate::ai::movement::aim_along_path(Vec2::ZERO, &path, walker.next, 0.0, 1.0, Vec2::new(1.0, 0.0));
        assert_eq!(advance.position, Vec2::new(0.0, 1.0));
        assert_eq!(advance.direction, Vec2::new(0.0, 1.0));
        assert!(!advance.passed);
        assert!(!advance.done);
    }

    /// `MovementController::GetNextWaypoint` (0x00A62FF0): the path's point at the next index (`NextWaypoint` 0x00A625E0 into
    /// `GetWaypoint` 0x00A62620).
    #[test]
    fn the_next_waypoint_is_the_point_at_the_next_index() {
        let walker = MovementController::<()> {
            path: vec![
                Vec3::new(1.0, 0.0, 0.0),
                Vec3::new(2.0, 3.0, 0.0),
                Vec3::new(4.0, 5.0, 0.0),
            ],
            next: 2,
            ..Default::default()
        };
        assert_eq!(walker.path.get(walker.next).copied(), Some(Vec3::new(4.0, 5.0, 0.0)));
    }

    /// With no path the index is 0 (0x00A625E7) and the empty path gives no waypoint for it.
    #[test]
    fn no_path_has_no_next_waypoint() {
        let walker = MovementController::<()>::default();
        assert_eq!(walker.next, 0);
        assert_eq!(walker.path.get(walker.next), None);
    }

    /// The next index past the last point gives no waypoint (`Pathfinding::Path::GetWaypoint` 0x00A47620's range test).
    #[test]
    fn a_next_index_past_the_path_has_no_next_waypoint() {
        let walker = MovementController::<()> {
            path: vec![Vec3::new(1.0, 0.0, 0.0), Vec3::new(2.0, 0.0, 0.0)],
            next: 2,
            ..Default::default()
        };
        assert_eq!(walker.path.get(walker.next), None);
    }

    /// A waypoint passed (`AdvanceWaypoint` 0x00A63E10): the next waypoint is the point after it.
    #[test]
    fn passing_a_waypoint_makes_the_following_point_next() {
        let mut walker = MovementController::<()> {
            path: vec![
                Vec3::new(1.0, 0.0, 0.0),
                Vec3::new(2.0, 0.0, 0.0),
                Vec3::new(3.0, 0.0, 0.0),
            ],
            next: 1,
            ..Default::default()
        };
        assert_eq!(walker.path.get(walker.next).copied(), Some(Vec3::new(2.0, 0.0, 0.0)));
        walker.pass_waypoint();
        assert_eq!(walker.path.get(walker.next).copied(), Some(Vec3::new(3.0, 0.0, 0.0)));
    }

    /// An open 20 x 20 walk grid of half-metre cells.
    fn open_grid() -> crate::ai::pathfinding::grid::WalkGrid {
        crate::ai::pathfinding::grid::WalkGrid::new(crate::ai::pathfinding::grid::Grid {
            columns: 20,
            rows: 20,
            cell_size: 0.5,
            padding: 0.25,
            cells: vec![0; 400],
            heights: vec![0; 400],
            ..Default::default()
        })
    }

    /// One RequestPath call on `grid` from `from` to `to`, with the search kept in `search`.
    fn request(
        grid: &crate::ai::pathfinding::grid::WalkGrid,
        search: &mut Option<crate::ai::pathfinding::request_path::PathSearch>,
        from: Vec2,
        to: Vec2,
    ) -> crate::ai::pathfinding::request_path::Answer {
        grid.request(
            search,
            from,
            to,
            crate::ai::pathfinding::Mover::default(),
            Some(0),
            &|_| false,
            None,
            None,
            &mut crate::random::Randoms::default(),
        )
        .answer
    }

    /// A walker halfway along a three-point path whose search has answered 1 (found, +0x9D).
    fn walker_with_found_search(grid: &crate::ai::pathfinding::grid::WalkGrid) -> MovementController<()> {
        let mut search = None;
        let (a, b) = (grid.centre(10, 2).xy(), grid.centre(10, 17).xy());
        let answer = request(grid, &mut search, a, b);
        assert!(
            matches!(
                answer,
                crate::ai::pathfinding::request_path::Answer::Path { done: true, .. }
            ),
            "{answer:?}"
        );
        MovementController::<()> {
            path: vec![Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0), Vec3::new(2.0, 0.0, 0.0)],
            next: 2,
            search,
            ..Default::default()
        }
    }

    /// `MovementPath::Reset` (0x00A62890) in the move update's search block: the old path object freed and a new empty one
    /// made (0x00A628D3..0x00A6290C), so no waypoint is left.
    #[test]
    fn a_reset_path_has_no_waypoints() {
        let mut walker = walker_with_found_search(&open_grid());
        walker.stop_movement(false);
        assert!(walker.path.is_empty());
        assert_eq!(walker.path.first(), None);
    }

    /// A fresh path object's follower index (+0x88) is 0: after a reset the next waypoint is 0.
    #[test]
    fn a_reset_path_has_next_waypoint_zero() {
        let mut walker = walker_with_found_search(&open_grid());
        assert_eq!(walker.next, 2);
        walker.stop_movement(false);
        assert_eq!(walker.next, 0);
    }

    /// The found byte (+0x9D, 0x00A628C5) and the search's ends (0x00A6290F..0x00A62936) are zeroed: no search is kept, and
    /// the next RequestPath (0x0073EA80) searches afresh rather than answering 1 at once (0x0073EAFD).
    #[test]
    fn a_reset_path_keeps_no_search() {
        let grid = open_grid();
        let mut walker = walker_with_found_search(&grid);
        assert!(
            walker
                .search
                .as_ref()
                .is_some_and(crate::ai::pathfinding::request_path::PathSearch::found)
        );
        walker.stop_movement(false);
        assert!(walker.search.is_none());
        let (a, b) = (grid.centre(4, 4).xy(), grid.centre(15, 15).xy());
        assert_ne!(
            request(&grid, &mut walker.search, a, b),
            crate::ai::pathfinding::request_path::Answer::Found
        );
    }

    /// Reset writes nothing of the held waypoint (+0x18, +0x20): the waypoint a begun walk held before the reset
    /// (`HoldAtWaypoint` 0x00A62BC0) is still the one it walks to after it.
    #[test]
    fn a_reset_keeps_the_held_waypoint() {
        let mut walker = MovementController::<()> {
            path: vec![Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0), Vec3::new(2.0, 0.0, 0.0)],
            next: 1,
            ..Default::default()
        };
        let held = walker.hold_at_waypoint();
        walker.stop_movement(false);
        assert_eq!(held, Some(Vec3::new(1.0, 0.0, 0.0)));
        assert_eq!(walker.hold_at_waypoint(), None, "the path itself is gone");
    }

    /// With no path object (+0x14 null) Reset frees nothing and still makes a fresh empty one: no waypoint, index 0, no
    /// search.
    #[test]
    fn resetting_no_path_leaves_a_fresh_empty_one() {
        let mut walker = MovementController::<()>::default();
        walker.stop_movement(false);
        assert!(walker.path.is_empty());
        assert_eq!(walker.next, 0);
        assert!(walker.search.is_none());
    }

    /// `HasAlternatePath` (0x007A23A0) with +0x18 null is false (0x007A23AA): a new controller's, or one freed, is not had.
    #[test]
    fn has_alternate_path_0x007a23a0_is_false_with_no_alternate() {
        let mut slots = PathSlots::new(vec![1]);
        assert!(!slots.has_alternate_path());
        slots.create_alternate_path();
        slots.free_alternate();
        assert!(!slots.has_alternate_path());
    }

    /// `HasAlternatePath` (0x007A23A0) with an alternate there (+0x18 not null) and its in-use byte (+0x1C) set is true.
    #[test]
    fn has_alternate_path_0x007a23a0_is_true_with_an_alternate_in_use() {
        let mut slots = PathSlots::new(vec![1]);
        slots.create_alternate_path();
        assert!(slots.has_alternate_path());
    }

    /// `HasAlternatePath` (0x007A23A0) with the in-use byte (+0x1C) clear is false though an alternate is there (+0x18 not
    /// null): `AdoptAlternatePath` (0x00A63210) leaves a fresh alternate in the slot with the byte clear.
    #[test]
    fn has_alternate_path_0x007a23a0_is_false_with_an_alternate_not_in_use() {
        let mut slots = PathSlots::new(vec![1]);
        slots.create_alternate_path();
        slots.adopt_alternate_path();
        assert!(!slots.has_alternate_path());
        slots.create_alternate_path();
        assert!(slots.has_alternate_path(), "the slot's alternate is put in use again");
    }

    /// `HasAlternatePath` (0x007A23A0) only reads: the current path and the primary are as they were.
    #[test]
    fn has_alternate_path_0x007a23a0_changes_nothing() {
        let mut slots = PathSlots::new(vec![1]);
        slots.create_alternate_path();
        slots.current().push(7);
        assert!(slots.has_alternate_path());
        assert!(slots.has_alternate_path());
        assert_eq!(slots.current(), &mut vec![7]);
        assert_eq!(slots.primary(), &vec![1]);
    }

    /// `MovementPath::MovementPath` (0x00A62B20) ends in `Reset` (0x00A62890), which puts a new empty `Pathfinding::Path` at
    /// +0x14: a new path has no waypoints.
    #[test]
    fn movement_path_0x00a62b20_a_new_path_has_no_waypoints() {
        assert!(SlotPath::default().path.is_empty());
    }

    /// `NextWaypoint` (0x00A625E0) reads +0x88 of the new `Path` `Reset` made: 0.
    #[test]
    fn movement_path_0x00a62b20_a_new_paths_next_waypoint_is_zero() {
        assert_eq!(SlotPath::default().next, 0);
    }

    /// `Reset` zeroes +0 (the in-the-way state) and +4 (its ms): nothing pending.
    #[test]
    fn movement_path_0x00a62b20_a_new_paths_in_the_way_state_is_clear() {
        assert_eq!(SlotPath::default().blocked, Blocked::Clear);
    }

    /// `Reset` zeroes the +8 byte, the +0x94 count and the +0x9D found byte: no search under way, nothing found.
    #[test]
    fn movement_path_0x00a62b20_a_new_path_has_no_search() {
        assert!(SlotPath::default().search.is_none());
    }

    /// `CreateAlternatePath` (0x00A63240) constructs its alternate (0x00A62B20) where there is none: an empty path, in use and
    /// current, the primary's waypoints left; one already there keeps what it holds.
    #[test]
    fn create_alternate_path_constructs_an_empty_movement_path_0x00a62b20_where_there_is_none() {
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
        assert!(made.path.is_empty());
        assert_eq!((made.next, made.blocked), (0, Blocked::Clear));
        assert!(made.search.is_none());
        made.path.push(Vec3::Y);
        made.next = 2;
        slots.select_primary_path();
        assert_eq!(slots.primary().path, vec![Vec3::ZERO, Vec3::X]);
        assert_eq!(slots.primary().next, 1);
        slots.create_alternate_path();
        assert_eq!(
            slots.current().path,
            vec![Vec3::Y],
            "an alternate already there is not made again"
        );
        assert_eq!(slots.current().next, 2);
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

#[cfg(test)]
mod walker_tests {
    use super::*;
    use crate::ai::movement::Motion;

    /// No safe spot anywhere.
    fn nowhere(
        _: &WalkGrid,
        _: Vec3,
        _: f32,
        _: Option<Vec2>,
        _: &crate::world::placement::SafeProbe,
        _: crate::ai::pathfinding::Mover,
    ) -> Option<Vec3> {
        None
    }

    /// One move update of `walk` for a creature at `here` with no walk grid, its controller moving along a path.
    fn update(walk: &mut MultiMove, here: Vec3, blocked: Blocked, flags: u32) -> (i32, MovementController) {
        let mut world = World::default();
        let mut walker = MovementController::<()> {
            motion: Motion::Moving,
            path: vec![Vec3::ZERO, Vec3::X],
            next: 1,
            ..Default::default()
        };
        let mut stall = crate::game::combat::melee_ring::Stall::default();
        let mut slots = PathSlots::new(SlotPath::default());
        slots.current().blocked = blocked;
        let mut mover = MultiMoveWalker {
            world: &mut world,
            ctx: PathContext {
                data: None,
                scene: None,
                focus: None,
                safe_spot: &nowhere,
            },
            grid: None,
            object: 1,
            here,
            walker: &mut walker,
            stall: &mut stall,
            slots: &mut slots,
            ms: 33.0,
            met: false,
            reached: Vec::new(),
        };
        let answer = mover.update(walk, flags);
        (answer, walker)
    }

    /// The first run's goals take floats 0 and 1 as the data holds them, read (0x007A9CC6, 0x007A9CD3) before
    /// `ClampRangeFloats` (0x007A9D53): a float 1 below 0 puts the goal on the far side of the place from the creature
    /// (`PlainApproachGoal` 0x007A31C0: the place plus the unit vector to the creature times float 1), where no spot is safe.
    #[test]
    fn the_first_goals_take_the_floats_before_they_are_clamped() {
        let mut world = World::default();
        let grid = WalkGrid::new(crate::ai::pathfinding::grid::Grid {
            columns: 20,
            rows: 20,
            cell_size: 0.5,
            padding: 0.25,
            cells: vec![0; 400],
            heights: vec![0; 400],
            ..Default::default()
        });
        let ctx = PathContext {
            data: None,
            scene: None,
            focus: None,
            safe_spot: &nowhere,
        };
        let places = [Vec3::new(5.0, 0.0, 0.0)];
        let goals = first_goals(
            &mut world,
            &ctx,
            Some(&grid),
            1,
            Vec2::new(0.0, 0.0),
            &places,
            (1.0, -2.0),
        );
        assert_eq!(goals, vec![Vec3::new(7.0, 0.0, 0.0)]);
        let goals = first_goals(
            &mut world,
            &ctx,
            Some(&grid),
            1,
            Vec2::new(0.0, 0.0),
            &places,
            (1.0, 2.0),
        );
        assert_eq!(goals, vec![Vec3::new(3.0, 0.0, 0.0)]);
    }

    /// The first run sets vector 2 to the creature's place (0x007A9C9C), whatever an earlier walk left there: a creature that
    /// then stands is counted from its first walk part (`MoveUpdate` 0x007A9130 compares each with vector 2), and fails after
    /// more than 1,000 ms of 100 ms updates, the eleventh.
    #[test]
    fn the_first_run_makes_the_creatures_place_the_standing_counts_last() {
        let here = Vec3::new(2.0, 0.0, 0.0);
        let mut world = World::default();
        let mut walker = MovementController::<()>::default();
        let mut stall = crate::game::combat::melee_ring::Stall::default();
        stall.placed(Vec2::new(40.0, 0.0));
        let mut slots = PathSlots::new(SlotPath::default());
        let mut mover = MultiMoveWalker {
            world: &mut world,
            ctx: PathContext {
                data: None,
                scene: None,
                focus: None,
                safe_spot: &nowhere,
            },
            grid: None,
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
        let failed = (0..100).position(|_| stall.stood(here.xy(), 100.0, true, 2));
        assert_eq!(failed, Some(10));
    }

    fn two_places() -> MultiMove {
        MultiMove::new(
            vec![Vec3::new(5.0, 0.0, 0.0), Vec3::new(9.0, 0.0, 0.0)],
            0,
            false,
            0.0,
            0.0,
        )
        .expect("a walk")
    }

    /// `MoveUpdate` (0x007A9130): waiting for a creature in the way (state 4) answers 0 at the head (0x007A9190), the
    /// controller untouched.
    #[test]
    fn move_update_0x007a9130_waits_out_a_creature_in_the_way() {
        let mut walk = two_places();
        let (answer, walker) = update(&mut walk, Vec3::ZERO, Blocked::Waiting(300), MOVE_WALK);
        assert_eq!(answer, 0);
        assert_eq!(walker.motion, Motion::Moving);
        assert!(!walk.begun);
    }

    /// No path (5 or 8; here no walk grid): `StopMovement(true)` and -4.
    #[test]
    fn move_update_0x007a9130_stops_and_fails_with_no_path() {
        let mut walk = two_places();
        let (answer, walker) = update(&mut walk, Vec3::ZERO, Blocked::Clear, MOVE_WALK);
        assert_eq!(answer, -4);
        assert_eq!(walker.motion, Motion::Stopping);
        assert!(walker.path.is_empty());
    }

    /// Within the band of vector 1 and float 2 (`WithinBand` 0x007A964C) the walk part stops the controller and answers 1; the
    /// look-ahead's search (no bit 2) never walks.
    #[test]
    fn move_update_0x007a9130_arrives_within_the_band() {
        let mut walk = two_places();
        walk.begun = true;
        let at_goal = walk.goal;
        let (answer, walker) = update(&mut walk, at_goal, Blocked::Clear, MOVE_WALK);
        assert_eq!(answer, 1);
        assert_eq!(walker.motion, Motion::Stopping);
        let mut ahead = two_places();
        ahead.begun = true;
        let (answer, walker) = update(&mut ahead, at_goal, Blocked::Clear, MOVE_AHEAD);
        assert_eq!(answer, 0);
        assert_eq!(walker.motion, Motion::Moving);
    }
}
