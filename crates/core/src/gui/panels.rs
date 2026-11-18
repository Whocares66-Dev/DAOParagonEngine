//! The rules of the interface's screens (#392): what each shows and decides, moved from the app's ui/, as plain data and state in and out.

pub mod abilities;
pub mod appearance;
pub mod approval;
pub mod army;
pub mod chanters;
pub mod crafting;
pub mod datetime;
pub mod examine;
pub mod fademap;
pub mod fog;
pub mod item_list;
pub mod item_order;
pub mod journal;
pub mod map;
pub mod messages;
pub mod openers;
pub mod options;
pub mod party;
pub mod popup;
pub mod saves;
pub mod store;
pub mod tutorials;
pub mod upgrade;
pub mod world_map;

#[cfg(test)]
mod contract_tests;
