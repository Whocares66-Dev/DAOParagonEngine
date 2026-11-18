//! The items area's contract, asked at its boundary: the twelve properties of the area's page (items and inventory as the
//! exe has them, GOG 1.05), in the page's order. A test makes, moves, equips and removes items as a script does (the script
//! commands) or as a taker does (the one add, the one move, the one removal every taker goes through), and reads what a
//! script, the player or a save is given: what a place holds, a stack's count, the events a script hears, the wearer's
//! numbers, an item's cost, the party's money.
//!
//! The scripts' recorder ("rec") prints, for each event its object runs: the event's number, its ints 0 and 1, its object 0,
//! and the object's active weapon set, as five lines.

use std::sync::Arc;

use super::saved::{Holding, SavedItem, restore_item};
use super::tests::{Tables, armour, r, s};
use super::{DELIVER_NOW, NO_EVENTS, NO_NEW_MARK, equip_item_gui};
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{
    ADD_ITEM_PROPERTY, CREATE_ITEM_ON_OBJECT, EQUIP_ITEM, GET_ACTIVE_WEAPON_SET, GET_CURRENT_EVENT, GET_EVENT_INTEGER,
    GET_EVENT_OBJECT, GET_EVENT_TYPE, GET_ITEM_VALUE, GET_MAX_INVENTORY_SIZE, MOVE_ITEM, PRINT_INTEGER, PRINT_OBJECT,
    SET_CREATURE_MONEY, SET_FOLLOWER_STATE, SET_ITEM_MATERIAL_TYPE, SET_ITEM_STACK_SIZE, SET_MAX_INVENTORY_SIZE,
    SWITCH_WEAPON_SET, UNEQUIP_ITEM,
};
use crate::scripting::events::Scripts;
use crate::scripting::machine::{Machine, Op, Script};
use crate::scripting::value::Value::{Int as I, Object as O};
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::World;
use crate::world::state::object::ObjectType;

/// The equipment slots the tests use (script.ldf's `INVENTORY_SLOT_*`).
const MAIN: i32 = 0;
const OFF_HAND: i32 = 1;
const AMMO: i32 = 2;
const CHEST: i32 = 4;
const BOOTS: i32 = 6;
/// The inventory events and the equip events (script.ldf's `EVENT_TYPE_*`).
const ADDED: i32 = 6;
const REMOVED: i32 = 7;
const EQUIP: i32 = 11;
const UNEQUIP: i32 = 12;
/// The default size of a backpack (`ListItemLocation`'s constructor 0x007CAAE0: 0x60).
const DEFAULT_BACKPACK: i32 = 96;
/// The duration type of an effect an item puts on its wearer (`ApplyProperty` 0x00759190: 4).
const DURATION_EQUIPPED: i32 = 4;
/// A recipe the "recipe" template teaches.
const RECIPE: i32 = 7;

/// "rec": prints the event's number, ints 0 and 1, object 0, and OBJECT_SELF's active weapon set.
struct Recorder(Arc<Script>);

impl Scripts for Recorder {
    fn load(&mut self, name: &str) -> Option<Arc<Script>> {
        (name == "rec").then(|| self.0.clone())
    }
}

fn recorder() -> Recorder {
    let current = || Op::Action {
        command: GET_CURRENT_EVENT,
        args: 0,
    };
    let print_int = |mut get: Vec<Op>| {
        let mut ops = vec![Op::Const(I(0))];
        ops.append(&mut get);
        ops.push(Op::Action {
            command: PRINT_INTEGER,
            args: 2,
        });
        ops
    };
    let mut ops = print_int(vec![
        current(),
        Op::Action {
            command: GET_EVENT_TYPE,
            args: 1,
        },
    ]);
    for index in [0, 1] {
        ops.extend(print_int(vec![
            Op::Const(I(index)),
            current(),
            Op::Action {
                command: GET_EVENT_INTEGER,
                args: 2,
            },
        ]));
    }
    ops.extend([
        Op::Const(I(0)),
        Op::Const(I(0)),
        current(),
        Op::Action {
            command: GET_EVENT_OBJECT,
            args: 2,
        },
        Op::Action {
            command: PRINT_OBJECT,
            args: 2,
        },
    ]);
    ops.extend(print_int(vec![
        Op::SelfObject,
        Op::Action {
            command: GET_ACTIVE_WEAPON_SET,
            args: 1,
        },
    ]));
    ops.push(Op::Retn);
    Recorder(Arc::new(Script::assemble("rec", ops)))
}

