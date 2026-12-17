use super::super::ShadowReach;
use super::*;

struct TestOptions {
    shadows: f32,
    detail: f32,
}

impl ShadowOptions for TestOptions {
    fn option_number(&self, key: &str) -> f32 {
        match key {
            "VideoOptions.EnableShadows" => self.shadows,
            "VideoOptions.GraphicsDetailLevel" => self.detail,
            _ => 0.0,
        }
    }
}

fn detail_of(text: &str) -> i32 {
    graphics_detail_of(&TestOptions {
        shadows: 1.0,
        detail: paragon_math::parse::wcstod_f32(text),
    })
}

fn options(shadows: &str, detail: &str) -> TestOptions {
    TestOptions {
        shadows: paragon_math::parse::wcstod_f32(shadows),
        detail: paragon_math::parse::wcstod_f32(detail),
    }
}

/// CClientOptions::ApplyChangedOptions 0x005E1370: a changed EnableShadows reaches the flag at once (0x005E18CD
/// calls 0x00451800 with the option's byte).
#[test]
fn client_options_apply_changed_options_0x005e1370_flips_the_flag_with_the_shadows_option() {
    let mut maps = ShadowMaps::at_start(&options("1", "2"));
    assert!(maps.enabled());
    maps.apply_changed_options(&options("0", "2"));
    assert!(!maps.enabled(), "0x00451805: EnableShadows turned off clears the flag");
    maps.apply_changed_options(&options("1", "2"));
    assert!(maps.enabled(), "0x00451807: turned on sets it");
}

/// SetGraphicsDetailLevel 0x00458EB0: a changed level sets the flag for any level but 0 and clears it for 0,
/// whatever EnableShadows says, and the maps are given the level; ApplyChangedOptions (0x005E1B77) runs it after
/// the shadows option's own, and not at all for an unchanged level (0x005E1B65).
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

/// `EclipseGame::InitializeGraphics` (0x0040E4F0) clamps the option at +0x4F0 to 0..3 before
/// `SetGraphicsDetailLevel` gets it (0x0040E5E6 to 0x0040E5F3): below 0 is 0, above 3 is 3, the rest unchanged.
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

/// Renderer::ShadowMaps::SetDetailLevel 0x004556E0: the maps are made with the reaches 10 and 30 (0x004555E6), and
/// a level changed while the game runs writes near {0, 5, 7, 10} and far {0, 15, 20, 30} by the level (0x00455728);
/// a level equal to the stored one changes nothing (0x004556FC).
#[test]
fn set_detail_level_0x004556e0_sets_the_reaches_by_the_level() {
    let mut maps = ShadowMaps::at_start(&options("1", "3"));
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

/// IGraphicsInternal::EndFrame 0x00528BB0: `ShadowMaps::Update` (0x00453900 at 0x00528D36) runs once, after the
/// side scenes and with the switch put back (0x00528CF8), so a frame with the maps on has its far reach although
/// the side scenes were drawn with them off; with the options' shadows off the frame has none.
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
            assert_eq!(
                reach
                    .update_frame(near, maps.enabled(), 0.0, (0.0, f32::INFINITY))
                    .map(|s| s[1].1),
                far
            );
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

/// SetDetailLevel 0x004556E0, before the maps are made (bit 1 clear, 0x004556E3): the level is only stored
/// (0x004557A4), so the maps start at it with `Create`'s reaches and no far written.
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

/// SetDetailLevel 0x004556E0 (0x00455790, 0x00455792): a change to 1, 2 or 3 stores its far squared, a change to 3
/// too though its reaches are `Create`'s: from 0 to 3 the far reach squared a cut left is put back to 900.
#[test]
fn set_detail_level_0x004556e0_a_change_to_3_writes_the_far_though_it_is_creates() {
    let mut maps = ShadowMaps::at_start(&options("1", "0"));
    let mut reach = ShadowReach::default();
    let near = CREATED_REACHES.0;
    // A cut's range is taken into the far reach squared and stays there after the cut.
    let kept = reach.begin_cut(50.0);
    reach.update_frame(near, true, 0.0, (0.0, f32::INFINITY));
    reach.end_cut(kept);
    assert_eq!(
        reach.update_frame(near, true, 0.0, (0.0, f32::INFINITY)).unwrap()[1].1,
        50.0
    );
    let writes = maps.far_writes();
    change_level(&mut maps, &mut reach, DETAIL_MOST);
    assert_eq!(maps.far_writes(), writes + 1);
    assert_eq!(maps.reaches(), CREATED_REACHES);
    assert_eq!(
        reach.update_frame(near, true, 0.0, (0.0, f32::INFINITY)).unwrap()[1].1,
        CREATED_REACHES.1,
        "0x00455792: 30 squared again"
    );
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
        assert_eq!(
            reach.update_frame(1.0, true, 0.0, (0.0, f32::INFINITY)).unwrap()[1].1,
            far,
            "level {level}"
        );
    }
}

/// SetDetailLevel 0x004556E0: a change to 0 remakes the maps with none (Create 0x004556AD), so the descriptions are
/// null and it returns at 0x0045572F: no far written, no `ResetMatrices`; the far reach squared stays the last
/// level's.
#[test]
fn set_detail_level_0x004556e0_a_change_to_0_writes_no_far() {
    let mut maps = ShadowMaps::at_start(&options("1", "3"));
    let mut reach = ShadowReach::default();
    change_level(&mut maps, &mut reach, 1);
    let writes = maps.far_writes();
    change_level(&mut maps, &mut reach, 0);
    assert_eq!(maps.detail(), 0);
    assert_eq!(maps.far_writes(), writes, "0x0045572F: nothing written");
    assert_eq!(
        reach.update_frame(1.0, true, 0.0, (0.0, f32::INFINITY)).unwrap()[1].1,
        15.0,
        "level 1's far stays"
    );
    change_level(&mut maps, &mut reach, 2);
    assert_eq!(maps.far_writes(), writes + 1, "back from 0 the level's far is written");
    assert_eq!(
        reach.update_frame(1.0, true, 0.0, (0.0, f32::INFINITY)).unwrap()[1].1,
        20.0
    );
}

/// SetDetailLevel 0x004556E0: `ResetMatrices` runs after the far is stored (the tail call at 0x0045579B), so while
/// a cut's range override is above 0 it stands over the far of the level changed to.
#[test]
fn set_detail_level_0x004556e0_resets_the_matrices_so_a_cuts_override_stands_over_the_far() {
    let mut maps = ShadowMaps::at_start(&options("1", "3"));
    let mut reach = ShadowReach::default();
    reach.begin_cut(50.0);
    change_level(&mut maps, &mut reach, 2);
    assert_eq!(maps.reaches(), (7.0, 20.0));
    assert_eq!(
        reach.update_frame(1.0, true, 0.0, (0.0, f32::INFINITY)).unwrap()[1].1,
        50.0,
        "0x00452D1A: the override, not level 2's 20"
    );
}

/// SetGraphicsDetailLevel 0x00458EB0: the level is stored (0x00458ED3) and the maps are given it (0x00458FF7), so
/// the maps' level and their reaches are the level applied.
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
