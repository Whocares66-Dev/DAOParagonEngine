//! What leaving and entering each game mode does to the world: the exe's mode objects' own `Leave` and `Enter`, around
//! the common `GameMode::Enter` (0x00694AE0) that each mode runs. Pregame unloads the module first.
//!
//! The controller's switch ([`crate::game_modes::game_mode_controller`]) calls, for a change from one mode to the next:
//! 1. the old mode's leave ([`World::leave_game_mode`]): a conversation's hostiles let go, its conversation deleted by
//!    the host, its walkers released and the pause it found put back (`GameModeDialog::Leave` 0x006910D0); a cut's
//!    subtitle cleared, its end run by the host and the world's clocks let go (`GameModeCutscene::Leave` 0x00692450); a
//!    panel's or character creation's unpause where the game was not paused when it was entered (`GameModeGUI::Leave`
//!    0x007188C0, `GameModeCharGen::Leave` 0x00719690);
//! 2. the new mode's enter ([`World::enter_game_mode`]): release the old input group, unload for pregame, then run
//!    the common setup. Each mode then applies its input group and specific changes, including exploration and combat
//!    (`GameModeExplore::Enter` 0x0070E820), a panel's pause (`GameModeGUI::Enter` 0x007187D0), a conversation's start
//!    line played by the host and the game unpaused while it lasts (`GameModeDialog::Enter` 0x0068FE40), a cut's hold
//!    on the world (`GameModeCutscene::Enter` 0x00692980), the front end's box (`GameModePregame::Enter` 0x0064CB50), a
//!    load's bytes (`GameModeLoading::Enter`), character creation's pause (`GameModeCharGen::Enter` 0x00719540).
//!
//! What each mode holds that its enter and leave read is here too ([`ModeStates`]); the modes' other state stays where
//! its rules are (the cutscene mode's, the loading state, character creation's, the movie's, the picker's).

use super::game_mode_controller::FrameHost;
use super::roof_fade::ShowRoofsForScene;
use crate::gui::GameMode;
use crate::world::World;

/// The state the dialogue and GUI modes keep between their enter and their leave.
#[derive(Clone, Copy, Debug, Default, bevy_ecs::resource::Resource)]
pub struct ModeStates {
    pub(crate) dialog: DialogModeState,
    pub(crate) gui: GuiModeState,
}

impl ModeStates {
    /// Marks the active GUI mode finished after its last full-screen panel closes.
    pub fn finish_gui(&mut self) {
        self.gui.finished = true;
    }

    /// Clears the saved pre-dialogue pause state so `GameModeDialog::Leave` resumes play.
    pub fn clear_dialog_was_paused(&mut self) {
        self.dialog.was_paused = false;
    }

    /// Whether `GameModeDialog::Leave` will re-pause the world when the current conversation ends.
    #[must_use]
    pub fn dialog_was_paused(&self) -> bool {
        self.dialog.was_paused
    }
}

/// `GameModeDialog`'s bytes the controller, the leave and the abort read.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct DialogModeState {
    /// The mode's owner (+0x170), apart from its conversation's: the conversation's owner as `BeginConversation`
    /// (0x006913E0) stores it at the first shown line (0x006914AF), none (-1) once `ResetConversationState`
    /// (0x0068F420) has run since: from `EndConversation` (0x0068F676, a dialogue become a bark), `AbortConversation`
    /// (0x0068F5EF), a refused `AcceptData` (0x0068FDF8) and an enter whose start line does not play (0x0068FE8D). A
    /// dialogue's normal end resets nothing, so the owner stands until its delete's abort. `AbortConversation`
    /// (0x0068F470) resumes its effects ([`crate::conversation::walk::abort_conversation`]).
    pub(crate) owner: Option<u32>,
    /// The finished byte (+0x2BC): set by `MarkFinished` (0x0068D810) and by the enter where the start line does not
    /// play (0x0068FEB2), cleared by the first line's `BeginConversation` (0x0069173C); the leave does not write it, so
    /// the second take of the switch that leaves the mode still reads the mode finished.
    pub(crate) finished: bool,
    /// The leave is under way (+0x308, set at 0x006910FE, cleared at 0x006913BA): a participant asked about then is no
    /// longer one ([`World::is_participant`]).
    pub(crate) leaving: bool,
    /// The conversation began (`began`): set by `BeginConversation` (0x006913E0) at the first line shown, which
    /// activates the mode's input group and shows the roofs; the leave (0x006910D0) undoes those two only where it is
    /// set, and clears it.
    pub(crate) began: bool,
    /// The game was paused when the mode was entered (`wasPaused`, read at the enter's end, after the start line): the
    /// leave pauses it again.
    pub(crate) was_paused: bool,
}

