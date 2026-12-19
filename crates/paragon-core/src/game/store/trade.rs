//! The trade: the store screen's buy and sell messages, each an item and its price changing hands.
//!
//! The screen sends a creature (the buyer or the seller), an item and a count. A purchase, in order:
//! 1. a count of one, or an item that stacks, is one lot ([`buy_lot`]); a count of several items that do not stack
//!    (shown as one entry) is one lot of one for each item of the item's stacking group in the stock, until the count
//!    is met or one is refused, an item in endless supply giving the whole rest;
//! 2. a lot is priced for the count asked ([`Store::charges`](crate::game::store::Store::charges)) and refused if the
//!    buyer's purse is below the price;
//! 3. the count is taken off the stock ([`take`]: the whole item, or a part split off; an endless item always gives a
//!    part and stays), the part marked bought (or unmarked where it had been sold in this visit) and no longer endless;
//! 4. it is moved into the buyer's inventory (the party's for a member), merging onto a like stack, its owners told at
//!    once and no "items received" notice made; placed, the money changes hands; not placed, it goes back to the stock
//!    (an endless item's part is destroyed) and nothing else changes.
//!
//! A sale is the mirror: the store must take the item at the price
//! ([`Store::will_buy`](crate::game::store::Store::will_buy)) where a purchase asks the purse; the part is marked sold
//! (or unmarked where it had been bought in this visit) before it is placed, so that it merges only with what it is
//! alike; the walk for items that do not stack is over the item's own list; an item the stock cannot place goes back to
//! the seller.
//!
//! Neither asks where the item is: a store buys anything it is offered and sells anything it is asked for. What the
//! player can offer is the screen's (the party's backpack and the stock, `GUI::GUIStore::OnShow` 0x007296B0).
//!
//! The exe's: `Store::HandleMessage_BuyItemMessage` 0x007ED340 ([`buy`]), `Store::BuyItem` 0x007ECF00 ([`buy_lot`]),
//! `Store::HandleMessage_SellItemMessage` 0x007EC740 ([`sell`]), `Store::SellItem` 0x007EC2C0 ([`sell_lot`]). The
//! handlers answer a byte; here a trade answers the copper that changed hands, or why it stopped.

use super::{Refused, mark_of, set_mark};
use crate::game::Game;
use crate::game::combat::is_creature;
use crate::game::items::inventory;
use crate::game::items::inventory::ListItemLocation;
use crate::game::items::stacking;
use crate::game::items::{DELIVER_NOW, NO_ALERT};
use crate::world::World;
use crate::world::game::Data;

/// The global item flags a purchase runs under, from the take to the last move (`g_inventoryFlags |= 0x404`,
/// 0x007ECFA2): the owners' events delivered at once, and no "items received" notice.
const PURCHASE: u32 = DELIVER_NOW | NO_ALERT;
/// The flags a sale runs under (`|= 0x400`, 0x007EC33F): the owners' events delivered at once.
const SALE: u32 = DELIVER_NOW;

/// Outcome of a store purchase or sale ([`buy`] or [`sell`]).
///
/// Multi-item trades of non-stacking goods commit one lot at a time, so a request can commit several units before a
/// later lot stops with a refusal (`refused: Some(_)`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TradeOutcome {
    /// Units committed before the trade completed or stopped.
    pub count: i32,
    /// Total copper paid (purchase) or received (sale) for the committed units.
    pub copper: i32,
    /// Why the trade stopped, if a lot (or the whole request) was refused.
    pub refused: Option<Refused>,
}

impl TradeOutcome {
    pub const fn completed(count: i32, copper: i32) -> Self {
        Self {
            count,
            copper,
            refused: None,
        }
    }

    pub const fn stopped(count: i32, copper: i32, reason: Refused) -> Self {
        Self {
            count,
            copper,
            refused: Some(reason),
        }
    }

    pub const fn refused(reason: Refused) -> Self {
        Self::stopped(0, 0, reason)
    }

    pub const fn is_ok(self) -> bool {
        self.refused.is_none()
    }

    pub const fn is_err(self) -> bool {
        self.refused.is_some()
    }
}

