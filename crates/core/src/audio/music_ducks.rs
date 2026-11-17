//! `MusicController::UpdateDucks`: the music's own ducking events, and the instances a script plays and stops.

/// The explore music's ducking event (the string at 0x00AFEDB8).
pub const ON_EXPLORE_MUSIC: &str = "audio_categories/ducking/OnExploreMusic";
/// The combat music's ducking event (the string at 0x00AFEE08).
pub const ON_COMBAT_MUSIC: &str = "audio_categories/ducking/OnCombatMusic";
/// The explore track's name (the string at 0x00AFEBD8).
pub const MAIN_TRACK: &str = "main";
/// The combat track's name (the string at 0x00AFED3C).
pub const COMBAT_TRACK: &str = "combat";

/// `SoundEventInstance::GetProjectName` (0x005B6860): the name an instance of an event goes by, which `ForScript_StopSound`
/// compares. It is the path the event was asked by, kept as it was asked (`CContent_FMOD::LoadEvent` 0x005C3390 copies it
/// into the content's +0x1C at 0x005C33DD; 0x005B68A7 copies that out), with what follows its last slash (the string at
/// 0x00AEBF7C, searched from the end: 0x005B68EC, 0x004C0640) replaced by the event's own name as its project holds it
/// (0x005B6904..0x005B6927). A path with no slash past its first character stays whole (`JLE` at 0x005B68F7). So the
/// folders keep the asker's case and the event's name takes the project's.
pub fn get_project_name(asked: &str, event_name: &str) -> String {
    match asked.rfind('/') {
        Some(slash) if slash > 0 => format!("{}{event_name}", &asked[..=slash]),
        _ => asked.to_owned(),
    }
}

/// Whether `ScriptBackend::ForScript_StopSound` (0x005BA100) stops an instance: its name ([`get_project_name`]) equal to
/// the one asked as `std::operator==` compares (0x005BA1A9, `TEST AL,AL` at 0x005BA1B0): the same characters, case and
/// all, so a name differing in case or in its slashes stops nothing. Every instance the manager holds is walked (+0xAC,
/// 0x005BA13B..0x005BA1F4), whoever started it (`SoundEventInstance::Start` puts each that sounds there, 0x005BAE4D), and
/// each that matches is stopped.
pub fn stop_sound_matches(instance: &str, asked: &str) -> bool {
    instance == asked
}

/// The music controller's ducking: the track it last saw sounding (+0x93 whether a theme played, +0x00 its track's name)
/// and the instances of the ducking events playing, each by its own number: the music's own, and the game modes'
/// ([`Ducking::update_ducking`]), which the manager plays and stops the same way.
#[derive(Default, Debug)]
pub struct MusicDucks {
    pub track: Option<String>,
    pub instances: Vec<(u32, &'static str)>,
    next: u32,
    /// The music's options gain the last [`MusicDucks::apply_volume_options`] applied (the manager's +0x66 and +0x70, the
    /// disabled byte and the slider, kept at 0x005BC7BF..0x005BC7D3); none before the first.
    options_gain: Option<f32>,
}

impl MusicDucks {
    /// `SoundManager::ApplyVolumeOptions` (0x005BC2F0), its music block: where the music's option differs from the one last
    /// applied (the slider by `FUCOMPP`, a NaN differing, or the disabled byte: 0x005BC6E1..0x005BC6F0) the controller takes
    /// the new gain, and where the option's dB is -60 or less (the double at 0x00AFEE58, `TEST AH,0x41` at 0x005BC75C;
    /// a disabled music is -60, the float at 0x00AFEBBC) both music ducking events are stopped (`ForScript_StopSound`
    /// 0x005BA100 of `OnCombatMusic`, then `OnExploreMusic`, 0x005BC77E and 0x005BC7AD). The option comes here as its gain
    /// (`DecibelsToGain` 0x005B6110 of that dB, the controller's +0x84), which is 0 exactly where the dB is -60 or less
    /// ([`decibels_to_gain`]'s floor of 0.001), so a silent gain stands for the test; a change between two silent options
    /// stops what is already stopped, as [`MusicDucks::update_ducks`] plays neither while the gain is 0.
    pub fn apply_volume_options(&mut self, music_gain: f32) {
        if self.options_gain == Some(music_gain) {
            return;
        }
        self.options_gain = Some(music_gain);
        if music_gain == 0.0 {
            self.stop_sound(ON_COMBAT_MUSIC);
            self.stop_sound(ON_EXPLORE_MUSIC);
        }
    }

