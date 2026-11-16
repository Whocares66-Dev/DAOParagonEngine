//! What the game modes do on entering, leaving and updating, beyond the controller's switch ([`super::game_mode`]): the
//! loading mode's kinds, phases, failure and acceptance, character creation's pause, the party picker's opening and
//! closing, the fly camera's clip planes, the screen set under the GUI mode. Read from the GOG exe for the exe ledger
//! (GameModes, #169): `GameModeLoading` 0x006C51E0 to 0x006C9680, `GameModeCharGen` 0x00719540/0x00719690,
//! `GameModePartyPicker::Update` 0x0076C720, `GameModeFlyCam` 0x0076D4A0/0x0076D560, `GameModeGUI::SetScreen` 0x007183C0.
//!
//! The input groups each mode's enter and leave activate are the app's (`input/contexts.rs`); what the host does at each
//! step (the load's work, the screens) stays the host's. These are the rules it follows.

use super::game_mode::GameMode;
use crate::math::Vec3;

/// The loading mode's kind (`GameModeLoadingData` +0, `GameModeLoading::GetLoadKind` 0x006C58D0), which is also its state:
/// `Update` (0x006C9680) runs the routine of the kind, then `GameMode::Update`.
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
    /// A kind from the exe's number; 0 and the numbers no `Update` case takes (1 is the kind `UpdateAreaTransition` sets when
    /// `ReadArrivalPoint` set none, [`LOAD_KIND_NO_ARRIVAL`]: the switch of `GameModeLoading::Update` 0x006C9680 has cases 2 to 8 only, so no routine runs for it)
    /// are none.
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

    /// Whether `SetLoadKind` (0x006C63F0) calls `UseWorldMapAsScreen` (0x006C6060) for the kind: 4 (CALL 0x006C647A), 5 (0x006C64AC)
    /// and 7 (0x006C64CF) do, no other kind.
    pub fn uses_world_map_as_screen(kind: i32) -> bool {
        matches!(
            Self::from_i32(kind),
            Some(Self::AreaListSwap | Self::LightLoading | Self::AreaTransition)
        )
    }

    /// Whether `SetLoadKind` (0x006C63F0) ends the load for the kind: 0 (no kind, what `FailLoad` 0x006C5A60 sets) and 1 (the
    /// arrival point read) take the case at 0x006C64E5, which clears the state's active byte (`MOV byte ptr [EAX + 0x4], 0`
    /// at 0x006C64EB), so `IsFinished` (0x006C51E0) answers true. Every other kind's case leaves the byte or begins the
    /// state; a kind above 8 takes no case (the `JA` at 0x006C6405).
    pub fn ends_load(kind: i32) -> bool {
        matches!(kind, 0 | 1)
    }

    /// Whether `SetLoadKind` (0x006C63F0) runs `GameModeLoading::BeginFade` (0x006C60F0) for the kind: 6 alone (the CALL at
    /// 0x006C64C4). Its case calls neither `UseWorldMapAsScreen` nor `SetScreen`, so the load's screen stays as the kind
    /// before it chose it.
    pub fn begins_fade(self) -> bool {
        self == Self::AreaLoadSteps
    }

    /// The routine `GameModeLoading::Update` runs for the kind.
    pub fn routine(self) -> LoadRoutine {
        match self {
            Self::GameLoad | Self::NewGame => LoadRoutine::GameLoad,
            Self::Save => LoadRoutine::Worker,
            Self::AreaListSwap => LoadRoutine::AreaListSwap,
            Self::LightLoading => LoadRoutine::LightLoading,
            Self::AreaLoadSteps => LoadRoutine::AreaLoadSteps,
            Self::AreaTransition => LoadRoutine::AreaTransition,
        }
    }

    /// The popup string a failed load of this kind shows when its code names none (`FailLoad` 0x006C5A60): a game load's or a
    /// new game's, an area change's; none for a save and the rest.
    pub fn failure_string(self) -> u32 {
        match self {
            Self::GameLoad | Self::NewGame => 0x609F6,
            Self::AreaListSwap | Self::LightLoading | Self::AreaTransition => 0x609F8,
            _ => 0,
        }
    }
}

/// The loading mode's per-kind update routines (0x006C9680).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadRoutine {
    GameLoad,
    Worker,
    AreaListSwap,
    LightLoading,
    AreaLoadSteps,
    AreaTransition,
}

/// The loading mode's small answers, from its data: `IsFinished` (0x006C51E0) is the state's active byte (+0xAC +4) clear;
/// `IsInterruptible` (0x006C58C0) is +0xC4, set in [`LoadPhase::NewSave`] for a new game with no start cutscene and cleared in
/// [`LoadPhase::AreaList`]. `ShouldUpdateLod` (0x006C58E0) is the mode's byte +0x14B, kept as
/// [`crate::interface::Interface::loading_lod`] (`GameMode::should_update_lod`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LoadingFlags {
    /// The load is under way (the state's byte set by `GameModeLoadingState::Begin` 0x006C50B0, which also clears its fields).
    pub active: bool,
    pub interruptible: bool,
}

impl LoadingFlags {
    /// `IsFinished`.
    pub fn is_finished(&self) -> bool {
        !self.active
    }

    /// `GameModeLoading::IsInterruptible` (0x006C58C0, vftable slot 12): the mode's interruptible byte (`MOV AL, [ECX+0x148]`).
    pub fn is_interruptible(&self) -> bool {
        self.interruptible
    }
}

/// The phases of a game load (`GameModeLoading::UpdateGameLoad` 0x006C76F0 runs one per update, `SetDword_0x64` going on to
/// the next; the kinds 2 and 8 both). The host does each one's work; this is the order, and what each waits for or asks of
/// the saved game.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum LoadPhase {
    /// Release the graphics caches, pause the game (`SetPaused(1)`), the play time reset, telemetry.
    Begin = 1,
    /// The graphics device's reset.
    ResetDevice,
    /// Unload the module, release caches, delete the save's game when it is not a load of one.
    UnloadModule,
    /// The world database reset.
    ResetWorldDatabase,
    /// A saved game's data parsed (a failure is 0x21, BAD SAVE GAME), the time scale reset, the world database read from the
    /// save, the effect id counter set from its game state (a new game's, or a game state without the field, from 1:
    /// 0x006C7A03; a save without a game state leaves it, the `JZ` at 0x006C7991).
    ParseSave,
    /// The module's resources and the sound projects.
    ModuleResources,
    /// The module made and its campaign `.cif` opened.
    MakeModule,
    /// The text table's gender set from the saved hero (a new game: the default), then `CCModule::Load`; its failure code is the load's.
    LoadModule,
    /// The arrival point: a new game's from the cutscene start or the start area's row, a saved game's from the module's.
    ArrivalPoint,
    /// The party made (`CreateParty`, the saved party list's size).
    CreateParty,
    /// The saved player loaded (failure 0x23).
    LoadPlayer,
    /// A new game's save made and the AI master updated; the load becomes interruptible (a new game, no start cutscene).
    NewSave,
    /// Interruptible off; the area row by tag read, the area list made and read (failure 0x12).
    AreaList,
    /// The resource tree set to the area.
    SetResourceTree,
    /// The resource tree's update, until it is done.
    UpdateResourceTree,
    /// A saved game's party loaded.
    LoadParty,
    /// The module's areas loaded, until they are (failure the module's code).
    LoadAreas,
    /// A saved game's AI master loaded.
    LoadAi,
    /// The switch to the arrival area (`SwitchToArrivalArea` 0x006C5C50).
    SwitchToArrivalArea,
    /// Waits while any object loads, then `CCModule::OnGameLoaded` (a failure code is the load's).
    OnGameLoaded,
    /// The party placed and its selection restored.
    PlaceParty,
    /// Every area's +0x234 cleared.
    ClearAreaMarks,
    /// The load's end: the area's name kept, the kind becomes [`LoadKind::AreaLoadSteps`], the game unpaused.
    Finish,
}

impl LoadPhase {
    /// The phase after this one, none after the last.
    pub fn next(self) -> Option<Self> {
        Self::from_u8(self as u8 + 1)
    }

    /// A phase by the exe's number (1 to 0x17).
    pub fn from_u8(n: u8) -> Option<Self> {
        use LoadPhase::*;
        const ALL: [LoadPhase; 23] = [
            Begin,
            ResetDevice,
            UnloadModule,
            ResetWorldDatabase,
            ParseSave,
            ModuleResources,
            MakeModule,
            LoadModule,
            ArrivalPoint,
            CreateParty,
            LoadPlayer,
            NewSave,
            AreaList,
            SetResourceTree,
            UpdateResourceTree,
            LoadParty,
            LoadAreas,
            LoadAi,
            SwitchToArrivalArea,
            OnGameLoaded,
            PlaceParty,
            ClearAreaMarks,
            Finish,
        ];
        ALL.get(usize::from(n.checked_sub(1)?)).copied()
    }

    /// Whether the phase may stay for further updates before the next (a wait): the resource tree's update, the areas' load,
    /// the objects still loading.
    pub fn may_wait(self) -> bool {
        matches!(self, Self::UpdateResourceTree | Self::LoadAreas | Self::OnGameLoaded)
    }

    /// Whether the phase works on a saved game's data only (and so does nothing for a new game): the party's load (its
    /// `CMP byte ptr [EDI + 0x68], 0` / `JZ` at 0x006C816F past `CCParty::Load`) and the AI master's (0x006C81CB past
    /// `AIMaster::Load`). The save's parse does a new game's part too (the time scale reset at 0x006C7940, the effect ids from
    /// 1 at 0x006C7A03), and the player's load runs for both (`LoadFromSavegame` at 0x006C7F2B, no test of the flag).
    pub fn saved_game_only(self) -> bool {
        matches!(self, Self::LoadParty | Self::LoadAi)
    }
}

/// What the host's work for a phase of a game load answered, as `GameModeLoading::UpdateGameLoad` (0x006C76F0) reads it
/// from the phase's call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhaseWork {
    /// The work is done (every phase that neither fails nor waits answers this).
    Done,
    /// Not done yet: the resource tree's update answered false (0x006C8147), the module's areas are loading (`LoadAreas`
    /// answered 0, 0x006C81B4), an object still loads (`IsAnyObjectLoading`, 0x006C823F).
    Waiting,
    /// The work failed: the save's parse (`SaveGame::ParseData` false, 0x006C792A), the player's load
    /// (`LoadFromSavegame` false, 0x006C7F32), the area list (no row for the area's tag, 0x006C7FDD, or `ReadAreas`
    /// false, 0x006C80B5), with no code of their own; the module's load (`CCModule::Load`, 0x006C7B8A) and the areas' load
    /// (`LoadAreas` other than 0 and 1, 0x006C81B2) with the code they answered.
    Failed(i32),
}

/// What one update of a game load does once its phase's work has answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameLoadStep {
    /// The phase goes on to this one (`SetDword_0x64`, 0x00537F80 on the state's +0x64).
    Next(LoadPhase),
    /// The phase stays, and its work is asked again at the next update.
    Stay,
    /// The load fails with this code (`GameModeLoading::FailLoad` 0x006C5A60; [`fail_load`]).
    Fail(i32),
    /// The game load is over: the kind becomes [`LoadKind::AreaLoadSteps`] (slot +0x38, `SetLoadKind(6)` at 0x006C8328) and
    /// the game unpaused (`SetPaused(0)` at 0x006C8360), the phase left as it is.
    AreaLoadSteps,
}

/// `GameModeLoading::UpdateGameLoad` (0x006C76F0): one update of a game load (the kinds 2 and 8) runs the work of its phase
/// (the host's) and, from what the work answered, goes on to the next phase, stays, or fails. A failure without a code of its
/// own takes its phase's: a bad save [`FAIL_BAD_SAVE`] (`PUSH 0x21` at 0x006C792C), the player's [`FAIL_CHARACTER`]
/// (`PUSH 0x23` at 0x006C7F34), the area list's [`FAIL_LOAD_AREA`] (`PUSH 0x12` at 0x006C80C9); the module's load and the
/// areas' fail with their own (`PUSH EAX` at 0x006C81BA). Only the phases that may wait ([`LoadPhase::may_wait`]) stay; the
/// last ends the game load ([`GameLoadStep::AreaLoadSteps`]) instead of going on.
pub fn update_game_load(phase: LoadPhase, work: PhaseWork) -> GameLoadStep {
    use LoadPhase::*;
    match (phase, work) {
        (ParseSave, PhaseWork::Failed(_)) => GameLoadStep::Fail(FAIL_BAD_SAVE),
        (LoadPlayer, PhaseWork::Failed(_)) => GameLoadStep::Fail(FAIL_CHARACTER),
        (AreaList, PhaseWork::Failed(_)) => GameLoadStep::Fail(FAIL_LOAD_AREA),
        (LoadModule | LoadAreas, PhaseWork::Failed(code)) => GameLoadStep::Fail(code),
        (UpdateResourceTree | LoadAreas | OnGameLoaded, PhaseWork::Waiting) => GameLoadStep::Stay,
        (Finish, _) => GameLoadStep::AreaLoadSteps,
        _ => phase.next().map_or(GameLoadStep::AreaLoadSteps, GameLoadStep::Next),
    }
}

