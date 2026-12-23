use super::video::{ANTIALIAS_INDEX, SCREEN_RES_INDEX};
use super::*;

fn options() -> Options {
    Options::from_texts(
        Some("[GameOptions]\nDifficultyLevel=2\n[VideoOptions]\nResolutionWidth=1920\nResolutionHeight=1200\n"),
        None,
    )
}

fn game(text: &str) -> Options {
    Options::from_texts(Some(text), None)
}

/// An entry of a list the movie reads, as numbers: a resolution's width and height.
fn listed(o: &Options, n: usize) -> (u32, u32) {
    let text = o.get(&["ScreenResList", &n.to_string()]).unwrap();
    let (w, h) = text.split_once(" x ").unwrap();
    let h = h.split_whitespace().next().unwrap();
    (w.parse().unwrap(), h.parse().unwrap())
}

/// The place in the resolutions listed of a size, as the movie reads the list.
fn place_of(o: &Options, size: (u32, u32)) -> String {
    let n = o.count("ScreenResList").unwrap();
    (0..n).find(|&i| listed(o, i) == size).unwrap().to_string()
}

/// `EclipseGame::InitializeGraphics` (0x0040E4F0) gives `SetTextureQuality` the option at +0x4A0 as read: no clamp
/// to 0..2 (0x0040E601 to 0x0040E60D), so 5 stays 5 and -1 stays -1.
#[test]
fn the_texture_quality_is_given_unclamped() {
    let of = |v: &str| Options::from_texts(Some(&format!("[VideoOptions]\nTexturePack={v}\n")), None).texture_quality();
    for (text, quality) in [("0", 0), ("1", 1), ("2", 2), ("5", 5), ("-1", -1)] {
        assert_eq!(of(text), quality, "{text}");
    }
}

/// `[Movies] FirstRun` is set unless the file says 0 (`CClientOptions::CClientOptions` writes 1 before the ini is
/// read, 0x005EC1A1), and the start menu's mode clears it (`GameModePregame::Enter` 0x0064CB50 (at 0x0064CCE2)),
/// once, into Paragon's own file.
#[test]
fn first_run_is_set_until_the_start_menu_clears_it() {
    let mut o = options();
    assert!(o.first_run(), "no key: the constructor's 1");
    assert!(o.end_first_run() && !o.first_run());
    assert!(!o.end_first_run(), "cleared once");
    assert!(o.commit().contains("FirstRun=0"));
    let o = Options::from_texts(Some("[Movies]\nFirstRun=0\n"), None);
    assert!(!o.first_run());
}

/// SetLowEndHardwareMode 0x004591C0 writes ForceLowSettings on both paths, and
/// GraphicsDetailLevel only for a low-end device. Shadow maps consume that level at startup.
#[test]
fn device_capability_controls_detail_and_startup_shadows() {
    use crate::rendering::shadow_maps::{ShadowMaps, graphics_detail_of};
    for (low_end, previous, forced, detail, shadows) in [
        (false, 1, "0", 2, true),
        (true, 1, "1", 0, false),
        (true, 0, "1", 0, false),
    ] {
        let mut o = game(&format!(
            "[VideoOptions]\nGraphicsDetailLevel=2\nForceLowSettings={previous}\nEnableShadows=1\nTexturePack=1\n"
        ));
        o.set_low_end_hardware_mode(low_end);
        assert_eq!(o.get(&["VideoOptions", "ForceLowSettings"]).as_deref(), Some(forced));
        assert_eq!(
            o.get(&["VideoOptions", "GraphicsDetailLevel"]),
            Some(detail.to_string())
        );
        assert_eq!(graphics_detail_of(&o), detail);
        assert_eq!(ShadowMaps::at_start(&o).enabled(), shadows);
        assert_eq!(o.get(&["VideoOptions", "EnableShadows"]).as_deref(), Some("1"));
        assert_eq!(o.get(&["VideoOptions", "TexturePack"]).as_deref(), Some("1"));
        assert_eq!(o.get(&["GameOptions", "DifficultyLevel"]).as_deref(), Some("1"));
    }
}

#[test]
fn the_resolution_is_a_list_with_the_configured_size_in_it() {
    let mut o = options();
    let n = o.count("ScreenResList").unwrap();
    let at = o.get(&["ScreenResIndex"]).unwrap().parse::<usize>().unwrap();
    assert_eq!(
        o.get(&["ScreenResList", &at.to_string()]).as_deref(),
        Some("1920 x 1200 (16:10)")
    );
    let uhd_16_10 = place_of(&o, (3840, 2400));
    assert_eq!(
        o.get(&["ScreenResList", &uhd_16_10]).as_deref(),
        Some("3840 x 2400 (16:10)")
    );
    for (size, expected) in [
        ((2560, 1080), "2560 x 1080 (21:9)"),
        ((3440, 1440), "3440 x 1440 (21:9)"),
        ((3840, 1080), "3840 x 1080 (32:9)"),
        ((3840, 1200), "3840 x 1200 (32:10)"),
        ((3840, 1600), "3840 x 1600 (21:9)"),
        ((5120, 1440), "5120 x 1440 (32:9)"),
        ((5120, 2160), "5120 x 2160 (21:9)"),
        ((7680, 2160), "7680 x 2160 (32:9)"),
    ] {
        let idx = place_of(&o, size);
        assert_eq!(o.get(&["ScreenResList", &idx]).as_deref(), Some(expected));
    }
    let fhd = place_of(&o, (1920, 1080));
    o.set("ScreenResIndex", &fhd);
    // The choice is made the resolution by OK (`ApplyVideoSelections` 0x005DEE10, from the save).
    o.commit();
    assert_eq!(o.get(&["VideoOptions", "ResolutionWidth"]).as_deref(), Some("1920"));
    assert_eq!(o.get(&["VideoOptions", "ResolutionHeight"]).as_deref(), Some("1080"));
    assert_eq!(o.count("ScreenResList"), Some(n));
}

/// `ApplyVideoSelections` (0x005DEE10): a resolution choice in its list becomes ResolutionWidth and
/// ResolutionHeight (0x005DEE92, 0x005DEED5) at the apply, and not before: while the screen is open the choice is
/// the screen's alone, and a close (`RevertAll`) puts it back.
#[test]
fn a_resolution_choice_in_its_list_becomes_the_resolution_at_the_apply() {
    let mut o = options();
    let want = listed(&o, 1);
    o.set(SCREEN_RES_INDEX, "1");
    assert_eq!(o.get(&[SCREEN_RES_INDEX]).as_deref(), Some("1"));
    assert_eq!(o.resolution(), (1920, 1200), "not applied before the apply");
    o.apply_video_selections();
    assert_eq!(o.resolution(), want);
    // A close before OK: the choice is gone, the resolution as it was.
    let mut o = options();
    o.backup();
    o.set(SCREEN_RES_INDEX, "1");
    o.revert();
    o.commit();
    assert_eq!(o.resolution(), (1920, 1200));
}

