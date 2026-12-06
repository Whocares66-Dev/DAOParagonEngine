//! `CClientExoApp::LoadGameFromSlot` (0x005DA500): what the app keeps of the save it loaded, and the box a save that cannot
//! be read shows; and `CClientExoApp::LoadModule`'s (0x005D95C0) box for a module that cannot be opened, named from the
//! save's add-ins (`SaveGame::LoadAddInNames` 0x00647280).
//!
//! The function builds a `SaveGame` and has it read the slot (`SaveGame::LoadFromSlot`). A save that read gives its
//! campaign's name (`GetCampaignResource`); an empty name, which a failed read leaves, frees the `SaveGame`
//! and shows the box (`PopupData` text 0x5B697, its button's label 0x4F76B, its callback 0x00AEB32C's string, shown by
//! `DragonAgeGUISystem::ShowPopup` 0x00606BD0). A name that is there goes to `LoadModule`: a result of 0 is a
//! success, which records the character (+0x234), the slot (+0x250) and the kind (+0x254); any other result is a failure.
//! Both failures leave the character empty and the slot and kind 0 (the app keeps a `SaveGame` of its own at +0x14C: the
//! host's loaded game).
//!
//! The app's string at +0x218 (cleared on every outcome) has no reader in the world and is not kept.

use super::mode_effects::{FAIL_POPUP_BUTTON, FAIL_POPUP_EVENT};
use super::{Interface, Notice, Popup};

/// The string `LoadGameFromSlot` gives its box (`LocString::SetStringId` at 0x005DA5E8): TLK 0x5B697, "Unable to
/// open file. Your file may have been corrupted."; also the text of a bad save's failed load (`FailLoad` 0x006C5A60).
pub const LOAD_FAILED_TEXT: i32 = 0x5B697;

/// The save the app has loaded by slot: `CClientExoApp` +0x234 (the character's folder), +0x250 (the slot) and +0x254 (the
/// kind). Empty, 0 and 0 when none has, or after a load that failed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LoadedSlot {
    pub character: String,
    pub slot: i32,
    pub kind: i32,
}

/// How a `LoadGameFromSlot` ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SlotLoad {
    /// The save read and its module loaded (`LoadModule` 0): the character, slot and kind asked for.
    Loaded { character: String, slot: i32, kind: i32 },
    /// The save could not be read, or it names no campaign (0x005DA5D6 taken).
    Unreadable,
    /// The save read but its module did not load (`LoadModule` not 0, 0x005DA606 taken).
    ModuleFailed,
}

/// The string `LoadModule` formats its missing module's box with (`PUSH 0x590B9` at 0x005DA37E, `ECString::Format` at
/// 0x005DA3CF): TLK 0x590B9, `The module "%ls" is missing.`, its `%ls` the module's name.
pub const MODULE_MISSING_TEXT: i32 = 0x590B9;

/// The label of that box's one button (`PUSH 0x4F76C` at 0x005DA40C, set on the `PopupData`'s first button string, +0x28):
/// TLK 0x4F76C, "Cancel".
pub const MODULE_MISSING_BUTTON: i32 = 0x4F76C;

/// The message that box's button sends (the string at 0x00B00844, assigned at 0x005DA431), with no number:
/// `CClientExoApp::HandleMessage_GUIDialogResultMessage` (0x005DAA30) then only closes the box.
pub const GUI_DIALOG_RESULT: &str = "CClientExoApp.GUIDialogResult";

/// The languages `LoadAddInNames` compares the options' language with (`g_ClientOptions` +0x118, lower-cased by
/// `String::ToLowerAscii` at 0x00647305, then compared at 0x0064733B and on to 0x00647433), in the order of their name
/// fields after English's: French 0x4026, Italian 0x4027, German 0x4028, Spanish 0x4029, Polish 0x402A, Russian 0x402B,
/// the pseudo-localised 0x402C, Czech 0x402D and Hungarian 0x402E (`AND EAX, 9; ADD EAX, 0x4025` at 0x00647430); any other
/// is English's, 0x4025.
pub const ADD_IN_NAME_LANGUAGES: [&str; 9] = [
    "fr-fr", "it-it", "de-de", "es-es", "pl-pl", "ru-ru", "pseudo", "cs-cz", "hu-hu",
];

