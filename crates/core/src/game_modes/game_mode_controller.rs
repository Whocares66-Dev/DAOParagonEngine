//! `GameModeController`: the one switch of a frame, the request queue and its takes.
//!
//! Every change of mode is asked for and made later: a request is filed ([`World::set_game_mode`], a conversation's
//! [`World::ask_conversation`], a cut's [`World::load_cutscene`], a load's [`World::ask_area_transition`] and its kin) or a mode reports
//! itself finished ([`World::mark_dialogue_finished`], [`World::mark_cutscene_finished`], [`World::finish_gui_mode`],
//! ...), and the controller's update at the head of the next frame ([`World::update_game_mode`],
//! `GameModeController::Update` 0x00641F90) makes at most one switch: the take chooses the request, the data mode accepts
//! its data, the old mode is left and the new one entered ([`crate::game_modes::enter_leave`]), and the module is told.
//! What the modes hold outside the world (the conversation, the cut's player, the script machine) is the host's
//! [`FrameHost`], which the update is given.

use crate::gui::{ConversationRequest, GameMode};
use crate::scripting::events::EventData;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;

/// What the controller's update (`GameModeController::Update` 0x00641F90) asks of the host for the parts of the modes it
/// holds: the conversation (its acceptance, its start line, its deletion), the cut's player and its end script, and the
/// passes its schedule runs. A host with none of those parts ([`NoHost`]) accepts every conversation and does nothing else.
pub trait FrameHost {
    /// `GameModeDialog::AcceptData` (0x0068FDA0), asked by the take before the old mode is left: the conversation's file
    /// opened and its start probed. Refused (no start line, or an ambient one, and not forced), its start line is played
    /// as a bark and the request is dropped; accepted, it is held for the mode's enter.
    fn accept_conversation(&mut self, _world: &mut World, _request: ConversationRequest) -> bool {
        true
    }
    /// `GameModeDialog::Enter` (0x0068FE40), the host's part: the accepted conversation made the active one and its start
    /// line played (`PlayStartLine` at 0x0068FE81), the mode already 4; a start line that does not play finishes the mode
    /// (0x0068FEB2).
    fn enter_dialogue(&mut self, _world: &mut World) {}
    /// The dialogue mode's leave deletes its conversation (`GameModeDialog::Leave` 0x006910D0: `~Conversation` 0x007F0F50
    /// on the mode's conversation, then the delete): called once inside the leave, the mode still 4 and its leaving byte
    /// set, after the hostiles' reactivation and before the walkers' release, the next mode's enter and event 60.
    fn delete_conversation(&mut self, _world: &mut World) {}
    /// The cutscene mode's leave tears its player down and runs its end script (`GameModeCutscene::Leave` 0x00692450):
    /// called once inside the leave, the mode still 5 and the world held, after the subtitle is cleared and before the
    /// clocks are let go, the second take, the next mode's enter and event 60.
    fn end_cutscene(&mut self, _world: &mut World) {}
    /// The game's tables, which a conversation's and a cut's enter ask of each placeable of the area: its slot 0x94
    /// (`CCPlaceable::ShouldShowInteractiveEffect` 0x0074E940) reads its state's primary action from the placeable state
    /// table (`GameModes::ClearType2EffectVisualsInArea` 0x007F2FF0). A host with no tables has every placeable answer
    /// false there, so no placeable's marker is stopped.
    fn data(&self) -> Option<&dyn crate::world::game::Data> {
        None
    }
}

/// A host with nothing of its own: no conversation to delete, no cut to end.
pub struct NoHost;

impl FrameHost for NoHost {}

pub const GAMEMODE_CHANGE: i32 = 60;

/// A switch the controller's update made (`SwitchMode` 0x00641D30): the mode entered and the mode left, the two ints event
/// 60 gives the module (0x00641F72). A forced request for the current mode is a switch from it to itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Switch {
    pub entered: GameMode,
    pub left: GameMode,
}

/// The controller's switch published as Bevy's state (`SwitchMode` 0x00641D30, the frame's head at 0x00641F9A): `NextState`
/// set to the mode entered and the `StateTransition` schedule run now, so `State<GameMode>` is the mode entered and the
/// mode's leave and enter hooks have run at the switch's point, before the frame's client pass, the commands they queue
/// applied by the end of it. A switch to the mode it left runs its leave and enter too (`NextState::set`, never
/// `set_if_different`: the take has already dropped an unforced request for the current mode). Nothing where `world` has
/// no state for the mode.
///
/// The published state is a view, not a second owner: the controller owns the current mode, because `bevy_state` writes
/// `State` before any `OnExit` runs while the exe's leave runs under the old mode, the mode finally entered is chosen only
/// after the leave (the switch's second take), and scripts run inside the take, the leave, the enter and event 60. What
/// the switch does to the host's own state follows the published transition: the camera rig cleared and the idle cursor
/// seeded for a mode entered ([`GameMode::has_enter`]), the party's area slots let go for a scene
/// ([`GameMode::releases_party_area_slots`]).
pub fn publish_switch(world: &mut bevy_ecs::world::World, switch: Switch) {
    let Some(mut next) = world.get_resource_mut::<bevy_state::state::NextState<GameMode>>() else {
        return;
    };
    next.set(switch.entered);
    world.run_schedule(bevy_state::state::StateTransition);
}

