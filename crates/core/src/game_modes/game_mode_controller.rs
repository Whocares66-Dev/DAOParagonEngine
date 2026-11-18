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
    /// The client pass (`ClientAIMaster::Update` 0x0064A2D0), in a mode that runs the world.
    fn client_pass(&mut self, _world: &mut World) {}
    /// The world's update (`AIMaster::UpdateObjects` 0x0064B010), after the client pass, in a mode that runs the world.
    fn update_objects(&mut self, _world: &mut World) {}
    /// The current mode's update (its slot 8), `dt` the frame's seconds.
    fn mode_update(&mut self, _world: &mut World, _dt: f32) {}
    /// The game's tables, which a conversation's and a cut's enter ask of each placeable of the area: its slot 0x94
    /// (`CCPlaceable::ShouldShowInteractiveEffect` 0x0074E940) reads its state's primary action from the placeable state
    /// table (`GameModes::ClearType2EffectVisualsInArea` 0x007F2FF0). A host with no tables has every placeable answer
    /// false there, so no placeable's marker is stopped.
    fn data(&self) -> Option<&dyn crate::world::game::Data> {
        None
    }
}

/// A host with nothing of its own: no conversation to delete, no pass to run.
pub struct NoHost;

impl FrameHost for NoHost {}

pub const GAMEMODE_CHANGE: i32 = 60;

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
/// ([`World::game_mode_controller_update`]). The thirteen mode objects of its table (+0x58) are [`GameMode`]'s
/// answers and the modes' own state; the camera rig (+0x5C), the explore camera controller (+0x60) and the roof fade
/// (+0xB0) are the camera's and the host's. The three words the switch stores beside the mode (+0x7C the mode the
/// request was filed in, +0x80 its force, +0x84 zeroed at each switch, 0x00641E2C to 0x00641E4C) are read by the
/// copy constructor 0x00641050 alone and are not held.
#[derive(Clone, Debug)]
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
            self.game_mode_controller.mode(),
            mode,
            "the update did not enter the mode asked"
        );
    }
}

impl World {
    /// A mode asked for (`GameModeController::SetGameMode` 0x006414A0 with no data): the request filed
    /// ([`GameModeController::set_game_mode`]) and, for a base mode that turns saving off, the save proxy's flag
    /// cleared in the call (`SaveLoadProxy` +0x58 := 0 at 0x006416B6, `PublishSavingEnabled` 0x006CB6F0 at 0x006416C4).
    pub fn set_game_mode(&mut self, mode: GameMode, force: bool) {
        if self.game_mode_controller.set_game_mode(mode, force, None) {
            self.interface.saving_flag = false;
        }
    }

    /// The party picker's closing step has ended (`GameModePartyPicker::Update` 0x0076C720 sets +0x98, so `IsFinished`
    /// 0x0076AAB0 answers true): the controller's update takes the queue first, then the base request (`TakeRequest`
    /// 0x00640C60). A no-op in any other mode.
    pub fn finish_party_picker(&mut self) {
        if self.game_mode_controller.current == GameMode::PartyPicker {
            self.interface.picker_finished = true;
        }
    }

    /// `ForScript_PlayMovie`'s request (0x006DC680): mode 10 filed unforced (the CALL at 0x006DC6D0), the movie's
    /// ducking event played (`ForScript_PlaySound("audio_categories/ducking/OnMovie", 0, 0, 0)`, the CALL at
    /// 0x006DC6FD), then the not-finished byte set (0x006DC713). The name's queueing (`QueueMovie` 0x006DC660, before
    /// all of it) is the caller's. Left: the no-movies byte (+0x99, the `JNZ` at 0x006DC6AD past all of it), which only
    /// the mode's constructor writes, from ClientOptions+0x6C4 (0x006DC62D), an offset no other code of the exe names.
    pub fn play_movie(&mut self) {
        self.set_game_mode(GameMode::Movie, false); // CALL 0x006DC6D0
        self.interface
            .sounds
            .push(crate::gui::sound::SoundRequest::Engine(crate::audio::ducking::ON_MOVIE)); // CALL 0x005BC7F0 at 0x006DC6FD
        self.interface.movie.active = true; // MOV byte ptr [ESI + 0x84], 1 at 0x006DC713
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
        if self.game_mode_controller.current != GameMode::CharGen || !character_folder {
            return false;
        }
        self.interface.chargen.finish();
        true
    }

    /// The gate of the current mode's take (`GameModeController::TakeRequest` 0x00640C60, the three slot calls at its
    /// loop head) with the queue as it stands: whether a request may be taken now.
    pub fn takes_request_now(&self) -> bool {
        self.take_gate(!self.game_mode_controller.requests.is_empty())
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
        self.game_mode_controller
            .current
            .take_request(self.mode_finished(), self.mode_interruptible(), stack_waiting)
    }

    /// Whether the world's update runs this frame: the current mode runs the world (its slot +0x48, asked once a frame by
    /// `GameModeController::Update` at 0x00641FA8 for both `ClientAIMaster::Update` 0x0064A2D0 and
    /// `AIMaster::UpdateObjects` 0x0064B010), the game is not paused (`CClientExoApp::SetPaused` 0x005D6740 stops the world
    /// clocks) and no cutscene holds them (`SetWorldClocksStopped` 0x005D5540 from the cutscene mode's enter). The one
    /// gate every part of the world's update asks.
    pub fn world_runs(&self) -> bool {
        self.game_mode_controller.runs_world() && !self.world_held() && !self.paused()
    }
}

impl World {
    /// A conversation asked for (`GameModeController::SetGameMode(4, 1, data)`, 0x006414A0): the request joins the queue
    /// with its conversation, and the controller's take hands it to the dialogue mode's `AcceptData` (0x0068FDA0,
    /// [`FrameHost::accept_conversation`]) once the current mode gives way to it.
    pub fn ask_conversation(&mut self, request: ConversationRequest) {
        self.game_mode_controller.insert_request(crate::gui::ModeRequest {
            mode: GameMode::Dialog,
            force: true,
            data: Some(crate::gui::ModeData::Conversation(request)),
        });
    }

