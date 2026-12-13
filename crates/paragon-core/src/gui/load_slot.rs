//! `CClientExoApp::LoadGameFromSlot` (0x005DA500): the box a save that cannot be read shows; and
//! `CClientExoApp::LoadModule`'s (0x005D95C0) box for a module that cannot be opened, named from the save's add-ins
//! (`SaveGame::LoadAddInNames` 0x00647280).
//!
//! The function builds a `SaveGame` and has it read the slot (`SaveGame::LoadFromSlot`). A save that read gives its
//! campaign's name (`GetCampaignResource`); an empty name, which a failed read leaves, frees the `SaveGame` and shows
//! the box (`PopupData` text 0x5B697, its button's label 0x4F76B, its callback 0x00AEB32C's string, shown by
//! `DragonAgeGUISystem::ShowPopup` 0x00606BD0). A name that is there goes to `LoadModule`, which answers 1 only once it
//! has asked for the loading mode (0x005D9A5F) and 0 on a failure, the add-in warning's box included. On a 0 (the `JNZ`
//! at 0x005DA606 not taken) the old `SaveGame` is put back and the app keeps the load to try again (0x005DA608 to
//! 0x005DA65C): the file (+0x218) emptied, the character (+0x234), the slot (+0x250) and the kind (+0x254); a success,
//! and an unreadable save, clear all four (0x005DA744 to 0x005DA76A). Their one reader is that retry, the add-in
//! warning's "load anyway" buttons (`HandleMessage_GUIDialogResultMessage` 0x005DAA30, results 1 and 3:
//! `LoadSelectedSlot` with them, or `LoadGameFromFile` with the file), which is not ported with the add-in warning; so
//! the four are not kept.

use super::mode_effects::{FAIL_POPUP_BUTTON, FAIL_POPUP_EVENT};
use super::{Interface, Notice, Popup};

/// The string `LoadGameFromSlot` gives its box (`LocString::SetStringId` at 0x005DA5E8): TLK 0x5B697, "Unable to
/// open file. Your file may have been corrupted."; also the text of a bad save's failed load (`FailLoad` 0x006C5A60).
pub const LOAD_FAILED_TEXT: i32 = 0x5B697;

/// The string `LoadModule` formats its missing module's box with (`PUSH 0x590B9` at 0x005DA37E, `ECString::Format` at
/// 0x005DA3CF): TLK 0x590B9, `The module "%ls" is missing.`, its `%ls` the module's name.
const MODULE_MISSING_TEXT: i32 = 0x590B9;

/// The label of that box's one button (`PUSH 0x4F76C` at 0x005DA40C, set on the `PopupData`'s first button string,
/// +0x28): TLK 0x4F76C, "Cancel".
const MODULE_MISSING_BUTTON: i32 = 0x4F76C;

/// The message that box's button sends (the string at 0x00B00844, assigned at 0x005DA431), with no number:
/// `CClientExoApp::HandleMessage_GUIDialogResultMessage` (0x005DAA30) then only closes the box.
pub const GUI_DIALOG_RESULT: &str = "CClientExoApp.GUIDialogResult";

/// The languages `LoadAddInNames` compares the options' language with (`g_ClientOptions` +0x118, lower-cased by
/// `String::ToLowerAscii` at 0x00647305, then compared at 0x0064733B and on to 0x00647433), in the order of their name
/// fields after English's: French 0x4026, Italian 0x4027, German 0x4028, Spanish 0x4029, Polish 0x402A, Russian 0x402B,
/// the pseudo-localised 0x402C, Czech 0x402D and Hungarian 0x402E (`AND EAX, 9; ADD EAX, 0x4025` at 0x00647430); any
/// other is English's, 0x4025.
const ADD_IN_NAME_LANGUAGES: [&str; 9] = [
    "fr-fr", "it-it", "de-de", "es-es", "pl-pl", "ru-ru", "pseudo", "cs-cz", "hu-hu",
];

