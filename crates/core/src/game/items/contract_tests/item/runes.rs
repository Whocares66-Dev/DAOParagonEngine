//! An item's material, its rune slots and the runes in them, and the cost counted from them: `SetItemMaterialType`
//! (0x00669F90, `CCItem::SetMaterialType` 0x00756540), the rune messages (0x00759B00, 0x00759C60) and `RecalculateCost` 0x00755430.

use super::*;
use crate::game::crafting::BASE_ITEM_RECIPE;
use crate::game::items::runes::RUNE_ENABLED;
use crate::scripting::commands::names::{
    ADD_ITEM_PROPERTY, ADD_ITEM_SUB_ITEM, GET_ITEM_MATERIAL_PROGRESSION, GET_ITEM_MATERIAL_TYPE, REMOVE_ITEM_SUB_ITEM,
    SET_ITEM_MATERIAL_TYPE, SET_ITEM_STACK_SIZE,
};
use crate::tables::{itemprps, materialrules};
use crate::world::properties::MODIFIER;

/// The material type the cost cases are made of, and the effect type of the passive rows of the robe's property (modify property).
const COSTED: i32 = 95;
const MODIFY_PROPERTY: i32 = 1012;
/// The rune slots a material gives where a rune's tables name two (the "slotted" type) and one (the tenfold's).
const TWO_SLOTS: usize = 2;
/// A material type whose materialrules row doubles armour, for an unworn item's change.
const DOUBLING: i32 = 71;
/// A property a case prices, one it does not, and what the first one's BaseCost is.
const PRICED: i32 = 4;
const UNPRICED: i32 = 9;
const PRICED_COST: i32 = 20;
/// What a rune is worth in the rune cases.
const RUNE_WORTH: i32 = 7;
const BIG_RUNE_WORTH: i32 = 50;
const SWORD_COST: i32 = 100;
/// The hand a case's rune is attached in.
const SECOND_SLOT: usize = 1;

/// A sword with two empty rune slots and a rune, both made but held by no one: the sword and the rune.
fn sword_with_two_slots(b: &mut Bench) -> (u32, u32) {
    let sword = b.item_of(LONGSWORD);
    let rune = b.item_of(RUNE_BASE);
    b.data(sword).runes = vec![OBJECT_INVALID; TWO_SLOTS];
    (sword, rune)
}

/// The materials and rune counts the runes' cases read: material 60 of materialrules row 5 (a multiplier of 3 and two rune slots), 61 of
/// row 0 (one slot) and the base item row 2 given no slots of its own.
fn rune_tables(b: &mut Bench) {
    b.data.ints.insert((BITM_BASE, "runecount".into(), LONGSWORD), 0);
    b.data.ints.insert((MATERIAL_TYPES, "material".into(), LEATHER), 5);
    b.data
        .ints
        .insert((materialrules::ID, "runecount".into(), 5), TWO_SLOTS as i32);
    b.data
        .floats
        .insert((materialrules::ID, "costmultiplier".into(), 5), 3.0);
    b.data.ints.insert((materialrules::ID, "runecount".into(), 0), 1);
}

/// Who holds an item whose material a script sets.
#[derive(Clone, Copy, Debug)]
enum Holder {
    No,
    Chest,
    Carrier,
}

/// When a script sets an item's material type, the item script commands shall immediately hold the material, whoever holds the item or no
/// one, pushing nothing. [`ForScript_SetItemMaterialType` 0x00756540 at 0x007565BE; `SetItemMaterialType` 0x00669F90 at 0x0066A043]
#[test]
fn a_material_set_by_a_script_is_held_whoever_holds_the_item() {
    for (holder, material) in [(Holder::No, 7), (Holder::Chest, 8), (Holder::Carrier, 9)] {
        let mut b = bench();
        let c = b.stranger();
        let item = b.item_of(LONGSWORD);
        let place = match holder {
            Holder::No => OBJECT_INVALID,
            Holder::Chest => placeable(&mut b, "chest"),
            Holder::Carrier => c,
        };
        if place != OBJECT_INVALID {
            b.data(item).owner = place;
            b.w.holdings_mut(place).unwrap().inventory.push(item);
        }
        assert!(b.call(c, SET_ITEM_MATERIAL_TYPE, &[O(item), I(material)]).is_empty());
        assert_eq!(
            b.call(c, GET_ITEM_MATERIAL_TYPE, &[O(item)]),
            [I(material)],
            "{holder:?}"
        );
    }
}

