//! What a conversation's text reads as: a line drawn without the movie, and a reply as the movie is given it.

use crate::world::World;

/// A line as a text field shows it, for the text Paragon draws itself (a bark's floaty, the stand-ins without the
/// interface): the engine's ReplaceDesignerTags (0x0051F110: `tags`, table 143's rows, replaced in order, `<emp>` to `<b>`,
/// `<desc>` to `<i>(`; then the hero's name tokens, 0x0051D620; DAOLib dev/GUI.md) and the movie's htmlText, which draws
/// the markup as styles and drops a tag it does not know. Paragon's text has no styles: the tags go, the words and the
/// brackets `<desc>` gives stay (inferred: the drawn text without the bold and italics). Key tokens, which only the
/// tutorials carry, are the interface's.
pub fn plain_line(tags: &[(String, String)], world: &World, text: &str) -> String {
    if !text.contains('<') {
        return text.to_owned();
    }
    let mut text = text.to_owned();
    for (from, to) in tags {
        if !from.is_empty() {
            text = text.replace(from.as_str(), to);
        }
    }
    // The party's names (`CCParty::SetHero` 0x00630240; `GetFirstNameString` 0x0062ECA0, `GetLastNameString` 0x0062ECB0,
    // `GetFullNameString` 0x0062ECC0, `GetDogNameString` 0x0062ED50). With no party `ExpandDesignerTag` (0x0051D620) gives the
    // tag back as it is (0x0051D667), which the movie's htmlText then drops.
    let party = world.get(world.party()).is_some();
    let names = &world.party_state.names;
    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    while let Some(open) = rest.find('<') {
        out.push_str(&rest[..open]);
        let Some(close) = rest[open..].find('>').map(|i| i + open) else {
            rest = &rest[open..];
            break;
        };
        match &rest[open..=close] {
            "<FirstName/>" if party => out.push_str(&names.first),
            "<LastName/>" if party => out.push_str(&names.last),
            "<FullName/>" if party => out.push_str(&names.full()),
            "<DogName/>" if party => out.push_str(&names.dog),
            _ => {}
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
/// (0x0068CE6B: the wide string at 0x00AEC7B4 is "?"), a missing row reading StrRef 0 and an empty Name. `row` is the icon's
/// row of the table, its StrRef and Name as read (none for no table); `string` the talk tables' text of an id.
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

/// A reply's text and icon as `GameModeDialog::AddResponse` (0x00690810) gives them to the movie: an empty reply's icon is 0
/// and its text `continue_text` (string 181162, "(Continue.)", when the dialog's +0x1B4 is set, else nothing); any other's
/// is "(<label>) " and its text when its icon is above 0 (0x00690921-0x006909E1), its own text otherwise. `label` is asked
/// only for an icon above 0 and may answer none (no index to read the table by).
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_drawn_by_paragon_shows_the_markup_taken() {
        let world = World::default();
        let tags = vec![
            ("<emp>".to_owned(), "<b>".to_owned()),
            ("</emp>".to_owned(), "</b>".to_owned()),
            ("<desc>".to_owned(), "<i>(".to_owned()),
            ("</desc>".to_owned(), ")</i>".to_owned()),
        ];
        assert_eq!(
            plain_line(&tags, &world, "<desc>sighs</desc> I <emp>told</emp> you. <"),
            "(sighs) I told you. <"
        );
        assert_eq!(plain_line(&tags, &world, "no markup"), "no markup");
    }

    /// ExpandDesignerTag (0x0051D620): the dog's name (GetDogNameString 0x0062ED50) as well as the hero's.
    #[test]
    fn expand_designer_tag_0x0051d620_a_drawn_line_gives_the_partys_names() {
        let mut world = World::default();
        let names = &mut world.party_state.names;
        names.first = "Ana".to_owned();
        names.last = "Cousland".to_owned();
        names.dog = "Rex".to_owned();
        assert_eq!(
            plain_line(&[], &world, "<FirstName/>|<LastName/>|<FullName/>|<DogName/>"),
            "Ana|Cousland|Ana Cousland|Rex"
        );
    }

    /// ExpandDesignerTag (0x0051D620): with no party (GetParty 0x005D57C0 null) a name tag comes back as it is
    /// (0x0051D667), and the text field drops it as a tag it does not know.
    #[test]
    fn expand_designer_tag_0x0051d620_a_drawn_line_with_no_party_drops_the_name_tags() {
        let mut world = World::default();
        world.party_state.names.first = "Ana".to_owned();
        world.party_state.names.dog = "Rex".to_owned();
        let party = world.party();
        world.destroy(party);
        assert_eq!(
            plain_line(&[], &world, "Hail, <FirstName/> and <DogName/>!"),
            "Hail,  and !"
        );
    }

    /// `GetReplyIconLabel` 0x0068CD80: without table 202 the label is "???" (0x0068CDD8), and no text is asked for.
    #[test]
    fn get_reply_icon_label_0x0068cd80_without_the_table_reads_three_question_marks() {
        let label = reply_icon_label(None, |_| panic!("no table asks for no text"));
        assert_eq!(label, NO_ICON_TABLE);
        assert_eq!(label, "???");
    }

    /// `GetReplyIconLabel` 0x0068CD80: a StrRef other than 0 gives its text (0x0068CE20, LocString 0x0068CE27, GetText
    /// 0x0068CE33), not the Name.
    #[test]
    fn get_reply_icon_label_0x0068cd80_a_strref_reads_its_text() {
        let string = |id: u32| (id == 7).then(|| "Persuade".to_owned());
        assert_eq!(
            reply_icon_label(Some((7, Some("persuade".to_owned()))), string),
            "Persuade"
        );
    }

    /// `GetReplyIconLabel` 0x0068CD80: the branch at 0x0068CE20 tests the StrRef alone, so a StrRef whose text is empty or
    /// missing gives an empty label, never the Name.
    #[test]
    fn get_reply_icon_label_0x0068cd80_a_strref_with_no_text_reads_empty_not_the_name() {
        assert_eq!(reply_icon_label(Some((8, Some("lie".to_owned()))), |_| None), "");
        assert_eq!(
            reply_icon_label(Some((8, Some("lie".to_owned()))), |_| Some(String::new())),
            ""
        );
    }

    /// `GetReplyIconLabel` 0x0068CD80: StrRef 0 gives "?" (0x00AEC7B4) before the Name (0x0068CE6B), and no text is asked.
    #[test]
    fn get_reply_icon_label_0x0068cd80_strref_zero_reads_a_question_mark_and_the_name() {
        assert_eq!(
            reply_icon_label(Some((0, Some("lie".to_owned()))), |_| panic!(
                "StrRef 0 asks for no text"
            )),
            "?lie"
        );
    }

    /// `GetReplyIconLabel` 0x0068CD80: a missing row reads StrRef 0 (zeroed at 0x0068CDF7) and an empty Name (built empty
    /// at 0x0068CDED): "?".
    #[test]
    fn get_reply_icon_label_0x0068cd80_a_missing_row_reads_a_question_mark() {
        assert_eq!(reply_icon_label(Some((0, None)), |_| None), "?");
    }

    /// `AddResponse` 0x00690810: a reply with empty text is added with icon 0 whatever its own (0x006908EF to 0x00690ABC,
    /// PUSH 0 at 0x00690AFF and 0x00690B0E), and no label is asked for.
    #[test]
    fn add_response_0x00690810_an_empty_reply_has_icon_zero() {
        let shown = || "(Continue.)".to_owned();
        assert_eq!(
            reply_text(String::new(), 5, |_| panic!("an empty reply asks for no label"), shown),
            ("(Continue.)".to_owned(), 0)
        );
        assert_eq!(
            reply_text(String::new(), -3, |_| None, shown),
            ("(Continue.)".to_owned(), 0)
        );
    }

    /// `AddResponse` 0x00690810: an empty reply's text is the continue text when the dialog's +0x1B4 is set (string
    /// 0x2C3AA, 0x00690AD3), else the empty string (0x00690B10): exactly what `continue_text` gives, nothing added.
    #[test]
    fn add_response_0x00690810_an_empty_reply_shows_the_continue_text_or_nothing() {
        assert_eq!(
            reply_text(String::new(), 0, |_| None, || "(Continue.)".to_owned()),
            ("(Continue.)".to_owned(), 0)
        );
        assert_eq!(reply_text(String::new(), 0, |_| None, String::new), (String::new(), 0));
    }

    /// `AddResponse` 0x00690810: index -1 reads no line (0x00690860 JZ skips GetLineLocString), so its text is the empty
    /// LocString's and it is an empty reply: icon 0 and the continue text.
    #[test]
    fn add_response_0x00690810_index_minus_one_is_an_empty_reply() {
        let no_line_text = String::new();
        assert_eq!(
            reply_text(
                no_line_text,
                0,
                |_| panic!("-1 asks for no label"),
                || "(Continue.)".to_owned()
            ),
            ("(Continue.)".to_owned(), 0)
        );
    }

    /// `AddResponse` 0x00690810: text with an icon above 0 shows "(" + its label + ") " + its text and keeps the icon
    /// (0x0069092E, 0x0069096C, 0x006909AC, 0x006909CA, 0x006909E6).
    #[test]
    fn add_response_0x00690810_an_icon_above_zero_brackets_its_label_before_the_text() {
        let label = |icon: i32| {
            assert_eq!(icon, 3);
            Some("Persuade".to_owned())
        };
        assert_eq!(
            reply_text("Why?".to_owned(), 3, label, || panic!("text asks for no continue")),
            ("(Persuade) Why?".to_owned(), 3)
        );
        assert_eq!(
            reply_text("Why?".to_owned(), 1, |_| Some(String::new()), String::new),
            ("() Why?".to_owned(), 1)
        );
    }

    /// `AddResponse` 0x00690810: text with icon 0 or below is shown alone, keeps that icon, and asks for no label (0x0069091B
    /// JLE 0x006909B4).
    #[test]
    fn add_response_0x00690810_an_icon_of_zero_or_below_shows_the_text_alone() {
        let label = |_: i32| -> Option<String> { panic!("no label below icon 1") };
        assert_eq!(
            reply_text("Why?".to_owned(), 0, label, String::new),
            ("Why?".to_owned(), 0)
        );
        assert_eq!(
            reply_text("Why?".to_owned(), -2, label, String::new),
            ("Why?".to_owned(), -2)
        );
    }

    /// `AddResponse` 0x00690810 brackets whatever `GetReplyIconLabel` 0x0068CD80 gives: "???" without the table, "?" and
    /// the Name for a row with StrRef 0.
    #[test]
    fn get_reply_icon_label_0x0068cd80_add_response_brackets_its_fallbacks() {
        let shown = || String::new();
        assert_eq!(
            reply_text("Why?".to_owned(), 3, |_| Some(reply_icon_label(None, |_| None)), shown),
            ("(???) Why?".to_owned(), 3)
        );
        assert_eq!(
            reply_text(
                "Why?".to_owned(),
                4,
                |_| Some(reply_icon_label(Some((0, Some("lie".to_owned()))), |_| None)),
                shown
            ),
            ("(?lie) Why?".to_owned(), 4)
        );
    }
}
