//! An item's contracts as the scripts see them: its area (`CCItem::GetArea` 0x00753030).

mod common;

use common::{call, creature, world};
use paragon_core::Value::Object as O;
use paragon_core::{ItemData, ItemTemplate, OBJECT_INVALID, ObjectType, World};

/// An item held by `holder` (its location's owner), its own area left at `stale`.
fn held_item(w: &mut World, holder: u32, stale: u32) -> u32 {
    let item = w.add(ObjectType::Item, "i", "i", stale, [0.0; 3]);
    let mut data = ItemData::of(&ItemTemplate {
        base_item: 1,
        stack: 1,
        ..Default::default()
    });
    data.owner = holder;
    w.get_mut(item).unwrap().item = Some(data);
    item
}

/// `CCItem::GetArea` asks the holder for its area at each call (0x00753047 the holder by id, 0x00753050 the tail jump to its slot 0xA0): GetArea
/// (223) of a held item follows its holder into another area. With no holder (0x0075303B) or one that `GetObjectById` does
/// not find (0x0075304E, the party among them), there is none.
#[test]
fn get_area_0x00753030_asks_a_held_items_holder() {
    let (mut w, area) = world();
    let other = w.add(ObjectType::Area, "b", "b", w.module(), [0.0; 3]);
    let holder = creature(&mut w, area, 0, [0.0; 3]);
    let item = held_item(&mut w, holder, area);
    w.get_mut(holder).unwrap().area = other;
    assert_eq!(call(&mut w, holder, 223, &[O(item)]), [O(other)]);
    let party = w.party();
    let pooled = held_item(&mut w, party, area);
    assert_eq!(call(&mut w, holder, 223, &[O(pooled)]), [O(OBJECT_INVALID)]);
    let loose = held_item(&mut w, OBJECT_INVALID, area);
    assert_eq!(call(&mut w, holder, 223, &[O(loose)]), [O(OBJECT_INVALID)]);
}
