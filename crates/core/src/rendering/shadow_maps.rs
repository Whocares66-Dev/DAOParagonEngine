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

use crate::gui::panels::options::Options;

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
    /// How many far reaches `SetDetailLevel` has stored squared (0x00455792), each for the far reach squared
    /// ([`ShadowReach::set_detail_far`]) to take once.
    far_writes: u32,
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
            far_writes: 0,
        }
    }

    /// `Renderer::ShadowMaps::SetEnabled` (0x00451800): the flag, set for nonzero (0x00451807) and cleared for zero (0x0045180F).
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// `SetGraphicsDetailLevel` (0x00458EB0): the flag is set unless the level is 0, and the maps are given the level.
    pub fn set_graphics_detail_level(&mut self, level: i32) {
        self.set_enabled(level != 0);
        // 0x00458FF7
        self.set_detail_level(level);
    }

    /// `Renderer::ShadowMaps::SetDetailLevel` (0x004556E0), with the maps made (bit 1 of `s_flags`; before `Create` it only
    /// stores the level, 0x004557A0, which [`Self::at_start`] is). A level equal to the stored one returns at once
    /// (0x004556FC). Else the level is stored and the maps are remade at its side (`Shutdown` and `Create`, 0x0045571E;
    /// [`Self::maps`] follows the level). Level 0 is remade with no maps, so no descriptions (0x0045572F returns); any
    /// other writes its table's near and far (0x00455777, [`reaches_of_level`]) and stores the far squared, which
    /// [`Self::far_writes`] counts for [`ShadowReach::set_detail_far`] to take, `ResetMatrices` after it.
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

    /// How many far reaches [`Self::set_detail_level`] has written (0x00455792): one more each time the far reach squared
    /// is to take [`Self::reaches`]' far ([`ShadowReach::set_detail_far`]).
    pub fn far_writes(&self) -> u32 {
        self.far_writes
    }

    /// The near and far reach of the maps now: those `Create` gives until the level changes while the game runs; 0 and 0
    /// once it has changed to 0, which has no maps.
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
    /// Bit 4 of `s_flags` (0x00C1E7E4): the maps were updated for a frame since they were last off. `Create` (0x00455580) sets it
    /// as it makes the maps (`OR 5` at 0x00455655), `Update` (0x00453900) on each frame it runs (0x00453945) and clears it at
    /// the first frame the maps are off (0x00453A99). At level 0 `Create` makes no maps and leaves it clear (`OR 1` at
    /// 0x004556AD); it starts set here all the same, because the maps are then off and the first frame, which no cut's
    /// override comes before, clears it with nothing to take.
    drawn: bool,
}

