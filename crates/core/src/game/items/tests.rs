//! Tests of items: their script functions, equipping, the inventory, the weapon style and ammunition.

use super::contract_tests::{Bench, Tables};
use crate::math::Vec3;
use crate::scripting::commands::NO_PERM_DEATH_CLEAR;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// A creature made from its template (CreateObject, the remote's spawn) has its appearance, and the
/// same items a placed one is given: equipped in their slots, the backpack's carried, with the
/// entry's stack and flags.
#[test]
fn a_created_creature_has_its_templates_appearance_and_items() {
    let mut data = Tables::new();
    data.creatures.get_mut("mage").unwrap().backpack[0].stack = Some(4);
    data.creatures.get_mut("mage").unwrap().backpack[0].droppable = Some(true);
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "area", "area", w.module(), Vec3::ZERO);
    let hero = w.add(ObjectType::Creature, "hero", "hero", area, Vec3::new(500.0, 500.0, 0.0));
    let mut b = Bench::over(w, area, data);
    b.with_tables(None, |f| {
        crate::game::party::selection::select(&mut f.game, hero, false)
    });
    let l = crate::game::commands::Location {
        area,
        position: Vec3::ZERO,
        facing: 0.0,
        orientation: None,
    };
    let c = b.with(|f| {
        crate::world::objects::create::create_object(&mut f.game, 32, "mage.utc", l, "", true, NO_PERM_DEATH_CLEAR)
    });
    let w = &b.w;
    assert_eq!(w.model_state(c).unwrap().appearance, 12);
    let o = w.holdings(c).unwrap();
    assert_eq!(o.equipped.keys().copied().collect::<Vec<_>>(), [4, 6]);
    assert_eq!(w.get(o.equipped[&4]).unwrap().resref, "robe");
    assert_eq!(o.inventory.len(), 1);
    let i = w.get(o.inventory[0]).unwrap().item.as_ref().unwrap();
    assert_eq!((i.stack, i.droppable), (4, true));
}

// `CCItem::ReadEntryFields` (0x00753710): a list entry's StackSize, Droppable, Stealable and Infinite read over the item
// just made from its `.uti`, each with the item's own value as the default.

// `Stub::GetDword_0xE8` (0x0069A0D0): the item holder's slot 2 (the holder at +0x70), its +0xE8, the item's +0x158: the
// object's own effect record, the one the apply adds to and GetItemVisualEffectsIDs (0x00673BE0) lists.

// `Stub::NoOp` (0x005BDCF0): the item's virtual slot +0x64, a bare `RET`, called last by the item's setters, its stack's
// use and its entry reader. It changes nothing: what the caller set is all there is.

// `CCCreature::LoadEquipItemList` (0x006BCC30): a template's Equip_ItemList equipped, each entry the slot refuses put in the
// backpack, then with bReplaceInventory its ItemList loaded into the backpack.
