//! The engine's input registrations as data (#352), in the exe's order, transcribed from the GOG exe by two readers
//! independently (a stack emulator over the disassembly, with hand checks); their tables agree on every value.
//! Written by a script from that transcription: edit the transcription, not this file. DAOLib dev/INPUT.md reads
//! the machinery these fill.
//!
//! - [`NumberedInput`]: `Input::RegisterInputNames` (0x00895F10), the 76 numbered inputs.
//! - [`GROUP_RULES`]: `Input::RegisterInputMessages` (0x006DC900), each group's allowed and barred inputs and message
//!   texts and its flags, the array helpers 0x006DC880 (a text) and 0x006DC8C0 (an input) spread to each group named.
//! - [`Action`] and [`REGISTRATIONS`]: `Input::RegisterActions` (0x006E30D0).
//! - [`DEFAULT_KEYS`]: the defaults 0x006E9510, which `Input::ResetKeys` (0x006EA9F0) runs.
//!
//! A transcription kept whole: not every input, action or key has a reader in Paragon yet.

#![allow(dead_code)]

use super::word::InputWord;

/// A numbered input (`RegisterInputNames` 0x00895F10): what the bindings drive and the groups allow or bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum NumberedInput {
    AccelerateCharacterLateral = 0,
    AccelerateCharacterForward = 1,
    MoveCharacterForward = 2,
    MoveCharacterBackward = 3,
    MoveCharacterLeft = 4,
    MoveCharacterRight = 5,
    LookAndRunForward = 6,
    ControlCameraYaw = 7,
    ControlCameraZoom = 8,
    ControlCameraIncreasePitch = 9,
    ControlCameraDecreasePitch = 10,
    CameraControlModeYaw = 11,
    CameraControlModePitch = 12,
    CameraControlModeZoom = 13,
    CameraControlMode = 14,
    CameraControlModeSuppressZoom = 15,
    CameraPanMode = 16,
    CameraPanModeHorizontal = 17,
    CameraPanModeVertical = 18,
    ControlCameraUp = 19,
    ControlCameraDown = 20,
    ControlCameraLeft = 21,
    ControlCameraRight = 22,
    ControlCameraZoomIn = 23,
    ControlCameraZoomOut = 24,
    FreeLookMode = 25,
    MoveCameraLeft = 26,
    MoveCameraRight = 27,
    FlyCamYaw = 28,
    FlyCamPitch = 29,
    FlyCamMoveLeft = 30,
    FlyCamMoveRight = 31,
    FlyCamMoveForward = 32,
    FlyCamMoveBackward = 33,
    FlyCamMoveFast = 34,
    FlyCamMoveSlow = 35,
    FlyCamPanMode = 36,
    FlyCamDollyMode = 37,
    FlyCamLookMode = 38,
    FlyCamYawRatio = 39,
    FlyCamPitchRatio = 40,
    FlyCamPanRatio = 41,
    FlyCamElevateRatio = 42,
    CursorPosition = 43,
    ObjectGlowEnabled = 44,
    DisplayHealthBarFloaties = 45,
    SelectionModifier = 46,
    ForceSelfTarget = 47,
    DragSelect = 48,
    InclusiveDragSelect = 49,
    ShowSecondaryInteraction = 50,
    AnalogScrollValue = 51,
    ConversationRadialSelectX = 52,
    ConversationRadialSelectY = 53,
    GUILeftCursorButton = 54,
    GUIMiddleCursorButton = 55,
    GUIRightCursorButton = 56,
    DisableMovement = 57,
    RadialPartySelectMode = 58,
    RadialPartySelectX = 59,
    RadialPartySelectY = 60,
    RadialTargetMode = 61,
    RadialTargetingXAxis = 62,
    RadialTargetingYAxis = 63,
    SelectionFilterNeutral = 64,
    SelectionFilterPlayer = 65,
    SelectionFilterParty = 66,
    SelectionFilterHostile = 67,
    SelectionFilterObjects = 68,
    EnableAutoTarget = 69,
    LinearAnalogTargetMode = 70,
    LinearAnalogTargetX = 71,
    LinearAnalogTargetY = 72,
    PrePerformAction = 73,
    PrePerformAbility = 74,
    PreSelection = 75,
}

impl NumberedInput {
    /// Every numbered input, by id.
    pub const ALL: [Self; 76] = [
        Self::AccelerateCharacterLateral,
        Self::AccelerateCharacterForward,
        Self::MoveCharacterForward,
        Self::MoveCharacterBackward,
        Self::MoveCharacterLeft,
        Self::MoveCharacterRight,
        Self::LookAndRunForward,
        Self::ControlCameraYaw,
        Self::ControlCameraZoom,
        Self::ControlCameraIncreasePitch,
        Self::ControlCameraDecreasePitch,
        Self::CameraControlModeYaw,
        Self::CameraControlModePitch,
        Self::CameraControlModeZoom,
        Self::CameraControlMode,
        Self::CameraControlModeSuppressZoom,
        Self::CameraPanMode,
        Self::CameraPanModeHorizontal,
        Self::CameraPanModeVertical,
        Self::ControlCameraUp,
        Self::ControlCameraDown,
        Self::ControlCameraLeft,
        Self::ControlCameraRight,
        Self::ControlCameraZoomIn,
        Self::ControlCameraZoomOut,
        Self::FreeLookMode,
        Self::MoveCameraLeft,
        Self::MoveCameraRight,
        Self::FlyCamYaw,
        Self::FlyCamPitch,
        Self::FlyCamMoveLeft,
        Self::FlyCamMoveRight,
        Self::FlyCamMoveForward,
        Self::FlyCamMoveBackward,
        Self::FlyCamMoveFast,
        Self::FlyCamMoveSlow,
        Self::FlyCamPanMode,
        Self::FlyCamDollyMode,
        Self::FlyCamLookMode,
        Self::FlyCamYawRatio,
        Self::FlyCamPitchRatio,
        Self::FlyCamPanRatio,
        Self::FlyCamElevateRatio,
        Self::CursorPosition,
        Self::ObjectGlowEnabled,
        Self::DisplayHealthBarFloaties,
        Self::SelectionModifier,
        Self::ForceSelfTarget,
        Self::DragSelect,
        Self::InclusiveDragSelect,
        Self::ShowSecondaryInteraction,
        Self::AnalogScrollValue,
        Self::ConversationRadialSelectX,
        Self::ConversationRadialSelectY,
        Self::GUILeftCursorButton,
        Self::GUIMiddleCursorButton,
        Self::GUIRightCursorButton,
        Self::DisableMovement,
        Self::RadialPartySelectMode,
        Self::RadialPartySelectX,
        Self::RadialPartySelectY,
        Self::RadialTargetMode,
        Self::RadialTargetingXAxis,
        Self::RadialTargetingYAxis,
        Self::SelectionFilterNeutral,
        Self::SelectionFilterPlayer,
        Self::SelectionFilterParty,
        Self::SelectionFilterHostile,
        Self::SelectionFilterObjects,
        Self::EnableAutoTarget,
        Self::LinearAnalogTargetMode,
        Self::LinearAnalogTargetX,
        Self::LinearAnalogTargetY,
        Self::PrePerformAction,
        Self::PrePerformAbility,
        Self::PreSelection,
    ];

    /// Its name as the engine registers it.
    pub const fn name(self) -> &'static str {
        match self {
            Self::AccelerateCharacterLateral => "AccelerateCharacterLateral",
            Self::AccelerateCharacterForward => "AccelerateCharacterForward",
            Self::MoveCharacterForward => "MoveCharacterForward",
            Self::MoveCharacterBackward => "MoveCharacterBackward",
            Self::MoveCharacterLeft => "MoveCharacterLeft",
            Self::MoveCharacterRight => "MoveCharacterRight",
            Self::LookAndRunForward => "LookAndRunForward",
            Self::ControlCameraYaw => "ControlCameraYaw",
            Self::ControlCameraZoom => "ControlCameraZoom",
            Self::ControlCameraIncreasePitch => "ControlCameraIncreasePitch",
            Self::ControlCameraDecreasePitch => "ControlCameraDecreasePitch",
            Self::CameraControlModeYaw => "CameraControlMode_Yaw",
            Self::CameraControlModePitch => "CameraControlMode_Pitch",
            Self::CameraControlModeZoom => "CameraControlMode_Zoom",
            Self::CameraControlMode => "CameraControlMode",
            Self::CameraControlModeSuppressZoom => "CameraControlMode_SuppressZoom",
            Self::CameraPanMode => "CameraPanMode",
            Self::CameraPanModeHorizontal => "CameraPanMode_Horizontal",
            Self::CameraPanModeVertical => "CameraPanMode_Vertical",
            Self::ControlCameraUp => "ControlCameraUp",
            Self::ControlCameraDown => "ControlCameraDown",
            Self::ControlCameraLeft => "ControlCameraLeft",
            Self::ControlCameraRight => "ControlCameraRight",
            Self::ControlCameraZoomIn => "ControlCameraZoomIn",
            Self::ControlCameraZoomOut => "ControlCameraZoomOut",
            Self::FreeLookMode => "FreeLookMode",
            Self::MoveCameraLeft => "MoveCameraLeft",
            Self::MoveCameraRight => "MoveCameraRight",
            Self::FlyCamYaw => "FlyCam_Yaw",
            Self::FlyCamPitch => "FlyCam_Pitch",
            Self::FlyCamMoveLeft => "FlyCam_MoveLeft",
            Self::FlyCamMoveRight => "FlyCam_MoveRight",
            Self::FlyCamMoveForward => "FlyCam_MoveForward",
            Self::FlyCamMoveBackward => "FlyCam_MoveBackward",
            Self::FlyCamMoveFast => "FlyCam_MoveFast",
            Self::FlyCamMoveSlow => "FlyCam_MoveSlow",
            Self::FlyCamPanMode => "FlyCam_PanMode",
            Self::FlyCamDollyMode => "FlyCam_DollyMode",
            Self::FlyCamLookMode => "FlyCam_LookMode",
            Self::FlyCamYawRatio => "FlyCam_YawRatio",
            Self::FlyCamPitchRatio => "FlyCam_PitchRatio",
            Self::FlyCamPanRatio => "FlyCam_PanRatio",
            Self::FlyCamElevateRatio => "FlyCam_ElevateRatio",
            Self::CursorPosition => "CursorPosition",
            Self::ObjectGlowEnabled => "ObjectGlowEnabled",
            Self::DisplayHealthBarFloaties => "DisplayHealthBarFloaties",
            Self::SelectionModifier => "SelectionModifier",
            Self::ForceSelfTarget => "ForceSelfTarget",
            Self::DragSelect => "DragSelect",
            Self::InclusiveDragSelect => "InclusiveDragSelect",
            Self::ShowSecondaryInteraction => "ShowSecondaryInteraction",
            Self::AnalogScrollValue => "AnalogScrollValue",
            Self::ConversationRadialSelectX => "ConversationRadialSelectX",
            Self::ConversationRadialSelectY => "ConversationRadialSelectY",
            Self::GUILeftCursorButton => "GUILeftCursorButton",
            Self::GUIMiddleCursorButton => "GUIMiddleCursorButton",
            Self::GUIRightCursorButton => "GUIRightCursorButton",
            Self::DisableMovement => "DisableMovement",
            Self::RadialPartySelectMode => "RadialPartySelectMode",
            Self::RadialPartySelectX => "RadialPartySelectX",
            Self::RadialPartySelectY => "RadialPartySelectY",
            Self::RadialTargetMode => "RadialTargetMode",
            Self::RadialTargetingXAxis => "RadialTargetingXAxis",
            Self::RadialTargetingYAxis => "RadialTargetingYAxis",
            Self::SelectionFilterNeutral => "SelectionFilterNeutral",
            Self::SelectionFilterPlayer => "SelectionFilterPlayer",
            Self::SelectionFilterParty => "SelectionFilterParty",
            Self::SelectionFilterHostile => "SelectionFilterHostile",
            Self::SelectionFilterObjects => "SelectionFilterObjects",
            Self::EnableAutoTarget => "EnableAutoTarget",
            Self::LinearAnalogTargetMode => "LinearAnalogTargetMode",
            Self::LinearAnalogTargetX => "LinearAnalogTargetX",
            Self::LinearAnalogTargetY => "LinearAnalogTargetY",
            Self::PrePerformAction => "Pre_PerformAction",
            Self::PrePerformAbility => "Pre_PerformAbility",
            Self::PreSelection => "Pre_Selection",
        }
    }
}

/// A group of the modes' gate (`InputModes`): a game mode's, the cursor's, a targeting mode's, an effect's or a
/// screen's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Group {
    DisableAll,
    GameModeCombat,
    GameModeCutscene,
    GameModeDead,
    GameModeDialog,
    GameModeExplore,
    GameModeFixed,
    GameModeFlyCam,
    GameModeGUI,
    GameModeMovie,
    GameModePregame,
    GameModeCharGen,
    GameModeCharGenLevelUp,
    GameModePartyPicker,
    GUITextInput,
    GUIPopup,
    MapInputs,
    CursorLookMode,
    CursorOverFriendlyNPC,
    CursorOverGUI,
    CursorOverPortrait,
    CursorOverHostileNPC,
    CursorOverPartyMember,
    CursorOverStaticGeometry,
    CursorOverNull,
    CursorOverUsableObject,
    DragSelectMode,
    TargetingModeOverValidTarget,
    TargetingModeOverInvalidTarget,
    TargetingModeOverGUI,
    EffectDisableInput,
    EffectDisableMovement,
    PostCutsceneInputFilter,
    ResGraph,
    Console,
    TutorialActive,
    TrainingTutorialMode,
    GUIContextCutscene,
}

impl Group {
    /// Every group, in the order `RegisterInputMessages` first names it.
    pub const ALL: [Self; 38] = [
        Self::DisableAll,
        Self::GameModeCombat,
        Self::GameModeCutscene,
        Self::GameModeDead,
        Self::GameModeDialog,
        Self::GameModeExplore,
        Self::GameModeFixed,
        Self::GameModeFlyCam,
        Self::GameModeGUI,
        Self::GameModeMovie,
        Self::GameModePregame,
        Self::GameModeCharGen,
        Self::GameModeCharGenLevelUp,
        Self::GameModePartyPicker,
        Self::GUITextInput,
        Self::GUIPopup,
        Self::MapInputs,
        Self::CursorLookMode,
        Self::CursorOverFriendlyNPC,
        Self::CursorOverGUI,
        Self::CursorOverPortrait,
        Self::CursorOverHostileNPC,
        Self::CursorOverPartyMember,
        Self::CursorOverStaticGeometry,
        Self::CursorOverNull,
        Self::CursorOverUsableObject,
        Self::DragSelectMode,
        Self::TargetingModeOverValidTarget,
        Self::TargetingModeOverInvalidTarget,
        Self::TargetingModeOverGUI,
        Self::EffectDisableInput,
        Self::EffectDisableMovement,
        Self::PostCutsceneInputFilter,
        Self::ResGraph,
        Self::Console,
        Self::TutorialActive,
        Self::TrainingTutorialMode,
        Self::GUIContextCutscene,
    ];

    /// Its name as the engine keys it.
    pub const fn name(self) -> &'static str {
        match self {
            Self::DisableAll => "DisableAll",
            Self::GameModeCombat => "GameModeCombat",
            Self::GameModeCutscene => "GameModeCutscene",
            Self::GameModeDead => "GameModeDead",
            Self::GameModeDialog => "GameModeDialog",
            Self::GameModeExplore => "GameModeExplore",
            Self::GameModeFixed => "GameModeFixed",
            Self::GameModeFlyCam => "GameModeFlyCam",
            Self::GameModeGUI => "GameModeGUI",
            Self::GameModeMovie => "GameModeMovie",
            Self::GameModePregame => "GameModePregame",
            Self::GameModeCharGen => "GameModeCharGen",
            Self::GameModeCharGenLevelUp => "GameModeCharGen_LevelUp",
            Self::GameModePartyPicker => "GameModePartyPicker",
            Self::GUITextInput => "GUITextInput",
            Self::GUIPopup => "GUIPopup",
            Self::MapInputs => "MapInputs",
            Self::CursorLookMode => "CursorLookMode",
            Self::CursorOverFriendlyNPC => "CursorOverFriendlyNPC",
            Self::CursorOverGUI => "CursorOverGUI",
            Self::CursorOverPortrait => "CursorOverPortrait",
            Self::CursorOverHostileNPC => "CursorOverHostileNPC",
            Self::CursorOverPartyMember => "CursorOverPartyMember",
            Self::CursorOverStaticGeometry => "CursorOverStaticGeometry",
            Self::CursorOverNull => "CursorOverNull",
            Self::CursorOverUsableObject => "CursorOverUsableObject",
            Self::DragSelectMode => "DragSelectMode",
            Self::TargetingModeOverValidTarget => "TargetingModeOverValidTarget",
            Self::TargetingModeOverInvalidTarget => "TargetingModeOverInvalidTarget",
            Self::TargetingModeOverGUI => "TargetingModeOverGUI",
            Self::EffectDisableInput => "Effect_DisableInput",
            Self::EffectDisableMovement => "Effect_DisableMovement",
            Self::PostCutsceneInputFilter => "PostCutsceneInputFilter",
            Self::ResGraph => "ResGraph",
            Self::Console => "Console",
            Self::TutorialActive => "TutorialActive",
            Self::TrainingTutorialMode => "TrainingTutorialMode",
            Self::GUIContextCutscene => "GUIContextCutscene",
        }
    }
}

