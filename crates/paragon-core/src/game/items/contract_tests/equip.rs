//! The items' requirements: equip. What a creature's equipment does when an item goes into a slot or leaves it
//! (`CCCreature::Equip` 0x006BC7F0, `CCCreature::Unequip` 0x006B7690, the equipment's callbacks 0x00797D10 and
//! 0x00797E20, `Equipment::SwitchToSet` 0x007977D0), the events the creature's script hears (`OnItemEquipped`
//! 0x006C16E0, `OnItemUnequipped` 0x006C19F0), the ammunition a launcher makes and loses (`MakeAmmunition` 0x006A0750,
//! `DestroyMadeAmmo` 0x006A5CD0), the numbers an item gives its wearer (`ApplyItemStats` 0x0071B3C0), the interface's
//! equip and unequip messages, and the scale of the equipped items (0x006A88F0). One mechanism a file; all of them
//! build their world through [`Bench`] (the area's one set-up, items/contract_tests.rs), and every fixture is in the
//! `// Fixtures` section below.
//!
//! The components (a closed list), what is lodged here and the open list are the head's (items/contract_tests.rs);
//! a test that states Paragon's own side of an open item names it by its number there (E2, I2, ...).

use super::{BOLTS, Bench, Tables};
use crate::game::items::TemplateItem;
use crate::game::items::saved::{Holding, SavedItem};
use crate::scripting::commands::names::{
    GET_CURRENT_EVENT, GET_EVENT_TYPE, INT_TO_STRING, IS_OBJECT_VALID, PRINT_STRING, SCALE_EQUIPPED_ITEMS,
};
use crate::scripting::machine::Op;
use crate::scripting::value::Value;
use crate::scripting::value::Value::{Int as I, Object as O};
use crate::tables::{itemstatdefines, ts_material};
use crate::world::properties::MODIFIER;

mod ammunition;
mod events;
mod messages;
mod sets;
mod slots;
mod stats;

// Fixtures

/// The equipment slots the tests use (script.ldf's `INVENTORY_SLOT_*`).
const MAIN: i32 = 0;
const OFF_HAND: i32 = 1;
const AMMO: i32 = 2;
const CHEST: i32 = 4;
const BOOTS: i32 = 6;
/// A slot number that lets the item choose its slot (`INVENTORY_SLOT_INVALID`), and the slot a creature's item answers
/// when no one wears it (the same number).
const CHOOSE: i32 = 255;
const NO_SLOT: i32 = CHOOSE;
/// The slot an item that is in no slot carries: a list location's (`ListItemLocation::FindItemLocation` 0x007CAA00).
const LIST_LOCATION_SLOT: i32 = CHOOSE;
/// The active weapon set of a creature that has never switched, and the other set.
const SET_0: i32 = 0;
const SET_1: i32 = 1;
/// The set number an equip gives for "the active set".
pub(crate) const ACTIVE: i32 = -1;
/// The script events (script.ldf's `EVENT_TYPE_*`).
const EQUIP: i32 = 11;
const UNEQUIP: i32 = 12;
/// The tutorial events an equip and an unequip send (`CCCreature::Equip` 0x006BCBA4, `Unequip` 0x006B788D).
const TRAINING_EQUIP: i32 = 1071;
const TRAINING_UNEQUIP: i32 = 1070;
/// bitm_base's rows in the test tables ([`Tables::new`]): a longsword, a shortbow and its arrows (the crossbow's bolts
/// are the bench's).
const LONGSWORD: i32 = 2;
const SHORTBOW: i32 = 19;
const ARROWS: i32 = 27;
/// Base item rows a test adds: one whose slot test passes for slot 32 though Equip refuses it, the weapon the main hand
/// refuses, the rows that fit the slots the search tests name, and one with no EquippableSlots cell.
const SLAB_BASE: i32 = 200;
const DAGGER_BASE: i32 = 200;
const LAST_SLOT_BASE: i32 = 201;
const PAST_SLOT_BASE: i32 = 202;
/// A row fitting the main hand, the off hand and RANGEDAMMO (EquippableSlots 7), and one fitting the off hand and
/// RANGEDAMMO (6).
const THREE_SLOTS: i32 = 300;
const TWO_SLOTS: i32 = 301;
/// The base item row a test gives a Type, a SoundVariation and the chest slot.
const TYPED: i32 = 300;
const NO_COLUMN_BASE: i32 = 777;
/// The answer an EquipItem or an UnequipItem gives: the item went, or did not.
const WENT: i32 = 1;
const DID_NOT: i32 = 0;
/// Where a saved item is restored to (an active set 0): the backpack, a live slot of the active set, a slot of the
/// stowed set.
const IN_PACK: Holding = Holding::Pack;
const WORN: Holding = Holding::Slot { slot: MAIN, set: SET_0 };
const STOWED: Holding = Holding::Slot { slot: MAIN, set: SET_1 };
/// The stacking group a saved item carries.
const SAVED_GROUP: f32 = 3.0;
/// The id no object has.
const ABSENT_ID: u32 = 0x7FFF_0000;
/// The first material column of the columned tables (a level of 1 to 2 gives it).
const FIRST_COLUMN: i32 = COLUMN_BASE + 1;
/// What a case of the level table stands in: no area, or the area whose AREA_ID the test tables give a TargetLevel of
/// 7, and the case's TargetLevel for it (the test tables' own).
const NO_AREA: Option<i32> = None;
const AREA: Option<i32> = Some(AREA_54);
const OWN_TARGET: Option<i32> = None;