/// The place among an add-in record's ten names of the name `LoadAddInNames` (0x00647280) reads for `language`, the
/// options' language: compared in lower case, English's (0) for one not in [`ADD_IN_NAME_LANGUAGES`]. The names are the
/// save's fields 0x4025 to 0x402E in order, English's first, after the uid's 0x4024 (`PUSH 0x4024` at 0x006474EE), so
/// the field read is 0x4025 and this place.
fn add_in_name_index(language: &str) -> usize {
    let language = language.to_ascii_lowercase();
    ADD_IN_NAME_LANGUAGES
        .iter()
        .position(|l| *l == language)
        .map_or(0, |i| i + 1)
}

/// `SaveGame::LoadAddInNames` (0x00647280): the add-ins the save was made with (its list 0x3E86, `SavegameAddIns`),
/// each its uid and its name in `language` (the name at [`add_in_name_index`]), in the save's order. A record whose
/// name is empty takes its uid for a name (the name's length, the pair's +0x30, tested at 0x006475CA and the uid
/// assigned at 0x006475E5). `add_ins` is each record's uid and its ten names as the save holds them, English's first; a
/// name the record lacks reads empty, as a field the struct lacks reads `ReadWStringById`'s default (an empty string).
/// The list's other shape, plain strings (the field's flag bit 30 clear, the jump at 0x006474AA), gives each string as
/// both uid and name: a reader that keeps it as the uid with no names gets the same answer from the empty name's rule.
pub fn load_add_in_names<'a>(
    add_ins: impl IntoIterator<Item = (&'a str, &'a [String])>,
    language: &str,
) -> Vec<(String, String)> {
    let index = add_in_name_index(language);
    add_ins
        .into_iter()
        .map(|(uid, names)| {
            let name = names.get(index).filter(|n| !n.is_empty()).map_or(uid, String::as_str);
            (uid.to_owned(), name.to_owned())
        })
        .collect()
}

/// The name `LoadModule` (0x005D95C0) gives a module it cannot open: the module's own (its argument), or, for a saved
/// game's load (its last argument set, tested at 0x005DA28D), the name [`load_add_in_names`] (called at 0x005DA2BE on
/// the app's loaded save, +0x14C) gives the first of the save's add-ins whose uid is the module's (`std::operator==`,
/// with case, at 0x005DA305; the name assigned over the module's at 0x005DA359). `add_ins` is none for a load that is
/// not a saved game's.
fn missing_module_name(module: &str, add_ins: Option<&[(String, String)]>) -> String {
    add_ins
        .and_then(|list| list.iter().find(|(uid, _)| uid == module))
        .map_or_else(|| module.to_owned(), |(_, name)| name.clone())
}

pub(super) fn one_button_popup(message: i32, label: i32, callback: &str, argument: Option<String>) -> Popup {
    Popup {
        message,
        kind: 0,
        owner: crate::scripting::value::OBJECT_INVALID,
        input: false,
        default_input: 0,
        notice: Some(Notice {
            label,
            callback: callback.to_owned(),
        }),
        argument,
    }
}

/// The box of a module that cannot be opened (`LoadModule` 0x005D95C0, 0x005DA37E to 0x005DA448, `ShowPopup`
/// 0x00606BD0): its text [`MODULE_MISSING_TEXT`] formatted with `name`, one button labelled [`MODULE_MISSING_BUTTON`]
/// that sends [`GUI_DIALOG_RESULT`]. Like the unreadable save's box it has no popups.gda row, no owner and no input
/// field.
pub fn module_missing_popup(name: String) -> Popup {
    one_button_popup(
        MODULE_MISSING_TEXT,
        MODULE_MISSING_BUTTON,
        GUI_DIALOG_RESULT,
        Some(name),
    )
}

