//! A command's walk and its path search, as the move update runs them for the walking sub-actions (`CSSubActionHandler::MoveUpdate`
//! 0x007A9130 with MoveToLocation 0x007A99B0, ApproachRanged 0x007AA200 and ApproachMelee 0x007AA560): the search spread over
//! the creature's updates, and what the sub-action makes of its answer. The mover, the call and the goal's choice are
//! [`crate::ai::move_update`]'s.

use super::carrying::Using;
use super::step::CommandHost;
use super::step::StepCx;
use super::step::stand;
use crate::ai::move_update::{PathCall, mover_of, plain_goal};
use crate::ai::pathfinding::request_path::Answer;
use crate::game::approach::{Approach, Band, TIMEOUT, fighting};
use crate::game::carry_out::step::talk::begin_talk;
use crate::game::carry_out::step::use_object::use_placeable;
use crate::game::commands::SUCCESSFUL;
use crate::game::performing::{run_flag, runs};
use crate::math::{Vec2, Vec3};

/// How far (m, on the ground) the command's place must be from the one its search was asked for to be a new goal: a move to a
/// location retargeted while its search runs (the follow's write of vectors 0 and 1 and flag 3) searches afresh.
const RETARGET_MOVED: f32 = 0.01;

/// What a walk is for, done once its search answers ([`step_search`]): the sub-action's own end of the move update's
/// answer.
#[derive(Clone)]
pub enum Then {
    /// A move to a location (`location`, its goal kept for a retarget in place) or to a creature: sub-action 14 or 15.
    /// `retarget`: a move under way given a new goal in place, its walker going on to the waypoint it was walking to while
    /// the new search answers 4 ([`Then::asks_stop`]), the new path swapped in when due.
    Move {
        location: bool,
        retarget: bool,
        asked: Vec3,
    },
    /// A walk to a placeable's use spot (ApproachMelee 0x007AA560, sub-action 4): a use's, then sub-action 21's use (`uses`,
    /// CommandUseObject), or a move to the placeable's, which ends with the walk (`MoveToObjectStart` 0x00746F00 adds sub-action 4
    /// alone). `retried` once the spot was asked again (a later run's: for a barred path whose blocker is the target, or
    /// [`crate::game::approach::use_spot_due`]); `timer` the approach's countdown while the search runs, armed where the command's
    /// float 5 is above 0 (0x007AA6A8); `renew_ms` and `seen` the walk's int 3 and vector 3 ([`super::carrying::Using`]).
    Use {
        target: u32,
        personal_space: f32,
        retried: bool,
        uses: bool,
        timer: Option<Approach>,
        renew_ms: i32,
        seen: Vec2,
    },
    /// A conversation's walk (sub-action 15, or 14 to a placeable), then sub-action 12's EVENT_TYPE_DIALOGUE; the band
    /// ([`Searching::range`]) ends a walk to a creature within its reach.
    Talk { target: u32 },
    /// A move to an object that is no placeable (sub-action 15; a placeable's is [`Then::Use`]), with its approach's countdown
    /// while the search runs (the walk's once it begins, [`super::Carrying::approach_timer`]).
    Object { timer: Option<Approach> },
    /// An interaction's reposition (sub-action 14 to the spot, 15 to the partner, each with range 0.1): the command goes on
    /// to the turn and the animation once the walk is done ([`crate::game::commands::interact::Interacting`]), not ending with it.
    Interact,
    /// A walk under way searched afresh to its goal for a creature in its way (state 2, the move update 0x007A9190): the
    /// same sub-action walks on along the new path, its standing count kept.
    Repath,
    /// A walk to a creature given a new goal in place (ApproachRanged's re-goal, 0x007AA2F0: SetApproachGoal, flag 3): as a
    /// retargeted move, its band's goal the new one, its float 2 kept.
    Regoal,
}

impl Then {
    /// The approach's countdown its search carries (ApproachMelee's or ApproachRanged's, +0xCEC), where it has one.
    pub fn timer_mut(&mut self) -> Option<&mut Approach> {
        match self {
            Then::Object { timer } | Then::Use { timer, .. } => timer.as_mut(),
            _ => None,
        }
    }

