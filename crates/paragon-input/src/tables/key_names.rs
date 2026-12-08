use crate::word::{Device, InputWord, Modifiers};

/// The keys' names as the ini and keymap.gda write them, and their words: the key-name tables 0x00882680 builds
/// (each word with no modifiers; `Keyboard::BUTTON_NONE` is left out, as it is from the name-to-word map the parser
/// 0x008823C0 reads). Two readers transcribed them independently and agree on all 189.
pub const KEY_NAMES: &[(&str, InputWord)] = &[
    ("Keyboard::Button_0", InputWord(0x1000000B)),
    ("Keyboard::Button_1", InputWord(0x10000002)),
    ("Keyboard::Button_2", InputWord(0x10000003)),
    ("Keyboard::Button_3", InputWord(0x10000004)),
    ("Keyboard::Button_4", InputWord(0x10000005)),
    ("Keyboard::Button_5", InputWord(0x10000006)),
    ("Keyboard::Button_6", InputWord(0x10000007)),
    ("Keyboard::Button_7", InputWord(0x10000008)),
    ("Keyboard::Button_8", InputWord(0x10000009)),
    ("Keyboard::Button_9", InputWord(0x1000000A)),
    ("Keyboard::Button_A", InputWord(0x1000001E)),
    ("Keyboard::Button_Abnt_C1", InputWord(0x10000073)),
    ("Keyboard::Button_Abnt_C2", InputWord(0x1000007E)),
    ("Keyboard::Button_Add", InputWord(0x1000004E)),
    ("Keyboard::Button_Apostrophe", InputWord(0x10000028)),
    ("Keyboard::Button_Apps", InputWord(0x100000DD)),
    ("Keyboard::Button_AT", InputWord(0x10000091)),
    ("Keyboard::Button_AX", InputWord(0x10000096)),
    ("Keyboard::Button_B", InputWord(0x10000030)),
    ("Keyboard::Button_Back", InputWord(0x1000000E)),
    ("Keyboard::Button_Backslash", InputWord(0x1000002B)),
    ("Keyboard::Button_C", InputWord(0x1000002E)),
    ("Keyboard::Button_Calculator", InputWord(0x100000A1)),
    ("Keyboard::Button_Capital", InputWord(0x1000003A)),
    ("Keyboard::Button_Colon", InputWord(0x10000092)),
    ("Keyboard::Button_Comma", InputWord(0x10000033)),
    ("Keyboard::Button_Convert", InputWord(0x10000079)),
    ("Keyboard::Button_D", InputWord(0x10000020)),
    ("Keyboard::Button_Decimal", InputWord(0x10000053)),
    ("Keyboard::Button_Delete", InputWord(0x100000D3)),
    ("Keyboard::Button_Divide", InputWord(0x100000B5)),
    ("Keyboard::Button_Down", InputWord(0x100000D0)),
    ("Keyboard::Button_E", InputWord(0x10000012)),
    ("Keyboard::Button_End", InputWord(0x100000CF)),
    ("Keyboard::Button_Equals", InputWord(0x1000000D)),
    ("Keyboard::Button_Escape", InputWord(0x10000001)),
    ("Keyboard::Button_F", InputWord(0x10000021)),
    ("Keyboard::Button_F1", InputWord(0x1000003B)),
    ("Keyboard::Button_F2", InputWord(0x1000003C)),
    ("Keyboard::Button_F3", InputWord(0x1000003D)),
    ("Keyboard::Button_F4", InputWord(0x1000003E)),
    ("Keyboard::Button_F5", InputWord(0x1000003F)),
    ("Keyboard::Button_F6", InputWord(0x10000040)),
    ("Keyboard::Button_F7", InputWord(0x10000041)),
    ("Keyboard::Button_F8", InputWord(0x10000042)),
    ("Keyboard::Button_F9", InputWord(0x10000043)),
    ("Keyboard::Button_F10", InputWord(0x10000044)),
    ("Keyboard::Button_F11", InputWord(0x10000057)),
    ("Keyboard::Button_F12", InputWord(0x10000058)),
    ("Keyboard::Button_F13", InputWord(0x10000064)),
    ("Keyboard::Button_F14", InputWord(0x10000065)),
    ("Keyboard::Button_F15", InputWord(0x10000066)),
    ("Keyboard::Button_G", InputWord(0x10000022)),
    ("Keyboard::Button_Grave", InputWord(0x10000029)),
    ("Keyboard::Button_H", InputWord(0x10000023)),
    ("Keyboard::Button_Home", InputWord(0x100000C7)),
    ("Keyboard::Button_I", InputWord(0x10000017)),
    ("Keyboard::Button_Insert", InputWord(0x100000D2)),
    ("Keyboard::Button_J", InputWord(0x10000024)),
    ("Keyboard::Button_K", InputWord(0x10000025)),
    ("Keyboard::Button_Kana", InputWord(0x10000070)),
    ("Keyboard::Button_Kanji", InputWord(0x10000094)),
    ("Keyboard::Button_L", InputWord(0x10000026)),
    ("Keyboard::Button_LBracket", InputWord(0x1000001A)),
    ("Keyboard::Button_Left", InputWord(0x100000CB)),
    ("Keyboard::Button_LWin", InputWord(0x100000DB)),
    ("Keyboard::Button_M", InputWord(0x10000032)),
    ("Keyboard::Button_Mail", InputWord(0x100000EC)),
    ("Keyboard::Button_Mediaselect", InputWord(0x100000ED)),
    ("Keyboard::Button_Mediastop", InputWord(0x100000A4)),
    ("Keyboard::Button_Minus", InputWord(0x1000000C)),
    ("Keyboard::Button_Multiply", InputWord(0x10000037)),
    ("Keyboard::Button_Mute", InputWord(0x100000A0)),
    ("Keyboard::Button_Mycomputer", InputWord(0x100000EB)),
    ("Keyboard::Button_N", InputWord(0x10000031)),
    ("Keyboard::Button_Next", InputWord(0x100000D1)),
    ("Keyboard::Button_Nexttrack", InputWord(0x10000099)),
    ("Keyboard::Button_Noconvert", InputWord(0x1000007B)),
    ("Keyboard::Button_Numlock", InputWord(0x10000045)),
    ("Keyboard::Button_NUMPAD_0", InputWord(0x10000052)),
    ("Keyboard::Button_NUMPAD_1", InputWord(0x1000004F)),
    ("Keyboard::Button_NUMPAD_2", InputWord(0x10000050)),
    ("Keyboard::Button_NUMPAD_3", InputWord(0x10000051)),
    ("Keyboard::Button_NUMPAD_4", InputWord(0x1000004B)),
    ("Keyboard::Button_NUMPAD_5", InputWord(0x1000004C)),
    ("Keyboard::Button_NUMPAD_6", InputWord(0x1000004D)),
    ("Keyboard::Button_NUMPAD_7", InputWord(0x10000047)),
    ("Keyboard::Button_NUMPAD_8", InputWord(0x10000048)),
    ("Keyboard::Button_NUMPAD_9", InputWord(0x10000049)),
    ("Keyboard::Button_NUMPAD_COMMA", InputWord(0x100000B3)),
    ("Keyboard::Button_NUMPAD_ENTER", InputWord(0x1000009C)),
    ("Keyboard::Button_NUMPAD_EQUALS", InputWord(0x1000008D)),
    ("Keyboard::Button_O", InputWord(0x10000018)),
    ("Keyboard::Button_OEM_102", InputWord(0x10000056)),
    ("Keyboard::Button_P", InputWord(0x10000019)),
    ("Keyboard::Button_Pause", InputWord(0x100000C5)),
    ("Keyboard::Button_Period", InputWord(0x10000034)),
    ("Keyboard::Button_Playpause", InputWord(0x100000A2)),
    ("Keyboard::Button_Power", InputWord(0x100000DE)),
    ("Keyboard::Button_Prevtrack", InputWord(0x10000090)),
    ("Keyboard::Button_Prior", InputWord(0x100000C9)),
    ("Keyboard::Button_Q", InputWord(0x10000010)),
    ("Keyboard::Button_R", InputWord(0x10000013)),
    ("Keyboard::Button_RBracket", InputWord(0x1000001B)),
    ("Keyboard::Button_Return", InputWord(0x1000001C)),
    ("Keyboard::Button_Right", InputWord(0x100000CD)),
    ("Keyboard::Button_RWin", InputWord(0x100000DC)),
    ("Keyboard::Button_S", InputWord(0x1000001F)),
    ("Keyboard::Button_Scroll", InputWord(0x10000046)),
    ("Keyboard::Button_Semicolon", InputWord(0x10000027)),
    ("Keyboard::Button_Slash", InputWord(0x10000035)),
    ("Keyboard::Button_Sleep", InputWord(0x100000DF)),
    ("Keyboard::Button_Space", InputWord(0x10000039)),
    ("Keyboard::Button_Stop", InputWord(0x10000095)),
    ("Keyboard::Button_Subtract", InputWord(0x1000004A)),
    ("Keyboard::Button_Sysrq", InputWord(0x100000B7)),
    ("Keyboard::Button_T", InputWord(0x10000014)),
    ("Keyboard::Button_Tab", InputWord(0x1000000F)),
    ("Keyboard::Button_U", InputWord(0x10000016)),
    ("Keyboard::Button_Underline", InputWord(0x10000093)),
    ("Keyboard::Button_Unlabeled", InputWord(0x10000097)),
    ("Keyboard::Button_Up", InputWord(0x100000C8)),
    ("Keyboard::Button_V", InputWord(0x1000002F)),
    ("Keyboard::Button_Volumedown", InputWord(0x100000AE)),
    ("Keyboard::Button_Volumeup", InputWord(0x100000B0)),
    ("Keyboard::Button_W", InputWord(0x10000011)),
    ("Keyboard::Button_Wake", InputWord(0x100000E3)),
    ("Keyboard::Button_Webback", InputWord(0x100000EA)),
    ("Keyboard::Button_Webfavorites", InputWord(0x100000E6)),
    ("Keyboard::Button_Webforward", InputWord(0x100000E9)),
    ("Keyboard::Button_Webhome", InputWord(0x100000B2)),
    ("Keyboard::Button_Webrefresh", InputWord(0x100000E7)),
    ("Keyboard::Button_Websearch", InputWord(0x100000E5)),
    ("Keyboard::Button_Webstop", InputWord(0x100000E8)),
    ("Keyboard::Button_X", InputWord(0x1000002D)),
    ("Keyboard::Button_Y", InputWord(0x10000015)),
    ("Keyboard::Button_Yen", InputWord(0x1000007D)),
    ("Keyboard::Button_Z", InputWord(0x1000002C)),
    ("Mouse::LeftClick", InputWord(0x2000000C)),
    ("Mouse::RightClick", InputWord(0x2000000D)),
    ("Mouse::MiddleClick", InputWord(0x2000000E)),
    ("Mouse::Button3", InputWord(0x2000000F)),
    ("Mouse::Button4", InputWord(0x20000010)),
    ("Mouse::Button5", InputWord(0x20000011)),
    ("Mouse::Button6", InputWord(0x20000012)),
    ("Mouse::Button7", InputWord(0x20000013)),
    ("Mouse::XAxisDelta", InputWord(0x20000014)),
    ("Mouse::YAxisDelta", InputWord(0x20000015)),
    ("Mouse::WheelUp", InputWord(0x20000016)),
    ("Mouse::WheelDown", InputWord(0x20000017)),
    ("Cursor::XAxis", InputWord(0x30000000)),
    ("Cursor::YAxis", InputWord(0x30000001)),
    ("Gamepad::DPadUp", InputWord(0x40000000)),
    ("Gamepad::DPadDown", InputWord(0x40000001)),
    ("Gamepad::DPadLeft", InputWord(0x40000002)),
    ("Gamepad::DPadRight", InputWord(0x40000003)),
    ("Gamepad::Start", InputWord(0x40000004)),
    ("Gamepad::Back", InputWord(0x40000005)),
    ("Gamepad::LeftThumb", InputWord(0x40000006)),
    ("Gamepad::RightThumb", InputWord(0x40000007)),
    ("Gamepad::LeftShoulder", InputWord(0x40000008)),
    ("Gamepad::RightShoulder", InputWord(0x40000009)),
    ("Gamepad::BottomAction", InputWord(0x4000000A)),
    ("Gamepad::RightAction", InputWord(0x4000000B)),
    ("Gamepad::LeftAction", InputWord(0x4000000C)),
    ("Gamepad::TopAction", InputWord(0x4000000D)),
    ("Gamepad::LeftThumbUp", InputWord(0x4000000E)),
    ("Gamepad::LeftThumbDown", InputWord(0x4000000F)),
    ("Gamepad::LeftThumbLeft", InputWord(0x40000010)),
    ("Gamepad::LeftThumbRight", InputWord(0x40000011)),
    ("Gamepad::LeftThumbUpLeft", InputWord(0x40000012)),
    ("Gamepad::LeftThumbUpRight", InputWord(0x40000013)),
    ("Gamepad::LeftThumbDownLeft", InputWord(0x40000014)),
    ("Gamepad::LeftThumbDownRight", InputWord(0x40000015)),
    ("Gamepad::RightThumbUp", InputWord(0x40000016)),
    ("Gamepad::RightThumbDown", InputWord(0x40000017)),
    ("Gamepad::RightThumbLeft", InputWord(0x40000018)),
    ("Gamepad::RightThumbRight", InputWord(0x40000019)),
    ("Gamepad::RightThumbUpLeft", InputWord(0x4000001A)),
    ("Gamepad::RightThumbUpRight", InputWord(0x4000001B)),
    ("Gamepad::RightThumbDownLeft", InputWord(0x4000001C)),
    ("Gamepad::RightThumbDownRight", InputWord(0x4000001D)),
    ("Gamepad::LeftTrigger", InputWord(0x4000001E)),
    ("Gamepad::RightTrigger", InputWord(0x4000001F)),
    ("Gamepad::ThumbLX", InputWord(0x40000020)),
    ("Gamepad::ThumbLY", InputWord(0x40000021)),
    ("Gamepad::ThumbRX", InputWord(0x40000022)),
    ("Gamepad::ThumbRY", InputWord(0x40000023)),
];

