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
pub const DETAIL_MOST: i32 = 3;

/// The detail level of the options, clamped as the start-up's reader does (0x0040E4F0).
pub fn graphics_detail_of(options: &Options) -> i32 {
    (options.number("VideoOptions.GraphicsDetailLevel") as i32).clamp(0, DETAIL_MOST)
}

/// `VideoOptions.EnableShadows`, the byte `ApplyChangedOptions` hands `SetEnabled` (0x005E18C1, the client option at +0x4B0).
pub fn shadows_option_of(options: &Options) -> bool {
    options.number("VideoOptions.EnableShadows") != 0.0
}

/// The distances an emitter fades out past, by its MMHNodeEmitLod (0 to 2), at a graphics detail: `SetGraphicsDetailLevel`
/// writes `g_emitterLodDistance0..2` as 100, 25 and 5 m at level 0, 1000, 40 and 15 at 1,
/// 1000, 80 and 30 at 3, and 1000, 60 and 30 for the rest.
pub fn emitter_lod_distances(detail: i32) -> [f32; 3] {
    // 0x00458F89 on: g_emitterLodDistance0..2 by the level.
    match detail {
        // 0x00458EB0 level 0
        0 => [100.0, 25.0, 5.0],
        // 0x00458EB0 level 1
        1 => [1000.0, 40.0, 15.0],
        // 0x00458EB0 level 3
        DETAIL_MOST => [1000.0, 80.0, 30.0],
        // 0x00458EB0 the other levels
        _ => [1000.0, 60.0, 30.0],
    }
}

/// The flag and the level the maps are at, and the options' values last applied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShadowMaps {
    enabled: bool,
    detail: i32,
    applied_shadows: bool,
    applied_detail: i32,
    /// The level whose tables gave the reaches; none while they are the ones `Create` made.
    reaches_of: Option<i32>,
}

/// The near and far reach (metres) the maps are made with (`Create`; `SetDetailLevel` 0x004556E0 writes the level 3 entries of its tables, 10 and 30).
pub const CREATED_REACHES: (f32, f32) = (10.0, 30.0);

/// The near and far reaches `SetDetailLevel` (0x004556E0) writes for a level changed while the game runs: the tables near
/// {0, 5, 7, 10} and far {0, 15, 20, 30} on its stack, read by the level (0x00455728 on).
pub fn reaches_of_level(level: i32) -> Option<(f32, f32)> {
    // 0x004556E0: the tables on its stack, written to the descriptor at 0x00455731.
    const NEAR: [f32; 4] = [0.0, 5.0, 7.0, 10.0];
    // 0x004556E0
    const FAR: [f32; 4] = [0.0, 15.0, 20.0, 30.0];
    let i = usize::try_from(level).ok().filter(|&i| i < NEAR.len())?;
    Some((NEAR[i], FAR[i]))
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
            reaches_of: None,
        }
    }

    /// `Renderer::ShadowMaps::SetEnabled` (0x00451800): the flag, set for nonzero (0x00451807) and cleared for zero (0x0045180F).
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// `SetGraphicsDetailLevel` (0x00458EB0): the flag is set unless the level is 0, and the maps are given the level.
    pub fn set_graphics_detail_level(&mut self, level: i32) {
        self.set_enabled(level != 0);
        // `SetDetailLevel` (0x004556E0): a level equal to the stored one returns at once (0x004556FC); else the reaches
        // follow the level (0x00455728; `SetGraphicsDetailLevel` calls it at 0x00458FF7).
        if level != self.detail {
            self.reaches_of = Some(level);
        }
        self.detail = level;
    }

    /// The near and far reach of the maps now: those `Create` gives until the level changes while the game runs.
    pub fn reaches(&self) -> (f32, f32) {
        self.reaches_of.and_then(reaches_of_level).unwrap_or(CREATED_REACHES)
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
