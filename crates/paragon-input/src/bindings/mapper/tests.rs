use super::*;
use crate::bindings::{
    is_key_valid,
    tests::{modes_with, wheel_up},
};
use crate::tables::{Action, Trigger};
use crate::word::{InputWord, mouse};

/// Dispatch (0x0087D690) processes exact matches before any-modifier entries.
/// CollectMessages (0x0087C950) skips an unallowed or barred text and continues.
/// RegisterActions (0x006E30D0) maps the wheel to a fixed scroll and a GUI scroll,
/// with the default ZoomIn action added to the exact list by SetMappingValue (0x0087D5A0).
#[test]
fn collect_messages_filters_each_list_in_registration_order() {
    let mapper = Mapper::build(&ActionKeys::load(Vec::new(), None));
    let zoom = "CameraZoomInMessage";
    let gui = "GUICursorScrollUpMessage";
    let scroll = "CursorScrollUpMessage";
    let shifted = Event {
        word: InputWord::mouse(mouse::WHEEL_UP).with(Modifiers::SHIFT),
        trigger: Trigger::Scroll,
    };
    for (event, allowed, barred, expected) in [
        (wheel_up(), &[zoom, gui][..], &[][..], &[zoom, gui][..]),
        (wheel_up(), &[gui, zoom], &[], &[zoom, gui]),
        (wheel_up(), &[scroll, zoom, gui], &[scroll], &[zoom, gui]),
        (wheel_up(), &[zoom, gui], &[gui], &[zoom]),
        (shifted, &[scroll, zoom, gui], &[], &[gui]),
    ] {
        let modes = modes_with(allowed, barred);
        let got: Vec<_> = mapper.collect_messages(event, &modes).collect();
        assert_eq!(got, expected, "{event:?} {allowed:?} {barred:?}");
    }
    assert_eq!(mapper.collect_messages(wheel_up(), &InputModes::default()).count(), 0);
}

/// RegisterFactories (0x0078D1A0) has GUICursorScrollUpMessage but no CursorScrollUpMessage.
/// FromBindingText (0x007957D0) therefore fails on the exact list's first allowed entry.
/// CollectMessages (0x0087C950) breaks that list, then Dispatch (0x0087D690) visits the GUI list.
#[test]
fn unknown_binding_text_stops_only_the_current_list() {
    let mapper = Mapper::build(&ActionKeys::load(Vec::new(), None));
    let scroll = "CursorScrollUpMessage";
    let zoom = "CameraZoomInMessage";
    let gui = "GUICursorScrollUpMessage";
    for (allowed, barred, expected) in [
        (&[scroll, zoom, gui][..], &[][..], &[gui][..]),
        (&[gui, zoom, scroll], &[], &[gui]),
        (&[scroll, zoom, gui], &[gui], &[]),
        (&[scroll, gui], &[], &[gui]),
    ] {
        let modes = modes_with(allowed, barred);
        let got: Vec<_> = mapper.collect_messages(wheel_up(), &modes).collect();
        assert_eq!(got, expected, "{allowed:?} {barred:?}");
    }
}

/// `InputMapper::CollectMessages` 0x0087C950: an event with no entries collects nothing (the JZ at 0x0087C9AB),
/// whatever the groups allow.
#[test]
fn collect_messages_0x0087c950_collects_nothing_for_an_event_with_no_entries() {
    let mapper = Mapper::build(&ActionKeys::default());
    let event = Event {
        word: InputWord::key(0x58).with(Modifiers::CTRL | Modifiers::ALT),
        trigger: Trigger::Release,
    };
    let mut modes = InputModes::default();
    modes.push(crate::tables::Group::MapInputs);
    assert_eq!(mapper.collect_messages(event, &modes).count(), 0);
}

/// `RegisterActions`' fixed message registrations: (key, trigger, text, any-modifiers byte).
fn fixed_registrations() -> Vec<(InputWord, Trigger, &'static str, bool)> {
    REGISTRATIONS
        .iter()
        .filter_map(|r| match *r {
            Registration::FixedMessage {
                key,
                trigger,
                text,
                any_modifiers,
            } => Some((key, trigger, text, any_modifiers)),
            _ => None,
        })
        .collect()
}

