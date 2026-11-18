//! Whether a slot takes an item: `CanEquipItemInSlot`'s three answers (0 no, 1 yes, 2 unusable), the heavy one-hander's rule,
//! what the equipment makes of them, and what an item put in the off hand does to a two-handed main hand.

use super::*;
use crate::game::abilities::held::{AbilityType, ITEM, TALENT};
use crate::game::items::NO_WRAPPER_CHECK;
use crate::game::items::equipment::{EQUIP_NO, EQUIP_OK, EQUIP_UNUSABLE, HEAVY_OFF_HAND_ABILITY};

/// The slot number that asks the equipment to choose (`SLOT_INVALID`).
const ANY_SLOT: i32 = 255;
/// A base item for the main hand and the off hand (EquippableSlots 3), heavy.
const HEAVY_BASE: i32 = 200;
/// A base item for both hands (3), not heavy.
const LIGHT_BASE: i32 = 201;
/// A base item for the main hand alone (EquippableSlots 1): two-handed.
const TWO_HANDED_BASE: i32 = 202;
/// Both hands, IsHeavy 0; both hands and no IsHeavy cell; the two hands and the ammunition slot, heavy; heavy with no
/// EquippableSlots cell.
const HEAVY_ZERO_BASE: i32 = 210;
const HEAVY_UNKNOWN_BASE: i32 = 211;
const HEAVY_RANGED_BASE: i32 = 212;
const HEAVY_NO_SLOTS_BASE: i32 = 213;
/// The ammunition slot is in the mask 7 of a base item with the hands.
const HANDS_AND_AMMUNITION: i32 = 7;
/// Whether an occupant is irremovable, a named bool.
const IRREMOVABLE: bool = true;
const REMOVABLE: bool = false;

/// A world whose tables have the base items above as templates ("heavy", "light", "two_hander", "heavy_zero",
/// "heavy_unknown", "heavy_ranged", "heavy_no_slots") and ability 3036 an ability of the type `talent_type` where one is given.
fn can_equip_game(talent_type: Option<i32>) -> Bench {
    let mut g = usable_game();
    for (resref, base, slots, heavy) in [
        ("heavy", HEAVY_BASE, Some(3), Some(1)),
        ("light", LIGHT_BASE, Some(3), None),
        ("two_hander", TWO_HANDED_BASE, Some(1), None),
        ("heavy_zero", HEAVY_ZERO_BASE, Some(3), Some(0)),
        ("heavy_unknown", HEAVY_UNKNOWN_BASE, Some(3), None),
        ("heavy_ranged", HEAVY_RANGED_BASE, Some(HANDS_AND_AMMUNITION), Some(1)),
        ("heavy_no_slots", HEAVY_NO_SLOTS_BASE, None, Some(1)),
    ] {
        add_template(&mut g, resref, base);
        if let Some(slots) = slots {
            base_int(&mut g, "EquippableSlots", base, slots);
        }
        if let Some(heavy) = heavy {
            base_int(&mut g, "IsHeavy", base, heavy);
        }
    }
    if let Some(kind) = talent_type {
        let key = (
            crate::TABLE_ABILITIES,
            "abilitytype".to_string(),
            HEAVY_OFF_HAND_ABILITY,
        );
        g.data.ints.insert(key, kind);
    }
    g
}

/// A creature of the party's pool that has not the talent that lets it hold a heavy one-hander in the off hand.
fn pool_member(g: &mut Bench) -> u32 {
    let hero = g.w.hero();
    let member = g.stranger();
    g.call(hero, SET_FOLLOWER_STATE, &[O(member), I(1)]);
    member
}

/// What `CanEquipItemInSlot` answers for `item` in `slot` of `c`.
fn reason(g: &mut Bench, c: u32, item: u32, slot: i32) -> u8 {
    g.with(|f| crate::game::items::equipment::can_equip_item_in_slot(&mut f.game, c, item, slot))
}

/// An item of the template, a slot, and the answer for a creature outside the pool.
struct Slot {
    case: &'static str,
    resref: &'static str,
    slot: i32,
    reason: u8,
}

const fn slot(case: &'static str, resref: &'static str, slot: i32, reason: u8) -> Slot {
    Slot {
        case,
        resref,
        slot,
        reason,
    }
}

