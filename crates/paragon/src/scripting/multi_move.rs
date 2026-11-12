//! The host side of a walk through several places (sub-action 52, `CSSubActionHandler::MoveToMultiLocations` 0x007A9BD0, which
//! `CommandMoveToMultiLocations` 0x00673280 carries out): the core's [`MultiMove`] run once an update, over the walker, the path
//! search ([`request_path`]) and the controller's two path slots ([`PathSlots`]). The rules are paragon-core's
//! (`paragon_core::multi_move`); this is the move update (`CSSubActionHandler::MoveUpdate` 0x007A9130) they ask of the creature.
//!
//! Between runs the walker holds the current slot's path (`Walker::path`, `Walker::next`); for a run it is put into the slot and
//! taken back after, so that the slot the controller's +0x10 names is the one the walker walks, as in the exe, and a path is
//! never held twice. The in-the-way state lives on the path object (`[creature+0xA40]` is the current path's +0), so it moves
//! with its slot too (`Performer::blocked` between runs).

use super::approach::decides_run_or_walk;
use super::attack::{Body, fighting};
use super::install_data::InstallData;
use super::performer::{BLEND, MOVE_BLEND, run_flag, runs};
use super::route::{PathAnswer, request_path};
use super::{ScriptCache, ScriptWorld, with_functions};
use crate::creature::clipset::PAUSE_ROW;
use bevy::prelude::*;
use paragon_core::in_way::Blocked;
use paragon_core::multi_move::{EVENT_REACHED, Mover, MultiMove, PathSlots};
use paragon_core::{CommandData, EventData, SUCCESSFUL};

/// One path slot of the controller (`MovementPath`): its waypoints and the next to walk to, its search between RequestPath's
/// calls, and the in-the-way state the path object carries.
#[derive(Debug, Default)]
pub(super) struct SlotPath {
    path: Vec<Vec3>,
    next: usize,
    /// The slot's search ([`crate::movement::walkgrid::PathSearch`]), cleared with its path (`MovementPath::Clear`).
    search: Option<crate::movement::walkgrid::PathSearch>,
    blocked: Blocked,
}

/// A walk through several places under way: its command, the sub-action's data and the controller's path slots.
#[derive(Debug)]
pub(super) struct Points {
    pub(super) command: u64,
    walk: MultiMove,
    slots: PathSlots<SlotPath>,
    /// Floats 0 and 1 (the band's most and least) as the command gives them, for the first run's goals.
    range: (f32, f32),
}

impl Points {
    /// The sub-action as the command makes it (0x00673280): its places, the first (int 1, Paragon's copy of ints 5 and 6, which
    /// a load's resume sets: `Resume::Waypoint`), flag 15 the loop, floats 0 and 1 the band. None for a command with no place.
    pub(super) fn of(command: &CommandData) -> Option<Self> {
        let places = command.locations.iter().map(|l| l.position).collect();
        let first = command.ints.get(1).copied().unwrap_or(0);
        let float = |i: usize| command.floats.get(i).copied().unwrap_or(0.0);
        let walk = MultiMove::new(places, first, command.flag(15), float(0), float(1))?;
        Some(Points {
            command: command.id,
            walk,
            slots: PathSlots::new(SlotPath::default()),
            range: (float(0), float(1)),
        })
    }
}

/// The move update of the walk's creature for one run of the sub-action.
struct Host<'a, 'b> {
    world: &'a mut ScriptWorld,
    install: &'a daolib_sys::Index,
    grid: Option<&'a mut crate::movement::walk::Grid>,
    object: u32,
    body: &'a mut Body<'b>,
    slots: &'a mut PathSlots<SlotPath>,
    /// The update's milliseconds, for the standing count.
    ms: f32,
    /// The in-the-way pass met the controlled creature on a follow move (0x007A3810's 2): the update answers 1.
    met: bool,
    /// The places the script is told of this run (index, count).
    reached: Vec<(usize, usize)>,
}

