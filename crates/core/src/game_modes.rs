//! The game modes' own rules: character creation, the death screen and party picker, a dialogue's staging.

pub mod chargen;
#[cfg(test)]
mod contract_tests;
pub mod enter_leave;
pub mod game_mode_controller;
pub mod game_mode_explore;
pub mod game_mode_loading;
pub mod game_mode_movie;
pub mod roof_fade;
pub mod screens;
pub mod staging;