/// When a script reads an item's material type and progression, the item script commands shall immediately answer the attributes as they
/// stand: the template's, then whatever they are changed to. [`GetItemMaterialType` 0x00669F20 at 0x00669F64; `GetItemMaterialProgression`
/// 0x0066A060 at 0x0066A0A4]
#[test]
fn an_items_material_and_progression_are_answered_as_they_stand() {
    const PROGRESSION: i32 = 45;
    const CHANGED: i32 = 7;
    const SET_TO: i32 = 82;
    let mut b = bench();
    let c = b.stranger();
    let boots = b.create("scaling_boots", c, 1);
    assert_eq!(b.call(c, GET_ITEM_MATERIAL_TYPE, &[O(boots)]), [I(LEATHER)]);
    assert_eq!(b.call(c, GET_ITEM_MATERIAL_PROGRESSION, &[O(boots)]), [I(PROGRESSION)]);
    b.call(c, SET_ITEM_MATERIAL_TYPE, &[O(boots), I(SET_TO)]);
    b.data(boots).material_progress = CHANGED;
    assert_eq!(b.call(c, GET_ITEM_MATERIAL_TYPE, &[O(boots)]), [I(SET_TO)]);
    assert_eq!(b.call(c, GET_ITEM_MATERIAL_PROGRESSION, &[O(boots)]), [I(CHANGED)]);
}

/// When a script sets the material of boots carried and not worn, the item script commands shall immediately leave every creature's armour
/// as it was. [`ForScript_SetItemMaterialType` 0x00756540 at 0x00756587, 0x007565C0 (the wearer's test); `ApplyItemStats` 0x0071B3C0]
#[test]
fn a_material_set_on_an_unworn_item_changes_no_stats() {
    const ARMOUR_PROPERTY: i32 = 11;
    let mut b = bench();
    b.data.ints.insert((MATERIAL_TYPES, "material".into(), DOUBLING), 3);
    b.data.floats.insert((materialrules::ID, "armor".into(), 3), 2.0);
    let c = b.stranger();
    let boots = b.create("boots", c, 1);
    let armour = |b: &Bench| b.w.get(c).unwrap().properties.value(ARMOUR_PROPERTY, MODIFIER);
    let before = armour(&b);
    b.call(c, SET_ITEM_MATERIAL_TYPE, &[O(boots), I(DOUBLING)]);
    assert_eq!(b.data(boots).material, DOUBLING);
    assert!((armour(&b) - before).abs() < 1e-6);
}

/// When an item's material is set, the item shall immediately hold as many rune slots as the material gives, an unchanged count
/// keeping its runes and a rune past a smaller count destroyed. [`CCItem::SetMaterialType` 0x00756540 at 0x0075664E, 0x007566A1,
/// 0x007566B3; `GetRuneSlotCount` 0x00753D90]
#[test]
fn a_material_gives_the_item_its_rune_slots_and_destroys_the_runes_past_them() {
    let mut b = bench();
    rune_tables(&mut b);
    let sword = b.item_of(LONGSWORD);
    let rune = b.item_of(RUNE_BASE);
    b.w.script_state_mut(sword)
        .unwrap()
        .locals
        .ints
        .insert(RUNE_ENABLED.into(), 1);
    assert!(b.data(sword).runes.is_empty());
    b.with(|f| crate::game::items::inventory::set_material(&mut f.game, sword, LEATHER));
    assert_eq!(b.data(sword).runes, [OBJECT_INVALID; TWO_SLOTS]);
    b.data(sword).runes[0] = rune;
    b.with(|f| crate::game::items::inventory::set_material(&mut f.game, sword, LEATHER));
    assert_eq!(
        b.data(sword).runes,
        [rune, OBJECT_INVALID],
        "an unchanged count keeps its runes"
    );
    assert!(b.w.get(rune).is_some());
    b.with(|f| crate::game::items::inventory::set_material(&mut f.game, sword, 61));
    assert_eq!(b.data(sword).runes, [rune], "a material of one slot");
    b.data(sword).runes = vec![OBJECT_INVALID, rune];
    b.with(|f| crate::game::items::inventory::set_material(&mut f.game, sword, 61));
    assert_eq!(b.data(sword).runes, [OBJECT_INVALID]);
    assert!(b.w.get(rune).is_none(), "the rune past the slots is destroyed");
}

/// A case of SetItemMaterialType on boots whose rune slots are given: the slots made of the rune, and the material after.
struct Slotted {
    case: &'static str,
    slots: fn(u32) -> Vec<u32>,
    material: i32,
}

impl Slotted {
    const fn new(case: &'static str, slots: fn(u32) -> Vec<u32>, material: i32) -> Self {
        Self { case, slots, material }
    }
}

