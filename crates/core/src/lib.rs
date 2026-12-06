//! The game's logic with no dependencies (#392): every rule that needs no Bevy type, device or file, ported from the
//! exe's functions and tested alone. One folder a subsystem, named as the exe's ledger names them
//! (dev/exe_ledger.csv); an item is named by its path, and nothing is re-exported here.
//!
//! - [`scripting`]: the script virtual machine (compiled `.ncs` scripts run as the engine runs them) and the
//!   engine's side of the script commands.
//! - [`world`]: the script world: areas, objects, creatures, plots, properties, saves.
//! - [`game`]: combat, items, effects, the party, commands and what carries them out.
//! - [`ai`]: movement, the walk grid's paths, the AI's time slice.
//! - [`animation`], [`audio`], [`camera`], [`conversation`], [`input`], [`gui`], [`game_modes`]: each subsystem's
//!   rules, the app playing what they decide.
//! - [`rendering`], [`physics`], [`video`]: what the renderer, the physics scene and the movie player are told.
//! - [`save`]: saving and loading a game: the asks, the save's and the load's order of steps, the marks the holders
//!   read.
//! - [`tables`]: the game's data tables, each column a rule reads declared once.
//! - [`app`], [`frame`]: the application's own state, and the frame's order.
//! - [`math`], [`random`], [`msvc_sort`]: the exe's own arithmetic, random numbers and sort, kept exact.
//!
//! The table numbers the rules read and the engine's string helpers follow the modules, at the root.
//!
//! # Contract tests
//!
//! Each subsystem's `contract_tests` states its requirements as tests. Each requirement is one sentence, `[scope]
//! [condition] the <component> shall <timing> <response>.`, with the exe functions it stands for in brackets at its
//! end. The timing is one of: `immediately` (inside the call, before it returns), `at the next update`, `within N
//! updates` or `within N ms`, `for`, `until`, `before`, `after`, `never`, `in this order`; a continuous value carries
//! its tolerance. Several cases of one requirement are one test with a named case table. Timings over updates are
//! asserted with `test_support::trace`. A test that states Paragon's own side of an item of an area's open list begins
//! "Open item N:". A sentence that states what nothing outside the area can observe begins its evidence bracket with
//! `internal;`. The flows' requirements (`flows::contract_tests`) span areas and have a form of their own.

pub mod ai;
pub mod animation;
pub mod app;
pub mod audio;
pub mod camera;
pub mod conversation;
#[cfg(test)]
mod flows;
pub mod frame;
pub mod game;
pub mod game_modes;
pub mod gui;
pub mod input;
pub mod math;
pub mod msvc_sort;
pub mod physics;
pub mod random;
pub mod rendering;
pub mod save;
pub mod scripting;
pub mod tables;
#[cfg(test)]
pub(crate) mod test_support;
pub mod video;
pub mod world;

// --- tables
// The numbers of the m2da tables the rules read (DAOLib dev/gda_tables.csv), once.

/// abi_base (Abilities), m2da_base's table 1.
pub(crate) const TABLE_ABILITIES: i32 = 1;
/// apr_base (the appearances), table 2 (`PUSH 0x2` before `CRules::GetString` at 0x006A0990 in `SetSoundMaterials`).
pub const TABLE_APPEARANCE: i32 = 2;
/// The global table (`CRules::GetGlobalFloat` 0x00A2CD70 reads table 0x69, 105) as `Data` answers it.
pub const TABLE_GLOBAL: i32 = 105;

/// `CRules::GetGlobalFloat(row, column_hash, default)`: the float cell of the global table, the default where the table
/// or the cell is missing.
pub fn global_float(data: Option<&dyn crate::world::game::Data>, row: i32, column_hash: i32, default: f32) -> f32 {
    data.and_then(|d| d.m2da_float_hashed(TABLE_GLOBAL, column_hash, row))
        .unwrap_or(default)
}

/// A numeric cell's text: `%f` for a float column (0x0051C603), else `%d`.
pub fn number_text(value: f64, float: bool) -> String {
    if float {
        format!("{value:.6}")
    } else {
        format!("{}", value as i64)
    }
}

