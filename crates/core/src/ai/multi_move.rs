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

use crate::ai::ai_level;
use crate::ai::in_way::Blocked;
use crate::ai::move_update::{PathCall, PathContext, mover_of, plain_goal, request_path};
use crate::ai::movement;
use crate::ai::movement::movement_controller::MovementController;
use crate::ai::pathfinding::request_path::Answer;
use crate::ai::pathfinding::request_path::PathSearch;
use crate::game::Game;
use crate::game::approach;
use crate::game::approach::{decides_run_or_walk, fighting};
use crate::game::combat::melee_ring::within_band;
use crate::game::commands::queue;
use crate::game::performing::runs;
use crate::math::Vec2;
use crate::math::Vec3;
use crate::world::World;
use crate::world::game::Data;
use crate::world::placement;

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
pub(crate) const PLACES_FIRST_VECTOR: usize = 5;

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
        let (most, least) = approach::clamp_range(most, least);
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
        let mut data = command.to_saved().data;
        data.set_int(2, mode);
        data.set_int(5, self.current as i32);
        data.set_int(6, self.ahead as i32);
        data.set_flag(0, i32::from(self.begun));
        data.set_flag(3, i32::from(self.new_goal));
        data.set_flag(4, i32::from(self.searching));
        data.set_flag(14, i32::from(self.ahead_ready));
        data.set_flag(LOOP_FLAG, i32::from(self.looped));
        data.set_float(2, self.radius);
        data.set_vector(1, self.goal);
        data.set_vector(4, self.ahead_from);
        for (i, place) in self.places.iter().enumerate() {
            data.set_vector(PLACES_FIRST_VECTOR + i, *place);
        }
        crate::game::commands::Subaction {
            kind: crate::game::commands::SUBACTION_MOVE_POINTS,
            data,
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
    event.data.set_ints(vec![index as i32, count as i32]);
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
/// controller, its standing count and its two path slots, over the world (and its area's walk grid) and the area.
///
/// Between runs the controller holds the current slot's path (its `path` and `next`); for a run the host puts it into the slot
/// and takes it back after, so that the slot the controller's +0x10 names is the one walked, as in the exe, and a path is never
/// held twice. The in-the-way state lives on the path object (`[creature+0xA40]` is the current path's +0), so it moves with its
/// slot too.
pub struct MultiMoveWalker<'a, 'g, N> {
    /// The game the walk runs in, for its world and its tables.
    pub game: &'a mut Game<'g>,
    pub ctx: PathContext<'a>,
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

impl<N> MultiMoveWalker<'_, '_, N> {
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
            let call = PathCall {
                object: self.object,
                follower: slot.next,
                level: self.walker.model_lod,
                from: from.xy(),
                to: goal.xy(),
            };
            let tables = self.game.tables();
            let answer = request_path(self.game.world, tables, &self.ctx, &mut slot.search, call);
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
                            self.game.world.movement_enabled(self.object),
                            crate::world::objects::scene::controller_drawn(self.game.world, self.object),
                        );
                        if decides_run_or_walk(false, moving) {
                            self.walker.running =
                                runs(flag, fighting(self.game.world, self.object), points[0], goal, &points);
                        }
                        let first = PathSearch::first_waypoint(slot.search.as_ref());
                        slot.next = movement::grown_path_next(slot.next, points.len(), first);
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
                        self.game.world.movement_enabled(self.object),
                        crate::world::objects::scene::controller_drawn(self.game.world, self.object),
                    );
                    if decides_run_or_walk(true, moving) {
                        self.walker.running =
                            runs(flag, fighting(self.game.world, self.object), points[0], goal, &points);
                    }
                    slot.next = PathSearch::first_waypoint(slot.search.as_ref()).min(points.len());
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
        let quick = approach::quick_stall(self.game.world, self.object);
        let level = ai_level::ai_level(self.game.world, self.object);
        if self.stall.stood(here.xy(), self.ms, quick, level) {
            self.stop_current();
            return -4;
        }
        0
    }

    /// The command's flag 1, the run decided on a path found (#277, [`crate::game::performing::run_flag`]).
    fn run_flag(&self) -> bool {
        self.game
            .world
            .orders(self.object)
            .and_then(|o| o.current.as_ref())
            .is_some_and(crate::game::performing::run_flag)
    }

    /// `StopMovement(true)`: the current path cleared and the controller's stop asked.
    fn stop_current(&mut self) {
        self.slots.current().clear();
        self.walker.stop_movement(true);
    }
}

impl<N> Mover for MultiMoveWalker<'_, '_, N> {
    type Path = SlotPath;

    fn slots(&mut self) -> &mut PathSlots<SlotPath> {
        self.slots
    }

    fn here(&self) -> Vec3 {
        self.here
    }

    fn move_update(&mut self, walk: &mut MultiMove, flags: u32) -> i32 {
        let answer = self.update(walk, flags);
        queue::filter_move_result(self.game.world, self.game.tables(), self.object, answer)
    }

    fn place_stall(&mut self) {
        self.stall.placed(self.here.xy());
    }

    fn raise_reached(&mut self, index: usize, count: usize) {
        self.reached.push((index, count));
    }
}

/// The first run's goals (flag 0 clear): each place made its approach goal (`PlainApproachGoal` 0x007A31C0 with floats 1 and
/// 0, [`plain_goal`]) from where the creature stands; in an area with no walk grid the places as they are. `range` is floats
/// 0 and 1 as the data holds them: the exe reads them (0x007A9CC6, 0x007A9CD3) before `ClampRangeFloats` (0x007A9D53)
/// clamps them.
pub fn first_goals(
    world: &World,
    tables: &dyn Data,
    ctx: &PathContext<'_>,
    object: u32,
    here: Vec2,
    places: &[Vec3],
    range: (f32, f32),
) -> Vec<Vec3> {
    if world.walk_grid_of(object).is_none() {
        return places.to_vec();
    }
    let probe = placement::safe_probe(world, tables, object, false);
    let mover = mover_of(world, tables, object);
    let Some(grid) = world.walk_grid_of(object) else {
        return places.to_vec();
    };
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
