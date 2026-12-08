//! `GameModeController`: the one switch of a frame, the request queue and its takes.
//!
//! Every change of mode is asked for and made later: a request is filed ([`World::set_game_mode`], a conversation's
//! [`World::ask_conversation`], a cut's [`World::load_cutscene`], a load's [`World::ask_area_transition`] and its kin)
//! or a mode reports itself finished ([`World::mark_dialogue_finished`], [`World::mark_cutscene_finished`],
//! [`World::finish_gui_mode`], ...), and the controller's update at the head of the next frame
//! ([`World::update_game_mode`], `GameModeController::Update` 0x00641F90) makes at most one switch: the take chooses
//! the request, the data mode accepts its data, the old mode is left and the new one entered
//! ([`crate::game_modes::enter_leave`]), and the module is told. What the modes hold outside the world (the
//! conversation, the cut's player, the script machine) is the host's [`FrameHost`], which the update is given.

use crate::gui::{ConversationRequest, GameMode};
use crate::scripting::events::EventData;
use crate::world::World;

mod requests;
mod switch;

#[cfg(test)]
mod test_helpers;

/// What the controller's update (`GameModeController::Update` 0x00641F90) asks of the host for the parts of the modes
/// it holds: the conversation (its acceptance, its start line, its deletion), the cut's player and its end script, and
/// the passes its schedule runs. A host with none of those parts ([`NoHost`]) accepts every conversation and does
/// nothing else.
pub trait FrameHost {
    /// `GameModeDialog::AcceptData` (0x0068FDA0), asked by the take before the old mode is left: the conversation's
    /// file opened and its start probed. Refused (no start line, or an ambient one, and not forced), its start line is
    /// played as a bark and the request is dropped; accepted, it is held for the mode's enter.
    fn accept_conversation(&mut self, _world: &mut World, _request: ConversationRequest) -> bool {
        true
    }
    /// `GameModeDialog::Enter` (0x0068FE40), the host's part: the accepted conversation made the active one and its
    /// start line played (`PlayStartLine` at 0x0068FE81), the mode already 4; a start line that does not play finishes
    /// the mode (0x0068FEB2).
    fn enter_dialogue(&mut self, _world: &mut World) {}
    /// The dialogue mode's leave deletes its conversation (`GameModeDialog::Leave` 0x006910D0: `~Conversation`
    /// 0x007F0F50 on the mode's conversation, then the delete): called once inside the leave, the mode still 4 and its
    /// leaving byte set, after the hostiles' reactivation and before the walkers' release, the next mode's enter and
    /// event 60.
    fn delete_conversation(&mut self, _world: &mut World) {}
    /// The cutscene mode's leave tears its player down and runs its end script (`GameModeCutscene::Leave` 0x00692450):
    /// called once inside the leave, the mode still 5 and the world held, after the subtitle is cleared and before the
    /// clocks are let go, the second take, the next mode's enter and event 60.
    fn end_cutscene(&mut self, _world: &mut World) {}
    /// The game's tables, which a conversation's and a cut's enter ask of each placeable of the area: its slot 0x94
    /// (`CCPlaceable::ShouldShowInteractiveEffect` 0x0074E940) reads its state's primary action from the placeable
    /// state table (`GameModes::ClearType2EffectVisualsInArea` 0x007F2FF0). A host with no tables has every placeable
    /// answer false there, so no placeable's marker is stopped.
    fn data(&self) -> Option<&dyn crate::world::game::Data> {
        None
    }
}

/// A host with nothing of its own: no conversation to delete, no cut to end.
pub struct NoHost;

impl FrameHost for NoHost {}

pub const GAMEMODE_CHANGE: i32 = 60;

/// A switch the controller's update made (`SwitchMode` 0x00641D30): the mode entered and the mode left, the two ints
/// event 60 gives the module (0x00641F72). A forced request for the current mode is a switch from it to itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Switch {
    pub entered: GameMode,
    pub left: GameMode,
}

/// The controller's switch published as Bevy's state (`SwitchMode` 0x00641D30, the frame's head at 0x00641F9A):
/// `NextState` set to the mode entered and the `StateTransition` schedule run now, so `State<GameMode>` is the mode
/// entered and the mode's leave and enter hooks have run at the switch's point, before the frame's client pass, the
/// commands they queue applied by the end of it. A switch to the mode it left runs its leave and enter too
/// (`NextState::set`, never `set_if_different`: the take has already dropped an unforced request for the current mode).
/// Nothing where `world` has no state for the mode.
///
/// The published state is a view, not a second owner: the controller owns the current mode, because `bevy_state` writes
/// `State` before any `OnExit` runs while the exe's leave runs under the old mode, the mode finally entered is chosen
/// only after the leave (the switch's second take), and scripts run inside the take, the leave, the enter and event 60.
/// What the switch does to the host's own state follows the published transition: the camera rig cleared and the idle
/// cursor seeded for a mode entered ([`GameMode::has_enter`]), the party's area slots let go for a scene
/// ([`GameMode::releases_party_area_slots`]).
pub fn publish_switch(world: &mut bevy_ecs::world::World, switch: Switch) {
    let Some(mut next) = world.get_resource_mut::<bevy_state::state::NextState<GameMode>>() else {
        return;
    };
    next.set(switch.entered);
    world.run_schedule(bevy_state::state::StateTransition);
}

