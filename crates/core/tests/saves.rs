//! Contracts of the hero import's list (`SaveLoadProxy::RefreshHeroes(1)` 0x006CFB60, run by
//! `HandleMessage_RefreshHeroesForImportMessage` 0x006D08A0), through core's public API alone.

mod common;

use paragon_core::panels::saves::{
    get_module_list_with_current, get_module_override_list_with_current, import_enabled_after_refresh,
    import_leaves_out, module_override_tag,
};
use paragon_core::script_commands::SET_LOCAL_INT;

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

/// Fixture: plain events as a save holds them, each (id, caller, target, due), in the order read.
const FIRST_EVENT: (i32, u32, u32, f64) = (6, 1, 2, 5.0);
/// Fixture: a second plain event, of an id `ReadFromSave` has no case for.
const SECOND_EVENT: (i32, u32, u32, f64) = (17, 3, 4, 6.0);
/// Fixture: the item's use of its stack (id 0x10), due before the test's clock.
const ITEM_USE_EVENT: (i32, u32, u32, f64) = (0x10, 5, 6, 7.0);
/// Fixture: a plain event of an id `ReadFromSave` has no case for.
const UNMODELLED_EVENT: (i32, u32, u32, f64) = (99, 7, 8, 8.0);
/// Fixture: a destroy a save holds, as the rows above are (id 0xB, `DestroyObject`'s).
const SAVED_DESTROY: (i32, u32, u32, f64) = (paragon_core::destroy::DESTROY_EVENT, 9, 10, 9.0);

/// `AIMaster::WriteEventQueue` (0x0064A9D0) writes each event of the queue whatever its type, but `CAIEvent::ReadFromSave`
/// (0x0079C0C0) keeps a plain record only for the types of its switch at 0x0079C0F0 (6, 7, 0xB, 0xC, 0xD, 0x10, 0x1B):
/// another is deleted on load (0x0064ABBF). The kept ones stay with their caller and target, in the order read, until
/// due.
#[test]
fn read_from_save_0x0079c0c0_keeps_the_switchs_types_in_the_order_read() {
    let mut w = paragon_core::World::default();
    let read = [
        FIRST_EVENT,
        SECOND_EVENT,
        ITEM_USE_EVENT,
        UNMODELLED_EVENT,
        SAVED_DESTROY,
    ];
    let kept: Vec<bool> = read
        .iter()
        .map(|&(id, caller, target, at)| w.restore_plain_event(id, caller, target, at))
        .collect();
    assert_eq!(kept, [true, false, true, false, true]);
    let queued = |w: &paragon_core::World| {
        w.pending_events()
            .into_iter()
            .map(|(to, q)| (q.event.kind, q.event.creator, to, q.at))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        queued(&w),
        [FIRST_EVENT, ITEM_USE_EVENT, SAVED_DESTROY],
        "in the order read, a destroy like the rest"
    );
    /// Fixture: a clock past the first event's due time and before the item's.
    const CLOCK: f64 = 6.5;
    w.now = CLOCK;
    w.stack_uses_due();
    let ids: Vec<_> = queued(&w).iter().map(|e| e.0).collect();
    assert_eq!(
        ids,
        [ITEM_USE_EVENT.0, SAVED_DESTROY.0],
        "due ones are delivered and freed"
    );
    assert!(w.next_due().is_none(), "a plain event is handed to no script");
}

/// `GetModuleListWithCurrent` (0x0062A3B0): the module played is added once, after a separator where the list lacks one; a list
/// that already holds the name (anywhere in it) is answered as it is, and an empty one gives the name alone.
#[test]
fn get_module_list_with_current_0x0062a3b0_adds_the_module_once() {
    let mut list = String::new();
    assert_eq!(
        get_module_list_with_current(&mut list, "single player"),
        "single player;"
    );
    let mut list = "dao_prc_ep_1;".to_owned();
    assert_eq!(
        get_module_list_with_current(&mut list, "single player"),
        "dao_prc_ep_1;single player;"
    );
    let mut list = "dao_prc_ep_1".to_owned();
    assert_eq!(
        get_module_list_with_current(&mut list, "single player"),
        "dao_prc_ep_1;single player;"
    );
    assert_eq!(
        list, "dao_prc_ep_1;",
        "the separator is stored back into the hero's list"
    );
    let mut list = "single player;".to_owned();
    assert_eq!(
        get_module_list_with_current(&mut list, "single player"),
        "single player;"
    );
}

