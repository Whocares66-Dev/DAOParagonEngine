//! The tactics screen's item list and the validity of a Use Item row, through the panel's public lists.

use paragon_core::Tactic;
use paragon_core::TacticsData;
use paragon_core::panels::tactics::{AbilityColumns, Lists, LoadedPreset, Tables, load_preset, save_preset};

/// A party holding an item of ability 5 (shown in tactics, TargetType 1: self), one of ability 6 (not shown), one with no
/// ability, and one of ability 7 (shown, TargetType 4: an enemy).
fn columns(a: i32) -> AbilityColumns {
    match a {
        5 => (4, 1, 0, 1, 0),
        6 => (4, 7, 0, 0, 0),
        7 => (4, 4, 0, 1, 0),
        _ => (0, 0, 0, 0, 0),
    }
}

/// `PartyTactics::ListItems` (0x007AF6C0): an item qualifies when its ability shows in tactics (0x007AF7C7) and its
/// TargetType has the target type's bit (0x007AF7D1; Self 1, Enemy 4, any other 2); an item with no ability is skipped
/// (0x007AF790). The list gives the items' ids in the inventory's order.
#[test]
fn party_tactics_list_items_offers_the_items_whose_ability_fits_the_target() {
    let tables = Tables::default();
    let ability = |a| columns(a);
    let party_items = [(10, 5), (11, 6), (12, 0), (13, 7)];
    let lists = Lists {
        ability: &ability,
        tables: &tables,
        members: &[],
        pool: &[],
        hero: 0,
        party_items: &party_items,
    };
    assert_eq!(lists.items(1), [10], "Self: the bit 1 item that shows");
    assert_eq!(lists.items(3), [13], "an enemy: the bit 4 item");
    assert!(
        lists.items(2).is_empty(),
        "any other target: bit 2, which none of the shown ones has"
    );
}

/// `PartyTactics::ListCommands` (0x007AFE80): a command type of UseType 4 with UseItem is offered when the party holds an item
/// that fits the target (the jump at 0x007AFFC4 into `ListItems`), not otherwise.
#[test]
fn party_tactics_list_commands_offers_use_item_where_the_party_has_one() {
    /// Fixture: the Use Item command type's row id.
    const USE_ITEM_COMMAND: i32 = 7;
    /// Fixture: a target type row whose mask is the Self bit.
    const SELF_TARGET: i32 = 1;
    /// Fixture: the Self bit of a target mask and of an item ability's TargetType.
    const SELF_BIT: i32 = 1;
    /// Fixture: UseType 4, a command that uses an ability or an item.
    const USE_TYPE_ABILITY: i32 = 4;
    /// Fixture: an item whose ability shows in tactics for Self (`columns`).
    const FITTING_ITEM: (u32, i32) = (10, 5);
    /// Fixture: an item whose ability does not show in tactics (`columns`).
    const HIDDEN_ITEM: (u32, i32) = (11, 6);
    let mut tables = Tables::default();
    tables.targets.push(paragon_core::panels::tactics::Row {
        id: SELF_TARGET,
        mask: SELF_BIT,
        ..Default::default()
    });
    tables.commands.push(paragon_core::panels::tactics::Row {
        id: USE_ITEM_COMMAND,
        follower_ai: 1,
        mask: SELF_BIT,
        use_type: USE_TYPE_ABILITY,
        use_item: true,
        ..Default::default()
    });
    let ability = |a| columns(a);
    let with = |items: &[(u32, i32)]| {
        let lists = Lists {
            ability: &ability,
            tables: &tables,
            members: &[],
            pool: &[],
            hero: 0,
            party_items: items,
        };
        lists.actions(0, SELF_TARGET, 0)
    };
    assert_eq!(with(&[FITTING_ITEM]), [USE_ITEM_COMMAND]);
    assert!(with(&[HIDDEN_ITEM]).is_empty());
}

/// `PartyTactics::IsCommandValid` (0x007B0040): a Use Item row (7) given an item (0x007B00FE) is valid when its param, not the
/// item, is among the listed items' ids (0x007B012B); with item -1 it is not.
#[test]
fn party_tactics_is_command_valid_tests_the_param_against_the_items() {
    let tables = Tables::default();
    let ability = |a| columns(a);
    let party_items = [(10, 5), (11, 6)];
    let lists = Lists {
        ability: &ability,
        tables: &tables,
        members: &[],
        pool: &[],
        hero: 0,
        party_items: &party_items,
    };
    let row = |param| Tactic {
        command: 7,
        target_type: 1,
        param,
        ..Tactic::default()
    };
    assert!(lists.valid(0, &row(10), 99), "param 10 is a listed item");
    assert!(!lists.valid(0, &row(99), 10), "the item argument is not what is tested");
    assert!(
        !lists.valid(0, &row(11), 99),
        "an item whose ability does not show is not listed"
    );
    assert!(!lists.valid(0, &row(10), -1), "no item given (0x007B00FE)");
}

