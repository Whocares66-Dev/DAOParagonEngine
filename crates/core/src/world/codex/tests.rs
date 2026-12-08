use super::*;

/// Groups 1, 2 and 3, empty.
fn codex() -> Codex {
    Codex::with_groups([1, 2, 3])
}

/// `Journal::Journal` (0x006F6350): a row is a group only where both reads answer (`AND BL, AL` at 0x006F6A50) and
/// the set column's cell is not 0 (0x006F6A54); a row with a set cell but no name read, or a name but no set read,
/// is none.
#[test]
fn journal_makes_a_group_of_set_rows_whose_reads_both_answer() {
    let c = Codex::journal([
        (Some(1), Some(100)),
        (Some(0), Some(101)),
        (None, Some(102)),
        (Some(1), None),
        (Some(7), Some(104)),
    ]);
    let ids: Vec<i32> = c.groups.iter().map(|g| g.id).collect();
    assert_eq!(ids, [0, 4]);
}

/// `Journal::Journal` (0x006F6350): a group's id is the row's index (`PUSH EBP` at 0x006F6A8A), its name the name
/// column's string id (0x006F6A80), with no entries and not Updated (`CodexGroup::CodexGroup` 0x006F2D20).
#[test]
fn journal_names_a_group_by_its_row_and_ids_it_by_index() {
    let c = Codex::journal([(Some(0), Some(9)), (None, None), (Some(1), Some(55))]);
    assert_eq!(
        c.groups,
        [CodexGroup {
            id: 2,
            name: 55,
            entries: Vec::new(),
            updated: false,
        }]
    );
    assert!(!c.updated);
}

/// `Journal::Journal` (0x006F6350): the groups keep the rows' order (push_back at 0x006F6AC6); no table (`JZ` at
/// 0x006F69FA) is no group.
#[test]
fn journal_keeps_the_rows_order_and_no_table_is_no_group() {
    let c = Codex::journal([(Some(1), Some(30)), (Some(1), Some(10)), (Some(1), Some(20))]);
    let names: Vec<u32> = c.groups.iter().map(|g| g.name).collect();
    assert_eq!(names, [30, 10, 20]);
    assert!(Codex::journal(std::iter::empty()).groups.is_empty());
}

/// The constructor's groups take `AddCodexEntry`'s entries by the row's index (0x006F6A8A, 0x006F4150): an entry of
/// index 1 goes to the second row's group, one of a row made no group is dropped.
#[test]
fn journal_groups_take_entries_by_row_index() {
    let mut c = Codex::journal([(Some(0), Some(1)), (Some(1), Some(2))]);
    c.add_codex_entry(1, "cod_a", 10);
    c.add_codex_entry(0, "cod_b", 11);
    assert_eq!(c.groups.len(), 1);
    assert_eq!(c.groups[0].entries.len(), 1);
    assert_eq!(c.groups[0].entries[0].resref, "cod_a");
}

