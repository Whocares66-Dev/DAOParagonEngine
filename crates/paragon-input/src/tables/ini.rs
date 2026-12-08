use super::{key_name, key_named};
use crate::word::{InputWord, Modifiers};

/// The first value of a key in a section of an ini file, as `GetPrivateProfileStringW` finds it: section and key
/// names compared without regard to case (0x008956E3), the value trimmed, and one pair of single or double quotation
/// marks around it taken off (the API's own rule: marks enclosing the string are discarded).
pub fn ini_value<'a>(ini: &'a str, section: &str, key: &str) -> Option<&'a str> {
    let mut current = "";
    ini.lines().find_map(|line| {
        let line = line.trim();
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            current = name;
            return None;
        }
        let (k, value) = line.split_once('=')?;
        (current.eq_ignore_ascii_case(section) && k.trim().eq_ignore_ascii_case(key)).then(|| unquoted(value.trim()))
    })
}

/// A value less the one pair of matching quotation marks enclosing it, single or double; itself where it has none.
fn unquoted(value: &str) -> &str {
    ['"', '\'']
        .into_iter()
        .find_map(|mark| value.strip_prefix(mark)?.strip_suffix(mark))
        .unwrap_or(value)
}

/// An ini file's text with one value written, as `WritePrivateProfileStringW` (`WriteIniString` 0x004E1CD0's call)
/// writes it: the key's line in its section (both found without regard to case) made `key=value`; a key the section
/// lacks added after the section's last line; a section the file lacks added at its end, with the key.
pub fn write_ini_value(ini: &str, section: &str, key: &str, value: &str) -> String {
    let line = format!("{key}={value}");
    let mut lines: Vec<String> = ini.lines().map(str::to_owned).collect();
    let header = |l: &str| {
        l.trim()
            .strip_prefix('[')
            .and_then(|l| l.strip_suffix(']'))
            .map(str::to_owned)
    };
    let Some(start) = lines
        .iter()
        .position(|l| header(l).is_some_and(|name| name.eq_ignore_ascii_case(section)))
    else {
        if lines.last().is_some_and(|l| !l.trim().is_empty()) {
            lines.push(String::new());
        }
        lines.push(format!("[{section}]"));
        lines.push(line);
        return lines.join(INI_LINE_END) + INI_LINE_END;
    };
    let end = lines[start + 1..]
        .iter()
        .position(|l| header(l).is_some())
        .map_or(lines.len(), |i| start + 1 + i);
    let found = lines[start + 1..end].iter().position(|l| {
        l.split_once('=')
            .is_some_and(|(k, _)| k.trim().eq_ignore_ascii_case(key))
    });
    if let Some(i) = found {
        lines[start + 1 + i] = line;
    } else {
        // After the section's last line that is not blank.
        let last = lines[start + 1..end]
            .iter()
            .rposition(|l| !l.trim().is_empty())
            .map_or(start + 1, |i| start + 2 + i);
        lines.insert(last, line);
    }
    lines.join(INI_LINE_END) + INI_LINE_END
}

/// The line end Windows' profile functions write.
const INI_LINE_END: &str = "\r\n";

/// The ini's section of the keys (`LoadFromConfig` 0x00895580, the literal at 0x008956E3).
pub const INI_SECTION: &str = "Key Bindings";

/// The ini's text for a slot with no key (the literal `ReadIniString` turns to an empty value, 0x00895580).
pub const UNASSIGNED: &str = "(UNASSIGNED)";

/// What `InputWord::Parse` (0x008823C0) cuts a key's text at: the wide string at 0x00B2EDA4 passed to `ECString::Split`
/// (0x0088240F), a set of one character.
const KEY_TEXT_SEPARATORS: [char; 1] = ['+'];

/// The modifier pieces `InputWord::Parse` (0x008823C0) knows, each compared with ASCII case ignored (`EqualsNoCase`
/// 0x004C0AA0) and the bit it sets: `shift` (the literal at 0x00B2ED98, 0x008824B8; 0x100000 at 0x008824DD), `control`
/// (0x00B2ED88, 0x0088252B; 0x200000 at 0x00882550), `alt` (0x00B2ED80, 0x0088259C; 0x400000 at 0x008825C1), asked in
/// that order.
const MODIFIER_NAMES: [(&str, Modifiers); 3] = [
    ("shift", Modifiers::SHIFT),
    ("control", Modifiers::CTRL),
    ("alt", Modifiers::ALT),
];

