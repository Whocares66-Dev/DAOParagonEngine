//! Where an equip puts the item and when it refuses: the slot and set asked for, the slot an item chooses, the slots a
//! stowed set has, the item a slot holds put out into the backpack, and the script commands that equip and unequip.

use super::{
    ACTIVE, AMMO, ANOTHER_PAIR, BOOTS, Bench, CHEST, CHOOSE, DID_NOT, DOES_NOT_RUN, LAST_SLOT_BASE, LIST_LOCATION_SLOT,
    MAIN, NO_COLUMN_BASE, OFF_HAND, PAST_SLOT_BASE, RUNS, SET_0, SET_1, THE_WORN_PAIR, THREE_SLOTS, TRAINING_EQUIP,
    TRAINING_UNEQUIP, TWO_SLOTS, WENT,
};
use crate::game::items::{BITM_BASE, NO_CAN_ADD, NO_MERGE};
use crate::scripting::commands::names::{EQUIP_ITEM, UNEQUIP_ITEM};
use crate::scripting::value::OBJECT_INVALID;
use crate::scripting::value::Value::{Int as I, Object as O};
use crate::world::state::object::ObjectType;

/// Where an item asked into a slot ends: a live slot of the active set, or the storage of a set that is not active.
enum Ends {
    Live,
    Stowed(i32),
}

/// A case of [`an_equip_puts_the_item_in_the_slot_and_set_asked`]: the active set, the slot and set asked for, the end.
struct Asked {
    case: &'static str,
    active: i32,
    slot: i32,
    set: i32,
    ends: Ends,
}

impl Asked {
    const fn new(case: &'static str, active: i32, slot: i32, set: i32, ends: Ends) -> Self {
        Self {
            case,
            active,
            slot,
            set,
            ends,
        }
    }
}

/// When EquipItem names a slot and a weapon set, the equipment shall immediately hold the item in that slot of that set,
/// the active set's live slots for -1 or a number not below the count. [`Equipment::AddAt` 0x00797AA0,
/// `CCCreature::Equip` 0x006BC7F0]
#[test]
fn an_equip_puts_the_item_in_the_slot_and_set_asked() {
    let cases = [
        Asked::new("-1 is the active set", SET_0, OFF_HAND, ACTIVE, Ends::Live),
        Asked::new("another set is stored", SET_0, MAIN, SET_1, Ends::Stowed(SET_1)),
        Asked::new("a set past the count", SET_0, MAIN, 7, Ends::Live),
        Asked::new("the active set's own number", SET_1, MAIN, SET_1, Ends::Live),
        Asked::new("the other set, set 1 active", SET_1, MAIN, SET_0, Ends::Stowed(SET_0)),
        Asked::new("a stored set's off hand", SET_0, OFF_HAND, SET_1, Ends::Stowed(SET_1)),
    ];
    for r in cases {
        let mut b = Bench::new();
        let c = b.stranger();
        b.switch_to(c, r.active);
        let sword = b.loose("sword");
        b.heard();
        assert!(b.equip(c, sword, r.slot, r.set), "{}", r.case);
        let o = b.w.holdings(c).unwrap();
        match r.ends {
            Ends::Live => {
                assert_eq!(
                    (o.equipped.get(&r.slot), o.weapon_sets.len()),
                    (Some(&sword), 0),
                    "{}",
                    r.case
                );
                assert_eq!(b.told(), [(super::EQUIP, r.slot, sword)], "{}: EQUIP", r.case);
            }
            Ends::Stowed(stored) => {
                assert_eq!(
                    (o.weapon_sets.get(&(stored, r.slot)), o.equipped.len()),
                    (Some(&sword), 0),
                    "{}",
                    r.case
                );
                assert!(b.told().is_empty(), "{}: no EQUIP", r.case);
            }
        }
    }
}

