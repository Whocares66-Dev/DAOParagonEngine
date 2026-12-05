//! The interface: the game's Flash movies played (gui.rs) and each screen over them, the HUD, the loading screen, the map's fog, the options and the pre-rendered movies.

#[cfg(feature = "gui")]
pub(crate) mod abilities;
#[cfg(feature = "gui")]
pub(crate) mod appearance;
#[cfg(feature = "gui")]
pub(crate) mod approval;
#[cfg(feature = "gui")]
pub(crate) mod army;
#[cfg(feature = "gui")]
pub(crate) mod chanters;
#[cfg(feature = "gui")]
pub(crate) mod content;
#[cfg(feature = "gui")]
pub(crate) mod crafting;
#[cfg(feature = "gui")]
pub(crate) mod credits;
#[cfg(feature = "gui")]
pub(crate) mod datetime;
#[cfg(feature = "gui")]
pub(crate) mod death;
#[cfg(feature = "gui")]
pub(crate) mod examine;
#[cfg(feature = "gui")]
pub(crate) mod fademap;
#[cfg(feature = "gui")]
pub(crate) mod floaty;
#[cfg_attr(not(feature = "gui"), allow(dead_code))]
pub(crate) mod fog;
#[cfg(feature = "gui")]
pub(crate) mod gui;
pub(crate) mod hud;
#[cfg(feature = "gui")]
pub(crate) mod item_order;
#[cfg(feature = "gui")]
pub(crate) mod journal;
pub(crate) mod loadscreen;
#[cfg(feature = "gui")]
pub(crate) mod map;
#[cfg(feature = "gui")]
pub(crate) mod messages;
pub(crate) mod options;
#[cfg(feature = "gui")]
pub(crate) mod options_menu;
#[cfg(feature = "gui")]
pub(crate) mod paperdoll;
#[cfg(feature = "gui")]
pub(crate) mod party;
#[cfg(feature = "gui")]
pub(crate) mod picker_stage;
#[cfg(feature = "gui")]
pub(crate) mod picture;
#[cfg(feature = "gui")]
pub(crate) mod popup;
#[cfg(feature = "gui")]
pub(crate) mod portrait;
#[cfg(feature = "gui")]
pub(crate) mod requirements;
#[cfg(feature = "gui")]
pub(crate) mod saves;
#[cfg(feature = "gui")]
pub(crate) mod scenes;
#[cfg(feature = "gui")]
pub(crate) mod stage;
#[cfg(feature = "gui")]
pub(crate) mod store;
#[cfg(feature = "gui")]
pub(crate) mod tactics;
#[cfg(feature = "gui")]
pub(crate) mod tutorials;
#[cfg(feature = "gui")]
pub(crate) mod upgrade;
pub(crate) mod video;

use bevy::prelude::*;

/// The floaty layer's movie is played (floaty.rs takes the scripts' floaty requests and the barks' lines; dialogue.rs
/// then draws no bark text of its own).
#[derive(Resource)]
pub(crate) struct FloatyLayerPlayed;

/// The scripts' floaty requests dropped where no floaty layer plays them (no interface, or its movie not played).
pub(crate) fn drop_floaty_requests(mut world: ResMut<crate::scripting::ScriptWorld>) {
    if !world.0.interface.floaties.is_empty() {
        world.0.interface.floaties.clear();
    }
}

/// The portraits movie is played (portrait.rs hands it the scripts' calls, `DisplayPortraitMessage`). Here beside the floaty
/// layer's, outside the `gui` feature, so a build without the interface still drops those calls.
#[derive(Resource)]
pub(crate) struct PortraitsPlayed;

/// The scripts' calls into movies dropped where no portraits movie plays them (the exe's target `[ClientExoApp+0x158]` is
/// null): no interface, or its movie not played.
pub(crate) fn drop_movie_calls(mut world: ResMut<crate::scripting::ScriptWorld>) {
    if !world.0.interface.movie_calls.is_empty() {
        world.0.interface.movie_calls.clear();
    }
}
