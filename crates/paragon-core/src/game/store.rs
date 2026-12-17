//! A store: a merchant of an area that exchanges items for money (the exe's `Store`, an object of type 5 with a stock).
//!
//! A store holds its stock (an item location of its own, with no limit), its terms (a mark-up and a mark-down in
//! percent), its purse (copper, or no limit) and the most it pays in one sale (or no limit), and two lists of base
//! items: those it will not buy and those it only buys. It decides nothing about who may trade: no skill, level,
//! reputation or approval enters a trade, and persuasion changes a price only by a script setting a percentage
//! (`SetStoreMarkUp`, as Denerim's discount does). The state of one visit is not on the store but on each item traded
//! ([`StoreMark`]): bought or sold in this visit, so that an item sold back goes at what was paid and an item bought
//! back at what was received.
//!
//! What happens to a store, in order:
//! 1. its area loads it ([`load`]): its template's terms and stock, then the area's own fields or the save's over them;
//! 2. a script opens it (`OpenStore`, [`visit::open`]): the store screen shows it;
//! 3. the player buys and sells ([`trade::buy`], [`trade::sell`]): an item and its price change hands, the item marked;
//! 4. the screen closes ([`visit::close`]): every mark is cleared and the items that were kept apart by their mark
//!    merge into their stacks;
//! 5. its area saves it ([`Store::fields`] and the stock).
//!
//! Nothing drives a store between these: it has no per-frame work (its update slots 86 and 87 are empty, table
//! 0x00B242D4). Its terms are the one place a price is made ([`Store::charges`], [`Store::pays`], [`Store::will_buy`]).

pub mod load;
pub mod trade;
pub mod visit;

#[cfg(test)]
mod contract_tests;

use crate::world::World;

/// What one visit has done to an item (`CCItem+0x5C0`, `StoreFlag`): what makes a trade undone at its own price. The
/// movie reads it as 0, 1 or 2 (`Item.StoreFlag`, [`StoreMark::flag`]). Not saved: every item is unmarked after a load
/// (no reference in `CCItem::SaveToStruct` 0x00754020 or `LoadFromStruct` 0x00758340). A marked item does not stack
/// with an unmarked one (`CCItem::CanMergeWith` compares it, 0x00755AD2), and a part split off keeps it (0x00758E00).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StoreMark {
    #[default]
    Unmarked,
    /// Bought from a store in this visit: a store buys it back at its mark-up.
    Bought,
    /// Sold to a store in this visit: the store sells it back at its mark-down.
    Sold,
}

impl StoreMark {
    /// The number the store movie reads (`Item.StoreFlag`): 0, 1 bought, 2 sold.
    pub fn flag(self) -> i32 {
        match self {
            Self::Unmarked => 0,
            Self::Bought => 1,
            Self::Sold => 2,
        }
    }

    /// The mark an item takes when a store buys it: sold, or unmarked again where it had been bought in this visit (its
    /// sale undoes the purchase; `Store::SellItem` 0x007EC3AF..0x007EC3BA).
    fn after_sale(self) -> Self {
        if self == Self::Bought {
            Self::Unmarked
        } else {
            Self::Sold
        }
    }

    /// The mark an item takes when a store sells it: bought, or unmarked again where the store had bought it in this
    /// visit (`Store::BuyItem` 0x007ED025..0x007ED030).
    fn after_purchase(self) -> Self {
        if self == Self::Sold {
            Self::Unmarked
        } else {
            Self::Bought
        }
    }
}

/// An amount of copper a store keeps, or none at all: -1 to a script and a save (the store's money +0x474 and its most
/// for one sale +0x478, each -1 by default, the constructor 0x007ED830). Only -1 is "no limit": any other number is a
/// limit, a negative one included (a script may set one, unclamped: 0x0065AA60).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Copper {
    Unlimited,
    Amount(i32),
}

impl Copper {
    /// What a script or a save gives: -1 none.
    fn from_raw(raw: i32) -> Self {
        if raw == -1 { Self::Unlimited } else { Self::Amount(raw) }
    }

