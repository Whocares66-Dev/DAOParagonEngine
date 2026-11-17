//! `CCObject::RequestPath`: a walk's ends, its calls and the path they answer.

use crate::ai::movement::path_search::Mover;
use crate::ai::pathfinding::grid::WalkGrid;
use crate::ai::pathfinding::pathfinder::Driver;
use crate::ai::pathfinding::pathfinder::Slice;
use crate::ai::pathfinding::placement::Scene;
use crate::math::Vec2;
use crate::math::Vec3;
use crate::random::Randoms;
use crate::world::placement::SafeProbe;

/// How far a goal that is not free is looked for free ground, back toward the start, in metres
/// (RequestPath 0x0073EA80, the constant at 0x00AE1998).
pub const GOAL_REACH: f32 = 2.0;

/// How far a start that is not free is looked for free ground, toward the goal, in metres
/// (RequestPath, the constant at 0x00AE7308).
pub const START_REACH: f32 = 5.0;

/// A path as RequestPath's calls end with it, for a walk no creature makes ([`WalkGrid::find_route_on`]).
#[derive(Clone, Debug)]
pub struct Route {
    /// The points, the first the start the search used, the last the goal it used.
    pub points: Vec<Vec3>,
    /// The engine's answer 6 (`PATH_ACTION_REQUIRED`): a stretch of the search has a cell of kind 7, a shut
    /// door's, on its path, which RequestPath refuses: the fine search's path builder (0x00A54EF0) looks along
    /// the path from its end for such a cell and keeps only it, and 0x00A4D1F0 answers 6 and notes the cell for it
    /// (a cell of kind 7 first on the path). The cell's middle, the one nearest the stretch's end; `points` is then
    /// empty, as the engine's path is cleared. The creature's PathBlocker (0x006A7E10) names the placeable over it
    /// ([`crate::ai::move_update::path_blocker`]), the object the scripts are then told to use.
    pub barred: Option<Vec2>,
}

/// RequestPath's calls for the tests, the grid's own and the host's ([`WalkGrid::find_route`]): the [`Route`], the call
/// each answer came on and where the creature was moved.
#[derive(Clone, Debug)]
pub struct Traced {
    pub points: Vec<Vec3>,
    /// Where the creature is to be put (SetPosition 0x00695540) before it walks: only a NearestFree
    /// hit for a start that was not free moves it; a fan search's hit changes the path's start alone.
    pub moved_start: Option<Vec2>,
    pub barred: Option<Vec2>,
    /// The RequestPath call on which the path was first walked (the first answer neither 4 nor 5: the straight walk's or
    /// the setup's 7 on call 1, else the first leg's 3 after the setup's 4s, 0x00A4D8E0), or the 6's.
    pub call: usize,
    /// The path as it stood after each call that changed it, the call first; the last is `points`.
    pub trace: Vec<(usize, Vec<Vec3>)>,
}

impl Traced {
    /// The path the engine's path object holds after `calls` driver calls: the latest [`Traced::trace`] entry made by then,
    /// else `points` (a path that came whole, or a search asked past its end).
    pub fn points_at(&self, calls: usize) -> &[Vec3] {
        self.trace
            .iter()
            .rev()
            .find(|(call, _)| *call <= calls)
            .map_or(&self.points[..], |(_, points)| &points[..])
    }
}

impl WalkGrid {
    /// The ends a RequestPath call settles when no search is under way (the goal's IsFree at 0x0073EC56 and NearestFree at 0x0073ECB3, the
    /// start's IsFree at 0x0073ECD2, FanSearch at 0x0073ECF5 and NearestFree at 0x0073ED20): a goal that is not free takes NearestFree within
    /// [`GOAL_REACH`] back toward the start (none found, it stays); a start that is not free takes the fan search within
    /// [`START_REACH`] toward the goal (the path's start alone changes), else NearestFree within the same (the creature is
    /// moved there: the third), else stays. The start, the goal and the creature's new place.
    ///
    /// Each candidate of those searches is IsLocationSafe's (`scene` and `probe`, [`WalkGrid::is_location_safe_in`]): free,
    /// and the one diagonal ray over the footprint clear of the level's shapes and the placeables' (a shut door's) and of the
    /// `probe`'s creatures; the fan search's candidate also needs the segment from the start to it clear
    /// ([`Scene::segment_clear_except_creatures`], FanSearch 0x0073DF70), so a start against a shut door is not given a spot
    /// across it. With no scene the rays pass.
    fn request_ends(
        &self,
        from: Vec2,
        to: Vec2,
        m: Mover,
        rng: &mut Randoms,
        scene: Option<&dyn Scene>,
        probe: &SafeProbe,
    ) -> (Vec2, Vec2, Option<Vec2>) {
        let (mut start, mut goal) = (from, to);
        // The way from the start to the goal, made a unit by `Vector3::Normalized` (0x00451A30 at 0x0073EC32): (1, 0) where
        // the two are one point.
        let dir = (goal - start).normalized();
        // IsLocationSafe's ray at a candidate, at the grid's height there (NearestFree's candidates' z is GetGridHeightAt).
        let safe = |p: Vec2| self.is_location_safe_in(scene, p.extend(self.grid_height_at(p)), probe); // CALL 0x0073E9C5
        if !self.is_free(goal, m.stamp_radius()) {
            // The result of NearestFree is ignored by RequestPath when it finds nothing.
            if let Some(g) = self.nearest_free_with(goal, -dir, GOAL_REACH, m, &safe) {
                goal = g;
            }
        }
        let mut moved_start = None;
        if !self.is_free(start, m.stamp_radius()) {
            let from_start = start;
            let line = |p: Vec2| {
                scene.is_none_or(|g| {
                    g.segment_clear_except_creatures(
                        from_start.extend(self.grid_height_at(from_start)), // CALL 0x0073E1C4
                        p.extend(self.grid_height_at(p)),                   // CALL 0x0073E2B1
                    )
                })
            };
            // FanSearch tests IsLocationSafe with the candidate at the start's own grid height (0x0073E022).
            let fan_safe = |p: Vec2| {
                self.is_location_safe_in(scene, p.extend(self.grid_height_at(from_start)), probe) // CALL 0x0073E022
            };
            if let Some(s) = self.fan_search_with(start, dir, START_REACH, m, rng, &fan_safe, &line) {
                start = s;
            } else if let Some(s) = self.nearest_free_with(start, dir, START_REACH, m, &safe) {
                start = s;
                moved_start = Some(s);
            }
        }
        (start, goal, moved_start)
    }

