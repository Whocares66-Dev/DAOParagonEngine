//! The tactics screen's item list and the validity of a Use Item row, through the panel's public lists.

use paragon_core::Tactic;
use paragon_core::panels::tactics::{AbilityColumns, Lists, Tables};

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
