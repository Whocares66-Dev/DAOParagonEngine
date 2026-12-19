//! `CClientExoApp::LoadGameFromSlot` (0x005DA500), `CClientExoApp::LoadModule` (0x005D95C0), and
//! `AddInsManager::ClassifyAddInFiles` (0x005F5B10): the boxes an unreadable save, a missing campaign module, or
//! unauthorized/missing/disabled save add-ins show (`SaveGame::LoadAddInNames` 0x00647280), together with the retry
//! state kept for `CClientExoApp::HandleMessage_GUIDialogResultMessage` (0x005DAA30).
//!
//! `LoadGameFromSlot` builds a `SaveGame` and reads the slot (`SaveGame::LoadFromSlot`). A save that read gives its
//! campaign's name (`GetCampaignResource`); an empty name frees the `SaveGame` and shows the box (`PopupData` text
//! 0x5B697, button 0x4F76B sending `GUI.DialogBoxClosed`, shown by `DragonAgeGUISystem::ShowPopup` 0x00606BD0). A
//! campaign name goes to `LoadModule`, which checks that the module `.cif` opens and then (for a saved game, unless
//! `addInWarningAccepted` is set) calls `AddInsManager::ClassifyAddInFiles` (0x005F5B10). On any failure `LoadModule`
//! shows the corresponding popup and returns 0; `LoadGameFromSlot` / `LoadGameFromFile` keep the pending save so
//! `HandleMessage_GUIDialogResultMessage` (0x005DAA30) can retry it after enabling disabled add-ins (answer 1) or
//! confirming force-load (answers 2 then 3). On success `LoadModule` resets `addInWarningAccepted` and clears the
//! kept retry state.

use super::mode_effects::{FAIL_POPUP_BUTTON, FAIL_POPUP_EVENT};
use super::{Interface, Notice, Popup};
use paragon_formats::addins::AddInRecord;

/// The string `LoadGameFromSlot` gives its box (`LocString::SetStringId` at 0x005DA5E8): TLK 0x5B697, "Unable to
/// open file. Your file may have been corrupted."; also the text of a bad save's failed load (`FailLoad` 0x006C5A60).
pub const LOAD_FAILED_TEXT: i32 = 0x5B697;

/// The string `LoadModule` formats its missing module's box with (`PUSH 0x590B9` at 0x005DA37E, `ECString::Format` at
/// 0x005DA3CF): TLK 0x590B9, `The module "%ls" is missing.`, its `%ls` the module's name.
const MODULE_MISSING_TEXT: i32 = 0x590B9;

/// The label of that box's one button (`PUSH 0x4F76C` at 0x005DA40C, set on the `PopupData`'s first button string,
/// +0x28): TLK 0x4F76C, "Cancel" (also the cancel button of the add-in warning boxes at `CClientExoApp.cpp:1965` and
/// `CClientExoApp.cpp:2158`).
pub const MODULE_MISSING_BUTTON: i32 = 0x4F76C;

/// `LoadModule` (`CClientExoApp.cpp:1928`) unauthorized add-in prompt header: TLK 0x4C4C80.
pub const ADD_IN_UNAUTHORIZED_TEXT: i32 = 0x4C4C80;

/// `LoadModule` (`CClientExoApp.cpp:1942`) missing add-in prompt header: TLK 0x590BB.
pub const ADD_IN_MISSING_TEXT: i32 = 0x590BB;

/// `LoadModule` (`CClientExoApp.cpp:1951`) disabled add-in prompt header: TLK 0x590BA.
pub const ADD_IN_DISABLED_TEXT: i32 = 0x590BA;

/// `HandleMessage_GUIDialogResultMessage` (`CClientExoApp.cpp:2152`, answer 2) force-load confirmation text:
/// TLK 0x62A52.
pub const ADD_IN_FORCE_LOAD_CONFIRM_TEXT: i32 = 0x62A52;

