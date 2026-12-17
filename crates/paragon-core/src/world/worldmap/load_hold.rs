//! The load of a journey's area waits on the world map's movie: the party arrives only once the movie has animated the
//! route.
//!
//! In the exe the area load's step 7 (`GameModeLoading::AreaLoadSteps` 0x006C91A0 to 0x006C9247), with the world map
//! the load's screen and its scene up, asks the movie each frame whether it is still travelling
//! (`GUI::GUIWorldMap::PollTravelDone` 0x0072EDC0) and holds the load, the game paused (`SetPaused(1, 0)` at
//! 0x006C922E), until it is not; then it unpauses (`SetPaused(0, 0)` at 0x006C9242) and goes on to step 8, the area's
//! POSTLOADEXIT. Every area load unpauses there, the pause the GUI mode took for the map included.
//!
//! The hold is step 7's own ([`crate::world::area::area_load_steps`]): the steps do not go on to POSTLOADEXIT while
//! the host says the map is the load's screen and the movie last answered that it is travelling. The pause the step
//! asks for is the world's, which the host's clock follows.

use crate::world::World;
use crate::world::area::AreaLoadStep;
use crate::world::worldmap::WorldMap;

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

    /// Whether step 7 of the area's load holds it: the map is the load's screen and its movie is travelling
    /// (0x006C91F2 to 0x006C9233). A journey the movie never drew, or a screen gone, holds nothing.
    pub(crate) fn world_map_holds_load(&self) -> bool {
        self.world_map().load_hold.holding()
    }

    /// Whether an area's load has come to its step 7, where the engine asks the movie and tells it the area is loaded
    /// (`AreaLoadedNotify`): the events before it have run and its POSTLOADEXIT is not yet made.
    pub fn world_map_load_waits(&self) -> bool {
        self.area_load_steps().step == AreaLoadStep::WaitForTravel
    }
}
