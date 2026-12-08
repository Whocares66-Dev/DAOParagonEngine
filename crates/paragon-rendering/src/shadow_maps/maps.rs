//! Shadow map enable/detail state and video option synchronization (`Renderer::ShadowMaps::SetEnabled` 0x00451800,
//! `SetGraphicsDetailLevel` 0x00458EB0, `Renderer::ShadowMaps::SetDetailLevel` 0x004556E0).

/// Read-only view of video options needed by [`ShadowMaps`].
pub trait ShadowOptions {
    fn option_number(&self, key: &str) -> f32;
}

/// Default video options matching `CClientOptions::CClientOptions` (`GraphicsDetailLevel = 3`, `EnableShadows = 1`).
#[derive(Clone, Copy, Debug, Default)]
pub struct DefaultShadowOptions;

impl ShadowOptions for DefaultShadowOptions {
    fn option_number(&self, key: &str) -> f32 {
        match key {
            "VideoOptions.GraphicsDetailLevel" => 3.0,
            "VideoOptions.EnableShadows" => 1.0,
            _ => 0.0,
        }
    }
}

/// The most of `VideoOptions.GraphicsDetailLevel`, as the start-up's reader clamps it (0x0040E4F0; the least is 0).
pub const DETAIL_MOST: i32 = 3;

/// The detail level of the options, clamped as the start-up's reader does (0x0040E4F0).
pub fn graphics_detail_of(options: &impl ShadowOptions) -> i32 {
    (options.option_number("VideoOptions.GraphicsDetailLevel") as i32).clamp(0, DETAIL_MOST)
}

/// `VideoOptions.EnableShadows`, the byte `ApplyChangedOptions` hands `SetEnabled` (0x005E18C1, the client option at
/// +0x4B0).
pub fn shadows_option_of(options: &impl ShadowOptions) -> bool {
    options.option_number("VideoOptions.EnableShadows") != 0.0
}

/// The distances an emitter fades out past, by its MMHNodeEmitLod (0 to 2), at a graphics detail:
/// `SetGraphicsDetailLevel` writes `g_emitterLodDistance0..2` as 100, 25 and 5 m at level 0, 1000, 40 and 15 at 1,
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
    /// How many far reaches `SetDetailLevel` has stored squared (0x00455792), each for the far reach squared
    /// ([`super::ShadowReach::set_detail_far`]) to take once.
    far_writes: u32,
}

/// The near and far reach (metres) the maps are made with (`Create`; `SetDetailLevel` 0x004556E0 writes the level 3
/// entries of its tables, 10 and 30).
pub const CREATED_REACHES: (f32, f32) = (10.0, 30.0);

/// The near and far reaches `SetDetailLevel` (0x004556E0) writes for a level changed while the game runs: the tables
/// near {0, 5, 7, 10} and far {0, 15, 20, 30} on its stack, read by the level (0x00455728 on).
pub fn reaches_of_level(level: i32) -> Option<(f32, f32)> {
    // 0x004556E0: the tables on its stack, written to the descriptor at 0x00455731.
    const NEAR: [f32; 4] = [0.0, 5.0, 7.0, 10.0];
    // 0x004556E0
    const FAR: [f32; 4] = [0.0, 15.0, 20.0, 30.0];
    let i = usize::try_from(level).ok().filter(|&i| i < NEAR.len())?;
    Some((NEAR[i], FAR[i]))
}

impl Default for ShadowMaps {
    fn default() -> Self {
        Self::at_start(&DefaultShadowOptions)
    }
}

impl ShadowMaps {
    /// The maps as the game starts: at the options' level, on when that level is not 0 and `EnableShadows` is set.
    pub fn at_start(options: &impl ShadowOptions) -> Self {
        let detail = graphics_detail_of(options);
        let shadows = shadows_option_of(options);
        Self {
            enabled: shadows && detail != 0,
            detail,
            applied_shadows: shadows,
            applied_detail: detail,
            reaches_of: None,
            far_writes: 0,
        }
    }

    /// `Renderer::ShadowMaps::SetEnabled` (0x00451800): the flag, set for nonzero (0x00451807) and cleared for zero
    /// (0x0045180F).
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// `SetGraphicsDetailLevel` (0x00458EB0): the flag is set unless the level is 0, and the maps are given the level.
    pub fn set_graphics_detail_level(&mut self, level: i32) {
        self.set_enabled(level != 0);
        // 0x00458FF7
        self.set_detail_level(level);
    }

    /// `Renderer::ShadowMaps::SetDetailLevel` (0x004556E0), with the maps made (bit 1 of `s_flags`; before `Create` it
    /// only stores the level, 0x004557A0, which [`Self::at_start`] is). A level equal to the stored one returns at once
    /// (0x004556FC). Else the level is stored and the maps are remade at its side (`Shutdown` and `Create`, 0x0045571E;
    /// [`Self::maps`] follows the level). Level 0 is remade with no maps, so no descriptions (0x0045572F returns); any
    /// other writes its table's near and far (0x00455777, [`reaches_of_level`]) and stores the far squared, which
    /// [`Self::far_writes`] counts for [`super::ShadowReach::set_detail_far`] to take, `ResetMatrices` after it.
    pub fn set_detail_level(&mut self, level: i32) {
        if level == self.detail {
            return;
        }
        self.detail = level;
        self.reaches_of = Some(level);
        if level != 0 {
            self.far_writes = self.far_writes.wrapping_add(1);
        }
    }

    /// How many far reaches [`Self::set_detail_level`] has written (0x00455792): one more each time the far reach
    /// squared is to take [`Self::reaches`]' far ([`super::ShadowReach::set_detail_far`]).
    pub fn far_writes(&self) -> u32 {
        self.far_writes
    }

    /// The near and far reach of the maps now: those `Create` gives until the level changes while the game runs; 0 and
    /// 0 once it has changed to 0, which has no maps.
    pub fn reaches(&self) -> (f32, f32) {
        self.reaches_of.and_then(reaches_of_level).unwrap_or(CREATED_REACHES)
    }

    /// `CClientOptions::ApplyChangedOptions` (0x005E1370): the shadows option first (0x005E18BB), then the level
    /// (0x005E1B77), each where it differs from the value last applied.
    pub fn apply_changed_options(&mut self, options: &impl ShadowOptions) {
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

#[cfg(test)]
mod tests;