/// `Input::AddMapperEntry` 0x00892820 hands its four arguments unchanged to `InputMapper::AddEntry` 0x0087D480 on
/// the one mapper: every fixed registration's text is sent by an event with its key and trigger.
#[test]
fn add_mapper_entry_0x00892820_adds_each_fixed_text_under_its_key_and_trigger() {
    let mapper = Mapper::build(&ActionKeys::default());
    let fixed = fixed_registrations();
    for (key, trigger, text, _) in fixed {
        let event = Event { word: key, trigger };
        assert!(mapper.texts(event).any(|t| t == text), "{text} under {:#x}", key.0);
        // Not under another trigger of the same key, unless another entry there sends the same text.
        for other in [
            Trigger::Press,
            Trigger::Release,
            Trigger::DoubleClick,
            Trigger::Scroll,
            Trigger::Move,
        ] {
            if other == trigger
                || fixed_registrations().iter().any(|&(k, t, x, _)| {
                    t == other && x == text && k.with(Modifiers::NONE) == key.with(Modifiers::NONE)
                })
            {
                continue;
            }
            assert!(
                !mapper
                    .texts(Event {
                        word: key,
                        trigger: other
                    })
                    .any(|t| t == text),
                "{text} under {other:?}"
            );
        }
    }
}

/// `Input::AddMapperEntry` 0x00892820: an entry whose any-modifiers byte is set (`AddEntry`'s +0x24, filed by the
/// bare word at +0x38) is sent whatever modifiers are held; one without it only under its key's own modifiers.
#[test]
fn add_mapper_entry_0x00892820_any_modifiers_entries_match_under_every_modifier() {
    let mapper = Mapper::build(&ActionKeys::default());
    for (key, trigger, text, _) in fixed_registrations().into_iter().filter(|r| r.3) {
        for m in Modifiers::every() {
            let event = Event {
                word: key.with(m),
                trigger,
            };
            assert!(mapper.texts(event).any(|t| t == text), "{text} under modifiers {m:?}");
        }
    }
    // Without the byte: the wheel's CursorScrollUpMessage and Page Down's NextPageMessage, keyed with no modifier.
    let wheel = InputWord(0x2000_0016);
    let page_down = InputWord(0x1000_00D1);
    for (word, trigger, text) in [
        (wheel, Trigger::Scroll, "CursorScrollUpMessage"),
        (page_down, Trigger::Press, "NextPageMessage"),
    ] {
        assert!(mapper.texts(Event { word, trigger }).any(|t| t == text), "{text}");
        for m in Modifiers::every().filter(|&m| m != Modifiers::NONE) {
            let event = Event {
                word: word.with(m),
                trigger,
            };
            assert!(!mapper.texts(event).any(|t| t == text), "{text} under modifiers {m:?}");
        }
    }
}

/// Whether the mapper sends `text` on the event.
fn sends(mapper: &Mapper, word: InputWord, trigger: Trigger, text: &str) -> bool {
    mapper.texts(Event { word, trigger }).any(|t| t == text)
}

/// `AddMapping` 0x00894BB0 makes one entry per slot (AddEntry at 0x00894BDA and 0x00894BFA, filed in +0xF0 and
/// +0x100): a key in either slot sends the mapping's text on its trigger.
#[test]
fn add_mapping_0x00894bb0_maps_the_text_under_both_keys() {
    let (first, second) = (InputWord::key(0x1E), InputWord::key(0x30));
    let mut keys = ActionKeys::default();
    assert!(keys.set_key(Action::Screenshot, 1, second).is_some());
    let mapper = Mapper::build(&keys);
    assert!(
        sends(&mapper, second, Trigger::Press, "TakeScreenshotMessage"),
        "slot 1 alone"
    );
    assert!(!sends(&mapper, first, Trigger::Press, "TakeScreenshotMessage"));
    assert!(keys.set_key(Action::Screenshot, 0, first).is_some());
    let mapper = Mapper::build(&keys);
    assert!(sends(&mapper, first, Trigger::Press, "TakeScreenshotMessage"));
    assert!(sends(&mapper, second, Trigger::Press, "TakeScreenshotMessage"));
    assert!(
        !sends(&mapper, first, Trigger::Release, "TakeScreenshotMessage"),
        "only on its trigger"
    );
}

/// The entries start with no key (0x00894BCB, 0x00894BEB): with both slots empty, nothing sends the text.
#[test]
fn add_mapping_0x00894bb0_sends_nothing_from_an_empty_slot() {
    let mapper = Mapper::build(&ActionKeys::default());
    for trigger in [Trigger::Press, Trigger::Release] {
        assert!(!sends(&mapper, InputWord::NONE, trigger, "TakeScreenshotMessage"));
    }
    for code in 0..0x100 {
        assert!(
            !sends(&mapper, InputWord::key(code), Trigger::Press, "TakeScreenshotMessage"),
            "{code:#x}"
        );
    }
}