impl Host<'_, '_> {
    /// `MoveUpdate` 0x007A9130 before `FilterMoveResult` (0x007A3190), which [`Mover::move_update`] applies to every answer.
    fn update(&mut self, walk: &mut MultiMove, flags: u32) -> i32 {
        let here = self.body.at.translation;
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
                    self.body.performer.stall.restart();
                }
                // `HoldAtWaypoint` 0x00A62BC0, `MovementPath::Free` 0x00A625B0 and `Reset` 0x00A62890: the slot's path afresh;
                // then `StopMovement(!begun)` 0x006A9430: the path cleared, and the controller's stop asked only before the
                // sub-action has begun (a walk under way is not set to stopping).
                slot.path.clear();
                slot.next = 0;
                slot.search = None;
                // The blocked state settles for 200 ms after a fresh search (0x007A92A1-0x007A92A7, while
                // `s_reactToBlockersInCombat` is 1, as in the image).
                slot.blocked.searched();
                if !begun {
                    self.body.walker.stop_movement(true);
                }
            }
            // Without flag 3, `MovementPath::Cancel` 0x00A62960 acts only on a path whose +0x18 is 2, which nothing sets: the
            // search goes on with its ends.
            // A path this search has given grows by this call (the answers 2 and 3 keep flag 4 set, 0x007A9130).
            let growing = !fresh && !self.slots.current().path.is_empty();
            // Bit 8 of the flags: the search starts from vector 4 (the look-ahead's), else from the creature.
            let from = if flags & 8 != 0 {
                Vec3::from_array(walk.ahead_from)
            } else {
                here
            };
            let goal = Vec3::from_array(walk.goal);
            let slot = self.slots.current();
            let answer = match self.grid.as_deref_mut() {
                Some(g) => request_path(
                    &mut self.world.0,
                    self.install,
                    g,
                    &mut slot.search,
                    self.object,
                    slot.next,
                    self.body.walker.model_lod,
                    from.truncate(),
                    goal.truncate(),
                ),
                None => PathAnswer::NoPath,
            };
            walk.new_goal = false;
            match answer {
                // Answer 4: still searching (flags 0 and 4 set, 0x007A9471); the walker's state is left as it is.
                PathAnswer::Searching => {
                    walk.searching = true;
                    walk.begun = true;
                    return 0;
                }
                // 5 or 8: `StopMovement(true)`, -4.
                PathAnswer::NoPath => {
                    slot.path.clear();
                    slot.next = 0;
                    slot.search = None;
                    self.body.walker.stop_movement(true);
                    return -4;
                }
                // 6: flag 4 set, `HoldAtWaypoint` and `StopMovement(false)`: the slot's path cleared, -9.
                PathAnswer::Barred(_) => {
                    walk.searching = true;
                    slot.path.clear();
                    slot.next = 0;
                    slot.search = None;
                    return -9;
                }
                // 1 at the head: the path found before stands, flag 4 cleared.
                PathAnswer::Found => walk.searching = false,
                // 2 and 3 of a path already given: the path as this call leaves it, the slot's next waypoint index kept
                // (`paragon_core::movement::grown_path_next`).
                PathAnswer::Path { points, done } if growing => {
                    walk.searching = !done;
                    if points.len() > 1 {
                        // The index is kept, so only a controller that is not moving decides run or walk again (0x007A935F).
                        if decides_run_or_walk(false, self.body.walker.motion) {
                            let command = self.world.0.get(self.object).and_then(|o| o.current.as_ref());
                            let flag = command.is_some_and(run_flag);
                            let (start, goal) = (points[0].to_array(), goal.to_array());
                            self.body.walker.running =
                                runs(flag, fighting(&self.world.0, self.object), start, goal, &points);
                        }
                        slot.next = paragon_core::movement::grown_path_next(slot.next, points.len());
                        slot.path = points;
                    }
                }
                // 1 clears flag 4; 2, 3 and 7 walk with it set, the later calls making the path longer.
                PathAnswer::Path { points, done } => {
                    walk.searching = !done;
                    // `SetMoving` (0x007A935F) where the path's next waypoint index is 0 or the controller is not moving: a path
                    // given afresh has the index 0 (`MovementPath::NextWaypoint` 0x00A625E0 reads the follower's +0x88, which a new
                    // path starts at), so run or walk is decided on every fresh path (#277, `paragon_core::performing::runs`).
                    if decides_run_or_walk(true, self.body.walker.motion) {
                        let command = self.world.0.get(self.object).and_then(|o| o.current.as_ref());
                        let flag = command.is_some_and(run_flag);
                        // `IsLongPath`'s start and goal are the walk's own (`SetStart` 0x00A62990, `SetGoal` 0x00A629C0 in
                        // `RequestPath` 0x0073EA80), the goal the search's.
                        let (start, goal) = (points[0].to_array(), goal.to_array());
                        self.body.walker.running =
                            runs(flag, fighting(&self.world.0, self.object), start, goal, &points);
                    }
                    if self.body.walker.motion != crate::movement::transition::Motion::Moving {
                        self.body
                            .performer
                            .begin_move(self.body.walker, self.body.player, self.body.transitions);
                    }
                    slot.next = 1.min(points.len());
                    slot.path = points;
                }
            }
        }
        // The walk part runs only with bit 2 of the flags (0x007A93D5): the look-ahead's search does not walk.
        if flags & 2 == 0 {
            return 0;
        }
        walk.begun = true;
        if self.met {
            return 1;
        }
        // Within the band of vector 1 and float 2 (`WithinBand` 0x007A964C): stopped (`StopMovement(true)`), 1.
        let band = paragon_core::approach::Band {
            goal: [walk.goal[0], walk.goal[1]],
            float2: walk.radius,
        };
        if band.holds(here.truncate().to_array()) {
            self.stop_current();
            return 1;
        }
        // The standing count (0x007A9785-0x007A9851): stood too long, stopped, -4.
        let fighting = crate::scripting::attack::quick_stall(&self.world.0, self.object);
        let level = paragon_core::ai_level(&self.world.0, self.object);
        if self
            .body
            .performer
            .stall
            .stood(here.truncate().to_array(), self.ms, fighting, level)
        {
            self.stop_current();
            return -4;
        }
        0
    }

    /// `StopMovement(true)`: the current path cleared and the controller's stop asked.
    fn stop_current(&mut self) {
        let slot = self.slots.current();
        slot.path.clear();
        slot.next = 0;
        slot.search = None;
        self.body.walker.stop_movement(true);
    }
}