impl LoadingFlags {
    /// The game load's part in the interruptible byte (+0xC4, `UpdateGameLoad` 0x006C76F0): the new save's phase sets it for
    /// a new game whose arrival point no start cutscene or start area gave (+0xC5 clear, which the arrival point's phase sets
    /// at 0x006C7D32 and 0x006C7E76; the tests at 0x006C7F61 and 0x006C7F6A, the byte set at 0x006C7F70), and the area list's
    /// phase clears it (0x006C7F9F); every other phase, and a saved game's new save phase, leaves it.
    pub fn update_game_load(&mut self, phase: LoadPhase, saved_game: bool, start_arrival: bool) {
        match phase {
            LoadPhase::NewSave if !saved_game && !start_arrival => self.interruptible = true,
            LoadPhase::AreaList => self.interruptible = false,
            _ => {}
        }
    }
}

/// A load's failure (`GameModeLoading::FailLoad` 0x006C5A60): the module unloaded and the save deleted, the code kept as the
/// state, the kind cleared, and the pregame mode (8) entered, with a message box when a string applies.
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
    /// (the string at +0x28) and sending [`FAIL_POPUP_EVENT`] (the callback at +0xC8). None where no string applies (the
    /// `JZ` at 0x006C5B4F): the data's box is then null. Like the unreadable save's box it has no popups.gda row and no owner.
    pub fn popup(&self) -> Option<super::Popup> {
        (self.string != 0).then(|| super::Popup {
            message: self.string as i32,
            kind: 0,
            owner: crate::scripting::value::OBJECT_INVALID,
            input: false,
            default_input: 0,
            notice: Some(super::Notice {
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
    let mut string = LoadKind::from_i32(kind).map_or(0, LoadKind::failure_string);
    let reason = match code {
        FAIL_NO_IFO => Some("COULD NOT LOAD IFO"),
        FAIL_LOAD_AREA => Some("LOAD AREA FAILED"),
        FAIL_BAD_SAVE => {
            string = super::load_slot::LOAD_FAILED_TEXT as u32;
            Some("BAD SAVE GAME")
        }
        FAIL_VERSION => {
            string = 0x609F7;
            Some("VERSION MISMATCH")
        }
        FAIL_CHARACTER => {
            string = 0x609F7;
            Some("FAILED CHARACTER LOAD")
        }
        _ => None,
    };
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
    /// Kind 6, or a kind outside 2 to 8: the jump table's entry for 6 and the range test (JA at 0x006C6E09) both return false,
    /// so the mode is not entered.
    Refused,
}

impl LoadRequest {
    /// The request of the loading kind `kind` (the request's word +4); `save_kind` is its +0xD4, read only for a save.
    pub fn for_kind(kind: i32, save_kind: i32) -> Self {
        // The jump table 0x006C6EC0 (JMP at 0x006C6E0B) indexed by kind - 2: its entries for 2 and 8, 3, and 4, 5 and 7; the entry for
        // 6, and a kind outside 2 to 8 (JA at 0x006C6E09), return false.
        match kind {
            GAME_LOAD | NEW_GAME => Self::Game,
            SAVE => Self::Save { save_kind },
            AREA_LIST_SWAP | LIGHT_LOADING | AREA_TRANSITION => Self::Area,
            _ => Self::Refused,
        }
    }
}

/// The kinds of `AcceptData`'s jump table (0x006C6EC0, indexed by kind - 2), as [`LoadKind`] numbers them.
const GAME_LOAD: i32 = LoadKind::GameLoad as i32;
const NEW_GAME: i32 = LoadKind::NewGame as i32;
const SAVE: i32 = LoadKind::Save as i32;
const AREA_LIST_SWAP: i32 = LoadKind::AreaListSwap as i32;
const LIGHT_LOADING: i32 = LoadKind::LightLoading as i32;
const AREA_TRANSITION: i32 = LoadKind::AreaTransition as i32;

/// Whether the loading mode takes a request. A save is refused while other requests wait on the controller's stack (unless
/// it is the post-campaign save, kind 3: the CMP/JNZ at 0x006C6DEC) and while the mode standing now does not allow saving
/// (the mode's +0x69, set only by explore's constructor: `screens::mode_saving`; 0x006C6DFE); a kind 6 or out of range is
/// refused (0x006C6E09); everything else is taken. `current_mode` is the controller's current mode (+0x8C), not the base slot's.
pub fn accepts_load_request(request: LoadRequest, current_mode: GameMode, requests_waiting: bool) -> bool {
    match request {
        LoadRequest::Save { save_kind } => {
            if requests_waiting && save_kind != 3 {
                return false;
            }
            current_mode == GameMode::Explore
        }
        LoadRequest::Game | LoadRequest::Area => true,
        LoadRequest::Refused => false,
    }
}

/// `GameModeLoading::Worker` (0x006C6520), state 10: whether a save of the proxy's kind `save_kind` has its picture
/// (`SaveLoadProxy::ScreenshotPath` 0x006CB7A0 and the graphics' slot 0x8C, 0x006C6B14 to 0x006C6BE8). The post-campaign save
/// ([`crate::game_modes::screens::SAVE_KIND_POST_CAMPAIGN`]) has none (`CMP EDI, 0x3` / `JZ` at 0x006C6B0B): its slot folder, emptied in
/// state 9 (`ECFileAccess::DeleteTree` 0x006C6A61), keeps no picture.
pub fn game_mode_loading_worker_takes_picture(save_kind: i32) -> bool {
    save_kind != crate::game_modes::screens::SAVE_KIND_POST_CAMPAIGN
}

/// The kind `UpdateAreaTransition` (0x006C7380) sets where `ReadArrivalPoint` (0x006C7080) set none (`PUSH 0x1` at 0x006C73AE,
/// slot +0x38 at 0x006C73B2): a kind no `Update` case takes, which [`LoadKind::ends_load`].
pub const LOAD_KIND_NO_ARRIVAL: i32 = 1;

/// Character creation's mode (`GameModeCharGen`): the level-up screen is the same mode with its data's flag (+0).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CharGenMode {
    /// The level-up screen, not creation (+0).
    pub level_up: bool,
    /// Whether the game was paused as the mode was entered (+1): its leave unpauses only if it was not.
    pub was_paused: bool,
    /// The mode's finished byte (+2, GameModeCharGen +0x86): `IsFinished` (0x00719250) answers it, `IsInterruptible` (0x00719260) its
    /// negation. The constructor (0x00719222) and the enter (0x0071956A) clear it; `SetFinished` (0x00719290, [`Self::finish`])
    /// sets it, reached from the full screen's finish (`FinishFullScreenGUIForMode` 0x0060B200's JMP at 0x0060B241).
    pub finished: bool,
}

/// What the character-generation mode's enter asks of the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CharGenEnter {
    /// The one full-screen screen shown: 1 (creation's) or 0x2E (the level-up's).
    pub screen: i32,
    /// The input group's name the enter activates.
    pub input_group: &'static str,
    /// The animation manager unpaused (`AnimationManager` slot 0x14, `SetPaused(0)` 0x00810300; 0x0071966D): creation's alone, the
    /// level-up's screen (0x2E, 0x00719657) jumps past it. Paragon's pause is Bevy's virtual time (ledger: `replaced`), so the
    /// host that runs creation over a paused game keeps its animations running on this.
    pub unpause_animations: bool,
}

impl CharGenMode {
    /// The enter (0x00719540): the finished byte cleared before anything else (0x0071956A), the input group activated, whether
    /// the game was paused remembered (0x00719602) before its own `SetPaused(1)` (0x00719610), the selected character the
    /// controlled one (0x00719641), the one full-screen screen shown (`ShowOnlyFullScreen` 0x00611740, 0x00719652 or 0x0071965B),
    /// for creation the animation manager unpaused (0x0071966D), the camera's collision off (0x00719675). The host makes the
    /// effects ([`CharGenEnter`]) with `paused` the game's pause as the enter finds it.
    pub fn enter(&mut self, paused: bool) -> CharGenEnter {
        self.was_paused = paused;
        self.finished = false;
        CharGenEnter {
            screen: if self.level_up { 0x2E } else { 1 },
            input_group: if self.level_up {
                "GameModeCharGen_LevelUp"
            } else {
                "GameModeCharGen"
            },
            unpause_animations: !self.level_up,
        }
    }

    /// `IsInterruptible` (0x00719260, slot 12): `CMP byte [ECX+0x86], AL` / `SETZ AL` at 0x00719262, true until the mode is finished.
    pub fn is_interruptible(&self) -> bool {
        !self.finished
    }

    /// `SetFinished` (0x00719290: `MOV byte ptr [ECX + 0x86], 1` / `RET`): the mode is over, `IsFinished` answers true and
    /// `IsInterruptible` false.
    pub fn finish(&mut self) {
        self.finished = true;
    }

    /// The leave (0x00719690): the screen 1 hidden and `GameMode::Leave`; the game unpaused when it is paused now and was not
    /// as the mode was entered. Answers whether to unpause. The level-up's input group is not taken here (the leave names
    /// `GameModeCharGen` only).
    pub fn leave(&self, paused_now: bool) -> bool {
        paused_now && !self.was_paused
    }
}

/// `GameModeCharGen::Enter` (0x00719540) as the world and the GUI tree take it, after the controller's switch has cleared
/// the finished byte: the mode's [`CharGenMode::enter`] with `paused` the game's pause as the enter finds it, then its own
/// `SetPaused(1, 0)` (0x00719610), which stops the world clocks and with them the animation manager (`SetWorldClocksStopped`
/// 0x005D5540); the screens' creature the controlled one (`SetSelectedChar` 0x0060C830 at 0x00719641); for creation the
/// animation manager unpaused (slot 0x14, 0x0071966D). The game's pause itself, the screen's show, the input group and the
/// camera are the host's, from the answer.
///
/// Not made: the JZ at 0x00719623 past the creature and the screen where the GUI system (the app's +0x158) is null, which
/// lives as long as the app and which `StartCharGen` (0x0066B0E0), the mode's one way in, has itself just asked for scene
/// 0x2E (0x0066B32B); the -1 at 0x00719634 for a null app, which 0x0071961B has just read through; and `GetParty`
/// (0x00719625), whose answer `GetControlledCreatureId` writes over at 0x00719639 before anything reads it.
pub fn game_mode_char_gen_enter(
    world: &mut crate::world::World,
    tree: &mut super::tree::Tree,
    paused: bool,
) -> CharGenEnter {
    let enter = world.interface.chargen.enter(paused);
    world.set_world_clocks_stopped(true);
    if enter.unpause_animations {
        world.interface.animation_pause.set_paused(false);
    }
    tree.set_selected_char(Some(crate::game::party::controlled(world)));
    enter
}

/// The party picker's opening and closing (`GameModePartyPicker::Update` 0x0076C720), per frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PartyPickerPhase {
    /// The mode is opening (+0xA0): the entries are not yet built.
    pub opening: bool,
    /// The mode is closing (+0xA1).
    pub closing: bool,
    /// The mode is finished (+0x98, `IsFinished` 0x0076AAB0): the controller leaves it.
    pub finished: bool,
    /// The seconds waited for the cover scene (+0xD4).
    pub waited: f32,
}

/// What the picker's update asks of the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickerStep {
    /// Waiting for the cover.
    Wait,
    /// Opened: the module gets PARTYPICKER_INIT (104), the entries are built, sorted, placed and posed, the stage camera set,
    /// scene 0x1B shown and 0x22 hidden.
    Open,
    /// Closed: scene 0x1B hidden; the mode is finished.
    Close,
    /// Open: the entry under the cursor, the entries, the camera, the area, are updated.
    Run,
}

/// The seconds the picker waits for the cover scene (0x00B1D0E4).
pub const PICKER_COVER_WAIT: f32 = 2.0;

impl PartyPickerPhase {
    /// A picker just entered: opening.
    pub fn entered() -> Self {
        Self {
            opening: true,
            ..Self::default()
        }
    }

    /// Whether the update runs the open picker (`GameModePartyPicker::Update` 0x0076C720: neither +0xA0, 0x0076C771, nor +0xA1,
    /// 0x0076C8AE): only then is the entry under the cursor picked and its name and description written, the entries
    /// updated (`PartyPickerEntry::Update` 0x00765880: the clones' look-at and effects), the camera's blends run (slot +0x58)
    /// and the stage's area updated (`CCArea::Update` 0x0068AF30: the clones' animation). While the mode opens or closes the
    /// update only waits: the stage stands as the last run left it, the entry under the cursor (+0x9C) and its texts too.
    pub fn runs(&self) -> bool {
        !self.opening && !self.closing
    }