/// What the second take of a switch gave (`TakeRequest` 0x00640C60 called again at 0x00641DE9).
enum SecondTake {
    /// A request from the stack that replaces the first, its data accepted: its mode.
    Request(GameMode),
    /// The take ended with nothing taken at a data mode's request with no data: the first request stands.
    Ended,
}

/// The exe's `GameModeController` (0xD8 bytes, one for the run, made by `CClientExoApp::Initialize` at 0x005DC030,
/// constructor 0x00641370): which mode the game is in, the mode it left, the one base request and the queue of
/// requests. Requests are filed by [`Self::set_game_mode`] and taken by the controller's update
/// ([`World::update_game_mode`], the head of the frame's walk [`crate::frame::FrameRun`]). The thirteen mode objects of its table (+0x58) are [`GameMode`]'s
/// answers and the modes' own state; the camera rig (+0x5C), the explore camera controller (+0x60) and the roof fade
/// (+0xB0) are the camera's and the host's. The three words the switch stores beside the mode (+0x7C the mode the
/// request was filed in, +0x80 its force, +0x84 zeroed at each switch, 0x00641E2C to 0x00641E4C) are not held: +0x80 and
/// +0x84 are read by the copy constructor 0x00641050 alone, and +0x7C also by the loading mode's worker, whose `default`
/// case (`GameModeLoading::Worker` 0x006C6520, a step of 0 or past 11, which no save reaches) asks for that mode again.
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