    /// Whether a RequestPath call settles an end with the rays ([`WalkGrid::request_ends`]): no search has answered or is under
    /// way, and the start or the goal is not free (0x0073EC5D, 0x0073ECD9). The caller builds the probe only then.
    pub fn ends_need_rays(&self, search: &Option<PathSearch>, from: Vec2, to: Vec2, m: Mover) -> bool {
        !search.as_ref().is_some_and(|s| s.found() || s.under_way())
            && !(self.is_free(to, m.stamp_radius()) && self.is_free(from, m.stamp_radius()))
    }

    /// One RequestPath call (CCObject::RequestPath 0x0073EA80) for a creature's walk, its search kept in `search` between
    /// calls ([`PathSearch`]); the mover's own stamp is lifted in place by the caller about the call (LiftObstacle
    /// 0x00A627D0 at 0x0073ED63, PlaceObstacle 0x006A3BC0 at 0x0073EF7B, whatever the answer):
    ///
    /// - a search that has answered 1 answers 1 at once and does nothing (0x0073EAFD);
    /// - a call that finds no search under way ([`PathSearch::under_way`], 0x0073D6E0) settles the ends
    ///   ([`WalkGrid::request_ends`]) and starts a search; one under way keeps its ends;
    /// - the straight walk of the ends ([`WalkGrid::direct`], 0x00A626F0) is tried on every call: passing, the answer is 1
    ///   with the two points (0x00A62F30 clears the path first);
    /// - else one call of the driver (0x00A62640 -> 0x00A4E1B0), `follower` the walker's next waypoint along the path the
    ///   last call gave it ([`Driver::step`]), the far-goal byte taken first from `far` and the search's goal
    ///   (`MovementPath::Step` stores `IsGoalFarFromCameraFocus` 0x007C4B80 at P+0x8C): a slice of the search, each A* in it
    ///   held to the mover's budget
    ///   ([`Mover::budget`]); its 1, 2, 3, 4, 6 and 7 are the answer (0x0073EE52-0x0073EE82);
    /// - a 5 or 8 with the ends within 0.5 m of a height (0x0073EEA2, the float at 0x00B1B7B4) takes the physics line
    ///   ([`WalkGrid::walk_line`]): 1 if clear, the path cleared and made the two ends (0x0073EF0E-0x0073EF57), else 5.
    ///
    /// A start within 0.01 m of the goal answers a path of one point, which Paragon's callers read as the sub-actions' own
    /// answer 1 for a creature in reach before they call the move update (sub-actions 4, 14 and 15: slot 33 or the band
    /// 0x007A3090, DAOLib dev/PATHFINDING.md "Every walk's search").
    pub fn request(
        &self,
        search: &mut Option<PathSearch>,
        from: Vec2,
        to: Vec2,
        m: Mover,
        follower: Option<usize>,
        far: &dyn Fn(Vec2) -> bool,
        scene: Option<&dyn Scene>,
        probe: Option<&SafeProbe>,
        rng: &mut Randoms,
    ) -> Request {
        self.request_with(search, from, to, m, follower, far, true, scene, probe, rng)
    }

    /// [`WalkGrid::request`], with the engine's smoothing or, off, the search's cells as they are (the survey's raw
    /// measure in doors.rs).
    fn request_with(
        &self,
        search: &mut Option<PathSearch>,
        from: Vec2,
        to: Vec2,
        m: Mover,
        follower: Option<usize>,
        far: &dyn Fn(Vec2) -> bool,
        smooth: bool,
        scene: Option<&dyn Scene>,
        probe: Option<&SafeProbe>,
        rng: &mut Randoms,
    ) -> Request {
        if search.as_ref().is_some_and(PathSearch::found) {
            return Request {
                answer: Answer::Found,
                moved_start: None,
            };
        }
        let mut moved_start = None;
        if !search.as_ref().is_some_and(PathSearch::under_way) {
            // The mover's own radius when the caller has no probe (no other creature's controller in the ray): IsLocationSafe's
            // s is the controller's +4 (0x0073DEA1), the stamp radius (0x00A62730).
            // The ends are settled where no search is under way (0x0073EB91); FanSearch is called at 0x0073ECF5.
            let own = crate::world::placement::SafeProbe {
                half: m.stamp_radius(), // the controller's +4 (0x0073DEA1: [[+0x10]+4])
                ..Default::default()
            };
            let ends = self.request_ends(from, to, m, rng, scene, probe.unwrap_or(&own)); // 0x0073ECF5 FanSearch
            let (start, goal, moved) = ends;
            moved_start = moved;
            *search = Some(PathSearch::new(self, start, goal, m, smooth));
        }
        let Some(s) = search.as_mut() else {
            return Request {
                answer: Answer::NoPath,
                moved_start,
            };
        };
        let (start, goal) = (s.start, s.goal);
        let on_ground = |p: Vec2| p.extend(self.ground(p));
        let straight = || Answer::Path {
            points: vec![on_ground(start), on_ground(goal)],
            done: true,
        };
        let answer = if start.distance(goal) < 0.01 {
            // Already there: a path of one point.
            Answer::Path {
                points: vec![on_ground(start)],
                done: true,
            }
        } else if self.direct(start, goal, m) {
            straight()
        } else {
            match s.driver.step(self, m, follower, far(goal)) {
                Slice::Searching => Answer::Searching,
                Slice::Partial => Answer::Path {
                    points: s.driver.smoother.points.clone(),
                    done: false,
                },
                // The barred position RunLeg notes (0x00A4D708): the cell at `CellPosition`, no trace.
                Slice::Barred((r, c)) => Answer::Barred(self.cell_position(r, c).xy()),
                // A goal the search could not reach ends the path at the nearest cell it could, given up: the 1 all the same.
                Slice::Done { .. } => Answer::Path {
                    points: s.driver.smoother.points.clone(),
                    done: true,
                },
                // The driver's own straight walk of the ends, the mover judged by its stamp radius.
                Slice::Straight => straight(),
                // The last fallback: a straight line the physics walk test passes.
                Slice::NoPath => {
                    if self.walk_line(start, goal, m, scene) {
                        straight()
                    } else {
                        Answer::NoPath
                    }
                }
            }
        };
        if matches!(answer, Answer::Path { done: true, .. }) {
            s.found = true;
        }
        Request { answer, moved_start }
    }

