//! The weapon sets and the equipment as a whole: switching sets, what a slot of a set answers, a load's restore of the
//! equipment, the items a template wears, the inventory's close, and what the equipment adds to a count or a search
//! (`Equipment::SwitchToSet` 0x007977D0, `Equipment::GetItemAt` 0x00797C00, `Equipment::Load` 0x00797F70,
//! `CCCreature::LoadEquipItemList` 0x006BCC30, `CCCreature::CountItemsByTag` 0x006A2EA0).

use std::sync::Arc;

use super::{
    ACTIVE, AMMO, BOOTS, Bench, CHEST, CHOOSE, DAGGER_BASE, DESTROYED, EQUIP, IN_PACK, LEFT, MAIN, MEMBER, NO_ITEM,
    NO_SLOT, OFF_HAND, OUTSIDER, SAVED_GROUP, SET_0, SET_1, SLAB_BASE, STOWED, TwoSets, UNEQUIP, WORN, entry, saved,
    two_sets,
};
use crate::game::items::saved::{Holding, SavedItem};
use crate::game::items::{
    BITM_BASE, EVENT_INVENTORY_ADDED, EVENT_INVENTORY_REMOVED, NO_ALERT, TemplateItem, TemplateItems,
};
use crate::math::Vec3;
use crate::scripting::commands::names::{
    COUNT_ITEMS_BY_TAG, CREATE_ITEM_ON_OBJECT, GET_ACTIVE_WEAPON_SET, GET_ITEM_EQUIP_SLOT, GET_ITEM_POSSESSED_BY,
    REMOVE_ITEMS_BY_TAG, RESTORE_FOLLOWER_INVENTORY, SET_FOLLOWER_STATE, STORE_FOLLOWER_INVENTORY, SWITCH_WEAPON_SET,
    UNEQUIP_ITEM,
};
use crate::scripting::machine::Op;
use crate::scripting::value::Value::{Int as I, Object as O, String as S};
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::state::object::ObjectType;

/// When the active weapon set is switched, the equipment shall raise UNEQUIP for each old hand item, then EQUIP for each new
/// one, reading the old set as active throughout. [`Equipment::SwitchToSet` 0x007977D0, the set written at 0x00797A79]
#[test]
fn a_switch_unequips_each_old_item_then_equips_each_new_reading_the_old_set() {
    let mut b = Bench::new();
    let c = b.stranger();
    let [sword, shield, boots, bow] = [b.loose("sword"), b.loose("shield"), b.loose("boots"), b.loose("bow")];
    assert!(b.equip(c, sword, MAIN, SET_0) && b.equip(c, shield, OFF_HAND, SET_0) && b.equip(c, boots, BOOTS, SET_0));
    assert!(b.equip(c, bow, MAIN, SET_1));
    b.heard();
    b.switch_to(c, SET_1);
    let told: Vec<_> = b
        .heard()
        .into_iter()
        .map(|h| (h.event, h.int0, h.object, h.active_set))
        .collect();
    assert_eq!(
        told,
        [
            (UNEQUIP, MAIN, sword, SET_0),
            (UNEQUIP, OFF_HAND, shield, SET_0),
            (EQUIP, MAIN, bow, SET_0)
        ]
    );
    assert_eq!(b.call(c, GET_ACTIVE_WEAPON_SET, &[O(c)]), [I(SET_1)]);
    assert_eq!((b.slot(c, MAIN), b.slot(c, BOOTS)), (Some(bow), Some(boots)));
}

/// A case of [`a_switch_to_no_other_set_changes_nothing`]: the set asked for.
struct NoSwitch {
    case: &'static str,
    set: i32,
}

impl NoSwitch {
    const fn new(case: &'static str, set: i32) -> Self {
        Self { case, set }
    }
}

/// If the set asked for is the active set or not below the count, then the equipment shall never move an item or raise an event.
/// [`Equipment::SwitchToSet` 0x007977D0, the compare at 0x0079781E and the count at 0x0079780C]
#[test]
fn a_switch_to_no_other_set_changes_nothing() {
    for r in [
        NoSwitch::new("the active set", SET_0),
        NoSwitch::new("a set past the count", 5),
    ] {
        let mut b = Bench::new();
        let c = b.stranger();
        let [first, second] = [b.loose("sword"), b.loose("sword")];
        assert!(b.equip(c, first, MAIN, SET_0) && b.equip(c, second, MAIN, SET_1));
        b.heard();
        b.switch_to(c, r.set);
        assert_eq!(
            (b.slot(c, MAIN), b.stowed(c, SET_1, MAIN)),
            (Some(first), Some(second)),
            "{}",
            r.case
        );
        assert_eq!(b.call(c, GET_ACTIVE_WEAPON_SET, &[O(c)]), [I(SET_0)], "{}", r.case);
        assert!(b.heard().is_empty(), "{}", r.case);
    }
}

/// A case of [`the_scripts_switch_takes_minus_one_as_the_next_set`]: the set asked for, the set active after, and the item that
/// ends in the main hand.
struct Switch {
    case: &'static str,
    asked: i32,
    active: i32,
    main: u32,
}

impl Switch {
    const fn new(case: &'static str, asked: i32, active: i32, main: u32) -> Self {
        Self {
            case,
            asked,
            active,
            main,
        }
    }
}