/// Flag 0 files the entry in the exact map (+0x14; AddEntry's strip at 0x0087D4C6 not taken): only the key's own
/// modifiers send it.
#[test]
fn add_mapping_0x00894bb0_keys_the_entry_with_exactly_its_modifiers() {
    let plain = InputWord::key(0x1E);
    let ctrl = InputWord::key(0x30).with(Modifiers::CTRL);
    let mut keys = ActionKeys::default();
    assert!(keys.set_key(Action::Screenshot, 0, plain).is_some());
    assert!(keys.set_key(Action::Screenshot, 1, ctrl).is_some());
    let mapper = Mapper::build(&keys);
    assert!(sends(&mapper, plain, Trigger::Press, "TakeScreenshotMessage"));
    assert!(!sends(
        &mapper,
        plain.with(Modifiers::SHIFT),
        Trigger::Press,
        "TakeScreenshotMessage"
    ));
    assert!(sends(&mapper, ctrl, Trigger::Press, "TakeScreenshotMessage"));
    assert!(
        !sends(&mapper, InputWord::key(0x30), Trigger::Press, "TakeScreenshotMessage"),
        "Ctrl missing"
    );
    for m in Modifiers::every().filter(|&m| m != Modifiers::CTRL) {
        assert!(
            !sends(&mapper, ctrl.with(m), Trigger::Press, "TakeScreenshotMessage"),
            "{m:?}"
        );
    }
}

/// When an action is given a key, the mapper shall send the action's message on the event that key's own device
/// makes: a keyboard key given to the wheel's zoom on its press, the wheel given to a key's action on a notch, a
/// mouse button given to a key's action on its press, and never on the trigger the mapping was registered with
/// where the key cannot make it. [GroupedInputs::SetKey 0x00893A40; InputMapper::SetMappingValue 0x0087D5A0;
/// MergeEvent 0x008807E0: a keyboard key under the wheel's state 0x00880A31, a wheel code under a keyboard press
/// 0x00880AE1]
#[test]
fn an_actions_message_is_sent_on_the_event_its_keys_device_makes() {
    let (page_down, wheel, button) = (
        InputWord::key(0xD1),
        InputWord::mouse(mouse::WHEEL_UP),
        InputWord::mouse(mouse::LEFT),
    );
    let mut keys = ActionKeys::default();
    assert!(keys.set_key(Action::ZoomIn, 1, page_down).is_some());
    assert!(keys.set_key(Action::Screenshot, 0, wheel).is_some());
    assert!(keys.set_key(Action::ToggleJournal, 0, button).is_some());
    let mapper = Mapper::build(&keys);
    assert!(sends(&mapper, page_down, Trigger::Press, "CameraZoomInMessage"));
    assert!(
        !sends(&mapper, page_down, Trigger::Scroll, "CameraZoomInMessage"),
        "a keyboard key makes no wheel event"
    );
    assert!(sends(&mapper, wheel, Trigger::Scroll, "TakeScreenshotMessage"));
    assert!(
        !sends(&mapper, wheel, Trigger::Press, "TakeScreenshotMessage"),
        "the wheel makes no press"
    );
    assert!(
        sends(&mapper, button, Trigger::Press, "ToggleFullScreenGUIMessage Journal"),
        "a button keeps the key mapping's press"
    );
    assert!(!sends(
        &mapper,
        button,
        Trigger::Scroll,
        "ToggleFullScreenGUIMessage Journal"
    ));
}

/// The game's own keys: the wheel zooms on its notch and the zoom's second keys on their press.
/// [SetDefaultKeyBindings 0x006E9510; RegisterActions 0x006E30D0]
#[test]
fn the_default_zoom_keys_send_the_zoom_messages_on_their_press() {
    let mapper = Mapper::build(&ActionKeys::load(Vec::new(), None));
    assert!(sends(
        &mapper,
        InputWord::mouse(mouse::WHEEL_UP),
        Trigger::Scroll,
        "CameraZoomInMessage"
    ));
    assert!(sends(
        &mapper,
        InputWord::key(0xD1),
        Trigger::Press,
        "CameraZoomInMessage"
    ));
    assert!(sends(
        &mapper,
        InputWord::key(0xC9),
        Trigger::Press,
        "CameraZoomOutMessage"
    ));
}