    /// A path from one point of the level to another, each point on the ground; None where nothing
    /// joins them. RequestPath's order (0x0073EA80), for a mover of the default size, `scene` the level's collision for
    /// the last fallback: see [`WalkGrid::find_route_on`].
    pub fn find_path(&self, from: Vec2, to: Vec2, scene: Option<&dyn Scene>, rng: &mut Randoms) -> Option<Vec<Vec3>> {
        // A path barred by a door (answer 6) is no path here: the click's walk goes nowhere.
        self.find_route_on(from, to, Mover::default(), scene, rng)
            .filter(|r| r.barred.is_none())
            .map(|r| r.points)
    }

    /// RequestPath's calls (CCObject::RequestPath 0x0073EA80, [`WalkGrid::request`]) made one after another until the
    /// search answers other than 4 or a path not done, for a walk with no creature's search to keep and no walker
    /// following it (a click's path in a level shown without scripts, the survey in doors.rs): the path as the 1 gives it
    /// ([`Route`]); none for a 5 or 8; the 6's barred cell. No stamp is lifted here, and no creature moved: a creature's
    /// search is [`WalkGrid::request`]'s.
    ///
    /// `scene` is the level's collision, which the last fallback's physics line is cast through; none, the line is
    /// clear, as the engine's is with no physics world (0x006851D0 answers 1 when area +0x62C is null).
    pub fn find_route_on(
        &self,
        from: Vec2,
        to: Vec2,
        m: Mover,
        scene: Option<&dyn Scene>,
        rng: &mut Randoms,
    ) -> Option<Route> {
        self.find_route_with(from, to, m, true, scene, rng)
    }

    /// [`WalkGrid::find_route_on`] with no level collision, and each call's answer kept (for tests, the grid's own and the
    /// host's).
    pub fn find_route(&self, from: Vec2, to: Vec2, m: Mover) -> Option<Traced> {
        let (mut search, mut rng) = (None, Randoms::default());
        let (mut moved_start, mut first) = (None, None);
        let mut trace: Vec<(usize, Vec<Vec3>)> = Vec::new();
        for call in 1.. {
            let request = self.request_with(&mut search, from, to, m, None, &|_| false, true, None, None, &mut rng);
            moved_start = moved_start.or(request.moved_start);
            match request.answer {
                Answer::Searching => {}
                Answer::Path { points, done } => {
                    let first = *first.get_or_insert(call);
                    if trace.last().is_none_or(|(_, last)| *last != points) {
                        trace.push((call, points.clone()));
                    }
                    if done {
                        return Some(Traced {
                            points,
                            moved_start,
                            barred: None,
                            call: first,
                            trace,
                        });
                    }
                }
                Answer::Barred(at) => {
                    return Some(Traced {
                        points: Vec::new(),
                        moved_start,
                        barred: Some(at),
                        call,
                        trace: Vec::new(),
                    });
                }
                Answer::NoPath | Answer::Found => return None,
            }
        }
        None
    }

    /// [`WalkGrid::find_route_on`], with the engine's smoothing of the points ([`crate::ai::movement::walksmooth`], 0x00A4C790) or, off,
    /// the search's cells as they are (the survey's raw measure in doors.rs).
    pub fn find_route_with(
        &self,
        from: Vec2,
        to: Vec2,
        m: Mover,
        smooth: bool,
        scene: Option<&dyn Scene>,
        rng: &mut Randoms,
    ) -> Option<Route> {
        let mut search = None;
        loop {
            match self
                .request_with(&mut search, from, to, m, None, &|_| false, smooth, scene, None, rng)
                .answer
            {
                Answer::Searching | Answer::Path { done: false, .. } => {}
                Answer::Path { points, done: true } => return Some(Route { points, barred: None }),
                Answer::Barred(at) => {
                    return Some(Route {
                        points: Vec::new(),
                        barred: Some(at),
                    });
                }
                Answer::NoPath | Answer::Found => return None,
            }
        }
    }
}

/// A creature's path search between RequestPath's calls (`CCObject::RequestPath` 0x0073EA80, once an update from the move
/// update 0x007A9130): the path object's (`[creature+0xA40]`, a `MovementPath`) ends, kept while a search is under way
/// (0x0073D6E0), its found byte (+0x9D) and its driver's state ([`WalkGrid::request`]). It lives with the walker whose path
/// it makes, and goes with the walker's path when that is cleared (`MovementPath::Clear` 0x00A62F30, which every stop and
/// a fresh search's free reach).
#[derive(Clone, Debug)]
pub struct PathSearch {
    /// MovementPath +0x60 and +0x30: the ends settled by the call that found no search under way.
    start: Vec2,
    goal: Vec2,
    /// +0x9D: the answer 1 was given (`SetFound` 0x00A62810); every later call answers 1 at once (0x0073EAFD).
    found: bool,
    driver: Driver,
}

impl PathSearch {
    fn new(grid: &WalkGrid, start: Vec2, goal: Vec2, m: Mover, smooth: bool) -> Self {
        Self {
            start,
            goal,
            found: false,
            driver: Driver::new(grid.cell_of(start), grid.cell_of(goal), Some((start, goal)), m, smooth),
        }
    }

    /// `MovementPath::HasPathSearch` (0x0073D6E0): the driver's active byte set or its super route made; the ends are then
    /// kept.
    fn under_way(&self) -> bool {
        self.driver.active || !self.driver.supers.is_empty()
    }

    /// Whether the search has answered 1: every later call answers 1 and changes nothing.
    pub fn found(&self) -> bool {
        self.found
    }
}

/// What a RequestPath call answers ([`WalkGrid::request`]), and what the move update does with it (0x007A9130).
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    /// 4: still searching. The move update returns 0 with nothing walked or counted, and asks again on the next update.
    Searching,
    /// 1 (`done`) or 2, 3 and 7: the path as this call leaves it, the start first (one point: already there). The move
    /// update walks it; while it is not done the search is asked again each update and the path grows.
    Path { points: Vec<Vec3>, done: bool },
    /// 1 at the head (0x0073EAFD): found by an earlier call; the path given then stands.
    Found,
    /// 5 or 8: no path.
    NoPath,
    /// 6: a shut door's cell (its middle) ends a leg; no path.
    Barred(Vec2),
}

