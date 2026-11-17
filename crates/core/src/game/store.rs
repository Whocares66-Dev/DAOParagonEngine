//! A store's trade (#148): what the engine's `Store` does with the store screen's BuyItemMessage and SellItemMessage, over
//! the script world's items and the party's purse. The screen (the host's gui_store.rs) only sends the messages; every
//! rule is here. lib-agent-2's reading of the store in the GOG exe (DAOLib dev/script_commands/stores.md, all checked in
//! the disassembly unless marked):
//!
//! - An item's value is its own (`GetItemValue`, the item's `ItemCost`, +0x5A8, which a save keeps: SAVE_WRITER.md, "Item");
//!   its trade state is 0, 1 bought from a store, or 2 sold to one (item +0x5C0), kept on the item, not per store, and not
//!   saved (the item writer has no field for it), so a load puts every state back to 0.
//! - The store pays `trunc(pct / 100 * value) * max(n, 1)`, pct its MarkUp where the item was bought from a store, else its
//!   MarkDown (0x007EB6F0); it charges the same with MarkDown where the item was sold to a store, else MarkUp (0x007EB770).
//!   **No skill, attribute, relationship, material or theft enters either price**: the terms are the item's value, the
//!   two percentages and n (persuasion and coercion have no native effect on prices; haggling is a script setting MarkUp
//!   or MarkDown, as den200pt_generic's discount does, or opening another store). materialtypes.gda has no cost column
//!   and a stolen item carries no flag the price reads (the item's `Stealable` is the pickpocket's).
//! - It buys (0x007EBD00) an item whose base item is not in WillNotBuy, or (only where WillNotBuy is empty) is in a
//!   non-empty WillOnlyBuy, for a total within its money (StoreGold) and its MaxBuyPrice (-1 for no limit in either);
//!   MaxBuyPrice is compared with the total for the n items.
//! - Selling (0x007EC2C0) moves the item into the store (its state, 0 if it was 1 else 2, set before the move, which `CanStack` compares), the store's money down by the price,
//!   the seller's purse up. Buying (0x007ECF00) is refused for a price over the purse; the item's infinite flag is cleared
//!   and its state is 0 if it was 2 else 1, the store's money up, the purse down; an item the buyer cannot take goes back,
//!   an infinite-stack copy being destroyed.
//! - A part of a stack is a split-off copy of n (0x00759740, only called by `Backpack::Remove` 0x007619E0 through 0x00761AAE;
//!   [`Functions::split_off`], stores.md "The split"): an item whose infinite flag (+0x650) is set gives ONE copy of size n,
//!   not clamped to the StackSize and not chunked, the original untouched; any other splits only for 0 < n < its stack, else
//!   the whole item is taken. The copy (0x007589D0, [`Functions::copy_from`]) keeps the item's attributes, the trade state and the
//!   infinite flag included, but not the wearer, the script variables or the runes; the buy (0x007ECF00, flags |= 0x404) clears the flag and sets the state to `old != 2`. On failure the
//!   copy of an infinite original is destroyed (vtable +0x198), any other has its state restored and goes back to the
//!   store's location (+0x444). The buyer's purse is `+0xBF0` -> `+0x28` -> `+0x90`, the party's for a pool member.

use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{
    GET_STORE_MARK_DOWN, GET_STORE_MARK_UP, GET_STORE_MAX_BUY_PRICE, GET_STORE_MONEY, SET_STORE_MARK_DOWN,
    SET_STORE_MARK_UP, SET_STORE_MAX_BUY_PRICE, SET_STORE_MONEY,
};
use crate::scripting::machine::Machine;
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::World;
use crate::world::state::object::ObjectType;

/// What a store keeps (the `Store` object's fields, stores.md): MarkUp +0x454 and MarkDown +0x464 in percent, StoreGold
/// +0x474 (-1 for infinite), MaxBuyPrice +0x478 (-1 for no limit), the base item rows of WillNotBuy +0x47C and
/// WillOnlyBuy +0x48C.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreData {
    pub markup: i32,
    pub markdown: i32,
    pub gold: i32,
    pub max_buy_price: i32,
    pub will_not_buy: Vec<i32>,
    pub will_only_buy: Vec<i32>,
}

impl Default for StoreData {
    fn default() -> Self {
        Self {
            markup: 100,
            markdown: 100,
            gold: -1,
            max_buy_price: -1,
            will_not_buy: Vec::new(),
            will_only_buy: Vec::new(),
        }
    }
}

/// One item of a store's stock: its template, its stack and whether the store holds it in infinite supply (the template's
/// `Infinite`, item +0x650).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreStock {
    pub resref: String,
    /// The entry's StackSize, none where it has none (the item keeps its own: `CCItem::ReadEntryFields` 0x00753710).
    pub stack: Option<i32>,
    pub infinite: bool,
}

/// A store's template (`.utm`, the template load 0x007EBDD0): the store's values and the items of its StoreList's panels.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StoreTemplate {
    pub data: StoreData,
    pub items: Vec<StoreStock>,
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

fn data(world: &World, store: u32) -> Option<&StoreData> {
    world.get(store)?.store.as_ref()
}

fn trade_of(world: &World, item: u32) -> i32 {
    world.get(item).and_then(|o| o.item.as_ref()).map_or(0, |i| i.trade)
}

fn set_trade(world: &mut World, item: u32, state: i32) {
    if let Some(i) = world.get_mut(item).and_then(|o| o.item.as_mut()) {
        i.trade = state;
    }
}

fn value(world: &World, item: u32) -> i32 {
    world.get(item).and_then(|o| o.item.as_ref()).map_or(0, |i| i.value)
}

fn stack(world: &World, item: u32) -> i32 {
    world
        .get(item)
        .and_then(|o| o.item.as_ref())
        .map_or(1, |i| i.stack.max(1))
}

/// The store's mark-up and mark-down, in percent (100 for a store never given any, and for anything that is not one).
pub fn marks(world: &World, store: u32) -> (i32, i32) {
    data(world, store).map_or((100, 100), |d| (d.markup, d.markdown))
}

fn total(pct: i32, value: i32, n: i32) -> i32 {
    ((f64::from(pct) / 100.0 * f64::from(value)) as i32).saturating_mul(n.max(1))
}

/// What the store pays for `n` of the item (0x007EB6F0).
pub fn pays(world: &World, store: u32, item: u32, n: i32) -> i32 {
    let (up, down) = marks(world, store);
    let pct = if trade_of(world, item) == 1 { up } else { down };
    total(pct, value(world, item), n)
}

/// What the store charges for `n` of the item (0x007EB770).
pub fn charges(world: &World, store: u32, item: u32, n: i32) -> i32 {
    let (up, down) = marks(world, store);
    let pct = if trade_of(world, item) == 2 { down } else { up };
    total(pct, value(world, item), n)
}

/// Whether the store buys `n` of the item for `price` (0x007EBD00): by its base item first, then its money and the most it
/// pays for the lot.
pub fn will_buy(world: &World, store: u32, item: u32, price: i32) -> bool {
    let (Some(d), Some(base)) = (
        data(world, store),
        world.get(item).and_then(|o| o.item.as_ref()).map(|i| i.base_item),
    ) else {
        return false;
    };
    let kind_ok = if d.will_not_buy.is_empty() {
        d.will_only_buy.is_empty() || d.will_only_buy.contains(&base)
    } else {
        // WillNotBuy decides alone: WillOnlyBuy is not looked at while it has an entry.
        !d.will_not_buy.contains(&base)
    };
    kind_ok && (d.gold == -1 || price <= d.gold) && (d.max_buy_price == -1 || price <= d.max_buy_price)
}

/// The buyer's or seller's `who` purse raised by `by`, never below 0.
fn add_money(world: &mut World, who: u32, by: i32) {
    world.set_money(who, world.money(who).saturating_add(by).max(0));
}

fn add_store_money(world: &mut World, store: u32, by: i32) {
    if let Some(d) = world.get_mut(store).and_then(|s| s.store.as_mut())
        && d.gold != -1
    {
        d.gold = d.gold.saturating_add(by);
    }
}

/// A store given what its template says: its values, and its stock made in its inventory, an infinite item flagged so
/// (the item's `Infinite`, kept and saved as `ItemProps::infinite`).
pub fn stock(f: &mut Functions<'_>, store: u32, template: &StoreTemplate) {
    if f.world.get(store).is_none_or(|s| s.kind != ObjectType::Store) {
        return;
    }
    if let Some(s) = f.world.get_mut(store) {
        s.store = Some(template.data.clone());
    }
    // The store's StoreList through the list loader, under the flag 0x2 (no INVENTORY_ADDED), the infinite flag set
    // before the add (`Store::ReadFields` 0x007EBDD0 -> `Backpack::LoadItemsFromTemplate` 0x00761EC0).
    for it in &template.items {
        // A store's entry has no Droppable or Stealable: `CCItem::ReadEntryFields` (0x00753710) reads them with the item's
        // own as the default, which is 0 (the template load 0x007572D0 reads Droppable and Stealable with 0, and no `.uti`
        // of the install has either), so a stocked item is neither. Its Infinite is read there too, the item's own (0) the
        // default, so an entry without it is not infinite.
        let entry = crate::game::items::TemplateItem {
            resref: it.resref.clone(),
            stack: it.stack,
            infinite: Some(it.infinite),
            ..crate::game::items::TemplateItem::default()
        };
        f.add_listed(store, &entry);
    }
}

/// What a save keeps of a store (`STO1`, the struct `Store::LoadFromStruct` 0x007EC0B0 reads): a value the save lacks is
/// none, which leaves the template's.
#[derive(Clone, Copy, Debug, Default)]
pub struct SavedStoreState<'a> {
    /// The object's event script (`CCObject::LoadFromStruct` 0x00698ED0), empty for the template's.
    pub event_script: &'a str,
    /// SavegameStoreMarkDown (0x3F16, 16150), percent.
    pub markdown: Option<i32>,
    /// SavegameStoreMarkUp (0x3F17, 16151), percent.
    pub markup: Option<i32>,
    /// StoreGold (0x3F18, 16152); -1 infinite.
    pub gold: Option<i32>,
    /// MaxBuyPrice (0x3F19, 16153); -1 no limit.
    pub max_buy_price: Option<i32>,
    /// WillNotBuy (0x3F1A, 16154): base item rows.
    pub will_not_buy: &'a [u32],
    /// WillOnlyBuy (0x3F1B, 16155): base item rows.
    pub will_only_buy: &'a [u32],
    /// The item list's MaxItems (16226), none where the record lacks it.
    pub max_items: Option<i32>,
    /// The stock as left (SavegameStoreItemList 0x3F1C, 16156).
    pub items: &'a [crate::game::items::saved::SavedItem],
}

/// `Store::LoadFromStruct` (0x007EC0B0): a store's saved state over its template's. The object's fields
/// (`CCObject::LoadFromStruct` 0x00698ED0), then MarkDown, MarkUp, StoreGold and MaxBuyPrice, each read with the current
/// value as its default (`GetRawDword` 0x0047C8E0), then WillNotBuy's and WillOnlyBuy's rows appended to the template's,
/// then the item list through the location's load (slot 0x18 at 0x007EC293: MaxItems into the limit, then every item into
/// the store's pack), and last the limit set to [`NO_ITEM_LIMIT`](crate::game::items::NO_ITEM_LIMIT) (`PUSH -0x1` at 0x007EC297,
/// `SetMaxInventorySize` at 0x007EC299), whatever MaxItems said.
///
/// The engine appends the rows without a test (`push_back` 0x007EC1A9, the store at 0x007EC238 or the insert at
/// 0x007EC25C), so each round trip lists the template's rows once more (a vanilla fault: DAOLib dev/SAVES.md); a row
/// already listed is not listed again here, which buys and refuses the same ([`will_buy`] asks only whether a row is
/// listed). An item's trade state is not saved: 0 after a load.
///
/// Not ported: the null block's answer 0 (0x007EC0B8), the caller having decoded the record already; the answer 1
/// (0x007EC2A1), which the save's branch of 0x007EB7F0 keeps only as its own answer; the vector's growth (0x007EC211 to
/// 0x007EC25C), the exe's own plumbing.
pub fn store_load_from_struct(f: &mut Functions<'_>, store: u32, saved: &SavedStoreState<'_>) {
    if let Some(o) = f.world.get_mut(store) {
        if !saved.event_script.is_empty() {
            o.script = saved.event_script.to_owned();
        }
        let d = o.store.get_or_insert_with(Default::default);
        d.markdown = saved.markdown.unwrap_or(d.markdown);
        d.markup = saved.markup.unwrap_or(d.markup);
        d.gold = saved.gold.unwrap_or(d.gold);
        d.max_buy_price = saved.max_buy_price.unwrap_or(d.max_buy_price);
        for (list, rows) in [
            (&mut d.will_not_buy, saved.will_not_buy),
            (&mut d.will_only_buy, saved.will_only_buy),
        ] {
            for row in rows.iter().map(|r| *r as i32) {
                if !list.contains(&row) {
                    list.push(row);
                }
            }
        }
    }
    // `ListItemLocation::LoadItemList` (0x007CA990): MaxItems before the list, whatever it reads.
    if let Some(slots) = saved.max_items {
        f.world.set_max_slots(store, slots);
    }
    for item in saved.items {
        crate::game::items::saved::restore_item(f, store, item, crate::game::items::saved::Holding::Pack);
    }
    f.world.set_max_slots(store, crate::game::items::NO_ITEM_LIMIT); // CALL 0x007CA4F0
}

/// The creature `seller` sells `n` of an item to the store (SellItemMessage's creature, `Store::SellItem` 0x007EC2C0): the
/// price paid to its purse.
pub fn sell(f: &mut Functions<'_>, store: u32, seller: u32, item: u32, n: i32) -> Result<i32, Refused> {
    if f.world.get(store).is_none_or(|s| s.kind != ObjectType::Store) {
        return Err(Refused::NotAStore);
    }
    let owner = f.world.get(item).and_then(|o| o.item.as_ref()).map(|i| i.owner);
    if owner.is_none_or(|h| h == store || h == OBJECT_INVALID) {
        return Err(Refused::NotHeld);
    }
    // The money is the message's creature's, not the item's owner's (`SellItem` reads the creature's purse, 0x007EC2C0).
    let holder = seller;
    // The size the removal compares the count with: an infinite item (+0x650) counts as 0x7FFFFFFF (`ItemLocation::Remove`
    // 0x00761A70 to 0x00761A88), so any count above 0 of it is a copy and the seller keeps the item.
    let have = if f.item(item).is_some_and(|i| i.props.infinite) {
        i32::MAX
    } else {
        stack(f.world, item)
    };
    // `WillBuy` and `GetSellPrice` are given the count as it came (0x007EC326, 0x007EC349), not cut to the stack: a count
    // under 1 is priced as one, and one over the stack is paid for in full.
    let price = pays(f.world, store, item, n);
    if !will_buy(f.world, store, item, price) {
        return Err(Refused::WillNotBuy);
    }
    // The removal (`ForScript_RemoveItem(item, n)`, 0x007EC37E, into `ItemLocation::Remove` 0x007619E0) splits off a part
    // only for 0 < n < the stack; any other count takes the whole item.
    let sold = if n < 1 || n >= have {
        item
    } else {
        f.split_off(item, n).ok_or(Refused::NotHeld)?
    };
    // The state is set before the move (0x007EC2C0, before MoveItemToSlot): CanStack compares it, so a part sold back
    // at state 1 becomes 0 and merges into the store's stock.
    let was = trade_of(f.world, sold);
    set_trade(f.world, sold, if was == 1 { 0 } else { 2 });
    if crate::game::items::loot::container_acquire_item(f, store, sold)
        .moved
        .is_empty()
    {
        set_trade(f.world, sold, was);
        // Back where it was: a part merged into its stack again.
        if sold != item {
            crate::game::items::destroy_item(f, sold);
            if let Some(i) = f.item_mut(item) {
                i.stack += n;
            }
        }
        return Err(Refused::NoRoom);
    }
    add_store_money(f.world, store, -price);
    add_money(f.world, holder, price);
    Ok(price)
}