/// The box of a save that cannot be read: its text, and one button, labelled 0x4F76B, that sends `GUI.DialogBoxClosed`
/// (the callback string `FailLoad` gives its box too). It has no popups.gda row, no owner and no input field.
pub fn failed_popup() -> Popup {
    one_button_popup(LOAD_FAILED_TEXT, FAIL_POPUP_BUTTON as i32, FAIL_POPUP_EVENT, None)
}

/// A modal error box when saving to disk fails, naming the affected slot and failure reason.
pub fn save_failed_popup(slot: &str, error: &str) -> Popup {
    let argument = format!("Failed to save game ({slot}): {error}");
    one_button_popup(0, FAIL_POPUP_BUTTON as i32, FAIL_POPUP_EVENT, Some(argument))
}

impl Interface {
    /// Queues a modal error box for a failed save write.
    pub fn save_failed(&mut self, slot: &str, error: &str, string: impl Fn(u32) -> Option<String>) {
        self.show_popup(save_failed_popup(slot, error), FAIL_POPUP_BUTTON as i32, string);
    }

    /// `LoadGameFromSlot` (0x005DA500) with a save that could not be read, or that names no campaign (0x005DA5D6
    /// taken): the box asked for (`ShowPopup` 0x00606BD0, which refuses it while another waits or is up, or where its
    /// button's label does not resolve in `string`, the talk table's lookup), and nothing is loaded.
    pub fn load_game_from_slot_unreadable(&mut self, string: impl Fn(u32) -> Option<String>) {
        self.show_popup(failed_popup(), FAIL_POPUP_BUTTON as i32, string);
    }

