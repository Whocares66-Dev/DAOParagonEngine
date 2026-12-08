use super::{Action, NumberedInput};
use crate::word::InputWord;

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

#[cfg(test)]
mod tests;
