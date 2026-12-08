use super::*;
use crate::tables::parse;

/// Fixture: a scancode in no key-name table.
const UNBOUND_CODE: u16 = 0xFFFF;

/// `BuildKeyNames` 0x00882680 adds each record under its device's map and the key's code alone (`KeyRecordMap::Add`
/// 0x00881C70 on 0xC3B654, 0xC3B68C, 0xC3B6C4, 0xC3B6FC): the same code on two devices is two records, each from
/// its own device's row.
#[test]
fn build_key_names_0x00882680_keys_records_by_device_and_code() {
    use crate::word::Device;
    let records = KeyRecords::build(|row| u32::try_from(row).ok());
    assert_eq!(records.string_id(Device::Axis, 0), Some(2000));
    assert_eq!(records.string_id(Device::Gamepad, 0), Some(3000));
    assert_eq!(records.string_id(Device::Keyboard, 0), None, "BUTTON_NONE");
    let keyboard_0c = KEY_NAMES
        .iter()
        .find(|(_, w)| w.device() == Some(Device::Keyboard) && w.code() == 0x0C)
        .map(|(_, w)| *w)
        .expect("a keyboard key with code 0x0C");
    let keyboard_row = key_rows().find(|(w, _)| *w == keyboard_0c).map(|(_, r)| r);
    assert_eq!(
        records.string_id(Device::Keyboard, 0x0C).map(i64::from),
        keyboard_row.map(i64::from)
    );
    assert_eq!(records.string_id(Device::Mouse, 0x0C), Some(1000), "the left button");
}

/// 0x0088B30C: `Keyboard::BUTTON_NONE` gets a record of the empty text (the literal 0x00ADEF14), and no row is read
/// for it.
#[test]
fn build_key_names_0x00882680_button_none_is_the_empty_text_without_a_row() {
    use crate::word::Device;
    let read = std::cell::RefCell::new(Vec::new());
    let records = KeyRecords::build(|row| {
        read.borrow_mut().push(row);
        u32::try_from(row).ok()
    });
    assert_eq!(records.string_id(Device::Keyboard, 0), None);
    assert_eq!(
        read.borrow().len(),
        KEY_NAMES.len(),
        "one row per named key, none for BUTTON_NONE"
    );
    let none_with_strings = KeyRecords::build(|_| Some(7));
    assert_eq!(none_with_strings.string_id(Device::Keyboard, 0), None);
}

/// `InputNames::Register` 0x00882010 takes each named key's word as `MakeKeyboard` 0x00880570, `MakeMouse`
/// 0x00880590, `MakeAxis` 0x008805B0 or `MakeNumbered` 0x008805D0 build it, no modifiers; `BUTTON_NONE` is not
/// registered, so its name parses to no key.
#[test]
fn build_key_names_0x00882680_registers_each_name_with_its_bare_word() {
    use crate::word::Device;
    for (name, word) in KEY_NAMES {
        assert_eq!(word.modifiers(), Modifiers::NONE, "{name}");
        assert_eq!(key_named(name), Some(*word), "{name}");
        let device = match name.split("::").next() {
            Some("Keyboard") => Device::Keyboard,
            Some("Mouse") => Device::Mouse,
            Some("Cursor") => Device::Axis,
            Some("Gamepad") => Device::Gamepad,
            other => panic!("{other:?}"),
        };
        assert_eq!(word.device(), Some(device), "{name}");
    }
    assert_eq!(key_named("Keyboard::BUTTON_NONE"), None);
    assert_eq!(parse("Keyboard::BUTTON_NONE"), InputWord::NONE);
}

/// 0x0088271E to 0x00882752: the Shift, Ctrl and Alt prefixes and "Unknown Key" are the strings 0x5A460, 0x5B226,
/// 0x5B227 and 0x5A461.
#[test]
fn build_key_names_0x00882680_sets_the_prefix_and_unknown_strings() {
    assert_eq!(SHIFT_PREFIX_TEXT, 0x5A460);
    assert_eq!(CTRL_PREFIX_TEXT, 0x5B226);
    assert_eq!(ALT_PREFIX_TEXT, 0x5B227);
    assert_eq!(UNKNOWN_KEY_TEXT, 0x5A461);
}

/// 0x00882680: every named key has a row of its own and a record, so every name the parser knows has a display
/// name; no two keys of a device share a row.
#[test]
fn build_key_names_0x00882680_gives_every_named_key_a_record() {
    let records = KeyRecords::build(|row| u32::try_from(row).ok());
    let rows: Vec<(InputWord, i32)> = key_rows().collect();
    assert_eq!(rows.len(), KEY_NAMES.len());
    let mut seen = std::collections::HashSet::new();
    for (word, row) in &rows {
        assert!(seen.insert(*row), "row {row} read twice");
        let device = word.device().expect("a device");
        assert_eq!(records.string_id(device, word.code()), u32::try_from(*row).ok());
    }
}

