//! A journey on the world map, from the click on a pin to the map's close. This file owns the flow: the journey's state
//! ([`TravelState`]) is changed nowhere else.
//!
//! In order (the module's script answers at steps 2 and 4, the movie sends steps 1, 3 and 6):
//! 1. **The click** (`AreaTransition <area> <index>`): the movie has written the destination's index
//!    (`LastClickedPinIndex`); BEGIN_TRAVEL (91) is delivered to the module inside the call, carrying the pin the party
//!    starts from and the destination ([`Functions::world_map_travel`]).
//! 2. **The script starts the travel** (`WorldMapStartTravelling(area, waypoint[, start pin])`): with both strings
//!    given the journey goes first to a random encounter at that area and waypoint, else straight to the destination;
//!    the route is built to the pin at `LastClickedPinIndex` and the map is asked up
//!    ([`World::world_map_start_travelling`]).
//! 3. **The pre-transition** (the movie, as its animation of the route begins): the journey's transition has begun. To
//!    an encounter, the engine itself asks for the area transition to the stored area and waypoint, and a refused one
//!    completes the encounter at once; to the destination, PRETRANSITION (92) is delivered to the module, whose script
//!    makes the transition ([`Functions::world_map_pre_transition`]).
//! 4. **The load**: while the world map is the load's screen and the transition has begun, every area load delivers
//!    POSTTRANSITION (103) to the module at its step 2, before the area's own load events
//!    ([`World::world_map_post_transition`]); the load then waits on the movie ([`super::load_hold`]).
//! 5. **After an encounter**, the script's `WorldMapCompleteRandomEncounter` sends the journey on to the destination
//!    and asks the map up again; the movie animates the rest of the route and step 3 runs again.
//! 6. **The close** (the movie's `WorldMapClosed`, at every take-down of its scene): the journey ends and
//!    WORLD_MAP_CLOSED (75) is delivered to the module with the message's integer ([`Functions::world_map_closed`]).
//!
//! The four events are delivered inside the call that raises them, as the exe's `AIMaster::DeliverNow` (0x0064AD80) and
//! `CCModule::EventHandler` do. In the exe: `WorldMap::BeginTravelFromAreaTransition` 0x00700CA0 and
//! `RaiseBeginTravelEvent` 0x007006F0, `StartTravelling` 0x00700990, `HandleMessage_WorldMapPreTransitionMessage`
//! 0x00700B90 and `RaisePreTransitionEvent` 0x00700830, `RaisePostTransitionEvent` 0x007008D0,
//! `ForScript_WorldMapCompleteRandomEncounter` 0x00700A60, `HandleMessage_WorldMapClosedMessage` 0x00700610.

use crate::game::Game;
use crate::gui::GameMode;
use crate::scripting::commands::Functions;
use crate::scripting::delivery;
use crate::scripting::events::EventData;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::worldmap::WorldMap;

/// script.ldf's `EVENT_TYPE_WORLD_MAP_CLOSED`.
pub(super) const WORLD_MAP_CLOSED: i32 = 75;
/// script.ldf's `EVENT_TYPE_BEGIN_TRAVEL`.
pub(super) const BEGIN_TRAVEL: i32 = 91;
/// script.ldf's `EVENT_TYPE_WORLDMAP_PRETRANSITION`.
pub(super) const PRE_TRANSITION: i32 = 92;
/// script.ldf's `EVENT_TYPE_WORLDMAP_POSTTRANSITION`.
pub(super) const POST_TRANSITION: i32 = 103;

/// Where a journey stands (`GUITravelStatus`, `WorldMap` +0xA8), as the movie reads it: 0, 1 or 2. The engine's three
/// writers set no other value (0x00700990, 0x00700A60, 0x00700610), and a save does not keep it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TravelState {
    /// 0: no journey.
    #[default]
    Idle,
    /// 1: on the way to a random encounter at the stored area and waypoint.
    ToEncounter,
    /// 2: on the way to the destination, whose area the module's script travels to.
    ToDestination,
}

impl TravelState {
    /// The number the movie and the interface read.
    pub fn number(self) -> u8 {
        match self {
            Self::Idle => 0,
            Self::ToEncounter => 1,
            Self::ToDestination => 2,
        }
    }
}

/// A journey's own state on the world map.
#[derive(Clone, Debug, Default)]
pub(super) struct Journey {
    state: TravelState,
    /// The random encounter's area and waypoint (+0xC8, +0xE4), as the script gave them: stored by every start, cleared
    /// by nothing.
    encounter_area: String,
    encounter_waypoint: String,
    /// +0x100: the journey's transition has begun (`IsTravelInProgress` 0x006FFB20), set by every pre-transition and
    /// cleared only by the close. Every area load made under it raises POSTTRANSITION.
    transition_begun: bool,
}

impl WorldMap {
    pub fn travel_state(&self) -> TravelState {
        self.journey.state
    }