/// When an item is equipped into a set that is not active, the equipment shall immediately store it there and give the wearer
/// no numbers from it. [`Equipment::OnItemAdded` 0x00797D10 acts for the active set alone]
#[test]
fn an_item_stored_in_a_stowed_set_gives_its_wearer_nothing() {
    let mut b = Bench::new();
    let c = b.stranger();
    let sword = b.loose("sword");
    let (base, material) = {
        let i = b.data(sword);
        (i.base_item, i.material)
    };
    let stats = crate::game::items::stats_of(&b.data, base, material);
    let modifiers = |b: &Bench| -> Vec<f32> {
        stats
            .iter()
            .map(|&(p, _)| b.w.property(c, p, crate::world::properties::MODIFIER))
            .collect()
    };
    let before = modifiers(&b);
    assert!(b.equip(c, sword, MAIN, SET_1));
    assert_eq!(modifiers(&b), before, "no stat put on");
    assert_eq!(b.w.holdings(c).unwrap().equipped.len(), 0);
    b.heard();
    b.with(|f| crate::game::items::inventory::take_item(&mut f.game, sword));
    assert!(b.told().is_empty(), "no UNEQUIP either");
}

/// A case of [`an_armour_asked_into_a_stowed_set_ends_in_no_slot`]: whether the same boots are worn already.
struct Armour {
    case: &'static str,
    same_pair: bool,
}

impl Armour {
    const fn new(case: &'static str, same_pair: bool) -> Self {
        Self { case, same_pair }
    }
}

/// When armour is equipped into a set that is not active, the equipment shall immediately leave it in no slot, as a stowed set
/// has the slots 0 to 2 alone, and put out nothing the live slot holds. [`Equipment::AddAt` 0x00797AA0, `EquipmentSet`
/// 0x0080D390]
#[test]
fn an_armour_asked_into_a_stowed_set_ends_in_no_slot() {
    for r in [
        Armour::new("another pair is worn", ANOTHER_PAIR),
        Armour::new("the worn pair itself", THE_WORN_PAIR),
    ] {
        let mut b = Bench::new();
        let c = b.stranger();
        let worn = b.loose("boots");
        assert!(b.equip(c, worn, BOOTS, ACTIVE));
        let asked = if r.same_pair { worn } else { b.loose("boots") };
        b.heard();
        assert!(b.equip(c, asked, BOOTS, SET_1), "{}", r.case);
        let o = b.w.holdings(c).unwrap();
        assert!(
            o.weapon_sets.is_empty(),
            "{}: no slot of a stowed set takes boots",
            r.case
        );
        assert!(!b.in_pack(c, asked), "{}: not in the backpack", r.case);
        if r.same_pair {
            assert!(o.equipped.is_empty(), "{}: the pair leaves its live slot", r.case);
            assert_eq!(b.told(), [(super::UNEQUIP, BOOTS, worn)], "{}", r.case);
        } else {
            assert_eq!(o.equipped.get(&BOOTS), Some(&worn), "{}: nothing put out", r.case);
            assert!(b.told().is_empty(), "{}", r.case);
        }
    }
}

/// What a slot holds before a search for a slot, and how the item that searches differs. Every occupant but
/// `RemovableMain` is irremovable; `Damaged` is the searching item itself, which the creature cannot use.
enum Held {
    Nothing,
    RemovableMain,
    OffHand,
    TwoHanderMain,
    OneHanderMain,
    StowedMain,
    Damaged,
}

/// A case of [`an_item_choosing_its_slot_takes_the_first_it_fits_that_it_may_have`]: what is held, the base item that chooses
/// ([`THREE_SLOTS`] or [`TWO_SLOTS`]) and where it goes (the slot, in the active set), None for no slot.
struct Choice {
    case: &'static str,
    held: Held,
    base: i32,
    expect: Option<i32>,
}

impl Choice {
    const fn new(case: &'static str, held: Held, base: i32, expect: Option<i32>) -> Self {
        Self {
            case,
            held,
            base,
            expect,
        }
    }
}

