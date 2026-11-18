//! The items' requirements: equip. What a creature's equipment does when an item goes into a slot or leaves it
//! (`CCCreature::Equip` 0x006BC7F0, `CCCreature::Unequip` 0x006B7690, the equipment's callbacks 0x00797D10 and 0x00797E20,
//! `Equipment::SwitchToSet` 0x007977D0), the events the creature's script hears (`OnItemEquipped` 0x006C16E0,
//! `OnItemUnequipped` 0x006C19F0), the ammunition a launcher makes and loses (`MakeAmmunition` 0x006A0750,
//! `DestroyMadeAmmo` 0x006A5CD0), the numbers an item gives its wearer (`ApplyItemStats` 0x0071B3C0), the interface's
//! equip and unequip messages, and the scale of the equipped items (0x006A88F0). One mechanism a file; all of them build
//! their world through [`Bench`], and every fixture is in the `// Fixtures` section below.
//!
//! The components (a closed list), what is lodged here and the open list are the head's (items/contract_tests.rs);
//! a test that states Paragon's own side of an open item names it by its number there (E1, I2, ...).

use std::sync::Arc;

use super::{Heard, Recorder, recorder};
use crate::game::items::saved::{Holding, SavedItem};
use crate::game::items::tests::Tables;
use crate::game::items::{ITEM_STAT_DEFINES, ItemData, ItemTemplate, TS_MATERIAL, TemplateItem};
use crate::gui::quickbar::{QuickSlot, Quickbar};
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{
    CREATE_ITEM_ON_OBJECT, GET_CURRENT_EVENT, GET_EVENT_TYPE, INT_TO_STRING, IS_OBJECT_VALID, PRINT_STRING,
    SCALE_EQUIPPED_ITEMS, SET_LOCAL_INT, SET_MAX_INVENTORY_SIZE,
};
use crate::scripting::events::Scripts;
use crate::scripting::machine::{Machine, Op, Script};
use crate::scripting::value::Value::{Int as I, Object as O, String as S};
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::World;
use crate::world::properties::MODIFIER;
use crate::world::state::object::{ObjectType, WEAPON_SET};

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
/// A slot number that lets the item choose its slot (`INVENTORY_SLOT_INVALID`), and the slot a creature's item answers when no
/// one wears it (the same number).
const CHOOSE: i32 = 255;
const NO_SLOT: i32 = CHOOSE;
/// The slot an item that is in no slot carries: a list location's (`ListItemLocation::FindItemLocation` 0x007CAA00).
const LIST_LOCATION_SLOT: u64 = CHOOSE as u64;
/// The active weapon set of a creature that has never switched, and the other set.
const SET_0: i32 = 0;
const SET_1: i32 = 1;
/// The set number an equip gives for "the active set".
const ACTIVE: i32 = -1;
/// The script events (script.ldf's `EVENT_TYPE_*`).
const EQUIP: i32 = 11;
const UNEQUIP: i32 = 12;
/// The tutorial events an equip and an unequip send (`CCCreature::Equip` 0x006BCBA4, `Unequip` 0x006B788D).
const TRAINING_EQUIP: i32 = 1071;
const TRAINING_UNEQUIP: i32 = 1070;
/// bitm_base's rows in the test tables (items/tests.rs): a longsword, a greatsword, a kite shield, light boots, a
/// shortbow, a crossbow, a staff, and the ammunition of the last three.
const LONGSWORD: i32 = 2;
const SHORTBOW: i32 = 19;
const CROSSBOW: i32 = 20;
const STAFF: i32 = 21;
const ARROWS: i32 = 27;
const BOLTS: i32 = 28;
const STAFF_BOLT: i32 = 101;
/// Base item rows a test adds: one whose slot test passes for slot 32 though Equip refuses it, the weapon the main hand refuses,
/// the rows that fit the slots the search tests name, and one with no EquippableSlots cell.
const SLAB_BASE: i32 = 200;
const DAGGER_BASE: i32 = 200;
const LAST_SLOT_BASE: i32 = 201;
const PAST_SLOT_BASE: i32 = 202;
/// A row fitting the main hand, the off hand and RANGEDAMMO (EquippableSlots 7), and one fitting the off hand and RANGEDAMMO (6).
const THREE_SLOTS: i32 = 300;
const TWO_SLOTS: i32 = 301;
/// The base item row a test gives a Type, a SoundVariation and the chest slot.
const TYPED: i32 = 300;
const NO_COLUMN_BASE: i32 = 777;
/// The ability a quickbar slot holds in the tests, an item ability (AbilityType 4).
const POTION_ABILITY: i32 = 500;
/// How many slots the test quickbar holds: more than the steps any test takes.
const QUICKBAR_SLOTS: i32 = 8;
/// The answer an EquipItem or an UnequipItem gives: the item went, or did not.
const WENT: i32 = 1;
const DID_NOT: i32 = 0;
/// Where a saved item is restored to (an active set 0): the backpack, a live slot of the active set, a slot of the stowed set.
const IN_PACK: Holding = Holding::Pack;
const WORN: Holding = Holding::Slot { slot: MAIN, set: SET_0 };
const STOWED: Holding = Holding::Slot { slot: MAIN, set: SET_1 };
/// The stacking group a saved item carries.
const SAVED_GROUP: f32 = 3.0;
/// The id no object has.
const ABSENT_ID: u32 = 0x7FFF_0000;
/// The first material column of the columned tables (a level of 1 to 2 gives it).
const FIRST_COLUMN: i32 = COLUMN_BASE + 1;
/// What a case of the level table stands in: no area, or the area whose AREA_ID the test tables give a TargetLevel of 7, and the
/// case's TargetLevel for it (the test tables' own).
const NO_AREA: Option<i32> = None;
const AREA: Option<i32> = Some(AREA_54);
const OWN_TARGET: Option<i32> = None;