/// One rule `RegisterInputMessages` gives a group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// The group lets this message text through (0x0088F810, or the array helper 0x006DC880).
    AllowText(&'static str),
    /// The group stops this message text (0x0088F860).
    BarText(&'static str),
    /// The group lets this input through (0x0088F750, or the array helper 0x006DC8C0).
    AllowInput(NumberedInput),
    /// The group stops this input (0x0088F7B0).
    BarInput(NumberedInput),
    /// The group stops every text it does not allow (its byte +0).
    BarOtherTexts,
    /// The group stops every input it does not allow (its byte +1).
    BarOtherInputs,
    /// The group lets every text through (its byte +0x2C, set by 0x0088E690).
    AllowAllTexts,
}

/// The groups' rules in the order `RegisterInputMessages` (0x006DC900) gives them.
pub const GROUP_RULES: &[(Group, Rule)] = &[
    (Group::DisableAll, Rule::BarOtherTexts),
    (Group::DisableAll, Rule::BarOtherInputs),
    (Group::GameModeCutscene, Rule::AllowText("SkipCutsceneMessage")),
    (Group::GameModeDead, Rule::AllowText("PopGUIScreenMessage")),
    (Group::GameModeDialog, Rule::AllowText("SkipDialogMessage")),
    (Group::GameModeExplore, Rule::AllowText("ToggleTacticalCameraMessage")),
    (Group::GameModeExplore, Rule::AllowText("SaveGameMessage -1 2")),
    (Group::GameModeFlyCam, Rule::AllowInput(NumberedInput::MoveCameraLeft)),
    (Group::GameModeFlyCam, Rule::AllowInput(NumberedInput::MoveCameraRight)),
    (Group::GameModeFlyCam, Rule::AllowInput(NumberedInput::FlyCamYaw)),
    (Group::GameModeFlyCam, Rule::AllowInput(NumberedInput::FlyCamPitch)),
    (Group::GameModeFlyCam, Rule::AllowInput(NumberedInput::FlyCamMoveLeft)),
    (Group::GameModeFlyCam, Rule::AllowInput(NumberedInput::FlyCamMoveRight)),
    (
        Group::GameModeFlyCam,
        Rule::AllowInput(NumberedInput::FlyCamMoveForward),
    ),
    (
        Group::GameModeFlyCam,
        Rule::AllowInput(NumberedInput::FlyCamMoveBackward),
    ),
    (
        Group::GameModeFlyCam,
        Rule::AllowInput(NumberedInput::FlyCamMoveForward),
    ),
    (Group::GameModeFlyCam, Rule::AllowInput(NumberedInput::FlyCamMoveRight)),
    (
        Group::GameModeFlyCam,
        Rule::AllowInput(NumberedInput::FlyCamMoveForward),
    ),
    (
        Group::GameModeFlyCam,
        Rule::AllowInput(NumberedInput::FlyCamMoveBackward),
    ),
    (Group::GameModeFlyCam, Rule::AllowInput(NumberedInput::FlyCamMoveFast)),
    (Group::GameModeFlyCam, Rule::AllowInput(NumberedInput::FlyCamMoveFast)),
    (Group::GameModeFlyCam, Rule::AllowInput(NumberedInput::FlyCamMoveSlow)),
    (Group::GameModeFlyCam, Rule::AllowInput(NumberedInput::FlyCamMoveSlow)),
    (Group::GameModeFlyCam, Rule::AllowInput(NumberedInput::FlyCamDollyMode)),
    (Group::GameModeFlyCam, Rule::AllowInput(NumberedInput::FlyCamLookMode)),
    (Group::GameModeFlyCam, Rule::AllowInput(NumberedInput::FlyCamYawRatio)),
    (Group::GameModeFlyCam, Rule::AllowInput(NumberedInput::FlyCamPitchRatio)),
    (Group::GameModeFlyCam, Rule::AllowInput(NumberedInput::FlyCamPanRatio)),
    (
        Group::GameModeFlyCam,
        Rule::AllowInput(NumberedInput::FlyCamElevateRatio),
    ),
    (Group::GameModeGUI, Rule::AllowText("HideFullScreenGUIMessage")),
    (
        Group::GameModeGUI,
        Rule::AllowText("ToggleFullScreenGUIMessage CharacterRecord"),
    ),
    (
        Group::GameModeGUI,
        Rule::AllowText("ToggleFullScreenGUIMessage Journal"),
    ),
    (
        Group::GameModeGUI,
        Rule::AllowText("ToggleFullScreenGUIMessage Inventory"),
    ),
    (Group::GameModeGUI, Rule::AllowText("ToggleFullScreenGUIMessage Skills")),
    (
        Group::GameModeGUI,
        Rule::AllowText("ToggleFullScreenGUIMessage SpellsTalents"),
    ),
    (
        Group::GameModeGUI,
        Rule::AllowText("ToggleFullScreenGUIMessage Options"),
    ),
    (Group::GameModeGUI, Rule::AllowText("ToggleFullScreenGUIMessage Map")),
    (
        Group::GameModeGUI,
        Rule::AllowText("ToggleFullScreenGUIMessage WorldMap"),
    ),
    (
        Group::GameModeGUI,
        Rule::AllowText("ToggleFullScreenGUIMessage Tactics"),
    ),
    (Group::GameModeGUI, Rule::AllowText("PopGUIScreenMessage")),
    (Group::GameModeGUI, Rule::AllowText("CycleFullScreenGUIRightMessage")),
    (Group::GameModeGUI, Rule::AllowText("CycleFullScreenGUILeftMessage")),
    (Group::GameModeGUI, Rule::AllowText("ShowAllGuiLabelsMessage 0")),
    (Group::GameModeGUI, Rule::AllowText("ShowAllGuiLabelsMessage 1")),
    (Group::GameModeMovie, Rule::AllowText("SkipMovieMessage")),
    (Group::GameModePregame, Rule::AllowText("PopGUIScreenMessage")),
    (Group::GameModeCharGen, Rule::AllowText("CharGenGoBackMessage")),
    (Group::GameModeCharGenLevelUp, Rule::AllowText("CharGenGoBackMessage")),
    (Group::GameModeCharGenLevelUp, Rule::AllowText("PopGUIScreenMessage")),
    (
        Group::GameModePartyPicker,
        Rule::AllowInput(NumberedInput::PreSelection),
    ),
    (
        Group::GameModePartyPicker,
        Rule::AllowText("SelectPartyMemberUnderCursorMessage 0"),
    ),
    (
        Group::GameModePartyPicker,
        Rule::AllowText("SelectPartyMemberUnderCursorMessage 1"),
    ),
    (Group::GameModeCombat, Rule::AllowText("CursorMovedMessage")),
    (Group::GameModeCutscene, Rule::AllowText("CursorMovedMessage")),
    (Group::GameModeDead, Rule::AllowText("CursorMovedMessage")),
    (Group::GameModeDialog, Rule::AllowText("CursorMovedMessage")),
    (Group::GameModeExplore, Rule::AllowText("CursorMovedMessage")),
    (Group::GameModeFixed, Rule::AllowText("CursorMovedMessage")),
    (Group::GameModeFlyCam, Rule::AllowText("CursorMovedMessage")),
    (Group::GameModeGUI, Rule::AllowText("CursorMovedMessage")),
    (Group::GameModeMovie, Rule::AllowText("CursorMovedMessage")),
    (Group::GameModePregame, Rule::AllowText("CursorMovedMessage")),
    (Group::GameModeCharGen, Rule::AllowText("CursorMovedMessage")),
    (Group::GameModeCharGenLevelUp, Rule::AllowText("CursorMovedMessage")),
    (Group::GameModePartyPicker, Rule::AllowText("CursorMovedMessage")),
    (Group::GUITextInput, Rule::AllowText("CursorMovedMessage")),
    (Group::GUIPopup, Rule::AllowText("CursorMovedMessage")),
    (Group::GameModeCombat, Rule::AllowInput(NumberedInput::CursorPosition)),
    (Group::GameModeCutscene, Rule::AllowInput(NumberedInput::CursorPosition)),
    (Group::GameModeDead, Rule::AllowInput(NumberedInput::CursorPosition)),
    (Group::GameModeDialog, Rule::AllowInput(NumberedInput::CursorPosition)),
    (Group::GameModeExplore, Rule::AllowInput(NumberedInput::CursorPosition)),
    (Group::GameModeFixed, Rule::AllowInput(NumberedInput::CursorPosition)),
    (Group::GameModeFlyCam, Rule::AllowInput(NumberedInput::CursorPosition)),
    (Group::GameModeGUI, Rule::AllowInput(NumberedInput::CursorPosition)),
    (Group::GameModeMovie, Rule::AllowInput(NumberedInput::CursorPosition)),
    (Group::GameModePregame, Rule::AllowInput(NumberedInput::CursorPosition)),
    (Group::GameModeCharGen, Rule::AllowInput(NumberedInput::CursorPosition)),
    (
        Group::GameModeCharGenLevelUp,
        Rule::AllowInput(NumberedInput::CursorPosition),
    ),
    (
        Group::GameModePartyPicker,
        Rule::AllowInput(NumberedInput::CursorPosition),
    ),
    (Group::GUITextInput, Rule::AllowInput(NumberedInput::CursorPosition)),
    (Group::GUIPopup, Rule::AllowInput(NumberedInput::CursorPosition)),
    (Group::GameModeCombat, Rule::AllowText("TakeScreenshotMessage")),
    (Group::GameModeCutscene, Rule::AllowText("TakeScreenshotMessage")),
    (Group::GameModeDead, Rule::AllowText("TakeScreenshotMessage")),
    (Group::GameModeDialog, Rule::AllowText("TakeScreenshotMessage")),
    (Group::GameModeExplore, Rule::AllowText("TakeScreenshotMessage")),
    (Group::GameModeFixed, Rule::AllowText("TakeScreenshotMessage")),
    (Group::GameModeFlyCam, Rule::AllowText("TakeScreenshotMessage")),
    (Group::GameModeGUI, Rule::AllowText("TakeScreenshotMessage")),
    (Group::GameModeMovie, Rule::AllowText("TakeScreenshotMessage")),
    (Group::GameModePregame, Rule::AllowText("TakeScreenshotMessage")),
    (Group::GameModeCharGen, Rule::AllowText("TakeScreenshotMessage")),
    (Group::GameModeCharGenLevelUp, Rule::AllowText("TakeScreenshotMessage")),
    (Group::GameModePartyPicker, Rule::AllowText("TakeScreenshotMessage")),
    (Group::GUITextInput, Rule::AllowText("TakeScreenshotMessage")),
    (Group::GUIPopup, Rule::AllowText("TakeScreenshotMessage")),
    (Group::GameModeCombat, Rule::AllowText("OpenConsoleMessage")),
    (Group::GameModeCutscene, Rule::AllowText("OpenConsoleMessage")),
    (Group::GameModeDead, Rule::AllowText("OpenConsoleMessage")),
    (Group::GameModeDialog, Rule::AllowText("OpenConsoleMessage")),
    (Group::GameModeExplore, Rule::AllowText("OpenConsoleMessage")),
    (Group::GameModeFixed, Rule::AllowText("OpenConsoleMessage")),
    (Group::GameModeFlyCam, Rule::AllowText("OpenConsoleMessage")),
    (Group::GameModeGUI, Rule::AllowText("OpenConsoleMessage")),
    (Group::GameModeMovie, Rule::AllowText("OpenConsoleMessage")),
    (Group::GameModePregame, Rule::AllowText("OpenConsoleMessage")),
    (Group::GameModeCharGen, Rule::AllowText("OpenConsoleMessage")),
    (Group::GameModeCharGenLevelUp, Rule::AllowText("OpenConsoleMessage")),
    (Group::GameModePartyPicker, Rule::AllowText("OpenConsoleMessage")),
    (Group::GUITextInput, Rule::AllowText("OpenConsoleMessage")),
    (Group::GUIPopup, Rule::AllowText("OpenConsoleMessage")),
    (Group::GameModeCombat, Rule::AllowText("GUICursorLeftButtonDownMessage")),
    (
        Group::GameModeCutscene,
        Rule::AllowText("GUICursorLeftButtonDownMessage"),
    ),
    (Group::GameModeDead, Rule::AllowText("GUICursorLeftButtonDownMessage")),
    (Group::GameModeDialog, Rule::AllowText("GUICursorLeftButtonDownMessage")),
    (
        Group::GameModeExplore,
        Rule::AllowText("GUICursorLeftButtonDownMessage"),
    ),
    (Group::GameModeFixed, Rule::AllowText("GUICursorLeftButtonDownMessage")),
    (Group::GameModeFlyCam, Rule::AllowText("GUICursorLeftButtonDownMessage")),
    (Group::GameModeGUI, Rule::AllowText("GUICursorLeftButtonDownMessage")),
    (Group::GameModeMovie, Rule::AllowText("GUICursorLeftButtonDownMessage")),
    (
        Group::GameModePregame,
        Rule::AllowText("GUICursorLeftButtonDownMessage"),
    ),
    (
        Group::GameModeCharGen,
        Rule::AllowText("GUICursorLeftButtonDownMessage"),
    ),
    (
        Group::GameModeCharGenLevelUp,
        Rule::AllowText("GUICursorLeftButtonDownMessage"),
    ),
    (
        Group::GameModePartyPicker,
        Rule::AllowText("GUICursorLeftButtonDownMessage"),
    ),
    (Group::GUITextInput, Rule::AllowText("GUICursorLeftButtonDownMessage")),
    (Group::GUIPopup, Rule::AllowText("GUICursorLeftButtonDownMessage")),
    (Group::GameModeCombat, Rule::AllowText("GUICursorLeftButtonUpMessage")),
    (Group::GameModeCutscene, Rule::AllowText("GUICursorLeftButtonUpMessage")),
    (Group::GameModeDead, Rule::AllowText("GUICursorLeftButtonUpMessage")),
    (Group::GameModeDialog, Rule::AllowText("GUICursorLeftButtonUpMessage")),
    (Group::GameModeExplore, Rule::AllowText("GUICursorLeftButtonUpMessage")),
    (Group::GameModeFixed, Rule::AllowText("GUICursorLeftButtonUpMessage")),
    (Group::GameModeFlyCam, Rule::AllowText("GUICursorLeftButtonUpMessage")),
    (Group::GameModeGUI, Rule::AllowText("GUICursorLeftButtonUpMessage")),
    (Group::GameModeMovie, Rule::AllowText("GUICursorLeftButtonUpMessage")),
    (Group::GameModePregame, Rule::AllowText("GUICursorLeftButtonUpMessage")),
    (Group::GameModeCharGen, Rule::AllowText("GUICursorLeftButtonUpMessage")),
    (
        Group::GameModeCharGenLevelUp,
        Rule::AllowText("GUICursorLeftButtonUpMessage"),
    ),
    (
        Group::GameModePartyPicker,
        Rule::AllowText("GUICursorLeftButtonUpMessage"),
    ),
    (Group::GUITextInput, Rule::AllowText("GUICursorLeftButtonUpMessage")),
    (Group::GUIPopup, Rule::AllowText("GUICursorLeftButtonUpMessage")),
    (
        Group::GameModeCombat,
        Rule::AllowText("GUICursorLeftButtonDblClickMessage"),
    ),
    (
        Group::GameModeCutscene,
        Rule::AllowText("GUICursorLeftButtonDblClickMessage"),
    ),
    (
        Group::GameModeDead,
        Rule::AllowText("GUICursorLeftButtonDblClickMessage"),
    ),
    (
        Group::GameModeDialog,
        Rule::AllowText("GUICursorLeftButtonDblClickMessage"),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowText("GUICursorLeftButtonDblClickMessage"),
    ),
    (
        Group::GameModeFixed,
        Rule::AllowText("GUICursorLeftButtonDblClickMessage"),
    ),
    (
        Group::GameModeFlyCam,
        Rule::AllowText("GUICursorLeftButtonDblClickMessage"),
    ),
    (
        Group::GameModeGUI,
        Rule::AllowText("GUICursorLeftButtonDblClickMessage"),
    ),
    (
        Group::GameModeMovie,
        Rule::AllowText("GUICursorLeftButtonDblClickMessage"),
    ),
    (
        Group::GameModePregame,
        Rule::AllowText("GUICursorLeftButtonDblClickMessage"),
    ),
    (
        Group::GameModeCharGen,
        Rule::AllowText("GUICursorLeftButtonDblClickMessage"),
    ),
    (
        Group::GameModeCharGenLevelUp,
        Rule::AllowText("GUICursorLeftButtonDblClickMessage"),
    ),
    (
        Group::GameModePartyPicker,
        Rule::AllowText("GUICursorLeftButtonDblClickMessage"),
    ),
    (
        Group::GUITextInput,
        Rule::AllowText("GUICursorLeftButtonDblClickMessage"),
    ),
    (Group::GUIPopup, Rule::AllowText("GUICursorLeftButtonDblClickMessage")),
    (
        Group::GameModeCombat,
        Rule::AllowText("GUICursorMiddleButtonDownMessage"),
    ),
    (
        Group::GameModeCutscene,
        Rule::AllowText("GUICursorMiddleButtonDownMessage"),
    ),
    (Group::GameModeDead, Rule::AllowText("GUICursorMiddleButtonDownMessage")),
    (
        Group::GameModeDialog,
        Rule::AllowText("GUICursorMiddleButtonDownMessage"),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowText("GUICursorMiddleButtonDownMessage"),
    ),
    (
        Group::GameModeFixed,
        Rule::AllowText("GUICursorMiddleButtonDownMessage"),
    ),
    (
        Group::GameModeFlyCam,
        Rule::AllowText("GUICursorMiddleButtonDownMessage"),
    ),
    (Group::GameModeGUI, Rule::AllowText("GUICursorMiddleButtonDownMessage")),
    (
        Group::GameModeMovie,
        Rule::AllowText("GUICursorMiddleButtonDownMessage"),
    ),
    (
        Group::GameModePregame,
        Rule::AllowText("GUICursorMiddleButtonDownMessage"),
    ),
    (
        Group::GameModeCharGen,
        Rule::AllowText("GUICursorMiddleButtonDownMessage"),
    ),
    (
        Group::GameModeCharGenLevelUp,
        Rule::AllowText("GUICursorMiddleButtonDownMessage"),
    ),
    (
        Group::GameModePartyPicker,
        Rule::AllowText("GUICursorMiddleButtonDownMessage"),
    ),
    (Group::GUITextInput, Rule::AllowText("GUICursorMiddleButtonDownMessage")),
    (Group::GUIPopup, Rule::AllowText("GUICursorMiddleButtonDownMessage")),
    (Group::GameModeCombat, Rule::AllowText("GUICursorMiddleButtonUpMessage")),
    (
        Group::GameModeCutscene,
        Rule::AllowText("GUICursorMiddleButtonUpMessage"),
    ),
    (Group::GameModeDead, Rule::AllowText("GUICursorMiddleButtonUpMessage")),
    (Group::GameModeDialog, Rule::AllowText("GUICursorMiddleButtonUpMessage")),
    (
        Group::GameModeExplore,
        Rule::AllowText("GUICursorMiddleButtonUpMessage"),
    ),
    (Group::GameModeFixed, Rule::AllowText("GUICursorMiddleButtonUpMessage")),
    (Group::GameModeFlyCam, Rule::AllowText("GUICursorMiddleButtonUpMessage")),
    (Group::GameModeGUI, Rule::AllowText("GUICursorMiddleButtonUpMessage")),
    (Group::GameModeMovie, Rule::AllowText("GUICursorMiddleButtonUpMessage")),
    (
        Group::GameModePregame,
        Rule::AllowText("GUICursorMiddleButtonUpMessage"),
    ),
    (
        Group::GameModeCharGen,
        Rule::AllowText("GUICursorMiddleButtonUpMessage"),
    ),
    (
        Group::GameModeCharGenLevelUp,
        Rule::AllowText("GUICursorMiddleButtonUpMessage"),
    ),
    (
        Group::GameModePartyPicker,
        Rule::AllowText("GUICursorMiddleButtonUpMessage"),
    ),
    (Group::GUITextInput, Rule::AllowText("GUICursorMiddleButtonUpMessage")),
    (Group::GUIPopup, Rule::AllowText("GUICursorMiddleButtonUpMessage")),
    (
        Group::GameModeCombat,
        Rule::AllowText("GUICursorMiddleButtonDblClickMessage"),
    ),
    (
        Group::GameModeCutscene,
        Rule::AllowText("GUICursorMiddleButtonDblClickMessage"),
    ),
    (
        Group::GameModeDead,
        Rule::AllowText("GUICursorMiddleButtonDblClickMessage"),
    ),
    (
        Group::GameModeDialog,
        Rule::AllowText("GUICursorMiddleButtonDblClickMessage"),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowText("GUICursorMiddleButtonDblClickMessage"),
    ),
    (
        Group::GameModeFixed,
        Rule::AllowText("GUICursorMiddleButtonDblClickMessage"),
    ),
    (
        Group::GameModeFlyCam,
        Rule::AllowText("GUICursorMiddleButtonDblClickMessage"),
    ),
    (
        Group::GameModeGUI,
        Rule::AllowText("GUICursorMiddleButtonDblClickMessage"),
    ),
    (
        Group::GameModeMovie,
        Rule::AllowText("GUICursorMiddleButtonDblClickMessage"),
    ),
    (
        Group::GameModePregame,
        Rule::AllowText("GUICursorMiddleButtonDblClickMessage"),
    ),
    (
        Group::GameModeCharGen,
        Rule::AllowText("GUICursorMiddleButtonDblClickMessage"),
    ),
    (
        Group::GameModeCharGenLevelUp,
        Rule::AllowText("GUICursorMiddleButtonDblClickMessage"),
    ),
    (
        Group::GameModePartyPicker,
        Rule::AllowText("GUICursorMiddleButtonDblClickMessage"),
    ),
    (
        Group::GUITextInput,
        Rule::AllowText("GUICursorMiddleButtonDblClickMessage"),
    ),
    (Group::GUIPopup, Rule::AllowText("GUICursorMiddleButtonDblClickMessage")),
    (
        Group::GameModeCombat,
        Rule::AllowText("GUICursorRightButtonDownMessage"),
    ),
    (
        Group::GameModeCutscene,
        Rule::AllowText("GUICursorRightButtonDownMessage"),
    ),
    (Group::GameModeDead, Rule::AllowText("GUICursorRightButtonDownMessage")),
    (
        Group::GameModeDialog,
        Rule::AllowText("GUICursorRightButtonDownMessage"),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowText("GUICursorRightButtonDownMessage"),
    ),
    (Group::GameModeFixed, Rule::AllowText("GUICursorRightButtonDownMessage")),
    (
        Group::GameModeFlyCam,
        Rule::AllowText("GUICursorRightButtonDownMessage"),
    ),
    (Group::GameModeGUI, Rule::AllowText("GUICursorRightButtonDownMessage")),
    (Group::GameModeMovie, Rule::AllowText("GUICursorRightButtonDownMessage")),
    (
        Group::GameModePregame,
        Rule::AllowText("GUICursorRightButtonDownMessage"),
    ),
    (
        Group::GameModeCharGen,
        Rule::AllowText("GUICursorRightButtonDownMessage"),
    ),
    (
        Group::GameModeCharGenLevelUp,
        Rule::AllowText("GUICursorRightButtonDownMessage"),
    ),
    (
        Group::GameModePartyPicker,
        Rule::AllowText("GUICursorRightButtonDownMessage"),
    ),
    (Group::GUITextInput, Rule::AllowText("GUICursorRightButtonDownMessage")),
    (Group::GUIPopup, Rule::AllowText("GUICursorRightButtonDownMessage")),
    (Group::GameModeCombat, Rule::AllowText("GUICursorRightButtonUpMessage")),
    (
        Group::GameModeCutscene,
        Rule::AllowText("GUICursorRightButtonUpMessage"),
    ),
    (Group::GameModeDead, Rule::AllowText("GUICursorRightButtonUpMessage")),
    (Group::GameModeDialog, Rule::AllowText("GUICursorRightButtonUpMessage")),
    (Group::GameModeExplore, Rule::AllowText("GUICursorRightButtonUpMessage")),
    (Group::GameModeFixed, Rule::AllowText("GUICursorRightButtonUpMessage")),
    (Group::GameModeFlyCam, Rule::AllowText("GUICursorRightButtonUpMessage")),
    (Group::GameModeGUI, Rule::AllowText("GUICursorRightButtonUpMessage")),
    (Group::GameModeMovie, Rule::AllowText("GUICursorRightButtonUpMessage")),
    (Group::GameModePregame, Rule::AllowText("GUICursorRightButtonUpMessage")),
    (Group::GameModeCharGen, Rule::AllowText("GUICursorRightButtonUpMessage")),
    (
        Group::GameModeCharGenLevelUp,
        Rule::AllowText("GUICursorRightButtonUpMessage"),
    ),
    (
        Group::GameModePartyPicker,
        Rule::AllowText("GUICursorRightButtonUpMessage"),
    ),
    (Group::GUITextInput, Rule::AllowText("GUICursorRightButtonUpMessage")),
    (Group::GUIPopup, Rule::AllowText("GUICursorRightButtonUpMessage")),
    (
        Group::GameModeCombat,
        Rule::AllowText("GUICursorRightButtonDblClickMessage"),
    ),
    (
        Group::GameModeCutscene,
        Rule::AllowText("GUICursorRightButtonDblClickMessage"),
    ),
    (
        Group::GameModeDead,
        Rule::AllowText("GUICursorRightButtonDblClickMessage"),
    ),
    (
        Group::GameModeDialog,
        Rule::AllowText("GUICursorRightButtonDblClickMessage"),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowText("GUICursorRightButtonDblClickMessage"),
    ),
    (
        Group::GameModeFixed,
        Rule::AllowText("GUICursorRightButtonDblClickMessage"),
    ),
    (
        Group::GameModeFlyCam,
        Rule::AllowText("GUICursorRightButtonDblClickMessage"),
    ),
    (
        Group::GameModeGUI,
        Rule::AllowText("GUICursorRightButtonDblClickMessage"),
    ),
    (
        Group::GameModeMovie,
        Rule::AllowText("GUICursorRightButtonDblClickMessage"),
    ),
    (
        Group::GameModePregame,
        Rule::AllowText("GUICursorRightButtonDblClickMessage"),
    ),
    (
        Group::GameModeCharGen,
        Rule::AllowText("GUICursorRightButtonDblClickMessage"),
    ),
    (
        Group::GameModeCharGenLevelUp,
        Rule::AllowText("GUICursorRightButtonDblClickMessage"),
    ),
    (
        Group::GameModePartyPicker,
        Rule::AllowText("GUICursorRightButtonDblClickMessage"),
    ),
    (
        Group::GUITextInput,
        Rule::AllowText("GUICursorRightButtonDblClickMessage"),
    ),
    (Group::GUIPopup, Rule::AllowText("GUICursorRightButtonDblClickMessage")),
    (Group::GameModeCombat, Rule::AllowText("GUICursorScrollDownMessage")),
    (Group::GameModeCutscene, Rule::AllowText("GUICursorScrollDownMessage")),
    (Group::GameModeDead, Rule::AllowText("GUICursorScrollDownMessage")),
    (Group::GameModeDialog, Rule::AllowText("GUICursorScrollDownMessage")),
    (Group::GameModeExplore, Rule::AllowText("GUICursorScrollDownMessage")),
    (Group::GameModeFixed, Rule::AllowText("GUICursorScrollDownMessage")),
    (Group::GameModeFlyCam, Rule::AllowText("GUICursorScrollDownMessage")),
    (Group::GameModeGUI, Rule::AllowText("GUICursorScrollDownMessage")),
    (Group::GameModeMovie, Rule::AllowText("GUICursorScrollDownMessage")),
    (Group::GameModePregame, Rule::AllowText("GUICursorScrollDownMessage")),
    (Group::GameModeCharGen, Rule::AllowText("GUICursorScrollDownMessage")),
    (
        Group::GameModeCharGenLevelUp,
        Rule::AllowText("GUICursorScrollDownMessage"),
    ),
    (
        Group::GameModePartyPicker,
        Rule::AllowText("GUICursorScrollDownMessage"),
    ),
    (Group::GUITextInput, Rule::AllowText("GUICursorScrollDownMessage")),
    (Group::GUIPopup, Rule::AllowText("GUICursorScrollDownMessage")),
    (Group::GameModeCombat, Rule::AllowText("GUICursorScrollUpMessage")),
    (Group::GameModeCutscene, Rule::AllowText("GUICursorScrollUpMessage")),
    (Group::GameModeDead, Rule::AllowText("GUICursorScrollUpMessage")),
    (Group::GameModeDialog, Rule::AllowText("GUICursorScrollUpMessage")),
    (Group::GameModeExplore, Rule::AllowText("GUICursorScrollUpMessage")),
    (Group::GameModeFixed, Rule::AllowText("GUICursorScrollUpMessage")),
    (Group::GameModeFlyCam, Rule::AllowText("GUICursorScrollUpMessage")),
    (Group::GameModeGUI, Rule::AllowText("GUICursorScrollUpMessage")),
    (Group::GameModeMovie, Rule::AllowText("GUICursorScrollUpMessage")),
    (Group::GameModePregame, Rule::AllowText("GUICursorScrollUpMessage")),
    (Group::GameModeCharGen, Rule::AllowText("GUICursorScrollUpMessage")),
    (
        Group::GameModeCharGenLevelUp,
        Rule::AllowText("GUICursorScrollUpMessage"),
    ),
    (Group::GameModePartyPicker, Rule::AllowText("GUICursorScrollUpMessage")),
    (Group::GUITextInput, Rule::AllowText("GUICursorScrollUpMessage")),
    (Group::GUIPopup, Rule::AllowText("GUICursorScrollUpMessage")),
    (
        Group::GameModeCombat,
        Rule::AllowInput(NumberedInput::GUILeftCursorButton),
    ),
    (
        Group::GameModeCutscene,
        Rule::AllowInput(NumberedInput::GUILeftCursorButton),
    ),
    (
        Group::GameModeDead,
        Rule::AllowInput(NumberedInput::GUILeftCursorButton),
    ),
    (
        Group::GameModeDialog,
        Rule::AllowInput(NumberedInput::GUILeftCursorButton),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowInput(NumberedInput::GUILeftCursorButton),
    ),
    (
        Group::GameModeFixed,
        Rule::AllowInput(NumberedInput::GUILeftCursorButton),
    ),
    (
        Group::GameModeFlyCam,
        Rule::AllowInput(NumberedInput::GUILeftCursorButton),
    ),
    (Group::GameModeGUI, Rule::AllowInput(NumberedInput::GUILeftCursorButton)),
    (
        Group::GameModeMovie,
        Rule::AllowInput(NumberedInput::GUILeftCursorButton),
    ),
    (
        Group::GameModePregame,
        Rule::AllowInput(NumberedInput::GUILeftCursorButton),
    ),
    (
        Group::GameModeCharGen,
        Rule::AllowInput(NumberedInput::GUILeftCursorButton),
    ),
    (
        Group::GameModeCharGenLevelUp,
        Rule::AllowInput(NumberedInput::GUILeftCursorButton),
    ),
    (
        Group::GameModePartyPicker,
        Rule::AllowInput(NumberedInput::GUILeftCursorButton),
    ),
    (
        Group::GUITextInput,
        Rule::AllowInput(NumberedInput::GUILeftCursorButton),
    ),
    (Group::GUIPopup, Rule::AllowInput(NumberedInput::GUILeftCursorButton)),
    (
        Group::GameModeCombat,
        Rule::AllowInput(NumberedInput::GUIMiddleCursorButton),
    ),
    (
        Group::GameModeCutscene,
        Rule::AllowInput(NumberedInput::GUIMiddleCursorButton),
    ),
    (
        Group::GameModeDead,
        Rule::AllowInput(NumberedInput::GUIMiddleCursorButton),
    ),
    (
        Group::GameModeDialog,
        Rule::AllowInput(NumberedInput::GUIMiddleCursorButton),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowInput(NumberedInput::GUIMiddleCursorButton),
    ),
    (
        Group::GameModeFixed,
        Rule::AllowInput(NumberedInput::GUIMiddleCursorButton),
    ),
    (
        Group::GameModeFlyCam,
        Rule::AllowInput(NumberedInput::GUIMiddleCursorButton),
    ),
    (
        Group::GameModeGUI,
        Rule::AllowInput(NumberedInput::GUIMiddleCursorButton),
    ),
    (
        Group::GameModeMovie,
        Rule::AllowInput(NumberedInput::GUIMiddleCursorButton),
    ),
    (
        Group::GameModePregame,
        Rule::AllowInput(NumberedInput::GUIMiddleCursorButton),
    ),
    (
        Group::GameModeCharGen,
        Rule::AllowInput(NumberedInput::GUIMiddleCursorButton),
    ),
    (
        Group::GameModeCharGenLevelUp,
        Rule::AllowInput(NumberedInput::GUIMiddleCursorButton),
    ),
    (
        Group::GameModePartyPicker,
        Rule::AllowInput(NumberedInput::GUIMiddleCursorButton),
    ),
    (
        Group::GUITextInput,
        Rule::AllowInput(NumberedInput::GUIMiddleCursorButton),
    ),
    (Group::GUIPopup, Rule::AllowInput(NumberedInput::GUIMiddleCursorButton)),
    (
        Group::GameModeCombat,
        Rule::AllowInput(NumberedInput::GUIRightCursorButton),
    ),
    (
        Group::GameModeCutscene,
        Rule::AllowInput(NumberedInput::GUIRightCursorButton),
    ),
    (
        Group::GameModeDead,
        Rule::AllowInput(NumberedInput::GUIRightCursorButton),
    ),
    (
        Group::GameModeDialog,
        Rule::AllowInput(NumberedInput::GUIRightCursorButton),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowInput(NumberedInput::GUIRightCursorButton),
    ),
    (
        Group::GameModeFixed,
        Rule::AllowInput(NumberedInput::GUIRightCursorButton),
    ),
    (
        Group::GameModeFlyCam,
        Rule::AllowInput(NumberedInput::GUIRightCursorButton),
    ),
    (
        Group::GameModeGUI,
        Rule::AllowInput(NumberedInput::GUIRightCursorButton),
    ),
    (
        Group::GameModeMovie,
        Rule::AllowInput(NumberedInput::GUIRightCursorButton),
    ),
    (
        Group::GameModePregame,
        Rule::AllowInput(NumberedInput::GUIRightCursorButton),
    ),
    (
        Group::GameModeCharGen,
        Rule::AllowInput(NumberedInput::GUIRightCursorButton),
    ),
    (
        Group::GameModeCharGenLevelUp,
        Rule::AllowInput(NumberedInput::GUIRightCursorButton),
    ),
    (
        Group::GameModePartyPicker,
        Rule::AllowInput(NumberedInput::GUIRightCursorButton),
    ),
    (
        Group::GUITextInput,
        Rule::AllowInput(NumberedInput::GUIRightCursorButton),
    ),
    (Group::GUIPopup, Rule::AllowInput(NumberedInput::GUIRightCursorButton)),
    (Group::MapInputs, Rule::AllowAllTexts),
    (
        Group::CursorOverFriendlyNPC,
        Rule::AllowInput(NumberedInput::DragSelect),
    ),
    (
        Group::CursorOverFriendlyNPC,
        Rule::AllowInput(NumberedInput::InclusiveDragSelect),
    ),
    (
        Group::CursorOverFriendlyNPC,
        Rule::AllowInput(NumberedInput::PreSelection),
    ),
    (
        Group::CursorOverFriendlyNPC,
        Rule::AllowText("PerformPrimaryActionOnTargetUnderCursorMessage"),
    ),
    (
        Group::CursorOverFriendlyNPC,
        Rule::AllowText("PerformSecondaryActionOnTargetUnderCursorMessage"),
    ),
    (
        Group::CursorOverFriendlyNPC,
        Rule::AllowInput(NumberedInput::PrePerformAction),
    ),
    (
        Group::CursorOverFriendlyNPC,
        Rule::AllowInput(NumberedInput::ShowSecondaryInteraction),
    ),
    (
        Group::CursorOverFriendlyNPC,
        Rule::AllowText("CenterOnMainPartyMemberMessage"),
    ),
    (Group::CursorOverPortrait, Rule::AllowInput(NumberedInput::PreSelection)),
    (
        Group::CursorOverPortrait,
        Rule::AllowText("SelectPartyMemberUnderCursorMessage 0"),
    ),
    (
        Group::CursorOverPortrait,
        Rule::AllowText("SelectPartyMemberUnderCursorMessage 1"),
    ),
    (
        Group::CursorOverPortrait,
        Rule::AllowText("CenterOnObjectUnderCursorMessage"),
    ),
    (
        Group::CursorOverPortrait,
        Rule::AllowText("PerformPrimaryActionOnTargetUnderCursorMessage"),
    ),
    (
        Group::CursorOverPortrait,
        Rule::AllowText("PerformSecondaryActionOnTargetUnderCursorMessage"),
    ),
    (
        Group::CursorOverPortrait,
        Rule::AllowInput(NumberedInput::PrePerformAction),
    ),
    (
        Group::CursorOverPortrait,
        Rule::AllowInput(NumberedInput::ShowSecondaryInteraction),
    ),
    (
        Group::CursorOverPortrait,
        Rule::AllowText("CenterOnMainPartyMemberMessage"),
    ),
    (Group::CursorOverHostileNPC, Rule::AllowInput(NumberedInput::DragSelect)),
    (
        Group::CursorOverHostileNPC,
        Rule::AllowInput(NumberedInput::InclusiveDragSelect),
    ),
    (
        Group::CursorOverHostileNPC,
        Rule::AllowInput(NumberedInput::PreSelection),
    ),
    (
        Group::CursorOverHostileNPC,
        Rule::AllowText("SelectHostileUnderCursorMessage"),
    ),
    (
        Group::CursorOverHostileNPC,
        Rule::AllowText("PerformPrimaryActionOnTargetUnderCursorMessage"),
    ),
    (
        Group::CursorOverHostileNPC,
        Rule::AllowText("PerformSecondaryActionOnTargetUnderCursorMessage"),
    ),
    (
        Group::CursorOverHostileNPC,
        Rule::AllowInput(NumberedInput::PrePerformAction),
    ),
    (
        Group::CursorOverHostileNPC,
        Rule::AllowInput(NumberedInput::ShowSecondaryInteraction),
    ),
    (
        Group::CursorOverHostileNPC,
        Rule::AllowText("CenterOnMainPartyMemberMessage"),
    ),
    (
        Group::CursorOverPartyMember,
        Rule::AllowInput(NumberedInput::DragSelect),
    ),
    (
        Group::CursorOverPartyMember,
        Rule::AllowInput(NumberedInput::InclusiveDragSelect),
    ),
    (
        Group::CursorOverPartyMember,
        Rule::AllowInput(NumberedInput::PreSelection),
    ),
    (
        Group::CursorOverPartyMember,
        Rule::AllowText("SelectPartyMemberUnderCursorMessage 0"),
    ),
    (
        Group::CursorOverPartyMember,
        Rule::AllowText("SelectPartyMemberUnderCursorMessage 1"),
    ),
    (
        Group::CursorOverPartyMember,
        Rule::AllowText("CenterOnObjectUnderCursorMessage"),
    ),
    (
        Group::CursorOverPartyMember,
        Rule::AllowText("PerformPrimaryActionOnTargetUnderCursorMessage"),
    ),
    (
        Group::CursorOverPartyMember,
        Rule::AllowText("PerformSecondaryActionOnTargetUnderCursorMessage"),
    ),
    (
        Group::CursorOverPartyMember,
        Rule::AllowInput(NumberedInput::PrePerformAction),
    ),
    (
        Group::CursorOverPartyMember,
        Rule::AllowInput(NumberedInput::ShowSecondaryInteraction),
    ),
    (
        Group::CursorOverPartyMember,
        Rule::AllowText("CenterOnMainPartyMemberMessage"),
    ),
    (
        Group::CursorOverStaticGeometry,
        Rule::AllowInput(NumberedInput::DragSelect),
    ),
    (
        Group::CursorOverStaticGeometry,
        Rule::AllowInput(NumberedInput::InclusiveDragSelect),
    ),
    (
        Group::CursorOverStaticGeometry,
        Rule::AllowInput(NumberedInput::PreSelection),
    ),
    (
        Group::CursorOverStaticGeometry,
        Rule::AllowText("PreMoveCharacterToLocationMessage"),
    ),
    (
        Group::CursorOverStaticGeometry,
        Rule::AllowText("MoveCharacterToLocationMessage"),
    ),
    (
        Group::CursorOverStaticGeometry,
        Rule::AllowText("CenterOnMainPartyMemberMessage"),
    ),
    (Group::CursorOverNull, Rule::AllowInput(NumberedInput::DragSelect)),
    (
        Group::CursorOverNull,
        Rule::AllowInput(NumberedInput::InclusiveDragSelect),
    ),
    (Group::CursorOverNull, Rule::AllowInput(NumberedInput::PreSelection)),
    (Group::CursorOverNull, Rule::AllowText("CenterOnMainPartyMemberMessage")),
    (
        Group::CursorOverNull,
        Rule::AllowText("PreMoveCharacterToLocationMessage"),
    ),
    (Group::CursorOverNull, Rule::AllowText("MoveCharacterToLocationMessage")),
    (
        Group::CursorOverUsableObject,
        Rule::AllowInput(NumberedInput::DragSelect),
    ),
    (
        Group::CursorOverUsableObject,
        Rule::AllowInput(NumberedInput::InclusiveDragSelect),
    ),
    (
        Group::CursorOverUsableObject,
        Rule::AllowInput(NumberedInput::PreSelection),
    ),
    (
        Group::CursorOverUsableObject,
        Rule::AllowText("PerformPrimaryActionOnTargetUnderCursorMessage"),
    ),
    (
        Group::CursorOverUsableObject,
        Rule::AllowText("PerformSecondaryActionOnTargetUnderCursorMessage"),
    ),
    (
        Group::CursorOverUsableObject,
        Rule::AllowInput(NumberedInput::PrePerformAction),
    ),
    (
        Group::CursorOverUsableObject,
        Rule::AllowInput(NumberedInput::ShowSecondaryInteraction),
    ),
    (
        Group::CursorOverUsableObject,
        Rule::AllowText("CenterOnMainPartyMemberMessage"),
    ),
    (Group::DragSelectMode, Rule::AllowInput(NumberedInput::DragSelect)),
    (
        Group::DragSelectMode,
        Rule::AllowInput(NumberedInput::InclusiveDragSelect),
    ),
    (Group::DragSelectMode, Rule::AllowInput(NumberedInput::PreSelection)),
    (
        Group::TargetingModeOverValidTarget,
        Rule::AllowInput(NumberedInput::PrePerformAbility),
    ),
    (
        Group::TargetingModeOverValidTarget,
        Rule::AllowText("PerformAbilityOnTargetUnderCursorMessage"),
    ),
    (
        Group::TargetingModeOverValidTarget,
        Rule::AllowText("PerformAbilityOnSelectedTargetMessage"),
    ),
    (
        Group::TargetingModeOverValidTarget,
        Rule::AllowText("CancelAbilityTargetingMessage"),
    ),
    (
        Group::TargetingModeOverValidTarget,
        Rule::BarText("ToggleFullScreenGUIMessage MainMenu"),
    ),
    (
        Group::TargetingModeOverInvalidTarget,
        Rule::AllowText("CancelAbilityTargetingMessage"),
    ),
    (
        Group::TargetingModeOverInvalidTarget,
        Rule::BarText("ToggleFullScreenGUIMessage MainMenu"),
    ),
    (
        Group::TargetingModeOverGUI,
        Rule::AllowText("CancelAbilityTargetingMessage"),
    ),
    (
        Group::TargetingModeOverGUI,
        Rule::BarText("ToggleFullScreenGUIMessage MainMenu"),
    ),
    (Group::EffectDisableInput, Rule::BarText("DropItemMessage")),
    (Group::EffectDisableInput, Rule::BarText("EquipItemMessage")),
    (Group::EffectDisableInput, Rule::BarText("PerformAbilityMessage")),
    (
        Group::EffectDisableInput,
        Rule::BarText("PerformAbilityOnPlayerMessage"),
    ),
    (
        Group::EffectDisableInput,
        Rule::BarText("PerformAbilityOnSelectedTargetMessage"),
    ),
    (
        Group::EffectDisableInput,
        Rule::BarText("PerformAbilityOnSelectedTargetMessage"),
    ),
    (
        Group::EffectDisableInput,
        Rule::BarInput(NumberedInput::PrePerformAbility),
    ),
    (
        Group::EffectDisableInput,
        Rule::BarText("PerformAbilityOnTargetUnderCursorMessage"),
    ),
    (
        Group::EffectDisableInput,
        Rule::BarText("PerformDefaultActionOnTargetMessage"),
    ),
    (
        Group::EffectDisableInput,
        Rule::BarText("PerformSecondaryActionOnTargetMessage"),
    ),
    (Group::EffectDisableInput, Rule::BarText("RequestTargetMessage")),
    (
        Group::EffectDisableInput,
        Rule::BarText("SelectNextCreatureTargetMessage"),
    ),
    (
        Group::EffectDisableInput,
        Rule::BarText("SelectNextHostileTargetMessage"),
    ),
    (
        Group::EffectDisableInput,
        Rule::BarText("SelectNextUsableObjectMessage"),
    ),
    (
        Group::EffectDisableInput,
        Rule::BarText("SelectPreviousCreatureTargetMessage"),
    ),
    (
        Group::EffectDisableInput,
        Rule::BarText("SelectPreviousHostileTargetMessage"),
    ),
    (
        Group::EffectDisableInput,
        Rule::BarText("SelectPreviousUsableObjectMessage"),
    ),
    (Group::EffectDisableInput, Rule::BarText("SwitchWeaponSetMessage")),
    (Group::EffectDisableInput, Rule::BarText("SwitchWeaponSetNowMessage")),
    (Group::EffectDisableInput, Rule::BarText("UnequipItemMessage")),
    (
        Group::EffectDisableInput,
        Rule::BarInput(NumberedInput::ShowSecondaryInteraction),
    ),
    (
        Group::EffectDisableInput,
        Rule::BarInput(NumberedInput::AccelerateCharacterLateral),
    ),
    (
        Group::EffectDisableInput,
        Rule::BarInput(NumberedInput::AccelerateCharacterForward),
    ),
    (
        Group::EffectDisableInput,
        Rule::BarInput(NumberedInput::LookAndRunForward),
    ),
    (
        Group::EffectDisableInput,
        Rule::BarInput(NumberedInput::MoveCharacterForward),
    ),
    (
        Group::EffectDisableInput,
        Rule::BarInput(NumberedInput::MoveCharacterBackward),
    ),
    (
        Group::EffectDisableInput,
        Rule::BarInput(NumberedInput::MoveCharacterLeft),
    ),
    (
        Group::EffectDisableInput,
        Rule::BarInput(NumberedInput::MoveCharacterRight),
    ),
    (
        Group::EffectDisableMovement,
        Rule::BarInput(NumberedInput::AccelerateCharacterLateral),
    ),
    (
        Group::EffectDisableMovement,
        Rule::BarInput(NumberedInput::AccelerateCharacterForward),
    ),
    (
        Group::EffectDisableMovement,
        Rule::BarInput(NumberedInput::LookAndRunForward),
    ),
    (
        Group::EffectDisableMovement,
        Rule::BarInput(NumberedInput::MoveCharacterForward),
    ),
    (
        Group::EffectDisableMovement,
        Rule::BarInput(NumberedInput::MoveCharacterBackward),
    ),
    (
        Group::EffectDisableMovement,
        Rule::BarInput(NumberedInput::MoveCharacterLeft),
    ),
    (
        Group::EffectDisableMovement,
        Rule::BarInput(NumberedInput::MoveCharacterRight),
    ),
    (
        Group::PostCutsceneInputFilter,
        Rule::BarText("ToggleFullScreenGUIMessage MainMenu"),
    ),
    (Group::ResGraph, Rule::AllowText("NextPageMessage")),
    (Group::ResGraph, Rule::AllowText("PrevPageMessage")),
    (Group::Console, Rule::BarOtherTexts),
    (Group::Console, Rule::BarOtherInputs),
    (Group::Console, Rule::AllowInput(NumberedInput::CursorPosition)),
    (Group::TrainingTutorialMode, Rule::BarText("SaveGameMessage -1 2")),
    (Group::GUITextInput, Rule::AllowText("CursorMovedMessage")),
    (Group::GUITextInput, Rule::AllowInput(NumberedInput::CursorPosition)),
    (Group::GUITextInput, Rule::BarOtherTexts),
    (Group::GUIPopup, Rule::AllowText("CursorMovedMessage")),
    (Group::GUIPopup, Rule::AllowInput(NumberedInput::CursorPosition)),
    (Group::GUIPopup, Rule::BarOtherTexts),
    (Group::GameModeExplore, Rule::AllowText("UnpauseMessage")),
    (Group::GameModeCombat, Rule::AllowText("UnpauseMessage")),
    (
        Group::GameModeExplore,
        Rule::AllowText("ActivateLinearTargetModeMessage"),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowText("ActivateLinearTargetModeMessage"),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowText("ActivateAnalogTargetModeMessage"),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowText("ActivateAnalogTargetModeMessage"),
    ),
    (Group::GameModeExplore, Rule::AllowInput(NumberedInput::DisableMovement)),
    (Group::GameModeCombat, Rule::AllowInput(NumberedInput::DisableMovement)),
    (
        Group::GameModeExplore,
        Rule::AllowInput(NumberedInput::RadialTargetingXAxis),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowInput(NumberedInput::RadialTargetingXAxis),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowInput(NumberedInput::RadialTargetingYAxis),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowInput(NumberedInput::RadialTargetingYAxis),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowInput(NumberedInput::RadialTargetMode),
    ),
    (Group::GameModeCombat, Rule::AllowInput(NumberedInput::RadialTargetMode)),
    (
        Group::GameModeExplore,
        Rule::AllowInput(NumberedInput::SelectionFilterParty),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowInput(NumberedInput::SelectionFilterParty),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowInput(NumberedInput::SelectionFilterPlayer),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowInput(NumberedInput::SelectionFilterPlayer),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowInput(NumberedInput::SelectionFilterHostile),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowInput(NumberedInput::SelectionFilterHostile),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowInput(NumberedInput::SelectionFilterNeutral),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowInput(NumberedInput::SelectionFilterNeutral),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowInput(NumberedInput::SelectionFilterObjects),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowInput(NumberedInput::SelectionFilterObjects),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowInput(NumberedInput::LinearAnalogTargetX),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowInput(NumberedInput::LinearAnalogTargetX),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowInput(NumberedInput::LinearAnalogTargetY),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowInput(NumberedInput::LinearAnalogTargetY),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowInput(NumberedInput::LinearAnalogTargetMode),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowInput(NumberedInput::LinearAnalogTargetMode),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowText("DisplayLastFullScreenGUIMessage"),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowText("DisplayLastFullScreenGUIMessage"),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowText("DisplayLastFullScreenGUIMessage"),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowText("DisplayLastFullScreenGUIMessage"),
    ),
    (Group::GameModeExplore, Rule::AllowText("SelectNextCharacterMessage")),
    (Group::GameModeCombat, Rule::AllowText("SelectNextCharacterMessage")),
    (
        Group::GameModeExplore,
        Rule::AllowText("SelectPreviousCharacterMessage"),
    ),
    (Group::GameModeCombat, Rule::AllowText("SelectPreviousCharacterMessage")),
    (
        Group::GameModeExplore,
        Rule::AllowText("PerformDefaultActionOnTargetMessage"),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowText("PerformDefaultActionOnTargetMessage"),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowText("PerformSecondaryActionOnTargetMessage"),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowText("PerformSecondaryActionOnTargetMessage"),
    ),
    (Group::GameModeExplore, Rule::AllowText("TeleportPlayerMessage")),
    (Group::GameModeCombat, Rule::AllowText("TeleportPlayerMessage")),
    (
        Group::GameModeExplore,
        Rule::AllowText("SelectPartyMemberIndexMessage 0 0"),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowText("SelectPartyMemberIndexMessage 0 0"),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowText("SelectPartyMemberIndexMessage 1 0"),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowText("SelectPartyMemberIndexMessage 1 0"),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowText("SelectPartyMemberIndexMessage 2 0"),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowText("SelectPartyMemberIndexMessage 2 0"),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowText("SelectPartyMemberIndexMessage 3 0"),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowText("SelectPartyMemberIndexMessage 3 0"),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowText("SelectPartyMemberIndexMessage 0 1"),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowText("SelectPartyMemberIndexMessage 0 1"),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowText("SelectPartyMemberIndexMessage 1 1"),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowText("SelectPartyMemberIndexMessage 1 1"),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowText("SelectPartyMemberIndexMessage 2 1"),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowText("SelectPartyMemberIndexMessage 2 1"),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowText("SelectPartyMemberIndexMessage 3 1"),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowText("SelectPartyMemberIndexMessage 3 1"),
    ),
    (Group::GameModeExplore, Rule::AllowText("ToggleFullPartySelectMessage")),
    (Group::GameModeCombat, Rule::AllowText("ToggleFullPartySelectMessage")),
    (Group::GameModeExplore, Rule::AllowText("ToggleHoldPartyMessage")),
    (Group::GameModeCombat, Rule::AllowText("ToggleHoldPartyMessage")),
    (Group::GameModeExplore, Rule::AllowText("CameraZoomInMessage")),
    (Group::GameModeCombat, Rule::AllowText("CameraZoomInMessage")),
    (Group::GameModeExplore, Rule::AllowText("CameraZoomOutMessage")),
    (Group::GameModeCombat, Rule::AllowText("CameraZoomOutMessage")),
    (
        Group::GameModeExplore,
        Rule::AllowInput(NumberedInput::ControlCameraZoomIn),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowInput(NumberedInput::ControlCameraZoomIn),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowInput(NumberedInput::ControlCameraZoomOut),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowInput(NumberedInput::ControlCameraZoomOut),
    ),
    (Group::GameModeExplore, Rule::AllowText("UserTogglePauseMessage")),
    (Group::GameModeCombat, Rule::AllowText("UserTogglePauseMessage")),
    (
        Group::GameModeExplore,
        Rule::AllowText("ToggleFullScreenGUIMessage CharacterRecord"),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowText("ToggleFullScreenGUIMessage CharacterRecord"),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowText("ToggleFullScreenGUIMessage Journal"),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowText("ToggleFullScreenGUIMessage Journal"),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowText("ToggleFullScreenGUIMessage Inventory"),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowText("ToggleFullScreenGUIMessage Inventory"),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowText("ToggleFullScreenGUIMessage Skills"),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowText("ToggleFullScreenGUIMessage Skills"),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowText("ToggleFullScreenGUIMessage SpellsTalents"),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowText("ToggleFullScreenGUIMessage SpellsTalents"),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowText("ToggleFullScreenGUIMessage Options"),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowText("ToggleFullScreenGUIMessage Options"),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowText("ToggleFullScreenGUIMessage Map"),
    ),
    (Group::GameModeCombat, Rule::AllowText("ToggleFullScreenGUIMessage Map")),
    (
        Group::GameModeExplore,
        Rule::AllowText("ToggleFullScreenGUIMessage WorldMap"),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowText("ToggleFullScreenGUIMessage WorldMap"),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowText("ToggleFullScreenGUIMessage MainMenu"),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowText("ToggleFullScreenGUIMessage MainMenu"),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowText("ToggleFullScreenGUIMessage Tactics"),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowText("ToggleFullScreenGUIMessage Tactics"),
    ),
    (Group::GameModeExplore, Rule::AllowText("ToggleMainInterfaceMessage")),
    (Group::GameModeCombat, Rule::AllowText("ToggleMainInterfaceMessage")),
    (
        Group::GameModeExplore,
        Rule::AllowInput(NumberedInput::ControlCameraYaw),
    ),
    (Group::GameModeCombat, Rule::AllowInput(NumberedInput::ControlCameraYaw)),
    (
        Group::GameModeExplore,
        Rule::AllowInput(NumberedInput::ControlCameraZoom),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowInput(NumberedInput::ControlCameraZoom),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowInput(NumberedInput::CameraControlModeYaw),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowInput(NumberedInput::CameraControlModeYaw),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowInput(NumberedInput::CameraControlModePitch),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowInput(NumberedInput::CameraControlModePitch),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowInput(NumberedInput::CameraControlModeZoom),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowInput(NumberedInput::CameraControlModeZoom),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowInput(NumberedInput::ControlCameraIncreasePitch),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowInput(NumberedInput::ControlCameraIncreasePitch),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowInput(NumberedInput::ControlCameraDecreasePitch),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowInput(NumberedInput::ControlCameraDecreasePitch),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowInput(NumberedInput::CameraControlMode),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowInput(NumberedInput::CameraControlMode),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowInput(NumberedInput::CameraControlModeSuppressZoom),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowInput(NumberedInput::CameraControlModeSuppressZoom),
    ),
    (Group::GameModeExplore, Rule::AllowInput(NumberedInput::CameraPanMode)),
    (Group::GameModeCombat, Rule::AllowInput(NumberedInput::CameraPanMode)),
    (
        Group::GameModeExplore,
        Rule::AllowInput(NumberedInput::CameraPanModeHorizontal),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowInput(NumberedInput::CameraPanModeHorizontal),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowInput(NumberedInput::CameraPanModeVertical),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowInput(NumberedInput::CameraPanModeVertical),
    ),
    (Group::GameModeExplore, Rule::AllowInput(NumberedInput::MoveCameraLeft)),
    (Group::GameModeCombat, Rule::AllowInput(NumberedInput::MoveCameraLeft)),
    (Group::GameModeExplore, Rule::AllowInput(NumberedInput::MoveCameraRight)),
    (Group::GameModeCombat, Rule::AllowInput(NumberedInput::MoveCameraRight)),
    (
        Group::GameModeExplore,
        Rule::AllowInput(NumberedInput::AccelerateCharacterLateral),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowInput(NumberedInput::AccelerateCharacterLateral),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowInput(NumberedInput::AccelerateCharacterForward),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowInput(NumberedInput::AccelerateCharacterForward),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowInput(NumberedInput::LookAndRunForward),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowInput(NumberedInput::LookAndRunForward),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowInput(NumberedInput::MoveCharacterForward),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowInput(NumberedInput::MoveCharacterForward),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowInput(NumberedInput::MoveCharacterBackward),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowInput(NumberedInput::MoveCharacterBackward),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowInput(NumberedInput::MoveCharacterLeft),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowInput(NumberedInput::MoveCharacterLeft),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowInput(NumberedInput::MoveCharacterRight),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowInput(NumberedInput::MoveCharacterRight),
    ),
    (Group::GameModeExplore, Rule::AllowText("ToggleRunWalkMessage")),
    (Group::GameModeCombat, Rule::AllowText("ToggleRunWalkMessage")),
    (Group::GameModeExplore, Rule::AllowInput(NumberedInput::ControlCameraUp)),
    (Group::GameModeCombat, Rule::AllowInput(NumberedInput::ControlCameraUp)),
    (
        Group::GameModeExplore,
        Rule::AllowInput(NumberedInput::ControlCameraDown),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowInput(NumberedInput::ControlCameraDown),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowInput(NumberedInput::ControlCameraLeft),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowInput(NumberedInput::ControlCameraLeft),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowInput(NumberedInput::ControlCameraRight),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowInput(NumberedInput::ControlCameraRight),
    ),
    (Group::GameModeExplore, Rule::AllowText("EnableObjectGlowMessage")),
    (Group::GameModeCombat, Rule::AllowText("EnableObjectGlowMessage")),
    (Group::GameModeExplore, Rule::AllowText("DisableObjectGlowMessage")),
    (Group::GameModeCombat, Rule::AllowText("DisableObjectGlowMessage")),
    (
        Group::GameModeExplore,
        Rule::AllowInput(NumberedInput::ObjectGlowEnabled),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowInput(NumberedInput::ObjectGlowEnabled),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowInput(NumberedInput::DisplayHealthBarFloaties),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowInput(NumberedInput::DisplayHealthBarFloaties),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowInput(NumberedInput::SelectionModifier),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowInput(NumberedInput::SelectionModifier),
    ),
    (Group::GameModeExplore, Rule::AllowInput(NumberedInput::ForceSelfTarget)),
    (Group::GameModeCombat, Rule::AllowInput(NumberedInput::ForceSelfTarget)),
    (Group::GameModeExplore, Rule::AllowText("LoadGameMessage -1 2")),
    (Group::GameModeCombat, Rule::AllowText("LoadGameMessage -1 2")),
    (
        Group::GameModeExplore,
        Rule::AllowText("InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot 0"),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowText("InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot 0"),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowText("InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot 1"),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowText("InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot 1"),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowText("InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot 2"),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowText("InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot 2"),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowText("InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot 3"),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowText("InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot 3"),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowText("InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot 4"),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowText("InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot 4"),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowText("InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot 5"),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowText("InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot 5"),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowText("InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot 6"),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowText("InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot 6"),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowText("InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot 7"),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowText("InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot 7"),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowText("InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot 8"),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowText("InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot 8"),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowText("InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot 9"),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowText("InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot 9"),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowText("InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot 10"),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowText("InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot 10"),
    ),
    (
        Group::GameModeExplore,
        Rule::AllowText("InvokeCallbackMessage Quickbar Quickbar.SwitchWeaponSet"),
    ),
    (
        Group::GameModeCombat,
        Rule::AllowText("InvokeCallbackMessage Quickbar Quickbar.SwitchWeaponSet"),
    ),
];

/// An action of the controls screen (`GroupedInputs`, registered by `AddAction` 0x00894530): what the player binds
/// two keys to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[allow(clippy::enum_variant_names)] // the engine's names: PerformPrimaryAction, PerformSecondaryAction
pub enum Action {
    SelectPartyMember1,
    SelectPartyMember2,
    SelectPartyMember3,
    SelectPartyMember4,
    SelectPartyMember1Inclusive,
    SelectPartyMember2Inclusive,
    SelectPartyMember3Inclusive,
    SelectPartyMember4Inclusive,
    ToggleFullPartySelect,
    SwapWeaponSets,
    ToggleCharacterRecord,
    ToggleJournal,
    ToggleInventory,
    ToggleSkills,
    ToggleSpellsTalents,
    ToggleMap,
    ToggleWorldMap,
    ToggleMainMenu,
    ToggleTactics,
    TogglePause,
    QuickSave,
    QuickLoad,
    HighlightObjects,
    ActivateQuickslot1,
    ActivateQuickslot2,
    ActivateQuickslot3,
    ActivateQuickslot4,
    ActivateQuickslot5,
    ActivateQuickslot6,
    ActivateQuickslot7,
    ActivateQuickslot8,
    ActivateQuickslot9,
    ActivateQuickslot10,
    Screenshot,
    OpenConsole,
    HideMainInterface,
    PanCameraUp,
    PanCameraDown,
    PanCameraLeft,
    PanCameraRight,
    RunCharacterForward,
    RunCharacterBackward,
    RunCharacterLeft,
    RunCharacterRight,
    ToggleRunWalk,
    MoveCameraLeft,
    MoveCameraRight,
    PanCamera,
    ZoomIn,
    ZoomOut,
    PerformPrimaryAction,
    PerformSecondaryAction,
    ToggleHoldParty,
}

impl Action {
    /// Every action, in the order `RegisterActions` adds them.
    pub const ALL: [Self; 53] = [
        Self::SelectPartyMember1,
        Self::SelectPartyMember2,
        Self::SelectPartyMember3,
        Self::SelectPartyMember4,
        Self::SelectPartyMember1Inclusive,
        Self::SelectPartyMember2Inclusive,
        Self::SelectPartyMember3Inclusive,
        Self::SelectPartyMember4Inclusive,
        Self::ToggleFullPartySelect,
        Self::SwapWeaponSets,
        Self::ToggleCharacterRecord,
        Self::ToggleJournal,
        Self::ToggleInventory,
        Self::ToggleSkills,
        Self::ToggleSpellsTalents,
        Self::ToggleMap,
        Self::ToggleWorldMap,
        Self::ToggleMainMenu,
        Self::ToggleTactics,
        Self::TogglePause,
        Self::QuickSave,
        Self::QuickLoad,
        Self::HighlightObjects,
        Self::ActivateQuickslot1,
        Self::ActivateQuickslot2,
        Self::ActivateQuickslot3,
        Self::ActivateQuickslot4,
        Self::ActivateQuickslot5,
        Self::ActivateQuickslot6,
        Self::ActivateQuickslot7,
        Self::ActivateQuickslot8,
        Self::ActivateQuickslot9,
        Self::ActivateQuickslot10,
        Self::Screenshot,
        Self::OpenConsole,
        Self::HideMainInterface,
        Self::PanCameraUp,
        Self::PanCameraDown,
        Self::PanCameraLeft,
        Self::PanCameraRight,
        Self::RunCharacterForward,
        Self::RunCharacterBackward,
        Self::RunCharacterLeft,
        Self::RunCharacterRight,
        Self::ToggleRunWalk,
        Self::MoveCameraLeft,
        Self::MoveCameraRight,
        Self::PanCamera,
        Self::ZoomIn,
        Self::ZoomOut,
        Self::PerformPrimaryAction,
        Self::PerformSecondaryAction,
        Self::ToggleHoldParty,
    ];

    /// Its name: the ini's and the table's key (`<name>_0`, `<name>_1`).
    pub const fn name(self) -> &'static str {
        match self {
            Self::SelectPartyMember1 => "SelectPartyMember1",
            Self::SelectPartyMember2 => "SelectPartyMember2",
            Self::SelectPartyMember3 => "SelectPartyMember3",
            Self::SelectPartyMember4 => "SelectPartyMember4",
            Self::SelectPartyMember1Inclusive => "SelectPartyMember1Inclusive",
            Self::SelectPartyMember2Inclusive => "SelectPartyMember2Inclusive",
            Self::SelectPartyMember3Inclusive => "SelectPartyMember3Inclusive",
            Self::SelectPartyMember4Inclusive => "SelectPartyMember4Inclusive",
            Self::ToggleFullPartySelect => "ToggleFullPartySelect",
            Self::SwapWeaponSets => "SwapWeaponSets",
            Self::ToggleCharacterRecord => "ToggleCharacterRecord",
            Self::ToggleJournal => "ToggleJournal",
            Self::ToggleInventory => "ToggleInventory",
            Self::ToggleSkills => "ToggleSkills",
            Self::ToggleSpellsTalents => "ToggleSpellsTalents",
            Self::ToggleMap => "ToggleMap",
            Self::ToggleWorldMap => "ToggleWorldMap",
            Self::ToggleMainMenu => "ToggleMainMenu",
            Self::ToggleTactics => "ToggleTactics",
            Self::TogglePause => "TogglePause",
            Self::QuickSave => "QuickSave",
            Self::QuickLoad => "QuickLoad",
            Self::HighlightObjects => "HighlightObjects",
            Self::ActivateQuickslot1 => "ActivateQuickslot1",
            Self::ActivateQuickslot2 => "ActivateQuickslot2",
            Self::ActivateQuickslot3 => "ActivateQuickslot3",
            Self::ActivateQuickslot4 => "ActivateQuickslot4",
            Self::ActivateQuickslot5 => "ActivateQuickslot5",
            Self::ActivateQuickslot6 => "ActivateQuickslot6",
            Self::ActivateQuickslot7 => "ActivateQuickslot7",
            Self::ActivateQuickslot8 => "ActivateQuickslot8",
            Self::ActivateQuickslot9 => "ActivateQuickslot9",
            Self::ActivateQuickslot10 => "ActivateQuickslot10",
            Self::Screenshot => "Screenshot",
            Self::OpenConsole => "OpenConsole",
            Self::HideMainInterface => "HideMainInterface",
            Self::PanCameraUp => "PanCameraUp",
            Self::PanCameraDown => "PanCameraDown",
            Self::PanCameraLeft => "PanCameraLeft",
            Self::PanCameraRight => "PanCameraRight",
            Self::RunCharacterForward => "RunCharacterForward",
            Self::RunCharacterBackward => "RunCharacterBackward",
            Self::RunCharacterLeft => "RunCharacterLeft",
            Self::RunCharacterRight => "RunCharacterRight",
            Self::ToggleRunWalk => "ToggleRunWalk",
            Self::MoveCameraLeft => "MoveCameraLeft",
            Self::MoveCameraRight => "MoveCameraRight",
            Self::PanCamera => "PanCamera",
            Self::ZoomIn => "ZoomIn",
            Self::ZoomOut => "ZoomOut",
            Self::PerformPrimaryAction => "PerformPrimaryAction",
            Self::PerformSecondaryAction => "PerformSecondaryAction",
            Self::ToggleHoldParty => "ToggleHoldParty",
        }
    }

    /// Its description's talk-table string, the controls screen's label; none for the console and the two
    /// actions given in code.
    pub const fn description(self) -> Option<u32> {
        match self {
            Self::SelectPartyMember1 => Some(0x5B22A),
            Self::SelectPartyMember2 => Some(0x5B22B),
            Self::SelectPartyMember3 => Some(0x5B22C),
            Self::SelectPartyMember4 => Some(0x5B22D),
            Self::SelectPartyMember1Inclusive => Some(0x5B660),
            Self::SelectPartyMember2Inclusive => Some(0x5B661),
            Self::SelectPartyMember3Inclusive => Some(0x5B662),
            Self::SelectPartyMember4Inclusive => Some(0x5B663),
            Self::ToggleFullPartySelect => Some(0x5B22E),
            Self::SwapWeaponSets => Some(0x5B22F),
            Self::ToggleCharacterRecord => Some(0x5B230),
            Self::ToggleJournal => Some(0x5B231),
            Self::ToggleInventory => Some(0x5B232),
            Self::ToggleSkills => Some(0x5B233),
            Self::ToggleSpellsTalents => Some(0x5B234),
            Self::ToggleMap => Some(0x5B236),
            Self::ToggleWorldMap => Some(0x5B237),
            Self::ToggleMainMenu => Some(0x5B238),
            Self::ToggleTactics => Some(0x5B239),
            Self::TogglePause => Some(0x5B23A),
            Self::QuickSave => Some(0x5B23B),
            Self::QuickLoad => Some(0x5B23C),
            Self::HighlightObjects => Some(0x5B23D),
            Self::ActivateQuickslot1 => Some(0x5B23E),
            Self::ActivateQuickslot2 => Some(0x5B23F),
            Self::ActivateQuickslot3 => Some(0x5B240),
            Self::ActivateQuickslot4 => Some(0x5B241),
            Self::ActivateQuickslot5 => Some(0x5B242),
            Self::ActivateQuickslot6 => Some(0x5B243),
            Self::ActivateQuickslot7 => Some(0x5B244),
            Self::ActivateQuickslot8 => Some(0x5B245),
            Self::ActivateQuickslot9 => Some(0x5B246),
            Self::ActivateQuickslot10 => Some(0x5B247),
            Self::Screenshot => Some(0x5B248),
            Self::OpenConsole => None,
            Self::HideMainInterface => Some(0x5B249),
            Self::PanCameraUp => Some(0x5B24A),
            Self::PanCameraDown => Some(0x5B24B),
            Self::PanCameraLeft => Some(0x5B24C),
            Self::PanCameraRight => Some(0x5B24D),
            Self::RunCharacterForward => Some(0x5B24E),
            Self::RunCharacterBackward => Some(0x5B24F),
            Self::RunCharacterLeft => Some(0x5B250),
            Self::RunCharacterRight => Some(0x5B251),
            Self::ToggleRunWalk => Some(0x5F696),
            Self::MoveCameraLeft => Some(0x5B252),
            Self::MoveCameraRight => Some(0x5B253),
            Self::PanCamera => Some(0x5B254),
            Self::ZoomIn => Some(0x5BF12),
            Self::ZoomOut => Some(0x5BF13),
            Self::PerformPrimaryAction => None,
            Self::PerformSecondaryAction => None,
            Self::ToggleHoldParty => Some(0x5D828),
        }
    }

    /// `AddAction`'s third and fourth arguments: whether any of its mappings is enough (ZoomIn and ZoomOut; the
    /// action's +0x118, else all must agree) and whether it is left out of the ini (the two given in code; +0x119).
    /// INFERRED (#169): which argument lands in which byte (AddAction's stores not read for this).
    pub const fn flags(self) -> (bool, bool) {
        match self {
            Self::SelectPartyMember1 => (false, false),
            Self::SelectPartyMember2 => (false, false),
            Self::SelectPartyMember3 => (false, false),
            Self::SelectPartyMember4 => (false, false),
            Self::SelectPartyMember1Inclusive => (false, false),
            Self::SelectPartyMember2Inclusive => (false, false),
            Self::SelectPartyMember3Inclusive => (false, false),
            Self::SelectPartyMember4Inclusive => (false, false),
            Self::ToggleFullPartySelect => (false, false),
            Self::SwapWeaponSets => (false, false),
            Self::ToggleCharacterRecord => (false, false),
            Self::ToggleJournal => (false, false),
            Self::ToggleInventory => (false, false),
            Self::ToggleSkills => (false, false),
            Self::ToggleSpellsTalents => (false, false),
            Self::ToggleMap => (false, false),
            Self::ToggleWorldMap => (false, false),
            Self::ToggleMainMenu => (false, false),
            Self::ToggleTactics => (false, false),
            Self::TogglePause => (false, false),
            Self::QuickSave => (false, false),
            Self::QuickLoad => (false, false),
            Self::HighlightObjects => (false, false),
            Self::ActivateQuickslot1 => (false, false),
            Self::ActivateQuickslot2 => (false, false),
            Self::ActivateQuickslot3 => (false, false),
            Self::ActivateQuickslot4 => (false, false),
            Self::ActivateQuickslot5 => (false, false),
            Self::ActivateQuickslot6 => (false, false),
            Self::ActivateQuickslot7 => (false, false),
            Self::ActivateQuickslot8 => (false, false),
            Self::ActivateQuickslot9 => (false, false),
            Self::ActivateQuickslot10 => (false, false),
            Self::Screenshot => (false, false),
            Self::OpenConsole => (false, false),
            Self::HideMainInterface => (false, false),
            Self::PanCameraUp => (false, false),
            Self::PanCameraDown => (false, false),
            Self::PanCameraLeft => (false, false),
            Self::PanCameraRight => (false, false),
            Self::RunCharacterForward => (false, false),
            Self::RunCharacterBackward => (false, false),
            Self::RunCharacterLeft => (false, false),
            Self::RunCharacterRight => (false, false),
            Self::ToggleRunWalk => (false, false),
            Self::MoveCameraLeft => (false, false),
            Self::MoveCameraRight => (false, false),
            Self::PanCamera => (false, false),
            Self::ZoomIn => (true, false),
            Self::ZoomOut => (true, false),
            Self::PerformPrimaryAction => (false, true),
            Self::PerformSecondaryAction => (false, true),
            Self::ToggleHoldParty => (false, false),
        }
    }
}