/// `BuildKeyNames` 0x00882680: the row each key's name is read from, and the code its record is added under, as the
/// function pushes them: `Keyboard::Button_0` row 1 code 0x0B (0x0088276C, 0x0088279B), F1 row 0x26 code 0x3B
/// (0x00884CA6, 0x00884CE3), Z row 0x8A code 0x2C (0x0088B20B, 0x0088B24B), the left button row 1000 code 0x0C
/// (0x0088B3A4, 0x0088B3E4), the wheel down row 0x3F3 code 0x17, the cursor's x row 2000 code 0 (0x0088C034,
/// 0x0088C074), the first numbered input row 3000 code 0 (0x0088C222) and the last row 0xBDB code 0x23 (0x0088E43C,
/// 0x0088E46D): one row for every named key, 188, as the shipped inputmap.gda has.
#[test]
fn build_key_names_0x00882680_reads_each_key_from_its_row() {
    use crate::word::Device;
    let row = |name: &str| {
        let word = key_named(name).unwrap();
        key_rows().find(|(w, _)| *w == word).map(|(_, row)| row)
    };
    assert_eq!(row("Keyboard::Button_0"), Some(1));
    assert_eq!(row("Keyboard::Button_1"), Some(2));
    assert_eq!(row("Keyboard::Button_F1"), Some(0x26));
    assert_eq!(row("Keyboard::Button_Z"), Some(0x8A));
    assert_eq!(row("Mouse::LeftClick"), Some(1000));
    assert_eq!(row("Mouse::WheelDown"), Some(0x3F3));
    assert_eq!(row("Cursor::XAxis"), Some(2000));
    assert_eq!(row("Cursor::YAxis"), Some(0x7D1));
    assert_eq!(row("Gamepad::DPadUp"), Some(3000));
    assert_eq!(row("Gamepad::ThumbRY"), Some(0xBDB));
    assert_eq!(key_rows().count(), KEY_NAMES.len());
    let records = KeyRecords::build(|row| u32::try_from(row).ok());
    assert_eq!(records.string_id(Device::Keyboard, 0x3B), Some(0x26));
    assert_eq!(records.string_id(Device::Mouse, 0x0C), Some(1000));
    assert_eq!(records.string_id(Device::Axis, 0), Some(2000));
    assert_eq!(records.string_id(Device::Gamepad, 0x23), Some(0xBDB));
    assert_eq!(
        records.string_id(Device::Keyboard, 0),
        None,
        "BUTTON_NONE: the empty text, no row (0x0088B30C)"
    );
    assert_eq!(records.string_id(Device::Keyboard, UNBOUND_CODE), None, "no record");
}

/// `InputNames::NameOf` (0x00882070): a word found in the name map (0x0088208E) gives its own name (0x008820C8).
#[test]
fn name_of_0x00882070_gives_a_registered_words_name() {
    use crate::word::mouse;
    assert_eq!(key_name(InputWord(0x1000_003B)), "Keyboard::Button_F1");
    assert_eq!(key_name(InputWord::mouse(mouse::LEFT)), "Mouse::LeftClick");
    assert_eq!(key_name(InputWord(0x4000_0023)), "Gamepad::ThumbRY");
    for (name, word) in KEY_NAMES {
        assert_eq!(key_name(*word), *name);
    }
}

/// `NameOf` (0x00882070): a word in no table gives the literal at 0x00B2ED38 (0x008820AD).
#[test]
fn name_of_0x00882070_gives_the_unregistered_text_for_an_unknown_word() {
    assert_eq!(UNREGISTERED_NAME, "---<ERROR - Unregistered value >---");
    assert_eq!(key_name(InputWord::key(UNBOUND_CODE)), UNREGISTERED_NAME);
    assert_eq!(key_name(InputWord::mouse(UNBOUND_CODE)), UNREGISTERED_NAME);
}

/// `NameOf` (0x00882070) looks the whole word up, device and all: the keyboard's code 0x0C and the mouse's (the
/// left button) are different keys with different names.
#[test]
fn name_of_0x00882070_looks_the_word_up_with_its_device() {
    use crate::word::mouse;
    let keyboard = key_name(InputWord::key(mouse::LEFT));
    let button = key_name(InputWord::mouse(mouse::LEFT));
    assert_ne!(keyboard, UNREGISTERED_NAME);
    assert_ne!(keyboard, button);
    assert_eq!(key_named(keyboard), Some(InputWord::key(mouse::LEFT)));
    assert_eq!(key_named(button), Some(InputWord::mouse(mouse::LEFT)));
}