/// `GetModuleOverrideListWithCurrent` (0x0062A560): a module with no tag answers the stored list as it is; with a tag, the tag and
/// a separator are added on every call, an empty list giving the tag alone, a tag already in it not looked for.
#[test]
fn get_module_override_list_with_current_0x0062a560_adds_the_tag_every_time() {
    let mut list = "ep1".to_owned();
    assert_eq!(get_module_override_list_with_current(&mut list, ""), "ep1");
    assert_eq!(list, "ep1", "no tag: nothing is stored back");
    let mut list = String::new();
    assert_eq!(get_module_override_list_with_current(&mut list, "SP"), "SP;");
    let mut list = "SP;".to_owned();
    assert_eq!(get_module_override_list_with_current(&mut list, "SP"), "SP;SP;");
    let mut list = "ep1".to_owned();
    assert_eq!(get_module_override_list_with_current(&mut list, "SP"), "ep1;SP;");
    assert_eq!(list, "ep1;", "the separator is stored back into the hero's list");
}

/// 0x0062A560's tag: "SP" for the single-player module, a ModuleOverrides row's tag (the last matching row, its name trimmed,
/// compared without regard to case) for another, empty for a module with neither.
#[test]
fn get_module_override_list_with_current_0x0062a560_finds_the_modules_tag() {
    assert_eq!(module_override_tag("Single Player", None), "SP");
    let table = rows(&[(" DAO_PRC_DRK ", "drk"), ("dao_prc_drk", "drk2"), ("other", "x")]);
    assert_eq!(module_override_tag("dao_prc_drk", Some(&table)), "drk2");
    assert_eq!(module_override_tag("none", Some(&table)), "");
}

/// `PlotManager::WriteToSave` (0x0075CE00): the plots are listed in the order the manager's list holds them (the order they
/// were made, not by key), and a plot whose words are all zero is listed like the rest.
#[test]
fn plot_manager_write_to_save_0x0075ce00_lists_every_plot_in_the_order_made() {
    let mut w = paragon_core::World::default();
    w.set_plot_flag("zz-plot", 3, true);
    w.set_plot_flag("aa-plot", 1, true);
    w.set_plot_flag("mm-plot", 2, true);
    // Cleared again: the plot stays in the list, with zero words.
    w.set_plot_flag("aa-plot", 1, false);
    // A plot set again keeps its place.
    w.set_plot_flag("zz-plot", 4, true);
    let keys: Vec<String> = w.plots_stored().into_iter().map(|(k, _)| k).collect();
    assert_eq!(keys, ["zz-plot", "aa-plot", "mm-plot"]);
    assert_eq!(w.plots_stored()[1].1, [0; 4]);
}

/// The variable writer (0x00705A70) writes the variables whose changed byte is set, and every `SetLocal*` that stores sets it
/// (the setters' flag argument 1, 0x0065685C): a variable set to the value it already had is changed, one never set is not.
#[test]
fn script_var_table_writer_0x00705a70_a_set_local_marks_the_variable_changed() {
    use paragon_core::{LocalKind, Value};
    use std::sync::Arc;
    let (mut w, _) = common::world();
    let hero = w.hero();
    w.get_mut(hero).unwrap().locals.ints.declare("DECLARED".into(), 5);
    w.get_mut(hero).unwrap().locals.ints.declare("UNTOUCHED".into(), 1);
    let args = |name: &str, v: i32| [Value::Object(hero), Value::String(Arc::from(name)), Value::Int(v)];
    // SetLocalInt (64) to the declared value itself.
    common::call(&mut w, hero, SET_LOCAL_INT, &args("DECLARED", 5));
    let locals = &w.get(hero).unwrap().locals;
    assert!(locals.is_changed(LocalKind::Int, "DECLARED"));
    assert!(!locals.is_changed(LocalKind::Int, "UNTOUCHED"));
    assert!(!locals.is_changed(LocalKind::Float, "DECLARED"), "by kind");
}

