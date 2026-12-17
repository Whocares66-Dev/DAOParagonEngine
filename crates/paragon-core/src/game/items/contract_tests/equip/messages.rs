//! What the inventory screen's equip, unequip and drop messages do and which click they play (`EquipItemMessage`
//! 0x006BE330, `UnequipItemMessage` 0x006BC050, `CCCreature::HandleMessage_DropItemMessage` 0x006A72E0). The three are
//! handlers of the creature (`CCCreature::HandleMessage_*`), so the creature is the component of each sentence.

use super::{ABSENT_ID, ACTIVE, Bench, CHEST, EQUIP, MAIN, SET_1, TYPED};
use crate::game::items::{
    BITM_BASE, DELIVER_NOW, GuiItemMove, NO_MERGE, NO_NEW_MARK, equip_sound_row, unequip_item_gui, unequip_sound_row,
};

/// When the interface equips an item, the creature shall immediately equip it in the given slot of the active weapon
/// set, the EQUIP event's int 1 = 1 and the global flags as they were. [`EquipItemMessage` 0x006BE330,
/// `CCCreature::Equip(item, slot, -1)` at 0x006BE3F0, the flag 0x80 set at 0x006BE3DB and put back at 0x006BE43A]
#[test]
fn the_interface_equips_in_the_active_set_as_the_player() {
    let mut b = Bench::new();
    let c = b.stranger();
    b.switch_to(c, SET_1);
    b.w.inventory_flags_mut().0 = NO_MERGE;
    let sword = b.loose("sword");
    b.heard();
    assert!(
        b.with(|f| crate::game::items::equip_item_gui(&mut f.game, c, sword, MAIN))
            .done
    );
    assert_eq!(
        (b.slot(c, MAIN), b.stowed(c, 0, MAIN)),
        (Some(sword), None),
        "the active set's, set 1 here"
    );
    let heard = b.heard();
    let equips: Vec<_> = heard.iter().filter(|h| h.event == EQUIP).collect();
    assert_eq!((equips.len(), equips[0].int1), (1, 1), "the player's equip");
    assert_eq!(b.w.inventory_flags().0, NO_MERGE);
}

/// If the interface equips an id that is no item, or the slot refuses the item, then the creature shall move nothing
/// and play no click. [`EquipItemMessage` 0x006BE330, the item test at 0x006BE370 and the refusal at 0x006BE405]
#[test]
fn the_interface_equips_nothing_for_no_item_and_plays_no_click_for_a_refusal() {
    let mut b = Bench::new();
    let c = b.stranger();
    let sword = b.loose("sword");
    for (name, id) in [("an id no object has", ABSENT_ID), ("an object that is no item", c)] {
        assert_eq!(
            b.with(|f| crate::game::items::equip_item_gui(&mut f.game, c, id, MAIN)),
            GuiItemMove::default(),
            "{name}"
        );
    }
    assert!(b.w.holdings(c).unwrap().equipped.is_empty());
    let refused = b.with(|f| crate::game::items::equip_item_gui(&mut f.game, c, sword, CHEST));
    assert_eq!((refused.done, refused.sound_row), (false, None), "a refused equip");
    assert!(b.w.holdings(c).unwrap().equipped.is_empty());
}

/// A case of the click tables: the base item's Type and SoundVariation, the equip's row, and the unequip's.
struct Click {
    kind: i32,
    variation: i32,
    equip: i32,
    unequip: i32,
}

impl Click {
    const fn new(kind: i32, variation: i32, equip: i32, unequip: i32) -> Self {
        Self {
            kind,
            variation,
            equip,
            unequip,
        }
    }
}