/// The vocabulary of the case tables' flags, so a call site names what a flag says: no item held; a hand's item kept or
/// put out into the backpack; real ammunition on before the melee weapon or not; made ammunition left or destroyed; a
/// shot's ammunition infinite or not; the launcher's ammunition made again or not; the pair of boots asked for the worn
/// one or another; the tutorial's script run or not; an active party member or a creature outside it.
const NO_ITEM: &str = "";
const KEPT: bool = true;
const PUT_OUT: bool = false;
const REAL_ON: bool = true;
const NONE_ON: bool = false;
const LEFT: bool = true;
const DESTROYED: bool = false;
const INFINITE: bool = true;
const FINITE: bool = false;
const MADE_AGAIN: bool = true;
const NOT_MADE: bool = false;
const THE_WORN_PAIR: bool = true;
const ANOTHER_PAIR: bool = false;
const RUNS: bool = true;
const DOES_NOT_RUN: bool = false;
const MEMBER: bool = true;
const OUTSIDER: bool = false;
/// The worksheet the shortbow's base item names in the tables, and one no table has.
const WORKSHEET: i32 = 42;
const MISSING_WORKSHEET: i32 = 4242;
/// The local the scripts set on a launcher to change the projectile it shoots, and the local on ammunition that gives
/// its crust.
const PROJECTILE_OVERRIDE: &str = "PROJECTILE_OVERRIDE";
const ITEM_CRUST: &str = "ITEM_CRUST";
/// The crust the test ammunition carries.
const CRUST: i32 = 12;
/// The armour property (itemstatdefines row 1 of the test tables) and the defence property (row 3).
const ARMOUR: i32 = 11;
const DEFENCE: i32 = 10;
/// The material type the light boots are made of in the test tables (materialtypes' Material 2: leather).
const LEATHER: i32 = 60;
/// What the boots' armour is for leather: itemstats 0.75 times materialrules 1.2.
const LEATHER_BOOTS_ARMOUR: f32 = 0.9;
/// The defence an item gives: the kite shield's, in leather, whose Defense rule 0 counts as 1.
const SHIELD_DEFENCE: f32 = 5.0;
/// equipmentlayout.gda, the table `equipment_layout` reads.
const EQUIPMENT_LAYOUT: i32 = 161;
/// The scaling boots' progression row in the test tables' ts_material, and the material they are made of.
const BOOTS_PROGRESS: i32 = 45;
const BOOTS_MADE_OF: i32 = 60;
/// What a scale leaves an item with when nothing changes.
const UNCHANGED: i32 = BOOTS_MADE_OF;
/// The area the test tables' areadata row gives a TargetLevel of 7, and the column that row is read from.
const AREA_54: i32 = 54;
const TARGET_LEVEL: &str = "targetlevel";
/// The first material type of the columned tables: column k (Material<k>) is `COLUMN_BASE + k`.
const COLUMN_BASE: i32 = 100;

/// The modifier a creature holds for a property, if the creature exists.
fn modifier(b: &Bench, creature: u32, property: i32) -> Option<f32> {
    b.w.properties(creature).map(|o| o.value(property, MODIFIER))
}

/// The wearer of boots made of `material`, wearing them in slot 6.
fn boots_worn(b: &mut Bench, material: i32) -> (u32, u32) {
    let c = b.stranger();
    let boots = b.create("boots", c, 1);
    b.data(boots).material = material;
    assert!(b.equip(c, boots, BOOTS, ACTIVE));
    (c, boots)
}

/// Defines itemstatdefines row `row` as the creature property `property`, named `label`.
fn stat_define(data: &mut Tables, row: i32, property: i32, label: &str) {
    data.ints
        .insert((itemstatdefines::ID, "creatureprop".into(), row), property);
    data.strings
        .insert((itemstatdefines::ID, "label".into(), row), label.into());
}

/// Tables with ts_material's row 45 giving column k (Material<k>) the material type 100 + k.
fn columned() -> Tables {
    let mut data = Tables::new();
    for k in 1..=8 {
        data.ints.insert(
            (ts_material::ID, format!("material{k}"), BOOTS_PROGRESS),
            COLUMN_BASE + k,
        );
    }
    data
}

/// The scaling boots worn in `slot` by a fresh creature.
fn scaling_boots(b: &mut Bench, slot: i32) -> (u32, u32) {
    let c = b.stranger();
    let boots = b.create("scaling_boots", c, 1);
    assert!(b.equip(c, boots, slot, ACTIVE));
    (c, boots)
}