/// `PlotManager::WriteToSave` (0x0075CE00) writes `GetUnreadCodexEntryNames` (0x006F1EE0, CALL 0x0075D006) as PLMR
/// 0x4089, each name to its own index in the journal's order (the loop 0x0075D053 to 0x0075D093): the Updated
/// entries' resrefs, groups in their order (0x006F1F07-0x006F1FC3), entries in theirs within a group
/// (0x006F1F42-0x006F1FAD), nothing sorted by name; an entry not Updated is left out, and one marked read drops
/// out. An entry whose Updated (+0xD4, 0x006F1F67) is set has its name appended (0x006F1F9C); one not Updated,
/// locked or unlocked, is not. A group with no entries (`JBE` at 0x006F1F40) or none Updated adds nothing and the
/// later groups are still walked; no groups at all, or none Updated, is an empty list. The list is only read: every
/// Updated stands after it.
#[test]
fn get_unread_codex_entry_names_lists_the_updated_entries_group_by_group() {
    assert!(Codex::default().get_unread_codex_entry_names().is_empty());
    let mut c = Codex::with_groups([1, 2, 3, 4]);
    assert!(c.get_unread_codex_entry_names().is_empty());
    c.add_codex_entry(3, "cod_a", 1);
    c.add_codex_entry(1, "cod_z", 2);
    c.add_codex_entry(1, "cod_read", 3);
    c.add_codex_entry(1, "cod_m", 4);
    c.add_codex_entry(1, "cod_locked", 5);
    c.add_codex_entry(2, "cod_b", 6);
    for resref in ["cod_a", "cod_z", "cod_m", "cod_b"] {
        c.update_entry(resref, 0, 9, true, false, false);
    }
    c.update_entry("cod_read", 0, 9, false, false, false);
    let before = c.clone();
    assert_eq!(c.get_unread_codex_entry_names(), ["cod_z", "cod_m", "cod_b", "cod_a"]);
    assert_eq!(c, before);
    c.handle_message_mark_codex_as_read_message("cod_z");
    assert_eq!(c.get_unread_codex_entry_names(), ["cod_m", "cod_b", "cod_a"]);
    c.handle_mark_all_codex_as_read_message();
    assert!(c.get_unread_codex_entry_names().is_empty());
}

/// `Journal::GetUnreadCodexEntryNames` (0x006F1EE0): a group with no entries (`JBE` at 0x006F1F40) or none Updated
/// adds nothing and the later groups are still walked: an empty group first, then one only read, then the Updated
/// entry's.
#[test]
fn get_unread_codex_entry_names_skips_empty_and_read_groups() {
    let mut c = codex();
    c.add_codex_entry(2, "cod_read", 1);
    c.add_codex_entry(3, "cod_last", 2);
    c.update_entry("cod_read", 0, 9, false, false, false);
    c.update_entry("cod_last", 0, 9, true, false, false);
    assert_eq!(c.get_unread_codex_entry_names(), ["cod_last"]);
}

/// `Journal::GetUnreadCodexEntryNames` (0x006F1EE0): the name pushed is the entry's own (+0x58, 0x006F1F92), case
/// kept, and an entry of a repeated resref is appended each time it is Updated.
#[test]
fn get_unread_codex_entry_names_copies_each_name_as_held() {
    let mut c = codex();
    c.groups[0].entries.push(CodexEntry::new("Cod_Mixed", 1));
    c.groups[1].entries.push(CodexEntry::new("cod_twice", 2));
    c.groups[2].entries.push(CodexEntry::new("cod_twice", 3));
    for g in &mut c.groups {
        g.entries[0].updated = true;
    }
    assert_eq!(
        c.get_unread_codex_entry_names(),
        ["Cod_Mixed", "cod_twice", "cod_twice"]
    );
}

/// The groups' ids, then each entry as (group id, resref, index), in the codex's order.
fn sorted_view(c: &Codex) -> (Vec<i32>, Vec<(i32, String, i32)>) {
    let ids = c.groups.iter().map(|g| g.id).collect();
    let entries = c
        .groups
        .iter()
        .flat_map(|g| g.entries.iter().map(move |e| (g.id, e.resref.clone(), e.index)))
        .collect();
    (ids, entries)
}

/// `Journal::SortCodexEntries` (0x006F5750): an empty group is removed (VectorRemoveValue 0x004E9640) and the walk
/// steps back (`SUB EBX, 1` at 0x006F5810), so empty groups side by side all go, at the front, between and at the
/// end; the groups left keep their order, the walk only removing. No groups (`JBE` at 0x006F5779), or only empty
/// ones, leave no groups.
#[test]
fn sort_codex_entries_removes_every_empty_group_and_keeps_the_rest_in_order() {
    let mut c = Codex::with_groups([1, 4, 9, 2, 3, 5, 7, 6, 8]);
    c.add_codex_entry(9, "cod_z", 0);
    c.add_codex_entry(2, "cod_a", 0);
    c.add_codex_entry(7, "cod_m", 0);
    c.sort_codex_entries();
    assert_eq!(sorted_view(&c).0, [9, 2, 7]);
    for mut c in [Codex::default(), Codex::with_groups([1, 2])] {
        c.sort_codex_entries();
        assert!(c.groups.is_empty());
    }
}

