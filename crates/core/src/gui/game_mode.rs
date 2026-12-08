//! The game mode: the mode controller's current mode (`GameModeController`, `app+0x114`), numbered as script.ldf's
//! `GM_*` constants number it (DAOLib dev/script_commands/game_modes.md, dev/TURN_BASED.md "The game mode's change").
//!
//! A script sees and asks for the mode as an int (GetGameMode 529, SetGameMode 530, `EVENT_TYPE_GAMEMODE_CHANGE`'s
//! ints); those edges convert with `as i32` and [`GameMode::try_from`]. Everything else holds the variant.
//!
//! The mode is also Bevy's state (`States`): the controller's switch, which stays core's rule and owns the current
//! mode, is published as `State<GameMode>` at the switch's point of the frame
//! ([`crate::game_modes::game_mode_controller::publish_switch`]), for presentation to read, with [`ExploreOrCombat`]
//! the state computed from it.

pub use paragon_types::game_mode::{ExploreOrCombat, GameMode, ModeSlots};

/// What a movie mode does with its queue (`GameModeMovie::Update` 0x006DC200, `Finish` 0x006DC040, `QueueMovie`
/// 0x006DC660): the host plays the movie in [`Self::current`] and reports each frame whether its player is still going.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MovieMode {
    /// The mode is playing (+0x0 of its data): cleared by `Finish` once the queue is empty.
    pub active: bool,
    /// The movies waiting, in order.
    pub queue: std::collections::VecDeque<String>,
    /// The movie playing.
    pub current: Option<String>,
    /// `Finish` goes back to the start menu once the queue is empty, once (+0x14).
    pub return_to_start_menu: bool,
    /// The no-movies byte (+0x99): the constructor's copy (`GameModeMovie::GameModeMovie` 0x006DC5A0, at 0x006DC62D) of
    /// DragonAge.ini's `[DebugOptions] DisableMovies` (ClientOptions +0x6C4, `Options::disable_movies`), made once with
    /// the controller's modes (`GameModeController::Initialize` 0x00641870), after the options are read. While it is
    /// set `PlayMovie` (0x006DC680) and `PlayStartupMovies` (0x006DC730) do nothing.
    pub disabled: bool,
}

impl MovieMode {
    /// `GameModeMovie::Finish` (0x006DC040) with its queue empty clears the not-finished byte (+0x84, 0x006DC0F9):
    /// `IsFinished` (0x006DC3A0) answers true, and the controller's update (`World::tick`, CALL 0x00641F9A) takes the
    /// request waiting.
    pub fn finish(&mut self) {
        self.active = false;
    }

    /// `GameModeMovie::HandleMessage_SkipMovieMessage` (0x006DC130): whether a skip finishes the movie playing
    /// (`Finish` 0x006DC040, which stops it: the next queued one starts, or with none the mode ends). Refused while
    /// `[Movies] FirstRun` is set (`ClientOptions`+0x540, the JNZ at 0x006DC146; `Options::first_run`). The message is
    /// handled either way.
    pub fn handle_message_skip_movie_message(first_run: bool) -> bool {
        !first_run
    }
}

mod requests;

pub use requests::{ConversationRequest, ModeData, ModeRequest, PregameData, may_autosave};

#[cfg(test)]
mod controller_tests;
#[cfg(test)]
mod credits_tests;
#[cfg(test)]
mod frame_tests;
#[cfg(test)]
mod scene_tests;