/// When the scripts switch weapon sets, the item script commands shall switch to the next set for -1, wrapping past the last, and
/// to no set for a number not below the count. [`ForScript_SwitchWeaponSet` 0x006A8FA0, `Equipment::GetSetCount` 0x007977B0]
#[test]
fn the_scripts_switch_takes_minus_one_as_the_next_set() {
    let mut b = Bench::new();
    let c = b.stranger();
    let [first, second] = [b.loose("sword"), b.loose("sword")];
    assert!(b.equip(c, first, MAIN, SET_0) && b.equip(c, second, MAIN, SET_1));
    let active = |b: &mut Bench| b.call(c, GET_ACTIVE_WEAPON_SET, &[O(c)]);
    for r in [
        Switch::new("a set past the count", 2, SET_0, first),
        Switch::new("a negative set that is no -1", -5, SET_0, first),
        Switch::new("-1 is the next set", -1, SET_1, second),
        Switch::new("-1 wraps past the last", -1, SET_0, first),
    ] {
        b.call(c, SWITCH_WEAPON_SET, &[O(c), I(r.asked)]);
        assert_eq!(active(&mut b), [I(r.active)], "{}", r.case);
        assert_eq!(b.slot(c, MAIN), Some(r.main), "{}", r.case);
    }
}

/// When an item is switched out of a slot, the equipment shall store it under the slot it was worn in, so a switch back
/// returns it to that slot. [`Equipment::SwitchToSet` 0x007977D0 phase 1, `SlotItemIteratorImpl::Key` 0x007F4E70]
#[test]
fn a_switch_stores_each_item_under_its_own_slot_and_returns_it_there() {
    let mut b = Bench::new();
    let c = b.stranger();
    let sword = b.loose("sword");
    assert!(b.equip(c, sword, OFF_HAND, ACTIVE));
    b.switch_to(c, SET_1);
    assert_eq!(
        (b.stowed(c, SET_0, OFF_HAND), b.stowed(c, SET_0, MAIN)),
        (Some(sword), None)
    );
    b.switch_to(c, SET_0);
    assert_eq!((b.slot(c, OFF_HAND), b.slot(c, MAIN)), (Some(sword), None));
    // Two longswords fit both hands: the one stored in the off hand comes back to the off hand, not the first slot it fits.
    let [main, off] = [b.loose("sword"), b.loose("sword")];
    assert!(b.equip(c, main, MAIN, SET_1) && b.equip(c, off, OFF_HAND, SET_1));
    b.switch_to(c, SET_1);
    assert_eq!((b.slot(c, MAIN), b.slot(c, OFF_HAND)), (Some(main), Some(off)));
}

/// While the active set is switched, the equipment shall hold the global inventory flags at 0x202, so no INVENTORY_ADDED or
/// INVENTORY_REMOVED is raised for the party member, and restore them after. [`Equipment::SwitchToSet` 0x007977D0 at 0x00797833
/// and 0x00797A7F]
#[test]
fn a_switch_raises_no_inventory_event_and_puts_the_flags_back() {
    let mut b = Bench::new();
    let member = b.stranger();
    crate::game::party::membership::set_follower_state(&mut b.w, member, 1);
    let [old, new] = [b.loose("sword"), b.loose("sword")];
    assert!(b.equip(member, old, MAIN, SET_0) && b.equip(member, new, MAIN, SET_1));
    while b.w.next_given_to().is_some() {}
    b.w.inventory_flags = NO_ALERT;
    b.switch_to(member, SET_1);
    let kinds: Vec<i32> = std::iter::from_fn(|| b.w.next_given_to())
        .map(|(_, q)| q.event.kind)
        .collect();
    assert!(
        !kinds.contains(&EVENT_INVENTORY_ADDED) && !kinds.contains(&EVENT_INVENTORY_REMOVED),
        "{kinds:?}"
    );
    assert_eq!(b.w.inventory_flags, NO_ALERT);
}

/// When a launcher is switched out and back, the equipment shall keep the same made ammunition and make none for the set it
/// switches to. [`Equipment::SwitchToSet` 0x007977D0, the flags 0x200 at 0x00797833, `DestroyMadeAmmo` 0x006A5CD0 at 0x006A5D0E]
#[test]
fn a_switch_keeps_made_ammunition_and_makes_none() {
    let mut b = Bench::new();
    let c = b.stranger();
    let bow = b.loose("bow");
    assert!(b.equip(c, bow, MAIN, ACTIVE));
    let made = b.slot(c, AMMO).unwrap();
    b.switch_to(c, SET_1);
    assert!(!b.gone(made));
    assert_eq!(
        (
            b.stowed(c, SET_0, MAIN),
            b.stowed(c, SET_0, AMMO),
            b.stowed(c, SET_1, AMMO)
        ),
        (Some(bow), Some(made), None)
    );
    b.switch_to(c, SET_0);
    assert_eq!(b.slot(c, AMMO), Some(made), "the same made arrows come back");
}

/// While a weapon set is being switched, the equipment shall never destroy made ammunition that a handler unequips.
/// [`DestroyMadeAmmo` 0x006A5CD0 at 0x006A5D0E under the flag 0x200]
#[test]
fn a_handler_cannot_destroy_made_ammunition_during_a_switch() {
    let mut b = Bench::new();
    let c = b.stranger();
    let bow = b.loose("bow");
    assert!(b.equip(c, bow, MAIN, ACTIVE));
    let made = b.slot(c, AMMO).unwrap();
    b.scripts.add(
        "rec",
        vec![
            Op::Const(O(made)),
            Op::Const(O(c)),
            Op::Action {
                command: UNEQUIP_ITEM,
                args: 2,
            },
        ],
    );
    b.switch_to(c, SET_1);
    b.switch_to(c, SET_0);
    assert!(
        b.w.get(made).is_some(),
        "an unequip inside the switch leaves the made arrows"
    );
    assert!(b.unequip(c, made), "outside the switch the same unequip destroys them");
    assert!(b.w.get(made).is_none());
}

