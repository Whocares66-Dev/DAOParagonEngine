//! A store's trade (#148): the rules (prices, what a store will buy, splits, infinite items, the purse) are
//! paragon-script's `store` module, where the engine's `Store` is modelled over the script world; this host keeps only the
//! screen (gui_store.rs), which sends the store movie's BuyItem and SellItem to these.

pub use paragon_script::store::{TRADE, buy, marks, sell};
