//! The load of a journey's area waits on the world map's movie: the party arrives only once the movie has animated the
//! route.
//!
//! In the exe the area load's step 7 (`GameModeLoading::AreaLoadSteps` 0x006C91A0 to 0x006C9247), with the world map
//! the load's screen and its scene up, asks the movie each frame whether it is still travelling
//! (`GUI::GUIWorldMap::PollTravelDone` 0x0072EDC0) and holds the load, the game paused (`SetPaused(1, 0)` at
//! 0x006C922E), until it is not; then it unpauses (`SetPaused(0, 0)` at 0x006C9242) and goes on to step 8, the area's
//! POSTLOADEXIT. Every area load unpauses there, the pause the GUI mode took for the map included.
//!
//! Paragon's load is the event queue: its steps' events are queued at once and the queue's drain stands for the frames
//! between them. So the hold is the queue's: the area's POSTLOADEXIT (39, or 43 after a saved game's load) is not taken
//! while the host says the map is the load's screen and the movie last answered that it is travelling. The pause the
//! step asks for is told to the host, which owns the game's clock.

use crate::world::World;
use crate::world::area::{AREALOAD_POSTLOADEXIT, AREALOAD_PRELOADEXIT, AREALOAD_SPECIAL, SAVED_LOAD_STEP};
use crate::world::worldmap::WorldMap;

/// script.ldf's `EVENT_TYPE_AREALOAD_POSTLOADEXIT` and `EVENT_TYPE_AREALOADSAVE_POSTLOADEXIT` (39, 43): the step 8 a
/// held load waits before.
const POSTLOADEXIT: [i32; 2] = [AREALOAD_POSTLOADEXIT, AREALOAD_POSTLOADEXIT + SAVED_LOAD_STEP];
/// The events before step 7 of an area load and after a saved game's (`AREALOAD_SPECIAL` 40, `PRELOADEXIT` 38;
/// `AREALOADSAVE_SPECIAL` 41, `AREALOADSAVE_PRELOADEXIT` 42): the load has come to step 7 once they have run.
const BEFORE_STEP_7: [[i32; 2]; 2] = [
    [AREALOAD_SPECIAL, AREALOAD_PRELOADEXIT],
    [AREALOAD_SPECIAL + 1, AREALOAD_PRELOADEXIT + SAVED_LOAD_STEP],
];

/// What the host tells of the movie.
#[derive(Clone, Debug, Default)]
pub(super) struct LoadHold {
    /// The world map is the area load's screen and is up (`GameModeLoading` +0x14C is 0x10 and `GUIWorldMap` +0xBC is
    /// set: the two tests at 0x006C91F2 and 0x006C9206). Told by the host's load screen.
    load_screen: bool,
    /// The movie's last answer to `GetTravelling`.
    movie_travelling: bool,
}

impl LoadHold {
    /// With the scene gone there is no movie to wait on.
    pub(super) fn forget_movie(&mut self) {
        self.movie_travelling = false;
    }

    /// The map is the load's screen and its movie is travelling (the two tests at 0x006C91F2 and 0x006C9233).
    fn holding(&self) -> bool {
        self.load_screen && self.movie_travelling
    }
}

impl WorldMap {
    /// The movie's last answer: still travelling its route.
    pub fn movie_travelling(&self) -> bool {
        self.load_hold.movie_travelling
    }

    /// The host's load screen says whether the world map is the load's screen and is up.
    pub fn set_load_screen(&mut self, up: bool) {
        self.load_hold.load_screen = up;
    }
}

impl World {
    /// The host's load screen says whether the world map is the load's screen and is up.
    pub fn set_world_map_load_screen(&mut self, up: bool) {
        self.world_map_mut().set_load_screen(up);
    }

    /// The movie's answer to `GetTravelling`, asked each frame by the host while a leg is under way.
    pub fn set_world_map_movie_travelling(&mut self, travelling: bool) {
        self.world_map_mut().load_hold.movie_travelling = travelling;
    }

    /// Whether the area load holds this event: the area's POSTLOADEXIT waits while the map is the load's screen and its
    /// movie is travelling (0x006C91F2 to 0x006C9233). A journey the movie never drew, or a screen gone, holds nothing.
    pub(crate) fn world_map_holds(&self, kind: i32) -> bool {
        self.world_map().load_hold.holding() && POSTLOADEXIT.contains(&kind)
    }

    /// Whether an area's load has come to its step 7, where the engine asks the movie and tells it the area is loaded
    /// (`AreaLoadedNotify`): its POSTLOADEXIT is queued and the events before it have run.
    pub fn world_map_load_waits(&self) -> bool {
        POSTLOADEXIT
            .iter()
            .zip(BEFORE_STEP_7)
            .any(|(&exit, before)| self.has_queued(exit) && !before.iter().any(|&kind| self.has_queued(kind)))
    }

    /// The pause step 7 makes as the queue's drain takes an event (`released`, none where none was due): taking
    /// POSTLOADEXIT is the step letting the load go, which unpauses (`SetPaused(0, 0)` at 0x006C9242); a drain that
    /// took nothing while the load waits on a travelling movie pauses (`SetPaused(1, 0)` at 0x006C922E). Both are the
    /// game's pause ([`World::set_paused`]), whoever paused before. Step 7's first test, the area's resources still
    /// loading (0x006C91D6), never holds here: the host has loaded them before the steps begin.
    pub(crate) fn load_step_pause(&mut self, released: Option<i32>) {
        match released {
            Some(kind) if POSTLOADEXIT.contains(&kind) => {
                self.set_paused(false);
            }
            None if self.world_map().load_hold.holding() && self.world_map_load_waits() => {
                self.set_paused(true);
            }
            _ => {}
        }
    }
}
