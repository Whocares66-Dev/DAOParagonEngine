use crate::tests_support::{FakeMusicHost, settle, town_theme};

use super::*;

// 0x005C0E20 with a delay of 5, then 0x005C50FD and 0x005C512F: the theme change waits five frames, stops the old
// theme, loads the group once nothing sounds (0x005C27A0) and plays no track until one is asked for.
#[test]
fn a_theme_change_waits_five_frames_then_loads_and_plays_nothing() {
    let mut host = FakeMusicHost::town();
    let mut theme = Theme::default();
    assert!(theme.set_theme("music\\town", THEME_CHANGE_FRAMES, &mut host));
    // Asking for the same pending theme with '/' instead of '\\' is a no-op and keeps the delay intact.
    assert!(theme.set_theme("music/town", 0, &mut host));
    assert_eq!(theme.state(), ThemeState::ThemeChangeDelay { frames: 5 });
    for left in (1..5).rev() {
        theme.update(0.1, false, &mut host);
        assert_eq!(theme.state(), ThemeState::ThemeChangeDelay { frames: left });
    }
    theme.update(0.1, false, &mut host);
    assert_eq!(theme.state(), ThemeState::ChangingTheme);
    theme.update(0.1, false, &mut host);
    assert_eq!(theme.state(), ThemeState::Stopped);
    assert!(host.log.contains(&"load music/town".to_owned()));
    assert!(!host.plays(MAIN) && !host.plays(COMBAT));
    assert_eq!(theme.current_track(), "");
}

// 0x005C0F0A: a name with no `/` once each `\` is one is refused and changes nothing.
#[test]
fn a_theme_name_with_no_slash_is_refused() {
    let mut host = FakeMusicHost::town();
    let mut theme = town_theme(&mut host);
    assert!(!theme.set_theme("camp", THEME_CHANGE_FRAMES, &mut host));
    assert_eq!(theme.state(), ThemeState::Stopped);
}

/// When a track is let go, the theme shall raise its volume from almost nothing to full over the track's designed
/// fade-in, each frame sounding the fade as the frame before left it: a frame longer than all that is left of the
/// fade-in still sounds the fade it began with, and the frame after it is at full volume. [SwitchTrack 0x005C2D00;
/// UpdateVolumeAndPitch 0x005C3E60: the volume set at 0x005C3F13 before the step at 0x005C3F26]
#[test]
fn the_first_track_fades_in_over_its_designed_fade_in() {
    let mut host = FakeMusicHost::town();
    let mut theme = town_theme(&mut host);
    theme.set_track(MAIN, false, false);
    settle(&mut theme, &mut host, false);
    assert_eq!((theme.state(), theme.current_track()), (ThemeState::Playing, MAIN));
    assert!(host.plays(MAIN));
    assert!(!host.log.iter().any(|l| l.starts_with("place main")));
    let fading = host.named(MAIN).map_or_default(|e| e.volume);
    // State 6 holds the fade at 0.0001. State 7 sounds that level before the first 100 ms step.
    assert_eq!(fading, 0.0001);
    theme.update(10.0, false, &mut host);
    let heard = host.named(MAIN).map_or_default(|e| e.volume);
    assert!(
        (heard - 0.1001).abs() < 1e-6,
        "100 ms into the one-second fade: {heard}"
    );
    theme.update(0.1, false, &mut host);
    assert_eq!(host.named(MAIN).map(|e| e.volume), Some(1.0));
}

/// When a theme is loaded, the theme shall forget a hand-back to `main` left set by a track of the theme before, so
/// that a track asked for without force in the new theme is played. [LoadTheme 0x005C27A0: 0x005C2C4F; the rest
/// state's test of the flag, 0x005C51C7]
#[test]
fn a_theme_loaded_forgets_the_hand_back_of_the_theme_before() {
    let mut host = FakeMusicHost::town();
    let mut theme = town_theme(&mut host);
    theme.set_track("bhm_mage_end", true, false);
    settle(&mut theme, &mut host, false);
    assert!(theme.returns_to_main(), "the scene's track hands back");
    assert!(theme.set_theme("music\\_menu", THEME_CHANGE_FRAMES, &mut host));
    for _ in 0..THEME_CHANGE_FRAMES + 2 {
        theme.update(0.1, false, &mut host);
    }
    assert_eq!(theme.state(), ThemeState::Stopped);
    assert!(!theme.returns_to_main());
    theme.set_track(MAIN, false, false);
    settle(&mut theme, &mut host, false);
    assert_eq!((theme.state(), theme.current_track()), (ThemeState::Playing, MAIN));
    assert!(host.plays(MAIN));
}