    /// What a script or a save sees: -1 none.
    fn raw(self) -> i32 {
        match self {
            Self::Unlimited => -1,
            Self::Amount(n) => n,
        }
    }

    /// Whether `price` is within it (`WillBuy` 0x007EBD00: a signed compare, skipped for -1).
    fn covers(self, price: i32) -> bool {
        match self {
            Self::Unlimited => true,
            Self::Amount(n) => price <= n,
        }
    }

    /// Raised by `by` (lowered by a negative one), a plain 32-bit sum; no limit stays no limit (0x007EC40F,
    /// 0x007ED07F).
    fn add(&mut self, by: i32) {
        if let Self::Amount(n) = self {
            *n = n.wrapping_add(by);
        }
    }
}

/// A merchant's terms, purse and lists (`Store` +0x454 to +0x48C); its stock is the store object's inventory.
#[derive(Clone, Debug, PartialEq, Eq, bevy_ecs::component::Component)]
pub struct Store {
    /// The percentage of an item's cost the store sells at (`MarkUp`, +0x454).
    markup: i32,
    /// The percentage of an item's cost the store buys at (`MarkDown`, +0x464).
    markdown: i32,
    /// Its purse (`StoreGold`, +0x474).
    money: Copper,
    /// The most it pays for one sale, the whole count (`MaxBuyPrice`, +0x478).
    max_buy_price: Copper,
    /// Base item rows it does not buy (`WillNotBuy`, +0x47C).
    will_not_buy: Vec<i32>,
    /// Base item rows it only buys, where it has no WillNotBuy (`WillOnlyBuy`, +0x48C).
    will_only_buy: Vec<i32>,
}

impl Default for Store {
    /// A store as the constructor makes it (0x007ED830): 100 percent both ways, no limit to its money or a sale, no
    /// lists.
    fn default() -> Self {
        Self {
            markup: 100,
            markdown: 100,
            money: Copper::Unlimited,
            max_buy_price: Copper::Unlimited,
            will_not_buy: Vec::new(),
            will_only_buy: Vec::new(),
        }
    }
}

/// A store's fields as a file holds them: its template (`.utm`), its area's struct or its save (`STO1`). A number a
/// file lacks is none and leaves the store's own; the rows are added to the store's lists.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StoreFields {
    /// "MarkUp", or the save's 0x3F17 (16151).
    pub markup: Option<i32>,
    /// "MarkDown", or 0x3F16 (16150).
    pub markdown: Option<i32>,
    /// "StoreGold", or 0x3F18 (16152): copper, -1 no limit.
    pub money: Option<i32>,
    /// "MaxBuyPrice", or 0x3F19 (16153): copper, -1 no limit.
    pub max_buy_price: Option<i32>,
    /// Each "WillNotBuy" element's "BaseItem", or the list 0x3F1A (16154).
    pub will_not_buy: Vec<i32>,
    /// Each "WillOnlyBuy" element's "BaseItem", or the list 0x3F1B (16155).
    pub will_only_buy: Vec<i32>,
}

impl Store {
    /// A store made from fields alone, as a template with no stock makes it.
    pub fn from_fields(fields: &StoreFields) -> Self {
        let mut store = Self::default();
        store.read_fields(fields);
        store
    }

    /// The percentage the store sells at.
    pub fn markup(&self) -> i32 {
        self.markup
    }

    /// The percentage the store buys at.
    pub fn markdown(&self) -> i32 {
        self.markdown
    }

    /// Its money in copper, -1 for no limit.
    pub fn money(&self) -> i32 {
        self.money.raw()
    }

    /// `SetStoreMoney`: the copper as given, unclamped, -1 for unlimited funds.
    pub fn set_money(&mut self, copper: i32) {
        self.money = Copper::from_raw(copper);
    }

    /// The most it pays in one sale, -1 for no limit.
    pub fn max_buy_price(&self) -> i32 {
        self.max_buy_price.raw()
    }

    /// `SetStoreMarkUp`: the percentage as given, unclamped (the attribute's setter, 0x0065AAD0).
    pub fn set_markup(&mut self, percent: i32) {
        self.markup = percent;
    }