/// What a word's event is: the edge or the motion in its bits 16 to 19.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Trigger {
    /// 0x10000.
    Release,
    /// 0x20000.
    Press,
    /// 0x30000.
    DoubleClick,
    /// 0x40000: the mouse's movement.
    Move,
    /// 0x50000: the wheel.
    Scroll,
}

/// One registration of `RegisterActions` (0x006E30D0) after its actions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Registration {
    /// The action's keys send this message text on the trigger (`AddMapping` 0x00894BB0; its flag is 0 in all 45).
    Message {
        action: Action,
        trigger: Trigger,
        text: &'static str,
    },
    /// The action's keys drive this numbered input (`AddInputMapping` 0x00894C40).
    Input { action: Action, input: NumberedInput },
    /// A fixed key sends this message text on the trigger, whatever the actions' keys (0x00892820); `any_modifiers`
    /// keys it without its modifiers (the mapper entry's +0x24).
    FixedMessage {
        key: InputWord,
        trigger: Trigger,
        text: &'static str,
        any_modifiers: bool,
    },
    /// A fixed key drives a numbered input (0x00892850); `any_modifiers` binds it once per Shift, Ctrl and Alt
    /// combination, so it is down whatever is held.
    Bind {
        key: InputWord,
        input: NumberedInput,
        any_modifiers: bool,
    },
    /// Two fixed keys, both held, drive a numbered input (0x00892DC0), as Bind.
    BindChord {
        first: InputWord,
        second: InputWord,
        input: NumberedInput,
        any_modifiers: bool,
    },
    /// A fixed word drives a numbered input (`AddBinding` 0x008937D0).
    Binding { key: InputWord, input: NumberedInput },
    /// Two fixed words, an axis pair, drive a numbered input (`AddBindingPair` 0x008937F0).
    BindingPair {
        first: InputWord,
        second: InputWord,
        input: NumberedInput,
    },
}