/// When an item is to choose its slot, the equipment shall immediately answer the first slot from 0 up that is empty or
/// removably held and takes the item, passing irremovable items. [`Equipment::FindLocationFor` 0x00797EC0,
/// `CanEquipItemInSlot` 0x006AF630]
#[test]
fn an_item_choosing_its_slot_takes_the_first_it_fits_that_it_may_have() {
    use Held::{Damaged, Nothing, OffHand, OneHanderMain, RemovableMain, StowedMain, TwoHanderMain};
    let cases = [
        Choice::new("both hands free", Nothing, THREE_SLOTS, Some(MAIN)),
        Choice::new("a removable occupant", RemovableMain, THREE_SLOTS, Some(MAIN)),
        Choice::new("an irremovable occupant", OffHand, TWO_SLOTS, Some(AMMO)),
        Choice::new("two-hander shuts off hand", TwoHanderMain, THREE_SLOTS, Some(AMMO)),
        Choice::new("a one-hander skips main", OneHanderMain, THREE_SLOTS, Some(OFF_HAND)),
        Choice::new("a stowed item blocks nothing", StowedMain, THREE_SLOTS, Some(MAIN)),
        Choice::new("an unusable item finds none", Damaged, THREE_SLOTS, None),
    ];
    for r in cases {
        let mut b = Bench::new();
        for (base, mask) in [(THREE_SLOTS, 7), (TWO_SLOTS, 6)] {
            b.data.ints.insert((BITM_BASE, "equippableslots".into(), base), mask);
        }
        let c = b.stranger();
        match r.held {
            Nothing | Damaged => {}
            RemovableMain => {
                let old = b.loose("sword");
                assert!(b.equip(c, old, MAIN, ACTIVE));
            }
            OffHand => {
                let shield = b.loose("shield");
                assert!(b.equip(c, shield, OFF_HAND, ACTIVE));
                b.data(shield).irremovable = true;
            }
            TwoHanderMain => {
                let great = b.loose("greatsword");
                b.data(great).owner = c;
                b.data(great).irremovable = true;
                b.w.holdings_mut(c).unwrap().equipped.insert(MAIN, great);
            }
            OneHanderMain => {
                let sword = b.loose("sword");
                assert!(b.equip(c, sword, MAIN, ACTIVE));
                b.data(sword).irremovable = true;
            }
            StowedMain => {
                let stowed = b.loose("sword");
                b.data(stowed).irremovable = true;
                b.w.holdings_mut(c).unwrap().weapon_sets.insert((SET_1, MAIN), stowed);
            }
        }
        let item = b.item_of(r.base);
        if matches!(r.held, Damaged) {
            b.data(item).damaged = true;
        }
        let found = b.with(|f| crate::game::items::equipment::find_location_for(&mut f.game, c, item));
        assert_eq!(found, r.expect.map(|slot| (slot, SET_0)), "{}", r.case);
    }
}

/// When EquipItem lets the item choose (slot 255), the equipment shall immediately put it in the slot the search answers, the
/// item that slot held going into the backpack. [`ItemLocation::MoveItemFindingPlace` 0x00762C40, `Equipment::FindLocationFor`
/// 0x00797EC0]
#[test]
fn an_equip_that_lets_the_item_choose_puts_it_in_the_slot_found() {
    let mut b = Bench::new();
    let c = b.stranger();
    let [first, second] = [b.loose("sword"), b.loose("sword")];
    assert!(b.equip(c, first, CHOOSE, ACTIVE));
    assert_eq!(b.slot(c, MAIN), Some(first));
    assert!(b.equip(c, second, CHOOSE, ACTIVE));
    assert_eq!((b.slot(c, MAIN), b.in_pack(c, first)), (Some(second), true));
    b.data(second).irremovable = true;
    assert!(b.equip(c, first, CHOOSE, ACTIVE));
    assert_eq!((b.slot(c, OFF_HAND), b.slot(c, MAIN)), (Some(first), Some(second)));
}

/// When the item chooses its slot while another set is asked for, the equipment shall immediately place it in the active set.
/// [`Equipment::FindLocationFor` 0x00797EC0 answers the active set, 0x00797F2B]
#[test]
fn an_item_choosing_its_slot_goes_to_the_active_set_whatever_set_is_asked() {
    let mut b = Bench::new();
    let c = b.stranger();
    let sword = b.loose("sword");
    assert!(b.equip(c, sword, CHOOSE, SET_1));
    assert_eq!(b.slot(c, MAIN), Some(sword));
    assert!(b.w.holdings(c).unwrap().weapon_sets.is_empty());
}