/// The vocabulary of the case tables' flags, so a call site names what a flag says: no item held; a hand's item kept or put out
/// into the backpack; real ammunition on before the melee weapon or not; made ammunition left or destroyed; a shot's ammunition
/// infinite or not; the launcher's ammunition made again or not; the pair of boots asked for the worn one or another; the
/// tutorial's script run or not; an active party member or a creature outside it.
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
/// The local the scripts set on a launcher to change the projectile it shoots, and the local on ammunition that gives its crust.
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

/// "genev_tutorial" and "rec" by name: the first keeps the type of the event it is run for on the module, as the
/// tutorial's script does (`TutorialControl::SendEvent` 0x00693290 runs it).
struct Hearing {
    rec: Recorder,
    tutorial: Arc<Script>,
}

impl Scripts for Hearing {
    fn load(&mut self, name: &str) -> Option<Arc<Script>> {
        match name {
            "rec" => Some(self.rec.0.clone()),
            "genev_tutorial" => Some(self.tutorial.clone()),
            _ => None,
        }
    }
}

/// The one set-up of the equip requirements: a world with the hero (in the party, controlled) and an area, the item
/// tables (items/tests.rs) with the weapons the tests need, and the scripts. A creature of the bench runs "rec", which
/// prints each event it is sent: [`Bench::heard`].
pub(super) struct Bench {
    pub(super) w: World,
    pub(super) area: u32,
    pub(super) data: Tables,
    scripts: Hearing,
    /// What the scripts printed since the last [`Bench::heard`].
    log: Vec<String>,
}

impl Bench {
    pub(super) fn new() -> Self {
        let (w, area) = crate::test_support::world();
        let mut data = Tables::new();
        for (resref, base) in [
            ("crossbow", CROSSBOW),
            ("bolts", BOLTS),
            ("staff", STAFF),
            ("staff_bolt", STAFF_BOLT),
        ] {
            data.items.insert(
                resref.into(),
                ItemTemplate {
                    base_item: base,
                    stack: 1,
                    tag: resref.into(),
                    ability: -1,
                    ..Default::default()
                },
            );
        }
        data.ints.insert((1, "abilitytype".into(), POTION_ABILITY), 4);
        let module = w.module();
        let tutorial = Script::assemble(
            "genev_tutorial",
            vec![
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Action {
                    command: GET_EVENT_TYPE,
                    args: 1,
                },
                Op::Const(S(Arc::from("kind"))),
                Op::Const(O(module)),
                Op::Action {
                    command: SET_LOCAL_INT,
                    args: 3,
                },
                Op::Retn,
            ],
        );
        Bench {
            w,
            area,
            data,
            scripts: Hearing {
                rec: recorder(),
                tutorial: Arc::new(tutorial),
            },
            log: Vec::new(),
        }
    }