    /// Whether the journey's transition has begun and the map has not closed since.
    pub fn transition_begun(&self) -> bool {
        self.journey.transition_begun
    }

    /// The random encounter's area and waypoint the last start stored.
    pub fn encounter(&self) -> (&str, &str) {
        (&self.journey.encounter_area, &self.journey.encounter_waypoint)
    }
}

impl World {
    /// The click: [`Functions::world_map_travel`] with the world's own script machine.
    pub fn world_map_travel(&mut self, from_area: &str, index: usize) -> bool {
        world_map_travel(&mut Game::new(self, None, None), from_area, index)
    }

    /// `WorldMapStartTravelling` (`WorldMap::StartTravelling` 0x00700990), in its order: the encounter's area and
    /// waypoint stored; an encounter only when both are given; the primary map's route built to the pin at
    /// `LastClickedPinIndex` from `start`, else the player pin ([`super::route`]); the state set; the map asked up.
    pub fn world_map_start_travelling(&mut self, area: &str, waypoint: &str, start: Option<u32>) {
        let journey = &mut self.world_map_mut().journey;
        journey.encounter_area = area.to_owned();
        journey.encounter_waypoint = waypoint.to_owned();
        let encounter = !area.is_empty() && !waypoint.is_empty();
        let destination = self.world_map().last_clicked_pin;
        self.build_travel_path(destination, encounter, start);
        let map = self.world_map_mut();
        map.journey.state = if encounter {
            TravelState::ToEncounter
        } else {
            TravelState::ToDestination
        };
        map.open_screen();
    }

    /// `ScriptBackend::ForScript_WorldMapCompleteRandomEncounter` (0x00700A60): the journey goes on to the destination,
    /// and the map is asked up again (`OpenPrimaryWorldMap`). No test that an encounter was under way; the stored area
    /// and waypoint stay.
    pub fn world_map_complete_random_encounter(&mut self) {
        let map = self.world_map_mut();
        map.journey.state = TravelState::ToDestination;
        map.open_screen();
    }

    /// The movie's pre-transition: [`Functions::world_map_pre_transition`] with the world's own script machine.
    pub fn world_map_pre_transition(&mut self) -> bool {
        world_map_pre_transition(&mut Game::new(self, None, None))
    }

    /// Step 2 of an area load (`GameModeLoading::AreaLoadSteps` 0x006C8EF0, the CALL at 0x006C8FE1): with the world map
    /// the load's screen ([`Self::loading_screen_is_world_map`]) and the journey's transition begun, POSTTRANSITION
    /// (103) is delivered to the module, its script run before this returns (`WorldMap::RaisePostTransitionEvent`
    /// 0x007008D0 hands it to `CCModule::EventHandler` itself, 0x00700973). It has no arguments, the module as its
    /// target and no creator. So it is raised on an encounter's load and on the destination's.
    pub fn world_map_post_transition(&mut self) {
        if !self.loading_screen_is_world_map() || !self.world_map().journey.transition_begun {
            return;
        }
        let module = self.module();
        let mut event = EventData::new(POST_TRANSITION);
        event.target = module;
        self.deliver_now(module, event, None);
    }

    /// The movie's close: [`Functions::world_map_closed`] with the world's own script machine.
    pub fn world_map_closed(&mut self, kind: i32) {
        world_map_closed(&mut Game::new(self, None, None), kind);
    }

    /// Whether the loading screen is the world map (`GameModeLoading` +0x14C is 0x10, tested at 0x006C8FBA): the load's
    /// kind asked for it (`UseWorldMapAsScreen` 0x006C6060, called by `SetLoadKind` 0x006C63F0 for the kinds 4, 5 and
    /// 7) and a journey was under way then (0x006C6092). The scene's being up, its other test, holds wherever this is
    /// acted on: the journey's transition has begun only under the scene, and every close of the scene ends the
    /// journey.
    pub fn loading_screen_is_world_map(&self) -> bool {
        self.interface().loading_world_map_asked && self.world_map().journey.state != TravelState::Idle
    }

    /// The click's own part (`BeginTravelFromAreaTransition` 0x00700CA0): the destination is the primary map's pin at
    /// the index (none past the end: nothing is raised) and the index is stored as the movie stores it at the click;
    /// the start is the primary map's first pin of the area the movie sent (compared exactly), else a pin of no id with
    /// empty values. Only the GUI mode takes the message (its one handler, 0x007180E0, is registered for that mode
    /// alone, 0x00718A60): in any other mode it is dropped.
    fn begin_travel_event(&mut self, from_area: &str, index: usize) -> Option<EventData> {
        if self.game_mode_controller().mode() != GameMode::Gui {
            return None;
        }
        let wm = self.world_map();
        let (map_id, map) = wm.primary()?;
        let destination = wm.pin(*map.pins.get(index)?)?;
        let from = wm.first_pin_of_area(map_id, from_area);
        let from_pin = from.and_then(|id| wm.pin(id));
        // `RaiseBeginTravelEvent` 0x007006F0 stores only the target (0x0070076A): the creator stays invalid.
        let mut event = EventData::new(BEGIN_TRAVEL);
        event.creator = OBJECT_INVALID;
        event.target = self.module();
        event.data.set_strings(vec![
            from_pin.map_or_else(String::new, |p| p.area().to_owned()),
            destination.area().to_owned(),
            destination.waypoint().to_owned(),
        ]);
        event.data.set_ints(vec![
            from_pin.map_or(0, crate::world::worldmap::Pin::terrain),
            destination.terrain(),
            wm.map(destination.map()).map_or(0, |m| m.kind),
        ]);
        event.data.set_objects(vec![from.unwrap_or(OBJECT_INVALID)]);
        self.world_map_mut().last_clicked_pin = index as u32;
        Some(event)
    }