/// Force-load button label (`CClientExoApp.cpp:1963, 2156`): TLK 0x60AFD.
pub const ADD_IN_FORCE_LOAD_BUTTON: i32 = 0x60AFD;

/// Enable-and-load button label (`CClientExoApp.cpp:1959`): TLK 0x5DEBE.
pub const ADD_IN_ENABLE_AND_LOAD_BUTTON: i32 = 0x5DEBE;

/// The message that box's button sends (the string at 0x00B00844, assigned at 0x005DA431), with no number:
/// `CClientExoApp::HandleMessage_GUIDialogResultMessage` (0x005DAA30) then only closes the box.
pub const GUI_DIALOG_RESULT: &str = "CClientExoApp.GUIDialogResult";

/// Callback sent by the disabled add-in prompt's "Enable and Load" button (`CClientExoApp.cpp:1958`).
pub const GUI_DIALOG_RESULT_ENABLE: &str = "CClientExoApp.GUIDialogResult 1 0";

/// Callback sent by the missing/disabled add-in prompt's "Force Load" button (`CClientExoApp.cpp:1964`).
pub const GUI_DIALOG_RESULT_FORCE_PROMPT: &str = "CClientExoApp.GUIDialogResult 2 0";

/// Callback sent by the second confirmation prompt's "Force Load" button (`CClientExoApp.cpp:2157`).
pub const GUI_DIALOG_RESULT_FORCE_CONFIRM: &str = "CClientExoApp.GUIDialogResult 3 0";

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

/// Output of [`classify_add_in_files`] (`AddInsManager::ClassifyAddInFiles`, `AddInsManager.cpp:1208-1246`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AddInClassification {
    /// Display names of save add-ins with no installed record (`out1`, `missingAddInNames`).
    pub missing_names: Vec<String>,
    /// Display names of installed but disabled save add-ins (`out2`, `disabledAddInNames`).
    pub disabled_names: Vec<String>,
    /// UIDs of installed but disabled save add-ins (`out3`, `disabledAddInUids`).
    pub disabled_uids: Vec<String>,
    /// Display names of installed save add-ins requiring authorization that are unauthorized
    /// (`out4`, `unauthorizedAddInNames`).
    pub unauthorized_names: Vec<String>,
}

impl AddInClassification {
    /// `AreAllClassified` (`AddInsManager.cpp:47`): true when unauthorized, missing, and disabled lists are all empty.
    pub fn is_ok(&self) -> bool {
        self.unauthorized_names.is_empty() && self.missing_names.is_empty() && self.disabled_names.is_empty()
    }
}

/// `AddInsManager::ClassifyAddInFiles` (0x005F5B10): classifies each `(uid, display_name)` from
/// [`load_add_in_names`] against installed `records`, matching UIDs case-insensitively in ASCII
/// (`AddInRecord::operator==` 0x005ECA90, `ContainsAddInRecord` 0x005F18A0, `IndexOfAddInRecord` 0x005F1910):
/// - no matching installed record: appends `display_name` to `missing_names`;
/// - matching record with `!enabled`: appends `display_name` to `disabled_names` and `uid` to `disabled_uids`;
/// - matching record with `requires_authorization && !authorized`: appends `display_name` to `unauthorized_names`.
pub fn classify_add_in_files(save_add_ins: &[(String, String)], records: &[AddInRecord]) -> AddInClassification {
    let mut out = AddInClassification::default();
    for (uid, display_name) in save_add_ins {
        let Some(record) = records.iter().find(|r| r.uid.eq_ignore_ascii_case(uid)) else {
            out.missing_names.push(display_name.clone());
            continue;
        };
        if !record.enabled {
            out.disabled_names.push(display_name.clone());
            out.disabled_uids.push(uid.clone());
        }
        if record.requires_authorization && !record.authorized {
            out.unauthorized_names.push(display_name.clone());
        }
    }
    out
}