/// The word a key's name stands for (the name-to-word map 0x008823C0 looks the last piece up in, case and all).
pub fn key_named(name: &str) -> Option<InputWord> {
    KEY_NAMES.iter().find(|(n, _)| *n == name).map(|(_, w)| *w)
}

/// The text `InputNames::NameOf` (0x00882070) gives a word that is in no name table (the literal at 0x00B2ED38).
pub const UNREGISTERED_NAME: &str = "---<ERROR - Unregistered value >---";

/// A word's key name, as the map the names are kept in answers it (0x00882070): the word looked up as given
/// (0x0088208E), and [`UNREGISTERED_NAME`] where it is not there (0x008820AD). Its caller, the ini writer (0x0088E560,
/// [`ini_text`](super::ini_text)), strips the modifiers first; this does too, since nothing else asks.
pub fn key_name(word: InputWord) -> &'static str {
    let bare = word.with(Modifiers::NONE);
    KEY_NAMES
        .iter()
        .find(|(_, w)| *w == bare)
        .map_or(UNREGISTERED_NAME, |(n, _)| *n)
}

/// The data table `BuildKeyNames` (0x00882680) reads each key's display name from: worksheet 0x10B (m2da_base's
/// `InputMappings`, inputmap.gda), pushed at 0x008826C7.
pub const INPUT_MAPPINGS_TABLE: i32 = 0x10B;

