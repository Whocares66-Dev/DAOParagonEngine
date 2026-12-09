//! The game's Flash interface on Ruffle (issue #19). `gfx` and `atlas` make the game's Scaleform movies and pictures
//! into a plain SWF; with the `ruffle` feature, `player` plays one and hands its frames to Bevy.

pub mod atlas;
pub mod bridge;
#[cfg(test)]
mod contract_tests;
pub mod gfx;
pub mod ime;
#[cfg(feature = "ruffle")]
pub mod inline_imports;
pub mod input;
pub mod keys;
#[cfg(feature = "ruffle")]
pub mod layers;
pub mod options_movie;
pub mod patch;
#[cfg(feature = "ruffle")]
pub mod player;
pub mod pointer;
pub mod scale;
#[cfg(feature = "ruffle")]
pub mod smooth;
pub mod sticky;
pub mod tokens;
