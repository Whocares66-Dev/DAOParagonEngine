//! The world/controller bridge for a walk through several places ([`MultiMoveWalker`], [`SlotPath`], [`Points`] and
//! [`first_goals`]).

use super::{Mover, MultiMove, PathSlots};
use crate::ai::ai_level;
use crate::ai::in_way::Blocked;
use crate::ai::move_update::{PathCall, PathContext, decide_running, plain_goal, request_path};
use crate::ai::movement;
use crate::ai::movement::movement_controller::MovementController;
use crate::ai::pathfinding::request_path::{Answer, PathSearch};
use crate::game::Game;
use crate::game::approach;
use crate::game::commands::queue;
use crate::math::{Vec2, Vec3};
use crate::world::World;
use crate::world::game::Data;
use crate::world::placement;

/// The move's flag that starts the search from vector 4, the look-ahead's, and not from the creature (`TEST byte ptr
/// [EBP + 0x14], 0x8` at 0x007A91EF in `CSSubActionHandler::MoveUpdate` 0x007A9130).
const FROM_LOOK_AHEAD: u32 = 8;

/// The move update's parameter bit that runs its walk part (0x007A93D5): the look-ahead's search ([`super::MOVE_AHEAD`])
/// has it clear and does not walk.
const WALK_PART: u32 = 2;

/// One path slot of the controller (`MovementPath`): its waypoints and the next to walk to, its search between
/// RequestPath's calls, and the in-the-way state the path object carries.
#[derive(Clone, Debug, Default)]
pub struct SlotPath {
    pub path: Vec<Vec3>,
    pub next: usize,
    /// The slot's search ([`crate::ai::pathfinding::request_path::PathSearch`]), cleared with its path
    /// (`MovementPath::Clear`).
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
/// Between runs the controller holds the current slot's path (its `path` and `next`); for a run the host puts it into
/// the slot and takes it back after, so that the slot the controller's +0x10 names is the one walked, as in the exe,
/// and a path is never held twice. The in-the-way state lives on the path object (`[creature+0xA40]` is the current
/// path's +0), so it moves with its slot too.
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
    /// `MoveUpdate` 0x007A9130 before `FilterMoveResult` (0x007A3190), which [`Mover::move_update`] applies to every
    /// answer.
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
                // `HoldAtWaypoint` 0x00A62BC0, `MovementPath::Free` 0x00A625B0 and `Reset` 0x00A62890: the slot's path
                // afresh; then `StopMovement(!begun)` 0x006A9430: the path cleared, and the controller's stop asked
                // only before the sub-action has begun (a walk under way is not set to stopping).
                slot.clear();
                // The blocked state settles for 200 ms after a fresh search (0x007A92A1-0x007A92A7, while
                // `s_reactToBlockersInCombat` is 1, as in the image).
                slot.blocked.searched();
                if !begun {
                    self.walker.stop_movement(true);
                }
            }
            // Without flag 3, `MovementPath::Cancel` 0x00A62960 acts only on a path whose +0x18 is 2, which nothing
            // sets: the search goes on with its ends. A path this search has given grows by this call (the answers 2
            // and 3 keep flag 4 set, 0x007A9130).
            let growing = !fresh && !self.slots.current().path.is_empty();
            let from = if flags & FROM_LOOK_AHEAD != 0 {
                walk.ahead_from
            } else {
                here
            };
            let goal = walk.goal;
            let answer = {
                let slot = self.slots.current();
                let call = PathCall {
                    object: self.object,
                    follower: slot.next,
                    level: self.walker.model_lod,
                    from: from.xy(),
                    to: goal.xy(),
                };
                let tables = self.game.tables();
                request_path(self.game.world, tables, &self.ctx, &mut slot.search, call)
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
                    self.slots.current().clear();
                    self.walker.stop_movement(true);
                    return -4;
                }
                // 6: flag 4 set, `HoldAtWaypoint` and `StopMovement(false)`: the slot's path cleared, -9.
                Answer::Barred(_) => {
                    walk.searching = true;
                    self.slots.current().clear();
                    return -9;
                }
                // 1 at the head: the path found before stands, flag 4 cleared.
                Answer::Found => walk.searching = false,
                // 2 and 3 of a path already given: the path as this call leaves it, the slot's next waypoint index kept
                // (`crate::ai::movement::grown_path_next`).
                Answer::Path { points, done } if growing => {
                    walk.searching = !done;
                    if points.len() > 1 {
                        // The index is kept, so only a controller that is not moving decides run or walk again
                        // (0x007A935F).
                        let flag = self.run_flag();
                        decide_running(self.walker, self.game.world, self.object, (false, flag), &points, goal);
                        let slot = self.slots.current();
                        let first = PathSearch::first_waypoint(slot.search.as_ref());
                        slot.next = movement::grown_path_next(slot.next, points.len(), first);
                        slot.path = points;
                    }
                }
                // 1 clears flag 4; 2, 3 and 7 walk with it set, the later calls making the path longer.
                Answer::Path { points, done } => {
                    walk.searching = !done;
                    // `SetMoving` (0x007A935F) where the path's next waypoint index is 0 or the controller is not
                    // moving: a path given afresh has the index 0 (`MovementPath::NextWaypoint` 0x00A625E0 reads the
                    // follower's +0x88, which a new path starts at), so run or walk is decided on every fresh path, the
                    // goal the search's.
                    let flag = self.run_flag();
                    decide_running(self.walker, self.game.world, self.object, (true, flag), &points, goal);
                    let slot = self.slots.current();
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

/// The first run's goals (flag 0 clear): each place made its approach goal (`PlainApproachGoal` 0x007A31C0 with floats
/// 1 and 0, [`plain_goal`]) from where the creature stands; in an area with no walk grid the places as they are.
/// `range` is floats 0 and 1 as the data holds them: the exe reads them (0x007A9CC6, 0x007A9CD3) before
/// `ClampRangeFloats` (0x007A9D53) clamps them.
pub fn first_goals(
    world: &World,
    tables: &dyn Data,
    ctx: &PathContext<'_>,
    object: u32,
    here: Vec2,
    places: &[Vec3],
    range: (f32, f32),
) -> Vec<Vec3> {
    let Some(grid) = world.walk_grid_of(object) else {
        return places.to_vec();
    };
    let probe = placement::safe_probe(world, tables, object, false);
    places
        .iter()
        .map(|&p| plain_goal(ctx, grid, &probe, p, here, range))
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
    /// Int 2, the weapon-state argument the start stored (`Commands::MoveToPointsStart` 0x007457C0), which a save
    /// writes.
    pub mode: i32,
}

impl Points {
    /// The sub-action as the command makes it (0x00673280, [`MultiMove::of_command`]), with the controller's path slots
    /// and `mode`, its int 2. None for a command with no place.
    pub fn of(command: &crate::game::commands::CommandData, mode: i32) -> Option<Self> {
        let (walk, range) = MultiMove::of_command(command)?;
        Some(Self {
            command: command.id,
            walk,
            slots: PathSlots::new(SlotPath::default()),
            range,
            mode,
        })
    }

    /// The sub-action as a save keeps it (`SubAction::Write` 0x00743C70, [`MultiMove::saved`]), where `command` is the
    /// one this walk carries out; none for another.
    pub fn saved(&self, command: &crate::game::commands::CommandData) -> Option<crate::game::commands::Subaction> {
        (command.id == self.command).then(|| self.walk.saved(command, self.mode))
    }
}
