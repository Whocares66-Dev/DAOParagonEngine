//! An approach's walk step (`CSSubActionHandler::MoveUpdate` 0x007A9130 as run by `ApproachMelee` 0x007AA560,
//! `ApproachRanged` 0x007AA200 and `MoveToLocation` 0x007A99B0).

use super::{PathCall, PathContext, decide_running, request_path};
use crate::ai::in_way;
use crate::ai::in_way::Blocked;
use crate::ai::movement;
use crate::ai::movement::movement_controller::MovementController;
use crate::ai::movement::search_block;
use crate::ai::movement::undrawn_step::UndrawnFrame;
use crate::ai::pathfinding::request_path::{Answer, PathSearch};
use crate::ai::strafe;
use crate::game::Game;
use crate::game::approach::{Approach, TIMEOUT, is_in_combat, quick_stall};
use crate::math::{Vec2, Vec3};
use crate::world::World;
use crate::world::{objects::scene, placement};

/// What the creature offers a step of an approach's walk ([`walk`]).
pub struct MoveCx<'a, 'g, N> {
    pub object: u32,
    /// The frame's milliseconds, the creature's own.
    pub ms: f32,
    pub here: Vec2,
    /// The creature's height (the in-the-way probe is 3-D).
    pub z: f32,
    /// The game the walk runs in: a creature pushed aside from the walker's way is given a command whose event its
    /// script receives at once (`QueueCommand` 0x0073CD10).
    pub game: &'a mut Game<'g>,
    pub ctx: PathContext<'a>,
    pub walker: &'a mut MovementController<N>,
    /// Whether the creature has the combat movement tree's strafe leaves: only such a one takes a move target.
    pub strafes: bool,
    /// The creature's blocked state (`[creature+0xA40]`'s +0), the move update's creature-in-the-way reaction's.
    pub blocked: &'a mut Blocked,
    /// Whether a creature's room is seen from another's (the in-the-way candidates' room mask).
    pub view: &'a dyn Fn(&World, u32, u32) -> bool,
    /// An `ApproachMelee` (sub-action 4) to a creature: a moved goal first cuts the path (`LookAheadApproach`, in
    /// [`walk`]).
    pub look_ahead: bool,
    /// The stop clip's travel still to come (`MovementController::StopClipTravelLeft` 0x00A636B0).
    pub stop_left: f32,
}

/// A path taken in a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Started {
    /// The approach's first goal: the move cycle is to be played (the walk begins).
    pub first: bool,
    /// A new walk (the walker had none left), whose run or walk was decided now.
    pub fresh: bool,
    pub running: bool,
    pub points: usize,
}

/// How a step of the walk went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Walk {
    /// The walk goes on, or waits on a search; a path taken this step is told.
    Going(Option<Started>),
    /// The approach ends with this status.
    Ended(i32),
}

impl<N> MoveCx<'_, '_, N> {
    /// All continuing MoveUpdate results pass through FilterMoveResult (0x007A3190),
    /// including a wait for a blocker or a path. The caller already checked reach,
    /// so a held follower can still attack or use an ability from its current spot.
    fn going(&self, started: Option<Started>) -> Walk {
        let result =
            crate::game::commands::queue::filter_move_result(self.game.world, self.game.tables, self.object, 0);
        if result == 0 {
            Walk::Going(started)
        } else {
            Walk::Ended(result)
        }
    }
}

