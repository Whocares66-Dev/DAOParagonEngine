//! A walk through several places (sub-action 52, `CSSubActionHandler::MoveToMultiLocations` 0x007A9BD0).
//!
//! For the game: a script's CommandMoveToMultiLocations walks a creature through its places in turn, the way to the
//! next searched ahead, its own script told at each place but the last (EVENT_TYPE_REACHED_WAYPOINT), the first again
//! after the last where the walk loops.
//!
//! What this holds: [`PointsWalk`], the walk's data and its controller path slots ([`Points`]) and its move update's
//! state ([`Walk`]).
//!
//! What happens, in order: the start ([`move_to_points_start`]) puts the walk on the list; its first run makes each
//! place its approach goal from where the creature stands; each run is one run of the walk ([`crate::ai::multi_move`]),
//! whose move updates are the walks' one ([`move_update`]) over the path slot it makes current, the events it raised
//! run at once on the creature's script. The walk's answer 1 (the last place passed) is the step done; any other but 0
//! its failure, whose end drops the walk.
//!
//! In the exe: `Commands::MoveToPointsStart` 0x007457C0, `MoveToMultiLocations` 0x007A9BD0 over the move update
//! 0x007A9130.

use crate::ai::drive;
use crate::ai::in_way::Blocked;
use crate::ai::multi_move::{
    FROM_VECTOR_4, Mover, MultiMove, PathSlots, Points, SlotPath, deliver_reached, first_goals,
};
use crate::game::approach::Band;
use crate::game::carry_out::step::CommandHost;
use crate::game::carry_out::step::StepCx;
use crate::game::carry_out::step::move_to_location::{INVALID_PATH, move_update, standing_at};
use crate::game::carry_out::sub_actions::{Answer, Entry, SubAction};
use crate::game::carry_out::walk::{Growing, Search, Searching, Walk, Walked, Walking};
use crate::game::commands::{CommandData, PATH_ACTION_REQUIRED, SUCCESSFUL, Subaction, queue};
use crate::math::Vec3;
use crate::world::World;

/// The index of the saved walk's weapon-state mode (int 2); its place is int 5
/// ([`crate::ai::multi_move::FIRST_PLACE_INT`]): a load walks on from the place it was walking to (DAOLib dev/SAVES.md:
/// 52 resumes at its saved int 5).
const MODE_INT: usize = 2;

/// Sub-action 52's data: the walk through the places and the controller's path slots ([`Points`]), and its move
/// update's state as the walks keep it ([`Walk`]: its standing count, int 1 and vector 2, and its path walked), the
/// rest of which each move update takes from the walk's own data and gives back ([`Through::update`]).
#[derive(Clone, Debug)]
pub struct PointsWalk {
    pub points: Points,
    pub walk: Walk,
}

impl PointsWalk {
    /// The walk through `points`, its first run not yet made.
    fn new(points: Points) -> Self {
        Self {
            points,
            walk: Walk::default(),
        }
    }
}

impl PointsWalk {
    /// The walk as a save writes it (`SubAction::Write` 0x00743C70, [`crate::ai::multi_move::MultiMove::saved`]): the
    /// command's data with int 2 the mode and ints 5 and 6 the places walked to and searched to; flag 0 written
    /// cleared, so a load makes the route again from where the creature stands.
    pub(in crate::game::carry_out) fn saved(&self, command: &CommandData) -> Subaction {
        self.points.walk.saved(command, self.points.mode)
    }

    /// The walk a save's record holds: the command's walk from the place it was walking to (its int 5), with the mode
    /// it was started with (int 2, kept as saved: a load does not call the start again, DAOLib dev/SAVES.md, "The
    /// command's start handler is not called"). None for a command with no place.
    pub(in crate::game::carry_out) fn read(command: &CommandData, record: &Subaction) -> Option<Self> {
        let mut from = command.clone();
        let place = record
            .data
            .ints()
            .get(crate::ai::multi_move::FIRST_PLACE_INT)
            .copied()
            .unwrap_or(0)
            .max(0);
        crate::game::commands::put(&mut from.ints, crate::ai::multi_move::FIRST_PLACE_INT, 0, place);
        let mode = record.data.ints().get(MODE_INT).copied().unwrap_or(0);
        Points::of(&from, mode).map(Self::new)
    }
}