    /// One frame: `cover_ready` is whether scene 0x22 is absent, or has bit 0 of its flags (+0xA0), or +0xC0 set. The wait
    /// ends then, or after [`PICKER_COVER_WAIT`] seconds.
    ///
    /// Left: the first two tests (0x0076C79B, 0x0076C7A4 and their twins 0x0076C8D4, 0x0076C8DD). Scene 0x22 is there in
    /// both waits (the enter 0x0076CF40 and the exit 0x00765960 show it before either flag is set), and its +0xA0 is the `b`
    /// its constructor is given, 4 for load_fade (paragon-gui's `scene_b`), bit 0 clear: the host hands the cover's byte
    /// (+0xC0, `Tree::fade_complete`) alone.
    pub fn update(&mut self, dt: f32, cover_ready: bool) -> PickerStep {
        if self.opening || self.closing {
            self.waited += dt;
            if !(cover_ready || self.waited >= PICKER_COVER_WAIT) {
                return PickerStep::Wait;
            }
            if self.opening {
                self.opening = false;
                return PickerStep::Open;
            }
            self.closing = false;
            self.finished = true;
            return PickerStep::Close;
        }
        PickerStep::Run
    }

    /// The tint of the entry under the cursor (`RedrawMouseOverTint` 0x007658E0): the party picker's own for an entry in state 3
    /// or 5 (not available), else the common mouse-over tint.
    pub fn mouse_over_is_unavailable(state: i32) -> bool {
        matches!(state, 3 | 5)
    }

    /// The description of the entry under the cursor (`GameModePartyPicker::Update` 0x0076C720, 0x0076C9E1 to 0x0076CADB):
    /// string 0x4F7B7's text (`label`, "Level"), a space (0x00AF0CA4), the creature's level (`CCCreature::GetLevel`
    /// 0x00630460, `ECString::FromLong`), a space and its class's name (`CCCreatureStats` +0x7C).
    pub fn mouse_over_description(label: &str, level: i32, class: &str) -> String {
        format!("{label} {level} {class}")
    }
}

/// The picker's sound-set cooldown between a select's and a deselect's play (`s_selectSoundCooldownSeconds`, 0x00C0D718, a float).
pub const PICKER_SELECT_SOUND_COOLDOWN: f32 = 0.1;

/// Whether a select or deselect plays its sound set now: more than the cooldown since the last (`last` and `now` in the clock's
/// seconds).
pub fn picker_sound_due(last: f64, now: f64) -> bool {
    now - last > f64::from(PICKER_SELECT_SOUND_COOLDOWN)
}

/// The credits file's name (`GameModePregame::MakeCreditsFileName` 0x0064CD70): the name lowercased (`String::ToLowerAscii`
/// 0x0064CE01, A to Z only) with its spaces removed (`ReplaceAll` 0x0064CE49), then `_`, the client options' language
/// (+0x118; empty where there are no options) and `.cre`.
pub fn credits_file_name(name: &str, language: &str) -> String {
    let name: String = name.to_ascii_lowercase().chars().filter(|&c| c != ' ').collect();
    format!("{name}_{language}.cre")
}

/// The carriage return a credits newline starts with, compared at 0x0071F8D0 (`CMP word ptr [ESI + ECX*0x2], 0xd`).
pub const CREDITS_NEWLINE_CR: u16 = 0xD;

/// The line feed a credits newline ends with, compared at 0x0071F8D7 (`CMP word ptr [ESI + ECX*0x2 + 0x2], 0xa`).
pub const CREDITS_NEWLINE_LF: u16 = 0xA;

/// The credits text's CR LF pairs (`GUI::GUICredits::CountNewlines` 0x0071F8B0, `GUICredits.CreditsNewlines`): each
/// position below the last (0x0071F8CA, 0x0071F8E5) whose unit is a CR (0x0071F8D0) and whose next is an LF
/// (0x0071F8D7), stepping one unit at a time (0x0071F8E2).
///
/// Left: the exe picks the text's inline or heap buffer by its capacity (0x0071F8B4), `std::wstring`'s storage, where
/// this takes a slice; and for an empty text its `length - 1` wraps (0x0071F8CA, only a zero result skips the loop at
/// 0x0071F8CD), so it scans memory past the text, which no slice can give: an empty text counts 0 here.
pub fn count_newlines(units: &[u16]) -> usize {
    // Each unit beside the one after it: the units below the last.
    let next = units.split_first().map(|(_, rest)| rest).unwrap_or_default();
    units
        .iter()
        .zip(next)
        .filter(|&(&unit, &after)| unit == CREDITS_NEWLINE_CR && after == CREDITS_NEWLINE_LF)
        .count()
}

/// The credits' first entry, the base game's (`RefreshCreditEntries` 0x0064D7A0 pushes `MakeCreditsFileName(L"dao")`, the
/// literal `dao` at 0x00AEB428, pushed at 0x0064D868).
pub const BASE_CREDITS_ENTRY: &str = "dao";

/// The credits file `CClientExoApp::ReturnToStartMenu` (0x005DD310) gives the credits scene with bShowCredits: the base
/// game's (`MakeCreditsFileName(L"dao")`, the literal at 0x00AEB428, CALL at 0x005DD426), replaced by the module's own
/// (`module`, its name: `CCModule::ForScript_GetName` 0x0051B370 at 0x005DD452, `MakeCreditsFileName` at 0x005DD465) where
/// there is a module (`GetModule` 0x005D4FC0, `JZ` at 0x005DD449) and the resource manager has that file
/// (`ECResMan::ResMan::HasResource` 0x004C5E40 at 0x005DD48A, `JZ` at 0x005DD491; the copy at 0x005DD49C).
pub fn return_to_start_menu_credits_name(
    module: Option<&str>,
    language: &str,
    has_resource: impl Fn(&str) -> bool,
) -> String {
    module
        .map(|name| credits_file_name(name, language))
        .filter(|file| has_resource(file))
        .unwrap_or_else(|| credits_file_name(BASE_CREDITS_ENTRY, language))
}

/// One entry of the credits' list (`GameModePregame` +0x9C, the display names, and +0xB8, the file names, grown together).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreditEntry {
    /// The name the start menu shows (the talk-table string 0x63788 for the base game, 0x0064D81F; an add-in's
    /// `AddInRecord::GetLocalizedText` 0x005EDEE0 at 0x0064D9D1).
    pub title: String,
    /// The credits file (`MakeCreditsFileName`, 0x0064CD70), which the scene finds by name when it shows (`GUICredits::OnShow`
    /// 0x0071FBC0 looks the +0xF8 name up as a resource).
    pub file_name: String,
}

/// `HandleMessage_RefreshCreditEntriesMessage` (0x0064D7A0): the list is cleared, the base game's entry pushed (`base_title`,
/// the string 0x63788; the file of `dao`), then every add-in of the add-in manager's list in its order (`(name, title)`,
/// the record's +0x1C and its localized text) that has a credits resource is pushed after it: its name lowercased
/// (0x004C3970, A to Z only) makes the file name (0x0064D978), and `has_resource` is the resource manager's `HasResource`
/// (0x004C5E40, 0x0064D99E). No test of the add-in being enabled or loaded is made: the loop reads every record
/// (count at 0x0064D8EF to 0x0064D90E).
pub fn handle_message_refresh_credit_entries_message(
    base_title: &str,
    add_ins: &[(&str, &str)],
    language: &str,
    has_resource: impl Fn(&str) -> bool,
) -> Vec<CreditEntry> {
    let mut entries = vec![CreditEntry {
        title: base_title.to_string(),
        file_name: credits_file_name(BASE_CREDITS_ENTRY, language),
    }];
    for (name, title) in add_ins {
        let file_name = credits_file_name(name, language);
        if has_resource(&file_name) {
            entries.push(CreditEntry {
                title: (*title).to_string(),
                file_name,
            });
        }
    }
    entries
}

/// `HandleMessage_ShowCreditsMessage` (0x0064D050): the entry `n` of the entries' list names the credits (its file name) and `+0x95` is set to
/// `n != 0` (the entry's name copied into the scene at +0xF8 at 0x0064D0A2, the flag set at 0x0064D0C5);
/// `n` at or past the list's size (compared unsigned, `JAE` at 0x0064D09F, so a negative `n` too) does nothing.
/// Returns the entry's file name and the music object's chargen flag, none where the message does nothing.
pub fn handle_message_show_credits_message(entries: &[CreditEntry], n: i32) -> Option<(&str, bool)> {
    let entry = entries.get(usize::try_from(n).ok()?)?;
    Some((&entry.file_name, n != 0))
}

/// The fly camera's near and far clip planes on entering (`GameModeFlyCam::Enter` 0x0076D4A0) and on leaving (0x0076D560): the
/// camera is set near 0.01 and far 4000, then near 0.25 and far 4000.
pub const fn fly_cam_clip(entering: bool) -> (f32, f32) {
    if entering { (0.01, 4000.0) } else { (0.25, 4000.0) }
}

/// The clip planes the scene camera is given by the switch from `previous` to `mode`: the fly camera's on entering it
/// (`GameModeFlyCam::Enter` 0x0076D4A0) and, on leaving it, 0.25 and 4000 (`GameModeFlyCam::Leave` 0x0076D560: the CALL through the
/// camera's vtable slot 0x18 at 0x0076D5F6), which is not the area camera's own near of 0.15; none for any other switch.
pub fn fly_cam_clip_change(previous: Option<GameMode>, mode: GameMode) -> Option<(f32, f32)> {
    match (previous == Some(GameMode::FlyCam), mode == GameMode::FlyCam) {
        (false, true) => Some(fly_cam_clip(true)),
        (true, false) => Some(fly_cam_clip(false)),
        _ => None,
    }
}

/// The distance in the plane from a position to the camera rig's focus point (`GameModes::DistanceToFocus2D` 0x007C4A10): 0
/// where there is no controller or rig. `focus` is the rig's focus (its vtable +0x30), none for no rig.
pub fn distance_to_focus_2d(position: Vec3, focus: Option<Vec3>) -> f32 {
    focus.map_or(0.0, |f| crate::game::combat::perception::distance_2d(position, f)) // CALL 0x0067A000 at 0x007C4A4C
}

/// The screen a `GameModeGUI::SetScreen` (0x007183C0) shows: it keeps the screen asked for whatever the mode, and shows it only
/// while the mode is the GUI mode (3).
pub fn gui_screen_to_show(current: GameMode, screen: i32) -> Option<i32> {
    (current == GameMode::Gui).then_some(screen)
}

/// Whether leaving the mode asks the explore camera to reset (`GameModeController::RequestCameraReset` 0x006949C0, called by the
/// movie mode's leave 0x006DBE20, the cutscene mode's leave and the area load's steps 0x006C8EF0). The area load is no mode's
/// leave: its reset is the loading mode's fade (`BeginFade` 0x006C60F0, [`LoadKind::begins_fade`]), which
/// [`crate::world::World::begin_area_load_steps`] answers for.
pub fn leave_resets_camera(mode: GameMode) -> bool {
    matches!(mode, GameMode::Movie | GameMode::Cutscene)
}

/// Whether entering the mode turns the camera's collision off with its clear flag (`CameraRig::SetCollisionMode(0, true)`
/// 0x006C2890, which clears the pull-in, `ClearPullIn` 0x006C2350): the loading mode's enter (0x006C5950, the CALL at
/// 0x006C596D), character creation's (0x00719540, at 0x00719675) and the dialogue mode's (`GameModeDialog::Enter` 0x0068FE40,
/// at 0x0068FEDB, after the start line is played and whether or not it was).
pub fn enter_clears_pull_in(mode: GameMode) -> bool {
    matches!(mode, GameMode::Loading | GameMode::CharGen | GameMode::Dialog)
}

/// The load kind whose enter of the loading mode re-targets the camera (the mode's +0 compared with 3 at `GameModeLoading::Enter`
/// 0x006C5991).
const LOADING_KIND_RETARGETING: i32 = 3;

/// Whether entering the loading mode re-targets the explore camera at the controlled creature (`SetTarget` 0x007EE840, the reset
/// flag +0x25, `CameraRig::Update` 0x006C4C60; `GameModeLoading::Enter` 0x006C5950, the `SetTarget` call 0x006C59BB): the load kind is 3 and the
/// mode left (`CClientExoApp`'s controller +0x88, 0x006C59A7 to 0x006C59B5) is the dialogue (4) or the cutscene (5).
pub fn loading_enter_retargets_camera(left: GameMode, kind: i32) -> bool {
    kind == LOADING_KIND_RETARGETING && left.is_dialog_or_cutscene()
}