/// When an item chooses its slot, the equipment shall immediately find the last of its twenty slots (19) and none past it.
/// [`Equipment::Equipment` 0x00798C60 adds the slots 0 to 19]
#[test]
fn an_equipment_has_the_slots_0_to_19_and_no_more() {
    let slots = crate::game::items::equipment::EQUIPMENT_SLOTS;
    let mut b = Bench::new();
    b.data
        .ints
        .insert((BITM_BASE, "equippableslots".into(), LAST_SLOT_BASE), 1 << (slots - 1));
    b.data
        .ints
        .insert((BITM_BASE, "equippableslots".into(), PAST_SLOT_BASE), 1 << slots);
    let c = b.stranger();
    let [last, past] = [b.item_of(LAST_SLOT_BASE), b.item_of(PAST_SLOT_BASE)];
    assert_eq!(
        b.with(|f| crate::game::items::equipment::find_location_for(&mut f.game, c, last)),
        Some((slots - 1, SET_0))
    );
    assert_eq!(
        b.with(|f| crate::game::items::equipment::find_location_for(&mut f.game, c, past)),
        None
    );
}

/// When a creature is made, its equipment shall hold nothing in any slot of either weapon set, and set 0 shall be the active
/// one. [`Equipment::Equipment` 0x00798C60]
#[test]
fn a_new_creatures_equipment_is_empty_with_set_0_active() {
    let mut b = Bench::new();
    let c = b.stranger();
    let o = b.w.holdings(c).unwrap();
    assert!(o.equipped.is_empty() && o.weapon_sets.is_empty());
    let sword = b.loose("sword");
    assert!(b.equip(c, sword, MAIN, ACTIVE));
    assert_eq!(
        (b.slot(c, MAIN), b.stowed(c, SET_1, MAIN)),
        (Some(sword), None),
        "-1 is set 0 of a new creature"
    );
}

/// A case of [`a_slot_that_refuses_leaves_the_item_where_it_was`].
enum Refusal {
    SlotNotInMask,
    IrremovableOccupant,
    IrremovableOffHandAgainstTwoHander,
    DamagedItem,
    NoEquippableSlotsColumn,
}

/// If the slot refuses the item, then the equipment shall immediately answer not equipped and leave the item where it was and
/// what the slot held in it. [`Equipment::CanAdd` 0x007970D0, `CanEquipItemInSlot` 0x006AF630]
#[test]
fn a_slot_that_refuses_leaves_the_item_where_it_was() {
    use Refusal::{
        DamagedItem, IrremovableOccupant, IrremovableOffHandAgainstTwoHander, NoEquippableSlotsColumn, SlotNotInMask,
    };
    let cases = [
        ("a slot the item's mask lacks", SlotNotInMask),
        ("an irremovable occupant", IrremovableOccupant),
        (
            "an irremovable off hand against a two-hander",
            IrremovableOffHandAgainstTwoHander,
        ),
        ("a damaged item", DamagedItem),
        ("a base item with no EquippableSlots", NoEquippableSlotsColumn),
    ];
    for (name, refusal) in cases {
        let mut b = Bench::new();
        let c = b.stranger();
        let (item, slot, occupant) = match refusal {
            SlotNotInMask => (b.loose("sword"), CHEST, None),
            IrremovableOccupant => {
                let held = b.loose("sword");
                assert!(b.equip(c, held, MAIN, ACTIVE));
                b.data(held).irremovable = true;
                (b.loose("sword"), MAIN, Some((MAIN, held)))
            }
            IrremovableOffHandAgainstTwoHander => {
                let shield = b.loose("shield");
                assert!(b.equip(c, shield, OFF_HAND, ACTIVE));
                b.data(shield).irremovable = true;
                (b.loose("greatsword"), MAIN, Some((OFF_HAND, shield)))
            }
            DamagedItem => {
                let boots = b.loose("boots");
                b.data(boots).damaged = true;
                (boots, BOOTS, None)
            }
            NoEquippableSlotsColumn => (b.item_of(NO_COLUMN_BASE), MAIN, None),
        };
        assert!(!b.equip(c, item, slot, ACTIVE), "{name}");
        assert_eq!(
            b.data(item).owner,
            OBJECT_INVALID,
            "{name}: the item stays where it was"
        );
        let o = b.w.holdings(c).unwrap();
        assert!(o.equipped.values().all(|&i| i != item), "{name}");
        if let Some((held_slot, held)) = occupant {
            assert_eq!(o.equipped.get(&held_slot), Some(&held), "{name}: the occupant stays");
        }
    }
}