/// `RegisterActions`' registrations after its 53 actions, in order.
pub const REGISTRATIONS: &[Registration] = &[
    Registration::FixedMessage {
        key: InputWord(0x20000014),
        trigger: Trigger::Move,
        text: "CursorMovedMessage",
        any_modifiers: false,
    },
    Registration::FixedMessage {
        key: InputWord(0x20000015),
        trigger: Trigger::Move,
        text: "CursorMovedMessage",
        any_modifiers: false,
    },
    Registration::FixedMessage {
        key: InputWord(0x20000016),
        trigger: Trigger::Scroll,
        text: "CursorScrollUpMessage",
        any_modifiers: false,
    },
    Registration::FixedMessage {
        key: InputWord(0x20000017),
        trigger: Trigger::Scroll,
        text: "CursorScrollDownMessage",
        any_modifiers: false,
    },
    Registration::FixedMessage {
        key: InputWord(0x100000D1),
        trigger: Trigger::Press,
        text: "NextPageMessage",
        any_modifiers: false,
    },
    Registration::FixedMessage {
        key: InputWord(0x100000C9),
        trigger: Trigger::Press,
        text: "PrevPageMessage",
        any_modifiers: false,
    },
    Registration::FixedMessage {
        key: InputWord(0x20000016),
        trigger: Trigger::Scroll,
        text: "GUICursorScrollUpMessage",
        any_modifiers: true,
    },
    Registration::FixedMessage {
        key: InputWord(0x20000017),
        trigger: Trigger::Scroll,
        text: "GUICursorScrollDownMessage",
        any_modifiers: true,
    },
    Registration::FixedMessage {
        key: InputWord(0x2000000C),
        trigger: Trigger::Press,
        text: "GUICursorLeftButtonDownMessage",
        any_modifiers: true,
    },
    Registration::FixedMessage {
        key: InputWord(0x2000000C),
        trigger: Trigger::Release,
        text: "GUICursorLeftButtonUpMessage",
        any_modifiers: true,
    },
    Registration::FixedMessage {
        key: InputWord(0x2000000C),
        trigger: Trigger::DoubleClick,
        text: "GUICursorLeftButtonDblClickMessage",
        any_modifiers: true,
    },
    Registration::FixedMessage {
        key: InputWord(0x2000000E),
        trigger: Trigger::Press,
        text: "GUICursorMiddleButtonDownMessage",
        any_modifiers: true,
    },
    Registration::FixedMessage {
        key: InputWord(0x2000000E),
        trigger: Trigger::Release,
        text: "GUICursorMiddleButtonUpMessage",
        any_modifiers: true,
    },
    Registration::FixedMessage {
        key: InputWord(0x2000000E),
        trigger: Trigger::DoubleClick,
        text: "GUICursorMiddleButtonDblClickMessage",
        any_modifiers: true,
    },
    Registration::FixedMessage {
        key: InputWord(0x2000000D),
        trigger: Trigger::Press,
        text: "GUICursorRightButtonDownMessage",
        any_modifiers: true,
    },
    Registration::FixedMessage {
        key: InputWord(0x2000000D),
        trigger: Trigger::Release,
        text: "GUICursorRightButtonUpMessage",
        any_modifiers: true,
    },
    Registration::FixedMessage {
        key: InputWord(0x2000000D),
        trigger: Trigger::DoubleClick,
        text: "GUICursorRightButtonDblClickMessage",
        any_modifiers: true,
    },
    Registration::Bind {
        key: InputWord(0x2000000C),
        input: NumberedInput::GUILeftCursorButton,
        any_modifiers: false,
    },
    Registration::Bind {
        key: InputWord(0x2000000E),
        input: NumberedInput::GUIMiddleCursorButton,
        any_modifiers: false,
    },
    Registration::Bind {
        key: InputWord(0x2000000D),
        input: NumberedInput::GUIRightCursorButton,
        any_modifiers: false,
    },
    Registration::Message {
        action: Action::OpenConsole,
        trigger: Trigger::Press,
        text: "OpenConsoleMessage",
    },
    Registration::Message {
        action: Action::Screenshot,
        trigger: Trigger::Press,
        text: "TakeScreenshotMessage",
    },
    Registration::Message {
        action: Action::HideMainInterface,
        trigger: Trigger::Press,
        text: "ToggleMainInterfaceMessage",
    },
    Registration::FixedMessage {
        key: InputWord(0x40000004),
        trigger: Trigger::Release,
        text: "DisplayLastFullScreenGUIMessage",
        any_modifiers: false,
    },
    Registration::FixedMessage {
        key: InputWord(0x40000000),
        trigger: Trigger::Release,
        text: "SelectNextCharacterMessage",
        any_modifiers: false,
    },
    Registration::FixedMessage {
        key: InputWord(0x40000001),
        trigger: Trigger::Release,
        text: "SelectPreviousCharacterMessage",
        any_modifiers: false,
    },
    Registration::FixedMessage {
        key: InputWord(0x4000000A),
        trigger: Trigger::Release,
        text: "PerformDefaultActionOnTargetMessage",
        any_modifiers: false,
    },
    Registration::FixedMessage {
        key: InputWord(0x4000000B),
        trigger: Trigger::Release,
        text: "PerformSecondaryActionOnTargetMessage",
        any_modifiers: false,
    },
    Registration::Message {
        action: Action::SelectPartyMember1,
        trigger: Trigger::Press,
        text: "SelectPartyMemberIndexMessage 0 0",
    },
    Registration::Message {
        action: Action::SelectPartyMember2,
        trigger: Trigger::Press,
        text: "SelectPartyMemberIndexMessage 1 0",
    },
    Registration::Message {
        action: Action::SelectPartyMember3,
        trigger: Trigger::Press,
        text: "SelectPartyMemberIndexMessage 2 0",
    },
    Registration::Message {
        action: Action::SelectPartyMember4,
        trigger: Trigger::Press,
        text: "SelectPartyMemberIndexMessage 3 0",
    },
    Registration::Message {
        action: Action::SelectPartyMember1Inclusive,
        trigger: Trigger::Press,
        text: "SelectPartyMemberIndexMessage 0 1",
    },
    Registration::Message {
        action: Action::SelectPartyMember2Inclusive,
        trigger: Trigger::Press,
        text: "SelectPartyMemberIndexMessage 1 1",
    },
    Registration::Message {
        action: Action::SelectPartyMember3Inclusive,
        trigger: Trigger::Press,
        text: "SelectPartyMemberIndexMessage 2 1",
    },
    Registration::Message {
        action: Action::SelectPartyMember4Inclusive,
        trigger: Trigger::Press,
        text: "SelectPartyMemberIndexMessage 3 1",
    },
    Registration::Message {
        action: Action::ToggleFullPartySelect,
        trigger: Trigger::Press,
        text: "ToggleFullPartySelectMessage",
    },
    Registration::Message {
        action: Action::ToggleHoldParty,
        trigger: Trigger::Press,
        text: "ToggleHoldPartyMessage",
    },
    Registration::Message {
        action: Action::SwapWeaponSets,
        trigger: Trigger::Press,
        text: "InvokeCallbackMessage Quickbar Quickbar.SwitchWeaponSet",
    },
    Registration::FixedMessage {
        key: InputWord(0x40000009),
        trigger: Trigger::Press,
        text: "UnpauseMessage",
        any_modifiers: false,
    },
    Registration::FixedMessage {
        key: InputWord(0x40000008),
        trigger: Trigger::Press,
        text: "UnpauseMessage",
        any_modifiers: false,
    },
    Registration::FixedMessage {
        key: InputWord(0x40000008),
        trigger: Trigger::Release,
        text: "ActivateLinearTargetModeMessage",
        any_modifiers: false,
    },
    Registration::FixedMessage {
        key: InputWord(0x40000009),
        trigger: Trigger::Release,
        text: " ActivateAnalogTargetModeMessage",
        any_modifiers: false,
    },
    Registration::Message {
        action: Action::ZoomIn,
        trigger: Trigger::Scroll,
        text: "CameraZoomInMessage",
    },
    Registration::Message {
        action: Action::ZoomOut,
        trigger: Trigger::Scroll,
        text: "CameraZoomOutMessage",
    },
    Registration::Input {
        action: Action::ZoomIn,
        input: NumberedInput::ControlCameraZoomIn,
    },
    Registration::Input {
        action: Action::ZoomOut,
        input: NumberedInput::ControlCameraZoomOut,
    },
    Registration::Message {
        action: Action::TogglePause,
        trigger: Trigger::Press,
        text: "UserTogglePauseMessage",
    },
    Registration::FixedMessage {
        key: InputWord(0x40000005),
        trigger: Trigger::Release,
        text: "UserTogglePauseMessage",
        any_modifiers: false,
    },
    Registration::Message {
        action: Action::ToggleCharacterRecord,
        trigger: Trigger::Press,
        text: "ToggleFullScreenGUIMessage CharacterRecord",
    },
    Registration::Message {
        action: Action::ToggleJournal,
        trigger: Trigger::Press,
        text: "ToggleFullScreenGUIMessage Journal",
    },
    Registration::Message {
        action: Action::ToggleInventory,
        trigger: Trigger::Press,
        text: "ToggleFullScreenGUIMessage Inventory",
    },
    Registration::Message {
        action: Action::ToggleSkills,
        trigger: Trigger::Press,
        text: "ToggleFullScreenGUIMessage Skills",
    },
    Registration::Message {
        action: Action::ToggleSpellsTalents,
        trigger: Trigger::Press,
        text: "ToggleFullScreenGUIMessage SpellsTalents",
    },
    Registration::Message {
        action: Action::ToggleMap,
        trigger: Trigger::Press,
        text: "ToggleFullScreenGUIMessage Map",
    },
    Registration::Message {
        action: Action::ToggleWorldMap,
        trigger: Trigger::Press,
        text: "ToggleFullScreenGUIMessage WorldMap",
    },
    Registration::Message {
        action: Action::ToggleMainMenu,
        trigger: Trigger::Press,
        text: "ToggleFullScreenGUIMessage MainMenu",
    },
    Registration::Message {
        action: Action::ToggleTactics,
        trigger: Trigger::Press,
        text: "ToggleFullScreenGUIMessage Tactics",
    },
    Registration::Bind {
        key: InputWord(0x2000000C),
        input: NumberedInput::PreSelection,
        any_modifiers: false,
    },
    Registration::Bind {
        key: InputWord(0x2010000C),
        input: NumberedInput::PreSelection,
        any_modifiers: false,
    },
    Registration::FixedMessage {
        key: InputWord(0x2000000C),
        trigger: Trigger::Release,
        text: "SelectPartyMemberUnderCursorMessage 0",
        any_modifiers: false,
    },
    Registration::FixedMessage {
        key: InputWord(0x2010000C),
        trigger: Trigger::Release,
        text: "SelectPartyMemberUnderCursorMessage 1",
        any_modifiers: false,
    },
    Registration::FixedMessage {
        key: InputWord(0x2000000C),
        trigger: Trigger::Release,
        text: "SelectHostileUnderCursorMessage",
        any_modifiers: false,
    },
    Registration::FixedMessage {
        key: InputWord(0x2000000C),
        trigger: Trigger::DoubleClick,
        text: "CenterOnObjectUnderCursorMessage",
        any_modifiers: false,
    },
    Registration::FixedMessage {
        key: InputWord(0x2000000C),
        trigger: Trigger::Release,
        text: "StopDragSelectMessage",
        any_modifiers: false,
    },
    Registration::FixedMessage {
        key: InputWord(0x2010000C),
        trigger: Trigger::Release,
        text: "StopDragSelectMessage",
        any_modifiers: false,
    },
    Registration::Bind {
        key: InputWord(0x2000000C),
        input: NumberedInput::DragSelect,
        any_modifiers: false,
    },
    Registration::Bind {
        key: InputWord(0x2010000C),
        input: NumberedInput::InclusiveDragSelect,
        any_modifiers: false,
    },
    Registration::Bind {
        key: InputWord(0x2000000C),
        input: NumberedInput::PrePerformAbility,
        any_modifiers: false,
    },
    Registration::FixedMessage {
        key: InputWord(0x2000000C),
        trigger: Trigger::Release,
        text: "PerformAbilityOnTargetUnderCursorMessage",
        any_modifiers: false,
    },
    Registration::FixedMessage {
        key: InputWord(0x10000001),
        trigger: Trigger::Press,
        text: "CancelAbilityTargetingMessage",
        any_modifiers: false,
    },
    Registration::FixedMessage {
        key: InputWord(0x2000000D),
        trigger: Trigger::Release,
        text: "CancelAbilityTargetingMessage",
        any_modifiers: true,
    },
    Registration::FixedMessage {
        key: InputWord(0x4000000B),
        trigger: Trigger::Release,
        text: "CancelAbilityTargetingMessage",
        any_modifiers: false,
    },
    Registration::FixedMessage {
        key: InputWord(0x4000000C),
        trigger: Trigger::Release,
        text: "PerformAbilityOnSelectedTargetMessage",
        any_modifiers: false,
    },
    Registration::Bind {
        key: InputWord(0x2000000D),
        input: NumberedInput::PrePerformAction,
        any_modifiers: false,
    },
    Registration::Bind {
        key: InputWord(0x2010000D),
        input: NumberedInput::PrePerformAction,
        any_modifiers: false,
    },
    Registration::Message {
        action: Action::PerformPrimaryAction,
        trigger: Trigger::Release,
        text: "PerformPrimaryActionOnTargetUnderCursorMessage",
    },
    Registration::Bind {
        key: InputWord(0x10100000),
        input: NumberedInput::ShowSecondaryInteraction,
        any_modifiers: false,
    },
    Registration::Message {
        action: Action::PerformSecondaryAction,
        trigger: Trigger::Release,
        text: "PerformSecondaryActionOnTargetUnderCursorMessage",
    },
    Registration::FixedMessage {
        key: InputWord(0x2000000D),
        trigger: Trigger::Press,
        text: "PreMoveCharacterToLocationMessage",
        any_modifiers: true,
    },
    Registration::FixedMessage {
        key: InputWord(0x2000000D),
        trigger: Trigger::DoubleClick,
        text: "PreMoveCharacterToLocationMessage",
        any_modifiers: true,
    },
    Registration::FixedMessage {
        key: InputWord(0x2000000D),
        trigger: Trigger::Release,
        text: "MoveCharacterToLocationMessage",
        any_modifiers: true,
    },
    Registration::Message {
        action: Action::QuickSave,
        trigger: Trigger::Press,
        text: "SaveGameMessage -1 2",
    },
    Registration::Message {
        action: Action::QuickLoad,
        trigger: Trigger::Press,
        text: "LoadGameMessage -1 2",
    },
    Registration::FixedMessage {
        key: InputWord(0x10000001),
        trigger: Trigger::Press,
        text: "SkipCutsceneMessage",
        any_modifiers: false,
    },
    Registration::FixedMessage {
        key: InputWord(0x4000000C),
        trigger: Trigger::Release,
        text: "SkipCutsceneMessage",
        any_modifiers: false,
    },
    Registration::FixedMessage {
        key: InputWord(0x10000001),
        trigger: Trigger::Press,
        text: "SkipDialogMessage",
        any_modifiers: false,
    },
    Registration::FixedMessage {
        key: InputWord(0x10000002),
        trigger: Trigger::Press,
        text: "SelectResponseMessage 0",
        any_modifiers: false,
    },
    Registration::FixedMessage {
        key: InputWord(0x10000003),
        trigger: Trigger::Press,
        text: "SelectResponseMessage 1",
        any_modifiers: false,
    },
    Registration::FixedMessage {
        key: InputWord(0x10000004),
        trigger: Trigger::Press,
        text: "SelectResponseMessage 2",
        any_modifiers: false,
    },
    Registration::FixedMessage {
        key: InputWord(0x10000005),
        trigger: Trigger::Press,
        text: "SelectResponseMessage 3",
        any_modifiers: false,
    },
    Registration::FixedMessage {
        key: InputWord(0x10000006),
        trigger: Trigger::Press,
        text: "SelectResponseMessage 4",
        any_modifiers: false,
    },
    Registration::FixedMessage {
        key: InputWord(0x10000007),
        trigger: Trigger::Press,
        text: "SelectResponseMessage 5",
        any_modifiers: false,
    },
    Registration::FixedMessage {
        key: InputWord(0x40000004),
        trigger: Trigger::Release,
        text: "HideFullScreenGUIMessage",
        any_modifiers: false,
    },
    Registration::FixedMessage {
        key: InputWord(0x10000001),
        trigger: Trigger::Press,
        text: "PopGUIScreenMessage",
        any_modifiers: false,
    },
    Registration::FixedMessage {
        key: InputWord(0x4000001F),
        trigger: Trigger::Release,
        text: "CycleFullScreenGUIRightMessage",
        any_modifiers: false,
    },
    Registration::FixedMessage {
        key: InputWord(0x4000001E),
        trigger: Trigger::Release,
        text: "CycleFullScreenGUILeftMessage",
        any_modifiers: false,
    },
    Registration::FixedMessage {
        key: InputWord(0x10000001),
        trigger: Trigger::Press,
        text: "SkipMovieMessage",
        any_modifiers: false,
    },
    Registration::FixedMessage {
        key: InputWord(0x10000039),
        trigger: Trigger::Press,
        text: "SkipMovieMessage",
        any_modifiers: false,
    },
    Registration::FixedMessage {
        key: InputWord(0x4000000B),
        trigger: Trigger::Release,
        text: "SkipMovieMessage",
        any_modifiers: false,
    },
    Registration::FixedMessage {
        key: InputWord(0x4000000C),
        trigger: Trigger::Release,
        text: "SkipMovieMessage",
        any_modifiers: false,
    },
    Registration::FixedMessage {
        key: InputWord(0x4000000D),
        trigger: Trigger::Release,
        text: "SkipMovieMessage",
        any_modifiers: false,
    },
    Registration::FixedMessage {
        key: InputWord(0x4000000A),
        trigger: Trigger::Release,
        text: "SkipMovieMessage",
        any_modifiers: false,
    },
    Registration::Binding {
        key: InputWord(0x40000020),
        input: NumberedInput::AccelerateCharacterLateral,
    },
    Registration::Binding {
        key: InputWord(0x40000021),
        input: NumberedInput::AccelerateCharacterForward,
    },
    Registration::BindChord {
        first: InputWord(0x2000000C),
        second: InputWord(0x2000000D),
        input: NumberedInput::LookAndRunForward,
        any_modifiers: true,
    },
    Registration::Input {
        action: Action::RunCharacterForward,
        input: NumberedInput::MoveCharacterForward,
    },
    Registration::Input {
        action: Action::RunCharacterBackward,
        input: NumberedInput::MoveCharacterBackward,
    },
    Registration::Input {
        action: Action::RunCharacterLeft,
        input: NumberedInput::MoveCharacterLeft,
    },
    Registration::Input {
        action: Action::RunCharacterRight,
        input: NumberedInput::MoveCharacterRight,
    },
    Registration::Message {
        action: Action::ToggleRunWalk,
        trigger: Trigger::Press,
        text: "ToggleRunWalkMessage",
    },
    Registration::Input {
        action: Action::MoveCameraLeft,
        input: NumberedInput::MoveCameraLeft,
    },
    Registration::Input {
        action: Action::MoveCameraRight,
        input: NumberedInput::MoveCameraRight,
    },
    Registration::Binding {
        key: InputWord(0x40000022),
        input: NumberedInput::ControlCameraYaw,
    },
    Registration::Binding {
        key: InputWord(0x40000023),
        input: NumberedInput::ControlCameraZoom,
    },
    Registration::Input {
        action: Action::PanCameraUp,
        input: NumberedInput::ControlCameraUp,
    },
    Registration::Input {
        action: Action::PanCameraDown,
        input: NumberedInput::ControlCameraDown,
    },
    Registration::Input {
        action: Action::PanCameraLeft,
        input: NumberedInput::ControlCameraLeft,
    },
    Registration::Input {
        action: Action::PanCameraRight,
        input: NumberedInput::ControlCameraRight,
    },
    Registration::Binding {
        key: InputWord(0x20000014),
        input: NumberedInput::CameraControlModeYaw,
    },
    Registration::Binding {
        key: InputWord(0x20000015),
        input: NumberedInput::CameraControlModePitch,
    },
    Registration::Binding {
        key: InputWord(0x20000015),
        input: NumberedInput::CameraControlModeZoom,
    },
    Registration::Bind {
        key: InputWord(0x100000C7),
        input: NumberedInput::ControlCameraIncreasePitch,
        any_modifiers: false,
    },
    Registration::Bind {
        key: InputWord(0x100000CF),
        input: NumberedInput::ControlCameraDecreasePitch,
        any_modifiers: false,
    },
    Registration::Bind {
        key: InputWord(0x2000000D),
        input: NumberedInput::CameraControlMode,
        any_modifiers: true,
    },
    Registration::Bind {
        key: InputWord(0x2000000D),
        input: NumberedInput::CameraControlModeSuppressZoom,
        any_modifiers: true,
    },
    Registration::Input {
        action: Action::PanCamera,
        input: NumberedInput::CameraPanMode,
    },
    Registration::Binding {
        key: InputWord(0x20000014),
        input: NumberedInput::CameraPanModeHorizontal,
    },
    Registration::Binding {
        key: InputWord(0x20000015),
        input: NumberedInput::CameraPanModeVertical,
    },
    Registration::Binding {
        key: InputWord(0x20000014),
        input: NumberedInput::FlyCamYaw,
    },
    Registration::Binding {
        key: InputWord(0x20000015),
        input: NumberedInput::FlyCamPitch,
    },
    Registration::Bind {
        key: InputWord(0x1000001E),
        input: NumberedInput::FlyCamMoveLeft,
        any_modifiers: true,
    },
    Registration::Bind {
        key: InputWord(0x10000020),
        input: NumberedInput::FlyCamMoveRight,
        any_modifiers: true,
    },
    Registration::Bind {
        key: InputWord(0x10000011),
        input: NumberedInput::FlyCamMoveForward,
        any_modifiers: true,
    },
    Registration::Bind {
        key: InputWord(0x1000001F),
        input: NumberedInput::FlyCamMoveBackward,
        any_modifiers: true,
    },
    Registration::BindChord {
        first: InputWord(0x2000000C),
        second: InputWord(0x2000000D),
        input: NumberedInput::FlyCamMoveForward,
        any_modifiers: true,
    },
    Registration::Bind {
        key: InputWord(0x2000000E),
        input: NumberedInput::FlyCamDollyMode,
        any_modifiers: true,
    },
    Registration::Bind {
        key: InputWord(0x2000000D),
        input: NumberedInput::FlyCamLookMode,
        any_modifiers: true,
    },
    Registration::Bind {
        key: InputWord(0x10100000),
        input: NumberedInput::FlyCamMoveSlow,
        any_modifiers: false,
    },
    Registration::Bind {
        key: InputWord(0x10400000),
        input: NumberedInput::FlyCamMoveFast,
        any_modifiers: false,
    },
    Registration::Bind {
        key: InputWord(0x40000003),
        input: NumberedInput::FlyCamMoveRight,
        any_modifiers: false,
    },
    Registration::Bind {
        key: InputWord(0x40000000),
        input: NumberedInput::FlyCamMoveForward,
        any_modifiers: false,
    },
    Registration::Bind {
        key: InputWord(0x40000001),
        input: NumberedInput::FlyCamMoveBackward,
        any_modifiers: false,
    },
    Registration::Binding {
        key: InputWord(0x40000022),
        input: NumberedInput::FlyCamYawRatio,
    },
    Registration::Binding {
        key: InputWord(0x40000023),
        input: NumberedInput::FlyCamPitchRatio,
    },
    Registration::Binding {
        key: InputWord(0x40000020),
        input: NumberedInput::FlyCamPanRatio,
    },
    Registration::Binding {
        key: InputWord(0x40000021),
        input: NumberedInput::FlyCamElevateRatio,
    },
    Registration::BindingPair {
        first: InputWord(0x30000000),
        second: InputWord(0x30000001),
        input: NumberedInput::CursorPosition,
    },
    Registration::Input {
        action: Action::HighlightObjects,
        input: NumberedInput::ObjectGlowEnabled,
    },
    Registration::Message {
        action: Action::HighlightObjects,
        trigger: Trigger::Press,
        text: "EnableObjectGlowMessage",
    },
    Registration::Message {
        action: Action::HighlightObjects,
        trigger: Trigger::Release,
        text: "DisableObjectGlowMessage",
    },
    Registration::Input {
        action: Action::HighlightObjects,
        input: NumberedInput::DisplayHealthBarFloaties,
    },
    Registration::Message {
        action: Action::HighlightObjects,
        trigger: Trigger::Press,
        text: "ShowAllGuiLabelsMessage 1",
    },
    Registration::Message {
        action: Action::HighlightObjects,
        trigger: Trigger::Release,
        text: "ShowAllGuiLabelsMessage 0",
    },
    Registration::Bind {
        key: InputWord(0x40000008),
        input: NumberedInput::ObjectGlowEnabled,
        any_modifiers: false,
    },
    Registration::Bind {
        key: InputWord(0x40000009),
        input: NumberedInput::ObjectGlowEnabled,
        any_modifiers: false,
    },
    Registration::Bind {
        key: InputWord(0x10100000),
        input: NumberedInput::SelectionModifier,
        any_modifiers: false,
    },
    Registration::Bind {
        key: InputWord(0x10400000),
        input: NumberedInput::ForceSelfTarget,
        any_modifiers: false,
    },
    Registration::Bind {
        key: InputWord(0x40000009),
        input: NumberedInput::DisableMovement,
        any_modifiers: false,
    },
    Registration::Bind {
        key: InputWord(0x40000008),
        input: NumberedInput::DisableMovement,
        any_modifiers: false,
    },
    Registration::Binding {
        key: InputWord(0x40000020),
        input: NumberedInput::RadialTargetingXAxis,
    },
    Registration::Binding {
        key: InputWord(0x40000021),
        input: NumberedInput::RadialTargetingYAxis,
    },
    Registration::Bind {
        key: InputWord(0x40000009),
        input: NumberedInput::RadialTargetMode,
        any_modifiers: false,
    },
    Registration::Bind {
        key: InputWord(0x40000009),
        input: NumberedInput::SelectionFilterParty,
        any_modifiers: false,
    },
    Registration::Bind {
        key: InputWord(0x40000009),
        input: NumberedInput::SelectionFilterPlayer,
        any_modifiers: false,
    },
    Registration::Bind {
        key: InputWord(0x40000009),
        input: NumberedInput::SelectionFilterHostile,
        any_modifiers: false,
    },
    Registration::Bind {
        key: InputWord(0x40000009),
        input: NumberedInput::SelectionFilterNeutral,
        any_modifiers: false,
    },
    Registration::Bind {
        key: InputWord(0x40000009),
        input: NumberedInput::SelectionFilterObjects,
        any_modifiers: false,
    },
    Registration::Binding {
        key: InputWord(0x40000020),
        input: NumberedInput::LinearAnalogTargetX,
    },
    Registration::Binding {
        key: InputWord(0x40000021),
        input: NumberedInput::LinearAnalogTargetY,
    },
    Registration::Bind {
        key: InputWord(0x40000008),
        input: NumberedInput::LinearAnalogTargetMode,
        any_modifiers: false,
    },
    Registration::Bind {
        key: InputWord(0x40000008),
        input: NumberedInput::SelectionFilterParty,
        any_modifiers: false,
    },
    Registration::Bind {
        key: InputWord(0x40000008),
        input: NumberedInput::SelectionFilterPlayer,
        any_modifiers: false,
    },
    Registration::Bind {
        key: InputWord(0x40000008),
        input: NumberedInput::SelectionFilterHostile,
        any_modifiers: false,
    },
    Registration::Bind {
        key: InputWord(0x40000008),
        input: NumberedInput::SelectionFilterNeutral,
        any_modifiers: false,
    },
    Registration::Bind {
        key: InputWord(0x40000008),
        input: NumberedInput::SelectionFilterObjects,
        any_modifiers: false,
    },
    Registration::Message {
        action: Action::ActivateQuickslot1,
        trigger: Trigger::Press,
        text: "InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot 1",
    },
    Registration::Message {
        action: Action::ActivateQuickslot2,
        trigger: Trigger::Press,
        text: "InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot 2",
    },
    Registration::Message {
        action: Action::ActivateQuickslot3,
        trigger: Trigger::Press,
        text: "InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot 3",
    },
    Registration::Message {
        action: Action::ActivateQuickslot4,
        trigger: Trigger::Press,
        text: "InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot 4",
    },
    Registration::Message {
        action: Action::ActivateQuickslot5,
        trigger: Trigger::Press,
        text: "InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot 5",
    },
    Registration::Message {
        action: Action::ActivateQuickslot6,
        trigger: Trigger::Press,
        text: "InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot 6",
    },
    Registration::Message {
        action: Action::ActivateQuickslot7,
        trigger: Trigger::Press,
        text: "InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot 7",
    },
    Registration::Message {
        action: Action::ActivateQuickslot8,
        trigger: Trigger::Press,
        text: "InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot 8",
    },
    Registration::Message {
        action: Action::ActivateQuickslot9,
        trigger: Trigger::Press,
        text: "InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot 9",
    },
    Registration::Message {
        action: Action::ActivateQuickslot10,
        trigger: Trigger::Press,
        text: "InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot 10",
    },
];

