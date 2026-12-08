//! Whether the sun's shadow maps are on, and when the options change it.
//!
//! The flag is `Renderer::ShadowMaps::SetEnabled`'s (0x00451800): bit 2 of `s_flags` (0x00C1E7E4), set for a nonzero
//! argument and cleared for zero. Two things set it as the options change, both from
//! `CClientOptions::ApplyChangedOptions` (0x005E1370), each only when its option's text differs from the one last
//! applied (the `!=` of 0x004C0E50 on the two texts):
//! - `VideoOptions.EnableShadows` (0x005E18BB, `JZ` over the call when unchanged): the flag takes the option's byte
//!   (0x005E18CD);
//! - `VideoOptions.GraphicsDetailLevel` (0x005E1B77, after the first): `SetGraphicsDetailLevel` (0x00458EB0), which
//!   sets the flag for any level but 0 and clears it for 0 (each of its four branches by the level: 0, 1, 3 and the
//!   rest), whatever `EnableShadows` says, and gives the maps the level (`ShadowMaps::SetDetailLevel`).
//!
//! The option screen changes `EnableShadows` or the level and applies them together at OK, so when both change the
//! level's store is the later one.

mod maps;
mod reach;

pub use maps::{
    CREATED_REACHES, DETAIL_MOST, DefaultShadowOptions, ShadowMaps, ShadowOptions, emitter_lod_distances,
    graphics_detail_of, reaches_of_level, shadows_option_of,
};
pub use reach::{
    FAR_REACH_SQUARED_CREATED, RANGE_OVERRIDE_UNSET, SPLIT_BLEND_FROM, SPLIT_BLEND_REACH, ShadowReach,
    update_splits_slices, update_splits_widened,
};
