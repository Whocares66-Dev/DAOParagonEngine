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

/// The mapper's texts whose names the binding-text registry files no class for: `Messages::RegisterFactories`
/// (0x0078D1A0) files every other name `RegisterActions` (0x006E30D0) gives the mapper, and `DragonAgeGUISystem`
/// (0x00613B40) `InvokeCallbackMessage`.
const NO_CLASS: [&str; 3] = [
    "CursorScrollUpMessage",
    "CursorScrollDownMessage",
    "StopDragSelectMessage",
];

impl KeyMessage {
    /// `Messages::FromBindingText` (0x007957D0): the message a text names, none where the binding-text registry has no
    /// class for its name ([`NO_CLASS`]). The text is read as a formatted stream (`InputStringDataStream`, its
    /// `ReadString` 0x004EAB70 and `ReadInt32` 0x004EAC30), so runs of whitespace part the words, and each class's
    /// `Read` takes only its own fields (`SelectPartyMemberIndexMessage::Read` 0x0070AAA0 two,
    /// `InvokeCallbackMessage::Read` 0x00608160 three), leaving any later word unread.
    ///
    /// Not ported: the name's `Message` suffix put on where it lacks one (`EnsureMessageSuffix`) and a quoted word read
    /// to its closing quote (0x004EAB8B); every text the mapper files ends in `Message` and quotes nothing.
    pub fn from_text(text: &'static str) -> Option<Self> {
        // The name is read past the white space before it (`ReadString`'s skipping `>>`): the gamepad's
        // `" ActivateAnalogTargetModeMessage"` (`Input::RegisterInputMessages`) is that message, its text kept without
        // the space; the groups compare the text as registered (`InputModeGroup::AllowsText` 0x0088F1D0).
        let text = text.trim_start();
        let mut words = text.split_whitespace();
        let name = words.next().unwrap_or("");
        if NO_CLASS.contains(&name) {
            return None;
        }
        // Three arguments are the most any matched message reads.
        let mut args = [""; 3];
        let mut len = 0;
        for (arg, word) in args.iter_mut().zip(words) {
            *arg = word;
            len += 1;
        }
        let args = &args[..len];
        let n = |i: usize| args.get(i).and_then(|a| a.parse::<u8>().ok());
        Some(match (name, args) {
            ("SelectPartyMemberIndexMessage", _) => match (n(0), n(1)) {
                (Some(index), Some(inclusive)) => Self::SelectPartyMember {
                    index,
                    inclusive: inclusive != 0,
                },
                _ => Self::Other(text),
            },
            ("ToggleFullPartySelectMessage", _) => Self::ToggleFullPartySelect,
            ("SelectNextCharacterMessage", _) => Self::SelectAdjacentCharacter(true),
            ("SelectPreviousCharacterMessage", _) => Self::SelectAdjacentCharacter(false),
            ("ToggleHoldPartyMessage", _) => Self::ToggleHoldParty,
            ("ToggleRunWalkMessage", _) => Self::ToggleRunWalk,
            ("InvokeCallbackMessage", ["Quickbar", "Quickbar.SwitchWeaponSet", ..]) => Self::SwitchWeaponSet,
            ("InvokeCallbackMessage", ["Quickbar", "Quickbar.ActivateQuickslot", _, ..]) => {
                n(2).map_or(Self::Other(text), Self::ActivateQuickslot)
            }
            ("CameraZoomInMessage", _) => Self::CameraZoomIn,
            ("CameraZoomOutMessage", _) => Self::CameraZoomOut,
            ("UserTogglePauseMessage", _) => Self::UserTogglePause,
            ("ToggleFullScreenGUIMessage", _) => Self::ToggleScreen(args.first().copied().unwrap_or_default()),
            ("CycleFullScreenGUIRightMessage", _) => Self::CycleScreen(true),
            ("CycleFullScreenGUILeftMessage", _) => Self::CycleScreen(false),
            ("PerformPrimaryActionOnTargetUnderCursorMessage", _) => Self::PerformPrimaryActionUnderCursor,
            ("PerformSecondaryActionOnTargetUnderCursorMessage", _) => Self::PerformSecondaryActionUnderCursor,
            ("PreMoveCharacterToLocationMessage", _) => Self::PreMoveCharacterToLocation,
            ("MoveCharacterToLocationMessage", _) => Self::MoveCharacterToLocation,
            ("SelectPartyMemberUnderCursorMessage", [_, ..]) => match n(0) {
                Some(inclusive) => Self::SelectPartyMemberUnderCursor {
                    inclusive: inclusive != 0,
                },
                None => Self::Other(text),
            },
            ("SelectHostileUnderCursorMessage", _) => Self::SelectHostileUnderCursor,
            ("CenterOnObjectUnderCursorMessage", _) => Self::CenterOnObjectUnderCursor,
            ("PerformAbilityOnTargetUnderCursorMessage", _) => Self::PerformAbilityOnTargetUnderCursor,
            ("SaveGameMessage", ["-1", "2", ..]) => Self::QuickSave,
            ("LoadGameMessage", ["-1", "2", ..]) => Self::QuickLoad,
            ("EnableObjectGlowMessage", _) => Self::ObjectGlow(true),
            ("DisableObjectGlowMessage", _) => Self::ObjectGlow(false),
            ("ShowAllGuiLabelsMessage", [on, ..]) => Self::ShowAllGuiLabels(*on != "0"),
            ("ToggleMainInterfaceMessage", _) => Self::ToggleMainInterface,
            ("TakeScreenshotMessage", _) => Self::TakeScreenshot,
            ("OpenConsoleMessage", _) => Self::OpenConsole,
            ("SkipCutsceneMessage", _) => Self::SkipCutscene,
            ("SkipDialogMessage", _) => Self::SkipDialog,
            ("SkipMovieMessage", _) => Self::SkipMovie,
            ("PopGUIScreenMessage", _) => Self::PopGUIScreen,
            ("CancelAbilityTargetingMessage", _) => Self::CancelAbilityTargeting,
            ("SelectResponseMessage", [_, ..]) => n(0).map_or(Self::Other(text), Self::SelectResponse),
            _ => Self::Other(text),
        })
    }
}

#[cfg(test)]
mod tests;