/// `Gui_Get2DACellAsString` 0x0051C580: a table cell's text, by its column's type. A number is an int (type 1,
/// `ForScript_IntToString` 0x004C2B10 at 0x0051C5D2), a bool (type 3, 0 or 1, 0x0051C631) or, with `float`, a float
/// (type 2, `ForScript_FloatToString` 0x004C2B80 at 0x0051C603, `%f`) ([`number_text`]). A text is a string or a
/// resource (types 0 and 4, slot +0x30 at 0x0051C656), unchanged. A cell of neither, any other type, writes nothing
/// (0x0051C646).
pub fn gui_get_2da_cell_as_string(number: Option<f64>, text: Option<&str>, float: bool) -> Option<String> {
    match (number, text) {
        (Some(v), _) => Some(number_text(v, float)),
        (_, Some(t)) => Some(t.to_owned()),
        _ => None,
    }
}

#[cfg(test)]
mod tables_tests {
    use super::*;

    /// Tables holding the float cells given, by table, column hash and row; nothing else.
    fn cells(cells: Vec<(i32, i32, i32, f32)>) -> crate::test_support::TableRows {
        cells.into_iter().fold(
            crate::test_support::TableRows::default(),
            |t, (table, hash, row, value)| t.float_hashed(table, hash, row, value),
        )
    }

    /// `CRules::GetGlobalFloat` (0x00A2CD70) reads table 0x69 alone (`PUSH 0x69` at 0x00A2CD78): another table's cell
    /// at the same row and column hash is not answered. The cell at the row and column hash given, written over the
    /// default by the table's getter (slot +0x24, 0x00A2CD99), is returned; the row and the hash are not swapped. With
    /// no global table (the JZ at 0x00A2CD81) or no such cell (the getter leaves the argument), the default as given.
    #[test]
    fn get_global_float_0x00a2cd70_answers_the_global_tables_cell_or_the_default() {
        assert_eq!(TABLE_GLOBAL, 0x69);
        let other = cells(vec![(TABLE_GLOBAL + 1, 7, 3, 9.0)]);
        assert_eq!(global_float(Some(&other), 3, 7, 1.5), 1.5);
        let data = cells(vec![(TABLE_GLOBAL, 7, 3, 9.0), (TABLE_GLOBAL, 3, 7, 4.0)]);
        assert_eq!(global_float(Some(&data), 3, 7, 1.5), 9.0);
        assert_eq!(global_float(Some(&data), 7, 3, 1.5), 4.0);
        assert_eq!(global_float(None, 3, 7, 1.5), 1.5);
        assert_eq!(global_float(Some(&data), 4, 7, -2.0), -2.0);
        assert_eq!(global_float(Some(&data), 3, 8, 0.0), 0.0);
    }

    /// `Gui_Get2DACellAsString` 0x0051C580, a row each (the number, the text, a float column, the text written):
    /// - an int cell (type 1) is written by `ForScript_IntToString` (0x0051C5D2) as plain signed decimal: no padding,
    ///   no '+', no decimals; a bool cell (type 3) as "1" when set and "0" when not (SETNZ at 0x0051C631, then
    ///   `ForScript_IntToString`);
    /// - a float cell (type 2) by `ForScript_FloatToString` with `%f` (0x0051C603): '-' only when negative, exactly six
    ///   decimals, a whole value included; the column's type, not the value, decides the text (0x0051C5AC, 0x0051C5DC);
    /// - a string or resource cell (types 0 and 4, slot +0x30 at 0x0051C656) is written as its own text, unchanged:
    ///   spaces, case and a numeric-looking text kept;
    /// - a cell of no known type (preset -1 at 0x0051C59E, or past 4) writes nothing (the JNZ at 0x0051C646 to the
    ///   return).
    #[test]
    fn gui_get_2da_cell_as_string_0x0051c580_writes_by_the_column_type() {
        for (number, text, float, want) in [
            (Some(42.0), None, false, Some("42")),
            (Some(-7.0), None, false, Some("-7")),
            (Some(0.0), None, false, Some("0")),
            (Some(1.0), None, false, Some("1")),
            (Some(3.0), None, false, Some("3")),
            (Some(1.5), None, true, Some("1.500000")),
            (Some(2.0), None, true, Some("2.000000")),
            (Some(-0.25), None, true, Some("-0.250000")),
            (Some(3.0), None, true, Some("3.000000")),
            (None, Some("Gen_Im Sword"), false, Some("Gen_Im Sword")),
            (None, Some("1.5"), false, Some("1.5")),
            (None, Some(""), false, Some("")),
            (None, None, false, None),
            (None, None, true, None),
        ] {
            let got = gui_get_2da_cell_as_string(number, text, float);
            assert_eq!(got.as_deref(), want, "{number:?} {text:?} {float}");
        }
    }
}