/// `SaveLoadProxy::HandleMessage_LoadGameMessage` 0x006D1E60: the quickload key's `LoadGameMessage -1 2` is the handler's own
/// message. Behind the gate (`CanSaveOrLoad`, 0x006D1E8D) it does nothing and plays no click; with the gate open it plays the
/// click, chooses the hero unless the mode is 2, and kind 2 with slot -1 asks the proxy's Resume (0x006D1EF6).
#[test]
fn load_game_message_0x006d1e60_quickload_is_gated_clicks_and_resumes() {
    use paragon_core::screens::{LoadGameAsk, load_game_message};
    let mut w = paragon_core::World::default();
    let open = load_game_message(&w, 0, -1, 2);
    assert!(open.click, "the click plays");
    assert!(open.choose_hero);
    assert_eq!(open.ask, LoadGameAsk::Resume);
    w.area_transition = Some(("a".into(), "b".into()));
    let shut = load_game_message(&w, 0, -1, 2);
    assert!(!shut.click, "0x006D1E8D: the gate shut skips the click");
    assert_eq!(shut.ask, LoadGameAsk::Nothing);
}

/// `CAppearance::SaveToStruct` (0x00748E90): the heraldry list is the seven `GetSlotHeraldry` bytes (0x00748FD2), a slot nothing wrote
/// holding 0xFF (`LoadFromStruct` 0x0074A890); the gore is `GetCreatureGoreLevel`'s (0x00748F24: 0 with the client's gore option
/// off).
#[test]
fn appearance_save_to_struct_0x00748e90_writes_the_slots_heraldry_and_the_gore_the_option_allows() {
    let (mut w, area) = common::world();
    let c = common::creature(&mut w, area, 0, [0.0; 3]);
    w.get_mut(c).unwrap().creature.slot_looks.set_slot_heraldry(3, 5);
    assert_eq!(
        w.get(c).unwrap().creature.slot_looks.saved_heraldry(),
        [0xFF, 0xFF, 0xFF, 5, 0xFF, 0xFF, 0xFF]
    );
    w.get_mut(c).unwrap().gore = 0.75;
    assert_eq!(w.gore_level(c), 0.75);
    w.interface.show_gore = false;
    assert_eq!(w.gore_level(c), 0.0, "the option off: 0");
}

/// ScriptBackend::ForScript_GetPlayTime 0x0069D340 after a load: the load's `ResetPlayTime` (0x0069D2B0) samples the clock's whole
/// seconds, so the time played is the save's total plus the whole seconds the clock has passed since, not the truncated difference:
/// loaded at 120.4 s, 121.2 s is 1 whole second on (121 - 120), where the difference of 0.8 s would have given none.
#[test]
fn get_play_time_0x0069d340_counts_the_clocks_whole_seconds_from_the_load() {
    /// Fixture: the world's clock when the save is loaded.
    const LOADED_AT: f64 = 120.4;
    /// Fixture: a second later, in the next whole second.
    const LATER: f64 = 121.2;
    /// Fixture: the save's time played, seconds.
    const PLAYED: f64 = 100.0;
    /// Fixture: the save's world day and time of day.
    const DAY_AND_TIME: (i32, i32) = (450_280, 5_610_030);
    let mut w = paragon_core::World::default();
    w.now = LOADED_AT;
    w.set_clocks(DAY_AND_TIME.0, DAY_AND_TIME.1, PLAYED);
    assert_eq!(w.play_time().floor(), PLAYED);
    w.now = LATER;
    assert_eq!(w.play_time().floor(), PLAYED + 1.0);
}

/// Fixture: a plot group's resref, and a second one.
const GROUP: &str = "cir_plot_group";
const OTHER_GROUP: &str = "arl_plot_group";

fn grouped(resref: &str, group: &str) -> paragon_core::JournalEntry {
    paragon_core::JournalEntry {
        resref: resref.into(),
        group: group.into(),
        ..Default::default()
    }
}

