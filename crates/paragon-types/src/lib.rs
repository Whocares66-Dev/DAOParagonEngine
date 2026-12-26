//! Shared game state, effect blueprints and lighting types.

pub mod constants;
pub mod display;
pub mod emitter;
pub mod i18n;
pub mod options;

#[cfg(feature = "ecs")]
pub mod game_mode;
#[cfg(feature = "ecs")]
pub use game_mode::{ExploreOrCombat, GameMode, ModeSlots};

/// What a cutscene actor's light actions (33 to 35) last wrote: the radius, the intensity and the colour (RGB).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(feature = "ecs", derive(bevy_reflect::Reflect))]
pub struct CutsceneLight {
    pub radius: Option<f32>,
    pub intensity: Option<f32>,
    pub colour: Option<[f32; 3]>,
}

/// Duration types from `script.ldf` (`EFFECT_DURATION_TYPE_*`) shared between effects and visual-effect phases.
pub const DURATION_INSTANT: i32 = 1;
pub const DURATION_TEMPORARY: i32 = 2;

/// `SetAtmosphereRGB` parameter id for the area's fog colour (`AtmoFogColor`).
pub const FOG_COLOUR: i32 = 23;

/// Default placeable highlight glow RGB (`GlowLevel::Lit`).
pub const PLACEABLE_GLOW_LIT: [f32; 3] = [70.0 / 255.0, 70.0 / 255.0, 170.0 / 255.0];