    /// `MusicController::UpdateDucks` (0x005BCCD0): nothing unless the track sounding, or whether one does, has changed
    /// (0x005BCD2F, 0x005BCD3E). Then with `main` sounding `OnExploreMusic` plays and `OnCombatMusic` stops, with `combat`
    /// the other way round, but only while the music's options gain (+0x84) is above 0 (0x005BCD69, 0x005BCDE9): at or
    /// below it neither changes. With another track, or none sounding, both stop. The track is kept either way (0x005BCF19).
    pub fn update_ducks(&mut self, track: Option<&str>, music_gain: f32) {
        if self.track.as_deref() == track {
            return;
        }
        match track {
            Some(MAIN_TRACK) if music_gain > 0.0 => {
                self.play_sound(ON_EXPLORE_MUSIC);
                self.stop_sound(ON_COMBAT_MUSIC);
            }
            Some(COMBAT_TRACK) if music_gain > 0.0 => {
                self.play_sound(ON_COMBAT_MUSIC);
                self.stop_sound(ON_EXPLORE_MUSIC);
            }
            Some(MAIN_TRACK | COMBAT_TRACK) => {}
            _ => {
                self.stop_sound(ON_COMBAT_MUSIC);
                self.stop_sound(ON_EXPLORE_MUSIC);
            }
        }
        self.track = track.map(str::to_owned);
    }

    /// `ForScript_PlaySound` (0x005BC7F0): a new instance every time, with its own ducks, even while another of the event
    /// plays.
    pub fn play_sound(&mut self, path: &'static str) {
        self.instances.push((self.next, path));
        self.next += 1;
    }

    /// `ForScript_StopSound` (0x005BA100): every instance of the event stops ([`stop_sound_matches`]).
    pub fn stop_sound(&mut self, path: &str) {
        self.instances.retain(|&(_, p)| !stop_sound_matches(p, path));
    }

    /// The paths of the instances playing, in the order they were played.
    pub fn playing(&self) -> Vec<&'static str> {
        self.instances.iter().map(|&(_, p)| p).collect()
    }
}

#[cfg(test)]
mod mixer_tests {
    use super::*;
    use crate::audio::ducking::ON_DEATH;
    use crate::audio::event_properties::decibels_to_gain;
    use crate::audio::mixer::slider_gain;
    use crate::audio::mixer::voice_category_gain;

    // ApplyVolumeOptions 0x005BC347..0x005BC365 (and the same at 0x005BC449, 0x005BC716): an option's gain is its slider's,
    // or -60 dB's (the float at 0x00AFEBBC) where its disabled byte is set, whatever the slider.
    #[test]
    fn apply_volume_options_takes_a_disabled_option_as_silent_whatever_its_slider() {
        use crate::audio::voice::options_gain;
        assert_eq!(options_gain(true, false, 10.0), 0.0);
        assert_eq!(options_gain(true, false, 5.0), decibels_to_gain(-60.0));
        assert_eq!(options_gain(false, false, 5.0), slider_gain(5.0));
        assert_eq!(options_gain(false, false, 0.01), 0.0);
    }

    // ApplyVolumeOptions sets the voice volume on `CRambient_ss`; `rat_ambient` sits under it, so its voices take
    // that volume, while `vfxamb_combat` and `dog_ambient` take their parents' effects volume.
    #[test]
    fn apply_volume_options_reaches_the_categories_beneath_those_it_names() {
        let (effects, music, dialog) = (1.0, 0.0, -1.0);
        let of = |category| voice_category_gain(false, category, music, dialog, effects);
        assert_eq!(of("rat_ambient"), dialog);
        assert_eq!(of("vfxamb_combat"), effects);
        assert_eq!(of("dog_ambient"), effects);
    }

