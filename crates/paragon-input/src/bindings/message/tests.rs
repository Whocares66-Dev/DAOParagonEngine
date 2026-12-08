use super::*;

#[test]
fn the_texts_name_their_messages() {
    assert_eq!(
        KeyMessage::from_text("SelectPartyMemberIndexMessage 2 1"),
        KeyMessage::SelectPartyMember {
            index: 2,
            inclusive: true
        }
    );
    assert_eq!(
        KeyMessage::from_text("InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot 10"),
        KeyMessage::ActivateQuickslot(10)
    );
    assert_eq!(
        KeyMessage::from_text("ToggleFullScreenGUIMessage Inventory"),
        KeyMessage::ToggleScreen("Inventory")
    );
    assert_eq!(KeyMessage::from_text("SaveGameMessage -1 2"), KeyMessage::QuickSave);
    assert_eq!(
        KeyMessage::from_text("NextPageMessage"),
        KeyMessage::Other("NextPageMessage")
    );
}

#[test]
fn message_arguments_preserve_spaces_and_arity() {
    for text in [
        "ToggleRunWalkMessage ",
        "SelectResponseMessage  1",
        "InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot 10 extra",
        "SelectPartyMemberIndexMessage 2  1",
    ] {
        assert_eq!(KeyMessage::from_text(text), KeyMessage::Other(text));
    }
    assert_eq!(
        KeyMessage::from_text("SelectPartyMemberIndexMessage 2 1 extra arguments"),
        KeyMessage::SelectPartyMember {
            index: 2,
            inclusive: true,
        }
    );
    assert_eq!(
        KeyMessage::from_text("ToggleFullScreenGUIMessage "),
        KeyMessage::ToggleScreen("")
    );
}