impl Mover for Host<'_, '_> {
    type Path = SlotPath;

    fn slots(&mut self) -> &mut PathSlots<SlotPath> {
        self.slots
    }

    fn here(&self) -> [f32; 3] {
        self.body.at.translation.to_array()
    }

    fn move_update(&mut self, walk: &mut MultiMove, flags: u32) -> i32 {
        let answer = self.update(walk, flags);
        let data = InstallData::new(self.install, None);
        paragon_core::filter_move_result(&self.world.0, Some(&data), self.object, answer)
    }

    fn raise_reached(&mut self, index: usize, count: usize) {
        self.reached.push((index, count));
    }
}

/// The event 0x4F a walk through places raises at a place (0x007A9BD0: `CCObject::RunEventScript` on the creature, its +4 the
/// creature, int 0 the place's index and int 1 the count), run at once as the exe does.
fn reached_event(object: u32, index: usize, count: usize) -> EventData {
    let mut event = EventData::new(EVENT_REACHED);
    event.creator = object;
    event.target = object;
    event.ints = vec![index as i32, count as i32];
    event
}

/// Each place reached this update raises its event 0x4F on the creature at once (`RunEventScript`, 0x007A9BD0), one after
/// another in the order reached, each through `run` as it is made: nothing is queued for a later pass.
fn deliver_reached(reached: Vec<(usize, usize)>, object: u32, mut run: impl FnMut(EventData)) {
    for (index, count) in reached {
        run(reached_event(object, index, count));
    }
}