/// `Journal::SortCodexEntries` (0x006F5750): `CodexEntryNameLess` (`_Insertion_sort` 0x006EE640) compares the
/// resrefs' code units unsigned, case counting (upper case before lower), a resref before any it is the start of.
#[test]
fn sort_codex_entries_orders_by_code_units_shorter_first() {
    let mut c = Codex::with_groups([1]);
    for r in ["cod_b", "cod_a_2", "cod_a", "Cod_z", "cod_\u{e9}", "cod_A"] {
        c.add_codex_entry(1, r, 0);
    }
    c.sort_codex_entries();
    let order: Vec<String> = sorted_view(&c).1.into_iter().map(|e| e.1).collect();
    assert_eq!(order, ["Cod_z", "cod_A", "cod_a", "cod_a_2", "cod_b", "cod_\u{e9}"]);
}

/// `Journal::SortCodexEntries` (0x006F5750): each group is sorted on its own (_Sort over the group's +0x9C,
/// 0x006F5857), no entry moving to another group; one counter from 1 (0x006F575B) numbers the entries across the
/// groups in order and in each group's sorted order (0x006F58A5); a removed group takes no number.
#[test]
fn sort_codex_entries_sorts_within_each_group_and_numbers_from_1_across_them() {
    let mut c = codex();
    c.add_codex_entry(1, "cod_z", 0);
    c.add_codex_entry(1, "cod_y", 0);
    c.add_codex_entry(3, "cod_b", 0);
    c.add_codex_entry(3, "cod_a", 0);
    c.sort_codex_entries();
    let view = sorted_view(&c).1;
    let expected = [(1, "cod_y", 1), (1, "cod_z", 2), (3, "cod_a", 3), (3, "cod_b", 4)];
    assert_eq!(view, expected.map(|(g, r, i)| (g, r.to_owned(), i)));
}

/// `Journal::SortCodexEntries` (0x006F5750): the sort moves the entries' pointers, so each entry keeps its name,
/// Locked, Updated and descriptions.
#[test]
fn sort_codex_entries_moves_entries_whole() {
    let mut c = Codex::with_groups([1]);
    c.add_codex_entry(1, "cod_b", 20);
    c.add_codex_entry(1, "cod_a", 10);
    c.update_entry("cod_b", 1, 7, true, false, false);
    c.sort_codex_entries();
    let a = &c.groups[0].entries[0];
    let b = &c.groups[0].entries[1];
    assert_eq!(
        (a.resref.as_str(), a.name, a.locked, a.updated),
        ("cod_a", 10, true, false)
    );
    assert!(a.descriptions.is_empty());
    assert_eq!(
        (b.resref.as_str(), b.name, b.locked, b.updated),
        ("cod_b", 20, false, true)
    );
    assert_eq!(b.descriptions, [u32::MAX, 7]);
}

/// `PlotManager::LoadPlotResources` (0x0075DB80) sorts after adding (CALL 0x0075E2AF): an entry updated after the
/// sort is found by resref in its new place, and its group is the one it was added to.
#[test]
fn sort_codex_entries_then_updates_find_entries_in_their_sorted_place() {
    let mut c = Codex::with_groups([1, 2]);
    c.add_codex_entry(2, "cod_b", 0);
    c.add_codex_entry(2, "cod_a", 0);
    c.sort_codex_entries();
    c.update_entry("cod_b", 0, 5, true, false, false);
    assert_eq!(c.groups.len(), 1);
    assert_eq!(c.groups[0].id, 2);
    assert!(c.groups[0].entries[1].updated && !c.groups[0].entries[0].updated);
    assert_eq!(c.get_unread_codex_entry_names(), ["cod_b"]);
}