/// If the slot refuses the item, then the creature shall immediately leave the set's real ammunition on, make no melee clear
/// and send no tutorial event. [`CCCreature::Equip` 0x006BC7F0, the move not done, 0x006BCA49]
#[test]
fn a_refused_equip_runs_nothing_after_the_move() {
    let mut b = Bench::new();
    let hero = b.w.hero();
    let arrows = b.loose("arrows");
    assert!(b.equip(hero, arrows, AMMO, ACTIVE));
    b.training(TRAINING_EQUIP, None);
    let sword = b.loose("sword");
    assert!(
        !b.equip(hero, sword, CHEST, ACTIVE),
        "a sword's EquippableSlots hold no slot 4"
    );
    assert_eq!(b.slot(hero, AMMO), Some(arrows), "no melee clear");
    assert_eq!(b.tutorial_heard(), None, "no tutorial event");
}

/// When an equip puts out the item a slot held, the equipment shall immediately move it into the creature's backpack even
/// when the backpack is full. [`CCCreature::Equip` 0x006BC7F0, the move under the flags 0x10 at 0x006BCA68, `ItemMove::MoveItemsTo`
/// 0x00762FB0]
#[test]
fn the_item_an_equip_puts_out_goes_into_a_full_backpack() {
    let mut b = Bench::new();
    let c = b.stranger();
    let old = b.loose("sword");
    assert!(b.equip(c, old, MAIN, ACTIVE));
    b.fill_pack(c);
    let new = b.loose("sword");
    assert!(b.equip(c, new, MAIN, ACTIVE));
    assert_eq!(b.slot(c, MAIN), Some(new));
    assert!(b.in_pack(c, old));
    assert_eq!(b.data(old).owner, c);
}

/// When an equip puts the item a slot held into the party's backpack, the item shall be left without the newly-acquired mark and
/// the global inventory flags as they were. [`CCCreature::Equip` flags 0x52 at 0x006BC83B, put back at 0x006BCBF4]
#[test]
fn the_item_an_equip_puts_out_is_not_marked_new_and_the_flags_come_back() {
    let mut b = Bench::new();
    let hero = b.w.hero();
    let old = b.loose("sword");
    assert!(b.equip(hero, old, MAIN, ACTIVE));
    b.w.inventory_flags = NO_MERGE;
    let new = b.loose("sword");
    assert!(b.equip(hero, new, MAIN, ACTIVE));
    assert!(b.in_pack(hero, old));
    assert!(!b.data(old).newly_acquired);
    assert_eq!(b.w.inventory_flags, NO_MERGE);
}

/// What a script hands EquipItem or UnequipItem as an argument.
enum Arg {
    Wearer,
    Chest,
    Boots,
    OtherCreature,
}

/// A case of [`equip_item_answers_whether_the_item_went_to_its_slot`]: the creature argument, the item argument, the slot, the
/// answer.
struct Command {
    case: &'static str,
    creature: Arg,
    item: Arg,
    slot: i32,
    answer: i32,
}

impl Command {
    const fn new(case: &'static str, creature: Arg, item: Arg, slot: i32, answer: i32) -> Self {
        Self {
            case,
            creature,
            item,
            slot,
            answer,
        }
    }
}

