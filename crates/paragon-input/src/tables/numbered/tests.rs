use super::*;

/// RegisterInputNames (0x00895F10) assigns the ids consumed by RegisterInputMessages
/// (0x006DC900). DisableMovement is registered before the GUI buttons but has the higher id.
#[test]
fn the_gui_buttons_and_movement_gate_use_their_registered_ids() {
    use NumberedInput::*;
    for (id, input) in [
        (0x2B, CursorPosition),
        (0x39, DisableMovement),
        (0x36, GUILeftCursorButton),
        (0x37, GUIMiddleCursorButton),
        (0x38, GUIRightCursorButton),
        (0x4A, PrePerformAbility),
        (0x4B, PreSelection),
    ] {
        assert_eq!(input as u8, id, "{input:?}");
    }
}