/// When a switch brings in a two-hander, the equipment shall leave the old set's shield stored, not in the backpack, the old
/// off hand having been filed away before the two-hander's equip. [`Equipment::SwitchToSet` 0x007977D0 phase 1 before phase 2,
/// `OnItemEquipped` 0x006C16E0]
#[test]
fn a_switch_to_a_two_hander_leaves_the_old_shield_stored() {
    let mut b = Bench::new();
    let c = b.stranger();
    let [shield, great] = [b.loose("shield"), b.loose("greatsword")];
    assert!(b.equip(c, shield, OFF_HAND, ACTIVE) && b.equip(c, great, MAIN, SET_1));
    b.heard();
    b.switch_to(c, SET_1);
    assert_eq!(b.told(), [(UNEQUIP, OFF_HAND, shield), (EQUIP, MAIN, great)]);
    assert_eq!(
        (b.slot(c, MAIN), b.stowed(c, SET_0, OFF_HAND)),
        (Some(great), Some(shield))
    );
    assert!(!b.in_pack(c, shield));
}

/// When a switch brings in an item the creature can no longer equip, the equipment shall put the item into the backpack and go
/// on with the switch. [`Equipment::SwitchToSet` 0x007977D0 phase 2, `CCCreature::Equip` answering 0 at 0x007979C5, the move under
/// the flags 0x10 at 0x007979EB]
#[test]
fn a_switch_puts_an_item_the_creature_cannot_equip_into_the_backpack() {
    let mut b = Bench::new();
    let c = b.stranger();
    let sword = b.loose("sword");
    assert!(b.equip(c, sword, MAIN, SET_1));
    b.data
        .ints
        .insert((BITM_BASE, "equippableslots".into(), super::LONGSWORD), 0);
    b.switch_to(c, SET_1);
    let o = b.w.get(c).unwrap();
    assert!(o.equipped.is_empty() && o.weapon_sets.is_empty());
    assert!(b.in_pack(c, sword));
    assert_eq!(b.call(c, GET_ACTIVE_WEAPON_SET, &[O(c)]), [I(SET_1)]);
}

/// Which of the equipment's items a slot of a set answers.
#[derive(Clone, Copy)]
enum Answer {
    Sword,
    Armour,
    Axe,
    Nothing,
}

/// A case of [`a_slot_of_a_set_answers_the_live_slot_or_the_sets_own_storage`]: the active set, the set and slot asked, the
/// answer.
struct Slot {
    case: &'static str,
    active: i32,
    set: i32,
    slot: i32,
    answer: Answer,
}

impl Slot {
    const fn new(case: &'static str, active: i32, set: i32, slot: i32, answer: Answer) -> Self {
        Self {
            case,
            active,
            set,
            slot,
            answer,
        }
    }
}

/// When a slot of a set is asked, the equipment shall answer the live slot for the active set or a number not below the
/// count, else that set's own storage, which has the weapon slots alone. [`Equipment::GetItemAt` 0x00797C00,
/// `EquipmentSet` 0x0080D390, GetItemInEquipSlot 0x00669C70]
#[test]
fn a_slot_of_a_set_answers_the_live_slot_or_the_sets_own_storage() {
    use Answer::{Armour, Axe, Nothing, Sword};
    let cases = [
        Slot::new("-1 is the active set", SET_0, ACTIVE, MAIN, Sword),
        Slot::new("a negative set", SET_0, -5, MAIN, Sword),
        Slot::new("a set past the count", SET_1, 9, MAIN, Sword),
        Slot::new("the active set's armour", SET_0, SET_0, CHEST, Armour),
        Slot::new("set 1 active, its armour", SET_1, SET_1, CHEST, Armour),
        Slot::new("the other set's weapon", SET_0, SET_1, MAIN, Axe),
        Slot::new("the other set, no armour", SET_0, SET_1, CHEST, Nothing),
        Slot::new("the active set, empty", SET_0, SET_0, OFF_HAND, Nothing),
        Slot::new("the other set, empty", SET_0, SET_1, OFF_HAND, Nothing),
    ];
    for r in cases {
        let mut b = Bench::new();
        let TwoSets { c, sword, armour, axe } = two_sets(&mut b, r.active);
        let want = match r.answer {
            Sword => Some(sword),
            Armour => Some(armour),
            Axe => Some(axe),
            Nothing => None,
        };
        assert_eq!(crate::game::items::in_slot(&b.w, c, r.slot, r.set), want, "{}", r.case);
        let asked = b.with(|f| crate::game::items::equipment::item_in_equip_slot(f.game.world, c, r.slot, r.set));
        assert_eq!(asked, want.unwrap_or(OBJECT_INVALID), "{}: GetItemInEquipSlot", r.case);
    }
}

/// A case of [`get_item_equip_slot_answers_the_active_sets_slot_and_255_otherwise`]: the object asked about, the slot answered.
struct Wears {
    case: &'static str,
    item: u32,
    want: i32,
}

impl Wears {
    const fn new(case: &'static str, item: u32, want: i32) -> Self {
        Self { case, item, want }
    }
}

