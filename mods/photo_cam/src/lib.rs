//! Native Bevy ECS port of `DAOPhotoCam` for Paragon.
//!
//! Splits cleanly into:
//! - [`core`]: deterministic free-fly camera math (`FlyCamera`) and session lifecycle (`Session`) with unit tests.
//! - [`plugin`]: Bevy ECS integration reading Paragon's live engine ECS resources directly
//!   (`GameCamera`, `LoadScreen`, `Inputs`, `ScreenshotRequest`) alongside multi-mod coordinators
//!   (`ModCameraDirector`, `ModHudOverrides`, `ModOptionsRegistry`, `ModScaleform`).

pub mod core;
pub mod plugin;

pub use plugin::PhotoCamMod;
