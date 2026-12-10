//! Loading kinds, request acceptance, and failure handling.

/// The loading mode's kind (`GameModeLoadingData` +0, `GameModeLoading::GetLoadKind` 0x006C58D0), which is also its
/// state: `Update` (0x006C9680) runs the routine of the kind, then `GameMode::Update`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum LoadKind {
    /// A saved game's load (the load request's flag set).
    GameLoad = 2,
    /// A save being made (the worker, 0x006C6520).
    Save = 3,
    /// An area list swap (0x006C8800).
    AreaListSwap = 4,
    /// The light loading (`UpdateLightLoading`).
    LightLoading = 5,
    /// The area's load steps (`AreaLoadSteps`, step 5 at 0x006C9186), where a game load ends.
    AreaLoadSteps = 6,
    /// An area transition, or character creation's end.
    AreaTransition = 7,
    /// A new game's load (the same routine as 2).
    NewGame = 8,
}

impl LoadKind {
    /// A kind from the exe's number; 0 and the numbers no `Update` case takes (1 is the kind `UpdateAreaTransition`
    /// sets when `ReadArrivalPoint` set none, [`LOAD_KIND_NO_ARRIVAL`]: the switch of `GameModeLoading::Update`
    /// 0x006C9680 has cases 2 to 8 only, so no routine runs for it) are none.
    pub fn from_i32(n: i32) -> Option<Self> {
        Some(match n {
            2 => Self::GameLoad,
            3 => Self::Save,
            4 => Self::AreaListSwap,
            5 => Self::LightLoading,
            6 => Self::AreaLoadSteps,
            7 => Self::AreaTransition,
            8 => Self::NewGame,
            _ => return None,
        })
    }

    /// Whether `SetLoadKind` (0x006C63F0) calls `UseWorldMapAsScreen` (0x006C6060) for the kind: 4 (CALL 0x006C647A), 5
    /// (0x006C64AC) and 7 (0x006C64CF) do, no other kind.
    pub fn uses_world_map_as_screen(kind: i32) -> bool {
        Self::from_i32(kind).is_some_and(Self::is_area_change)
    }

    fn is_area_change(self) -> bool {
        matches!(self, Self::AreaListSwap | Self::LightLoading | Self::AreaTransition)
    }

    /// Whether `SetLoadKind` (0x006C63F0) ends the load for the kind: 0 (no kind, what `FailLoad` 0x006C5A60 sets) and
    /// 1 (the arrival point read) take the case at 0x006C64E5, which clears the state's active byte (`MOV byte ptr
    /// [EAX + 0x4], 0` at 0x006C64EB), so `IsFinished` (0x006C51E0) answers true. Every other kind's case leaves the
    /// byte or begins the state; a kind above 8 takes no case (the `JA` at 0x006C6405).
    pub fn ends_load(kind: i32) -> bool {
        matches!(kind, 0 | LOAD_KIND_NO_ARRIVAL)
    }

    /// Whether `SetLoadKind` (0x006C63F0) runs `GameModeLoading::BeginFade` (0x006C60F0) for the kind: 6 alone (the
    /// CALL at 0x006C64C4). Its case calls neither `UseWorldMapAsScreen` nor `SetScreen`, so the load's screen stays as
    /// the kind before it chose it.
    pub fn begins_fade(self) -> bool {
        self == Self::AreaLoadSteps
    }

    /// The popup string a failed load of this kind shows when its code names none (`FailLoad` 0x006C5A60): a game
    /// load's or a new game's, an area change's; none for a save and the rest.
    pub fn failure_string(self) -> u32 {
        match self {
            Self::GameLoad | Self::NewGame => 0x609F6,
            kind if kind.is_area_change() => 0x609F8,
            _ => 0,
        }
    }
}

/// Phases of `GameModeLoading::UpdateGameLoad` (0x006C76F0) where the loading mode updates its interruptible byte
/// (+0x148, `IsInterruptible` 0x006C58C0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum LoadPhase {
    /// Phase 0xB: `CCPlayer::LoadFromSavegame` (0x0069DBB0 at 0x006C7F2B).
    LoadPlayer = 0xB,
    /// Phase 0xC: sets `LoadingFlags::interruptible` at 0x006C7F70 for a new game with no start cutscene or start
    /// area (+0x68 and +0x149 both clear).
    NewSave = 0xC,
    /// Phase 0xD: clears `LoadingFlags::interruptible` at 0x006C7F9F as the area list phase begins.
    AreaList = 0xD,
}