    /// The stop a fresh search's first call makes before RequestPath, as the move update's flag-3 block does (0x007A9130 at
    /// 0x007A9240: `HoldAtWaypoint` when flag 0 is set, `MovementPath::Free` and `Reset`, then `CCCreature::StopMovement(!flag 0)`
    /// 0x006A9430, which clears the path and asks `MovementController::RequestStop` 0x00A63AC0 only when its argument is set):
    /// whether the controller's stop is asked. Only for a sub-action not yet begun (flag 0 clear: a new move, use, talk or
    /// interaction). One under way (a retarget in place, a follow's or a click's; a re-goal of a moved target; a re-path for a
    /// creature in the way, state 2; a use's spot asked again after its -9) keeps its movement state and its held waypoint.
    pub fn asks_stop(&self) -> bool {
        !matches!(
            self,
            Then::Move { retarget: true, .. } | Then::Regoal | Then::Repath | Then::Use { retried: true, .. }
        )
    }
}

/// A walk's path search under way ([`super::Carrying::searching`]).
pub struct Searching {
    /// The command whose sub-action asked: a search outlives no command.
    pub command: u64,
    /// The search's goal (its ends are kept while it answers 4: RequestPath 0x0073EA80 takes the controller's own
    /// start and goal while 0x0073D6E0 says a search is under way).
    pub goal: Vec3,
    /// Floats 0 and 1 of the move (the most and the least): the walk's goal and band come of them
    /// ([`crate::ai::move_update::plain_goal`], [`Band::ranged`]); a move to a place's own, clamped by its first run
    /// (`ClampRangeFloats` 0x007A2270), and (0, 0) for its retarget.
    pub range: (f32, f32),
    /// The sub-action's runs that have asked (the first is the fresh search's); the search's own state is the movement
    /// controller's (its `search`).
    pub calls: usize,
    pub then: Then,
}

/// A walk's search still making its path: the move update calls RequestPath on each update while its answer is not the 1
/// (flag 4, 0x007A9130), the driver running a leg or a smoothing pass each call (0x00A4E1B0), the search the controller's
/// ([`grow_path`]).
pub struct Growing {
    command: u64,
    /// The search's goal, for a call that finds no search under way (not met while one grows: its ends are kept).
    goal: Vec3,
    /// What the walk is for: a 6 or a 5 on a later call ends it as on the first ([`failed`]).
    then: Then,
}