/// Limit a positive quantity to what the store screen can select. The message handlers price
/// the requested count even when removal yields a smaller stack. Non-stacking goods instead
/// walk a group of separate objects, pricing each object individually.
pub fn selectable_count(game: &Game<'_>, item: u32, requested: i32) -> i32 {
    if let Some(data) = game.world.item(item)
        && !data.props.infinite
        && stacking::stacks(game.world, game.tables, item)
    {
        return requested.min(data.stack);
    }
    requested
}

/// A purchase selected by item ID. Only the named store's stock is selectable
/// (`GUIStore::OnShow` 0x007296B0). The message handler itself trusts the selection.
pub fn buy_selected(game: &mut Game<'_>, store: u32, buyer: u32, item: u32, requested: i32) -> TradeOutcome {
    if !game.world.backpack(store).contains(&item) {
        return TradeOutcome::refused(Refused::Missing);
    }
    let count = selectable_count(game, item, requested);
    buy(game, store, buyer, item, count)
}

/// A sale selected by item ID. Recheck the party's backpack view at each
/// selection (`GUIStore::OnShow` 0x007296B0). An earlier sale can have moved a whole group.
pub fn sell_selected(game: &mut Game<'_>, store: u32, seller: u32, item: u32, requested: i32) -> TradeOutcome {
    if !game
        .world
        .inventory_list(game.world.party(), inventory::InventoryList::Backpack)
        .any(|id| id == item)
    {
        return TradeOutcome::refused(Refused::Missing);
    }
    let count = selectable_count(game, item, requested);
    sell(game, store, seller, item, count)
}

/// The buyer buys `count` of an item from the store (the screen's BuyItemMessage): the units bought, copper paid, and
/// any refusal that ended the trade.
pub fn buy(game: &mut Game<'_>, store: u32, buyer: u32, item: u32, count: i32) -> TradeOutcome {
    if game.world.store(store).is_none() {
        return TradeOutcome::refused(Refused::NotAStore);
    }
    if !is_creature(game.world, buyer) || game.world.item(item).is_none() {
        return TradeOutcome::refused(Refused::Missing);
    }
    trade(game, store, buyer, item, count, TradeSide::Buy)
}

/// The seller sells `count` of an item to the store (the screen's SellItemMessage): the units sold, copper received,
/// and any refusal that ended the trade.
pub fn sell(game: &mut Game<'_>, store: u32, seller: u32, item: u32, count: i32) -> TradeOutcome {
    if game.world.store(store).is_none() {
        return TradeOutcome::refused(Refused::NotAStore);
    }
    let Some(holder) = game.world.item(item).map(|i| i.owner) else {
        return TradeOutcome::refused(Refused::Missing);
    };
    if !is_creature(game.world, seller) {
        return TradeOutcome::refused(Refused::Missing);
    }
    trade(game, store, seller, item, count, TradeSide::Sell { holder })
}

enum TradeSide {
    Buy,
    Sell { holder: u32 },
}

fn trade(game: &mut Game<'_>, store: u32, creature: u32, item: u32, count: i32, side: TradeSide) -> TradeOutcome {
    let lot = |game: &mut Game<'_>, item, count| match side {
        TradeSide::Buy => buy_lot(game, store, creature, item, count),
        TradeSide::Sell { .. } => sell_lot(game, store, creature, item, count),
    };
    if count < 2 || stacking::stacks(game.world, game.tables, item) {
        return match lot(game, item, count) {
            Ok((price, taken)) => TradeOutcome::completed(taken, price),
            Err(why) => TradeOutcome::refused(why),
        };
    }
    let holder = match side {
        TradeSide::Buy => store,
        TradeSide::Sell { holder } => holder,
    };
    let (mut units, mut copper) = (0, 0_i32);
    for one in same_group(game.world, game.tables, holder, item) {
        // An endless purchase supplies the rest one lot at a time (0x007ED4A4).
        let repeat = matches!(side, TradeSide::Buy) && game.world.item(one).is_some_and(|i| i.props.infinite);
        loop {
            let (price, _) = match lot(game, one, 1) {
                Ok(lot) => lot,
                Err(why) => return TradeOutcome::stopped(units, copper, why),
            };
            copper = copper.wrapping_add(price);
            // Each non-stackable lot counts as 1 item regardless of its `stack` field (0x007EC8A7, 0x007ED49E).
            units += 1;
            if units >= count {
                return TradeOutcome::completed(units, copper);
            }
            if !repeat {
                break;
            }
        }
    }
    TradeOutcome::completed(units, copper)
}