/// The table's column of the names' string ids: the literal at 0x00B30F0C, whose index 0x004C1150 finds (0x008826EF);
/// the table's one column besides its IDs.
pub const INPUT_MAPPINGS_COLUMN: &str = "StrRef";

/// The row ID `BuildKeyNames` reads a device's first key from; each key after it in [`KEY_NAMES`] (the order the
/// function walks them, with the same codes) reads the next ID. Keyboard 1 (EBX at 0x00882719, read at 0x0088276C, then
/// 2 at 0x00882861 up to 0x8A at 0x0088B20B), mouse 1000 (0x0088B3A4 to 0x3F3), the axes 2000 (0x0088C034, 0x7D1), the
/// numbered inputs 3000 (0x0088C222 to 0xBDB at 0x0088E43C).
const fn first_key_row(device: Device) -> i32 {
    match device {
        Device::Keyboard => 1,
        Device::Mouse => 1000,
        Device::Axis => 2000,
        Device::Gamepad => 3000,
    }
}

/// Each named key and the row of [`INPUT_MAPPINGS_TABLE`] `BuildKeyNames` reads its display name from (the IDs of
/// `first_key_row`).
pub fn key_rows() -> impl Iterator<Item = (InputWord, i32)> {
    KEY_NAMES.iter().enumerate().filter_map(|(i, &(_, word))| {
        let device = word.device()?;
        let earlier = KEY_NAMES[..i].iter().filter(|(_, w)| w.device() == Some(device));
        Some((word, first_key_row(device) + i32::try_from(earlier.count()).ok()?))
    })
}