/// The place among an add-in record's ten names of the name `LoadAddInNames` (0x00647280) reads for `language`, the
/// options' language: compared in lower case, English's (0) for one not in [`ADD_IN_NAME_LANGUAGES`]. The names are the
/// save's fields 0x4025 to 0x402E in order, English's first, after the uid's 0x4024 (`PUSH 0x4024` at 0x006474EE), so the
/// field read is 0x4025 and this place.
pub fn add_in_name_index(language: &str) -> usize {
    let language = language.to_ascii_lowercase();
    ADD_IN_NAME_LANGUAGES
        .iter()
        .position(|l| *l == language)
        .map_or(0, |i| i + 1)
}

/// `SaveGame::LoadAddInNames` (0x00647280): the add-ins the save was made with (its list 0x3E86, `SavegameAddIns`), each
/// its uid and its name in `language` (the name at [`add_in_name_index`]), in the save's order.
/// A record whose name is empty takes its uid for a name (the name's length, the pair's +0x30, tested at 0x006475CA and the
/// uid assigned at 0x006475E5). `add_ins` is each record's uid and its ten names as the save holds them, English's first; a
/// name the record lacks reads empty, as a field the struct lacks reads `ReadWStringById`'s default (an empty string). The
/// list's other shape, plain strings (the field's flag bit 30 clear, the jump at 0x006474AA), gives each string as both
/// uid and name: a reader that keeps it as the uid with no names gets the same answer from the empty name's rule.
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
/// game's load (its last argument set, tested at 0x005DA28D), the name [`load_add_in_names`] (called at 0x005DA2BE on the
/// app's loaded save, +0x14C) gives the first of the save's add-ins whose uid is the module's (`std::operator==`, with
/// case, at 0x005DA305; the name assigned over the module's at 0x005DA359). `add_ins` is none for a load that is not a
/// saved game's.
pub fn missing_module_name(module: &str, add_ins: Option<&[(String, String)]>) -> String {
    add_ins
        .and_then(|list| list.iter().find(|(uid, _)| uid == module))
        .map_or_else(|| module.to_owned(), |(_, name)| name.clone())
}

/// The box of a module that cannot be opened (`LoadModule` 0x005D95C0, 0x005DA37E to 0x005DA448, `ShowPopup` 0x00606BD0):
/// its text [`MODULE_MISSING_TEXT`] formatted with `name`, one button labelled [`MODULE_MISSING_BUTTON`] that sends
/// [`GUI_DIALOG_RESULT`]. Like the unreadable save's box it has no popups.gda row, no owner and no input field.
pub fn module_missing_popup(name: String) -> Popup {
    Popup {
        message: MODULE_MISSING_TEXT,
        kind: 0,
        owner: crate::scripting::value::OBJECT_INVALID,
        input: false,
        default_input: 0,
        notice: Some(Notice {
            label: MODULE_MISSING_BUTTON,
            callback: GUI_DIALOG_RESULT.to_owned(),
        }),
        argument: Some(name),
    }
}

/// The box of a save that cannot be read: its text, and one button, labelled 0x4F76B, that sends `GUI.DialogBoxClosed`
/// (the callback string `FailLoad` gives its box too). It has no popups.gda row, no owner and no input field.
pub fn failed_popup() -> Popup {
    Popup {
        message: LOAD_FAILED_TEXT,
        kind: 0,
        owner: crate::scripting::value::OBJECT_INVALID,
        input: false,
        default_input: 0,
        notice: Some(Notice {
            label: FAIL_POPUP_BUTTON as i32,
            callback: FAIL_POPUP_EVENT.to_owned(),
        }),
        argument: None,
    }
}

impl Interface {
    /// The end of a `LoadGameFromSlot` (0x005DA500): a success records the character, slot and kind (0x005DA655 to
    /// 0x005DA668); an unreadable save asks for the box (the GUI system, when there is one, shows it: the host's popup
    /// gate refuses it while another is up, as `ShowPopup` does) and both failures reset the record (0x005DA747 to 0x005DA761).
    pub fn load_game_from_slot(&mut self, result: SlotLoad) {
        match result {
            SlotLoad::Loaded { character, slot, kind } => self.loaded_slot = LoadedSlot { character, slot, kind },
            SlotLoad::Unreadable => {
                self.popups.push(failed_popup());
                self.loaded_slot = LoadedSlot::default();
            }
            SlotLoad::ModuleFailed => self.loaded_slot = LoadedSlot::default(),
        }
    }