/// `Store::BuyItem` (0x007ECF00): the buyer buys `n` of an item from the store (BuyItemMessage), the price charged. The
/// exe's answer is the last move's success byte (0x007ED1DA); here it is the price or the refusal.
///
/// Left: the null creature and null item tests (0x007ECF4D, 0x007ECF55), which its only caller
/// `Store::HandleMessage_BuyItemMessage` (0x007ED340) rules out before the call (0x007ED391); and the
/// `Store.FlashFullOverlay` callback of a refused move (0x007ED118..0x007ED17B), which is the host's to send on `NoRoom`
/// (the app's store screen).
pub fn buy(f: &mut Functions<'_>, store: u32, buyer: u32, item: u32, n: i32) -> Result<i32, Refused> {
    if f.world.get(store).is_none_or(|s| s.kind != ObjectType::Store) {
        return Err(Refused::NotAStore);
    }
    if f.world.get(item).and_then(|o| o.item.as_ref()).map(|i| i.owner) != Some(store) {
        return Err(Refused::NotHeld);
    }
    // `GetBuyPrice(item, count)` is called with the count as it came, not cut to the stack (0x007ECF64); a count under 1 is
    // priced as one (`total`). The cut to the stack is the removal's alone (below).
    let price = charges(f.world, store, item, n);
    if price > f.world.money(buyer) {
        return Err(Refused::TooDear);
    }
    f.with_flags(BUY_ITEM_FLAGS, |f| {
        // The state is read off the store's item before the removal (0x007ECFBD).
        let was = trade_of(f.world, item);
        // `ForScript_RemoveItem(item, n)` (0x007ECFD6, into `ItemLocation::Remove` 0x007619E0): 0 < n < the stack splits
        // off a copy of n, an infinite item counting as a stack of 0x7FFFFFFF (0x00761A88) so any n above 0 is a copy and
        // the store keeps its own; any other count takes the whole item. What is taken leaves the store (INVENTORY_REMOVED
        // to it), held by no one while it moves.
        let have = if f.item(item).is_some_and(|i| i.props.infinite) {
            i32::MAX
        } else {
            stack(f.world, item)
        };
        let bought = if n > 0 && n < have {
            f.split_off(item, n).ok_or(Refused::NotHeld)?
        } else {
            item
        };
        f.take_item(bought);
        // Its infinite flag cleared (+0x650, 0x007ED009) and its state set to `was != 2` (+0x5C0, 0x007ED030), both before
        // the move, which `CanStack` compares.
        if let Some(i) = f.item_mut(bought) {
            i.props.infinite = false;
        }
        set_trade(f.world, bought, i32::from(was != 2));
        // Into the buyer's inventory (`MoveItemToSlot` with the creature's +0xBF0, 0x007ED047): the party's for a pool member.
        if f.move_into(bought, buyer) {
            add_store_money(f.world, store, price); // +0x474 unless -1, 0x007ED07F
            add_money(f.world, buyer, -price); // `Money::Subtract`, 0x007ED0AE
            return Ok(price);
        }
        // The failure (0x007ED0B8): where the store's item is still infinite (+0x650, read on the original after the
        // removal, so a whole item taken, its flag just cleared, is not) the taken copy is destroyed (slot +0x198,
        // 0x007ED0D8); otherwise its state is put back to the one read (0x007ED0EC) and it is moved back into the store's
        // location (+0x444, 0x007ED107), merging onto the stack it was split from, `CanStack` matching again. The host
        // flashes the store's full overlay for the refusal.
        if f.item(item).is_some_and(|i| i.props.infinite) {
            f.remove_and_destroy(bought);
        } else {
            set_trade(f.world, bought, was);
            f.move_into(bought, store);
        }
        Err(Refused::NoRoom)
    })
}

/// The global item flags a purchase runs under, from the removal to the last move: the events delivered at once and no
/// "Items received" alert, `g_inventoryFlags |= 0x404` (0x007ECFA2), put back after (0x007ED1D4).
const BUY_ITEM_FLAGS: u32 = crate::game::items::DELIVER_NOW | crate::game::items::NO_ALERT;

/// The items of `holder` in the same stacking group (the item's `StackingGroupID`, +0x600) as `item`, in list order, the item
/// itself among them: what the store handlers walk for a count of items that do not stack.
fn same_group(f: &Functions<'_>, holder: u32, item: u32) -> Vec<u32> {
    let group = f.item(item).map(|i| i.props.stacking_group);
    f.world
        .backpack(holder)
        .iter()
        .copied()
        .filter(|i| f.item(*i).map(|d| d.props.stacking_group) == group)
        .collect()
}

/// `Store::HandleMessage_SellItemMessage` (0x007EC740): the message's creature sells `n` of an item. A creature or an item
/// that is not there is refused (`GetCreatureById` and `GetItemById` null, 0x007EC883 false: `NotHeld`). A count of one, or an
/// item that stacks, is one `SellItem` of `n`; a count of two or more of an item that does not stack walks the item's
/// holder's list (from its start) and sells one of each item of the item's stacking group until `n` are sold, the walk ending
/// with true even if the group held fewer; a refusal ends it at once (the exe's false; here the refusal, for the host's
/// interface), the items sold before it staying sold.
pub fn handle_message_sell_item_message(
    f: &mut Functions<'_>,
    store: u32,
    seller: u32,
    item: u32,
    n: i32,
) -> Result<(), Refused> {
    // The message's creature is looked up first and a missing one refused (`GetCreatureById` null, 0x007EC795).
    if f.world.get(seller).is_none_or(|c| c.kind != ObjectType::Creature) {
        return Err(Refused::NotHeld);
    }
    let holder = f.item(item).map(|i| i.owner).ok_or(Refused::NotHeld)?;
    if n < 2 || f.stacks(item) {
        return sell(f, store, seller, item, n).map(drop);
    }
    let mut sold = 0;
    for one in same_group(f, holder, item) {
        sell(f, store, seller, one, 1)?;
        sold += 1;
        if sold >= n {
            break;
        }
    }
    Ok(())
}

/// `Store::HandleMessage_BuyItemMessage` (0x007ED340): the buyer buys `n` of an item, as [`handle_message_sell_item_message`] walks, over the store's
/// list: one `BuyItem` of `n` for a count of one or an item that stacks, else one of each item of the item's stacking group
/// until `n` are bought; an item of the group that is infinite is bought one at a time, `n` less those bought already, the
/// walk ending there. A refusal ends it (the exe's false; here the refusal). A missing creature or item is refused. The walk
/// is over the store's list as it was at the start: the location's iterator (`ItemIteratorHandle` 0x007641D0) holds its own
/// copy of the array (`ListItemLocation::CreateIterator` 0x007CA500 into `ArrayItemIteratorImpl`'s constructor 0x007644A0,
/// which copy-constructs the vector at its +0x4), so the purchases do not move it.
pub fn handle_message_buy_item_message(
    f: &mut Functions<'_>,
    store: u32,
    buyer: u32,
    item: u32,
    n: i32,
) -> Result<(), Refused> {
    // The message's creature and item are looked up first and either missing refuses (`GetCreatureById` and `GetItemById`
    // null, 0x007ED391..0x007ED3A2 to the false at 0x007ED4FD).
    if f.world.get(buyer).is_none_or(|c| c.kind != ObjectType::Creature) || f.item(item).is_none() {
        return Err(Refused::NotHeld);
    }
    if n < 2 || f.stacks(item) {
        return buy(f, store, buyer, item, n).map(drop);
    }
    let mut bought = 0;
    for one in same_group(f, store, item) {
        if f.item(one).is_some_and(|i| i.props.infinite) {
            while bought < n {
                buy(f, store, buyer, one, 1)?;
                bought += 1;
            }
            return Ok(());
        }
        buy(f, store, buyer, one, 1)?;
        bought += 1;
        if bought >= n {
            break;
        }
    }
    Ok(())
}

/// The stores' getters and setters (stores.md): GetStoreMoney 448, GetStoreMaxBuyPrice 450, GetStoreMarkUp 452,
/// GetStoreMarkDown 313 and SetStoreMoney 449, SetStoreMaxBuyPrice 451, SetStoreMarkUp 453, SetStoreMarkDown 314. A
/// store's values are `StoreData`.
// GetStoreMaxBuyPrice 0x0065A9F0, SetStoreMaxBuyPrice 0x0065AA60, SetStoreMarkUp 0x0065AAD0, SetStoreMarkDown 0x0065ABC0.
const STORE_GETTERS: [u16; 4] = [
    GET_STORE_MONEY,
    GET_STORE_MAX_BUY_PRICE,
    GET_STORE_MARK_UP,
    GET_STORE_MARK_DOWN,
];
const STORE_SETTERS: [u16; 4] = [
    SET_STORE_MONEY,
    SET_STORE_MAX_BUY_PRICE,
    SET_STORE_MARK_UP,
    SET_STORE_MARK_DOWN,
];

/// Whether a script command is one of the stores' getters and setters.
pub(crate) fn is_store_command(command: u16) -> bool {
    STORE_GETTERS.contains(&command) || STORE_SETTERS.contains(&command)
}

/// A store command's argument count.
pub(crate) fn store_command_arity(command: u16) -> Option<u8> {
    if STORE_GETTERS.contains(&command) {
        Some(1)
    } else if STORE_SETTERS.contains(&command) {
        Some(2)
    } else {
        None
    }
}

impl Functions<'_> {
    /// A store command (`is_store_command`).
    pub(crate) fn store_function(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        // A store's values (DAOLib dev/script_commands/stores.md): kept on a store object alone
        // (the exe's cast slot 20); for anything else a getter answers its default and a setter
        // does nothing.
        if matches!(command, SET_STORE_MONEY | GET_STORE_MARK_UP | GET_STORE_MARK_DOWN) {
            let store = m.pop_object()?;
            let d = self.world.get(store).and_then(|o| o.store.as_ref());
            let v = if command == SET_STORE_MONEY {
                // SetStoreMoney is registered with GetStoreMoney's handler (0x0065A980): it pops
                // the store, pushes its money and returns, nMoney never popped and nothing set.
                // The script's stack is then two cells off what its compiler expected, as in the
                // exe (whose VM does not check the depth). No shipped script calls it.
                d.map_or(-1, |d| d.gold)
            } else {
                // GetStoreMarkUp and GetStoreMarkDown share one handler (0x0065AB50) that pushes
                // the store's MaxBuyPrice (+0x478), not its mark-up or mark-down; 100 for no store.
                // No shipped script calls either.
                d.map_or(100, |d| d.max_buy_price)
            };
            m.push(Value::Int(v));
            return Ok(());
        }
        if matches!(command, GET_STORE_MONEY | GET_STORE_MAX_BUY_PRICE) {
            let store = m.pop_object()?;
            let d = self.world.get(store).and_then(|o| o.store.as_ref());
            m.push(Value::Int(d.map_or(-1, |d| {
                if command == GET_STORE_MONEY {
                    d.gold
                } else {
                    d.max_buy_price
                }
            })));
            return Ok(());
        }
        if matches!(
            command,
            SET_STORE_MAX_BUY_PRICE | SET_STORE_MARK_UP | SET_STORE_MARK_DOWN
        ) {
            // SetStoreMaxBuyPrice, SetStoreMarkUp, SetStoreMarkDown: the int as given, no clamp;
            // the prices it enters are store.rs's.
            let store = m.pop_object()?;
            let v = m.pop_int()?;
            if let Some(d) = self.world.get_mut(store).and_then(|o| o.store.as_mut()) {
                match command {
                    SET_STORE_MAX_BUY_PRICE => d.max_buy_price = v,
                    SET_STORE_MARK_UP => d.markup = v,
                    _ => d.markdown = v,
                }
            }
            return Ok(());
        }
        Ok(())
    }
}

/// The store screen's close (`Store::HandleMessage_CloseStoreMessage` 0x007EC8B0): every store item's and backpack item's trade
/// state goes to 0, and the store items that were sold (2) and the backpack items that were bought (1) are taken out and added
/// again, the backpack's first (all the removes, then all the adds, of each), so that stacks that differed only in their state merge. (The exe also sends telemetry, and clears
/// the `Store` token; the latter is the interface's.)
pub fn close(f: &mut Functions<'_>, store: u32) {
    let party = f.world.party();
    let store_items = f.world.backpack(store).to_vec();
    let pack_items = f.world.backpack(party).to_vec();
    let sold: Vec<u32> = store_items
        .iter()
        .copied()
        .filter(|i| trade_of(f.world, *i) == 2)
        .collect();
    let bought: Vec<u32> = pack_items
        .iter()
        .copied()
        .filter(|i| trade_of(f.world, *i) == 1)
        .collect();
    for item in store_items.iter().chain(&pack_items) {
        set_trade(f.world, *item, 0);
    }
    // The removes and the adds run with the global item flags |= 6, no events and no alert (0x007ECB09); the bought items (the
    // party's) are all taken out (`ForScript_RemoveItem(item, -1)`, the loops from 0x007ECCC5 and 0x007ECCD2), then each added again
    // (`ItemLocation::AddItemTo`, the loop from 0x007ECD12) with the flags |= 0x10, no limit (0x007ECD23); then the sold items
    // (the store's) the same way (0x007ECDCE, 0x007ECE01), so a stack taken out is gone from the pack when the others come back.
    f.with_flags(CLOSE_FLAGS, |f| {
        for (items, to) in [(bought, party), (sold, store)] {
            for &item in &items {
                f.take_item(item);
            }
            for &item in &items {
                f.with_flags(crate::game::items::NO_CAN_ADD, |f| {
                    crate::game::items::add_item_to(f, item, to)
                });
            }
        }
    });
}

/// `GUIStore::Close` (0x00729820): the store bound to the data tree's `Store` is sent CloseStoreMessage (0x00729878-0x0072989D,
/// handled by [`close`]) and the binding is cleared (`TokenManager::ClearObject`, 0x007298F4). With nothing bound, `Messages::Send`
/// delivers nothing (0x004D20C6) and the clear still runs.
pub fn gui_store_close(f: &mut Functions<'_>) {
    if let Some(store) = f.world.interface.store.take() {
        close(f, store);
    }
}

