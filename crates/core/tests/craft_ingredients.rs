//! The party backpack's count of an ingredient (`Backpack::CountByTag` 0x007615F0, which `Inventory::CraftRecipe` 0x0073FE00 counts
//! and takes by).

mod common;

use common::world;
use paragon_core::{Functions, ItemData, ItemTemplate, OBJECT_INVALID, ObjectType};

/// `Backpack::CountByTag` walks the container's whole item list with no filter (0x0073FF6C): a plot item with the tag counts, and
/// the tag is compared exactly (a tag that differs only in case does not).
#[test]
fn craft_recipe_0x0073fe00_counts_plot_items_and_compares_tags_exactly() {
    let (mut w, _) = world();
    let party = w.party();
    for (tag, plot) in [("elfroot", true), ("elfroot", false), ("Elfroot", false)] {
        let i = w.add(ObjectType::Item, tag, tag, OBJECT_INVALID, [0.0; 3]);
        let mut data = ItemData::of(&ItemTemplate {
            base_item: 1,
            stack: 1,
            ..Default::default()
        });
        data.plot = plot;
        data.owner = party;
        w.get_mut(i).unwrap().item = Some(data);
        w.get_mut(party).unwrap().inventory.push(i);
    }
    assert_eq!(Functions::new(&mut w).backpack_count("elfroot"), 2);
}