/// When a script sets the material of an item, the item script commands shall immediately set it unless a rune is attached in any
/// slot. [`SetItemMaterialType` 0x00669F90 at 0x0066A013 to 0x0066A03A, 0x0066A033 (the jump on a filled slot), 0x0066A043]
#[test]
fn a_material_is_not_set_on_an_item_with_a_rune_attached() {
    const NEW_MATERIAL: i32 = 82;
    let cases = [
        Slotted::new("a rune in the first slot", |r| vec![r, OBJECT_INVALID], LEATHER),
        Slotted::new("a rune in the second slot", |r| vec![OBJECT_INVALID, r], LEATHER),
        Slotted::new("every slot empty", |_| vec![OBJECT_INVALID; 3], NEW_MATERIAL),
        Slotted::new("no slots", |_| vec![], NEW_MATERIAL),
    ];
    for Slotted { case, slots, material } in cases {
        let mut b = bench();
        let c = b.stranger();
        let rune = b.item_of(RUNE_BASE);
        let boots = b.create("scaling_boots", c, 1);
        b.data(boots).runes = slots(rune);
        assert!(
            b.call(c, SET_ITEM_MATERIAL_TYPE, &[O(boots), I(NEW_MATERIAL)])
                .is_empty(),
            "{case}"
        );
        assert_eq!(b.data(boots).material, material, "{case}");
    }
}

/// Which id a rune message is given as the rune, and whether the item is a rune the party holds.
#[derive(Clone, Copy, Debug)]
enum Rune {
    /// The rune, in the party's backpack.
    Held,
    /// A creature's id.
    Creature,
    /// An id no object has.
    Absent,
}

/// How a refused attach finds the sword: its slots empty, one slot filled already, or no slot at all.
#[derive(Clone, Copy, Debug)]
enum Sword {
    Empty,
    Filled,
    NoSlots,
}

/// A case of AttachRuneToItem that is refused.
struct Refused {
    case: &'static str,
    sword: Sword,
    slot: usize,
    rune: Rune,
}

impl Refused {
    const fn new(case: &'static str, sword: Sword, slot: usize, rune: Rune) -> Self {
        Self {
            case,
            sword,
            slot,
            rune,
        }
    }
}

/// If a rune is attached to a slot past the end, a filled slot, an item with no slots or an id that is no item, then the item shall
/// immediately refuse and leave slots and rune as they were. [`HandleMessage_AttachRuneToItemMessage` 0x00759B00 at 0x00759B6E,
/// 0x00759B7C, 0x00759B84, 0x00759B9B, 0x00759BB0]
#[test]
fn a_rune_is_refused_a_slot_it_cannot_take_and_stays_where_it_was() {
    use Rune::{Absent, Creature, Held};
    use Sword::{Empty, Filled, NoSlots};
    let cases = [
        Refused::new("a slot at the end", Empty, 2, Held),
        Refused::new("a slot far past the end", Empty, 7, Held),
        Refused::new("a filled slot", Filled, 0, Held),
        Refused::new("an item with no slots", NoSlots, 0, Held),
        Refused::new("a creature as the rune", Empty, 0, Creature),
        Refused::new("an id no object has", Empty, 0, Absent),
    ];
    for Refused {
        case,
        sword: kind,
        slot,
        rune: asked,
    } in cases
    {
        let mut b = bench();
        let (hero, party) = (b.w.hero(), b.w.party());
        let (sword, rune) = sword_with_two_slots(&mut b);
        let other = b.item_of(RUNE_BASE);
        b.with(|f| crate::game::items::inventory::put_in(&mut f.game, hero, rune));
        match kind {
            Sword::Empty => {}
            Sword::Filled => b.data(sword).runes[0] = other,
            Sword::NoSlots => b.data(sword).runes.clear(),
        }
        let before = b.data(sword).runes.clone();
        let id = match asked {
            Rune::Held => rune,
            Rune::Creature => hero,
            Rune::Absent => ABSENT_ID,
        };
        assert!(
            !b.with(|f| crate::game::items::runes::attach_rune(&mut f.game, sword, id, slot)),
            "{case}"
        );
        assert_eq!(b.data(sword).runes, before, "{case}");
        assert!(b.w.backpack(party).contains(&rune), "{case}");
    }
}

/// A case of a rune attached: where the rune is and the slot it goes in, and the slots after.
struct Attached {
    case: &'static str,
    in_backpack: bool,
    slot: usize,
    slots: fn(u32) -> [u32; 2],
}

impl Attached {
    const fn new(case: &'static str, in_backpack: bool, slot: usize, slots: fn(u32) -> [u32; 2]) -> Self {
        Self {
            case,
            in_backpack,
            slot,
            slots,
        }
    }
}

