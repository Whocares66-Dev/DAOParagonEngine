//! Mode request filing, completion flags, and take-gate queries on [`World`].

use crate::game::party::selection::current_area;
use crate::gui::{ConversationRequest, GameMode};
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::game::Data;

/// `GameModeCutscene::MarkFinished` (0x00691F40) set the cutscene mode finished: its rig's place, orientation and field
/// of view are set again at once (`CameraRig::hold_pose`), told to the host whose rig it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::message::Message)]
pub struct CutsceneMarkedFinished;

impl World {
    /// Whether the world's update runs this frame: the current mode runs the world (its slot +0x48, asked once a frame
    /// by `GameModeController::Update` at 0x00641FA8 for both `ClientAIMaster::Update` 0x0064A2D0 and
    /// `AIMaster::UpdateObjects` 0x0064B010) and the world clocks are not stopped: the app's byte +0x100
    /// ([`Self::world_clocks_stopped`]), which both test at their heads (`CMP byte ptr [EAX + 0x100], 0` at 0x0064A2FC
    /// and 0x0064B01C). The game's pause (`CClientExoApp::SetPaused` 0x005D6740) and a cutscene's hold
    /// (`SetWorldClocksStopped` 0x005D5540 from the cutscene mode's enter) both set that byte, and neither is asked
    /// apart from it: a cut left under a pause lets the clocks go (`GameModeCutscene::Leave` 0x00692450 at
    /// 0x006925F5) with the pause flag still set, and the world runs. The one gate every part of the world's update
    /// asks.
    pub fn world_runs(&self) -> bool {
        self.game_mode_controller().runs_world() && !self.world_clocks_stopped()
    }

    /// A request without mode data. The switch happens in the controller's update.
    pub fn set_game_mode(&mut self, mode: GameMode, force: bool) {
        self.request_game_mode(mode, force, None);
    }

