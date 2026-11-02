//! An approach: the walk a command makes to where it is done from. An attack (sub-actions 4 and 15, `Commands::AttackStep`
//! 0x00742FD0) and the use of an ability (sub-actions 4, 14 and 15, 0x00743F50) run the same move update
//! (`CSSubActionHandler::MoveUpdate` 0x007A9130; DAOLib dev/TURN_BASED.md, "What ends an approach otherwise"), so they share
//! this one state and step: the command's timeout, the goal it walks to, a ranged approach's band, a path search under way and
//! the standing counter. What differs is theirs: where the approach is made to (a ring place, a reach, a band), the flag 1 it
//! runs by, and what the walk plays.

use super::attack::{TIMEOUT, fighting, goal_moved};
use super::performer::runs;
use super::route::{PathAnswer, request_path};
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
    /// A ranged approach's band (sub-action 15, DAOLib dev/TURN_BASED.md:194): the target's place stored at the first run (vec 1)
    /// and the sub-action's float 2, written then as range less the least distance and after that only by the cut, never by a
    /// re-path.
    pub(super) band: Option<(Vec2, f32)>,
    /// A path search still answering 4 (RequestPath 0x0073EA80 called once an update by the move update): the goal it keeps (new
    /// ends only when the walker is idle) and the calls it has had ([`request_path`]).
    pub(super) search: Option<(Vec2, usize)>,
    /// How long the walker has stood (the approach's counter).
    pub(super) stall: paragon_script::Stall,
}

/// What the creature offers a step of the walk.
pub(super) struct Cx<'a> {
    pub(super) object: u32,
    pub(super) now: f32,
    /// The frame's milliseconds, the creature's own.
    pub(super) ms: f32,
    pub(super) here: Vec2,
    pub(super) world: &'a mut paragon_script::World,
    pub(super) install: &'a daolib_sys::Index,
    pub(super) grid: Option<&'a crate::movement::walk::Grid>,
    pub(super) walker: &'a mut crate::world::level::Walker,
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

    /// A ranged approach's arrival (sub-action 15, 0x007AA200): the first run stores the target's `place` and sets float 2 to
    /// `first` (the range less the least distance, 0x007AA2B4..0x007AA3D5); the band test measures to that stored place, not
    /// the moving target, and float 2 is only ever cut after that. Says whether it is over: arrived, or given up for want of a
    /// sight, which is an arrival too (the flags' bit 4 turns the -6 into 1, 0x007A973E..0x007A976E; DAOLib dev/ABILITIES.md).
    pub(super) fn band_over(&mut self, here: Vec2, place: Vec2, first: f32, sight: bool, spaces: f32) -> bool {
        let (vec1, float2) = *self.band.get_or_insert((place, first));
        let within = paragon_script::within_band(here.to_array(), vec1.to_array(), float2, 0.0);
        let (arrived, new_float2, gave_up) = paragon_script::ranged_run(within, sight, float2, spaces);
        self.band = Some((vec1, new_float2));
        arrived || gave_up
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
        let walked = cx.walker.next >= cx.walker.path.len();
        let moved = goal_moved(self.goal, cx.here, goal, melee);
        let mut started = None;
        if self.search.is_some() || walked || moved {
            // A search under way keeps its goal (RequestPath 0x0073EA80: new ends only when the walker is idle) and has one
            // call more each update. Its answer 6 comes from the leg that ends on the door (0x00A4D1F0), on the call
            // `Route::call` says, and a path's first walk on its first leg's call (after the setup's calls, 0x00A4D8E0; a
            // straight walk's on the first); until then it answers 4, and the move update neither walks nor counts the standing
            // (it returns before 0x007A93D5) and asks again on the next update. So a door opened meanwhile is not in the way (the
            // use before the command, AI_DeterminePathBlockedAction, ends as EVENT_TYPE_USE is queued, and the door's script
            // opens it at the next update's event pass, before the search's next call; #263).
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
                    self.stall.restart(cx.here.to_array());
                    cx.walker.path = path;
                    cx.walker.next = 1;
                }
                _ => return Walk::Ended(cx.world.no_path_status(cx.object)),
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