/// When a rune is attached to an empty slot, the item shall immediately hold the rune's id there, the rune taken out of the party's
/// backpack where it was. [`HandleMessage_AttachRuneToItemMessage` 0x00759B00 at 0x00759BA8, 0x00759BE4, 0x00759BF8;
/// `ForScript_RemoveItem` 0x00762100 at 0x007621B6]
#[test]
fn a_rune_attached_to_an_empty_slot_is_held_by_the_item() {
    let cases = [
        Attached::new("a rune from the backpack", true, 1, |r| [OBJECT_INVALID, r]),
        Attached::new("a rune no one holds", false, 0, |r| [r, OBJECT_INVALID]),
    ];
    for Attached {
        case,
        in_backpack,
        slot,
        slots,
    } in cases
    {
        let mut b = bench();
        let (hero, party) = (b.w.hero(), b.w.party());
        let (sword, rune) = sword_with_two_slots(&mut b);
        if in_backpack {
            b.with(|f| crate::game::items::inventory::put_in(&mut f.game, hero, rune));
        }
        assert!(
            b.with(|f| crate::game::items::runes::attach_rune(&mut f.game, sword, rune, slot)),
            "{case}"
        );
        assert_eq!(b.data(sword).runes, slots(rune), "{case}");
        assert!(!b.w.backpack(party).contains(&rune), "{case}");
    }
}

/// When an item is attached to itself as a rune, the item shall immediately hold its own id in the slot. [`HandleMessage_AttachRuneToItemMessage`
/// 0x00759B00, which has no test that the rune is not the item]
#[test]
fn an_item_is_not_refused_as_its_own_rune() {
    let mut b = bench();
    rune_tables(&mut b);
    let sword = b.item_of(LONGSWORD);
    b.data(sword).material = LEATHER;
    b.w.script_state_mut(sword)
        .unwrap()
        .locals
        .ints
        .insert(RUNE_ENABLED.into(), 1);
    b.with(|f| crate::game::items::runes::fit_runes(&mut f.game, sword));
    assert!(b.with(|f| crate::game::items::runes::attach_rune(&mut f.game, sword, sword, 0)));
    assert_eq!(b.data(sword).runes, [sword, OBJECT_INVALID]);
}

/// The creators of the modify-property effects a creature holds that have not ended.
fn modify_creators(b: &Bench, c: u32) -> Vec<u32> {
    b.w.effects(c)
        .unwrap()
        .iter()
        .filter(|e| e.kind == MODIFY_PROPERTY && !e.invalid)
        .map(|e| e.creator)
        .collect()
}

/// When a rune with a passive property is attached to a worn robe, the creature shall immediately hold the rune's effect with the
/// robe as its creator. [`CCItem::ApplyProperties` 0x00759A40 passing the outer item down; `RemoveCreatedEffects` 0x00757B90;
/// `AttachRuneToItemMessage` 0x00759B00 at 0x00759BC8, 0x00759BE6]
#[test]
fn a_runes_effects_belong_to_the_item_it_is_in() {
    let mut b = bench();
    let c = b.stranger();
    let [robe, rune, unworn_robe, other_rune] = [(); 4].map(|()| b.create("wise_robe", c, 1));
    b.data(robe).runes = vec![OBJECT_INVALID];
    b.data(unworn_robe).runes = vec![OBJECT_INVALID];
    assert!(b.with(|f| crate::game::items::runes::attach_rune(&mut f.game, unworn_robe, other_rune, 0)));
    assert!(
        modify_creators(&b, c).is_empty(),
        "an unworn item changes no one's effects"
    );
    assert!(b.equip(c, robe, CHEST, ACTIVE));
    assert_eq!(modify_creators(&b, c), [robe], "the robe's own");
    assert!(b.with(|f| crate::game::items::runes::attach_rune(&mut f.game, robe, rune, 0)));
    assert_eq!(
        modify_creators(&b, c),
        [robe, robe],
        "the rune's effect is the robe's creation"
    );
    assert!(b.with(|f| crate::game::items::runes::detach_rune(&mut f.game, robe, 0)));
    assert_eq!(modify_creators(&b, c), [robe]);
    assert!(b.with(|f| crate::game::items::runes::attach_rune(&mut f.game, robe, rune, 0)));
    assert!(b.unequip(c, robe));
    assert!(modify_creators(&b, c).is_empty());
}

/// How the sword and the party are arranged in a case of DetachRune that is refused.
#[derive(Clone, Copy)]
enum Arrange {
    /// A rune in slot 1.
    Attached,
    /// No slots at all.
    NoSlots,
    /// Two empty slots.
    Empty,
    /// A slot naming an id no object has.
    Absent,
    /// A slot naming a creature.
    Creature,
    /// A rune in slot 0 and the party gone.
    PartyGone,
}