/// `ApplyVideoSelections` (0x005DEE10): a resolution choice below 0 (JL 0x005DEE24) or at or past the list's end
/// (JGE 0x005DEE4C) changes nothing; an anti-aliasing choice in its list becomes AntialiasingLevel (0x005DEFCC),
/// one below 0 (0x005DEF5E) or past the end (0x005DEF8D) changing nothing; each choice is applied on its own, an
/// out-of-range one skipping its own block only (0x005DEE24 to 0x005DEED7).
#[test]
fn apply_video_selections_0x005dee10_skips_a_choice_out_of_its_list_alone() {
    let n = options().count("ScreenResList").unwrap();
    for bad in ["-1".to_owned(), n.to_string(), (n + 5).to_string()] {
        let mut o = options();
        o.set(SCREEN_RES_INDEX, &bad);
        o.apply_video_selections();
        assert_eq!(o.resolution(), (1920, 1200), "{bad}");
    }
    let mut o = options();
    o.set(ANTIALIAS_INDEX, "2");
    o.apply_video_selections();
    assert_eq!(o.number("VideoOptions.AntialiasingLevel"), 4.0);
    for bad in ["-1".to_owned(), o.count("AntialiasList").unwrap().to_string()] {
        let mut o = options();
        o.set("VideoOptions.AntialiasingLevel", "4");
        o.set(ANTIALIAS_INDEX, &bad);
        o.apply_video_selections();
        assert_eq!(o.number("VideoOptions.AntialiasingLevel"), 4.0, "{bad}");
    }
    let mut o = options();
    o.set(SCREEN_RES_INDEX, "-1");
    o.set(ANTIALIAS_INDEX, "1");
    o.apply_video_selections();
    assert_eq!(o.resolution(), (1920, 1200));
    assert_eq!(o.number("VideoOptions.AntialiasingLevel"), 2.0);
    let mut o = options();
    let want = listed(&o, 0);
    o.set(SCREEN_RES_INDEX, "0");
    o.set(ANTIALIAS_INDEX, "99");
    o.apply_video_selections();
    assert_eq!(o.resolution(), want);
    assert_eq!(o.number("VideoOptions.AntialiasingLevel"), 0.0);
}

/// The vsync global (0x00C1EB50) is UseVSync as of the last apply (0x005DF071): a change on the screen takes effect
/// at OK, and a close before it leaves the vsync as it was. `ResetDevice` 0x00865B40: the presentation interval
/// follows `VideoOptions.UseVSync` each reset (0x00865B83): the display's refresh when it is set, immediate when it
/// is not, so a change of the option is a change of the interval at the next apply (from the save at OK).
#[test]
fn the_vsync_follows_usevsync_at_the_apply() {
    let mut o = Options::from_texts(Some("[VideoOptions]\nUseVSync=1\n"), None);
    assert!(o.vsync());
    o.backup();
    o.set("VideoOptions.UseVSync", "0");
    assert!(o.vsync(), "not before the apply");
    o.revert();
    assert!(o.vsync());
    o.set("VideoOptions.UseVSync", "0");
    o.commit();
    assert!(!o.vsync());
    let mut o = Options::from_texts(None, None);
    o.set("VideoOptions.UseVSync", "1");
    o.commit();
    assert!(o.vsync());
}

/// The save (`SaveToDragonAgeIni` 0x005E6280) applies the choices before it writes, so the chosen resolution is
/// what is written and kept.
#[test]
fn the_save_writes_the_applied_resolution() {
    let mut o = options();
    let (w, h) = listed(&o, 0);
    o.set(SCREEN_RES_INDEX, "0");
    let text = o.commit();
    assert!(text.contains(&format!("ResolutionWidth={w}\n")), "{text}");
    assert!(text.contains(&format!("ResolutionHeight={h}\n")), "{text}");
    // Kept: a close after OK keeps it.
    o.revert();
    assert_eq!(o.resolution(), (w, h));
}

/// `CreateMainWindow` (0x00416760) makes the window's client area the client options' ResolutionWidth (+0x420) by
/// ResolutionHeight (+0x430), and records that same size: the file's values, Paragon's own file over the game's,
/// and the options' start values where neither file has them.
#[test]
fn the_main_window_is_made_at_the_options_resolution() {
    let game = "[VideoOptions]\nResolutionWidth=1600\nResolutionHeight=900\n";
    assert_eq!(Options::from_texts(Some(game), None).resolution(), (1600, 900));
    // Width and height are read separately: Paragon's file changing one keeps the game's other.
    let own = "[VideoOptions]\nResolutionWidth=1280\n";
    assert_eq!(Options::from_texts(Some(game), Some(own)).resolution(), (1280, 900));
    // CClientOptions::CClientOptions 0x005E7DD0 registers 0x400 by 0x300.
    assert_eq!(Options::from_texts(None, None).resolution(), (1024, 768));
    // The width is not taken for the height, nor the other way round.
    let tall = "[VideoOptions]\nResolutionWidth=700\nResolutionHeight=1000\n";
    assert_eq!(Options::from_texts(Some(tall), None).resolution(), (700, 1000));
}

/// `LoadGroupFromIni` (0x005DE2B0): an option whose key is in its section takes the file's value (slot 0x28,
/// 0x005DE498); a key the file lacks has the start value.
#[test]
fn an_options_key_in_the_file_sets_it() {
    let o = game("[GameOptions]\nDifficultyLevel=3\n[VideoOptions]\nResolutionWidth=1600\nResolutionHeight=900\n");
    assert_eq!(o.difficulty(), 3);
    assert_eq!(o.resolution(), (1600, 900));
    assert_eq!(o.get(&["GameOptions", "DifficultyLevel"]).as_deref(), Some("3"));
    assert_eq!(o.get(&["GameOptions", "ShowGore"]).as_deref(), Some("1"));
    assert_eq!(o.get(&["Nothing", "Here"]), None);
}

/// A missing key or an empty value is a failed read (ReadIniString's count of 0, 0x004E1CA2): the option keeps its
/// start value, not an empty one.
#[test]
fn a_missing_or_empty_value_keeps_the_start_value() {
    let o = game("[GameOptions]\nDifficultyLevel=\n[VideoOptions]\nResolutionWidth=  \n");
    // Constructor defaults at 0x005E7DD0.
    for (section, key, default) in [
        ("GameOptions", "DifficultyLevel", "1"),
        ("VideoOptions", "ResolutionWidth", "1024"),
        ("VideoOptions", "ResolutionHeight", "768"),
    ] {
        assert_eq!(o.get(&[section, key]).as_deref(), Some(default), "{key}");
    }
}

