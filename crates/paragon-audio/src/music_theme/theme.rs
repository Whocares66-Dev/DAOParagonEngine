//! [`Theme`] state container and public command / frame-update entry points.

use super::host::is_event_playing;
use super::{DEATH, MusicEvent, MusicHost, ThemeState};

/// One theme and its crossing between tracks (`CMusicThemeContent_FMOD`, 0x160 bytes).
#[derive(Clone, Debug, Default)]
pub struct Theme {
    /// The project and the group of the theme asked for last (+0x4C, +0x68), written as it is asked for.
    pub(super) project: String,
    pub(super) group: String,
    /// The group is loaded (+0x24) and has `stingers` (+0x28).
    pub(super) loaded: bool,
    pub(super) stingers: bool,
    /// The theme loaded (+0xBC) and the one asked for and not yet loaded (+0xF4), each `/`-separated; empty for none.
    pub(super) theme: String,
    pub(super) pending_theme: String,
    /// The preloaded events (+0x2C, +0x30, +0x34, +0x3C, +0x40).
    pub(super) main: Option<MusicEvent>,
    pub(super) combat: Option<MusicEvent>,
    pub(super) death: Option<MusicEvent>,
    pub(super) from_main: Option<MusicEvent>,
    pub(super) to_main: Option<MusicEvent>,
    /// The stinger of the switch under way (+0x38), the track playing (+0x44) and the one being left (+0x48).
    pub(super) stinger: Option<MusicEvent>,
    pub(super) playing: Option<MusicEvent>,
    pub(super) leaving: Option<MusicEvent>,
    /// The names of the track left (+0x84), the track playing (+0xA0) and the one asked for (+0xD8); empty for none.
    pub(super) previous_track: String,
    pub(super) current_track: String,
    pub(super) pending_track: String,
    /// The playing track hands back to `main` when it falls silent (+0x15C); the track asked for will (+0x15D).
    pub(super) return_to_main: bool,
    pub(super) pending_return_to_main: bool,
    /// The `music_state` (+0x124), kept across theme changes.
    pub(super) music_state: f32,
    pub(super) state: ThemeState,
    /// The seconds a wait of the switch has run (+0x12C).
    pub(super) waited: f32,
    /// The place the new track starts at, ms (+0x130), the old track's place last seen while waiting for it (+0x134),
    /// and the new track's place as it was let go (+0x148).
    pub(super) start_ms: u32,
    pub(super) leaving_seen_ms: u32,
    pub(super) new_start_ms: u32,
    /// The new track's fade factor (+0x138) and the fade-in it runs over, ms (+0x13C); `combat`'s and `main`'s designed
    /// fade-ins (+0x140, +0x144).
    pub(super) fade: f32,
    pub(super) fade_in_ms: i32,
    pub(super) combat_fade_in_ms: i32,
    pub(super) main_fade_in_ms: i32,
}

fn eq_normalized(stored: &str, input: &str) -> bool {
    stored.len() == input.len()
        && stored
            .bytes()
            .zip(input.bytes())
            .all(|(a, b)| a == if b == b'\\' { b'/' } else { b })
}

impl Theme {
    /// The state the theme is in.
    pub fn state(&self) -> ThemeState {
        self.state
    }

    /// The track playing, by name (`GetCurrentTrackName`, slot 13, 0x005C3A60): the last switched to, empty for none.
    pub fn current_track(&self) -> &str {
        &self.current_track
    }

    /// The track asked for and not yet switched to; empty for none.
    pub fn pending_track(&self) -> &str {
        &self.pending_track
    }

    /// The `music_state` the theme's tracks take.
    pub fn music_state(&self) -> f32 {
        self.music_state
    }

    /// The playing track hands back to `main` when it falls silent (`GetReturnToMainOnEnd`, slot 8, 0x005C3A50).
    pub fn returns_to_main(&self) -> bool {
        self.return_to_main
    }

    /// Whether a track sounds (`IsPlaying`, slot 10, 0x005C01B0): never while stopped; else the playing track or the
    /// one being left, playing (with its channels active when `need_channels`).
    pub fn is_playing(&self, host: &impl MusicHost, need_channels: bool) -> bool {
        self.state != ThemeState::Stopped
            && (is_event_playing(host, self.playing, need_channels)
                || is_event_playing(host, self.leaving, need_channels))
    }