    /// A slideshow a script asked for (`ScriptCommand::BEGINSLIDESHOW` 0x0065DC30: `Create(-1, -1, name, 1)`, then its
    /// request filed): its conversation asked for, forced and owned by no one.
    pub fn ask_slideshow(&mut self) {
        if let Some(file) = self.interface.slideshow.take() {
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
        self.game_mode_controller
            .requests
            .retain(|r| !matches!(r.data, Some(crate::gui::ModeData::Conversation(_))));
    }

    /// A script's LoadCutscene (0x0066D3BF) asks for a cut to be loaded: the host reads it, and only a cut that loaded
    /// goes on to `Self::load_cutscene`'s request for mode 5 (the engine builds the player first, so a failed load asks for
    /// no mode and fires no event 60).
    pub fn ask_cutscene(&mut self, name: String, replacements: Vec<(String, u32)>) {
        self.cutscenes_asked.push((name, replacements));
    }

    /// A cutscene loaded (LoadCutscene, 0x0066D3BF: the player built, `SetGameMode(5, 1, data)`, the CALL at 0x0066D467):
    /// the request joins the queue with its cut, whatever the mode, and the controller's update takes it once the mode
    /// gives way to it, handing the cut to the cutscene mode as it is entered.
    pub fn load_cutscene(&mut self, name: String, replacements: Vec<(String, u32)>) {
        self.game_mode_controller.insert_request(crate::gui::ModeRequest {
            mode: GameMode::Cutscene,
            force: true,
            data: Some(crate::gui::ModeData::Cutscene { name, replacements }),
        });
    }

    /// Whether a dialogue or cutscene mode has been entered since the last call (`CCParty::RemoveMembersAreaEntries`
    /// 0x006300B0 at `GameModeDialog::Enter` 0x0068FE40 and `GameModeCutscene::Enter` 0x00692980): the host then lets the
    /// party's members' area slots go ([`crate::game::move_marker::AreaSlots::remove_members_area_entries`]).
    pub fn take_area_entries_released(&mut self) -> bool {
        std::mem::take(&mut self.area_entries_released)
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
        let dialog = self.game_mode_controller.current == GameMode::Dialog;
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
        let cutscene = self.game_mode_controller.current == GameMode::Cutscene;
        if cutscene {
            self.cutscene_mode.mark_finished();
        }
        cutscene
    }

    /// A full-screen screen is opened: `SetFullScreenGUIMessage` (0x0060B260) asks `SetGameMode(3, 0, 0)`, a queued
    /// request the controller's update takes where the current mode gives way to one; `GetGameMode` answers 3 and
    /// event 60 goes to the module once `GameModeGUI::Enter` (0x007187D0) has run, which keeps the pause it finds and
    /// pauses the game. A second screen while the mode is 3 asks nothing here (the exe's unforced request for the
    /// current mode is dropped by the take, 0x00640D45).
    pub fn ask_gui_mode(&mut self) {
        if self.game_mode_controller.current == GameMode::Gui {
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
        if self.game_mode_controller.current != GameMode::Gui {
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
        let ui = &self.interface;
        match self.game_mode_controller.current {
            GameMode::Gui => self.modes.gui.finished,
            GameMode::Dialog => self.modes.dialog.finished,
            GameMode::Cutscene => self.cutscene_mode.is_finished(),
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
        let ui = &self.interface;
        match self.game_mode_controller.current {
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
        self.modes.dialog.finished && self.game_mode_controller.current == GameMode::Dialog
    }

    /// The controller's one switch of an update (`GameModeController::Update` 0x00641F90: the CALL to `SwitchMode`
    /// 0x00641D30 at 0x00641F9A, before the world's gate is asked), `host` holding the modes' parts the leave and the
    /// enter call on: where the current mode gives way to a request (no mode, a base mode, a finished mode, or an
    /// interruptible one with the queue not empty: the three slot calls at the take's loop head), the take
    /// (`TakeRequest` 0x00640C60) is made and what it yields entered. It is the one place a mode changes.
    pub fn update_game_mode(&mut self, host: &mut dyn FrameHost) {
        if self.takes_request_now() {
            self.take_and_switch(host);
        }
    }

    /// `GameModeController::Update` (0x00641F90), one frame of the mode machine in the exe's order: the switch
    /// ([`Self::update_game_mode`]); then, where the mode entered runs the world (its slot +0x48, 0x00641FA8,
    /// [`GameMode::runs_world`]), the client pass and after it the world's update; then the mode's own update. With no
    /// mode (-1) there is no mode object: no pass and no update. The passes and the modes' updates are the host's
    /// ([`FrameHost`]). The roof fade the exe advances last (+0xB0, 0x00641FF5) is advanced by the host with its picture.
    pub fn game_mode_controller_update(&mut self, host: &mut dyn FrameHost, dt: f32) {
        self.update_game_mode(host);
        if self.game_mode_controller.current == GameMode::Invalid {
            return;
        }
        if self.game_mode_controller.current.runs_world() {
            host.client_pass(self);
            host.update_objects(self);
        }
        if self.game_mode_controller.current == GameMode::Loading {
            self.update_loading_mode();
        }
        host.mode_update(self, dt);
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
    /// 0x00640E2B) and the base request waits.
    fn take_and_switch(&mut self, host: &mut dyn FrameHost) {
        loop {
            let Some(request) = self.game_mode_controller.requests.pop_front() else {
                if !self.base_request_open() {
                    return;
                }
                let base = self.game_mode_controller.base_mode;
                // A forced request for the current mode is taken all the same (0x00640D3E); an unforced one is dropped
                // (0x00640D45). The request keeps its mode; its force word is zeroed by the switch (0x00641EB7).
                let taken = base != self.game_mode_controller.current || self.game_mode_controller.base_force;
                if taken {
                    self.switch_taken(base, true, host, true);
                }
                return;
            };
            if !request.force && request.mode == self.game_mode_controller.current {
                continue;
            }
            if request.mode.takes_request_data() && request.data.is_none() {
                return;
            }
            if !self.accept_data(request.data, host) {
                continue;
            }
            self.switch_taken(request.mode, request.force, host, false);
            return;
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
                self.cutscene_mode
                    .accept(crate::conversation::cutscene::cutscene_mode::CutsceneRequest {
                        name,
                        pairs: replacements,
                    });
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
        while let Some(request) = self.game_mode_controller.requests.pop_front() {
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
        match self.game_mode_controller.current {
            // A cut takes no request at all while it plays: the take (0x00640C60) waits for +0xCC (`IsFinished`
            // 0x006922D0). A movie's mode is the same (`IsFinished` 0x006DC3A0).
            GameMode::Cutscene | GameMode::Movie => true,
            // The party picker (slot 10 and slot 12 the false stub, slot 11 `IsFinished` 0x0076AAB0 reads the byte +0x98)
            // takes no request until the closing step has set it.
            GameMode::PartyPicker => !self.interface.picker_finished,
            // The loading mode takes a request only once the load is finished, or while interruptible with a request on
            // the queue (`TakeRequest` 0x00640C60: the three slot calls at its loop head); the request asked for goes on
            // that queue, so an interruptible load takes it.
            GameMode::Loading => {
                let flags = self.interface.loading;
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
    /// 3. the mode stored (+0x78, 0x00641E2C), the rig's behaviours cleared (`ClearBehaviours` 0x006C4410 at 0x00641E7E)
    ///    and the new mode's enter ([`Self::enter_game_mode`], 0x00641E8B); no mode (-1) has no enter;
    /// 4. the queue cleared for the front end and a load not a save (`ClearRequests` 0x00641EAB), the cuts asked and not
    ///    yet read with it;
    /// 5. the interface told (`OnGameModeChanged` 0x0060BC60 at 0x00641ED4);
    /// 6. the module's script run at once with event 60 (`AIMaster::DeliverNow` 0x0064AD80 at 0x00641F72).
    fn switch_taken(&mut self, mode: GameMode, force: bool, host: &mut dyn FrameHost, from_base: bool) {
        let old = self.game_mode_controller.current;
        if old == mode && !force {
            return;
        }
        self.game_mode_controller.previous = old;
        self.leave_game_mode(old, host);
        let mut mode = mode;
        // A request from the base request with the queue not empty once the old mode has left is replaced by a second take
        // (0x00641DB7, 0x00641DC6, 0x00641DF0). The base force word (+0x94) is zeroed only where the request that stands
        // came from the base request: the second take rewrites the from-the-queue byte the switch tests (0x00641EB0), so a
        // request from the queue that replaces the first leaves the word as it was.
        let queue_waiting = from_base && !self.game_mode_controller.requests.is_empty(); // 0x00641DC6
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
                    let base = self.game_mode_controller.base_mode;
                    if base != old || self.game_mode_controller.base_force {
                        mode = base;
                    }
                }
                self.game_mode_controller.base_force = false; // 0x00641EB7
            }
            None => {}
        }
        self.game_mode_controller.current = mode;
        if mode != GameMode::Invalid {
            self.interface.rig_cleared = true;
        }
        self.enter_game_mode(mode, old, host);
        let save = crate::gui::mode_effects::LoadKind::Save as i32;
        if mode == GameMode::Pregame || (mode == GameMode::Loading && self.interface.loading_kind != save) {
            self.game_mode_controller.requests.clear();
            self.cutscenes_asked.clear();
        }
        self.interface.on_game_mode_changed(mode);
        if self.module == OBJECT_INVALID {
            return;
        }
        let mut event = EventData::new(GAMEMODE_CHANGE);
        event.target = self.module;
        event.creator = self.module;
        event.objects = vec![self.module];
        event.ints = vec![mode as i32, old as i32];
        let module = self.module;
        self.deliver_now(module, event, None); // AIMaster::DeliverNow, CALL at 0x00641F72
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
            self.game_mode_controller.base_mode = mode;
            return;
        }
        if matches!(mode, GameMode::Combat | GameMode::Dead) {
            self.interface.saving_flag = false;
        }
        if matches!(self.game_mode_controller.current, GameMode::Cutscene | GameMode::Movie) {
            if !mode.is_base() {
                self.request(mode, force);
                return;
            }
            if !force {
                self.game_mode_controller.base_mode = mode;
            } else if self.game_mode_controller.current == GameMode::Cutscene {
                self.leave_cutscene();
            } else {
                self.leave_movie();
            }
            return;
        }
        let waits = self.game_mode_controller.current == GameMode::Loading && self.mode_request_waits(mode);
        if waits {
            if !mode.is_base() {
                self.request(mode, force);
            } else {
                self.game_mode_controller.base_mode = mode;
                if force {
                    self.interface.loading.active = false;
                    self.take_and_switch(host);
                }
            }
            return;
        }
        if self.game_mode_controller.current == GameMode::Dialog {
            if !mode.is_base() {
                self.request(mode, force);
            } else if force {
                self.leave_dialogue();
            } else {
                self.game_mode_controller.base_mode = mode;
            }
            return;
        }
        if mode.is_base() {
            self.game_mode_controller.base_mode = mode;
            if self.game_mode_controller.current == GameMode::Gui {
                return;
            }
        }
        self.switch_taken(mode, force, host, false);
    }

    /// A stack mode's request filed on the controller's queue (0x00641220): it waits for the current mode's take.
    fn request(&mut self, mode: GameMode, force: bool) {
        self.game_mode_controller.requests.push_back(crate::gui::ModeRequest {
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
        if self.game_mode_controller.current == GameMode::Movie {
            self.interface.movie.finish();
            self.update_game_mode(&mut NoHost);
        }
    }

    /// The GUI mode asked for over a game paused as `paused` says, and entered by the controller's update.
    pub(crate) fn enter_gui_mode(&mut self, paused: bool) {
        if self.game_mode_controller.current != GameMode::Gui {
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
        self.game_mode_controller
            .set_game_mode(GameMode::Loading, true, Some(crate::gui::ModeData::Loading(request)));
        self.update_game_mode(&mut NoHost);
        assert_eq!(
            self.game_mode_controller.mode(),
            GameMode::Loading,
            "the load was taken"
        );
        if carried != kind {
            self.set_load_kind(kind);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::world::state::object::ObjectType;

    /// `GameModePregame::Enter` (0x0064CB50) runs `GameMode::Enter` (0x00694AE0, the CALL at 0x0064CBA6): the start menu's
    /// mode, taken by the controller's update after ShowStartMenu's request, asks the band pass and seeds the idle cursor.
    #[test]
    fn game_mode_pregame_enter_0x0064cb50_runs_the_base_enter() {
        let mut w = World::default();
        w.return_to_start_menu(false);
        w.band_pass_due = false;
        let entries = w.interface.mode_entries;
        w.tick(w.now);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Pregame);
        assert!(w.band_pass_due, "the base enter asks the band pass");
        assert_eq!(w.interface.mode_entries, entries.wrapping_add(1));
    }

    /// Every event waiting dropped, so a test sees only what comes after.
    fn drain_events(w: &mut World) {
        while w.next_given_to().is_some() {}
    }

    /// The events due, each as its kind and ints.
    fn due_events(w: &mut World) -> Vec<(i32, Vec<i32>)> {
        let mut due = Vec::new();
        while let Some((_, q)) = w.next_given_to() {
            due.push((q.event.kind, q.event.ints));
        }
        due
    }

    /// `GameModeController::SwitchMode` (0x00641D30): a take that answers no request (`JZ` at 0x00641D90) switches nothing,
    /// records no mode left and sends no event 60.
    #[test]
    fn switch_mode_0x00641d30_with_no_request_taken_switches_nothing() {
        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Dialog, true);
        w.switch_mode_at_once(GameMode::Explore, true);
        drain_events(&mut w);
        let left = w.game_mode_controller.previous_mode();
        w.tick(1.0);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Explore);
        assert_eq!(w.game_mode_controller.previous_mode(), left);
        assert!(due_events(&mut w).is_empty());
    }

    /// `SwitchMode` (0x00641D30): the mode left is kept (+0x88, 0x00641DA4), and event 60 goes to the module from the module,
    /// object 0 the module, int 0 the mode entered and int 1 the mode left (0x00641F19..0x00641F72).
    #[test]
    fn switch_mode_0x00641d30_records_the_mode_left_and_tells_the_module() {
        let mut w = World::default();
        drain_events(&mut w);
        w.set_game_mode(GameMode::Movie, false);
        w.tick(1.0);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Movie);
        assert_eq!(w.game_mode_controller.previous_mode(), GameMode::Explore);
        let module = w.module();
        let (to, q) = w.next_given_to().expect("event 60");
        assert_eq!(to, module);
        assert_eq!(q.event.kind, GAMEMODE_CHANGE);
        assert_eq!((q.event.target, q.event.creator), (module, module));
        assert_eq!(q.event.objects, [module]);
        assert_eq!(q.event.ints, [GameMode::Movie as i32, GameMode::Explore as i32]);
    }

    /// `GameModeGUI::Enter` (0x007187D0): mode 3 is the current one, the base enter run (`GameMode::Enter` at 0x00718813: the
    /// band pass asked, the mode's entries counted), and the switch tells the module with event 60, ints 3 and the mode left.
    #[test]
    fn game_mode_gui_enter_0x007187d0_makes_3_current_and_tells_the_module() {
        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Combat, true);
        drain_events(&mut w);
        w.band_pass_due = false;
        let entries = w.interface.mode_entries;
        w.enter_gui_mode(false);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Gui);
        assert_eq!(GameMode::Gui as i32, 3);
        assert_eq!(w.game_mode_controller.previous_mode(), GameMode::Combat);
        assert!(w.band_pass_due, "GameMode::Enter asks the band pass");
        assert_eq!(w.interface.mode_entries, entries.wrapping_add(1));
        assert_eq!(
            due_events(&mut w),
            [(GAMEMODE_CHANGE, vec![GameMode::Gui as i32, GameMode::Combat as i32])]
        );
    }

    /// 0x00718869..0x00718870: the enter keeps whether the game was paused (+0x94), which the leave reads (0x007189A4):
    /// entered unpaused, the leave unpauses; entered paused, the pause stays.
    #[test]
    fn game_mode_gui_enter_0x007187d0_keeps_whether_the_game_was_paused() {
        let mut w = World::default();
        w.enter_gui_mode(false);
        assert!(!w.interface.gui_was_paused);
        assert!(w.leave_gui_mode(), "entered unpaused: the leave unpauses");
        w.enter_gui_mode(true);
        assert!(w.interface.gui_was_paused);
        assert!(!w.leave_gui_mode(), "entered paused: the pause stays");
    }

    /// 0x00718808: the enter clears the mode's finished byte (`SetFinished(0)` through the data's slot +0x54), so while the
    /// screen is open a base request waits in the base slot across the controller's updates (`IsFinished` 0x00718730).
    #[test]
    fn game_mode_gui_enter_0x007187d0_clears_finished_so_a_base_request_waits() {
        let mut w = World::default();
        w.enter_gui_mode(false);
        assert!(!w.takes_base_request_now(), "not finished");
        w.switch_mode_at_once(GameMode::Combat, false);
        w.tick(1.0);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Gui);
        assert_eq!(w.game_mode_controller.base_request_mode(), GameMode::Combat);
    }

    /// A second enter while the mode is 3 is no switch (the controller drops an unforced request for the current mode,
    /// 0x00640C80): no event, and the pause kept at the first enter stands.
    #[test]
    fn game_mode_gui_enter_0x007187d0_a_second_screen_is_no_second_enter() {
        let mut w = World::default();
        w.enter_gui_mode(false);
        drain_events(&mut w);
        w.enter_gui_mode(true);
        assert!(due_events(&mut w).is_empty());
        assert!(!w.interface.gui_was_paused, "the first enter's record stands");
        assert_eq!(w.game_mode_controller.previous_mode(), GameMode::Explore);
    }

    /// `SwitchMode` (0x00641D30): every switch into a mode clears the camera rig's records (`ClearBehaviours` 0x006C4410 at
    /// 0x00641E7E), a switch back to explore too; the host's rig takes the clear.
    #[test]
    fn switch_mode_0x00641d30_clears_the_rigs_behaviours() {
        let mut w = World::default();
        w.interface.rig_cleared = false;
        w.set_game_mode(GameMode::Movie, false);
        w.tick(1.0);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Movie);
        assert!(std::mem::take(&mut w.interface.rig_cleared));
        w.set_game_mode(GameMode::Explore, false);
        w.tick(1.0);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Explore);
        assert!(w.interface.rig_cleared);
    }

    /// `SwitchMode` (0x00641D30): no switch, no clear: a take that answers no request leaves the rig's behaviours.
    #[test]
    fn switch_mode_0x00641d30_without_a_switch_keeps_the_rigs_behaviours() {
        let mut w = World::default();
        w.interface.rig_cleared = false;
        w.tick(1.0);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Explore);
        assert!(!w.interface.rig_cleared);
    }

    /// `SwitchMode` (0x00641D30) leaves the old mode (slot +0x1C, 0x00641DB0) before it enters the new (slot +0x18,
    /// 0x00641E8B): the leave runs while the mode is still the old one.
    #[test]
    fn switch_mode_0x00641d30_leaves_the_old_mode_before_entering_the_new() {
        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Dialog, true);
        w.set_game_mode(GameMode::Movie, false);
        let mut during = None;
        w.leave_dialogue_with(|w| during = Some(w.game_mode_controller.mode()));
        assert_eq!(during, Some(GameMode::Dialog));
        assert_eq!(w.game_mode_controller.mode(), GameMode::Movie);
    }

    /// `SwitchMode` (0x00641D30): a base-slot request replaced by the second take (0x00641DE9) is replaced by the oldest
    /// request the leave filed, the later ones waiting.
    #[test]
    fn switch_mode_0x00641d30_second_take_is_the_oldest_request_the_leave_filed() {
        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Dialog, true);
        assert!(w.game_mode_controller.requests().is_empty());
        w.leave_dialogue_with(|w| {
            w.set_game_mode(GameMode::Movie, false);
            w.set_game_mode(GameMode::Gui, false);
        });
        assert_eq!(w.game_mode_controller.mode(), GameMode::Movie);
        assert_eq!(
            w.game_mode_controller
                .requests()
                .iter()
                .map(|r| r.mode)
                .collect::<Vec<_>>(),
            [GameMode::Gui]
        );
    }

