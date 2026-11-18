//! The items' requirements: the inventory. What a holder's list does with an item that arrives, leaves or is counted
//! (`ListItemLocation` 0x007CA5E0..0x007CAC30, `ItemLocation::Add` 0x00762240 and `Remove` 0x007619E0, `Inventory` 0x0073F600
//! and its `RemoveByTag` 0x00740430, `MoveItemTo` 0x00762990), who is told (`RaiseInventoryAddedEvent` 0x00763100, the party's
//! `OnItemAdded` 0x006313A0 and `OnItemRemoved` 0x00631470), what a script reads and does through the inventory's commands
//! (`CountItemsByTag` 0x00666210, `MoveItem` 0x00665EF0, `SetMaxInventorySize` 0x0066C340, `StorePartyInventory` 0x00665CF0 and
//! the rest), and the purse (`Money` 0x007C9F50..0x007CA240). The mechanisms are the files beside: `list`, `removal`, `events`,
//! `script`, `storing` and `purse`. A copper arriving in a party member's inventory, a recipe item and the way alike entries
//! merge are loot.rs's.

use super::*;
use crate::game::items::inventory::NO_ITEM_LIMIT;
use crate::game::items::{NO_ALERT, NO_CAN_ADD, NO_MERGE, NO_WRAPPER_CHECK};
use crate::game::party::stored_items::StoredItem;
use crate::scripting::commands::names::{
    COUNT_ITEMS_BY_TAG, GET_ITEMS_IN_INVENTORY, HAS_ABILITY, INT_TO_STRING, PRINT_STRING, REMOVE_ITEM,
    REMOVE_ITEMS_BY_TAG, SET_ITEM_ABILITY_ID, SET_ITEM_IRREMOVABLE,
};

mod events;
mod list;
mod purse;
mod removal;
mod script;
mod storing;

// Fixtures

/// bitm_base's StackSize of the arrows in the test tables (`Tables::new`).
const ARROWS_STACK: i32 = 99;
/// An item ability, a row of abi_base.
const ABILITY: i32 = 20;
/// The set a follower's stored off-hand shield is put in.
const STORED_SET: i32 = 1;

/// The inventory events queued for `kind` (`ADDED` or `REMOVED`): (to whom, object 0, int 0), in the queue's order.
fn queued(g: &Game, kind: i32) -> Vec<(u32, u32, i32)> {
    g.w.pending_events()
        .into_iter()
        .filter(|(_, q)| q.event.kind == kind)
        .map(|(to, q)| (to, q.event.objects[0], q.event.ints[0]))
        .collect()
}

/// The queued INVENTORY_ADDED or INVENTORY_REMOVED events of `kind`: (to whom, creator, object 0, int 0).
fn raised(g: &Game, kind: i32) -> Vec<(u32, u32, u32, i32)> {
    g.w.pending_events()
        .into_iter()
        .filter(|(_, q)| q.event.kind == kind)
        .map(|(to, q)| (to, q.event.creator, q.event.objects[0], q.event.ints[0]))
        .collect()
}

/// What `o` holds in its one list, in order.
fn held(g: &Game, o: u32) -> Vec<u32> {
    g.w.get(o).unwrap().inventory.clone()
}

/// An item of `resref` that no one holds, its stack `stack`.
fn loose_stack(g: &mut Game, resref: &str, stack: i32) -> u32 {
    let item = g.loose(resref);
    g.data(item).stack = stack;
    item
}

/// An item that no one holds, of `ability`.
fn with_ability(g: &mut Game, ability: i32) -> u32 {
    let item = g.loose("sword");
    g.data(item).ability = ability;
    item
}

/// `item` added to `to` as a mover does, under the global item flags `bits`: whether the move was done.
fn moved(g: &mut Game, item: u32, to: u32, bits: u32) -> bool {
    g.with(|f| f.with_flags(bits, |f| f.move_into(item, to)))
}

/// A chest holding one stack of arrows of `stack` (made by CreateItemOnObject), and the stack.
fn chest_of_arrows(g: &mut Game, stack: i32) -> (u32, u32) {
    let chest = g.chest();
    let arrows = g.create("arrows", chest, stack);
    (chest, arrows)
}

