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
    assert_eq!(records.string_id(Device::Keyboard, 0x0C), Some(71), "minus");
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

/// BuildKeyNames (0x00882680) reads inputmap.gda rows 1..138, 1000..1011,
/// 2000..2001 and 3000..3035 exactly once. Each lookup must reach a distinct row.
#[test]
fn build_key_names_0x00882680_gives_every_named_key_a_record() {
    let records = KeyRecords::build(|row| u32::try_from(row).ok());
    let mut rows: Vec<_> = KEY_NAMES
        .iter()
        .map(|(name, word)| {
            records
                .string_id(word.device().unwrap(), word.code())
                .unwrap_or_else(|| panic!("{name}"))
        })
        .collect();
    rows.sort_unstable();
    let expected: Vec<_> = (1..=138)
        .chain(1000..=1011)
        .chain(2000..=2001)
        .chain(3000..=3035)
        .collect();
    assert_eq!(rows, expected);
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

/// NameOf (0x00882070) uses the device and code. Code 0x0C is minus on
/// the keyboard and left click on the mouse. Missing words have a fixed fallback.
#[test]
fn name_of_0x00882070_looks_up_the_whole_device_word() {
    for (word, name) in [
        (0x1000_003B, "Keyboard::Button_F1"),
        (0x1000_000C, "Keyboard::Button_Minus"),
        (0x2000_000C, "Mouse::LeftClick"),
        (0x4000_0023, "Gamepad::ThumbRY"),
        (0x1000_FFFF, "---<ERROR - Unregistered value >---"),
        (0x2000_FFFF, "---<ERROR - Unregistered value >---"),
    ] {
        assert_eq!(key_name(InputWord(word)), name, "{word:#x}");
    }
    for (name, word) in KEY_NAMES {
        assert_eq!(key_name(*word), *name);
    }
}