/// The loading mode's small answers, from its data: `IsFinished` (0x006C51E0) is the state's active byte (+0xAC +4)
/// clear; `IsInterruptible` (0x006C58C0) is +0x148, set in `LoadPhase::NewSave` for a new game with no start cutscene
/// or start arrival (0x006C7F70) and cleared in `LoadPhase::AreaList` (0x006C7F9F). `ShouldUpdateLod` (0x006C58E0) is
/// the mode's byte +0x14B, kept as `crate::gui::Interface::loading_lod` (`GameMode::should_update_lod`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LoadingFlags {
    /// The load is under way (the state's byte set by `GameModeLoadingState::Begin` 0x006C50B0, which also clears its
    /// fields).
    pub active: bool,
    pub interruptible: bool,
}

impl LoadingFlags {
    /// `IsFinished`.
    pub fn is_finished(&self) -> bool {
        !self.active
    }

    /// `GameModeLoading::IsInterruptible` (0x006C58C0, vftable slot 12): the mode's interruptible byte (`MOV AL,
    /// [ECX+0x148]`).
    pub fn is_interruptible(&self) -> bool {
        self.interruptible
    }

    /// `GameModeLoading::UpdateGameLoad` (0x006C76F0): updates the interruptible byte (+0x148) for `phase`.
    /// - `LoadPhase::NewSave` (0xC): sets `interruptible = true` at 0x006C7F70 when `!saved_game && !start_arrival`
    ///   (a new game whose arrival point no start cutscene or start area gave: +0x68 and +0x149 both clear); leaves
    ///   it unchanged otherwise.
    /// - `LoadPhase::AreaList` (0xD): clears `interruptible = false` at 0x006C7F9F.
    /// - Every other phase leaves `interruptible` unchanged.
    pub fn update_game_load(&mut self, phase: LoadPhase, saved_game: bool, start_arrival: bool) {
        match phase {
            LoadPhase::NewSave if !saved_game && !start_arrival => self.interruptible = true,
            LoadPhase::AreaList => self.interruptible = false,
            _ => {}
        }
    }
}

/// A load's failure (`GameModeLoading::FailLoad` 0x006C5A60): the module unloaded and the save deleted, the code kept
/// as the state, the kind cleared, and the pregame mode (8) entered, with a message box when a string applies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadFailure {
    /// The log's reason, when the code has one.
    pub reason: Option<&'static str>,
    /// The talk-table string of the message box, 0 for none (the pregame mode then gets none).
    pub string: u32,
}

impl LoadFailure {
    /// The message box `FailLoad` builds for the pregame mode's data (0x006C5B51 to 0x006C5BA4): its text the failure's
    /// string, no input field (`PopupData` +0x138 cleared at 0x006C5B8D), its one button labelled [`FAIL_POPUP_BUTTON`]
    /// (the string at +0x28) and sending [`FAIL_POPUP_EVENT`] (the callback at +0xC8). None where no string applies
    /// (the `JZ` at 0x006C5B4F): the data's box is then null. Like the unreadable save's box it has no popups.gda row
    /// and no owner.
    pub fn popup(&self) -> Option<crate::gui::Popup> {
        (self.string != 0).then(|| crate::gui::Popup {
            message: self.string as i32,
            kind: 0,
            owner: crate::scripting::value::OBJECT_INVALID,
            input: false,
            default_input: 0,
            notice: Some(crate::gui::Notice {
                label: FAIL_POPUP_BUTTON as i32,
                callback: FAIL_POPUP_EVENT.to_owned(),
            }),
            argument: None,
        })
    }
}

/// The failure codes the exe raises.
pub const FAIL_NO_IFO: i32 = 0x11;
pub const FAIL_LOAD_AREA: i32 = 0x12;
pub const FAIL_BAD_SAVE: i32 = 0x21;
pub const FAIL_VERSION: i32 = 0x22;
pub const FAIL_CHARACTER: i32 = 0x23;

/// The message box's close event, and its second string (the button).
pub const FAIL_POPUP_EVENT: &str = "GUI.DialogBoxClosed";
pub const FAIL_POPUP_BUTTON: u32 = 0x4F76B;