/// The default keys, as the defaults 0x006E9510 sets them (`SetKey` 0x00894CC0 with no report), between
/// clearing every key (0x00893D70) and the two actions given in code (0x006E2FD0). keymap.gda then sets its own.
pub const DEFAULT_KEYS: &[(Action, InputWord, usize)] = &[
    (Action::SelectPartyMember1, InputWord(0x1000003B), 0),
    (Action::SelectPartyMember2, InputWord(0x1000003C), 0),
    (Action::SelectPartyMember3, InputWord(0x1000003D), 0),
    (Action::SelectPartyMember4, InputWord(0x1000003E), 0),
    (Action::SelectPartyMember1Inclusive, InputWord(0x1010003B), 0),
    (Action::SelectPartyMember2Inclusive, InputWord(0x1010003C), 0),
    (Action::SelectPartyMember3Inclusive, InputWord(0x1010003D), 0),
    (Action::SelectPartyMember4Inclusive, InputWord(0x1010003E), 0),
    (Action::ToggleFullPartySelect, InputWord(0x1000000D), 0),
    (Action::ToggleFullPartySelect, InputWord(0x1020001E), 1),
    (Action::ToggleHoldParty, InputWord(0x10000023), 0),
    (Action::SwapWeaponSets, InputWord(0x10000035), 0),
    (Action::ToggleCharacterRecord, InputWord(0x1000002E), 0),
    (Action::ToggleJournal, InputWord(0x10000024), 0),
    (Action::ToggleInventory, InputWord(0x10000017), 0),
    (Action::ToggleSkills, InputWord(0x10000025), 0),
    (Action::ToggleSpellsTalents, InputWord(0x10000019), 0),
    (Action::ToggleMap, InputWord(0x10000032), 0),
    (Action::ToggleWorldMap, InputWord(0x10000031), 0),
    (Action::ToggleMainMenu, InputWord(0x10000001), 0),
    (Action::ToggleTactics, InputWord(0x1000002B), 0),
    (Action::TogglePause, InputWord(0x10000039), 0),
    (Action::QuickSave, InputWord(0x1000003F), 0),
    (Action::QuickLoad, InputWord(0x10000043), 0),
    (Action::HighlightObjects, InputWord(0x1000000F), 0),
    (Action::ActivateQuickslot1, InputWord(0x10000002), 0),
    (Action::ActivateQuickslot2, InputWord(0x10000003), 0),
    (Action::ActivateQuickslot3, InputWord(0x10000004), 0),
    (Action::ActivateQuickslot4, InputWord(0x10000005), 0),
    (Action::ActivateQuickslot5, InputWord(0x10000006), 0),
    (Action::ActivateQuickslot6, InputWord(0x10000007), 0),
    (Action::ActivateQuickslot7, InputWord(0x10000008), 0),
    (Action::ActivateQuickslot8, InputWord(0x10000009), 0),
    (Action::ActivateQuickslot9, InputWord(0x1000000A), 0),
    (Action::ActivateQuickslot10, InputWord(0x1000000B), 0),
    (Action::Screenshot, InputWord(0x100000B7), 0),
    (Action::HideMainInterface, InputWord(0x1000002F), 0),
    (Action::OpenConsole, InputWord(0x10000029), 0),
    (Action::PanCameraUp, InputWord(0x100000C8), 0),
    (Action::PanCameraDown, InputWord(0x100000D0), 0),
    (Action::PanCameraLeft, InputWord(0x100000CB), 0),
    (Action::PanCameraRight, InputWord(0x100000CD), 0),
    (Action::RunCharacterForward, InputWord(0x10000011), 0),
    (Action::RunCharacterBackward, InputWord(0x1000001F), 0),
    (Action::RunCharacterLeft, InputWord(0x10000010), 0),
    (Action::RunCharacterRight, InputWord(0x10000012), 0),
    (Action::ToggleRunWalk, InputWord(0x100000B5), 0),
    (Action::MoveCameraLeft, InputWord(0x1000001E), 0),
    (Action::MoveCameraRight, InputWord(0x10000020), 0),
    (Action::MoveCameraLeft, InputWord(0x1010001E), 1),
    (Action::MoveCameraRight, InputWord(0x10100020), 1),
    (Action::PanCamera, InputWord(0x2000000E), 0),
    (Action::ZoomIn, InputWord(0x20000016), 0),
    (Action::ZoomOut, InputWord(0x20000017), 0),
    (Action::ZoomIn, InputWord(0x100000D1), 1),
    (Action::ZoomOut, InputWord(0x100000C9), 1),
];