impl Arrange {
    fn apply(self, b: &mut Bench, sword: u32, rune: u32) {
        match self {
            Arrange::Attached => _ = b.with(|f| crate::game::items::runes::attach_rune(&mut f.game, sword, rune, 1)),
            Arrange::NoSlots => b.data(sword).runes.clear(),
            Arrange::Empty => {}
            Arrange::Absent => b.data(sword).runes = vec![ABSENT_ID, OBJECT_INVALID],
            Arrange::Creature => {
                let c = b.stranger();
                b.data(sword).runes = vec![c, OBJECT_INVALID];
            }
            Arrange::PartyGone => {
                b.with(|f| crate::game::items::runes::attach_rune(&mut f.game, sword, rune, 0));
                let party = b.w.party();
                b.w.destroy(party);
            }
        }
    }
}

/// A case of DetachRune that is refused: how the sword and the party are arranged, and the slot asked.
struct Undetached {
    case: &'static str,
    arrange: Arrange,
    slot: usize,
}

impl Undetached {
    const fn new(case: &'static str, arrange: Arrange, slot: usize) -> Self {
        Self { case, arrange, slot }
    }
}

/// If a rune is detached from a slot past the end, an empty slot, a slot whose id is no item or while the party has no inventory, then the item
/// shall immediately refuse and keep its slots as they were. [`HandleMessage_DetachRuneFromItemMessage` 0x00759C60 at 0x00759CCE, 0x00759CDE,
/// 0x00759CE4, 0x00759D1E, 0x00759D33, 0x00759D4B]
#[test]
fn a_rune_is_not_detached_from_a_slot_that_holds_none_or_without_a_party() {
    use Arrange::{Absent, Attached, Creature, Empty, NoSlots, PartyGone};
    let cases = [
        Undetached::new("a slot past the end", Attached, 2),
        Undetached::new("no slots at all", NoSlots, 0),
        Undetached::new("an empty slot", Empty, 0),
        Undetached::new("a slot naming no object", Absent, 0),
        Undetached::new("a slot naming a creature", Creature, 0),
        Undetached::new("a party gone", PartyGone, 0),
    ];
    for Undetached { case, arrange, slot } in cases {
        let mut b = bench();
        let (sword, rune) = sword_with_two_slots(&mut b);
        arrange.apply(&mut b, sword, rune);
        let before = b.data(sword).runes.clone();
        assert!(
            !b.with(|f| crate::game::items::runes::detach_rune(&mut f.game, sword, slot)),
            "{case}"
        );
        assert_eq!(b.data(sword).runes, before, "{case}");
    }
}

/// When a rune is detached, the item shall immediately empty the slot and the party's backpack hold the rune, with no
/// items-received alert and one INVENTORY_ADDED to the controlled creature. [`HandleMessage_DetachRuneFromItemMessage` 0x00759C60
/// at 0x00759D85, 0x00759DBB; the flags 0x14 and 0x006313A0 testing 0x2 alone]
#[test]
fn a_rune_detached_goes_to_the_partys_backpack_quietly() {
    let mut b = bench();
    let (hero, party) = (b.w.hero(), b.w.party());
    let (sword, rune) = sword_with_two_slots(&mut b);
    assert!(b.with(|f| crate::game::items::runes::attach_rune(&mut f.game, sword, rune, SECOND_SLOT)));
    assert!(!b.w.backpack(party).contains(&rune));
    let added = |b: &Bench| {
        b.w.pending_events()
            .iter()
            .filter(|(_, q)| q.event.kind == ADDED)
            .map(|(to, _)| *to)
            .collect::<Vec<_>>()
    };
    let before = added(&b);
    assert!(b.with(|f| crate::game::items::runes::detach_rune(&mut f.game, sword, SECOND_SLOT)));
    assert_eq!(b.data(sword).runes, [OBJECT_INVALID; TWO_SLOTS]);
    assert!(b.w.backpack(party).contains(&rune));
    assert!(
        !crate::gui::interface_queues::take_items_alert(&mut b.w),
        "no items alert"
    );
    assert_eq!(b.w.inventory_flags, 0);
    assert_eq!(added(&b).len(), before.len() + 1);
    assert_eq!(added(&b).last(), Some(&hero));
}

/// If the party's inventory learns a rune detached from an item instead of holding it, then the item shall keep the rune in its slot and leave
/// the global flags as they were. [`HandleMessage_DetachRuneFromItemMessage` 0x00759C60 at 0x00759D9A, 0x00759DF8]
#[test]
fn a_detach_the_partys_inventory_cannot_add_leaves_the_rune_in_its_slot() {
    let mut b = bench();
    let (sword, rune) = sword_with_two_slots(&mut b);
    b.data(rune).base_item = BASE_ITEM_RECIPE;
    b.data(rune).props.crafting_recipe = 11;
    b.data(sword).runes = vec![rune, OBJECT_INVALID];
    assert!(!b.with(|f| crate::game::items::runes::detach_rune(&mut f.game, sword, 0)));
    assert_eq!(b.data(sword).runes, [rune, OBJECT_INVALID]);
    assert_eq!(b.w.inventory_flags, 0);
}