/// Builds a module-to-module script event with object and integer payloads.
pub(super) fn module_event(module: u32, kind: i32, objects: Vec<u32>, ints: Vec<i32>) -> EventData {
    let mut e = EventData::new(kind);
    e.creator = module;
    e.target = module;
    e.data.set_objects(objects);
    if !ints.is_empty() {
        e.data.set_ints(ints);
    }
    e
}

/// The cuts the scripts asked to load (LoadCutscene, [`World::ask_cutscene`]), each its name and its pairs of a tag and
/// an object, in the order asked, until the host reads them: the exe builds a cut's player inside the script's call,
/// the host here at its next reading (the cutscene mode's load in its frame, a conversation's deletion, a cut's end),
/// which a request waits for however many frames pass, a queue and not a message (plan-boundary §4: its reader does not
/// run before an area is shown). Dropped by a switch into the pregame mode or a load that is not a saved game's. One
/// resource of the Bevy world under [`World`] (#532), reached through [`World::cutscenes_asked`] and
/// [`World::cutscenes_asked_mut`]; a world moved in or a module unloaded brings its own.
#[derive(Debug, Clone, Default, PartialEq, Eq, bevy_ecs::resource::Resource)]
pub struct CutscenesAsked(pub Vec<(String, Vec<(String, u32)>)>);

/// The exe's `GameModeController` (0xD8 bytes, one for the run, made by `CClientExoApp::Initialize` at 0x005DC030,
/// constructor 0x00641370): which mode the game is in, the mode it left, the one base request and the queue of
/// requests. Requests are filed by [`Self::set_game_mode`] and taken by the controller's update
/// ([`World::update_game_mode`], the head of the frame's walk [`crate::frame::FrameRun`]). The thirteen mode objects of
/// its table (+0x58) are [`GameMode`]'s answers and the modes' own state; the camera rig (+0x5C), the explore camera
/// controller (+0x60) and the roof fade (+0xB0) are the camera's and the host's. The three words the switch stores
/// beside the mode (+0x7C the mode the request was filed in, +0x80 its force, +0x84 zeroed at each switch, 0x00641E2C
/// to 0x00641E4C) are not held: +0x80 and +0x84 are read by the copy constructor 0x00641050 alone, and +0x7C also by
/// the loading mode's worker, whose `default` case (`GameModeLoading::Worker` 0x006C6520, a step of 0 or past 11, which
/// no save reaches) asks for that mode again.
#[derive(Clone, Debug, bevy_ecs::resource::Resource)]
pub struct GameModeController {
    /// The current mode's number (+0x78, stored by the switch at 0x00641E2C; -1 with no mode).
    current: GameMode,
    /// The mode the last switch left (+0x88, 0x00641DA4), which `GetGameMode` answers in FlyCam's place.
    previous: GameMode,
    /// The base request's mode (+0x8C, stored by `SetGameMode`'s base branch at 0x00641666): the last request for
    /// Explore, Combat, Dead, FlyCam, Fixed or no mode. The take never clears it.
    base_mode: GameMode,
    /// The base request's force word (+0x94, stored at 0x00641672): a forced request for the mode already current is
    /// still taken; zeroed once the base request is the one a switch used (0x00641EB7).
    base_force: bool,
    /// The queue of requests (+0x9C), taken in the order made (`InsertRequest` 0x00641220 inserts at index 0, the take
    /// reads the back, 0x00640CE1), each before the base request.
    requests: std::collections::VecDeque<crate::gui::ModeRequest>,
}

impl World {
    /// The game mode controller ([`GameModeController`]), a resource of the rules' world: the current mode, the base
    /// request and the queue of requests.
    pub fn game_mode_controller(&self) -> &GameModeController {
        self.ecs().resource::<GameModeController>()
    }

    /// [`Self::game_mode_controller`], to change it.
    pub fn game_mode_controller_mut(&mut self) -> &mut GameModeController {
        self.ecs_mut().resource_mut::<GameModeController>().into_inner()
    }
}

