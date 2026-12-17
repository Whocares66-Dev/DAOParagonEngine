use super::*;
use crate::tables::KEY_NAMES;

/// `InputWord::Parse` 0x008823C0, a row each (the text, the word's bits, F1's bits being `k`):
/// - a name alone is its word from the name map (`WordOf` 0x008820F0, stored at 0x00882632), no modifiers;
/// - `shift`, `control`, `alt` before the name, ASCII case aside (`EqualsNoCase` 0x004C0AA0), set 0x100000,
///   0x200000, 0x400000 (0x008824DD, 0x00882550, 0x008825C1), in any order, a repeat setting its bit once;
/// - a piece before the name that is no modifier adds nothing and the parse goes on (0x008825BF);
/// - the name is looked up as it is, case and all (the map's find, 0x00881AB8); one not there is no key, its
///   modifiers dropped (0x00882614 skips the store of 0x00882632; the 0 of 0x00882403 stays); a modifier alone is
///   the name;
/// - each piece is cut of spaces and tabs at its ends (`Trim` 0x004C3310 with 0x00ADEE0C), nothing else: a carriage
///   return or newline at the name's end stays, and the name is then none of the map's, and a modifier with one is
///   not a modifier;
/// - the text is cut at `+` (0x00B2EDA4) with `Split` 0x004C4C20, which leaves an empty piece out (0x004C4C63,
///   0x004C4CB2): a leading, trailing or doubled `+` adds no piece, and a text of no pieces is no key (0x00882425,
///   0x00882446 past the parse; the 0 of 0x00882403);
/// - a piece of only spaces and tabs trims to the empty name (`CheckedSubstring` 0x004C3250 at Trim's offset past the
///   end): before the name it is no modifier and the parse goes on; as the name it is none of the map's.
#[test]
fn input_word_parse_0x008823c0_reads_the_modifiers_then_the_name() {
    let k = 0x1000_003B;
    for (text, bits) in [
        ("Keyboard::Button_F1", k),
        ("Keyboard::Button_A", 0x1000001E),
        ("Shift + Keyboard::Button_F1", k | 0x100000),
        ("CONTROL+Keyboard::Button_F1", k | 0x200000),
        ("aLt + Keyboard::Button_F1", k | 0x400000),
        ("Alt + shift + Control + Keyboard::Button_F1", k | 0x700000),
        ("Control + Alt + Shift + Keyboard::Button_F1", k | 0x700000),
        ("Shift + shift + Keyboard::Button_F1", k | 0x100000),
        ("Ctrl + Keyboard::Button_F1", k),
        ("Meta + Shift + Keyboard::Button_F1", k | 0x100000),
        ("Keyboard::Button_A + Alt + Keyboard::Button_F1", k | 0x400000),
        ("keyboard::button_f1", 0),
        ("Shift + Keyboard::BUTTON_F1", 0),
        ("Shift + Alt + NoSuchKey", 0),
        ("Shift", 0),
        (" \tShift\t +\t Keyboard::Button_F1 \t", k | 0x100000),
        ("Keyboard::Button_F1\r", 0),
        ("Shift + Keyboard::Button_F1\n", 0),
        ("Shift\r + Keyboard::Button_F1", k),
        ("+Keyboard::Button_F1", k),
        ("Keyboard::Button_F1+", k),
        ("Shift++Keyboard::Button_F1", k | 0x100000),
        ("Shift+Keyboard::Button_F1++", k | 0x100000),
        ("", 0),
        ("+", 0),
        ("+++", 0),
        ("Shift + \t + Keyboard::Button_F1", k | 0x100000),
        (" + Keyboard::Button_F1", k),
        ("Shift + \t ", 0),
    ] {
        assert_eq!(parse(text), InputWord(bits), "{text:?}");
    }
}

