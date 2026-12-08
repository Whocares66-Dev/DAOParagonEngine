use super::*;
use crate::bindings::{
    is_key_valid,
    tests::{modes_with, wheel_up},
};
use crate::tables::{Action, Trigger};
use crate::word::{InputWord, mouse};

/// `InputMapper::CollectMessages` 0x0087C950: every text the groups on allow is collected (`AllowsText` 0x0088F430
/// true at 0x0087CA39, appended at 0x0087CA76).
#[test]
fn collect_messages_0x0087c950_keeps_the_allowed_texts() {
    let mapper = Mapper::build(&ActionKeys::load(Vec::new(), None));
    let texts: Vec<_> = mapper.texts(wheel_up()).collect();
    assert!(texts.len() >= 2, "the fixture's event has several texts: {texts:?}");
    let modes = modes_with(&texts, &[]);
    let got: Vec<_> = mapper.collect_messages(wheel_up(), &modes).collect();
    assert_eq!(got, texts);
}

/// `InputMapper::CollectMessages` 0x0087C950: a barred text, or one no group on allows, is dropped and the walk
/// goes on (the JZ at 0x0087CA39 to the next entry, 0x0087CA9F): the texts after it are still collected.
#[test]
fn collect_messages_0x0087c950_passes_over_a_barred_text_and_goes_on() {
    let mapper = Mapper::build(&ActionKeys::load(Vec::new(), None));
    let texts: Vec<_> = mapper.texts(wheel_up()).collect();
    assert!(texts.len() >= 2, "the fixture's event has several texts: {texts:?}");
    // The first barred, the rest allowed.
    let barred = modes_with(&texts, &texts[..1]);
    let got: Vec<_> = mapper.collect_messages(wheel_up(), &barred).collect();
    assert_eq!(got, texts[1..]);
    // The first allowed by no group on.
    let unallowed = modes_with(&texts[1..], &[]);
    let got: Vec<_> = mapper.collect_messages(wheel_up(), &unallowed).collect();
    assert_eq!(got, texts[1..]);
    // No group on: nothing.
    assert_eq!(mapper.collect_messages(wheel_up(), &InputModes::default()).count(), 0);
}

/// `InputMapper::CollectMessages` 0x0087C950 walks the entries front to back and appends each kept text, so the
/// collected texts keep the entries' order with the dropped ones taken out.
#[test]
fn collect_messages_0x0087c950_keeps_the_entries_order() {
    let mapper = Mapper::build(&ActionKeys::load(Vec::new(), None));
    let texts: Vec<_> = mapper.texts(wheel_up()).collect();
    assert!(texts.len() >= 2, "the fixture's event has several texts: {texts:?}");
    // Allowed in the reverse order: the output is still the entries'.
    let reversed: Vec<_> = texts.iter().rev().copied().collect();
    let modes = modes_with(&reversed, &[]);
    let got: Vec<_> = mapper.collect_messages(wheel_up(), &modes).collect();
    assert_eq!(got, texts);
    // The last dropped: the others in their order.
    let last = texts.len() - 1;
    let modes = modes_with(&texts, &texts[last..]);
    let got: Vec<_> = mapper.collect_messages(wheel_up(), &modes).collect();
    assert_eq!(got, texts[..last]);
}

/// `InputMapper::Dispatch` 0x0087D690 hands `CollectMessages` the word's list with its modifiers first
/// (0x0087D7CF), then the word's without (0x0087D8A6), into one output: the wheel's fixed `CursorScrollUpMessage`
/// (keyed with no modifier) comes before the any-modifier `GUICursorScrollUpMessage`, and a word that carried Shift
/// would find only the second list's entries (the wheel's own events never carry one: [`Event::wheel`]).
#[test]
fn collect_messages_0x0087c950_takes_the_exact_list_then_the_any_modifier_list() {
    let mapper = Mapper::build(&ActionKeys::default());
    let modes = modes_with(&["CursorScrollUpMessage", "GUICursorScrollUpMessage"], &[]);
    let got: Vec<_> = mapper.collect_messages(wheel_up(), &modes).collect();
    assert_eq!(got, ["CursorScrollUpMessage", "GUICursorScrollUpMessage"]);
    let shifted = Event {
        word: InputWord::mouse(mouse::WHEEL_UP).with(Modifiers::SHIFT),
        trigger: Trigger::Scroll,
    };
    let got: Vec<_> = mapper.collect_messages(shifted, &modes).collect();
    assert_eq!(got, ["GUICursorScrollUpMessage"]);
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
    assert_eq!(mapper.texts(event).count(), 0, "the fixture's event has no entries");
    let modes = modes_with(&["CursorScrollUpMessage"], &[]);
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
    assert!(!fixed.is_empty());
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
    for (key, trigger, text, any) in fixed_registrations().into_iter().filter(|r| r.3) {
        assert!(any);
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

/// `Input::AddMapperEntry` 0x00892820: each call appends to its event's list, so the texts of one event come out in
/// the order `RegisterActions` added them (Escape's five, the order of the calls in 0x006E30D0).
#[test]
fn add_mapper_entry_0x00892820_keeps_the_order_entries_were_added() {
    let mapper = Mapper::build(&ActionKeys::default());
    let fixed = fixed_registrations();
    let escape = Event {
        word: InputWord(0x1000_0001),
        trigger: Trigger::Press,
    };
    let added: Vec<_> = fixed
        .iter()
        .filter(|&&(k, t, _, any)| !any && k == escape.word && t == escape.trigger)
        .map(|r| r.2)
        .collect();
    assert!(added.len() >= 2, "the fixture's event has several entries: {added:?}");
    let got: Vec<_> = mapper.texts(escape).filter(|t| added.contains(t)).collect();
    assert_eq!(got, added);
    // Every event in the table: its exact entries in the order added, then its any-modifier ones in the order
    // added.
    for &(key, trigger, _, _) in &fixed {
        let event = Event { word: key, trigger };
        let mut expected: Vec<_> = fixed
            .iter()
            .filter(|&&(k, t, _, any)| !any && k == key && t == trigger)
            .map(|r| r.2)
            .collect();
        expected.extend(
            fixed
                .iter()
                .filter(|&&(k, t, _, any)| any && k.with(Modifiers::NONE) == key.with(Modifiers::NONE) && t == trigger)
                .map(|r| r.2),
        );
        let got: Vec<_> = mapper.texts(event).collect();
        assert_eq!(got, expected, "{:#x} {trigger:?}", key.0);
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