/// When a script adds an item as a sub item or removes one, the item script commands shall immediately attach or detach the rune as the rune
/// messages do. [`ADDITEMSUBITEM` 0x00654E40, `REMOVEITEMSUBITEM` 0x00654F30 (commands 822 and 823)]
#[test]
fn the_sub_item_commands_send_the_item_the_rune_messages() {
    let mut b = bench();
    let (hero, party) = (b.w.hero(), b.w.party());
    let (sword, rune) = sword_with_two_slots(&mut b);
    b.with(|f| crate::game::items::inventory::put_in(&mut f.game, hero, rune));
    b.call(hero, ADD_ITEM_SUB_ITEM, &[O(sword), O(rune), I(SECOND_SLOT as i32)]);
    assert_eq!(b.data(sword).runes, [OBJECT_INVALID, rune]);
    b.call(hero, REMOVE_ITEM_SUB_ITEM, &[O(sword), I(SECOND_SLOT as i32)]);
    assert_eq!(b.data(sword).runes, [OBJECT_INVALID; TWO_SLOTS]);
    assert!(b.w.backpack(party).contains(&rune));
}

/// What a case's tables do with the material and the properties of the costed items.
enum Rules {
    /// The material names materialrules row 5, whose multiplier is 2.5 (row 1's is 7).
    Row5,
    /// The material names no row, and row 1's multiplier is 3.
    NoRow,
    /// The material names a row that gives no multiplier.
    NoMultiplier,
}

/// An item a cost case gives: its base item, base cost, and the properties and powers it lists.
#[derive(Clone, Copy)]
struct Stock {
    base: i32,
    cost: i32,
    ids: &'static [i32],
    powers: &'static [i32],
}

/// A longsword and arrows (ammunition) of the base cost, listing no properties.
const fn sword(cost: i32) -> Stock {
    Stock {
        base: LONGSWORD,
        cost,
        ids: &[],
        powers: &[],
    }
}

const fn arrows(cost: i32) -> Stock {
    Stock {
        base: ARROWS_BASE,
        ..sword(cost)
    }
}

impl Stock {
    /// The same item listing the properties with the powers.
    const fn listing(self, ids: &'static [i32], powers: &'static [i32]) -> Self {
        Self { ids, powers, ..self }
    }

    /// An item of the stock made in the bench: its base cost and lists set, its material the cost cases'.
    fn made(self, b: &mut Bench) -> u32 {
        let item = b.item_of(self.base);
        let d = b.data(item);
        d.base_cost = self.cost;
        d.props.properties = self.ids.to_vec();
        d.props.powers = self.powers.to_vec();
        item
    }
}

/// A sword listing three properties (the priced one twice) with powers 3, 5 and 2, and the cost counted of it at base cost 10: the priced
/// property's BaseCost times 3 and times 2.
const PRICED_SWORD: Stock = sword(10).listing(&[PRICED, UNPRICED, PRICED], &[3, 5, 2]);
const PRICED_SWORD_COST: i32 = 10 + PRICED_COST * 3 + PRICED_COST * 2;
/// Arrows listing a property and no power (the lists of two lengths), and arrows listing it at power 1 (cut with the rest).
const UNPAIRED: Stock = arrows(100).listing(&[PRICED], &[]);
const ARROWS_CUT: Stock = arrows(80).listing(&[PRICED], &[1]);

/// A case of the cost counted: the tables, the item and the cost counted.
struct Cost {
    case: &'static str,
    rules: Rules,
    item: Stock,
    want: i32,
}

impl Cost {
    const fn new(case: &'static str, rules: Rules, item: Stock, want: i32) -> Self {
        Self {
            case,
            rules,
            item,
            want,
        }
    }
}