/// One update of a walk's search: the move update 0x007A9130 calls RequestPath 0x0073EA80 once (DAOLib
/// dev/PATHFINDING.md, "The move update's calls of RequestPath"), which runs one slice of the search kept on the controller.
/// While it answers 4 the walker stands, its standing not counted, and asks again on the next update with the search's ends.
/// Then: a path is walked as the call leaves it (the answers 1, 2, 3 and 7 walk, 0x007A935F), and while it is not done
/// the later updates' calls make it longer ([`grow_path`]); a 6 stops the walker and fails the command with -9 and
/// the creature's PathBlocker (0x007A92F8), the scripts' to answer (AI_DeterminePathBlockedAction's use of the door
/// and the command put back, DAOLib dev/PLACEABLES.md (b)); a 5 or 8 fails it with -4. The search reads the live grid at
/// each call, so a door opened by its USE before the call that would have barred it is open (#259, #263).
pub(super) fn step_search<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>) {
    let object = cx.object;
    let Some(mut search) = host.parts().0.searching.take() else {
        return;
    };
    let Some(command) = cx.f.world.get(object).and_then(|o| o.current.as_ref()) else {
        return;
    };
    if command.id != search.command {
        return;
    }
    // #277: the sub-action's flag 1 and the combat state, for the run decided on the path found (`runs`).
    let (flag, fighting) = (run_flag(command), fighting(cx.f.world, object));
    // A move to a location retargeted while its search runs (the follow's, flag 3) starts a new search (0x007A9240:
    // MovementController::Free 0x00A625B0, then RequestPath afresh).
    // The place is compared with the one the search was asked for, not its goal: the first run makes that goal safe, and
    // a goal that differs from the command's place by the safe point is no retarget.
    if let Then::Move {
        location: true, asked, ..
    } = &mut search.then
        && let Some(to) = command.location.map(|l| l.position)
        && to.xy().distance(asked.xy()) > RETARGET_MOVED
    {
        *asked = to;
        search.goal = to;
        search.calls = 0;
    }
    // ApproachMelee's and ApproachRanged's later runs give -10 for a countdown run out before the move update
    // (ApproachTimedOut 0x007A2210, its float 5 test at 0x007A2226); the first run does not test it. A use spot asked again
    // is a later run's fresh search (0x007AAA25 after 0x007AA9BD; the run after 0x007AA841's).
    let later = search.calls > 0 || matches!(search.then, Then::Use { retried: true, .. });
    if later && search.then.timer_mut().is_some_and(|timer| timer.timed_out()) {
        cx.f.world.complete(object, TIMEOUT);
        return;
    }
    search.calls += 1;
    // A new search replaces the walk's path, and the growth of the last.
    host.parts().0.growing = None;
    // The first run of MoveToLocation (0x007A99B0 at 0x007A9B96), ApproachRanged (0x007AA200 at 0x007AA4AB) and ApproachMelee
    // (0x007AA560 at 0x007AA786) switches off the modes whose AutoCancel has bit 0, after their `SetWeaponState`; a retarget's
    // search is the same run going on, and a use spot asked again a later run's (0x007AA92D, 0x007AA81E: no modes).
    if search.calls == 1
        && matches!(
            search.then,
            Then::Move { retarget: false, .. }
                | Then::Object { .. }
                | Then::Use { retried: false, .. }
                | Then::Talk { .. }
                | Then::Interact
        )
    {
        cx.f.cancel_auto_modals(object);
    }
    let here = host.here();
    // The first run of sub-action 14 or 15 chooses the walk's goal, vector 1 (SetApproachGoal 0x007A6CA0, PlainApproachGoal
    // 0x007A31C0): the place made safe. A use's spot (4) is the place itself; a follow's retarget writes vectors 0 and 1
    // itself and skips it (DAOLib dev/PARTY.md).
    if search.calls == 1
        && matches!(
            search.then,
            Then::Move { retarget: false, .. }
                | Then::Object { .. }
                | Then::Talk { .. }
                | Then::Interact
                | Then::Regoal
        )
        && let Some(g) = cx.grid.as_deref()
    {
        let probe = cx.f.safe_probe(object, false);
        let mover = mover_of(cx.ctx.data, cx.f.world, object);
        search.goal = plain_goal(&cx.ctx, g, &probe, mover, search.goal, here.xy(), search.range);
        // A re-goal moves vector 1 at once and keeps float 2 (0x007AA2F0).
        if let Then::Regoal = search.then
            && let Some(band) = host.parts().0.band.as_mut()
        {
            band.goal = search.goal.xy();
        }
    }
    // A fresh search (flag 3, or state 2) is the move update's search block (0x007A9240): every walk's first run sets flag 3
    // (SetApproachGoal 0x007A6CA0 at 0x007A6D82, called by the first runs of sub-actions 4, 14 and 15; a follow writes it
    // itself), and so does every re-goal. The block keeps a begun walk's waypoint (`HoldAtWaypoint` 0x00A62BC0), stops the
    // walker ([`Then::asks_stop`]), settles the blocked state for 200 ms (0x007A92A1-0x007A92A7) and, unless the state is 2,
    // restarts the standing count (`int 1 = 0`, 0x007A924C).
    let mut held = None;
    if search.calls == 1 {
        let request_stop = search.then.asks_stop();
        let (c, w) = host.parts();
        if !request_stop {
            held = w.hold_at_waypoint();
        }
        w.stop_movement(request_stop);
        c.blocked.searched();
        if !matches!(search.then, Then::Repath) {
            c.stall.restart();
        }
    }
    let answer = request_path(cx, host, search.goal);
    if answer == Answer::Searching {
        // The answer 4 returns 0 with the movement state as it was (0x007A9130 at the answer's branch; DAOLib
        // dev/PATHFINDING.md): nothing stops the walker. A new walk's creature stands because its walk was dropped when the
        // command began (DropWalk) and the fresh search's first call stopped it ([`Then::asks_stop`]), not because each call
        // stops it. A begun walk's fresh call makes the waypoint it held its whole path (`FinishDirectPath` 0x00A62C30,
        // 0x007A9450: the point twice, the next 1): it goes on to that waypoint and no farther, running as it ran, until
        // the new path is walked (`MovementPath::Cancel` 0x00A62960 drops the two only once the search's legs are under
        // way, which is the call its path comes on). A walked path holds its last waypoint; a walker with no path holds
        // nothing and stands.
        let (c, w) = host.parts();
        if let Some(held) = held {
            w.path = vec![held, held];
            w.next = 1;
        }
        // Vector 2, the standing count's last place, is the creature's place (0x007A9460).
        c.stall.placed(here.xy());
        c.searching = Some(search);
        return;
    }
    // The path the walker has on the answer is the one the search's calls made so far, a partial one while legs remain
    // (RequestPath 0x0073EA80 answers 3 with the path object as the call left it, which the move update walks,
    // 0x007A935F); the later calls make it longer, one a update ([`grow_path`]).
    let points = match answer {
        Answer::Path { points, done } => {
            if !done {
                host.parts().0.growing = Some(Growing {
                    command: search.command,
                    goal: search.goal,
                    then: search.then.clone(),
                });
            }
            points
        }
        // The 4 is above. A 1 at the head is not met here: a fresh search's first call cleared the walker's search (its
        // stop, `MovementPath::Clear`).
        Answer::Searching | Answer::Found => return,
        Answer::Barred(_) | Answer::NoPath => {
            failed(cx, host, search.command, &search.then);
            return;
        }
    };
    let (goal, (most, least)) = (search.goal, search.range);
    let band = || Band::ranged(goal.xy(), most, least);
    match search.then {
        Then::Move {
            location,
            retarget,
            asked,
        } => {
            let (c, w) = host.parts();
            if retarget {
                // The new path in place of the old, the walk going on (the clip as it plays); none to walk, the move
                // ends as it arrives (its stop as a move's arrival plays it).
                c.moving = true;
                c.goal = location.then_some(goal);
                if points.len() < 2 {
                    w.path.clear();
                    w.next = 0;
                } else {
                    // #277: run or walk decided again on the new path: the settling search block cleared the path
                    // (`StopMovement` 0x006A9430, `MovementPath::Reset` 0x00A62890: the follower's index 0) and a held waypoint is
                    // cancelled as the path comes (`MovementPath::Cancel` 0x00A62960 sets the index 0), so `NextWaypoint()`
                    // (0x00A625E0) is 0 and the move update's SetMoving runs (0x007A9370, 0x007A935F).
                    // `IsLongPath`'s start and goal are the walk's own (`SetStart` 0x00A62990, `SetGoal` 0x00A629C0 in `RequestPath`
                    // 0x0073EA80): the search's goal, not the path's last waypoint.
                    w.running = runs(flag, fighting, points[0], goal, &points);
                    w.path = points;
                    w.next = 1;
                    // A new path starts the standing count again (0x007A9130).
                    c.stall.restart();
                }
                return;
            }
            if points.len() < 2 {
                // Already there.
                cx.f.world.complete(object, SUCCESSFUL);
                return;
            }
            w.running = runs(flag, fighting, points[0], goal, &points);
            w.path = points;
            w.next = 1;
            c.moving = true;
            c.band = Some(band());
            // #34: kept for a retarget in place, as asked: the command's place is what a retarget is compared with.
            c.goal = location.then_some(asked);
            // A new path starts the standing count again (0x007A9130).
            c.stall.restart();
            host.begin_move();
        }
        Then::Use {
            target,
            personal_space,
            uses,
            timer,
            renew_ms,
            seen,
            ..
        } => {
            let spot = goal.xy();
            if points.len() < 2 {
                // Already on the spot: sub-action 4 is done, and a use's sub-action 21 follows.
                if uses {
                    use_placeable(cx, host, target);
                }
                cx.f.world.complete(object, SUCCESSFUL);
                return;
            }
            let floor = use_spot_floor(cx, target, spot);
            let (c, w) = host.parts();
            w.running = runs(flag, fighting, points[0], goal, &points);
            w.path = points;
            w.next = 1;
            c.moving = true;
            // ApproachMelee sets float 2 to 0 (0x007AA7B0): the band is the spot's alone.
            c.band = Some(Band::ranged(spot, 0.0, 0.0));
            c.using = Some(Using {
                target,
                spot: spot.extend(floor),
                uses,
                personal_space,
                renew_ms,
                seen,
            });
            c.approach_timer = timer;
            host.begin_move();
        }
        Then::Talk { target } => {
            // #277: decided on the path to the goal; the band, not a cut path, stops the walk (the engine's goal,
            // MovementPath +0x30, is the chooser's).
            let (c, w) = host.parts();
            w.running = runs(flag, fighting, points[0], goal, &points);
            if points.len() < 2 {
                begin_talk(cx.f.world, c, target, object);
                return;
            }
            w.path = points;
            w.next = 1;
            c.moving = true;
            c.band = Some(band());
            c.talking = Some(target);
            host.begin_move();
        }
        Then::Object { timer } => {
            // #277: decided on the path to the goal; the band stops the walk.
            let (c, w) = host.parts();
            w.running = runs(flag, fighting, points[0], goal, &points);
            if points.len() < 2 {
                cx.f.world.complete(object, SUCCESSFUL);
                return;
            }
            w.path = points;
            w.next = 1;
            c.moving = true;
            // Sub-action 15 sets float 2 to float 0 - float 1 (0x007AA2B5).
            c.band = Some(band());
            c.approach_timer = timer;
            host.begin_move();
        }
        Then::Interact => {
            host.parts().1.running = runs(flag, fighting, points[0], goal, &points);
            // Debug: the path's end against the spot (#376, the 0.25 m question).
            host.debug(&format!(
                "interaction path: object {object} from {here:?}, goal {goal:?}, path end {:?}, {} points",
                points.last(),
                points.len()
            ));
            // Already there: no walk, and the interaction goes on to the turn.
            if points.len() >= 2 {
                let (c, w) = host.parts();
                w.path = points;
                w.next = 1;
                c.moving = true;
                c.band = Some(band());
                host.begin_move();
            }
        }
        Then::Regoal => {
            // The new path in place of the old, the walk going on, as a retarget's (above); none to walk, the band or the
            // standing count ends it.
            let (c, w) = host.parts();
            c.moving = true;
            if points.len() < 2 {
                w.path.clear();
                w.next = 0;
            } else {
                w.running = runs(flag, fighting, points[0], goal, &points);
                w.path = points;
                w.next = 1;
                c.stall.restart();
            }
        }
        Then::Repath => {
            let w = host.parts().1;
            if points.len() < 2 {
                // Already there: the walk ends as it arrives.
                w.path.clear();
                w.next = 0;
                return;
            }
            // #277: a search afresh (state 2's forced flag 3, whose block resets the path as a retarget's does) decides again,
            // as a retarget does (0x007A935F).
            w.running = runs(flag, fighting, points[0], goal, &points);
            w.path = points;
            w.next = 1;
            host.begin_move();
        }
    }
}