/// `PlotGroup::AssignIdIfUnset` (0x006EB5C0, from `Journal::UpdateEntry` at 0x006F5200): a group made unset (0xFFFF, 0x006EC4D2) takes
/// the next id when a quest is first filed under it, from `g_plotGroupLastId` (0xFFFF to start, so the first is 0), and keeps it.
#[test]
fn assign_id_if_unset_0x006eb5c0_numbers_groups_in_the_order_first_filed() {
    let mut w = paragon_core::World::default();
    w.journal.add_plot_group(GROUP);
    w.journal.add_plot_group(OTHER_GROUP);
    assert_eq!(w.journal.groups[0].priority, paragon_core::PLOT_GROUP_UNSET);
    let mut f = paragon_core::Functions::new(&mut w);
    f.file_entry(grouped("second_quest", OTHER_GROUP));
    f.file_entry(grouped("first_quest", GROUP));
    f.file_entry(grouped("third_quest", OTHER_GROUP));
    let ids: Vec<u16> = w.journal.groups.iter().map(|g| g.priority).collect();
    assert_eq!(ids, [1, 0]);
}

/// `PlotGroup::PlotGroup` (0x006EC420): a group is made open in both lists (0x006EC4A8, 0x006EC4BD), which a save then writes.
#[test]
fn plot_group_0x006ec420_starts_open_in_both_lists_and_unset() {
    let mut journal = paragon_core::Journal::default();
    let g = journal.add_plot_group(GROUP);
    assert!(g.open_in_current && g.open_in_completed);
    assert_eq!(g.priority, paragon_core::PLOT_GROUP_UNSET);
}

/// `Journal::ReadFromSave` (0x006F7290): the GROU list's priorities raise `g_plotGroupLastId` to the highest (0x006F7486; an unset
/// one never does), so a group first filed after the load comes after every saved one.
#[test]
fn journal_read_from_save_0x006f7290_raises_the_group_id_to_the_highest_saved() {
    /// Fixture: the priority a save gave the first group.
    const SAVED_HIGH: u16 = 7;
    /// Fixture: the priority a save gave the second group.
    const SAVED_LOW: u16 = 3;
    let mut w = paragon_core::World::default();
    w.journal.read_plot_group_from_save(GROUP, SAVED_HIGH, false, true);
    w.journal.read_plot_group_from_save(OTHER_GROUP, SAVED_LOW, true, false);
    w.journal
        .read_plot_group_from_save("unset_group", paragon_core::PLOT_GROUP_UNSET, true, true);
    assert_eq!(w.journal.plot_group_last_id, SAVED_HIGH);
    w.journal.add_plot_group("new_group");
    let mut f = paragon_core::Functions::new(&mut w);
    f.file_entry(grouped("new_quest", "new_group"));
    let new = w.journal.groups.iter().find(|g| g.resref == "new_group").unwrap();
    assert_eq!(new.priority, SAVED_HIGH + 1);
}

/// `Journal::ReadFromSave` (0x006F7290) replays the conversation records from the oldest, skipping one with no lines (0x006F803D),
/// a reply by `AddPlayerConversationLine` and any other line by `AddConversationLine` (0x006F80B7).
#[test]
fn journal_read_from_save_0x006f7290_replays_conversations_skipping_empty_ones() {
    /// Fixture: a speaker's name strref.
    const SPEAKER: u32 = 100;
    /// Fixture: a line's strref.
    const LINE: u32 = 200;
    /// Fixture: a reply's strref.
    const REPLY: u32 = 300;
    let saved = vec![
        vec![[SPEAKER, LINE, 0], [0, REPLY, 1]],
        Vec::new(),
        vec![[SPEAKER, REPLY, 0]],
    ];
    let mut journal = paragon_core::Journal::default();
    journal.read_conversations_from_save(&saved);
    assert_eq!(
        journal.conversations,
        [vec![[SPEAKER, LINE, 0], [0, REPLY, 1]], vec![[SPEAKER, REPLY, 0]]]
    );
}

/// `Journal::ReadFromSave` (0x006F7290) puts the saved story text (0x407F) back as the journal's (0x006F8211 on), where a save of it
/// (`Journal::WriteToSave` 0x006ED770) takes the current one.
#[test]
fn journal_read_from_save_0x006f7290_restores_the_story_text() {
    /// Fixture: the saved story text's string id.
    const STORY: u32 = 345_678;
    let mut w = paragon_core::World::default();
    let mut f = paragon_core::Functions::new(&mut w);
    paragon_core::read_journal_from_save(&mut f, Vec::new(), Vec::new(), Vec::new(), STORY, "");
    assert_eq!(w.interface.story_text, STORY);
}
