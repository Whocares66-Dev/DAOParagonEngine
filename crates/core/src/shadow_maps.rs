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

/// The shadow range override global (`g_shadowRangeOverrideSq`, 0x00BF2094) as the exe's image has it before any cut: -1.0 (the dword
/// 0xBF800000 there), so `ResetMatrices` (0x00452CD0, its `0.0 <` test) leaves the reaches alone.
pub const RANGE_OVERRIDE_UNSET: f32 = -1.0;

/// The far reach squared (`_s_farReachSquared`, 0x00BF20B4) as the exe's image has it: 900.0 (the dword 0x44610000 there), the square of
/// the far reach [`CREATED_REACHES`] gives.
pub const FAR_REACH_SQUARED_CREATED: f32 = CREATED_REACHES.1 * CREATED_REACHES.1;

/// The two globals a cutscene's shadow range and the maps' far reach go through: the override (0x00BF2094) a cut's load sets and its
/// teardown puts back, and the far reach squared (0x00BF20B4) `UpdateSplits` reads and `ResetMatrices` and `SetDetailLevel` write.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowReach {
    range_override_squared: f32,
    far_reach_squared: f32,
}

impl Default for ShadowReach {
    fn default() -> Self {
        Self {
            range_override_squared: RANGE_OVERRIDE_UNSET,
            far_reach_squared: FAR_REACH_SQUARED_CREATED,
        }
    }
}

impl ShadowReach {
    /// Part of `CutscenePlayer::Load` (0x007E1910): the override as it stands is kept for the player (0x007E2151, stored to +0x24 at 0x007E215C,
    /// returned here), and a file range (`CutsceneShadowRadius`, field 5020, 0x139C, read at 0x007E2184) above 0 (the compare at
    /// 0x007E2193, jumping over the store at 0x007E219C when not) is squared into the override (0x007E219E, 0x007E21A0).
    pub fn begin_cut(&mut self, file_range: f32) -> f32 {
        let kept = self.range_override_squared;
        if 0.0 < file_range {
            self.range_override_squared = file_range * file_range;
        }
        kept
    }

    /// Part of the cut player's teardown: the override the player kept (+0x24) is stored back into the global (a store in the decompile;
    /// the whole function has no reconciled reading, so no address is cited).
    pub fn end_cut(&mut self, kept: f32) {
        self.range_override_squared = kept;
    }

    /// `Renderer::ShadowMaps::ResetMatrices` (0x00452CB0), the far reach's part: an override above 0 (0x00452CE0, the compare at
    /// 0x00452CEA) is stored as the far reach squared (0x00452D1A).
    fn reset_matrices(&mut self) {
        if 0.0 < self.range_override_squared {
            self.far_reach_squared = self.range_override_squared;
        }
    }

    /// Part of `Renderer::ShadowMaps::SetDetailLevel` (0x004556E0), for a level changed while the game runs: the level's far reach is stored
    /// squared (0x00455792), then `ResetMatrices` (0x004556E0's call at its end).
    pub fn set_detail_far(&mut self, far: f32) {
        self.far_reach_squared = far * far;
        self.reset_matrices();
    }

    /// One `ShadowMaps::Update` (0x00453900): `UpdateSplits` (0x00453740, the square root of the far reach squared at 0x00453761, held
    /// to the near reach: a far no more than it is the near, the compare at its end) answers the far reach the frame's far map goes
    /// to, then `ResetMatrices` (0x00453A45) takes the override into the far reach squared, so an override shows from the next frame.
    pub fn update(&mut self, near: f32) -> f32 {
        let far = self.far_reach_squared.sqrt();
        self.reset_matrices();
        if far <= near { near } else { far }
    }
}

#[cfg(test)]
mod reach_tests {
    use super::*;

    /// Fixture: a cut's file range.
    const RANGE: f32 = 12.0;
    /// Fixture: how close two floats are taken to be equal.
    const SLACK: f32 = 1e-4;
    /// Fixture: a file range inside the near reach.
    const INSIDE_NEAR: f32 = 5.0;
    /// Fixture: the level a game's options are changed to.
    const LEVEL: i32 = 2;

    /// `CutscenePlayer::Load` 0x007E21A0 and the teardown's store of the kept override: the range is squared into the override, the old one kept, and
    /// put back.
    #[test]
    fn a_cuts_range_is_squared_and_put_back() {
        let mut reach = ShadowReach::default();
        let kept = reach.begin_cut(RANGE);
        assert_eq!(kept, RANGE_OVERRIDE_UNSET);
        assert_eq!(reach.range_override_squared, RANGE * RANGE);
        reach.end_cut(kept);
        assert_eq!(reach, ShadowReach::default());
    }

    /// The compare at 0x007E2193: a range of 0 or less stores nothing, but the old override is still kept for the player.
    #[test]
    fn a_range_of_nothing_leaves_the_override() {
        let mut reach = ShadowReach::default();
        assert_eq!(reach.begin_cut(0.0), RANGE_OVERRIDE_UNSET);
        assert_eq!(reach.range_override_squared, RANGE_OVERRIDE_UNSET);
    }

    /// 0x00453761 and 0x00452D1A: the frame's far is the square root of the far reach squared; the override joins it after the
    /// splits, so shows the frame after; with none the created far stands.
    #[test]
    fn the_override_is_the_far_reach_from_the_next_frame() {
        let near = CREATED_REACHES.0;
        let mut reach = ShadowReach::default();
        assert_eq!(reach.update(near), CREATED_REACHES.1);
        reach.begin_cut(RANGE + near);
        assert_eq!(
            reach.update(near),
            CREATED_REACHES.1,
            "the first frame still has the old"
        );
        assert!((reach.update(near) - (RANGE + near)).abs() < SLACK);
    }

    /// The end of UpdateSplits: a far no more than the near is the near.
    #[test]
    fn a_far_inside_the_near_is_the_near() {
        let near = CREATED_REACHES.0;
        let mut reach = ShadowReach::default();
        reach.begin_cut(INSIDE_NEAR);
        reach.update(near);
        assert_eq!(reach.update(near), near);
    }

    /// 0x004556E0's tail: a level's far is stored, and ResetMatrices lets an override stand over it.
    #[test]
    fn a_level_changed_in_play_gives_way_to_the_override() {
        let near = CREATED_REACHES.0;
        let mut reach = ShadowReach::default();
        reach.set_detail_far(reaches_of_level(1).unwrap().1);
        assert_eq!(reach.update(near), reaches_of_level(1).unwrap().1);
        reach.begin_cut(RANGE + near);
        reach.set_detail_far(reaches_of_level(LEVEL).unwrap().1);
        assert!((reach.update(near) - (RANGE + near)).abs() < SLACK);
    }
}
