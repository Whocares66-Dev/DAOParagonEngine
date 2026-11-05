//! An approach: the walk a command makes to where it is done from. An attack (sub-actions 4 and 15, `Commands::AttackStep`
//! 0x00742FD0) and the use of an ability (sub-actions 4, 14 and 15, 0x00743F50) run the same move update
//! (`CSSubActionHandler::MoveUpdate` 0x007A9130; DAOLib dev/TURN_BASED.md, "What ends an approach otherwise"), so they share
//! this one state and step: the command's timeout, the goal it walks to, a ranged approach's band, a path search under way and
//! the standing counter. What differs is theirs: where the approach is made to (a ring place, a reach, a band), the flag 1 it
//! runs by, and what the walk plays.

use super::attack::{TIMEOUT, fighting, goal_moved};
use super::move_update::{Band, clamp_range};
use super::performer::runs;
use super::route::{PathAnswer, mover_of, request_path};
use super::{ScriptCache, ScriptWorld, with_functions};
use bevy::prelude::*;

/// An approach under way.
#[derive(Clone, Copy, Default)]
pub(super) struct Approach {
    /// When it began (the creature's clock), for the timeout.
    pub(super) started: f32,
    /// The command's float 5 ([`super::attack::approach_timeout`]).
    pub(super) timeout: Option<f32>,
    /// Where the approach is walking to (its place on the target's melee ring when the path was found).
    pub(super) goal: Option<Vec2>,
    /// A ranged approach's band (sub-action 15, 0x007AA200): vector 1, the goal SetApproachGoal 0x007A6CA0 chose (the target's
    /// place with the least distance toward the walker, made safe: `move_update::plain_goal`), and float 2, written at the first
    /// run as the most less the least distance and after that only by the sight's cut, never by a re-goal.
    pub(super) band: Option<Band>,
    /// The target's place when the goal was last chosen (vector 3, 0x007AA2C4 and 0x007AA3F5): the re-goal test
    /// (ApproachGoalMoved 0x007A50F0) measures the target against it, not the goal.
    pub(super) seen: Vec2,
    /// A melee or ranged approach's first run is over (the sub-action's flag 0): ApproachMelee's slot 33 test is asked at the
    /// first run only, for a creature (0x007AA893).
    pub(super) begun: bool,
    /// The goal was chosen again this update (SetApproachGoal sets flag 3 0x007A6D82): the path is searched again.
    regoaled: bool,
    /// A path search still answering 4 (RequestPath 0x0073EA80 called once an update by the move update): the goal it keeps (new
    /// ends only when the walker is idle) and the calls it has had ([`request_path`]).
    pub(super) search: Option<(Vec2, usize)>,
    /// How long the walker has stood (the approach's counter).
    pub(super) stall: paragon_script::Stall,
    /// The creature-in-the-way reaction's last answer, for the trace.
    pub(super) blocked_seen: Option<paragon_script::in_way::Blocked>,
}

/// What the creature offers a step of the walk.
pub(super) struct Cx<'a> {
    pub(super) object: u32,
    pub(super) now: f32,
    /// The frame's milliseconds, the creature's own.
    pub(super) ms: f32,
    pub(super) here: Vec2,
    /// The creature's height (the in-the-way probe is 3-D).
    pub(super) z: f32,
    pub(super) world: &'a mut paragon_script::World,
    pub(super) install: &'a daolib_sys::Index,
    pub(super) grid: Option<&'a crate::movement::walk::Grid>,
    pub(super) walker: &'a mut crate::world::level::Walker,
    /// The creature's blocked state (`[creature+0xA40]`'s +0), the move update's creature-in-the-way reaction's.
    pub(super) blocked: &'a mut paragon_script::in_way::Blocked,
    /// Whether a creature's room is seen from another's (the in-the-way candidates' room mask).
    pub(super) view: &'a dyn Fn(&paragon_script::World, u32, u32) -> bool,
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

/// A ranged approach's run: where the walker and the target stand, the sub-action's floats 0 and 1, whether the target is
/// seen (true where no sight is needed) and both personal spaces.
pub(super) struct Ranged {
    pub(super) here: Vec2,
    pub(super) target: Vec2,
    pub(super) most: f32,
    pub(super) least: f32,
    pub(super) sight: bool,
    pub(super) spaces: f32,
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

/// How a step of the walk went.
pub(super) enum Walk {
    /// The walk goes on, or waits on a search; a path taken this step is told.
    Going(Option<Started>),
    /// The approach ends with this status.
    Ended(i32),
}

impl Approach {
    pub(super) fn new(now: f32, timeout: Option<f32>) -> Self {
        Self {
            started: now,
            timeout,
            ..Self::default()
        }
    }