// --- ec_string
// The engine's wide string helpers (`ECBase::ECString`) that Paragon's text goes through as the exe's does.

/// The set most of `ECString::Trim`'s callers pass (the wide string at 0x00ADEE0C: a space and a tab), among them
/// `HandleMessage_InvokeCallbackMessage` (0x0060ED90), `GdaTables::LoadAnimNames` (0x005CB5C2),
/// `CCVisualEffect::LoadFromRow` (0x007EA809) and `SaveLoadProxy::RefreshHeroes` (0x006CFB60).
pub const SPACE_AND_TAB: [char; 2] = [' ', '\t'];

/// `ECBase::ECString::Trim` (0x004C3310): the text from its first character not in `chars` (`find_first_not_of(chars,
/// 0)`, 0x004C10C0 at 0x004C3325) through its last one (`find_last_not_of(chars, npos)`, 0x004C1120 at 0x004C3331), cut
/// by `substr(first, last + 1 - first)` (0x004C3250 at 0x004C3348). Only the ends are cut; what lies between is kept as
/// it is. An empty set cuts nothing (0x004C06E0 answers the first position when the set's length is 0, 0x004C0736).
///
/// Where every character is in the set (the empty text among them) both searches answer npos, and `substr(npos, 1)` is
/// past the text's end: the exe's `substr` throws `std::out_of_range` there. That is `None`. The first search alone
/// decides it (0x004C06E0 answers -1 at 0x004C0770, which no text's length reaches), whatever the second answers.
/// 0x004C3250 is `std::wstring::substr` by the decompile's name for the call at 0x004C3348, the one `console_execute`
/// meets at 0x00842678. [I: 0x004C1120 is known here by its shape only, 0x004C10C0's twenty instructions over
/// 0x004C0780 where that one is over 0x004C06E0, called with npos: the library's `find_last_not_of`.]
///
/// The exe compares UTF-16 units; the sets its callers pass are ASCII, which no surrogate pair or multi-byte character
/// holds, so cutting a `str` at chars gives the same text.
pub fn trim<'a>(text: &'a str, chars: &[char]) -> Option<&'a str> {
    let first = text.find(|c| !chars.contains(&c))?;
    let last = text.rfind(|c| !chars.contains(&c))?;
    let end = last + text[last..].chars().next().map_or(0, char::len_utf8);
    Some(&text[first..end])
}

/// The set `ECString::RemoveInvalidCharacters` (0x004C3CF0) keeps where it keeps the case: `A-Za-z0-9` (the wide string
/// at 0x00AF0300).
pub const CASED_CHARACTERS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

/// The set `ECString::RemoveInvalidCharacters` (0x004C3CF0) keeps where it lowercases: `a-z0-9'_-`, the wide string the
/// function copies into its own set when `lowercase` is set (the decompile's literal; [I: its address is not in the
/// packet's disassembly, which ends at 0x004C3D2E]).
pub const LOWERCASE_CHARACTERS: &str = "abcdefghijklmnopqrstuvwxyz0123456789'_-";

/// What `addAtDot` adds to the set of `ECString::RemoveInvalidCharacters` (0x004C3CF0): `@` and `.`, the dword
/// 0x002E0040 the function stores at the set's end.
pub const AT_DOT_CHARACTERS: &str = "@.";

/// What `addPunctuation` adds to the set of `ECString::RemoveInvalidCharacters` (0x004C3CF0): `.`, `'`, `,`, `_`, `-`
/// and a space, the dwords 0x0027002E, 0x005F002C and 0x0020002D the function stores at the set's end.
pub const PUNCTUATION_CHARACTERS: &str = ".',_- ";