/// `InputWord::ToIniText` 0x0088E560: a word of 0 is the empty text (0x0088E59E, 0x0088E5AA, 0x0088E5AE). Each
/// modifier bit adds its own prefix and no other (Shift 0x100000 at 0x0088E5C1, Alt 0x400000 at 0x0088E5DF, Control
/// 0x200000 at 0x0088E5F5); the prefixes are tested Shift, Alt, Control, in that order whatever the bits
/// (0x0088E5CF, 0x0088E5E5, 0x0088E5FB), and the name comes after them (0x0088E633). The name is `NameOf`
/// 0x00882070 of the word stripped of its modifiers (`StripModifiers` 0x008805F0, AND 0xF00FFFFF): a modified word
/// writes its bare key's own name; a word whose bare form has no name writes its prefixes, then `NameOf`'s
/// unregistered text (0x00B2ED38, 0x008820AD).
#[test]
fn input_word_to_ini_text_0x0088e560_writes_the_prefixes_then_the_bare_name() {
    for (word, want) in [
        (0, ""),
        (0x1000_003B, "Keyboard::Button_F1"),
        (0x1010_003B, "Shift + Keyboard::Button_F1"),
        (0x1040_003B, "Alt + Keyboard::Button_F1"),
        (0x1020_003B, "Control + Keyboard::Button_F1"),
        (0x1030_003B, "Shift + Control + Keyboard::Button_F1"),
        (0x1050_003B, "Shift + Alt + Keyboard::Button_F1"),
        (0x1060_003B, "Alt + Control + Keyboard::Button_F1"),
        (0x1070_003B, "Shift + Alt + Control + Keyboard::Button_F1"),
        (0x1040_001E, "Alt + Keyboard::Button_A"),
        (0x1000_FFFF, "---<ERROR - Unregistered value >---"),
        (0x1010_FFFF, "Shift + ---<ERROR - Unregistered value >---"),
    ] {
        assert_eq!(ini_text(InputWord(word)), want, "{word:#x}");
    }
}

/// `ToIniText` 0x0088E560 then 0x008823C0: every combination of modifiers on a named key reads back as written.
#[test]
fn input_word_parse_0x008823c0_reads_back_every_ini_text() {
    for (_, word) in KEY_NAMES {
        for modifiers in Modifiers::every() {
            let w = word.with(modifiers);
            assert_eq!(parse(&ini_text(w)), w, "{}", ini_text(w));
        }
    }
}

/// `WriteIniString` 0x004E1CD0's write: a key found in its section without regard to case is replaced; one the
/// section lacks goes after its last line; a section the file lacks is added; [`ini_value`] reads each back.
#[test]
fn write_ini_string_0x004e1cd0_replaces_adds_and_appends() {
    let ini = "[Key Bindings]\r\ntogglemap_0=Keyboard::Button_M\r\n\r\n[Other]\r\nA=1\r\n";
    let replaced = write_ini_value(ini, "key bindings", "ToggleMap_0", "Keyboard::Button_N");
    assert_eq!(
        ini_value(&replaced, INI_SECTION, "ToggleMap_0"),
        Some("Keyboard::Button_N")
    );
    assert_eq!(
        replaced.matches("ToggleMap_0").count() + replaced.matches("togglemap_0").count(),
        1
    );
    let added = write_ini_value(ini, INI_SECTION, "ToggleMap_1", UNASSIGNED);
    assert_eq!(ini_value(&added, INI_SECTION, "ToggleMap_1"), Some(UNASSIGNED));
    assert_eq!(ini_value(&added, "Other", "ToggleMap_1"), None, "in its own section");
    assert_eq!(ini_value(&added, "Other", "A"), Some("1"));
    let appended = write_ini_value("", INI_SECTION, "ToggleMap_0", "Keyboard::Button_M");
    assert_eq!(appended, "[Key Bindings]\r\nToggleMap_0=Keyboard::Button_M\r\n");
}

/// When a key's value in the bindings file is enclosed in one pair of single or double quotation marks, the read
/// shall give the value without them, and a value with a mark at one end only as it stands.
/// [IniFile::ReadIniString 0x004E1BF0 reads through GetPrivateProfileStringW, which discards enclosing marks]
#[test]
fn a_quoted_ini_value_is_read_without_its_marks() {
    let ini = concat!(
        "[Key Bindings]\r\n",
        "A_0=\"Keyboard::Button_M\"\r\n",
        "A_1='Keyboard::Button_N'\r\n",
        "B_0=\"Keyboard::Button_O\r\n",
    );
    assert_eq!(ini_value(ini, INI_SECTION, "A_0"), Some("Keyboard::Button_M"));
    assert_eq!(ini_value(ini, INI_SECTION, "A_1"), Some("Keyboard::Button_N"));
    assert_eq!(ini_value(ini, INI_SECTION, "B_0"), Some("\"Keyboard::Button_O"));
}

#[test]
fn the_ini_value_is_found_without_regard_to_case() {
    let ini = "[Other]
A_0=x
[key bindings]
TOGGLEJOURNAL_0 = Keyboard::Button_J
ToggleMap_1=(UNASSIGNED)
ToggleMap_0=
";
    assert_eq!(
        ini_value(ini, INI_SECTION, "ToggleJournal_0"),
        Some("Keyboard::Button_J")
    );
    assert_eq!(ini_value(ini, INI_SECTION, "ToggleMap_1"), Some(UNASSIGNED));
    assert_eq!(ini_value(ini, INI_SECTION, "A_0"), None);
    assert_eq!(ini_value(ini, INI_SECTION, "ToggleMap_0"), Some(""));
}