/// A value exactly 0xFF or 0xFE units long is a failed read whatever it is (0x004E1C66, 0x004E1C6E); one unit fewer
/// or more is read.
#[test]
fn a_value_0xff_or_0xfe_units_long_is_not_read() {
    for n in [0xFE, 0xFF] {
        let o = game(&format!("[GameOptions]\nShowGore={}\n", "7".repeat(n)));
        assert_eq!(o.get(&["GameOptions", "ShowGore"]).as_deref(), Some("1"), "{n}");
    }
    for n in [0xFD, 0x100] {
        let v = "7".repeat(n);
        let o = game(&format!("[GameOptions]\nShowGore={v}\n"));
        assert_eq!(o.get(&["GameOptions", "ShowGore"]), Some(v), "{n}");
    }
}

/// `(UNASSIGNED)` is read as the empty string (0x004E1C94), and is read: the option is set to it, not left at its
/// start.
#[test]
fn unassigned_is_read_as_the_empty_string() {
    let o = game("[GameOptions]\nDifficultyLevel=(UNASSIGNED)\n[Movies]\n0=(UNASSIGNED)\n");
    assert_eq!(o.get(&["GameOptions", "DifficultyLevel"]).as_deref(), Some(""));
    assert_eq!(o.get(&["Movies", "0"]).as_deref(), Some(""));
    // Only the whole value: one with more in it is kept as it is.
    let o = game("[Movies]\n0=(UNASSIGNED)x\n");
    assert_eq!(o.get(&["Movies", "0"]), Some("(UNASSIGNED)x".to_owned()));
}

/// The value is `GetPrivateProfileStringW`'s (0x004E1C5E, a 0x200-unit buffer): quotes around it go, and one unit
/// fewer than the buffer is kept (the value a script sees is what the Win32 call returns for the file's text).
#[test]
fn a_value_loses_its_quotes_and_is_cut_to_the_buffer() {
    let o = game("[GameOptions]\nDifficultyLevel=\"3\"\nShowGore='0'\n");
    assert_eq!(o.difficulty(), 3);
    assert_eq!(o.get(&["GameOptions", "ShowGore"]).as_deref(), Some("0"));
    let o = game(&format!("[Movies]\n0={}\n", "y".repeat(522)));
    assert_eq!(o.get(&["Movies", "0"]).map(|v| v.len()), Some(511));
    // Quotes that hold nothing leave an empty value: a failed read.
    let o = game("[GameOptions]\nDifficultyLevel=\"\"\n");
    assert_eq!(o.get(&["GameOptions", "DifficultyLevel"]).as_deref(), Some("1"));
    assert_eq!(profile_value("\"a b\""), "a b");
    assert_eq!(profile_value("'x"), "'x");
    assert_eq!(profile_value(&"y".repeat(600)).len(), 511);
}

/// Section and key are matched without case, under the option's own name, and the first copy of a key is the one
/// read, an empty first copy too (`GetPrivateProfileStringW`'s lookup, 0x004E1C5E).
#[test]
fn keys_match_without_case_and_the_first_copy_is_read() {
    let o = game("[videooptions]\nresolutionwidth=1600\nRESOLUTIONHEIGHT=900\nResolutionHeight=600\n");
    assert_eq!(o.resolution(), (1600, 900));
    assert_eq!(o.get(&["VideoOptions", "ResolutionWidth"]).as_deref(), Some("1600"));
    let o = game("[GameOptions]\nDifficultyLevel=\nDifficultyLevel=3\n");
    assert_eq!(o.get(&["GameOptions", "DifficultyLevel"]).as_deref(), Some("1"));
    // What the file gives is the game's: an option the player leaves alone is not written into Paragon's file.
    let mut o = game("[gameoptions]\ndifficultylevel=3\n");
    assert!(!o.commit().contains("DifficultyLevel"));
}

/// `GetStartupMovie` (0x006DBFE0): an index in the list gives that entry's name, and `PlayStartupMovies`
/// (0x006DC730) asks for them in index order, whatever the order of the file's lines. An index past the list's end
/// gives the empty name (0x006DC025), which is not queued: a key past the list is no movie, and no list at all is
/// no movies. `PlayStartupMovies` queues only a name whose length is not 0: an empty or unset entry, and one the
/// load read as `(UNASSIGNED)`, is left out, and the names after it still play; a list whose every entry is empty
/// queues nothing (each skipped at 0x006DC7E2), so the queue stays empty and it answers false (0x006DC818 to
/// 0x006DC861): no list to play.
#[test]
fn startup_movies_are_the_inis_names_in_index_order_without_the_empty_ones() {
    let o = game("[Movies]\nDisableIntroMovies=0\n2=c.bik\n0=a.bik\n1=b.bik\n");
    assert_eq!(o.startup_movies(), ["a.bik", "b.bik", "c.bik"]);
    let o = game("[Movies]\nDisableIntroMovies=0\n0=a.bik\n10=x.bik\n");
    assert_eq!(o.startup_movies(), ["a.bik", "dragon_age_main.bik"]);
    // `CClientOptions::CClientOptions` (0x005E7DD0) defaults `Movies.0` and `Movies.1`.
    // With DisableIntroMovies=0, default list plays; omitting DisableIntroMovies skips intro movies by default.
    assert_eq!(
        game("[GameOptions]\nDifficultyLevel=2\n[Movies]\nDisableIntroMovies=0\n").startup_movies(),
        ["dragon_age_ea_logo.bik", "dragon_age_main.bik"]
    );
    assert!(game("[GameOptions]\nDifficultyLevel=2\n").startup_movies().is_empty());
    // An empty value (`0=`) fails `ReadIniString` and keeps the default; `(UNASSIGNED)` clears it to `""`.
    let o = game("[Movies]\nDisableIntroMovies=0\n0=\n1=(UNASSIGNED)\n3=d.bik\n9=e.bik\n");
    assert_eq!(o.startup_movies(), ["dragon_age_ea_logo.bik", "d.bik", "e.bik"]);
    let o = game("[Movies]\nDisableIntroMovies=0\n0=(UNASSIGNED)\n1=(UNASSIGNED)\n2=\n");
    assert!(o.startup_movies().is_empty());
    // A name, then an unassigned one, then a name, then an empty last entry; and the same with the intro disabled.
    let ini = "[Movies]\nDisableIntroMovies=0\n0=a.bik\n1=(UNASSIGNED)\n2=b.bik\n3=\n";
    assert_eq!(
        Options::from_texts(Some(ini), None).startup_movies(),
        ["a.bik", "b.bik"]
    );
    let off = "[Movies]\n0=a.bik\n1=(UNASSIGNED)\n2=b.bik\n3=\nDisableIntroMovies=1\n";
    assert!(Options::from_texts(Some(off), None).startup_movies().is_empty());
}