/// `GameModeGUI`'s finished attribute (`IsFinished` 0x00718730), set by `SetFinished` (0x00717BA0) and cleared by the
/// enter; and its +0x95, whether the leave pops every full-screen screen: set by the enter (0x0071880C), cleared where
/// a load takes the world map up as its screen (`UseWorldMapAsScreen` 0x006C6060).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct GuiModeState {
    pub(crate) finished: bool,
    pub(crate) pop_full_screens_on_leave: bool,
}

impl World {
    /// The leave of the mode `old` (its slot +0x10, `Leave(next)`, called by `SwitchMode` at 0x00641DB0), `host`
    /// holding the conversation and the cut's player. The modes not listed leave nothing of their own here: their input
    /// layer is [`Self::enter_game_mode`]'s, explore's and combat's ability targeting is the input's.
    pub(super) fn leave_game_mode(&mut self, old: GameMode, host: &mut dyn FrameHost) {
        match old {
            GameMode::Dialog => self.dialogue_mode_leave(host),
            GameMode::Cutscene => self.cutscene_mode_leave(host),
            GameMode::Gui => self.gui_mode_leave(host),
            GameMode::CharGen => self.char_gen_mode_leave(),
            _ => {}
        }
    }

    /// The enter of `mode`, `old` the mode just left (`SwitchMode` at 0x00641E8B, after the mode is stored): the
    /// tutorials' switch (`SetEnabled` from explore's enter 0x0070E89C and from the leaves of explore 0x00711480 and
    /// the GUI mode 0x007188C0) and input leave, followed by the new mode's common setup and input group.
    /// No mode (-1) has no object and enters nothing (0x00641E50, [`GameMode::has_enter`]).
    pub(super) fn enter_game_mode(&mut self, mode: GameMode, old: GameMode, host: &mut dyn FrameHost) {
        let loading_kind = self.interface().loading_kind;
        self.interface_mut().tutorials.mode_changed_by(old, mode, loading_kind);
        self.leave_input_mode(old, mode);
        if !mode.has_enter() {
            return;
        }
        if mode == GameMode::Pregame {
            return self.pregame_mode_enter(old, host);
        }
        self.enter_any_mode(mode, old, host);
        match mode {
            GameMode::Explore | GameMode::Combat => self.game_mode_explore_enter(mode),
            GameMode::Gui => self.gui_mode_enter(host),
            GameMode::Dialog => self.dialogue_mode_enter(host),
            GameMode::Cutscene => self.cutscene_mode_enter(host),
            GameMode::Loading => self.loading_mode_enter(),
            GameMode::CharGen => self.char_gen_mode_enter(host),
            // The picker's finished byte (+0x98) is the constructor's; the one standing object is entered again, so
            // the enter starts it clear.
            GameMode::PartyPicker => self.interface_mut().picker_finished = false,
            _ => {}
        }
    }