/// `Journal::UpdateCodexEntry` (0x006F42D0): the first group in the journal's order holding the resref (FindEntry
/// 0x006F4376, the loop left at 0x006F437F) is the one updated; a later group's entry of that resref is untouched.
#[test]
fn update_codex_entry_updates_the_first_group_holding_the_resref() {
    let mut c = codex();
    c.add_codex_entry(2, "cod_a", 1);
    c.add_codex_entry(3, "cod_a", 2);
    c.update_entry("cod_a", 0, 5, true, false, false);
    assert!(!c.groups[1].entries[0].locked && c.groups[1].entries[0].updated);
    assert!(c.groups[2].entries[0].locked && !c.groups[2].entries[0].updated);
    assert!(c.groups[2].entries[0].descriptions.is_empty());
}

/// `Journal::UpdateCodexEntry` (0x006F42D0) reaches `SetDescription(flag, text, updated)` (0x006F43B4) through the
/// entry found: the text at the flag's index, unlocked, Updated when asked, and an update not marked leaves an
/// Updated entry Updated. With `updated` the entry's group (+0x8C) and the journal (+0xF8) are Updated
/// (0x006F43DC-0x006F43F9); without it neither is (`JZ` at 0x006F43BB); no other group changes.
#[test]
fn update_codex_entry_sets_the_description_at_the_flag_and_marks_its_group_only_with_updated() {
    let mut c = codex();
    c.add_codex_entry(2, "cod_a", 10);
    c.update_entry("cod_a", 2, 7, false, false, false);
    let e = &c.groups[1].entries[0];
    assert_eq!(e.descriptions, [u32::MAX, u32::MAX, 7]);
    assert!(!e.locked && !e.updated);
    assert!(!c.groups[1].updated && !c.updated);
    c.update_entry("cod_a", 1, 6, true, false, false);
    assert!(c.groups[1].entries[0].updated);
    assert!(c.groups[1].updated && c.updated);
    assert!(!c.groups[0].updated && !c.groups[2].updated);
    c.update_entry("cod_a", 0, 5, false, false, false);
    assert_eq!(c.groups[1].entries[0].descriptions, [5, 6, 7]);
    assert_eq!(c.get_unread_codex_entry_names(), ["cod_a"]);
}

/// `CodexEntry::SetDescription` (0x006F2C50): an index at or past the end grows the list to exactly index + 1 (`JA`
/// at 0x006F2C85, resize at 0x006F2C8D), the slots below it holding no text; the text replaces what the index held
/// (0x006F2CCB-0x006F2CFA), an index inside the list neither growing nor shrinking it; only the index given is
/// written, the other descriptions standing.
#[test]
fn set_description_writes_the_index_alone_growing_the_list_to_hold_it() {
    let mut e = CodexEntry::new("cod_a", 1);
    e.set_description(3, 40, false);
    assert_eq!(e.descriptions, [u32::MAX, u32::MAX, u32::MAX, 40]);
    e.set_description(1, 20, false);
    e.set_description(1, 21, false);
    e.set_description(0, 10, false);
    assert_eq!(e.descriptions, [10, 21, u32::MAX, 40]);
    e.set_description(4, 50, false);
    assert_eq!(e.descriptions, [10, 21, u32::MAX, 40, 50]);
}

/// `CodexEntry::SetDescription` (0x006F2C50): Locked (+0xC4) is cleared on every call (0x006F2D07), Updated asked
/// or not; with markUpdated Updated (+0xD4) is set (0x006F2D17); without it Updated is left as it was, never
/// cleared (`JZ` at 0x006F2D0A).
#[test]
fn set_description_unlocks_and_sets_updated_only_when_asked() {
    let mut e = CodexEntry::new("cod_a", 1);
    e.set_description(0, 10, false);
    assert!(!e.locked && !e.updated);
    e.set_description(1, 20, true);
    assert!(!e.locked && e.updated);
    e.set_description(2, 30, false);
    assert!(e.updated);
    let mut e = CodexEntry::new("cod_a", 1);
    e.set_description(0, 10, true);
    assert!(!e.locked);
}