/// `DebugOptions::LoadFromDragonAgeIni` (0x006F9F60): `[DebugOptions] DisableMovies` is read whatever its key's
/// case, 1 sets it and 0 clears it (`SetFromText` 0x00489C40); absent, or a text that is neither, it stays false as
/// registered (0x006F8A80).
#[test]
fn disable_movies_is_the_debug_options_bool() {
    assert!(!game("[Movies]\n0=a.bik\n").disable_movies(), "registered false");
    assert!(game("[DebugOptions]\nDisableMovies=1\n").disable_movies());
    assert!(game("[debugoptions]\ndisablemovies = 1\n").disable_movies());
    assert!(!game("[DebugOptions]\nDisableMovies=0\n").disable_movies());
    assert!(!game("[DebugOptions]\nDisableMovies=-0\n").disable_movies());
    assert!(!game("[DebugOptions]\nDisableMovies=0x\n").disable_movies());
    assert!(game("[DebugOptions]\nDisableMovies=1x\n").disable_movies());
    assert!(game("[DebugOptions]\nDisableMovies=+1x\n").disable_movies());
    assert!(game("[DebugOptions]\nDisableMovies=01x\n").disable_movies());
    assert!(!game("[DebugOptions]\nDisableMovies=2\n").disable_movies());
    assert!(!game("[DebugOptions]\nDisableMovies=-1\n").disable_movies());
    assert!(!game("[DebugOptions]\nDisableMovies=true\n").disable_movies());
    assert!(
        !game("[Movies]\nDisableMovies=1\n").disable_movies(),
        "another section's key"
    );
}

/// `PlayStartupMovies` (0x006DC730) reads `DisableIntroMovies` (ClientOptions +0x530, 0x006DC765) first: set (or
/// absent, since Paragon defaults `DisableIntroMovies` to `1`), nothing is queued; explicit `0` plays the list.
#[test]
fn disable_intro_movies_queues_nothing_and_zero_plays_the_list() {
    let list = "[Movies]\n0=a.bik\n1=b.bik\n";
    assert!(
        game(&format!("{list}DisableIntroMovies=1\n"))
            .startup_movies()
            .is_empty()
    );
    assert_eq!(
        game(&format!("{list}DisableIntroMovies=0\n")).startup_movies(),
        ["a.bik", "b.bik"]
    );
    assert!(
        game(list).startup_movies().is_empty(),
        "absent DisableIntroMovies defaults to skipping intro movies in Paragon"
    );
}

#[test]
fn commit_into_updates_dragon_age_ini_in_place_and_preserves_other_keys() {
    let existing = "[Settings]\nIniVersion=1040\n\n[Movies]\nDisableIntroMovies=0\n0=dragon_age_ea_logo.bik\n1=dragon_age_main.bik\n";
    let mut o = Options::from_texts(Some(existing), None);
    o.set("Movies.DisableIntroMovies", "1");
    let merged = o.commit_into(Some(existing));
    assert!(merged.contains("IniVersion=1040"), "{merged}");
    assert!(merged.contains("DisableIntroMovies=1"), "{merged}");
    assert!(!merged.contains("DisableIntroMovies=0"), "{merged}");
    assert!(merged.contains("0=dragon_age_ea_logo.bik"), "{merged}");

    // Toggling back to 0 in the same session writes 0 back into the updated file.
    o.set("Movies.DisableIntroMovies", "0");
    let merged2 = o.commit_into(Some(&merged));
    assert!(merged2.contains("DisableIntroMovies=0"), "{merged2}");
    assert!(!merged2.contains("DisableIntroMovies=1"), "{merged2}");
}

/// `GUIOptions::OnShow` (0x0072EBE0, `CopyToSaved` 0x005E4880): the options as they are at the show are what a
/// close puts back, not those of an earlier show.
#[test]
fn the_show_saves_the_options_as_they_are_then() {
    let mut o = options();
    o.backup();
    o.set("GameOptions.DifficultyLevel", "3");
    // A second show, with no OK between: the backup is now 3.
    o.backup();
    o.set("GameOptions.DifficultyLevel", "0");
    o.revert();
    assert_eq!(o.difficulty(), 3);
}

/// The show builds the choices again (`BuildResolutionChoices` 0x005E40F0, from `CopyToSaved`'s `true` at
/// 0x0072EBE9): a choice made and not applied is gone, the screen reads the current resolution's and level's
/// places, and an OK after the show applies nothing of the old choice.
#[test]
fn the_show_sets_the_choices_back_to_the_current_options() {
    let mut o = options();
    o.set("VideoOptions.AntialiasingLevel", "4");
    let resolution = place_of(&o, (1920, 1200));
    let level = "2".to_owned(); // The movie lists 0, 2, 4 and 8 samples.
    o.set(SCREEN_RES_INDEX, "0");
    o.set(ANTIALIAS_INDEX, "0");
    o.backup();
    assert_eq!(o.get(&[SCREEN_RES_INDEX]), Some(resolution));
    assert_eq!(o.get(&[ANTIALIAS_INDEX]), Some(level));
    o.commit();
    assert_eq!(o.resolution(), (1920, 1200));
    assert_eq!(o.number("VideoOptions.AntialiasingLevel"), 4.0);
    // A close after the show does not bring the old choice back.
    let mut o = options();
    o.set(SCREEN_RES_INDEX, "0");
    o.backup();
    o.revert();
    o.commit();
    assert_eq!(o.resolution(), (1920, 1200));
}

/// The show applies nothing: the resolution, the anti-aliasing level and the vsync are as they were before it.
#[test]
fn the_show_applies_nothing() {
    let mut o = Options::from_texts(
        Some("[VideoOptions]\nResolutionWidth=1920\nResolutionHeight=1200\nUseVSync=1\nAntialiasingLevel=2\n"),
        None,
    );
    o.set("VideoOptions.UseVSync", "0");
    o.set(SCREEN_RES_INDEX, "0");
    o.set(ANTIALIAS_INDEX, "3");
    o.backup();
    assert!(o.vsync(), "the vsync waits for the apply");
    assert_eq!(o.resolution(), (1920, 1200));
    assert_eq!(o.number("VideoOptions.AntialiasingLevel"), 2.0);
}

/// `GUIOptions::Close` (0x0072EC00, `RevertAll` 0x005E5F60 copying every group back from the saved options): every
/// value changed while the screen was up is the show's again, in each group, and one set that the show did not have
/// is gone.
#[test]
fn close_0x0072ec00_puts_every_option_back_to_the_shows() {
    let mut o = options();
    o.set("GameOptions.DifficultyLevel", "3");
    o.backup();
    o.set("GameOptions.DifficultyLevel", "0");
    o.set("GameOptions.ShowGore", "0");
    o.set("VideoOptions.UseVSync", "1");
    o.set("AudioOptions.MusicVolume", "7");
    o.set("Nothing.Here", "1");
    o.revert();
    assert_eq!(o.difficulty(), 3);
    assert_eq!(o.get(&["GameOptions", "ShowGore"]).as_deref(), Some("1"));
    assert_eq!(o.get(&["VideoOptions", "UseVSync"]).as_deref(), Some("0"));
    assert_eq!(o.get(&["AudioOptions", "MusicVolume"]).as_deref(), Some("10"));
    assert_eq!(o.get(&["Nothing", "Here"]), None);
    assert_eq!(o.resolution(), (1920, 1200));
}