/// Slot 36 is slot 4 (the chest) and 32 is slot 0: a slot's bit is `1 << (slot & 31)`.
const SLOT_32: i32 = 32;
const SLOT_36: i32 = 36;

const SLOTS: [Slot; 7] = [
    slot("any slot", "heavy", ANY_SLOT, EQUIP_NO),
    slot("not in the mask", "heavy", CHEST, EQUIP_NO),
    slot("in the mask", "light", MAIN, EQUIP_OK),
    slot("slot 32 is slot 0", "heavy", SLOT_32, EQUIP_OK),
    slot("slot 36 is slot 4", "heavy", SLOT_36, EQUIP_NO),
    slot("no mask at all", "plain", MAIN, EQUIP_NO),
    slot("a heavy one-hander", "heavy", MAIN, EQUIP_OK),
];

/// When a slot is asked whether it takes an item whose mask lacks the slot's bit (1 << (slot & 31)), the creature shall
/// immediately answer 0. [`CCCreature::CanEquipItemInSlot` 0x006AF630 at 0x006AF660, 0x006AF664]
#[test]
fn a_slot_not_in_the_items_mask_takes_nothing() {
    for Slot {
        case,
        resref,
        slot,
        reason: want,
    } in SLOTS
    {
        let mut g = can_equip_game(None);
        let c = g.stranger();
        let item = g.loose(resref);
        assert_eq!(reason(&mut g, c, item, slot), want, "{case}");
    }
}

/// An occupant of the main hand, the item asked about, the slot asked and the answer.
struct Occupied {
    case: &'static str,
    irremovable: bool,
    damaged: bool,
    asked: i32,
    reason: u8,
}

const fn occupied(case: &'static str, irremovable: bool, damaged: bool, asked: i32, reason: u8) -> Occupied {
    Occupied {
        case,
        irremovable,
        damaged,
        asked,
        reason,
    }
}

const OCCUPIED: [Occupied; 6] = [
    occupied("irremovable", IRREMOVABLE, WHOLE, MAIN, EQUIP_NO),
    occupied("the other hand", IRREMOVABLE, WHOLE, OFF_HAND, EQUIP_OK),
    occupied("irremovable, damaged", IRREMOVABLE, DAMAGED, MAIN, EQUIP_NO),
    occupied("other hand, damaged", IRREMOVABLE, DAMAGED, OFF_HAND, EQUIP_UNUSABLE),
    occupied("removable, damaged", REMOVABLE, DAMAGED, MAIN, EQUIP_UNUSABLE),
    occupied("removable", REMOVABLE, WHOLE, MAIN, EQUIP_OK),
];

/// When a slot is asked whether it takes an item, the creature shall immediately answer 0 where the slot holds an
/// irremovable item, before it asks whether the creature can use the item. [`CCCreature::CanEquipItemInSlot` 0x006AF630
/// at 0x006AF695, 0x006AF6CA]
#[test]
fn an_irremovable_occupant_refuses_before_the_use_test() {
    for Occupied {
        case,
        irremovable,
        damaged,
        asked,
        reason: want,
    } in OCCUPIED
    {
        let mut g = can_equip_game(None);
        let c = g.stranger();
        let occupant = g.loose("light");
        assert!(g.equip_item(c, occupant, MAIN, -1));
        g.data(occupant).irremovable = irremovable;
        let item = g.loose("light");
        g.data(item).damaged = damaged;
        assert_eq!(reason(&mut g, c, item, asked), want, "{case}");
    }
}

/// An item, whether the off hand's occupant is irremovable, and the answer for the main hand.
struct OffHand {
    case: &'static str,
    resref: &'static str,
    irremovable: bool,
    reason: u8,
}

const fn off_hand(case: &'static str, resref: &'static str, irremovable: bool, reason: u8) -> OffHand {
    OffHand {
        case,
        resref,
        irremovable,
        reason,
    }
}

const OFF_HANDS: [OffHand; 3] = [
    off_hand("two-hander, irremovable", "two_hander", IRREMOVABLE, EQUIP_NO),
    off_hand("one-hander, irremovable", "light", IRREMOVABLE, EQUIP_OK),
    off_hand("two-hander, removable", "two_hander", REMOVABLE, EQUIP_OK),
];

