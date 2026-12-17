//! `CCObject::RequestPath`: a walk's ends, its calls and the path they answer.

use crate::grid::WalkGrid;
use crate::path_search::Mover;
use crate::pathfinder::Driver;
use crate::pathfinder::Slice;
use crate::placement::Scene;
use crate::placement::{Probe, SafeSearch};
use paragon_math::math::Vec2;
use paragon_math::math::Vec3;
use paragon_math::random::Randoms;

/// How far a goal that is not free is looked for free ground, back toward the start, in metres
/// (RequestPath 0x0073EA80, the constant at 0x00AE1998).
pub const GOAL_REACH: f32 = 2.0;

/// How far a start that is not free is looked for free ground, toward the goal, in metres
/// (RequestPath, the constant at 0x00AE7308).
pub const START_REACH: f32 = 5.0;

/// A path as RequestPath's calls end with it, for a walk no creature makes ([`WalkGrid::find_route_with`]): the points,
/// the call each answer came on and where the creature was moved.
#[derive(Clone, Debug)]
pub struct Route {
    /// The points, the first the start the search used, the last the goal it used.
    pub points: Vec<Vec3>,
    /// Where the creature is to be put (SetPosition 0x00695540) before it walks: only a NearestFree
    /// hit for a start that was not free moves it; a fan search's hit changes the path's start alone.
    pub moved_start: Option<Vec2>,
    /// The engine's answer 6 (`PATH_ACTION_REQUIRED`): the middle of the last cell of the first shut door
    /// crossed by this leg (kind 7). `points` is then
    /// empty, as the engine's path is cleared. The creature's PathBlocker (0x006A7E10) names the placeable over it
    /// (`crate::ai::move_update::path_blocker`), the object the scripts are then told to use.
    pub barred: Option<Vec2>,
    /// The RequestPath call on which the path was first walked (the first answer neither 4 nor 5: the straight walk's
    /// or the setup's 7 on call 1, else the first leg's 3 after the setup's 4s, 0x00A4D8E0), or the 6's.
    pub call: usize,
    /// The path as it stood after each call that changed it, the call first; the last is `points`.
    pub trace: Vec<(usize, Vec<Vec3>)>,
}

impl Route {
    /// The path the engine's path object holds after `calls` driver calls: the latest [`Route::trace`] entry made by
    /// then, else `points` (a path that came whole, or a search asked past its end).
    pub fn points_at(&self, calls: usize) -> &[Vec3] {
        self.trace
            .iter()
            .rev()
            .find(|(call, _)| *call <= calls)
            .map_or(&self.points[..], |(_, points)| &points[..])
    }
}

