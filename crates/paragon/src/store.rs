//! A store's trade (#148): what the engine's `Store` does with the store screen's BuyItemMessage and SellItemMessage, over
//! the script world's items and the party's purse. lib-agent-2's reading of the store in the GOG exe (DAOLib
//! dev/script_commands/stores.md, all checked in the disassembly):
//!
//! - An item's value is its own (`GetItemValue`, the template's Cost); its trade state is 0, 1 bought from a store, or 2
//!   sold to one (item +0x5C0), kept on the item, not per store.
//! - The store pays `trunc(pct / 100 * value) * max(n, 1)`, pct its MarkUp where the item was bought from a store, else its
//!   MarkDown (0x007EB6F0); it charges the same with MarkDown where the item was sold to a store, else MarkUp (0x007EB770).
//!   No skill or attribute enters either.
//! - It buys (0x007EBD00) an item whose base item is not in WillNotBuy, or (only where WillNotBuy is empty) is in a
//!   non-empty WillOnlyBuy, for a total within its money and its MaxBuyPrice (-1 for no limit in either).
//! - Selling (0x007EC2C0) moves the item into the store, state 0 if it was 1 else 2, the store's money down by the price,
//!   the seller's purse up. Buying (0x007ECF00) is refused for a price over the purse; the item's infinite flag is cleared
//!   and its state is 0 if it was 2 else 1, the store's money up, the purse down; an item the buyer cannot take goes back.
//!
//! Inferred here: a part of a stack is sold or bought as a new stack of the template's (the exe's split is not read); an
//! infinite item is bought as a copy, the store keeping its own (the exe "destroys an infinite-stack copy" where it cannot
//! be placed, so it buys a copy); WillNotBuy and WillOnlyBuy are not read from the templates yet (none of the camp's or
//! Lothering's stores has either).

use paragon_script::{Functions, ObjectType, World};

/// An item a store holds in infinite supply (the template's `Infinite`, item +0x650).
pub const INFINITE: &str = "store_infinite";
/// An item's trade state (item +0x5C0): 0 none, 1 bought from a store, 2 sold to one.
pub const TRADE: &str = "store_trade";

fn state(world: &World, o: u32, key: &str, default: i32) -> i32 {
    world.get(o).and_then(|o| o.state.get(key).copied()).unwrap_or(default)
}

/// The store's mark-up and mark-down, in percent.
pub fn marks(world: &World, store: u32) -> (i32, i32) {
    (
        state(world, store, "store_markup", 100),
        state(world, store, "store_markdown", 100),
    )
}

fn value(world: &World, item: u32) -> i32 {
    world.get(item).and_then(|o| o.item.as_ref()).map_or(0, |i| i.value)
}

fn total(pct: i32, value: i32, n: i32) -> i32 {
    ((f64::from(pct) / 100.0 * f64::from(value)) as i32).saturating_mul(n.max(1))
}

/// What the store pays for `n` of the item (0x007EB6F0).
pub fn pays(world: &World, store: u32, item: u32, n: i32) -> i32 {
    let (up, down) = marks(world, store);
    let pct = if state(world, item, TRADE, 0) == 1 { up } else { down };
    total(pct, value(world, item), n)
}

/// What the store charges for `n` of the item (0x007EB770).
pub fn charges(world: &World, store: u32, item: u32, n: i32) -> i32 {
    let (up, down) = marks(world, store);
    let pct = if state(world, item, TRADE, 0) == 2 { down } else { up };
    total(pct, value(world, item), n)
}

/// The party's purse, in copper.
pub fn money(world: &World) -> i32 {
    state(world, world.party(), "money", 0)
}

fn add_money(world: &mut World, by: i32) {
    let party = world.party();
    if let Some(p) = world.get_mut(party) {
        let v = p.state.get("money").copied().unwrap_or(0).saturating_add(by);
        p.state.insert("money", v.max(0));
    }
}

fn add_store_money(world: &mut World, store: u32, by: i32) {
    if let Some(s) = world.get_mut(store)
        && let Some(m) = s.state.get("store_money").copied().filter(|m| *m != -1)
    {
        s.state.insert("store_money", m.saturating_add(by));
    }
}

fn stack(world: &World, item: u32) -> i32 {
    world
        .get(item)
        .and_then(|o| o.item.as_ref())
        .map_or(1, |i| i.stack.max(1))
}