    // 0x005BC754..0x005BC7AD: a music option changed to -60 dB or less (a slider at or below 0.01, or disabled: the float
    // at 0x00AFEBBC) stops every instance of OnCombatMusic and OnExploreMusic.
    #[test]
    fn a_silenced_music_option_stops_both_music_ducking_events() {
        for silent in [
            slider_gain(0.0),
            slider_gain(0.01),
            crate::audio::voice::options_gain(true, false, 10.0),
        ] {
            assert_eq!(silent, 0.0);
            let mut m = MusicDucks::default();
            m.apply_volume_options(1.0);
            m.play_sound(ON_COMBAT_MUSIC);
            m.play_sound(ON_EXPLORE_MUSIC);
            m.play_sound(ON_DEATH);
            m.play_sound(ON_COMBAT_MUSIC);
            m.apply_volume_options(silent);
            assert_eq!(m.playing(), vec![ON_DEATH], "the game modes' events play on");
        }
    }

    // JP at 0x005BC75F: an audible music option (a slider just above its silent foot) stops nothing.
    #[test]
    fn an_audible_music_option_stops_neither_ducking_event() {
        let mut m = MusicDucks::default();
        m.apply_volume_options(1.0);
        m.play_sound(ON_EXPLORE_MUSIC);
        m.play_sound(ON_COMBAT_MUSIC);
        let quiet = slider_gain(0.02);
        assert!(quiet > 0.0);
        m.apply_volume_options(quiet);
        assert_eq!(m.playing(), vec![ON_EXPLORE_MUSIC, ON_COMBAT_MUSIC]);
    }

    // With `MusicController::UpdateDucks` (0x005BCCD0): the stop leaves the controller's track as it was, so the music
    // made audible again plays neither event until the track sounding changes (0x005BCD2F), and then plays it.
    #[test]
    fn a_music_option_made_audible_again_plays_no_ducking_event_until_the_track_changes() {
        let mut m = MusicDucks::default();
        m.apply_volume_options(1.0);
        m.update_ducks(Some(MAIN_TRACK), 1.0);
        assert_eq!(m.playing(), vec![ON_EXPLORE_MUSIC]);
        m.apply_volume_options(0.0);
        m.update_ducks(Some(MAIN_TRACK), 0.0);
        assert!(m.playing().is_empty());
        m.apply_volume_options(1.0);
        m.update_ducks(Some(MAIN_TRACK), 1.0);
        assert!(m.playing().is_empty());
        m.update_ducks(Some(COMBAT_TRACK), 1.0);
        assert_eq!(m.playing(), vec![ON_COMBAT_MUSIC]);
    }

    // 0x005BC6E1..0x005BC6F0 and 0x005BC7BF..0x005BC7D3: only a changed option acts; the same one again does nothing, so an
    // event played after a silencing is not stopped by the same silent option applied again, and is by a later silencing.
    #[test]
    fn the_same_music_option_applied_again_does_nothing() {
        let mut m = MusicDucks::default();
        m.apply_volume_options(0.0);
        m.play_sound(ON_COMBAT_MUSIC);
        m.apply_volume_options(0.0);
        assert_eq!(m.playing(), vec![ON_COMBAT_MUSIC]);
        m.apply_volume_options(1.0);
        m.apply_volume_options(0.0);
        assert!(
            m.playing().is_empty(),
            "silenced again after an audible option, it is a change again"
        );
    }
}

#[cfg(test)]
mod ducking_tests {
    use super::*;
    use crate::audio::ducking::ON_CUTSCENE;
    use crate::audio::ducking::ON_DEATH;
    use crate::audio::tests_support::ducking_after;
    use crate::gui::GameMode;

    /// The music's ducks after these updates, from none sounding.
    fn music_after(updates: &[(Option<&str>, f32)]) -> MusicDucks {
        let mut m = MusicDucks::default();
        for &(track, gain) in updates {
            m.update_ducks(track, gain);
        }
        m
    }