    /// `SetTheme` (slot 1, 0x005C0E20): the name, each `\` a `/`, split at its first `/` into project and group (none
    /// refuses it, and nothing changes). The theme asked for already, or the one loaded unless stopped, changes
    /// nothing. Else the track asked for is forgotten, the name is the theme asked for, and the change waits
    /// `delay_frames` frames, or stops every event at once with none.
    pub fn set_theme(&mut self, name: &str, delay_frames: i32, host: &mut impl MusicHost) -> bool {
        if eq_normalized(&self.pending_theme, name)
            || (eq_normalized(&self.theme, name) && self.state != ThemeState::Stopped)
        {
            return true;
        }
        let Some(slash) = name.find(['/', '\\']) else {
            return false;
        };
        self.pending_theme.clear();
        self.pending_theme.reserve(name.len());
        for ch in name.chars() {
            self.pending_theme.push(if ch == '\\' { '/' } else { ch });
        }
        self.pending_theme[..slash].clone_into(&mut self.project);
        self.pending_theme[slash + 1..].clone_into(&mut self.group);
        self.pending_track.clear();
        if delay_frames < 1 {
            self.stop_all_events(host);
            self.state = ThemeState::ChangingTheme;
        } else {
            self.state = ThemeState::ThemeChangeDelay { frames: delay_frames };
        }
        true
    }

    /// `SetTrack` (slot 2, 0x005BFDF0): a track asked for. The track playing asked again, with nothing else asked for,
    /// changes nothing. A forced request, or `death`, clears the playing track's hand-back to `main`; the track and its
    /// own hand-back replace any asked for before. The switch is made by [`Theme::update`] from rest.
    pub fn set_track(&mut self, name: &str, return_to_main: bool, force: bool) {
        if self.pending_track.is_empty() && self.current_track == name && self.state == ThemeState::Playing {
            return;
        }
        if force || name == DEATH {
            self.return_to_main = false;
        }
        name.clone_into(&mut self.pending_track);
        self.pending_return_to_main = return_to_main;
    }

    /// `SetMusicState` (slot 7, 0x005C0150): kept, and set on `main`, `combat` and `death` unless a theme change is
    /// under way (a track made later takes the value kept as it is made).
    pub fn set_music_state(&mut self, value: f32, host: &mut impl MusicHost) {
        self.music_state = value;
        if !matches!(
            self.state,
            ThemeState::ThemeChangeDelay { .. } | ThemeState::ChangingTheme
        ) {
            for event in [self.main, self.combat, self.death].into_iter().flatten() {
                host.set_music_state(event, value);
            }
        }
    }

    /// `Stop` (slot 9, 0x005C1010): every event stopped over its fade, the track asked for forgotten, the theme at rest
    /// with its group still loaded.
    pub fn stop(&mut self, host: &mut impl MusicHost) {
        self.stop_all_events(host);
        self.state = ThemeState::Stopped;
        self.pending_track.clear();
    }

    /// `Update` (slot 3, 0x005C4B10), once a frame from the music controller: the fade steps, then the state runs
    /// (the module's head gives the order). `in_scene` is a conversation or a cutscene (modes 4 and 5).
    pub fn update(&mut self, dt: f32, in_scene: bool, host: &mut impl MusicHost) {
        self.step_fade(dt, host);
        match self.state {
            ThemeState::Stopped | ThemeState::Playing => self.at_rest(host),
            ThemeState::ChangingTheme => self.change_theme(host),
            ThemeState::StingerLoading => self.start_new_track(host),
            ThemeState::TrackLoading => self.place_new_track(dt, in_scene, host),
            ThemeState::AwaitingStart => self.let_new_track_go(dt, in_scene, host),
            ThemeState::CrossingOver => self.leave_old_track(dt, host),
            ThemeState::StingerEnding => self.end_stinger(host),
            ThemeState::ThemeChangeDelay { frames } => {
                if frames - 1 < 1 {
                    self.stop_all_events(host);
                    self.state = ThemeState::ChangingTheme;
                } else {
                    self.state = ThemeState::ThemeChangeDelay { frames: frames - 1 };
                }
            }
        }
    }
}