/// The keys' names as the ini and keymap.gda write them, and their words: the key-name tables 0x00882680 builds
/// (each word with no modifiers; `Keyboard::BUTTON_NONE` is left out, as it is from the name-to-word map the parser
/// 0x008823C0 reads). Two readers transcribed them independently and agree on all 189.
pub const KEY_NAMES: &[(&str, InputWord)] = &[
    ("Keyboard::Button_0", InputWord(0x1000000B)),
    ("Keyboard::Button_1", InputWord(0x10000002)),
    ("Keyboard::Button_2", InputWord(0x10000003)),
    ("Keyboard::Button_3", InputWord(0x10000004)),
    ("Keyboard::Button_4", InputWord(0x10000005)),
    ("Keyboard::Button_5", InputWord(0x10000006)),
    ("Keyboard::Button_6", InputWord(0x10000007)),
    ("Keyboard::Button_7", InputWord(0x10000008)),
    ("Keyboard::Button_8", InputWord(0x10000009)),
    ("Keyboard::Button_9", InputWord(0x1000000A)),
    ("Keyboard::Button_A", InputWord(0x1000001E)),
    ("Keyboard::Button_Abnt_C1", InputWord(0x10000073)),
    ("Keyboard::Button_Abnt_C2", InputWord(0x1000007E)),
    ("Keyboard::Button_Add", InputWord(0x1000004E)),
    ("Keyboard::Button_Apostrophe", InputWord(0x10000028)),
    ("Keyboard::Button_Apps", InputWord(0x100000DD)),
    ("Keyboard::Button_AT", InputWord(0x10000091)),
    ("Keyboard::Button_AX", InputWord(0x10000096)),
    ("Keyboard::Button_B", InputWord(0x10000030)),
    ("Keyboard::Button_Back", InputWord(0x1000000E)),
    ("Keyboard::Button_Backslash", InputWord(0x1000002B)),
    ("Keyboard::Button_C", InputWord(0x1000002E)),
    ("Keyboard::Button_Calculator", InputWord(0x100000A1)),
    ("Keyboard::Button_Capital", InputWord(0x1000003A)),
    ("Keyboard::Button_Colon", InputWord(0x10000092)),
    ("Keyboard::Button_Comma", InputWord(0x10000033)),
    ("Keyboard::Button_Convert", InputWord(0x10000079)),
    ("Keyboard::Button_D", InputWord(0x10000020)),
    ("Keyboard::Button_Decimal", InputWord(0x10000053)),
    ("Keyboard::Button_Delete", InputWord(0x100000D3)),
    ("Keyboard::Button_Divide", InputWord(0x100000B5)),
    ("Keyboard::Button_Down", InputWord(0x100000D0)),
    ("Keyboard::Button_E", InputWord(0x10000012)),
    ("Keyboard::Button_End", InputWord(0x100000CF)),
    ("Keyboard::Button_Equals", InputWord(0x1000000D)),
    ("Keyboard::Button_Escape", InputWord(0x10000001)),
    ("Keyboard::Button_F", InputWord(0x10000021)),
    ("Keyboard::Button_F1", InputWord(0x1000003B)),
    ("Keyboard::Button_F2", InputWord(0x1000003C)),
    ("Keyboard::Button_F3", InputWord(0x1000003D)),
    ("Keyboard::Button_F4", InputWord(0x1000003E)),
    ("Keyboard::Button_F5", InputWord(0x1000003F)),
    ("Keyboard::Button_F6", InputWord(0x10000040)),
    ("Keyboard::Button_F7", InputWord(0x10000041)),
    ("Keyboard::Button_F8", InputWord(0x10000042)),
    ("Keyboard::Button_F9", InputWord(0x10000043)),
    ("Keyboard::Button_F10", InputWord(0x10000044)),
    ("Keyboard::Button_F11", InputWord(0x10000057)),
    ("Keyboard::Button_F12", InputWord(0x10000058)),
    ("Keyboard::Button_F13", InputWord(0x10000064)),
    ("Keyboard::Button_F14", InputWord(0x10000065)),
    ("Keyboard::Button_F15", InputWord(0x10000066)),
    ("Keyboard::Button_G", InputWord(0x10000022)),
    ("Keyboard::Button_Grave", InputWord(0x10000029)),
    ("Keyboard::Button_H", InputWord(0x10000023)),
    ("Keyboard::Button_Home", InputWord(0x100000C7)),
    ("Keyboard::Button_I", InputWord(0x10000017)),
    ("Keyboard::Button_Insert", InputWord(0x100000D2)),
    ("Keyboard::Button_J", InputWord(0x10000024)),
    ("Keyboard::Button_K", InputWord(0x10000025)),
    ("Keyboard::Button_Kana", InputWord(0x10000070)),
    ("Keyboard::Button_Kanji", InputWord(0x10000094)),
    ("Keyboard::Button_L", InputWord(0x10000026)),
    ("Keyboard::Button_LBracket", InputWord(0x1000001A)),
    ("Keyboard::Button_Left", InputWord(0x100000CB)),
    ("Keyboard::Button_LWin", InputWord(0x100000DB)),
    ("Keyboard::Button_M", InputWord(0x10000032)),
    ("Keyboard::Button_Mail", InputWord(0x100000EC)),
    ("Keyboard::Button_Mediaselect", InputWord(0x100000ED)),
    ("Keyboard::Button_Mediastop", InputWord(0x100000A4)),
    ("Keyboard::Button_Minus", InputWord(0x1000000C)),
    ("Keyboard::Button_Multiply", InputWord(0x10000037)),
    ("Keyboard::Button_Mute", InputWord(0x100000A0)),
    ("Keyboard::Button_Mycomputer", InputWord(0x100000EB)),
    ("Keyboard::Button_N", InputWord(0x10000031)),
    ("Keyboard::Button_Next", InputWord(0x100000D1)),
    ("Keyboard::Button_Nexttrack", InputWord(0x10000099)),
    ("Keyboard::Button_Noconvert", InputWord(0x1000007B)),
    ("Keyboard::Button_Numlock", InputWord(0x10000045)),
    ("Keyboard::Button_NUMPAD_0", InputWord(0x10000052)),
    ("Keyboard::Button_NUMPAD_1", InputWord(0x1000004F)),
    ("Keyboard::Button_NUMPAD_2", InputWord(0x10000050)),
    ("Keyboard::Button_NUMPAD_3", InputWord(0x10000051)),
    ("Keyboard::Button_NUMPAD_4", InputWord(0x1000004B)),
    ("Keyboard::Button_NUMPAD_5", InputWord(0x1000004C)),
    ("Keyboard::Button_NUMPAD_6", InputWord(0x1000004D)),
    ("Keyboard::Button_NUMPAD_7", InputWord(0x10000047)),
    ("Keyboard::Button_NUMPAD_8", InputWord(0x10000048)),
    ("Keyboard::Button_NUMPAD_9", InputWord(0x10000049)),
    ("Keyboard::Button_NUMPAD_COMMA", InputWord(0x100000B3)),
    ("Keyboard::Button_NUMPAD_ENTER", InputWord(0x1000009C)),
    ("Keyboard::Button_NUMPAD_EQUALS", InputWord(0x1000008D)),
    ("Keyboard::Button_O", InputWord(0x10000018)),
    ("Keyboard::Button_OEM_102", InputWord(0x10000056)),
    ("Keyboard::Button_P", InputWord(0x10000019)),
    ("Keyboard::Button_Pause", InputWord(0x100000C5)),
    ("Keyboard::Button_Period", InputWord(0x10000034)),
    ("Keyboard::Button_Playpause", InputWord(0x100000A2)),
    ("Keyboard::Button_Power", InputWord(0x100000DE)),
    ("Keyboard::Button_Prevtrack", InputWord(0x10000090)),
    ("Keyboard::Button_Prior", InputWord(0x100000C9)),
    ("Keyboard::Button_Q", InputWord(0x10000010)),
    ("Keyboard::Button_R", InputWord(0x10000013)),
    ("Keyboard::Button_RBracket", InputWord(0x1000001B)),
    ("Keyboard::Button_Return", InputWord(0x1000001C)),
    ("Keyboard::Button_Right", InputWord(0x100000CD)),
    ("Keyboard::Button_RWin", InputWord(0x100000DC)),
    ("Keyboard::Button_S", InputWord(0x1000001F)),
    ("Keyboard::Button_Scroll", InputWord(0x10000046)),
    ("Keyboard::Button_Semicolon", InputWord(0x10000027)),
    ("Keyboard::Button_Slash", InputWord(0x10000035)),
    ("Keyboard::Button_Sleep", InputWord(0x100000DF)),
    ("Keyboard::Button_Space", InputWord(0x10000039)),
    ("Keyboard::Button_Stop", InputWord(0x10000095)),
    ("Keyboard::Button_Subtract", InputWord(0x1000004A)),
    ("Keyboard::Button_Sysrq", InputWord(0x100000B7)),
    ("Keyboard::Button_T", InputWord(0x10000014)),
    ("Keyboard::Button_Tab", InputWord(0x1000000F)),
    ("Keyboard::Button_U", InputWord(0x10000016)),
    ("Keyboard::Button_Underline", InputWord(0x10000093)),
    ("Keyboard::Button_Unlabeled", InputWord(0x10000097)),
    ("Keyboard::Button_Up", InputWord(0x100000C8)),
    ("Keyboard::Button_V", InputWord(0x1000002F)),
    ("Keyboard::Button_Volumedown", InputWord(0x100000AE)),
    ("Keyboard::Button_Volumeup", InputWord(0x100000B0)),
    ("Keyboard::Button_W", InputWord(0x10000011)),
    ("Keyboard::Button_Wake", InputWord(0x100000E3)),
    ("Keyboard::Button_Webback", InputWord(0x100000EA)),
    ("Keyboard::Button_Webfavorites", InputWord(0x100000E6)),
    ("Keyboard::Button_Webforward", InputWord(0x100000E9)),
    ("Keyboard::Button_Webhome", InputWord(0x100000B2)),
    ("Keyboard::Button_Webrefresh", InputWord(0x100000E7)),
    ("Keyboard::Button_Websearch", InputWord(0x100000E5)),
    ("Keyboard::Button_Webstop", InputWord(0x100000E8)),
    ("Keyboard::Button_X", InputWord(0x1000002D)),
    ("Keyboard::Button_Y", InputWord(0x10000015)),
    ("Keyboard::Button_Yen", InputWord(0x1000007D)),
    ("Keyboard::Button_Z", InputWord(0x1000002C)),
    ("Mouse::LeftClick", InputWord(0x2000000C)),
    ("Mouse::RightClick", InputWord(0x2000000D)),
    ("Mouse::MiddleClick", InputWord(0x2000000E)),
    ("Mouse::Button3", InputWord(0x2000000F)),
    ("Mouse::Button4", InputWord(0x20000010)),
    ("Mouse::Button5", InputWord(0x20000011)),
    ("Mouse::Button6", InputWord(0x20000012)),
    ("Mouse::Button7", InputWord(0x20000013)),
    ("Mouse::XAxisDelta", InputWord(0x20000014)),
    ("Mouse::YAxisDelta", InputWord(0x20000015)),
    ("Mouse::WheelUp", InputWord(0x20000016)),
    ("Mouse::WheelDown", InputWord(0x20000017)),
    ("Cursor::XAxis", InputWord(0x30000000)),
    ("Cursor::YAxis", InputWord(0x30000001)),
    ("Gamepad::DPadUp", InputWord(0x40000000)),
    ("Gamepad::DPadDown", InputWord(0x40000001)),
    ("Gamepad::DPadLeft", InputWord(0x40000002)),
    ("Gamepad::DPadRight", InputWord(0x40000003)),
    ("Gamepad::Start", InputWord(0x40000004)),
    ("Gamepad::Back", InputWord(0x40000005)),
    ("Gamepad::LeftThumb", InputWord(0x40000006)),
    ("Gamepad::RightThumb", InputWord(0x40000007)),
    ("Gamepad::LeftShoulder", InputWord(0x40000008)),
    ("Gamepad::RightShoulder", InputWord(0x40000009)),
    ("Gamepad::BottomAction", InputWord(0x4000000A)),
    ("Gamepad::RightAction", InputWord(0x4000000B)),
    ("Gamepad::LeftAction", InputWord(0x4000000C)),
    ("Gamepad::TopAction", InputWord(0x4000000D)),
    ("Gamepad::LeftThumbUp", InputWord(0x4000000E)),
    ("Gamepad::LeftThumbDown", InputWord(0x4000000F)),
    ("Gamepad::LeftThumbLeft", InputWord(0x40000010)),
    ("Gamepad::LeftThumbRight", InputWord(0x40000011)),
    ("Gamepad::LeftThumbUpLeft", InputWord(0x40000012)),
    ("Gamepad::LeftThumbUpRight", InputWord(0x40000013)),
    ("Gamepad::LeftThumbDownLeft", InputWord(0x40000014)),
    ("Gamepad::LeftThumbDownRight", InputWord(0x40000015)),
    ("Gamepad::RightThumbUp", InputWord(0x40000016)),
    ("Gamepad::RightThumbDown", InputWord(0x40000017)),
    ("Gamepad::RightThumbLeft", InputWord(0x40000018)),
    ("Gamepad::RightThumbRight", InputWord(0x40000019)),
    ("Gamepad::RightThumbUpLeft", InputWord(0x4000001A)),
    ("Gamepad::RightThumbUpRight", InputWord(0x4000001B)),
    ("Gamepad::RightThumbDownLeft", InputWord(0x4000001C)),
    ("Gamepad::RightThumbDownRight", InputWord(0x4000001D)),
    ("Gamepad::LeftTrigger", InputWord(0x4000001E)),
    ("Gamepad::RightTrigger", InputWord(0x4000001F)),
    ("Gamepad::ThumbLX", InputWord(0x40000020)),
    ("Gamepad::ThumbLY", InputWord(0x40000021)),
    ("Gamepad::ThumbRX", InputWord(0x40000022)),
    ("Gamepad::ThumbRY", InputWord(0x40000023)),
];

/// The word a key's name stands for (the name-to-word map 0x008823C0 looks the last piece up in, case and all).
pub fn key_named(name: &str) -> Option<InputWord> {
    KEY_NAMES.iter().find(|(n, _)| *n == name).map(|(_, w)| *w)
}

/// The text `InputNames::NameOf` (0x00882070) gives a word that is in no name table (the literal at 0x00B2ED38).
pub const UNREGISTERED_NAME: &str = "---<ERROR - Unregistered value >---";

/// A word's key name, as the map the names are kept in answers it (0x00882070): the word looked up as given (0x0088208E), and
/// [`UNREGISTERED_NAME`] where it is not there (0x008820AD). Its caller, the ini writer (0x0088E560,
/// [`ini_text`]), strips the modifiers first; this does too, since nothing else asks.
pub fn key_name(word: InputWord) -> &'static str {
    let bare = word.with(super::word::Modifiers::NONE);
    KEY_NAMES
        .iter()
        .find(|(_, w)| *w == bare)
        .map_or(UNREGISTERED_NAME, |(n, _)| *n)
}

/// The data table `BuildKeyNames` (0x00882680) reads each key's display name from: worksheet 0x10B (m2da_base's
/// `InputMappings`, inputmap.gda), pushed at 0x008826C7.
pub const INPUT_MAPPINGS_TABLE: i32 = 0x10B;

/// The table's column of the names' string ids: the literal at 0x00B30F0C, whose index 0x004C1150 finds (0x008826EF); the
/// table's one column besides its IDs.
pub const INPUT_MAPPINGS_COLUMN: &str = "StrRef";

/// The row ID `BuildKeyNames` reads a device's first key from; each key after it in [`KEY_NAMES`] (the order the function
/// walks them, with the same codes) reads the next ID. Keyboard 1 (EBX at 0x00882719, read at 0x0088276C, then 2 at
/// 0x00882861 up to 0x8A at 0x0088B20B), mouse 1000 (0x0088B3A4 to 0x3F3), the axes 2000 (0x0088C034, 0x7D1), the numbered
/// inputs 3000 (0x0088C222 to 0xBDB at 0x0088E43C).
const fn first_key_row(device: super::word::Device) -> i32 {
    match device {
        super::word::Device::Keyboard => 1,
        super::word::Device::Mouse => 1000,
        super::word::Device::Axis => 2000,
        super::word::Device::Gamepad => 3000,
    }
}

/// Each named key and the row of [`INPUT_MAPPINGS_TABLE`] `BuildKeyNames` reads its display name from (the IDs of
/// [`first_key_row`]).
pub fn key_rows() -> impl Iterator<Item = (InputWord, i32)> {
    KEY_NAMES.iter().enumerate().filter_map(|(i, &(_, word))| {
        let device = word.device()?;
        let earlier = KEY_NAMES[..i].iter().filter(|(_, w)| w.device() == Some(device));
        Some((word, first_key_row(device) + i32::try_from(earlier.count()).ok()?))
    })
}

/// `Shift + `: the string at 0xC3B734 that `BuildKeyNames` sets (0x0088271E) and `InputWord::ToDisplayText` puts before a
/// word with Shift (0x00881218).
pub const SHIFT_PREFIX_TEXT: u32 = 0x5A460;
/// `Ctrl + `: the string at 0xC3B75C (set at 0x00882734, put before a word with Ctrl at 0x00881296).
pub const CTRL_PREFIX_TEXT: u32 = 0x5B226;
/// `Alt + `: the string at 0xC3B784 (set at 0x00882743, put before a word with Alt at 0x00881257).
pub const ALT_PREFIX_TEXT: u32 = 0x5B227;
/// `Unknown Key`: the string at 0xC3B7AC (set at 0x00882752), `ToDisplayText`'s text where it found none (0x008811F2).
pub const UNKNOWN_KEY_TEXT: u32 = 0x5A461;

/// The key records `BuildKeyNames` (0x00882680) fills through `KeyRecordMap::Add` (0x00881C70) and
/// `InputWord::ToDisplayText` (0x00881090) reads through `KeyRecordMap::Get` (0x00880FF0): one map per device (keyboard
/// 0xC3B654, mouse 0xC3B68C, axes 0xC3B6C4, numbered inputs 0xC3B6FC), each code's display name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyRecords(std::collections::HashMap<(super::word::Device, u16), Option<u32>>);

impl KeyRecords {
    /// The records as `BuildKeyNames` makes them: each named key's string id from its row of [`INPUT_MAPPINGS_TABLE`]
    /// (`strref` answers a row's [`INPUT_MAPPINGS_COLUMN`]; [`key_rows`] gives the rows), and the keyboard's code 0
    /// (`Keyboard::BUTTON_NONE`) the empty text, a record made from the empty literal at 0x00ADEF14 (0x0088B30C) with no
    /// row read. Every row is in the shipped inputmap.gda; a row the table lacked would leave the exe's string id as the
    /// read's local held it, which nothing meets, so it is left without a record here.
    pub fn build(strref: impl Fn(i32) -> Option<u32>) -> Self {
        let mut records = std::collections::HashMap::new();
        for (word, row) in key_rows() {
            if let (Some(device), Some(id)) = (word.device(), strref(row)) {
                records.insert((device, word.code()), Some(id));
            }
        }
        records.insert((super::word::Device::Keyboard, 0), None);
        Self(records)
    }

    /// A device's code's display name as a string id (`KeyRecordMap::Get` 0x00880FF0): `None` for the empty text, and
    /// for a code with no record, where the exe answers the map's head (0x00881043), whose record is never set.
    pub fn string_id(&self, device: super::word::Device, code: u16) -> Option<u32> {
        self.0.get(&(device, code)).copied().flatten()
    }
}

/// The first value of a key in a section of an ini file, as `GetPrivateProfileStringW` finds it: section and key
/// names compared without regard to case (0x008956E3), the value trimmed, and one pair of single or double quotation
/// marks around it taken off (the API's own rule: marks enclosing the string are discarded).
pub fn ini_value<'a>(ini: &'a str, section: &str, key: &str) -> Option<&'a str> {
    let mut current = "";
    ini.lines().find_map(|line| {
        let line = line.trim();
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            current = name;
            return None;
        }
        let (k, value) = line.split_once('=')?;
        (current.eq_ignore_ascii_case(section) && k.trim().eq_ignore_ascii_case(key)).then(|| unquoted(value.trim()))
    })
}

/// A value less the one pair of matching quotation marks enclosing it, single or double; itself where it has none.
fn unquoted(value: &str) -> &str {
    ['"', '\'']
        .into_iter()
        .find_map(|mark| value.strip_prefix(mark)?.strip_suffix(mark))
        .unwrap_or(value)
}

/// An ini file's text with one value written, as `WritePrivateProfileStringW` (`WriteIniString` 0x004E1CD0's call) writes
/// it: the key's line in its section (both found without regard to case) made `key=value`; a key the section lacks added
/// after the section's last line; a section the file lacks added at its end, with the key.
pub fn write_ini_value(ini: &str, section: &str, key: &str, value: &str) -> String {
    let line = format!("{key}={value}");
    let mut lines: Vec<String> = ini.lines().map(str::to_owned).collect();
    let header = |l: &str| {
        l.trim()
            .strip_prefix('[')
            .and_then(|l| l.strip_suffix(']'))
            .map(str::to_owned)
    };
    let Some(start) = lines
        .iter()
        .position(|l| header(l).is_some_and(|name| name.eq_ignore_ascii_case(section)))
    else {
        if lines.last().is_some_and(|l| !l.trim().is_empty()) {
            lines.push(String::new());
        }
        lines.push(format!("[{section}]"));
        lines.push(line);
        return lines.join(INI_LINE_END) + INI_LINE_END;
    };
    let end = lines[start + 1..]
        .iter()
        .position(|l| header(l).is_some())
        .map_or(lines.len(), |i| start + 1 + i);
    let found = lines[start + 1..end].iter().position(|l| {
        l.split_once('=')
            .is_some_and(|(k, _)| k.trim().eq_ignore_ascii_case(key))
    });
    match found {
        Some(i) => lines[start + 1 + i] = line,
        None => {
            // After the section's last line that is not blank.
            let last = lines[start + 1..end]
                .iter()
                .rposition(|l| !l.trim().is_empty())
                .map_or(start + 1, |i| start + 2 + i);
            lines.insert(last, line);
        }
    }
    lines.join(INI_LINE_END) + INI_LINE_END
}