/// When an item's cost is counted, the item shall hold its base cost times its material's multiplier plus each property's BaseCost
/// times its power, ammunition's cut to a third. [`CCItem::RecalculateCost` 0x00755430 at 0x00755433, 0x00755443, 0x007554AC to
/// 0x007554D1, 0x00755526, 0x0075552C to 0x007555D5, 0x007555E3 to 0x00755642, 0x007555ED, 0x007555F8]
#[test]
fn an_items_cost_is_its_base_cost_times_its_material_plus_its_properties() {
    use Rules::{NoMultiplier, NoRow, Row5};
    let cases = [
        Cost::new("multiplier, truncated", Row5, sword(101), 252),
        Cost::new("no rule named: row 1", NoRow, sword(10), 30),
        Cost::new("no multiplier counts as 1", NoMultiplier, sword(10), 10),
        Cost::new("base cost times power", NoMultiplier, PRICED_SWORD, PRICED_SWORD_COST),
        Cost::new("lists of two lengths", NoMultiplier, UNPAIRED, 100),
        Cost::new("ammunition keeps a third", NoMultiplier, arrows(100), 33),
        // The share is the double 0.33: a float's product would round this one up to 131077.
        Cost::new(
            "the third is cut from the double's product",
            NoMultiplier,
            arrows(397_203),
            131_076,
        ),
        Cost::new("its properties are cut too", NoMultiplier, ARROWS_CUT, 33),
        Cost::new("ammunition is worth 1 at least", NoMultiplier, arrows(2), 1),
        Cost::new("worth nothing stays so", NoMultiplier, arrows(0), 0),
        Cost::new("a negative cost is not cut", NoMultiplier, arrows(-9), -9),
    ];
    for Cost {
        case,
        rules,
        item: stock,
        want,
    } in cases
    {
        let mut b = bench();
        b.data
            .ints
            .insert((itemprps::ID, "basecost".into(), PRICED), PRICED_COST);
        match rules {
            Rules::Row5 => {
                b.data.ints.insert((MATERIAL_TYPES, "material".into(), COSTED), 5);
                b.data
                    .floats
                    .insert((materialrules::ID, "costmultiplier".into(), 5), 2.5);
                b.data
                    .floats
                    .insert((materialrules::ID, "costmultiplier".into(), 1), 7.0);
            }
            Rules::NoRow => {
                _ = b
                    .data
                    .floats
                    .insert((materialrules::ID, "costmultiplier".into(), 1), 3.0)
            }
            Rules::NoMultiplier => _ = b.data.ints.insert((MATERIAL_TYPES, "material".into(), COSTED), 5),
        }
        let item = stock.made(&mut b);
        b.data(item).material = COSTED;
        b.with(|f| crate::game::items::worth::recalculate_cost(f.game.world, f.game.tables(), item));
        assert_eq!(b.data(item).value, want, "{case}");
    }
}

/// A case of the runes' part of the cost: the item and the cost counted with a rune worth 7, an empty slot and a gone rune in its slots.
struct Runed {
    case: &'static str,
    item: Stock,
    want: i32,
}

impl Runed {
    const fn new(case: &'static str, item: Stock, want: i32) -> Self {
        Self { case, item, want }
    }
}

/// When an item's cost is counted, the item shall immediately add each rune's own cost last, after the ammunition cut and past lists of two
/// lengths, nothing for an empty slot or a rune that is gone. [`CCItem::RecalculateCost` 0x00755430 at 0x00755644, 0x0075568F, 0x007556A2]
#[test]
fn an_items_runes_add_their_own_cost_after_the_rest() {
    let cases = [
        Runed::new("beside the base cost", sword(10), 10 + RUNE_WORTH),
        Runed::new("after the ammunition cut", arrows(100), 33 + RUNE_WORTH),
        Runed::new("lists of two lengths", UNPAIRED, 100 + RUNE_WORTH),
    ];
    for Runed {
        case,
        item: stock,
        want,
    } in cases
    {
        let mut b = bench();
        b.data
            .ints
            .insert((itemprps::ID, "basecost".into(), PRICED), PRICED_COST);
        let worth = b.item_of(RUNE_BASE);
        b.data(worth).value = RUNE_WORTH;
        let gone = b.item_of(RUNE_BASE);
        b.data(gone).value = 1000;
        b.w.destroy(gone);
        let item = stock.made(&mut b);
        b.data(item).runes = vec![OBJECT_INVALID, worth, gone];
        b.with(|f| crate::game::items::worth::recalculate_cost(f.game.world, f.game.tables(), item));
        assert_eq!(b.data(item).value, want, "{case}");
    }
}

/// A case of a cost the running game gave: the base cost, the material's multiplier, the property's BaseCost and power, whether the item is
/// ammunition, and the cost the game counted.
struct Measured {
    case: &'static str,
    base_cost: i32,
    multiplier: f32,
    property: (i32, i32),
    ammunition: bool,
    want: i32,
}