    /// `GameMode::Enter` (0x00694AE0), which every mode's enter runs: the level-of-detail band pass asked at once
    /// (0x00694B99) and the save proxy's saving flag set or cleared where the mode has an opinion (its bytes +0x68 and
    /// +0x69). Finally [`crate::input::cursor::Idle::enter`] stores the current pointer and idle time
    /// (0x00694BD6 to 0x00694C08) before the derived mode activates its input group.
    fn enter_any_mode(&mut self, mode: GameMode, old: GameMode, host: &dyn FrameHost) {
        self.tell(crate::game::performing::BandPassAsked);
        if let Some(on) = crate::game_modes::screens::mode_saving(mode) {
            self.interface_mut().saving_flag = on;
        }
        let at = host.cursor_position(self);
        self.input_mut().idle_cursor.enter(at);
        self.enter_input_mode(old, mode);
    }

    /// `GameModeDialog::Enter` (0x0068FE40): the finished byte clear; the host's start line
    /// ([`FrameHost::enter_dialogue`], `PlayStartLine` at 0x0068FE81), which finishes the mode where it does not play
    /// and, at the first line it shows, begins the conversation (`BeginConversation` 0x006913E0, which is what makes
    /// the hostiles inactive: [`crate::conversation::dialogue_mode`]); the party's area slots let go
    /// (`RemoveMembersAreaEntries` 0x006300B0 at 0x0068FECB: the host's, on the switch published,
    /// [`GameMode::releases_party_area_slots`]) and the area's type 2 effects' visuals stopped
    /// (`ClearType2EffectVisualsInArea` 0x007F2FF0 at 0x0068FED0); then the pause found kept and the game unpaused
    /// (`SetPaused(0, 0)` at the enter's end), so a conversation runs unpaused.
    fn dialogue_mode_enter(&mut self, host: &mut dyn FrameHost) {
        self.mode_states_mut().dialog.finished = false;
        host.enter_dialogue(self);
        self.clear_current_area_type2_visuals(host);
        self.mode_states_mut().dialog.was_paused = self.paused();
        self.set_paused(false, false);
    }

    /// `GameModeDialog::Leave` (0x006910D0): the leaving byte set (0x006910FE), then under the `began` byte (cleared
    /// there) the hostiles a conversation that began made inactive let go (`ReactivateHostiles` 0x0068F7A0, their
    /// effects resumed inside the call with the host's tables, [`FrameHost::data`]), the mode's input group
    /// deactivated (`DeactivateDialogInputMode`) and roofs restored (`ShowRoofsForScene(true)`); the conversation
    /// deleted by the host ([`FrameHost::delete_conversation`]: `~Conversation` 0x007F0F50, its end action and its
    /// participants given back), the walkers kept out of its circle let go, the pause the enter found put back
    /// (`SetPaused(1, 0)`), and the leaving byte cleared (0x006913BA).
    fn dialogue_mode_leave(&mut self, host: &mut dyn FrameHost) {
        self.mode_states_mut().dialog.leaving = true;
        // Under the `began` byte (cleared there): reactivate hostiles (`ReactivateHostiles` 0x0068F7A0), take the
        // mode's input group (`DeactivateDialogInputMode`) and give back the roofs (`ShowRoofsForScene(true)`); the
        // camera rig's place put back is the host's.
        if std::mem::take(&mut self.mode_states_mut().dialog.began) {
            use crate::input::{modes::Slot, tables::Group};
            {
                let mut game = crate::game::Game::new(self, host.data(), None);
                crate::world::objects::script_commands::reactivate_hostiles(&mut game);
            }
            self.input_mut().modes.deactivate(Slot::GameMode, Group::GameModeDialog);
            self.tell(ShowRoofsForScene { restore: true });
        }
        host.delete_conversation(self);
        self.released_walkers_mut().0 = self.conversation_state_mut().keep_out.leave();
        if self.mode_states().dialog.was_paused {
            self.set_paused(true, false);
        }
        self.mode_states_mut().dialog.leaving = false;
    }