/// The line end Windows' profile functions write.
const INI_LINE_END: &str = "\r\n";

/// The ini's section of the keys (`LoadFromConfig` 0x00895580, the literal at 0x008956E3).
pub const INI_SECTION: &str = "Key Bindings";

/// The ini's text for a slot with no key (the literal `ReadIniString` turns to an empty value, 0x00895580).
pub const UNASSIGNED: &str = "(UNASSIGNED)";

/// What `InputWord::Parse` (0x008823C0) cuts a key's text at: the wide string at 0x00B2EDA4 passed to `ECString::Split`
/// (0x0088240F), a set of one character.
const KEY_TEXT_SEPARATORS: [char; 1] = ['+'];

/// The modifier pieces `InputWord::Parse` (0x008823C0) knows, each compared with ASCII case ignored (`EqualsNoCase`
/// 0x004C0AA0) and the bit it sets: `shift` (the literal at 0x00B2ED98, 0x008824B8; 0x100000 at 0x008824DD), `control`
/// (0x00B2ED88, 0x0088252B; 0x200000 at 0x00882550), `alt` (0x00B2ED80, 0x0088259C; 0x400000 at 0x008825C1), asked in
/// that order.
const MODIFIER_NAMES: [(&str, super::word::Modifiers); 3] = [
    ("shift", super::word::Modifiers::SHIFT),
    ("control", super::word::Modifiers::CTRL),
    ("alt", super::word::Modifiers::ALT),
];

/// `InputWord::Parse` (0x008823C0): a key's text as the ini and keymap.gda write it (`Shift + Keyboard::Button_F1`) made
/// a word. The word starts as none (0x00882403). The text is cut at `+` (`ECString::Split` 0x004C4C20 at 0x0088241A,
/// an empty piece left out); no piece is no key (0x00882425, 0x00882446). Every piece but the last (the loop to
/// count - 1, 0x00882473) is cut of spaces and tabs at its ends (`ECString::Trim` 0x004C3310 with 0x00ADEE0C) and is a
/// modifier where it is one of [`MODIFIER_NAMES`], case aside; any other is passed over. The last piece (`back`
/// 0x00507730), trimmed the same way, is the key's name, looked up as it is, case and all, in the names' map
/// (`InputNames::HasName` 0x00881AA0, `WordOf` 0x008820F0; [`key_named`]): a name there is its word with the modifiers
/// (0x0088262E), one not there leaves no key, its modifiers dropped (0x00882614).
///
/// A piece of nothing but spaces and tabs makes the exe's trim throw out of the function and its caller's load; the
/// texts the game writes (`ini_text`) and the shipped keymap.gda have none, and here it is no key.
pub fn parse(text: &str) -> InputWord {
    input_word_parse(text).unwrap_or(InputWord::NONE)
}

fn input_word_parse(text: &str) -> Option<InputWord> {
    use crate::{SPACE_AND_TAB, trim};
    let pieces: Vec<&str> = text.split(KEY_TEXT_SEPARATORS).filter(|p| !p.is_empty()).collect();
    let (name, prefixes) = pieces.split_last()?;
    let mut modifiers = super::word::Modifiers::NONE;
    for piece in prefixes {
        let piece = trim(piece, &SPACE_AND_TAB)?;
        if let Some((_, modifier)) = MODIFIER_NAMES.iter().find(|(n, _)| piece.eq_ignore_ascii_case(n)) {
            modifiers |= *modifier;
        }
    }
    Some(key_named(trim(name, &SPACE_AND_TAB)?)?.with(modifiers))
}

/// The prefix `InputWord::ToIniText` (0x0088E560) writes for the Shift bit (0x0088E5C1: 0x100000), the literal at 0x00B30F44.
const INI_SHIFT: &str = "Shift + ";
/// The prefix for the Alt bit (0x0088E5DF: 0x400000), the literal at 0x00B30F34.
const INI_ALT: &str = "Alt + ";
/// The prefix for the Control bit (0x0088E5F5: 0x200000), the literal at 0x00B30F1C.
const INI_CONTROL: &str = "Control + ";