/// When an item's cost is counted, the item shall hold the figures the running game counted: 66500 for Drakeskin with a property of
/// 2500 at power 5, 1320 for arrows of a save. [`CCItem::RecalculateCost` 0x00755430, measured by DAOLib in the running game]
#[test]
fn an_items_cost_matches_the_games_own_figures() {
    const DRAKESKIN: f32 = 18.0;
    let cases = [
        Measured {
            case: "Drakeskin",
            base_cost: 3000,
            multiplier: DRAKESKIN,
            property: (2500, 5),
            ammunition: false,
            want: 66500,
        },
        Measured {
            case: "arrows of a save",
            base_cost: 0,
            multiplier: 1.0,
            property: (4000, 1),
            ammunition: true,
            want: 1320,
        },
    ];
    for Measured {
        case,
        base_cost,
        multiplier,
        property: (cost, power),
        ammunition,
        want,
    } in cases
    {
        let mut b = bench();
        b.data.ints.insert((MATERIAL_TYPES, "material".into(), COSTED), 5);
        b.data
            .floats
            .insert((materialrules::ID, "costmultiplier".into(), 5), multiplier);
        b.data.ints.insert((itemprps::ID, "basecost".into(), PRICED), cost);
        let item = b.item_of(if ammunition { ARROWS_BASE } else { LONGSWORD });
        let d = b.data(item);
        (d.base_cost, d.material, d.props.properties, d.props.powers) = (base_cost, COSTED, vec![PRICED], vec![power]);
        b.with(|f| crate::game::items::worth::recalculate_cost(f.game.world, f.game.tables(), item));
        assert_eq!(b.data(item).value, want, "{case}");
    }
}

/// When a script changes an item's material, the item shall immediately count its cost again, and a script's added property and changed stack
/// shall leave it as it was. [`CCItem::RecalculateCost` 0x00755430 from `SetMaterialType` 0x007566DC; `AddProperty` 0x00756800 and
/// `SetStackSize` 0x00752BA0, which do not call it]
#[test]
fn a_cost_is_counted_again_by_a_material_and_not_by_a_property_or_a_stack() {
    const PRICED_ONE: i32 = 1002;
    const PRICED_ONE_COST: i32 = 10;
    const ADDED: i32 = 4001;
    const ADDED_COST: i32 = 1000;
    let mut b = bench();
    b.data
        .floats
        .insert((materialrules::ID, "costmultiplier".into(), 2), 1.5);
    b.data
        .ints
        .insert((itemprps::ID, "basecost".into(), PRICED_ONE), PRICED_ONE_COST);
    b.data.ints.insert((itemprps::ID, "basecost".into(), ADDED), ADDED_COST);
    b.data.items.insert(
        "priced".into(),
        ItemTemplate {
            base_item: LONGSWORD,
            material: LEATHER,
            stack: 1,
            cost: SWORD_COST,
            tag: "priced".into(),
            ability: -1,
            properties: vec![(PRICED_ONE, 2)],
            ..Default::default()
        },
    );
    let c = b.stranger();
    let item = b.loose("priced");
    b.with(|f| crate::game::items::inventory::put_in(&mut f.game, c, item));
    let counted = 150 + 2 * PRICED_ONE_COST;
    assert_eq!(value(&mut b, c, item), [I(counted)]);
    b.call(c, ADD_ITEM_PROPERTY, &[O(item), I(ADDED), I(1)]);
    b.call(c, SET_ITEM_STACK_SIZE, &[O(item), I(3)]);
    assert_eq!(value(&mut b, c, item), [I(counted)], "not counted again");
    b.call(c, SET_ITEM_MATERIAL_TYPE, &[O(item), I(82)]);
    assert_eq!(
        value(&mut b, c, item),
        [I(SWORD_COST + 2 * PRICED_ONE_COST + ADDED_COST)],
        "a material with no multiplier counts as 1"
    );
}

/// When a rune is attached to an item or detached from it, the item shall immediately count its cost again with the rune's own cost.
/// [`CCItem::RecalculateCost` 0x00755430 from 0x00759BF3 and 0x00759DCE]
#[test]
fn a_cost_is_counted_again_by_a_rune_attached_or_detached() {
    let mut b = bench();
    rune_tables(&mut b);
    let (hero, c) = (b.w.hero(), b.stranger());
    let (sword, rune) = sword_with_two_slots(&mut b);
    let d = b.data(sword);
    (d.material, d.base_cost) = (LEATHER, SWORD_COST);
    b.data(rune).value = BIG_RUNE_WORTH;
    b.with(|f| crate::game::items::inventory::put_in(&mut f.game, hero, rune));
    let cost = |b: &mut Bench| value(b, c, sword);
    assert!(b.with(|f| crate::game::items::runes::attach_rune(&mut f.game, sword, rune, 0)));
    assert_eq!(cost(&mut b), [I(3 * SWORD_COST + BIG_RUNE_WORTH)]);
    assert!(b.with(|f| crate::game::items::runes::detach_rune(&mut f.game, sword, 0)));
    assert_eq!(cost(&mut b), [I(3 * SWORD_COST)]);
}