/// The close's copy of the video group rebuilds the choices (`CopyTabFrom` 0x005E49C0, group 4 ->
/// `BuildResolutionChoices` 0x005E40F0): a resolution or anti-aliasing choice not applied is dropped, the screen
/// reads the current options' places again, and an OK after the close applies nothing of it.
#[test]
fn close_0x0072ec00_drops_a_choice_not_applied() {
    let mut o = options();
    o.set("VideoOptions.AntialiasingLevel", "4");
    o.commit();
    let resolution = place_of(&o, (1920, 1200));
    let level = "2".to_owned(); // The movie lists 0, 2, 4 and 8 samples.
    o.backup();
    o.set(SCREEN_RES_INDEX, "0");
    o.set(ANTIALIAS_INDEX, "0");
    o.revert();
    assert_eq!(o.get(&[SCREEN_RES_INDEX]), Some(resolution));
    assert_eq!(o.get(&[ANTIALIAS_INDEX]), Some(level));
    o.commit();
    assert_eq!(o.resolution(), (1920, 1200));
    assert_eq!(o.number("VideoOptions.AntialiasingLevel"), 4.0);
}

/// A second close with nothing changed between (`RevertAll` 0x005E5F60 copying the same saved values again) changes
/// no value: the options are as the first close left them.
#[test]
fn close_0x0072ec00_twice_changes_nothing_the_second_time() {
    let mut o = options();
    o.backup();
    o.set("GameOptions.DifficultyLevel", "0");
    o.set(SCREEN_RES_INDEX, "0");
    assert!(o.revert() > 0);
    let first = (o.difficulty(), o.get(&[SCREEN_RES_INDEX]), o.resolution());
    assert_eq!(o.revert(), 0);
    assert_eq!((o.difficulty(), o.get(&[SCREEN_RES_INDEX]), o.resolution()), first);
}

#[test]
fn cancel_restores_the_file_value_and_restore_defaults_uses_the_constructor_value() {
    let mut o = options();
    o.set("GameOptions.DifficultyLevel", "3");
    assert_eq!(o.difficulty(), 3);
    o.revert();
    assert_eq!(o.difficulty(), 2);
    o.set("GameOptions.DifficultyLevel", "0");
    o.restore(0);
    assert_eq!(o.difficulty(), 1);
}

/// The training modes seen are kept in Paragon's file and read back over the game's.
#[test]
fn the_training_modes_seen_are_kept_in_our_file() {
    let mut o = Options::from_texts(Some("[GameOptions]\nShowTutorials=1\n"), None);
    o.set("GameOptions.CompletedTraining", "5");
    let text = o.commit();
    assert!(text.contains("CompletedTraining=5"), "{text}");
    let back = Options::from_texts(Some("[GameOptions]\nShowTutorials=1\n"), Some(&text));
    assert_eq!(back.get(&["GameOptions", "CompletedTraining"]).as_deref(), Some("5"));
}

/// `SetUpFileAliases` (0x0040F000): a first start (neither language in the file) on a text-only translation, Czech
/// text over English voice, takes the two languages and turns the subtitles on, and the two are kept for the next
/// start, which then leaves the subtitles as the player set them.
#[test]
fn a_first_start_with_a_voice_of_another_language_shows_subtitles() {
    let mut first = Options::from_texts(Some("[GameOptions]\nSubtitlesLevel=0\n"), None);
    assert_eq!((first.locale(), first.vo_language()), ("", ""));
    assert!(first.settle_languages("cs-cz", "en-us"));
    assert_eq!(first.subtitles(), 1);
    let kept = first.commit();
    let mut next = Options::from_texts(Some("[GameOptions]\nSubtitlesLevel=0\n"), Some(&kept));
    assert_eq!((next.locale(), next.vo_language()), ("cs-cz", "en-us"));
    next.set(SUBTITLES_LEVEL, "0");
    assert!(!next.settle_languages("cs-cz", "en-us"), "nothing changes once settled");
    assert_eq!(next.subtitles(), 0, "set languages never turn the subtitles on");
}

/// The subtitles stay as they are where the two settle on one language, or where either was in the file.
#[test]
fn one_language_or_a_set_one_leaves_the_subtitles() {
    let mut same = Options::from_texts(None, None);
    assert!(same.settle_languages("en-us", "en-us"));
    assert_eq!(same.subtitles(), 0);
    let mut given = Options::from_texts(Some("[GameOptions]\nLocale=cs-cz\n"), None);
    assert!(given.settle_languages("cs-cz", "en-us"));
    assert_eq!(given.subtitles(), 0);
}

/// D3DGraphicsDriverManager::ResetDevice 0x00865B40: a windowed device's back buffer is at least 200 by 200
/// (0x00865BBA, 0x00865BC2).
#[test]
fn reset_device_0x00865b40_keeps_the_back_buffer_at_least_two_hundred_square() {
    let mut options = Options::from_texts(None, None);
    options.set("VideoOptions.ResolutionWidth", "100");
    options.set("VideoOptions.ResolutionHeight", "768");
    assert_eq!(options.resolution(), (200, 768));
    options.set("VideoOptions.ResolutionWidth", "1280");
    options.set("VideoOptions.ResolutionHeight", "150");
    assert_eq!(options.resolution(), (1280, 200));
}

/// The options of a windowed 1920 by 1200 game, as the screen's show leaves them (the backup taken).
fn shown() -> Options {
    let mut o = Options::from_texts(
        Some("[VideoOptions]\nResolutionWidth=1920\nResolutionHeight=1200\nFullScreen=0\nUseVSync=1\n"),
        None,
    );
    o.backup();
    o
}

fn mode(width: u32, height: u32, windowed: bool) -> DisplayChange {
    DisplayChange::Mode(DisplayMode {
        width,
        height,
        windowed,
    })
}

/// HandleMessage_CommitOptionsMessage 0x005E6B60 -> ApplyChangedOptions 0x005E1370: a FullScreen ticked on the
/// screen (live, `SetClientOptionMessage`) asks nothing of the display until OK, which asks SetDisplayMode
/// 0x004027E0 for the options' size, not windowed (SETZ 0x005E223F); it compares with the options kept (CopyToSaved
/// 0x005E4880 at 0x005E7422 after it): a second OK with nothing changed asks nothing, and unticking asks for the
/// windowed mode.
#[test]
fn apply_changed_options_0x005e1370_full_screen_ticked_sets_the_display_mode_at_ok() {
    let mut o = shown();
    o.set("VideoOptions.FullScreen", "1");
    assert_eq!(o.take_display_change(), None, "the tick alone applies nothing");
    o.commit_options_message();
    assert_eq!(o.take_display_change(), Some(mode(1920, 1200, false)));
    assert_eq!(o.take_display_change(), None, "taken once");
    o.commit_options_message();
    assert_eq!(
        o.take_display_change(),
        None,
        "compared with the options kept at the last OK"
    );
    o.set("VideoOptions.FullScreen", "0");
    o.commit_options_message();
    assert_eq!(o.take_display_change(), Some(mode(1920, 1200, true)));
}