/// `ECBase::ECString::RemoveInvalidCharacters` (0x004C3CF0): the text with every character not in the set dropped. The
/// set is [`LOWERCASE_CHARACTERS`] where `lowercase` is set, else [`CASED_CHARACTERS`], with [`AT_DOT_CHARACTERS`]
/// after it for `add_at_dot` and [`PUNCTUATION_CHARACTERS`] after that for `add_punctuation`. With `lowercase`, each
/// `A` to `Z` (above 0x40 and below 0x5B) is first made its lowercase letter (+0x20); no other character's case is
/// touched, so an uppercase letter not ASCII is dropped. The rest keep their order.
///
/// The exe asks `wcschr(set, c)` of each character, and `wcschr` finds the set's terminator for a NUL: a NUL in the
/// text is kept. The exe goes over UTF-16 units; no set holds a surrogate, so a character beyond the BMP is dropped
/// whole as here. The bool it answers is no caller's: each one reads the edited text only (`ModuleInfo::LoadFromCif`
/// 0x005D78BA, `SaveGame::Write` 0x00646377, `SaveGame::MakeNewHeroFolderName` 0x00645B15).
pub fn remove_invalid_characters(text: &str, lowercase: bool, add_at_dot: bool, add_punctuation: bool) -> String {
    let base = if lowercase {
        LOWERCASE_CHARACTERS
    } else {
        CASED_CHARACTERS
    };
    text.chars()
        .map(|c| {
            if lowercase && c.is_ascii_uppercase() {
                c.to_ascii_lowercase()
            } else {
                c
            }
        })
        .filter(|&c| {
            c == '\0'
                || base.contains(c)
                || (add_at_dot && AT_DOT_CHARACTERS.contains(c))
                || (add_punctuation && PUNCTUATION_CHARACTERS.contains(c))
        })
        .collect()
}

#[cfg(test)]
mod ec_string_tests {
    use super::*;

    /// `ECString::Trim` 0x004C3310, a row each (the text, the set, the trimmed text):
    /// - the start is cut up to the first character not in the set (`find_first_not_of(chars, 0)`, 0x004C10C0), the end
    ///   back to the last one (`find_last_not_of(chars, npos)`, 0x004C1120; the count `last + 1 - first`,
    ///   0x004C3336-0x004C333D);
    /// - what lies between the first and the last character not in the set is kept as it is (substr 0x004C3250);
    /// - 0x004C06E0 compares each character with every one of the set: any of them, in any order, is cut;
    /// - with the callers' set (0x00ADEE0C, a space and a tab) a newline or carriage return is not cut, and a text with
    ///   no set character at either end comes back whole;
    /// - 0x004C06E0 with a set of length 0 answers the start position (0x004C0736): an empty set cuts nothing;
    /// - a text of only set characters, or none, leaves both searches at npos, and `substr(npos, 1)` (0x004C3348)
    ///   throws `std::out_of_range`: `None`.
    #[test]
    fn trim_0x004c3310_cuts_the_sets_characters_at_the_ends() {
        let (tab, xy, none): (&[char], &[char], &[char]) = (&SPACE_AND_TAB, &['x', 'y'], &[]);
        for (text, set, want) in [
            ("  \tname", tab, Some("name")),
            ("name\t  ", tab, Some("name")),
            (" \tn\t ", tab, Some("n")),
            (" a \t b ", tab, Some("a \t b")),
            ("xyyxabcyx", xy, Some("abc")),
            ("\t \t a \t ", tab, Some("a")),
            ("\n a \r", tab, Some("\n a \r")),
            (" \r\na\n\t", tab, Some("\r\na\n")),
            ("a b", tab, Some("a b")),
            (" a ", none, Some(" a ")),
            (" \t \t", tab, None),
            ("", tab, None),
            ("", none, None),
        ] {
            assert_eq!(trim(text, set), want, "{text:?} {set:?}");
        }
    }

