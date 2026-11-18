//! The trade: the store screen's buy and sell messages, each an item and its price changing hands.
//!
//! The screen sends a creature (the buyer or the seller), an item and a count. A purchase, in order:
//! 1. a count of one, or an item that stacks, is one lot ([`buy_lot`]); a count of several items that do not stack (shown as
//!    one entry) is one lot of one for each item of the item's stacking group in the stock, until the count is met or one
//!    is refused, an item in endless supply giving the whole rest;
//! 2. a lot is priced for the count asked ([`Store::charges`](crate::game::store::Store::charges)) and refused if the buyer's purse is below the price;
//! 3. the count is taken off the stock ([`take`]: the whole item, or a part split off; an endless item always gives a part
//!    and stays), the part marked bought (or unmarked where it had been sold in this visit) and no longer endless;
//! 4. it is moved into the buyer's inventory (the party's for a member), merging onto a like stack, its owners told at once
//!    and no "items received" notice made; placed, the money changes hands; not placed, it goes back to the stock (an
//!    endless item's part is destroyed) and nothing else changes.
//!
//! A sale is the mirror: the store must take the item at the price ([`Store::will_buy`](crate::game::store::Store::will_buy)) where a purchase asks the purse; the
//! part is marked sold (or unmarked where it had been bought in this visit) before it is placed, so that it merges only
//! with what it is alike; the walk for items that do not stack is over the item's own list; an item the stock cannot place
//! goes back to the seller.
//!
//! Neither asks where the item is: a store buys anything it is offered and sells anything it is asked for. What the player
//! can offer is the screen's (the party's backpack and the stock, `GUI::GUIStore::OnShow` 0x007296B0).
//!
//! The exe's: `Store::HandleMessage_BuyItemMessage` 0x007ED340 ([`buy`]), `Store::BuyItem` 0x007ECF00 ([`buy_lot`]),
//! `Store::HandleMessage_SellItemMessage` 0x007EC740 ([`sell`]), `Store::SellItem` 0x007EC2C0 ([`sell_lot`]). The handlers
//! answer a byte; here a trade answers the copper that changed hands, or why it stopped.

use super::{Refused, get, get_mut, mark_of, set_mark};
use crate::game::Game;
use crate::game::items::inventory::ListItemLocation;
use crate::game::items::stacking::Removal;
use crate::game::items::{DELIVER_NOW, NO_ALERT};
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

/// The global item flags a purchase runs under, from the take to the last move (`g_inventoryFlags |= 0x404`, 0x007ECFA2):
/// the owners' events delivered at once, and no "items received" notice.
const PURCHASE: u32 = DELIVER_NOW | NO_ALERT;
/// The flags a sale runs under (`|= 0x400`, 0x007EC33F): the owners' events delivered at once.
const SALE: u32 = DELIVER_NOW;

/// The buyer buys `count` of an item from the store (the screen's BuyItemMessage): the copper paid.
pub fn buy(game: &mut Game<'_>, store: u32, buyer: u32, item: u32, count: i32) -> Result<i32, Refused> {
    if get(game.world, store).is_none() {
        return Err(Refused::NotAStore);
    }
    if !is_creature(game.world, buyer) || crate::game::items::inventory::item(game.world, item).is_none() {
        return Err(Refused::Missing);
    }
    if count < 2 || crate::game::items::stacking::stacks(game.world, game.tables(), item) {
        return buy_lot(game, store, buyer, item, count);
    }
    let (mut paid, mut bought) = (0, 0);
    for one in same_group(game.world, game.tables(), store, item) {
        if crate::game::items::inventory::item(game.world, one).is_some_and(|i| i.props.infinite) {
            // An endless item gives the whole rest, one at a time (0x007ED4A4), and ends the walk.
            while bought < count {
                paid += buy_lot(game, store, buyer, one, 1)?;
                bought += 1;
            }
            return Ok(paid);
        }
        paid += buy_lot(game, store, buyer, one, 1)?;
        bought += 1;
        if bought >= count {
            break;
        }
    }
    Ok(paid)
}

/// The seller sells `count` of an item to the store (the screen's SellItemMessage): the copper received.
pub fn sell(game: &mut Game<'_>, store: u32, seller: u32, item: u32, count: i32) -> Result<i32, Refused> {
    if get(game.world, store).is_none() {
        return Err(Refused::NotAStore);
    }
    let Some(holder) = crate::game::items::inventory::item(game.world, item).map(|i| i.owner) else {
        return Err(Refused::Missing);
    };
    if !is_creature(game.world, seller) {
        return Err(Refused::Missing);
    }
    if count < 2 || crate::game::items::stacking::stacks(game.world, game.tables(), item) {
        return sell_lot(game, store, seller, item, count);
    }
    let (mut received, mut sold) = (0, 0);
    for one in same_group(game.world, game.tables(), holder, item) {
        received += sell_lot(game, store, seller, one, 1)?;
        sold += 1;
        if sold >= count {
            break;
        }
    }
    Ok(received)
}

