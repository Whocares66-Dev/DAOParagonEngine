/// A key's message, sent when its key's event comes and the groups on let its text through
/// ([`Dispatched::messages`](super::Dispatched::messages)).
/// The text is the engine's (what the groups compare); the variants are what Paragon acts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::message::Message)]
pub enum KeyMessage {
    /// `SelectPartyMemberIndexMessage <index> <inclusive>`.
    SelectPartyMember {
        index: u8,
        inclusive: bool,
    },
    ToggleFullPartySelect,
    /// `SelectNextCharacterMessage` (true) or `SelectPreviousCharacterMessage` (false).
    SelectAdjacentCharacter(bool),
    ToggleHoldParty,
    ToggleRunWalk,
    /// `InvokeCallbackMessage Quickbar Quickbar.SwitchWeaponSet`.
    SwitchWeaponSet,
    /// `InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot <n>`, from 1.
    ActivateQuickslot(u8),
    CameraZoomIn,
    CameraZoomOut,
    UserTogglePause,
    /// `ToggleFullScreenGUIMessage <screen>`: the screen's name.
    ToggleScreen(&'static str),
    /// `CycleFullScreenGUIRightMessage` (true) or `...LeftMessage` (false): the next or previous menu of the ring.
    CycleScreen(bool),
    PerformPrimaryActionUnderCursor,
    PerformSecondaryActionUnderCursor,
    /// `PreMoveCharacterToLocationMessage`: the act button's press over bare ground.
    PreMoveCharacterToLocation,
    /// `MoveCharacterToLocationMessage`: its release.
    MoveCharacterToLocation,
    /// `SelectPartyMemberUnderCursorMessage <0|1>`, 1 adding to the selection.
    SelectPartyMemberUnderCursor {
        inclusive: bool,
    },
    SelectHostileUnderCursor,
    /// `CenterOnObjectUnderCursorMessage`: the select button's double click on a party member.
    CenterOnObjectUnderCursor,
    /// `PerformAbilityOnTargetUnderCursorMessage`: the select button's release while an ability is aimed.
    PerformAbilityOnTargetUnderCursor,
    /// `SaveGameMessage -1 2`.
    QuickSave,
    /// `LoadGameMessage -1 2`.
    QuickLoad,
    /// `EnableObjectGlowMessage` or `DisableObjectGlowMessage`.
    ObjectGlow(bool),
    /// `ShowAllGuiLabelsMessage <1|0>`.
    ShowAllGuiLabels(bool),
    ToggleMainInterface,
    TakeScreenshot,
    OpenConsole,
    SkipCutscene,
    SkipDialog,
    SkipMovie,
    /// `PopGUIScreenMessage`: the screen on top closed.
    PopGUIScreen,
    /// `CancelAbilityTargetingMessage`.
    CancelAbilityTargeting,
    /// `SelectResponseMessage <n>`, from 0.
    SelectResponse(u8),
    /// Any other message text, as the engine names it.
    Other(&'static str),
}

impl KeyMessage {
    /// The message a text names.
    pub fn from_text(text: &'static str) -> Self {
        let mut words = text.split(' ');
        let name = words.next().unwrap_or("");
        // Three arguments are enough to match any fixed-arity message. A fourth marks surplus words.
        let mut args = [""; 4];
        let mut len = 0;
        for (arg, word) in args.iter_mut().zip(words) {
            *arg = word;
            len += 1;
        }
        let args = &args[..len];
        let n = |i: usize| args.get(i).and_then(|a| a.parse::<u8>().ok());
        match (name, args) {
            ("SelectPartyMemberIndexMessage", _) => match (n(0), n(1)) {
                (Some(index), Some(inclusive)) => Self::SelectPartyMember {
                    index,
                    inclusive: inclusive != 0,
                },
                _ => Self::Other(text),
            },
            ("ToggleFullPartySelectMessage", []) => Self::ToggleFullPartySelect,
            ("SelectNextCharacterMessage", []) => Self::SelectAdjacentCharacter(true),
            ("SelectPreviousCharacterMessage", []) => Self::SelectAdjacentCharacter(false),
            ("ToggleHoldPartyMessage", []) => Self::ToggleHoldParty,
            ("ToggleRunWalkMessage", []) => Self::ToggleRunWalk,
            ("InvokeCallbackMessage", ["Quickbar", "Quickbar.SwitchWeaponSet"]) => Self::SwitchWeaponSet,
            ("InvokeCallbackMessage", ["Quickbar", "Quickbar.ActivateQuickslot", _]) => {
                n(2).map_or(Self::Other(text), Self::ActivateQuickslot)
            }
            ("CameraZoomInMessage", []) => Self::CameraZoomIn,
            ("CameraZoomOutMessage", []) => Self::CameraZoomOut,
            ("UserTogglePauseMessage", []) => Self::UserTogglePause,
            ("ToggleFullScreenGUIMessage", [screen]) => Self::ToggleScreen(screen),
            ("CycleFullScreenGUIRightMessage", []) => Self::CycleScreen(true),
            ("CycleFullScreenGUILeftMessage", []) => Self::CycleScreen(false),
            ("PerformPrimaryActionOnTargetUnderCursorMessage", []) => Self::PerformPrimaryActionUnderCursor,
            ("PerformSecondaryActionOnTargetUnderCursorMessage", []) => Self::PerformSecondaryActionUnderCursor,
            ("PreMoveCharacterToLocationMessage", []) => Self::PreMoveCharacterToLocation,
            ("MoveCharacterToLocationMessage", []) => Self::MoveCharacterToLocation,
            ("SelectPartyMemberUnderCursorMessage", [_]) => match n(0) {
                Some(inclusive) => Self::SelectPartyMemberUnderCursor {
                    inclusive: inclusive != 0,
                },
                None => Self::Other(text),
            },
            ("SelectHostileUnderCursorMessage", []) => Self::SelectHostileUnderCursor,
            ("CenterOnObjectUnderCursorMessage", []) => Self::CenterOnObjectUnderCursor,
            ("PerformAbilityOnTargetUnderCursorMessage", []) => Self::PerformAbilityOnTargetUnderCursor,
            ("SaveGameMessage", ["-1", "2"]) => Self::QuickSave,
            ("LoadGameMessage", ["-1", "2"]) => Self::QuickLoad,
            ("EnableObjectGlowMessage", []) => Self::ObjectGlow(true),
            ("DisableObjectGlowMessage", []) => Self::ObjectGlow(false),
            ("ShowAllGuiLabelsMessage", [on]) => Self::ShowAllGuiLabels(*on != "0"),
            ("ToggleMainInterfaceMessage", []) => Self::ToggleMainInterface,
            ("TakeScreenshotMessage", []) => Self::TakeScreenshot,
            ("OpenConsoleMessage", []) => Self::OpenConsole,
            ("SkipCutsceneMessage", []) => Self::SkipCutscene,
            ("SkipDialogMessage", []) => Self::SkipDialog,
            ("SkipMovieMessage", []) => Self::SkipMovie,
            ("PopGUIScreenMessage", []) => Self::PopGUIScreen,
            ("CancelAbilityTargetingMessage", []) => Self::CancelAbilityTargeting,
            ("SelectResponseMessage", [_]) => n(0).map_or(Self::Other(text), Self::SelectResponse),
            _ => Self::Other(text),
        }
    }
}

#[cfg(test)]
mod tests;