    // 0x005BCD2F..0x005BCD45 → 0x005BCF12: no change of the track, nothing played or stopped, whatever the gain.
    #[test]
    fn an_unchanged_track_plays_and_stops_nothing() {
        let mut m = music_after(&[(Some(MAIN_TRACK), 1.0)]);
        let before = m.instances.clone();
        m.update_ducks(Some(MAIN_TRACK), 1.0);
        m.update_ducks(Some(MAIN_TRACK), 0.0);
        assert_eq!(m.instances, before);
        // Nothing sounding, staying so: nothing.
        let mut m = MusicDucks::default();
        m.update_ducks(None, 1.0);
        assert!(m.playing().is_empty());
    }

    // 0x005BCD4B..0x005BCDC6, 0x005BCE91: to `main` with the gain above 0, explore plays and combat stops.
    #[test]
    fn main_plays_the_explore_duck_and_stops_the_combat_one() {
        let m = music_after(&[(Some(COMBAT_TRACK), 1.0), (Some(MAIN_TRACK), 0.5)]);
        assert_eq!(m.playing(), vec![ON_EXPLORE_MUSIC]);
    }

    // 0x005BCDCB..0x005BCE46, 0x005BCE91: to `combat` with the gain above 0, combat plays and explore stops.
    #[test]
    fn combat_plays_the_combat_duck_and_stops_the_explore_one() {
        let m = music_after(&[(Some(MAIN_TRACK), 1.0), (Some(COMBAT_TRACK), 0.5)]);
        assert_eq!(m.playing(), vec![ON_COMBAT_MUSIC]);
    }

    // 0x005BCD74, 0x005BCDF4 → 0x005BCEAA: at a gain at or below 0 neither changes; what was on stays on.
    #[test]
    fn at_no_music_gain_main_or_combat_changes_neither() {
        let m = music_after(&[(Some(MAIN_TRACK), 1.0), (Some(COMBAT_TRACK), 0.0)]);
        assert_eq!(m.playing(), vec![ON_EXPLORE_MUSIC]);
        let m = music_after(&[(Some(COMBAT_TRACK), 1.0), (Some(MAIN_TRACK), -1.0)]);
        assert_eq!(m.playing(), vec![ON_COMBAT_MUSIC]);
        let m = music_after(&[(Some(MAIN_TRACK), 0.0)]);
        assert!(m.playing().is_empty());
    }

    // 0x005BCF19, 0x005BCF26: the track is kept even when the gain held the events; a later gain starts nothing.
    #[test]
    fn the_track_is_kept_so_a_later_gain_starts_no_duck() {
        let m = music_after(&[(Some(MAIN_TRACK), 0.0), (Some(MAIN_TRACK), 1.0)]);
        assert_eq!(m.track.as_deref(), Some(MAIN_TRACK));
        assert!(m.playing().is_empty());
    }

    // 0x005BCE48..0x005BCEA5: another track sounding stops both.
    #[test]
    fn another_track_stops_both() {
        let m = music_after(&[(Some(MAIN_TRACK), 1.0), (Some("bhm_jowan_mage"), 1.0)]);
        assert!(m.playing().is_empty());
        let m = music_after(&[(Some(COMBAT_TRACK), 1.0), (Some("bhm_jowan_mage"), 0.0)]);
        assert!(m.playing().is_empty());
    }

    // 0x005BCD61, 0x005BCDE1 → 0x005BCEB0: the theme no longer sounding stops both, whatever the gain.
    #[test]
    fn the_theme_stopping_stops_both() {
        let m = music_after(&[(Some(MAIN_TRACK), 1.0), (None, 1.0)]);
        assert!(m.playing().is_empty());
        let m = music_after(&[(Some(COMBAT_TRACK), 1.0), (None, 0.0)]);
        assert!(m.playing().is_empty());
        assert_eq!(m.track, None);
    }

    // std::operator== 0x004C0E10 against 0x00AFEBD8 and 0x00AFED3C: exact, case and all.
    #[test]
    fn the_track_names_are_compared_exactly() {
        let m = music_after(&[(Some(MAIN_TRACK), 1.0), (Some("Main"), 1.0)]);
        assert!(m.playing().is_empty());
        let m = music_after(&[(Some("COMBAT"), 1.0)]);
        assert!(m.playing().is_empty());
    }