impl Default for GameModeController {
    /// The controller as a new game has it: Explore current and in the base request, no mode left, nothing queued.
    fn default() -> Self {
        Self {
            current: GameMode::Explore,
            previous: GameMode::Invalid,
            base_mode: GameMode::Explore,
            base_force: false,
            requests: Default::default(),
        }
    }
}

impl GameModeController {
    /// The current mode (+0x78; `GameModeController::GetGameMode`, which the interface and the engine ask): -1 with no
    /// mode.
    pub fn mode(&self) -> GameMode {
        self.current
    }

    /// Whether the current mode runs the world (its slot +0x48, asked once a frame by `GameModeController::Update`
    /// at 0x00641FA8): the client pass, the event drain and the object pass.
    pub fn runs_world(&self) -> bool {
        self.current.runs_world()
    }

    /// The mode the last switch left (+0x88), -1 before any switch.
    pub fn previous_mode(&self) -> GameMode {
        self.previous
    }

    /// What a script's `GetGameMode` reads (0x0065E490): the current mode, and in FlyCam (6) the mode it was switched
    /// from, so a script never sees FlyCam unless FlyCam followed FlyCam.
    pub fn script_mode(&self) -> GameMode {
        if self.current == GameMode::FlyCam {
            self.previous
        } else {
            self.current
        }
    }

    /// The base request's mode (+0x8C).
    pub fn base_request_mode(&self) -> GameMode {
        self.base_mode
    }

    /// The base request's force word (+0x94).
    pub fn base_request_force(&self) -> bool {
        self.base_force
    }

    /// The queued requests (+0x9C), the oldest first.
    pub fn requests(&self) -> &std::collections::VecDeque<crate::gui::ModeRequest> {
        &self.requests
    }

    /// Whether a request waits on the queue for the controller's take.
    pub fn request_waiting(&self) -> bool {
        !self.requests.is_empty()
    }

    /// `GameModeController::HasLoadingRequest` (0x00640360): whether any queued request is for the loading mode (9);
    /// the loop at 0x00640370 reads every entry.
    pub fn has_loading_request(&self) -> bool {
        self.requests.iter().any(|r| r.mode == GameMode::Loading)
    }

    /// `GameModeController::SetGameMode` (0x006414A0) files a request and switches nothing. A request for no mode (-1)
    /// or for a base mode (the mode's slot +0x28, 0x006414DD) replaces the base request, its force with it (0x00641666,
    /// 0x00641672), and its data is thrown away (0x00641684); any other mode's request joins the queue with its data
    /// (`InsertRequest` 0x00641220 at 0x006415B6). Answers whether saving is to be turned off now: the base mode asked
    /// has its +0x68 byte set (Combat, Dead: 0x006416B2), which the caller hands to the save proxy
    /// ([`World::set_game_mode`]).
    ///
    /// A loading request for an area transition (kinds 4, 5, 7) replaces the newest queued one of those kinds in its
    /// place, with its force and data (0x00641534 to 0x006415A7), instead of joining the queue.
    pub fn set_game_mode(&mut self, mode: GameMode, force: bool, data: Option<crate::gui::ModeData>) -> bool {
        if mode == GameMode::Invalid || mode.is_base() {
            self.base_mode = mode;
            self.base_force = force;
            return crate::game_modes::screens::mode_saving(mode) == Some(false);
        }
        let request = crate::gui::ModeRequest { mode, force, data };
        if is_transition(&request)
            && let Some(queued) = self.requests.iter_mut().rev().find(|r| is_transition(r))
        {
            *queued = request;
            return false;
        }
        self.insert_request(request);
        false
    }

    /// `GameModeController::InsertRequest` (0x00641220): a request joins the queue behind those already waiting.
    pub(crate) fn insert_request(&mut self, request: crate::gui::ModeRequest) {
        self.requests.push_back(request);
    }

    /// `GameModeController::ClearRequests` (the CALL at 0x00641EAB): every queued request thrown away with its data.
    pub fn clear_requests(&mut self) {
        self.requests.clear();
    }

    /// For tests only: `mode` made current with no leave, no enter and no event, for a test about something else that
    /// needs the game to be in a mode; a base mode, or none, is the base request too, so the controller's update keeps
    /// it. A test about the switch enters its mode as the game does, by a request and the update.
    #[doc(hidden)]
    pub fn set_mode_for_test(&mut self, mode: GameMode) {
        self.current = mode;
        if mode == GameMode::Invalid || mode.is_base() {
            self.base_mode = mode;
        }
    }
}

/// Whether a request is a loading request for an area transition (the kinds 4, 5 and 7 `SetGameMode` tests at
/// 0x0064150B).
fn is_transition(request: &crate::gui::ModeRequest) -> bool {
    matches!(&request.data, Some(crate::gui::ModeData::Loading(loading)) if loading.is_transition())
}
