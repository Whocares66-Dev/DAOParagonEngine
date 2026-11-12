//! An approach: the walk a command makes to where it is done from. An attack (sub-actions 4 and 15, `Commands::AttackStep`
//! 0x00742FD0) and the use of an ability (sub-actions 4, 14 and 15, 0x00743F50) run the same move update
//! (`CSSubActionHandler::MoveUpdate` 0x007A9130; DAOLib dev/TURN_BASED.md, "What ends an approach otherwise"), so they share
//! this one state and step: the command's timeout, the goal it walks to, a ranged approach's band, a path search under way and
//! the standing counter. What differs is theirs: where the approach is made to (a ring place, a reach, a band), the flag 1 it
//! runs by, and what the walk plays.
//!
//! The state and its rules are paragon-core's (`paragon_core::approach`); this is the step over the walker and the walk grid.

use super::attack::{fighting, is_in_combat, quick_stall};
use super::move_update::clamp_range;
use super::performer::runs;
use super::route::{PathAnswer, mover_of, request_path};
use super::{ScriptCache, ScriptWorld, with_functions};
use crate::movement::transition::Motion;
use bevy::prelude::*;
use paragon_core::approach::TIMEOUT;
use paragon_core::movement::search_block;

pub(super) use paragon_core::approach::{Approach, Ranged};

/// What the creature offers a step of the walk.
pub(super) struct Cx<'a> {
    pub(super) object: u32,
    /// The frame's milliseconds, the creature's own.
    pub(super) ms: f32,
    pub(super) here: Vec2,
    /// The creature's height (the in-the-way probe is 3-D).
    pub(super) z: f32,
    pub(super) world: &'a mut paragon_core::World,
    pub(super) install: &'a daolib_sys::Index,
    pub(super) grid: Option<&'a mut crate::movement::walk::Grid>,
    pub(super) walker: &'a mut crate::world::level::Walker,
    /// The creature's blocked state (`[creature+0xA40]`'s +0), the move update's creature-in-the-way reaction's.
    pub(super) blocked: &'a mut paragon_core::in_way::Blocked,
    /// Whether a creature's room is seen from another's (the in-the-way candidates' room mask).
    pub(super) view: &'a dyn Fn(&paragon_core::World, u32, u32) -> bool,
    /// An `ApproachMelee` (sub-action 4) to a creature: a moved goal first cuts the path (`LookAheadApproach`, in [`walk`]).
    pub(super) look_ahead: bool,
    /// The stop clip's travel still to come ([`stop_left`]).
    pub(super) stop_left: f32,
}

/// Whether `target` is a creature: the test `ApproachMelee` (0x007AA560) makes of its target (its vtable +0x10), which gives a
/// creature its ring place and its look-ahead ([`Cx::look_ahead`]).
pub(super) fn is_creature(world: &paragon_core::World, target: u32) -> bool {
    world
        .get(target)
        .is_some_and(|o| o.kind == paragon_core::ObjectType::Creature)
}

/// The trees an object's animations are looked up by, from the world where its body gives none: its appearance and gender,
/// no weapon set.
pub(super) fn clip_tree_of(world: &paragon_core::World, object: u32) -> Option<crate::world::level::ClipTree> {
    let o = world.get(object)?;
    Some(crate::world::level::ClipTree {
        appearance: o.appearance,
        gender: o.state.get("gender").copied().unwrap_or(1),
    })
}

/// The stop clip's travel still to come for the creature (`MovementController::StopClipTravelLeft` 0x00A636B0, which the
/// approach's goal tests take, `ApproachGoalMoved` 0x007A50F0 and the ranged band): from its walker's state and its player's
/// ([`crate::movement::transition::stop_travel_left`]); `tree` is its body's where it has one, else the world's.
#[allow(clippy::too_many_arguments)]
pub(super) fn stop_left(
    install: &daolib_sys::Index,
    world: &paragon_core::World,
    object: u32,
    tree: Option<crate::world::level::ClipTree>,
    walker: &crate::world::level::Walker,
    performer: Option<&super::performer::Performer>,
    player: Option<&AnimationPlayer>,
) -> f32 {
    let tree = tree.or_else(|| clip_tree_of(world, object));
    crate::movement::transition::stop_clip_travel_left(
        install,
        tree.as_ref(),
        performer.is_some_and(|p| p.in_combat()),
        walker,
        player,
    )
}