    // ForScript_PlaySound 0x005BC7F0 makes a new instance (its ducks fresh, 0x005BA530, 0x005BAC80) at each change.
    #[test]
    fn each_switch_plays_a_new_instance() {
        let mut m = music_after(&[(Some(MAIN_TRACK), 1.0)]);
        let first = m.instances.clone();
        m.update_ducks(Some(COMBAT_TRACK), 1.0);
        m.update_ducks(Some(MAIN_TRACK), 1.0);
        assert_eq!(m.playing(), vec![ON_EXPLORE_MUSIC]);
        assert_ne!(m.instances, first);
    }

    // A replay while the event still plays adds a second instance; ForScript_StopSound 0x005BA100 stops every one.
    #[test]
    fn a_replay_while_playing_adds_an_instance_and_a_stop_ends_all() {
        let mut m = music_after(&[
            (Some(MAIN_TRACK), 1.0),
            (Some(COMBAT_TRACK), 0.0),
            (Some(MAIN_TRACK), 1.0),
        ]);
        assert_eq!(m.playing(), vec![ON_EXPLORE_MUSIC, ON_EXPLORE_MUSIC]);
        assert_ne!(m.instances[0].0, m.instances[1].0);
        m.update_ducks(None, 1.0);
        assert!(m.playing().is_empty());
    }

    // ForScript_StopSound 0x005BA160..0x005BA1F4: the walk covers every instance held, each that matches stopped
    // (0x005BA1D9), so every instance of the event ends, not the first alone, and the others play on (the JZ at 0x005BA1B0).
    #[test]
    fn stop_sound_ends_every_instance_of_the_event_and_leaves_the_others() {
        let mut m = MusicDucks::default();
        m.play_sound(ON_EXPLORE_MUSIC);
        m.play_sound(ON_COMBAT_MUSIC);
        m.play_sound(ON_EXPLORE_MUSIC);
        m.stop_sound(ON_EXPLORE_MUSIC);
        assert_eq!(m.playing(), vec![ON_COMBAT_MUSIC]);
    }

    // 0x005BA158: no instance held, or none of the name, and the walk does nothing.
    #[test]
    fn stop_sound_with_nothing_of_the_name_changes_nothing() {
        let mut m = MusicDucks::default();
        m.stop_sound(ON_DEATH);
        assert!(m.playing().is_empty());
        m.play_sound(ON_CUTSCENE);
        m.stop_sound(ON_DEATH);
        assert_eq!(m.playing(), vec![ON_CUTSCENE]);
    }

    // GetProjectName 0x005B6860, which 0x005BA19B compares: the path as it was asked (the content's +0x1C, 0x005C33DD) up to
    // its last slash, then the event's own name as its project holds it (0x005B6904..0x005B6927).
    #[test]
    fn an_instances_name_keeps_the_asked_folders_and_takes_the_projects_event_name() {
        assert_eq!(get_project_name("GLO_GUI/Gui/click", "Click"), "GLO_GUI/Gui/Click");
        assert_eq!(get_project_name("glo_gui/gui/click", "click"), "glo_gui/gui/click");
        // So the string an event was played by stops it whatever the case of its folders, and a last segment in another
        // case than the project's does not.
        assert!(stop_sound_matches(
            &get_project_name("GLO_GUI/gui/click", "click"),
            "GLO_GUI/gui/click"
        ));
        assert!(!stop_sound_matches(
            &get_project_name("GLO_GUI/gui/click", "click"),
            "glo_gui/gui/click"
        ));
        assert!(!stop_sound_matches(
            &get_project_name("glo_gui/gui/CLICK", "click"),
            "glo_gui/gui/CLICK"
        ));
    }

    // 0x005B68F7 (`JLE`): only a slash past the first character splits the path; with none the asked path is the name whole.
    #[test]
    fn an_instances_name_with_no_slash_past_its_start_is_the_asked_path_whole() {
        assert_eq!(get_project_name("click", "Click"), "click");
        assert_eq!(get_project_name("/click", "Click"), "/click");
        assert_eq!(get_project_name("a\\b\\click", "Click"), "a\\b\\click");
        assert_eq!(get_project_name("a/", "Click"), "a/Click");
    }