/// Pending save-load retry state and force-load acceptance flag kept on [`Interface`] for `CClientExoApp::LoadModule`
/// (`CClientExoApp.cpp:1917-2017`) and `HandleMessage_GUIDialogResultMessage` (`CClientExoApp.cpp:2131-2170`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AddInLoadState {
    /// Save identifier kept for retry when `LoadModule` stops on missing or disabled add-ins.
    pub pending_save: Option<String>,
    /// UIDs of disabled add-ins recorded by [`classify_add_in_files`] (`disabledAddInUids`).
    pub disabled_uids: Vec<String>,
    /// Set by dialog answer 3 (`CClientExoApp.cpp:2164`) so the retry bypasses [`classify_add_in_files`], then reset
    /// when the load enters loading or is cancelled (`CClientExoApp.cpp:2016`).
    pub warning_accepted: bool,
}

impl AddInLoadState {
    /// Resets the pending retry save, disabled UID list, and `warning_accepted` flag.
    pub fn clear(&mut self) {
        self.pending_save = None;
        self.disabled_uids.clear();
        self.warning_accepted = false;
    }
}

/// Host follow-up returned by `handle_message_gui_dialog_result_message` (`CClientExoApp.cpp:2131-2170`) after
/// closing the active dialog box.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GuiDialogAction {
    /// Dialog closed with no reload (cancel / bare `0`, unknown answer, or no pending save).
    Closed,
    /// Answer `1` ("Enable and Load"): enable `disabled_uids` and re-request loading `save`.
    EnableAndLoad { save: String, disabled_uids: Vec<String> },
    /// Answer `2` ("Force Load"): second confirmation box (TLK 0x62A52) queued; wait for answer `3` or cancel.
    ConfirmForceLoad,
    /// Answer `3` ("Force Load" confirmed): `warning_accepted` is set; re-request loading `save`.
    ForceLoad { save: String },
}

fn engine_popup(
    message: i32,
    first_label: i32,
    first_callback: &str,
    extra_buttons: Vec<Notice>,
    appended_lines: Vec<String>,
) -> Popup {
    Popup {
        appended_lines,
        extra_buttons,
        ..one_button_popup(message, first_label, first_callback, None)
    }
}

/// Builds the unauthorized add-in popup (`CClientExoApp.cpp:1926-1936`): TLK 0x4C4C80 with `\n`-separated add-in names
/// and one OK button (TLK 0x4F76B -> `GUI.DialogBoxClosed`).
pub fn add_in_unauthorized_popup(names: Vec<String>) -> Popup {
    engine_popup(
        ADD_IN_UNAUTHORIZED_TEXT,
        FAIL_POPUP_BUTTON as i32,
        FAIL_POPUP_EVENT,
        Vec::new(),
        names,
    )
}

/// Builds the missing add-in popup (`CClientExoApp.cpp:1940-1948, 1963-1967`): TLK 0x590BB with `\n`-separated add-in
/// names, button 0 Force Load (TLK 0x60AFD -> `CClientExoApp.GUIDialogResult 2 0`), and button 1 Cancel (TLK 0x4F76C
/// -> `CClientExoApp.GUIDialogResult`).
pub fn add_in_missing_popup(names: Vec<String>) -> Popup {
    engine_popup(
        ADD_IN_MISSING_TEXT,
        ADD_IN_FORCE_LOAD_BUTTON,
        GUI_DIALOG_RESULT_FORCE_PROMPT,
        vec![Notice {
            label: MODULE_MISSING_BUTTON,
            callback: GUI_DIALOG_RESULT.to_owned(),
        }],
        names,
    )
}