/// One update of an approach not yet arrived (the move update 0x007A9130): the timeout (-10), the path found again when
/// the goal has moved ([`crate::game::approach::Approach::goal_chosen`]), the walk is over or a search is under way,
/// and the standing counter (-4). `flag` is the sub-action's flag 1 ([`crate::game::performing::run_flag`]'s account),
/// deciding run or walk where the walk starts (#277; the update decides again where the path's next waypoint index is 0
/// or the controller is not moving, 0x007A935F: `MovementPath::NextWaypoint` 0x00A625E0 answers the follower's index
/// +0x88, and `MovementController::IsMoving` 0x00A630E0 is, for a controller that is on, the state not idle or, drawn,
/// the anim controller not yet faded: [`crate::ai::movement::movement_controller::MovementController::is_moving`]).
pub fn walk<N>(approach: &mut Approach, cx: MoveCx<'_, '_, N>, goal: Vec2, flag: bool) -> Walk {
    if approach.timed_out() {
        return Walk::Ended(TIMEOUT);
    }
    // The approach's walk is the move update `CSSubActionHandler::MoveUpdate` 0x007A9130, which `ApproachMelee`
    // 0x007AA560 calls each run as `MoveUpdate(creature, data, 0.05, 7)` (0x007AA7BA; the other approaches'
    // sub-actions, 15 and 4, the same), so the creature-in-the-way reaction below is the update's own part, not an
    // addition of the approach's. Waiting for a creature in its way (state 4, `*this == 4`): the update answers 0 at
    // its head (0x007A9190), no search, no walk, no standing count; the creature's tick dropped its path (0x006A2A20).
    if matches!(*cx.blocked, Blocked::Waiting(_)) {
        return cx.going(None);
    }
    // A goal chosen again this update (a ranged approach's) is searched whatever it moved by; so is one whose wait for
    // a creature in its way has run out (state 2: the move update's search block is forced like flag 3's, 0x007A9190).
    let repath = *cx.blocked == Blocked::Repath;
    // Flag 3: the goal was chosen this update (SetApproachGoal 0x007A6CA0: the first run's, a ranged approach's and a
    // moved target's, ApproachGoalMoved 0x007A50F0); the update's search block runs with it or with state 2
    // (0x007A9190, 0x007A9240).
    let mut chosen = approach.goal_chosen(cx.here, goal, cx.stop_left);
    // `ApproachMelee` (0x007AA560) to a creature, on a later run whose ring place has moved (0x007AA9A4): after
    // SetApproachGoal the walker's path is first cut to join the new place (`MovementPath::LookAheadApproach`
    // 0x00A62C90, at 0x007AA9FB); a cut clears flag 3, so the update searches nothing and the walker walks the cut path
    // on.
    if chosen
        && cx.look_ahead
        && approach.goal.is_some()
        && let Some(grid) = cx.game.world.walk_grid_of(cx.object)
    {
        // The area id the grid was found by (+0x254), as `CanWalkStraightInArea` is given it.
        let area = cx.game.world.place(cx.object).map(|p| p.area);
        let z = cx.walker.path.last().map_or(cx.z, |p| p.z);
        let next = cx.walker.next;
        // `Pathfinding::World::CanWalkStraightInArea` 0x00A46760 with flags 1, 1 (`Pathfinder::CanWalkStraight`
        // 0x00A4BB80: the creature stamps, kinds 5 and 6, and the placeable counter not minded), for the pathfinder's
        // mover as the last search left it. The budget (0.003 s) is read against the pathfinding world's timer,
        // restarted at the call ([`WalkGrid::restarted_timer`]). `look_ahead_approach` leaves `path` untouched when it
        // returns `false`, so it edits `cx.walker.path` in place without cloning.
        let cut = crate::game::approach::look_ahead_approach(
            &mut cx.walker.path,
            next,
            cx.here.extend(cx.z),
            goal.extend(z),
            crate::game::approach::LOOK_AHEAD_BUDGET,
            |a, b| area.is_some_and(|area| cx.game.world.can_walk_straight(area, a, b, true, true)),
            grid.restarted_timer(),
        );
        if cut {
            approach.goal = Some(goal);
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
        // straight walk's on the first); until then it answers 4, and the move update neither walks nor counts the
        // standing (it returns before 0x007A93D5) and asks again on the next update. So a door opened meanwhile is not
        // in the way (the use before the command, AI_DeterminePathBlockedAction, ends as EVENT_TYPE_USE is queued, and
        // the door's script opens it at the next update's event pass, before the search's next call; #263). The
        // update's search block runs with flag 3 (a goal chosen: `SetApproachGoal` 0x007A6CA0, the first run's and a
        // moved target's) or state 2, a search under way or not: a new search from call 1, the walker stopped
        // (`StopMovement(!flag 0)` 0x006A9430) and, with `s_reactToBlockersInCombat` (1), state 3 filed for 200 ms
        // (0x007A92A1-0x007A92A7); a re-path (state 2) leaves the standing count (0x007A924C). A search asked again
        // without either (flag 4), or one by `walked` alone, goes to the same label with the block's condition false
        // (0x007A9240, `if (bVar9)`): it only cancels the old path (`MovementPath::Cancel`), so it files no settling
        // and leaves the standing count and the walker as they are, read in 0x007A9130.
        let block = search_block(chosen, repath);
        let mut held = None;
        if block.settles {
            // A begun walk keeps the waypoint it was walking to (`HoldAtWaypoint` 0x00A62BC0) and is stopped without
            // its stop (`StopMovement(false)`: the path cleared, the movement state as it was); a first run's stop is
            // asked.
            if begun {
                held = cx.walker.hold_at_waypoint();
            }
            cx.walker.stop_movement(!begun);
            cx.blocked.searched();
        }
        if block.restarts {
            approach.stall.restart();
        }
        let (goal, calls) = match approach.search {
            Some((g, c)) if !block.settles => (g, c + 1),
            _ => (goal, 1),
        };
        // A path this search has already given grows by this call (the answers 2 and 3 keep flag 4 set, 0x007A9130);
        // a fresh search's first path is a walk begun.
        let growing = approach.growing && !block.settles;
        let call = PathCall {
            object: cx.object,
            follower: cx.walker.next,
            level: cx.walker.model_lod,
            from: cx.here,
            to: goal,
        };
        let tables = cx.game.tables;
        let answer = request_path(cx.game.world, tables, &cx.ctx, &mut cx.walker.search, call);
        approach.search = None;
        approach.growing = false;
        match answer {
            Answer::Searching => {
                approach.search = Some((goal, calls));
                // Vector 2, the standing count's last place, is the creature's place (0x007A9460).
                approach.stall.placed(cx.here);
                // A 4 after a path was given (a long route's rest planned, `ReplanLongRoute` 0x00A4DDA0) leaves it
                // growing.
                approach.growing = growing;
                // The answer 4 on the fresh call makes the held waypoint the path (`FinishDirectPath` 0x00A62C30,
                // 0x007A9450): the walker goes on to it, and no farther, until the new path comes; a later call leaves
                // the walker alone.
                if let Some(held) = held {
                    cx.walker.finish_direct_path(held);
                }
                return cx.going(None);
            }
            Answer::Path { points: path, done } if growing => {
                // The path as this call leaves it, the walker heading for the waypoint index it had
                // (`crate::ai::movement::grown_path_next`).
                if !done {
                    approach.search = Some((goal, calls));
                    approach.growing = true;
                }
                if path.len() > 1 {
                    // A path that grows keeps the follower's index; the run or walk is decided again only when the
                    // controller is not moving (0x007A935F).
                    decide_running(
                        cx.walker,
                        cx.game.world,
                        cx.object,
                        (false, flag),
                        &path,
                        goal.extend(0.0),
                    );
                    let first = PathSearch::first_waypoint(cx.walker.search.as_ref());
                    cx.walker.next = movement::grown_path_next(cx.walker.next, path.len(), first);
                    cx.walker.path = path;
                }
            }
            Answer::Path { points: path, done } if path.len() > 1 => {
                if !done {
                    approach.search = Some((goal, calls));
                    approach.growing = true;
                }
                // A path a search gives for the first time is decided on whatever the walker was doing: the settling
                // search block freed and reset the path (`MovementPath::Reset` 0x00A62890, the follower's index 0), and
                // a begun walk's held waypoints are cancelled as the path comes (`MovementPath::Cancel` 0x00A62960 sets
                // the index 0), so `NextWaypoint()` is 0 at 0x007A935F, a retarget's among them. A path still growing
                // ends short of its goal.
                decide_running(
                    cx.walker,
                    cx.game.world,
                    cx.object,
                    (true, flag),
                    &path,
                    goal.extend(0.0),
                );
                started = Some(Started {
                    first: approach.goal.is_none(),
                    fresh: walked,
                    running: cx.walker.running,
                    points: path.len(),
                });
                approach.goal = Some(goal);
                cx.walker.path = path;
                cx.walker.next = PathSearch::first_waypoint(cx.walker.search.as_ref());
            }
            // A 1-point completed path means `start` and the snapped goal are within 1 cm
            // (`request_path.rs:147-149`); clear `approach.goal` so the next tick re-checks
            // `in_melee_reach` instead of failing with `-4` (`COMMAND_FAILED_INVALID_PATH`).
            Answer::Path { points, done: true } if points.len() <= 1 => {
                approach.goal = None;
            }
            // A search found before (a walk walked out, asked again with no new goal): the 1 at RequestPath's head, the
            // path it gave standing (0x0073EAFD).
            Answer::Found => {}
            _ => return Walk::Ended(cx.game.world.no_path_status(cx.object)),
        }
    }
    // The move update's walk part (CSSubActionHandler::MoveUpdate 0x007A9430, at 0x007A93D5, each update): the attack
    // target is the move target where it is within the approach range of the move's goal (IsWithinCombatApproachRange
    // 0x006A8380, the facing not checked), else it is cleared. With one the controller's speed is Game_CbtStrFSpeed and
    // not Game_CbtSpeed (GetSpeed 0x00A63120), and it faces its target and strafes. The attack's own approach is such a
    // move.
    if cx.strafes {
        let end = cx.walker.path.last().copied().unwrap_or_else(|| goal.extend(0.0));
        let target = strafe::within_approach_range(
            cx.game.world,
            cx.game.tables,
            cx.object,
            end,
            false,
            cx.walker.move_target.is_some(),
        );
        cx.walker.take_move_target(target);
    }
    let fight = is_in_combat(cx.game.world, cx.object);
    let at = cx
        .walker
        .step_undrawn(cx.game, cx.object, cx.ms, fight)
        .unwrap_or_else(|| cx.here.extend(cx.z));
    // The creature in the walker's way, after the step along the path (the move update's walk part, parameter bit 2,
    // 0x007A93D5: `IsInCombat` then `CreaturesInTheWayInCombat` 0x007A8FF0 (while `s_reactToBlockersInCombat`), else
    // `HandleCreaturesInTheWay` 0x007A3810 and on 1 `ReactToCreatureInTheWay` 0x007A3A20): it waits 200 to 399 ms or
    // searches its way again (`in_way::step`, DAOLib dev/PATHFINDING.md "A creature in the walker's way").
    if let Some(next) = cx.walker.path.get(cx.walker.next).copied() {
        let verdict = in_way::step(
            &mut *cx.game,
            cx.object,
            at,
            next - at,
            false,
            fight,
            cx.blocked,
            &|w, o| is_in_combat(w, o),
            cx.view,
        );
        if verdict == crate::ai::in_way::Verdict::Blocked {
            approach.blocked_seen = Some(*cx.blocked);
        }
    }
    // Standing too long fails the approach (0x007A9130): -4 as no path does.
    if approach.stall.stood(
        at.xy(),
        cx.ms,
        quick_stall(cx.game.world, cx.object),
        crate::ai::ai_level::ai_level(cx.game.world, cx.object),
    ) {
        return Walk::Ended(-4);
    }
    cx.going(started)
}

/// The least a step must move the creature, squared metres, for the world to take its direction as the creature's
/// move direction: under it the direction of the last step that moved is kept.
const MOVED_SQUARED: f32 = 1e-10;

impl<N> MovementController<N> {
    /// The move update's own step of a creature that is not drawn (0x007A9130, 0x007A94EC to 0x007A9521): its movement
    /// controller is updated here, on the creature's own timer step (the frame's +0x30 from `ObjectTimer` +8, 0x007A9499),
    /// and the creature is put where the controller says (`CCObject::SetPosition` with no capsule step, 0x007A9516, which
    /// snaps a squared displacement over 0.05 m² to the ground) and faced as the controller faces (`CCObject::SetOrientation` 0x00694CE0,
    /// the call at 0x007A9521). A creature that is drawn is stepped by its own update in the client pass, not here. What
    /// the snap's search reads of a mover (`World::moving`, `World::move_direction`) is kept as the walk system keeps it
    /// for a creature drawn.
    pub(crate) fn step_undrawn(
        &mut self,
        game: &mut Game<'_>,
        object: u32,
        update_ms: f32,
        combat_speed: bool,
    ) -> Option<Vec3> {
        if scene::controller_drawn(game.world, object) || !game.world.movement_enabled(object) {
            return None;
        }
        let was = game.world.place(object)?.position;
        let column = self.speed_column(combat_speed);
        let pace = movement::get_speed(game.world, game.tables, object, column);
        let (moved, moving, facing) = {
            let world = &*game.world;
            let target = self.move_target;
            let aim = |from: Vec3| target.map(|t| strafe::direction_to_target(from, strafe::aim_point(world, t, from)));
            let mut frame = UndrawnFrame {
                ms: update_ms as i32,
                position: was,
                pace,
                in_combat: combat_speed,
                aim: &aim,
            };
            let updated = self.update_undrawn(&mut frame);
            (
                updated.then_some(frame.position),
                self.is_moving(true, false),
                self.orientation,
            )
        };
        let world = &mut *game.world;
        if moving {
            world.set_moving(object, true);
        } else {
            world.set_moving(object, false);
            world.remove_move_direction(object);
        }
        if let Some(to) = moved {
            let stepped = (to - was).xy();
            if stepped.length_squared() > MOVED_SQUARED {
                world.insert_move_direction(object, stepped);
            }
            placement::set_undrawn_position(game.world, game.tables, object, to, &mut self.capsule);
        }
        if let Some(o) = game.world.place_mut(object) {
            o.orientation = facing;
        }
        game.world.place(object).map(|o| o.position)
    }
}