/// When a script asks the slot an item is worn in, the item script commands shall answer its slot in the active set, 255 for an
/// item no one wears, an item in a stowed set, or an object that is no item. [`ScriptCommand::GetItemEquipSlot` 0x00665410, the
/// wearer set by `OnItemEquipped` 0x006C16E0 for the active set alone]
#[test]
fn get_item_equip_slot_answers_the_active_sets_slot_and_255_otherwise() {
    let mut b = Bench::new();
    let c = b.stranger();
    let chest = b.w.add(ObjectType::Placeable, "chest", "chest", b.area, Vec3::ZERO);
    let [boots, sword, shield, packed, held, stowed] = [
        b.create("boots", c, 1),
        b.create("sword", c, 1),
        b.create("shield", c, 1),
        b.create("sword", c, 1),
        b.create("sword", chest, 1),
        b.create("sword", c, 1),
    ];
    assert!(
        b.equip(c, boots, BOOTS, ACTIVE) && b.equip(c, sword, MAIN, ACTIVE) && b.equip(c, shield, OFF_HAND, ACTIVE)
    );
    assert!(b.equip(c, stowed, MAIN, SET_1));
    let slot = |b: &mut Bench, item| b.call(c, GET_ITEM_EQUIP_SLOT, &[O(item)]);
    for r in [
        Wears::new("boots", boots, BOOTS),
        Wears::new("the sword", sword, MAIN),
        Wears::new("the shield", shield, OFF_HAND),
        Wears::new("an item in the backpack", packed, NO_SLOT),
        Wears::new("an item in a chest", held, NO_SLOT),
        Wears::new("an item in the stowed set", stowed, NO_SLOT),
        Wears::new("a creature", c, NO_SLOT),
        Wears::new("no object", OBJECT_INVALID, NO_SLOT),
    ] {
        assert_eq!(slot(&mut b, r.item), [I(r.want)], "{}", r.case);
    }
    assert!(b.unequip(c, boots));
    assert_eq!(slot(&mut b, boots), [I(NO_SLOT)], "an item taken off");
    b.switch_to(c, SET_1);
    assert_eq!(slot(&mut b, stowed), [I(MAIN)], "the set switched to now has wearers");
    assert_eq!(slot(&mut b, shield), [I(NO_SLOT)], "and the set switched from none");
}

/// When a script calls GetItemEquipSlot, the item script commands shall take the item from the stack alone and push the slot, the
/// cells under it left. [`ScriptCommand::GetItemEquipSlot` 0x00665410, StackPopObject at 0x00665424]
#[test]
fn get_item_equip_slot_takes_one_cell_and_pushes_one() {
    let mut b = Bench::new();
    let c = b.stranger();
    let boots = b.create("boots", c, 1);
    assert!(b.equip(c, boots, BOOTS, ACTIVE));
    assert_eq!(
        b.call_over(Some(I(7)), c, GET_ITEM_EQUIP_SLOT, &[O(boots)]),
        [I(7), I(BOOTS)]
    );
}

/// A case of [`a_load_raises_equip_for_the_worn_items_of_the_active_set_only`]: where the saved item is, and the EQUIPs heard.
struct Restored {
    case: &'static str,
    holding: Holding,
    heard: usize,
}

impl Restored {
    const fn new(case: &'static str, holding: Holding, heard: usize) -> Self {
        Self { case, holding, heard }
    }
}

/// When a load restores the equipment, the creature shall raise EQUIP for each worn item of the active set and none for an item
/// of a stowed set or the backpack. [`Equipment::Load` 0x00797F70, the add callback 0x00797D10 into `OnItemEquipped` 0x006C16E0]
#[test]
fn a_load_raises_equip_for_the_worn_items_of_the_active_set_only() {
    for r in [
        Restored::new("a backpack item", IN_PACK, 0),
        Restored::new("a stowed set's item", STOWED, 0),
        Restored::new("an active set's item", WORN, 1),
    ] {
        let mut b = Bench::new();
        let c = b.stranger();
        b.with(|f| crate::game::items::saved::restore_item(&mut f.game, c, &saved("sword"), r.holding))
            .unwrap();
        let equips = b.heard().into_iter().filter(|h| h.event == EQUIP).count();
        assert_eq!(equips, r.heard, "{}", r.case);
    }
}

/// When a load restores the equipment, the equipment shall take the saved active set before it loads the items, the active set's
/// item worn and the other set's stored in its set. [`Equipment::Load` 0x00797F70, the set at 0x00797FA6, the items at 0x00797FB0]
#[test]
fn a_load_sets_the_active_set_before_the_items() {
    let mut b = Bench::new();
    let c = b.stranger();
    b.w.get_mut(c)
        .unwrap()
        .state
        .insert(crate::world::state::object::WEAPON_SET, SET_1);
    let in_set = |set| Holding::Slot { slot: MAIN, set };
    let stowed = b
        .with(|f| crate::game::items::saved::restore_item(&mut f.game, c, &saved("sword"), in_set(SET_0)))
        .unwrap();
    let worn = b
        .with(|f| crate::game::items::saved::restore_item(&mut f.game, c, &saved("sword"), in_set(SET_1)))
        .unwrap();
    assert_eq!((b.slot(c, MAIN), b.stowed(c, SET_0, MAIN)), (Some(worn), Some(stowed)));
}

/// A saved item's Position y is the stacking group in a backpack and the weapon set in the equipment: where it is, and the group
/// it keeps.
struct Group {
    case: &'static str,
    holding: Holding,
    kept: f32,
}

impl Group {
    const fn new(case: &'static str, holding: Holding, kept: f32) -> Self {
        Self { case, holding, kept }
    }
}

/// When a load restores an item, the item location shall give the item its saved stacking group in a backpack and none in the
/// equipment, where the position's y is the weapon set. [`ItemLocation::LoadItemList` 0x007626C0, `CCItem::StackingGroupID`
/// +0x600]
#[test]
fn a_restored_items_stacking_group_is_kept_in_a_pack_and_not_in_the_equipment() {
    for r in [
        Group::new("a backpack", IN_PACK, SAVED_GROUP),
        Group::new("the equipment", STOWED, 0.0),
    ] {
        let mut b = Bench::new();
        let c = b.stranger();
        let mut item = saved("sword");
        item.props.stacking_group = SAVED_GROUP;
        let restored = b
            .with(|f| crate::game::items::saved::restore_item(&mut f.game, c, &item, r.holding))
            .unwrap();
        assert_eq!(b.data(restored).props.stacking_group, r.kept, "{}", r.case);
    }
}