/// A RequestPath call's answer, and where the creature is to be put before it walks: a start that was not free moved by
/// NearestFree (SetPosition 0x00695540, on the call that settles the ends).
#[derive(Clone, Debug)]
pub struct Request {
    pub answer: Answer,
    pub moved_start: Option<Vec2>,
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::ai::pathfinding::pathfinder::Coarse;
    use crate::ai::pathfinding::tests_support::BLOCKED_KIND;
    use crate::ai::pathfinding::tests_support::MIDDLE;
    use crate::ai::pathfinding::tests_support::OPEN_SIDE;
    use crate::ai::pathfinding::tests_support::block_at;
    use crate::ai::pathfinding::tests_support::fan_search;
    use crate::ai::pathfinding::tests_support::grid;
    use crate::ai::pathfinding::tests_support::make;
    use crate::ai::pathfinding::tests_support::request_once;
    use crate::ai::pathfinding::tests_support::row_of_blocks;
    use crate::ai::pathfinding::tests_support::strip;
    use std::sync::Arc;

    /// Fixture: the column of a walk's start.
    const WEST: i32 = 5;
    /// Fixture: the column of a walk's goal.
    const EAST: i32 = 30;

    /// RequestPath (0x0073EA80) repairs an end only on a call with no search answered or under way and an end not free
    /// (0x0073EC5D, 0x0073ECD9): the probe for the repairs' rays is needed then alone.
    #[test]
    fn request_path_0x0073ea80_needs_the_repair_rays_only_for_a_call_that_repairs_an_end() {
        let mut g = make(vec![0u8; (OPEN_SIDE * OPEN_SIDE) as usize], OPEN_SIDE);
        let m = Mover::default();
        let (a, b) = (g.centre(MIDDLE, WEST).xy(), g.centre(MIDDLE, EAST).xy());
        assert!(!g.ends_need_rays(&None, a, b, m), "both free");
        g.set_kind(MIDDLE, EAST, BLOCKED_KIND);
        assert!(g.ends_need_rays(&None, a, b, m), "the goal is blocked");
    }

    #[test]
    fn a_blocked_goal_takes_the_nearest_free_ground_back_toward_the_start() {
        let g = grid();
        let m = Mover::default();
        let blocked = g.centre(2, 2).xy();
        let start = g.centre(8, 2).xy();
        let route = g
            .find_route(start, blocked, m)
            .expect("a route to the blocked goal's neighbour");
        let end = route.points.last().unwrap().xy();
        assert!(g.is_free(end, m.stamp_radius()));
        assert!(end.distance(blocked) <= GOAL_REACH);
        assert!(end.y > blocked.y, "back toward the start (larger y)");
        assert!(route.moved_start.is_none());
        // Nothing free within 2 m: the goal is kept as it is (and, a kind 8 cell, nothing reaches it: each leg's path ends
        // at the nearest cell that can be reached, the corner (2, 2) of the open patch toward it). RunLeg (0x00A4D1F0)
        // adds no point for a leg's end short of the goal, and AppendCellPath (0x00A4C630) never appends the end cell, so
        // the first leg adds the exact start alone and the second, from the start again, the start's cell: the path ends
        // there, one cell before the corner.
        let mut walled = make(vec![8u8; 6400], 80);
        for r in 0..3 {
            for c in 0..3 {
                walled.set_kind(r, c, 1);
            }
        }
        let goal = walled.centre(40, 40).xy();
        assert_eq!(walled.nearest_free(goal, Vec2::X, GOAL_REACH, m), None);
        let route = walled
            .find_route(walled.centre(1, 1).xy(), goal, m)
            .expect("as near as it goes");
        assert_eq!(walled.cell_of(route.points.last().unwrap().xy()), (1, 1));
    }

    #[test]
    fn a_blocked_start_is_moved_only_by_a_nearest_free_hit() {
        let g = grid();
        let m = Mover::default();
        let open = g.centre(8, 1).xy();
        let blocked = g.centre(2, 2).xy();
        // A fan search's hit changes the path's start and does not move the creature.
        let route = g.find_route(blocked, open, m).expect("a route from the blocked cell");
        assert!(fan_search(&g, blocked, open - blocked, START_REACH, m, &mut Randoms::default()).is_some());
        assert!(route.moved_start.is_none());
        assert!(g.is_free(route.points[0].xy(), m.stamp_radius()));
        // NearestFree itself finds free ground toward the goal, which a caller moves a creature to.
        let near = g
            .nearest_free(blocked, open - blocked, START_REACH, m)
            .expect("ground within 5 m");
        assert!(g.is_free(near, m.stamp_radius()) && near.distance(blocked) <= START_REACH);
        // A free start is never moved.
        assert!(
            g.find_route(open, g.centre(8, 8).xy(), m)
                .is_some_and(|r| r.moved_start.is_none())
        );
        // Neither search finding anything (a field of 9s but for the start's own pocket), the start
        // stays and the search from it finds no way: no route, and nothing moved.
        let mut lost = make(vec![9u8; 1600], 40);
        lost.set_kind(20, 20, 1);
        let at = lost.centre(20, 20).xy();
        assert_eq!(
            fan_search(&lost, at, Vec2::X, START_REACH, m, &mut Randoms::default()),
            None
        );
        // The search finds nothing from a cell of 9: each leg's path is the start's cell alone, which is not empty, so
        // RunLeg (0x00A4D1F0) counts two failures and gives up. The first leg adds the exact start (0x00A4D764);
        // AppendCellPath has no cell to add on either leg, and an end short of the goal adds no point: a path of one point.
        assert!(lost.search(lost.cell_of(at), (20, 30), m).is_none());
        assert!(
            lost.find_route(at, lost.centre(20, 30).xy(), m)
                .is_some_and(|r| r.moved_start.is_none() && r.points.len() == 1 && r.points[0].xy() == at)
        );
    }

