//! The game's Flash interface on Ruffle (issue #19). `gfx` makes the game's Scaleform movies into plain SWFs; with the
//! `ruffle` feature, `player` plays one and hands its frames to Bevy.

mod as2;
pub mod bridge;
pub mod content_movie;
#[cfg(feature = "ruffle")]
pub mod fonts;
pub mod gfx;
pub mod ime;
#[cfg(feature = "ruffle")]
pub mod inline_imports;
pub mod input;
pub mod inventory_movie;
pub mod keys;
#[cfg(feature = "ruffle")]
pub mod layers;
pub mod minimap_movie;
pub mod options_movie;
pub mod patch;
#[cfg(feature = "ruffle")]
pub mod player;
pub mod scale;
#[cfg(feature = "ruffle")]
pub mod smooth;
pub mod sticky;