/// `Commands::MoveToPointsStart` (0x007457C0) for a creature: the walk through the command's places (sub-action 52),
/// int 2 the weapon-state mode (`GetMovementMode` 0x00745250); nothing for a command with no place, which then ends
/// with success.
pub(in crate::game::carry_out) fn move_to_points_start(
    world: &World,
    object: u32,
    command: &CommandData,
) -> Vec<Entry> {
    let mode = drive::creature_movement_mode(world, object);
    Points::of(command, mode)
        .map(|points| Entry::giving_way(SubAction::MoveToMultiLocations(Box::new(PointsWalk::new(points)))))
        .into_iter()
        .collect()
}

/// One run of the walk through places. Its answer 1 is done (the move update's arrival has stopped its creature); 0
/// goes on; any other fails the command.
pub(super) fn run<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, walk: &mut PointsWalk) -> Answer {
    let (object, now) = (cx.object, cx.now);
    let answer = walk_points(cx, host, walk);
    if answer == 0 {
        return Answer::GoingOn;
    }
    host.say(format!(
        "{now:.2} s: object {object} ends its walk through places: {answer}"
    ));
    if answer == SUCCESSFUL {
        // The walk asked its controller's stop (`StopMovement(true)`); its anim controller enters the pause or the stop
        // clip in its own update (`SetMode` 0x00A6BC40).
        return Answer::Done;
    }
    // Its end drops the walk with no stop clip (`Commands::MoveToPointsEnd` 0x00746DC0 → `CCCreature::DropWalk`
    // 0x006A2A20: the path cleared and the controller's state 0, no clip played).
    host.controller_mut().drop_walk();
    Answer::Failed(answer)
}

/// One run of the walk (0x007A9BD0, once an update, [`crate::ai::multi_move`]): the sub-action's answer, 0 going on, 1
/// done (the last place passed), or a failure (-4, -8, -9). The controller's path goes into its current slot for the
/// run and is taken back after; the events it raises run on the creature's script at once (`RunEventScript`,
/// 0x007A9BD0), after the update's walk, before the next update.
fn walk_points<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, walk: &mut PointsWalk) -> i32 {
    let object = cx.object;
    let PointsWalk { points, walk } = walk;
    let Points {
        walk: multi,
        slots,
        range,
        ..
    } = points;
    // The first run (flag 0 clear) makes each place its approach goal (`PlainApproachGoal` 0x007A31C0 with floats 1 and
    // 0, [`first_goals`]), from where the creature stands. A walk through places arms no approach countdown, which the
    // move update reads for the approaches (`ApproachTimedOut` 0x007A2210), as a walk to a place's first run has it.
    let goals = (!multi.begun).then(|| {
        if host.parts().0.approach_timer.is_some() {
            host.carrying_mut().approach_timer = None;
        }
        let here = host.here();
        first_goals(
            cx.game.world,
            cx.game.tables,
            object,
            here.xy(),
            &multi.places,
            *range,
        )
    });
    swap_slot(slots.current(), host);
    let mut through = Through {
        cx: &mut *cx,
        host: &mut *host,
        walk,
        slots: &mut *slots,
        reached: Vec::new(),
    };
    if let Some(goals) = goals {
        let mut goals = goals.into_iter();
        multi.first_run(&mut through, |p| goals.next().unwrap_or(p));
    }
    let answer = multi.run(&mut through);
    let reached = std::mem::take(&mut through.reached);
    swap_slot(slots.current(), host);
    deliver_reached(reached, object, |event| {
        crate::scripting::delivery::run_event_script(cx.game, object, event);
    });
    answer
}

/// The slot the controller's +0x10 names made its path, or taken back from it: its waypoints, next index and search
/// swapped with the controller's, and its in-the-way state with the creature's (`[creature+0xA40]` is the current
/// path's +0). Between runs the controller holds the current slot's path; in a run the slots hold them, and each move
/// update walks the current one in the controller, so a path is never held twice.
fn swap_slot<N>(slot: &mut SlotPath, host: &mut dyn CommandHost<N>) {
    let w = host.controller_mut();
    std::mem::swap(&mut slot.path, &mut w.path);
    std::mem::swap(&mut slot.next, &mut w.next);
    std::mem::swap(&mut slot.search, &mut w.search);
    if slot.blocked != host.parts().0.blocked {
        std::mem::swap(&mut slot.blocked, &mut host.carrying_mut().blocked);
    }
}