/// The height of a use spot at `spot`, the walk's vector 1 as a 3D point for slot 33 (0x0074D0A0): its floor the grid cell's
/// height, as `MeleeRingSpot` gives a free spot (`CCArea::GetGridHeightAt` 0x0073DE20, 0x0074F240); an object that is no
/// placeable nor creature gives its own place, its height its own (`CCObject::MeleeRingSpot` 0x0069A0E0).
pub(super) fn use_spot_floor(cx: &StepCx<'_, '_>, target: u32, spot: Vec2) -> f32 {
    let base = cx.f.world.get(target).and_then(crate::world::objects::melee_ring_spot);
    match base {
        Some(base) => base.z,
        None => cx.grid.as_deref().map_or(0.0, |g| g.grid_height_at(spot)),
    }
}

/// A walk's search that answered 6 or 5 ([`step_search`], [`grow_path`]): a 6 whose blocker is a use's own target asks the
/// spot again (below); else the command fails, with -9 and the creature's PathBlocker or -4 (`complete_no_path`), a move
/// under way stopping where it is, its pause playing (the retarget's: 0x00A62BC0, 0x006A9430).
fn failed<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, command: u64, then: &Then) {
    let object = cx.object;
    // ApproachMelee (0x007AA560, 0x007AA7D1): a -9 whose blocker (CCCreature::PathBlocker 0x006A7E10) is the
    // target itself, not a creature, asks the spot again with the 5th argument set (`CCPlaceable::GetUseSpot` 0x0074F240
    // then jumps past the line spot's and the near side's tests to the spot behind, 0x0074F4D3: UseRing::retry) and answers
    // 0; the new goal's search (flag 3, set by 0x007A6CA0 when its chooser succeeds, 0x007A6D82) starts on the next update.
    // Asked on every such -9 (a spot behind barred again asks again), int 3 set to 1500 (0x007AA846); no spot is -5
    // (0x007AA822 `JZ 0x007aa654`).
    let here = host.here();
    if let Then::Use {
        target,
        personal_space,
        uses,
        timer,
        seen,
        ..
    } = *then
        && cx.f.world.path_blockers.get(&object) == Some(&target)
        && let Some(g) = cx.grid.as_deref()
        && let Some(t) = cx.f.world.get(target)
    {
        // The blocker is a placeable (`CCCreature::PathBlocker` 0x006A7E10 answers no other object), so the spot asked
        // again is the placeable's own: the base slot (`CCObject::MeleeRingSpot` 0x0069A0E0) is never asked here.
        // The user's `GetHeight(1)` (0x006A1A30), its eye for the spot's sight test.
        let eye = cx.f.world.get(object).map_or(
            crate::game::combat::attack::line_of_sight::DEFAULT_HEAD,
            crate::game::combat::attack::line_of_sight::head_height,
        );
        // The user's IsLocationSafe probe for the spot's GetSafeLocation calls (creature check 0).
        let probe = cx.f.safe_probe(object, false);
        let Some(spot) = host.use_spot(g, t, here, personal_space, eye, true, &probe) else {
            let_go(host);
            cx.f.world.complete(object, crate::game::swing::NO_SPACE);
            return;
        };
        host.parts().0.searching = Some(Searching {
            command,
            goal: spot.extend(0.0),
            range: (0.0, 0.0),
            calls: 0,
            then: Then::Use {
                target,
                personal_space,
                retried: true,
                uses,
                timer,
                renew_ms: crate::game::approach::USE_SPOT_RENEW_MS,
                seen,
            },
        });
        return;
    }
    let_go(host);
    cx.f.world.complete_no_path(object);
}