impl Default for ShadowReach {
    fn default() -> Self {
        Self {
            range_override_squared: RANGE_OVERRIDE_UNSET,
            far_reach_squared: FAR_REACH_SQUARED_CREATED,
            drawn: true,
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

    /// Part of the cut player's teardown (`CutscenePlayer::Teardown` 0x007E10A0): the override the player kept (+0x24) is stored back
    /// into the global (`FSTP float ptr [0x00bf2094]` at 0x007E17D1).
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
        self.drawn = true;
        let far = self.far_reach_squared.sqrt();
        self.reset_matrices();
        if far <= near { near } else { far }
    }

    /// `Renderer::ShadowMaps::Update` (0x00453900) for a frame: with the maps on (bit 2 of `s_flags`, the test at 0x0045393D)
    /// it is [`Self::update`] and answers the far map's reach. With them off it answers none. The first such frame after
    /// drawn ones runs `ResetMatrices` (0x00453A94) and clears the drawn bit (0x00453A99), so a cut's override is taken
    /// into the far reach then. Later frames that are off do nothing (the test at 0x00453A90).
    ///
    /// Left, as play does not reach them: the `SetEnabled(1)` on bit 0x10 (0x0045390E, a bit nothing sets), the frame with
    /// no camera or no maps made (0x0045392D: `EndFrame` 0x00528BB0 calls it on a started renderer, whose `Create` has set
    /// bit 1) and the SpeedTree light override (0x004539C3, a switch nothing writes). The frame stamp (0x00453948), the
    /// sun's way (0x00453997 to 0x00453A37) and the blur width (0x00453A60) are the app's: render/shadow.rs.
    pub fn update_frame(&mut self, near: f32, enabled: bool) -> Option<f32> {
        if enabled {
            return Some(self.update(near));
        }
        if self.drawn {
            self.reset_matrices();
            self.drawn = false;
        }
        None
    }
}

/// The camera's blend above which `UpdateSplits` moves the maps out: the double 0.4 at 0x00AE7128, which the camera's
/// float is compared with at 0x0045377C (`FCOM double ptr`). It is a double: the float nearest 0.4 is a little above it,
/// and so widens.
pub const SPLIT_BLEND_FROM: f64 = 0.4;

/// The reach the near map's far end goes toward as the camera's blend goes to 1 (`s_splitBlendReach`, the float 20.0 at
/// 0x00BF20D0, loaded at 0x00453789).
pub const SPLIT_BLEND_REACH: f32 = 20.0;

/// The part of `Renderer::ShadowMaps::UpdateSplits` (0x00453740) at 0x00453778 to 0x004537B1: the camera's float +0x138
/// (its slot 0x98, `ICameraInternal::GetFloat138` 0x004656A0), which `CClientExoApp::FrameUpdate` (0x005D7560) sets from
/// the explore camera's zoom (`rendering::scene_camera::frame_update_split_blend`), moves both reaches out by the same length once it is
/// above [`SPLIT_BLEND_FROM`]: d = blend x ([`SPLIT_BLEND_REACH`] - near), near + d and far + d. At or under it the reaches
/// stand (the float is widened to the double for the compare, as the x87 does). Both reaches take the same d, so holding the far to the near ([`ShadowReach::update`]) before or after it gives
/// the same pair.
pub fn update_splits_widened(near: f32, far: f32, blend: f32) -> (f32, f32) {
    if f64::from(blend) > SPLIT_BLEND_FROM {
        let d = (SPLIT_BLEND_REACH - near) * blend;
        (near + d, far + d)
    } else {
        (near, far)
    }
}

/// The part of `Renderer::ShadowMaps::UpdateSplits` (0x00453740) at 0x004537B9 to 0x0045383B: the two maps' slices of the
/// view. The near map runs from the camera's near clip (`s_cameraNear` 0x00BF20A4, stored to +0xC0) to the near reach
/// (+0xC4). The far map starts at the near reach (+0x790) and runs to the far reach, held to at least the near and then
/// capped at the camera's far clip (`s_cameraFar` 0x00BF20A8; the compares at 0x004537E9 and 0x0045380A, stored to
/// +0x794). `SetCamera` (0x00452960) sets both clips from the camera (its slots 0x94 and 0x40).
pub fn update_splits_slices(camera_near: f32, camera_far: f32, near: f32, far: f32) -> [(f32, f32); 2] {
    let held = if far <= near { near } else { far };
    let far = if camera_far <= held { camera_far } else { held };
    [(camera_near, near), (near, far)]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn detail_of(text: &str) -> i32 {
        graphics_detail_of(&Options::from_texts(
            Some(&format!("[VideoOptions]\nGraphicsDetailLevel={text}\n")),
            None,
        ))
    }

    fn options(shadows: &str, detail: &str) -> Options {
        Options::from_texts(
            Some(&format!(
                "[VideoOptions]\nEnableShadows={shadows}\nGraphicsDetailLevel={detail}\n"
            )),
            None,
        )
    }

    /// CClientOptions::ApplyChangedOptions 0x005E1370: a changed EnableShadows reaches the flag at once (0x005E18CD calls 0x00451800
    /// with the option's byte).
    #[test]
    fn client_options_apply_changed_options_0x005e1370_flips_the_flag_with_the_shadows_option() {
        let mut maps = ShadowMaps::at_start(&options("1", "2"));
        assert!(maps.enabled());
        maps.apply_changed_options(&options("0", "2"));
        assert!(!maps.enabled(), "0x00451805: EnableShadows turned off clears the flag");
        maps.apply_changed_options(&options("1", "2"));
        assert!(maps.enabled(), "0x00451807: turned on sets it");
    }

    /// SetGraphicsDetailLevel 0x00458EB0: a changed level sets the flag for any level but 0 and clears it for 0, whatever
    /// EnableShadows says, and the maps are given the level; ApplyChangedOptions (0x005E1B7C) runs it after the shadows option's own,
    /// and not at all for an unchanged level (0x005E1B65).
    #[test]
    fn set_graphics_detail_level_0x00458eb0_sets_the_flag_by_the_level_not_the_option() {
        let mut maps = ShadowMaps::at_start(&options("0", "0"));
        assert!(!maps.enabled());
        maps.apply_changed_options(&options("0", "3"));
        assert!(
            maps.enabled(),
            "the level changed to 3: shadows on though the option says off"
        );
        assert_eq!(maps.detail(), DETAIL_MOST);
        maps.apply_changed_options(&options("0", "0"));
        assert!(!maps.enabled());
        assert_eq!(maps.detail(), 0);
        maps.apply_changed_options(&options("1", "0"));
        assert!(maps.enabled(), "only the option changed: it decides");
        // Both changed at once: the level's store is the later one.
        maps.apply_changed_options(&options("0", "2"));
        assert!(maps.enabled(), "both changed: the level's flag wins");
    }

    /// ApplyChangedOptions 0x005E1370: an option that did not change leaves the flag where a later SetEnabled put it.
    #[test]
    fn client_options_apply_changed_options_0x005e1370_leaves_unchanged_options_alone() {
        let mut maps = ShadowMaps::at_start(&options("1", "2"));
        maps.set_enabled(false);
        maps.apply_changed_options(&options("1", "2"));
        assert!(!maps.enabled());
    }

    /// `EclipseGame::InitializeGraphics` (0x0040E4F0) clamps the option at +0x4F0 to 0..3 before `SetGraphicsDetailLevel`
    /// gets it (0x0040E5E6 to 0x0040E5F3): below 0 is 0, above 3 is 3, the rest unchanged.
    #[test]
    fn the_start_up_clamps_the_detail_to_0_to_3() {
        assert_eq!(detail_of("-1"), 0);
        assert_eq!(detail_of("0"), 0);
        assert_eq!(detail_of("1"), 1);
        assert_eq!(detail_of("2"), 2);
        assert_eq!(detail_of("3"), DETAIL_MOST);
        assert_eq!(detail_of("4"), DETAIL_MOST);
        assert_eq!(detail_of("100"), DETAIL_MOST);
    }

    /// StartRenderer 0x00529C70 makes the maps (`Create`, 0x00529DD1) after `SetLowEndHardwareMode` (0x00529D44): a low-end
    /// device's maps are at level 0 and off though the file says 3, a capable device's at the file's level; either way
    /// `Create` gives the reaches 10 and 30 whatever the level (0x004555E6).
    #[test]
    fn start_renderer_0x00529c70_makes_the_maps_from_the_options_low_end_mode_leaves() {
        let mut low = options("1", "3");
        low.set_low_end_hardware_mode(true);
        let maps = ShadowMaps::at_start(&low);
        assert_eq!(maps.detail(), 0);
        assert!(!maps.enabled());
        assert_eq!(maps.reaches(), CREATED_REACHES);
        for level in ["1", "2", "3"] {
            let mut capable = options("1", level);
            capable.set_low_end_hardware_mode(false);
            let maps = ShadowMaps::at_start(&capable);
            assert_eq!(maps.detail().to_string(), level);
            assert!(maps.enabled());
            assert_eq!(maps.reaches(), CREATED_REACHES, "level {level}: Create's reaches");
        }
    }

    /// Renderer::ShadowMaps::SetDetailLevel 0x004556E0: the maps are made with the reaches 10 and 30 (0x004555E6), and a level
    /// changed while the game runs writes near {0, 5, 7, 10} and far {0, 15, 20, 30} by the level (0x00455728); a level equal
    /// to the stored one changes nothing (0x004556FC).
    #[test]
    fn set_detail_level_0x004556e0_sets_the_reaches_by_the_level() {
        let mut options = Options::from_texts(None, None);
        options.set("VideoOptions.GraphicsDetailLevel", "3");
        let mut maps = ShadowMaps::at_start(&options);
        assert_eq!(maps.reaches(), (10.0, 30.0));
        maps.set_graphics_detail_level(3);
        assert_eq!(maps.reaches(), (10.0, 30.0));
        maps.set_graphics_detail_level(1);
        assert_eq!(maps.reaches(), (5.0, 15.0));
        maps.set_graphics_detail_level(2);
        assert_eq!(maps.reaches(), (7.0, 20.0));
        maps.set_graphics_detail_level(3);
        assert_eq!(maps.reaches(), (10.0, 30.0));
    }

    /// SetGraphicsDetailLevel 0x00458EB0: the emitters' fade distances by the level (0x00458F89 on).
    #[test]
    fn set_graphics_detail_level_0x00458eb0_gives_the_emitter_distances_by_the_level() {
        assert_eq!(emitter_lod_distances(0), [100.0, 25.0, 5.0]);
        assert_eq!(emitter_lod_distances(1), [1000.0, 40.0, 15.0]);
        assert_eq!(emitter_lod_distances(2), [1000.0, 60.0, 30.0]);
        assert_eq!(emitter_lod_distances(3), [1000.0, 80.0, 30.0]);
    }

    /// IGraphicsInternal::EndFrame 0x00528BB0: the switch is read (`IsEnabled` 0x00451820 at 0x00528BE2) and cleared
    /// (`SetEnabled(0)` 0x00451800 at 0x00528C0F) for the side scenes, so a portrait or the paperdoll is drawn with the
    /// maps off whatever the options say, and put back as it was (0x00528CF8) before the main scene's.
    #[test]
    fn end_frame_0x00528bb0_draws_the_side_scenes_with_the_maps_off_and_puts_the_switch_back() {
        for (shadows, on) in [("1", true), ("0", false)] {
            let mut maps = ShadowMaps::at_start(&options(shadows, "2"));
            let kept = maps.enabled();
            assert_eq!(kept, on);
            maps.set_enabled(false);
            assert!(!maps.enabled(), "0x00528C0F: off while the side scenes are drawn");
            maps.set_enabled(kept);
            assert_eq!(
                maps.enabled(),
                on,
                "0x00528CF8: as the options had it, for the main scene"
            );
            assert_eq!(maps.detail(), 2, "the switch alone is touched, not the level");
        }
    }

    /// IGraphicsInternal::EndFrame 0x00528BB0: `ShadowMaps::Update` (0x00453900 at 0x00528D36) runs once, after the side
    /// scenes and with the switch put back (0x00528CF8), so a frame with the maps on has its far reach although the side
    /// scenes were drawn with them off; with the options' shadows off the frame has none.
    #[test]
    fn end_frame_0x00528bb0_updates_the_maps_once_with_the_switch_put_back() {
        let near = CREATED_REACHES.0;
        for (shadows, far) in [("1", Some(CREATED_REACHES.1)), ("0", None)] {
            let mut maps = ShadowMaps::at_start(&options(shadows, "2"));
            let mut reach = ShadowReach::default();
            for _frame in 0..2 {
                let kept = maps.enabled();
                maps.set_enabled(false);
                // The side scenes: no Update is run for them.
                maps.set_enabled(kept);
                assert_eq!(reach.update_frame(near, maps.enabled()), far);
            }
        }
    }

    /// A level change, then its far taken by the far reach squared where `SetDetailLevel` wrote one, as the app does.
    fn change_level(maps: &mut ShadowMaps, reach: &mut ShadowReach, level: i32) {
        let writes = maps.far_writes();
        maps.set_detail_level(level);
        if maps.far_writes() != writes {
            reach.set_detail_far(maps.reaches().1);
        }
    }

    /// SetDetailLevel 0x004556E0, before the maps are made (bit 1 clear, 0x004556E3): the level is only stored (0x004557A4),
    /// so the maps start at it with `Create`'s reaches and no far written.
    #[test]
    fn set_detail_level_0x004556e0_before_the_maps_only_stores_the_level() {
        for level in ["0", "1", "2", "3"] {
            let maps = ShadowMaps::at_start(&options("1", level));
            assert_eq!(maps.detail().to_string(), level);
            assert_eq!(maps.reaches(), CREATED_REACHES);
            assert_eq!(maps.far_writes(), 0, "level {level}: nothing written");
        }
    }

    /// SetDetailLevel 0x004556E0: a level equal to the stored one returns at once (0x004556FC): no reaches, no far.
    #[test]
    fn set_detail_level_0x004556e0_an_unchanged_level_does_nothing() {
        let mut maps = ShadowMaps::at_start(&options("1", "2"));
        let before = maps;
        maps.set_detail_level(2);
        assert_eq!(maps, before);
        maps.set_detail_level(1);
        let changed = maps;
        maps.set_detail_level(1);
        assert_eq!(maps, changed, "1 again after 1: nothing written");
    }

    /// SetDetailLevel 0x004556E0 (0x00455790, 0x00455792): a change to 1, 2 or 3 stores its far squared, a change to 3 too
    /// though its reaches are `Create`'s: from 0 to 3 the far reach squared a cut left is put back to 900.
    #[test]
    fn set_detail_level_0x004556e0_a_change_to_3_writes_the_far_though_it_is_creates() {
        let mut maps = ShadowMaps::at_start(&options("1", "0"));
        let mut reach = ShadowReach::default();
        let near = CREATED_REACHES.0;
        // A cut's range is taken into the far reach squared and stays there after the cut.
        let kept = reach.begin_cut(50.0);
        reach.update(near);
        reach.end_cut(kept);
        assert_eq!(reach.update(near), 50.0);
        let writes = maps.far_writes();
        change_level(&mut maps, &mut reach, DETAIL_MOST);
        assert_eq!(maps.far_writes(), writes + 1);
        assert_eq!(maps.reaches(), CREATED_REACHES);
        assert_eq!(reach.update(near), CREATED_REACHES.1, "0x00455792: 30 squared again");
    }

    /// SetDetailLevel 0x004556E0: each change to 1, 2 or 3 writes the far, whose square root the next frame's far map
    /// reaches (0x00455792 then `UpdateSplits` 0x00453761).
    #[test]
    fn set_detail_level_0x004556e0_each_change_above_0_writes_the_levels_far() {
        let mut maps = ShadowMaps::at_start(&options("1", "3"));
        let mut reach = ShadowReach::default();
        for (level, far) in [(1, 15.0), (2, 20.0), (3, 30.0), (1, 15.0)] {
            let writes = maps.far_writes();
            change_level(&mut maps, &mut reach, level);
            assert_eq!(maps.far_writes(), writes + 1, "level {level}");
            assert_eq!(reach.update(1.0), far, "level {level}");
        }
    }

    /// SetDetailLevel 0x004556E0: a change to 0 remakes the maps with none (Create 0x004556AD), so the descriptions are
    /// null and it returns at 0x0045572F: no far written, no `ResetMatrices`; the far reach squared stays the last level's.
    #[test]
    fn set_detail_level_0x004556e0_a_change_to_0_writes_no_far() {
        let mut maps = ShadowMaps::at_start(&options("1", "3"));
        let mut reach = ShadowReach::default();
        change_level(&mut maps, &mut reach, 1);
        let writes = maps.far_writes();
        change_level(&mut maps, &mut reach, 0);
        assert_eq!(maps.detail(), 0);
        assert_eq!(maps.far_writes(), writes, "0x0045572F: nothing written");
        assert_eq!(reach.update(1.0), 15.0, "level 1's far stays");
        change_level(&mut maps, &mut reach, 2);
        assert_eq!(maps.far_writes(), writes + 1, "back from 0 the level's far is written");
        assert_eq!(reach.update(1.0), 20.0);
    }

    /// SetDetailLevel 0x004556E0: `ResetMatrices` runs after the far is stored (the tail call at 0x0045579B), so while a
    /// cut's range override is above 0 it stands over the far of the level changed to.
    #[test]
    fn set_detail_level_0x004556e0_resets_the_matrices_so_a_cuts_override_stands_over_the_far() {
        let mut maps = ShadowMaps::at_start(&options("1", "3"));
        let mut reach = ShadowReach::default();
        reach.begin_cut(50.0);
        change_level(&mut maps, &mut reach, 2);
        assert_eq!(maps.reaches(), (7.0, 20.0));
        assert_eq!(reach.update(1.0), 50.0, "0x00452D1A: the override, not level 2's 20");
    }

    /// SetGraphicsDetailLevel 0x00458EB0: the level is stored (0x00458ED3) and the maps are given it (0x00458FF7), so the
    /// maps' level and their reaches are the level applied.
    #[test]
    fn set_graphics_detail_level_0x00458eb0_stores_the_level_and_gives_it_to_the_maps() {
        let mut maps = ShadowMaps::at_start(&options("1", "3"));
        for (level, reaches) in [(1, (5.0, 15.0)), (2, (7.0, 20.0)), (3, (10.0, 30.0))] {
            maps.set_graphics_detail_level(level);
            assert_eq!(maps.detail(), level);
            assert_eq!(maps.reaches(), reaches, "level {level}");
        }
        maps.set_graphics_detail_level(0);
        assert_eq!(maps.detail(), 0);
    }

    /// SetGraphicsDetailLevel 0x00458EB0: `SetEnabled` (0x00458F0F and the others) runs before `SetDetailLevel`
    /// (0x00458FF7) and whatever it does: given the level the maps already have, `SetDetailLevel` returns at 0x004556FC
    /// and writes nothing, but the flag is still set from the level, over an `EnableShadows` that cleared it.
    #[test]
    fn set_graphics_detail_level_0x00458eb0_sets_the_flag_though_the_maps_level_is_unchanged() {
        let mut maps = ShadowMaps::at_start(&options("1", "2"));
        maps.set_enabled(false);
        let writes = maps.far_writes();
        maps.set_graphics_detail_level(2);
        assert!(maps.enabled(), "0x00458F0F: set for level 2");
        assert_eq!(maps.far_writes(), writes, "0x004556FC: the same level writes no far");
        assert_eq!(maps.reaches(), CREATED_REACHES);
        maps.set_graphics_detail_level(0);
        maps.set_enabled(true);
        maps.set_graphics_detail_level(0);
        assert!(!maps.enabled(), "0x00458FAF: cleared at 0 again");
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

    /// `UpdateSplits` 0x00453789 to 0x004537B1: a camera float above 0.4 moves both reaches out by float x (20 - near). At a
    /// float of 1 the created 10 and 30 are 20 and 40; at 0.5 they are 15 and 35.
    #[test]
    fn a_camera_float_above_the_threshold_moves_both_reaches_out() {
        let (near, far) = CREATED_REACHES;
        assert_eq!(update_splits_widened(near, far, 1.0), (20.0, 40.0));
        assert_eq!(update_splits_widened(near, far, 0.5), (15.0, 35.0));
        // A level's own reaches (5 and 15 at level 1): 0.5 x (20 - 5) = 7.5 further, each.
        let (near, far) = reaches_of_level(1).unwrap();
        assert_eq!(update_splits_widened(near, far, 0.5), (12.5, 22.5));
    }

    /// The compare at 0x0045377C (`FCOM double ptr [0x00AE7128]`, `TEST AH, 0x41`, `JNZ`): only a float above the double 0.4
    /// widens; the float just under it, anything further under and the camera's 0 leave the reaches as they are.
    #[test]
    fn a_camera_float_at_or_under_the_threshold_leaves_the_reaches() {
        let (near, far) = CREATED_REACHES;
        // The float one step under the float nearest 0.4.
        let just_under = f32::from_bits((SPLIT_BLEND_FROM as f32).to_bits() - 1);
        assert!(f64::from(just_under) < SPLIT_BLEND_FROM);
        for blend in [0.0, 0.25, just_under] {
            assert_eq!(update_splits_widened(near, far, blend), (near, far), "{blend}");
        }
        assert_ne!(update_splits_widened(near, far, 0.41), (near, far));
    }

    /// The compare at 0x0045377C is with a double (0x00AE7128): the float nearest 0.4 is a little above that double, so a
    /// camera float of exactly that widens the reaches, by 0.4 x (20 - near).
    #[test]
    fn update_splits_0x00453740_the_float_nearest_the_threshold_is_above_the_double_and_widens() {
        let (near, far) = CREATED_REACHES;
        let nearest = SPLIT_BLEND_FROM as f32;
        let d = (SPLIT_BLEND_REACH - near) * nearest;
        assert_eq!(update_splits_widened(near, far, nearest), (near + d, far + d));
        assert_ne!(update_splits_widened(near, far, nearest), (near, far));
    }

    /// 0x004537A6 and 0x004537AD add the same length to the near and to the far before the far is held to the near at the
    /// function's end: a far inside the near is still the near once both have moved.
    #[test]
    fn a_far_held_to_the_near_stays_on_it_when_widened() {
        let near = CREATED_REACHES.0;
        let mut reach = ShadowReach::default();
        reach.begin_cut(INSIDE_NEAR);
        reach.update(near);
        let (near, far) = update_splits_widened(near, reach.update(near), 1.0);
        assert_eq!((near, far), (20.0, 20.0));
    }

    /// `UpdateSplits` 0x004537B9 to 0x004537DF: the near map runs from the camera's near clip to the near reach, and the
    /// far map starts at that same near reach.
    #[test]
    fn update_splits_0x00453740_the_near_map_runs_from_the_camera_near_and_the_far_map_from_the_near_reach() {
        let (near, far) = CREATED_REACHES;
        let [first, second] = update_splits_slices(0.5, 100.0, near, far);
        assert_eq!(first, (0.5, near));
        assert_eq!(second, (near, far));
    }

    /// `UpdateSplits` 0x00453804 to 0x00453826: the far map's far edge is capped at the camera's far clip, and a camera
    /// far equal to it gives the same edge.
    #[test]
    fn update_splits_0x00453740_caps_the_far_map_at_the_camera_far() {
        let (near, far) = CREATED_REACHES;
        assert_eq!(update_splits_slices(0.5, 25.0, near, far)[1], (near, 25.0));
        assert_eq!(update_splits_slices(0.5, far, near, far)[1], (near, far));
        assert_eq!(update_splits_slices(0.5, 31.0, near, far)[1], (near, far));
    }

    /// `UpdateSplits` 0x004537E9: a far at or inside the near is held to the near before the camera's far is applied, so
    /// the far map has no depth; a camera far inside the near still caps it.
    #[test]
    fn update_splits_0x00453740_holds_the_far_to_the_near_before_the_camera_cap() {
        let near = CREATED_REACHES.0;
        assert_eq!(update_splits_slices(0.5, 100.0, near, 5.0)[1], (near, near));
        assert_eq!(update_splits_slices(0.5, 100.0, near, near)[1], (near, near));
        assert_eq!(update_splits_slices(0.5, 8.0, near, 5.0)[1], (near, 8.0));
    }

    /// `UpdateSplits` in full: at the camera's float 1 the created reaches widen to 20 and 40, and the far map is then
    /// capped at the camera's far clip.
    #[test]
    fn update_splits_0x00453740_widens_then_caps_at_the_camera_far() {
        let near = CREATED_REACHES.0;
        let mut reach = ShadowReach::default();
        let (near, far) = update_splits_widened(near, reach.update(near), 1.0);
        let [first, second] = update_splits_slices(0.5, 35.0, near, far);
        assert_eq!(first, (0.5, 20.0));
        assert_eq!(second, (20.0, 35.0));
    }

    /// `Update` 0x00453900 with the maps on (0x0045393D): the frame's far is UpdateSplits' (0x00453A3D), the square root of the
    /// far reach squared and held to the near.
    #[test]
    fn update_0x00453900_with_the_maps_on_answers_the_far_reach() {
        let near = CREATED_REACHES.0;
        let mut reach = ShadowReach::default();
        assert_eq!(reach.update_frame(near, true), Some(CREATED_REACHES.1));
        let mut inside = ShadowReach::default();
        inside.begin_cut(INSIDE_NEAR);
        inside.update_frame(near, true);
        assert_eq!(inside.update_frame(near, true), Some(near));
    }

    /// `Update` 0x00453A45: ResetMatrices runs after UpdateSplits, so an override shows from the next frame on.
    #[test]
    fn update_0x00453900_takes_the_override_after_the_splits() {
        let near = CREATED_REACHES.0;
        let mut reach = ShadowReach::default();
        reach.begin_cut(RANGE + near);
        assert_eq!(reach.update_frame(near, true), Some(CREATED_REACHES.1));
        let far = reach.update_frame(near, true).unwrap();
        assert!((far - (RANGE + near)).abs() < SLACK);
    }

    /// `Update` 0x0045393F: with the maps off there are no splits and no reach.
    #[test]
    fn update_0x00453900_with_the_maps_off_answers_no_reach() {
        let near = CREATED_REACHES.0;
        let mut reach = ShadowReach::default();
        assert_eq!(reach.update_frame(near, false), None);
        reach.update_frame(near, true);
        assert_eq!(reach.update_frame(near, false), None);
    }

    /// `Update` 0x00453A90 to 0x00453A99: the first off frame after the maps were made (Create's `OR 5`, 0x00455655) runs
    /// ResetMatrices, so an override set before it is the far reach of the next frame the maps are on.
    #[test]
    fn update_0x00453900_the_first_frame_off_takes_the_override() {
        let near = CREATED_REACHES.0;
        let mut reach = ShadowReach::default();
        reach.begin_cut(RANGE + near);
        assert_eq!(reach.update_frame(near, false), None);
        let far = reach.update_frame(near, true).unwrap();
        assert!((far - (RANGE + near)).abs() < SLACK);
    }

    /// `Update` 0x00453A90: once bit 4 is clear an off frame runs nothing, so an override set then waits; the first frame
    /// back on still reads the old far and takes the override after its splits.
    #[test]
    fn update_0x00453900_later_frames_off_run_nothing() {
        let near = CREATED_REACHES.0;
        let mut reach = ShadowReach::default();
        reach.update_frame(near, false);
        reach.begin_cut(RANGE + near);
        assert_eq!(reach.update_frame(near, false), None);
        assert_eq!(reach.update_frame(near, true), Some(CREATED_REACHES.1));
        let far = reach.update_frame(near, true).unwrap();
        assert!((far - (RANGE + near)).abs() < SLACK);
    }

    /// `Update` 0x00453945: a frame with the maps on sets bit 4 again, so the next off frame resets once more.
    #[test]
    fn update_0x00453900_a_frame_on_lets_the_next_frame_off_reset() {
        let near = CREATED_REACHES.0;
        let mut reach = ShadowReach::default();
        reach.update_frame(near, false);
        reach.update_frame(near, true);
        reach.begin_cut(RANGE + near);
        reach.update_frame(near, false);
        let far = reach.update_frame(near, true).unwrap();
        assert!((far - (RANGE + near)).abs() < SLACK);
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