    /// `LoadModule` (0x005D95C0) failing to open its module's file (neither the module's own `.cif` nor its
    /// `campaign.cif`: no file, or its handle -1, the jumps at 0x005D9A5F and 0x005D9A69): the box asked for, naming the
    /// module as [`missing_module_name`] does, and nothing is loaded; `LoadModule` then answers 0 (0x005DA4D2). The host's
    /// load ends in an error there, which its save screen hands to [`Interface::load_game_from_slot`] as
    /// [`SlotLoad::ModuleFailed`]: no second box.
    pub fn module_missing(&mut self, module: &str, add_ins: Option<&[(String, String)]>) {
        self.popups
            .push(module_missing_popup(missing_module_name(module, add_ins)));
    }
}

#[cfg(test)]
// `CClientExoApp::LoadGameFromSlot` (0x005DA500): the box of a save that cannot be read and the record of the slot loaded.
mod load_game_from_slot_tests {
    use crate::gui::load_slot::{LOAD_FAILED_TEXT, LoadedSlot, SlotLoad};
    use crate::world::World;

    /// 0x005DA5D6 taken: an unreadable save asks for the box with TLK 0x5B697 and resets the record (0x005DA747 to 0x005DA761).
    #[test]
    fn load_game_from_slot_unreadable_shows_the_box_and_resets_the_slot() {
        let mut w = World::default();
        w.interface_mut().load_game_from_slot(SlotLoad::Loaded {
            character: "Hero".into(),
            slot: 4,
            kind: 1,
        });
        w.interface_mut().load_game_from_slot(SlotLoad::Unreadable);
        assert_eq!(w.interface().loaded_slot, LoadedSlot::default());
        let [popup] = w.interface().popups.as_slice() else {
            panic!("one box asked for");
        };
        assert_eq!(popup.message, LOAD_FAILED_TEXT);
        assert_eq!(LOAD_FAILED_TEXT, 0x5B697);
        let button = popup.notice.as_ref().expect("its one button");
        assert_eq!(button.label, 0x4F76B);
        assert_eq!(button.callback, "GUI.DialogBoxClosed");
        assert_eq!(popup.argument, None, "a plain string, nothing formatted into it");
    }

    /// 0x005DA606 taken: a module that fails to load resets the record and shows no box.
    #[test]
    fn load_game_from_slot_module_failure_resets_without_a_box() {
        let mut w = World::default();
        w.interface_mut().load_game_from_slot(SlotLoad::Loaded {
            character: "Hero".into(),
            slot: 4,
            kind: 1,
        });
        w.interface_mut().load_game_from_slot(SlotLoad::ModuleFailed);
        assert_eq!(w.interface().loaded_slot, LoadedSlot::default());
        assert!(w.interface().popups.is_empty());
    }

    /// 0x005DA655 to 0x005DA668: a success records the character, slot and kind (+0x234, +0x250, +0x254).
    #[test]
    fn load_game_from_slot_success_records_character_slot_and_kind() {
        let mut w = World::default();
        w.interface_mut().load_game_from_slot(SlotLoad::Loaded {
            character: "Hero".into(),
            slot: 4,
            kind: 1,
        });
        assert_eq!(
            w.interface().loaded_slot,
            LoadedSlot {
                character: "Hero".into(),
                slot: 4,
                kind: 1
            }
        );
        assert!(w.interface().popups.is_empty());
    }
}

#[cfg(test)]
// `SaveGame::LoadAddInNames` (0x00647280) and `CClientExoApp::LoadModule`'s missing module box (0x005D95C0).
mod missing_module_tests {
    use super::*;
    use crate::world::World;

    /// Ten names as a save's add-in record holds them, English's first: each the language's code, so the one read says
    /// which field it came from.
    fn names() -> Vec<String> {
        std::iter::once("English")
            .chain(ADD_IN_NAME_LANGUAGES)
            .map(str::to_owned)
            .collect()
    }

    /// 0x00647305 to 0x00647433: each of the nine languages reads its own field, the language compared in lower case
    /// (`ToLowerAscii` first), and any other language English's 0x4025.
    #[test]
    fn each_language_reads_its_own_name_field_and_any_other_english() {
        let names = names();
        for language in ADD_IN_NAME_LANGUAGES {
            let read = load_add_in_names([("DAO_PRC_LEL", names.as_slice())], &language.to_ascii_uppercase());
            assert_eq!(read, [("DAO_PRC_LEL".to_owned(), language.to_owned())]);
        }
        for language in ["en-us", "ja-jp", ""] {
            let read = load_add_in_names([("DAO_PRC_LEL", names.as_slice())], language);
            assert_eq!(read[0].1, "English", "{language}");
        }
        // The fields from English's 0x4025: French 0x4026 the second name, Hungarian 0x402E the last of ten.
        assert_eq!(add_in_name_index("fr-fr"), 0x4026 - 0x4025);
        assert_eq!(add_in_name_index("hu-hu"), 0x402E - 0x4025);
    }