/// `Shift + `: the string at 0xC3B734 that `BuildKeyNames` sets (0x0088271E) and `InputWord::ToDisplayText` puts before
/// a word with Shift (0x00881218).
pub const SHIFT_PREFIX_TEXT: u32 = 0x5A460;
/// `Ctrl + `: the string at 0xC3B75C (set at 0x00882734, put before a word with Ctrl at 0x00881296).
pub const CTRL_PREFIX_TEXT: u32 = 0x5B226;
/// `Alt + `: the string at 0xC3B784 (set at 0x00882743, put before a word with Alt at 0x00881257).
pub const ALT_PREFIX_TEXT: u32 = 0x5B227;
/// `Unknown Key`: the string at 0xC3B7AC (set at 0x00882752), `ToDisplayText`'s text where it found none (0x008811F2).
pub const UNKNOWN_KEY_TEXT: u32 = 0x5A461;

/// The key records `BuildKeyNames` (0x00882680) fills through `KeyRecordMap::Add` (0x00881C70) and
/// `InputWord::ToDisplayText` (0x00881090) reads through `KeyRecordMap::Get` (0x00880FF0): one map per device (keyboard
/// 0xC3B654, mouse 0xC3B68C, axes 0xC3B6C4, numbered inputs 0xC3B6FC), each code's display name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyRecords(std::collections::HashMap<(Device, u16), Option<u32>>);

