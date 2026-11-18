//! The store's requirements (the store as the exe has it, GOG 1.05), each the description of the one test that checks
//! it, a file a mechanism under `contract_tests/`: the prices and what the store buys, a purchase, a sale, the visit, and
//! the store's records (the script commands, the save, the load). A test trades as the screen's messages do ([`buy`],
//! [`sell`], [`close`]) or as a script does, and reads what a script, the player, the interface or a save is given.
//!
//! Each requirement is one sentence, `[scope] [condition] the <component> shall <timing> <response>.`, with the exe
//! functions it stands for in brackets at its end; its variations are the test's named cases. A price is an integer and
//! the rest are memberships and counts, so every requirement here is exact. The area's open list is the items' contract
//! file's head (crates/core/src/game/items/contract_tests.rs).

use super::visit::{close, open};
use super::*;
use crate::game::items::contract_tests::{Scene, scene, stock_of};

mod buy;
mod prices;
mod records;
mod sell;
mod visit;

/// The sword's cost (the items bench's `StoreTables`): 7, it stacks with nothing; the arrows cost 11 and stack to 99; the
/// potion costs 100.
const SWORD_COST: i32 = 7;
/// The template's percentages unless a test sets them (the items bench's `stock_of`): MarkUp 150, MarkDown 25. So the
/// store charges 10 for a sword, 16 an arrow and 150 a potion, and pays 1 for a sword and 2 an arrow.
const SWORD_CHARGED: i32 = 10;
const ARROW_CHARGED: i32 = 16;
const POTION_CHARGED: i32 = 150;
/// The hero's purse in every scene (the items bench's `scene`).
const PURSE: i32 = 1000;
/// The size of a backpack, so a pack of this many swords is full.
const FULL: usize = crate::game::items::loot::BACKPACK_MAX;

fn mark(s: &Scene, item: u32) -> StoreMark {
    mark_of(&s.b.w, item)
}

/// An item's stack, 1 for one of no stack.
fn stack(s: &Scene, item: u32) -> i32 {
    s.b.w
        .get(item)
        .and_then(|o| o.item.as_ref())
        .map_or(1, |i| i.stack.max(1))
}

fn owner_of(s: &Scene, item: u32) -> u32 {
    s.b.w.get(item).unwrap().item.as_ref().unwrap().owner
}

/// A separate stack made in `to`, under the no-merge flag, so it joins no stack already there.
fn make(s: &mut Scene, resref: &str, to: u32, n: i32) -> u32 {
    s.b.with(|f| {
        crate::game::items::inventory::with_flags(&mut f.game, crate::game::items::NO_MERGE, |f| {
            crate::game::items::inventory::create_items(f, resref, to, n, "", true)
        })
    })
}

/// `n` items of `resref` made in `who`'s backpack.
fn give(s: &mut Scene, resref: &str, who: u32, n: i32) -> u32 {
    s.b.with(|f| crate::game::items::inventory::create_items(&mut f.game, resref, who, n, "", true))
}

/// The hero's backpack filled with swords.
fn fill_pack(s: &mut Scene) {
    let hero = s.hero;
    for _ in 0..FULL {
        give(s, "sword", hero, 1);
    }
}

/// The stock given stacking groups (+0x600), in list order.
fn grouped(s: &mut Scene, groups: &[f32]) -> Vec<u32> {
    let items = s.b.w.backpack(s.store).to_vec();
    for (i, g) in items.iter().zip(groups) {
        s.b.w.get_mut(*i).unwrap().item.as_mut().unwrap().props.stacking_group = *g;
    }
    items
}

/// Swords made in `who`'s backpack in order, each in the stacking group given.
fn swords(s: &mut Scene, who: u32, groups: &[f32]) -> Vec<u32> {
    groups
        .iter()
        .map(|g| {
            let sword = give(s, "sword", who, 1);
            s.b.w
                .get_mut(sword)
                .unwrap()
                .item
                .as_mut()
                .unwrap()
                .props
                .stacking_group = *g;
            sword
        })
        .collect()
}

/// A store paying an item's value (MarkDown 100), with the money given, and nothing in stock.
fn paying_store(gold: i32) -> Scene {
    scene(stock_of(&[], |d| {
        d.markdown = Some(100);
        d.money = Some(gold);
    }))
}

/// The ids sorted, for a membership whose order is the buyer's pack's own rule.
fn sorted(mut ids: Vec<u32>) -> Vec<u32> {
    ids.sort_unstable();
    ids
}
