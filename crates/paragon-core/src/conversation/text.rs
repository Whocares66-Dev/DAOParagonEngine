//! What a conversation's text reads as: a line drawn without the movie, and a reply as the movie is given it.

use crate::game::party::names::PartyNames;
use crate::world::World;

/// A line as a text field shows it, for the text Paragon draws itself (a bark's floaty, the stand-ins without the
/// interface): the engine's ReplaceDesignerTags (0x0051F110: `tags`, table 143's rows, replaced in order, `<emp>` to
/// `<b>`, `<desc>` to `<i>(`; then the hero's name tokens, 0x0051D620; DAOLib dev/GUI.md) and the movie's htmlText,
/// which draws the markup as styles and drops a tag it does not know. Paragon's text has no styles: the tags go, the
/// words and the brackets `<desc>` gives stay (inferred: the drawn text without the bold and italics). Key tokens,
/// which only the tutorials carry, are the interface's.
pub fn plain_line(tags: &[(String, String)], world: &World, text: &str) -> String {
    let names = world.get(world.party()).map(|_| &world.party_state().names);
    plain_line_with_names(tags, names, text)
}

/// Typed-ECS counterpart to [`plain_line`] taking the active party's [`PartyNames`] directly (`None` when the world
/// has no party object).
pub fn plain_line_with_names(tags: &[(String, String)], names: Option<&PartyNames>, text: &str) -> String {
    if !text.contains('<') {
        return text.to_owned();
    }
    let mut text = text.to_owned();
    for (from, to) in tags {
        if !from.is_empty() {
            text = text.replace(from.as_str(), to);
        }
    }
    // The party's names (`CCParty::SetHero` 0x00630240; `GetFirstNameString` 0x0062ECA0, `GetLastNameString`
    // 0x0062ECB0, `GetFullNameString` 0x0062ECC0, `GetDogNameString` 0x0062ED50). With no party `ExpandDesignerTag`
    // (0x0051D620) gives the tag back as it is (0x0051D667), which the movie's htmlText then drops.
    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    while let Some(open) = rest.find('<') {
        out.push_str(&rest[..open]);
        let Some(close) = rest[open..].find('>').map(|i| i + open) else {
            rest = &rest[open..];
            break;
        };
        if let Some(names) = names {
            match &rest[open..=close] {
                "<FirstName/>" => out.push_str(&names.first),
                "<LastName/>" => out.push_str(&names.last),
                "<FullName/>" => out.push_str(&names.full()),
                "<DogName/>" => out.push_str(&names.dog),
                _ => {}
            }
        }
        rest = &rest[close + 1..];
    }
    out.push_str(rest);
    out
}

/// What a reply icon's label reads where the game has no table 202, `toolset_dlgicons` (0x0068CDD8).
const NO_ICON_TABLE: &str = "???";

/// A reply icon's label (`GameModeDialog::GetReplyIconLabel` 0x0068CD80): "???" without table 202 `toolset_dlgicons`
/// (0x0068CDD8); the row's StrRef as text where it is not 0, empty text included (0x0068CE20); else "?" and its Name
/// (0x0068CE6B: the wide string at 0x00AEC7B4 is "?"), a missing row reading StrRef 0 and an empty Name. `row` is the
/// icon's row of the table, its StrRef and Name as read (none for no table); `string` the talk tables' text of an id.
pub fn reply_icon_label(row: Option<(u32, Option<String>)>, string: impl FnOnce(u32) -> Option<String>) -> String {
    let Some((strref, name)) = row else {
        return NO_ICON_TABLE.to_owned();
    };
    if strref != 0 {
        string(strref).unwrap_or_default()
    } else {
        format!("?{}", name.unwrap_or_default())
    }
}

/// A reply's text and icon as `GameModeDialog::AddResponse` (0x00690810) gives them to the movie: an empty reply's icon
/// is 0 and its text `continue_text` (string 181162, "(Continue.)", when the dialog's +0x1B4 is set, else nothing); any
/// other's is "(<label>) " and its text when its icon is above 0 (0x00690921-0x006909E1), its own text otherwise.
/// `label` is asked only for an icon above 0 and may answer none (no index to read the table by).
pub fn reply_text(
    text: String,
    icon: i32,
    label: impl FnOnce(i32) -> Option<String>,
    continue_text: impl FnOnce() -> String,
) -> (String, i32) {
    if text.is_empty() {
        return (continue_text(), 0);
    }
    match (icon > 0).then(|| label(icon)).flatten() {
        Some(label) => (format!("({label}) {text}"), icon),
        None => (text, icon),
    }
}