/// ApplyChangedOptions 0x005E1370: a resolution chosen and applied by the save (ApplyVideoSelections 0x005DEE10,
/// from SaveToDragonAgeIni at 0x005E6B89, before the compare) is a changed ResolutionWidth (0x005E1E09):
/// SetDisplayMode with the new size, windowed as the option says.
#[test]
fn apply_changed_options_0x005e1370_a_resolution_applied_by_the_save_sets_the_display_mode() {
    let mut o = shown();
    let at = place_of(&o, (1280, 720));
    o.set(SCREEN_RES_INDEX, &at);
    o.commit_options_message();
    assert_eq!(o.take_display_change(), Some(mode(1280, 720, true)));
}

/// ApplyChangedOptions 0x005E1370: with the mode unchanged, a changed UseVSync (0x005E24EE) or AntialiasingLevel
/// (0x005E239B) resets the device (slot 0xE0, 0x005E264D); a change of another option asks nothing of the display.
#[test]
fn apply_changed_options_0x005e1370_vsync_or_antialiasing_alone_resets_the_device() {
    for (option, value) in [("VideoOptions.UseVSync", "0"), ("VideoOptions.AntialiasingLevel", "4")] {
        let mut o = shown();
        o.set(option, value);
        o.commit_options_message();
        assert_eq!(o.take_display_change(), Some(DisplayChange::Reset), "{option}");
    }
    let mut o = shown();
    o.set("GameOptions.DifficultyLevel", "3");
    o.commit_options_message();
    assert_eq!(o.take_display_change(), None);
}

/// ApplyChangedOptions 0x005E1370: a mode change with the vsync changed too is SetDisplayMode only (0x005E2267
/// jumps past the reset's compares).
#[test]
fn apply_changed_options_0x005e1370_a_mode_change_takes_the_place_of_the_reset() {
    let mut o = shown();
    o.set("VideoOptions.FullScreen", "1");
    o.set("VideoOptions.UseVSync", "0");
    o.commit_options_message();
    assert_eq!(o.take_display_change(), Some(mode(1920, 1200, false)));
}

/// A save alone (the training modes' SetTrainingMode 0x00692E90 -> SaveToDragonAgeIni 0x005E6280) runs no
/// ApplyChangedOptions: a FullScreen ticked on the screen asks nothing of the display.
#[test]
fn save_to_dragon_age_ini_0x005e6280_alone_asks_nothing_of_the_display() {
    let mut o = shown();
    o.set("VideoOptions.FullScreen", "1");
    o.commit();
    assert_eq!(o.take_display_change(), None);
}

/// The screen's Close (GUIOptions::Close 0x0072EC00 -> RevertAll 0x005E5F60) puts the kept options back and asks
/// nothing of the display: a tick not OKed is gone.
#[test]
fn gui_options_close_0x0072ec00_drops_a_full_screen_tick_without_a_display_change() {
    let mut o = shown();
    o.set("VideoOptions.FullScreen", "1");
    o.revert();
    assert!(o.display_mode().windowed);
    assert_eq!(o.take_display_change(), None);
}

/// OnWindowMessage 0x00414970, Alt+Enter (0x00414E76): FullScreen set to whether it was 0 (SETZ 0x00414E9E), and
/// its CommitOptionsMessage (vtable 0x00AE00EC) applies it: full screen from a window, a window from full screen.
#[test]
fn on_window_message_0x00414970_alt_enter_turns_full_screen_over_and_commits() {
    let mut o = shown();
    o.toggle_full_screen();
    o.commit_options_message();
    assert_eq!(o.take_display_change(), Some(mode(1920, 1200, false)));
    o.toggle_full_screen();
    o.commit_options_message();
    assert_eq!(o.take_display_change(), Some(mode(1920, 1200, true)));
}

/// InitializeGraphics 0x0040E4F0 (0x0040E588-0x0040E5B0): the start's mode is the options' FullScreen (+0x410),
/// ResolutionWidth (+0x420) and ResolutionHeight (+0x430); FullScreen's start value is 1.
#[test]
fn initialize_graphics_0x0040e4f0_starts_in_the_options_mode() {
    let file = "[VideoOptions]\nResolutionWidth=1600\nResolutionHeight=900\nFullScreen=1\n";
    let o = Options::from_texts(Some(file), None);
    assert_eq!(
        o.display_mode(),
        DisplayMode {
            width: 1600,
            height: 900,
            windowed: false
        }
    );
    let o = Options::from_texts(Some("[VideoOptions]\nFullScreen=0\n"), None);
    assert_eq!(
        o.display_mode(),
        DisplayMode {
            width: 1024,
            height: 768,
            windowed: true
        }
    );
    assert!(!Options::from_texts(None, None).display_mode().windowed);
}

fn adapter_mode(width: u32, height: u32, bits: u16, hz: u32) -> ListedMode {
    ListedMode {
        width,
        height,
        bits,
        refresh_millihertz: hz * 1000,
    }
}

/// FindClosestDisplayResolution 0x00866250: an exact size of the format is taken; with no exact size listed, the
/// mode of the least |dw| + |dh|, on a tie the first in the adapter's list (EnumerateAdapters 0x0086DC80 sorts it
/// wider first, so the wider; only a strictly nearer one replaces it), passing over the modes of another format
/// (0x008662E9); the search starts from 100000 (0x0086627A): a mode that far is never taken.
#[test]
fn find_closest_display_resolution_0x00866250_takes_the_exact_then_the_nearest_size() {
    let modes = [
        adapter_mode(1280, 720, 32, 60),
        adapter_mode(1920, 1080, 32, 60),
        adapter_mode(1920, 1200, 32, 60),
    ];
    assert_eq!(full_screen_mode(&modes, (1920, 1080), None), Some(modes[1]));
    let modes = [
        adapter_mode(1600, 900, 16, 60),
        adapter_mode(1280, 720, 32, 60),
        adapter_mode(1920, 1080, 32, 60),
    ];
    assert_eq!(
        full_screen_mode(&modes, (1600, 900), None),
        Some(modes[2]),
        "a tie: the wider, first in the adapter's order"
    );
    assert_eq!(full_screen_mode(&modes, (1700, 1000), None), Some(modes[2]));
    assert_eq!(
        full_screen_mode(&[adapter_mode(800, 600, 16, 60)], (800, 600), None),
        None
    );
    assert_eq!(
        full_screen_mode(&[adapter_mode(200_000, 600, 32, 60)], (1, 600), None),
        None
    );
}