impl WalkGrid {
    /// The ends a RequestPath call settles when no search is under way (the goal's IsFree at 0x0073EC56 and NearestFree
    /// at 0x0073ECB3, the start's IsFree at 0x0073ECD2, FanSearch at 0x0073ECF5 and NearestFree at 0x0073ED20): a goal
    /// that is not free takes NearestFree within [`GOAL_REACH`] back toward the start (none found, it stays); a start
    /// that is not free takes the fan search within [`START_REACH`] toward the goal (the path's start alone changes),
    /// else NearestFree within the same (the creature is moved there: the third), else stays. The start, the goal and
    /// the creature's new place.
    ///
    /// Each candidate of those searches is IsLocationSafe's (`scene` and `probe`, [`WalkGrid::is_location_safe_in`]):
    /// free, and the one diagonal ray over the footprint clear of the level's shapes and the placeables' (a shut
    /// door's) and of the `probe`'s creatures; the fan search's candidate also needs the segment from the start to it
    /// clear ([`Scene::segment_clear_except_creatures`], FanSearch 0x0073DF70), so a start against a shut door is not
    /// given a spot across it. Without a scene only a probe carrying collision data can certify a spot.
    fn request_ends<P: Probe>(
        &self,
        from: Vec3,
        to: Vec3,
        m: Mover,
        rng: &mut Randoms,
        scene: Option<&dyn Scene<P>>,
        probe: &P,
    ) -> (Vec3, Vec3, Option<Vec3>, bool) {
        let (mut start, mut goal) = (from, to);
        // The way from the start to the goal, made a unit by `Vector3::Normalized` (0x00451A30 at 0x0073EC32): (1, 0)
        // where the two are one point.
        let dir = (goal.xy() - start.xy()).normalized();
        // NearestFree about an end (0x0073E7F0, [`WalkGrid::nearest_free`]) writes the end with its height (0x0073ECB3,
        // 0x0073ED20); RequestPath ignores what a search that found nothing wrote.
        let nearest = |p: Vec3, dir: Vec2, reach: f32| match self.nearest_free(scene, p, dir, reach, probe) {
            SafeSearch::Found(found) => Some(found),
            SafeSearch::Stopped(_) | SafeSearch::Nothing => None,
        };
        if !self.is_free(goal.xy(), m.stamp_radius()) {
            // The result of NearestFree is ignored by RequestPath when it finds nothing.
            if let Some(g) = nearest(goal, -dir, GOAL_REACH) {
                goal = g;
            }
        }
        let (mut moved_start, mut starts_away) = (None, false);
        if !self.is_free(start.xy(), m.stamp_radius()) {
            let from_start = start.xy();
            let line = |p: Vec2| {
                scene.is_none_or(|g| {
                    g.segment_clear_except_creatures(
                        from_start.extend(self.cell_height(from_start)), // CALL 0x0073E1C4
                        p.extend(self.cell_height(p)),                   // CALL 0x0073E2B1
                    )
                })
            };
            // FanSearch tests IsLocationSafe with the candidate at the start's own grid height (0x0073E022).
            let fan_safe = |p: Vec2| {
                self.is_location_safe_in(scene, p.extend(self.cell_height(from_start)), probe) // CALL 0x0073E022
            };
            if let Some(s) = self.fan_search_with(from_start, dir, START_REACH, m, rng, &fan_safe, &line) {
                // `path->startsAwayFromMover = true` (the path's byte +8, 0x0073ECFE): the creature is not moved, the
                // path starts at the spot the fan found, turned about the start in the plane, at the start's height.
                start = s.extend(start.z);
                starts_away = true;
            } else if let Some(s) = nearest(start, dir, START_REACH) {
                start = s;
                moved_start = Some(s);
            }
        }
        (start, goal, moved_start, starts_away)
    }

    /// Whether a RequestPath call settles an end with the rays ([`WalkGrid::request_ends`]): no search has answered or
    /// is under way, and the start or the goal is not free (0x0073EC5D, 0x0073ECD9). The caller builds the probe only
    /// then.
    pub fn ends_need_rays(&self, search: &Option<PathSearch>, from: Vec2, to: Vec2, m: Mover) -> bool {
        !search.as_ref().is_some_and(|s| s.found() || s.under_way())
            && !(self.is_free(to, m.stamp_radius()) && self.is_free(from, m.stamp_radius()))
    }

    /// One RequestPath call (CCObject::RequestPath 0x0073EA80) for a creature's walk, its search kept in `search`
    /// between calls ([`PathSearch`]); the mover's own stamp is lifted in place by the caller about the call
    /// (LiftObstacle 0x00A627D0 at 0x0073ED63, PlaceObstacle 0x006A3BC0 at 0x0073EF7B, whatever the answer):
    ///
    /// - a search that has answered 1 answers 1 at once and does nothing (0x0073EAFD);
    /// - a call that finds no search under way ([`PathSearch::under_way`], 0x0073D6E0) settles the ends
    ///   ([`WalkGrid::request_ends`]) and starts a search; one under way keeps its ends;
    /// - the straight walk of the ends ([`WalkGrid::direct`], 0x00A626F0) is tried on every call: passing, the answer
    ///   is 1 with the two points (0x00A62F30 clears the path first);
    /// - else one call of the driver (0x00A62640 -> 0x00A4E1B0), `follower` the walker's next waypoint along the path
    ///   the last call gave it ([`Driver::step`]), the far-goal byte taken first from `far` and the search's goal
    ///   (`MovementPath::Step` stores `IsGoalFarFromCameraFocus` 0x007C4B80 at P+0x8C): a slice of the search, each A*
    ///   in it held to the mover's budget ([`Mover::budget`]); its 1, 2, 3, 4, 6 and 7 are the answer
    ///   (0x0073EE52-0x0073EE82);
    /// - a 5 or 8 with the ends within 0.5 m of a height (0x0073EEA2, the float at 0x00B1B7B4) takes the physics line
    ///   ([`WalkGrid::walk_line`]): 1 if clear, the path cleared and made the two ends (0x0073EF0E-0x0073EF57), else 5.
    ///
    /// Ends however near each other are the direct walk's two points; a creature already in reach is the sub-actions'
    /// own answer 1 before they call the move update (sub-actions 4, 14 and 15: slot 33 or the band 0x007A3090).
    pub fn request<P: Probe>(
        &self,
        search: &mut Option<PathSearch>,
        from: Vec3,
        to: Vec3,
        m: Mover,
        follower: Option<usize>,
        far: &dyn Fn(Vec2) -> bool,
        scene: Option<&dyn Scene<P>>,
        probe: Option<&P>,
        rng: &mut Randoms,
    ) -> Request {
        self.request_with(search, from, to, m, follower, far, true, scene, probe, rng)
    }