/// `CodexEntry::CodexEntry` (0x006F2810): the resref (+0x58, 0x006F286F) the one given, exactly, case kept; the
/// name (the TlkString at +0x80, 0x006F2884) the string id given; Locked (+0xC4 = 1, 0x006F28AD); not Updated
/// (+0xD4 = 0, 0x006F28C1), so one just added (`Journal::AddCodexEntry` 0x006F4150) is not among the unread names;
/// Index (+0xB4) 0 (0x006F2898), until a sort numbers it from 1; no descriptions (an empty DynArray at +0xE4,
/// 0x006F28E1).
#[test]
fn codex_entry_0x006f2810_starts_locked_not_updated_at_index_0_with_no_descriptions() {
    let e = CodexEntry::new("Cod_Mixed_Case", 12345);
    assert_eq!((e.resref.as_str(), e.name), ("Cod_Mixed_Case", 12345));
    assert!(e.locked && !e.updated && e.descriptions.is_empty());
    assert_eq!(e.index, 0);
    let mut c = codex();
    c.add_codex_entry(1, "cod_a", 1);
    assert!(c.get_unread_codex_entry_names().is_empty());
    assert!(!c.groups[0].updated);
    assert_eq!(c.groups[0].entries[0].index, 0);
    c.sort_codex_entries();
    assert_eq!(c.groups[0].entries[0].index, 1);
}

/// A load replays each stored flag, unlocking the entry, and leaves Updated exactly on the saved-unread ones;
/// reading one entry clears just it and refreshes the group (PlotManager::Load 0x0075E300, MarkCodexAsRead
/// 0x006EEA50, MarkAll 0x006ED620).
#[test]
fn a_load_restores_what_was_unread_and_reading_clears_it() {
    let mut c = Codex::with_groups([4]);
    c.add_codex_entry(4, "cod_a", 1);
    c.add_codex_entry(4, "cod_b", 2);
    c.add_codex_entry(4, "cod_c", 3);
    c.load_plot("cod_a", [(0, 10), (3, 11)], &["cod_a".to_owned()]);
    c.load_plot("cod_b", [(0, 12)], &["cod_a".to_owned()]);
    assert!(!c.groups[0].entries[0].locked && c.groups[0].entries[2].locked);
    assert_eq!(c.get_unread_codex_entry_names(), ["cod_a"]);
    assert_eq!(c.groups[0].entries[0].descriptions, [10, u32::MAX, u32::MAX, 11]);
    c.handle_message_mark_codex_as_read_message("cod_a");
    assert!(c.get_unread_codex_entry_names().is_empty() && !c.updated && !c.groups[0].updated);
    c.update_entry("cod_b", 1, 5, true, false, false);
    c.handle_mark_all_codex_as_read_message();
    assert!(c.get_unread_codex_entry_names().is_empty() && !c.updated);
}

/// A group whose entries have these Updated flags, its own Updated as given.
fn group_of(flags: &[bool], updated: bool) -> CodexGroup {
    CodexGroup {
        id: 1,
        name: 0,
        entries: flags
            .iter()
            .enumerate()
            .map(|(i, &f)| {
                let mut e = CodexEntry::new(&format!("cod_{i}"), 0);
                e.updated = f;
                e
            })
            .collect(),
        updated,
    }
}