/// One event as "rec" printed it.
#[derive(Debug, PartialEq)]
struct Heard {
    event: i32,
    int0: i32,
    int1: i32,
    object: u32,
    active_set: i32,
}

/// The events "rec" printed, in order.
fn heard(log: &[String]) -> Vec<Heard> {
    let lines: Vec<&String> = log.iter().filter(|l| !l.starts_with("event ")).collect();
    lines
        .chunks(5)
        .map(|c| Heard {
            event: c[0].parse().unwrap(),
            int0: c[1].parse().unwrap(),
            int1: c[2].parse().unwrap(),
            object: u32::from_str_radix(c[3], 16).unwrap(),
            active_set: c[4].parse().unwrap(),
        })
        .collect()
}

/// A world with the item tables and the recorder at hand: the hero (in the party, controlled), its area, and the tables
/// with a copper template, a recipe template and a priced sword.
struct Game {
    w: World,
    area: u32,
    data: Tables,
    scripts: Recorder,
    /// What the scripts printed since the last [`Game::take_log`].
    log: Vec<String>,
}

impl Game {
    fn new() -> Self {
        let (w, area) = crate::test_support::world();
        let mut data = Tables::new();
        let template = |base, stack, tag: &str| super::ItemTemplate {
            base_item: base,
            stack,
            tag: tag.into(),
            ability: -1,
            ..Default::default()
        };
        data.items
            .insert("copper".into(), template(super::loot::COPPER, 25, "copper"));
        data.items.insert(
            "recipe".into(),
            super::ItemTemplate {
                crafting_recipe: RECIPE,
                ..template(crate::game::crafting::BASE_ITEM_RECIPE, 1, "recipe")
            },
        );
        Game {
            w,
            area,
            data,
            scripts: recorder(),
            log: Vec::new(),
        }
    }

    /// A creature outside the party, its script "rec".
    fn stranger(&mut self) -> u32 {
        let c = crate::test_support::creature(&mut self.w, self.area, 0, Vec3::ZERO);
        self.w.get_mut(c).unwrap().script = "rec".into();
        c
    }

    fn chest(&mut self) -> u32 {
        self.w
            .add(ObjectType::Placeable, "chest", "chest", self.area, Vec3::ZERO)
    }

