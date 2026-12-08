use super::*;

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

/// The mapper built from the registrations: Escape's press sends its five fixed texts in the order registered, and
/// a GUI entry keyed whatever is held answers with Shift down.
#[test]
fn register_actions_0x006e30d0_entries_reach_the_mapper() {
    use crate::bindings::{ActionKeys, Event, Mapper};
    use crate::word::Modifiers;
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
/// cannot drive a mouse release entry, but makes a keyboard press the wheel's (`merge_event`), so it may bind
/// ToggleMap and not PerformPrimaryAction.
#[test]
fn register_actions_0x006e30d0_mapping_device_rules_the_keys_taken() {
    use crate::bindings::is_key_valid;
    use crate::word::mouse;
    let wheel = InputWord::mouse(mouse::WHEEL_UP);
    assert!(is_key_valid(Action::ToggleMap, wheel));
    assert!(!is_key_valid(Action::PerformPrimaryAction, wheel));
}
