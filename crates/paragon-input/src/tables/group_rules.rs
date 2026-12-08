use super::{Group, NumberedInput};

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