/// When a script calls EquipItem, the item script commands shall immediately answer 1 if the item went to the slot asked, else 0,
/// the item left in the backpack. [`ScriptCommand::EquipItem` 0x0065CDA0 pushes `CCCreature::Equip`'s answer, 0x0065CE61]
#[test]
fn equip_item_answers_whether_the_item_went_to_its_slot() {
    use Arg::{Boots, Chest, OtherCreature, Wearer};
    let cases = [
        Command::new("the item's own slot", Wearer, Boots, BOOTS, WENT),
        Command::new("a slot it cannot take", Wearer, Boots, CHEST, DID_NOT),
        Command::new("the first is no creature", Chest, Boots, BOOTS, DID_NOT),
        Command::new("the second is no item", Wearer, OtherCreature, BOOTS, DID_NOT),
    ];
    for r in cases {
        let mut b = Bench::new();
        let c = b.stranger();
        let chest =
            b.w.add(ObjectType::Placeable, "chest", "chest", b.area, crate::math::Vec3::ZERO);
        let other = b.stranger();
        let boots = b.create("boots", c, 1);
        let pick = |a: &Arg| match a {
            Wearer => c,
            Chest => chest,
            Boots => boots,
            OtherCreature => other,
        };
        let got = b.call(
            c,
            EQUIP_ITEM,
            &[O(pick(&r.creature)), O(pick(&r.item)), I(r.slot), I(ACTIVE)],
        );
        assert_eq!(got, [I(r.answer)], "{}", r.case);
        if r.answer == WENT {
            assert_eq!(b.slot(c, BOOTS), Some(boots), "{}", r.case);
        } else {
            assert!(
                b.w.holdings(c).unwrap().equipped.is_empty() && b.in_pack(c, boots),
                "{}",
                r.case
            );
        }
    }
}

/// When a script calls UnequipItem, the item script commands shall immediately take the creature and the item from the stack and
/// push the answer, the cells under them left as they were. [`ScriptCommand::UnequipItem` 0x0065CDA0, 0x0065CDF2 skips the
/// slot's pop]
#[test]
fn unequip_item_takes_two_cells_and_pushes_the_answer() {
    let mut b = Bench::new();
    let c = b.stranger();
    let boots = b.create("boots", c, 1);
    assert!(b.equip(c, boots, BOOTS, ACTIVE));
    let left = b.call_over(Some(I(7)), c, UNEQUIP_ITEM, &[O(c), O(boots)]);
    assert_eq!(left, [I(7), I(1)]);
}

/// When a script calls UnequipItem with a first object that is no creature or a second that is no item, the item script commands
/// shall immediately answer 0 and move nothing. [`ScriptCommand::UnequipItem` 0x0065CDA0, the creature test at 0x0065CE31 and the
/// item test at 0x0065CE45]
#[test]
fn unequip_item_answers_0_for_an_object_that_is_no_creature_or_no_item() {
    let mut b = Bench::new();
    let c = b.stranger();
    let chest =
        b.w.add(ObjectType::Placeable, "chest", "chest", b.area, crate::math::Vec3::ZERO);
    let other = b.stranger();
    let boots = b.create("boots", c, 1);
    assert!(b.equip(c, boots, BOOTS, ACTIVE));
    assert_eq!(
        b.call(c, UNEQUIP_ITEM, &[O(chest), O(boots)]),
        [I(0)],
        "the first object is no creature"
    );
    assert_eq!(
        b.call(c, UNEQUIP_ITEM, &[O(c), O(other)]),
        [I(0)],
        "the second object is no item"
    );
    assert_eq!(b.slot(c, BOOTS), Some(boots));
    assert!(b.w.holdings(chest).unwrap().inventory.is_empty());
}

/// Where UnequipItem finds the item.
enum Place {
    Worn,
    InChest,
    InBackpack,
    Loose,
}

/// When a script calls UnequipItem, the creature shall immediately hold the item in its backpack wherever the item was, the
/// answer 1. [`CCCreature::Unequip` 0x006B7690 asks nothing of where the item is, 0x006B776B; `ItemLocation::MoveItemFindingPlace`
/// 0x00762C40]
#[test]
fn unequip_item_moves_the_item_wherever_it_is_into_the_backpack() {
    for (name, place) in [
        ("a worn item", Place::Worn),
        ("an item in a chest", Place::InChest),
        ("an item already in the backpack", Place::InBackpack),
        ("a loose item", Place::Loose),
    ] {
        let mut b = Bench::new();
        let c = b.stranger();
        let chest =
            b.w.add(ObjectType::Placeable, "chest", "chest", b.area, crate::math::Vec3::ZERO);
        let item = match place {
            Place::Worn => {
                let sword = b.loose("sword");
                assert!(b.equip(c, sword, MAIN, ACTIVE));
                sword
            }
            Place::InChest => b.create("sword", chest, 1),
            Place::InBackpack => b.create("sword", c, 1),
            Place::Loose => b.loose("shield"),
        };
        assert_eq!(b.call(c, UNEQUIP_ITEM, &[O(c), O(item)]), [I(1)], "{name}");
        assert!(b.in_pack(c, item), "{name}");
        assert!(
            b.slot(c, MAIN).is_none() && !b.w.holdings(chest).unwrap().inventory.contains(&item),
            "{name}"
        );
    }
}

