//! Native Bevy ECS port of `DAOPhotoCam` for Paragon.
//!
//! Splits cleanly into:
//! - [`core`]: deterministic free-fly camera math (`FlyCamera`) and session lifecycle (`Session`) with unit tests.
//! - [`plugin`]: Bevy ECS integration using `paragon-plugin` (`ModCameraDirector`, `ModCameraState`,
//!   `ModHudOverrides`, `ModOptionsRegistry` modal keymaps, `ModScaleform` hosting `photocam.swf` and
//!   `photocam_navbar.swf`, and clean `ModActions::take_screenshot`).

pub mod core;
pub mod plugin;

pub use plugin::PhotoCamMod;