    /// A ranged approach's run before its walk (sub-action 15, 0x007AA200, then the band of the move update 0x007A9130): says
    /// whether it is over, arrived or given up for want of a sight (the flags' bit 4 turns the -6 into 1, 0x007A973E..0x007A976E;
    /// DAOLib dev/ABILITIES.md). `most` and `least` are floats 0 and 1, `spaces` both personal spaces (the cut's floor).
    /// The first run tests the target's own band, distance `least` to `most` with a sight, and answers 1 at once (0x007AA47B);
    /// else it chooses the goal (`regoal`, once) and float 2 = most - least. A later run chooses the goal again where the
    /// target has moved from where it was chosen (ApproachGoalMoved 0x007A50F0), keeping float 2. The band test is about the
    /// goal, not the target.
    pub(super) fn ranged_over(&mut self, run: Ranged, regoal: impl FnOnce() -> Vec2) -> bool {
        let Ranged {
            here,
            target,
            most,
            least,
            sight,
            spaces,
        } = run;
        let mut band = match self.band {
            Some(mut band) => {
                if goal_moved(Some(self.seen), here, target, false) {
                    band.goal = regoal();
                    self.seen = target;
                    self.regoaled = true;
                }
                band
            }
            None => {
                let (most, least) = clamp_range(most, least);
                if sight && paragon_script::within_band(here.to_array(), target.to_array(), most, least) {
                    return true;
                }
                self.seen = target;
                self.regoaled = true;
                Band::ranged(regoal(), most, least)
            }
        };
        let (arrived, float2, gave_up) = paragon_script::ranged_run(band.holds(here), sight, band.float2, spaces);
        band.float2 = float2;
        self.band = Some(band);
        arrived || gave_up
    }

    /// Where the walk goes: vector 1, once [`Approach::ranged_over`] has chosen it.
    pub(super) fn band_goal(&self) -> Option<Vec2> {
        self.band.map(|b| b.goal)
    }