/// `CodexGroup::RefreshUpdated` (0x006EC880): one Updated entry makes the group Updated, first, middle or last in
/// its list (0x006EC8D2 sets BL, 0x006EC8EF stores it); with no entry Updated the group is cleared, even one
/// Updated before (the value starts false at 0x006EC88C and is stored whole), an empty group skipping the loop
/// (0x006EC8A0). The refresh only reads the entries' Updated bytes (+0xD4 through GetByte): each entry keeps its
/// own.
#[test]
fn refresh_updated_is_whether_any_entry_is() {
    let cases: [(&[bool], bool, bool); 6] = [
        (&[true, false, false], false, true),
        (&[false, true, false], false, true),
        (&[false, false, true], false, true),
        (&[true, false, true], false, true),
        (&[false, false], true, false),
        (&[], true, false),
    ];
    for (flags, before, after) in cases {
        let mut g = group_of(flags, before);
        g.refresh_updated();
        assert_eq!(g.updated, after, "{flags:?}");
        let kept: Vec<_> = g.entries.iter().map(|e| e.updated).collect();
        assert_eq!(kept, flags, "{flags:?}");
    }
}

/// `CodexGroup::ClearUpdated` (0x006EC900): every entry's Updated is cleared, set or not, first to last (0x006EC94C
/// in the loop to 0x006EC98B), and the group's own, even set before (0x006EC99A); an empty group skips the loop
/// (0x006EC91D) and still has its own cleared. Only the Updated flags are written: the rest of each entry stays as
/// it was.
#[test]
fn clear_updated_clears_every_entry_and_the_group_alone() {
    let mut empty = group_of(&[], true);
    empty.clear_updated();
    assert!(!empty.updated && empty.entries.is_empty());
    let mut g = group_of(&[true, false, true, true], true);
    g.entries[0].set_description(1, 7, true);
    g.entries[0].index = 3;
    g.entries[1].name = 9;
    let before = g.clone();
    g.clear_updated();
    assert!(!g.updated);
    let unmarked: Vec<CodexEntry> = before
        .entries
        .iter()
        .map(|e| CodexEntry {
            updated: false,
            ..e.clone()
        })
        .collect();
    assert_eq!(
        g,
        CodexGroup {
            entries: unmarked,
            updated: false,
            ..before
        }
    );
}

/// A journal of these groups, each of the entry flags given, Updated where one of its entries is, and the journal
/// Updated.
fn journal_of(groups: &[&[bool]]) -> Codex {
    let groups: Vec<_> = groups
        .iter()
        .map(|flags| group_of(flags, flags.contains(&true)))
        .collect();
    Codex { groups, updated: true }
}

/// `Journal::HandleMessage_MarkAllCodexAsReadMessage` (0x006ED620): every group goes through ClearUpdated
/// (0x006ED681), so each entry of each group ends not Updated and each group's own Updated cleared, an empty
/// group's too (ClearUpdated's 0x006EC99A); the journal's Updated is written false directly (0x006ED6A1), with no
/// groups too (0x006ED63D skips the loop).
#[test]
fn mark_all_read_clears_every_entry_every_group_and_the_journal() {
    let mut c = journal_of(&[&[true, false], &[false, true, true], &[]]);
    c.groups[2].updated = true;
    c.handle_mark_all_codex_as_read_message();
    assert!(c.groups.iter().flat_map(|g| &g.entries).all(|e| !e.updated));
    assert!(c.groups.iter().all(|g| !g.updated));
    assert!(!c.updated);
    assert!(c.get_unread_codex_entry_names().is_empty());
    let mut empty = journal_of(&[]);
    empty.handle_mark_all_codex_as_read_message();
    assert!(!empty.updated);
}