/// A failed walk's state let go, a move under way stopping where it is.
fn let_go<N>(host: &mut dyn CommandHost<N>) {
    let c = host.parts().0;
    c.using = None;
    c.talking = None;
    c.follow = None;
    if c.moving {
        c.moving = false;
        c.goal = None;
        stand(host);
    }
}

/// One more call of a walk's search once it has answered with a path not yet done: the move update calls RequestPath each
/// update (0x007A9130), before its walk part, and the path the walker has is the one that call left. The walker keeps going
/// along it from where it is: its next point is the end of the segment nearest it. Ends with the 1, or the walk's own end;
/// a later leg's 6 or 5 fails the walk as the first call's would ([`failed`]). True where the call answered 4 (a long
/// route's rest planned, `ReplanLongRoute` 0x00A4DDA0) or failed: the move update returns before its walk part
/// (0x007A947B, 0x007A988F).
pub(super) fn grow_path<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>) -> bool {
    let object = cx.object;
    let Some(growing) = host.parts().0.growing.take() else {
        return false;
    };
    let live =
        cx.f.world
            .get(object)
            .and_then(|o| o.current.as_ref())
            .is_some_and(|c| c.id == growing.command);
    // A stop since cleared the search with the path (`MovementPath::Clear`).
    let (c, w) = host.parts();
    if !live || !c.moving || w.search.is_none() || cx.grid.is_none() {
        return false;
    }
    match request_path(cx, host, growing.goal) {
        Answer::Path { points, done } => {
            let (c, w) = host.parts();
            if points.len() > 1 {
                w.next = crate::ai::movement::grown_path_next(w.next, points.len());
                w.path = points;
            }
            if !done {
                c.growing = Some(growing);
            }
            false
        }
        // The 4 sets flags 0 and 4 and returns 0 (0x007A9437-0x007A947D): the search goes on, the walker on what it has.
        Answer::Searching => {
            // Vector 2, the standing count's last place, is the creature's place (0x007A9460).
            let here = host.here().xy();
            let c = host.parts().0;
            c.stall.placed(here);
            c.growing = Some(growing);
            true
        }
        Answer::Found => false,
        Answer::Barred(_) | Answer::NoPath => {
            failed(cx, host, growing.command, &growing.then);
            true
        }
    }
}

