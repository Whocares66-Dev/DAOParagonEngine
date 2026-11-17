//! `MusicController`: `PlayTrack`, `SetTrack` and `SetTheme`.

// --- The music controller's track and theme (MusicController::PlayTrack 0x005B70C0, SetTrack 0x005BFDF0, SetTheme
// 0x005BB510) -----------------------------------------------------------------------------------------------------------

/// What `MusicController::PlayTrack` (0x005B70C0) does with a track asked for by name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayTrack {
    /// There is no theme (+0x58 null, 0x005B70C8): nothing is stored or played.
    Refused,
    /// A delay of 0 or less (0x005B70D9): `SetTrack` at once.
    Now,
    /// A delay above 0: the name, the delay and the hand-back byte are stored (+0x5C, +0x7C, +0x78) for the controller's update.
    After,
}

pub fn play_track(theme: bool, delay: f32) -> PlayTrack {
    if !theme {
        PlayTrack::Refused
    } else if delay <= 0.0 {
        PlayTrack::Now
    } else {
        PlayTrack::After
    }
}

/// The guard of `SetTrack` (0x005BFDF0): nothing is asked for yet (+0xD8 empty), the track playing is the one named (+0xA0,
/// compared as written) and its state is 8, playing (+0x128).
pub fn set_track_is_repeat(asked_for: bool, current: Option<&str>, playing: bool, name: &str) -> bool {
    !asked_for && current == Some(name) && playing
}

/// `SetTrack` clears the hand-back flag (+0x15C) when it is forced or the track is `death` (0x005BFE3F).
pub fn set_track_clears_hand_back(force: bool, name: &str) -> bool {
    force || name == "death"
}

/// What `MusicController::SetTheme` (0x005BB510) does with a theme's name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SetTheme {
    /// The name is empty (+0x14 is 0, 0x005BB552): `StopTheme(0)` (0x005BB60D) and false. Nothing kept changes: not the
    /// name (+0x1C), not the mode the track was last applied for (+0x54).
    Stop,
    /// The name is the one kept (+0x1C, `std::operator==` 0x004C0DE0 at 0x005BB5A5: as written, the slashes and the case
    /// too): nothing, and true.
    Same,
    /// The theme's content refuses the name (`CMusicThemeContent_FMOD::SetTheme` 0x005C0E20: no `/` in it once each `\`
    /// is one, 0x005C0F0A): the name kept stays, and the mode's track is applied again (+0x54 = -1, 0x005BB5EE).
    Refused,
    /// The content takes it: the name is kept (+0x1C, 0x005BB5D2) and the mode's track is applied again (+0x54 = -1).
    /// The project is what stands before the first `/` (0x005C0F2E) and the group what follows it (0x005C0F5D); the
    /// content changes nothing of its own where both are those it has.
    Taken { project: String, group: String },
}

/// `MusicController::SetTheme` (0x005BB510) on the name kept (+0x1C; none before the first theme, when the wrapper at
/// +0x58 is made and the compare skipped, 0x005BB560) and the name asked for.
///
/// The guard's two bytes are `MusicController::Initialize`'s (0x005B6CB0): +0x90 is set by it, and it runs as the
/// controller is made (0x005BD78F), so no caller meets it clear. +0x91 is the client option at +0x3D0 (0x004042EF), which
/// refuses every theme; no option here is known to be it, so it is not a parameter.
///
/// The volume laid again on a theme taken (`SetVolume` 0x005B7130 with +0x80, 0x005BB5C9) is the mixer's, which keeps
/// the music's gain itself. `oneShot` (+0x92, with the theme to come back to at +0x38) is false at every call (0x005BB9C8,
/// 0x005BBA5D, 0x005BBB00's, 0x0064CC88, 0x0067C1F8), so `Update`'s return to the kept theme (0x005BB9B3) never runs and
/// neither is kept here.
pub fn set_theme(kept: Option<&str>, name: &str) -> SetTheme {
    if name.is_empty() {
        return SetTheme::Stop;
    }
    if kept == Some(name) {
        return SetTheme::Same;
    }
    match name.replace('\\', "/").split_once('/') {
        None => SetTheme::Refused,
        Some((project, group)) => SetTheme::Taken {
            project: project.to_owned(),
            group: group.to_owned(),
        },
    }
}

#[cfg(test)]
mod music_tests {
    use super::*;

    // MusicController::PlayTrack 0x005B70C8 → 0x005B7109: with no theme a track is refused, whatever its delay.
    #[test]
    fn without_a_theme_a_track_is_refused_whatever_its_delay() {
        for delay in [-1.0, 0.0, 0.5, 5.0, f32::NAN] {
            assert_eq!(play_track(false, delay), PlayTrack::Refused);
        }
    }

    // MusicController::PlayTrack 0x005B70D9 falls through to SetTrack (0x005B70E3): a delay of 0 or less plays at once.
    #[test]
    fn a_track_with_no_delay_plays_at_once() {
        assert_eq!(play_track(true, 0.0), PlayTrack::Now);
        assert_eq!(play_track(true, -0.0), PlayTrack::Now);
        assert_eq!(play_track(true, -1.0), PlayTrack::Now);
    }

    // MusicController::PlayTrack 0x005B70D9 → 0x005B70EE: a delay above 0, however small, is stored for later.
    #[test]
    fn a_track_with_a_delay_waits_for_it() {
        assert_eq!(play_track(true, f32::MIN_POSITIVE), PlayTrack::After);
        assert_eq!(play_track(true, 0.5), PlayTrack::After);
        assert_eq!(play_track(true, 5.0), PlayTrack::After);
    }

