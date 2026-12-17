use super::*;

#[test]
fn the_texts_name_their_messages() {
    assert_eq!(
        KeyMessage::from_text("SelectPartyMemberIndexMessage 2 1").unwrap(),
        KeyMessage::SelectPartyMember {
            index: 2,
            inclusive: true
        }
    );
    assert_eq!(
        KeyMessage::from_text("InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot 10").unwrap(),
        KeyMessage::ActivateQuickslot(10)
    );
    assert_eq!(
        KeyMessage::from_text("ToggleFullScreenGUIMessage Inventory").unwrap(),
        KeyMessage::ToggleScreen("Inventory")
    );
    assert_eq!(
        KeyMessage::from_text("SaveGameMessage -1 2").unwrap(),
        KeyMessage::QuickSave
    );
    assert_eq!(
        KeyMessage::from_text("NextPageMessage").unwrap(),
        KeyMessage::Other("NextPageMessage")
    );
    // `Messages::RegisterFactories` 0x0078D1A0 files no class under these names: `FromBindingText` 0x007957D0 null.
    for text in [
        "CursorScrollUpMessage",
        "CursorScrollDownMessage",
        "StopDragSelectMessage",
    ] {
        assert_eq!(KeyMessage::from_text(text), None, "{text}");
    }
}

/// FromBindingText (0x007957D0) reads exactly the fields the class requests.
/// SelectPartyMemberIndexMessage::Read (0x0070AAA0) consumes two, ignoring surplus words.
#[test]
fn message_readers_stop_after_their_fields() {
    assert_eq!(
        KeyMessage::from_text("SelectPartyMemberIndexMessage 2 1 extra arguments").unwrap(),
        KeyMessage::SelectPartyMember {
            index: 2,
            inclusive: true,
        }
    );
    assert_eq!(
        KeyMessage::from_text("ToggleFullScreenGUIMessage ").unwrap(),
        KeyMessage::ToggleScreen("")
    );
}

/// InputStringDataStream uses formatted extraction for names (0x004EAB70), integers
/// (0x004EAC30) and booleans (0x004EAC00). InvokeCallbackMessage::Read (0x00608160)
/// consumes just three strings, leaving any trailing text unread.
#[test]
fn binding_text_skips_whitespace_and_ignores_surplus_arguments() {
    for (text, expected) in [
        ("ToggleRunWalkMessage ", KeyMessage::ToggleRunWalk),
        ("SelectResponseMessage  1", KeyMessage::SelectResponse(1)),
        (
            "InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot 10 extra",
            KeyMessage::ActivateQuickslot(10),
        ),
        (
            "SelectPartyMemberIndexMessage 2  1",
            KeyMessage::SelectPartyMember {
                index: 2,
                inclusive: true,
            },
        ),
    ] {
        assert_eq!(KeyMessage::from_text(text).unwrap(), expected, "{text:?}");
    }
}

/// `Messages::FromBindingText` reads the name past the white space before it: the gamepad's
/// `" ActivateAnalogTargetModeMessage"` (`Input::RegisterInputMessages`) is the message its handler
/// (`GameModeExplore::HandleMessage_ActivateAnalogTargetModeMessage` 0x0070D680) is named for.
#[test]
fn a_text_with_white_space_before_its_name_names_the_message() {
    assert_eq!(
        KeyMessage::from_text(" ActivateAnalogTargetModeMessage"),
        Some(KeyMessage::Other("ActivateAnalogTargetModeMessage"))
    );
}