/// A path taken in a step.
pub(super) struct Started {
    /// The approach's first goal: the move cycle is to be played (the walk begins).
    pub(super) first: bool,
    /// A new walk (the walker had none left), whose run or walk was decided now.
    pub(super) fresh: bool,
    pub(super) running: bool,
    pub(super) points: usize,
}

/// A ranged approach's goal (SetApproachGoal 0x007A6CA0 into PlainApproachGoal 0x007A31C0: [`super::move_update::plain_goal`]):
/// the target's `place` with the least distance toward the walker, made safe where the level has a walk grid.
#[allow(clippy::too_many_arguments)]
pub(super) fn ranged_goal(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    grid: Option<&crate::movement::walk::Grid>,
    object: u32,
    here: Vec2,
    place: Vec3,
    most: f32,
    least: f32,
) -> Vec2 {
    let (most, least) = clamp_range(most, least);
    let Some(grid) = grid else {
        return place.truncate() + (here - place.truncate()).normalize_or_zero() * least;
    };
    let probe = with_functions(world, install, cache, talks, |f| f.safe_probe(object, false));
    super::move_update::plain_goal(
        &grid.0,
        &probe,
        mover_of(install, &world.0, object),
        place,
        here,
        most,
        least,
    )
    .truncate()
}

/// Whether the move update decides run or walk again (`SetMoving`, 0x007A935F): where the path's next waypoint index is 0, as on
/// a path given afresh (`fresh_path`), or the controller is not moving (`MovementController::IsMoving` 0x00A630E0: its state
/// is not [`Motion::Idle`]).
pub(super) fn decides_run_or_walk(fresh_path: bool, motion: Motion) -> bool {
    fresh_path || motion == Motion::Idle
}

/// How a step of the walk went.
pub(super) enum Walk {
    /// The walk goes on, or waits on a search; a path taken this step is told.
    Going(Option<Started>),
    /// The approach ends with this status.
    Ended(i32),
}