impl crate::world::World {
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
        GameModeController {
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

    /// `GameModeController::HasLoadingRequest` (0x00640360): whether any queued request is for the loading mode (9); the
    /// loop at 0x00640370 reads every entry.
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
        if mode == GameMode::Invalid {
            self.base_mode = mode;
            self.base_force = force;
            return false;
        }
        if mode.is_base() {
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
    /// needs the game to be in a mode; a base mode, or none, is the base request too, so the controller's update keeps it. A test
    /// about the switch enters its mode as the game does, by a request and the update.
    #[doc(hidden)]
    pub fn set_mode_for_test(&mut self, mode: GameMode) {
        self.current = mode;
        if mode == GameMode::Invalid || mode.is_base() {
            self.base_mode = mode;
        }
    }
}

/// Whether a request is a loading request for an area transition (the kinds 4, 5 and 7 `SetGameMode` tests at 0x0064150B).
fn is_transition(request: &crate::gui::ModeRequest) -> bool {
    matches!(&request.data, Some(crate::gui::ModeData::Loading(loading)) if loading.is_transition())
}

#[cfg(test)]
impl World {
    /// For tests: `mode` entered as the game enters one, by a forced request (`SetGameMode` 0x006414A0) and the
    /// controller's update (`Update` 0x00641F90), so the old mode is left, the new one entered and the module told. For
    /// a mode that takes no data; it fails where the update did not enter the mode (the current mode gives way to no
    /// request).
    pub(crate) fn enter_mode(&mut self, mode: GameMode) {
        self.set_game_mode(mode, true);
        self.update_game_mode(&mut NoHost);
        assert_eq!(
            self.game_mode_controller().mode(),
            mode,
            "the update did not enter the mode asked"
        );
    }
}

impl World {
    /// Whether the world's update runs this frame: the current mode runs the world (its slot +0x48, asked once a frame by
    /// `GameModeController::Update` at 0x00641FA8 for both `ClientAIMaster::Update` 0x0064A2D0 and
    /// `AIMaster::UpdateObjects` 0x0064B010), the game is not paused (`CClientExoApp::SetPaused` 0x005D6740 stops the world
    /// clocks) and no cutscene holds them (`SetWorldClocksStopped` 0x005D5540 from the cutscene mode's enter). The one
    /// gate every part of the world's update asks.
    pub fn world_runs(&self) -> bool {
        self.game_mode_controller().runs_world() && !self.world_held() && !self.paused()
    }
}

impl World {
    /// A mode asked for (`GameModeController::SetGameMode` 0x006414A0 with no data): the request filed
    /// ([`GameModeController::set_game_mode`]) and, for a base mode that turns saving off, the save proxy's flag
    /// cleared in the call (`SaveLoadProxy` +0x58 := 0 at 0x006416B6, `PublishSavingEnabled` 0x006CB6F0 at 0x006416C4).
    pub fn set_game_mode(&mut self, mode: GameMode, force: bool) {
        if self.game_mode_controller_mut().set_game_mode(mode, force, None) {
            self.interface_mut().saving_flag = false;
        }
    }

    /// The party picker's closing step has ended (`GameModePartyPicker::Update` 0x0076C720 sets +0x98, so `IsFinished`
    /// 0x0076AAB0 answers true): the controller's update takes the queue first, then the base request (`TakeRequest`
    /// 0x00640C60). A no-op in any other mode.
    pub fn finish_party_picker(&mut self) {
        if self.game_mode_controller().current == GameMode::PartyPicker {
            self.interface_mut().picker_finished = true;
        }
    }

    /// `ForScript_PlayMovie` (0x006DC680): with the no-movies byte set (+0x99, [`crate::gui::MovieMode::disabled`], the
    /// `JNZ` at 0x006DC6AD) nothing at all; else `name` queued where it is not empty (`QueueMovie` 0x006DC660, which the
    /// host plays and takes from [`crate::gui::Interface::movies`]), mode 10 filed unforced (the CALL at 0x006DC6D0), the
    /// movie's ducking event played (`ForScript_PlaySound("audio_categories/ducking/OnMovie", 0, 0, 0)`, the CALL at
    /// 0x006DC6FD), then the not-finished byte set (0x006DC713).
    pub fn play_movie(&mut self, name: &str) {
        if self.interface().movie.disabled {
            return;
        }
        if !name.is_empty() {
            self.interface_mut().movies.push(name.to_owned()); // QueueMovie 0x006DC660
        }
        self.set_game_mode(GameMode::Movie, false); // CALL 0x006DC6D0
        self.tell(crate::gui::sound::SoundRequest::Engine(crate::audio::ducking::ON_MOVIE)); // CALL 0x005BC7F0 at 0x006DC6FD
        self.interface_mut().movie.active = true; // MOV byte ptr [ESI + 0x84], 1 at 0x006DC713
    }

    /// `GameModeMovie::PlayStartupMovies` (0x006DC730) over the start-up list `names` the options give
    /// (`Options::startup_movies`, which has the `DisableIntroMovies` test): with the no-movies byte clear and a name in
    /// the list, the list's end goes back to the start menu (+0x98) and the mode is asked for with no name of its own
    /// (`PlayMovie("")`, the CALL at 0x006DC835), and the answer is true; else nothing, and false, so the caller goes to the
    /// start menu at once (`PlayStartupMoviesOrReturnToStartMenu` 0x005DD5A0). The names themselves are queued by the
    /// host, which plays them.
    pub fn play_startup_movies(&mut self, names: &[String]) -> bool {
        if self.interface().movie.disabled || names.is_empty() {
            return false;
        }
        self.interface_mut().movie.return_to_start_menu = true;
        self.play_movie("");
        true
    }

    /// `GUI::DragonAgeGUISystem::FinishFullScreenGUIForMode` (0x0060B200), character creation's branch, which the full
    /// screen's hide (`HideFullScreenGUIMessage` 0x0060B2E0) and the last pop (`PopGUIScreenMessage` 0x0060F270) run: in
    /// mode 11 (the test at 0x0060B214), with the save-game object and the hero's folder made
    /// (`SaveGame::CreateCharacterFolder` 0x00645FC0, the JZ at 0x0060B235: `character_folder`), the mode is finished
    /// (`MOV byte ptr [ECX + 0x86], 1` at 0x00719290, the JMP at 0x0060B241), so the controller's next update takes the
    /// queue first, else the base request (`TakeRequest` 0x00640C60). The paperdoll's portrait made again before it
    /// (`GameModeCharGen::RefreshPaperdoll` 0x00719490) is the host's. A no-op in any other mode, or where the folder
    /// was not made. Answers whether the mode was finished.
    pub fn finish_chargen(&mut self, character_folder: bool) -> bool {
        if self.game_mode_controller().current != GameMode::CharGen || !character_folder {
            return false;
        }
        self.interface_mut().chargen.finish();
        true
    }

    /// The gate of the current mode's take (`GameModeController::TakeRequest` 0x00640C60, the three slot calls at its
    /// loop head) with the queue as it stands: whether a request may be taken now.
    pub fn takes_request_now(&self) -> bool {
        self.take_gate(!self.game_mode_controller().requests.is_empty())
    }

    /// The take's gate with the queue empty (0x00640C80 with `VectorEmpty_Shift4` true at 0x00640CBA): whether the mode
    /// is taken from by its slots 10 and 11 alone (no mode, a base mode, finished), so the base request (+0x8C) may be
    /// taken (0x00640D17). An interruptible mode that is not finished takes only from the queue.
    pub fn takes_base_request_now(&self) -> bool {
        self.take_gate(false)
    }

    /// [`GameMode::take_request`] for the current mode with what its object answers for finished (slot +0x2C,
    /// [`Self::mode_finished`]) and interruptible (slot +0x30, [`Self::mode_interruptible`]), `stack_waiting` for the
    /// queue's state.
    fn take_gate(&self, stack_waiting: bool) -> bool {
        self.game_mode_controller()
            .current
            .take_request(self.mode_finished(), self.mode_interruptible(), stack_waiting)
    }
}

/// The cuts the scripts asked to load (LoadCutscene, [`World::ask_cutscene`]), each its name and its pairs of a tag and
/// an object, in the order asked, until the host reads them: the exe builds a cut's player inside the script's call,
/// the host here at its next reading (the cutscene mode's load in its frame, a conversation's deletion, a cut's end),
/// which a request waits for however many frames pass, a queue and not a message (plan-boundary §4: its reader does not
/// run before an area is shown). Dropped by a switch into the pregame mode or a load that is not a saved game's. One
/// resource of the Bevy world under [`World`] (#532), reached through [`World::cutscenes_asked`] and
/// [`World::cutscenes_asked_mut`]; a world moved in or a module unloaded brings its own.
#[derive(Debug, Clone, Default, PartialEq, bevy_ecs::resource::Resource)]
pub struct CutscenesAsked(pub Vec<(String, Vec<(String, u32)>)>);

impl World {
    /// A conversation asked for (`GameModeController::SetGameMode(4, 1, data)`, 0x006414A0): the request joins the queue
    /// with its conversation, and the controller's take hands it to the dialogue mode's `AcceptData` (0x0068FDA0,
    /// [`FrameHost::accept_conversation`]) once the current mode gives way to it.
    pub fn ask_conversation(&mut self, request: ConversationRequest) {
        self.game_mode_controller_mut().insert_request(crate::gui::ModeRequest {
            mode: GameMode::Dialog,
            force: true,
            data: Some(crate::gui::ModeData::Conversation(request)),
        });
    }

    /// A slideshow a script asked for (`ScriptCommand::BEGINSLIDESHOW` 0x0065DC30: `Create(-1, -1, name, 1)`, then its
    /// request filed): its conversation asked for, forced and owned by no one.
    pub fn ask_slideshow(&mut self) {
        if let Some(file) = self.interface_mut().slideshow.take() {
            self.ask_conversation(ConversationRequest {
                owner: OBJECT_INVALID,
                other: OBJECT_INVALID,
                tag: String::new(),
                file,
                forced: true,
            });
        }
    }

    /// The conversations asked and not yet started let go (a load, the start menu): their requests taken off the queue.
    pub fn drop_conversations(&mut self) {
        self.game_mode_controller_mut()
            .requests
            .retain(|r| !matches!(r.data, Some(crate::gui::ModeData::Conversation(_))));
    }

    /// A script's LoadCutscene (0x0066D3BF) asks for a cut to be loaded: the host reads it, and only a cut that loaded
    /// goes on to `Self::load_cutscene`'s request for mode 5 (the engine builds the player first, so a failed load asks for
    /// no mode and fires no event 60).
    pub fn ask_cutscene(&mut self, name: String, replacements: Vec<(String, u32)>) {
        self.cutscenes_asked_mut().push((name, replacements));
    }

    /// The cuts the scripts asked to load and the host has not yet read ([`CutscenesAsked`]), in the order asked.
    pub fn cutscenes_asked(&self) -> &[(String, Vec<(String, u32)>)] {
        &self.ecs().resource::<CutscenesAsked>().0
    }

    /// [`World::cutscenes_asked`], to take them.
    pub fn cutscenes_asked_mut(&mut self) -> &mut Vec<(String, Vec<(String, u32)>)> {
        &mut self.ecs_mut().resource_mut::<CutscenesAsked>().into_inner().0
    }

    /// A cutscene loaded (LoadCutscene, 0x0066D3BF: the player built, `SetGameMode(5, 1, data)`, the CALL at 0x0066D467):
    /// the request joins the queue with its cut, whatever the mode, and the controller's update takes it once the mode
    /// gives way to it, handing the cut to the cutscene mode as it is entered.
    pub fn load_cutscene(&mut self, name: String, replacements: Vec<(String, u32)>) {
        self.game_mode_controller_mut().insert_request(crate::gui::ModeRequest {
            mode: GameMode::Cutscene,
            force: true,
            data: Some(crate::gui::ModeData::Cutscene { name, replacements }),
        });
    }

    /// The walkers the dialogue mode's leave let go, for the host to set each one's wait to run out
    /// ([`crate::ai::in_way::Blocked::release`]).
    pub fn take_released_walkers(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.released_walkers)
    }

    /// `GameModeDialog::MarkFinished` (0x0068D810): the dialogue mode's finished byte (+0x2BC) set, which the mode's
    /// `IsFinished` (slot +0x2C, 0x00561A60) answers and the controller's take reads at its next update
    /// ([`Self::update_game_mode`]); the mode and its conversation stand until then. The function's other act, the camera
    /// partner's fade set to 1 (`CCObject::SetFade`), is the host's picture. Answers whether the mode is the dialogue's:
    /// in any other mode there is no such mode object and nothing is set.
    pub fn mark_dialogue_finished(&mut self) -> bool {
        let dialog = self.game_mode_controller().current == GameMode::Dialog;
        if dialog {
            self.modes.dialog.finished = true;
        }
        dialog
    }

    /// `GameModeCutscene::MarkFinished` (0x00691F40): the cutscene mode's finished byte (+0xCC) set, which the mode's
    /// `IsFinished` (slot +0x2C, 0x006922D0) answers, so the controller's next update takes the queue first, else the
    /// base request (`TakeRequest` 0x00640C60); the mode stands until then, and its leave (0x00692450) runs the cut's end
    /// script ([`FrameHost::end_cutscene`]). The camera pose the function stores into the rig is the host's. Answers
    /// whether the mode is the cutscene's: in any other mode nothing is set.
    pub fn mark_cutscene_finished(&mut self) -> bool {
        let cutscene = self.game_mode_controller().current == GameMode::Cutscene;
        if cutscene {
            self.conversation_state_mut().cutscene_mode.mark_finished();
        }
        cutscene
    }

    /// A full-screen screen is opened: `SetFullScreenGUIMessage` (0x0060B260) asks `SetGameMode(3, 0, 0)`, a queued
    /// request the controller's update takes where the current mode gives way to one; `GetGameMode` answers 3 and
    /// event 60 goes to the module once `GameModeGUI::Enter` (0x007187D0) has run, which keeps the pause it finds and
    /// pauses the game. A second screen while the mode is 3 asks nothing here (the exe's unforced request for the
    /// current mode is dropped by the take, 0x00640D45).
    pub fn ask_gui_mode(&mut self) {
        if self.game_mode_controller().current == GameMode::Gui {
            return;
        }
        self.set_game_mode(GameMode::Gui, false);
    }

    /// `GameModeGUI::SetFinished` (0x00717BA0), which `HideFullScreenGUIMessage`'s clean-up calls once the last
    /// full-screen screen is closed: the mode's finished attribute set, which `IsFinished` (0x00718730) answers and
    /// `IsInterruptible` (0x00718740) answers the reverse of, so the controller's next update takes the queue first,
    /// else the base request, and `GameModeGUI::Leave` (0x007188C0) runs, unpausing the game unless it was paused when
    /// the mode was entered. Nothing in any other mode (a conversation, a cutscene or a load took the mode from the
    /// screen: that leave has been made). Answers whether the mode was the GUI's.
    pub fn finish_gui_mode(&mut self) -> bool {
        if self.game_mode_controller().current != GameMode::Gui {
            return false;
        }
        self.modes.gui.finished = true;
        true
    }

    /// `GameMode::IsFinished` (slot +0x2C) of the current mode, each mode's own byte: the full-screen GUI's finished
    /// attribute (0x00718730), the dialogue's +0x2BC (0x00561A60), the cutscene's +0xCC (0x006922D0), the movie's
    /// playing byte +0x84 clear (0x006DC3A0), character creation's +0x86 (0x00719250), the party picker's +0x98
    /// (0x0076AAB0), the loading state's active byte clear (0x006C51E0). The other modes answer false, and with no mode
    /// there is no object to ask.
    pub fn mode_finished(&self) -> bool {
        let ui = self.interface();
        match self.game_mode_controller().current {
            GameMode::Gui => self.modes.gui.finished,
            GameMode::Dialog => self.modes.dialog.finished,
            GameMode::Cutscene => self.conversation_state().cutscene_mode.is_finished(),
            GameMode::Movie => !ui.movie.active,
            GameMode::CharGen => ui.chargen.finished,
            GameMode::PartyPicker => ui.picker_finished,
            GameMode::Loading => ui.loading.is_finished(),
            _ => false,
        }
    }

    /// `GameMode::IsInterruptible` (slot +0x30) of the current mode: the full-screen GUI until it is finished
    /// (0x00718740), the front end always, character creation while its finished byte is clear (`CMP byte [ECX+0x86],
    /// AL` / `SETZ AL` at 0x00719262), the loading mode by its byte +0x148 (0x006C58C0); no other mode.
    pub fn mode_interruptible(&self) -> bool {
        let ui = self.interface();
        match self.game_mode_controller().current {
            GameMode::Gui => !self.modes.gui.finished,
            GameMode::Pregame => true,
            GameMode::CharGen => ui.chargen.is_interruptible(),
            GameMode::Loading => ui.loading.is_interruptible(),
            _ => false,
        }
    }

    /// Whether the dialogue mode is finished and its leave not yet made (`GameModeDialog` +0x2BC, asked of the mode
    /// while it is current).
    pub fn dialogue_finished(&self) -> bool {
        self.modes.dialog.finished && self.game_mode_controller().current == GameMode::Dialog
    }

    /// The controller's one switch of an update (`GameModeController::Update` 0x00641F90: the CALL to `SwitchMode`
    /// 0x00641D30 at 0x00641F9A, before the world's gate is asked), `host` holding the modes' parts the leave and the
    /// enter call on: where the current mode gives way to a request (no mode, a base mode, a finished mode, or an
    /// interruptible one with the queue not empty: the three slot calls at the take's loop head), the take
    /// (`TakeRequest` 0x00640C60) is made and what it yields entered. It is the one place a mode changes. Answers the switch
    /// made, if any: a forced re-entry of the current mode is one, which comparing the mode before and after would miss.
    pub fn update_game_mode(&mut self, host: &mut dyn FrameHost) -> Option<Switch> {
        if self.takes_request_now() {
            self.take_and_switch(host)
        } else {
            None
        }
    }

    /// Whether the take's gate is open with the queue empty (`TakeRequest` 0x00640C60, 0x00640C80..0x00640CC1 with no
    /// request waiting): no mode, a base mode, or the mode finished by its own answer ([`Self::mode_finished`]).
    fn base_request_open(&self) -> bool {
        self.takes_base_request_now()
    }

    /// `GameModeController::TakeRequest` (0x00640C60) and the switch to what it took: the oldest request on the queue
    /// (the back popped at 0x00640D0F), else the base request (+0x8C), which is not cleared. A request for the current
    /// mode, not forced, is dropped: from the queue the take goes on to the next (0x00640C80), from the base request it
    /// ends with no switch (0x00640D86). A data mode's request with no data ends the take with no switch (0x00640DB4). A
    /// data mode is asked to accept the data before anything is left (`AcceptData`, slot +0x14, the CALL at 0x00640DC6):
    /// a refusal drops the request and the next is tried.
    ///
    /// The gate is asked again before the base request: where only the queue opened it (an interruptible mode, not
    /// finished) a take whose requests were all dropped ends with nothing taken (0x00640CC1 to 0x00640D86, false at
    /// 0x00640E2B) and the base request waits. Answers the switch made, if any.
    fn take_and_switch(&mut self, host: &mut dyn FrameHost) -> Option<Switch> {
        loop {
            let Some(request) = self.game_mode_controller_mut().requests.pop_front() else {
                if !self.base_request_open() {
                    return None;
                }
                let base = self.game_mode_controller().base_mode;
                // A forced request for the current mode is taken all the same (0x00640D3E); an unforced one is dropped
                // (0x00640D45). The request keeps its mode; its force word is zeroed by the switch (0x00641EB7).
                let taken = base != self.game_mode_controller().current || self.game_mode_controller().base_force;
                if taken {
                    return self.switch_taken(base, true, host, true);
                }
                return None;
            };
            if !request.force && request.mode == self.game_mode_controller().current {
                continue;
            }
            if request.mode.takes_request_data() && request.data.is_none() {
                return None;
            }
            if !self.accept_data(request.data, host) {
                continue;
            }
            return self.switch_taken(request.mode, request.force, host, false);
        }
    }

    /// The mode's `AcceptData` (slot +0x14) for a request's data, before the old mode is left: a conversation's is the
    /// dialogue mode's (0x0068FDA0, the host's [`FrameHost::accept_conversation`]); a cutscene's is its player, which the
    /// cutscene mode keeps for its enter (`GameModeCutsceneData::Create` 0x00692150 built it, so a cut that failed to load
    /// asks for no mode: [`Self::ask_cutscene`]); a load's is the loading mode's ([`Self::accept_loading`]). Answers
    /// whether the data was accepted.
    fn accept_data(&mut self, data: Option<crate::gui::ModeData>, host: &mut dyn FrameHost) -> bool {
        match data {
            Some(crate::gui::ModeData::Loading(request)) => self.accept_loading(request),
            Some(crate::gui::ModeData::Conversation(conversation)) => host.accept_conversation(self, conversation),
            Some(crate::gui::ModeData::Cutscene { name, replacements }) => {
                self.conversation_state_mut().cutscene_mode.accept(
                    crate::conversation::cutscene::cutscene_mode::CutsceneRequest {
                        name,
                        pairs: replacements,
                    },
                );
                true
            }
            None => true,
        }
    }

    /// The second `TakeRequest` of a switch whose first request came from the base request (0x00641DB7, 0x00641DC6, the
    /// CALL to `TakeRequest` 0x00640C60 at 0x00641DE9): after the old mode's leave, a request the leave queued (a
    /// conversation's end action loading a cut, a cut's end script asking for a conversation) replaces the base
    /// request. The take is the same one: the oldest on the queue, a request for the mode being left unforced dropped, a
    /// data mode's request with no data ending the take, its data accepted before the enter. Answers what the queue gave
    /// ([`SecondTake`]), or `None` where every request was dropped: the take's fall to the base request is
    /// [`Self::switch_taken`]'s.
    fn second_take(&mut self, old: GameMode, host: &mut dyn FrameHost) -> Option<SecondTake> {
        while let Some(request) = self.game_mode_controller_mut().requests.pop_front() {
            if !request.force && request.mode == old {
                continue;
            }
            // The same take (0x00640C60): a data mode's request with no data ends it with 0, so the first request stands
            // (0x00641DF0) and, the second take having read the queue, the base request's force word is left (0x00641EB0).
            if request.mode.takes_request_data() && request.data.is_none() {
                return Some(SecondTake::Ended);
            }
            if !self.accept_data(request.data, host) {
                continue;
            }
            return Some(SecondTake::Request(request.mode));
        }
        None
    }

    /// Whether a request for `mode` would wait rather than be taken now: the current mode takes none of that kind (a
    /// script's cutscene takes no request until it ends, a conversation none until it is over).
    pub fn mode_request_waits(&self, mode: GameMode) -> bool {
        match self.game_mode_controller().current {
            // A cut takes no request at all while it plays: the take (0x00640C60) waits for +0xCC (`IsFinished`
            // 0x006922D0). A movie's mode is the same (`IsFinished` 0x006DC3A0).
            GameMode::Cutscene | GameMode::Movie => true,
            // The party picker (slot 10 and slot 12 the false stub, slot 11 `IsFinished` 0x0076AAB0 reads the byte +0x98)
            // takes no request until the closing step has set it.
            GameMode::PartyPicker => !self.interface().picker_finished,
            // The loading mode takes a request only once the load is finished, or while interruptible with a request on
            // the queue (`TakeRequest` 0x00640C60: the three slot calls at its loop head); the request asked for goes on
            // that queue, so an interruptible load takes it.
            GameMode::Loading => {
                let flags = self.interface().loading;
                !GameMode::Loading.take_request(flags.is_finished(), flags.is_interruptible(), true)
            }
            GameMode::Dialog => mode != GameMode::Dialog,
            _ => false,
        }
    }

    /// The switch's body (`GameModeController::SwitchMode` 0x00641D30 from 0x00641DA4 on), for a request the take made,
    /// `from_base` where it came from the base request rather than the queue:
    /// 1. the mode left recorded (+0x88, 0x00641DA4) and the old mode's leave ([`Self::leave_game_mode`], 0x00641DB0);
    /// 2. for a base request, a request the leave queued replaces it ([`Self::second_take`], 0x00641DE9), else the base
    ///    request as the leave left it, and the base force word zeroed (0x00641EB7);
    /// 3. the mode stored (+0x78, 0x00641E2C), the rig's behaviours cleared (`ClearBehaviours` 0x006C4410 at 0x00641E7E:
    ///    the host's rig, cleared as the switch is published, [`publish_switch`]) and the new mode's enter
    ///    ([`Self::enter_game_mode`], 0x00641E8B); no mode (-1) has neither ([`GameMode::has_enter`]);
    /// 4. the queue cleared for the front end and a load not a save (`ClearRequests` 0x00641EAB), the cuts asked and not
    ///    yet read with it;
    /// 5. the interface told (`OnGameModeChanged` 0x0060BC60 at 0x00641ED4);
    /// 6. the module's script run at once with event 60 (`AIMaster::DeliverNow` 0x0064AD80 at 0x00641F72).
    ///
    /// Answers the switch made (none for an unforced request for the current mode).
    fn switch_taken(
        &mut self,
        mode: GameMode,
        force: bool,
        host: &mut dyn FrameHost,
        from_base: bool,
    ) -> Option<Switch> {
        let old = self.game_mode_controller().current;
        if old == mode && !force {
            return None;
        }
        self.game_mode_controller_mut().previous = old;
        self.leave_game_mode(old, host);
        let mut mode = mode;
        // A request from the base request with the queue not empty once the old mode has left is replaced by a second take
        // (0x00641DB7, 0x00641DC6, 0x00641DF0). The base force word (+0x94) is zeroed only where the request that stands
        // came from the base request: the second take rewrites the from-the-queue byte the switch tests (0x00641EB0), so a
        // request from the queue that replaces the first leaves the word as it was.
        let queue_waiting = from_base && !self.game_mode_controller().requests.is_empty(); // 0x00641DC6
        let second = if queue_waiting {
            self.second_take(old, host)
        } else {
            None
        };
        match second {
            Some(SecondTake::Request(second_mode)) => mode = second_mode,
            Some(SecondTake::Ended) => {}
            None if from_base => {
                // A second take whose queued requests were all dropped ends at the base request as the leave left it
                // (`TakeRequest` 0x00640C60: 0x00640D17, taken where forced or not the mode being left, 0x00640D3E,
                // 0x00640D45), and that request replaces the first (0x00641DF2); one dropped there leaves the first.
                if queue_waiting && self.base_request_open() {
                    let base = self.game_mode_controller().base_mode;
                    if base != old || self.game_mode_controller().base_force {
                        mode = base;
                    }
                }
                self.game_mode_controller_mut().base_force = false; // 0x00641EB7
            }
            None => {}
        }
        self.game_mode_controller_mut().current = mode;
        self.enter_game_mode(mode, old, host);
        let save = crate::gui::mode_effects::LoadKind::Save as i32;
        if mode == GameMode::Pregame || (mode == GameMode::Loading && self.interface().loading_kind != save) {
            self.game_mode_controller_mut().requests.clear();
            self.cutscenes_asked_mut().clear();
        }
        self.interface_mut().on_game_mode_changed(mode);
        let switch = Switch {
            entered: mode,
            left: old,
        };
        if self.module == OBJECT_INVALID {
            return Some(switch);
        }
        let mut event = EventData::new(GAMEMODE_CHANGE);
        event.target = self.module;
        event.creator = self.module;
        event.data.set_objects(vec![self.module]);
        event.data.set_ints(vec![mode as i32, old as i32]);
        let module = self.module;
        self.deliver_now(module, event, None); // AIMaster::DeliverNow, CALL at 0x00641F72
        Some(switch)
    }
}

/// The dialogue mode's leave with what a stopped conversation does inside it: the closure run once, where the leave
/// deletes the conversation ([`World::leave_dialogue_with`]).
#[cfg(test)]
struct DuringLeave<F>(Option<F>);

#[cfg(test)]
impl<F: FnOnce(&mut World)> FrameHost for DuringLeave<F> {
    fn delete_conversation(&mut self, world: &mut World) {
        if let Some(during_leave) = self.0.take() {
            during_leave(world);
        }
    }
}

/// The host's calls of before the controller's update owned every switch, for the tests written against them: each is
/// the request filed or the fact reported, then the controller's update.
#[cfg(test)]
impl World {
    /// The dialogue mode finished and left by the controller's update: `during_leave` runs where the dialogue mode's
    /// leave (`GameModeDialog::Leave` 0x006910D0) deletes the conversation, after the hostiles' reactivation and while the
    /// mode is still 4, before the next mode's enter and its event 60. Where the mode is no longer 4 it runs all the same,
    /// once.
    pub(crate) fn leave_dialogue_with(&mut self, during_leave: impl FnOnce(&mut World)) {
        let mut leave = DuringLeave(Some(during_leave));
        if self.mark_dialogue_finished() {
            self.update_game_mode(&mut leave);
        }
        leave.delete_conversation(self);
    }