/// A case of [`a_saved_positions_slot_and_set_are_truncated_toward_zero`]: the saved Position, and the slot and set it gives.
struct Position {
    case: &'static str,
    x: f32,
    y: f32,
    slot: i32,
    set: i32,
}

impl Position {
    const fn new(case: &'static str, x: f32, y: f32, slot: i32, set: i32) -> Self {
        Self { case, x, y, slot, set }
    }
}

/// When a load reads a saved item's Position, the item location shall take the slot from x and the set from y, each truncated
/// toward zero. [`SlotItemLocation::PositionToLocation` 0x00797420, the rounding set toward zero by `OR 0xC00` at 0x00797432]
#[test]
fn a_saved_positions_slot_and_set_are_truncated_toward_zero() {
    for r in [
        Position::new("whole numbers", 2.0, 1.0, 2, 1),
        Position::new("fractions", 2.7, 0.5, 2, 0),
        Position::new("a negative and a near whole", -0.9, 1.99, 0, 1),
    ] {
        let got = crate::game::items::saved::position_to_location(crate::math::Vec2::new(r.x, r.y));
        assert_eq!(got, (r.slot, r.set), "{}", r.case);
    }
}

/// When a load restores a worn item, the equipment shall wear it though the creature cannot use it, and the creature shall add
/// none of its stats again over the totals the save holds. [`Equipment::Load` 0x00797F70 adds through the location, `CCCreature::Load`
/// 0x006ABE40 sets +0xC58, `OnItemEquipped` 0x006C16E0]
#[test]
fn a_restored_worn_item_is_not_checked_and_adds_no_stats() {
    const PROPERTIES: std::ops::Range<i32> = 0..16;
    let mut b = Bench::new();
    let hero = b.w.hero();
    let totals = |b: &Bench| -> Vec<f32> {
        PROPERTIES
            .map(|p| crate::game::combat::property(b.w.get(hero).unwrap(), p, crate::world::properties::TOTAL))
            .collect()
    };
    let before = totals(&b);
    let damaged_boots = SavedItem {
        damaged: true,
        ..saved("boots")
    };
    let worn = Holding::Slot {
        slot: BOOTS,
        set: SET_0,
    };
    let id = b
        .with(|f| crate::game::items::saved::restore_item(&mut f.game, hero, &damaged_boots, worn))
        .expect("restored");
    assert_eq!(b.slot(hero, BOOTS), Some(id), "worn though unusable");
    assert_eq!(totals(&b), before);
}

/// How the creature loads its template: as it is made, with the ItemList replacing, or as a pool member.
#[derive(Clone, Copy, PartialEq)]
enum Load {
    Made,
    Replacing,
    PoolMember,
}

/// A case of [`a_template_wears_each_entry_its_slot_takes_and_packs_the_rest`]: the Equip_ItemList entries (resref, slot), the
/// ItemList (resrefs), how it is loaded, the slots worn at the end and the backpack's resrefs.
struct Worn {
    case: &'static str,
    equipped: &'static [(&'static str, i32)],
    backpack: &'static [&'static str],
    load: Load,
    worn: &'static [i32],
    packed: &'static [&'static str],
}

impl Worn {
    /// An Equip_ItemList alone, loaded as the creature is made.
    const fn new(
        case: &'static str,
        equipped: &'static [(&'static str, i32)],
        worn: &'static [i32],
        packed: &'static [&'static str],
    ) -> Self {
        Self {
            case,
            equipped,
            backpack: &[],
            load: Load::Made,
            worn,
            packed,
        }
    }

    /// The same list loaded for a pool member.
    const fn pool(
        case: &'static str,
        equipped: &'static [(&'static str, i32)],
        worn: &'static [i32],
        packed: &'static [&'static str],
    ) -> Self {
        Self {
            load: Load::PoolMember,
            ..Self::new(case, equipped, worn, packed)
        }
    }

    /// An Equip_ItemList and an ItemList (whose loading `replacing` says), nothing worn at the end.
    const fn listed(
        case: &'static str,
        equipped: &'static [(&'static str, i32)],
        backpack: &'static [&'static str],
        load: Load,
        packed: &'static [&'static str],
    ) -> Self {
        Self {
            backpack,
            load,
            ..Self::new(case, equipped, &[], packed)
        }
    }
}