    /// `body` with the tables and the scripts, as a script command runs.
    fn with<T>(&mut self, body: impl FnOnce(&mut Functions<'_>) -> T) -> T {
        let mut f = Functions::new(&mut self.w);
        f.data = Some(&self.data);
        f.scripts = Some(&mut self.scripts);
        let out = body(&mut f);
        self.log.append(&mut f.log);
        out
    }

    /// A script command run by `caller`: what it left on the stack.
    fn call(&mut self, caller: u32, command: u16, args: &[Value]) -> Vec<Value> {
        let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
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

    /// CreateItemOnObject(resref, on, count): the last item made.
    fn create(&mut self, resref: &str, on: u32, count: i32) -> u32 {
        let made = self.call(
            on,
            CREATE_ITEM_ON_OBJECT,
            &[r(resref), O(on), I(count), s(""), I(0), I(1)],
        );
        let [O(item)] = made[..] else { panic!("{made:?}") };
        item
    }

    /// An item made from its template, in no place.
    fn loose(&mut self, resref: &str) -> u32 {
        self.with(|f| f.make_item(resref)).unwrap()
    }

    /// EquipItem(creature, item, slot, set): its answer.
    fn equip(&mut self, creature: u32, item: u32, slot: i32, set: i32) -> bool {
        self.call(creature, EQUIP_ITEM, &[O(creature), O(item), I(slot), I(set)]) == [I(1)]
    }

    fn take_log(&mut self) -> Vec<Heard> {
        heard(&std::mem::take(&mut self.log))
    }

    fn data(&mut self, item: u32) -> &mut super::ItemData {
        self.w.get_mut(item).unwrap().item.as_mut().unwrap()
    }

    fn stack(&self, item: u32) -> i32 {
        self.w.get(item).unwrap().item.as_ref().unwrap().stack
    }

    fn gone(&self, item: u32) -> bool {
        self.w.get(item).is_none_or(|o| o.destroy_pending)
    }

    fn slot(&self, creature: u32, slot: i32) -> Option<u32> {
        self.w.get(creature).unwrap().equipped.get(&slot).copied()
    }

    /// The INVENTORY_ADDED events queued: (to whom, object 0, int 0).
    fn queued_added(&self) -> Vec<(u32, u32, i32)> {
        self.w
            .pending_events()
            .into_iter()
            .filter(|(_, q)| q.event.kind == ADDED)
            .map(|(to, q)| (to, q.event.objects[0], q.event.ints[0]))
            .collect()
    }
}

/// Property 1: An arriving stack grows the entry it is alike to up to bitm_base's StackSize (99 for arrows), the arriving object is
/// destroyed and the owner is told of the entry; what does not fit is placed as a new entry, or refused where the list has
/// no room for one (`CanMergeWith` 0x00755A70, `CanStack` 0x00755CB0, `MergeStack` 0x00755D10, `ItemLocation::Add`
/// 0x00762240).
#[test]
fn an_arriving_stack_merges_onto_its_like_and_the_rest_needs_room() {
    let mut g = Game::new();
    let chest = g.chest();
    let quiver = g.create("arrows", chest, 90);
    let five = g.create("arrows", chest, 5);
    assert_eq!(g.stack(quiver), 95);
    assert!(g.gone(five), "merged whole: the arriving object is destroyed");
    assert_eq!(g.queued_added().last(), Some(&(chest, quiver, 0)), "told of the entry");
    let ten = g.create("arrows", chest, 10);
    assert_eq!((g.stack(quiver), g.stack(ten)), (99, 6), "filled; the rest placed");
    assert_eq!(g.w.get(chest).unwrap().inventory, [quiver, ten]);
    // No room for a third entry: a full stack of 99 fills the second entry and its rest is refused.
    g.w.set_max_slots(chest, 2);
    let more = g.loose("arrows");
    g.data(more).stack = 99;
    assert!(!g.with(|f| f.move_into(more, chest)));
    assert_eq!(g.stack(ten), 99);
    assert_eq!(g.stack(more), 6);
    assert_eq!(g.w.get(chest).unwrap().inventory, [quiver, ten]);
}

/// Property 2: A backpack holds 96 entries unless set; at its limit an item needing a new entry is refused and stays where it was,
/// one that merges whole is taken, and a mover under the flag 0x10 (CreateItemOnObject, MoveItem) is never refused for room;
/// a plot item does not count (`ListItemLocation::CanAdd` 0x007CA890, `Inventory::CanAdd` 0x0073F600, MoveItem's 0x10 at
/// 0x00665FC8).
#[test]
fn a_full_backpack_refuses_a_new_entry_except_to_the_movers_that_skip_the_test() {
    let mut g = Game::new();
    let c = g.stranger();
    assert_eq!(g.call(c, GET_MAX_INVENTORY_SIZE, &[O(c)]), [I(DEFAULT_BACKPACK)]);
    g.call(c, SET_MAX_INVENTORY_SIZE, &[I(1), O(c)]);
    g.create("sword", c, 1);
    let chest = g.chest();
    let shield = g.create("shield", chest, 1);
    assert!(!g.with(|f| f.move_into(shield, c)), "a new entry is refused");
    assert!(
        g.w.get(chest).unwrap().inventory.contains(&shield),
        "and stays where it was"
    );
    let plot = g.loose("robe");
    g.data(plot).plot = true;
    assert!(g.with(|f| f.move_into(plot, c)), "a plot item does not count");
    let arrows = g.create("arrows", c, 3);
    assert!(
        g.w.backpack(c).contains(&arrows),
        "CreateItemOnObject is never refused for room"
    );
    let more = g.loose("arrows");
    assert!(g.with(|f| f.move_into(more, c)), "one that merges whole is taken");
    assert_eq!(g.stack(arrows), 4);
    g.call(c, MOVE_ITEM, &[O(chest), O(c), O(shield)]);
    assert!(g.w.backpack(c).contains(&shield), "MoveItem is never refused for room");
}

/// Property 3: A removal of n from a stack: 0 < n < the stack makes a new item of n that keeps the stack's store mark and properties
/// but not its script variables or runes; any other n is the item itself; an infinite item always gives a copy and keeps its
/// count (`ItemLocation::Remove` 0x007619E0, `SplitOff` 0x00759740, `CopyFrom` 0x007589D0).
#[test]
fn a_removal_from_a_stack_splits_off_a_new_item_or_takes_the_whole() {
    let mut g = Game::new();
    let chest = g.chest();
    let arrows = g.create("arrows", chest, 5);
    let rune = g.loose("sword");
    g.data(arrows).store_mark = crate::game::store::StoreMark::Bought;
    g.data(arrows).props.properties = vec![1002];
    g.data(arrows).props.powers = vec![2];
    g.data(arrows).runes = vec![rune];
    g.w.get_mut(arrows).unwrap().locals.ints.insert("kept".into(), 1);
    let (part, count) = g.with(|f| f.take_count(arrows, 2)).unwrap();
    let part = part.unwrap();
    assert_ne!(part, arrows);
    assert_eq!((count, g.stack(part), g.stack(arrows)), (2, 2, 3));
    let copy = g.w.get(part).unwrap();
    let data = copy.item.as_ref().unwrap();
    assert_eq!(
        data.store_mark,
        crate::game::store::StoreMark::Bought,
        "the store mark is kept"
    );
    assert_eq!(data.props.properties, [1002]);
    assert!(copy.locals.ints.is_empty(), "no script variables");
    assert!(data.runes.iter().all(|&r| r == OBJECT_INVALID), "no runes");
    assert!(!g.w.get(chest).unwrap().inventory.contains(&part), "taken out");
    let (whole, count) = g.with(|f| f.take_count(arrows, 3)).unwrap();
    assert_eq!((whole, count), (Some(arrows), 3), "the whole stack is the item itself");

    let endless = g.create("arrows", chest, 5);
    g.data(endless).props.infinite = true;
    let (copy, count) = g.with(|f| f.take_count(endless, 40)).unwrap();
    assert_ne!(copy, Some(endless));
    assert_eq!((count, g.stack(copy.unwrap()), g.stack(endless)), (40, 40, 5));
}

/// Property 4: A world object owning a place hears INVENTORY_ADDED with the item as object 0: queued with int 0 = 0, or inside the
/// call with int 0 = 1 under the flag 0x400; none under the flag 0x2, or for an addition to a creature outside the party
/// (`RaiseInventoryAddedEvent` 0x00763100, `CCCreature::OnItemAdded` 0x006A2EE0).
#[test]
fn a_world_object_hears_an_item_arrive() {
    let mut g = Game::new();
    let chest = g.chest();
    g.w.get_mut(chest).unwrap().script = "rec".into();
    let sword = g.create("sword", chest, 1);
    assert_eq!(g.queued_added(), [(chest, sword, 0)]);
    let robe = g.loose("robe");
    g.with(|f| f.with_flags(DELIVER_NOW, |f| f.add_item(robe, chest)));
    let now = g.take_log();
    assert_eq!(
        (now.len(), now[0].event, now[0].int0, now[0].object),
        (1, ADDED, 1, robe)
    );
    let boots = g.loose("boots");
    g.with(|f| f.with_flags(NO_EVENTS, |f| f.add_item(boots, chest)));
    let c = g.stranger();
    g.create("sword", c, 1);
    assert_eq!(g.queued_added().len(), 1, "nothing under 0x2, nothing to a stranger");
}

/// Property 5: An item entering the party's inventory: INVENTORY_ADDED to the controlled creature alone, never to the taker or the
/// party (0x00631415, 0x00763145); the item newly acquired unless 0x40; the notice unless 0x2 or 0x4. Party money and a
/// recipe leave no item and raise no event: the money rises by the stack, the recipe is learnt (0x00740A07, 0x00740A58).
#[test]
fn an_item_entering_the_partys_inventory_is_told_to_the_controlled_creature() {
    let mut g = Game::new();
    let hero = g.w.hero();
    let follower = g.stranger();
    g.call(hero, SET_FOLLOWER_STATE, &[O(follower), I(1)]);
    let sword = g.create("sword", follower, 1);
    assert_eq!(g.queued_added(), [(hero, sword, 0)]);
    assert!(g.data(sword).newly_acquired);
    assert!(g.w.interface.items_alert);

    let shield = g.loose("shield");
    g.with(|f| f.with_flags(NO_NEW_MARK, |f| f.add_item(shield, follower)));
    assert!(!g.data(shield).newly_acquired);
    g.w.interface.items_alert = false;
    let made = g.call(
        hero,
        CREATE_ITEM_ON_OBJECT,
        &[r("robe"), O(hero), I(1), s(""), I(1), I(1)],
    );
    assert_eq!(made.len(), 1);
    assert!(
        !g.w.interface.items_alert,
        "bSuppressNotification holds the notice back"
    );

    let party = g.w.party();
    let (money, events, held) = (g.w.money(hero), g.queued_added().len(), g.w.backpack(party).len());
    g.create("copper", follower, 1);
    g.create("recipe", hero, 1);
    assert_eq!(g.w.money(hero), money + 25);
    assert!(g.w.party_recipes().contains(&RECIPE));
    assert_eq!((g.queued_added().len(), g.w.backpack(party).len()), (events, held));
}

/// Property 6: An item put in a slot of the active set gives its wearer, before `Equip` returns, its stat modifiers (itemstats times
/// the material's factor) and one effect per passive property with the item as creator and duration type 4, and runs
/// EQUIP on the wearer with the item, the slot, and int 1 = 1 only when the interface asked; taking it off removes exactly
/// those and runs UNEQUIP. In the set not in use: no event and no numbers (0x006C16E0, 0x0071B3C0, 0x00759190, 0x006C19F0,
/// 0x00757B90, 0x00797D10).
#[test]
fn an_item_worn_in_the_active_set_gives_its_numbers_and_tells_the_wearer() {
    let mut g = Game::new();
    let c = g.stranger();
    let bare = armour(&g.w, c);
    let boots = g.loose("boots");
    assert!(g.equip(c, boots, BOOTS, -1));
    assert!(
        (armour(&g.w, c) - bare - 0.75 * 1.2).abs() < 1e-4,
        "itemstats Armor 0.75 times leather's 1.2"
    );
    let robe = g.loose("wise_robe");
    assert!(g.with(|f| equip_item_gui(f, c, robe, CHEST)).done);
    let worn_effects = |g: &Game| -> Vec<i32> {
        let listed = &g.w.get(c).unwrap().effects;
        listed
            .iter()
            .filter(|e| !e.invalid && e.creator == robe)
            .map(|e| e.duration_type)
            .collect()
    };
    assert_eq!(
        worn_effects(&g),
        [DURATION_EQUIPPED],
        "one passive property, one effect"
    );
    let told = g.take_log();
    assert_eq!(
        told.iter()
            .filter(|h| [EQUIP, UNEQUIP].contains(&h.event))
            .map(|h| (h.event, h.int0, h.int1, h.object))
            .collect::<Vec<_>>(),
        [(EQUIP, BOOTS, 0, boots), (EQUIP, CHEST, 1, robe)],
        "the interface's equip carries int 1 = 1"
    );
    assert!(g.call(c, UNEQUIP_ITEM, &[O(c), O(robe)]) == [I(1)]);
    assert!(g.call(c, UNEQUIP_ITEM, &[O(c), O(boots)]) == [I(1)]);
    assert!(worn_effects(&g).is_empty());
    assert!((armour(&g.w, c) - bare).abs() < 1e-4);
    let told = g.take_log();
    assert_eq!(
        told.iter()
            .filter(|h| [EQUIP, UNEQUIP].contains(&h.event))
            .map(|h| (h.event, h.int0, h.object))
            .collect::<Vec<_>>(),
        [(UNEQUIP, CHEST, robe), (UNEQUIP, BOOTS, boots)]
    );
    // The set not in use: stored, nothing told, no numbers.
    let sword = g.loose("sword");
    assert!(g.equip(c, sword, MAIN, 1));
    assert_eq!(g.w.get(c).unwrap().weapon_sets.get(&(1, MAIN)), Some(&sword));
    assert!(g.take_log().is_empty());
}

/// Property 7: An equip is refused where the slot's bit is not in the item's mask, the slot's occupant is irremovable, a two-hander
/// meets an irremovable off hand, or the creature cannot use the item (a damaged one). A two-hander puts the off hand out,
/// an off-hand item a two-handed main hand; what is put out reaches the backpack even when it is full (0x006AF630,
/// 0x006AE8B0, 0x006C16E0, 0x006BCA68).
#[test]
fn an_equip_is_refused_by_the_slot_and_puts_out_what_it_displaces() {
    let mut g = Game::new();
    let c = g.stranger();
    let sword = g.loose("sword");
    assert!(!g.equip(c, sword, CHEST, -1), "no chest bit in a sword's mask");
    assert!(g.equip(c, sword, MAIN, -1));
    g.data(sword).irremovable = true;
    let other = g.loose("sword");
    assert!(!g.equip(c, other, MAIN, -1), "an irremovable occupant");
    let mut g = Game::new();
    let c = g.stranger();
    let shield = g.loose("shield");
    assert!(g.equip(c, shield, OFF_HAND, -1));
    g.data(shield).irremovable = true;
    let greatsword = g.loose("greatsword");
    assert!(
        !g.equip(c, greatsword, MAIN, -1),
        "a two-hander against an irremovable off hand"
    );
    let boots = g.loose("boots");
    g.data(boots).damaged = true;
    assert!(!g.equip(c, boots, BOOTS, -1), "a damaged item cannot be used");

    let mut g = Game::new();
    let c = g.stranger();
    g.call(c, SET_MAX_INVENTORY_SIZE, &[I(1), O(c)]);
    g.create("robe", c, 1);
    let shield = g.loose("shield");
    assert!(g.equip(c, shield, OFF_HAND, -1));
    let greatsword = g.loose("greatsword");
    assert!(g.equip(c, greatsword, MAIN, -1));
    assert_eq!(g.slot(c, OFF_HAND), None);
    assert!(
        g.w.backpack(c).contains(&shield),
        "the off hand put out, into a full backpack"
    );
    let second = g.loose("shield");
    assert!(g.equip(c, second, OFF_HAND, -1));
    assert_eq!(g.slot(c, MAIN), None);
    assert!(
        g.w.backpack(c).contains(&greatsword),
        "the two-handed main hand put out"
    );
}

/// Property 8: A weapon-set switch: the scripts hear UNEQUIP for each old hand item, then EQUIP for each new one, GetActiveWeaponSet
/// answering the old set throughout; only the slots 0, 1 and 2 change; no made ammunition is made or destroyed during it
/// (`SwitchToSet` 0x007977D0, the set written at 0x00797A79, 0x006A0780).
#[test]
fn a_weapon_set_switch_unequips_the_old_hands_then_equips_the_new() {
    let mut g = Game::new();
    let c = g.stranger();
    let (sword, shield, boots) = (g.loose("sword"), g.loose("shield"), g.loose("boots"));
    assert!(g.equip(c, sword, MAIN, -1) && g.equip(c, shield, OFF_HAND, -1) && g.equip(c, boots, BOOTS, -1));
    let bow = g.loose("bow");
    assert!(g.equip(c, bow, MAIN, 1));
    let made =
        g.w.get(c)
            .unwrap()
            .weapon_sets
            .get(&(1, AMMO))
            .copied()
            .expect("the stowed bow's made arrows");
    g.take_log();
    g.call(c, SWITCH_WEAPON_SET, &[O(c), I(1)]);
    let told: Vec<(i32, i32, u32, i32)> = g
        .take_log()
        .into_iter()
        .map(|h| (h.event, h.int0, h.object, h.active_set))
        .collect();
    assert_eq!(
        told,
        [
            (UNEQUIP, MAIN, sword, 0),
            (UNEQUIP, OFF_HAND, shield, 0),
            (EQUIP, MAIN, bow, 0)
        ]
    );
    assert_eq!(g.call(c, GET_ACTIVE_WEAPON_SET, &[O(c)]), [I(1)]);
    assert_eq!(
        (g.slot(c, MAIN), g.slot(c, AMMO), g.slot(c, BOOTS)),
        (Some(bow), Some(made), Some(boots))
    );
    assert!(g.data(made).made, "the same made arrows, brought over");
    g.call(c, SWITCH_WEAPON_SET, &[O(c), I(0)]);
    assert!(!g.gone(made), "not destroyed by the switch back");
    assert_eq!(g.slot(c, MAIN), Some(sword));
}

/// Property 9: A launcher in a set's main hand has ammunition of its kind in slot 2: made arrows, not droppable, raising no
/// event, destroyed (not packed) when the launcher comes off (0x00797D10, `MakeAmmunition` 0x006A0750, `DestroyMadeAmmo`
/// 0x006A5CD0, 0x0076316E).
#[test]
fn a_launcher_has_made_ammunition_that_leaves_with_it() {
    let mut g = Game::new();
    let c = g.stranger();
    let bow = g.loose("bow");
    assert!(g.equip(c, bow, MAIN, -1));
    let made = g.slot(c, AMMO).expect("made arrows");
    let data = g.data(made).clone();
    assert!(data.made && !data.droppable);
    assert_eq!(
        g.take_log().iter().map(|h| h.object).collect::<Vec<_>>(),
        [bow],
        "no event for the made arrows"
    );
    assert!(g.call(c, UNEQUIP_ITEM, &[O(c), O(bow)]) == [I(1)]);
    assert!(g.gone(made));
    assert!(!g.w.backpack(c).contains(&made));
}

/// Property 10: An item's cost per unit is its base cost times its material's CostMultiplier, truncated, plus each property's
/// BaseCost times its power; it is counted again when the material changes, and not when a property is added or the stack
/// changes (`CCItem::RecalculateCost` 0x00755430 and its callers).
#[test]
fn an_items_cost_follows_its_material_and_not_a_property_added_later() {
    let mut g = Game::new();
    let lower = |c: &str| c.to_ascii_lowercase();
    g.data
        .floats
        .insert((super::MATERIAL_RULES, lower("CostMultiplier"), 2), 1.5);
    g.data
        .ints
        .insert((super::ITEM_PROPERTIES, lower("BaseCost"), 1002), 10);
    g.data
        .ints
        .insert((super::ITEM_PROPERTIES, lower("BaseCost"), 4001), 1000);
    g.data.items.insert(
        "priced".into(),
        super::ItemTemplate {
            base_item: 2,
            material: 60,
            stack: 1,
            cost: 100,
            tag: "priced".into(),
            ability: -1,
            properties: vec![(1002, 2)],
            ..Default::default()
        },
    );
    let c = g.stranger();
    let item = g.create("priced", c, 1);
    let value = |g: &mut Game| g.call(c, GET_ITEM_VALUE, &[O(item)]);
    assert_eq!(value(&mut g), [I(150 + 20)]);
    g.call(c, ADD_ITEM_PROPERTY, &[O(item), I(4001), I(1)]);
    g.call(c, SET_ITEM_STACK_SIZE, &[O(item), I(3)]);
    assert_eq!(value(&mut g), [I(170)], "not counted again");
    g.call(c, SET_ITEM_MATERIAL_TYPE, &[O(item), I(82)]);
    assert_eq!(value(&mut g), [I(100 + 20 + 1000)], "a material with no multiplier: 1");
}

/// Property 11: A load puts an item back under the flag 0x40, with no event and no newly-acquired mark; the store mark is not saved,
/// and the saved cost is kept (`ItemLocation::LoadItemList` 0x007626C0, `CCItem::LoadFromStruct` 0x00758340).
#[test]
fn a_loaded_item_is_put_back_silently_with_its_saved_cost() {
    let mut g = Game::new();
    let hero = g.w.hero();
    let saved = SavedItem {
        resref: "sword".into(),
        tag: "sword".into(),
        stack: 1,
        value: 77,
        ..Default::default()
    };
    let item = g.with(|f| restore_item(f, hero, &saved, Holding::Pack)).unwrap();
    let data = g.data(item).clone();
    assert!(!data.newly_acquired);
    assert_eq!(
        (data.store_mark, data.value),
        (crate::game::store::StoreMark::Unmarked, 77)
    );
    assert!(g.queued_added().is_empty());
    assert!(g.w.backpack(hero).contains(&item));
}

/// Property 12: A creature joining the party pool brings its items and money into the party's inventory with no events; what does
/// not fit is deleted (0x006A8C10, 0x006A29A0).
#[test]
fn a_creature_joining_the_pool_brings_its_items_and_money_silently() {
    let mut g = Game::new();
    let hero = g.w.hero();
    let party = g.w.party();
    let follower = g.stranger();
    let (sword, shield) = (g.create("sword", follower, 1), g.create("shield", follower, 1));
    g.call(hero, SET_CREATURE_MONEY, &[I(50), O(follower), I(0)]);
    let money = g.w.money(hero);
    let room = g.w.backpack_entries(party) as i32 + 1;
    g.w.get_mut(party)
        .unwrap()
        .state
        .insert(super::list_item_location::MAX_SLOTS, room);
    let inventory_events = |g: &Game| {
        let pending = g.w.pending_events();
        pending
            .iter()
            .filter(|(_, q)| [ADDED, REMOVED].contains(&q.event.kind))
            .count()
    };
    let events = inventory_events(&g);
    g.call(hero, SET_FOLLOWER_STATE, &[O(follower), I(1)]);
    assert_eq!(g.w.money(hero), money + 50);
    assert!(g.w.backpack(party).contains(&sword));
    assert!(!g.w.backpack(party).contains(&shield), "what does not fit is deleted");
    assert_eq!(inventory_events(&g), events, "no events");
}