/// One purchase of `count` of one item (`Store::BuyItem` 0x007ECF00): returns `(price, taken_count)`.
fn buy_lot(game: &mut Game<'_>, store: u32, buyer: u32, item: u32, count: i32) -> Result<(i32, i32), Refused> {
    let price = super::charges(game.world, store, item, count);
    if price > game.world.money(buyer) {
        return Err(Refused::TooDear);
    }
    inventory::with_flags(game, PURCHASE, |game| {
        let mark = mark_of(game.world, item);
        let taken = take(game, item, count).ok_or(Refused::Missing)?;
        let taken_count = game.world.item(taken).map_or(0, |i| i.stack);
        if let Some(i) = game.world.item_mut(taken) {
            i.props.infinite = false;
        }
        set_mark(game.world, taken, mark.after_purchase());
        if inventory::move_whole_into(game, taken, buyer) {
            if let Some(s) = game.world.store_mut(store) {
                s.receive(price);
            }
            game.world.purse_add(buyer, price.wrapping_neg()); // `Money::Subtract` 0x007CA020
            return Ok((price, taken_count));
        }
        // No room (0x007ED0B8): the part of an endless item is destroyed; anything else goes back unchanged and merges
        // again.
        if game.world.item(item).is_some_and(|i| i.props.infinite) {
            inventory::for_script_destroy_object(game, taken, 0); // 0x007ED0D5
        } else {
            set_mark(game.world, taken, mark);
            inventory::move_into(game, taken, store);
        }
        Err(Refused::NoRoom)
    })
}

/// One sale of `count` of one item (`Store::SellItem` 0x007EC2C0): returns `(price, taken_count)`.
fn sell_lot(game: &mut Game<'_>, store: u32, seller: u32, item: u32, count: i32) -> Result<(i32, i32), Refused> {
    let price = super::pays(game.world, store, item, count);
    let base_item = game.world.item(item).map_or(0, |i| i.base_item);
    if !game.world.store(store).is_some_and(|s| s.will_buy(base_item, price)) {
        return Err(Refused::WillNotBuy);
    }
    inventory::with_flags(game, SALE, |game| {
        let mark = mark_of(game.world, item);
        let taken = take(game, item, count).ok_or(Refused::Missing)?;
        let taken_count = game.world.item(taken).map_or(0, |i| i.stack);
        set_mark(game.world, taken, mark.after_sale());
        if inventory::move_into(game, taken, store) {
            if let Some(s) = game.world.store_mut(store) {
                s.pay_out(price);
            }
            game.world.purse_add(seller, price); // `Money::Add` 0x007C9FE0
            return Ok((price, taken_count));
        }
        // Not placed (0x007EC454): back into the seller's inventory, then its mark as it was.
        inventory::move_into(game, taken, seller);
        set_mark(game.world, taken, mark);
        Err(Refused::NoRoom)
    })
}

/// `count` of an item taken out of wherever it is (`ItemLocation::RemoveItemFromItsLocation` 0x00763040): the whole
/// item, or a part split off as an item of its own (an endless item always gives a part); its owner
/// told. The item taken, out of every place; none where there is no item.
fn take(game: &mut Game<'_>, item: u32, count: i32) -> Option<u32> {
    inventory::take_count(game, item, count)?.0
}

/// The items of the list `item` is in at `holder` whose stacking group is the item's, the item among them, in list
/// order: what the handlers walk for a count of items that do not stack. A copy of the list, so the trades do not move
/// it (the location's iterator copies its array: `ListItemLocation::CreateIterator` 0x007CA500, `ArrayItemIteratorImpl`
/// 0x007644A0).
fn same_group(world: &World, tables: &dyn Data, holder: u32, item: u32) -> Vec<u32> {
    let group = |i: u32| world.item(i).map(|d| d.props.stacking_group);
    let wanted = group(item);
    ListItemLocation::of(stacking::records(world, tables), holder, item)
        .iter()
        .filter(|&i| group(i) == wanted)
        .collect()
}
