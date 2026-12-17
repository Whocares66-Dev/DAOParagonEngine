//! Test helpers for filing requests and driving mode transitions on [`World`].

use super::{FrameHost, NoHost};
use crate::gui::{ConversationRequest, GameMode};
use crate::world::World;

impl crate::gui::ModeData {
    /// For tests: the datum a request for `mode` carries where the mode takes one
    /// ([`crate::gui::ModeSlots::takes_data`]), as plain as its asker makes it: a conversation of no file (which
    /// [`NoHost`] accepts), a cut of no name, an area transition to nowhere (kind 7, whose routine is not run by the
    /// switch), a start menu with no scene and no box. None for any other mode, whose request carries none.
    pub(crate) fn for_test(mode: GameMode) -> Option<Self> {
        match mode {
            GameMode::Dialog => Some(Self::Conversation(ConversationRequest::default())),
            GameMode::Cutscene => Some(Self::Cutscene {
                name: String::new(),
                replacements: Vec::new(),
            }),
            GameMode::Loading => Some(Self::Loading(
                crate::game_modes::game_mode_loading::LoadingRequest::AreaTransition(Default::default()),
            )),
            GameMode::Pregame => Some(Self::Pregame(crate::gui::PregameData::default())),
            _ => None,
        }
    }
}

impl World {
    /// For tests: a request for `mode` filed as its asker files it (`SetGameMode` 0x006414A0, with
    /// [`crate::gui::ModeData::for_test`]'s datum), the save proxy's flag cleared for a base mode that turns saving off
    /// ([`Self::set_game_mode`]); nothing switched.
    pub(crate) fn ask_mode(&mut self, mode: GameMode, force: bool) {
        if self
            .game_mode_controller_mut()
            .set_game_mode(mode, force, crate::gui::ModeData::for_test(mode))
        {
            self.interface_mut().saving_flag = false;
        }
    }

    /// For tests: `mode` asked for ([`Self::ask_mode`]) and the controller's update run (`Update` 0x00641F90), as the
    /// game does it: the take (`TakeRequest` 0x00640C60) switches where the current mode gives way (no mode, a base
    /// mode, a finished mode, an interruptible one with the queue not empty), the oldest request on the queue first,
    /// and otherwise the request waits.
    pub(crate) fn ask_and_take(&mut self, mode: GameMode, force: bool) {
        self.ask_and_take_with(mode, force, &mut NoHost);
    }

    /// [`Self::ask_and_take`] with `host` handed to the update.
    pub(crate) fn ask_and_take_with(&mut self, mode: GameMode, force: bool, host: &mut dyn FrameHost) {
        self.ask_mode(mode, force);
        self.update_game_mode(host);
    }

    /// For tests: `mode` entered as the game enters one ([`Self::ask_and_take`], forced), so the old mode is left, the
    /// new one entered and the module told; it fails where the update did not enter the mode (the current mode gives
    /// way to no request).
    pub(crate) fn enter_mode(&mut self, mode: GameMode) {
        self.ask_and_take(mode, true);
        assert_eq!(
            self.game_mode_controller().mode(),
            mode,
            "the update did not enter the mode asked"
        );
    }

    /// For tests: the data of the newest start-menu request waiting on the queue (`GameModePregameData`), none where no
    /// such request waits.
    pub(crate) fn pregame_asked(&self) -> Option<&crate::gui::PregameData> {
        self.game_mode_controller()
            .requests
            .iter()
            .rev()
            .find_map(|r| match &r.data {
                Some(crate::gui::ModeData::Pregame(data)) => Some(data),
                _ => None,
            })
    }
}

/// The dialogue mode's leave with what a stopped conversation does inside it: the closure run once, where the leave
/// deletes the conversation ([`World::leave_dialogue_with`]).
struct DuringLeave<F>(Option<F>);

impl<F: FnOnce(&mut World)> FrameHost for DuringLeave<F> {
    fn delete_conversation(&mut self, world: &mut World) {
        if let Some(during_leave) = self.0.take() {
            during_leave(world);
        }
    }
}

/// The host's calls of before the controller's update owned every switch, for the tests written against them: each is
/// the request filed or the fact reported, then the controller's update.
impl World {
    /// The dialogue mode finished and left by the controller's update: `during_leave` runs where the dialogue mode's
    /// leave (`GameModeDialog::Leave` 0x006910D0) deletes the conversation, after the hostiles' reactivation and while
    /// the mode is still 4, before the next mode's enter and its event 60. Where the mode is no longer 4 it runs all
    /// the same, once.
    pub(crate) fn leave_dialogue_with(&mut self, during_leave: impl FnOnce(&mut Self)) {
        let mut leave = DuringLeave(Some(during_leave));
        if self.mark_dialogue_finished() {
            self.update_game_mode(&mut leave);
        }
        leave.delete_conversation(self);
    }

    pub(crate) fn leave_cutscene(&mut self) {
        if self.mark_cutscene_finished() {
            self.update_game_mode(&mut NoHost);
        }
    }

    pub(crate) fn leave_dialogue(&mut self) {
        self.leave_dialogue_with(|_| {});
    }

    /// The loading mode finished (its active byte clear, so `IsFinished` 0x006C51E0 answers true) and left by the
    /// controller's update, the queue first, then the base request.
    pub(crate) fn leave_loading(&mut self) {
        if self.game_mode_controller().current == GameMode::Loading {
            self.interface_mut().loading.active = false;
            self.update_game_mode(&mut NoHost);
        }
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
            self.set_paused(paused, false);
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

    /// The loading mode entered at `kind` as a load of that kind enters it: the request of its family filed and taken
    /// by the controller's update (a saved game's for 2, a new game's for 8, a manual save of slot 1 for 3, a
    /// transition for the rest), then, for a kind no request carries (4, 5 and 6: a transition's routine sets them),
    /// the kind set.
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