/// `InputWord::Parse` (0x008823C0): a key's text as the ini and keymap.gda write it (`Shift + Keyboard::Button_F1`)
/// made a word. The word starts as none (0x00882403). The text is cut at `+` (`ECString::Split` 0x004C4C20 at
/// 0x0088241A, an empty piece left out); no piece is no key (0x00882425, 0x00882446). Every piece but the last (the
/// loop to count - 1, 0x00882473) is cut of spaces and tabs at its ends (`ECString::Trim` 0x004C3310 with 0x00ADEE0C)
/// and is a modifier where it is one of `MODIFIER_NAMES`, case aside; any other is passed over. The last piece
/// (`back` 0x00507730), trimmed the same way, is the key's name, looked up as it is, case and all, in the names' map
/// (`InputNames::HasName` 0x00881AA0, `WordOf` 0x008820F0; [`key_named`]): a name there is its word with the modifiers
/// (0x0088262E), one not there leaves no key, its modifiers dropped (0x00882614).
///
/// A piece of nothing but spaces and tabs makes the exe's trim throw out of the function and its caller's load; the
/// texts the game writes (`ini_text`) and the shipped keymap.gda have none, and here it is no key.
pub fn parse(text: &str) -> InputWord {
    input_word_parse(text).unwrap_or(InputWord::NONE)
}

fn input_word_parse(text: &str) -> Option<InputWord> {
    use paragon_math::parse::{SPACE_AND_TAB, trim};
    let mut pieces = text.split(KEY_TEXT_SEPARATORS).filter(|p| !p.is_empty());
    let name = pieces.next_back()?;
    let mut modifiers = Modifiers::NONE;
    for piece in pieces {
        let piece = trim(piece, &SPACE_AND_TAB)?;
        if let Some((_, modifier)) = MODIFIER_NAMES.iter().find(|(n, _)| piece.eq_ignore_ascii_case(n)) {
            modifiers |= *modifier;
        }
    }
    Some(key_named(trim(name, &SPACE_AND_TAB)?)?.with(modifiers))
}

/// The prefix `InputWord::ToIniText` (0x0088E560) writes for the Shift bit (0x0088E5C1: 0x100000), the literal at
/// 0x00B30F44.
const INI_SHIFT: &str = "Shift + ";
/// The prefix for the Alt bit (0x0088E5DF: 0x400000), the literal at 0x00B30F34.
const INI_ALT: &str = "Alt + ";
/// The prefix for the Control bit (0x0088E5F5: 0x200000), the literal at 0x00B30F1C.
const INI_CONTROL: &str = "Control + ";

/// A word's text as the ini writes it (`InputWord::ToIniText` 0x0088E560, `SaveToConfig` 0x00895980's): empty for no
/// word (0x0088E5AA), else the modifiers as `Shift + `, `Alt + `, `Control + ` in that order (0x0088E5CF, 0x0088E5E5,
/// 0x0088E5FB), then the key's name, [`UNREGISTERED_NAME`](super::UNREGISTERED_NAME) where there is none
/// (`NameOf` 0x00882070). [`parse`] reads it back. Its caller is [`ActionKeys::save_to_config`](crate::bindings::ActionKeys::save_to_config).
pub fn ini_text(word: InputWord) -> String {
    if word.is_none() {
        return String::new();
    }
    let modifiers = word.modifiers();
    let mut text = String::new();
    for (modifier, prefix) in [
        (Modifiers::SHIFT, INI_SHIFT),
        (Modifiers::ALT, INI_ALT),
        (Modifiers::CTRL, INI_CONTROL),
    ] {
        if modifiers.contains(modifier) {
            text.push_str(prefix);
        }
    }
    text.push_str(key_name(word));
    text
}

#[cfg(test)]
mod tests;