    /// `SwitchMode` (0x00641D30): a request taken from the stack gets no second take (the byte tested at 0x00641DB2 set), so
    /// a request its leave filed waits for the next take.
    #[test]
    fn switch_mode_0x00641d30_a_stack_request_gets_no_second_take() {
        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Dialog, true);
        w.set_game_mode(GameMode::Movie, false);
        w.leave_dialogue_with(|w| w.set_game_mode(GameMode::Gui, false));
        assert_eq!(w.game_mode_controller.mode(), GameMode::Movie);
        assert_eq!(
            w.game_mode_controller
                .requests()
                .iter()
                .map(|r| r.mode)
                .collect::<Vec<_>>(),
            [GameMode::Gui]
        );
    }

    /// `SwitchMode` (0x00641D30) zeroes the base slot's force word (+0x94, 0x00641EB7) when the request that stands came
    /// from the base slot, a force the old mode's leave set included; when the second take replaced it with a stack request,
    /// the from-the-stack byte it rewrote is set (0x00641EB0) and the word is kept.
    #[test]
    fn switch_mode_0x00641d30_zeroes_the_base_force_only_for_a_base_slot_request() {
        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Dialog, true);
        w.leave_dialogue_with(|w| w.set_game_mode(GameMode::Explore, true));
        assert_eq!(w.game_mode_controller.mode(), GameMode::Explore);
        assert!(!w.game_mode_controller.base_request_force());

        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Dialog, true);
        w.set_game_mode(GameMode::Combat, true);
        w.leave_dialogue_with(|w| w.set_game_mode(GameMode::Movie, false));
        assert_eq!(w.game_mode_controller.mode(), GameMode::Movie);
        assert_eq!(
            (
                w.game_mode_controller.base_request_mode(),
                w.game_mode_controller.base_request_force()
            ),
            (GameMode::Combat, true)
        );
    }

    /// `SwitchMode` (0x00641D30) to no mode (-1, the base slot's GM_INVALID): no mode is entered (0x00641E50..0x00641E69, so
    /// `GameMode::Enter`'s band pass is not asked), and event 60 is sent all the same, int 0 -1.
    #[test]
    fn switch_mode_0x00641d30_to_no_mode_enters_none_but_tells_the_module() {
        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Dialog, true);
        drain_events(&mut w);
        w.set_game_mode(GameMode::Invalid, false);
        w.band_pass_due = false;
        w.leave_dialogue();
        assert_eq!(w.game_mode_controller.mode(), GameMode::Invalid);
        assert!(!w.band_pass_due);
        assert_eq!(
            due_events(&mut w),
            [(GAMEMODE_CHANGE, vec![GameMode::Invalid as i32, GameMode::Dialog as i32])]
        );

        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Dialog, true);
        w.band_pass_due = false;
        w.leave_dialogue();
        assert_eq!(w.game_mode_controller.mode(), GameMode::Explore);
        assert!(w.band_pass_due, "a mode entered asks the band pass");
    }

    /// `GameMode::Enter` (0x00694AE0): a mode whose +0x68 is set turns the save proxy's flag off (0x00694BB0), whatever
    /// it was.
    #[test]
    fn game_mode_enter_0x00694ae0_turns_saving_off_in_the_modes_that_disable_it() {
        for mode in [
            GameMode::Combat,
            GameMode::Dialog,
            GameMode::Cutscene,
            GameMode::Dead,
            GameMode::Movie,
        ] {
            let mut w = World::default();
            w.interface.saving_flag = true;
            w.switch_mode_at_once(mode, true);
            assert_eq!(w.game_mode_controller.mode(), mode);
            assert!(!w.interface.saving_flag, "{mode:?}");
        }
    }

    /// `GameMode::Enter` (0x00694AE0): explore, +0x68 clear and +0x69 set, turns the flag on (0x00694BC8).
    #[test]
    fn game_mode_enter_0x00694ae0_turns_saving_on_entering_explore() {
        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Combat, true);
        assert!(!w.interface.saving_flag);
        w.switch_mode_at_once(GameMode::Explore, true);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Explore);
        assert!(w.interface.saving_flag);
    }

    /// `GameMode::Enter` (0x00694AE0): with neither byte set the flag is not written (the JZ at 0x00694BBA), so the GUI
    /// mode keeps what the mode before it left, off over combat and on over explore.
    #[test]
    fn game_mode_enter_0x00694ae0_leaves_saving_alone_in_a_mode_setting_neither_byte() {
        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Combat, true);
        w.switch_mode_at_once(GameMode::Gui, true);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Gui);
        assert!(!w.interface.saving_flag);
        w.leave_gui_mode();
        w.switch_mode_at_once(GameMode::Explore, true);
        w.switch_mode_at_once(GameMode::Gui, true);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Gui);
        assert!(w.interface.saving_flag);
        assert_eq!(crate::game_modes::screens::mode_saving(GameMode::Gui), None);
    }

    /// `GameMode::Enter` (0x00694AE0) seeds the idle cursor (+0x74 at 0x00694BE0, +0x78/+0x7C at 0x00694C02) once for each
    /// enter: the count goes up by one each time, a forced enter of the current mode included; a switch to no mode enters
    /// none (0x00641E50) and leaves it.
    #[test]
    fn game_mode_enter_0x00694ae0_counts_each_enter_for_the_idle_cursor() {
        let mut w = World::default();
        let n = w.interface.mode_entries;
        w.switch_mode_at_once(GameMode::Combat, true);
        assert_eq!(w.interface.mode_entries, n + 1);
        w.switch_mode_at_once(GameMode::Combat, true);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Combat);
        assert_eq!(w.interface.mode_entries, n + 2);
        w.switch_mode_at_once(GameMode::Dialog, true);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Dialog);
        assert_eq!(w.interface.mode_entries, n + 3);
        w.set_game_mode(GameMode::Invalid, false);
        w.leave_dialogue();
        assert_eq!(w.game_mode_controller.mode(), GameMode::Invalid);
        assert_eq!(w.interface.mode_entries, n + 3);
    }

    /// `GameModeController::Update` (0x00641F90) runs `SwitchMode` first (0x00641F9A): a request filed is switched to at the
    /// next update, not before it.
    #[test]
    fn game_mode_controller_update_0x00641f90_takes_a_waiting_request_first() {
        let mut w = World::default();
        w.set_game_mode(GameMode::PartyPicker, false);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Explore);
        w.tick(1.0);
        assert_eq!(w.game_mode_controller.mode(), GameMode::PartyPicker);
        assert!(w.game_mode_controller.requests().is_empty());
    }

    /// `GameModeController::Update` (0x00641F90) runs the world's pass (0x00641FC0, 0x00641FD1) only where the mode's slot
    /// 18 (+0x48, 0x00641FAB) answers true.
    #[test]
    fn game_mode_controller_update_0x00641f90_runs_the_world_only_where_the_mode_does() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        for (mode, runs) in [
            (GameMode::Explore, true),
            (GameMode::Combat, true),
            (GameMode::Dialog, true),
            (GameMode::Gui, true),
            (GameMode::Dead, true),
            (GameMode::Pregame, true),
            (GameMode::FlyCam, true),
            (GameMode::Cutscene, false),
            (GameMode::Loading, false),
            (GameMode::Movie, false),
            (GameMode::CharGen, false),
            (GameMode::PartyPicker, false),
            (GameMode::Fixed, false),
        ] {
            assert_eq!(mode.runs_world(), runs, "{mode:?}");
            w.game_mode_controller.set_mode_for_test(mode);
            assert_eq!(w.update_held(c), !runs, "{mode:?}");
            assert_eq!(w.client_update_held(), !runs, "{mode:?}");
        }
    }

    /// `GameModeController::Update` (0x00641F90) asks the mode after `SwitchMode` (0x00641F9F reads +0x74 again): the frame
    /// whose take enters the party picker runs no world pass, and the frame whose take leaves it for explore runs one.
    #[test]
    fn game_mode_controller_update_0x00641f90_asks_the_mode_after_the_switch() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        assert!(!w.update_held(c));
        w.set_game_mode(GameMode::PartyPicker, false);
        w.tick(1.0);
        assert!(w.update_held(c), "entered this frame, no world pass");
        w.finish_party_picker();
        w.tick(2.0);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Explore);
        assert!(!w.update_held(c), "left this frame, the world pass runs");
    }

    /// `SwitchMode` (0x00641D30): a second take (0x00641DE9) whose stack requests were all dropped falls to the base slot as
    /// the old mode's leave left it (`TakeRequest` 0x00640D17), and that request replaces the first (0x00641DF2), its force
    /// word zeroed (0x00641EB7).
    #[test]
    fn switch_mode_0x00641d30_second_take_falls_to_the_base_slot_the_leave_left() {
        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Dialog, true);
        drain_events(&mut w);
        w.leave_dialogue_with(|w| {
            // Not forced and for the mode being left: the take drops it.
            w.set_game_mode(GameMode::Dialog, false);
            w.set_game_mode(GameMode::Combat, true);
        });
        assert_eq!(w.game_mode_controller.mode(), GameMode::Combat);
        assert!(w.game_mode_controller.requests().is_empty());
        assert!(!w.game_mode_controller.base_request_force());
        assert_eq!(
            due_events(&mut w),
            [(GAMEMODE_CHANGE, vec![GameMode::Combat as i32, GameMode::Dialog as i32])]
        );
    }

    /// `SwitchMode` (0x00641D30) clears the waiting requests (`ClearRequests`, 0x00641EAB) after the enter of the pregame mode
    /// (8, 0x00641EA7) and of the loading mode (9) unless its kind is 3 (0x00641EA0); any other mode keeps them. The save
    /// is the post-campaign one, which `AcceptData` (0x006C6D90) takes with other requests waiting.
    #[test]
    fn switch_mode_0x00641d30_clears_the_requests_for_pregame_and_a_load_not_of_kind_3() {
        use crate::save::ask::{SaveAsked, SaveKind};
        let save = SaveAsked {
            kind: SaveKind::PostCampaign,
            slot: 1,
            description: String::new(),
        };
        for (mode, kind, kept) in [
            (GameMode::Pregame, 0, 0),
            (GameMode::Loading, 7, 0),
            (GameMode::Loading, 3, 1),
            (GameMode::Gui, 0, 1),
        ] {
            let mut w = World::default();
            w.switch_mode_at_once(GameMode::Dialog, true);
            match kind {
                7 => w.ask_area_transition("a", "w", OBJECT_INVALID),
                3 => w.ask_save(save.clone()),
                _ => w.set_game_mode(mode, false),
            }
            w.set_game_mode(GameMode::Movie, false);
            w.leave_dialogue();
            assert_eq!(w.game_mode_controller.mode(), mode);
            assert_eq!(w.game_mode_controller.requests().len(), kept, "{mode:?} kind {kind}");
        }
    }

    /// `SwitchMode` (0x00641D30) calls the GUI system's `OnGameModeChanged` after the enter (0x00641ED4) and before event 60
    /// (0x00641F72): the HUD is the new mode's when the event is delivered.
    #[test]
    fn switch_mode_0x00641d30_tells_the_gui_system_before_the_event() {
        use crate::gui::views::Hud;
        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Dialog, true);
        drain_events(&mut w);
        w.set_game_mode(GameMode::Movie, false);
        w.leave_dialogue();
        assert_eq!((w.interface.hud, w.interface.hud_closed), (Hud::Down, true));
        assert_eq!(due_events(&mut w).len(), 1);

        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Dialog, true);
        drain_events(&mut w);
        w.leave_dialogue();
        assert_eq!(w.game_mode_controller.mode(), GameMode::Explore);
        assert_eq!((w.interface.hud, w.interface.hud_closed), (Hud::Up, false));
        assert_eq!(due_events(&mut w).len(), 1);
    }

    /// `SwitchMode` (0x00641D30) with no module (`GetModule` 0 at 0x00641EE7): the switch is made, no event 60 sent.
    #[test]
    fn switch_mode_0x00641d30_with_no_module_sends_no_event() {
        let mut w = World::default();
        drain_events(&mut w);
        w.module = OBJECT_INVALID;
        w.set_game_mode(GameMode::Movie, false);
        w.tick(1.0);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Movie);
        assert!(due_events(&mut w).is_empty());
    }

    /// `GameModeController::TakeRequest` (0x00640C60), the gate at 0x00640C80..0x00640CC1: under a cutscene (no base mode,
    /// not finished, not interruptible) a request waits across updates; under a base mode the update takes it.
    #[test]
    fn take_request_0x00640c60_waits_under_a_cutscene_and_takes_under_a_base_mode() {
        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Cutscene, true);
        w.set_game_mode(GameMode::Movie, false);
        w.tick(1.0);
        w.tick(2.0);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Cutscene);
        assert_eq!(w.game_mode_controller.requests().len(), 1);

        let mut w = World::default();
        assert_eq!(w.game_mode_controller.mode(), GameMode::Explore);
        w.set_game_mode(GameMode::Movie, false);
        w.tick(1.0);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Movie);
    }

    /// `TakeRequest` (0x00640C60) takes the oldest request on the stack (the back, 0x00640CDF, popped at 0x00640D0F) before
    /// the base slot; the requests behind it stay.
    #[test]
    fn take_request_0x00640c60_takes_the_oldest_stacked_request_first() {
        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Dialog, true);
        w.set_game_mode(GameMode::Movie, false);
        w.set_game_mode(GameMode::Gui, false);
        w.set_game_mode(GameMode::Combat, false);
        w.leave_dialogue();
        assert_eq!(w.game_mode_controller.mode(), GameMode::Movie);
        assert_eq!(w.game_mode_controller.requests().len(), 1);
        assert_eq!(w.game_mode_controller.requests()[0].mode, GameMode::Gui);
    }

    /// `TakeRequest` (0x00640C60) with the stack empty takes the base slot (+0x8C, copied at 0x00640D17), which it does not
    /// empty: the base mode stands for the next take.
    #[test]
    fn take_request_0x00640c60_takes_the_base_slot_and_keeps_it() {
        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Dialog, true);
        w.set_game_mode(GameMode::Combat, false);
        w.leave_dialogue();
        assert_eq!(w.game_mode_controller.mode(), GameMode::Combat);
        assert_eq!(w.game_mode_controller.base_request_mode(), GameMode::Combat);
    }

    /// `TakeRequest` (0x00640C60): an unforced request for the current mode is dropped (0x00640D45). From the stack the take
    /// goes on to the next (0x00640D4C back to 0x00640C80); from the base slot it ends with nothing taken (0x00640D86).
    #[test]
    fn take_request_0x00640c60_drops_an_unforced_request_for_the_current_mode() {
        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Dialog, true);
        w.set_game_mode(GameMode::Dialog, false);
        w.set_game_mode(GameMode::Movie, false);
        w.leave_dialogue();
        assert_eq!(w.game_mode_controller.mode(), GameMode::Movie);
        assert!(w.game_mode_controller.requests().is_empty());

        let mut w = World::default();
        drain_events(&mut w);
        w.set_game_mode(GameMode::Explore, false);
        w.tick(1.0);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Explore);
        assert!(w.next_given_to().is_none(), "no switch, no event 60");
    }

    /// `TakeRequest` (0x00640C60): a forced request (+8 set) is taken even for the current mode (0x00640D3E), so the mode is
    /// entered again and its change event raised.
    #[test]
    fn take_request_0x00640c60_takes_a_forced_request_for_the_current_mode() {
        let mut w = World::default();
        drain_events(&mut w);
        w.set_game_mode(GameMode::Explore, true);
        w.tick(1.0);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Explore);
        assert!(w.next_given_to().is_some(), "the switch's event 60");
    }

    /// `TakeRequest` (0x00640C60) asks the gate again after a drop (the loop to 0x00640C80): under a screen (interruptible,
    /// not finished) only the stack opened it, so once its one request, for the screen itself, is dropped, the take answers
    /// false (0x00640CC1 to 0x00640D86) and the base slot is not taken.
    #[test]
    fn take_request_0x00640c60_under_an_interruptible_mode_never_falls_to_the_base_slot() {
        let mut w = World::default();
        w.enter_gui_mode(false);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Gui);
        w.set_game_mode(GameMode::Gui, false);
        w.tick(1.0);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Gui, "the screen stays");
        assert!(w.game_mode_controller.requests().is_empty(), "the request was dropped");
        w.tick(2.0);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Gui);
    }

    /// `TakeRequest` (0x00640C60) under a finished mode: the gate stays open with the stack empty (0x00640C92), so dropping
    /// the only stacked request falls back to the base slot.
    #[test]
    fn take_request_0x00640c60_under_a_finished_mode_falls_to_the_base_slot_after_a_drop() {
        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Dialog, true);
        w.set_game_mode(GameMode::Dialog, false);
        w.leave_dialogue();
        assert_eq!(w.game_mode_controller.mode(), GameMode::Explore);
    }

    /// `TakeRequest` (0x00640C60): a conversation refused by `AcceptData` (false at 0x00640DC4, from the stack) is not taken;
    /// the take goes round again (0x00640DEC to 0x00640C70) to the next request, else, the mode finished, the base slot.
    #[test]
    fn take_request_0x00640c60_goes_on_past_a_refused_conversation() {
        let request = || crate::gui::ConversationRequest {
            owner: 7,
            other: crate::scripting::value::OBJECT_INVALID,
            tag: "talker".to_owned(),
            file: "talk".to_owned(),
            forced: false,
        };
        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Cutscene, true);
        w.ask_conversation(request());
        w.set_game_mode(GameMode::Movie, false);
        let refusing = || crate::world::state::tests_support::Conversations {
            refuse: vec!["talk"],
            ..Default::default()
        };
        assert!(w.mark_cutscene_finished());
        let mut host = refusing();
        w.update_game_mode(&mut host);
        assert_eq!(host.offered, ["talk"]);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Movie);

        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Cutscene, true);
        w.ask_conversation(request());
        assert!(w.mark_cutscene_finished());
        w.update_game_mode(&mut refusing());
        assert_eq!(w.game_mode_controller.mode(), GameMode::Explore, "the base slot");
    }

    /// `TakeRequest` (0x00640C60) asks the gate again after a refused `AcceptData` (0x00640DEC to 0x00640C70): under a screen
    /// (interruptible, not finished) with nothing left on the stack the take answers false (0x00640CC1), so the refused
    /// conversation does not close the screen for the base slot's mode.
    #[test]
    fn take_request_0x00640c60_refused_under_an_interruptible_mode_leaves_the_base_slot() {
        let mut w = World::default();
        w.enter_gui_mode(false);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Gui);
        w.game_mode_controller.insert_request(crate::gui::ModeRequest {
            mode: GameMode::Dialog,
            force: true,
            data: Some(crate::gui::ModeData::Conversation(crate::gui::ConversationRequest {
                owner: 7,
                other: crate::scripting::value::OBJECT_INVALID,
                tag: "talker".to_owned(),
                file: "talk".to_owned(),
                forced: false,
            })),
        });
        let mut host = crate::world::state::tests_support::Conversations {
            refuse: vec!["talk"],
            ..Default::default()
        };
        w.update_game_mode(&mut host);
        assert_eq!(host.offered, ["talk"]);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Gui, "the screen stays");
        assert_eq!(w.game_mode_controller.base_request_mode(), GameMode::Explore);
    }

    /// `TakeRequest` (0x00640C60) hands a stacked request's data to its mode before the switch (`AcceptData`, slot 5, at
    /// 0x00640DC4): a cut asked for during a conversation is the host's to play as the cutscene mode is entered.
    #[test]
    fn take_request_0x00640c60_hands_a_cut_over_with_its_request() {
        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Dialog, true);
        w.load_cutscene("cut_a".to_owned(), Vec::new());
        assert_eq!(w.game_mode_controller.mode(), GameMode::Dialog);
        w.leave_dialogue();
        assert_eq!(w.game_mode_controller.mode(), GameMode::Cutscene);
        assert_eq!(w.cutscene_mode.request().map(|r| r.name.as_str()), Some("cut_a"));
    }

    /// GameModeDialog's slot 11 (0x00561A60) answers its +0x2BC, clear while the conversation runs, and its slots 10 and 12
    /// are false (0x005C5E80), so the controller's take (0x00640C60) takes nothing: a stack mode's request waits on the
    /// stack and an unforced base request is filed in the base slot, the mode staying 4.
    #[test]
    fn get_byte_0x2bc_0x00561a60_an_unfinished_conversation_takes_no_request() {
        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Explore, true);
        w.switch_mode_at_once(GameMode::Dialog, true);
        assert!(w.mode_request_waits(GameMode::Pregame));
        assert!(w.mode_request_waits(GameMode::Explore));
        w.switch_mode_at_once(GameMode::Pregame, false);
        w.switch_mode_at_once(GameMode::Combat, false);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Dialog);
        assert_eq!(w.game_mode_controller.requests().len(), 1);
        assert_eq!(w.game_mode_controller.requests()[0].mode, GameMode::Pregame);
        assert_eq!(w.game_mode_controller.base_request_mode(), GameMode::Combat);
        w.tick(w.now);
        assert_eq!(
            w.game_mode_controller.mode(),
            GameMode::Dialog,
            "the controller's update takes nothing"
        );
    }

    /// The conversation finished (+0x2BC set: the host's end, or its forced base request), the take runs: the oldest stack
    /// request first, before the base slot, which is kept; with the stack empty, the base slot.
    #[test]
    fn get_byte_0x2bc_0x00561a60_a_finished_conversation_takes_the_stack_then_the_base() {
        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Explore, true);
        w.switch_mode_at_once(GameMode::Dialog, true);
        w.switch_mode_at_once(GameMode::Pregame, false);
        w.switch_mode_at_once(GameMode::Combat, false);
        w.leave_dialogue();
        assert_eq!(w.game_mode_controller.mode(), GameMode::Pregame);
        assert!(w.game_mode_controller.requests().is_empty());
        assert_eq!(w.game_mode_controller.base_request_mode(), GameMode::Combat);

        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Explore, true);
        w.switch_mode_at_once(GameMode::Dialog, true);
        w.switch_mode_at_once(GameMode::Combat, false);
        // A forced base request under the conversation is its end: the take goes to the base slot filed meanwhile.
        w.switch_mode_at_once(GameMode::Explore, true);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Combat);
    }

    /// A world in explore whose controlled creature is in an area, and a living creature of group 1 (hostile to the party's)
    /// in it, its hostility cached as its grouping writes it.
    fn dialog_leave_scene() -> (World, u32) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "area", "area", w.module(), Vec3::ZERO);
        let hero = w.add(ObjectType::Creature, "hero", "hero", area, Vec3::new(500.0, 500.0, 0.0));
        crate::game::party::selection::select(&mut crate::scripting::commands::Functions::new(&mut w), hero, false);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.get_mut(c).unwrap().state.insert("group", 1);
        crate::game::combat::perception::cache_hostility(&mut w, c);
        w.set_dead_for_test(c, false);
        w.switch_mode_at_once(GameMode::Explore, true);
        (w, c)
    }

    /// `GameModeDialog::Leave` 0x006910D0: `ReactivateHostiles` (0x00691200) comes before the conversation's deletion
    /// (`~Conversation` at 0x006912D0), so the end action finds the hostiles the dialogue deactivated active again.
    #[test]
    fn game_mode_dialog_leave_0x006910d0_reactivates_the_hostiles_before_the_end_action() {
        let (mut w, c) = dialog_leave_scene();
        w.switch_mode_at_once(GameMode::Dialog, true);
        assert!(!w.get(c).unwrap().active, "the dialogue deactivated it");
        let mut during = None;
        w.leave_dialogue_with(|w| during = Some(w.get(c).unwrap().active));
        assert_eq!(during, Some(true));
        assert!(w.get(c).unwrap().active);
    }

    /// `GameModeDialog::Leave` 0x006910D0: the conversation is deleted (its end action run) inside the leave, once, with the
    /// mode still dialogue (4): before the next mode's enter, which the controller's switch makes after the leave returns.
    #[test]
    fn game_mode_dialog_leave_0x006910d0_runs_the_end_action_once_in_dialogue_mode() {
        let (mut w, _) = dialog_leave_scene();
        w.switch_mode_at_once(GameMode::Dialog, true);
        let mut modes = Vec::new();
        w.leave_dialogue_with(|w| modes.push(w.game_mode_controller.mode()));
        assert_eq!(modes, [GameMode::Dialog]);
        assert_eq!(
            w.game_mode_controller.mode(),
            GameMode::Explore,
            "the base mode entered after the leave"
        );
    }

    /// `GameModeCutscene::MarkFinished` 0x00691F40 sets +0xCC (0x00691FD7), which `IsFinished` (0x006922D0) reads: until then
    /// a screen asked during the cut waits on the stack; once set, the controller's take takes it before the base slot.
    #[test]
    fn mark_finished_0x00691f40_lets_the_take_have_the_stack_first() {
        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Explore, true);
        w.switch_mode_at_once(GameMode::Cutscene, true);
        w.switch_mode_at_once(GameMode::Gui, false);
        assert_eq!(
            w.game_mode_controller.mode(),
            GameMode::Cutscene,
            "the cut takes no request while it plays"
        );
        w.leave_cutscene();
        assert_eq!(w.game_mode_controller.mode(), GameMode::Gui);
    }

    /// With the stack empty, the take at the cut's end has the standing base slot (`TakeRequest` 0x00640C60 with the mode
    /// finished): the explore the cut was asked from.
    #[test]
    fn mark_finished_0x00691f40_lets_the_take_have_the_base_slot_with_the_stack_empty() {
        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Explore, true);
        w.switch_mode_at_once(GameMode::Cutscene, true);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Cutscene);
        w.leave_cutscene();
        assert_eq!(w.game_mode_controller.mode(), GameMode::Explore);
    }

    /// `GameModeCutscene::IsFinished` 0x006922D0 answers +0xCC, clear until the cut ends: every request waits under a
    /// playing cut, a stack mode's, a base mode's and a second cut's alike.
    #[test]
    fn is_finished_0x006922d0_is_false_while_the_cut_plays_so_every_request_waits() {
        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Explore, true);
        w.switch_mode_at_once(GameMode::Cutscene, true);
        for mode in [
            GameMode::Dialog,
            GameMode::Gui,
            GameMode::Cutscene,
            GameMode::Combat,
            GameMode::Explore,
        ] {
            assert!(w.mode_request_waits(mode), "{mode:?} waits");
        }
    }

    /// Unfinished, the cut keeps a stack request asked during it on the controller's stack, through the controller's update.
    #[test]
    fn is_finished_0x006922d0_keeps_a_stack_request_queued_while_the_cut_plays() {
        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Explore, true);
        w.switch_mode_at_once(GameMode::Cutscene, true);
        w.switch_mode_at_once(GameMode::Gui, false);
        w.tick(w.now);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Cutscene);
        assert_eq!(
            w.game_mode_controller
                .requests()
                .iter()
                .map(|r| r.mode)
                .collect::<Vec<_>>(),
            [GameMode::Gui]
        );
    }

    /// Finished (the cut's end), the take has the stack first: the conversation asked during the cut, not the combat filed
    /// in the base slot meanwhile, which goes on waiting there.
    #[test]
    fn is_finished_0x006922d0_once_set_the_take_has_the_stack_before_the_base_slot() {
        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Explore, true);
        w.switch_mode_at_once(GameMode::Cutscene, true);
        crate::world::state::tests_support::ask_conversation(&mut w);
        w.switch_mode_at_once(GameMode::Combat, false);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Cutscene);
        w.leave_cutscene();
        assert_eq!(w.game_mode_controller.mode(), GameMode::Dialog);
        assert!(w.game_mode_controller.requests().is_empty());
        assert_eq!(
            w.game_mode_controller.base_request_mode(),
            GameMode::Combat,
            "the base slot still waits"
        );
    }

    /// Finished with the stack empty, the take has the base slot: the base mode filed during the cut.
    #[test]
    fn is_finished_0x006922d0_once_set_with_the_stack_empty_the_take_has_the_filed_base() {
        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Explore, true);
        w.switch_mode_at_once(GameMode::Cutscene, true);
        w.switch_mode_at_once(GameMode::Combat, false);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Cutscene);
        assert_eq!(w.game_mode_controller.base_request_mode(), GameMode::Combat);
        w.leave_cutscene();
        assert_eq!(w.game_mode_controller.mode(), GameMode::Combat);
    }

    /// The cutscene's enter runs the base `GameMode::Enter` (the CALL at 0x006929E2), which asks the band pass at once
    /// (0x00694B99).
    #[test]
    fn enter_0x00692980_asks_the_band_pass() {
        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Explore, true);
        w.band_pass_due = false;
        w.switch_mode_at_once(GameMode::Cutscene, true);
        assert!(w.band_pass_due);
    }

    /// `CCParty::RemoveMembersAreaEntries` (0x006300B0) is called by the cutscene's enter (0x00692BFA) and the dialogue's
    /// (0x0068FE40), each time the mode is entered: once asked, the host's take answers it once; explore asks none.
    #[test]
    fn enter_0x00692980_lets_the_partys_area_slots_go_at_each_enter() {
        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Explore, true);
        assert!(!w.take_area_entries_released(), "explore's enter asks none");
        w.switch_mode_at_once(GameMode::Cutscene, true);
        assert!(w.take_area_entries_released());
        assert!(!w.take_area_entries_released(), "taken once");
        // The cut takes no request while it plays: it is left first, for the standing base mode.
        w.leave_cutscene();
        assert_eq!(w.game_mode_controller.mode(), GameMode::Explore);
        assert!(
            !w.take_area_entries_released(),
            "explore's enter after the cut asks none"
        );
        w.switch_mode_at_once(GameMode::Dialog, true);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Dialog);
        assert!(w.take_area_entries_released(), "the dialogue's enter asks it too");
    }

    /// A cut that follows a cut (5 to 5, the take at the first one's end) enters the mode again, and its enter lets the slots
    /// go again (0x00692BFA): the mode not changing does not spare it.
    #[test]
    fn enter_0x00692980_lets_the_slots_go_for_a_cut_following_a_cut() {
        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Explore, true);
        w.load_cutscene("first".into(), Vec::new());
        w.tick(w.now);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Cutscene);
        assert!(w.take_area_entries_released());
        w.load_cutscene("second".into(), Vec::new());
        w.tick(w.now);
        assert!(!w.take_area_entries_released(), "the second waits under the first");
        w.leave_cutscene();
        assert_eq!(w.cutscene_mode.request().map(|r| r.name.as_str()), Some("second"));
        assert_eq!(w.game_mode_controller.mode(), GameMode::Cutscene);
        assert!(w.take_area_entries_released());
    }

    /// GameMode::Update 0x00694640: `CCModule::Update` (the army's cooldowns) runs only where there is a module (0x006946AC) and the
    /// mode's slot 0x50 answers true (0x006946B9): not while loading, nor on a full-screen screen or in the party picker, whose
    /// updates never reach `GameMode::Update`.
    #[test]
    fn game_mode_update_runs_the_module_only_where_the_mode_allows() {
        use crate::gui::GameMode;
        use crate::scripting::commands::Functions;
        use crate::world::World;
        let mut w = World::default();
        w.party_state.selection.put(&[w.hero()]);
        w.plot_actions.load_table([(1, 1)]);
        // Only a shown action counts down (UpdateCooldowns 0x006FC7B0 walks the shown list, 0x006FC7F2).
        w.plot_actions.set_state(1, 1);
        w.plot_actions.set_set(1);
        w.plot_actions.set_plot_action_cooldown(1, 10.0, 7, 0, 0, "");
        let left = |w: &World| w.plot_actions.cooldowns[&1].remaining;
        for mode in [GameMode::Loading, GameMode::Gui, GameMode::PartyPicker] {
            w.switch_mode_at_once(mode, true);
            Functions::new(&mut w).update_module(1.0);
            assert_eq!(left(&w), 10.0, "{mode:?} does not update the module");
        }
        for mode in [GameMode::Explore, GameMode::Dialog, GameMode::Cutscene] {
            w.switch_mode_at_once(mode, true);
            let before = left(&w);
            Functions::new(&mut w).update_module(1.0);
            assert_eq!(left(&w), before - 1.0, "{mode:?} updates the module");
        }
    }

    /// `GameModeExplore::Leave` 0x00711480 (0x007114D1): leaving explore for the loading mode turns the tutorials off unless the load's
    /// kind is 3; an area transition (kind 7) does.
    #[test]
    fn explore_leave_0x00711480_tutorials_off_for_a_load_but_kind_3() {
        use crate::world::World;
        let mut world = World::default();
        world.interface.tutorials.enabled = true;
        world.begin_loading(7);
        assert!(!world.interface.tutorials.enabled);
        // The load's kind 3 leaves them as they are (0x007114D1 taken to 0x00711510).
        world.switch_mode_at_once(crate::gui::GameMode::Explore, true);
        assert!(world.interface.tutorials.enabled);
        world.begin_loading(3);
        assert!(world.interface.tutorials.enabled);
    }
}