/// When a creature loads its template's Equip_ItemList, it shall immediately wear each entry its slot takes and put each
/// other entry it makes into the backpack. [`CCCreature::LoadEquipItemList` 0x006BCC30, 0x006BCD35 to 0x006BCE20]
#[test]
fn a_template_wears_each_entry_its_slot_takes_and_packs_the_rest() {
    const ROBE_AND_BOOTS: &[(&str, i32)] = &[("robe", CHEST), ("boots", BOOTS)];
    const BOOTS_REFUSED: &[(&str, i32)] = &[("boots", CHEST)];
    const NOTHING_AND_BOOTS: &[(&str, i32)] = &[("nothing", CHEST), ("boots", BOOTS)];
    const CRACKED_AND_BOOTS: &[(&str, i32)] = &[("cracked", MAIN), ("boots", BOOTS)];
    const SLAB_AND_BOOTS: &[(&str, i32)] = &[("slab", 32), ("boots", BOOTS)];
    const TWO_ARROWS: &[(&str, i32)] = &[("arrows", BOOTS), ("arrows", BOOTS)];
    const SWORD: &[&str] = &["sword"];
    const BOOTS_ONLY: &[&str] = &["boots"];
    const BOOTS_AND_SWORD: &[&str] = &["boots", "sword"];
    use Load::{Made, Replacing};
    let cases = [
        Worn::new("entries their slots take", ROBE_AND_BOOTS, &[CHEST, BOOTS], &[]),
        Worn::new("an entry its slot refuses", BOOTS_REFUSED, &[], &["boots"]),
        Worn::new("an entry with no template", NOTHING_AND_BOOTS, &[BOOTS], &[]),
        Worn::new("an item it cannot use", CRACKED_AND_BOOTS, &[BOOTS], &["cracked"]),
        Worn::pool("the same of a pool member", CRACKED_AND_BOOTS, &[BOOTS], &["cracked"]),
        Worn::new("one Equip refuses, slot test passed", SLAB_AND_BOOTS, &[BOOTS], &[]),
        Worn::new("refused arrows merge", TWO_ARROWS, &[], &["arrows"]),
        Worn::listed("ItemList follows", BOOTS_REFUSED, SWORD, Replacing, BOOTS_AND_SWORD),
        Worn::listed("ItemList needs replace", BOOTS_REFUSED, SWORD, Made, BOOTS_ONLY),
    ];
    for r in cases {
        let mut b = Bench::new();
        let cracked = crate::game::items::ItemTemplate {
            damaged: true,
            ..b.data.items["sword"].clone()
        };
        b.data.items.insert("cracked".into(), cracked);
        b.data.ints.insert((BITM_BASE, "equippableslots".into(), SLAB_BASE), 1);
        b.data.items.insert(
            "slab".into(),
            crate::game::items::ItemTemplate {
                base_item: SLAB_BASE,
                stack: 1,
                tag: "slab".into(),
                ability: -1,
                ..Default::default()
            },
        );
        let c = if r.load == Load::PoolMember {
            b.w.hero()
        } else {
            b.stranger()
        };
        let list = TemplateItems {
            equipped: r
                .equipped
                .iter()
                .map(|&(resref, slot)| entry(resref, slot, ACTIVE))
                .collect(),
            backpack: r.backpack.iter().map(|&resref| entry(resref, CHOOSE, ACTIVE)).collect(),
        };
        b.with(|f| {
            crate::game::items::inventory::load_equip_item_list(&mut f.game, c, &list, r.load == Load::Replacing)
        });
        let mut slots: Vec<i32> = b.w.get(c).unwrap().equipped.keys().copied().collect();
        slots.sort_unstable();
        assert_eq!(slots, r.worn, "{}", r.case);
        let resrefs: Vec<String> =
            b.w.backpack(c)
                .iter()
                .map(|&i| b.w.get(i).unwrap().resref.clone())
                .collect();
        assert_eq!(resrefs, r.packed, "{}", r.case);
        if r.equipped == SLAB_AND_BOOTS {
            let slab =
                b.w.ids()
                    .into_iter()
                    .find(|&i| b.w.get(i).is_some_and(|o| o.resref == "slab"));
            assert!(slab.is_some(), "{}: made, held by nothing", r.case);
        }
    }
}

/// When a creature loads its template's Equip_ItemList, each entry shall go to the weapon set its SetNumber names, the active set
/// for none, and wear the entry's StackSize, Droppable and Stealable. [`CCCreature::LoadEquipItemList` 0x006BCC30 at 0x006BCD64,
/// `LoadFromListEntry` 0x00753800]
#[test]
fn a_template_entry_goes_to_its_set_and_carries_its_fields() {
    let mut b = Bench::new();
    let c = b.stranger();
    let fielded = |slot, set| TemplateItem {
        stack: Some(3),
        droppable: Some(true),
        stealable: Some(true),
        ..entry("boots", slot, set)
    };
    let list = TemplateItems {
        equipped: vec![
            entry("sword", MAIN, SET_1),
            entry("sword", OFF_HAND, ACTIVE),
            fielded(BOOTS, ACTIVE),
            fielded(CHEST, ACTIVE),
        ],
        backpack: vec![],
    };
    b.with(|f| crate::game::items::inventory::load_equip_item_list(&mut f.game, c, &list, false));
    let o = b.w.get(c).unwrap();
    assert!(
        o.weapon_sets.contains_key(&(SET_1, MAIN)) && !o.equipped.contains_key(&MAIN),
        "set 1 is not the active set"
    );
    assert!(o.equipped.contains_key(&OFF_HAND), "no set is the active set");
    let (worn, packed) = (o.equipped[&BOOTS], b.w.backpack(c)[0]);
    for item in [worn, packed] {
        let i = b.data(item);
        assert_eq!((i.stack, i.droppable, i.stealable), (3, true, true));
    }
}

/// When a creature loads a refused entry into a pool member's backpack, the creature shall add the item as a backpack add does:
/// marked newly acquired, the Items received alert and INVENTORY_ADDED. [`CCCreature::LoadEquipItemList` 0x006BCC30 at 0x006BCDAE,
/// `CCParty::OnItemAdded` 0x006313A0]
#[test]
fn a_refused_template_entry_is_added_to_a_pool_members_backpack_as_any_add_is() {
    let mut b = Bench::new();
    let hero = b.w.hero();
    let list = TemplateItems {
        equipped: vec![entry("boots", CHEST, ACTIVE)],
        backpack: vec![],
    };
    b.with(|f| crate::game::items::inventory::load_equip_item_list(&mut f.game, hero, &list, false));
    let packed = b.w.backpack(hero).to_vec();
    assert_eq!(packed.len(), 1);
    assert!(b.data(packed[0]).newly_acquired);
    assert!(crate::gui::interface_queues::take_items_alert(&mut b.w));
    let added = std::iter::from_fn(|| b.w.next_given_to())
        .filter(|(_, q)| q.event.kind == EVENT_INVENTORY_ADDED && q.event.data.objects() == [packed[0]])
        .count();
    assert!(added > 0);
}

