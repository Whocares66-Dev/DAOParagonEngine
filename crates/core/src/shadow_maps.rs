//! Whether the sun's shadow maps are on, and when the options change it.
//!
//! The flag is `Renderer::ShadowMaps::SetEnabled`'s (0x00451800): bit 2 of `s_flags` (0x00C1E7E4), set for a nonzero argument and
//! cleared for zero. Two things set it as the options change, both from `CClientOptions::ApplyChangedOptions` (0x005E1370), each
//! only when its option's text differs from the one last applied (the `!=` of 0x004C0E50 on the two texts):
//! - `VideoOptions.EnableShadows` (0x005E18BB, `JZ` over the call when unchanged): the flag takes the option's byte (0x005E18CD);
//! - `VideoOptions.GraphicsDetailLevel` (0x005E1B7C, after the first): `SetGraphicsDetailLevel` (0x00458EB0), which sets the
//!   flag for any level but 0 and clears it for 0 (each of its four branches by the level: 0, 1, 3 and the rest), whatever `EnableShadows` says, and gives the maps the level (`ShadowMaps::SetDetailLevel`).
//!
//! The option screen changes `EnableShadows` or the level and applies them together at OK, so when both change the level's
//! store is the later one.

use crate::panels::options::Options;

/// The most of `VideoOptions.GraphicsDetailLevel`, as the start-up's reader clamps it (0x0040E4F0; the least is 0).
const DETAIL_MOST: i32 = 3;

/// The detail level of the options, clamped as the start-up's reader does (0x0040E4F0).
pub fn graphics_detail_of(options: &Options) -> i32 {
    (options.number("VideoOptions.GraphicsDetailLevel") as i32).clamp(0, DETAIL_MOST)
}

/// `VideoOptions.EnableShadows`, the byte `ApplyChangedOptions` hands `SetEnabled` (0x005E18C1, the client option at +0x4B0).
pub fn shadows_option_of(options: &Options) -> bool {
    options.number("VideoOptions.EnableShadows") != 0.0
}

/// The flag and the level the maps are at, and the options' values last applied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShadowMaps {
    enabled: bool,
    detail: i32,
    applied_shadows: bool,
    applied_detail: i32,
}

impl ShadowMaps {
    /// The maps as the game starts: at the options' level, on when that level is not 0 and `EnableShadows` is set.
    pub fn at_start(options: &Options) -> Self {
        let detail = graphics_detail_of(options);
        let shadows = shadows_option_of(options);
        Self {
            enabled: shadows && detail != 0,
            detail,
            applied_shadows: shadows,
            applied_detail: detail,
        }
    }

    /// `Renderer::ShadowMaps::SetEnabled` (0x00451800): the flag, set for nonzero (0x00451807) and cleared for zero (0x0045180F).
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// `SetGraphicsDetailLevel` (0x00458EB0): the flag is set unless the level is 0, and the maps are given the level.
    pub fn set_graphics_detail_level(&mut self, level: i32) {
        self.set_enabled(level != 0);
        self.detail = level;
    }

    /// `CClientOptions::ApplyChangedOptions` (0x005E1370): the shadows option first (0x005E18BB), then the level (0x005E1B7C),
    /// each where it differs from the value last applied.
    pub fn apply_changed_options(&mut self, options: &Options) {
        let shadows = shadows_option_of(options);
        if shadows != self.applied_shadows {
            self.applied_shadows = shadows;
            self.set_enabled(shadows);
        }
        let detail = graphics_detail_of(options);
        if detail != self.applied_detail {
            self.applied_detail = detail;
            self.set_graphics_detail_level(detail);
        }
    }

    /// Whether the maps are drawn (bit 2 of the flags).
    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// The level the maps were last given.
    pub fn detail(&self) -> i32 {
        self.detail
    }
}