#[test]
fn display_size_ties_prefer_height_before_refresh_and_exclude_the_distance_limit() {
    let modes = [adapter_mode(1920, 1080, 32, 60), adapter_mode(1920, 1200, 32, 75)];
    assert_eq!(full_screen_mode(&modes, (1920, 1140), Some(60_000)), Some(modes[1]));
    let mode = adapter_mode(800, 600, 32, 60);
    assert_eq!(full_screen_mode(&[mode], (100_800, 600), None), None);
    assert_eq!(full_screen_mode(&[mode], (100_799, 600), None), Some(mode));
    let huge = adapter_mode(u32::MAX, 601, 32, 60);
    assert_eq!(full_screen_mode(&[huge], (u32::MAX, 600), None), Some(huge));
}

/// FindClosestDisplayResolution 0x00866250 casts each unsigned difference to int before abs.
/// UINT_MAX minus zero becomes -1, putting this mode just two pixels from the request.
#[test]
fn display_distance_treats_uint_max_minus_zero_as_minus_one() {
    let huge = adapter_mode(u32::MAX, 601, 32, 60);
    assert_eq!(full_screen_mode(&[huge], (0, 600), None), Some(huge));
}

/// EnumerateAdapters 0x0086DC80 shall keep no mode narrower than 800 or shorter than 600 (CD3DEnumeration's
/// minWidth and minHeight, 0x0086D630), so a smaller size asked is given the nearest mode of at least that size.
#[test]
fn enumerate_adapters_0x0086dc80_lists_no_mode_under_800_by_600() {
    let modes = [
        adapter_mode(640, 480, 32, 60),
        adapter_mode(800, 600, 32, 60),
        adapter_mode(1024, 768, 32, 60),
    ];
    assert_eq!(full_screen_mode(&modes, (640, 480), None), Some(modes[1]));
    assert_eq!(full_screen_mode(&modes[..1], (640, 480), None), None);
}

/// FitCreationParametersToMode 0x00866E00 (0x008675CC-0x008675E7) shall take, of the chosen size's modes, the
/// refresh nearest the desktop's (GetAdapterDisplayMode's, read at 0x00867536), on a tie the first in the adapter's
/// list (the higher rate, EnumerateAdapters 0x0086DC80's order), an exact one ending the search; with none known,
/// the size's first in that list.
#[test]
fn fit_creation_parameters_to_mode_0x00866e00_takes_the_refresh_nearest_the_desktops() {
    let modes = [
        adapter_mode(1920, 1080, 32, 60),
        adapter_mode(1920, 1080, 32, 120),
        adapter_mode(1920, 1080, 32, 144),
        adapter_mode(1280, 720, 32, 75),
    ];
    let cases = [
        ("exact", Some(144_000), 2),
        ("nearest of the size", Some(75_000), 0),
        ("a tie: the higher, first in the adapter's order", Some(90_000), 1),
        ("none known", None, 2),
        ("zero means unknown", Some(0), 2),
    ];
    for (name, desktop, expected) in cases {
        assert_eq!(
            full_screen_mode(&modes, (1920, 1080), desktop),
            Some(modes[expected]),
            "{name}"
        );
    }
}

/// HandleMessage_SetClientOptionMessage 0x005DE180 sets the live option and applies the audio options only
/// (0x005DE283): the renderer's options (`g_ClientOptionsSaved`) are the ones kept, moved by OK (CopyToSaved
/// 0x005E4880 at 0x005E7422) and not by a close.
#[test]
fn set_client_option_message_0x005de180_leaves_the_saved_video_options_until_ok() {
    let mut o = shown();
    o.set("VideoOptions.GraphicsDetailLevel", "0");
    assert_eq!(
        o.saved().number("VideoOptions.GraphicsDetailLevel"),
        3.0,
        "the constructor's 3 until OK"
    );
    o.revert();
    assert_eq!(o.saved().number("VideoOptions.GraphicsDetailLevel"), 3.0);
    o.set("VideoOptions.GraphicsDetailLevel", "0");
    o.commit_options_message();
    assert_eq!(o.saved().number("VideoOptions.GraphicsDetailLevel"), 0.0);
}

/// When the Options screen sets an option, a script's read of it shall give the new value at once, before any OK,
/// while the options kept for the renderer still hold the old one; and when the screen closes without OK, the
/// script's read shall give the kept value again. [GetAutoPauseCombatStatus 0x0065E520, GetGamePlotAssist
/// 0x00666B10, GetShowSpecialMoveFloaties 0x00666340, GetGraphicsDetailLevel 0x00654CE0: each reads
/// g_ClientOptions; HandleMessage_SetClientOptionMessage 0x005DE180; RevertAll 0x005E5F60]
#[test]
fn a_script_reads_an_option_as_the_screen_last_set_it() {
    let mut o = Options::from_texts(
        Some("[GameOptions]\nAutoPauseCombat=0\nPlotAssist=1\n[VideoOptions]\nGraphicsDetailLevel=3\n"),
        None,
    );
    o.backup();
    let kept = o.script_read();
    assert!(!kept.auto_pause_combat);
    o.set("GameOptions.AutoPauseCombat", "1");
    o.set("GameOptions.PlotAssist", "2");
    o.set("GameOptions.ShowSpecialMoveFloaties", "0");
    o.set("VideoOptions.GraphicsDetailLevel", "1");
    assert_eq!(
        o.script_read(),
        ScriptRead {
            graphics_detail_level: 1,
            auto_pause_combat: true,
            show_special_move_floaties: false,
            plot_assist: 2,
        },
        "seen before OK"
    );
    assert_eq!(
        o.saved().script_read(),
        kept,
        "the options kept for the renderer wait for OK"
    );
    o.revert();
    assert_eq!(o.script_read(), kept, "a close without OK puts the kept values back");
}

/// When the player gives OK on the Options screen while a module is loaded, the engine shall queue one
/// OPTIONS_CHANGED event (96) to the module, the module its creator, to be heard at the next drain; a value set
/// without OK shall queue none. [HandleMessage_CommitOptionsMessage 0x005E6B60: the type 0x60 at 0x005E6BFE,
/// AddEventDeltaTime at 0x005E6C08]
#[test]
fn an_ok_on_the_options_screen_tells_the_module() {
    let mut w = World::default();
    let module = w.module();
    let mut o = Options::from_texts(None, None);
    let heard = |w: &World| -> Vec<_> {
        w.pending_events()
            .into_iter()
            .filter(|(_, q)| q.event.kind == 96)
            .map(|(to, q)| (to, q.event.kind, q.event.creator, q.event.target))
            .collect()
    };
    o.set("GameOptions.DifficultyLevel", "2");
    if o.take_options_changed() {
        raise_options_changed(&mut w);
    }
    assert!(heard(&w).is_empty(), "a value set is no OK");
    o.commit_options_message();
    if o.take_options_changed() {
        raise_options_changed(&mut w);
    }
    assert_eq!(
        heard(&w),
        [(module, 96, module, crate::scripting::value::OBJECT_INVALID)]
    );
    assert!(!o.take_options_changed(), "one OK, one event");
}