fn panel(rows: usize, custom_rows: usize) -> TacticsData {
    let marked = |command| Tactic {
        command,
        ..Tactic::default()
    };
    TacticsData {
        enabled: false,
        dirty: true,
        entries: (0..rows).map(|i| marked(i as i32 + 1)).collect(),
        presets: vec![2001, 0],
        custom: vec![(0..custom_rows).map(|i| marked(i as i32 + 10)).collect(); 3],
        ..TacticsData::default()
    }
}

/// `HandleMessage_LoadPreset` Off (0x007AE4B0, the branch at 0x007AE59E: any type but 1 and 2): every row reset and then its Enabled
/// written 0 (the call at 0x007AE750), so no row reads enabled.
#[test]
fn party_tactics_handle_message_load_preset_off_leaves_every_row_disabled() {
    let mut t = panel(2, 2);
    for kind in [0, 3] {
        t.enabled = true;
        assert_eq!(load_preset(&mut t, 0, kind), LoadedPreset::Nothing);
        assert!(
            !t.enabled && t.entries.iter().all(|e| !e.enabled && e.command == 0),
            "type {kind}"
        );
        assert_eq!((t.preset_type, t.preset_index, t.dirty), (0, 0, false));
    }
}

/// `HandleMessage_LoadPreset` type 1 (0x007AE4B0): Enabled 1 before the index is tested (0x007AE5A9); the rows copied only where the
/// slot's are as many as the list's (`CopyEntryValues` 0x007AE160), PresetIndex and PresetType still set.
#[test]
fn party_tactics_handle_message_load_preset_custom_enables_first_and_copies_equal_lengths() {
    let mut t = panel(2, 2);
    assert_eq!(load_preset(&mut t, 9, 1), LoadedPreset::Nothing);
    assert!(t.enabled, "an index out of range still enables");
    assert_eq!(t.entries[0].command, 1);
    assert_eq!(load_preset(&mut t, 1, 1), LoadedPreset::Custom);
    assert_eq!((t.entries[0].command, t.entries[1].command), (10, 11));
    assert_eq!((t.preset_type, t.preset_index), (1, 1));
    let mut t = panel(2, 3);
    assert_eq!(load_preset(&mut t, 2, 1), LoadedPreset::Custom);
    assert_eq!(t.entries[0].command, 1, "unequal lengths copy nothing");
    assert_eq!((t.preset_type, t.preset_index), (1, 2));
}

/// `HandleMessage_LoadPreset` type 2 (0x007AE4B0): Enabled 1 (0x007AE4DD), the id at `PresetIdList[index]` handed on only where in
/// range and nonzero (0x007AE519, 0x007AE530).
#[test]
fn party_tactics_handle_message_load_preset_script_takes_a_nonzero_id_in_range() {
    let mut t = panel(2, 2);
    assert_eq!(load_preset(&mut t, 0, 2), LoadedPreset::Script(2001));
    assert!(t.enabled && !t.dirty);
    t.enabled = false;
    assert_eq!(load_preset(&mut t, 1, 2), LoadedPreset::Nothing, "id 0");
    assert!(t.enabled);
    assert_eq!(load_preset(&mut t, 5, 2), LoadedPreset::Nothing, "out of range");
    assert_eq!(load_preset(&mut t, -1, 2), LoadedPreset::Nothing, "negative");
}

/// `HandleMessage_SavePresetMessage` (0x007AE780): the slot's rows are copied only where as many as the list's, and the slot is
/// the preset all the same.
#[test]
fn party_tactics_handle_message_save_preset_copies_only_equal_lengths() {
    let mut t = panel(2, 2);
    save_preset(&mut t, 0);
    assert_eq!((t.custom[0][0].command, t.custom[0][1].command), (1, 2));
    assert_eq!((t.preset_type, t.preset_index, t.dirty), (1, 0, false));
    let mut t = panel(2, 3);
    save_preset(&mut t, 1);
    assert_eq!(t.custom[1].len(), 3);
    assert_eq!(t.custom[1][0].command, 10, "not resized, not copied");
    assert_eq!((t.preset_type, t.preset_index), (1, 1));
}