    /// [`WalkGrid::request`], with the engine's smoothing or, off, the search's cells as they are (the survey's raw
    /// measure in doors.rs).
    fn request_with<P: Probe>(
        &self,
        search: &mut Option<PathSearch>,
        from: Vec3,
        to: Vec3,
        m: Mover,
        follower: Option<usize>,
        far: &dyn Fn(Vec2) -> bool,
        smooth: bool,
        scene: Option<&dyn Scene<P>>,
        probe: Option<&P>,
        rng: &mut Randoms,
    ) -> Request {
        if search.as_ref().is_some_and(PathSearch::found) {
            return Request {
                answer: Answer::Found,
                moved_start: None,
                stepped: false,
            };
        }
        let mut moved_start = None;
        if !search.as_ref().is_some_and(PathSearch::under_way) {
            // The mover's own radius when the caller has no probe (no other creature's controller in the ray):
            // IsLocationSafe's s is the controller's +4 (0x0073DEA1), the stamp radius (0x00A62730). The ends are
            // settled where no search is under way (0x0073EB91); FanSearch is called at 0x0073ECF5.
            let ends = match (scene, probe) {
                (_, Some(probe)) => self.request_ends(from, to, m, rng, scene, probe),
                (Some(_), None) => self.request_ends(from, to, m, rng, scene, &P::empty(m.stamp_radius())),
                (None, None) => self.request_ends(from, to, m, rng, None, &m.stamp_radius()),
            };
            let (start, goal, moved, starts_away) = ends;
            moved_start = moved;
            *search = Some(PathSearch {
                starts_away,
                ..PathSearch::new(self, start, goal, m, smooth)
            });
        }
        let Some(s) = search.as_mut() else {
            return Request {
                answer: Answer::NoPath,
                moved_start,
                stepped: false,
            };
        };
        let (start, goal) = (s.start, s.goal);
        // The path cleared and its two ends added as waypoints, each as settled, its height its own (0x0073ED99-0x0073EDDB,
        // `MovementPath::AddWaypoint` 0x00A62B90).
        let straight = || Answer::Path {
            points: vec![start, goal],
            done: true,
        };
        let mut stepped = false;
        let answer = if self.straight_walk(start, goal, m.size, m.class, false, false) {
            straight()
        } else {
            stepped = true;
            match s.driver.step(self, m, follower, far(goal.xy())) {
                Slice::Searching => Answer::Searching,
                Slice::Partial => Answer::Path {
                    points: s.driver.smoother.points.clone(),
                    done: false,
                },
                // The barred position RunLeg notes (0x00A4D708): the cell at `CellPosition`, no trace.
                Slice::Barred((r, c)) => Answer::Barred(self.cell_position(r, c).xy()),
                // A goal the search could not reach ends the path at the nearest cell it could, given up: the 1 all the
                // same.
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
        Request {
            answer,
            moved_start,
            stepped,
        }
    }

    /// A path from one point of the level to another, each point on the ground; None where nothing
    /// joins them. RequestPath's order (0x0073EA80), for a mover of the default size, `scene` the level's collision for
    /// the last fallback: see [`WalkGrid::find_route_with`].
    pub fn find_path<P: Probe>(
        &self,
        from: Vec2,
        to: Vec2,
        scene: Option<&dyn Scene<P>>,
        rng: &mut Randoms,
    ) -> Option<Vec<Vec3>> {
        // A path barred by a door (answer 6) is no path here: the click's walk goes nowhere.
        self.find_route_with(from, to, Mover::default(), true, scene, rng)
            .filter(|r| r.barred.is_none())
            .map(|r| r.points)
    }

    /// [`WalkGrid::find_route_with`] smoothed, with no level collision and a fresh random stream (the tests, the grid's
    /// own and the host's).
    pub fn find_route(&self, from: Vec2, to: Vec2, m: Mover) -> Option<Route> {
        self.find_route_with::<f32>(from, to, m, true, None, &mut Randoms::default())
    }

    /// RequestPath's calls (CCObject::RequestPath 0x0073EA80, [`WalkGrid::request`]) made one after another until the
    /// search answers other than 4 or a path not done, for a walk with no creature's search to keep and no walker
    /// following it (a click's path in a level shown without scripts, the survey in doors.rs): the path as the 1 gives
    /// it ([`Route`]); none for a 5 or 8; the 6's barred cell. No stamp is lifted here, and no creature moved: a
    /// creature's search is [`WalkGrid::request`]'s.
    ///
    /// `smooth` is the engine's smoothing of the points ([`crate::walksmooth`], 0x00A4C790); off, the
    /// search's cells as they are (the survey's raw measure in doors.rs). `scene` is the level's collision, which the
    /// last fallback's physics line is cast through; none, the line is clear, as the engine's is with no physics world
    /// (0x006851D0 answers 1 when area +0x62C is null).
    pub fn find_route_with<P: Probe>(
        &self,
        from: Vec2,
        to: Vec2,
        m: Mover,
        smooth: bool,
        scene: Option<&dyn Scene<P>>,
        rng: &mut Randoms,
    ) -> Option<Route> {
        let mut search = None;
        let (mut moved_start, mut first) = (None, None);
        let mut trace: Vec<(usize, Vec<Vec3>)> = Vec::new();
        for call in 1.. {
            let (from, to) = (from.extend(self.cell_height(from)), to.extend(self.cell_height(to)));
            let request = self.request_with(&mut search, from, to, m, None, &|_| false, smooth, scene, None, rng);
            moved_start = moved_start.or(request.moved_start.map(Vec3::xy));
            match request.answer {
                Answer::Searching => {}
                Answer::Path { points, done } => {
                    let first = *first.get_or_insert(call);
                    if trace.last().is_none_or(|(_, last)| *last != points) {
                        trace.push((call, points.clone()));
                    }
                    if done {
                        return Some(Route {
                            points,
                            moved_start,
                            barred: None,
                            call: first,
                            trace,
                        });
                    }
                }
                Answer::Barred(at) => {
                    return Some(Route {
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
}

/// A creature's path search between RequestPath's calls (`CCObject::RequestPath` 0x0073EA80, once an update from the
/// move update 0x007A9130): the path object's (`[creature+0xA40]`, a `MovementPath`) ends, kept while a search is under
/// way (0x0073D6E0), its found byte (+0x9D) and its driver's state ([`WalkGrid::request`]). It lives with the walker
/// whose path it makes, and goes with the walker's path when that is cleared (`MovementPath::Clear` 0x00A62F30, which
/// every stop and a fresh search's free reach).
#[derive(Clone, Debug)]
pub struct PathSearch {
    /// MovementPath +0x60 and +0x30: the ends settled by the call that found no search under way.
    pub(super) start: Vec3,
    pub(super) goal: Vec3,
    /// +0x9D: the answer 1 was given (`SetFound` 0x00A62810); every later call answers 1 at once (0x0073EAFD).
    found: bool,
    /// +8, `startsAwayFromMover`: the start was not free and `FanSearch` (0x0073DF70) found the path another start
    /// (`RequestPath` 0x0073EA80 sets it at 0x0073ECFE; `MovementPath::Reset` 0x00A62890 clears it, a new search here).
    /// The creature stands where it stood, so the follower walks to the path's first point before its second
    /// ([`PathSearch::first_waypoint`]).
    starts_away: bool,
    pub(super) driver: Driver,
}

impl PathSearch {
    fn new(grid: &WalkGrid, start: Vec3, goal: Vec3, m: Mover, smooth: bool) -> Self {
        Self {
            start,
            goal,
            found: false,
            starts_away: false,
            // The ends' cells as `Pathfinder::Setup` (0x00A4D8E0) takes them: `Grid::RowOfPoint` (0x00A49410) and
            // `ColumnOfPoint` (0x00A49440) of each, the grid's padding off and a point below its base read as its first
            // row or column.
            driver: Driver::new(
                grid.point_cell(start.xy()),
                grid.point_cell(goal.xy()),
                Some((start.xy(), goal.xy())),
                m,
                smooth,
            ),
        }
    }

    /// `MovementPath::HasPathSearch` (0x0073D6E0): the driver's active byte set or its super route made; the ends are
    /// then kept.
    pub fn under_way(&self) -> bool {
        self.driver.active || !self.driver.supers.is_empty()
    }

    /// The first-level plan is active (0x00A4DD2F), but RunLeg has yet to commit its first point.
    /// Planning the super route alone does not release a walker's held waypoint.
    pub fn awaiting_first_leg(&self) -> bool {
        self.driver.active && self.driver.smoother.points.is_empty()
    }

    /// The start stored by MovementPath::SetStart (0x00A62990) after repairing blocked endpoints.
    pub fn start(&self) -> Vec3 {
        self.start
    }

    /// The goal stored by MovementPath::SetGoal (0x00A629C0), including while only a first leg is available.
    pub fn goal(&self) -> Vec3 {
        self.goal
    }

    /// Whether the search has answered 1: every later call answers 1 and changes nothing.
    pub fn found(&self) -> bool {
        self.found
    }

    /// The cell the search starts from, for the tests.
    #[cfg(test)]
    pub(crate) fn start_cell(&self) -> (i32, i32) {
        self.driver.start_cell()
    }

    /// The path's byte +8 (`startsAwayFromMover`): its first point is a spot the fan search found, away from the
    /// creature.
    pub fn starts_away_from_mover(&self) -> bool {
        self.starts_away
    }

    /// The waypoint a follower of this search's path heads for first: `MovementController::AdvanceAlongPath`
    /// (0x00A63F40) skips the path's first point, the creature's own place, on its first call (`NextWaypoint() == 0`,
    /// 0x00A6404E) unless the path starts away from the mover (the byte +8 tested at 0x00A64048), whose first point it
    /// walks to.
    pub fn first_waypoint(search: Option<&Self>) -> usize {
        usize::from(!search.is_some_and(Self::starts_away_from_mover))
    }
}

/// What a RequestPath call answers ([`WalkGrid::request`]), and what the move update does with it (0x007A9130).
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    /// 4: still searching. The move update returns 0 with nothing walked or counted, and asks again on the next update.
    Searching,
    /// 1 (`done`) or 2, 3 and 7: the path as this call leaves it, the start first. The move
    /// update walks it; while it is not done the search is asked again each update and the path grows.
    Path { points: Vec<Vec3>, done: bool },
    /// 1 at the head (0x0073EAFD): found by an earlier call; the path given then stands.
    Found,
    /// 5 or 8: no path.
    NoPath,
    /// 6: a shut door's cell (its middle) ends a leg; no path.
    Barred(Vec2),
}

/// A RequestPath call's answer, where the creature is to be put before it walks (a start that was not free moved by
/// NearestFree: SetPosition 0x00695540, on the call that settles the ends), and whether the call stepped the search
/// (`MovementPath::Step`, its straight walk of the ends having failed), whose `Pathfinding::World::StepPath`
/// (0x00A467A0) leaves the mover's stamp radius as the pathfinder's size.
#[derive(Clone, Debug)]
pub struct Request {
    pub answer: Answer,
    pub moved_start: Option<Vec3>,
    pub stepped: bool,
}