/// One purchase of `count` of one item (`Store::BuyItem` 0x007ECF00).
fn buy_lot(game: &mut Game<'_>, store: u32, buyer: u32, item: u32, count: i32) -> Result<i32, Refused> {
    let price = super::charges(game.world, store, item, count);
    if price > game.world.money(buyer) {
        return Err(Refused::TooDear);
    }
    crate::game::items::inventory::with_flags(game, PURCHASE, |game| {
        let mark = mark_of(game.world, item);
        let taken = take(game, item, count).ok_or(Refused::Missing)?;
        if let Some(i) = crate::game::items::inventory::item_mut(game.world, taken) {
            i.props.infinite = false;
        }
        set_mark(game.world, taken, mark.after_purchase());
        if crate::game::items::inventory::move_into(game, taken, buyer) {
            if let Some(s) = get_mut(game.world, store) {
                s.receive(price);
            }
            game.world.purse_add(buyer, price.wrapping_neg()); // `Money::Subtract` 0x007CA020
            return Ok(price);
        }
        // No room (0x007ED0B8): the part of an endless item is destroyed; anything else goes back unchanged and merges again.
        if crate::game::items::inventory::item(game.world, item).is_some_and(|i| i.props.infinite) {
            crate::game::items::inventory::remove_and_destroy(game, taken);
        } else {
            set_mark(game.world, taken, mark);
            crate::game::items::inventory::move_into(game, taken, store);
        }
        Err(Refused::NoRoom)
    })
}

/// One sale of `count` of one item (`Store::SellItem` 0x007EC2C0).
fn sell_lot(game: &mut Game<'_>, store: u32, seller: u32, item: u32, count: i32) -> Result<i32, Refused> {
    let price = super::pays(game.world, store, item, count);
    let base_item = crate::game::items::inventory::item(game.world, item).map_or(0, |i| i.base_item);
    if !get(game.world, store).is_some_and(|s| s.will_buy(base_item, price)) {
        return Err(Refused::WillNotBuy);
    }
    crate::game::items::inventory::with_flags(game, SALE, |game| {
        let mark = mark_of(game.world, item);
        let taken = take(game, item, count).ok_or(Refused::Missing)?;
        set_mark(game.world, taken, mark.after_sale());
        if crate::game::items::inventory::move_into(game, taken, store) {
            if let Some(s) = get_mut(game.world, store) {
                s.pay_out(price);
            }
            game.world.purse_add(seller, price); // `Money::Add` 0x007C9FE0
            return Ok(price);
        }
        // Not placed (0x007EC454): back into the seller's inventory, then its mark as it was.
        crate::game::items::inventory::move_into(game, taken, seller);
        set_mark(game.world, taken, mark);
        Err(Refused::NoRoom)
    })
}

/// `count` of an item taken out of wherever it is (`ItemLocation::RemoveItemFromItsLocation` 0x00763040): the whole item,
/// or a part split off as an item of its own ([`Removal::of`]: an endless item always gives a part); its owner told. The
/// item taken, out of every place; none where there is no item.
fn take(game: &mut Game<'_>, item: u32, count: i32) -> Option<u32> {
    let (stack, infinite) =
        crate::game::items::inventory::item(game.world, item).map(|i| (i.stack, i.props.infinite))?;
    let taken = match Removal::of(stack, infinite, count) {
        Removal::Part(n) => crate::game::items::stacking::split_off(game, item, n)?,
        Removal::Whole => item,
    };
    crate::game::items::inventory::take_item(game, taken);
    Some(taken)
}

/// The items of the list `item` is in at `holder` whose stacking group is the item's, the item among them, in list order:
/// what the handlers walk for a count of items that do not stack. A copy of the list, so the trades do not move it (the
/// location's iterator copies its array: `ListItemLocation::CreateIterator` 0x007CA500, `ArrayItemIteratorImpl` 0x007644A0).
fn same_group(world: &World, tables: &dyn Data, holder: u32, item: u32) -> Vec<u32> {
    let group = |i: u32| crate::game::items::inventory::item(world, i).map(|d| d.props.stacking_group);
    let wanted = group(item);
    ListItemLocation::of(crate::game::items::stacking::records(world, tables), holder, item)
        .entries()
        .into_iter()
        .filter(|&i| group(i) == wanted)
        .collect()
}

fn is_creature(world: &World, id: u32) -> bool {
    world.get(id).is_some_and(|o| o.kind == ObjectType::Creature)
}