/// `Journal::RefreshCodexUpdated` (0x006ED6C0): each group is refreshed from its entries (RefreshUpdated at
/// 0x006ED703), its stale flag overwritten either way; the journal reads each group's Updated after its refresh
/// (0x006ED72D after 0x006ED703), not the stale one; with no group Updated the journal's flag is cleared, even set
/// before (0x006ED6CC starts false, 0x006ED753 stores it), a journal of no groups skipping the loop (0x006ED6E0).
/// The refresh writes no entry: each keeps its own Updated (the only store is the journal's, 0x006ED753).
#[test]
fn refresh_codex_updated_refreshes_every_group_then_the_journal() {
    let mut c = journal_of(&[&[true, false], &[false], &[]]);
    c.groups[0].updated = false;
    c.groups[1].updated = true;
    c.groups[2].updated = true;
    c.updated = false;
    c.refresh_codex_updated();
    let flags: Vec<_> = c.groups.iter().map(|g| g.updated).collect();
    assert_eq!(flags, [true, false, false]);
    assert!(c.updated);
    assert_eq!(entry_flags(&c), [vec![true, false], vec![false], vec![]]);
    let stale: [&[&[bool]]; 3] = [&[&[false], &[false]], &[&[false, false], &[]], &[]];
    for groups in stale {
        let mut c = journal_of(groups);
        if let Some(g) = c.groups.first_mut() {
            g.updated = true;
        }
        c.refresh_codex_updated();
        assert!(!c.updated, "{groups:?}");
    }
}

/// Every entry's Updated, group by group.
fn entry_flags(c: &Codex) -> Vec<Vec<bool>> {
    c.groups
        .iter()
        .map(|g| g.entries.iter().map(|e| e.updated).collect())
        .collect()
}

/// `Journal::HandleMessage_MarkCodexAsReadMessage` (0x006EEA50): the entry read is no longer Updated (0x006EEAF1,
/// the only entry store, so no other entry is written); the loop leaves at the first group holding the resref
/// (0x006EEAC4), the same resref in a later group staying Updated; within a group FindEntry gives the first match
/// (0x006EC827), a second entry of that resref staying Updated; the resref is matched exactly (0x004C0DE0), another
/// case finding nothing.
#[test]
fn mark_read_clears_the_first_entry_of_that_resref_alone() {
    // Both groups' first entry is cod_0.
    let mut c = journal_of(&[&[true, false, true], &[true, true]]);
    c.handle_message_mark_codex_as_read_message("cod_2");
    assert_eq!(entry_flags(&c), [vec![true, false, false], vec![true, true]]);
    c.handle_message_mark_codex_as_read_message("cod_0");
    assert_eq!(entry_flags(&c), [vec![false, false, false], vec![true, true]]);
    assert!(c.groups[1].updated && c.updated);
    let mut c = journal_of(&[&[true, true]]);
    c.groups[0].entries[1].resref = "cod_0".to_owned();
    c.handle_message_mark_codex_as_read_message("cod_0");
    assert_eq!(entry_flags(&c), [vec![false, true]]);
    assert!(c.groups[0].updated);
    let mut c = journal_of(&[&[true]]);
    c.handle_message_mark_codex_as_read_message("COD_0");
    assert!(c.groups[0].entries[0].updated && c.groups[0].updated && c.updated);
}

/// The refresh after the clear (0x006EEB00): a group whose only Updated entry was read stops being Updated, one
/// with another stays, and the journal follows its groups. Not found, nothing is cleared but the refresh still runs
/// (0x006EEAD7; 0x006EEAFE with no groups): stale flags are recomputed.
#[test]
fn mark_read_refreshes_the_groups_and_the_journal_found_or_not() {
    let mut c = journal_of(&[&[true, true], &[false]]);
    c.handle_message_mark_codex_as_read_message("cod_0");
    assert!(c.groups[0].updated && c.updated);
    c.handle_message_mark_codex_as_read_message("cod_1");
    assert!(!c.groups[0].updated && !c.updated);

    let mut c = journal_of(&[&[true], &[false]]);
    c.groups[0].updated = false;
    c.groups[1].updated = true;
    c.updated = false;
    c.handle_message_mark_codex_as_read_message("cod_9");
    assert_eq!(entry_flags(&c), [vec![true], vec![false]]);
    assert!(c.groups[0].updated && !c.groups[1].updated && c.updated);

    let mut empty = journal_of(&[]);
    empty.handle_message_mark_codex_as_read_message("cod_0");
    assert!(!empty.updated);
}