    /// Apply the controller's save proxy write in the same call (0x006416B6).
    pub(in crate::game_modes) fn request_game_mode(
        &mut self,
        mode: GameMode,
        force: bool,
        data: Option<crate::gui::ModeData>,
    ) {
        if self.game_mode_controller_mut().set_game_mode(mode, force, data) {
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
    /// `JNZ` at 0x006DC6AD) nothing at all; else `name` queued where it is not empty (`QueueMovie` 0x006DC660, which
    /// the host plays and takes from [`crate::gui::Interface::movies`]), mode 10 filed unforced (the CALL at
    /// 0x006DC6D0), the movie's ducking event played (`ForScript_PlaySound("audio_categories/ducking/OnMovie", 0, 0,
    /// 0)`, the CALL at 0x006DC6FD), then the not-finished byte set (0x006DC713).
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
    /// (`Options::startup_movies`, which has the `DisableIntroMovies` test): with the no-movies byte clear and a name
    /// in the list, the list's end goes back to the start menu (+0x98) and the mode is asked for with no name of its
    /// own (`PlayMovie("")`, the CALL at 0x006DC835), and the answer is true; else nothing, and false, so the caller
    /// goes to the start menu at once (`PlayStartupMoviesOrReturnToStartMenu` 0x005DD5A0). The names themselves are
    /// queued by the host, which plays them.
    pub fn play_startup_movies(&mut self, names: &[String]) -> bool {
        if self.interface().movie.disabled || names.is_empty() {
            return false;
        }
        self.interface_mut().movie.return_to_start_menu = true;
        self.play_movie("");
        true
    }

    /// Part of `GUI::DragonAgeGUISystem::FinishFullScreenGUIForMode` (0x0060B200): character creation's branch, which the
    /// full screen's hide (`HideFullScreenGUIMessage` 0x0060B2E0) and the last pop (`PopGUIScreenMessage` 0x0060F270) run:
    /// in mode 11 (the test at 0x0060B214), with the save-game object and the hero's folder made
    /// (`SaveGame::CreateCharacterFolder` 0x00645FC0, the JZ at 0x0060B235: `character_folder`), the mode is finished
    /// (`MOV byte ptr [ECX + 0x86], 1` at 0x00719290, the JMP at 0x0060B241), so the controller's next update takes the
    /// queue first, else the base request (`TakeRequest` 0x00640C60). Not ported: the paperdoll's portrait made again
    /// before it where the creation screen is shown (`GameModeCharGen::RefreshPaperdoll` 0x00719490); creation's
    /// `CharGenEnd`, which the movie sends as the screen finishes, asks for the same portrait. A no-op in any other mode, or where the folder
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
    pub(super) fn take_gate(&self, stack_waiting: bool) -> bool {
        let current = self.game_mode_controller().current;
        if current == GameMode::Invalid || current.is_base() {
            return true;
        }
        let finished = self.mode_finished_for(current);
        let interruptible = stack_waiting && !finished && self.mode_interruptible_for(current);
        current.take_request(finished, interruptible, stack_waiting)
    }

    fn insert_forced(&mut self, mode: GameMode, data: crate::gui::ModeData) {
        self.request_game_mode(mode, true, Some(data));
    }

    /// A conversation asked for (`GameModeController::SetGameMode(4, 1, data)`, 0x006414A0): the request joins the
    /// queue with its conversation, and the controller's take hands it to the dialogue mode's `AcceptData` (0x0068FDA0,
    /// [`super::FrameHost::accept_conversation`]) once the current mode gives way to it.
    pub fn ask_conversation(&mut self, request: ConversationRequest) {
        self.insert_forced(GameMode::Dialog, crate::gui::ModeData::Conversation(request));
    }

    /// The conversations asked and not yet started let go (a load, the start menu): their requests taken off the queue.
    pub fn drop_conversations(&mut self) {
        self.game_mode_controller_mut()
            .requests
            .retain(|r| !matches!(r.data, Some(crate::gui::ModeData::Conversation(_))));
    }

    /// `ScriptCommand::LOADCUTSCENE` (0x0066D230) past its pops: the cut found and headed (`data`'s
    /// [`Data::cutscene_area_required`]), its player made (`GameModeCutsceneData::Create` 0x00692150 at 0x0066D444,
    /// which fails for a cut that requires an area while the module has none current: `CutscenePlayer::Load`
    /// 0x007E1910 asks `CCModule::CurrentArea` 0x005FE470, [`current_area`]), and mode 5 asked in the same call
    /// ([`Self::load_cutscene`], `SetGameMode(5, 1, data)` at 0x0066D467). The request so joins the queue in the
    /// scripts' own order against every other request filed that frame: a world map trip's post-transition script
    /// (the area load's step 2) loads its cut before the arrival's ENTER asks for a conversation, and the cut is
    /// taken first (#599). A cut that does not load asks for no mode and fires no event 60; nothing else is done.
    /// Answers whether the mode was asked.
    ///
    /// Left: the branch for the game's own cutscene being skipped (`EclipseGame` +0x208, the test at 0x0066D3C4, which
    /// runs the cut's end script instead): nothing in Paragon sets that byte.
    pub fn load_script_cutscene(&mut self, data: &dyn Data, name: String, replacements: Vec<(String, u32)>) -> bool {
        let Some(area_required) = data.cutscene_area_required(&name) else {
            return false;
        };
        if area_required && current_area(self).is_none() {
            return false;
        }
        self.load_cutscene(name, replacements);
        true
    }

    /// A cutscene loaded (LoadCutscene, 0x0066D3BF: the player built, `SetGameMode(5, 1, data)`, the CALL at
    /// 0x0066D467): the request joins the queue with its cut, whatever the mode, and the controller's update takes it
    /// once the mode gives way to it, handing the cut to the cutscene mode as it is entered.
    pub fn load_cutscene(&mut self, name: String, replacements: Vec<(String, u32)>) {
        self.insert_forced(
            GameMode::Cutscene,
            crate::gui::ModeData::Cutscene { name, replacements },
        );
    }

    /// The walkers the dialogue mode's leave let go, for the host to set each one's wait to run out
    /// ([`crate::ai::in_way::Blocked::release`]).
    pub fn take_released_walkers(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.released_walkers_mut().0)
    }

    /// `GameModeDialog::MarkFinished` (0x0068D810): the dialogue mode's finished byte (+0x2BC) set, which the mode's
    /// `IsFinished` (slot +0x2C, 0x00561A60) answers and the controller's take reads at its next update
    /// ([`Self::update_game_mode`]); the mode and its conversation stand until then. First the camera partner's fade is
    /// set to 1 (`CCObject::SetFade` 0x00695060, [`crate::world::objects::scene::set_fade`]). Answers whether the mode
    /// is the dialogue's: in any other mode there is no such mode object and nothing is set.
    pub fn mark_dialogue_finished(&mut self) -> bool {
        let dialog = self.game_mode_controller().current == GameMode::Dialog;
        if dialog {
            if let Some(partner) = self.dialogue_camera_partner() {
                crate::world::objects::scene::set_fade(self, partner, 1.0);
            }
            self.mode_states_mut().dialog.finished = true;
        }
        dialog
    }

    /// `GameModeDialog::GetCameraPartner` (0x0068D270) as the dialogue mode asks it: the party member the shot is taken
    /// past ([`crate::game_modes::staging::partner_is`] of the controlled creature, the mode's owner and the hero), none
    /// where that is no creature (the creature cast).
    pub fn dialogue_camera_partner(&self) -> Option<u32> {
        let controlled = crate::game::party::selection::controlled(self.party_state());
        let owner = self.mode_states().dialog.owner.unwrap_or(OBJECT_INVALID);
        let partner = crate::game_modes::staging::partner_is(controlled, owner, self.hero(), OBJECT_INVALID);
        crate::game::combat::is_creature(self, partner).then_some(partner)
    }

    /// `GameModeCutscene::MarkFinished` (0x00691F40): the cutscene mode's finished byte (+0xCC) set, which the mode's
    /// `IsFinished` (slot +0x2C, 0x006922D0) answers, so the controller's next update takes the queue first, else the
    /// base request (`TakeRequest` 0x00640C60); the mode stands until then, and its leave (0x00692450) runs the cut's
    /// end script ([`super::FrameHost::end_cutscene`]). The rig's pose set again at once (0x00691FA3 to 0x00691FD2) is
    /// told to the host, whose rig it is ([`CutsceneMarkedFinished`]). Answers whether the mode is the cutscene's: in any
    /// other mode nothing is set.
    pub fn mark_cutscene_finished(&mut self) -> bool {
        let cutscene = self.game_mode_controller().current == GameMode::Cutscene;
        if cutscene {
            self.tell(CutsceneMarkedFinished);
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
        self.mode_states_mut().finish_gui();
        true
    }

    /// `GameModeGUI`'s `CloseSceneCompletely` attribute (`GameModeGUI::IsFinished` 0x00718730): cleared by
    /// `GameModeGUI::Enter` (0x007187D0), set by `GameModeGUI::SetFinished` (0x00717BA0), and preserved across
    /// `GameModeGUI::Leave` (0x007188C0) so deferred `FinishSceneFromGame` delivery still sees `"1"` when the last
    /// full-screen GUI panel closes completely and `"0"` on tab switches or mode interruptions.
    pub fn gui_finished(&self) -> bool {
        self.mode_states().gui.finished
    }

    /// `GameMode::IsFinished` (slot +0x2C) of the current mode, each mode's own byte: the full-screen GUI's finished
    /// attribute (0x00718730), the dialogue's +0x2BC (0x00561A60), the cutscene's +0xCC (0x006922D0), the movie's
    /// playing byte +0x84 clear (0x006DC3A0), character creation's +0x86 (0x00719250), the party picker's +0x98
    /// (0x0076AAB0), the loading state's active byte clear (0x006C51E0). The other modes answer false, and with no mode
    /// there is no object to ask.
    pub fn mode_finished(&self) -> bool {
        self.mode_finished_for(self.game_mode_controller().current)
    }

    /// `GameMode::IsInterruptible` (slot +0x30) of the current mode: the full-screen GUI until it is finished
    /// (0x00718740), the front end always, character creation while its finished byte is clear (`CMP byte [ECX+0x86],
    /// AL` / `SETZ AL` at 0x00719262), the loading mode by its byte +0x148 (0x006C58C0); no other mode.
    pub fn mode_interruptible(&self) -> bool {
        self.mode_interruptible_for(self.game_mode_controller().current)
    }

    fn mode_finished_for(&self, current: GameMode) -> bool {
        match current {
            GameMode::Gui => self.mode_states().gui.finished,
            GameMode::Dialog => self.mode_states().dialog.finished,
            GameMode::Cutscene => self.conversation_state().cutscene_mode.is_finished(),
            GameMode::Movie => !self.interface().movie.active,
            GameMode::CharGen => self.interface().chargen.finished,
            GameMode::PartyPicker => self.interface().picker_finished,
            GameMode::Loading => self.interface().loading.is_finished(),
            _ => false,
        }
    }

    fn mode_interruptible_for(&self, current: GameMode) -> bool {
        match current {
            GameMode::Gui => !self.mode_states().gui.finished,
            GameMode::Pregame => true,
            GameMode::CharGen => self.interface().chargen.is_interruptible(),
            GameMode::Loading => self.interface().loading.is_interruptible(),
            _ => false,
        }
    }
}