/// A case of [`closing_the_inventory_moves_a_lone_off_hand_weapon_to_the_main_hand`]: whether the creature is an active party
/// member, what its hands hold (resrefs, [`NO_ITEM`] for none) and what they hold after the close.
struct Close {
    case: &'static str,
    member: bool,
    main: &'static str,
    off: &'static str,
    main_after: &'static str,
    off_after: &'static str,
}

impl Close {
    const fn new(
        case: &'static str,
        member: bool,
        main: &'static str,
        off: &'static str,
        main_after: &'static str,
        off_after: &'static str,
    ) -> Self {
        Self {
            case,
            member,
            main,
            off,
            main_after,
            off_after,
        }
    }
}

/// When the inventory screen closes, the creature shall immediately unequip the off-hand weapon of each active party member with
/// an empty main hand and equip it in the main hand, a shield left. [`GUIInventory::Close` 0x007315E0, 0x007317B9 to 0x0073189E]
/// Lodged here, the interface's at its rollout: the close is the screen's.
#[test]
fn closing_the_inventory_moves_a_lone_off_hand_weapon_to_the_main_hand() {
    let cases = [
        Close::new("a lone weapon of a member", MEMBER, NO_ITEM, "sword", "sword", NO_ITEM),
        Close::new("outside the party", OUTSIDER, NO_ITEM, "sword", NO_ITEM, "sword"),
        Close::new("a lone shield", MEMBER, NO_ITEM, "shield", NO_ITEM, "shield"),
        Close::new("a held main hand", MEMBER, "sword", "sword", "sword", "sword"),
        Close::new("a weapon refused", MEMBER, NO_ITEM, "dagger", NO_ITEM, NO_ITEM),
    ];
    for r in cases {
        let mut b = Bench::new();
        b.data.ints.insert((BITM_BASE, "type".into(), DAGGER_BASE), 2);
        b.data
            .ints
            .insert((BITM_BASE, "equippableslots".into(), DAGGER_BASE), 2);
        b.data.items.insert(
            "dagger".into(),
            crate::game::items::ItemTemplate {
                base_item: DAGGER_BASE,
                stack: 1,
                tag: "dagger".into(),
                ability: -1,
                ..Default::default()
            },
        );
        let c = b.stranger();
        if r.member {
            crate::game::party::membership::set_follower_state(&mut b.w, c, 1);
        }
        let [held_main, held_off] = [r.main, r.off].map(|resref| (!resref.is_empty()).then(|| b.loose(resref)));
        for (item, slot) in [(held_main, MAIN), (held_off, OFF_HAND)] {
            if let Some(item) = item {
                assert!(b.equip(c, item, slot, ACTIVE), "{}", r.case);
            }
        }
        b.heard();
        b.with(|f| crate::game::items::move_lone_off_hands(&mut f.game));
        let resref = |b: &Bench, slot| {
            b.slot(c, slot)
                .map(|i| b.w.get(i).unwrap().resref.clone())
                .unwrap_or_default()
        };
        assert_eq!(
            (resref(&b, MAIN).as_str(), resref(&b, OFF_HAND).as_str()),
            (r.main_after, r.off_after),
            "{}",
            r.case
        );
        if r.case == "a lone weapon of a member" {
            let moved = held_off.unwrap();
            assert_eq!(
                b.told(),
                [(UNEQUIP, OFF_HAND, moved), (EQUIP, MAIN, moved)],
                "{}",
                r.case
            );
        }
        if r.case == "a weapon refused" {
            assert!(b.in_pack(c, held_off.unwrap()), "{}", r.case);
        }
    }
}

/// When a party member equips an item from the shared backpack, the equipment shall hold it in the member's own slot and the
/// inventory shall lose it from the backpack both members see. [`CCCreature::Equip` into the member's `Equipment`,
/// `Inventory::Remove` 0x00740300 of the party's]
#[test]
fn a_party_members_equipment_is_its_own_while_the_backpack_is_shared() {
    let mut b = Bench::new();
    let hero = b.w.hero();
    let follower = b.stranger();
    b.call(hero, SET_FOLLOWER_STATE, &[O(follower), I(1)]);
    let [robe, boots] = [b.create("robe", hero, 1), b.create("boots", follower, 1)];
    assert_eq!(b.w.backpack(hero), [robe, boots]);
    assert_eq!(b.w.backpack(follower), [robe, boots]);
    assert!(b.equip(follower, boots, BOOTS, ACTIVE));
    assert_eq!(
        (b.w.backpack(hero), b.w.backpack(follower)),
        ([robe].as_slice(), [robe].as_slice())
    );
    assert_eq!((b.slot(follower, BOOTS), b.slot(hero, BOOTS)), (Some(boots), None));
}

/// When a script counts the items of a tag a creature carries, the creature shall answer the backpack's count plus those worn in
/// the active set and in each stowed set. [`CCCreature::CountItemsByTag` 0x006A2EA0, +0x7B0 then +0x7A0]
#[test]
fn a_count_adds_the_equipment_of_every_set_to_the_backpack() {
    let mut b = Bench::new();
    let c = b.stranger();
    let [_carried, worn, spare] = [
        b.create("sword", c, 1),
        b.create("sword", c, 1),
        b.create("sword", c, 1),
    ];
    assert!(b.equip(c, worn, MAIN, SET_0) && b.equip(c, spare, MAIN, SET_1));
    assert_eq!(b.w.backpack(c).len(), 1);
    assert_eq!(b.call(c, COUNT_ITEMS_BY_TAG, &[O(c), S(Arc::from("sword"))]), [I(3)]);
}