    /// `GameModeCutscene::Enter` (0x00692980): the mode's finished byte and subtitle cleared, the world's clocks
    /// stopped with the animation let run (`SetWorldClocksStopped(1)` at 0x00692B17, [`Self::set_held`]), the party's
    /// area slots let go (0x00692BFA: the host's, on the switch published, [`GameMode::releases_party_area_slots`]) and
    /// the area's type 2 effects' visuals stopped (0x00692BFF).
    fn cutscene_mode_enter(&mut self, host: &dyn FrameHost) {
        self.tell(ShowRoofsForScene { restore: false }); // 0x006929F4
        self.conversation_state_mut().cutscene_mode.enter();
        self.set_held(true);
        self.clear_current_area_type2_visuals(host);
    }

    /// `GameModeCutscene::Leave` (0x00692450): the subtitle cleared, the player torn down and its end script run by the
    /// host ([`FrameHost::end_cutscene`]) while the world is still held, then the clocks let go
    /// (`SetWorldClocksStopped(0)` at 0x006925F5).
    fn cutscene_mode_leave(&mut self, host: &mut dyn FrameHost) {
        self.conversation_state_mut().cutscene_mode.subtitle_mut().clear(None);
        host.end_cutscene(self);
        self.set_held(false);
        self.tell(ShowRoofsForScene { restore: true });
    }

    /// The dialogue's and the cut's enters alike, after the party's area slots are let go:
    /// `ClearType2EffectVisualsInArea` (0x007F2FF0) on the current area, a placeable's slot 0x94 answered from the
    /// host's tables ([`FrameHost::data`]).
    fn clear_current_area_type2_visuals(&mut self, host: &dyn FrameHost) {
        if let Some(area) = crate::game::party::selection::current_area(self) {
            self.clear_type2_effect_visuals_in_area(area, host.data());
        }
    }

    /// `GameModeGUI::Enter` (0x007187D0): the finished attribute cleared, the pause found kept (+0x94, read at
    /// 0x00718870) and the game paused (`SetPaused(1, 0)` at 0x0071887E). The default character's selection and the
    /// screen's show are the host's, on the mode entered.
    fn gui_mode_enter(&mut self, host: &mut dyn FrameHost) {
        self.mode_states_mut().gui = GuiModeState {
            finished: false,
            pop_full_screens_on_leave: true,
        };
        self.interface_mut().gui_was_paused = self.paused();
        self.set_paused(true, false);
        host.enter_gui(self);
    }

    /// `GameModeGUI::Leave` (0x007188C0), in order: the input mode let go (the host's input groups); every full-screen
    /// screen popped synchronously where +0x95 still stands (`DragonAgeGUISystem::PopAllFullScreens` 0x0060F240 via
    /// [`FrameHost::leave_gui`], before the next mode's enter); `GameMode::Leave`; the tutorials off where there is a
    /// module (`TutorialControl::SetEnabled(0)`); the game unpaused where it is paused and was not when the mode was
    /// entered (`SetPaused(0, 0)` at 0x007189A4).
    fn gui_mode_leave(&mut self, host: &mut dyn FrameHost) {
        if self.mode_states().gui.pop_full_screens_on_leave {
            self.interface_mut().full_screen_panel = false;
            host.leave_gui(self);
        }
        if self.get(self.module()).is_some() {
            self.interface_mut().tutorials.enabled = false;
        }
        if self.paused() && !self.interface().gui_was_paused {
            self.set_paused(false, false);
        }
    }