/// The entry's state word (its trigger with the mapping's device) is what IsKeyValid 0x00893840 puts a key with:
/// a keyboard mapping refuses the mouse's movement, and ZoomIn's wheel mapping takes the wheel.
#[test]
fn add_mapping_0x00894bb0_state_word_decides_which_keys_the_action_takes() {
    assert!(!is_key_valid(Action::Screenshot, InputWord::mouse(mouse::MOVE_X)));
    assert!(is_key_valid(Action::Screenshot, InputWord::key(0x1E)));
    assert!(is_key_valid(Action::ZoomIn, InputWord::mouse(mouse::WHEEL_UP)));
    let mut keys = ActionKeys::default();
    assert_eq!(
        keys.set_key(Action::Screenshot, 0, InputWord::mouse(mouse::MOVE_X)),
        None
    );
    assert_eq!(keys.get(Action::Screenshot, 0), InputWord::NONE);
    assert!(
        keys.set_key(Action::ZoomIn, 0, InputWord::mouse(mouse::WHEEL_UP))
            .is_some()
    );
    let mapper = Mapper::build(&keys);
    assert!(sends(
        &mapper,
        InputWord::mouse(mouse::WHEEL_UP),
        Trigger::Scroll,
        "CameraZoomInMessage"
    ));
}

/// An action with two message mappings (HighlightObjects: press and release) has both under its key, each on its
/// own trigger.
#[test]
fn add_mapping_0x00894bb0_keeps_every_mapping_of_an_action() {
    let key = InputWord::key(0x1E);
    let mut keys = ActionKeys::default();
    assert!(keys.set_key(Action::HighlightObjects, 0, key).is_some());
    let mapper = Mapper::build(&keys);
    assert!(sends(&mapper, key, Trigger::Press, "EnableObjectGlowMessage"));
    assert!(sends(&mapper, key, Trigger::Release, "DisableObjectGlowMessage"));
    assert!(!sends(&mapper, key, Trigger::Press, "DisableObjectGlowMessage"));
    assert!(!sends(&mapper, key, Trigger::Release, "EnableObjectGlowMessage"));
}

#[test]
fn modal_custom_actions_respect_input_modes_and_gui_text_input() {
    use crate::bindings::CustomActionSpec;
    use crate::modes::Slot;
    use crate::tables::Group;

    let key = InputWord::key(0x1E);
    let event = Event {
        word: key,
        trigger: Trigger::Press,
    };
    let mut keys = ActionKeys::default();
    assert!(keys.set_key(Action::QuickSave, 0, key).is_some());
    keys.register_custom_action(CustomActionSpec {
        name: "PhotoCapture".into(),
        label: "Capture".into(),
        section: "Photo".into(),
        defaults: [key, InputWord::NONE],
        allowed_groups: vec![Group::GameModeExplore],
        keymap: Some("photo_mode".into()),
    });
    let mapper = Mapper::build(&keys);
    let mut modes = InputModes::default();
    modes.allow_text(
        Group::GameModeExplore.into(),
        &format!("{MOD_ACTION_PREFIX}PhotoCapture"),
    );
    modes.activate(Slot::GameMode, Group::GameModeExplore);
    let mut remapping = Remapping::default();

    // Keymap inactive: modal custom action does not fire; underlying vanilla binding fires.
    let inactive = mapper.dispatch(&[event], &modes, &mut remapping, &mut keys);
    assert!(inactive.custom_actions.is_empty());
    assert_eq!(inactive.messages, ["SaveGameMessage -1 2"]);

    // Keymap active and allowed: modal custom action fires and suppresses underlying vanilla binding.
    keys.set_keymap_active("photo_mode", true);
    let active = mapper.dispatch(&[event], &modes, &mut remapping, &mut keys);
    assert_eq!(active.custom_actions, ["PhotoCapture"]);
    assert!(active.messages.is_empty());

    // Focused text input (`GUITextInput`): blocks modal custom actions just like vanilla bindings.
    modes.push(Group::GUITextInput);
    let blocked = mapper.dispatch(&[event], &modes, &mut remapping, &mut keys);
    assert!(
        blocked.custom_actions.is_empty(),
        "GUITextInput must block active modal custom actions"
    );
    assert!(blocked.messages.is_empty());

    // Leaving text input restores modal dispatch.
    modes.pop(Group::GUITextInput);
    let restored = mapper.dispatch(&[event], &modes, &mut remapping, &mut keys);
    assert_eq!(restored.custom_actions, ["PhotoCapture"]);
    assert!(restored.messages.is_empty());
}