/// The screen's colour fade (`FadeEffects`, the 0x20-byte struct at `CClientExoApp`+0x154: its `da_colorfade` effect +0x14 and
/// its value +0x1C) and the explore mode's fade-out of it (`GameModeExplore::Update` 0x00712F90, the block at 0x0071318F to
/// 0x00713238). The mode waits 2 s from the first frame it sees the value above 0 (its timer +0xC0, flag +0xC4, the value then
/// +0xC8), then takes the value down by half of it a second from what it was, to 0, where the flag is cleared.
///
/// The explore mode's update runs for combat too (`GameModeCombat::Update` 0x0076E6C0 is its). Nothing raises the value: only the
/// constructors (`ScreenFade::ScreenFade` 0x0064C3F0, `CreateEffects` 0x0064C630) and `SetColorFade`, whose one caller is this fade-out
/// that needs it above 0, write +0x1C, so in the shipped game the value stays 0 and the effect is never drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ColorFade {
    /// The fade's value (+0x1C): above 0 the effect is in the screen's effect list.
    pub value: f32,
    timer: f32,
    fading: bool,
    start: f32,
}

/// How long the explore mode leaves the fade as it is before it lets it go (0x0071320A, the constant 2.0).
const COLOR_FADE_HOLD: f32 = 2.0;
/// How much of the value goes each second after that (0.5).
const COLOR_FADE_RATE: f32 = 0.5;

impl ColorFade {
    /// `FadeEffects::SetColorFade` (0x0064C5A0): the value kept; the effect joins the screen's list when it leaves 0 and leaves it
    /// at 0 (the host reads [`Self::shown`]).
    pub fn set_color_fade(&mut self, value: f32) {
        self.value = value;
    }

    /// Whether the colour fade effect is in the screen's list (a value other than 0).
    pub fn shown(&self) -> bool {
        self.value != 0.0
    }

    /// One frame of the explore mode's update: the value, once held 2 s, goes down by 0.5 a second of what it was at the start.
    pub fn explore_update(&mut self, dt: f32) {
        if self.value <= 0.0 {
            return;
        }
        if !self.fading {
            self.timer = 0.0;
            self.fading = true;
            self.start = self.value;
        }
        self.timer += dt;
        if self.timer > COLOR_FADE_HOLD {
            let mut value = self.start - (self.timer - COLOR_FADE_HOLD) * COLOR_FADE_RATE;
            if value < 0.0 {
                value = 0.0;
                self.fading = false;
            }
            self.set_color_fade(value);
        }
    }
}

/// The proxy's wait after the key frame, in seconds (0x006CB330).
pub const KEY_FRAME_WAIT: f32 = 0.5;

