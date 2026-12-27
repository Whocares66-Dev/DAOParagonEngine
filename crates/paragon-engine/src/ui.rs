//! The interface: the game's Flash movies played (gui.rs) and each screen over them, the HUD, the loading screen, the
//! map's fog, the options and the pre-rendered movies.

#[cfg(feature = "gui")]
mod achievement_popup;
#[cfg(feature = "gui")]
pub mod appearance;
#[cfg(feature = "gui")]
pub mod approval;
#[cfg(feature = "gui")]
pub mod army;
#[cfg(feature = "gui")]
pub mod chanters;
pub mod console;
#[cfg(feature = "gui")]
pub mod content;
#[cfg(feature = "gui")]
pub mod crafting;
#[cfg(feature = "gui")]
pub mod credits;
#[cfg(feature = "gui")]
pub mod datetime;
#[cfg(feature = "gui")]
pub mod death;
#[cfg(feature = "gui")]
pub mod examine;
#[cfg(feature = "gui")]
pub mod fademap;
#[cfg(feature = "gui")]
pub mod floaty;
#[cfg_attr(not(feature = "gui"), allow(dead_code))]
pub mod fog;
#[cfg(feature = "gui")]
pub mod gui;
pub mod hud;
#[cfg(feature = "gui")]
pub mod item_order;
#[cfg(feature = "gui")]
pub mod journal;
pub mod loadscreen;
#[cfg(feature = "gui")]
pub mod map;
pub mod options;
#[cfg(feature = "gui")]
pub mod options_menu;
#[cfg(feature = "gui")]
pub mod paperdoll;
#[cfg(feature = "gui")]
pub mod party;
#[cfg(feature = "gui")]
pub mod picker_stage;
#[cfg(feature = "gui")]
pub mod picture;
#[cfg(feature = "gui")]
pub mod popup;
#[cfg(feature = "gui")]
pub mod portrait;
#[cfg(feature = "gui")]
mod profile;
#[cfg(feature = "gui")]
mod profile_achievements;
#[cfg(feature = "gui")]
mod profile_gallery;
#[cfg(feature = "gui")]
pub mod saves;
#[cfg(feature = "gui")]
pub mod scenes;
#[cfg(feature = "gui")]
pub mod stage;
pub mod stats_overlay;
#[cfg(feature = "gui")]
pub mod store;
#[cfg(feature = "gui")]
pub mod tactics;
#[cfg(feature = "gui")]
pub mod text_entry;
#[cfg(feature = "gui")]
pub mod tutorials;
#[cfg(feature = "gui")]
pub mod ui_scale;
#[cfg(feature = "gui")]
pub mod upgrade;
pub mod video;

use bevy::prelude::*;

/// Non-Flash HUD, video playback, and loading screen.
pub struct UiPlugin;

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        hud::register(app);
        app.add_plugins((
            video::VideoPlugin,
            loadscreen::LoadScreenPlugin,
            stats_overlay::StatsOverlayPlugin,
            console::DeveloperConsolePlugin,
        ));
    }
}

/// The floaty layer's movie is played (floaty.rs takes the scripts' floaty requests and the barks' lines; dialogue.rs
/// then draws no bark text of its own).
#[derive(Resource)]
pub(crate) struct FloatyLayerPlayed;

/// The scripts' floaty requests dropped where no floaty layer plays them (no interface, or its movie not played).
pub(crate) fn drop_floaty_requests(mut interface: ResMut<paragon_core::gui::Interface>) {
    if !interface.floaties.is_empty() {
        interface.floaties.clear();
    }
}