    /// `LoadModule` (0x005D95C0) failing to open its module's file (neither the module's own `.cif` nor its
    /// `campaign.cif`: no file, or its handle -1, the jumps at 0x005D9A5F and 0x005D9A69): the box asked for, naming
    /// the module as [`missing_module_name`] does (`ShowPopup` 0x00606BD0 as for the unreadable save's), and nothing is
    /// loaded; `LoadModule` then answers 0 (0x005DA4D2). The host's load ends in an error there, and its save screen
    /// asks no second box.
    pub fn module_missing(
        &mut self,
        module: &str,
        add_ins: Option<&[(String, String)]>,
        string: impl Fn(u32) -> Option<String>,
    ) {
        let popup = module_missing_popup(missing_module_name(module, add_ins));
        self.show_popup(popup, MODULE_MISSING_BUTTON, string);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::World;

    #[test]
    fn save_failure_keeps_the_formatted_argument_with_message_zero() {
        let popup = save_failed_popup("Slot 2", "disk full");
        assert_eq!(popup.message, 0);
        assert_eq!(
            popup.argument.as_deref(),
            Some("Failed to save game (Slot 2): disk full")
        );
        assert_eq!(popup.notice, failed_popup().notice);
    }

    /// A talk table that has every string.
    #[expect(
        clippy::unnecessary_wraps,
        reason = "handed as the talk-table lookup, whose type answers an Option for a string the table lacks"
    )]
    fn any_string(_: u32) -> Option<String> {
        Some(String::new())
    }

    /// `LoadGameFromSlot` 0x005DA5D6 taken: an unreadable save asks for the box with TLK 0x5B697, its one button
    /// 0x4F76B sending `GUI.DialogBoxClosed` (0x005DA6A1 to 0x005DA6F5).
    #[test]
    fn load_game_from_slot_unreadable_shows_the_box() {
        let mut w = World::default();
        w.interface_mut().load_game_from_slot_unreadable(any_string);
        let Some(popup) = &w.interface().popup_pending else {
            panic!("one box asked for");
        };
        assert_eq!(popup.message, LOAD_FAILED_TEXT);
        assert_eq!(LOAD_FAILED_TEXT, 0x5B697);
        let button = popup.notice.as_ref().expect("its one button");
        assert_eq!(button.label, 0x4F76B);
        assert_eq!(button.callback, "GUI.DialogBoxClosed");
        assert_eq!(popup.argument, None, "a plain string, nothing formatted into it");
    }

    /// `ShowPopup` (0x00606BD0, the test at 0x00606BEB): the box is asked for like any other, so with its button's
    /// label 0x4F76B not in the talk table, or another box waiting, it is not taken.
    #[test]
    fn load_game_from_slot_unreadable_asks_show_popup() {
        let mut w = World::default();
        w.interface_mut().load_game_from_slot_unreadable(|_| None);
        assert_eq!(w.interface().popup_pending, None, "the label does not resolve");
        let only_the_label = |id: u32| (id == 0x4F76B).then(String::new);
        w.interface_mut().load_game_from_slot_unreadable(only_the_label);
        assert!(w.interface().popup_pending.is_some());
        w.interface_mut().module_missing("m", None, any_string);
        assert_eq!(
            w.interface().popup_pending.as_ref().map(|p| p.message),
            Some(LOAD_FAILED_TEXT),
            "the second box is refused"
        );
    }

    /// Ten names as a save's add-in record holds them, English's first: each the language's code, so the one read says
    /// which field it came from.
    fn names() -> Vec<String> {
        std::iter::once("English")
            .chain(ADD_IN_NAME_LANGUAGES)
            .map(str::to_owned)
            .collect()
    }

    /// `LoadAddInNames` 0x00647305 to 0x00647433: each of the nine languages reads its own field, the options' language
    /// lower-cased before the comparisons (`ToLowerAscii` at 0x00647305), so any case reads the same field; a language
    /// none of the nine matches reads English's field 0x4025, the first name (0x0064742C). The uid is field 0x4024 as
    /// the save holds it, in every language (0x006474EE, 0x0064752C).
    #[test]
    fn each_language_reads_its_own_name_field_and_any_other_english() {
        let names = names();
        for language in ADD_IN_NAME_LANGUAGES {
            for asked in [language.to_owned(), language.to_ascii_uppercase()] {
                let read = load_add_in_names([("DAO_PRC_Lel", names.as_slice())], &asked);
                assert_eq!(read, [("DAO_PRC_Lel".to_owned(), language.to_owned())], "{asked}");
            }
        }
        assert_eq!(load_add_in_names([("a", names.as_slice())], "Ru-Ru")[0].1, "ru-ru");
        for language in ["en-us", "ja-jp", "fr", "fr-ca", "zh-cn", ""] {
            assert_eq!(add_in_name_index(language), 0, "{language}");
            let read = load_add_in_names([("DAO_PRC_Lel", names.as_slice())], language);
            assert_eq!(read, [("DAO_PRC_Lel".to_owned(), "English".to_owned())], "{language}");
        }
        // The fields from English's 0x4025: French 0x4026 the second name, Hungarian 0x402E the last of ten.
        assert_eq!(add_in_name_index("fr-fr"), 0x4026 - 0x4025);
        assert_eq!(add_in_name_index("hu-hu"), 0x402E - 0x4025);
    }

    /// 0x006475CA to 0x006475E5: a record whose name in the language is empty, or missing, is named by its uid, not by
    /// English's name; a name that is there is kept, though English's differs (0x006475CD taken). The plain-strings
    /// list (0x00647615 to 0x006476C6), a uid with no names, gives each string as both uid and name, whatever the
    /// language.
    #[test]
    fn a_record_with_no_name_in_the_language_is_named_by_its_uid() {
        let full = names();
        let english_only = vec!["Leliana's Song".to_owned()];
        let read = load_add_in_names(
            [
                ("DAO_PRC_CP_1", full.as_slice()),
                ("DAO_PRC_LEL", english_only.as_slice()),
                ("DAO_PRC_GIB", &[][..]),
            ],
            "de-de",
        );
        assert_eq!(
            read,
            [
                ("DAO_PRC_CP_1".to_owned(), "de-de".to_owned()),
                ("DAO_PRC_LEL".to_owned(), "DAO_PRC_LEL".to_owned()),
                ("DAO_PRC_GIB".to_owned(), "DAO_PRC_GIB".to_owned()),
            ]
        );
        let read = load_add_in_names([("DAO_PRC_LEL", english_only.as_slice())], "en-us");
        assert_eq!(read[0].1, "Leliana's Song");
        let mut emptied = names();
        emptied[add_in_name_index("it-it")] = String::new();
        assert_eq!(
            load_add_in_names([("DAO_PRC_LEL", emptied.as_slice())], "it-it")[0].1,
            "DAO_PRC_LEL"
        );
        for language in ["en-us", "pl-pl", "hu-hu"] {
            let read = load_add_in_names([("DAO_PRC_GIB", &[][..])], language);
            assert_eq!(
                read,
                [("DAO_PRC_GIB".to_owned(), "DAO_PRC_GIB".to_owned())],
                "{language}"
            );
        }
    }

    /// 0x006474D3 and the loop from 0: one entry per element of the list, in its order, duplicates kept; a save made
    /// with no add-ins gives none.
    #[test]
    fn every_record_is_kept_in_the_saves_order() {
        let a = vec!["A".to_owned()];
        let b = vec!["B".to_owned()];
        let read = load_add_in_names([("b", b.as_slice()), ("a", a.as_slice()), ("b", a.as_slice())], "en-us");
        assert_eq!(
            read,
            [
                ("b".to_owned(), "B".to_owned()),
                ("a".to_owned(), "A".to_owned()),
                ("b".to_owned(), "A".to_owned()),
            ]
        );
        let none: [(&str, &[String]); 0] = [];
        assert!(load_add_in_names(none, "de-de").is_empty());
    }

    /// 0x005DA28D to 0x005DA359: a saved game's missing module is named by the first add-in of the save whose uid is
    /// the module's, compared with case; one the save does not list, or a load that is not a save's, keeps the module's
    /// name.
    #[test]
    fn a_saved_games_missing_module_takes_its_add_ins_name() {
        let add_ins = vec![
            ("DAO_PRC_LEL".to_owned(), "Leliana's Song".to_owned()),
            ("DAO_PRC_LEL".to_owned(), "a second record".to_owned()),
        ];
        assert_eq!(missing_module_name("DAO_PRC_LEL", Some(&add_ins)), "Leliana's Song");
        assert_eq!(missing_module_name("dao_prc_lel", Some(&add_ins)), "dao_prc_lel");
        assert_eq!(missing_module_name("DAO_PRC_GIB", Some(&add_ins)), "DAO_PRC_GIB");
        assert_eq!(missing_module_name("DAO_PRC_LEL", None), "DAO_PRC_LEL");
    }

    /// 0x005DA37E to 0x005DA448: the box's text is TLK 0x590B9 with the name formatted in, its one button TLK 0x4F76C
    /// sending `CClientExoApp.GUIDialogResult` with no number; nothing else is asked.
    #[test]
    fn the_missing_modules_box_names_it_with_one_button() {
        let mut w = World::default();
        let add_ins = vec![("DAO_PRC_LEL".to_owned(), "Leliana's Song".to_owned())];
        w.interface_mut()
            .module_missing("DAO_PRC_LEL", Some(&add_ins), any_string);
        let Some(popup) = &w.interface().popup_pending else {
            panic!("one box asked for");
        };
        assert_eq!((popup.message, MODULE_MISSING_TEXT), (0x590B9, 0x590B9));
        assert_eq!(popup.argument.as_deref(), Some("Leliana's Song"));
        let button = popup.notice.as_ref().expect("its one button");
        assert_eq!(button.label, 0x4F76C);
        assert_eq!(button.callback, "CClientExoApp.GUIDialogResult");
        assert_eq!((popup.kind, popup.input), (0, false));
    }
}