    /// `SetStoreMarkDown`: the percentage as given, unclamped (0x0065ABC0).
    pub fn set_markdown(&mut self, percent: i32) {
        self.markdown = percent;
    }

    /// `SetStoreMaxBuyPrice`: the copper as given, unclamped, -1 for no limit (0x0065AA60).
    pub fn set_max_buy_price(&mut self, copper: i32) {
        self.max_buy_price = Copper::from_raw(copper);
    }

    /// A file's fields read over the store (`Store::ReadFields` 0x007EBDD0 and `Store::LoadFromStruct` 0x007EC0B0, one
    /// shape): each number the file has replaces the store's; each row is appended to its list, with no test for a row
    /// already there, so a store loaded from a save holds its template's rows twice ([`Store::will_buy`] asks only
    /// whether a row is listed, so no answer changes).
    pub fn read_fields(&mut self, fields: &StoreFields) {
        self.markup = fields.markup.unwrap_or(self.markup);
        self.markdown = fields.markdown.unwrap_or(self.markdown);
        self.money = fields.money.map_or(self.money, Copper::from_raw);
        self.max_buy_price = fields.max_buy_price.map_or(self.max_buy_price, Copper::from_raw);
        self.will_not_buy.extend_from_slice(&fields.will_not_buy);
        self.will_only_buy.extend_from_slice(&fields.will_only_buy);
    }

    /// What a save keeps of the store (`Store::SaveToStruct` 0x007EB510): the four numbers and both lists whole.
    pub fn fields(&self) -> StoreFields {
        StoreFields {
            markup: Some(self.markup),
            markdown: Some(self.markdown),
            money: Some(self.money.raw()),
            max_buy_price: Some(self.max_buy_price.raw()),
            will_not_buy: self.will_not_buy.clone(),
            will_only_buy: self.will_only_buy.clone(),
        }
    }

    /// What the store asks for `count` of an item of per-unit `cost` (`GetBuyPrice` 0x007EB770): at its mark-down where
    /// the item was sold to it in this visit (bought back for what it fetched), else at its mark-up.
    pub fn charges(&self, cost: i32, mark: StoreMark, count: i32) -> i32 {
        let percent = if mark == StoreMark::Sold {
            self.markdown
        } else {
            self.markup
        };
        price(percent, cost, count)
    }

    /// What the store pays for `count` of an item of per-unit `cost` (`GetSellPrice` 0x007EB6F0): at its mark-up where
    /// the item was bought from it in this visit (sold back for what it cost), else at its mark-down.
    pub fn pays(&self, cost: i32, mark: StoreMark, count: i32) -> i32 {
        let percent = if mark == StoreMark::Bought {
            self.markup
        } else {
            self.markdown
        };
        price(percent, cost, count)
    }

    /// Whether the store buys an item of `base_item` for `price` (`WillBuy` 0x007EBD00): the base item not in
    /// WillNotBuy where that has a row, WillOnlyBuy then not looked at; else in WillOnlyBuy where that has a row; and
    /// the price within its money and within the most it pays for one sale.
    pub fn will_buy(&self, base_item: i32, price: i32) -> bool {
        let kind = if self.will_not_buy.is_empty() {
            self.will_only_buy.is_empty() || self.will_only_buy.contains(&base_item)
        } else {
            !self.will_not_buy.contains(&base_item)
        };
        kind && self.money.covers(price) && self.max_buy_price.covers(price)
    }

    /// The store paid `price` for an item it sold (its money up, unless it has no limit).
    fn receive(&mut self, price: i32) {
        self.money.add(price);
    }

    /// The store paid out `price` for an item it bought (its money down, unless it has no limit).
    fn pay_out(&mut self, price: i32) {
        self.money.add(price.wrapping_neg());
    }
}

