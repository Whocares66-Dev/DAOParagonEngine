use super::GameMode;
use crate::gui::{Popup, mode_effects, screens};

/// A request on the game-mode controller's stack (`GameModeRequest`, 16 bytes: the mode, the mode it was asked in, the
/// force, the mode's data; `GameModeController::SetGameMode` 0x006414A0). The request owns its one datum until the take
/// hands it to the mode (`AcceptData`, slot 0x14, in `TakeRequest` 0x00640C60) or drops it with the request.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModeRequest {
    pub mode: GameMode,
    pub force: bool,
    /// The mode's data (the request's +0xC, a `GameModeData`), none where the request carries none.
    pub data: Option<ModeData>,
}

/// What a request for a mode that takes data carries (`GameModeData` and its derived records): a request for one of
/// the four modes whose slot 9 answers true ([`super::ModeSlots::takes_data`]) is dropped by the take where it carries none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModeData {
    /// `GameModeCutsceneData` (made by 0x00692150): the cut's name and LoadCutscene's replacements, which the host
    /// plays.
    Cutscene {
        name: String,
        replacements: Vec<(String, u32)>,
    },
    /// `GameModeDialogData`: the conversation, which the host starts as the request is taken.
    Conversation(ConversationRequest),
    /// `GameModeLoadingData`: the load's kind and what its routine needs, which the loading mode's `AcceptData`
    /// (0x006C6D90) takes.
    Loading(crate::game_modes::game_mode_loading::LoadingRequest),
    /// `GameModePregameData`: what the start menu shows as it is entered, which its `AcceptData` (0x0064CA30) takes.
    Pregame(PregameData),
}

/// `GameModePregameData` (0x0C bytes: +4 the scene, +8 the box), which `GameModePregame::AcceptData` (0x0064CA30)
/// copies into the mode (+0x84, +0x88) as the take hands it over, and the mode's enter (0x0064CB50) shows: the box
/// where there is one (`ShowPopup` at 0x0064CCC4), then the scene where it is not [`screens::NO_PREGAME_SCENE`]
/// (`ShowAndPushScene` at 0x0064CCD7). Only `ReturnToStartMenu` (0x005DD310: the credits' scene with bShowCredits, else
/// none) and a failed load (`FailLoad` 0x006C5A60: no scene, the failure's box) make one. With them the name of the
/// module whose own credits the scene is to show, which `ReturnToStartMenu` writes into the credits scene in its call
/// (0x005DD440 to 0x005DD4CF); here it goes with the scene, and the host's enter names the file by it, having the
/// resources ([`mode_effects::return_to_start_menu_credits_name`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PregameData {
    /// The scene pushed (+4): 62, the credits, or none.
    pub scene: i32,
    /// The box shown (+8): a failed load's.
    pub popup: Option<Popup>,
    /// The module whose credits the scene shows: none without credits or without a module.
    pub credits_module: Option<String>,
}

impl Default for PregameData {
    /// No scene and no box: the box the mode's constructor (0x0064D520) clears; its scene it leaves unwritten, and no
    /// enter comes before a request's data is taken.
    fn default() -> Self {
        Self {
            scene: screens::NO_PREGAME_SCENE,
            popup: None,
            credits_module: None,
        }
    }
}

/// A conversation asked for: its owner, its other party (`Conversation::Open`'s second id, 0x007EF310: +0x2C), the
/// owner's tag, the conversation's file and whether it is forced (a slideshow's).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConversationRequest {
    pub owner: u32,
    pub other: u32,
    pub tag: String,
    pub file: String,
    pub forced: bool,
}

/// Whether the game mode controller lets a save be made now (0x006CB740, DAOLib dev/script_commands/players.md "The
/// slot and the gates"): not while a switch to loading (9) is queued (an area transition asked for and not yet begun),
/// nor in the loading mode with a load of kind 2 (a saved game's load) or 3 (saving), the kind `GetLoadKind`
/// (0x006C58D0) answers. Every other mode lets it, combat, a conversation, a cutscene and GM_DEAD included: the exe
/// refuses none of them (the proxy's +0x5C, which GM_DEAD turns off, gates manual and quick saves only).
///
/// `SaveLoadProxy::CanSaveOrLoad` (0x006CB740): shut while `GameModeController::HasLoadingRequest` (0x00640360, the
/// CALL at 0x006CB755) finds a request for 9 on the controller's stack (+0xA0, any entry: the loop at 0x00640370 does
/// not stop at the first), an area transition asked for and not yet begun being such a request; open away from loading
/// (`IsLoading` 0x00640070, the current mode +0x78 is 9); in loading, shut where the loading mode's kind (its slot
/// +0x34, called at 0x006CB77D) is 2 or 3 (`CMP AX` at 0x006CB782, 0x006CB788), open for any other.
pub fn may_autosave(world: &crate::world::World) -> bool {
    use mode_effects::LoadKind;

    let controller = world.game_mode_controller();
    if controller.has_loading_request() {
        return false;
    }
    // IsLoading, CALL 0x00640070 at 0x006CB760.
    // The kind, `GetLoadKind` 0x006C58D0 through slot +0x34; 2 and 3 refused (`CMP AX` at 0x006CB782, 0x006CB788).
    controller.mode() != GameMode::Loading
        || !matches!(world.interface().load_kind(), Some(LoadKind::GameLoad | LoadKind::Save))
}