/// When the main hand is asked whether it takes a two-handed item, the creature shall immediately answer 0 where the off
/// hand holds an irremovable item. [`CCCreature::CanEquipItemInSlot` 0x006AF630 at 0x006AF6C6]
#[test]
fn a_two_hander_is_barred_by_an_irremovable_off_hand() {
    for OffHand {
        case,
        resref,
        irremovable,
        reason: want,
    } in OFF_HANDS
    {
        let mut g = can_equip_game(None);
        let c = g.stranger();
        let off = g.loose("light");
        assert!(g.equip_item(c, off, OFF_HAND, -1));
        g.data(off).irremovable = irremovable;
        let item = g.loose(resref);
        assert_eq!(reason(&mut g, c, item, MAIN), want, "{case}");
    }
}

/// A slot asked about a damaged light one-hander, and the answer.
struct Broken {
    case: &'static str,
    slot: i32,
    reason: u8,
}

const fn broken(case: &'static str, slot: i32, reason: u8) -> Broken {
    Broken { case, slot, reason }
}

const BROKEN: [Broken; 4] = [
    broken("main hand", MAIN, EQUIP_UNUSABLE),
    broken("off hand", OFF_HAND, EQUIP_UNUSABLE),
    broken("outside the mask", AMMO, EQUIP_NO),
    broken("any slot", ANY_SLOT, EQUIP_NO),
];

/// When a slot is asked whether it takes an item the creature cannot use, the creature shall immediately answer 2 for
/// each slot the item's mask has. [`CCCreature::CanEquipItemInSlot` 0x006AF630 at 0x006AF6DA; `CanUseItem` 0x006AE8B0]
#[test]
fn an_unusable_item_is_2_in_any_slot_its_mask_has() {
    for Broken {
        case,
        slot,
        reason: want,
    } in BROKEN
    {
        let mut g = can_equip_game(None);
        let c = g.stranger();
        let item = g.loose("light");
        g.data(item).damaged = true;
        assert_eq!(reason(&mut g, c, item, slot), want, "{case}");
    }
}

/// Whether the creature is of the pool, the item and the slot, and the answer.
struct Heavy {
    case: &'static str,
    in_pool: bool,
    resref: &'static str,
    slot: i32,
    reason: u8,
}

const fn heavy(case: &'static str, in_pool: bool, resref: &'static str, slot: i32, reason: u8) -> Heavy {
    Heavy {
        case,
        in_pool,
        resref,
        slot,
        reason,
    }
}

const IN_POOL: bool = true;
const OUTSIDE_POOL: bool = false;

const HEAVIES: [Heavy; 8] = [
    heavy("outside the pool", OUTSIDE_POOL, "heavy", OFF_HAND, EQUIP_OK),
    heavy("both hands, heavy", IN_POOL, "heavy", OFF_HAND, EQUIP_UNUSABLE),
    heavy("the main hand", IN_POOL, "heavy", MAIN, EQUIP_OK),
    heavy("a light one-hander", IN_POOL, "light", OFF_HAND, EQUIP_OK),
    heavy("IsHeavy 0", IN_POOL, "heavy_zero", OFF_HAND, EQUIP_OK),
    heavy("no IsHeavy cell", IN_POOL, "heavy_unknown", OFF_HAND, EQUIP_OK),
    heavy("more than the hands", IN_POOL, "heavy_ranged", OFF_HAND, EQUIP_OK),
    heavy("no slots cell", IN_POOL, "heavy_no_slots", OFF_HAND, EQUIP_NO),
];

/// When the off hand is asked whether it takes a heavy item that fits exactly the two hands, the creature shall
/// immediately answer 2 for a party-pool member without ability 3036. [`CCCreature::CanEquipItemInSlot` 0x006AF630 at
/// 0x006AF6F1..0x006AF740; `CItem::IsHeavyOneHanded` 0x00A664E0 at 0x00A66503, 0x00A6652C, 0x00A66534]
#[test]
fn a_heavy_one_hander_is_not_for_the_off_hand_of_a_pool_member_without_the_talent() {
    for Heavy {
        case,
        in_pool,
        resref,
        slot,
        reason: want,
    } in HEAVIES
    {
        let mut g = can_equip_game(Some(TALENT));
        let c = if in_pool { pool_member(&mut g) } else { g.stranger() };
        let item = g.loose(resref);
        assert_eq!(reason(&mut g, c, item, slot), want, "{case}");
    }
}