/// One run of the walk through places of the creature's command under way (0x007A9BD0, once an update): the sub-action's answer,
/// 0 going on, 1 done (the last place passed), or a failure (-4, -8, -9); none where the creature has no such walk for its
/// command. `met` is the in-the-way pass's meeting the controlled creature this update.
#[allow(clippy::too_many_arguments)]
pub(super) fn step(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    grid: Option<&mut crate::movement::walk::Grid>,
    object: u32,
    body: &mut Body<'_>,
    ms: f32,
    met: bool,
) -> Option<i32> {
    let mut points = body.performer.points.take()?;
    let live = world
        .0
        .get(object)
        .and_then(|o| o.current.as_ref())
        .is_some_and(|c| c.id == points.command);
    if !live {
        return None;
    }
    // The first run (flag 0 clear) makes each place its approach goal (`PlainApproachGoal` 0x007A31C0 with floats 1 and 0, as
    // `move_update::plain_goal`), from where the creature stands.
    let goals: Option<Vec<[f32; 3]>> = (!points.walk.begun).then(|| {
        let Some(g) = grid.as_deref() else {
            return points.walk.places.clone();
        };
        let probe = with_functions(world, install, cache, talks, |f| f.safe_probe(object, false));
        let mover = super::route::mover_of(install, &world.0, object);
        let (most, least) = paragon_core::approach::clamp_range(points.range.0, points.range.1);
        points
            .walk
            .places
            .iter()
            .map(|p| {
                super::move_update::plain_goal(
                    &g.0,
                    &probe,
                    mover,
                    Vec3::from_array(*p),
                    body.at.translation.truncate(),
                    most,
                    least,
                )
                .to_array()
            })
            .collect()
    });
    let Points { walk, slots, .. } = &mut points;
    {
        let slot = slots.current();
        slot.path = std::mem::take(&mut body.walker.path);
        slot.next = body.walker.next;
        slot.search = body.walker.search.take();
        slot.blocked = body.performer.blocked;
    }
    let mut host = Host {
        world,
        install,
        grid,
        object,
        body,
        slots,
        ms,
        met,
        reached: Vec::new(),
    };
    if let Some(goals) = goals {
        let mut goals = goals.into_iter();
        walk.first_run(&mut host, |p| goals.next().unwrap_or(p));
    }
    let answer = walk.run(&mut host);
    let reached = std::mem::take(&mut host.reached);
    let slot = slots.current();
    body.walker.path = std::mem::take(&mut slot.path);
    body.walker.next = slot.next;
    body.walker.search = slot.search.take();
    body.performer.blocked = slot.blocked;
    // `RunEventScript` runs the script at once (0x007A9BD0), here after the update's walk, before the next update.
    deliver_reached(reached, object, |event| {
        crate::scripting::with_world_functions(&mut world.0, install, cache, talks, |f| {
            f.run_event_script(object, event);
        });
    });
    if answer == 0 {
        body.performer.points = Some(points);
    }
    Some(answer)
}

/// The command ended with the sub-action's answer: 1 done; any other its failure, whose end drops the walk with no stop clip
/// (`Commands::MoveToPointsEnd` 0x00746DC0 → `CCCreature::DropWalk` 0x006A2A20). The creature's pause plays, as a move's end
/// has it.
pub(super) fn end(world: &mut ScriptWorld, object: u32, body: &mut Body<'_>, answer: i32) {
    body.performer.moving = false;
    body.performer.points = None;
    let pause = body.performer.pause;
    if answer == SUCCESSFUL {
        world.0.complete(object, SUCCESSFUL);
        // The movement controller goes idle (`EnterIdle` 0x00A6ABF0: the pause over the movement tree, 0x00A6AC81).
        if body.walker.held.is_none()
            && let Some(pause) = body.transitions.enter_idle(body.player, pause, MOVE_BLEND)
        {
            pause.repeat();
        }
    } else {
        body.walker.drop_walk();
        world.0.complete(object, answer);
        body.transitions.play(body.player, PAUSE_ROW, pause, BLEND).repeat();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    use paragon_core::{Location, MOVE_TO_POINTS};

    fn command(first: i32, looped: bool) -> CommandData {
        let mut flags = vec![false; 16];
        flags[15] = looped;
        CommandData {
            kind: MOVE_TO_POINTS,
            ints: vec![0, first, 0, 0, 3, first, first],
            locations: (0..3)
                .map(|i| Location {
                    position: [i as f32, 0.0, 0.0],
                    ..Location::default()
                })
                .collect(),
            flags,
            ..CommandData::default()
        }
    }

    /// A walk through places takes every place the command holds and starts at the one asked, so a load's resume (which sets
    /// int 1 from the saved int 5) walks on from that place, and the loop flag (15) carries into the sub-action (0x00673280).
    #[test]
    fn a_walk_starts_at_the_asked_place_and_keeps_its_loop() {
        let p = Points::of(&command(2, true)).expect("a walk");
        assert_eq!(p.walk.places.len(), 3);
        assert_eq!(p.walk.current, 2);
        assert!(p.walk.looped);
        let p = Points::of(&command(0, false)).expect("a walk");
        assert_eq!(p.walk.current, 0);
        assert!(!p.walk.looped);
        assert!(Points::of(&CommandData::default()).is_none());
    }
}