    // 0x005BD265: the mode unchanged plays and stops nothing; the instance playing stays the same one.
    #[test]
    fn an_unchanged_mode_plays_and_stops_nothing() {
        let mut d = ducking_after(&[GameMode::Dead]);
        let before = d.music.instances.clone();
        assert_eq!(d.music.playing(), vec![ON_DEATH]);
        d.update_ducking(GameMode::Dead, None, 1.0);
        d.update_ducking(GameMode::Dead, None, 1.0);
        assert_eq!(d.music.instances, before);
        let mut d = ducking_after(&[GameMode::Combat, GameMode::Combat]);
        assert!(d.music.playing().is_empty());
        d.update_ducking(GameMode::Combat, None, 1.0);
        assert!(d.music.playing().is_empty());
    }

    // 0x005BD481: MusicController::UpdateDucks runs every frame, the mode changed or not, after the mode's events.
    #[test]
    fn the_music_ducks_update_every_frame_after_the_modes() {
        let mut d = ducking_after(&[GameMode::Explore]);
        d.update_ducking(GameMode::Explore, Some(MAIN_TRACK), 1.0);
        assert_eq!(d.music.playing(), vec![ON_EXPLORE_MUSIC]);
        d.update_ducking(GameMode::Dead, Some(COMBAT_TRACK), 1.0);
        assert_eq!(d.music.playing(), vec![ON_DEATH, ON_COMBAT_MUSIC]);
        // A stop of a mode's event leaves the music's alone.
        d.update_ducking(GameMode::Explore, Some(COMBAT_TRACK), 1.0);
        assert_eq!(d.music.playing(), vec![ON_COMBAT_MUSIC]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::ducking::ON_DEATH;
    use crate::audio::playback_limits::update_playback_limits;
    use crate::audio::sound_object::SoundObjectState;
    use crate::audio::tests_support::at;
    use crate::audio::tests_support::startable;
    use crate::gui::GameMode;
    use crate::math::Vec3;

    /// `ForScript_PlaySound` 0x005BC7F0 makes a new instance at each call (0x005BC83A): two plays of the same path are two
    /// instances, each its own, both sounding.
    #[test]
    fn for_script_play_sound_makes_a_new_instance_every_call() {
        let mut m = MusicDucks::default();
        m.play_sound(ON_DEATH);
        m.play_sound(ON_DEATH);
        assert_eq!(m.playing(), vec![ON_DEATH, ON_DEATH]);
        assert_ne!(m.instances[0].0, m.instances[1].0);
    }

    // 0x007C2163: an object already playing is not started again.
    #[test]
    fn the_sound_object_tick_does_not_restart_a_playing_object() {
        let s = SoundObjectState {
            playing: true,
            ..startable()
        };
        assert!(!s.ai_update_plays(GameMode::Explore));
    }

    // Play 0x007C20F0 and Stop 0x007C1FF0 keep the playing flag (+0x4A1) apart from Active (+0x4A0): a script's play
    // does not make the object active, and an active object a script stopped is started again by the tick.
    #[test]
    fn a_scripts_play_and_stop_move_the_playing_flag_and_never_active() {
        let mut s = SoundObjectState::default();
        assert!(!s.play_sound_object(), "no instance: nothing");
        assert!(!s.playing);
        s.set_in_world(true);
        s.has_instance = true;
        assert!(s.play_sound_object());
        assert!((s.playing, s.active) == (true, false), "played but not saved as on");
        assert!(s.stop_sound_object());
        assert!(!s.playing);
        s.set_active(true);
        assert!(s.playing && s.active);
        s.stop_sound_object();
        assert!(
            s.ai_update_plays(GameMode::Explore),
            "an active sound stopped by a script is restarted"
        );
        s.set_active(false);
        assert!(!s.playing && !s.active);
    }

    // A playing instance within the limit is left as it is, however far it is.
    #[test]
    fn a_playing_instance_within_the_limit_is_left_alone() {
        let mut group = [
            at(Vec3::new(1.0, 0.0, 0.0), 2, true),
            at(Vec3::new(500.0, 0.0, 0.0), 2, true),
        ];
        assert!(update_playback_limits(&mut group, Vec3::ZERO).is_empty());
    }
}