/// A word's text as the ini writes it (`InputWord::ToIniText` 0x0088E560, `SaveToConfig` 0x00895980's): empty for no word
/// (0x0088E5AA), else the modifiers as `Shift + `, `Alt + `, `Control + ` in that order (0x0088E5CF, 0x0088E5E5, 0x0088E5FB), then
/// the key's name, [`UNREGISTERED_NAME`] where there is none (`NameOf` 0x00882070). [`parse`] reads it back. Its caller is
/// `SaveToConfig` (bindings.rs's `ActionKeys::save_to_config`).
pub fn ini_text(word: InputWord) -> String {
    if word.is_none() {
        return String::new();
    }
    let modifiers = word.modifiers();
    let mut text = String::new();
    for (modifier, prefix) in [
        (super::word::Modifiers::SHIFT, INI_SHIFT),
        (super::word::Modifiers::ALT, INI_ALT),
        (super::word::Modifiers::CTRL, INI_CONTROL),
    ] {
        if modifiers.contains(modifier) {
            text.push_str(prefix);
        }
    }
    text.push_str(key_name(word));
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fixture: a scancode in no key-name table.
    const UNBOUND_CODE: u16 = 0xFFFF;

    use super::super::word::Modifiers;

    /// Fixture: F1's word, as the name map holds it.
    fn f1() -> InputWord {
        key_named("Keyboard::Button_F1").expect("F1 is a named key")
    }

    /// 0x008823C0: a name alone is its word from the name map (`WordOf` 0x008820F0, stored at 0x00882632), no modifiers.
    #[test]
    fn input_word_parse_0x008823c0_a_name_alone_is_its_word() {
        assert_eq!(parse("Keyboard::Button_F1"), f1());
        assert_eq!(parse("Keyboard::Button_F1").modifiers(), Modifiers::NONE);
        assert_eq!(parse("Keyboard::Button_A"), InputWord(0x1000001E));
    }

    /// 0x008823C0: `shift`, `control`, `alt` before the name, ASCII case aside (`EqualsNoCase` 0x004C0AA0), set 0x100000,
    /// 0x200000, 0x400000 (0x008824DD, 0x00882550, 0x008825C1), in any order, a repeat setting its bit once.
    #[test]
    fn input_word_parse_0x008823c0_modifiers_set_their_bits_case_aside() {
        assert_eq!(parse("Shift + Keyboard::Button_F1"), InputWord(f1().0 | 0x100000));
        assert_eq!(parse("CONTROL+Keyboard::Button_F1"), InputWord(f1().0 | 0x200000));
        assert_eq!(parse("aLt + Keyboard::Button_F1"), InputWord(f1().0 | 0x400000));
        let all = InputWord(f1().0 | 0x700000);
        assert_eq!(parse("Alt + shift + Control + Keyboard::Button_F1"), all);
        assert_eq!(parse("Control + Alt + Shift + Keyboard::Button_F1"), all);
        assert_eq!(
            parse("Shift + shift + Keyboard::Button_F1"),
            f1().with(Modifiers::SHIFT)
        );
    }

    /// 0x008823C0: a piece before the name that is no modifier adds nothing and the parse goes on (0x008825BF).
    #[test]
    fn input_word_parse_0x008823c0_other_prefixes_are_passed_over() {
        assert_eq!(parse("Ctrl + Keyboard::Button_F1"), f1());
        assert_eq!(parse("Meta + Shift + Keyboard::Button_F1"), f1().with(Modifiers::SHIFT));
        assert_eq!(
            parse("Keyboard::Button_A + Alt + Keyboard::Button_F1"),
            f1().with(Modifiers::ALT)
        );
    }

    /// 0x008823C0: the name is looked up as it is, case and all (the map's find, 0x00881AB8); one not there is no key, its
    /// modifiers dropped (0x00882614 skips the store of 0x00882632; the 0 of 0x00882403 stays).
    #[test]
    fn input_word_parse_0x008823c0_an_unknown_name_is_no_key_modifiers_and_all() {
        assert_eq!(parse("keyboard::button_f1"), InputWord::NONE);
        assert_eq!(parse("Shift + Keyboard::BUTTON_F1"), InputWord::NONE);
        assert_eq!(parse("Shift + Alt + NoSuchKey"), InputWord::NONE);
        assert_eq!(parse("Shift"), InputWord::NONE, "a modifier alone is the name");
    }

    /// 0x008823C0: each piece is cut of spaces and tabs at its ends (`Trim` 0x004C3310 with 0x00ADEE0C), nothing else: a
    /// carriage return or newline at the name's end stays, and the name is then none of the map's.
    #[test]
    fn input_word_parse_0x008823c0_trims_only_spaces_and_tabs() {
        assert_eq!(
            parse(" \tShift\t +\t Keyboard::Button_F1 \t"),
            f1().with(Modifiers::SHIFT)
        );
        assert_eq!(parse("Keyboard::Button_F1\r"), InputWord::NONE);
        assert_eq!(parse("Shift + Keyboard::Button_F1\n"), InputWord::NONE);
        assert_eq!(parse("Shift\r + Keyboard::Button_F1"), f1(), "not a modifier");
    }

    /// 0x008823C0 cuts at `+` (0x00B2EDA4) with `Split` 0x004C4C20, which leaves an empty piece out (0x004C4C63,
    /// 0x004C4CB2): a leading, trailing or doubled `+` adds no piece.
    #[test]
    fn input_word_parse_0x008823c0_empty_pieces_are_left_out() {
        assert_eq!(parse("+Keyboard::Button_F1"), f1());
        assert_eq!(parse("Keyboard::Button_F1+"), f1());
        assert_eq!(parse("Shift++Keyboard::Button_F1"), f1().with(Modifiers::SHIFT));
        assert_eq!(parse("Shift+Keyboard::Button_F1++"), f1().with(Modifiers::SHIFT));
    }

    /// 0x008823C0: a text of no pieces is no key (0x00882425, 0x00882446 past the parse; the 0 of 0x00882403).
    #[test]
    fn input_word_parse_0x008823c0_no_pieces_is_no_key() {
        assert_eq!(parse(""), InputWord::NONE);
        assert_eq!(parse("+"), InputWord::NONE);
        assert_eq!(parse("+++"), InputWord::NONE);
    }

    /// `BuildKeyNames` 0x00882680 adds each record under its device's map and the key's code alone (`KeyRecordMap::Add`
    /// 0x00881C70 on 0xC3B654, 0xC3B68C, 0xC3B6C4, 0xC3B6FC): the same code on two devices is two records, each from its
    /// own device's row.
    #[test]
    fn build_key_names_0x00882680_keys_records_by_device_and_code() {
        use super::super::word::Device;
        let records = KeyRecords::build(|row| u32::try_from(row).ok());
        assert_eq!(records.string_id(Device::Axis, 0), Some(2000));
        assert_eq!(records.string_id(Device::Gamepad, 0), Some(3000));
        assert_eq!(records.string_id(Device::Keyboard, 0), None, "BUTTON_NONE");
        let keyboard_0c = KEY_NAMES
            .iter()
            .find(|(_, w)| w.device() == Some(Device::Keyboard) && w.code() == 0x0C)
            .map(|(_, w)| *w)
            .expect("a keyboard key with code 0x0C");
        let keyboard_row = key_rows().find(|(w, _)| *w == keyboard_0c).map(|(_, r)| r);
        assert_eq!(
            records.string_id(Device::Keyboard, 0x0C).map(i64::from),
            keyboard_row.map(i64::from)
        );
        assert_eq!(records.string_id(Device::Mouse, 0x0C), Some(1000), "the left button");
    }

    /// 0x0088B30C: `Keyboard::BUTTON_NONE` gets a record of the empty text (the literal 0x00ADEF14), and no row is read
    /// for it.
    #[test]
    fn build_key_names_0x00882680_button_none_is_the_empty_text_without_a_row() {
        use super::super::word::Device;
        let read = std::cell::RefCell::new(Vec::new());
        let records = KeyRecords::build(|row| {
            read.borrow_mut().push(row);
            u32::try_from(row).ok()
        });
        assert_eq!(records.string_id(Device::Keyboard, 0), None);
        assert_eq!(
            read.borrow().len(),
            KEY_NAMES.len(),
            "one row per named key, none for BUTTON_NONE"
        );
        let none_with_strings = KeyRecords::build(|_| Some(7));
        assert_eq!(none_with_strings.string_id(Device::Keyboard, 0), None);
    }

    /// `InputNames::Register` 0x00882010 takes each named key's word as `MakeKeyboard` 0x00880570, `MakeMouse` 0x00880590,
    /// `MakeAxis` 0x008805B0 or `MakeNumbered` 0x008805D0 build it, no modifiers; `BUTTON_NONE` is not registered, so its
    /// name parses to no key.
    #[test]
    fn build_key_names_0x00882680_registers_each_name_with_its_bare_word() {
        use super::super::word::Device;
        for (name, word) in KEY_NAMES {
            assert_eq!(word.modifiers(), Modifiers::NONE, "{name}");
            assert_eq!(key_named(name), Some(*word), "{name}");
            let device = match name.split("::").next() {
                Some("Keyboard") => Device::Keyboard,
                Some("Mouse") => Device::Mouse,
                Some("Cursor") => Device::Axis,
                Some("Gamepad") => Device::Gamepad,
                other => panic!("{other:?}"),
            };
            assert_eq!(word.device(), Some(device), "{name}");
        }
        assert_eq!(key_named("Keyboard::BUTTON_NONE"), None);
        assert_eq!(parse("Keyboard::BUTTON_NONE"), InputWord::NONE);
    }

    /// 0x0088271E to 0x00882752: the Shift, Ctrl and Alt prefixes and "Unknown Key" are the strings 0x5A460, 0x5B226,
    /// 0x5B227 and 0x5A461.
    #[test]
    fn build_key_names_0x00882680_sets_the_prefix_and_unknown_strings() {
        assert_eq!(SHIFT_PREFIX_TEXT, 0x5A460);
        assert_eq!(CTRL_PREFIX_TEXT, 0x5B226);
        assert_eq!(ALT_PREFIX_TEXT, 0x5B227);
        assert_eq!(UNKNOWN_KEY_TEXT, 0x5A461);
    }

    /// 0x00882680: every named key has a row of its own and a record, so every name the parser knows has a display name;
    /// no two keys of a device share a row.
    #[test]
    fn build_key_names_0x00882680_gives_every_named_key_a_record() {
        let records = KeyRecords::build(|row| u32::try_from(row).ok());
        let rows: Vec<(InputWord, i32)> = key_rows().collect();
        assert_eq!(rows.len(), KEY_NAMES.len());
        let mut seen = std::collections::HashSet::new();
        for (word, row) in &rows {
            assert!(seen.insert(*row), "row {row} read twice");
            let device = word.device().expect("a device");
            assert_eq!(records.string_id(device, word.code()), u32::try_from(*row).ok());
        }
    }

    /// `InputWord::ToIniText` 0x0088E560: a word of 0 is the empty text (0x0088E59E, 0x0088E5AE).
    #[test]
    fn input_word_to_ini_text_0x0088e560_no_word_is_empty() {
        assert_eq!(ini_text(InputWord::NONE), "");
    }

    /// 0x0088E560: each modifier bit adds its own prefix and no other (Shift 0x100000 at 0x0088E5C1, Alt 0x400000 at
    /// 0x0088E5DF, Control 0x200000 at 0x0088E5F5).
    #[test]
    fn input_word_to_ini_text_0x0088e560_each_bit_adds_its_prefix() {
        let f1 = f1();
        let name = key_name(f1);
        assert_eq!(ini_text(f1), name);
        assert_eq!(ini_text(InputWord(f1.0 | 0x100000)), format!("{INI_SHIFT}{name}"));
        assert_eq!(ini_text(InputWord(f1.0 | 0x400000)), format!("{INI_ALT}{name}"));
        assert_eq!(ini_text(InputWord(f1.0 | 0x200000)), format!("{INI_CONTROL}{name}"));
    }

    /// 0x0088E560: the prefixes are tested Shift, Alt, Control, in that order whatever the bits, and the name comes after
    /// them (0x0088E633).
    #[test]
    fn input_word_to_ini_text_0x0088e560_prefixes_go_shift_alt_control() {
        let f1 = f1();
        let name = key_name(f1);
        assert_eq!(
            ini_text(f1.with(Modifiers::CTRL | Modifiers::SHIFT)),
            format!("{INI_SHIFT}{INI_CONTROL}{name}")
        );
        assert_eq!(
            ini_text(f1.with(Modifiers::CTRL | Modifiers::ALT)),
            format!("{INI_ALT}{INI_CONTROL}{name}")
        );
        assert_eq!(
            ini_text(f1.with(Modifiers::ALT | Modifiers::CTRL | Modifiers::SHIFT)),
            format!("{INI_SHIFT}{INI_ALT}{INI_CONTROL}{name}")
        );
    }

    /// 0x0088E560: the name is `NameOf` 0x00882070 of the word stripped of its modifiers (`StripModifiers` 0x008805F0,
    /// AND 0xF00FFFFF): a modified word writes its bare key's own name.
    #[test]
    fn input_word_to_ini_text_0x0088e560_names_the_bare_key() {
        let a = key_named("Keyboard::Button_A").unwrap();
        assert_eq!(ini_text(a.with(Modifiers::ALT)), format!("{INI_ALT}Keyboard::Button_A"));
        assert_eq!(key_name(a.with(Modifiers::SHIFT)), "Keyboard::Button_A");
    }

    /// 0x0088E560: a word whose bare form has no name writes its prefixes, then `NameOf`'s unregistered text (0x00B2ED38).
    #[test]
    fn input_word_to_ini_text_0x0088e560_unnamed_key_is_unregistered() {
        let unnamed = InputWord::key(UNBOUND_CODE);
        assert_eq!(ini_text(unnamed), UNREGISTERED_NAME);
        assert_eq!(
            ini_text(unnamed.with(Modifiers::SHIFT)),
            format!("{INI_SHIFT}{UNREGISTERED_NAME}")
        );
    }

    /// `ToIniText` 0x0088E560 then 0x008823C0: every combination of modifiers on a named key reads back as written.
    #[test]
    fn input_word_parse_0x008823c0_reads_back_every_ini_text() {
        for (_, word) in KEY_NAMES {
            for modifiers in Modifiers::every() {
                let w = word.with(modifiers);
                assert_eq!(parse(&ini_text(w)), w, "{}", ini_text(w));
            }
        }
    }

    /// `WriteIniString` 0x004E1CD0's write: a key found in its section without regard to case is replaced; one the section
    /// lacks goes after its last line; a section the file lacks is added; [`ini_value`] reads each back.
    #[test]
    fn write_ini_string_0x004e1cd0_replaces_adds_and_appends() {
        let ini = "[Key Bindings]\r\ntogglemap_0=Keyboard::Button_M\r\n\r\n[Other]\r\nA=1\r\n";
        let replaced = write_ini_value(ini, "key bindings", "ToggleMap_0", "Keyboard::Button_N");
        assert_eq!(
            ini_value(&replaced, INI_SECTION, "ToggleMap_0"),
            Some("Keyboard::Button_N")
        );
        assert_eq!(
            replaced.matches("ToggleMap_0").count() + replaced.matches("togglemap_0").count(),
            1
        );
        let added = write_ini_value(ini, INI_SECTION, "ToggleMap_1", UNASSIGNED);
        assert_eq!(ini_value(&added, INI_SECTION, "ToggleMap_1"), Some(UNASSIGNED));
        assert_eq!(ini_value(&added, "Other", "ToggleMap_1"), None, "in its own section");
        assert_eq!(ini_value(&added, "Other", "A"), Some("1"));
        let appended = write_ini_value("", INI_SECTION, "ToggleMap_0", "Keyboard::Button_M");
        assert_eq!(appended, "[Key Bindings]\r\nToggleMap_0=Keyboard::Button_M\r\n");
    }

    /// When a key's value in the bindings file is enclosed in one pair of single or double quotation marks, the read
    /// shall give the value without them, and a value with a mark at one end only as it stands.
    /// [IniFile::ReadIniString 0x004E1BF0 reads through GetPrivateProfileStringW, which discards enclosing marks]
    #[test]
    fn a_quoted_ini_value_is_read_without_its_marks() {
        let ini = concat!(
            "[Key Bindings]\r\n",
            "A_0=\"Keyboard::Button_M\"\r\n",
            "A_1='Keyboard::Button_N'\r\n",
            "B_0=\"Keyboard::Button_O\r\n",
        );
        assert_eq!(ini_value(ini, INI_SECTION, "A_0"), Some("Keyboard::Button_M"));
        assert_eq!(ini_value(ini, INI_SECTION, "A_1"), Some("Keyboard::Button_N"));
        assert_eq!(ini_value(ini, INI_SECTION, "B_0"), Some("\"Keyboard::Button_O"));
    }

    /// `InputWord::ToIniText` 0x0088E560: empty for no word (0x0088E5AA); Shift, Alt, Control in that order (0x0088E5CF,
    /// 0x0088E5E5, 0x0088E5FB) whatever order they are set in; then the name, or the unregistered text of `NameOf` 0x00882070
    /// (0x008820AD). What it writes [`parse`] reads back.
    #[test]
    fn input_word_to_ini_text_0x0088e560() {
        let f1 = parse("Keyboard::Button_F1");
        assert_ne!(f1, InputWord::NONE);
        assert_eq!(ini_text(InputWord::NONE), "");
        assert_eq!(ini_text(f1), "Keyboard::Button_F1");
        let all = super::super::word::Modifiers::CTRL
            | super::super::word::Modifiers::ALT
            | super::super::word::Modifiers::SHIFT;
        assert_eq!(ini_text(f1.with(all)), "Shift + Alt + Control + Keyboard::Button_F1");
        assert_eq!(
            ini_text(f1.with(super::super::word::Modifiers::CTRL)),
            "Control + Keyboard::Button_F1"
        );
        assert_eq!(parse(&ini_text(f1.with(all))), f1.with(all));
        assert_eq!(ini_text(InputWord::key(UNBOUND_CODE)), UNREGISTERED_NAME);
    }

    #[test]
    fn the_ini_value_is_found_without_regard_to_case() {
        let ini = "[Other]
A_0=x
[key bindings]
TOGGLEJOURNAL_0 = Keyboard::Button_J
ToggleMap_1=(UNASSIGNED)
ToggleMap_0=
";
        assert_eq!(
            ini_value(ini, INI_SECTION, "ToggleJournal_0"),
            Some("Keyboard::Button_J")
        );
        assert_eq!(ini_value(ini, INI_SECTION, "ToggleMap_1"), Some(UNASSIGNED));
        assert_eq!(ini_value(ini, INI_SECTION, "A_0"), None);
        assert_eq!(ini_value(ini, INI_SECTION, "ToggleMap_0"), Some(""));
    }

    /// `BuildKeyNames` 0x00882680: the row each key's name is read from, and the code its record is added under, as the
    /// function pushes them: `Keyboard::Button_0` row 1 code 0x0B (0x0088276C, 0x0088279B), F1 row 0x26 code 0x3B
    /// (0x00884CA6, 0x00884CE3), Z row 0x8A code 0x2C (0x0088B20B, 0x0088B24B), the left button row 1000 code 0x0C
    /// (0x0088B3A4, 0x0088B3E4), the wheel down row 0x3F3 code 0x17, the cursor's x row 2000 code 0 (0x0088C034,
    /// 0x0088C074), the first numbered input row 3000 code 0 (0x0088C222) and the last row 0xBDB code 0x23 (0x0088E43C,
    /// 0x0088E46D): one row for every named key, 188, as the shipped inputmap.gda has.
    #[test]
    fn build_key_names_0x00882680_reads_each_key_from_its_row() {
        use super::super::word::Device;
        let row = |name: &str| {
            let word = key_named(name).unwrap();
            key_rows().find(|(w, _)| *w == word).map(|(_, row)| row)
        };
        assert_eq!(row("Keyboard::Button_0"), Some(1));
        assert_eq!(row("Keyboard::Button_1"), Some(2));
        assert_eq!(row("Keyboard::Button_F1"), Some(0x26));
        assert_eq!(row("Keyboard::Button_Z"), Some(0x8A));
        assert_eq!(row("Mouse::LeftClick"), Some(1000));
        assert_eq!(row("Mouse::WheelDown"), Some(0x3F3));
        assert_eq!(row("Cursor::XAxis"), Some(2000));
        assert_eq!(row("Cursor::YAxis"), Some(0x7D1));
        assert_eq!(row("Gamepad::DPadUp"), Some(3000));
        assert_eq!(row("Gamepad::ThumbRY"), Some(0xBDB));
        assert_eq!(key_rows().count(), KEY_NAMES.len());
        let records = KeyRecords::build(|row| u32::try_from(row).ok());
        assert_eq!(records.string_id(Device::Keyboard, 0x3B), Some(0x26));
        assert_eq!(records.string_id(Device::Mouse, 0x0C), Some(1000));
        assert_eq!(records.string_id(Device::Axis, 0), Some(2000));
        assert_eq!(records.string_id(Device::Gamepad, 0x23), Some(0xBDB));
        assert_eq!(
            records.string_id(Device::Keyboard, 0),
            None,
            "BUTTON_NONE: the empty text, no row (0x0088B30C)"
        );
        assert_eq!(records.string_id(Device::Keyboard, UNBOUND_CODE), None, "no record");
    }

    /// `InputNames::NameOf` (0x00882070): a word found in the name map (0x0088208E) gives its own name (0x008820C8).
    #[test]
    fn name_of_0x00882070_gives_a_registered_words_name() {
        use super::super::word::mouse;
        assert_eq!(key_name(InputWord(0x1000_003B)), "Keyboard::Button_F1");
        assert_eq!(key_name(InputWord::mouse(mouse::LEFT)), "Mouse::LeftClick");
        assert_eq!(key_name(InputWord(0x4000_0023)), "Gamepad::ThumbRY");
        for (name, word) in KEY_NAMES {
            assert_eq!(key_name(*word), *name);
        }
    }

    /// `NameOf` (0x00882070): a word in no table gives the literal at 0x00B2ED38 (0x008820AD).
    #[test]
    fn name_of_0x00882070_gives_the_unregistered_text_for_an_unknown_word() {
        assert_eq!(UNREGISTERED_NAME, "---<ERROR - Unregistered value >---");
        assert_eq!(key_name(InputWord::key(UNBOUND_CODE)), UNREGISTERED_NAME);
        assert_eq!(key_name(InputWord::mouse(UNBOUND_CODE)), UNREGISTERED_NAME);
    }

    /// `NameOf` (0x00882070) looks the whole word up, device and all: the keyboard's code 0x0C and the mouse's (the left
    /// button) are different keys with different names.
    #[test]
    fn name_of_0x00882070_looks_the_word_up_with_its_device() {
        use super::super::word::mouse;
        let keyboard = key_name(InputWord::key(mouse::LEFT));
        let button = key_name(InputWord::mouse(mouse::LEFT));
        assert_ne!(keyboard, UNREGISTERED_NAME);
        assert_ne!(keyboard, button);
        assert_eq!(key_named(keyboard), Some(InputWord::key(mouse::LEFT)));
        assert_eq!(key_named(button), Some(InputWord::mouse(mouse::LEFT)));
    }

    /// The registrations of `Input::RegisterActions` (0x006E30D0) of one kind, in order.
    fn messages() -> Vec<(Action, Trigger, &'static str)> {
        REGISTRATIONS
            .iter()
            .filter_map(|r| match *r {
                Registration::Message { action, trigger, text } => Some((action, trigger, text)),
                _ => None,
            })
            .collect()
    }

    fn inputs() -> Vec<(Action, u8)> {
        REGISTRATIONS
            .iter()
            .filter_map(|r| match *r {
                Registration::Input { action, input } => Some((action, input as u8)),
                _ => None,
            })
            .collect()
    }

    fn fixed(text: &str) -> Vec<(InputWord, Trigger, bool)> {
        REGISTRATIONS
            .iter()
            .filter_map(|r| match *r {
                Registration::FixedMessage {
                    key,
                    trigger,
                    text: t,
                    any_modifiers,
                } if t == text => Some((key, trigger, any_modifiers)),
                _ => None,
            })
            .collect()
    }

    /// `RegisterActions` adds its 53 actions in this order (the `AddAction` calls 0x006E313E to 0x006E4610).
    #[test]
    fn register_actions_0x006e30d0_adds_the_53_actions_in_order() {
        let names: Vec<&str> = Action::ALL.iter().map(|a| a.name()).collect();
        let expected = [
            "SelectPartyMember1",
            "SelectPartyMember2",
            "SelectPartyMember3",
            "SelectPartyMember4",
            "SelectPartyMember1Inclusive",
            "SelectPartyMember2Inclusive",
            "SelectPartyMember3Inclusive",
            "SelectPartyMember4Inclusive",
            "ToggleFullPartySelect",
            "SwapWeaponSets",
            "ToggleCharacterRecord",
            "ToggleJournal",
            "ToggleInventory",
            "ToggleSkills",
            "ToggleSpellsTalents",
            "ToggleMap",
            "ToggleWorldMap",
            "ToggleMainMenu",
            "ToggleTactics",
            "TogglePause",
            "QuickSave",
            "QuickLoad",
            "HighlightObjects",
            "ActivateQuickslot1",
            "ActivateQuickslot2",
            "ActivateQuickslot3",
            "ActivateQuickslot4",
            "ActivateQuickslot5",
            "ActivateQuickslot6",
            "ActivateQuickslot7",
            "ActivateQuickslot8",
            "ActivateQuickslot9",
            "ActivateQuickslot10",
            "Screenshot",
            "OpenConsole",
            "HideMainInterface",
            "PanCameraUp",
            "PanCameraDown",
            "PanCameraLeft",
            "PanCameraRight",
            "RunCharacterForward",
            "RunCharacterBackward",
            "RunCharacterLeft",
            "RunCharacterRight",
            "ToggleRunWalk",
            "MoveCameraLeft",
            "MoveCameraRight",
            "PanCamera",
            "ZoomIn",
            "ZoomOut",
            "PerformPrimaryAction",
            "PerformSecondaryAction",
            "ToggleHoldParty",
        ];
        assert_eq!(names, expected);
    }

    /// The `LocString` ids pushed before each `AddAction` (0x006E3114 on); the console and the two perform actions take the
    /// empty `LocString` (0x004D1BD0 at 0x006E3E8E, 0x006E451D, 0x006E4587).
    #[test]
    fn register_actions_0x006e30d0_gives_each_action_its_description() {
        let d = |a: Action| a.description();
        assert_eq!(d(Action::SelectPartyMember1), Some(0x5B22A));
        assert_eq!(d(Action::SelectPartyMember4), Some(0x5B22D));
        assert_eq!(d(Action::SelectPartyMember1Inclusive), Some(0x5B660));
        assert_eq!(d(Action::SelectPartyMember4Inclusive), Some(0x5B663));
        assert_eq!(d(Action::ToggleFullPartySelect), Some(0x5B22E));
        assert_eq!(d(Action::ToggleSpellsTalents), Some(0x5B234));
        assert_eq!(d(Action::ToggleMap), Some(0x5B236), "0x5B235 is passed over");
        assert_eq!(d(Action::Screenshot), Some(0x5B248));
        assert_eq!(d(Action::HideMainInterface), Some(0x5B249));
        assert_eq!(d(Action::RunCharacterRight), Some(0x5B251));
        assert_eq!(d(Action::ToggleRunWalk), Some(0x5F696));
        assert_eq!(d(Action::MoveCameraLeft), Some(0x5B252));
        assert_eq!(d(Action::MoveCameraRight), Some(0x5B253));
        assert_eq!(d(Action::PanCamera), Some(0x5B254));
        assert_eq!(d(Action::ZoomIn), Some(0x5BF12));
        assert_eq!(d(Action::ZoomOut), Some(0x5BF13));
        assert_eq!(d(Action::ToggleHoldParty), Some(0x5D828));
        assert_eq!(d(Action::OpenConsole), None);
        assert_eq!(d(Action::PerformPrimaryAction), None);
        assert_eq!(d(Action::PerformSecondaryAction), None);
        // From ToggleMap to Screenshot the ids run on by one.
        let run: Vec<_> = Action::ALL[15..34].iter().map(|a| a.description()).collect();
        let expected: Vec<_> = (0x5B236..=0x5B248).map(Some).collect();
        assert_eq!(run, expected);
    }

    /// `AddAction` (0x00894530): a name already in the name map is not added again (0x00894572 `JNZ 0x00894615`), so each
    /// action is in the table once.
    #[test]
    fn add_action_0x00894530_registers_each_name_once() {
        for (i, a) in Action::ALL.iter().enumerate() {
            for b in &Action::ALL[i + 1..] {
                assert_ne!(a.name(), b.name());
                assert_ne!(a, b);
            }
        }
    }

    /// `AddAction` (0x00894530): each new action is pushed at the vector's end (0x008945C9), so the table runs in the order
    /// `RegisterActions` adds them: the first added first, the last last, ZoomIn (0x006E444A) before ZoomOut (0x006E44B9).
    #[test]
    fn add_action_0x00894530_appends_each_action_in_the_order_added() {
        assert_eq!(Action::ALL.len(), 53);
        assert_eq!(Action::ALL[0], Action::SelectPartyMember1);
        assert_eq!(Action::ALL[52], Action::ToggleHoldParty);
        let at = |a: Action| Action::ALL.iter().position(|x| *x == a).unwrap();
        assert!(at(Action::ZoomIn) < at(Action::ZoomOut));
        assert!(at(Action::PerformPrimaryAction) < at(Action::PerformSecondaryAction));
    }

    /// `AddAction` (0x00894530): the new action is built with its arguments as given (`GroupedInputs::GroupedInputs`
    /// 0x00894140, CALL at 0x008945A7): its description and its two flags are those its `RegisterActions` call passes.
    #[test]
    fn add_action_0x00894530_keeps_the_description_and_flags_given() {
        assert_eq!(Action::ZoomIn.description(), Some(0x5BF12));
        assert_eq!(Action::ZoomIn.flags(), (true, false));
        assert_eq!(Action::PerformPrimaryAction.description(), None);
        assert_eq!(Action::PerformPrimaryAction.flags(), (false, true));
        assert_eq!(Action::ToggleJournal.flags(), (false, false));
    }

    /// `AddAction`'s third argument is 1 for ZoomIn and ZoomOut only (0x006E444A, 0x006E44B9), its fourth 1 for the two
    /// perform actions only (0x006E4522, 0x006E458C).
    #[test]
    fn register_actions_0x006e30d0_sets_the_action_flags() {
        for a in Action::ALL {
            let any = matches!(a, Action::ZoomIn | Action::ZoomOut);
            let in_code = matches!(a, Action::PerformPrimaryAction | Action::PerformSecondaryAction);
            assert_eq!(a.flags(), (any, in_code), "{}", a.name());
        }
    }

    /// The 45 `AddMapping` calls (0x00894BB0): each action's message text and trigger.
    #[test]
    fn register_actions_0x006e30d0_maps_the_actions_messages() {
        let m = messages();
        assert_eq!(m.len(), 45);
        assert_eq!(m[0], (Action::OpenConsole, Trigger::Press, "OpenConsoleMessage"));
        assert_eq!(m[1], (Action::Screenshot, Trigger::Press, "TakeScreenshotMessage"));
        assert!(m.contains(&(
            Action::SelectPartyMember3,
            Trigger::Press,
            "SelectPartyMemberIndexMessage 2 0"
        )));
        assert!(m.contains(&(
            Action::SelectPartyMember2Inclusive,
            Trigger::Press,
            "SelectPartyMemberIndexMessage 1 1"
        )));
        assert!(m.contains(&(Action::ZoomIn, Trigger::Scroll, "CameraZoomInMessage")));
        assert!(m.contains(&(Action::ZoomOut, Trigger::Scroll, "CameraZoomOutMessage")));
        assert!(m.contains(&(
            Action::PerformPrimaryAction,
            Trigger::Release,
            "PerformPrimaryActionOnTargetUnderCursorMessage"
        )));
        assert!(m.contains(&(
            Action::PerformSecondaryAction,
            Trigger::Release,
            "PerformSecondaryActionOnTargetUnderCursorMessage"
        )));
        assert!(m.contains(&(Action::HighlightObjects, Trigger::Press, "EnableObjectGlowMessage")));
        assert!(m.contains(&(Action::HighlightObjects, Trigger::Release, "DisableObjectGlowMessage")));
        assert!(m.contains(&(Action::QuickSave, Trigger::Press, "SaveGameMessage -1 2")));
        assert!(m.contains(&(Action::QuickLoad, Trigger::Press, "LoadGameMessage -1 2")));
        assert_eq!(
            m.last(),
            Some(&(
                Action::ActivateQuickslot10,
                Trigger::Press,
                "InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot 10"
            ))
        );
    }

    /// The `AddInputMapping` calls (0x00894C40): the numbered input each action drives.
    #[test]
    fn register_actions_0x006e30d0_maps_the_actions_inputs() {
        assert_eq!(
            inputs(),
            vec![
                (Action::ZoomIn, 0x17),
                (Action::ZoomOut, 0x18),
                (Action::RunCharacterForward, 2),
                (Action::RunCharacterBackward, 3),
                (Action::RunCharacterLeft, 4),
                (Action::RunCharacterRight, 5),
                (Action::MoveCameraLeft, 0x1A),
                (Action::MoveCameraRight, 0x1B),
                (Action::PanCameraUp, 0x13),
                (Action::PanCameraDown, 0x14),
                (Action::PanCameraLeft, 0x15),
                (Action::PanCameraRight, 0x16),
                (Action::PanCamera, 0x10),
                (Action::HighlightObjects, 0x2C),
                (Action::HighlightObjects, 0x2D),
            ]
        );
    }

    /// The fixed mapper entries (`AddMapperEntry` 0x00892820): word, trigger, and the any-modifiers byte (`local_fcd`).
    #[test]
    fn register_actions_0x006e30d0_adds_the_fixed_message_entries() {
        assert_eq!(
            fixed("CursorMovedMessage"),
            vec![
                (InputWord(0x2000_0014), Trigger::Move, false),
                (InputWord(0x2000_0015), Trigger::Move, false)
            ]
        );
        assert_eq!(
            fixed("GUICursorScrollUpMessage"),
            vec![(InputWord(0x2000_0016), Trigger::Scroll, true)]
        );
        assert_eq!(
            fixed("GUICursorLeftButtonDblClickMessage"),
            vec![(InputWord(0x2000_000C), Trigger::DoubleClick, true)]
        );
        assert_eq!(
            fixed("NextPageMessage"),
            vec![(InputWord(0x1000_00D1), Trigger::Press, false)]
        );
        assert_eq!(
            fixed("PrevPageMessage"),
            vec![(InputWord(0x1000_00C9), Trigger::Press, false)]
        );
        let escape = (InputWord(0x1000_0001), Trigger::Press, false);
        for text in [
            "CancelAbilityTargetingMessage",
            "SkipCutsceneMessage",
            "SkipDialogMessage",
            "PopGUIScreenMessage",
            "SkipMovieMessage",
        ] {
            assert!(fixed(text).contains(&escape), "{text}");
        }
        for n in 0..6u32 {
            assert_eq!(
                fixed(&format!("SelectResponseMessage {n}")),
                vec![(InputWord(0x1000_0002 + n), Trigger::Press, false)]
            );
        }
        assert_eq!(
            fixed(" ActivateAnalogTargetModeMessage"),
            vec![(InputWord(0x4000_0009), Trigger::Release, false)],
            "the text's leading space is the exe's"
        );
        assert_eq!(
            fixed("SelectPartyMemberUnderCursorMessage 1"),
            vec![(InputWord(0x2010_000C), Trigger::Release, false)]
        );
    }

    /// The fixed bindings: `BindWithModifierVariants` (0x00892850), the chord of `BindPairWithModifierVariants`
    /// (0x00892DC0), `AddBinding` (0x008937D0) and `AddBindingPair` (0x008937F0).
    #[test]
    fn register_actions_0x006e30d0_adds_the_fixed_bindings() {
        let chords: Vec<_> = REGISTRATIONS
            .iter()
            .filter_map(|r| match *r {
                Registration::BindChord {
                    first,
                    second,
                    input,
                    any_modifiers,
                } => Some((first, second, input as u8, any_modifiers)),
                _ => None,
            })
            .collect();
        assert_eq!(
            chords,
            vec![
                (InputWord(0x2000_000C), InputWord(0x2000_000D), 6, true),
                (InputWord(0x2000_000C), InputWord(0x2000_000D), 0x20, true),
            ]
        );
        let pairs: Vec<_> = REGISTRATIONS
            .iter()
            .filter_map(|r| match *r {
                Registration::BindingPair { first, second, input } => Some((first, second, input as u8)),
                _ => None,
            })
            .collect();
        assert_eq!(pairs, vec![(InputWord(0x3000_0000), InputWord(0x3000_0001), 0x2B)]);
        assert!(REGISTRATIONS.contains(&Registration::Bind {
            key: InputWord(0x1010_0000),
            input: NumberedInput::ShowSecondaryInteraction,
            any_modifiers: false,
        }));
        assert!(REGISTRATIONS.contains(&Registration::Bind {
            key: InputWord(0x1000_001E),
            input: NumberedInput::FlyCamMoveLeft,
            any_modifiers: true,
        }));
        assert!(REGISTRATIONS.contains(&Registration::Binding {
            key: InputWord(0x4000_0020),
            input: NumberedInput::AccelerateCharacterLateral,
        }));
    }

    /// The mapper built from the registrations: Escape's press sends its five fixed texts in the order registered, and a
    /// GUI entry keyed whatever is held answers with Shift down.
    #[test]
    fn register_actions_0x006e30d0_entries_reach_the_mapper() {
        use super::super::bindings::{ActionKeys, Event, Mapper};
        use super::super::word::Modifiers;
        let mapper = Mapper::build(&ActionKeys::default());
        let escape = Event {
            word: InputWord(0x1000_0001),
            trigger: Trigger::Press,
        };
        let texts: Vec<_> = mapper.texts(escape).collect();
        assert_eq!(
            texts,
            vec![
                "CancelAbilityTargetingMessage",
                "SkipCutsceneMessage",
                "SkipDialogMessage",
                "PopGUIScreenMessage",
                "SkipMovieMessage",
            ]
        );
        let shifted = Event {
            word: InputWord(0x2000_000C).with(Modifiers::SHIFT),
            trigger: Trigger::Press,
        };
        assert!(mapper.texts(shifted).any(|t| t == "GUICursorLeftButtonDownMessage"));
    }

    /// The mapping's device (`SetMouse` for the perform actions' release, `SetKeyboard` for the others): a wheel notch
    /// cannot drive a mouse release entry, but makes a keyboard press the wheel's (`merge_event`), so it may bind ToggleMap
    /// and not PerformPrimaryAction.
    #[test]
    fn register_actions_0x006e30d0_mapping_device_rules_the_keys_taken() {
        use super::super::bindings::is_key_valid;
        use super::super::word::mouse;
        let wheel = InputWord::mouse(mouse::WHEEL_UP);
        assert!(is_key_valid(Action::ToggleMap, wheel));
        assert!(!is_key_valid(Action::PerformPrimaryAction, wheel));
    }

    /// The names 0x00895F10 registers, in its order of calls, each with the id stored to [ESP+0x8] before it.
    const REGISTERED: [(u8, &str); 76] = [
        (0, "AccelerateCharacterLateral"),
        (1, "AccelerateCharacterForward"),
        (2, "MoveCharacterForward"),
        (3, "MoveCharacterBackward"),
        (4, "MoveCharacterLeft"),
        (5, "MoveCharacterRight"),
        (6, "LookAndRunForward"),
        (7, "ControlCameraYaw"),
        (8, "ControlCameraZoom"),
        (9, "ControlCameraIncreasePitch"),
        (10, "ControlCameraDecreasePitch"),
        (11, "CameraControlMode_Yaw"),
        (12, "CameraControlMode_Pitch"),
        (13, "CameraControlMode_Zoom"),
        (14, "CameraControlMode"),
        (15, "CameraControlMode_SuppressZoom"),
        (16, "CameraPanMode"),
        (17, "CameraPanMode_Horizontal"),
        (18, "CameraPanMode_Vertical"),
        (19, "ControlCameraUp"),
        (20, "ControlCameraDown"),
        (21, "ControlCameraLeft"),
        (22, "ControlCameraRight"),
        (23, "ControlCameraZoomIn"),
        (24, "ControlCameraZoomOut"),
        (25, "FreeLookMode"),
        (26, "MoveCameraLeft"),
        (27, "MoveCameraRight"),
        (28, "FlyCam_Yaw"),
        (29, "FlyCam_Pitch"),
        (30, "FlyCam_MoveLeft"),
        (31, "FlyCam_MoveRight"),
        (32, "FlyCam_MoveForward"),
        (33, "FlyCam_MoveBackward"),
        (34, "FlyCam_MoveFast"),
        (35, "FlyCam_MoveSlow"),
        (36, "FlyCam_PanMode"),
        (37, "FlyCam_DollyMode"),
        (38, "FlyCam_LookMode"),
        (39, "FlyCam_YawRatio"),
        (40, "FlyCam_PitchRatio"),
        (41, "FlyCam_PanRatio"),
        (42, "FlyCam_ElevateRatio"),
        (43, "CursorPosition"),
        (44, "ObjectGlowEnabled"),
        (45, "DisplayHealthBarFloaties"),
        (46, "SelectionModifier"),
        (47, "ForceSelfTarget"),
        (48, "DragSelect"),
        (49, "InclusiveDragSelect"),
        (50, "ShowSecondaryInteraction"),
        (51, "AnalogScrollValue"),
        (52, "ConversationRadialSelectX"),
        (53, "ConversationRadialSelectY"),
        (57, "DisableMovement"),
        (54, "GUILeftCursorButton"),
        (55, "GUIMiddleCursorButton"),
        (56, "GUIRightCursorButton"),
        (58, "RadialPartySelectMode"),
        (59, "RadialPartySelectX"),
        (60, "RadialPartySelectY"),
        (61, "RadialTargetMode"),
        (62, "RadialTargetingXAxis"),
        (63, "RadialTargetingYAxis"),
        (64, "SelectionFilterNeutral"),
        (65, "SelectionFilterPlayer"),
        (66, "SelectionFilterParty"),
        (67, "SelectionFilterHostile"),
        (68, "SelectionFilterObjects"),
        (69, "EnableAutoTarget"),
        (70, "LinearAnalogTargetMode"),
        (71, "LinearAnalogTargetX"),
        (72, "LinearAnalogTargetY"),
        (73, "Pre_PerformAction"),
        (74, "Pre_PerformAbility"),
        (75, "Pre_Selection"),
    ];

    /// 0x00895F10: 76 inputs, ids 0 to 0x4B, each id once; `ALL` holds each at its id.
    #[test]
    fn register_input_names_0x00895f10_registers_ids_0_to_75() {
        assert_eq!(NumberedInput::ALL.len(), 76);
        for (i, input) in NumberedInput::ALL.into_iter().enumerate() {
            assert_eq!(input as usize, i);
        }
        let mut ids: Vec<u8> = REGISTERED.iter().map(|(id, _)| *id).collect();
        ids.sort_unstable();
        assert_eq!(ids, (0..76).collect::<Vec<u8>>());
    }

    /// 0x00895F10: each id has the name the exe registers for it.
    #[test]
    fn register_input_names_0x00895f10_gives_each_id_its_name() {
        for (id, name) in REGISTERED {
            assert_eq!(NumberedInput::ALL[id as usize].name(), name, "id {id}");
        }
    }

    /// 0x00896DB5..0x00896E8A: DisableMovement is registered before the GUI cursor buttons but is id 0x39; the
    /// buttons are 0x36, 0x37 and 0x38.
    #[test]
    fn register_input_names_0x00895f10_disable_movement_is_id_57_after_the_cursor_buttons() {
        assert_eq!(NumberedInput::DisableMovement as u8, 57);
        assert_eq!(NumberedInput::GUILeftCursorButton as u8, 54);
        assert_eq!(NumberedInput::GUIMiddleCursorButton as u8, 55);
        assert_eq!(NumberedInput::GUIRightCursorButton as u8, 56);
        assert_eq!(NumberedInput::ALL[57].name(), "DisableMovement");
        assert_eq!(NumberedInput::ALL[54].name(), "GUILeftCursorButton");
    }

    /// `RegisterInputName` 0x00895EB0 fills id-to-name and name-to-id: no name is shared, so a name finds its id back.
    #[test]
    fn register_input_names_0x00895f10_each_name_finds_its_id_back() {
        for input in NumberedInput::ALL {
            let found: Vec<NumberedInput> = NumberedInput::ALL
                .into_iter()
                .filter(|i| i.name() == input.name())
                .collect();
            assert_eq!(found, vec![input]);
        }
    }

    /// 0x004C4140: names are stored as written: case and underscores kept, a differently cased name matches none.
    #[test]
    fn register_input_names_0x00895f10_names_are_kept_exactly() {
        assert_eq!(NumberedInput::CameraControlModeYaw.name(), "CameraControlMode_Yaw");
        assert_eq!(NumberedInput::PreSelection.name(), "Pre_Selection");
        assert_eq!(NumberedInput::FlyCamYaw.name(), "FlyCam_Yaw");
        assert!(
            NumberedInput::ALL
                .into_iter()
                .all(|i| i.name() != "flycam_yaw" && i.name() != "FlyCamYaw")
        );
        assert!(
            NumberedInput::ALL
                .into_iter()
                .all(|i| i.name().trim() == i.name() && !i.name().is_empty())
        );
    }
}