    /// The pre-transition's own part (0x00700B90), in its order: the transition has begun (on every message, in every
    /// state); to an encounter, the area transition to the stored area and waypoint is asked of the module
    /// (`CCModule::ForScript_DoAreaTransition` 0x00600A40), and where there is no module or the area is not the
    /// module's the encounter is completed at once (0x00700C48). True where PRETRANSITION is to be raised: on the way
    /// to the destination, as the state stood when the message came.
    fn begin_transition(&mut self) -> bool {
        let journey = &mut self.world_map_mut().journey;
        journey.transition_begun = true;
        match journey.state {
            TravelState::Idle => false,
            TravelState::ToEncounter => {
                let arrival = (journey.encounter_area.clone(), journey.encounter_waypoint.clone());
                let module = self.get(self.module()).is_some();
                if module && self.module_has_area(&arrival.0) {
                    self.ask_area_transition(&arrival.0, &arrival.1, OBJECT_INVALID);
                } else {
                    self.world_map_complete_random_encounter();
                }
                false
            }
            TravelState::ToDestination => true,
        }
    }

    /// The close's own part (0x00700610), in its order: the transition no longer begun, the journey ended, and the
    /// event to deliver: WORLD_MAP_CLOSED with the message's integer (1 where a pin's travel closed the map, 0 for a
    /// cancel), the module its creator (0x00700696). With the scene gone the screen is down and there is no movie to
    /// wait on.
    fn end_journey(&mut self, kind: i32) -> EventData {
        let map = self.world_map_mut();
        map.journey.transition_begun = false;
        map.journey.state = TravelState::Idle;
        map.close_screen();
        map.load_hold.forget_movie();
        let module = self.module();
        let mut event = EventData::new(WORLD_MAP_CLOSED);
        event.creator = module;
        event.target = module;
        event.data.set_ints(vec![kind]);
        event
    }
}

/// The movie's `AreaTransition <area> <index>` (`GameModeGUI::HandleMessage_AreaTransitionMessage` 0x007180E0):
/// BEGIN_TRAVEL delivered to the module, its script run before this returns (`AIMaster::DeliverNow`, the CALL at
/// 0x00700812), so the travel it starts is under way when the message's handler returns. False where nothing was
/// raised: another mode than the GUI's, no primary map, or no pin at the index.
pub fn world_map_travel(game: &mut Game<'_>, from_area: &str, index: usize) -> bool {
    let Some(event) = game.world.begin_travel_event(from_area, index) else {
        return false;
    };
    let module = game.world.module();
    delivery::through_functions(game, |f| f.run_event_script(module, event));
    true
}

/// The movie's `WorldMapPreTransition` (0x00700B90): the journey's transition begun and, on the way to the
/// destination, PRETRANSITION (92) delivered to the module with no arguments, the module its target and no creator
/// (`RaisePreTransitionEvent` 0x00700830, `AIMaster::DeliverNow` at 0x007008AE). Every message acts; true always
/// (the handler's answer).
pub fn world_map_pre_transition(game: &mut Game<'_>) -> bool {
    if game.world.begin_transition() {
        let module = game.world.module();
        let mut event = EventData::new(PRE_TRANSITION);
        event.creator = OBJECT_INVALID;
        event.target = module;
        delivery::through_functions(game, |f| f.run_event_script(module, event));
    }
    true
}

/// The movie's `WorldMapClosed <n>` (0x00700610): the journey ended and WORLD_MAP_CLOSED delivered to the module
/// (`AIMaster::DeliverNow` at 0x007006C6).
pub fn world_map_closed(game: &mut Game<'_>, kind: i32) {
    let event = game.world.end_journey(kind);
    let module = game.world.module();
    delivery::through_functions(game, |f| f.run_event_script(module, event));
}

impl Functions<'_> {
    pub fn world_map_travel(&mut self, from_area: &str, index: usize) -> bool {
        world_map_travel(&mut self.game, from_area, index)
    }

    pub fn world_map_pre_transition(&mut self) -> bool {
        world_map_pre_transition(&mut self.game)
    }

    pub fn world_map_closed(&mut self, kind: i32) {
        world_map_closed(&mut self.game, kind);
    }
}