// 0x005C2D00 (`combat` takes the stinger `from_main`), 0x005C4C1B..0x005C4E4F (the start place on the old
// timeline), 0x005C4E79 (the wait for the old track), 0x005C5015 (the old track stopped once the new one moves).
#[test]
fn main_to_combat_starts_on_the_old_tracks_timeline_behind_its_stinger() {
    let mut host = FakeMusicHost::town();
    let mut theme = town_theme(&mut host);
    theme.set_track(MAIN, false, false);
    settle(&mut theme, &mut host, false);
    if let Some(main) = host.named(MAIN) {
        main.position = Some(10_000);
    }
    if let Some(combat) = host.named(COMBAT) {
        combat.sync_points = vec![9_000, 12_000, 40_000];
    }
    // LoadTheme (0x005C27A0) already started this stinger paused. Observe only the switch.
    host.log.clear();
    theme.set_track(COMBAT, false, false);
    settle(&mut theme, &mut host, false);
    assert_eq!((theme.state(), theme.current_track()), (ThemeState::Playing, COMBAT));
    let at = |line: &str| host.log.iter().position(|l| l == line);
    assert!(at("start stingers/from_main").is_some());
    assert!(at("place combat at 12000").is_some(), "{:?}", host.log);
    assert!(at("stop main") > at("place combat at 12000"));
    assert!(host.plays(COMBAT) && !host.plays(MAIN));
}

// 0x005C4C1B..0x005C4E4F: any pair but `main` and `combat`, and `combat` left in a conversation or cutscene, starts
// the new track from its own start.
#[test]
fn only_main_and_combat_cross_on_a_shared_timeline() {
    let cases = [
        (MAIN, COMBAT, false, true, "main to combat"),
        (COMBAT, MAIN, false, true, "combat to main"),
        (COMBAT, MAIN, true, false, "combat left in a scene"),
        (MAIN, COMBAT, true, true, "main left in a scene"),
        (MAIN, DEATH, false, false, "main to death"),
    ];
    for (from, to, in_scene, placed, case) in cases {
        let mut host = FakeMusicHost::town();
        let mut theme = town_theme(&mut host);
        theme.set_track(from, false, false);
        settle(&mut theme, &mut host, in_scene);
        if let Some(old) = host.named(from) {
            old.position = Some(5_000);
        }
        theme.set_track(to, false, false);
        settle(&mut theme, &mut host, in_scene);
        let line = format!("place {to} at ");
        assert_eq!(
            host.log.iter().any(|l| l.starts_with(&line)),
            placed,
            "{case}: {:?}",
            host.log
        );
    }
}

// State 4 (0x005C4DAF): another track asked for before the new one's channels are active abandons the switch; the
// new track and its stinger stop at once and the old one plays on.
#[test]
fn a_track_asked_for_before_the_switch_sounds_abandons_it() {
    let mut host = FakeMusicHost::town();
    let mut theme = town_theme(&mut host);
    theme.set_track(MAIN, false, false);
    settle(&mut theme, &mut host, false);
    theme.set_track(COMBAT, false, false);
    theme.update(0.1, false, &mut host);
    theme.update(0.1, false, &mut host);
    assert_eq!(theme.state(), ThemeState::TrackLoading);
    if let Some(combat) = host.named(COMBAT) {
        combat.state.channels_active = false;
    }
    theme.set_track(MAIN, false, false);
    theme.update(0.1, false, &mut host);
    assert_eq!((theme.state(), theme.current_track()), (ThemeState::Playing, MAIN));
    assert!(host.log.contains(&"stop combat at once".to_owned()));
    assert!(host.plays(MAIN));
}

