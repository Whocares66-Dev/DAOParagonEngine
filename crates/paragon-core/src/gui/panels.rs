//! The rules of the interface's screens (#392): what each shows and decides, moved from the app's ui/, as plain data
//! and state in and out. Each screen's file answers the data tree's paths below the roots its movie reads (the tree's
//! get.rs dispatches by root).

pub mod abilities;
pub mod appearance;
pub mod approval;
pub mod army;
pub mod chanters;
mod chargen;
pub mod content;
mod conversation;
pub mod crafting;
mod creature;
pub mod datetime;
pub mod examine;
pub mod fademap;
pub mod fog;
mod hud;
mod inventory;
pub mod item_list;
pub mod item_order;
pub mod journal;
pub mod map;
pub mod messages;
pub mod openers;
pub mod options;
pub mod party;
pub mod popup;
pub mod profile;
pub mod saves;
pub mod store;
pub mod tutorials;
pub mod upgrade;
pub mod world_map;

#[cfg(test)]
mod contract_tests;