    /// `GameModeCharGen::Enter` (0x00719540): the finished byte cleared and the pause found kept
    /// ([`crate::gui::mode_effects::CharGenMode::enter`]), the game paused (`SetPaused(1, 0)` at 0x00719610), and for
    /// creation, not the level-up, the animation manager unpaused (slot 0x14 at 0x0071966D) so the figure moves while
    /// the game stands. `GUI_LEVEL_UP` is one of the twelve full-screen panels (`IsFullScreenPanelShown` 0x00606DB0),
    /// whereas `GUI_CHAR_GEN` is not: `full_screen_panel` and [`FrameHost::enter_chargen`] run before
    /// `OnGameModeChanged` (0x0060BC60) evaluates which HUD scenes remain visible.
    fn char_gen_mode_enter(&mut self, host: &mut dyn FrameHost) {
        let paused = self.paused();
        let enter = self.interface_mut().chargen.enter(paused);
        self.set_paused(true, false);
        if enter.unpause_animations {
            self.clock_mut().animation_pause.set_paused(false);
        }
        let level_up = self.interface().chargen.level_up;
        self.interface_mut().full_screen_panel = level_up;
        host.enter_chargen(self);
    }

    /// `GameModeCharGen::Leave` (0x00719690): the game unpaused where it is paused and was not when the mode was
    /// entered (`SetPaused(0, 0)` at 0x00719741).
    fn char_gen_mode_leave(&mut self) {
        if self.interface().chargen.leave(self.paused()) {
            self.set_paused(false, false);
        }
    }

    /// `GameModePregame::Enter` (0x0064CB50): first the module let go where one is loaded (`UnloadModule` 0x005D6A50
    /// at 0x0064CB9F, the host's [`FrameHost::pregame_unload`]), whoever asked for the mode (`ReturnToStartMenu`'s
    /// callers and `FailLoad`), so no caller unloads anything itself; then the box of the data its `AcceptData` took
    /// shown (+0x88 not null, `ShowPopup` 0x00606BD0 at 0x0064CCC4), a failed load's ([`Self::fail_load`]), over the
    /// start menu, its one button's label tested in the host's talk table (none without one, as `LocString::Resolve`
    /// finds nothing with no table, 0x004D1D9A). The data is the mode's, not the module's: it is read before the
    /// unload. The start menu, the scene, the theme and the scene's push are the host's (ui/credits.rs, over the tree's
    /// part, `Tree::game_mode_pregame_enter`); the first run's end is the options' part (`Options::end_first_run`), which
    /// the host saves to its file at the switch.
    fn pregame_mode_enter(&mut self, old: GameMode, host: &mut dyn FrameHost) {
        let popup = self.interface_mut().pregame.popup.take();
        host.pregame_unload(self); // CALL 0x005D6A50 at 0x0064CB9F
        // GameMode::Enter at 0x0064CBA6, then ActivateInputMode(0, "GameModePregame")
        // at 0x0064CBDA. Both must run on the world that survives the unload.
        self.enter_any_mode(GameMode::Pregame, old, host);
        if let Some(popup) = popup {
            let data = host.data();
            let label = popup.notice.as_ref().map_or(0, |n| n.label);
            let string = |id: u32| data.string(id as i32);
            self.interface_mut().show_popup(popup, label, string);
        }
    }

    /// `GameModeLoading::Enter`: the mode's level-of-detail gate cleared (0x006C5953) and its interruptible byte
    /// (+0x148, which `IsInterruptible` 0x006C58C0 reads; the store at 0x006C5966). `GameModeLoadingState::Begin`
    /// (0x006C50B0) does not touch that byte, so the enter alone clears it, each time the mode is entered. For a save
    /// (`LoadKind::Save`), `GameModeLoading::Worker` (0x006C6520) step 1 (`SaveWaitForKeyFrame`) runs after the old
    /// mode's leave (such as `GameModeGUI::Leave`), pausing the game (`SetPaused(1, 0)`) and opening the LOD gate
    /// (`loading_lod = true`).
    fn loading_mode_enter(&mut self) {
        self.interface_mut().loading_lod = false;
        self.interface_mut().loading.interruptible = false;
        if self.interface().load_kind() == Some(crate::gui::mode_effects::LoadKind::Save) {
            self.set_paused(true, false);
            self.set_loading_lod();
        }
    }
}