// States 1 and 8 (0x005C51C7): a scene's track with its hand-back asks for `main` once it no longer sounds.
#[test]
fn a_hand_back_track_asks_for_main_when_it_falls_silent() {
    let mut host = FakeMusicHost::town();
    let mut theme = town_theme(&mut host);
    theme.set_track(MAIN, false, false);
    settle(&mut theme, &mut host, false);
    theme.set_track("bhm_mage_end", true, false);
    settle(&mut theme, &mut host, false);
    assert_eq!(theme.current_track(), "bhm_mage_end");
    assert!(theme.returns_to_main());
    if let Some(scene) = host.named("bhm_mage_end") {
        scene.state.channels_active = false;
    }
    settle(&mut theme, &mut host, false);
    assert_eq!((theme.state(), theme.current_track()), (ThemeState::Playing, MAIN));
    assert!(!theme.returns_to_main());
}

// SetTrack 0x005BFDF0: the track playing asked again with nothing else asked changes nothing; `death` or a forced
// request clears the playing track's hand-back; a track the group lacks changes nothing (0x005C2D00).
#[test]
fn set_track_ignores_the_track_playing_and_death_clears_the_hand_back() {
    let mut host = FakeMusicHost::town();
    let mut theme = town_theme(&mut host);
    theme.set_track("bhm_mage_end", true, false);
    settle(&mut theme, &mut host, false);
    theme.set_track("bhm_mage_end", false, false);
    assert_eq!(theme.pending_track(), "");
    assert!(theme.returns_to_main());
    theme.set_track(DEATH, false, false);
    assert!(!theme.returns_to_main());
    settle(&mut theme, &mut host, false);
    theme.set_track("no_such_track", false, false);
    settle(&mut theme, &mut host, false);
    assert_eq!(theme.current_track(), DEATH);
}

// SetMusicState 0x005C0150: during a theme change the value is kept and set as the theme loads (0x005C27A0).
#[test]
fn the_music_state_set_during_a_theme_change_reaches_the_new_theme() {
    let mut host = FakeMusicHost::town();
    let mut theme = town_theme(&mut host);
    theme.set_theme("music/_menu", THEME_CHANGE_FRAMES, &mut host);
    theme.set_music_state(3.0, &mut host);
    assert_eq!(
        host.named(MAIN).and_then(|e| e.music_state),
        Some(0.0),
        "old theme unchanged"
    );
    for _ in 0..=THEME_CHANGE_FRAMES {
        theme.update(0.1, false, &mut host);
    }
    assert_eq!(host.named(MAIN).and_then(|e| e.music_state), Some(3.0));
}

/// 0x005C4B10: the first point more than 400 ms on ends the walk; it is taken within 15 s of the position.
#[test]
fn a_track_switches_on_the_first_sync_point_past_the_lead_within_the_window() {
    assert_eq!(sync_point(10_000, [2_000, 12_000, 40_000]), Some(12_000));
    assert_eq!(
        sync_point(10_000, [10_400, 12_000]),
        Some(12_000),
        "400 ms on is not past the lead"
    );
    assert_eq!(sync_point(10_000, [10_401]), Some(10_401));
    assert_eq!(
        sync_point(13_000, [2_000, 12_000, 40_000]),
        None,
        "the first point past the lead is beyond the window, and the walk ends there"
    );
    assert_eq!(sync_point(13_000, [27_999]), Some(27_999));
    assert_eq!(
        sync_point(13_000, [28_000]),
        None,
        "15 s from the position, not from the lead"
    );
    assert_eq!(sync_point(13_000, []), None);
}

/// `CMusicThemeContent_FMOD::SetVolume` (0x005BFFC0): interrupting a track mid-fade-in restores the outgoing track
/// (`previousEvent`) and stingers to full theme volume (1.0) instead of stranding them at the partial fade value.
#[test]
fn interrupting_a_fade_in_restores_the_leaving_tracks_volume_to_full() {
    let mut host = FakeMusicHost::town();
    let mut theme = town_theme(&mut host);
    theme.set_track(MAIN, false, false);
    settle(&mut theme, &mut host, false);
    assert_eq!(host.named(MAIN).map(|e| e.volume), Some(0.0001));
    // Switch to combat before main finishes fading in; combat loads over a sync wait so main stays leaving.
    if let Some(combat) = host.named(COMBAT) {
        combat.state.channels_active = false;
    }
    theme.set_track(COMBAT, false, false);
    theme.update(0.1, false, &mut host);
    theme.update(0.1, false, &mut host);
    assert_eq!(host.named(MAIN).map(|e| e.volume), Some(1.0));
}