/// One RequestPath call ([`crate::ai::move_update::request_path`], `CCObject::RequestPath` 0x0073EA80) for the creature, from where
/// it stands to `goal`, its search the movement controller's; no path where the area has no walk grid.
fn request_path<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, goal: Vec3) -> Answer {
    let object = cx.object;
    let Some(grid) = cx.grid.as_deref_mut() else {
        return Answer::NoPath;
    };
    let here = host.here();
    let w = host.parts().1;
    let call = PathCall {
        object,
        follower: w.next,
        level: w.model_lod,
        from: here.xy(),
        to: goal.xy(),
    };
    let answer = crate::ai::move_update::request_path(cx.f.world, &cx.ctx, grid, &mut w.search, call);
    if let Answer::Barred(barred) = &answer {
        let blocker = cx.f.world.path_blockers.get(&object).copied();
        host.debug(&format!(
            "object {object}: path to {goal:?} barred at {barred:?}, blocker {blocker:?}"
        ));
    }
    answer
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The move update's fresh search (0x007A9130's flag-3 block, `StopMovement(!flag 0)` 0x006A9430) asks the controller's
    /// stop only of a walk not yet begun: a walk under way (a retarget, a re-goal, a re-path, a use's retry) keeps its movement
    /// state and goes on to its held waypoint.
    #[test]
    fn only_a_new_walks_search_asks_the_controllers_stop() {
        let moving = |retarget| Then::Move {
            location: true,
            retarget,
            asked: Vec3::ZERO,
        };
        let use_ = |retried| Then::Use {
            target: 1,
            personal_space: 0.5,
            retried,
            uses: true,
            timer: None,
            renew_ms: crate::game::approach::USE_SPOT_RENEW_MS,
            seen: Vec2::ZERO,
        };
        assert!(moving(false).asks_stop());
        assert!(use_(false).asks_stop());
        assert!(!Then::Repath.asks_stop());
        assert!(!use_(true).asks_stop());
        assert!(!moving(true).asks_stop());
        assert!(!Then::Regoal.asks_stop());
    }

    /// ApproachMelee (0x007AA560) arms the countdown from float 5 (0x007AA6A8) for a placeable's walk as ApproachRanged does
    /// for a creature's: a move to a placeable (`MoveToObjectStart` 0x00746F00's sub-action 4) times out by it (-10,
    /// `ApproachTimedOut` 0x007A2210), so the use spot's walk carries it.
    #[test]
    fn a_walk_to_a_use_spot_carries_its_approach_countdown() {
        let timer = Some(Approach::new(0.0, Some(1.0)));
        let mut walk = Then::Use {
            target: 1,
            personal_space: 0.5,
            retried: false,
            uses: false,
            timer,
            renew_ms: crate::game::approach::USE_SPOT_RENEW_MS,
            seen: Vec2::ZERO,
        };
        assert!(walk.timer_mut().is_some());
        let mut object = Then::Object { timer };
        assert!(object.timer_mut().is_some());
        assert!(Then::Interact.timer_mut().is_none());
    }
}