    /// `ECString::RemoveInvalidCharacters` 0x004C3CF0, a row each (the text, `lowercase`, `addAtDot`, `addPunctuation`,
    /// what is kept):
    /// - with no flag the set is `A-Za-z0-9` (0x00AF0300); a space, a mark and a letter not ASCII are dropped; each
    ///   removal shifts the rest down one place, so what is kept keeps its order and, without `lowercase`, its case;
    /// - with `lowercase` each `A` to `Z` (above 0x40, below 0x5B) gets +0x20 before the set is asked, and the set is
    ///   `a-z0-9'_-`, so the apostrophe, underscore and hyphen are kept, which the cased set drops; only ASCII capitals
    ///   are lowered: `É` stays as it is, is in no set, and is dropped;
    /// - with `addAtDot` `@` and `.` (0x002E0040) join the set, with either base set; with `addPunctuation` `.`, `'`,
    ///   `,`, `_`, `-` and a space (0x0027002E, 0x005F002C, 0x0020002D), `@` not; the additions stack, the base set
    ///   then `@.` then the punctuation;
    /// - `wcschr(set, c)` finds the set's terminator for a NUL: a NUL in the text is kept;
    /// - nothing is put in place of what is dropped: a text with nothing valid comes back empty, as does the empty text
    ///   (the early return at 0x004C3D15);
    /// - the exe goes over UTF-16 units, and no set holds a surrogate: a character beyond the BMP is dropped whole.
    #[test]
    fn remove_invalid_characters_0x004c3cf0_keeps_the_sets_characters() {
        for (text, lower, at_dot, punctuation, want) in [
            ("Blank two", false, false, false, "Blanktwo"),
            ("Lyna's save #3!", false, false, false, "Lynassave3"),
            ("Zoë_-@.,é", false, false, false, "Zo"),
            (CASED_CHARACTERS, false, false, false, CASED_CHARACTERS),
            ("a!B?c D", false, false, false, "aBcD"),
            ("!!x!!", false, false, false, "x"),
            ("ABCXYZ", true, false, false, "abcxyz"),
            ("MiXeD9", true, false, false, "mixed9"),
            // '@' (0x40) and '[' (0x5B) lie just outside the range and are not shifted to '`' and '{'.
            ("@[", true, false, false, ""),
            ("O'Neil_x-1 .,", true, false, false, "o'neil_x-1"),
            ("'_-", false, false, false, ""),
            (LOWERCASE_CHARACTERS, true, false, false, LOWERCASE_CHARACTERS),
            ("ÉlanÄ", true, false, false, "lan"),
            ("me@x.org, ok", false, true, false, "me@x.orgok"),
            ("Me@X.cif", true, true, false, "me@x.cif"),
            (AT_DOT_CHARACTERS, false, true, false, AT_DOT_CHARACTERS),
            ("A b, c'd_e-f.g@!", false, false, true, "A b, c'd_e-f.g"),
            (PUNCTUATION_CHARACTERS, false, false, true, PUNCTUATION_CHARACTERS),
            ("A@b. c,d!#", false, true, true, "A@b. c,d"),
            ("A@B. C!", true, true, true, "a@b. c"),
            ("a\0b!", false, false, false, "a\0b"),
            ("\0", true, false, false, "\0"),
            ("..!? ", false, false, false, ""),
            ("", false, false, false, ""),
            ("", true, true, true, ""),
            ("a😀b", false, false, true, "ab"),
        ] {
            let got = remove_invalid_characters(text, lower, at_dot, punctuation);
            assert_eq!(got, want, "{text:?} {lower} {at_dot} {punctuation}");
        }
    }

    /// `String::ToLowerAscii` (0x004C3970) is Paragon's `str::to_ascii_lowercase` at each of its callers' ports
    /// (`load_anim_names`, `find_follower_ani_hack_entry`, `items`' column hash, `is_package_loaded`); this pins that
    /// rule. 0x004C39FB to 0x004C3A04: a unit from 'A' to 'Z' (unit - 0x41 at most 0x19) is lowered by 0x20;
    /// 0x004C3A02: the `JA` past the add leaves every other unit as it is: the neighbours '@' and '[', digits, lower
    /// case and letters that are not ASCII (an 'É' stays 'É'). 0x004C39AE to 0x004C3A2B: the result is sized to the
    /// source's length and each unit is written at its own index, so the empty text gives the empty text. 0x004C3A2D:
    /// the lowered text is a new string, `out`, which is returned; the source is only read (through EBX).
    #[test]
    fn to_lower_ascii_0x004c3970_lowers_a_to_z_alone() {
        for (text, want) in [
            ("ABCDEFGHIJKLMNOPQRSTUVWXYZ", "abcdefghijklmnopqrstuvwxyz"),
            ("Gen00FL_Alistair", "gen00fl_alistair"),
            ("@[`{09az_.", "@[`{09az_."),
            ("\u{c9}T\u{c9}", "\u{c9}t\u{c9}"),
            ("\u{3a3}", "\u{3a3}"),
            ("Lm.DDS\u{c9}x", "lm.dds\u{c9}x"),
            ("", ""),
        ] {
            let lowered = text.to_ascii_lowercase();
            assert_eq!(lowered, want);
            assert_eq!(lowered.encode_utf16().count(), text.encode_utf16().count());
        }
    }
}