    /// The host's general call as the tests written against it make it: under a mode that holds its requests, a forced
    /// base request is the host's word that the mode is over; otherwise the mode is entered at once, with no data.
    pub(crate) fn switch_mode_at_once(&mut self, mode: GameMode, force: bool) {
        self.switch_mode_at_once_with(mode, force, &mut NoHost);
    }

    /// [`Self::switch_mode_at_once`] with `host` handed to the switch it makes.
    pub(crate) fn switch_mode_at_once_with(&mut self, mode: GameMode, force: bool, host: &mut dyn FrameHost) {
        if mode == GameMode::Invalid {
            self.game_mode_controller_mut().base_mode = mode;
            return;
        }
        if matches!(mode, GameMode::Combat | GameMode::Dead) {
            self.interface_mut().saving_flag = false;
        }
        if matches!(
            self.game_mode_controller().current,
            GameMode::Cutscene | GameMode::Movie
        ) {
            if !mode.is_base() {
                self.request(mode, force);
                return;
            }
            if !force {
                self.game_mode_controller_mut().base_mode = mode;
            } else if self.game_mode_controller().current == GameMode::Cutscene {
                self.leave_cutscene();
            } else {
                self.leave_movie();
            }
            return;
        }
        let waits = self.game_mode_controller().current == GameMode::Loading && self.mode_request_waits(mode);
        if waits {
            if !mode.is_base() {
                self.request(mode, force);
            } else {
                self.game_mode_controller_mut().base_mode = mode;
                if force {
                    self.interface_mut().loading.active = false;
                    self.take_and_switch(host);
                }
            }
            return;
        }
        if self.game_mode_controller().current == GameMode::Dialog {
            if !mode.is_base() {
                self.request(mode, force);
            } else if force {
                self.leave_dialogue();
            } else {
                self.game_mode_controller_mut().base_mode = mode;
            }
            return;
        }
        if mode.is_base() {
            self.game_mode_controller_mut().base_mode = mode;
            if self.game_mode_controller().current == GameMode::Gui {
                return;
            }
        }
        self.switch_taken(mode, force, host, false);
    }