/// An item of `resref` that no one holds, put in `to` with no event or room test.
fn put(g: &mut Game, resref: &str, stack: i32, to: u32) -> u32 {
    let item = loose_stack(g, resref, stack);
    assert!(moved(g, item, to, NO_CAN_ADD | NO_EVENTS | NO_MERGE));
    item
}

/// The controlled creature (the hero).
fn controlled(g: &Game) -> u32 {
    crate::game::party::selection::controlled(&g.w)
}

/// A holder of each kind that keeps items: a creature outside the party, the party, a placeable and a store.
fn holders(g: &mut Game) -> [(ObjectType, u32); 4] {
    let stranger = g.stranger();
    let party = g.w.party();
    let chest = g.chest();
    let shop = g.w.add(ObjectType::Store, "shop", "shop", g.area, Vec3::ZERO);
    [
        (ObjectType::Creature, stranger),
        (ObjectType::Party, party),
        (ObjectType::Placeable, chest),
        (ObjectType::Store, shop),
    ]
}

/// What CountItemsByTag(`of`, `tag`) answers.
fn count(g: &mut Game, caller: u32, of: u32, tag: &str) -> Vec<Value> {
    g.call(caller, COUNT_ITEMS_BY_TAG, &[O(of), s(tag)])
}

/// "rec": prints whether its owner has `ABILITY`.
struct Recorder(std::sync::Arc<crate::scripting::machine::Script>);

impl crate::scripting::events::Scripts for Recorder {
    fn load(&mut self, name: &str) -> Option<std::sync::Arc<crate::scripting::machine::Script>> {
        (name == "rec").then(|| self.0.clone())
    }
}

fn ability_recorder() -> Recorder {
    use crate::scripting::machine::{Op, Script};
    let print = [
        Op::Action {
            command: INT_TO_STRING,
            args: 1,
        },
        Op::Action {
            command: PRINT_STRING,
            args: 2,
        },
    ];
    let mut ops = vec![
        Op::Const(I(0)),
        Op::Const(I(ABILITY)),
        Op::SelfObject,
        Op::Action {
            command: HAS_ABILITY,
            args: 2,
        },
    ];
    ops.extend(print);
    ops.push(Op::Retn);
    Recorder(std::sync::Arc::new(Script::assemble("rec", ops)))
}

/// The hero's backpack holding a sword and a shield, a plot robe beside them, boots worn, and a chest.
struct Party {
    g: Game,
    hero: u32,
    chest: u32,
    sword: u32,
    shield: u32,
    plot: u32,
    boots: u32,
}

fn party_scene() -> Party {
    let mut g = Game::new();
    let hero = g.w.hero();
    let chest = g.chest();
    let (sword, shield) = (g.create("sword", hero, 1), g.create("shield", hero, 1));
    let plot = g.create("robe", hero, 1);
    g.data(plot).plot = true;
    let boots = g.loose("boots");
    assert!(g.equip(hero, boots, BOOTS, -1));
    Party {
        g,
        hero,
        chest,
        sword,
        shield,
        plot,
        boots,
    }
}

/// A follower wearing a sword in the active set and a shield in set 1, carrying a robe, and a chest.
struct Follower {
    g: Game,
    c: u32,
    chest: u32,
    worn: u32,
    stored: u32,
    carried: u32,
}

fn follower_scene() -> Follower {
    let mut g = Game::new();
    let (c, chest) = (g.stranger(), g.chest());
    let (worn, stored) = (g.loose("sword"), g.loose("shield"));
    assert!(g.equip(c, worn, MAIN, -1));
    assert!(g.equip(c, stored, OFF_HAND, STORED_SET));
    let carried = g.create("robe", c, 1);
    Follower {
        g,
        c,
        chest,
        worn,
        stored,
        carried,
    }
}

fn sorted(mut v: Vec<u32>) -> Vec<u32> {
    v.sort_unstable();
    v
}

fn note(g: &Game, item: u32) -> Option<StoredItem> {
    g.w.party_state.stored_items.get(&item).copied()
}