/// ScaleEquippedItems(creature, level), run by the creature.
fn scale(b: &mut Bench, c: u32, level: i32) {
    b.call(c, SCALE_EQUIPPED_ITEMS, &[O(c), I(level)]);
}

/// The AREA_ID local of the area the creature stands in.
fn set_area_id(b: &mut Bench, c: u32, id: i32) {
    let area = b.w.place(c).unwrap().area;
    b.w.script_state_mut(area)
        .unwrap()
        .locals
        .ints
        .insert("AREA_ID".into(), id);
}

/// What a creature's equipment holds in the tests of a slot's answer: a sword live in the main hand, armour live in the
/// chest, and an axe stowed in the main hand of the set that is not active.
struct TwoSets {
    c: u32,
    sword: u32,
    armour: u32,
    axe: u32,
}

/// A creature with [`TwoSets`], `active` the set it has active.
fn two_sets(b: &mut Bench, active: i32) -> TwoSets {
    let c = b.stranger();
    let [sword, armour, axe] = [b.loose("sword"), b.loose("sword"), b.loose("sword")];
    b.w.creature_data_mut(c).gear.active_weapon_set = active;
    let o = b.w.holdings_mut(c).unwrap();
    o.equipped.insert(MAIN, sword);
    o.equipped.insert(CHEST, armour);
    o.weapon_sets.insert((1 - active, MAIN), axe);
    TwoSets { c, sword, armour, axe }
}

/// A saved item restored into the equipment: the slot and set it was saved at.
fn saved(resref: &str) -> SavedItem {
    SavedItem {
        resref: resref.into(),
        stack: 1,
        ..SavedItem::default()
    }
}

/// An entry of a template's Equip_ItemList or ItemList: the resref, the slot and the set (-1: none).
fn entry(resref: &str, slot: i32, set: i32) -> TemplateItem {
    TemplateItem {
        resref: resref.into(),
        slot,
        set,
        ..TemplateItem::default()
    }
}

/// The script that prints the event's type and whether `ammo` is still an object: what a handler can see.
fn watch_ops(ammo: u32) -> Vec<Op> {
    let int = |i| Op::Const(Value::Int(i));
    let action = |command, args| Op::Action { command, args };
    vec![
        int(0),
        action(GET_CURRENT_EVENT, 0),
        action(GET_EVENT_TYPE, 1),
        action(INT_TO_STRING, 1),
        action(PRINT_STRING, 2),
        int(0),
        Op::Const(Value::Object(ammo)),
        action(IS_OBJECT_VALID, 1),
        action(INT_TO_STRING, 1),
        action(PRINT_STRING, 2),
    ]
}

/// When a creature equips an item straight out of a placeable, the item shall leave the placeable as any item leaves
/// its place (`ItemLocation::MoveItemTo` 0x00762990, `RemoveItemFromItsLocation` 0x00762100 at 0x00762AC5, the
/// possessor told): `CCPlaceable::OnItemRemoved` (0x0074FC60) has the party forget the item as stored there
/// (`ForgetStoredItem` 0x00636250).
#[test]
fn an_item_equipped_out_of_a_placeable_is_forgotten_as_stored_there() {
    let mut b = Bench::new();
    let chest = b.chest();
    let c = b.stranger();
    let sword = b.give(chest, "sword", 1);
    b.w.party_state_mut().stored_items.insert(
        sword,
        crate::game::party::stored_items::StoredItem {
            owner: c,
            slot: MAIN as u32,
            weapon_set: 0,
        },
    );
    assert!(b.equip(c, sword, MAIN, ACTIVE));
    assert!(b.w.backpack(chest).is_empty() && b.slot(c, MAIN) == Some(sword));
    assert!(
        !b.w.party_state().stored_items.contains_key(&sword),
        "the chest's OnItemRemoved has the party forget the sword"
    );
}

/// When the move into a creature's equipment puts the occupant out of its slot, the occupant shall go into the
/// creature's backpack, for RestoreFollowerInventory's move too. Improvement over the exe: there the move's displaced
/// list is dropped unread (`CCParty::ForScript_RestoreFollowerInventory` 0x00639290, `~ItemMove` 0x007616C0 empty) and
/// the item is lost.
#[test]
fn an_item_a_move_puts_out_of_a_slot_goes_into_the_backpack() {
    let mut b = Bench::new();
    let c = b.stranger();
    let [old, new] = [b.loose("sword"), b.loose("sword")];
    assert!(b.equip(c, old, MAIN, ACTIVE));
    let moved = b.with(|f| {
        crate::game::items::inventory::with_flags(&mut f.game, crate::game::items::NO_WRAPPER_CHECK, |game| {
            crate::game::items::equipment::equip_move(game, c, new, MAIN, 0)
        })
    });
    assert_eq!(moved, Some(MAIN));
    assert_eq!(b.slot(c, MAIN), Some(new));
    assert!(b.in_pack(c, old), "the sword put out is in the backpack, not lost");
}