/// What a failure of `code` in a load of `kind` (the loading mode's number, 0 for none) shows.
pub fn fail_load(kind: i32, code: i32) -> LoadFailure {
    let (reason, message) = match code {
        FAIL_NO_IFO => (Some("COULD NOT LOAD IFO"), None),
        FAIL_LOAD_AREA => (Some("LOAD AREA FAILED"), None),
        FAIL_BAD_SAVE => (
            Some("BAD SAVE GAME"),
            Some(crate::gui::load_slot::LOAD_FAILED_TEXT as u32),
        ),
        FAIL_VERSION => (Some("VERSION MISMATCH"), Some(0x609F7)),
        FAIL_CHARACTER => (Some("FAILED CHARACTER LOAD"), Some(0x609F7)),
        _ => (None, None),
    };
    let string = message.unwrap_or_else(|| LoadKind::from_i32(kind).map_or(0, LoadKind::failure_string));
    LoadFailure { reason, string }
}

/// A request for the loading mode as `GameModeLoading::AcceptData` (0x006C6D90) sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadRequest {
    /// Kind 2 or 8: a saved game's load or a new game's; always taken.
    Game,
    /// Kind 3: a save, of this save kind (+0xD4; 3 the post-campaign save).
    Save { save_kind: i32 },
    /// Kind 4, 5 or 7: an area change, taken always.
    Area,
    /// Kind 6, or a kind outside 2 to 8: the jump table's entry for 6 and the range test (JA at 0x006C6E09) both return
    /// false, so the mode is not entered.
    Refused,
}

impl LoadRequest {
    /// The request of the loading kind `kind` (the request's word +4); `save_kind` is its +0xD4, read only for a save.
    pub fn for_kind(kind: i32, save_kind: i32) -> Self {
        // The jump table 0x006C6EC0 (JMP at 0x006C6E0B) indexed by kind - 2: its entries for 2 and 8, 3, and 4, 5 and
        // 7; the entry for 6, and a kind outside 2 to 8 (JA at 0x006C6E09), return false.
        match LoadKind::from_i32(kind) {
            Some(LoadKind::GameLoad | LoadKind::NewGame) => Self::Game,
            Some(LoadKind::Save) => Self::Save { save_kind },
            Some(kind) if kind.is_area_change() => Self::Area,
            _ => Self::Refused,
        }
    }
}

/// `GameModeLoading::AcceptData` (0x006C6D90): whether the loading mode takes a request. A save (kind 3) is refused
/// while other requests wait in the controller's queue (+0xA0 to +0xA4 not empty), unless it is the post-campaign save
/// (the request's +0xD4 is 3: the CMP/JNZ at 0x006C6DEC), and refused where the mode of the controller's base request
/// (+0x8C, read at 0x006C6DEE; stored by `SetGameMode`'s base branch at 0x00641666) does not enable saving (that
/// mode's +0x69, tested at 0x006C6DFE; explore's constructor alone sets it, 0x00713EAF, and combat's clears it again,
/// 0x0076E9EC: [`crate::game_modes::screens::mode_saving`]). The current mode (+0x78) plays no part: a save asked under
/// a panel standing over explore is taken, and one asked in explore once combat has been asked for is refused. A
/// kind 6 or out of range is refused (0x006C6E09); everything else is taken.
///
/// A base request for no mode (-1) makes the exe index its mode table (+0x58) at -1, which is no mode object; the
/// save is refused here.
pub fn accepts_load_request(
    request: LoadRequest,
    controller: &crate::game_modes::game_mode_controller::GameModeController,
) -> bool {
    match request {
        LoadRequest::Save { save_kind } => {
            let post_campaign = save_kind == crate::save::ask::SaveKind::PostCampaign.number();
            if !controller.requests().is_empty() && !post_campaign {
                return false;
            }
            crate::game_modes::screens::mode_saving(controller.base_request_mode()) == Some(true)
        }
        LoadRequest::Game | LoadRequest::Area => true,
        LoadRequest::Refused => false,
    }
}

/// The kind `UpdateAreaTransition` (0x006C7380) sets where `ReadArrivalPoint` (0x006C7080) set none (`PUSH 0x1` at
/// 0x006C73AE, slot +0x38 at 0x006C73B2): a kind no `Update` case takes, which [`LoadKind::ends_load`].
pub const LOAD_KIND_NO_ARRIVAL: i32 = 1;