    /// 0x006475CA: a record whose name in the language is empty, or missing, is named by its uid; the save's order is kept.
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
    }

    /// 0x00647305: the options' language is lower-cased before the comparisons, so any case reads the same field.
    #[test]
    fn the_language_is_compared_in_lower_case() {
        let names = names();
        for language in ["RU-RU", "Ru-Ru", "ru-ru"] {
            let read = load_add_in_names([("a", names.as_slice())], language);
            assert_eq!(read[0].1, "ru-ru", "{language}");
        }
        assert_eq!(add_in_name_index("PSEUDO"), add_in_name_index("pseudo"));
    }

    /// 0x0064742C: a language none of the nine matches reads English's field 0x4025, the first name.
    #[test]
    fn an_unknown_language_reads_the_english_name() {
        let names = names();
        for language in ["en-us", "fr", "fr-ca", "zh-cn", ""] {
            assert_eq!(add_in_name_index(language), 0, "{language}");
            assert_eq!(load_add_in_names([("a", names.as_slice())], language)[0].1, "English");
        }
    }

    /// 0x006474EE / 0x0064752C: the uid is field 0x4024 as the save holds it, in every language.
    #[test]
    fn the_uid_is_the_records_own_in_every_language() {
        let names = names();
        for language in ["fr-fr", "hu-hu", "en-us"] {
            let read = load_add_in_names([("DAO_PRC_Lel", names.as_slice())], language);
            assert_eq!(read[0].0, "DAO_PRC_Lel");
        }
    }

    /// 0x006475CA to 0x006475E5: an empty name in the language takes the uid, not English's name.
    #[test]
    fn an_empty_name_takes_the_uid_not_english() {
        let mut names = names();
        names[add_in_name_index("it-it")] = String::new();
        let read = load_add_in_names([("DAO_PRC_LEL", names.as_slice())], "it-it");
        assert_eq!(read[0].1, "DAO_PRC_LEL");
    }

    /// 0x006475CD taken: a name that is there is kept, though English's differs.
    #[test]
    fn a_name_in_the_language_is_kept_over_english() {
        let names = vec!["Leliana's Song".to_owned(), "La chanson de Leliana".to_owned()];
        let read = load_add_in_names([("DAO_PRC_LEL", names.as_slice())], "fr-fr");
        assert_eq!(read[0].1, "La chanson de Leliana");
    }

    /// 0x006474D3 and the loop from 0: one entry per element of the list, in its order, duplicates kept.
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
    }

    /// A save made with no add-ins gives none.
    #[test]
    fn a_save_with_no_add_ins_gives_none() {
        let none: [(&str, &[String]); 0] = [];
        assert!(load_add_in_names(none, "de-de").is_empty());
    }

    /// 0x00647615 to 0x006476C6: the plain-strings list gives each string as both uid and name, whatever the language.
    #[test]
    fn a_plain_string_is_both_uid_and_name() {
        for language in ["en-us", "pl-pl", "hu-hu"] {
            let read = load_add_in_names([("DAO_PRC_GIB", &[][..])], language);
            assert_eq!(read, [("DAO_PRC_GIB".to_owned(), "DAO_PRC_GIB".to_owned())]);
        }
    }

    /// 0x005DA28D to 0x005DA359: a saved game's missing module is named by the first add-in of the save whose uid is the
    /// module's, compared with case; one the save does not list, or a load that is not a save's, keeps the module's name.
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
    /// sending `CClientExoApp.GUIDialogResult` with no number; nothing else is asked and the slot record is not touched.
    #[test]
    fn the_missing_modules_box_names_it_with_one_button() {
        let mut w = World::default();
        let add_ins = vec![("DAO_PRC_LEL".to_owned(), "Leliana's Song".to_owned())];
        w.interface_mut().module_missing("DAO_PRC_LEL", Some(&add_ins));
        let [popup] = w.interface().popups.as_slice() else {
            panic!("one box asked for");
        };
        assert_eq!((popup.message, MODULE_MISSING_TEXT), (0x590B9, 0x590B9));
        assert_eq!(popup.argument.as_deref(), Some("Leliana's Song"));
        let button = popup.notice.as_ref().expect("its one button");
        assert_eq!(button.label, 0x4F76C);
        assert_eq!(button.callback, "CClientExoApp.GUIDialogResult");
        assert_eq!((popup.kind, popup.input), (0, false));
        assert_eq!(w.interface().loaded_slot, crate::gui::load_slot::LoadedSlot::default());
    }
}