    /// `body` with the tables and the scripts, as a script command runs.
    pub(super) fn with<T>(&mut self, body: impl FnOnce(&mut Functions<'_>) -> T) -> T {
        let mut f = crate::scripting::delivery::functions(&mut self.w);
        f.game.tables = Some(&self.data);
        f.game.scripts = Some(&mut self.scripts);
        let out = body(&mut f);
        self.log.append(&mut f.game.take_printed());
        out
    }

    /// A script command run by `caller`, a cell `below` its arguments on the stack when given: what is left of the stack.
    pub(super) fn call_over(&mut self, below: Option<Value>, caller: u32, command: u16, args: &[Value]) -> Vec<Value> {
        let mut ops: Vec<Op> = below.into_iter().map(Op::Const).collect();
        ops.extend(args.iter().rev().cloned().map(Op::Const));
        ops.push(Op::Action {
            command,
            args: args.len() as u8,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("contract", ops));
        let mut machine = Machine::default();
        machine.caller = caller;
        self.with(|f| machine.run(&script, f).unwrap());
        machine.stack().to_vec()
    }

    pub(super) fn call(&mut self, caller: u32, command: u16, args: &[Value]) -> Vec<Value> {
        self.call_over(None, caller, command, args)
    }

    /// A creature outside the party, its script "rec".
    pub(super) fn wearer(&mut self) -> u32 {
        let c = crate::test_support::creature(&mut self.w, self.area, 0, Vec3::ZERO);
        self.w.get_mut(c).unwrap().script = "rec".into();
        c
    }

    /// An item made from its template, in no place.
    pub(super) fn item(&mut self, resref: &str) -> u32 {
        self.with(|f| f.make_item(resref)).unwrap()
    }

    /// An item of a base item row the tables have no template for, in no place.
    pub(super) fn item_of(&mut self, base: i32) -> u32 {
        let item = self.w.add(ObjectType::Item, "i", "i", OBJECT_INVALID, Vec3::ZERO);
        let mut data = ItemData::of(&ItemTemplate {
            base_item: base,
            stack: 1,
            ability: -1,
            ..Default::default()
        });
        data.ability = crate::game::items::can_use::NO_ITEM_ABILITY;
        self.w.get_mut(item).unwrap().item = Some(data);
        item
    }

    /// CreateItemOnObject(resref, on, 1): the item made, in `on`'s backpack.
    pub(super) fn create(&mut self, resref: &str, on: u32) -> u32 {
        let args = [
            Value::Resource(Arc::from(resref)),
            O(on),
            I(1),
            S(Arc::from("")),
            I(0),
            I(1),
        ];
        let made = self.call(on, CREATE_ITEM_ON_OBJECT, &args);
        let [O(item)] = made[..] else { panic!("{made:?}") };
        item
    }

    pub(super) fn equip(&mut self, creature: u32, item: u32, slot: i32, set: i32) -> bool {
        self.with(|f| f.equip(creature, item, slot, set))
    }

    pub(super) fn unequip(&mut self, creature: u32, item: u32) -> bool {
        self.with(|f| f.unequip(creature, item))
    }

    /// What a creature wears in a live slot (the active set's).
    pub(super) fn slot(&self, creature: u32, slot: i32) -> Option<u32> {
        self.w.get(creature).unwrap().equipped.get(&slot).copied()
    }

    /// What a creature has stored in a slot of a set that is not the active one.
    pub(super) fn stowed(&self, creature: u32, set: i32, slot: i32) -> Option<u32> {
        self.w.get(creature).unwrap().weapon_sets.get(&(set, slot)).copied()
    }

    pub(super) fn in_pack(&self, creature: u32, item: u32) -> bool {
        self.w.backpack(creature).contains(&item)
    }

    pub(super) fn gone(&self, item: u32) -> bool {
        self.w.get(item).is_none_or(|o| o.destroy_pending)
    }

    pub(super) fn data(&mut self, item: u32) -> &mut ItemData {
        self.w.get_mut(item).unwrap().item.as_mut().unwrap()
    }

    pub(super) fn is_made(&self, item: u32) -> bool {
        self.w.get(item).and_then(|o| o.item.as_ref()).is_some_and(|i| i.made)
    }

    pub(super) fn switch_to(&mut self, creature: u32, set: i32) {
        self.with(|f| f.switch_weapon_set(creature, set));
    }

    /// The events "rec" printed since the last call, in order.
    pub(super) fn heard(&mut self) -> Vec<Heard> {
        super::heard(&std::mem::take(&mut self.log))
    }

    /// The (event, slot, item) of the EQUIP and UNEQUIP events "rec" printed since the last call.
    pub(super) fn told(&mut self) -> Vec<(i32, i32, u32)> {
        self.heard()
            .into_iter()
            .filter(|h| [EQUIP, UNEQUIP].contains(&h.event))
            .map(|h| (h.event, h.int0, h.object))
            .collect()
    }

    /// The backpack of `creature` made full: room for one entry, and that one taken by an item nothing stacks onto.
    pub(super) fn fill_pack(&mut self, creature: u32) {
        self.call(creature, SET_MAX_INVENTORY_SIZE, &[I(1), O(creature)]);
        let filler = self.item_of(BOLTS);
        let o = self.w.get_mut(filler).unwrap();
        o.tag = "filler".into();
        o.resref = "filler".into();
        self.data(filler).owner = creature;
        let pack = self.w.pack_of(creature);
        self.w.get_mut(pack).unwrap().inventory.push(filler);
    }

    /// The hero in a training mode whose step waits for the tutorial event `kind` (and the one slot `slot`).
    pub(super) fn training(&mut self, kind: i32, slot: Option<u64>) -> u32 {
        let hero = self.w.hero();
        crate::game::party::selection::set_selection(&mut self.w, hero, false);
        self.w.interface.training_mode = 2;
        self.w.interface.tutorials.waiting = Some(crate::gui::tutorials::Waiting {
            step: 1,
            kind,
            event: slot,
        });
        hero
    }

    /// The type of the last event the tutorial's script ran for, if it ran.
    pub(super) fn tutorial_heard(&self) -> Option<i32> {
        self.w.get(self.w.module()).unwrap().locals.ints.get("kind").copied()
    }

    /// The hero's quickbar given enough item slots that one `UpdateQuickbarUsable` step each never wraps its cursor.
    pub(super) fn quickbar(&mut self) -> u32 {
        let hero = self.w.hero();
        crate::game::party::selection::set_selection(&mut self.w, hero, false);
        let mut bar = Quickbar::default();
        for n in 0..QUICKBAR_SLOTS {
            bar.slots.insert((0, n), QuickSlot::ability(POTION_ABILITY));
        }
        self.w.interface.quickbars.insert(hero, bar);
        self.with(|f| crate::gui::quickbar::rebuild_movie_quick_slots(f, hero));
        hero
    }

    pub(super) fn quickbar_cursor(&self, creature: u32) -> i64 {
        self.w
            .interface
            .quickbar_cursor
            .get(&creature)
            .copied()
            .unwrap_or_default() as i64
    }
}

/// The modifier a creature holds for a property, if the creature exists.
fn modifier(b: &Bench, creature: u32, property: i32) -> Option<f32> {
    b.w.get(creature).map(|o| o.properties.value(property, MODIFIER))
}

/// The wearer of boots made of `material`, wearing them in slot 6.
fn boots_worn(b: &mut Bench, material: i32) -> (u32, u32) {
    let c = b.wearer();
    let boots = b.create("boots", c);
    b.data(boots).material = material;
    assert!(b.equip(c, boots, BOOTS, ACTIVE));
    (c, boots)
}

/// Defines itemstatdefines row `row` as the creature property `property`, named `label`.
fn stat_define(data: &mut Tables, row: i32, property: i32, label: &str) {
    data.ints
        .insert((ITEM_STAT_DEFINES, "creatureprop".into(), row), property);
    data.strings
        .insert((ITEM_STAT_DEFINES, "label".into(), row), label.into());
}

/// Tables with ts_material's row 45 giving column k (Material<k>) the material type 100 + k.
fn columned() -> Tables {
    let mut data = Tables::new();
    for k in 1..=8 {
        data.ints
            .insert((TS_MATERIAL, format!("material{k}"), BOOTS_PROGRESS), COLUMN_BASE + k);
    }
    data
}

/// The scaling boots worn in `slot` by a fresh creature.
fn scaling_boots(b: &mut Bench, slot: i32) -> (u32, u32) {
    let c = b.wearer();
    let boots = b.create("scaling_boots", c);
    assert!(b.equip(c, boots, slot, ACTIVE));
    (c, boots)
}

/// ScaleEquippedItems(creature, level), run by the creature.
fn scale(b: &mut Bench, c: u32, level: i32) {
    b.call(c, SCALE_EQUIPPED_ITEMS, &[O(c), I(level)]);
}

/// The AREA_ID local of the area the creature stands in.
fn set_area_id(b: &mut Bench, c: u32, id: i32) {
    let area = b.w.get(c).unwrap().area;
    b.w.get_mut(area).unwrap().locals.ints.insert("AREA_ID".into(), id);
}

/// What a creature's equipment holds in the tests of a slot's answer: a sword live in the main hand, armour live in the chest, and
/// an axe stowed in the main hand of the set that is not active.
struct TwoSets {
    c: u32,
    sword: u32,
    armour: u32,
    axe: u32,
}

/// A creature with [`TwoSets`], `active` the set it has active.
fn two_sets(b: &mut Bench, active: i32) -> TwoSets {
    let c = b.wearer();
    let [sword, armour, axe] = [b.item("sword"), b.item("sword"), b.item("sword")];
    let o = b.w.get_mut(c).unwrap();
    o.state.insert(WEAPON_SET, active);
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
fn watch(ammo: u32) -> Arc<Script> {
    let int = |i| Op::Const(Value::Int(i));
    let action = |command, args| Op::Action { command, args };
    Arc::new(Script::assemble(
        "watch",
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
            Op::Retn,
        ],
    ))
}