/// If the backpack refuses the item, then the creature shall immediately keep the item worn and UnequipItem shall answer 0,
/// with no ammunition made and no tutorial event. [`CCCreature::Unequip` 0x006B7690, the move not done, 0x006B7797]
#[test]
fn a_backpack_that_refuses_leaves_the_unequip_undone() {
    let mut b = Bench::new();
    let hero = b.training(TRAINING_UNEQUIP, None);
    let bow = b.loose("bow");
    let arrows = b.loose("arrows");
    assert!(b.equip(hero, bow, MAIN, ACTIVE) && b.equip(hero, arrows, AMMO, ACTIVE));
    b.fill_pack(hero);
    assert_eq!(b.call(hero, UNEQUIP_ITEM, &[O(hero), O(arrows)]), [I(0)]);
    assert_eq!(
        b.slot(hero, AMMO),
        Some(arrows),
        "left where it was, nothing made in its place"
    );
    assert!(!b.is_made(arrows));
    assert_eq!(b.tutorial_heard(), None);
}

/// When Unequip puts an item into the party's backpack, the item shall be left without the newly-acquired mark and the global
/// inventory flags as they were. [`CCCreature::Unequip` flags 0x42 at 0x006B76DC, put back at 0x006B78A8]
#[test]
fn an_unequip_marks_nothing_new_and_puts_the_flags_back() {
    let mut b = Bench::new();
    let hero = b.w.hero();
    b.w.inventory_flags = NO_CAN_ADD;
    let sword = b.loose("sword");
    assert!(b.unequip(hero, sword));
    assert!(b.in_pack(hero, sword));
    assert!(!b.data(sword).newly_acquired);
    assert_eq!(b.w.inventory_flags, NO_CAN_ADD);
}

/// Whose equip or unequip, and which of the two: the actor is the hero (a member of the active party) or a creature outside
/// the party.
enum Move {
    EquipMain,
    OutsiderEquipMain,
    UnequipWorn,
    OutsiderUnequipWorn,
    UnequipFromChest,
    TwoHanderOverShield,
}

impl Move {
    fn by_hero(&self) -> bool {
        !matches!(self, Move::OutsiderEquipMain | Move::OutsiderUnequipWorn)
    }

    fn event(&self) -> i32 {
        match self {
            Move::EquipMain | Move::OutsiderEquipMain => TRAINING_EQUIP,
            _ => TRAINING_UNEQUIP,
        }
    }
}

/// A case of [`the_tutorial_hears_an_equip_and_an_unequip_with_their_slot`]: the slot the tutorial's step waits for (None:
/// any), the move, whether the tutorial's script runs for it.
struct Training {
    case: &'static str,
    waits: Option<u64>,
    mover: Move,
    heard: bool,
}

impl Training {
    const fn new(case: &'static str, waits: Option<u64>, mover: Move, heard: bool) -> Self {
        Self {
            case,
            waits,
            mover,
            heard,
        }
    }
}