#[test]
fn active_modal_keymap_isolates_vanilla_and_other_mod_bindings_while_keeping_gui_pointer_and_toggle() {
    use crate::bindings::CustomActionSpec;
    use crate::modes::Slot;
    use crate::tables::Group;

    let inv_key = InputWord::key(0x17); // I -> Inventory
    let toggle_key = InputWord::key(0x42); // F8 -> PhotoCamToggle (same section, global)
    let other_mod_key = InputWord::key(0x14); // T -> OtherModAction (different section, global)
    let modal_key = InputWord::key(0x01); // Escape -> PhotoCamExit (modal)
    let gui_click = Event {
        word: InputWord(0x2000000C),
        trigger: Trigger::Press,
    };

    let mut keys = ActionKeys::default();
    assert!(keys.set_key(Action::ToggleInventory, 0, inv_key).is_some());
    keys.register_custom_action(CustomActionSpec {
        name: "PhotoCamToggle".into(),
        label: "Photo Cam".into(),
        section: "Photo Cam".into(),
        defaults: [toggle_key, InputWord::NONE],
        allowed_groups: vec![Group::GameModeExplore],
        keymap: None,
    });
    keys.register_custom_action(CustomActionSpec {
        name: "PhotoCamExit".into(),
        label: "Exit Photo Cam".into(),
        section: "Photo Cam".into(),
        defaults: [modal_key, InputWord::NONE],
        allowed_groups: vec![Group::GameModeExplore],
        keymap: Some("photo_cam".into()),
    });
    keys.register_custom_action(CustomActionSpec {
        name: "OtherModAction".into(),
        label: "Other Mod".into(),
        section: "Other Mod".into(),
        defaults: [other_mod_key, InputWord::NONE],
        allowed_groups: vec![Group::GameModeExplore],
        keymap: None,
    });

    let mapper = Mapper::build(&keys);
    let mut modes = InputModes::default();
    for action in ["PhotoCamToggle", "PhotoCamExit", "OtherModAction"] {
        modes.allow_text(Group::GameModeExplore.into(), &format!("{MOD_ACTION_PREFIX}{action}"));
    }
    modes.activate(Slot::GameMode, Group::GameModeExplore);
    let mut remapping = Remapping::default();

    let press = |word| Event {
        word,
        trigger: Trigger::Press,
    };

    // Modal inactive: vanilla Inventory and other mod global action both fire normally.
    assert!(
        !mapper
            .dispatch(&[press(inv_key)], &modes, &mut remapping, &mut keys)
            .messages
            .is_empty()
    );
    assert_eq!(
        mapper
            .dispatch(&[press(other_mod_key)], &modes, &mut remapping, &mut keys)
            .custom_actions,
        ["OtherModAction"]
    );

    // Modal active: fresh keymap blocks vanilla Inventory and other mods' global actions,
    // while allowing modal actions, the modal section's own toggle, and GUI pointer events.
    keys.set_keymap_active("photo_cam", true);

    let inv = mapper.dispatch(&[press(inv_key)], &modes, &mut remapping, &mut keys);
    assert!(inv.messages.is_empty(), "Inventory key must be blocked in modal keymap");
    assert!(inv.custom_actions.is_empty());

    let other = mapper.dispatch(&[press(other_mod_key)], &modes, &mut remapping, &mut keys);
    assert!(other.messages.is_empty());
    assert!(
        other.custom_actions.is_empty(),
        "other mods' global keybinds must be blocked in modal keymap"
    );

    let exit = mapper.dispatch(&[press(modal_key)], &modes, &mut remapping, &mut keys);
    assert_eq!(exit.custom_actions, ["PhotoCamExit"]);
    assert!(exit.messages.is_empty());

    let toggle = mapper.dispatch(&[press(toggle_key)], &modes, &mut remapping, &mut keys);
    assert_eq!(toggle.custom_actions, ["PhotoCamToggle"]);
    assert!(toggle.messages.is_empty());

    let click = mapper.dispatch(&[gui_click], &modes, &mut remapping, &mut keys);
    assert!(
        click.messages.contains(&"GUICursorLeftButtonDownMessage"),
        "GUI pointer messages must still pass through while modal keymap is active"
    );
}