/// Builds the disabled add-in popup (`CClientExoApp.cpp:1950-1967`): TLK 0x590BA with `\n`-separated add-in names,
/// button 0 Force Load (TLK 0x60AFD -> `CClientExoApp.GUIDialogResult 2 0`), button 1 Enable and Load (TLK 0x5DEBE ->
/// `CClientExoApp.GUIDialogResult 1 0`), and button 2 Cancel (TLK 0x4F76C -> `CClientExoApp.GUIDialogResult`).
pub fn add_in_disabled_popup(names: Vec<String>) -> Popup {
    engine_popup(
        ADD_IN_DISABLED_TEXT,
        ADD_IN_FORCE_LOAD_BUTTON,
        GUI_DIALOG_RESULT_FORCE_PROMPT,
        vec![
            Notice {
                label: ADD_IN_ENABLE_AND_LOAD_BUTTON,
                callback: GUI_DIALOG_RESULT_ENABLE.to_owned(),
            },
            Notice {
                label: MODULE_MISSING_BUTTON,
                callback: GUI_DIALOG_RESULT.to_owned(),
            },
        ],
        names,
    )
}

/// Builds the second force-load confirmation popup (`CClientExoApp.cpp:2151-2161`, dialog answer 2): TLK 0x62A52,
/// button 0 Force Load (TLK 0x60AFD -> `CClientExoApp.GUIDialogResult 3 0`), and button 1 Cancel (TLK 0x4F76C ->
/// `CClientExoApp.GUIDialogResult`).
pub fn add_in_force_load_confirm_popup() -> Popup {
    engine_popup(
        ADD_IN_FORCE_LOAD_CONFIRM_TEXT,
        ADD_IN_FORCE_LOAD_BUTTON,
        GUI_DIALOG_RESULT_FORCE_CONFIRM,
        vec![Notice {
            label: MODULE_MISSING_BUTTON,
            callback: GUI_DIALOG_RESULT.to_owned(),
        }],
        Vec::new(),
    )
}