/// When the interface equips or unequips an item, the creature shall play the click row of the item's Type and
/// SoundVariation, the unequip's never the equip's. [`EquipItemMessage` 0x006BE330, jump table 0x006BE45C, default 0xE;
/// `UnequipItemMessage` 0x006BC050, jump table 0x006BC264, default 0x11]
#[test]
fn the_interface_clicks_the_row_of_the_items_type_and_variation() {
    let cases = [
        Click::new(2, 0, 0x13, 0x14),
        Click::new(2, 1, 0x15, 0x16),
        Click::new(3, 0, 0x17, 0x18),
        Click::new(3, 1, 0x17, 0x18),
        Click::new(4, 0, 0x19, 0x1A),
        Click::new(4, 1, 0x17, 0x18),
        Click::new(5, 0, 0x15, 0x16),
        Click::new(6, 0, 0x1B, 0x1C),
        Click::new(8, 0, 0x4E, 0x4F),
        Click::new(1, 0, 0xE, 0x11),
        Click::new(7, 0, 0xE, 0x11),
        Click::new(9, 0, 0xE, 0x11),
        Click::new(0, 1, 0xE, 0x11),
    ];
    for r in cases {
        let (kind, variation) = (r.kind, r.variation);
        assert_eq!(
            (equip_sound_row(kind, variation), unequip_sound_row(kind, variation)),
            (r.equip, r.unequip)
        );
        let mut b = Bench::new();
        b.data.ints.insert((BITM_BASE, "type".into(), TYPED), kind);
        b.data
            .ints
            .insert((BITM_BASE, "soundvariation".into(), TYPED), variation);
        // The chest slot, which no step of the equip's ammunition or melee rules touches.
        b.data
            .ints
            .insert((BITM_BASE, "equippableslots".into(), TYPED), 1 << CHEST);
        let c = b.stranger();
        let item = b.item_of(TYPED);
        let on = b.with(|f| crate::game::items::equip_item_gui(&mut f.game, c, item, CHEST));
        assert_eq!(
            (on.done, on.sound_row),
            (true, Some(r.equip)),
            "type {kind} variation {variation}"
        );
        let off = b.with(|f| unequip_item_gui(&mut f.game, c, item));
        assert_eq!(off.sound_row, Some(r.unequip), "type {kind} variation {variation}");
    }
}

/// If the item's base item has no row, then the creature shall click the default row when the interface unequips it.
/// [`UnequipItemMessage` 0x006BC050, default 0x11 at 0x006BC105]
#[test]
fn the_interface_clicks_the_default_row_for_a_base_item_with_no_row() {
    let mut b = Bench::new();
    let c = b.stranger();
    let item = b.item_of(TYPED);
    assert_eq!(b.with(|f| unequip_item_gui(&mut f.game, c, item)).sound_row, Some(0x11));
}

/// When the interface unequips an item, the creature shall immediately put it in its backpack and raise its UNEQUIP,
/// the click before the unequip and no flash of the full overlay. [`UnequipItemMessage` 0x006BC050, the click at
/// 0x006BC10A, the unequip at 0x006BC153, the jump past the flash at 0x006BC16B]
#[test]
fn the_interface_unequips_into_the_backpack_and_clicks() {
    let mut b = Bench::new();
    let c = b.stranger();
    let sword = b.loose("sword");
    assert!(b.equip(c, sword, MAIN, ACTIVE));
    b.heard();
    let off = b.with(|f| unequip_item_gui(&mut f.game, c, sword));
    assert!(off.done && !off.flash_full && off.sound_row.is_some());
    assert!(b.slot(c, MAIN).is_none() && b.in_pack(c, sword));
    assert_eq!(b.told(), [(super::UNEQUIP, MAIN, sword)]);
}

/// If the backpack refuses the item, then the creature shall flash the inventory's full overlay for the interface's
/// unequip, click all the same, and leave the item worn. [`UnequipItemMessage` 0x006BC050, the flash 0x006BC171 to
/// 0x006BC1D3]
#[test]
fn a_refused_interface_unequip_flashes_the_full_overlay() {
    let mut b = Bench::new();
    let c = b.stranger();
    let sword = b.loose("sword");
    assert!(b.equip(c, sword, MAIN, ACTIVE));
    b.fill_pack(c);
    let refused = b.with(|f| unequip_item_gui(&mut f.game, c, sword));
    assert!(!refused.done && refused.flash_full && refused.sound_row.is_some());
    assert_eq!(b.slot(c, MAIN), Some(sword));
}