/// When the off hand is asked whether it takes a heavy one-hander, the creature shall immediately answer 1 for a pool
/// member with ability 3036 among its talents. [`CCCreature::CanEquipItemInSlot` 0x006AF630 at 0x006AF73E]
#[test]
fn the_talent_lets_a_pool_member_hold_a_heavy_one_hander_in_the_off_hand() {
    let mut g = can_equip_game(Some(TALENT));
    let c = pool_member(&mut g);
    g.w.get_mut(c)
        .unwrap()
        .abilities
        .give(AbilityType::Talent, HEAVY_OFF_HAND_ABILITY);
    let item = g.loose("heavy");
    assert_eq!(reason(&mut g, c, item, OFF_HAND), EQUIP_OK);
}

/// What abi_base says of ability 3036: its type (none for no row).
const NOT_TALENTS: [Option<i32>; 2] = [Some(ITEM), None];

/// When the off hand is asked whether it takes a heavy one-hander, the creature shall immediately answer 2 for a pool
/// member whose ability 3036 is no talent. [`CCCreature::CanEquipItemInSlot` 0x006AF630 at 0x006AF72C; `HasAbility`
/// 0x00719990, 0x007199D0]
#[test]
fn only_a_talent_3036_lets_a_pool_member_hold_a_heavy_one_hander() {
    for kind in NOT_TALENTS {
        let mut g = can_equip_game(kind);
        let c = pool_member(&mut g);
        g.w.get_mut(c)
            .unwrap()
            .abilities
            .give_by_table(&g.data, HEAVY_OFF_HAND_ABILITY);
        let item = g.loose("heavy");
        assert_eq!(
            reason(&mut g, c, item, OFF_HAND),
            EQUIP_UNUSABLE,
            "AbilityType {kind:?}"
        );
    }
}

/// An item of a template, and the slot an equip asks for, in the off hand of a creature outside the pool.
struct Equip {
    case: &'static str,
    resref: &'static str,
    damaged: bool,
    equipped: bool,
}

const fn equip(case: &'static str, resref: &'static str, damaged: bool, equipped: bool) -> Equip {
    Equip {
        case,
        resref,
        damaged,
        equipped,
    }
}

const EQUIPPED: bool = true;
const REFUSES: bool = false;

const EQUIPS: [Equip; 3] = [
    equip("answer 2", "light", DAMAGED, REFUSES),
    equip("answer 0", "two_hander", WHOLE, REFUSES),
    equip("answer 1", "light", WHOLE, EQUIPPED),
];

/// When an item is equipped into a slot, the equipment shall immediately refuse it unless the slot's answer is 1, leaving
/// the slot as it was. [`Equipment::CanAdd` 0x007970D0 over `CanEquipItemInSlot` 0x006AF630 at 0x006AF75E]
#[test]
fn an_equip_goes_through_only_on_the_answer_1() {
    for Equip {
        case,
        resref,
        damaged,
        equipped,
    } in EQUIPS
    {
        let mut g = can_equip_game(None);
        let c = g.stranger();
        let item = g.loose(resref);
        g.data(item).damaged = damaged;
        assert_eq!(g.equip_item(c, item, OFF_HAND, -1), equipped, "{case}");
        assert_eq!(g.slot(c, OFF_HAND), equipped.then_some(item), "{case}");
    }
}

/// When an item the creature cannot use is equipped into an occupied slot, the equipment shall immediately refuse it and
/// keep the occupant. [`Equipment::CanAdd` 0x007970D0 over `CanEquipItemInSlot` 0x006AF630 at 0x006AF6DA]
#[test]
fn an_unusable_item_leaves_the_slots_occupant() {
    let mut g = can_equip_game(None);
    let c = g.stranger();
    let held = g.loose("light");
    let broken = g.loose("light");
    g.data(broken).damaged = true;
    assert!(g.equip_item(c, held, MAIN, -1));
    assert!(!g.equip_item(c, broken, MAIN, -1));
    assert_eq!(g.slot(c, MAIN), Some(held));
}

