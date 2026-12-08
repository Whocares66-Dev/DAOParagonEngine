/// `GameModePregame::MakeCreditsFileName` 0x0064CD70: the name lowercased (A to Z only, 0x0064CE01), its spaces
/// removed (0x0064CE49), then `_`, the language and `.cre`.
#[test]
fn make_credits_file_name_lowercases_and_closes_up_the_name() {
    use crate::gui::mode_effects::credits_file_name;
    assert_eq!(credits_file_name("Dao", "en-us"), "dao_en-us.cre");
    assert_eq!(
        credits_file_name("Awakening Credits", "de-de"),
        "awakeningcredits_de-de.cre"
    );
    assert_eq!(credits_file_name("dao", ""), "dao_.cre");
}

/// Fixture: the base game's credits file in the entries' list.
const FIXTURE_BASE_FILE: &str = "dao_en-us.cre";

/// Fixture: an add-in's credits file in the entries' list.
const FIXTURE_ADDIN_FILE: &str = "awakening_en-us.cre";

/// Fixture: the options' language.
const FIXTURE_LANGUAGE: &str = "en-us";

/// Fixture: the base entry's title.
const FIXTURE_BASE_TITLE: &str = "Dragon Age: Origins";

/// `RefreshCreditEntriesMessage` 0x0064D7A0: the base entry first, then each add-in of the manager's list with a
/// credits resource, in the list's order (the loop 0x0064D920 to 0x0064DA4E, `HasResource` 0x004C5E40 tested at
/// 0x0064D99E); an add-in without one adds none, and its name is lowercased with its spaces removed for the file.
#[test]
fn handle_message_refresh_credit_entries_message_0x0064d7a0_lists_base_then_add_ins_with_credits() {
    use crate::gui::mode_effects::handle_message_refresh_credit_entries_message;
    let add_ins = [
        ("PRC_CP1_Cailan", "Cailan"),
        ("Without Credits", "None"),
        ("Awakening", "Awakening"),
    ];
    let has = |file: &str| file == "prc_cp1_cailan_en-us.cre" || file == FIXTURE_ADDIN_FILE;
    let entries = handle_message_refresh_credit_entries_message(FIXTURE_BASE_TITLE, &add_ins, FIXTURE_LANGUAGE, has);
    let got: Vec<(&str, &str)> = entries
        .iter()
        .map(|e| (e.title.as_str(), e.file_name.as_str()))
        .collect();
    assert_eq!(
        got,
        [
            (FIXTURE_BASE_TITLE, FIXTURE_BASE_FILE),
            ("Cailan", "prc_cp1_cailan_en-us.cre"),
            ("Awakening", FIXTURE_ADDIN_FILE),
        ]
    );
    let alone = handle_message_refresh_credit_entries_message(FIXTURE_BASE_TITLE, &[], FIXTURE_LANGUAGE, |_| true);
    assert_eq!(alone.len(), 1, "no add-ins: the base game's entry alone");
}

/// `GameModePregame::HandleMessage_ShowCreditsMessage` 0x0064D050: the entry n names the credits, the chargen flag
/// is n != 0 (0x0064D0A2), and n at or past the entries' size, or negative (unsigned `JAE` at 0x0064D09F), does
/// nothing.
#[test]
fn handle_message_show_credits_message_takes_entry_n_or_nothing() {
    use crate::gui::mode_effects::{CreditEntry, handle_message_show_credits_message};
    let entry = |file: &str| CreditEntry {
        title: String::new(),
        file_name: file.into(),
    };
    let entries = [entry(FIXTURE_BASE_FILE), entry(FIXTURE_ADDIN_FILE)];
    assert_eq!(
        handle_message_show_credits_message(&entries, 0),
        Some((FIXTURE_BASE_FILE, false))
    );
    assert_eq!(
        handle_message_show_credits_message(&entries, 1),
        Some((FIXTURE_ADDIN_FILE, true))
    );
    assert_eq!(handle_message_show_credits_message(&entries, 2), None);
    assert_eq!(handle_message_show_credits_message(&entries, -1), None);
    assert_eq!(handle_message_show_credits_message(&[], 0), None);
}