    /// One update of an approach not yet arrived (the move update 0x007A9130): the timeout (-10), the path found again when
    /// the goal has moved, the walk is over or a search is under way, and the standing counter (-4). `melee` is
    /// [`goal_moved`]'s kind of goal; `flag` the sub-action's flag 1 ([`super::performer::run_flag`]'s account), deciding run or
    /// walk where the walk starts (#277; the walker's state is kept while it walks, inferred: 0x00A630E0's flags +0x75/+0x76
    /// read as "moving").
    pub(super) fn walk(&mut self, cx: Cx<'_>, goal: Vec2, melee: bool, flag: bool) -> Walk {
        if self.timeout.is_some_and(|t| cx.now - self.started > t) {
            return Walk::Ended(TIMEOUT);
        }
        // The approach's walk is the move update `CSSubActionHandler::MoveUpdate` 0x007A9130, which `ApproachMelee` 0x007AA560
        // calls each run as `MoveUpdate(creature, data, 0.05, 7)` (0x007AA7BA; the other approaches' sub-actions, 15 and 4,
        // the same), so the creature-in-the-way reaction below is the update's own part, not an addition of the approach's.
        // Waiting for a creature in its way (state 4, `*this == 4`): the update answers 0 at its head (0x007A9190), no
        // search, no walk, no standing count; the creature's tick dropped its path (0x006A2A20).
        if matches!(*cx.blocked, paragon_script::in_way::Blocked::Waiting(_)) {
            return Walk::Going(None);
        }
        let walked = cx.walker.next >= cx.walker.path.len();
        // A goal chosen again this update (a ranged approach's) is searched whatever it moved by; so is one whose wait for a
        // creature in its way has run out (state 2: the move update's search block is forced like flag 3's, 0x007A9190).
        let repath = *cx.blocked == paragon_script::in_way::Blocked::Repath;
        // Flag 3: the goal was chosen this update (SetApproachGoal 0x007A6CA0: the first run's, a ranged approach's and a moved
        // target's); the update's search block runs with it or with state 2 (0x007A9190, 0x007A9240).
        let chosen = std::mem::take(&mut self.regoaled) || goal_moved(self.goal, cx.here, goal, melee);
        let moved = chosen || repath;
        self.begun = true;
        let mut started = None;
        if self.search.is_some() || walked || moved {
            // A search under way keeps its goal (RequestPath 0x0073EA80: new ends only when the walker is idle) and has one
            // call more each update. Its answer 6 comes from the leg that ends on the door (0x00A4D1F0), on the call
            // `Route::call` says, and a path's first walk on its first leg's call (after the setup's calls, 0x00A4D8E0; a
            // straight walk's on the first); until then it answers 4, and the move update neither walks nor counts the standing
            // (it returns before 0x007A93D5) and asks again on the next update. So a door opened meanwhile is not in the way (the
            // use before the command, AI_DeterminePathBlockedAction, ends as EVENT_TYPE_USE is queued, and the door's script
            // opens it at the next update's event pass, before the search's next call; #263).
            // The update's search block runs with flag 3 (a goal chosen: `SetApproachGoal` 0x007A6CA0, the first run's and a moved
            // target's) or state 2: it stops the walker and, with `s_reactToBlockersInCombat` (1), files state 3 for 200 ms
            // (0x007A92A1-0x007A92A7); a re-path (state 2) leaves the standing count (0x007A9250). Only the block's first call,
            // before `RequestPath`, does (it clears flag 3 after). A search by `walked` alone (flag 0 clear, or flag 4 set by a
            // partial answer) goes to the same label with the block's condition false (0x007A9240, `if (bVar9)`): it only cancels
            // the old path (`MovementPath::Cancel`), so it files no settling and leaves the standing count, read in 0x007A9130.
            let block = search_block(self.search.is_none(), chosen || self.goal.is_none(), repath);
            if block.settles {
                cx.blocked.searched();
            }
            if block.restarts {
                self.stall.restart();
            }
            let (goal, calls) = self.search.map_or((goal, 1), |(g, c)| (g, c + 1));
            let answer = cx.grid.map_or(PathAnswer::NoPath, |g| {
                request_path(cx.world, cx.install, g, cx.object, cx.here, goal)
            });
            if !answer.due(calls) {
                self.search = Some((goal, calls));
                cx.walker.path.clear();
                cx.walker.next = 0;
                return Walk::Going(None);
            }
            self.search = None;
            match answer {
                PathAnswer::Path { points: path, .. } if path.len() >= 2 => {
                    if walked {
                        cx.walker.running = runs(flag, fighting(cx.world, cx.object), &path);
                    }
                    started = Some(Started {
                        first: self.goal.is_none(),
                        fresh: walked,
                        running: cx.walker.running,
                        points: path.len(),
                    });
                    self.goal = Some(goal);
                    cx.walker.path = path;
                    cx.walker.next = 1;
                }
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
            let mut f = paragon_script::Functions::new(cx.world);
            f.data = Some(&data);
            cx.walker.move_target = paragon_script::strafe::within_approach_range(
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
            let fight = fighting(cx.world, cx.object);
            let mut f = paragon_script::Functions::new(cx.world);
            f.data = Some(&data);
            let verdict = paragon_script::in_way::step(
                &mut f,
                cx.object,
                at,
                [next.x - at[0], next.y - at[1], next.z - at[2]],
                false,
                fight,
                cx.blocked,
                &|w, o| fighting(w, o),
                cx.view,
            );
            if verdict == paragon_script::in_way::Verdict::Blocked {
                self.blocked_seen = Some(*cx.blocked);
            }
        }
        // Standing too long fails the approach (0x007A9130): -4 as no path does.
        if self.stall.stood(
            cx.here.to_array(),
            cx.ms,
            fighting(cx.world, cx.object),
            paragon_script::ai_level(cx.world, cx.object),
        ) {
            return Walk::Ended(-4);
        }
        Walk::Going(started)
    }
}

/// What the move update's search block (`if (bVar9)`, 0x007A9250) does on an update that searches: `first_call` is the block's
/// first call (a search under way asks again with flag 4 and flag 3 cleared, so it only cancels the path), `chosen` flag 3
/// (the goal chosen this update), `repath` state 2. With either of the last two the block stops the walker and files the
/// 200 ms settling (0x007A92A1), and restarts the standing count (`int 1 = 0; flag 8 = 1`) unless the state is 2 (0x007A9250);
/// a search made by the path's end alone (flag 0 clear or flag 4) does neither.
#[derive(Debug, PartialEq, Eq)]
struct SearchBlock {
    settles: bool,
    restarts: bool,
}

fn search_block(first_call: bool, chosen: bool, repath: bool) -> SearchBlock {
    let runs = first_call && (chosen || repath);
    SearchBlock {
        settles: runs,
        restarts: runs && !repath,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// MoveUpdate 0x007A9130: the search block's settling and count restart (see [`search_block`]).
    #[test]
    fn a_search_by_the_path_end_alone_neither_settles_nor_restarts_the_count() {
        // Flag 3: both. State 2: the settling, the count kept. The path's end alone, or a search under way: neither.
        assert_eq!(
            search_block(true, true, false),
            SearchBlock {
                settles: true,
                restarts: true
            }
        );
        assert_eq!(
            search_block(true, false, true),
            SearchBlock {
                settles: true,
                restarts: false
            }
        );
        assert_eq!(
            search_block(true, true, true),
            SearchBlock {
                settles: true,
                restarts: false
            }
        );
        assert_eq!(
            search_block(true, false, false),
            SearchBlock {
                settles: false,
                restarts: false
            }
        );
        assert_eq!(
            search_block(false, true, false),
            SearchBlock {
                settles: false,
                restarts: false
            }
        );
    }

    fn run(here: f32, target: f32, sight: bool) -> Ranged {
        Ranged {
            here: Vec2::new(here, 0.0),
            target: Vec2::new(target, 0.0),
            most: 10.0,
            least: 1.0,
            sight,
            spaces: 1.0,
        }
    }

    #[test]
    fn a_ranged_approach_ends_in_the_band_about_its_goal_not_the_target() {
        let mut approach = Approach::default();
        // The goal is 1 m (the least) from the target toward the walker; float 2 is 9: it stops 10 m from the target.
        assert!(!approach.ranged_over(run(30.0, 0.0, true), || Vec2::new(1.0, 0.0)));
        assert_eq!(approach.band_goal(), Some(Vec2::new(1.0, 0.0)));
        assert!(!approach.ranged_over(run(10.2, 0.0, true), || unreachable!()));
        assert!(approach.ranged_over(run(10.0, 0.0, true), || unreachable!()));
    }

    #[test]
    fn a_ranged_approach_in_range_with_a_sight_answers_at_its_first_run() {
        let mut approach = Approach::default();
        assert!(approach.ranged_over(run(6.0, 0.0, true), || unreachable!()));
        // Without a sight it walks to the goal instead.
        let mut approach = Approach::default();
        assert!(!approach.ranged_over(run(6.0, 0.0, false), || Vec2::new(1.0, 0.0)));
    }

    #[test]
    fn a_target_that_moved_gives_a_new_goal_and_keeps_float_two() {
        let mut approach = Approach::default();
        approach.ranged_over(run(30.0, 0.0, true), || Vec2::new(1.0, 0.0));
        approach.ranged_over(run(30.0, 0.2, true), || unreachable!());
        approach.ranged_over(run(30.0, 5.0, true), || Vec2::new(6.0, 0.0));
        assert_eq!(approach.band_goal(), Some(Vec2::new(6.0, 0.0)));
        assert_eq!(approach.band.map(|b| b.float2), Some(9.0));
        assert!(approach.regoaled);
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
        let mut world = paragon_script::World::default();
        let mut walker = crate::world::level::Walker::default();
        let mut blocked = paragon_script::in_way::Blocked::Waiting(300);
        let mut approach = Approach::new(0.0, None);
        let here = Vec2::new(1.0, 1.0);
        for _ in 0..200 {
            let cx = Cx {
                object: 1,
                now: 1.0,
                ms: 33.0,
                here,
                z: 0.0,
                world: &mut world,
                install: &install,
                grid: None,
                walker: &mut walker,
                blocked: &mut blocked,
                view: &|_, _, _| true,
            };
            // Standing for 6.6 s in combat with the counter running would have ended it with -4; waiting, it goes on.
            assert!(matches!(
                approach.walk(cx, Vec2::new(5.0, 5.0), true, true),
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