/// When an item is equipped under the flag 0x100, the equipment shall immediately not ask whether the slot takes it.
/// [`Equipment::CanAdd` 0x007970D0; `CanAddChecked` 0x007611A0 under `g_inventoryFlags` 0x100]
#[test]
fn an_equip_under_the_bypass_flag_does_not_ask_the_slot() {
    let mut g = can_equip_game(Some(TALENT));
    let c = pool_member(&mut g);
    let heavy = g.loose("heavy");
    assert!(
        !g.equip_item(c, heavy, OFF_HAND, -1),
        "refused: the pool member lacks the ability"
    );
    assert!(g.with(
        |f| crate::game::items::inventory::with_flags(&mut f.game, NO_WRAPPER_CHECK, |f| {
            crate::game::items::equipment::equip(f, c, heavy, OFF_HAND, -1)
        })
    ));
}

/// A template, and whether its item is two-handed.
struct Hands {
    case: &'static str,
    resref: &'static str,
    two_handed: bool,
}

const fn hands(case: &'static str, resref: &'static str, two_handed: bool) -> Hands {
    Hands {
        case,
        resref,
        two_handed,
    }
}

/// A shield whose slots word is 1 (and whose Type is 3), a staff of slots 3 and Type 5, a base item of slots 8192.
const ONE_WORD_BASE: i32 = 220;
const STAFF_BASE: i32 = 221;
const HIGH_WORD_BASE: i32 = 222;
/// bitm_base's EquippableSlots of the staff and the high word, and the Type of each.
const STAFF_SLOTS: i32 = 3;
const HIGH_WORD_SLOTS: i32 = 8192;

const HANDS: [Hands; 6] = [
    hands("a greatsword", "greatsword", true),
    hands("a shortbow", "bow", true),
    hands("slots word 1, no Type test", "one_word", true),
    hands("a longsword", "sword", false),
    hands("a staff of slots 3", "staff", false),
    hands("slots word 8192", "high_word", false),
];

/// When an item is asked whether it is two-handed, the item shall immediately answer true exactly when its
/// EquippableSlots is 1, whatever its Type. [`CItem::IsTwoHanded` 0x00A664C0]
#[test]
fn an_item_is_two_handed_when_its_slots_word_is_exactly_1() {
    for Hands {
        case,
        resref,
        two_handed,
    } in HANDS
    {
        let mut g = can_equip_game(None);
        for (resref, base, slots, kind) in [
            ("one_word", ONE_WORD_BASE, 1, 3),
            ("staff", STAFF_BASE, STAFF_SLOTS, 5),
            ("high_word", HIGH_WORD_BASE, HIGH_WORD_SLOTS, 2),
        ] {
            add_template(&mut g, resref, base);
            base_int(&mut g, "EquippableSlots", base, slots);
            base_int(&mut g, "Type", base, kind);
        }
        let item = g.loose(resref);
        assert_eq!(
            g.with(|f| crate::game::items::equipment::two_handed(f.game.world, f.game.tables(), item)),
            two_handed,
            "{case}"
        );
    }
}

/// A main-hand item, an off-hand item put after it, and whether the main hand keeps its item.
struct PutOut {
    case: &'static str,
    main: &'static str,
    off: &'static str,
    keeps: bool,
}

const fn put_out(case: &'static str, main: &'static str, off: &'static str, keeps: bool) -> PutOut {
    PutOut { case, main, off, keeps }
}

const KEEPS: bool = true;
const PUT_OUT: bool = false;

const PUT_OUTS: [PutOut; 2] = [
    put_out("a two-hander", "greatsword", "sword", PUT_OUT),
    put_out("a one-hander", "sword", "shield", KEEPS),
];

/// When an item is put in the off hand, the creature shall immediately unequip a two-handed main hand item into its
/// backpack and keep a one-handed one. [`CCCreature::OnItemEquipped` 0x006C16E0 at 0x006C175C..0x006C17A1, 0x006C1798]
#[test]
fn an_off_hand_item_puts_out_a_two_handed_main_hand_only() {
    for PutOut { case, main, off, keeps } in PUT_OUTS {
        let mut g = can_equip_game(None);
        let c = g.stranger();
        let (main_item, off_item) = (g.loose(main), g.loose(off));
        assert!(g.equip_item(c, main_item, MAIN, -1));
        assert!(g.equip_item(c, off_item, OFF_HAND, -1));
        assert_eq!(g.slot(c, MAIN), keeps.then_some(main_item), "{case}");
        assert_eq!(g.slot(c, OFF_HAND), Some(off_item), "{case}");
        assert_eq!(g.w.backpack(c).contains(&main_item), !keeps, "{case}");
    }
}