/// Selects the add-in warning popup in `CClientExoApp::LoadModule` priority order (`CClientExoApp.cpp:1926-1967`):
/// unauthorized first, then missing, then disabled; `None` when `classification.is_ok()`.
pub fn add_in_warning_popup(classification: &AddInClassification) -> Option<Popup> {
    if !classification.unauthorized_names.is_empty() {
        Some(add_in_unauthorized_popup(classification.unauthorized_names.clone()))
    } else if !classification.missing_names.is_empty() {
        Some(add_in_missing_popup(classification.missing_names.clone()))
    } else if !classification.disabled_names.is_empty() {
        Some(add_in_disabled_popup(classification.disabled_names.clone()))
    } else {
        None
    }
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
        notice: Some(Notice {
            label,
            callback: callback.to_owned(),
        }),
        argument,
        ..Popup::default()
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
        let button = popup.notice.unwrap();
        assert_eq!(button.label, 0x4F76B);
        assert_eq!(button.callback, "GUI.DialogBoxClosed");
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
        assert_eq!(popup.message, 0x5B697);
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

    /// SaveGame::LoadAddInNames (0x00647280) reads the fields 0x4025 through 0x402E.
    /// Give the record distinct values independent of the language lookup under test.
    fn names() -> [String; 10] {
        [
            "English",
            "French",
            "Italian",
            "German",
            "Spanish",
            "Polish",
            "Russian",
            "Pseudo",
            "Czech",
            "Hungarian",
        ]
        .map(str::to_owned)
    }

    #[test]
    fn each_language_reads_its_own_name_field_and_any_other_english() {
        let names = names();
        for (language, expected) in [
            ("fr-fr", "French"),
            ("it-it", "Italian"),
            ("de-de", "German"),
            ("es-es", "Spanish"),
            ("pl-pl", "Polish"),
            ("ru-ru", "Russian"),
            ("Ru-Ru", "Russian"),
            ("pseudo", "Pseudo"),
            ("cs-cz", "Czech"),
            ("hu-hu", "Hungarian"),
            ("en-us", "English"),
            ("ja-jp", "English"),
            ("fr", "English"),
            ("fr-ca", "English"),
            ("zh-cn", "English"),
            ("", "English"),
        ] {
            for asked in [language.to_owned(), language.to_ascii_uppercase()] {
                let read = load_add_in_names([("DAO_PRC_Lel", names.as_slice())], &asked);
                assert_eq!(read, [("DAO_PRC_Lel".to_owned(), expected.to_owned())], "{asked}");
            }
        }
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
                ("DAO_PRC_CP_1".to_owned(), "German".to_owned()),
                ("DAO_PRC_LEL".to_owned(), "DAO_PRC_LEL".to_owned()),
                ("DAO_PRC_GIB".to_owned(), "DAO_PRC_GIB".to_owned()),
            ]
        );
        let read = load_add_in_names([("DAO_PRC_LEL", english_only.as_slice())], "en-us");
        assert_eq!(read[0].1, "Leliana's Song");
        let mut emptied = names();
        emptied[2].clear(); // Italian, field 0x4027.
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
        assert_eq!(popup.message, 0x590B9);
        assert_eq!(popup.argument.as_deref(), Some("Leliana's Song"));
        let button = popup.notice.as_ref().expect("its one button");
        assert_eq!(button.label, 0x4F76C);
        assert_eq!(button.callback, "CClientExoApp.GUIDialogResult");
        assert_eq!((popup.kind, popup.input), (0, false));
    }

    fn record(uid: &str, enabled: bool, requires_authorization: bool, authorized: bool) -> AddInRecord {
        AddInRecord {
            uid: uid.to_owned(),
            enabled,
            requires_authorization,
            authorized,
            ..AddInRecord::default()
        }
    }

    /// `AddInsManager::ClassifyAddInFiles` (0x005F5B10): matches UIDs case-insensitively (`0x005ECA90`), classifies
    /// missing, disabled, and unauthorized add-ins independently (a disabled unauthorized add-in enters both lists),
    /// and returns `is_ok() == true` only when all three lists are empty.
    #[test]
    fn classify_add_in_files_0x005f5b10_partitions_missing_disabled_and_unauthorized() {
        let installed = vec![
            record("DAO_PRC_CP_1", true, true, true),
            record("DAO_PRC_CP_2", false, true, true),
            record("DAO_PRC_PROMO", true, false, false),
            record("DAO_PRC_UNAUTH", false, true, false),
        ];
        let ok_save = vec![
            ("dao_prc_cp_1".to_owned(), "Warden's Keep".to_owned()),
            ("DAO_PRC_PROMO".to_owned(), "Promo Item".to_owned()),
        ];
        let ok = classify_add_in_files(&ok_save, &installed);
        assert!(ok.is_ok());

        let mixed_save = vec![
            ("DAO_PRC_GONE".to_owned(), "Missing DLC".to_owned()),
            ("dao_prc_cp_2".to_owned(), "The Stone Prisoner".to_owned()),
            ("DAO_PRC_UNAUTH".to_owned(), "Unauthorized DLC".to_owned()),
        ];
        let mixed = classify_add_in_files(&mixed_save, &installed);
        assert!(!mixed.is_ok());
        assert_eq!(mixed.missing_names, ["Missing DLC"]);
        assert_eq!(mixed.disabled_names, ["The Stone Prisoner", "Unauthorized DLC"]);
        assert_eq!(mixed.disabled_uids, ["dao_prc_cp_2", "DAO_PRC_UNAUTH"]);
        assert_eq!(mixed.unauthorized_names, ["Unauthorized DLC"]);
    }

    /// `CClientExoApp::LoadModule` (`CClientExoApp.cpp:1926-1967`): prompt priority is unauthorized -> missing ->
    /// disabled, with exact TLK IDs, `\n`-appended names, button order, and callbacks.
    #[test]
    fn add_in_warning_popups_follow_load_module_priority_and_buttons() {
        let all_three = AddInClassification {
            unauthorized_names: vec!["Unauth A".into(), "Unauth B".into()],
            missing_names: vec!["Missing A".into()],
            disabled_names: vec!["Disabled A".into()],
            disabled_uids: vec!["DAO_DIS".into()],
        };
        let popup = add_in_warning_popup(&all_three).expect("unauthorized prompt");
        assert_eq!(popup.message, 0x4C4C80);
        assert_eq!(
            popup.notice,
            Some(Notice {
                label: 0x4F76B,
                callback: "GUI.DialogBoxClosed".into(),
            })
        );
        assert!(popup.extra_buttons.is_empty());
        assert_eq!(
            popup.format_message("Unauthorized:"),
            "Unauthorized:\nUnauth A\nUnauth B"
        );
        assert_eq!(popup.text("Unauthorized:"), "Unauthorized:\nUnauth A\nUnauth B");

        let missing_and_disabled = AddInClassification {
            missing_names: vec!["Missing A".into()],
            disabled_names: vec!["Disabled A".into()],
            disabled_uids: vec!["DAO_DIS".into()],
            ..Default::default()
        };
        let popup = add_in_warning_popup(&missing_and_disabled).expect("missing prompt");
        assert_eq!(popup.message, 0x590BB);
        assert_eq!(
            popup.notice,
            Some(Notice {
                label: 0x60AFD,
                callback: "CClientExoApp.GUIDialogResult 2 0".into(),
            })
        );
        assert_eq!(
            popup.extra_buttons,
            [Notice {
                label: 0x4F76C,
                callback: "CClientExoApp.GUIDialogResult".into(),
            }]
        );
        assert_eq!(popup.format_message("Missing:"), "Missing:\nMissing A");

        let disabled_only = AddInClassification {
            disabled_names: vec!["Disabled A".into(), "Disabled B".into()],
            disabled_uids: vec!["DAO_A".into(), "DAO_B".into()],
            ..Default::default()
        };
        let popup = add_in_warning_popup(&disabled_only).expect("disabled prompt");
        assert_eq!(popup.message, 0x590BA);
        assert_eq!(
            popup.notice,
            Some(Notice {
                label: 0x60AFD,
                callback: "CClientExoApp.GUIDialogResult 2 0".into(),
            })
        );
        assert_eq!(
            popup.extra_buttons,
            [
                Notice {
                    label: 0x5DEBE,
                    callback: "CClientExoApp.GUIDialogResult 1 0".into(),
                },
                Notice {
                    label: 0x4F76C,
                    callback: "CClientExoApp.GUIDialogResult".into(),
                },
            ]
        );
        assert_eq!(popup.format_message("Disabled:"), "Disabled:\nDisabled A\nDisabled B");

        let confirm = add_in_force_load_confirm_popup();
        assert_eq!(confirm.message, 0x62A52);
        assert_eq!(
            confirm.notice,
            Some(Notice {
                label: 0x60AFD,
                callback: "CClientExoApp.GUIDialogResult 3 0".into(),
            })
        );
        assert_eq!(
            confirm.extra_buttons,
            [Notice {
                label: 0x4F76C,
                callback: "CClientExoApp.GUIDialogResult".into(),
            }]
        );
        assert!(confirm.appended_lines.is_empty());
        assert_eq!(add_in_warning_popup(&AddInClassification::default()), None);
    }

    #[test]
    fn show_popup_keeps_engine_popup_extra_fields_only_when_accepted() {
        let mut w = World::default();
        let popup = add_in_missing_popup(vec!["DLC".into()]);
        assert!(
            !w.interface_mut()
                .show_popup(popup.clone(), ADD_IN_FORCE_LOAD_BUTTON, |_| None)
        );
        assert!(w.interface().popup_pending.is_none());

        assert!(
            w.interface_mut()
                .show_popup(popup.clone(), ADD_IN_FORCE_LOAD_BUTTON, any_string)
        );
        assert_eq!(w.interface().popup_pending, Some(popup.clone()));

        let second = add_in_disabled_popup(vec!["Other".into()]);
        assert!(
            !w.interface_mut()
                .show_popup(second, ADD_IN_FORCE_LOAD_BUTTON, any_string)
        );
        assert_eq!(w.interface().popup_pending, Some(popup));
    }
}