/// When a member of the active party equips or unequips an item, the creature shall immediately send the tutorial the event 1071
/// or 1070 with the item's slot. [`CCCreature::Equip` 0x006BCBA4 sends 1071, `Unequip` 0x006B788D sends 1070,
/// `TutorialControl::SendEvent` 0x00693290 compares the slot] Lodged here, the tutorial's at its rollout: its script runs only
/// where the step waits for that event and slot.
#[test]
fn the_tutorial_hears_an_equip_and_an_unequip_with_their_slot() {
    use Move::{EquipMain, OutsiderEquipMain, OutsiderUnequipWorn, TwoHanderOverShield, UnequipFromChest, UnequipWorn};
    const LISTED: Option<u64> = Some(LIST_LOCATION_SLOT);
    let cases = [
        Training::new("an equip into the slot waited for", Some(0), EquipMain, RUNS),
        Training::new("an equip into another slot", Some(1), EquipMain, DOES_NOT_RUN),
        Training::new("an equip outside the party", None, OutsiderEquipMain, DOES_NOT_RUN),
        Training::new("an unequip of the slot waited for", Some(0), UnequipWorn, RUNS),
        Training::new("an unequip outside the party", None, OutsiderUnequipWorn, DOES_NOT_RUN),
        Training::new("a chest item is slot 255", LISTED, UnequipFromChest, RUNS),
        Training::new("a chest item, not main hand", Some(0), UnequipFromChest, DOES_NOT_RUN),
        Training::new("a two-hander's off hand", Some(1), TwoHanderOverShield, RUNS),
    ];
    for r in cases {
        let kind = r.mover.event();
        let mut b = Bench::new();
        let c = if r.mover.by_hero() { b.w.hero() } else { b.stranger() };
        let sword = b.loose("sword");
        let chest =
            b.w.add(ObjectType::Placeable, "chest", "chest", b.area, crate::math::Vec3::ZERO);
        match r.mover {
            EquipMain | OutsiderEquipMain => {
                b.training(kind, r.waits);
                assert!(b.equip(c, sword, MAIN, ACTIVE), "{}", r.case);
            }
            UnequipWorn | OutsiderUnequipWorn => {
                assert!(b.equip(c, sword, MAIN, ACTIVE), "{}", r.case);
                b.training(kind, r.waits);
                assert!(b.unequip(c, sword), "{}", r.case);
            }
            UnequipFromChest => {
                let held = b.create("sword", chest, 1);
                b.training(kind, r.waits);
                assert!(b.unequip(c, held), "{}", r.case);
            }
            TwoHanderOverShield => {
                let shield = b.loose("shield");
                assert!(b.equip(c, shield, OFF_HAND, ACTIVE));
                b.training(kind, r.waits);
                let great = b.loose("greatsword");
                assert!(b.equip(c, great, MAIN, ACTIVE), "{}", r.case);
            }
        }
        assert_eq!(b.tutorial_heard().is_some(), r.heard, "{}", r.case);
    }
}

/// A move whose step of the quickbar is counted.
enum Step {
    EquipDone,
    EquipRefused,
    UnequipDone,
    UnequipRefused,
}

/// When an equip or an unequip is done or refused, the creature shall immediately step its quickbar once. [`CCCreature::Equip`
/// 0x006BCBCD, `Unequip` 0x006B789F, `UpdateQuickbarUsable` 0x0071D4A0] Lodged here, the quickbar's at its rollout: the step is
/// `UpdateQuickbarUsable`.
#[test]
fn an_equip_or_unequip_steps_the_quickbar_done_or_not() {
    for (name, step) in [
        ("an equip done", Step::EquipDone),
        ("an equip refused", Step::EquipRefused),
        ("an unequip done", Step::UnequipDone),
        ("an unequip refused", Step::UnequipRefused),
    ] {
        let mut b = Bench::new();
        let hero = b.quickbar();
        let sword = b.loose("sword");
        if matches!(step, Step::UnequipDone | Step::UnequipRefused) {
            assert!(b.equip(hero, sword, MAIN, ACTIVE));
        }
        if matches!(step, Step::UnequipRefused) {
            b.fill_pack(hero);
        }
        let before = b.quickbar_cursor(hero);
        let done = match step {
            Step::EquipDone => b.equip(hero, sword, MAIN, ACTIVE),
            Step::EquipRefused => b.equip(hero, sword, CHEST, ACTIVE),
            Step::UnequipDone | Step::UnequipRefused => b.unequip(hero, sword),
        };
        assert_eq!(done, matches!(step, Step::EquipDone | Step::UnequipDone), "{name}");
        assert_eq!(b.quickbar_cursor(hero), before + 1, "{name}");
    }
}