impl KeyRecords {
    /// The records as `BuildKeyNames` makes them: each named key's string id from its row of [`INPUT_MAPPINGS_TABLE`]
    /// (`strref` answers a row's [`INPUT_MAPPINGS_COLUMN`]; [`key_rows`] gives the rows), and the keyboard's code 0
    /// (`Keyboard::BUTTON_NONE`) the empty text, a record made from the empty literal at 0x00ADEF14 (0x0088B30C) with
    /// no row read. Every row is in the shipped inputmap.gda; a row the table lacked would leave the exe's string id as
    /// the read's local held it, which nothing meets, so it is left without a record here.
    pub fn build(strref: impl Fn(i32) -> Option<u32>) -> Self {
        let mut records = std::collections::HashMap::new();
        for (word, row) in key_rows() {
            if let (Some(device), Some(id)) = (word.device(), strref(row)) {
                records.insert((device, word.code()), Some(id));
            }
        }
        records.insert((Device::Keyboard, 0), None);
        Self(records)
    }

    /// A device's code's display name as a string id (`KeyRecordMap::Get` 0x00880FF0): `None` for the empty text, and
    /// for a code with no record, where the exe answers the map's head (0x00881043), whose record is never set.
    pub fn string_id(&self, device: Device, code: u16) -> Option<u32> {
        self.0.get(&(device, code)).copied().flatten()
    }
}

#[cfg(test)]
mod tests;