/// The proxy's count (+0x16C): zeroed by the key frame (0x006CB370), the frame's seconds added (0x006CB330); past
/// [`KEY_FRAME_WAIT`] it goes to 0 and the save goes on.
pub fn counted(count: &mut f32, key_frame: bool, dt: f32) -> bool {
    if key_frame {
        *count = 0.0;
    }
    *count += dt;
    if *count > KEY_FRAME_WAIT {
        *count = 0.0;
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    /// `ReturnToStartMenu` (0x005DD310) with no module (`GetModule` null, `JZ` at 0x005DD449): the base game's credits,
    /// `MakeCreditsFileName(L"dao")` (0x005DD426), with no resource asked for.
    #[test]
    fn return_to_start_menu_0x005dd310_without_a_module_names_dao() {
        let name = return_to_start_menu_credits_name(None, "en-us", |_| panic!("no resource is asked for"));
        assert_eq!(name, credits_file_name(BASE_CREDITS_ENTRY, "en-us"));
        assert_eq!(name, "dao_en-us.cre");
    }

    /// `ReturnToStartMenu` (0x005DD310): the module's own file, its name lowercased and closed up (0x005DD465), replaces
    /// `dao`'s where the resource manager has it (`HasResource` at 0x005DD48A, the copy at 0x005DD49C).
    #[test]
    fn return_to_start_menu_0x005dd310_names_the_modules_credits_where_they_are_a_resource() {
        let name = return_to_start_menu_credits_name(Some("My Campaign"), "de-de", |f| f == "mycampaign_de-de.cre");
        assert_eq!(name, "mycampaign_de-de.cre");
    }

    /// `ReturnToStartMenu` (0x005DD310): a module whose credits file is not a resource (`JZ` at 0x005DD491 taken) keeps
    /// `dao`'s; only the module's file is asked for, not `dao`'s.
    #[test]
    fn return_to_start_menu_0x005dd310_keeps_dao_where_the_modules_credits_are_no_resource() {
        let asked = std::cell::RefCell::new(Vec::new());
        let name = return_to_start_menu_credits_name(Some("Single Player"), "en-us", |f| {
            asked.borrow_mut().push(f.to_owned());
            false
        });
        assert_eq!(name, credits_file_name(BASE_CREDITS_ENTRY, "en-us"));
        assert_eq!(asked.into_inner(), ["singleplayer_en-us.cre"]);
    }

    /// `GameModeFlyCam::Leave` (0x0076D560): the camera's slot 0x18 (0x0076D5F6) is given near 0.25 (0x00AFF3E8) and far
    /// 4000 (0x00ADEEAC) on leaving the fly camera for any mode; not the area camera's own near.
    #[test]
    fn game_mode_fly_cam_leave_0x0076d560_sets_near_and_far() {
        for next in [
            GameMode::Explore,
            GameMode::Combat,
            GameMode::Gui,
            GameMode::Dialog,
            GameMode::Loading,
        ] {
            assert_eq!(
                fly_cam_clip_change(Some(GameMode::FlyCam), next),
                Some((0.25, 4000.0)),
                "{next:?}"
            );
        }
        assert_ne!(fly_cam_clip(false).0, crate::camera::AREA_NEAR);
    }

    /// Only the fly camera's Leave (and its Enter) sets the planes: a stay in it or a switch between other modes sets none.
    #[test]
    fn game_mode_fly_cam_leave_0x0076d560_only_leaving_the_fly_cam_sets_planes() {
        assert_eq!(fly_cam_clip_change(Some(GameMode::FlyCam), GameMode::FlyCam), None);
        assert_eq!(fly_cam_clip_change(Some(GameMode::Explore), GameMode::Gui), None);
        assert_eq!(fly_cam_clip_change(Some(GameMode::Dialog), GameMode::Explore), None);
        assert_eq!(fly_cam_clip_change(None, GameMode::Explore), None);
    }

    /// 0x0071F8D0, 0x0071F8D7, 0x0071F8DF: each CR followed by an LF counts one.
    #[test]
    fn count_newlines_counts_each_cr_lf_pair() {
        let cr = CREDITS_NEWLINE_CR;
        let lf = CREDITS_NEWLINE_LF;
        let a = u16::from(b'a');
        assert_eq!(count_newlines(&[a, cr, lf, a, a, cr, lf, a]), 2);
        assert_eq!(count_newlines(&utf16("Producer\r\nDesigner\r\nWriter")), 2);
    }

    /// 0x0071F8D5, 0x0071F8DD: a lone CR, a lone LF and LF CR count nothing.
    #[test]
    fn count_newlines_counts_only_cr_then_lf() {
        assert_eq!(count_newlines(&utf16("a\rb\nc\n\rd")), 0);
    }

    /// 0x0071F8CA, 0x0071F8E5: the last unit is never a pair's start, so a trailing CR counts nothing.
    #[test]
    fn count_newlines_ignores_a_trailing_cr() {
        assert_eq!(count_newlines(&utf16("a\r\nb\r")), 1);
    }

    /// 0x0071F8CA SUB EDX,1 then 0x0071F8CD JZ: a text of one unit counts 0.
    #[test]
    fn count_newlines_of_one_unit_is_zero() {
        assert_eq!(count_newlines(&[CREDITS_NEWLINE_CR]), 0);
        assert_eq!(count_newlines(&[CREDITS_NEWLINE_LF]), 0);
    }

    /// 0x0071F8E2: the scan steps one unit at a time, so adjacent pairs each count, and a pair ending the text counts.
    #[test]
    fn count_newlines_counts_adjacent_pairs() {
        assert_eq!(count_newlines(&utf16("\r\n\r\n")), 2);
        assert_eq!(count_newlines(&utf16("\r\r\n\n")), 1);
    }

    /// 0x0071F8C6: the count starts at 0 and only a pair raises it.
    #[test]
    fn count_newlines_without_a_pair_is_zero() {
        assert_eq!(count_newlines(&utf16("Dragon Age")), 0);
    }

    /// `CameraRig::SetCollisionMode(0, true)` (0x006C2890) is called by the loading mode's enter (0x006C596D), character
    /// creation's (0x00719675) and dialogue mode's (`GameModeDialog::Enter` 0x0068FE40, at 0x0068FEDB, on both paths of
    /// `PlayStartLine`'s answer): each clears the pull-in.
    #[test]
    fn game_mode_dialog_enter_clears_the_cameras_pull_in() {
        assert!(enter_clears_pull_in(GameMode::Dialog));
        assert!(enter_clears_pull_in(GameMode::Loading));
        assert!(enter_clears_pull_in(GameMode::CharGen));
    }

    /// `CameraRig::SetCollisionMode(0, true)` at 0x00719675 is reached by creation and the level-up alike (both screens'
    /// paths join at 0x0071966F): character creation's enter clears the pull-in whatever its kind.
    #[test]
    fn game_mode_char_gen_enter_0x00719540_clears_the_cameras_pull_in() {
        assert!(enter_clears_pull_in(GameMode::CharGen));
    }

    /// Explore's enter (0x0070E820) calls no `SetCollisionMode`: the pull-in is left as it is.
    #[test]
    fn explore_enter_leaves_the_pull_in() {
        assert!(!enter_clears_pull_in(GameMode::Explore));
    }

    /// `GameModeLoading::Enter` (0x006C5950, 0x006C59BB): only a load of kind 3 entered from the dialogue or the cutscene re-targets
    /// the camera.
    #[test]
    fn game_mode_loading_enter_retargets_the_camera_for_kind_three_from_dialogue_or_cutscene() {
        for left in [GameMode::Dialog, GameMode::Cutscene] {
            assert!(loading_enter_retargets_camera(left, LOADING_KIND_RETARGETING));
            assert!(!loading_enter_retargets_camera(left, LOADING_KIND_RETARGETING + 1));
        }
        assert!(!loading_enter_retargets_camera(
            GameMode::Explore,
            LOADING_KIND_RETARGETING
        ));
    }

    /// `GameModeLoading::Enter` (0x006C5950): the kind test (+0x84 against 3, 0x006C5991) and the left mode's test (5 or 4,
    /// 0x006C59AD and 0x006C59B2) must both hold; every other kind and every other left mode leaves the camera's target.
    #[test]
    fn game_mode_loading_enter_0x006c5950_leaves_the_target_for_any_other_kind_or_mode() {
        for left in [
            GameMode::Invalid,
            GameMode::Explore,
            GameMode::Combat,
            GameMode::Gui,
            GameMode::Dead,
            GameMode::Pregame,
            GameMode::Loading,
            GameMode::Movie,
            GameMode::CharGen,
            GameMode::PartyPicker,
            GameMode::FlyCam,
            GameMode::Fixed,
        ] {
            assert!(
                !loading_enter_retargets_camera(left, LOADING_KIND_RETARGETING),
                "{left:?}"
            );
        }
        for kind in [0, 2, 4, 5, 6, 7, 8] {
            for left in [GameMode::Dialog, GameMode::Cutscene] {
                assert!(!loading_enter_retargets_camera(left, kind), "kind {kind} from {left:?}");
            }
        }
    }

    fn update_routine(kind: i32) -> Option<LoadRoutine> {
        LoadKind::from_i32(kind).map(LoadKind::routine)
    }

    #[test]
    fn update_0x006c9680_a_game_load_and_a_new_game_run_update_game_load() {
        assert_eq!(update_routine(LoadKind::GameLoad as i32), Some(LoadRoutine::GameLoad));
        assert_eq!(update_routine(LoadKind::NewGame as i32), Some(LoadRoutine::GameLoad));
        assert_eq!(update_routine(2), Some(LoadRoutine::GameLoad));
        assert_eq!(update_routine(8), Some(LoadRoutine::GameLoad));
    }

    #[test]
    fn update_0x006c9680_a_save_runs_the_worker() {
        assert_eq!(update_routine(3), Some(LoadRoutine::Worker));
    }

    #[test]
    fn update_0x006c9680_kind_4_runs_the_area_list_swap() {
        assert_eq!(update_routine(4), Some(LoadRoutine::AreaListSwap));
    }

    #[test]
    fn update_0x006c9680_kind_5_runs_the_light_loading() {
        assert_eq!(update_routine(5), Some(LoadRoutine::LightLoading));
    }

    #[test]
    fn update_0x006c9680_kind_6_runs_the_area_load_steps() {
        assert_eq!(update_routine(6), Some(LoadRoutine::AreaLoadSteps));
    }

    #[test]
    fn update_0x006c9680_kind_7_runs_the_area_transition() {
        assert_eq!(update_routine(7), Some(LoadRoutine::AreaTransition));
    }

    #[test]
    fn update_0x006c9680_a_kind_outside_2_to_8_runs_no_routine() {
        for kind in [i32::MIN, -1, 0, 1, LOAD_KIND_NO_ARRIVAL, 9, 10, 0xFFFF, i32::MAX] {
            assert_eq!(update_routine(kind), None, "kind {kind}");
        }
    }

    #[test]
    fn update_0x006c9680_the_game_mode_tail_runs_for_every_kind() {
        // `GameMode::Update` (0x00694640) runs after every case and after none: the loading mode's tail updates the LOD
        // only by its gate (0x006C58E0) and never the module (its slot +0x50, `Stub::ReturnFalse`).
        for gate in [false, true] {
            assert_eq!(GameMode::Loading.should_update_lod(false, gate), gate);
            assert_eq!(GameMode::Loading.should_update_lod(true, gate), gate);
        }
        assert!(!GameMode::Loading.updates_module());
    }

    #[test]
    fn a_game_load_has_23_phases_in_order_ending_at_the_finish() {
        let mut phase = LoadPhase::from_u8(1);
        let mut n = 0;
        let mut last = None;
        while let Some(p) = phase {
            n += 1;
            assert_eq!(p as u8, n);
            last = Some(p);
            phase = p.next();
        }
        assert_eq!(n, 0x17);
        assert_eq!(last, Some(LoadPhase::Finish));
        assert_eq!(LoadPhase::from_u8(0), None);
        assert_eq!(LoadPhase::from_u8(0x18), None);
        assert!(LoadPhase::LoadAreas.may_wait() && !LoadPhase::Begin.may_wait());
        assert!(LoadPhase::LoadParty.saved_game_only() && !LoadPhase::LoadModule.saved_game_only());
    }

    /// Every phase but the last, its work done, goes on to the one after it (SetDword_0x64, e.g. 0x006C7897, 0x006C82CF).
    #[test]
    fn update_game_load_goes_on_phase_by_phase_when_the_work_is_done() {
        for n in 1..0x17u8 {
            let phase = LoadPhase::from_u8(n).unwrap();
            assert_eq!(
                update_game_load(phase, PhaseWork::Done),
                GameLoadStep::Next(LoadPhase::from_u8(n + 1).unwrap()),
                "{phase:?}"
            );
        }
    }

    /// 0x006C792C: an unparsed save fails with 0x21, BAD SAVE GAME, whatever its work's code.
    #[test]
    fn update_game_load_a_save_that_does_not_parse_fails_with_bad_save() {
        assert_eq!(
            update_game_load(LoadPhase::ParseSave, PhaseWork::Failed(0)),
            GameLoadStep::Fail(FAIL_BAD_SAVE)
        );
        assert_eq!(fail_load(2, FAIL_BAD_SAVE).reason, Some("BAD SAVE GAME"));
    }

    /// 0x006C7B8A, 0x006C81BA: the module's load fails the game load with the code `CCModule::Load` answered.
    #[test]
    fn update_game_load_the_modules_load_fails_with_its_own_code() {
        assert_eq!(
            update_game_load(LoadPhase::LoadModule, PhaseWork::Failed(FAIL_NO_IFO)),
            GameLoadStep::Fail(FAIL_NO_IFO)
        );
        assert_eq!(
            update_game_load(LoadPhase::LoadModule, PhaseWork::Failed(FAIL_VERSION)),
            GameLoadStep::Fail(FAIL_VERSION)
        );
    }

    /// 0x006C7F34: the player's load failing is 0x23, FAILED CHARACTER LOAD.
    #[test]
    fn update_game_load_the_players_load_fails_with_failed_character() {
        assert_eq!(
            update_game_load(LoadPhase::LoadPlayer, PhaseWork::Failed(0)),
            GameLoadStep::Fail(FAIL_CHARACTER)
        );
    }

    /// 0x006C80C9: the area list's failure (no row, or `ReadAreas` false) is 0x12, LOAD AREA FAILED.
    #[test]
    fn update_game_load_the_area_list_fails_with_load_area() {
        assert_eq!(
            update_game_load(LoadPhase::AreaList, PhaseWork::Failed(0)),
            GameLoadStep::Fail(FAIL_LOAD_AREA)
        );
    }

    /// 0x006C8147: the resource tree's update stays until it answers true, then goes on to 0x10.
    #[test]
    fn update_game_load_the_resource_tree_phase_stays_until_its_update_is_done() {
        assert_eq!(
            update_game_load(LoadPhase::UpdateResourceTree, PhaseWork::Waiting),
            GameLoadStep::Stay
        );
        assert_eq!(
            update_game_load(LoadPhase::UpdateResourceTree, PhaseWork::Done),
            GameLoadStep::Next(LoadPhase::LoadParty)
        );
    }

    /// 0x006C81B4, 0x006C819B, 0x006C81BA: `LoadAreas` 0 stays, 1 goes on to 0x12, another code fails with it.
    #[test]
    fn update_game_load_the_areas_phase_stays_goes_on_or_fails_with_the_code() {
        assert_eq!(
            update_game_load(LoadPhase::LoadAreas, PhaseWork::Waiting),
            GameLoadStep::Stay
        );
        assert_eq!(
            update_game_load(LoadPhase::LoadAreas, PhaseWork::Done),
            GameLoadStep::Next(LoadPhase::LoadAi)
        );
        assert_eq!(
            update_game_load(LoadPhase::LoadAreas, PhaseWork::Failed(FAIL_LOAD_AREA)),
            GameLoadStep::Fail(FAIL_LOAD_AREA)
        );
    }

    /// 0x006C823F: while an object loads the phase stays; then it goes on to 0x15.
    #[test]
    fn update_game_load_the_game_loaded_phase_waits_for_the_objects() {
        assert_eq!(
            update_game_load(LoadPhase::OnGameLoaded, PhaseWork::Waiting),
            GameLoadStep::Stay
        );
        assert_eq!(
            update_game_load(LoadPhase::OnGameLoaded, PhaseWork::Done),
            GameLoadStep::Next(LoadPhase::PlaceParty)
        );
    }

    /// Only the three waiting phases stay: a phase that does not wait goes on whatever its work answered.
    #[test]
    fn update_game_load_no_other_phase_stays() {
        for n in 1..=0x17u8 {
            let phase = LoadPhase::from_u8(n).unwrap();
            let stays = update_game_load(phase, PhaseWork::Waiting) == GameLoadStep::Stay;
            assert_eq!(stays, phase.may_wait(), "{phase:?}");
        }
    }

    /// 0x006C8328, 0x006C8360: the last phase sets the kind to the area load steps (6) and goes on to no phase.
    #[test]
    fn update_game_load_the_last_phase_hands_over_to_the_area_load_steps() {
        assert_eq!(
            update_game_load(LoadPhase::Finish, PhaseWork::Done),
            GameLoadStep::AreaLoadSteps
        );
        assert_eq!(LoadPhase::Finish.next(), None);
        assert!(LoadKind::AreaLoadSteps.begins_fade());
    }

    /// 0x006C7F61, 0x006C7F6A, 0x006C7F70: the new save's phase makes a new game with no start arrival interruptible; a saved
    /// game's, or one with a start cutscene or area, leaves the byte.
    #[test]
    fn update_game_load_the_new_save_phase_makes_a_plain_new_game_interruptible() {
        let mut flags = LoadingFlags::default();
        flags.update_game_load(LoadPhase::NewSave, false, false);
        assert!(flags.interruptible);
        for (saved, start) in [(true, false), (false, true), (true, true)] {
            let mut flags = LoadingFlags::default();
            flags.update_game_load(LoadPhase::NewSave, saved, start);
            assert!(!flags.interruptible, "saved {saved} start {start}");
        }
        let mut already = LoadingFlags {
            interruptible: true,
            ..LoadingFlags::default()
        };
        already.update_game_load(LoadPhase::NewSave, true, false);
        assert!(already.interruptible, "the byte is left, not cleared");
    }

    /// 0x006C7F9F: the area list's phase clears the interruptible byte; other phases leave it.
    #[test]
    fn update_game_load_the_area_list_phase_clears_interruptible() {
        let mut flags = LoadingFlags {
            interruptible: true,
            ..LoadingFlags::default()
        };
        flags.update_game_load(LoadPhase::LoadPlayer, false, false);
        assert!(flags.interruptible);
        flags.update_game_load(LoadPhase::AreaList, false, false);
        assert!(!flags.interruptible);
    }

    /// 0x006C816F, 0x006C81CB: only the party's and the AI master's loads skip a new game; the parse (0x006C7940, 0x006C7A03)
    /// and the player's load (0x006C7F2B) run for both.
    #[test]
    fn update_game_load_only_the_party_and_ai_loads_are_saved_game_only() {
        for n in 1..=0x17u8 {
            let phase = LoadPhase::from_u8(n).unwrap();
            assert_eq!(
                phase.saved_game_only(),
                matches!(phase, LoadPhase::LoadParty | LoadPhase::LoadAi),
                "{phase:?}"
            );
        }
    }

    #[test]
    fn a_failed_load_names_its_message_by_code_then_kind() {
        // A bad save: its own string whatever the kind.
        assert_eq!(
            fail_load(2, FAIL_BAD_SAVE),
            LoadFailure {
                reason: Some("BAD SAVE GAME"),
                string: 0x5B697
            }
        );
        assert_eq!(fail_load(8, FAIL_VERSION).string, 0x609F7);
        assert_eq!(fail_load(7, FAIL_CHARACTER).string, 0x609F7);
        // The area's codes keep the kind's: a game load's or an area change's.
        assert_eq!(fail_load(2, FAIL_LOAD_AREA).string, 0x609F6);
        assert_eq!(fail_load(7, FAIL_LOAD_AREA).string, 0x609F8);
        assert_eq!(fail_load(7, FAIL_NO_IFO).reason, Some("COULD NOT LOAD IFO"));
        // A save, or no kind, and a code with no reason: no message box.
        assert_eq!(
            fail_load(3, 99),
            LoadFailure {
                reason: None,
                string: 0
            }
        );
        assert_eq!(fail_load(0, FAIL_LOAD_AREA).string, 0);
    }

    /// Every mode the controller can stand in.
    const ALL_MODES: [GameMode; 14] = [
        GameMode::Invalid,
        GameMode::Explore,
        GameMode::Combat,
        GameMode::Dead,
        GameMode::Gui,
        GameMode::Dialog,
        GameMode::Cutscene,
        GameMode::FlyCam,
        GameMode::Fixed,
        GameMode::Pregame,
        GameMode::Loading,
        GameMode::Movie,
        GameMode::CharGen,
        GameMode::PartyPicker,
    ];

    fn save(save_kind: i32) -> LoadRequest {
        LoadRequest::for_kind(LoadKind::Save as i32, save_kind)
    }

    /// `AcceptData` (0x006C6D90): kinds 2 and 8 go to the case at 0x006C6E12 and return true, with no test of the mode or
    /// the stack.
    #[test]
    fn accept_data_always_takes_a_game_load_or_a_new_game() {
        for kind in [LoadKind::GameLoad, LoadKind::NewGame] {
            let request = LoadRequest::for_kind(kind as i32, 0);
            for mode in ALL_MODES {
                for waiting in [false, true] {
                    assert!(
                        accepts_load_request(request, mode, waiting),
                        "{kind:?} {mode:?} {waiting}"
                    );
                }
            }
        }
    }

    /// `AcceptData` (0x006C6D90): kinds 4, 5 and 7 go to the case at 0x006C6E42 and return true, with no test of the mode
    /// or the stack.
    #[test]
    fn accept_data_always_takes_an_area_change() {
        for kind in [LoadKind::AreaListSwap, LoadKind::LightLoading, LoadKind::AreaTransition] {
            let request = LoadRequest::for_kind(kind as i32, 0);
            for mode in ALL_MODES {
                for waiting in [false, true] {
                    assert!(
                        accepts_load_request(request, mode, waiting),
                        "{kind:?} {mode:?} {waiting}"
                    );
                }
            }
        }
    }

    /// `AcceptData` (0x006C6D90): with nothing waiting, a save is taken where the current mode's +0x69 is set (explore
    /// alone) and refused in every other mode (0x006C6DFE).
    #[test]
    fn accept_data_takes_a_save_in_explore_alone_with_an_empty_stack() {
        for mode in ALL_MODES {
            for save_kind in [
                crate::game_modes::screens::SAVE_KIND_MANUAL,
                SAVE_KIND_AUTO,
                crate::game_modes::screens::SAVE_KIND_QUICK,
                crate::game_modes::screens::SAVE_KIND_POST_CAMPAIGN,
            ] {
                assert_eq!(
                    accepts_load_request(save(save_kind), mode, false),
                    mode == GameMode::Explore,
                    "{mode:?} save kind {save_kind}"
                );
            }
        }
    }

    /// `AcceptData` (0x006C6D90): requests on the controller's stack (+0xA0 to +0xA4 not empty) refuse a save that is not
    /// the post-campaign one (CMP/JNZ at 0x006C6DEC), even in explore.
    #[test]
    fn accept_data_refuses_a_save_while_requests_wait() {
        for save_kind in [
            crate::game_modes::screens::SAVE_KIND_MANUAL,
            SAVE_KIND_AUTO,
            crate::game_modes::screens::SAVE_KIND_QUICK,
        ] {
            assert!(
                !accepts_load_request(save(save_kind), GameMode::Explore, true),
                "save kind {save_kind}"
            );
            assert!(
                accepts_load_request(save(save_kind), GameMode::Explore, false),
                "save kind {save_kind}"
            );
        }
    }

    /// `AcceptData` (0x006C6D90): the post-campaign save passes the stack's test (0x006C6DEC falls to 0x006C6DEE) but
    /// still meets the mode's (0x006C6DFE).
    #[test]
    fn accept_data_takes_the_post_campaign_save_over_waiting_requests_but_not_in_a_mode_without_saving() {
        let post = save(crate::game_modes::screens::SAVE_KIND_POST_CAMPAIGN);
        assert!(accepts_load_request(post, GameMode::Explore, true));
        for mode in [GameMode::Dead, GameMode::Combat, GameMode::Gui, GameMode::Movie] {
            assert!(!accepts_load_request(post, mode, true), "{mode:?}");
        }
    }

    /// `AcceptData` (0x006C6D90) reads the controller's current mode (+0x8C at 0x006C6DEE), so a save asked from a GUI
    /// standing over explore is refused, and one asked in explore taken.
    #[test]
    fn accept_data_judges_a_save_by_the_current_mode_not_the_base() {
        let mut world = crate::world::World::default();
        world.switch_mode(GameMode::Explore, true);
        world.switch_mode(GameMode::Gui, true);
        assert_eq!(world.interface.game_mode, GameMode::Gui);
        assert_eq!(world.interface.base_mode, GameMode::Explore);
        let current = world.interface.game_mode;
        assert!(!accepts_load_request(
            save(crate::game_modes::screens::SAVE_KIND_MANUAL),
            current,
            false
        ));
        assert!(accepts_load_request(
            save(crate::game_modes::screens::SAVE_KIND_MANUAL),
            world.interface.base_mode,
            false
        ));
    }

    /// `AcceptData` (0x006C6D90): a taken request calls slot 0x38, `SetLoadKind` (0x006C63F0), with its kind: the loading
    /// mode's kind is the request's.
    #[test]
    fn accept_data_sets_the_load_kind_to_the_taken_requests() {
        for kind in [
            LoadKind::GameLoad,
            LoadKind::Save,
            LoadKind::AreaListSwap,
            LoadKind::LightLoading,
            LoadKind::AreaTransition,
            LoadKind::NewGame,
        ] {
            let mut world = crate::world::World::default();
            world.switch_mode(GameMode::Explore, true);
            let request = LoadRequest::for_kind(kind as i32, crate::game_modes::screens::SAVE_KIND_MANUAL);
            assert!(
                accepts_load_request(request, world.interface.game_mode, false),
                "{kind:?}"
            );
            world.begin_loading(kind as i32);
            assert_eq!(world.interface.game_mode, GameMode::Loading);
            assert_eq!(world.interface.loading_kind, kind as i32, "{kind:?}");
        }
    }

    /// Fixture: a kind no `LoadKind` has, below the table.
    const KIND_NEGATIVE: i32 = -1;
    /// Fixture: no kind.
    const KIND_NONE: i32 = 0;
    /// Fixture: the kind `UpdateAreaTransition` sets when the arrival point is read, which no request carries.
    const KIND_ARRIVED: i32 = 1;
    /// Fixture: a kind past the table's last (8).
    const KIND_PAST_TABLE: i32 = 9;
    /// Fixture: a save's kind that is not the post-campaign one.
    const SAVE_KIND_AUTO: i32 = 1;

    #[test]
    fn use_world_map_as_screen_is_called_for_the_area_kinds_alone() {
        for kind in [LoadKind::AreaListSwap, LoadKind::LightLoading, LoadKind::AreaTransition] {
            assert!(LoadKind::uses_world_map_as_screen(kind as i32), "{kind:?}");
        }
        for kind in [
            LoadKind::GameLoad,
            LoadKind::Save,
            LoadKind::AreaLoadSteps,
            LoadKind::NewGame,
        ] {
            assert!(!LoadKind::uses_world_map_as_screen(kind as i32), "{kind:?}");
        }
        for kind in [KIND_NEGATIVE, KIND_NONE, KIND_ARRIVED, KIND_PAST_TABLE] {
            assert!(!LoadKind::uses_world_map_as_screen(kind), "kind {kind}");
        }
    }

    /// `SetLoadKind` (0x006C63F0): the area load steps' kind (6) alone runs `BeginFade` (0x006C64C4); every other case begins
    /// the load's state or clears it, and the jump table's default (0x006C64F5) does nothing.
    #[test]
    fn begin_fade_is_the_area_load_steps_kind_alone() {
        assert!(LoadKind::AreaLoadSteps.begins_fade());
        for kind in [
            LoadKind::GameLoad,
            LoadKind::Save,
            LoadKind::AreaListSwap,
            LoadKind::LightLoading,
            LoadKind::AreaTransition,
            LoadKind::NewGame,
        ] {
            assert!(!kind.begins_fade(), "{kind:?}");
        }
    }

    #[test]
    fn accept_data_refuses_kind_six_and_kinds_out_of_range() {
        for kind in [
            LoadKind::AreaLoadSteps as i32,
            KIND_NONE,
            KIND_ARRIVED,
            KIND_PAST_TABLE,
            KIND_NEGATIVE,
        ] {
            let request = LoadRequest::for_kind(kind, 0);
            assert_eq!(request, LoadRequest::Refused);
            assert!(!accepts_load_request(request, GameMode::Explore, false));
        }
        for kind in [LoadKind::GameLoad, LoadKind::NewGame] {
            assert_eq!(LoadRequest::for_kind(kind as i32, 0), LoadRequest::Game);
        }
        assert_eq!(
            LoadRequest::for_kind(LoadKind::Save as i32, SAVE_KIND_AUTO),
            LoadRequest::Save {
                save_kind: SAVE_KIND_AUTO
            }
        );
        for kind in [LoadKind::AreaListSwap, LoadKind::LightLoading, LoadKind::AreaTransition] {
            assert_eq!(LoadRequest::for_kind(kind as i32, 0), LoadRequest::Area);
        }
    }

    /// A world whose controlled creature is its hero, and a tree whose screens' creature is another.
    fn char_gen_world(level_up: bool) -> (crate::world::World, super::super::tree::Tree, u32) {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        w.party_state.selection = vec![hero];
        w.interface.chargen.level_up = level_up;
        let tree = super::super::tree::Tree {
            selected_char: Some(hero + 1000),
            ..Default::default()
        };
        (w, tree, hero)
    }

    /// 0x0071956A: `MOV [EDI+0x86], BL` clears the finished byte, a mode finished before included: interruptible again.
    #[test]
    fn game_mode_char_gen_enter_0x00719540_clears_the_finished_byte() {
        for level_up in [false, true] {
            let mut mode = CharGenMode {
                level_up,
                ..Default::default()
            };
            mode.finish();
            assert!(!mode.is_interruptible());
            mode.enter(false);
            assert!(!mode.finished);
            assert!(mode.is_interruptible());
        }
    }

    /// 0x00719575: the level-up byte (+0x84) clear activates `GameModeCharGen` (0x00B12FF0), set `GameModeCharGen_LevelUp`
    /// (0x00B12F94).
    #[test]
    fn game_mode_char_gen_enter_0x00719540_activates_the_input_group_by_the_level_up_byte() {
        assert_eq!(CharGenMode::default().enter(false).input_group, "GameModeCharGen");
        let mut level_up = CharGenMode {
            level_up: true,
            ..Default::default()
        };
        assert_eq!(level_up.enter(false).input_group, "GameModeCharGen_LevelUp");
        // The group the mode's switch puts in the mode's slot is the one of that name.
        for flag in [false, true] {
            let mut mode = CharGenMode {
                level_up: flag,
                ..Default::default()
            };
            let group = crate::input::contexts::mode_group(GameMode::CharGen, flag).unwrap();
            assert_eq!(group.name(), mode.enter(false).input_group);
        }
    }

    /// 0x00719602 keeps the pause the enter finds (+0x85) before its own `SetPaused(1)`; the leave (0x00719690) unpauses only
    /// where the game was not paused then and is paused now.
    #[test]
    fn game_mode_char_gen_enter_0x00719540_remembers_the_pause_it_found() {
        for level_up in [false, true] {
            for was_paused in [false, true] {
                let mut mode = CharGenMode {
                    level_up,
                    ..Default::default()
                };
                mode.enter(was_paused);
                assert_eq!(mode.was_paused, was_paused);
                assert_eq!(mode.leave(true), !was_paused);
                assert!(!mode.leave(false));
            }
        }
    }

    /// `SetPaused(1, 0)` at 0x00719610 for both kinds: the world clocks stop, and with them the animation manager
    /// (`SetWorldClocksStopped` 0x005D5540), which the level-up leaves paused.
    #[test]
    fn game_mode_char_gen_enter_0x00719540_pauses_the_game() {
        let (mut w, mut tree, _) = char_gen_world(true);
        assert!(!w.interface.animation_pause.paused());
        game_mode_char_gen_enter(&mut w, &mut tree, false);
        assert!(w.interface.animation_pause.paused());
        // The clocks are stopped: stopping them again hands nothing on.
        w.interface.animation_pause.set_paused(false);
        w.set_world_clocks_stopped(true);
        assert!(!w.interface.animation_pause.paused());
    }

    /// 0x00719641: `SetSelectedChar(GetControlledCreatureId())`, whatever the screens' creature was.
    #[test]
    fn game_mode_char_gen_enter_0x00719540_selects_the_controlled_creature() {
        for level_up in [false, true] {
            let (mut w, mut tree, hero) = char_gen_world(level_up);
            game_mode_char_gen_enter(&mut w, &mut tree, false);
            assert_eq!(tree.selected_char, Some(hero));
        }
    }

    /// 0x00719650: the level-up shows scene 0x2E alone and jumps past the animation manager's unpause (0x00719657).
    #[test]
    fn game_mode_char_gen_enter_0x00719540_the_level_up_shows_its_screen_and_keeps_animations_paused() {
        let (mut w, mut tree, _) = char_gen_world(true);
        let enter = game_mode_char_gen_enter(&mut w, &mut tree, false);
        assert_eq!(enter.screen, 0x2E);
        assert!(!enter.unpause_animations);
        assert!(w.interface.animation_pause.paused());
    }

    /// 0x00719659: creation shows scene 1 alone, then unpauses the animation manager (slot 0x14 with 0, 0x0071966D): the
    /// figure moves while the game stays paused.
    #[test]
    fn game_mode_char_gen_enter_0x00719540_creation_shows_its_screen_and_unpauses_animations() {
        let (mut w, mut tree, _) = char_gen_world(false);
        let enter = game_mode_char_gen_enter(&mut w, &mut tree, false);
        assert_eq!(enter.screen, 1);
        assert!(enter.unpause_animations);
        assert!(!w.interface.animation_pause.paused());
    }

    /// Entered over a game already paused, `SetPaused(1, 0)` returns at its head (0x005D677A) with the clocks stopped and
    /// the manager paused from before; creation's unpause through slot 0x14 (0x0071966D) is made all the same, and the
    /// level-up's manager stays paused.
    #[test]
    fn game_mode_char_gen_enter_0x00719540_creation_unpauses_animations_over_a_pause_it_found() {
        for level_up in [false, true] {
            let (mut w, mut tree, _) = char_gen_world(level_up);
            w.set_world_clocks_stopped(true);
            assert!(w.interface.animation_pause.paused());
            game_mode_char_gen_enter(&mut w, &mut tree, true);
            assert_eq!(w.interface.animation_pause.paused(), level_up);
            assert!(w.interface.chargen.was_paused);
        }
    }

    /// `CharGen::ReleaseRims` (0x007B1880) is the tail of character creation's leave (0x00719746, then the JMP at 0x007BC81E):
    /// no argument, no result, only the resource manager's hold on the creation archives given back (0x007B18D5). So the
    /// leave answers by the pause rule alone (0x0071972E to 0x00719741) and the mode is as it was, for creation and the
    /// level-up alike.
    #[test]
    fn releasing_the_creation_rims_adds_nothing_to_the_leave() {
        for level_up in [false, true] {
            for was_paused in [false, true] {
                let mut mode = CharGenMode {
                    level_up,
                    ..Default::default()
                };
                mode.enter(was_paused);
                let entered = mode;
                for paused_now in [false, true] {
                    assert_eq!(mode.leave(paused_now), paused_now && !was_paused);
                    assert_eq!(mode, entered);
                }
            }
        }
    }

    /// `GameModePartyPicker::Enter` 0x0076CF40: +0x98 cleared (0x0076D022), +0xD4 zeroed (0x0076D15A), +0xA0 set (0x0076D160)
    /// and +0xA1 cleared (0x0076D167), whatever an earlier visit left: the new wait runs from 0.
    #[test]
    fn game_mode_party_picker_enter_0x0076cf40_resets_to_opening_with_the_wait_at_zero() {
        let entered = PartyPickerPhase::entered();
        assert!(entered.opening && !entered.closing && !entered.finished);
        assert_eq!(entered.waited, 0.0);
        let mut last = PartyPickerPhase {
            closing: true,
            waited: 1.5,
            ..PartyPickerPhase::default()
        };
        assert_eq!(last.update(1.0, false), PickerStep::Close);
        assert!(last.finished);
        let mut again = PartyPickerPhase::entered();
        assert_eq!(again, entered);
        assert_eq!(again.update(1.0, false), PickerStep::Wait);
        assert_eq!(again.waited, 1.0);
    }

    /// `GameModePartyPicker::Update` 0x0076C720, opening (+0xA0): dt added to +0xD4 (0x0076C795), Wait while the cover is not
    /// ready and the sum is below 2 s (0x00B1D0E4); the flag stays.
    #[test]
    fn update_0x0076c720_opening_waits_and_adds_dt() {
        let mut picker = PartyPickerPhase::entered();
        assert_eq!(picker.update(0.5, false), PickerStep::Wait);
        assert_eq!(picker.waited, 0.5);
        assert_eq!(picker.update(0.75, false), PickerStep::Wait);
        assert_eq!(picker.waited, 1.25);
        assert!(picker.opening && !picker.closing && !picker.finished);
    }

    /// The opening's wait over: Open, +0xA0 cleared (0x0076C8A2), +0x98 not set; the next update runs.
    #[test]
    fn update_0x0076c720_opening_ends_with_open_and_clears_the_flag() {
        let mut picker = PartyPickerPhase::entered();
        assert_eq!(picker.update(0.5, true), PickerStep::Open);
        assert!(!picker.opening && !picker.closing && !picker.finished);
        assert_eq!(picker.update(0.25, false), PickerStep::Run);

        let mut slow = PartyPickerPhase::entered();
        assert_eq!(slow.update(1.5, false), PickerStep::Wait);
        assert_eq!(slow.update(1.0, false), PickerStep::Open);
        assert!(!slow.opening && !slow.finished);
    }

    /// The time-out is `2.0 <= waited` (FCOMP 0x0076C7AF): exactly 2 s ends the wait, in opening and closing alike.
    #[test]
    fn update_0x0076c720_a_wait_of_exactly_two_seconds_ends() {
        let mut picker = PartyPickerPhase::entered();
        assert_eq!(picker.update(1.0, false), PickerStep::Wait);
        assert_eq!(picker.update(PICKER_COVER_WAIT - 1.0, false), PickerStep::Open);

        let mut closing = PartyPickerPhase {
            closing: true,
            ..PartyPickerPhase::default()
        };
        assert_eq!(closing.update(PICKER_COVER_WAIT, false), PickerStep::Close);
    }

    /// A ready cover ends the wait in that update whatever the seconds, dt still added first (0x0076C795 before 0x0076C79B).
    #[test]
    fn update_0x0076c720_a_ready_cover_ends_the_wait_at_once_after_the_add() {
        let mut picker = PartyPickerPhase::entered();
        assert_eq!(picker.update(0.0, true), PickerStep::Open);
        assert_eq!(picker.waited, 0.0);

        let mut closing = PartyPickerPhase {
            closing: true,
            waited: 0.5,
            ..PartyPickerPhase::default()
        };
        assert_eq!(closing.update(0.25, true), PickerStep::Close);
        assert_eq!(closing.waited, 0.75);
    }

    /// +0xA0 is tested first (0x0076C771): both flags set, the opening branch runs and +0xA1 is left set.
    #[test]
    fn update_0x0076c720_opening_comes_before_closing() {
        let mut picker = PartyPickerPhase {
            opening: true,
            closing: true,
            ..PartyPickerPhase::default()
        };
        assert_eq!(picker.update(0.5, true), PickerStep::Open);
        assert!(!picker.opening && picker.closing && !picker.finished);
        assert_eq!(picker.update(0.5, true), PickerStep::Close);
    }

    /// Closing (+0xA1) alone: dt added, Wait until the cover is ready or 2 s.
    #[test]
    fn update_0x0076c720_closing_waits_and_adds_dt() {
        let mut picker = PartyPickerPhase {
            closing: true,
            ..PartyPickerPhase::default()
        };
        assert_eq!(picker.update(1.0, false), PickerStep::Wait);
        assert_eq!(picker.update(0.5, false), PickerStep::Wait);
        assert_eq!(picker.waited, 1.5);
        assert!(picker.closing && !picker.finished);
    }

    /// The closing's wait over: Close, +0xA1 cleared (0x0076C912), +0x98 set (0x0076C919).
    #[test]
    fn update_0x0076c720_closing_ends_finished() {
        let mut picker = PartyPickerPhase {
            closing: true,
            ..PartyPickerPhase::default()
        };
        assert_eq!(picker.update(1.0, false), PickerStep::Wait);
        assert_eq!(picker.update(1.0, false), PickerStep::Close);
        assert!(picker.finished && !picker.closing && !picker.opening);
    }

    /// Neither flag: Run, the wait and the flags untouched.
    #[test]
    fn update_0x0076c720_neither_flag_runs_and_changes_nothing() {
        let mut picker = PartyPickerPhase {
            waited: 0.5,
            ..PartyPickerPhase::default()
        };
        let before = picker;
        assert_eq!(picker.update(0.25, true), PickerStep::Run);
        assert_eq!(picker.update(5.0, false), PickerStep::Run);
        assert_eq!(picker, before);
    }

    /// The run (the pick at 0x0076C927 to the area's update at 0x0076CC60) is reached with neither flag only: +0xA0 (0x0076C771)
    /// and +0xA1 (0x0076C8AE) each branch away from it. The function tests no other byte: +0x98 is only written (0x0076C919).
    #[test]
    fn update_0x0076c720_runs_the_picker_with_neither_flag_only() {
        assert!(PartyPickerPhase::default().runs());
        assert!(!PartyPickerPhase::entered().runs());
        let closing = PartyPickerPhase {
            closing: true,
            ..PartyPickerPhase::default()
        };
        assert!(!closing.runs());
        let both = PartyPickerPhase {
            opening: true,
            closing: true,
            ..PartyPickerPhase::default()
        };
        assert!(!both.runs());
        let finished = PartyPickerPhase {
            finished: true,
            waited: 1.0,
            ..PartyPickerPhase::default()
        };
        assert!(finished.runs());
        // The run begins the update after the opening's wait ends, and ends as the closing begins.
        let mut picker = PartyPickerPhase::entered();
        assert_eq!(picker.update(0.5, true), PickerStep::Open);
        assert!(picker.runs());
        picker.closing = true;
        assert!(!picker.runs());
        assert_eq!(picker.update(0.5, false), PickerStep::Wait);
        assert!(!picker.runs());
    }

    /// The event the opening sends the module is 0x68 (`MOV dword ptr [EAX + 0x20], 0x68` at 0x0076C807).
    #[test]
    fn update_0x0076c720_opening_sends_the_module_event_0x68() {
        assert_eq!(crate::game_modes::screens::PARTYPICKER_INIT, 0x68);
    }

    /// The mouse-over description (0x0076C9E1 to 0x0076CADB): the label, a space, the level, a space, the class's name.
    #[test]
    fn update_0x0076c720_description_is_label_level_class() {
        assert_eq!(
            PartyPickerPhase::mouse_over_description("Level", 7, "Warrior"),
            "Level 7 Warrior"
        );
        assert_eq!(PartyPickerPhase::mouse_over_description("L", 12, "Mage"), "L 12 Mage");
    }

    #[test]
    fn the_pickers_sound_has_a_cooldown_and_its_unavailable_tint_two_states() {
        assert!(!picker_sound_due(10.0, 10.05));
        assert!(picker_sound_due(10.0, 10.2));
        assert!(PartyPickerPhase::mouse_over_is_unavailable(3) && PartyPickerPhase::mouse_over_is_unavailable(5));
        assert!(!PartyPickerPhase::mouse_over_is_unavailable(1) && !PartyPickerPhase::mouse_over_is_unavailable(2));
    }

    /// `GameModes::DistanceToFocus2D` (0x007C4A10): with no rig (any of the three null tests, JZ 0x007C4A58) it answers the
    /// 0 it loaded first (FLDZ 0x007C4A19), however far the position is.
    #[test]
    fn distance_to_focus_2d_is_zero_with_no_rig() {
        assert_eq!(distance_to_focus_2d(Vec3::new(3e19, 0.0, 0.0), None), 0.0);
        assert_eq!(distance_to_focus_2d(Vec3::new(30.0, -40.0, 7.0), None), 0.0);
    }

    /// `GameModes::DistanceToFocus2D` (0x007C4A10) answers `Distance2D` (CALL 0x0067A000 at 0x007C4A4C) to the rig's focus
    /// (vtable slot +0x30, 0x007C4A45): x and y alone, the heights change nothing.
    #[test]
    fn distance_to_focus_2d_is_the_distance_in_the_plane_to_the_focus() {
        assert_eq!(
            distance_to_focus_2d(Vec3::new(1.0, 2.0, 50.0), Some(Vec3::new(-2.0, -2.0, -7.0))),
            5.0
        );
        assert_eq!(
            distance_to_focus_2d(Vec3::new(1.0, 2.0, 0.0), Some(Vec3::new(-2.0, -2.0, 0.0))),
            5.0
        );
        assert_eq!(
            distance_to_focus_2d(Vec3::new(2.0, 3.0, 0.0), Some(Vec3::new(2.0, 3.0, 100.0))),
            0.0
        );
    }

    /// `Distance2D` stores the sum of squares as a float before its root (0x0067A033), so a sum past a float's range comes
    /// back infinite from `GameModes::DistanceToFocus2D` (0x007C4A10, FSTP float 0x007C4A51), though each difference is finite.
    #[test]
    fn distance_to_focus_2d_is_infinite_past_a_floats_range() {
        assert_eq!(
            distance_to_focus_2d(Vec3::new(3e19, 0.0, 0.0), Some(Vec3::ZERO)),
            f32::INFINITY
        );
        assert_eq!(
            distance_to_focus_2d(Vec3::new(2f32.powi(63), 0.0, 0.0), Some(Vec3::ZERO)),
            2f32.powi(63)
        );
    }

    /// `GameModes::DistanceToFocus2D` (0x007C4A10): `Distance2D` squares each difference, so swapping the position and the
    /// focus gives the same distance.
    #[test]
    fn distance_to_focus_2d_is_the_same_either_way_round() {
        let (a, b) = (Vec3::new(4.0, -1.0, 3.0), Vec3::new(-2.0, 7.0, -9.0));
        assert_eq!(distance_to_focus_2d(a, Some(b)), 10.0);
        assert_eq!(distance_to_focus_2d(b, Some(a)), 10.0);
    }

    /// `GameModeLoading::IsFinished` 0x006C51E0: the state's active byte set (CMP 0x006C51E8, SETZ 0x006C51EB) answers false.
    #[test]
    fn is_finished_0x006c51e0_is_false_while_a_load_is_under_way() {
        let flags = LoadingFlags {
            active: true,
            ..LoadingFlags::default()
        };
        assert!(!flags.is_finished());
    }

    /// `IsFinished` 0x006C51E0: the active byte clear answers true, the default before any load included.
    #[test]
    fn is_finished_0x006c51e0_is_true_once_the_active_byte_is_clear() {
        assert!(LoadingFlags::default().is_finished());
        let mut flags = LoadingFlags {
            active: true,
            ..LoadingFlags::default()
        };
        flags.active = false;
        assert!(flags.is_finished());
    }

    /// `IsFinished` 0x006C51E0 reads only [EAX+4]: the interruptible byte (+0xC4) leaves its answer.
    #[test]
    fn is_finished_0x006c51e0_reads_only_the_active_byte() {
        for active in [false, true] {
            for interruptible in [false, true] {
                let flags = LoadingFlags { active, interruptible };
                assert_eq!(flags.is_finished(), !active);
            }
        }
    }

    /// `GameModeLoading::IsInterruptible` 0x006C58C0 (`MOV AL, [ECX+0x148]; RET`) answers the interruptible byte as it is,
    /// whatever the active byte holds.
    #[test]
    fn is_interruptible_0x006c58c0_answers_the_interruptible_byte() {
        for active in [false, true] {
            for interruptible in [false, true] {
                let flags = LoadingFlags { active, interruptible };
                assert_eq!(flags.is_interruptible(), interruptible);
            }
        }
    }

    /// `IsInterruptible` 0x006C58C0 stores nothing: asking leaves the flags as they were and answers the same again.
    #[test]
    fn is_interruptible_0x006c58c0_changes_nothing() {
        for interruptible in [false, true] {
            let flags = LoadingFlags {
                active: true,
                interruptible,
            };
            let before = flags;
            let first = flags.is_interruptible();
            assert_eq!(flags, before);
            assert_eq!(flags.is_interruptible(), first);
        }
    }

    #[test]
    fn the_loading_flags_and_the_focus_distance() {
        let mut flags = LoadingFlags::default();
        assert!(flags.is_finished());
        flags.active = true;
        assert!(!flags.is_finished());
        assert_eq!(
            distance_to_focus_2d(Vec3::new(3.0, 4.0, 9.0), Some(Vec3::new(0.0, 0.0, 0.0))),
            5.0
        );
        assert_eq!(distance_to_focus_2d(Vec3::new(3.0, 4.0, 9.0), None), 0.0);
        let mut creation = CharGenMode::default();
        assert!(creation.is_interruptible());
        creation.finished = true;
        assert!(!creation.is_interruptible());
        creation.enter(false);
        assert!(creation.is_interruptible());
    }

    /// A colour fade left up at the end of a cut holds for 2 s in explore, then lets go over the time its value takes at half a
    /// unit a second, and is out of the screen's list at the end (`GameModeExplore::Update` 0x00712F90).
    #[test]
    fn the_explore_mode_lets_a_colour_fade_go_after_two_seconds() {
        let mut fade = ColorFade::default();
        fade.explore_update(1.0);
        assert!(!fade.shown());
        fade.set_color_fade(0.9);
        for _ in 0..4 {
            fade.explore_update(0.5);
        }
        assert_eq!(fade.value, 0.9, "held for the first 2 s");
        fade.explore_update(0.5);
        assert!(fade.value < 0.9 && fade.shown());
        for _ in 0..8 {
            fade.explore_update(0.5);
        }
        assert!(!fade.shown(), "gone once its 2 s more have run");
        fade.set_color_fade(0.5);
        fade.explore_update(0.1);
        assert_eq!(fade.value, 0.5, "a new fade holds again from its start");
    }

    /// `ScreenFade::CreateEffects` 0x0064C630 stores 0 at +0x1C (0x0064C750): the fade starts at 0, not shown.
    #[test]
    fn create_effects_0x0064c630_leaves_the_colour_fade_at_0() {
        let fade = ColorFade::default();
        assert_eq!(fade.value, 0.0);
        assert!(!fade.shown());
    }

    /// 0x0064C60E, 0x0064C627: the value passed is stored at +0x1C on every path.
    #[test]
    fn set_color_fade_keeps_the_value() {
        let mut fade = ColorFade::default();
        fade.set_color_fade(0.75);
        assert_eq!(fade.value, 0.75);
        fade.set_color_fade(0.25);
        assert_eq!(fade.value, 0.25);
        fade.set_color_fade(0.0);
        assert_eq!(fade.value, 0.0);
    }

    /// 0x0064C5CA: a value other than 0 over a stored 0 adds the effect to the screen's list.
    #[test]
    fn set_color_fade_from_zero_adds_the_effect() {
        let mut fade = ColorFade::default();
        assert!(!fade.shown());
        fade.set_color_fade(0.5);
        assert!(fade.shown());
    }

    /// 0x0064C5AD/0x0064C5BB: the test is against 0, not above it, so a negative value adds the effect too.
    #[test]
    fn set_color_fade_of_a_negative_value_adds_the_effect() {
        let mut fade = ColorFade::default();
        fade.set_color_fade(-0.5);
        assert!(fade.shown());
    }

    /// 0x0064C5E4: 0 over a stored value other than 0 removes the effect from the list.
    #[test]
    fn set_color_fade_to_zero_removes_the_effect() {
        let mut fade = ColorFade::default();
        fade.set_color_fade(0.5);
        fade.set_color_fade(0.0);
        assert!(!fade.shown());
    }

    /// 0x0064C5C0: a value other than 0 over one other than 0 adds nothing again; the effect stays with the new value.
    #[test]
    fn set_color_fade_between_values_keeps_the_effect() {
        let mut fade = ColorFade::default();
        fade.set_color_fade(0.5);
        fade.set_color_fade(0.3);
        assert!(fade.shown());
        assert_eq!(fade.value, 0.3);
    }

    /// 0x0064C5D4: 0 over a stored 0 removes nothing; the effect stays out.
    #[test]
    fn set_color_fade_zero_over_zero_leaves_it_hidden() {
        let mut fade = ColorFade::default();
        fade.set_color_fade(0.0);
        assert!(!fade.shown());
        assert_eq!(fade.value, 0.0);
    }

    #[test]
    fn small_mode_rules() {
        assert_eq!(fly_cam_clip(true), (0.01, 4000.0));
        assert_eq!(fly_cam_clip(false), (0.25, 4000.0));
        // 0x0076D560: leaving the fly camera sets the planes; a switch between other modes, or a stay in it, sets none.
        assert_eq!(
            fly_cam_clip_change(Some(GameMode::Explore), GameMode::FlyCam),
            Some(fly_cam_clip(true))
        );
        assert_eq!(
            fly_cam_clip_change(Some(GameMode::FlyCam), GameMode::Explore),
            Some(fly_cam_clip(false))
        );
        assert_eq!(fly_cam_clip_change(Some(GameMode::FlyCam), GameMode::FlyCam), None);
        assert_eq!(fly_cam_clip_change(Some(GameMode::Explore), GameMode::Combat), None);
        assert_eq!(fly_cam_clip_change(None, GameMode::Explore), None);
        assert_eq!(gui_screen_to_show(GameMode::Gui, 5), Some(5));
        assert_eq!(gui_screen_to_show(GameMode::Explore, 5), None);
        assert!(leave_resets_camera(GameMode::Movie) && !leave_resets_camera(GameMode::Explore));
        assert!(leave_resets_camera(GameMode::Cutscene));
    }

    /// `GameModeController::RequestCameraReset` (0x006949C0) is called by `GameModeMovie::Leave` (0x006DBE20, at
    /// 0x006DBE46) and `GameModeCutscene::Leave` (0x00692450) with no condition; no other mode's leave calls it (its third
    /// caller, `GameModeLoading::AreaLoadSteps` 0x006C8EF0, is no leave).
    #[test]
    fn request_camera_reset_0x006949c0_is_asked_by_the_movie_and_cutscene_leaves_alone() {
        use GameMode::*;
        for mode in [
            Invalid,
            Explore,
            Combat,
            Dead,
            Gui,
            Dialog,
            Cutscene,
            FlyCam,
            Fixed,
            Pregame,
            Loading,
            Movie,
            CharGen,
            PartyPicker,
        ] {
            assert_eq!(leave_resets_camera(mode), matches!(mode, Movie | Cutscene), "{mode:?}");
        }
    }

    /// The save waits 0.5 s from the key frame, or from its start with none (0x006CB330, 0x006CB370).
    #[test]
    fn the_wait_counts_from_the_key_frame() {
        let mut count = 0.0;
        assert!(!counted(&mut count, false, 0.3));
        // The key frame at 0.3 s: the count starts again.
        assert!(!counted(&mut count, true, 0.1));
        assert!(!counted(&mut count, false, 0.4));
        assert!(counted(&mut count, false, 0.1));
        assert_eq!(count, 0.0);
        // No key frame: 0.5 s from the start, and exactly 0.5 s is not past it.
        let mut count = 0.0;
        assert!(!counted(&mut count, false, 0.25));
        assert!(!counted(&mut count, false, 0.25));
        assert!(counted(&mut count, false, 0.01));
    }

    /// `GameModeGUI::SetScreen` 0x007183C0: in the GUI mode (3, `CMP EAX,0x3` at 0x007183E4) the screen asked for is
    /// shown (`ShowOnlyFullScreen` 0x00611740), whichever it is.
    #[test]
    fn set_screen_0x007183c0_the_gui_mode_shows_the_screen() {
        for screen in [0, 8, 0x10, 0x1E] {
            assert_eq!(gui_screen_to_show(GameMode::Gui, screen), Some(screen));
        }
    }

    /// `GameModeGUI::SetScreen` 0x007183C0: in any other mode, no mode at all (-1) included, nothing is shown (`JNZ` at
    /// 0x007183E7); the screen is only stored.
    #[test]
    fn set_screen_0x007183c0_another_mode_shows_nothing() {
        use GameMode::*;
        for mode in [
            Invalid,
            Explore,
            Combat,
            Dead,
            Dialog,
            Cutscene,
            FlyCam,
            Fixed,
            Pregame,
            Loading,
            Movie,
            CharGen,
            PartyPicker,
        ] {
            assert_eq!(gui_screen_to_show(mode, 8), None, "{mode:?}");
        }
    }

    /// `ShowPendingDialogBox` 0x0060BA80 asks for the GUI mode and then sets PopupLayer (0x1E) as its screen while the mode
    /// is still the one it came from: stored, not shown by SetScreen; the mode's enter shows it.
    #[test]
    fn set_screen_0x007183c0_the_popup_switch_stores_without_showing() {
        let shown = crate::gui::panels::popup::show_pending_dialog_box(&mut vec![1], &mut false, GameMode::Explore)
            .expect("shown");
        assert!(shown.switch_to_gui);
        assert_eq!(gui_screen_to_show(GameMode::Explore, 0x1E), None);
    }

    /// `HandleMessage_SaveKeyFrameMessage` 0x006CB370: FLDZ / FSTP [ECX+0x16C], whatever the count held; the timer
    /// (0x006CB330) then adds the frame's seconds to 0.
    #[test]
    fn handle_message_save_key_frame_message_0x006cb370_zeroes_the_count() {
        let mut count = 0.375;
        assert!(!counted(&mut count, true, 0.125));
        assert_eq!(count, 0.125);
        // A count already past the wait does not let the save go on in the key frame's frame.
        let mut count = KEY_FRAME_WAIT;
        assert!(!counted(&mut count, true, 0.25));
        assert_eq!(count, 0.25);
    }

    /// After the key frame the save waits a whole [`KEY_FRAME_WAIT`] again, however long it had waited before.
    #[test]
    fn handle_message_save_key_frame_message_0x006cb370_the_wait_starts_again() {
        let mut count = 0.0;
        assert!(!counted(&mut count, false, 0.375));
        assert!(!counted(&mut count, true, 0.25));
        assert!(!counted(&mut count, false, 0.25));
        assert_eq!(count, KEY_FRAME_WAIT);
        assert!(counted(&mut count, false, 0.125));
        assert_eq!(count, 0.0);
    }

    #[test]
    fn key_frame_timer_0x006cb330_adds_the_frames_seconds_to_the_count() {
        let mut count = 0.125;
        assert!(!counted(&mut count, false, 0.25));
        assert_eq!(count, 0.375);
    }

    #[test]
    fn key_frame_timer_0x006cb330_past_the_wait_zeroes_the_count_and_answers_true() {
        let mut count = 0.25;
        assert!(counted(&mut count, false, 0.375));
        assert_eq!(count, 0.0);
        let mut count = KEY_FRAME_WAIT;
        assert!(counted(&mut count, false, 0.001));
        assert_eq!(count, 0.0);
    }

    #[test]
    fn key_frame_timer_0x006cb330_exactly_the_wait_is_not_past_it() {
        let mut count = 0.25;
        assert!(!counted(&mut count, false, 0.25));
        assert_eq!(count, KEY_FRAME_WAIT);
    }

    #[test]
    fn key_frame_timer_0x006cb330_below_the_wait_the_frames_add_up() {
        let mut count = 0.0;
        for n in 1..=4 {
            assert!(!counted(&mut count, false, 0.125), "frame {n}");
            assert_eq!(count, 0.125 * n as f32);
        }
        assert!(counted(&mut count, false, 0.125));
    }

    #[test]
    fn key_frame_timer_0x006cb330_the_overshoot_is_dropped() {
        let mut count = 0.0;
        assert!(counted(&mut count, false, 0.75));
        assert_eq!(count, 0.0);
        // The next wait is a whole 0.5 s again.
        assert!(!counted(&mut count, false, 0.25));
        assert!(!counted(&mut count, false, 0.25));
        assert!(counted(&mut count, false, 0.125));
    }

    /// `GameModeLoading::Worker` 0x006C6B0B: state 10 takes the picture for every kind of save but the post-campaign one
    /// (`CMP EDI, 0x3` / `JZ 0x006c6bed`, straight to state 11).
    #[test]
    fn game_mode_loading_worker_0x006c6b0b_a_post_campaign_save_takes_no_picture() {
        assert!(!game_mode_loading_worker_takes_picture(
            crate::game_modes::screens::SAVE_KIND_POST_CAMPAIGN
        ));
        for kind in [
            crate::game_modes::screens::SAVE_KIND_MANUAL,
            SAVE_KIND_AUTO,
            crate::game_modes::screens::SAVE_KIND_QUICK,
        ] {
            assert!(game_mode_loading_worker_takes_picture(kind), "kind {kind}");
        }
    }
}