    #[test]
    fn a_stretch_whose_path_crosses_a_shut_doors_cell_is_the_answer_6_at_the_cell_nearest_its_end() {
        let mut g = row_of_blocks();
        // A door of two kind 7 cells in a wall of kind 8 across column 8, rows 2 and 3, in the second block: the path
        // from the first block's entrance to the third's crosses (2, 8) and (3, 8) or one of them; the barred cell is the
        // last on the walk, and the stretches' ends are open cells (the coarse nodes are not on the door).
        for r in 0..25 {
            g.set_kind(r, 8, 8);
        }
        g.set_kind(2, 8, 7);
        g.set_kind(3, 8, 7);
        let found = g.search_route((2, 1), (2, 23), Mover::default()).expect("a search");
        assert_eq!(found.barred, Some((2, 8)));
        let (a, b) = (g.centre(2, 1).xy(), g.centre(2, 23).xy());
        let route = g.find_route(a, b, Mover::default()).expect("an answer");
        assert!(route.points.is_empty());
        assert_eq!(route.barred.map(|p| g.cell_of(p)), Some((2, 8)));
        // The 6 comes from the leg that ends on the door (0x00A4D1F0), one leg a driver call: the first level's plan is
        // call 1 (one level, no super A*), the first leg, to the second block's entrance (2, 7) short of the door, call
        // 2, so the door's leg is call 3 at the earliest; until then RequestPath answers 4 (DAOLib dev/PATHFINDING.md
        // sections 8 and 10). It is the call the search counted.
        assert_eq!(route.call, found.calls);
        assert!(route.call >= 3, "{}", route.call);
        // The search reads the live grid at each call: the door opened before that call (its open patch, here the two
        // cells walkable again), the walk asked again goes through.
        let mut opened = g.clone();
        opened.set_kind(2, 8, 1);
        opened.set_kind(3, 8, 1);
        let through = opened.find_route(a, b, Mover::default()).expect("an answer");
        assert!(through.barred.is_none() && through.points.len() >= 2);
        // A found path is first walked on its first leg's call, not the search's last: with the wall's only gap far
        // below the line (no straight walk), the first level's plan answers 4 on call 1 (0x00A4D8E0, one level), the
        // first leg 3 on call 2 (0x00A4D1F0), which the move update walks (0x007A935F).
        let mut round = row_of_blocks();
        for r in 0..25 {
            round.set_kind(r, 8, 8);
        }
        round.set_kind(20, 8, 1);
        let detour = round.find_route(a, b, Mover::default()).expect("an answer");
        assert!(
            detour.barred.is_none() && detour.points.len() > 2,
            "{:?}",
            detour.points
        );
        assert_eq!(detour.call, 2);
        let whole = round.search_route((2, 1), (2, 23), Mover::default()).expect("a search");
        assert_eq!(whole.first_leg, 2);
        assert!(whole.calls > whole.first_leg, "{} {}", whole.calls, whole.first_leg);
        // No door, no 6.
        let open = row_of_blocks();
        assert!(
            open.search_route((2, 1), (2, 23), Mover::default())
                .expect("a search")
                .barred
                .is_none()
        );
    }

    #[test]
    fn the_second_level_is_searched_first_and_a_long_route_confines_the_first_to_its_corridor() {
        let (start, goal) = ((1, 1), (1, 8 * 8 - 3));
        let g = strip(8);
        // The super route: one node a second-level block, the upper entrances (the lower has no way across).
        let (a, b) = (
            g.super_node((0, 0)).unwrap(),
            g.super_node((block_at(&g, 15, 0), 0)).unwrap(),
        );
        let route = g
            .super_route(a, b, start, goal, Mover::default())
            .expect("a super route");
        assert_eq!(route.len(), 8);
        assert!(route.iter().all(|&(_, e)| e == 0));
        // Eight nodes are over five: the first level keeps to the upper chain though the lower costs it less.
        let Coarse::Route(cells) = g.coarse_route(start, goal) else {
            panic!("a route");
        };
        assert_eq!(cells.len(), 16);
        assert!(cells.iter().all(|c| c.0 < 4), "{cells:?}");
        let mut one = g.clone();
        Arc::make_mut(&mut one.levels).truncate(1);
        let Coarse::Route(free) = one.coarse_route(start, goal) else {
            panic!("a route");
        };
        assert!(free.iter().any(|c| c.0 >= 4), "{free:?}");
    }

    /// A long walk is answered in pieces: RequestPath answers 3 with the path object as each call left it (the move update
    /// walks it, 0x007A935F), so the walker has the first leg's committed cells alone on the first leg's call, and the
    /// later legs (0x00A4D1F0, one a call, 0x00A4E1B0) lengthen it until it reaches the goal (the vanilla wolf's 6-point,
    /// 8.3 m path that grew to 18 points over half a second, #429). `points_at` is the path a walker has after n calls.
    /// The traced vanilla walk of #429 (a brought wolf standing while its request answers 4 for several updates): a search
    /// that needs several RequestPath calls (0x0073EA80, one an update) answers 4 on each of its setup's calls (the second
    /// level's A*, then the first level's, 0x00A4D8E0) and gives the walker nothing to walk until its first leg's stretch,
    /// a part of the way only, which the later calls lengthen.
    #[test]
    fn a_search_that_needs_several_calls_answers_4_on_each_until_its_first_stretch() {
        let g = strip(8);
        let (a, b) = (g.centre(1, 1).xy(), g.centre(1, 8 * 8 - 3).xy());
        let mut search = None;
        let mut call = || {
            g.request(
                &mut search,
                a,
                b,
                Mover::default(),
                Some(0),
                &|_| false,
                None,
                None,
                &mut Randoms::default(),
            )
            .answer
        };
        let (first, second, third) = (call(), call(), call());
        assert_eq!(
            (first, second),
            (Answer::Searching, Answer::Searching),
            "the setup's two calls"
        );
        let Answer::Path { points, done: false } = third else {
            panic!("the first leg's stretch: {third:?}");
        };
        assert!(
            points.len() >= 2 && points.last().unwrap().xy().distance(b) > 4.0,
            "{points:?}"
        );
        assert!(
            matches!(call(), Answer::Path { done: false, .. }),
            "the later calls go on with it"
        );
    }