/// A price: `trunc(percent / 100 x cost) x max(count, 1)` (`GetSellPrice` 0x007EB6F0 and `GetBuyPrice` 0x007EB770, the
/// same instructions). The per-unit product is truncated toward zero before the count (`_ftol2_sse` 0x008E34F0 at
/// 0x007EB74A), so a cost of 1 at 50 percent is free and no rounding is made; the count's product is an integer one
/// (`IMUL` 0x007EB760), a count below 1 counting as one. The per-unit product is the x87's `FILD`, `FDIV` by 100.0
/// (0x00AED110) and `FIMUL`. Use the store movie's double precision division and multiplication so
/// the charge agrees with StoreItemEntry.GetCost and the quantity dialog, including at integer boundaries.
fn price(percent: i32, cost: i32, count: i32) -> i32 {
    let per_unit = f64::from(percent) / 100.0 * f64::from(cost);
    // CVTTSD2SI at 0x008E3505 returns integer indefinite for an out-of-range price;
    // Rust's float cast would instead saturate a positive overflow to i32::MAX.
    let unit = if (f64::from(i32::MIN)..2_147_483_648.0).contains(&per_unit) {
        per_unit as i32
    } else {
        i32::MIN
    };
    unit.wrapping_mul(count.max(1))
}

/// A store's template stock entry (a `.utm`'s StoreList element): the item's template, the entry's StackSize where it
/// has one (the item keeps its own otherwise: `CCItem::ReadEntryFields` 0x00753710), and whether the store holds it in
/// endless supply (`Infinite`, item +0x650).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreStock {
    pub resref: String,
    pub stack: Option<i32>,
    pub infinite: bool,
}

/// A store's template (`.utm`, read by `Store::LoadTemplate` 0x007EB3A0): its fields and its stock.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StoreTemplate {
    pub fields: StoreFields,
    pub items: Vec<StoreStock>,
}

/// The store's mark-up and mark-down, as the store screen shows them; 100 each for an object that is no store.
pub fn marks(world: &World, store: u32) -> (i32, i32) {
    world.store(store).map_or((100, 100), |s| (s.markup, s.markdown))
}

/// What the store asks for `count` of the item as it is now (its cost and its mark); 0 where either is missing.
pub fn charges(world: &World, store: u32, item: u32, count: i32) -> i32 {
    let (Some(s), Some(i)) = (world.store(store), world.item(item)) else {
        return 0;
    };
    s.charges(i.value, i.store_mark, count)
}

/// What the store pays for `count` of the item as it is now; 0 where either is missing.
pub fn pays(world: &World, store: u32, item: u32, count: i32) -> i32 {
    let (Some(s), Some(i)) = (world.store(store), world.item(item)) else {
        return 0;
    };
    s.pays(i.value, i.store_mark, count)
}

/// An item's mark; unmarked for anything that is no item.
fn mark_of(world: &World, item: u32) -> StoreMark {
    world.item(item).map_or(StoreMark::Unmarked, |i| i.store_mark)
}

/// An item's mark set (its attribute's setter, slot +0x54).
fn set_mark(world: &mut World, item: u32, mark: StoreMark) {
    if let Some(i) = world.item_mut(item) {
        i.store_mark = mark;
    }
}

/// Why a buy or a sale did not happen. The exe's handlers answer one byte; the host needs to know only that a purchase
/// found no room (the store's full-pack flash), and a script nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The message reached no store.
    NotAStore,
    /// The message's creature or item does not exist (the handlers' `GetCreatureById` and `GetItemById`).
    Missing,
    /// The buyer's purse is below the price (`BuyItem` 0x007ECF8F).
    TooDear,
    /// The store does not take the item at that price (`WillBuy` 0x007EBD00).
    WillNotBuy,
    /// The item found no place where it was going (the move's answer).
    NoRoom,
}

impl World {
    /// A store's terms, purse and lists (`Store`'s, the object's "as a store" cast (slot +0x50) answering it alone),
    /// the part of the object of id `id`: none for an id naming no object and for an object of another kind.
    pub fn store(&self, id: u32) -> Option<&Store> {
        self.part(id)
    }

    /// [`World::store`], to change it: the part is marked changed, not the object.
    pub fn store_mut(&mut self, id: u32) -> Option<&mut Store> {
        self.part_mut(id)
    }
}