/// When a script asks for the first item of a tag a creature possesses, the creature shall answer the backpack's match, else a
/// worn item of the live slots, else set 0's storage, else set 1's. [`CCCreature::FindItemByTag` 0x006A2E60,
/// `EquipmentItemIteratorImpl` 0x00797510]
#[test]
fn the_first_item_of_a_tag_is_found_in_the_backpack_then_the_live_slots_then_each_set() {
    let mut b = Bench::new();
    let c = b.stranger();
    let tagged = |b: &mut Bench| {
        let item = b.item_of(super::LONGSWORD);
        b.w.get_mut(item).unwrap().tag = "x".into();
        b.data(item).owner = c;
        item
    };
    let [worn, set0, set1] = [tagged(&mut b), tagged(&mut b), tagged(&mut b)];
    {
        let o = b.w.get_mut(c).unwrap();
        o.equipped.insert(5, worn);
        o.weapon_sets.insert((SET_1, MAIN), set1);
        o.weapon_sets.insert((SET_0, OFF_HAND), set0);
    }
    let first = |b: &mut Bench| b.call(c, GET_ITEM_POSSESSED_BY, &[O(c), S(Arc::from("x"))]);
    assert_eq!(first(&mut b), [O(worn)], "the live slots first");
    b.w.get_mut(c).unwrap().equipped.clear();
    assert_eq!(first(&mut b), [O(set0)], "then set 0's storage");
    b.w.get_mut(c).unwrap().weapon_sets.remove(&(SET_0, OFF_HAND));
    assert_eq!(first(&mut b), [O(set1)], "then set 1's");
    let packed = b.create("sword", c, 1);
    b.w.get_mut(packed).unwrap().tag = "x".into();
    assert_eq!(first(&mut b), [O(packed)], "the backpack before the equipment");
}

/// A case of [`a_removal_by_tag_asks_the_equipment_for_what_the_backpack_did_not_give`]: how many are worn, how many are asked,
/// whether the backpack's match is left held by no one (else destroyed), and how many worn are destroyed.
struct ByTag {
    case: &'static str,
    worn: usize,
    asked: i32,
    pack_left: bool,
    worn_destroyed: usize,
}

impl ByTag {
    const fn new(case: &'static str, worn: usize, asked: i32, pack_left: bool, worn_destroyed: usize) -> Self {
        Self {
            case,
            worn,
            asked,
            pack_left,
            worn_destroyed,
        }
    }
}

/// When a script removes n items of a tag, the creature shall immediately take them from the backpack, then n less what
/// it gave from the equipment. [`CCCreature::TakeItemsByTag` 0x006B3410, 0x006B34A7 and 0x006B34CF to 0x006B350F]
#[test]
fn a_removal_by_tag_asks_the_equipment_for_what_the_backpack_did_not_give() {
    let cases = [
        ByTag::new("the backpack fills the count", 1, 1, DESTROYED, 0),
        ByTag::new("one worn item makes up the count", 1, 2, LEFT, 1),
        ByTag::new("two worn, one of them taken", 2, 2, LEFT, 1),
    ];
    for r in cases {
        let mut b = Bench::new();
        let c = b.stranger();
        let tagged = |b: &mut Bench| {
            let args = [
                Value::Resource(Arc::from("sword")),
                O(c),
                I(1),
                S(Arc::from("x")),
                I(0),
                I(1),
            ];
            let made = b.call(c, CREATE_ITEM_ON_OBJECT, &args);
            let [O(item)] = made[..] else { panic!("{made:?}") };
            item
        };
        let worn: Vec<u32> = (0..r.worn as i32)
            .map(|slot| {
                let item = tagged(&mut b);
                assert!(b.equip(c, item, slot, ACTIVE), "{}", r.case);
                item
            })
            .collect();
        let packed = tagged(&mut b);
        b.call(c, REMOVE_ITEMS_BY_TAG, &[O(c), S(Arc::from("x")), I(r.asked)]);
        b.w.destroy_due();
        assert!(
            !b.w.backpack(c).contains(&packed),
            "{}: taken out of the backpack",
            r.case
        );
        assert_eq!(b.w.get(packed).is_some(), r.pack_left, "{}", r.case);
        assert_eq!(
            worn.iter().filter(|&&i| b.w.get(i).is_none()).count(),
            r.worn_destroyed,
            "{}",
            r.case
        );
    }
}

/// When a script restores a follower's inventory, the creature shall immediately hold each item it wore in its slot again.
/// [`RestoreFollowerInventory` 0x00639290, `StoreFollowerInventory` 0x00638EB0, `ForgetStoredItem` 0x00636250] Lodged here, the
/// party's at its rollout: the party then forgets the stored item.
#[test]
fn a_followers_stored_equipment_goes_back_to_its_slot_and_is_then_forgotten() {
    let mut b = Bench::new();
    let c = b.stranger();
    let chest = b.w.add(ObjectType::Placeable, "chest", "chest", b.area, Vec3::ZERO);
    let sword = b.loose("sword");
    assert!(b.equip(c, sword, MAIN, ACTIVE));
    b.call(c, STORE_FOLLOWER_INVENTORY, &[O(c), O(chest)]);
    assert!(b.w.get(chest).unwrap().inventory.contains(&sword));
    assert_eq!(b.w.party_state.stored_items.get(&sword).map(|s| s.owner), Some(c));
    b.call(c, RESTORE_FOLLOWER_INVENTORY, &[O(c), O(chest)]);
    assert_eq!(b.slot(c, MAIN), Some(sword));
    assert!(b.w.party_state.stored_items.is_empty());
}