/// Where DragonAge.ini lacks an option's key, the option shall hold the value the engine's options object is made
/// with: no vsync, the medium texture pack, graphics detail 3 (so an area keeps its detail creatures).
/// [CClientOptions::CClientOptions 0x005E7DD0: UseVSync registered false, TexturePack's 1 stored at 0x005EBA5D,
/// GraphicsDetailLevel's 3 at 0x005EBE00]
#[test]
fn an_option_the_file_lacks_holds_the_constructors_value() {
    let o = Options::from_texts(None, None);
    assert!(!o.vsync());
    assert_eq!(o.texture_quality(), 1);
    assert_eq!(o.script_read().graphics_detail_level, 3);
    assert_eq!(o.number("VideoOptions.GraphicsDetailLevel"), 3.0);
}

/// PlotAssist moved on the screen reaches the plot markers only at OK; a close without OK leaves them as they were. The
/// damage numbers are read live. [ApplyChangedOptions 0x005E1370: UpdatePlotMarker on every object where PlotAssist
/// changed; HandleMessage_CommitOptionsMessage 0x005E6B60]
#[test]
fn plot_assist_reaches_the_floaties_only_at_ok() {
    let mut o = Options::from_texts(Some("[GameOptions]\nPlotAssist=1\nShowPartyDamageNumbers=1\n"), None);
    o.backup();
    o.set("GameOptions.PlotAssist", "0");
    o.set("GameOptions.ShowPartyDamageNumbers", "0");
    assert!(o.floaty_choices().plot_assist, "moved, not kept");
    assert!(!o.floaty_choices().party_numbers, "the numbers live");
    o.revert();
    assert!(o.floaty_choices().plot_assist, "cancelled");
    o.set("GameOptions.PlotAssist", "0");
    o.commit_options_message();
    assert!(!o.floaty_choices().plot_assist, "kept at OK");
}

/// `CClientOptions::CopyTabFrom` (0x005E49C0): restoring the Video tab (group 4) rebuilds resolution and MSAA
/// choices so pending `ScreenResIndex` and `AntialiasIndex` selections do not remain stale or overwrite restored
/// defaults on OK.
#[test]
fn restore_video_defaults_rebuilds_resolution_and_antialias_choices() {
    let mut o = options();
    o.set("VideoOptions.AntialiasingLevel", "4");
    o.commit();
    let current_res_index = place_of(&o, (1920, 1200));
    o.set(SCREEN_RES_INDEX, "0");
    o.set(ANTIALIAS_INDEX, "3");
    o.restore(4);
    assert_eq!(o.get(&[SCREEN_RES_INDEX]), Some(current_res_index));
    assert_eq!(o.get(&[ANTIALIAS_INDEX]).as_deref(), Some("0"));
    assert_eq!(o.number("VideoOptions.AntialiasingLevel"), 0.0);
    o.commit();
    assert_eq!(o.resolution(), (1920, 1200));
    assert_eq!(o.number("VideoOptions.AntialiasingLevel"), 0.0);
}

/// `Options::from_texts` parses Paragon's overlay file through `load_group_from_ini` (0x005DE2B0): case-insensitive
/// section/key matching, quote stripping, and `(UNASSIGNED)` round-tripping through `commit()`.
#[test]
fn own_ini_uses_load_group_from_ini_and_round_trips_empty_values() {
    let base = "[GameOptions]\nDifficultyLevel=2\n[Movies]\n0=a.bik\n";
    let own = "[gameoptions]\ndifficultylevel=\"3\"\n[movies]\n0=(UNASSIGNED)\n";
    let mut o = Options::from_texts(Some(base), Some(own));
    assert_eq!(o.difficulty(), 3);
    assert_eq!(o.get(&["Movies", "0"]).as_deref(), Some(""));
    let saved = o.commit();
    assert!(saved.contains("0=(UNASSIGNED)\n"), "{saved}");
    let reloaded = Options::from_texts(Some(base), Some(&saved));
    assert_eq!(reloaded.difficulty(), 3);
    assert_eq!(reloaded.get(&["Movies", "0"]).as_deref(), Some(""));
}

/// `ScreenResList` filters curated resolutions to the primary monitor's physical size and aspect ratio while
/// preserving the currently configured size, formatting labels identically to the launcher.
#[test]
fn screen_res_list_filters_to_display_size_and_preserves_configured_size() {
    let mut o = options();
    o.set_display_size((1920, 1080));
    let labels: Vec<String> = (0..o.count("ScreenResList").unwrap())
        .map(|i| o.get(&["ScreenResList", &i.to_string()]).unwrap())
        .collect();
    // Configured size (1920x1200) is kept alongside the 1080p monitor's choices, with no oversized 4K/8K entries.
    assert_eq!(
        labels,
        [
            "1280 x 720 (16:9)",
            "1600 x 900 (16:9)",
            "1920 x 1080 (16:9)",
            "1920 x 1200 (16:10)",
        ]
    );

    o.set_display_size((3440, 1440));
    let ultrawide: Vec<String> = (0..o.count("ScreenResList").unwrap())
        .map(|i| o.get(&["ScreenResList", &i.to_string()]).unwrap())
        .collect();
    assert_eq!(
        ultrawide,
        [
            "1280 x 720 (16:9)",
            "1600 x 900 (16:9)",
            "1920 x 1080 (16:9)",
            "1920 x 1200 (16:10)",
            "2560 x 1080 (21:9)",
            "2560 x 1440 (16:9)",
            "3440 x 1440 (21:9)",
        ]
    );
}

#[test]
fn antialias_list_caps_at_adapter_supported_samples_and_clamps_index() {
    let mut o = options();
    o.set("VideoOptions.AntialiasingLevel", "8");
    o.set_antialias_samples([0, 2, 4]);
    let labels: Vec<String> = (0..o.count("AntialiasList").unwrap())
        .map(|i| o.get(&["AntialiasList", &i.to_string()]).unwrap())
        .collect();
    assert_eq!(labels, ["0", "2", "4"]);
    assert_eq!(o.get(&[ANTIALIAS_INDEX]).as_deref(), Some("2"));

    // Selecting index 2 writes 4, never 8.
    o.set(ANTIALIAS_INDEX, "2");
    o.commit();
    assert_eq!(o.number("VideoOptions.AntialiasingLevel"), 4.0);
}