    /// `IsSmoothingDone` (0x00A4C4A0) answers false for a path not yet done (the search's byte +1 clear, 0x00A4C4A6 JZ
    /// 0x00A4C50A) before it reads the far-goal byte: a long walk with the byte set every call still answers its first
    /// stretches as not done.
    #[test]
    fn a_path_not_yet_done_is_not_settled_by_the_far_goal_byte() {
        let g = strip(8);
        let (a, b) = (g.centre(1, 1).xy(), g.centre(1, 8 * 8 - 3).xy());
        let mut search = None;
        let mut call = || {
            g.request(
                &mut search,
                a,
                b,
                Mover::default(),
                Some(0),
                &|_| true,
                None,
                None,
                &mut Randoms::default(),
            )
            .answer
        };
        let (first, second, third) = (call(), call(), call());
        assert_eq!((first, second), (Answer::Searching, Answer::Searching));
        assert!(
            matches!(third, Answer::Path { done: false, .. }),
            "the first leg's stretch is not done: {third:?}"
        );
        let fourth = call();
        assert!(
            matches!(fourth, Answer::Path { done: false, .. }),
            "nor the next: {fourth:?}"
        );
    }

    /// `MovementPath::Step` (0x00A62640) stores the far-goal byte afresh before each driver call (0x00A6265D-0x00A62666):
    /// a done path its walker has not walked is not settled while the byte is clear, and the first call that finds it set
    /// answers the path done.
    #[test]
    fn movement_path_step_takes_the_far_goal_byte_afresh_on_each_call() {
        let g = strip(8);
        let (a, b) = (g.centre(1, 1).xy(), g.centre(1, 8 * 8 - 3).xy());
        let far = std::cell::Cell::new(false);
        let mut search = None;
        let mut rng = Randoms::default();
        let mut call = || {
            g.request(
                &mut search,
                a,
                b,
                Mover::default(),
                Some(0),
                &|_| far.get(),
                None,
                None,
                &mut rng,
            )
            .answer
        };
        // The walker stays at its start: with the byte clear the path is never settled, however long the search runs.
        for n in 0..300 {
            let answer = call();
            assert!(
                matches!(answer, Answer::Searching | Answer::Path { done: false, .. }),
                "call {n} with the byte clear: {answer:?}"
            );
        }
        far.set(true);
        let answer = call();
        assert!(
            matches!(answer, Answer::Path { done: true, .. }),
            "the byte set on this call settles it: {answer:?}"
        );
    }

    /// `MovementPath::Step` (0x00A62640) answers World::Step's answer as it is (0x00A626D7 to RET): the setup's 4s are
    /// RequestPath's 4s, and a slice's path is the search's points as the slice left them.
    #[test]
    fn movement_path_step_answers_the_drivers_slice_unchanged() {
        let g = strip(8);
        let (a, b) = (g.centre(1, 1).xy(), g.centre(1, 8 * 8 - 3).xy());
        let mut search = None;
        let mut rng = Randoms::default();
        let mut answers = Vec::new();
        for _ in 0..3 {
            let answer = g
                .request(
                    &mut search,
                    a,
                    b,
                    Mover::default(),
                    Some(0),
                    &|_| false,
                    None,
                    None,
                    &mut rng,
                )
                .answer;
            answers.push(answer);
        }
        assert_eq!((&answers[0], &answers[1]), (&Answer::Searching, &Answer::Searching));
        let Answer::Path { points, done: false } = &answers[2] else {
            panic!("the first leg's slice: {:?}", answers[2]);
        };
        let kept = &search.as_ref().expect("the search").driver.smoother.points;
        assert_eq!(points, kept, "the slice's points, as the search keeps them");
    }

    /// Fixture: the strip's long walk (start (1, 1), goal (1, 61)), a search after `calls` RequestPath calls, and the
    /// strip with its goal cell blocked, where a call that finds no search under way would repair the goal.
    fn strip_search(calls: usize) -> (WalkGrid, Vec2, Vec2, Option<PathSearch>) {
        let g = strip(8);
        let (a, b) = (g.centre(1, 1).xy(), g.centre(1, 8 * 8 - 3).xy());
        let mut search = None;
        let mut rng = Randoms::default();
        for _ in 0..calls {
            g.request(
                &mut search,
                a,
                b,
                Mover::default(),
                Some(0),
                &|_| false,
                None,
                None,
                &mut rng,
            );
        }
        let mut blocked = g.clone();
        blocked.set_kind(1, 8 * 8 - 3, BLOCKED_KIND);
        (blocked, a, b, search)
    }

    /// `MovementPath::HasPathSearch` (0x0073D6E0): with no path record (+0x14 null, 0x0073D6E6) no search is under way,
    /// so RequestPath settles the ends afresh: a blocked goal is repaired.
    #[test]
    fn has_path_search_0x0073d6e0_no_record_is_no_search_under_way() {
        let (blocked, a, b, search) = strip_search(0);
        assert!(search.is_none());
        assert!(blocked.ends_need_rays(&search, a, b, Mover::default()));
    }

    /// `MovementPath::HasPathSearch` (0x0073D6E0): the setup's active byte set (0x0073D6EB) is a search under way whatever
    /// the super route holds: the ends are kept, a blocked goal not repaired.
    #[test]
    fn has_path_search_0x0073d6e0_the_active_byte_alone_is_a_search_under_way() {
        let (blocked, a, b, mut search) = strip_search(2);
        let s = search.as_mut().expect("the search");
        assert!(
            s.driver.active && !s.found(),
            "the first level's plan sets the active byte"
        );
        s.driver.supers.clear();
        assert!(!blocked.ends_need_rays(&search, a, b, Mover::default()));
    }

    /// `MovementPath::HasPathSearch` (0x0073D6E0): the active byte clear, a super route of any item (0x0073D6FC) is a
    /// search under way: after the second level's A* alone, the ends are kept.
    #[test]
    fn has_path_search_0x0073d6e0_a_super_route_alone_is_a_search_under_way() {
        let (blocked, a, b, search) = strip_search(1);
        let s = search.as_ref().expect("the search");
        assert!(
            !s.driver.active && !s.driver.supers.is_empty(),
            "the second level's route alone"
        );
        assert!(!blocked.ends_need_rays(&search, a, b, Mover::default()));
    }