    // MusicController::PlayTrack 0x005B70D1..0x005B70D9: FCOMP of 0 with a NaN is unordered, C0 set, so it is stored.
    #[test]
    fn a_track_with_a_nan_delay_is_stored_not_played() {
        assert_eq!(play_track(true, f32::NAN), PlayTrack::After);
    }

    // SetTrack 0x005BFDF0: 0x005BFE0D nothing asked for (the pending name is empty), 0x005BFE1D the same track (compared as
    // written), 0x005BFE26 state 8: it returns only with all three.
    #[test]
    fn a_repeat_of_the_playing_track_is_ignored_only_with_nothing_else_asked_for() {
        assert!(set_track_is_repeat(false, Some("main"), true, "main"));
        // Another track is asked for: the repeat replaces it.
        assert!(!set_track_is_repeat(true, Some("main"), true, "main"));
        // The state is not 8.
        assert!(!set_track_is_repeat(false, Some("main"), false, "main"));
        // A different track, none playing, a name differing in case.
        assert!(!set_track_is_repeat(false, Some("main"), true, "combat"));
        assert!(!set_track_is_repeat(false, None, true, "main"));
        assert!(!set_track_is_repeat(false, Some("main"), true, "Main"));
    }

    // SetTrack 0x005BFE2D and 0x005BFE3D then 0x005BFE3F: the hand-back flag is cleared when forced or for `death`.
    #[test]
    fn the_hand_back_flag_is_cleared_by_force_and_by_death() {
        assert!(set_track_clears_hand_back(true, "main"));
        assert!(set_track_clears_hand_back(false, "death"));
        assert!(!set_track_clears_hand_back(false, "main"));
        assert!(!set_track_clears_hand_back(false, "Death"));
    }

    fn taken(project: &str, group: &str) -> SetTheme {
        SetTheme::Taken {
            project: project.to_owned(),
            group: group.to_owned(),
        }
    }

    // MusicController::SetTheme 0x005BB552: a name of no length goes to StopTheme(0) at 0x005BB60D, whatever is kept,
    // before the compare with the kept name.
    #[test]
    fn an_empty_theme_name_is_the_stop() {
        assert_eq!(set_theme(None, ""), SetTheme::Stop);
        assert_eq!(set_theme(Some("music/town"), ""), SetTheme::Stop);
        assert_eq!(set_theme(Some(""), ""), SetTheme::Stop);
    }

    // 0x005BB5A5: the name equal to the one kept (+0x1C) jumps to the end at 0x005BB5AC, the content never asked.
    #[test]
    fn the_theme_name_kept_asked_again_changes_nothing() {
        assert_eq!(set_theme(Some("music/town"), "music/town"), SetTheme::Same);
        assert_eq!(set_theme(Some("music\\town"), "music\\town"), SetTheme::Same);
        // The compare comes before the content's refusal: a kept name with no slash is still the same.
        assert_eq!(set_theme(Some("town"), "town"), SetTheme::Same);
    }

    // 0x005BB5A5 is std::operator== on the names as written: another slash or another case is another name, which goes
    // on to the content (0x005BB5B4).
    #[test]
    fn a_theme_name_of_another_slash_or_case_is_not_the_one_kept() {
        assert_eq!(set_theme(Some("music\\town"), "music/town"), taken("music", "town"));
        assert_eq!(set_theme(Some("music/town"), "music\\town"), taken("music", "town"));
        assert_eq!(set_theme(Some("music/town"), "Music/Town"), taken("Music", "Town"));
    }

    // CMusicThemeContent_FMOD::SetTheme 0x005C0F0A: no '/' in the name, each '\' read as one, and the content returns
    // false (0x005C0F1D); the controller then skips the kept name's write (JZ at 0x005BB5BB).
    #[test]
    fn a_theme_name_with_no_slash_is_refused() {
        assert_eq!(set_theme(None, "town"), SetTheme::Refused);
        assert_eq!(set_theme(Some("music/town"), "town"), SetTheme::Refused);
        assert_eq!(set_theme(Some("music/town"), "music town"), SetTheme::Refused);
    }

    // 0x005C0F2E and 0x005C0F5D: the project is what stands before the first '/', the group all that follows it, each
    // '\' a '/' first (ReplaceAll at 0x005C0E9C).
    #[test]
    fn a_theme_taken_is_split_at_its_first_slash_into_project_and_group() {
        assert_eq!(set_theme(Some("music/town"), "music/camp"), taken("music", "camp"));
        assert_eq!(set_theme(Some("music/town"), "music\\camp"), taken("music", "camp"));
        assert_eq!(set_theme(None, "a\\b/c\\d"), taken("a", "b/c/d"));
        // The find's result 0 is not below 0 (JGE at 0x005C0F0A): an empty project is taken.
        assert_eq!(set_theme(None, "/camp"), taken("", "camp"));
        assert_eq!(set_theme(None, "music/"), taken("music", ""));
    }

    // 0x005BB560: with no wrapper yet the compare is skipped, so the first name asked for is never "the same".
    #[test]
    fn the_first_theme_asked_for_goes_to_the_content() {
        assert_eq!(set_theme(None, "music/town"), taken("music", "town"));
        assert_eq!(set_theme(None, "town"), SetTheme::Refused);
    }

    // The stop's path (0x005BB60B) and the refusal's (JZ at 0x005BB5BB) never write +0x1C: the caller's kept name is as
    // it was, so the same theme asked for after either is still the one kept (0x005BB5A5).
    #[test]
    fn the_theme_kept_stands_through_a_stop_and_a_refusal() {
        let kept = Some("music/town");
        assert_eq!(set_theme(kept, ""), SetTheme::Stop);
        assert_eq!(set_theme(kept, "music/town"), SetTheme::Same);
        assert_eq!(set_theme(kept, "camp"), SetTheme::Refused);
        assert_eq!(set_theme(kept, "music/town"), SetTheme::Same);
    }
}
