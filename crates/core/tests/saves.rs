//! Contracts of the hero import's list (`SaveLoadProxy::RefreshHeroes(1)` 0x006CFB60, run by
//! `HandleMessage_RefreshHeroesForImportMessage` 0x006D08A0), through core's public API alone.

use paragon_core::panels::saves::{import_enabled_after_refresh, import_leaves_out};

fn rows(rows: &[(&str, &str)]) -> Vec<(String, String)> {
    rows.iter().map(|(m, o)| ((*m).into(), (*o).into())).collect()
}

/// `RefreshHeroes` (0x006CFB60, the module-list test after 0x006D0075): a hero whose newest save's module list holds the
/// module being played is left out of the import, and one whose list does not stays. With no ModuleOverrides table (the
/// install without add-ins: `GdaStore::FindTableByName` 0x004E0590 answers none) this test alone decides.
#[test]
fn refresh_heroes_0x006cfb60_leaves_out_a_hero_whose_modules_hold_the_current_one() {
    assert!(import_leaves_out("single player;", "SP;", Some("single player"), None));
    assert!(!import_leaves_out(
        "dao_prc_ep_1;",
        "ep1_;",
        Some("single player"),
        None
    ));
}

/// `RefreshHeroes` (0x006CFB60, 0x006D0075's guard): with no module loaded the list is not narrowed by the module test, and a
/// save with no module list at all (`HasField(0x41A9)` false, 0x006CFD27) is always kept.
#[test]
fn refresh_heroes_0x006cfb60_keeps_a_hero_with_no_module_list_or_no_module_played() {
    assert!(!import_leaves_out("single player;", "SP;", None, None));
    assert!(!import_leaves_out("", "", Some("single player"), None));
}

/// `RefreshHeroes` (0x006CFB60 at 0x006D0040): a module that has a row in the ModuleOverrides table is judged by its
/// overrides alone: the hero stays only where each of its save's overrides is one the row allows, whatever its module list
/// says (a row's list is split at ',' and trimmed, the save's at ';', so spaces and empty pieces do not matter).
#[test]
fn refresh_heroes_0x006cfb60_judges_a_module_with_a_row_by_its_overrides() {
    let table = rows(&[("OTHER", "x_"), (" DAO_PRC_DRK ", "drk_, dao_")]);
    let current = Some("DAO_PRC_DRK");
    assert!(import_leaves_out("single player;", "SP;", current, Some(&table)));
    assert!(import_leaves_out("DAO_PRC_DRK;", "drk_;SP;", current, Some(&table)));
    assert!(!import_leaves_out(
        "single player;",
        "drk_;dao_;;",
        current,
        Some(&table)
    ));
    // A module with no row falls back to the module list (0x006D0075).
    assert!(import_leaves_out(
        "single player;",
        "SP;",
        Some("single player"),
        Some(&table)
    ));
}

/// `HandleMessage_RefreshHeroesForImportMessage` (0x006D08A0): a list with no hero in it turns the creation screen's import
/// off (its ImportEnabled, +0xC8, set to 0 through the vtable's +0x54); one with heroes leaves the screen as it was.
#[test]
fn refresh_heroes_for_import_0x006d08a0_turns_import_off_for_an_empty_list() {
    assert!(!import_enabled_after_refresh(true, 0));
    assert!(import_enabled_after_refresh(true, 2));
    assert!(!import_enabled_after_refresh(false, 2));
}

/// `FormatElapsedTime` 0x0061FDB0 (branch 0x0061FDED), the time played the save list shows (`ReadMetaTimePlayed` 0x006CC040
/// passes the dword as it is): a count of zero or less gives 0:00:00, a negative one (a corrupt or edited save) no negative parts.
#[test]
fn format_elapsed_time_0x0061fdb0_gives_zero_for_a_count_of_zero_or_less() {
    let dates = paragon_core::panels::datetime::Dates {
        elapsed: "[hh]:[mm]:[ss]".into(),
        ..Default::default()
    };
    assert_eq!(dates.format_elapsed_time(3725), "1:02:05");
    assert_eq!(dates.format_elapsed_time(0), "0:00:00");
    assert_eq!(dates.format_elapsed_time(-65), "0:00:00");
}

/// `SaveLoadProxy::SetMode` 0x006D1A50 (branches 0x006D1A7A, 0x006D1A86, 0x006D1AA4): the save and load modes list the saves
/// again, mode 0 empties them, a mode that is neither does nothing; the story text is read for the load mode alone
/// (`AddSaveFileInfo` 0x006CF8FF).
#[test]
fn set_mode_0x006d1a50_refreshes_for_save_and_load_clears_for_zero_and_ignores_the_rest() {
    use paragon_core::panels::saves::{ModeEffect, mode_effect, story_listed};
    assert_eq!(mode_effect(1), ModeEffect::Refresh);
    assert_eq!(mode_effect(2), ModeEffect::Refresh);
    assert_eq!(mode_effect(0), ModeEffect::Clear);
    assert_eq!(mode_effect(3), ModeEffect::Nothing);
    assert_eq!(mode_effect(-1), ModeEffect::Nothing);
    assert!(story_listed(2) && !story_listed(1) && !story_listed(0));
}

/// `AIMaster::WriteEventQueue` (0x0064A9D0) writes each event of the queue whatever its type, and `CAIEvent::ReadFromSave`
/// (0x0079BF60) reads the five fields without a case on the id: a plain event of an id the world does not run is kept, with its
/// caller and target, in the order read, until it falls due.
#[test]
fn write_event_queue_0x0064a9d0_keeps_plain_events_of_every_type() {
    let mut w = paragon_core::World::default();
    for (id, caller, target, at) in [(6, 1, 2, 5.0), (17, 3, 4, 6.0), (0x10, 5, 6, 7.0), (99, 7, 8, 8.0)] {
        assert!(w.restore_plain_event(id, caller, target, at));
    }
    assert!(
        w.restore_plain_event(0xB, 9, 10, 9.0),
        "a destroy is the object's own, not kept here"
    );
    let queued = |w: &paragon_core::World| {
        w.pending_events()
            .into_iter()
            .map(|(to, q)| (q.event.kind, q.event.creator, to, q.at))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        queued(&w),
        [(6, 1, 2, 5.0), (17, 3, 4, 6.0), (0x10, 5, 6, 7.0), (99, 7, 8, 8.0)],
        "in the order read"
    );
    w.now = 6.5;
    w.stack_uses_due();
    let ids: Vec<_> = queued(&w).iter().map(|e| e.0).collect();
    assert_eq!(ids, [0x10, 99], "due ones are delivered and freed");
    assert!(w.next_due().is_none(), "a plain event is handed to no script");
}