#[test]
fn unequip_into_a_full_pack_keeps_the_worn_stack_when_only_some_arrows_fit() {
    let mut b = Bench::new();
    let c = b.stranger();
    let worn = b.give(c, "arrows", 5);
    assert!(b.equip(c, worn, super::AMMO, ACTIVE));
    let spare = b.give(c, "arrows", 98);
    b.w.set_max_slots(c, 1);
    let off = b.with(|f| unequip_item_gui(&mut f.game, c, worn));
    assert!(!off.done && off.flash_full);
    assert_eq!(b.slot(c, super::AMMO), Some(worn));
    assert_eq!(b.data(worn).stack, 5);
    assert_eq!(b.w.backpack(c), [spare]);
    assert_eq!(b.data(spare).stack, 98);
}

#[test]
fn unequip_into_a_full_pack_merges_the_worn_stack_when_all_arrows_fit() {
    let mut b = Bench::new();
    let c = b.stranger();
    let worn = b.give(c, "arrows", 5);
    assert!(b.equip(c, worn, super::AMMO, ACTIVE));
    let spare = b.give(c, "arrows", 94);
    b.w.set_max_slots(c, 1);
    let off = b.with(|f| unequip_item_gui(&mut f.game, c, worn));
    assert!(off.done && !off.flash_full);
    assert_eq!(b.slot(c, super::AMMO), None);
    assert_eq!(b.w.backpack(c), [spare]);
    assert_eq!(b.data(spare).stack, 99);
}

/// If the item is made ammunition, then the creature shall finish the interface's unequip whatever the backpack holds,
/// click, and not flash. [`CCCreature::Unequip` 0x006B7690, the done written after `DestroyMadeAmmo` at 0x006B7747]
#[test]
fn an_interface_unequip_of_made_ammunition_is_done_and_does_not_flash() {
    let mut b = Bench::new();
    let c = b.stranger();
    let bow = b.loose("bow");
    assert!(b.equip(c, bow, MAIN, ACTIVE));
    let made = b.slot(c, super::AMMO).unwrap();
    b.fill_pack(c);
    let off = b.with(|f| unequip_item_gui(&mut f.game, c, made));
    assert!(off.done && !off.flash_full && off.sound_row.is_some());
}

/// If the id is no item, then the creature shall unequip nothing, click nothing and flash nothing for the interface's
/// unequip. [`UnequipItemMessage` 0x006BC050 at 0x006BC09D and 0x006BC0A6, `GetItemById` 0x005D5870 finds items alone]
#[test]
fn the_interface_unequips_nothing_for_no_item() {
    let mut b = Bench::new();
    let c = b.stranger();
    for (name, id) in [("an id no object has", ABSENT_ID), ("an object that is no item", c)] {
        assert_eq!(
            b.with(|f| unequip_item_gui(&mut f.game, c, id)),
            GuiItemMove::default(),
            "{name}"
        );
    }
}

/// When the player drops a worn item, the creature shall immediately take it out of its slot and destroy it, its
/// removal told at once and the global flags as they were, the quickbar taking one step.
/// [`CCCreature::HandleMessage_DropItemMessage` 0x006A72E0: the removal at 0x006A735B under the flag 0x400, the step at
/// 0x006A737C]
#[test]
fn a_drop_destroys_a_worn_item_telling_its_removal_at_once() {
    let mut b = Bench::new();
    let hero = b.quickbar();
    let sword = b.loose("sword");
    assert!(b.equip(hero, sword, MAIN, ACTIVE));
    b.w.inventory_flags_mut().0 = NO_NEW_MARK;
    let before = b.quickbar_cursor(hero);
    assert!(
        b.with(|f| crate::game::items::drop_item_gui(&mut f.game, hero, sword))
            .done
    );
    assert!(b.slot(hero, MAIN).is_none() && b.w.get(sword).is_none());
    assert_eq!(b.quickbar_cursor(hero), before + 1);
    assert_eq!(
        (b.w.inventory_flags().0, b.w.inventory_flags().0 & DELIVER_NOW),
        (NO_NEW_MARK, 0)
    );
}