    /// A stack mode's request filed on the controller's queue (0x00641220): it waits for the current mode's take.
    fn request(&mut self, mode: GameMode, force: bool) {
        self.game_mode_controller_mut()
            .requests
            .push_back(crate::gui::ModeRequest {
                mode,
                force,
                data: None,
            });
    }

    pub(crate) fn leave_cutscene(&mut self) {
        if self.mark_cutscene_finished() {
            self.update_game_mode(&mut NoHost);
        }
    }

    pub(crate) fn leave_dialogue(&mut self) {
        self.leave_dialogue_with(|_| {});
    }

    pub(crate) fn leave_movie(&mut self) {
        if self.game_mode_controller().current == GameMode::Movie {
            self.interface_mut().movie.finish();
            self.update_game_mode(&mut NoHost);
        }
    }

    /// The GUI mode asked for over a game paused as `paused` says, and entered by the controller's update.
    pub(crate) fn enter_gui_mode(&mut self, paused: bool) {
        if self.game_mode_controller().current != GameMode::Gui {
            self.set_paused(paused);
        }
        self.ask_gui_mode();
        self.update_game_mode(&mut NoHost);
    }

    /// The GUI mode finished and left by the controller's update: answers whether its leave unpaused the game.
    pub(crate) fn leave_gui_mode(&mut self) -> bool {
        let paused = self.paused();
        self.finish_gui_mode();
        self.update_game_mode(&mut NoHost);
        paused && !self.paused()
    }