    /// `MovementPath::HasPathSearch` (0x0073D6E0): the active byte clear and the super route empty (0x0073D6F2,
    /// 0x0073D6FC) is no search under way, a record or not: the ends are settled afresh.
    #[test]
    fn has_path_search_0x0073d6e0_no_active_byte_and_no_super_route_is_no_search_under_way() {
        let (blocked, a, b, mut search) = strip_search(1);
        let s = search.as_mut().expect("the search");
        assert!(!s.driver.active);
        s.driver.supers.clear();
        assert!(blocked.ends_need_rays(&search, a, b, Mover::default()));
    }

    /// RequestPath (0x0073EA80) keeps the ends of a search under way (0x0073D6E0 answering 1 skips the settling at
    /// 0x0073EB91): a later call from elsewhere, toward elsewhere, walks the first call's ends.
    #[test]
    fn request_path_0x0073ea80_keeps_the_ends_of_a_search_under_way() {
        let (_, _, _, mut search) = strip_search(1);
        let first = search.as_ref().map(|s| (s.start, s.goal)).expect("the search");
        let g = strip(8);
        let (c, d) = (g.centre(2, 3).xy(), g.centre(2, 8 * 8 - 5).xy());
        g.request(
            &mut search,
            c,
            d,
            Mover::default(),
            Some(0),
            &|_| false,
            None,
            None,
            &mut Randoms::default(),
        );
        let s = search.as_ref().expect("the search");
        assert_ne!(first, (c, d));
        assert_eq!((s.start, s.goal), first);
    }

    /// RequestPath (0x0073EA80): a path whose found byte is set (+0x9D, 0x0073EAFD) answers 1 at once, whatever ends the
    /// call gives: nothing settled, the search's ends as they were, no creature moved.
    #[test]
    fn request_path_0x0073ea80_answers_1_at_once_once_found() {
        let g = make(vec![0u8; 400], 20);
        let (a, b) = (g.centre(10, 2).xy(), g.centre(10, 17).xy());
        let mut search = None;
        let first = request_once(&g, &mut search, a, b, None);
        assert!(
            matches!(first.answer, Answer::Path { done: true, .. }),
            "{:?}",
            first.answer
        );
        assert!(search.as_ref().is_some_and(PathSearch::found));
        let again = request_once(&g, &mut search, g.centre(3, 3).xy(), g.centre(15, 15).xy(), None);
        assert_eq!(again.answer, Answer::Found);
        assert_eq!(again.moved_start, None);
        let s = search.as_ref().expect("the search");
        assert_eq!((s.start, s.goal), (a, b));
    }

    /// RequestPath (0x0073EA80) with no search under way takes a free start and a free goal as given (both IsFree passing,
    /// 0x0073EC5D and 0x0073ECD9): they are the path's start and goal (SetStart 0x0073ED4A, SetGoal 0x0073ED5C), no
    /// creature moved.
    #[test]
    fn request_path_0x0073ea80_takes_free_ends_as_given() {
        let mut g = make(vec![0u8; 400], 20);
        // A wall across the way, so the search is under way after the call rather than found.
        for r in 0..19 {
            g.set_kind(r, 10, BLOCKED_KIND);
        }
        let (a, b) = (g.centre(10, 2).xy(), g.centre(10, 17).xy());
        let mut search = None;
        let request = request_once(&g, &mut search, a, b, None);
        assert_eq!(request.moved_start, None);
        let s = search.as_ref().expect("the search");
        assert_eq!((s.start, s.goal), (a, b));
    }

    /// RequestPath (0x0073EA80): a start that is not free, which FanSearch cannot place within 5 m (0x0073ECF5 failing), is
    /// placed by NearestFree within the same reach (0x0073ED20), whose rows reach sideways a metre a point; the creature is
    /// put there (SetPosition 0x0073ED32) and the path starts there.
    #[test]
    fn request_path_0x0073ea80_moves_the_creature_to_nearest_frees_start() {
        let mut g = make(vec![9u8; 6400], 80);
        let start = g.centre(40, 20).xy();
        let goal = g.centre(40, 40).xy();
        // The one free patch near the start: 1.5 m along the way and 6 m across it, beyond the fan's 5 m.
        let pocket = start + Vec2::new(1.5, 6.0);
        assert!(pocket.distance(start) > START_REACH);
        for centre in [g.cell_of(pocket), g.cell_of(goal)] {
            for r in centre.0 - 1..=centre.0 + 1 {
                for c in centre.1 - 1..=centre.1 + 1 {
                    g.set_kind(r, c, 0);
                }
            }
        }
        let mut search = None;
        let request = request_once(&g, &mut search, start, goal, None);
        let moved = request.moved_start.expect("the creature is moved");
        assert_eq!(g.cell_of(moved), g.cell_of(pocket));
        assert_eq!(
            search.as_ref().map(|s| s.start),
            Some(moved),
            "the path starts where the creature is put"
        );
    }

    /// RequestPath (0x0073EA80): a straight walk of the ends that passes (Direct 0x00A626F0, 0x0073ED99) clears the path and
    /// makes it the two points start and goal (0x0073ED9B-0x0073EDDB), the answer 1.
    #[test]
    fn request_path_0x0073ea80_a_straight_walk_is_the_two_ends() {
        let g = make(vec![0u8; 400], 20);
        let (a, b) = (g.centre(10, 2).xy(), g.centre(4, 17).xy());
        let mut search = None;
        let Answer::Path { points, done: true } = request_once(&g, &mut search, a, b, None).answer else {
            panic!("the answer 1");
        };
        assert_eq!(points.iter().map(|p| p.xy()).collect::<Vec<_>>(), [a, b]);
    }

    /// RequestPath (0x0073EA80) sets the found byte only on the answer 1 (SetFound 0x0073EFA7): the setup's 4s and a
    /// slice's partial path leave it clear, and the next call searches on.
    #[test]
    fn request_path_0x0073ea80_only_the_answer_1_marks_the_search_found() {
        let g = strip(8);
        let (a, b) = (g.centre(1, 1).xy(), g.centre(1, 8 * 8 - 3).xy());
        let mut search = None;
        assert_eq!(request_once(&g, &mut search, a, b, None).answer, Answer::Searching);
        assert!(!search.as_ref().is_some_and(PathSearch::found));
        assert_eq!(request_once(&g, &mut search, a, b, None).answer, Answer::Searching);
        let partial = request_once(&g, &mut search, a, b, None).answer;
        assert!(matches!(partial, Answer::Path { done: false, .. }), "{partial:?}");
        assert!(!search.as_ref().is_some_and(PathSearch::found));
        assert_ne!(request_once(&g, &mut search, a, b, None).answer, Answer::Found);
    }