/// The global item flags the store's close runs under: no inventory events and no "Items received" alert, `g_inventoryFlags |= 6`
/// (0x007ECB09).
const CLOSE_FLAGS: u32 = crate::game::items::NO_EVENTS | crate::game::items::NO_ALERT;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::items::ItemTemplate;
    use crate::math::Vec3;
    use crate::world::game::Data;

    /// bitm_base StackSize: row 27 arrows 99, the rest 1.
    struct Tables;

    impl Data for Tables {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            (table == 6 && column.eq_ignore_ascii_case("StackSize")).then_some(if row == 27 { 99 } else { 1 })
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn item_template(&self, resref: &str) -> Option<ItemTemplate> {
            let (base, value) = match resref {
                "sword" => (2, 7),
                "arrows" => (27, 11),
                "potion" => (30, 100),
                _ => return None,
            };
            Some(ItemTemplate {
                base_item: base,
                stack: 1,
                cost: value,
                tag: resref.into(),
                ability: -1,
                ..Default::default()
            })
        }
    }

    struct Scene {
        world: World,
        hero: u32,
        store: u32,
    }

    fn scene(template: StoreTemplate) -> Scene {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let hero = world.add(ObjectType::Creature, "hero", "hero", area, Vec3::ZERO);
        let store = world.add(ObjectType::Store, "store", "store", area, Vec3::ZERO);
        world.get_mut(hero).unwrap().state.insert("money", 1000);
        let mut s = Scene { world, hero, store };
        s.with(|f| stock(f, store, &template));
        s
    }

    impl Scene {
        fn with<T>(&mut self, call: impl FnOnce(&mut Functions<'_>) -> T) -> T {
            let mut f = Functions::new(&mut self.world);
            f.data = Some(&Tables);
            call(&mut f)
        }

        fn purse(&self) -> i32 {
            self.world.money(self.hero)
        }

        fn held(&self, who: u32) -> Vec<(String, i32)> {
            self.world
                .backpack(who)
                .iter()
                .map(|i| (self.world.get(*i).unwrap().resref.clone(), stack(&self.world, *i)))
                .collect()
        }

        fn world_first(&self, who: u32) -> u32 {
            self.world.backpack(who)[0]
        }

        fn gold(&self) -> i32 {
            data(&self.world, self.store).unwrap().gold
        }
    }

    fn stock_of(items: &[(&str, i32, bool)], tweak: impl FnOnce(&mut StoreData)) -> StoreTemplate {
        let mut data = StoreData {
            markup: 150,
            markdown: 25,
            ..Default::default()
        };
        tweak(&mut data);
        StoreTemplate {
            data,
            items: items
                .iter()
                .map(|(r, s, i)| StoreStock {
                    resref: (*r).into(),
                    stack: Some(*s),
                    infinite: *i,
                })
                .collect(),
        }
    }

    #[test]
    fn a_store_with_ninety_six_items_still_takes_a_sale() {
        let mut s = scene(stock_of(&[], |_| {}));
        let (store, hero) = (s.store, s.hero);
        for _ in 0..crate::game::items::loot::BACKPACK_MAX {
            s.with(|f| f.create_items("sword", store, 1, "", true));
        }
        let sword = s.with(|f| f.create_items("sword", hero, 1, "", true));
        assert!(s.with(|f| sell(f, store, hero, sword, 1)).is_ok());
        assert_eq!(s.held(store).len(), crate::game::items::loot::BACKPACK_MAX + 1);
    }

    #[test]
    fn prices_follow_the_trade_state_and_truncate_before_the_count() {
        let mut s = scene(stock_of(&[("sword", 1, false)], |_| {}));
        let sword = s.world.get(s.store).unwrap().inventory[0];
        // trunc(1.5 * 7) = 10, trunc(0.25 * 7) = 1, and a count of 0 is one.
        assert_eq!(charges(&s.world, s.store, sword, 3), 30);
        assert_eq!(pays(&s.world, s.store, sword, 3), 3);
        assert_eq!(pays(&s.world, s.store, sword, 0), 1);
        // Bought from a store: it sells back at the mark-up; sold to one: it buys back at the mark-down.
        set_trade(&mut s.world, sword, 1);
        assert_eq!(pays(&s.world, s.store, sword, 1), 10);
        set_trade(&mut s.world, sword, 2);
        assert_eq!(charges(&s.world, s.store, sword, 1), 1);
        assert_eq!(marks(&s.world, s.store), (150, 25));
        assert_eq!(marks(&s.world, s.hero), (100, 100));
    }

    #[test]
    fn a_purchase_and_a_sale_move_the_item_and_the_money() {
        let mut s = scene(stock_of(&[("sword", 1, false)], |d| d.gold = 500));
        let (store, hero) = (s.store, s.hero);
        let sword = s.world.get(store).unwrap().inventory[0];
        assert_eq!(s.with(|f| buy(f, store, hero, sword, 1)), Ok(10));
        assert_eq!((s.purse(), s.gold()), (990, 510));
        assert!(s.held(store).is_empty());
        assert_eq!(s.held(hero), [("sword".to_owned(), 1)]);
        assert_eq!(trade_of(&s.world, sword), 1);
        // It goes back at what was paid (the mark-up), as its state says.
        assert_eq!(s.with(|f| sell(f, store, hero, sword, 1)), Ok(10));
        assert_eq!((s.purse(), s.gold()), (1000, 500));
        assert_eq!(trade_of(&s.world, sword), 0);
        // Sold again it is the store's to sell at the mark-down's price: state 2 buys back cheaply.
        assert_eq!(s.with(|f| buy(f, store, hero, sword, 1)), Ok(10));
        assert_eq!(s.with(|f| sell(f, store, hero, sword, 1)), Ok(10));
        set_trade(&mut s.world, sword, 0);
        assert_eq!(s.with(|f| sell(f, store, hero, sword, 1)), Err(Refused::NotHeld));
    }

    #[test]
    fn closing_the_store_clears_the_trade_state_and_merges_what_was_sold() {
        let mut s = scene(stock_of(&[("potion", 1, false)], |d| d.gold = 500));
        let (store, hero) = (s.store, s.hero);
        let potion = s.with(|f| f.create_items("potion", hero, 1, "", true));
        assert!(s.with(|f| sell(f, store, hero, potion, 1)).is_ok());
        assert_eq!(trade_of(&s.world, potion), 2);
        let (events, flags) = (s.world.pending_events().len(), s.world.inventory_flags);
        s.with(|f| close(f, store));
        // 0x007ECB09: the removes and adds run with the flags |= 6, no inventory events and no alert, and the flags are put back.
        assert_eq!(
            s.world.pending_events().len(),
            events,
            "no INVENTORY_REMOVED or INVENTORY_ADDED"
        );
        assert_eq!(s.world.inventory_flags, flags);
        assert_eq!(trade_of(&s.world, potion), 0);
        // The sold potion was taken out and added again, so it stacks with the store's own if the base item allows.
        assert_eq!(s.world.backpack(store).len(), s.held(store).len());
        for i in s.world.backpack(store) {
            assert_eq!(trade_of(&s.world, *i), 0);
        }
    }

    /// 0x00729878-0x0072989D: the close sends CloseStoreMessage to the bound store, whose handler clears the trade states and
    /// merges what was sold into the store's stacks.
    #[test]
    fn gui_store_close_sends_close_store_message_to_the_bound_store() {
        let mut s = scene(stock_of(&[("arrows", 10, false)], |d| d.gold = 500));
        let (store, hero) = (s.store, s.hero);
        let arrows = s.with(|f| f.create_items("arrows", hero, 5, "", true));
        assert!(s.with(|f| sell(f, store, hero, arrows, 5)).is_ok());
        s.world.interface.store = Some(store);
        s.with(gui_store_close);
        for i in s.world.backpack(store) {
            assert_eq!(trade_of(&s.world, *i), 0);
        }
        // The five sold arrows, added again, join the store's own ten.
        assert_eq!(s.held(store), vec![("arrows".to_string(), 15)]);
    }

    /// A scene with the party (`GetParty()`+0x20C, whose backpack the close walks) made.
    fn party_scene(template: StoreTemplate) -> (Scene, u32) {
        let mut s = scene(template);
        s.world.create_party();
        let party = s.world.party();
        (s, party)
    }

    /// A separate stack made in `to`, under the no-merge flag, so it joins no stack already there.
    fn make(s: &mut Scene, resref: &str, to: u32, n: i32) -> u32 {
        s.with(|f| {
            f.with_flags(crate::game::items::NO_MERGE, |f| {
                f.create_items(resref, to, n, "", true)
            })
        })
    }

    fn state(s: &Scene, item: u32) -> i32 {
        s.world.get(item).and_then(|o| o.item.as_ref()).map_or(0, |i| i.trade)
    }

    fn put_state(s: &mut Scene, item: u32, v: i32) {
        s.world.get_mut(item).unwrap().item.as_mut().unwrap().trade = v;
    }

    /// 0x007EC9B5-0x007EC9C5: each store item's trade state is set to 0 (slot +0x54 with 0), whatever it was.
    #[test]
    fn close_store_0x007ec8b0_clears_every_store_items_trade_state() {
        let (mut s, _) = party_scene(stock_of(
            &[("sword", 1, false), ("potion", 1, false), ("arrows", 3, false)],
            |_| {},
        ));
        let items = s.world.backpack(s.store).to_vec();
        for (i, v) in items.iter().zip([0, 1, 2]) {
            put_state(&mut s, *i, v);
        }
        let store = s.store;
        s.with(|f| close(f, store));
        for i in s.world.backpack(store) {
            assert_eq!(state(&s, *i), 0);
        }
    }

    /// 0x007ECACA-0x007ECAD6: each item in the party's backpack has its trade state set to 0.
    #[test]
    fn close_store_0x007ec8b0_clears_every_party_items_trade_state() {
        let (mut s, party) = party_scene(stock_of(&[], |_| {}));
        let sword = make(&mut s, "sword", party, 1);
        let potion = make(&mut s, "potion", party, 1);
        let arrows = make(&mut s, "arrows", party, 3);
        put_state(&mut s, sword, 1);
        put_state(&mut s, potion, 2);
        put_state(&mut s, arrows, 0);
        let store = s.store;
        s.with(|f| close(f, store));
        for i in s.world.backpack(party) {
            assert_eq!(state(&s, *i), 0);
        }
    }

    /// 0x007EC976, 0x007ECDCE, 0x007ECE33: a store item in state 2 (sold) is taken out and added back into the store, where it
    /// merges with the store's matching stack.
    #[test]
    fn close_store_0x007ec8b0_re_adds_a_sold_item_to_the_store_and_merges_it() {
        let (mut s, _) = party_scene(stock_of(&[("arrows", 10, false)], |_| {}));
        let store = s.store;
        let own = s.world_first(store);
        let sold = make(&mut s, "arrows", store, 5);
        put_state(&mut s, sold, 2);
        s.with(|f| close(f, store));
        assert_eq!(s.held(store), vec![("arrows".to_string(), 15)]);
        assert_eq!(s.world.backpack(store), [own]);
    }

    /// 0x007ECA4E, 0x007ECCE6, 0x007ECD6D: a party item in state 1 (bought) is taken out and added back into the party's
    /// backpack, where it merges with the party's matching stack.
    #[test]
    fn close_store_0x007ec8b0_re_adds_a_bought_item_to_the_party_and_merges_it() {
        let (mut s, party) = party_scene(stock_of(&[], |_| {}));
        let own = make(&mut s, "arrows", party, 10);
        let bought = make(&mut s, "arrows", party, 5);
        put_state(&mut s, bought, 1);
        let store = s.store;
        s.with(|f| close(f, store));
        assert_eq!(s.held(party), vec![("arrows".to_string(), 15)]);
        assert_eq!(s.world.backpack(party), [own]);
    }

    /// 0x007EC979, 0x007ECA51: only state 2 in the store and state 1 in the party are moved; a store item in state 1 and a
    /// party item in state 2 stay as separate stacks, only cleared.
    #[test]
    fn close_store_0x007ec8b0_moves_only_the_stores_sold_and_the_partys_bought() {
        let (mut s, party) = party_scene(stock_of(&[("arrows", 10, false)], |_| {}));
        let store = s.store;
        let in_store = make(&mut s, "arrows", store, 5);
        put_state(&mut s, in_store, 1);
        let own = make(&mut s, "arrows", party, 10);
        let in_party = make(&mut s, "arrows", party, 5);
        put_state(&mut s, in_party, 2);
        s.with(|f| close(f, store));
        assert_eq!(
            s.world.backpack(store).len(),
            2,
            "the store's state-1 stack is not merged"
        );
        assert!(s.world.backpack(store).contains(&in_store));
        // Neither party stack is moved, so the backpack keeps its own order; only that both are still there is pinned.
        let pack = s.world.backpack(party);
        assert_eq!(pack.len(), 2, "the party's state-2 stack is not merged");
        assert!(pack.contains(&own) && pack.contains(&in_party));
        assert_eq!((state(&s, in_store), state(&s, in_party)), (0, 0));
    }

    /// 0x007ECCC5 then 0x007ECD12, 0x007ECDA0 then 0x007ECDF0: both groups are handled, each back into its own holder, and
    /// within a group every item is out before any comes back: two bought stacks both end in the party's untraded stack.
    #[test]
    fn close_store_0x007ec8b0_re_adds_both_groups_each_into_its_own_holder() {
        let (mut s, party) = party_scene(stock_of(&[("arrows", 10, false)], |_| {}));
        let store = s.store;
        let shelf = s.world_first(store);
        let sold = make(&mut s, "arrows", store, 4);
        put_state(&mut s, sold, 2);
        let a = make(&mut s, "arrows", party, 5);
        let b = make(&mut s, "arrows", party, 5);
        let own = make(&mut s, "arrows", party, 10);
        put_state(&mut s, a, 1);
        put_state(&mut s, b, 1);
        s.with(|f| close(f, store));
        assert_eq!(s.world.backpack(party), [own]);
        assert_eq!(s.held(party), vec![("arrows".to_string(), 20)]);
        assert_eq!(s.world.backpack(store), [shelf]);
        assert_eq!(s.held(store), vec![("arrows".to_string(), 14)]);
    }

    /// 0x007ECB06-0x007ECB09: the removes and adds run with the flags |= 6 ([`CLOSE_FLAGS`]): no inventory events.
    #[test]
    fn close_store_0x007ec8b0_raises_no_inventory_events() {
        assert_eq!(CLOSE_FLAGS, 6);
        let (mut s, party) = party_scene(stock_of(&[("arrows", 10, false)], |_| {}));
        let store = s.store;
        let sold = make(&mut s, "arrows", store, 4);
        put_state(&mut s, sold, 2);
        let bought = make(&mut s, "arrows", party, 5);
        put_state(&mut s, bought, 1);
        let events = s.world.pending_events().len();
        s.with(|f| close(f, store));
        assert_eq!(s.world.pending_events().len(), events);
    }

    /// 0x007ECD23: each add runs with the flags |= 0x10, no can-add check: a bought stack merged in part into a full backpack
    /// still has its rest placed.
    #[test]
    fn close_store_0x007ec8b0_places_the_rest_of_a_partial_merge_into_a_full_pack() {
        let (mut s, party) = party_scene(stock_of(&[], |_| {}));
        let own = make(&mut s, "arrows", party, 95);
        let bought = make(&mut s, "arrows", party, 10);
        put_state(&mut s, bought, 1);
        s.world.set_max_slots(party, 1);
        let store = s.store;
        s.with(|f| close(f, store));
        assert_eq!(s.world.backpack(party), [own, bought]);
        assert_eq!(
            s.held(party),
            vec![("arrows".to_string(), 99), ("arrows".to_string(), 6)]
        );
    }

    /// 0x007ECB02 saved, 0x007ECEB8 restored: the global inventory flags are as before once the close returns.
    #[test]
    fn close_store_0x007ec8b0_restores_the_inventory_flags() {
        let (mut s, party) = party_scene(stock_of(&[("arrows", 10, false)], |_| {}));
        let bought = make(&mut s, "arrows", party, 5);
        put_state(&mut s, bought, 1);
        s.world.inventory_flags = 0x1;
        let store = s.store;
        s.with(|f| close(f, store));
        assert_eq!(s.world.inventory_flags, 0x1);
    }

    /// 0x007ECCCE, 0x007ECD1D, 0x007ECDB3, 0x007ECDFB: with nothing sold or bought no item moves; the states are cleared.
    #[test]
    fn close_store_0x007ec8b0_with_nothing_traded_moves_nothing() {
        let (mut s, party) = party_scene(stock_of(&[("arrows", 10, false), ("sword", 1, false)], |_| {}));
        let store = s.store;
        let mine = make(&mut s, "arrows", party, 5);
        let (shelf, pack) = (s.world.backpack(store).to_vec(), s.world.backpack(party).to_vec());
        s.with(|f| close(f, store));
        assert_eq!(s.world.backpack(store), shelf);
        assert_eq!(s.world.backpack(party), pack);
        assert_eq!(s.held(party), vec![("arrows".to_string(), 5)]);
        assert_eq!(state(&s, mine), 0);
    }

    /// 0x007298F4: after the message the `Store` binding is cleared.
    #[test]
    fn gui_store_close_clears_the_store_binding() {
        let mut s = scene(stock_of(&[("sword", 1, false)], |_| {}));
        s.world.interface.store = Some(s.store);
        s.with(gui_store_close);
        assert_eq!(s.world.interface.store, None);
        assert!(
            s.world.get(s.store).is_some(),
            "the store itself is only let go, not destroyed"
        );
    }

    /// 0x004D20C6: with nothing bound no message is delivered; the stock keeps its trade states and the clear still leaves
    /// nothing bound.
    #[test]
    fn gui_store_close_with_nothing_bound_delivers_nothing() {
        let mut s = scene(stock_of(&[("sword", 1, false)], |_| {}));
        let sword = s.world_first(s.store);
        set_trade(&mut s.world, sword, 2);
        s.world.interface.store = None;
        s.with(gui_store_close);
        assert_eq!(trade_of(&s.world, sword), 2);
        assert_eq!(s.world.interface.store, None);
    }

    #[test]
    fn a_part_of_a_stack_is_a_copy_that_keeps_the_rest_and_the_properties() {
        let mut s = scene(stock_of(&[("arrows", 20, false)], |_| {}));
        let (store, hero) = (s.store, s.hero);
        let arrows = s.world.get(store).unwrap().inventory[0];
        s.world.get_mut(arrows).unwrap().item.as_mut().unwrap().props.properties = vec![5];
        assert_eq!(s.with(|f| buy(f, store, hero, arrows, 8)), Ok(8 * 16));
        // The store keeps 12 in the original item; the buyer has a new item of 8 with the same properties.
        assert_eq!(s.world.get(arrows).unwrap().item.as_ref().unwrap().stack, 12);
        let bought = s.world.backpack(hero)[0];
        assert_ne!(bought, arrows);
        let i = s.world.get(bought).unwrap().item.as_ref().unwrap();
        assert_eq!((i.stack, i.props.properties.clone()), (8, vec![5]));
        // Sold back 3: they were bought from a store, so they go back at the mark-up; the copy of 3 has its state set to 0
        // before the move (0x007EC2C0), which `CanStack` (0x00755A70) compares, so it merges into the store's 12; the
        // buyer's stack is 5.
        assert_eq!(s.with(|f| sell(f, store, hero, bought, 3)), Ok(3 * 16));
        assert_eq!(s.world.get(bought).unwrap().item.as_ref().unwrap().stack, 5);
        assert_eq!(s.held(store), [("arrows".to_owned(), 15)]);
    }

    #[test]
    fn an_infinite_item_gives_one_copy_of_the_whole_count_and_a_failed_buy_destroys_it() {
        let mut s = scene(stock_of(&[("arrows", 1, true)], |_| {}));
        let (store, hero) = (s.store, s.hero);
        s.world.get_mut(hero).unwrap().state.insert("money", 100_000);
        let arrows = s.world.get(store).unwrap().inventory[0];
        // 250 arrows of a base item that stacks to 99: one item of 250, the original untouched (0x00759740).
        assert_eq!(s.with(|f| buy(f, store, hero, arrows, 250)), Ok(250 * 16));
        assert_eq!(s.held(hero), [("arrows".to_owned(), 250)]);
        assert_eq!(s.held(store), [("arrows".to_owned(), 1)]);
        assert!(s.item_infinite(arrows));
        // A finite stack splits only for 0 < n < its stack: n at the stack takes the item itself.
        let finite = s.with(|f| f.create_items("arrows", store, 4, "finite", true));
        assert_eq!(s.with(|f| f.split_off(finite, 4)), None);
        assert_eq!(s.with(|f| f.split_off(finite, 0)), None);
        assert!(s.with(|f| f.split_off(finite, 3)).is_some());
    }

    /// `HandleMessage_SellItemMessage` 0x007EC740 and `BuyItemMessage` 0x007ED340: a count of several items that do not stack is
    /// one of each item of the group, so the count asked is the count that changes hands (and no more, whatever the group holds).
    #[test]
    fn a_count_of_unstackable_items_changes_hands_one_by_one_up_to_the_count() {
        let mut s = scene(stock_of(
            &[("sword", 1, false), ("sword", 1, false), ("sword", 1, false)],
            |d| {
                d.gold = 500;
            },
        ));
        let (store, hero) = (s.store, s.hero);
        for i in s.world.get(store).unwrap().inventory.clone() {
            s.world.get_mut(i).unwrap().item.as_mut().unwrap().props.stacking_group = 7.0;
        }
        let first = s.world_first(store);
        assert!(
            s.with(|f| handle_message_buy_item_message(f, store, hero, first, 2))
                .is_ok()
        );
        assert_eq!(s.held(hero).len(), 2);
        assert_eq!(s.held(store).len(), 1);
        // Asked for more than the group holds: what there is, and the walk ends well.
        let rest = s.world_first(store);
        assert!(
            s.with(|f| handle_message_buy_item_message(f, store, hero, rest, 5))
                .is_ok()
        );
        assert_eq!(s.held(hero).len(), 3);
        // Sold back, two of the three.
        let mine = s.world_first(hero);
        for i in s.world.backpack(hero).to_vec() {
            s.world.get_mut(i).unwrap().item.as_mut().unwrap().props.stacking_group = 9.0;
        }
        assert!(
            s.with(|f| handle_message_sell_item_message(f, store, hero, mine, 2))
                .is_ok()
        );
        assert_eq!((s.held(hero).len(), s.held(store).len()), (1, 2));
    }

    #[test]
    fn an_infinite_item_is_bought_as_a_copy_and_stays() {
        let mut s = scene(stock_of(&[("potion", 1, true)], |_| {}));
        let (store, hero) = (s.store, s.hero);
        let potion = s.world.get(store).unwrap().inventory[0];
        assert!(s.item_infinite(potion));
        assert_eq!(s.with(|f| buy(f, store, hero, potion, 1)), Ok(150));
        assert_eq!(s.with(|f| buy(f, store, hero, potion, 1)), Ok(150));
        // The store still has it, infinite; the copies are not.
        assert_eq!(s.held(store), [("potion".to_owned(), 1)]);
        assert!(s.item_infinite(potion));
        let copies = s.world.backpack(hero).to_vec();
        assert_eq!(copies.len(), 2);
        assert!(
            copies
                .iter()
                .all(|c| !s.item_infinite(*c) && trade_of(&s.world, *c) == 1)
        );
        assert_eq!(s.purse(), 700);
    }

    impl Scene {
        fn item_infinite(&self, item: u32) -> bool {
            self.world.get(item).unwrap().item.as_ref().unwrap().props.infinite
        }
    }

    #[test]
    fn a_purchase_over_the_purse_is_refused_and_changes_nothing() {
        let mut s = scene(stock_of(&[("arrows", 3, false)], |_| {}));
        let (store, hero) = (s.store, s.hero);
        let arrows = s.world.get(store).unwrap().inventory[0];
        s.world.get_mut(hero).unwrap().state.insert("money", 40);
        assert_eq!(s.with(|f| buy(f, store, hero, arrows, 3)), Err(Refused::TooDear));
        assert_eq!((s.purse(), stack(&s.world, arrows)), (40, 3));
        assert_eq!(s.with(|f| buy(f, store, hero, arrows, 2)), Ok(32));
        assert_eq!(s.purse(), 8);
    }

    /// `Store::BuyItem` (0x007ECF00) prices the count as it came (0x007ECF64), not cut to the stack: 5 of a stack of 3 at 16
    /// each costs 80, which a purse of 60 does not cover.
    #[test]
    fn buy_item_prices_the_uncut_count() {
        let mut s = scene(stock_of(&[("arrows", 3, false)], |_| {}));
        let (store, hero) = (s.store, s.hero);
        let arrows = s.world.get(store).unwrap().inventory[0];
        s.world.get_mut(hero).unwrap().state.insert("money", 60);
        assert_eq!(s.with(|f| buy(f, store, hero, arrows, 5)), Err(Refused::TooDear));
        s.world.get_mut(hero).unwrap().state.insert("money", 100);
        assert_eq!(s.with(|f| buy(f, store, hero, arrows, 5)), Ok(80));
        assert!(s.held(store).is_empty());
    }

    /// `Store::BuyItem` (0x007ECF00) puts a whole stack that did not fit back at the trade state it had (0x007ED0EC).
    #[test]
    fn buy_item_restores_a_whole_stack_the_backpack_refused() {
        let mut s = scene(stock_of(&[("sword", 1, false)], |_| {}));
        let (store, hero) = (s.store, s.hero);
        for _ in 0..crate::game::items::loot::BACKPACK_MAX {
            s.with(|f| f.create_items("sword", hero, 1, "", true));
        }
        let sword = s.world.get(store).unwrap().inventory[0];
        set_trade(&mut s.world, sword, 2);
        assert_eq!(s.with(|f| buy(f, store, hero, sword, 1)), Err(Refused::NoRoom));
        assert_eq!(trade_of(&s.world, sword), 2);
        // Moved back into the store (0x007ED107), no money changing hands.
        assert_eq!(s.world.backpack(store), [sword]);
        assert_eq!(s.world.get(sword).unwrap().item.as_ref().unwrap().owner, store);
        assert_eq!(s.purse(), 1000);
        assert_eq!(s.held(hero).len(), crate::game::items::loot::BACKPACK_MAX);
    }

    /// The store's stock given stacking groups (+0x600), in list order.
    fn grouped(s: &mut Scene, groups: &[f32]) -> Vec<u32> {
        let items = s.world.backpack(s.store).to_vec();
        for (i, g) in items.iter().zip(groups) {
            s.world.get_mut(*i).unwrap().item.as_mut().unwrap().props.stacking_group = *g;
        }
        items
    }

    /// `Store::HandleMessage_BuyItemMessage` (0x007ED391..0x007ED39A): a missing creature refuses, nothing bought.
    #[test]
    fn buy_item_message_needs_its_creature() {
        let mut s = scene(stock_of(&[("sword", 1, false)], |_| {}));
        let store = s.store;
        let sword = s.world_first(store);
        assert_eq!(
            s.with(|f| handle_message_buy_item_message(f, store, OBJECT_INVALID, sword, 1)),
            Err(Refused::NotHeld)
        );
        assert_eq!(
            s.with(|f| handle_message_buy_item_message(f, store, store, sword, 1)),
            Err(Refused::NotHeld),
            "the store is no creature"
        );
        assert_eq!(s.world.backpack(store), [sword]);
    }

    /// `Store::HandleMessage_BuyItemMessage` (0x007ED3A2): a missing item refuses, nothing bought.
    #[test]
    fn buy_item_message_needs_its_item() {
        let mut s = scene(stock_of(&[("sword", 1, false)], |_| {}));
        let (store, hero) = (s.store, s.hero);
        assert_eq!(
            s.with(|f| handle_message_buy_item_message(f, store, hero, 99_999, 2)),
            Err(Refused::NotHeld)
        );
        assert_eq!(s.held(store).len(), 1);
        assert_eq!(s.purse(), 1000);
    }

    /// `Store::HandleMessage_BuyItemMessage` (0x007ED3A8..0x007ED4F2): an item that stacks, or a count of one, is one
    /// `BuyItem` of the count.
    #[test]
    fn buy_item_message_buys_a_stack_in_one_purchase_of_the_count() {
        let mut s = scene(stock_of(&[("arrows", 5, false)], |_| {}));
        let (store, hero) = (s.store, s.hero);
        let arrows = s.world_first(store);
        assert_eq!(
            s.with(|f| handle_message_buy_item_message(f, store, hero, arrows, 3)),
            Ok(())
        );
        assert_eq!(s.held(store), [("arrows".to_owned(), 2)]);
        assert_eq!(s.held(hero), [("arrows".to_owned(), 3)]);
        assert_eq!(s.purse(), 1000 - 3 * 16);
    }

    /// `Store::HandleMessage_BuyItemMessage` (0x007ED3EB..0x007ED480): the walk is from the list's start, one of each item of
    /// the message item's stacking group, the others passed over, until the count is bought.
    #[test]
    fn buy_item_message_walks_the_group_from_the_lists_start() {
        let mut s = scene(stock_of(
            &[
                ("sword", 1, false),
                ("potion", 1, false),
                ("sword", 1, false),
                ("sword", 1, false),
            ],
            |_| {},
        ));
        let (store, hero) = (s.store, s.hero);
        let items = grouped(&mut s, &[7.0, 8.0, 7.0, 7.0]);
        // The message names the last sword; the first two of the group are bought.
        assert_eq!(
            s.with(|f| handle_message_buy_item_message(f, store, hero, items[3], 2)),
            Ok(())
        );
        // Which were bought, wherever the buyer's pack puts them (the move's own rule).
        let mut got = s.world.backpack(hero).to_vec();
        got.sort_unstable();
        assert_eq!(got, [items[0], items[2]]);
        assert_eq!(s.world.backpack(store), [items[1], items[3]]);
    }

    /// `Store::HandleMessage_BuyItemMessage` (0x007ED402): a count over what the group holds buys the group and answers true.
    #[test]
    fn buy_item_message_buys_the_whole_group_for_a_larger_count() {
        let mut s = scene(stock_of(&[("sword", 1, false), ("sword", 1, false)], |_| {}));
        let (store, hero) = (s.store, s.hero);
        let items = grouped(&mut s, &[7.0, 7.0]);
        assert_eq!(
            s.with(|f| handle_message_buy_item_message(f, store, hero, items[0], 5)),
            Ok(())
        );
        assert_eq!(s.world.backpack(hero).len(), 2);
        assert!(s.world.backpack(store).is_empty());
    }

    /// `Store::HandleMessage_BuyItemMessage` (0x007ED454, 0x007ED4A0..0x007ED4CE): the group's first infinite item is bought
    /// one at a time for the rest of the count, and the walk ends there.
    #[test]
    fn buy_item_message_buys_the_rest_from_an_infinite_item_and_stops() {
        let mut s = scene(stock_of(
            &[("sword", 1, false), ("potion", 1, true), ("sword", 1, false)],
            |_| {},
        ));
        let (store, hero) = (s.store, s.hero);
        let items = grouped(&mut s, &[7.0, 7.0, 7.0]);
        assert_eq!(
            s.with(|f| handle_message_buy_item_message(f, store, hero, items[0], 4)),
            Ok(())
        );
        let names: Vec<String> = s.held(hero).into_iter().map(|(r, _)| r).collect();
        assert_eq!(names, ["sword", "potion", "potion", "potion"]);
        // The last sword is not reached; the infinite potion stays.
        assert_eq!(s.world.backpack(store), [items[1], items[2]]);
        assert_eq!(s.purse(), 1000 - 10 - 3 * 150);
    }

    /// `Store::HandleMessage_BuyItemMessage` (0x007ED478 to 0x007ED4D2): a refused purchase ends the walk with false; those
    /// bought before it stay bought.
    #[test]
    fn buy_item_message_ends_the_walk_at_a_refusal() {
        let mut s = scene(stock_of(
            &[("sword", 1, false), ("sword", 1, false), ("sword", 1, false)],
            |_| {},
        ));
        let (store, hero) = (s.store, s.hero);
        let items = grouped(&mut s, &[7.0, 7.0, 7.0]);
        s.world.get_mut(hero).unwrap().state.insert("money", 15);
        assert_eq!(
            s.with(|f| handle_message_buy_item_message(f, store, hero, items[0], 3)),
            Err(Refused::TooDear)
        );
        assert_eq!(s.world.backpack(hero), [items[0]]);
        assert_eq!(s.world.backpack(store), [items[1], items[2]]);
        assert_eq!(s.purse(), 5);
    }

    /// `Store::HandleMessage_BuyItemMessage` (0x007641D0, `ArrayItemIteratorImpl::Current` 0x00764250): the walk is over a copy
    /// of the list taken at its start, so the items bought out of it do not make the walk pass any by.
    #[test]
    fn buy_item_message_walks_a_copy_of_the_list() {
        let mut s = scene(stock_of(
            &[("sword", 1, false), ("sword", 1, false), ("sword", 1, false)],
            |_| {},
        ));
        let (store, hero) = (s.store, s.hero);
        let items = grouped(&mut s, &[7.0, 7.0, 7.0]);
        assert_eq!(
            s.with(|f| handle_message_buy_item_message(f, store, hero, items[0], 3)),
            Ok(())
        );
        // All three, wherever the buyer's pack puts them (the move's own rule).
        let mut got = s.world.backpack(hero).to_vec();
        got.sort_unstable();
        assert_eq!(got, items);
        assert!(s.world.backpack(store).is_empty());
    }

    /// `Store::HandleMessage_BuyItemMessage` (0x007ED3AC, `JLE`): a count of one is not walked: the message's own item is
    /// bought, whatever its place in its group.
    #[test]
    fn buy_item_message_buys_the_named_item_for_a_count_of_one() {
        let mut s = scene(stock_of(&[("sword", 1, false), ("sword", 1, false)], |_| {}));
        let (store, hero) = (s.store, s.hero);
        let items = grouped(&mut s, &[7.0, 7.0]);
        assert_eq!(
            s.with(|f| handle_message_buy_item_message(f, store, hero, items[1], 1)),
            Ok(())
        );
        assert_eq!(s.world.backpack(hero), [items[1]]);
        assert_eq!(s.world.backpack(store), [items[0]]);
    }

    /// `Store::HandleMessage_BuyItemMessage` (0x007ED4C6 to 0x007ED4D2): a refusal among the purchases of an infinite item
    /// ends them with false; those bought before it stay bought.
    #[test]
    fn buy_item_message_ends_an_infinite_items_purchases_at_a_refusal() {
        let mut s = scene(stock_of(&[("potion", 1, true)], |_| {}));
        let (store, hero) = (s.store, s.hero);
        let potion = s.world_first(store);
        s.world.get_mut(hero).unwrap().state.insert("money", 200);
        assert_eq!(
            s.with(|f| handle_message_buy_item_message(f, store, hero, potion, 3)),
            Err(Refused::TooDear)
        );
        assert_eq!(s.held(hero), [("potion".to_owned(), 1)]);
        assert_eq!(s.world.backpack(store), [potion]);
        assert_eq!(s.purse(), 50);
    }

    /// `Store::BuyItem` (0x007ECF8F, `JG`): only a price above the purse refuses; one equal to it is paid, the purse left at 0.
    #[test]
    fn buy_item_buys_at_a_price_equal_to_the_purse() {
        let mut s = scene(stock_of(&[("sword", 1, false)], |_| {}));
        let (store, hero) = (s.store, s.hero);
        let sword = s.world_first(store);
        s.world.get_mut(hero).unwrap().state.insert("money", 10);
        assert_eq!(s.with(|f| buy(f, store, hero, sword, 1)), Ok(10));
        assert_eq!(s.purse(), 0);
        assert_eq!(s.world.backpack(hero), [sword]);
    }

    /// `Store::BuyItem` (0x007ECFD6, `ForScript_RemoveItem`): a count at or over a finite stack takes the item itself, which
    /// leaves the store for the buyer.
    #[test]
    fn buy_item_takes_the_whole_stack_for_a_count_at_or_over_it() {
        for n in [3, 4] {
            let mut s = scene(stock_of(&[("arrows", 3, false)], |_| {}));
            let (store, hero) = (s.store, s.hero);
            let arrows = s.world_first(store);
            assert_eq!(s.with(|f| buy(f, store, hero, arrows, n)), Ok(n * 16), "n {n}");
            assert!(s.world.backpack(store).is_empty(), "n {n}");
            assert_eq!(s.world.backpack(hero), [arrows], "n {n}");
            assert_eq!(stack(&s.world, arrows), 3, "n {n}");
        }
    }

    /// `Store::BuyItem` (0x007ED025..0x007ED030): the bought item's state is `was != 2`, 0 for an item sold to a store and 1
    /// for any other, read off the store's item before the removal.
    #[test]
    fn buy_item_sets_the_state_to_was_not_two() {
        for (was, now) in [(0, 1), (1, 1), (2, 0)] {
            let mut s = scene(stock_of(&[("sword", 1, false)], |_| {}));
            let (store, hero) = (s.store, s.hero);
            let sword = s.world_first(store);
            set_trade(&mut s.world, sword, was);
            assert!(s.with(|f| buy(f, store, hero, sword, 1)).is_ok(), "was {was}");
            assert_eq!(trade_of(&s.world, sword), now, "was {was}");
        }
    }

    /// `Store::BuyItem` (0x007ED07F..0x007ED090): a store whose money is -1 keeps -1; the buyer still pays.
    #[test]
    fn buy_item_leaves_a_stores_money_of_minus_one() {
        let mut s = scene(stock_of(&[("sword", 1, false)], |d| d.gold = -1));
        let (store, hero) = (s.store, s.hero);
        let sword = s.world_first(store);
        assert_eq!(s.with(|f| buy(f, store, hero, sword, 1)), Ok(10));
        assert_eq!((s.gold(), s.purse()), (-1, 990));
    }

    /// `Store::BuyItem` (0x007ED0B8..0x007ED0D8): a copy of an infinite item the buyer cannot take is destroyed (slot +0x198);
    /// the store keeps its item as it was and no money moves.
    #[test]
    fn buy_item_destroys_an_infinite_items_copy_the_backpack_refused() {
        let mut s = scene(stock_of(&[("potion", 1, true)], |d| d.gold = 500));
        let (store, hero) = (s.store, s.hero);
        for _ in 0..crate::game::items::loot::BACKPACK_MAX {
            s.with(|f| f.create_items("sword", hero, 1, "", true));
        }
        let potion = s.world_first(store);
        assert_eq!(s.with(|f| buy(f, store, hero, potion, 1)), Err(Refused::NoRoom));
        assert_eq!(s.world.backpack(store), [potion]);
        assert!(s.item_infinite(potion));
        assert!(
            s.world
                .backpack(hero)
                .iter()
                .all(|i| s.world.get(*i).unwrap().resref == "sword"),
            "no potion reached the buyer"
        );
        assert_eq!((s.purse(), s.gold()), (1000, 500));
    }

    /// `Store::BuyItem` (0x007ED0DC..0x007ED107): a part of a finite stack the buyer cannot take gets its state back and moves
    /// into the store again, merging onto the stack it was split from.
    #[test]
    fn buy_item_merges_a_refused_part_back_onto_its_stack() {
        let mut s = scene(stock_of(&[("arrows", 20, false)], |d| d.gold = 500));
        let (store, hero) = (s.store, s.hero);
        for _ in 0..crate::game::items::loot::BACKPACK_MAX {
            s.with(|f| f.create_items("sword", hero, 1, "", true));
        }
        let arrows = s.world_first(store);
        assert_eq!(s.with(|f| buy(f, store, hero, arrows, 8)), Err(Refused::NoRoom));
        assert_eq!(s.held(store), [("arrows".to_owned(), 20)]);
        assert_eq!(trade_of(&s.world, s.world_first(store)), 0);
        assert_eq!((s.purse(), s.gold()), (1000, 500));
    }

    /// `Store::BuyItem` (0x007ECFA2, 0x007ED1D4): the global item flags are or'd with 0x404 for the purchase and put back.
    #[test]
    fn buy_item_puts_the_inventory_flags_back() {
        let mut s = scene(stock_of(&[("sword", 1, false)], |_| {}));
        let (store, hero) = (s.store, s.hero);
        let sword = s.world_first(store);
        s.world.inventory_flags = crate::game::items::NO_MERGE;
        assert!(s.with(|f| buy(f, store, hero, sword, 1)).is_ok());
        assert_eq!(s.world.inventory_flags, crate::game::items::NO_MERGE);
        assert_eq!(BUY_ITEM_FLAGS, 0x404);
    }

    /// `Store::BuyItem` (0x007ED1D4): the flags are put back after a purchase the buyer's backpack refused too, the restore
    /// being past the failure's branch.
    #[test]
    fn buy_item_puts_the_inventory_flags_back_after_a_refused_move() {
        let mut s = scene(stock_of(&[("sword", 1, false)], |_| {}));
        let (store, hero) = (s.store, s.hero);
        for _ in 0..crate::game::items::loot::BACKPACK_MAX {
            s.with(|f| f.create_items("sword", hero, 1, "", true));
        }
        let sword = s.world_first(store);
        let before = s.world.inventory_flags;
        assert_eq!(s.with(|f| buy(f, store, hero, sword, 1)), Err(Refused::NoRoom));
        assert_eq!(s.world.inventory_flags, before);
    }

    /// `Store::BuyItem` (0x007ECFA2): the 0x4 of the flags 0x404 holds back the party's "Items received" alert (`CCParty`
    /// OnItemAdded 0x006313A0), which an add into the party's inventory without it raises.
    #[test]
    fn buy_item_raises_no_items_received_alert() {
        let mut s = scene(stock_of(&[("sword", 1, false)], |_| {}));
        let (store, hero) = (s.store, s.hero);
        s.world.get_mut(hero).unwrap().state.insert("follower_state", 1);
        s.with(|f| f.create_items("arrows", hero, 1, "", true));
        assert!(s.world.interface.items_alert, "an add without 0x4 raises it");
        s.world.interface.items_alert = false;
        s.world.set_money(hero, 1000);
        let sword = s.world_first(store);
        assert_eq!(s.with(|f| buy(f, store, hero, sword, 1)), Ok(10));
        assert!(s.world.backpack(hero).contains(&sword));
        assert!(!s.world.interface.items_alert);
        assert_eq!(s.purse(), 990);
    }

    /// `Store::BuyItem` (0x007ECF64, 0x007ECFD6): a count under 1 is priced as one (`GetBuyPrice` 0x007EB7D5) and the removal
    /// takes the whole item (`ItemLocation::Remove`, the `JLE` at 0x00761AA5; -1 is the stack, 0x00761A94).
    #[test]
    fn buy_item_of_a_count_under_one_takes_the_whole_item_at_the_price_of_one() {
        for n in [0, -1] {
            let mut s = scene(stock_of(&[("arrows", 3, false)], |_| {}));
            let (store, hero) = (s.store, s.hero);
            let arrows = s.world_first(store);
            assert_eq!(s.with(|f| buy(f, store, hero, arrows, n)), Ok(16), "n {n}");
            assert!(s.world.backpack(store).is_empty(), "n {n}");
            assert_eq!(s.world.backpack(hero), [arrows], "n {n}");
            assert_eq!(stack(&s.world, arrows), 3, "n {n}");
            assert_eq!(s.purse(), 984, "n {n}");
        }
    }

    /// `Store::HandleMessage_SellItemMessage` (0x007EC740) refuses a message whose creature is missing (0x007EC883).
    #[test]
    fn sell_item_message_needs_its_creature() {
        let mut s = scene(stock_of(&[], |_| {}));
        let (store, hero) = (s.store, s.hero);
        let sword = s.with(|f| f.create_items("sword", hero, 1, "", true));
        assert_eq!(
            s.with(|f| handle_message_sell_item_message(f, store, 0x7fff_0001, sword, 1)),
            Err(Refused::NotHeld)
        );
        assert!(
            s.with(|f| handle_message_sell_item_message(f, store, hero, sword, 1))
                .is_ok()
        );
    }

    #[test]
    fn what_a_store_will_buy_follows_its_lists_money_and_limit() {
        let mut s = scene(stock_of(&[], |d| {
            d.will_not_buy = vec![2];
            d.gold = 20;
            d.max_buy_price = 15;
        }));
        let (store, hero) = (s.store, s.hero);
        let sword = s.with(|f| f.create_items("sword", hero, 1, "", true));
        let potion = s.with(|f| f.create_items("potion", hero, 1, "", true));
        // WillNotBuy: the sword's base item 2 is refused (the potion's 100 copper is too much anyway).
        assert_eq!(s.with(|f| sell(f, store, hero, sword, 1)), Err(Refused::WillNotBuy));
        assert_eq!(s.with(|f| sell(f, store, hero, potion, 1)), Err(Refused::WillNotBuy));
        // WillNotBuy empty: WillOnlyBuy lets only its rows through; MaxBuyPrice is for the whole lot.
        s.world.get_mut(store).unwrap().store = Some(StoreData {
            will_only_buy: vec![27],
            max_buy_price: -1,
            gold: -1,
            ..Default::default()
        });
        assert_eq!(s.with(|f| sell(f, store, hero, sword, 1)), Err(Refused::WillNotBuy));
        // WillNotBuy non-empty and WillOnlyBuy too: WillOnlyBuy is ignored.
        let both = StoreData {
            will_not_buy: vec![30],
            will_only_buy: vec![27],
            ..Default::default()
        };
        s.world.get_mut(store).unwrap().store = Some(both);
        assert!(will_buy(&s.world, store, sword, 1));
        let lot = s.with(|f| f.create_items("sword", hero, 1, "", true));
        s.world.get_mut(store).unwrap().store = Some(StoreData {
            max_buy_price: 2,
            markdown: 100,
            ..Default::default()
        });
        // 7 copper is over the most it pays.
        assert_eq!(s.with(|f| sell(f, store, hero, lot, 1)), Err(Refused::WillNotBuy));
        s.world.get_mut(store).unwrap().store.as_mut().unwrap().max_buy_price = 7;
        assert_eq!(s.with(|f| sell(f, store, hero, lot, 1)), Ok(7));
        // A store's money falls with what it pays, and a sale over what is left is refused.
        s.world.get_mut(store).unwrap().store.as_mut().unwrap().gold = 5;
        assert_eq!(s.with(|f| sell(f, store, hero, sword, 1)), Err(Refused::WillNotBuy));
    }

    /// Gives the store `d` and asks whether it buys `n` of the item at what it pays for them (GetSellPrice, 0x007EBD6D).
    fn takes(s: &mut Scene, d: StoreData, item: u32, n: i32) -> bool {
        s.world.get_mut(s.store).unwrap().store = Some(d);
        let price = pays(&s.world, s.store, item, n);
        will_buy(&s.world, s.store, item, price)
    }

    /// A sword (base item 2, worth 7), arrows (27, 11) and a potion (30, 100), the hero's.
    fn goods(s: &mut Scene) -> (u32, u32, u32) {
        let hero = s.hero;
        (
            s.with(|f| f.create_items("sword", hero, 1, "", true)),
            s.with(|f| f.create_items("arrows", hero, 1, "", true)),
            s.with(|f| f.create_items("potion", hero, 1, "", true)),
        )
    }

    #[test]
    fn will_buy_with_both_lists_empty_takes_any_base_item() {
        let mut s = scene(stock_of(&[], |_| {}));
        let (sword, arrows, potion) = goods(&mut s);
        for item in [sword, arrows, potion] {
            assert!(takes(&mut s, StoreData::default(), item, 1), "item {item}");
        }
    }

    #[test]
    fn will_buy_refuses_a_base_item_in_will_not_buy() {
        let mut s = scene(stock_of(&[], |_| {}));
        let (sword, arrows, potion) = goods(&mut s);
        let d = StoreData {
            will_not_buy: vec![2, 30],
            ..Default::default()
        };
        assert!(!takes(&mut s, d.clone(), sword, 1));
        assert!(!takes(&mut s, d.clone(), potion, 1));
        assert!(takes(&mut s, d, arrows, 1));
    }

    #[test]
    fn will_buy_ignores_will_only_buy_while_will_not_buy_has_an_entry() {
        let mut s = scene(stock_of(&[], |_| {}));
        let (sword, arrows, _) = goods(&mut s);
        let d = StoreData {
            will_not_buy: vec![30],
            will_only_buy: vec![27],
            ..Default::default()
        };
        // The sword is not in WillOnlyBuy, but WillNotBuy alone decides: it passes.
        assert!(takes(&mut s, d, sword, 1));
        // In both lists: WillNotBuy refuses it.
        let d = StoreData {
            will_not_buy: vec![27],
            will_only_buy: vec![27],
            ..Default::default()
        };
        assert!(!takes(&mut s, d, arrows, 1));
    }

    #[test]
    fn will_buy_with_only_will_only_buy_takes_only_its_rows() {
        let mut s = scene(stock_of(&[], |_| {}));
        let (sword, arrows, potion) = goods(&mut s);
        let d = StoreData {
            will_only_buy: vec![27],
            ..Default::default()
        };
        assert!(takes(&mut s, d.clone(), arrows, 1));
        assert!(!takes(&mut s, d.clone(), sword, 1));
        assert!(!takes(&mut s, d, potion, 1));
    }

    /// `Store::SellItem` (0x007EC2C0) asks WillBuy with the count, which prices it as GetSellPrice does: the total for the n, at
    /// the mark-down for an item not bought from a store and the mark-up for one that was.
    #[test]
    fn will_buy_prices_the_whole_count_at_the_sell_price() {
        let mut s = scene(stock_of(&[], |_| {}));
        let hero = s.hero;
        let store = s.store;
        let arrows = s.with(|f| f.create_items("arrows", hero, 2, "", true));
        let d = StoreData {
            max_buy_price: 21,
            ..Default::default()
        };
        // Two arrows at 11 are 22, over the limit of 21, though one alone is within it.
        s.world.get_mut(store).unwrap().store = Some(d);
        assert_eq!(s.with(|f| sell(f, store, hero, arrows, 2)), Err(Refused::WillNotBuy));
        assert_eq!(s.with(|f| sell(f, store, hero, arrows, 1)), Ok(11));
        // Bought from a store, a sword goes back at the mark-up: trunc(3 * 7) = 21 is over 20; not bought, 7 at the mark-down.
        let sword = s.with(|f| f.create_items("sword", hero, 1, "", true));
        s.world.get_mut(store).unwrap().store = Some(StoreData {
            markup: 300,
            max_buy_price: 20,
            ..Default::default()
        });
        set_trade(&mut s.world, sword, 1);
        assert_eq!(s.with(|f| sell(f, store, hero, sword, 1)), Err(Refused::WillNotBuy));
        set_trade(&mut s.world, sword, 0);
        assert_eq!(s.with(|f| sell(f, store, hero, sword, 1)), Ok(7));
    }

    #[test]
    fn will_buy_keeps_the_price_within_the_stores_money_minus_one_for_none() {
        let mut s = scene(stock_of(&[], |_| {}));
        let (sword, _, potion) = goods(&mut s);
        let money = |gold| StoreData {
            gold,
            ..Default::default()
        };
        assert!(takes(&mut s, money(7), sword, 1), "the price equal to the money");
        assert!(!takes(&mut s, money(6), sword, 1), "the price over the money");
        assert!(takes(&mut s, money(-1), potion, 1), "no limit");
        assert!(!takes(&mut s, money(0), sword, 1));
    }

    #[test]
    fn will_buy_keeps_the_price_within_max_buy_price_minus_one_for_none() {
        let mut s = scene(stock_of(&[], |_| {}));
        let (sword, _, potion) = goods(&mut s);
        let limit = |max_buy_price| StoreData {
            max_buy_price,
            ..Default::default()
        };
        assert!(takes(&mut s, limit(7), sword, 1), "the price at the limit");
        assert!(!takes(&mut s, limit(6), sword, 1), "the price over the limit");
        assert!(takes(&mut s, limit(-1), potion, 1), "no limit");
        assert!(!takes(&mut s, limit(0), sword, 1));
    }

    #[test]
    fn will_buy_needs_the_type_and_both_limits_at_once() {
        let mut s = scene(stock_of(&[], |_| {}));
        let (sword, _, _) = goods(&mut s);
        let d = |will_not_buy: Vec<i32>, gold, max_buy_price| StoreData {
            will_not_buy,
            gold,
            max_buy_price,
            ..Default::default()
        };
        assert!(takes(&mut s, d(vec![], 10, 10), sword, 1));
        assert!(
            !takes(&mut s, d(vec![2], 10, 10), sword, 1),
            "the type refused, the price within both"
        );
        assert!(
            !takes(&mut s, d(vec![], 6, 10), sword, 1),
            "the money short, the limit met"
        );
        assert!(
            !takes(&mut s, d(vec![], 10, 6), sword, 1),
            "the limit short, the money met"
        );
        assert!(
            !takes(&mut s, d(vec![], -1, 6), sword, 1),
            "no money limit does not lift MaxBuyPrice"
        );
        assert!(
            !takes(&mut s, d(vec![], 6, -1), sword, 1),
            "no MaxBuyPrice does not lift the money"
        );
    }

    /// `Store::SellItem` (0x007EC329-0x007EC330): a sale WillBuy refuses returns before anything moves.
    #[test]
    fn a_sale_will_buy_refuses_moves_neither_the_item_nor_the_money() {
        let mut s = scene(stock_of(&[], |d| {
            d.will_not_buy = vec![2];
            d.gold = 500;
        }));
        let (store, hero) = (s.store, s.hero);
        let sword = s.with(|f| f.create_items("sword", hero, 1, "", true));
        assert_eq!(s.with(|f| sell(f, store, hero, sword, 1)), Err(Refused::WillNotBuy));
        assert_eq!((s.purse(), s.gold()), (1000, 500));
        assert_eq!(s.held(hero), [("sword".to_owned(), 1)]);
        assert!(s.held(store).is_empty());
        assert_eq!(trade_of(&s.world, sword), 0);
    }

    /// A store paying an item's value (mark-down 100), with the money given, and `n` arrows (worth 11 each) the hero holds.
    fn arrows_for_sale(gold: i32, n: i32) -> (Scene, u32) {
        let mut s = scene(stock_of(&[], |d| {
            d.markdown = 100;
            d.gold = gold;
        }));
        let hero = s.hero;
        let arrows = s.with(|f| f.create_items("arrows", hero, n, "", true));
        (s, arrows)
    }

    fn owner_of(s: &Scene, item: u32) -> u32 {
        s.world.get(item).unwrap().item.as_ref().unwrap().owner
    }

    /// `Store::SellItem` (0x007EC319): no item, no sale, and nothing changes.
    #[test]
    fn sell_item_of_no_item_is_refused_and_changes_nothing() {
        let (mut s, _) = arrows_for_sale(500, 3);
        let (store, hero) = (s.store, s.hero);
        assert!(s.with(|f| sell(f, store, hero, 987_654, 1)).is_err());
        assert_eq!((s.purse(), s.gold()), (1000, 500));
        assert_eq!(s.held(hero), [("arrows".to_owned(), 3)]);
    }

    /// 0x007EC349: the price is for the count as it came, not cut to the stack: 5 of a stack of 3 are paid as 5, and the
    /// limit is checked at that total.
    #[test]
    fn sell_item_pays_a_count_over_the_stack_in_full() {
        let (mut s, arrows) = arrows_for_sale(-1, 3);
        let (store, hero) = (s.store, s.hero);
        assert_eq!(s.with(|f| sell(f, store, hero, arrows, 5)), Ok(55));
        assert_eq!(s.purse(), 1055);
        assert!(s.held(hero).is_empty());
        assert_eq!(s.held(store), [("arrows".to_owned(), 3)]);
        // A limit of 40 covers the 3 held (33) but not the 5 asked (55).
        let (mut s, arrows) = arrows_for_sale(-1, 3);
        let (store, hero) = (s.store, s.hero);
        s.world.get_mut(store).unwrap().store.as_mut().unwrap().max_buy_price = 40;
        assert_eq!(s.with(|f| sell(f, store, hero, arrows, 5)), Err(Refused::WillNotBuy));
        assert_eq!(s.held(hero), [("arrows".to_owned(), 3)]);
    }

    /// GetSellPrice prices a count under 1 as one; `ItemLocation::Remove` (0x00761AA3) takes the whole item for it.
    #[test]
    fn sell_item_of_a_count_under_one_sells_the_whole_stack_at_one_price() {
        for n in [0, -1] {
            let (mut s, arrows) = arrows_for_sale(-1, 3);
            let (store, hero) = (s.store, s.hero);
            assert_eq!(s.with(|f| sell(f, store, hero, arrows, n)), Ok(11), "count {n}");
            assert!(s.held(hero).is_empty(), "count {n}");
            assert_eq!(s.held(store), [("arrows".to_owned(), 3)], "count {n}");
            assert_eq!(s.purse(), 1011, "count {n}");
        }
    }

    /// 0x007EC37E -> `ItemLocation::Remove` 0x00761AAB: 0 < n < the stack sells a split-off part; the original stays with the
    /// seller, holding the rest.
    #[test]
    fn sell_item_of_part_of_a_stack_sells_a_split_off_part() {
        let (mut s, arrows) = arrows_for_sale(-1, 10);
        let (store, hero) = (s.store, s.hero);
        assert_eq!(s.with(|f| sell(f, store, hero, arrows, 4)), Ok(44));
        assert_eq!(owner_of(&s, arrows), hero);
        assert_eq!(stack(&s.world, arrows), 6);
        assert_eq!(s.held(store), [("arrows".to_owned(), 4)]);
        assert!(!s.world.backpack(store).contains(&arrows));
    }

    /// `ItemLocation::Remove` 0x00761A7F to 0x00761A88: an infinite item counts as a stack of 0x7FFFFFFF, so a count at its
    /// stack or over it sells a split-off copy of the count and the seller keeps the item as it was.
    #[test]
    fn sell_item_of_an_infinite_item_sells_a_copy_and_keeps_the_item() {
        for n in [3, 5] {
            let (mut s, arrows) = arrows_for_sale(-1, 3);
            let (store, hero) = (s.store, s.hero);
            s.world.get_mut(arrows).unwrap().item.as_mut().unwrap().props.infinite = true;
            assert_eq!(s.with(|f| sell(f, store, hero, arrows, n)), Ok(11 * n), "count {n}");
            assert_eq!(owner_of(&s, arrows), hero, "count {n}");
            assert_eq!(stack(&s.world, arrows), 3, "count {n}");
            assert_eq!(s.held(hero), [("arrows".to_owned(), 3)], "count {n}");
            assert_eq!(s.held(store), [("arrows".to_owned(), n)], "count {n}");
            assert!(!s.world.backpack(store).contains(&arrows), "count {n}");
        }
    }

    /// `ItemLocation::Remove` 0x00761AA7: a count at the stack sells the item itself.
    #[test]
    fn sell_item_of_the_whole_stack_sells_the_item_itself() {
        let (mut s, arrows) = arrows_for_sale(-1, 3);
        let (store, hero) = (s.store, s.hero);
        assert_eq!(s.with(|f| sell(f, store, hero, arrows, 3)), Ok(33));
        assert_eq!(owner_of(&s, arrows), store);
        assert_eq!(s.world.backpack(store), [arrows]);
    }

    /// 0x007EC3AF-0x007EC3BA: what is sold goes to state 0 if it was bought from a store (1), else to 2.
    #[test]
    fn sell_item_sets_the_trade_state_before_the_move() {
        for (was, now) in [(0, 2), (1, 0), (2, 2)] {
            let (mut s, arrows) = arrows_for_sale(-1, 1);
            let (store, hero) = (s.store, s.hero);
            set_trade(&mut s.world, arrows, was);
            assert!(s.with(|f| sell(f, store, hero, arrows, 1)).is_ok(), "state {was}");
            assert_eq!(trade_of(&s.world, arrows), now, "state {was}");
        }
    }

    /// 0x007EC40F-0x007EC444: on a sale the item is the store's, the store's money falls by the price and the purse rises.
    #[test]
    fn sell_item_moves_the_item_and_the_money() {
        let (mut s, arrows) = arrows_for_sale(500, 2);
        let (store, hero) = (s.store, s.hero);
        assert_eq!(s.with(|f| sell(f, store, hero, arrows, 2)), Ok(22));
        assert_eq!((s.gold(), s.purse()), (478, 1022));
        assert_eq!(owner_of(&s, arrows), store);
    }

    /// 0x007EC415: a store whose money is -1 keeps -1; the seller is paid all the same.
    #[test]
    fn sell_item_to_an_infinite_store_keeps_its_money_and_pays() {
        let (mut s, arrows) = arrows_for_sale(-1, 2);
        let (store, hero) = (s.store, s.hero);
        assert_eq!(s.with(|f| sell(f, store, hero, arrows, 2)), Ok(22));
        assert_eq!((s.gold(), s.purse()), (-1, 1022));
    }

    /// 0x007EC424-0x007EC444: the money goes to the message's creature (+0xBF0 -> +0x28), not to whoever held the item.
    #[test]
    fn sell_item_pays_the_messages_creature_not_the_holder() {
        let (mut s, _) = arrows_for_sale(-1, 1);
        let (store, hero) = (s.store, s.hero);
        let area = s.world.get(hero).unwrap().area;
        let other = s.world.add(ObjectType::Creature, "other", "other", area, Vec3::ZERO);
        s.world.get_mut(other).unwrap().state.insert("money", 0);
        let arrows = s.with(|f| f.create_items("arrows", other, 2, "", true));
        assert_eq!(s.with(|f| sell(f, store, hero, arrows, 2)), Ok(22));
        assert_eq!((s.purse(), s.world.money(other)), (1022, 0));
    }

    /// A store paying an item's value (mark-down 100) with the money given.
    fn paying_store(gold: i32) -> Scene {
        scene(stock_of(&[], |d| {
            d.markdown = 100;
            d.gold = gold;
        }))
    }

    /// Swords (worth 7, not stacking) made in `who`'s backpack in order, each in the stacking group given.
    fn swords(s: &mut Scene, who: u32, groups: &[f32]) -> Vec<u32> {
        groups
            .iter()
            .map(|g| {
                let sword = s.with(|f| f.create_items("sword", who, 1, "", true));
                s.world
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

    /// `HandleMessage_SellItemMessage` (0x007EC79D): an item that is not there refuses the message.
    #[test]
    fn sell_item_message_needs_its_item() {
        let mut s = paying_store(-1);
        let (store, hero) = (s.store, s.hero);
        swords(&mut s, hero, &[7.0]);
        assert!(
            s.with(|f| handle_message_sell_item_message(f, store, hero, 987_654, 1))
                .is_err()
        );
        assert!(s.held(store).is_empty());
        assert_eq!(s.purse(), 1000);
    }

    /// 0x007EC7A3 JLE: a count of 1 or less is one SellItem of the count as given; 0 sells the whole stack at one's price.
    #[test]
    fn sell_item_message_of_one_or_less_is_one_sale_of_the_count() {
        let mut s = paying_store(-1);
        let (store, hero) = (s.store, s.hero);
        let arrows = s.with(|f| f.create_items("arrows", hero, 5, "", true));
        assert!(
            s.with(|f| handle_message_sell_item_message(f, store, hero, arrows, 0))
                .is_ok()
        );
        assert_eq!(s.held(store), [("arrows".to_owned(), 5)]);
        assert_eq!(s.purse(), 1011);
        let sword = swords(&mut s, hero, &[7.0])[0];
        assert!(
            s.with(|f| handle_message_sell_item_message(f, store, hero, sword, 1))
                .is_ok()
        );
        assert_eq!(s.purse(), 1018);
        assert!(s.held(hero).is_empty());
    }

    /// 0x007EC7AF: a count of several of an item that stacks is one SellItem of the count: a part of the stack.
    #[test]
    fn sell_item_message_of_a_stacking_item_sells_part_of_its_stack() {
        let mut s = paying_store(-1);
        let (store, hero) = (s.store, s.hero);
        let arrows = s.with(|f| f.create_items("arrows", hero, 10, "", true));
        assert!(
            s.with(|f| handle_message_sell_item_message(f, store, hero, arrows, 4))
                .is_ok()
        );
        assert_eq!(s.held(store), [("arrows".to_owned(), 4)]);
        assert_eq!(s.held(hero), [("arrows".to_owned(), 6)]);
        assert_eq!(s.purse(), 1044);
    }

    /// 0x007EC8A8: the single sale's result is the message's.
    #[test]
    fn sell_item_message_of_one_sale_answers_its_refusal() {
        let mut s = scene(stock_of(&[], |d| d.will_not_buy = vec![27]));
        let (store, hero) = (s.store, s.hero);
        let arrows = s.with(|f| f.create_items("arrows", hero, 3, "", true));
        assert_eq!(
            s.with(|f| handle_message_sell_item_message(f, store, hero, arrows, 3)),
            Err(Refused::WillNotBuy)
        );
        assert_eq!(s.held(hero), [("arrows".to_owned(), 3)]);
    }

    /// 0x007EC7E1-0x007EC85B: several of an item that does not stack are the items of its group in the backpack, from its
    /// start, one at a time, until the count; another group's are not sold, though the message named a later item.
    #[test]
    fn sell_item_message_walks_the_items_group_from_the_backpacks_start() {
        let mut s = paying_store(-1);
        let (store, hero) = (s.store, s.hero);
        let made = swords(&mut s, hero, &[7.0, 9.0, 7.0, 7.0]);
        // The backpack's own order, which the walk follows (not the order the swords were made in).
        let list = s.world.backpack(hero).to_vec();
        let group: Vec<u32> = list.iter().copied().filter(|i| *i != made[1]).collect();
        // The message names the group's last item in the list: the walk still starts at the list's start.
        let named = *group.last().unwrap();
        assert!(
            s.with(|f| handle_message_sell_item_message(f, store, hero, named, 2))
                .is_ok()
        );
        let mut sold = s.world.backpack(store).to_vec();
        sold.sort_unstable();
        let mut first_two = group[..2].to_vec();
        first_two.sort_unstable();
        assert_eq!(sold, first_two);
        let kept: Vec<u32> = list.iter().copied().filter(|i| !first_two.contains(i)).collect();
        assert_eq!(s.world.backpack(hero), kept);
        assert!(kept.contains(&made[1]) && kept.contains(&named));
        assert_eq!(s.purse(), 1014);
    }

    /// The walk's iterator copies the backpack's list (0x007644DE): items sold during it skip none of the group.
    #[test]
    fn sell_item_message_walk_skips_none_as_items_leave() {
        let mut s = paying_store(-1);
        let (store, hero) = (s.store, s.hero);
        let made = swords(&mut s, hero, &[7.0, 7.0, 7.0, 7.0]);
        assert!(
            s.with(|f| handle_message_sell_item_message(f, store, hero, made[0], 4))
                .is_ok()
        );
        assert!(s.held(hero).is_empty());
        assert_eq!(s.world.backpack(store), made);
    }

    /// 0x007EC85D: a group with fewer items than the count is sold whole, and the message succeeds.
    #[test]
    fn sell_item_message_of_more_than_the_group_sells_it_all_and_succeeds() {
        let mut s = paying_store(-1);
        let (store, hero) = (s.store, s.hero);
        let made = swords(&mut s, hero, &[7.0, 7.0]);
        assert_eq!(
            s.with(|f| handle_message_sell_item_message(f, store, hero, made[0], 5)),
            Ok(())
        );
        assert_eq!(s.held(store).len(), 2);
        assert_eq!(s.purse(), 1014);
    }

    /// 0x007EC840 JZ: the first refused sale ends the walk refused; what was sold before it stays sold.
    #[test]
    fn sell_item_message_walk_ends_at_the_first_refusal() {
        // 10 copper pays for one sword of 7, not a second.
        let mut s = paying_store(10);
        let (store, hero) = (s.store, s.hero);
        let made = swords(&mut s, hero, &[7.0, 7.0, 7.0]);
        // The walk follows the backpack's own order: its first item is the one sold.
        let list = s.world.backpack(hero).to_vec();
        assert_eq!(
            s.with(|f| handle_message_sell_item_message(f, store, hero, made[0], 3)),
            Err(Refused::WillNotBuy)
        );
        assert_eq!(s.world.backpack(store), [list[0]]);
        assert_eq!(s.world.backpack(hero), &list[1..]);
        assert_eq!((s.gold(), s.purse()), (3, 1007));
    }

    /// 0x007EC838, 0x007EC8A0: every sale pays the message's creature; the walk is over the item's holder's backpack.
    #[test]
    fn sell_item_message_pays_its_creature_for_another_holders_items() {
        let mut s = paying_store(-1);
        let (store, hero) = (s.store, s.hero);
        let area = s.world.get(hero).unwrap().area;
        let other = s.world.add(ObjectType::Creature, "other", "other", area, Vec3::ZERO);
        s.world.get_mut(other).unwrap().state.insert("money", 0);
        let made = swords(&mut s, other, &[7.0, 7.0]);
        assert!(
            s.with(|f| handle_message_sell_item_message(f, store, hero, made[0], 2))
                .is_ok()
        );
        assert_eq!((s.purse(), s.world.money(other)), (1014, 0));
        assert!(s.world.backpack(other).is_empty());
        // A single sale too.
        let one = swords(&mut s, other, &[7.0])[0];
        assert!(
            s.with(|f| handle_message_sell_item_message(f, store, hero, one, 1))
                .is_ok()
        );
        assert_eq!((s.purse(), s.world.money(other)), (1021, 0));
    }

    /// `Store::ReadFields` (0x007EBE1B, 0x007EBE46): the template's MarkUp and MarkDown are the store's percentages.
    #[test]
    fn a_store_takes_its_templates_mark_up_and_mark_down() {
        let s = scene(stock_of(&[], |d| {
            d.markup = 130;
            d.markdown = 40;
        }));
        assert_eq!(marks(&s.world, s.store), (130, 40));
    }

    /// 0x007EBE08, 0x007EBE33, 0x007EBE56, 0x007EBE75: each value is read over the store's own, so a template without one
    /// leaves the store's 100 per cent, unlimited money and no buy limit.
    #[test]
    fn a_template_without_values_leaves_one_hundred_per_cent_and_no_limits() {
        let d = StoreData::default();
        assert_eq!((d.markup, d.markdown, d.gold, d.max_buy_price), (100, 100, -1, -1));
        let mut s = scene(StoreTemplate::default());
        let (store, hero) = (s.store, s.hero);
        assert_eq!(marks(&s.world, store), (100, 100));
        let potion = s.with(|f| f.create_items("potion", hero, 1, "", true));
        assert!(will_buy(&s.world, store, potion, 1_000_000));
    }

    /// 0x007EBEC0-0x007EBF0F: each WillNotBuy entry's row, in the file's order.
    #[test]
    fn a_store_takes_its_will_not_buy_rows_in_order() {
        let s = scene(stock_of(&[], |d| d.will_not_buy = vec![5, 2, 9]));
        assert_eq!(data(&s.world, s.store).unwrap().will_not_buy, [5, 2, 9]);
    }

    /// 0x007EBF50-0x007EBFF2: each WillOnlyBuy entry's row, in the file's order.
    #[test]
    fn a_store_takes_its_will_only_buy_rows_in_order() {
        let s = scene(stock_of(&[], |d| d.will_only_buy = vec![30, 27]));
        assert_eq!(data(&s.world, s.store).unwrap().will_only_buy, [30, 27]);
    }

    /// 0x007EBED2: an entry without a BaseItem is row 0, and it makes its list non-empty: WillNotBuy then decides alone, so a
    /// sword passes though WillOnlyBuy does not list it, and only an item of base item 0 is refused.
    #[test]
    fn a_list_entry_without_a_base_item_is_row_zero() {
        let mut s = scene(stock_of(&[], |d| {
            d.will_not_buy = vec![0];
            d.will_only_buy = vec![27];
        }));
        let store = s.store;
        let hero = s.hero;
        let sword = s.with(|f| f.create_items("sword", hero, 1, "", true));
        assert!(will_buy(&s.world, store, sword, 1));
        s.world.get_mut(sword).unwrap().item.as_mut().unwrap().base_item = 0;
        assert!(!will_buy(&s.world, store, sword, 1));
    }

    /// 0x007EC040-0x007EC071: every StoreList entry is made in the store, with its StackSize and Infinite, in order.
    #[test]
    fn a_stores_list_entries_are_made_with_their_stack_and_infinite() {
        let s = scene(stock_of(
            &[("arrows", 40, false), ("potion", 1, true), ("sword", 1, false)],
            |_| {},
        ));
        assert_eq!(
            s.held(s.store),
            [
                ("arrows".to_owned(), 40),
                ("potion".to_owned(), 1),
                ("sword".to_owned(), 1)
            ]
        );
        let inv = s.world.get(s.store).unwrap().inventory.clone();
        assert_eq!(
            inv.iter().map(|i| s.item_infinite(*i)).collect::<Vec<_>>(),
            [false, true, false]
        );
    }

    /// 0x007EC073-0x007EC082: `SetMaxInventorySize(-1)`, no limit: the store takes items past the backpack's most.
    #[test]
    fn a_store_from_its_template_has_no_inventory_limit() {
        let mut s = scene(stock_of(&[], |_| {}));
        let store = s.store;
        assert_eq!(s.world.max_slots(store), -1);
        for _ in 0..=crate::game::items::loot::BACKPACK_MAX {
            s.with(|f| f.create_items("sword", store, 1, "", true));
        }
        assert_eq!(s.held(store).len(), crate::game::items::loot::BACKPACK_MAX + 1);
    }

    #[test]
    fn a_store_given_a_template_holds_its_stock_and_values() {
        let s = scene(stock_of(&[("sword", 1, false), ("arrows", 30, true)], |d| {
            d.will_only_buy = vec![27];
        }));
        let d = data(&s.world, s.store).unwrap();
        assert_eq!((d.markup, d.markdown, d.gold, d.max_buy_price), (150, 25, -1, -1));
        assert_eq!(d.will_only_buy, [27]);
        assert_eq!(s.held(s.store), [("sword".to_owned(), 1), ("arrows".to_owned(), 30)]);
        let arrows = s.world.get(s.store).unwrap().inventory[1];
        assert!(s.item_infinite(arrows));
        // An entry that names no Droppable leaves the item as its template made it: not droppable (0x00753710).
        for &item in &s.world.get(s.store).unwrap().inventory {
            assert!(!s.world.get(item).unwrap().item.as_ref().unwrap().droppable);
        }
    }

    /// Runs one script command over the cells pushed in order (the last on top) and gives its result and the stack left.
    fn run(w: &mut World, command: u16, args: u8, cells: &[Value]) -> (Result<(), String>, Vec<Value>) {
        use crate::scripting::machine::{Op, Script};
        use std::sync::Arc;
        let mut ops: Vec<Op> = cells.iter().cloned().map(Op::Const).collect();
        ops.push(Op::Action { command, args });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let result = machine.run(&script, &mut Functions::new(w)).map_err(|e| e.to_string());
        (result, machine.stack().to_vec())
    }

    fn store_with_gold(gold: i32) -> Scene {
        scene(stock_of(&[], |d| d.gold = gold))
    }

    #[test]
    fn get_store_money_pushes_the_stores_money() {
        let mut s = store_with_gold(500);
        let store = s.store;
        let (result, stack) = run(&mut s.world, GET_STORE_MONEY, 1, &[Value::Object(store)]);
        assert!(result.is_ok());
        assert_eq!(stack, [Value::Int(500)]);
    }

    #[test]
    fn get_store_money_pushes_an_infinite_stores_minus_one_as_kept() {
        let mut s = store_with_gold(-1);
        let store = s.store;
        let (_, stack) = run(&mut s.world, GET_STORE_MONEY, 1, &[Value::Object(store)]);
        assert_eq!(stack, [Value::Int(-1)]);
        // Money of 0 is pushed as 0, not taken for "no store".
        let mut s = store_with_gold(0);
        let store = s.store;
        let (_, stack) = run(&mut s.world, GET_STORE_MONEY, 1, &[Value::Object(store)]);
        assert_eq!(stack, [Value::Int(0)]);
    }

    #[test]
    fn get_store_money_of_a_non_store_or_no_object_pushes_minus_one() {
        let mut s = store_with_gold(500);
        let hero = s.hero;
        for o in [hero, OBJECT_INVALID, 987_654] {
            let (result, stack) = run(&mut s.world, GET_STORE_MONEY, 1, &[Value::Object(o)]);
            assert!(result.is_ok());
            assert_eq!(stack, [Value::Int(-1)], "object {o}");
        }
    }

    #[test]
    fn get_store_money_with_no_object_to_pop_fails_and_pushes_nothing() {
        let mut s = store_with_gold(500);
        for cells in [vec![], vec![Value::Int(7)], vec![Value::String("store".into())]] {
            let (result, stack) = run(&mut s.world, GET_STORE_MONEY, 1, &cells);
            assert!(result.is_err());
            assert!(stack.len() <= cells.len(), "nothing pushed");
            assert!(!stack.contains(&Value::Int(500)));
        }
    }

    #[test]
    fn set_store_money_pushes_the_money_leaves_n_money_and_sets_nothing() {
        let mut s = store_with_gold(500);
        let store = s.store;
        let (result, stack) = run(
            &mut s.world,
            SET_STORE_MONEY,
            2,
            &[Value::Int(42), Value::Object(store)],
        );
        assert!(result.is_ok());
        assert_eq!(stack, [Value::Int(42), Value::Int(500)]);
        assert_eq!(s.gold(), 500);
    }

    #[test]
    fn get_store_max_buy_price_pushes_the_limit_as_kept_not_the_money() {
        for limit in [300, 0, -1] {
            let mut s = scene(stock_of(&[], |d| {
                d.gold = 500;
                d.max_buy_price = limit;
            }));
            let store = s.store;
            let (result, stack) = run(&mut s.world, GET_STORE_MAX_BUY_PRICE, 1, &[Value::Object(store)]);
            assert!(result.is_ok());
            assert_eq!(stack, [Value::Int(limit)]);
        }
    }

    #[test]
    fn get_store_max_buy_price_of_a_non_store_or_no_object_pushes_minus_one() {
        let mut s = scene(stock_of(&[], |d| d.max_buy_price = 300));
        let hero = s.hero;
        for o in [hero, OBJECT_INVALID, 987_654] {
            let (result, stack) = run(&mut s.world, GET_STORE_MAX_BUY_PRICE, 1, &[Value::Object(o)]);
            assert!(result.is_ok());
            assert_eq!(stack, [Value::Int(-1)], "object {o}");
        }
    }

    #[test]
    fn get_store_max_buy_price_with_no_object_to_pop_fails_and_pushes_nothing() {
        let mut s = scene(stock_of(&[], |d| d.max_buy_price = 300));
        for cells in [vec![], vec![Value::Int(7)], vec![Value::String("store".into())]] {
            let (result, stack) = run(&mut s.world, GET_STORE_MAX_BUY_PRICE, 1, &cells);
            assert!(result.is_err());
            assert!(stack.len() <= cells.len(), "nothing pushed");
            assert!(!stack.contains(&Value::Int(300)));
        }
    }

    fn priced_store() -> Scene {
        scene(stock_of(&[], |d| {
            d.gold = 500;
            d.max_buy_price = 300;
        }))
    }

    #[test]
    fn set_store_max_buy_price_writes_the_int_as_given_and_nothing_else() {
        for v in [1000, 0, -1, -50] {
            let mut s = priced_store();
            let store = s.store;
            let (result, _) = run(
                &mut s.world,
                SET_STORE_MAX_BUY_PRICE,
                2,
                &[Value::Int(v), Value::Object(store)],
            );
            assert!(result.is_ok());
            let d = data(&s.world, store).unwrap();
            assert_eq!((d.max_buy_price, d.gold, d.markup, d.markdown), (v, 500, 150, 25));
        }
    }

    #[test]
    fn set_store_max_buy_price_on_a_non_store_or_no_object_changes_nothing() {
        let mut s = priced_store();
        let hero = s.hero;
        for o in [hero, OBJECT_INVALID, 987_654] {
            let (result, stack) = run(
                &mut s.world,
                SET_STORE_MAX_BUY_PRICE,
                2,
                &[Value::Int(9), Value::Object(o)],
            );
            assert!(result.is_ok());
            assert!(stack.is_empty(), "both arguments consumed");
            assert_eq!(data(&s.world, s.store).unwrap().max_buy_price, 300);
        }
    }

    #[test]
    fn set_store_max_buy_price_with_a_failed_pop_fails_and_sets_nothing() {
        let mut s = priced_store();
        let store = s.store;
        // The object pop fails (an int on top), and the int pop fails (nothing, or a string, under the store).
        for cells in [
            vec![Value::Int(9), Value::Int(9)],
            vec![Value::Object(store)],
            vec![Value::String("x".into()), Value::Object(store)],
        ] {
            let (result, _) = run(&mut s.world, SET_STORE_MAX_BUY_PRICE, 2, &cells);
            assert!(result.is_err());
            assert_eq!(data(&s.world, store).unwrap().max_buy_price, 300);
        }
    }

    #[test]
    fn set_store_max_buy_price_pushes_nothing() {
        let mut s = priced_store();
        let store = s.store;
        let (result, stack) = run(
            &mut s.world,
            SET_STORE_MAX_BUY_PRICE,
            2,
            &[Value::Int(77), Value::Int(9), Value::Object(store)],
        );
        assert!(result.is_ok());
        assert_eq!(stack, [Value::Int(77)]);
    }

    #[test]
    fn set_store_mark_up_writes_the_int_as_given_and_nothing_else() {
        for v in [300, 0, -20] {
            let mut s = priced_store();
            let store = s.store;
            let (result, _) = run(
                &mut s.world,
                SET_STORE_MARK_UP,
                2,
                &[Value::Int(v), Value::Object(store)],
            );
            assert!(result.is_ok());
            let d = data(&s.world, store).unwrap();
            assert_eq!((d.markup, d.markdown, d.gold, d.max_buy_price), (v, 25, 500, 300));
        }
    }

    #[test]
    fn set_store_mark_up_changes_what_the_store_charges() {
        let mut s = scene(stock_of(&[("sword", 1, false)], |_| {}));
        let store = s.store;
        let sword = s.world_first(store);
        // The sword is worth 7: at the mark-up of 150 the store asks trunc(1.5 * 7) = 10.
        assert_eq!(charges(&s.world, store, sword, 1), 10);
        let (result, _) = run(
            &mut s.world,
            SET_STORE_MARK_UP,
            2,
            &[Value::Int(200), Value::Object(store)],
        );
        assert!(result.is_ok());
        assert_eq!(charges(&s.world, store, sword, 1), 14);
        assert_eq!(marks(&s.world, store), (200, 25));
    }

    #[test]
    fn set_store_mark_up_on_a_non_store_or_no_object_changes_nothing() {
        let mut s = priced_store();
        let hero = s.hero;
        for o in [hero, OBJECT_INVALID, 987_654] {
            let (result, stack) = run(&mut s.world, SET_STORE_MARK_UP, 2, &[Value::Int(9), Value::Object(o)]);
            assert!(result.is_ok());
            assert!(stack.is_empty(), "both arguments consumed");
            assert_eq!(data(&s.world, s.store).unwrap().markup, 150);
        }
    }

    #[test]
    fn set_store_mark_up_with_a_failed_pop_fails_and_sets_nothing() {
        let mut s = priced_store();
        let store = s.store;
        for cells in [
            vec![Value::Int(9), Value::Int(9)],
            vec![Value::Object(store)],
            vec![Value::String("x".into()), Value::Object(store)],
        ] {
            let (result, _) = run(&mut s.world, SET_STORE_MARK_UP, 2, &cells);
            assert!(result.is_err());
            assert_eq!(data(&s.world, store).unwrap().markup, 150);
        }
    }

    #[test]
    fn set_store_mark_up_pushes_nothing() {
        let mut s = priced_store();
        let store = s.store;
        let (result, stack) = run(
            &mut s.world,
            SET_STORE_MARK_UP,
            2,
            &[Value::Int(77), Value::Int(9), Value::Object(store)],
        );
        assert!(result.is_ok());
        assert_eq!(stack, [Value::Int(77)]);
    }

    #[test]
    fn set_store_mark_down_takes_the_store_from_the_top_and_the_int_under_it() {
        let mut s = priced_store();
        let store = s.store;
        // The store as the object on top, the mark-down under it: it is set.
        let (result, _) = run(
            &mut s.world,
            SET_STORE_MARK_DOWN,
            2,
            &[Value::Int(60), Value::Object(store)],
        );
        assert!(result.is_ok());
        assert_eq!(data(&s.world, store).unwrap().markdown, 60);
        // The two the other way round: the object pop finds an int and the command fails.
        let (result, _) = run(
            &mut s.world,
            SET_STORE_MARK_DOWN,
            2,
            &[Value::Object(store), Value::Int(70)],
        );
        assert!(result.is_err());
        assert_eq!(data(&s.world, store).unwrap().markdown, 60);
    }

    #[test]
    fn set_store_mark_down_writes_the_int_as_given() {
        for v in [300, 0, -20, 1_000_000] {
            let mut s = priced_store();
            let store = s.store;
            let (result, _) = run(
                &mut s.world,
                SET_STORE_MARK_DOWN,
                2,
                &[Value::Int(v), Value::Object(store)],
            );
            assert!(result.is_ok());
            assert_eq!(data(&s.world, store).unwrap().markdown, v);
        }
    }

    #[test]
    fn set_store_mark_down_leaves_the_other_values() {
        let mut s = priced_store();
        let store = s.store;
        let (result, _) = run(
            &mut s.world,
            SET_STORE_MARK_DOWN,
            2,
            &[Value::Int(80), Value::Object(store)],
        );
        assert!(result.is_ok());
        let d = data(&s.world, store).unwrap();
        assert_eq!((d.markdown, d.markup, d.gold, d.max_buy_price), (80, 150, 500, 300));
    }

    #[test]
    fn set_store_mark_down_changes_what_the_store_pays_not_what_it_charges() {
        let mut s = scene(stock_of(&[("sword", 1, false)], |_| {}));
        let store = s.store;
        let sword = s.world_first(store);
        // The sword is worth 7: at the mark-down of 25 the store pays trunc(0.25 * 7) = 1, and asks 10 at 150.
        assert_eq!(
            (pays(&s.world, store, sword, 1), charges(&s.world, store, sword, 1)),
            (1, 10)
        );
        let (result, _) = run(
            &mut s.world,
            SET_STORE_MARK_DOWN,
            2,
            &[Value::Int(200), Value::Object(store)],
        );
        assert!(result.is_ok());
        assert_eq!(
            (pays(&s.world, store, sword, 1), charges(&s.world, store, sword, 1)),
            (14, 10)
        );
        assert_eq!(marks(&s.world, store), (150, 200));
    }

    #[test]
    fn set_store_mark_down_on_a_non_store_or_no_object_changes_nothing() {
        let mut s = priced_store();
        let hero = s.hero;
        for o in [hero, OBJECT_INVALID, 987_654] {
            let (result, stack) = run(&mut s.world, SET_STORE_MARK_DOWN, 2, &[Value::Int(9), Value::Object(o)]);
            assert!(result.is_ok(), "object {o}");
            assert!(stack.is_empty(), "both arguments consumed");
            assert_eq!(data(&s.world, s.store).unwrap().markdown, 25);
        }
    }

    #[test]
    fn set_store_mark_down_pushes_nothing() {
        let mut s = priced_store();
        let store = s.store;
        let (result, stack) = run(
            &mut s.world,
            SET_STORE_MARK_DOWN,
            2,
            &[Value::Int(77), Value::Int(9), Value::Object(store)],
        );
        assert!(result.is_ok());
        assert_eq!(stack, [Value::Int(77)]);
    }

    #[test]
    fn set_store_mark_down_with_a_failed_pop_fails_and_sets_nothing() {
        let mut s = priced_store();
        let store = s.store;
        // The object pop fails (an int on top), and the int pop fails (nothing, or a string, under the store).
        for cells in [
            vec![Value::Int(9), Value::Int(9)],
            vec![Value::Object(store)],
            vec![Value::String("x".into()), Value::Object(store)],
        ] {
            let (result, _) = run(&mut s.world, SET_STORE_MARK_DOWN, 2, &cells);
            assert!(result.is_err());
            assert_eq!(data(&s.world, store).unwrap().markdown, 25);
        }
    }

    #[test]
    fn get_store_mark_up_and_mark_down_push_the_max_buy_price() {
        for command in [GET_STORE_MARK_UP, GET_STORE_MARK_DOWN] {
            for limit in [300, -1] {
                let mut s = scene(stock_of(&[], |d| {
                    d.gold = 500;
                    d.max_buy_price = limit;
                }));
                let store = s.store;
                let (result, stack) = run(&mut s.world, command, 1, &[Value::Object(store)]);
                assert!(result.is_ok());
                // The store's mark-up is 150 and its mark-down 25: neither is what is pushed.
                assert_eq!(stack, [Value::Int(limit)], "command {command}");
            }
        }
    }

    #[test]
    fn get_store_mark_up_and_mark_down_of_a_non_store_or_no_object_push_one_hundred() {
        let mut s = priced_store();
        let hero = s.hero;
        for command in [GET_STORE_MARK_UP, GET_STORE_MARK_DOWN] {
            for o in [hero, OBJECT_INVALID, 987_654] {
                let (result, stack) = run(&mut s.world, command, 1, &[Value::Object(o)]);
                assert!(result.is_ok());
                assert_eq!(stack, [Value::Int(100)], "command {command}, object {o}");
            }
        }
    }

    #[test]
    fn get_store_mark_up_and_mark_down_with_no_object_to_pop_fail_and_push_nothing() {
        let mut s = priced_store();
        for command in [GET_STORE_MARK_UP, GET_STORE_MARK_DOWN] {
            for cells in [vec![], vec![Value::Int(7)], vec![Value::String("store".into())]] {
                let (result, stack) = run(&mut s.world, command, 1, &cells);
                assert!(result.is_err());
                assert!(stack.len() <= cells.len(), "nothing pushed");
                assert!(!stack.contains(&Value::Int(300)));
                assert!(!stack.contains(&Value::Int(100)));
            }
        }
    }

    fn saved_item(resref: &str) -> crate::game::items::saved::SavedItem {
        crate::game::items::saved::SavedItem {
            resref: resref.into(),
            tag: resref.into(),
            stack: 1,
            ..crate::game::items::saved::SavedItem::default()
        }
    }

    fn data_of(s: &Scene) -> StoreData {
        s.world.get(s.store).unwrap().store.clone().unwrap()
    }

    /// 0x007EC297-0x007EC299: after the item list (whose MaxItems sets the limit first), `SetMaxInventorySize(-1)`.
    #[test]
    fn store_load_from_struct_0x007ec0b0_leaves_the_store_without_a_limit() {
        let mut s = scene(stock_of(&[], |_| {}));
        let store = s.store;
        let items: Vec<_> = (0..3).map(|_| saved_item("sword")).collect();
        let saved = SavedStoreState {
            max_items: Some(1),
            items: &items,
            ..SavedStoreState::default()
        };
        s.with(|f| store_load_from_struct(f, store, &saved));
        assert_eq!(s.world.max_slots(store), crate::game::items::NO_ITEM_LIMIT);
        assert_eq!(
            s.held(store).len(),
            3,
            "every saved item is in, the limit set after them"
        );
        for _ in 0..=crate::game::items::loot::BACKPACK_MAX {
            s.with(|f| f.create_items("sword", store, 1, "", true));
        }
        assert_eq!(s.held(store).len(), crate::game::items::loot::BACKPACK_MAX + 4);
    }

    /// 0x007EC0D5-0x007EC16D: each value read with the current one as its default: the save's where it has one.
    #[test]
    fn store_load_from_struct_0x007ec0b0_takes_the_saved_values_and_keeps_the_rest() {
        let mut s = scene(stock_of(&[], |d| {
            d.gold = 500;
            d.max_buy_price = 200;
        }));
        let store = s.store;
        let saved = SavedStoreState {
            markdown: Some(40),
            markup: Some(120),
            gold: Some(77),
            max_buy_price: Some(60),
            ..SavedStoreState::default()
        };
        s.with(|f| store_load_from_struct(f, store, &saved));
        let d = data_of(&s);
        assert_eq!((d.markup, d.markdown, d.gold, d.max_buy_price), (120, 40, 77, 60));

        let mut s = scene(stock_of(&[], |d| {
            d.gold = 500;
            d.max_buy_price = 200;
        }));
        let store = s.store;
        s.with(|f| store_load_from_struct(f, store, &SavedStoreState::default()));
        let d = data_of(&s);
        assert_eq!((d.markup, d.markdown, d.gold, d.max_buy_price), (150, 25, 500, 200));
    }

    /// `GetRawDword` (0x0047C8E0): a field the struct lists answers its stored value (0x0047C912-0x0047C91D), not the
    /// default, even when that value is 0.
    #[test]
    fn get_raw_dword_0x0047c8e0_a_listed_field_holding_zero_is_taken() {
        let mut s = scene(stock_of(&[], |d| {
            d.gold = 500;
            d.max_buy_price = 200;
        }));
        let store = s.store;
        let saved = SavedStoreState {
            markdown: Some(0),
            markup: Some(0),
            gold: Some(0),
            max_buy_price: Some(0),
            ..SavedStoreState::default()
        };
        s.with(|f| store_load_from_struct(f, store, &saved));
        let d = data_of(&s);
        assert_eq!((d.markup, d.markdown, d.gold, d.max_buy_price), (0, 0, 0, 0));
    }

    /// `GetRawDword` (0x0047C8E0): a field the struct does not list answers the caller's default (0x0047C929), each field
    /// on its own: the ones the save lacks keep their value while the ones it has are taken.
    #[test]
    fn get_raw_dword_0x0047c8e0_an_unlisted_field_answers_the_default() {
        let mut s = scene(stock_of(&[], |d| {
            d.gold = 500;
            d.max_buy_price = 200;
        }));
        let store = s.store;
        let saved = SavedStoreState {
            markup: Some(110),
            gold: Some(9),
            ..SavedStoreState::default()
        };
        s.with(|f| store_load_from_struct(f, store, &saved));
        let d = data_of(&s);
        assert_eq!((d.markup, d.markdown, d.gold, d.max_buy_price), (110, 25, 9, 200));
    }

    /// 0x007EC194-0x007EC1BC, 0x007EC200-0x007EC277: the saved rows after the template's, each list its own.
    #[test]
    fn store_load_from_struct_0x007ec0b0_adds_the_saved_rows_after_the_templates() {
        let mut s = scene(stock_of(&[], |d| {
            d.will_not_buy = vec![3];
            d.will_only_buy = vec![9];
        }));
        let store = s.store;
        let saved = SavedStoreState {
            will_not_buy: &[5, 1],
            will_only_buy: &[2],
            ..SavedStoreState::default()
        };
        s.with(|f| store_load_from_struct(f, store, &saved));
        let d = data_of(&s);
        assert_eq!(d.will_not_buy, [3, 5, 1]);
        assert_eq!(d.will_only_buy, [9, 2]);
    }

    /// The vanilla doubling (0x007EC1A9 appends with no test) changes no trade: a row already listed refuses the same.
    #[test]
    fn store_load_from_struct_0x007ec0b0_a_row_saved_again_refuses_the_same() {
        // The sword's base item is 2, the arrows' 27 (`goods`).
        let mut s = scene(stock_of(&[], |d| d.will_not_buy = vec![2]));
        let store = s.store;
        let (sword, arrows, _) = goods(&mut s);
        let saved = SavedStoreState {
            will_not_buy: &[2],
            ..SavedStoreState::default()
        };
        s.with(|f| store_load_from_struct(f, store, &saved));
        assert!(data_of(&s).will_not_buy.contains(&2));
        assert!(data_of(&s).will_only_buy.is_empty());
        let price = |s: &Scene, item| pays(&s.world, s.store, item, 1);
        assert!(!will_buy(&s.world, store, sword, price(&s, sword)));
        assert!(will_buy(&s.world, store, arrows, price(&s, arrows)));

        let mut s = scene(stock_of(&[], |d| d.will_only_buy = vec![27]));
        let store = s.store;
        let (sword, arrows, _) = goods(&mut s);
        let saved = SavedStoreState {
            will_only_buy: &[27],
            ..SavedStoreState::default()
        };
        s.with(|f| store_load_from_struct(f, store, &saved));
        assert!(will_buy(&s.world, store, arrows, price(&s, arrows)));
        assert!(!will_buy(&s.world, store, sword, price(&s, sword)));
    }

    /// 0x007EC293: the saved list's items go into the store's pack, in the list's order.
    #[test]
    fn store_load_from_struct_0x007ec0b0_puts_the_saved_stock_in_the_store() {
        let mut s = scene(stock_of(&[], |_| {}));
        let store = s.store;
        let items = [saved_item("sword"), saved_item("potion")];
        let saved = SavedStoreState {
            items: &items,
            ..SavedStoreState::default()
        };
        s.with(|f| store_load_from_struct(f, store, &saved));
        let held: Vec<_> = s.held(store).into_iter().map(|(r, _)| r).collect();
        assert_eq!(held, ["sword", "potion"]);
    }

    /// 0x007EC0C8: the object's fields first: a saved event script over the template's, an empty one leaving it.
    #[test]
    fn store_load_from_struct_0x007ec0b0_reads_the_event_script() {
        let mut s = scene(stock_of(&[], |_| {}));
        let store = s.store;
        s.world.get_mut(store).unwrap().script = "store_core".into();
        s.with(|f| store_load_from_struct(f, store, &SavedStoreState::default()));
        assert_eq!(s.world.get(store).unwrap().script, "store_core");
        let saved = SavedStoreState {
            event_script: "my_store",
            ..SavedStoreState::default()
        };
        s.with(|f| store_load_from_struct(f, store, &saved));
        assert_eq!(s.world.get(store).unwrap().script, "my_store");
    }
}