/// The walk through places' creature for one run: the step's context and body, its move update's state and its path
/// slots, and the places reached this run.
struct Through<'s, 'a, 'f, N> {
    cx: &'s mut StepCx<'a, 'f>,
    host: &'s mut dyn CommandHost<N>,
    walk: &'s mut Walk,
    slots: &'s mut PathSlots<SlotPath>,
    reached: Vec<(usize, usize)>,
}

impl<N> Mover for Through<'_, '_, '_, N> {
    type Path = SlotPath;

    fn slots(&mut self) -> &mut PathSlots<SlotPath> {
        self.slots
    }

    fn here(&self) -> Vec3 {
        standing_at(&*self.cx, &*self.host)
    }

    /// The walks' move update ([`move_update`]) over the current slot with the parameter `flags`, the walk's data
    /// mapped onto the walk's state: flag 0 [`Walk::begun`], vector 1 its goal and with float 2 its band; flag 3 a
    /// fresh search to vector 1 ([`Search::Retarget`], the move update's own block: a walker not begun stopped, one
    /// begun holding its waypoint), from vector 4 with bit 8; flag 4, or flag 0 clear, the search's next call (its path
    /// growing where the slot has one). After it flag 0 is the walk's; flags 3 and 4 as the call left them (flag 3
    /// cleared, flag 4 set while the search answers 4, grows or is barred), but where the update answered at its head,
    /// waiting for a creature in its way (0x007A9190), or the search answered 5 or 8 (0x007A9310), which leave flag 4.
    /// A 5 or 8 stops the walker (`StopMovement(true)`) and answers -4, a 6 -9; every answer is filtered
    /// (`FilterMoveResult` 0x007A3190).
    fn update(&mut self, multi: &mut MultiMove, flags: u32) -> i32 {
        let (cx, host, walk) = (&mut *self.cx, &mut *self.host, &mut *self.walk);
        swap_slot(self.slots.current(), host);
        walk.begun = multi.begun;
        walk.goal = Some(multi.goal);
        walk.band = Some(Band {
            goal: multi.goal.xy(),
            float2: multi.radius,
        });
        let from = (flags & FROM_VECTOR_4 != 0).then_some(multi.ahead_from);
        let search = |calls| Searching {
            calls,
            from,
            ..Searching::new(Search::Retarget, multi.goal, (0.0, 0.0))
        };
        (walk.searching, walk.growing) = match (multi.new_goal, multi.searching || !multi.begun) {
            (true, _) => (Some(search(0)), None),
            (false, true) if host.parts().1.path.is_empty() => (Some(search(1)), None),
            (false, true) => (None, Some(Growing { goal: multi.goal })),
            (false, false) => (None, None),
        };
        let waiting = matches!(host.parts().0.blocked, Blocked::Waiting(_));
        let walked = move_update(cx, host, walk, Walking::ToGoal, flags);
        multi.begun = walk.begun;
        if !waiting {
            multi.new_goal = false;
            if walked != Walked::NoPath {
                multi.searching =
                    walk.searching.is_some() || walk.growing.is_some() || matches!(walked, Walked::Barred(_));
            }
        }
        let answer = match walked {
            Walked::GoingOn => 0,
            Walked::Arrived => SUCCESSFUL,
            Walked::Failed(status) => status,
            Walked::Barred(_) => PATH_ACTION_REQUIRED,
            Walked::NoPath => {
                host.controller_mut().stop_movement(true);
                INVALID_PATH
            }
        };
        swap_slot(self.slots.current(), host);
        queue::filter_move_result(cx.game.world, cx.game.tables, cx.object, answer)
    }

    fn place_stall(&mut self) {
        let here = self.here();
        self.walk.stall.placed(here.xy());
    }

    fn raise_reached(&mut self, index: usize, count: usize) {
        self.reached.push((index, count));
    }
}