    /// A level whose physics walk line is clear or not, counting its casts; heights are the points' own.
    struct Lines {
        clear: bool,
        cast: std::cell::Cell<usize>,
    }

    impl Scene for Lines {
        fn ground_height(&self, at: Vec3) -> f32 {
            at.z
        }
        fn segment_clear_except_creatures(&self, _: Vec3, _: Vec3) -> bool {
            true
        }
        fn walk_line(&self, _: Vec3, _: Vec3, _: f32, _: f32) -> bool {
            self.cast.set(self.cast.get() + 1);
            self.clear
        }
        fn location_ray_clear(&self, _: &crate::world::placement::SafeProbe, _: Vec3) -> bool {
            true
        }
        fn sphere_clear(&self, _: Vec3, _: f32, _: u32) -> bool {
            true
        }
    }

    /// A call whose search answers 5 (its start far off the grid, which is free but has no cell: 0x00A4E1B0's setup), the
    /// goal on a grid all of `height` tenths of a metre and the start's ground at 0: the answer and the casts of the line.
    fn fallback(height: i16, clear: bool) -> (Answer, usize, Vec2, Vec2) {
        let mut g = make(vec![0u8; 100], 10);
        g.heights = Arc::new(vec![height; 100]);
        g.height_unit = 0.1;
        let (start, goal) = (Vec2::new(1000.0, 1000.0), g.centre(5, 5).xy());
        let scene = Lines {
            clear,
            cast: std::cell::Cell::new(0),
        };
        let answer = request_once(&g, &mut None, start, goal, Some(&scene)).answer;
        (answer, scene.cast.get(), start, goal)
    }

    /// RequestPath (0x0073EA80): a 5 or 8 with the ends' heights within 0.5 m, at most (0x0073EEA2, `TEST AH,0x41; JP`),
    /// casts the physics line (0x00685920): clear, the path is the two ends and the answer 1 (0x0073EF0E-0x0073EF57);
    /// blocked, 5.
    #[test]
    fn request_path_0x0073ea80_a_5_within_half_a_metre_of_height_takes_the_physics_line() {
        let (answer, cast, start, goal) = fallback(5, true);
        assert_eq!(cast, 1);
        let Answer::Path { points, done: true } = answer else {
            panic!("the answer 1: {answer:?}");
        };
        assert_eq!(points.iter().map(|p| p.xy()).collect::<Vec<_>>(), [start, goal]);
        let (answer, cast, ..) = fallback(5, false);
        assert_eq!((answer, cast), (Answer::NoPath, 1));
    }

    /// RequestPath (0x0073EA80): a 5 or 8 with the ends' heights more than 0.5 m apart is the answer as it is, no physics
    /// line cast (0x0073EEAD jumps to the stamps' putting back).
    #[test]
    fn request_path_0x0073ea80_a_5_with_the_ends_over_half_a_metre_apart_casts_no_line() {
        let (answer, cast, ..) = fallback(6, true);
        assert_eq!((answer, cast), (Answer::NoPath, 0));
    }

    #[test]
    fn a_long_route_answers_with_a_partial_path_first_and_the_later_calls_lengthen_it_to_the_goal() {
        let (start, goal) = ((1, 1), (1, 8 * 8 - 3));
        let g = strip(8);
        let (a, b) = (g.centre(start.0, start.1).xy(), g.centre(goal.0, goal.1).xy());
        let route = g.find_route(a, b, Mover::default()).expect("a route");
        assert!(
            route.trace.len() > 1,
            "{:?}",
            route.trace.iter().map(|t| t.0).collect::<Vec<_>>()
        );
        // The first answer, on the first leg's call, is a stretch of the way only.
        let first = route.points_at(route.call);
        assert!(first.len() >= 2 && first.len() < route.points.len());
        assert!(first.last().unwrap().xy().distance(b) > 4.0, "{first:?}");
        // Before that call there is no path made yet; at the search's end the path is the whole.
        assert!(route.trace[0].0 == route.call);
        let last_call = route.trace.last().unwrap().0;
        assert_eq!(route.points_at(last_call), &route.points[..]);
        assert!(route.points.last().unwrap().xy().distance(b) < 0.6);
        // It only lengthens toward the goal: each later path ends no farther from the goal than the first did.
        let from_goal = |p: &[Vec3]| p.last().unwrap().xy().distance(b);
        let mut ends: Vec<f32> = route.trace.iter().map(|(_, p)| from_goal(p)).collect();
        ends.dedup();
        assert!(ends.first() > ends.last());
    }
    /// `Pathfinder::Step` (0x00A4E1B0) walks the ends straight at a call with the search inactive (0x00A4E21A), the mover
    /// judged wide by its stamp radius (`StepPath` 0x00A467A0 stores the follower's radius): a mover whose personal space is
    /// over the cell and its stamp radius under it fails RequestPath's own straight walk between walls on both sides, and
    /// the driver's answers the two ends on the same call.
    #[test]
    fn a_mover_wide_only_by_its_personal_space_walks_straight_by_the_drivers_own_test() {
        let mut g = make(vec![0u8; 100], 10);
        for c in 3..=6 {
            g.set_kind(4, c, 8);
            g.set_kind(6, c, 8);
        }
        let (from, to) = (g.centre(5, 1).xy(), g.centre(5, 8).xy());
        let between = Mover {
            size: 1.2 * g.cell,
            ..Mover::default()
        };
        assert!(!g.direct(from, to, between), "RequestPath's own straight walk: wide");
        let mut search = None;
        let request = g.request(
            &mut search,
            from,
            to,
            between,
            Some(0),
            &|_| false,
            None,
            None,
            &mut Randoms::default(),
        );
        match request.answer {
            Answer::Path { points, done: true } => {
                assert_eq!(points.len(), 2);
                assert_eq!((points[0].xy(), points[1].xy()), (from, to));
            }
            other => panic!("the driver's straight walk answers the two ends: {other:?}"),
        }
    }
}