/// One update of an approach not yet arrived (the move update 0x007A9130): the timeout (-10), the path found again when
/// the goal has moved ([`paragon_core::approach::goal_moved`]), the walk is over or a search is under way, and the standing
/// counter (-4). `flag` is the sub-action's flag 1 ([`super::performer::run_flag`]'s account), deciding run or walk where the
/// walk starts (#277; the update decides again where the path's next waypoint index is 0 or the controller is not moving,
/// 0x007A935F: `MovementPath::NextWaypoint` 0x00A625E0 answers the follower's index +0x88, and `MovementController::IsMoving`
/// 0x00A630E0 is the state +0x76 (`SetState` 0x00A63800: state != 0; +0x75 is set by the constructor alone, 0x00A63322),
/// [`crate::movement::transition::Motion`]'s not `Idle`).
pub(super) fn walk(approach: &mut Approach, mut cx: Cx<'_>, goal: Vec2, flag: bool) -> Walk {
    if approach.timed_out() {
        return Walk::Ended(TIMEOUT);
    }
    // The approach's walk is the move update `CSSubActionHandler::MoveUpdate` 0x007A9130, which `ApproachMelee` 0x007AA560
    // calls each run as `MoveUpdate(creature, data, 0.05, 7)` (0x007AA7BA; the other approaches' sub-actions, 15 and 4,
    // the same), so the creature-in-the-way reaction below is the update's own part, not an addition of the approach's.
    // Waiting for a creature in its way (state 4, `*this == 4`): the update answers 0 at its head (0x007A9190), no
    // search, no walk, no standing count; the creature's tick dropped its path (0x006A2A20).
    if matches!(*cx.blocked, paragon_core::in_way::Blocked::Waiting(_)) {
        return Walk::Going(None);
    }
    // A goal chosen again this update (a ranged approach's) is searched whatever it moved by; so is one whose wait for a
    // creature in its way has run out (state 2: the move update's search block is forced like flag 3's, 0x007A9190).
    let repath = *cx.blocked == paragon_core::in_way::Blocked::Repath;
    // Flag 3: the goal was chosen this update (SetApproachGoal 0x007A6CA0: the first run's, a ranged approach's and a moved
    // target's, ApproachGoalMoved 0x007A50F0); the update's search block runs with it or with state 2 (0x007A9190, 0x007A9240).
    let mut chosen = approach.goal_chosen(cx.here.to_array(), goal.to_array(), cx.stop_left);
    // `ApproachMelee` (0x007AA560) to a creature, on a later run whose ring place has moved (0x007AA9A4): after SetApproachGoal
    // the walker's path is first cut to join the new place (`MovementPath::LookAheadApproach` 0x00A62C90, at 0x007AA9FB); a cut
    // clears flag 3, so the update searches nothing and the walker walks the cut path on.
    if chosen
        && cx.look_ahead
        && approach.goal.is_some()
        && let Some(grid) = cx.grid.as_deref()
    {
        let mover = mover_of(cx.install, cx.world, cx.object);
        let mut path: Vec<[f32; 3]> = cx.walker.path.iter().map(|p| p.to_array()).collect();
        let z = path.last().map_or(cx.z, |p| p[2]);
        // `Pathfinding::World::CanWalkStraightInArea` 0x00A46760 with flags 1, 1 (`Pathfinder::CanWalkStraight` 0x00A4BB80:
        // the creature stamps, kinds 5 and 6, and the placeable counter not minded). The budget's timer is a stand-in that never runs out: the grid's searches count
        // expansions, not time (`EXPANSIONS_IN_3_MS`), and these few straight walks are well within 3 ms.
        let cut = paragon_core::approach::look_ahead_approach(
            &mut path,
            cx.walker.next,
            [cx.here.x, cx.here.y, cx.z],
            [goal.x, goal.y, z],
            paragon_core::approach::LOOK_AHEAD_BUDGET,
            |a, b| {
                grid.0
                    .direct_flagged(Vec2::new(a[0], a[1]), Vec2::new(b[0], b[1]), mover, true, true)
            },
            || 0.0,
        );
        if cut {
            cx.walker.path = path.into_iter().map(Vec3::from_array).collect();
            approach.goal = Some(goal.to_array());
            chosen = false;
        }
    }
    let walked = cx.walker.next >= cx.walker.path.len();
    let moved = chosen || repath;
    // Flag 0: the sub-action's first run is over (the move update sets it on its first answer).
    let begun = std::mem::replace(&mut approach.begun, true);
    let mut started = None;
    if approach.search.is_some() || walked || moved {
        // A search under way keeps its goal (RequestPath 0x0073EA80: new ends only when the walker is idle) and has one
        // call more each update. Its answer 6 comes from the leg that ends on the door (0x00A4D1F0), on the call
        // `Route::call` says, and a path's first walk on its first leg's call (after the setup's calls, 0x00A4D8E0; a
        // straight walk's on the first); until then it answers 4, and the move update neither walks nor counts the standing
        // (it returns before 0x007A93D5) and asks again on the next update. So a door opened meanwhile is not in the way (the
        // use before the command, AI_DeterminePathBlockedAction, ends as EVENT_TYPE_USE is queued, and the door's script
        // opens it at the next update's event pass, before the search's next call; #263).
        // The update's search block runs with flag 3 (a goal chosen: `SetApproachGoal` 0x007A6CA0, the first run's and a moved
        // target's) or state 2, a search under way or not: a new search from call 1, the walker stopped
        // (`StopMovement(!flag 0)` 0x006A9430) and, with `s_reactToBlockersInCombat` (1), state 3 filed for 200 ms
        // (0x007A92A1-0x007A92A7); a re-path (state 2) leaves the standing count (0x007A924C). A search asked again without
        // either (flag 4), or one by `walked` alone, goes to the same label with the block's condition false (0x007A9240,
        // `if (bVar9)`): it only cancels the old path (`MovementPath::Cancel`), so it files no settling and leaves the
        // standing count and the walker as they are, read in 0x007A9130.
        let block = search_block(chosen, repath);
        let mut held = None;
        if block.settles {
            // A begun walk keeps the waypoint it was walking to (`HoldAtWaypoint` 0x00A62BC0) and is stopped without its
            // stop (`StopMovement(false)`: the path cleared, the movement state as it was); a first run's stop is asked.
            if begun {
                held = cx.walker.path.get(cx.walker.next).copied();
            }
            cx.walker.stop_movement(!begun);
            cx.blocked.searched();
        }
        if block.restarts {
            approach.stall.restart();
        }
        let (goal, calls) = match approach.search {
            Some((g, c)) if !block.settles => (Vec2::from_array(g), c + 1),
            _ => (goal, 1),
        };
        // A path this search has already given grows by this call (the answers 2 and 3 keep flag 4 set, 0x007A9130);
        // a fresh search's first path is a walk begun.
        let growing = approach.growing && !block.settles;
        let answer = match cx.grid.as_deref_mut() {
            Some(g) => {
                let (next, level) = (cx.walker.next, cx.walker.model_lod);
                request_path(
                    cx.world,
                    cx.install,
                    g,
                    &mut cx.walker.search,
                    cx.object,
                    next,
                    level,
                    cx.here,
                    goal,
                )
            }
            None => PathAnswer::NoPath,
        };
        approach.search = None;
        approach.growing = false;
        match answer {
            PathAnswer::Searching => {
                approach.search = Some((goal.to_array(), calls));
                // A 4 after a path was given (a long route's rest planned, `ReplanLongRoute` 0x00A4DDA0) leaves it growing.
                approach.growing = growing;
                // The answer 4 on the fresh call makes the held waypoint the path (`FinishDirectPath` 0x00A62C30, 0x007A9450):
                // the walker goes on to it, and no farther, until the new path comes; a later call leaves the walker alone.
                if let Some(held) = held {
                    cx.walker.path = vec![held, held];
                    cx.walker.next = 1;
                }
                return Walk::Going(None);
            }
            PathAnswer::Path { points: path, done } if growing => {
                // The path as this call leaves it, the walker heading for the waypoint index it had
                // (`paragon_core::movement::grown_path_next`).
                if !done {
                    approach.search = Some((goal.to_array(), calls));
                    approach.growing = true;
                }
                if path.len() > 1 {
                    // A path that grows keeps the follower's index; the run or walk is decided again only when the controller
                    // is not moving (0x007A935F).
                    if decides_run_or_walk(false, cx.walker.motion) {
                        let (start, goal) = (path[0].to_array(), goal.extend(0.0).to_array());
                        cx.walker.running = runs(flag, fighting(cx.world, cx.object), start, goal, &path);
                    }
                    cx.walker.next = paragon_core::movement::grown_path_next(cx.walker.next, path.len());
                    cx.walker.path = path;
                }
            }
            PathAnswer::Path { points: path, done } if path.len() > 1 => {
                if !done {
                    approach.search = Some((goal.to_array(), calls));
                    approach.growing = true;
                }
                // A path a search gives for the first time is decided on whatever the walker was doing: the settling search block
                // freed and reset the path (`MovementPath::Reset` 0x00A62890, the follower's index 0), and a begun walk's held
                // waypoints are cancelled as the path comes (`MovementPath::Cancel` 0x00A62960 sets the index 0), so
                // `NextWaypoint()` is 0 at 0x007A935F, a retarget's among them.
                // The walk's own start and requested goal, `IsLongPath`'s first test (`SetStart` 0x00A62990 and `SetGoal` 0x00A629C0 in
                // `RequestPath` 0x0073EA80), not the path's ends: a path still growing ends short of its goal.
                if decides_run_or_walk(true, cx.walker.motion) {
                    let (start, requested) = (path[0].to_array(), goal.extend(0.0).to_array());
                    cx.walker.running = runs(flag, fighting(cx.world, cx.object), start, requested, &path);
                }
                started = Some(Started {
                    first: approach.goal.is_none(),
                    fresh: walked,
                    running: cx.walker.running,
                    points: path.len(),
                });
                approach.goal = Some(goal.to_array());
                cx.walker.path = path;
                cx.walker.next = 1;
            }
            // A search found before (a walk walked out, asked again with no new goal): the 1 at RequestPath's head, the
            // path it gave standing (0x0073EAFD).
            PathAnswer::Found => {}
            _ => return Walk::Ended(cx.world.no_path_status(cx.object)),
        }
    }
    // The move update's walk part (CSSubActionHandler::MoveUpdate 0x007A9430, at 0x007A93D5, each update): the attack target
    // is the move target where it is within the approach range of the move's goal (IsWithinCombatApproachRange 0x006A8380,
    // the facing not checked), else it is cleared. With one the controller's speed is Game_CbtStrFSpeed and not
    // Game_CbtSpeed (GetSpeed 0x00A63120), and it faces its target and strafes. The attack's own approach is such a move.
    if cx.walker.strafe.is_some() {
        let end = cx.walker.path.last().copied().unwrap_or_else(|| goal.extend(0.0));
        let data = crate::scripting::install_data::InstallData::new(cx.install, None);
        let mut f = paragon_core::Functions::new(cx.world);
        f.data = Some(&data);
        cx.walker.move_target = paragon_core::strafe::within_approach_range(
            &f,
            cx.object,
            end.to_array(),
            false,
            cx.walker.move_target.is_some(),
        );
    }
    // The creature in the walker's way, after the step along the path (the move update's walk part, parameter bit 2,
    // 0x007A93D5: `IsInCombat` then `CreaturesInTheWayInCombat` 0x007A8FF0 (while `s_reactToBlockersInCombat`), else
    // `HandleCreaturesInTheWay` 0x007A3810 and on 1 `ReactToCreatureInTheWay` 0x007A3A20): it waits 200 to 399 ms or
    // searches its way again (`in_way::step`, DAOLib dev/PATHFINDING.md "A creature in the walker's way").
    if let Some(next) = cx.walker.path.get(cx.walker.next).copied() {
        let data = crate::scripting::install_data::InstallData::new(cx.install, None);
        let at = [cx.here.x, cx.here.y, cx.z];
        let fight = is_in_combat(cx.world, cx.object);
        let mut f = paragon_core::Functions::new(cx.world);
        f.data = Some(&data);
        let verdict = paragon_core::in_way::step(
            &mut f,
            cx.object,
            at,
            [next.x - at[0], next.y - at[1], next.z - at[2]],
            false,
            fight,
            cx.blocked,
            &|w, o| is_in_combat(w, o),
            cx.view,
        );
        if verdict == paragon_core::in_way::Verdict::Blocked {
            approach.blocked_seen = Some(*cx.blocked);
        }
    }
    // Standing too long fails the approach (0x007A9130): -4 as no path does.
    if approach.stall.stood(
        cx.here.to_array(),
        cx.ms,
        quick_stall(cx.world, cx.object),
        paragon_core::ai_level(cx.world, cx.object),
    ) {
        return Walk::Ended(-4);
    }
    Walk::Going(started)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `SetMoving` is asked again (0x007A935F) for a path given afresh whatever the controller does, and for a path that
    /// grows only when the controller is not moving: its state is 0 (Idle), not walking, running, stopping or turning.
    #[test]
    fn a_fresh_path_decides_run_or_walk_and_a_grown_one_only_when_idle() {
        for motion in [Motion::Idle, Motion::Moving, Motion::Stopping, Motion::Turning] {
            assert!(decides_run_or_walk(true, motion), "a fresh path, {motion:?}");
        }
        assert!(decides_run_or_walk(false, Motion::Idle));
        for motion in [Motion::Moving, Motion::Stopping, Motion::Turning] {
            assert!(!decides_run_or_walk(false, motion), "a grown path, {motion:?}");
        }
    }

    /// `MoveUpdate` 0x007A9130 answers 0 at its head in state 4 (0x007A9190): the walker that waits for a creature in its way
    /// neither searches nor walks nor counts its standing, as an approach's run (0x007AA7BA) or a move's. Over the real
    /// install only for the types the step takes; nothing of it is read before the head answers.
    #[test]
    fn an_approach_waiting_for_a_creature_in_its_way_does_nothing() {
        let game = std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins");
        let Ok(install) = daolib_sys::Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index")))
        else {
            return;
        };
        let mut world = paragon_core::World::default();
        let mut walker = crate::world::level::Walker::default();
        let mut blocked = paragon_core::in_way::Blocked::Waiting(300);
        let mut approach = Approach::new(0.0, None);
        let here = Vec2::new(1.0, 1.0);
        for _ in 0..200 {
            let cx = Cx {
                object: 1,
                ms: 33.0,
                here,
                z: 0.0,
                world: &mut world,
                install: &install,
                grid: None,
                walker: &mut walker,
                blocked: &mut blocked,
                view: &|_, _, _| true,
                look_ahead: true,
                stop_left: 0.0,
            };
            // Standing for 6.6 s in combat with the counter running would have ended it with -4; waiting, it goes on.
            assert!(matches!(
                walk(&mut approach, cx, Vec2::new(5.0, 5.0), true),
                Walk::Going(None)
            ));
        }
        assert!(
            !approach.stall.stood(here.to_array(), 0.0, true, 4),
            "the standing count did not run"
        );
        assert!(approach.search.is_none() && approach.goal.is_none());
    }
}