/// `n` of the item where it is, as an item of its own: the item itself for all of it, else a new stack of its template's
/// made beside it, the item's stack the less.
fn part(f: &mut Functions<'_>, item: u32, n: i32) -> Option<u32> {
    let have = stack(f.world, item);
    if n >= have {
        return Some(item);
    }
    let o = f.world.get(item)?;
    let (resref, holder) = (o.resref.clone(), o.item.as_ref()?.owner);
    // A pool member's backpack is the party's.
    let holder = if f.world.get(holder).is_some_and(|h| h.kind == ObjectType::Creature) {
        paragon_script::controlled(f.world)
    } else {
        holder
    };
    let made = paragon_script::create_items_in(f, holder, &resref, n);
    if made == paragon_script::OBJECT_INVALID {
        return None;
    }
    if let Some(i) = f.world.get_mut(item).and_then(|o| o.item.as_mut()) {
        i.stack -= n;
    }
    let trade = state(f.world, item, TRADE, 0);
    if let Some(o) = f.world.get_mut(made) {
        o.state.insert(TRADE, trade);
    }
    Some(made)
}

/// Why a trade was refused.
#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    NotAStore,
    NotHeld,
    TooDear,
    WillNotBuy,
    NoRoom,
}

/// The party sells `n` of an item to the store (SellItemMessage): the price paid.
pub fn sell(f: &mut Functions<'_>, store: u32, item: u32, n: i32) -> Result<i32, Refused> {
    if f.world.get(store).is_none_or(|s| s.kind != ObjectType::Store) {
        return Err(Refused::NotAStore);
    }
    let held = f.world.get(item).and_then(|o| o.item.as_ref()).map(|i| i.owner);
    if held.is_none() || held == Some(store) {
        return Err(Refused::NotHeld);
    }
    let n = n.clamp(1, stack(f.world, item));
    let price = pays(f.world, store, item, n);
    let (money, most) = (
        state(f.world, store, "store_money", -1),
        state(f.world, store, "store_max_buy_price", -1),
    );
    if (money != -1 && price > money) || (most != -1 && price > most) {
        return Err(Refused::WillNotBuy);
    }
    let sold = part(f, item, n).ok_or(Refused::NotHeld)?;
    let was = state(f.world, sold, TRADE, 0);
    if paragon_script::container_acquire_item(f, store, sold).moved.is_empty() {
        return Err(Refused::NoRoom);
    }
    // (A stack merged into one of the store's is gone; the state is on what remains.)
    if let Some(o) = f.world.get_mut(sold) {
        o.state.insert(TRADE, if was == 1 { 0 } else { 2 });
    }
    add_store_money(f.world, store, -price);
    add_money(f.world, price);
    Ok(price)
}

/// The buyer buys `n` of an item from the store (BuyItemMessage): the price charged.
pub fn buy(f: &mut Functions<'_>, store: u32, buyer: u32, item: u32, n: i32) -> Result<i32, Refused> {
    if f.world.get(store).is_none_or(|s| s.kind != ObjectType::Store) {
        return Err(Refused::NotAStore);
    }
    if f.world.get(item).and_then(|o| o.item.as_ref()).map(|i| i.owner) != Some(store) {
        return Err(Refused::NotHeld);
    }
    let infinite = state(f.world, item, INFINITE, 0) != 0;
    let n = if infinite {
        n.max(1)
    } else {
        n.clamp(1, stack(f.world, item))
    };
    let price = charges(f.world, store, item, n);
    if price > money(f.world) {
        return Err(Refused::TooDear);
    }
    let was = state(f.world, item, TRADE, 0);
    let bought = if infinite {
        let resref = f.world.get(item).map(|o| o.resref.clone()).unwrap_or_default();
        let made = paragon_script::create_items_in(f, store, &resref, n);
        (made != paragon_script::OBJECT_INVALID).then_some(made)
    } else {
        part(f, item, n)
    }
    .ok_or(Refused::NotHeld)?;
    if let Some(o) = f.world.get_mut(bought) {
        o.state.remove(INFINITE);
    }
    if paragon_script::acquire_item(f, buyer, bought).moved.is_empty() {
        // Back to the store: a copy made for an infinite item is destroyed, a part merged back.
        if infinite {
            paragon_script::destroy_item(f, bought);
        } else if bought != item {
            let back = stack(f.world, bought);
            paragon_script::destroy_item(f, bought);
            if let Some(i) = f.world.get_mut(item).and_then(|o| o.item.as_mut()) {
                i.stack += back;
            }
        }
        return Err(Refused::NoRoom);
    }
    if let Some(o) = f.world.get_mut(bought) {
        o.state.insert(TRADE, if was == 2 { 0 } else { 1 });
    }
    add_store_money(f.world, store, price);
    add_money(f.world, -price);
    Ok(price)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prices_follow_the_trade_state() {
        let mut w = World::default();
        let store = w.add(ObjectType::Store, "store", "store", w.module(), [0.0; 3]);
        if let Some(s) = w.get_mut(store) {
            s.state.insert("store_markup", 150);
            s.state.insert("store_markdown", 25);
        }
        // trunc(1.5 * 7) * 3 and trunc(0.25 * 7) * 3.
        assert_eq!(total(150, 7, 3), 30);
        assert_eq!(total(25, 7, 3), 3);
        assert_eq!(total(25, 7, 0), 1);
        assert_eq!(marks(&w, store), (150, 25));
    }
}