    /// The loading mode entered at `kind` as a load of that kind enters it: the request of its family filed and taken by
    /// the controller's update (a saved game's for 2, a new game's for 8, a manual save of slot 1 for 3, a transition for
    /// the rest), then, for a kind no request carries (4, 5 and 6: a transition's routine sets them), the kind set.
    pub(crate) fn begin_loading(&mut self, kind: i32) {
        use crate::game_modes::game_mode_loading::LoadingRequest;
        use crate::gui::mode_effects::LoadKind;
        let request = match LoadKind::from_i32(kind) {
            Some(LoadKind::GameLoad) => LoadingRequest::Game { from_save: true },
            Some(LoadKind::NewGame) => LoadingRequest::Game { from_save: false },
            Some(LoadKind::Save) => LoadingRequest::Save(crate::save::ask::SaveAsked {
                kind: crate::save::ask::SaveKind::Manual,
                slot: 1,
                description: String::new(),
            }),
            _ => LoadingRequest::AreaTransition(Default::default()),
        };
        let carried = request.kind() as i32;
        self.game_mode_controller_mut().set_game_mode(
            GameMode::Loading,
            true,
            Some(crate::gui::ModeData::Loading(request)),
        );
        self.update_game_mode(&mut NoHost);
        assert_eq!(
            self.game_mode_controller().mode(),
            GameMode::Loading,
            "the load was taken"
        );
        if carried != kind {
            self.set_load_kind(kind);
        }
    }
}
