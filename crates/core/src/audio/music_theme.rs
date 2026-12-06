//! The music theme: one theme's tracks and the crossing from one track to the next (`CMusicThemeContent_FMOD`, the
//! one implementation of the theme interface, made for the music controller by the renderer's slot 11).
//!
//! What it is for: the game asks for a theme (an event group of a music project, `music/Mage Origin`) and, inside it,
//! for a track by name (`main`, `combat`, `death`, a scene's own); the theme makes the change sound right. A theme
//! change stops every track, waits five frames, loads the group and plays nothing until a track is asked for. A track
//! change is made only from rest (stopped or playing): the new track is made paused, its stinger (if the crossing has
//! one) is loaded, the new track is started paused, positioned on the old one's timeline when both are `main` or
//! `combat` (the old track's place 400 ms on, moved to the new track's next sync point within 15 s), unpaused when the
//! old track reaches that place, faded in over its designed fade-in, and the old track is stopped once the new one
//! moves. A track asked for while a switch has not yet sounded abandons it.
//!
//! The order of a frame ([`Theme::update`], 0x005C4B10): the fade of the new track steps first, then the state runs:
//! 1. stopped or playing: a track that hands back to `main` and has stopped sounding asks for `main`; a track asked for
//!    is switched to ([`Theme::switch_track`], 0x005C2D00);
//! 2. changing theme: once nothing sounds, the theme's group is loaded ([`Theme::load_theme`], 0x005C27A0);
//! 3. the stinger loading: then the new track is started, paused;
//! 4. the new track loading: up to 12 s; a newer track asked for before it sounds abandons the switch; then the start
//!    place on the old track's timeline;
//! 5. waiting for the old track to reach that place (at most 12 s while it moves); then the stinger and the new track
//!    are let go;
//! 6. waiting for the new track to move (at most 12 s); then the old track is stopped;
//! 7. waiting for the stinger to end;
//! 8. playing;
//! 9. a theme change's delay, counted in frames.
//!
//! What the exe hands FMOD is asked of the host through [`MusicHost`]: the theme's events, their state, place, sync
//! points, pause, start, stop and volume. The track's own sound (its layers along `music_state`) is the host's.
//!
//! Left out: `Restart` (slot 4, 0x005C4060), which reloads the theme after a load only when its project file now
//! resolves to another one (`HasProjectFileChanged` 0x005C0D50): the install's files do not change while the game runs.
//! The volume and pitch of the `music` category (`UpdateVolumeAndPitch` 0x005C3E60 reads them from the category table)
//! and the options' music volume are the host's mixer's, which lays them on every music voice; the theme gives the host
//! only its own fade of the playing track ([`MusicHost::set_volume`]).

/// A music event the host made for the theme (an FMOD `Event*` of the theme's group): a track or a stinger.
pub type MusicEvent = u64;

/// What FMOD answers of an event (`Event::getState`): `FMOD_EVENT_STATE_LOADING` (2), `PLAYING` (8) and
/// `CHANNELSACTIVE` (0x10).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EventState {
    pub loading: bool,
    pub playing: bool,
    pub channels_active: bool,
}

/// The player behind the theme: the FMOD calls `CMusicThemeContent_FMOD` makes, as Paragon's host answers them.
pub trait MusicHost {
    /// The theme's project and its event group are loaded (`EventSystem::load` of `<project>.fev` unless it is the one
    /// loaded, then `EventProject::getGroup`, `LoadTheme` 0x005C27A0): false when either is missing.
    fn load_group(&mut self, project: &str, group: &str) -> bool;
    /// The loaded group's `stingers` subgroup (`EventGroup::getGroup`): whether it has one.
    fn stingers(&mut self) -> bool;
    /// An event of the loaded group by its name under the group (`EventGroup::getEvent`, `main`, `stingers/to_main`),
    /// made with no reverb (its wet level -60 dB, property 0x22) and FMOD's own fade-in set to 0; the same name gives
    /// the same event. None where the group has no such event.
    fn event(&mut self, name: &str) -> Option<MusicEvent>;
    /// The event's designed fade-in, ms (property 0x24, read before it is set to 0).
    fn fade_in_ms(&self, event: MusicEvent) -> i32;
    /// `Event::start`: the event plays from its start, paused if it is paused.
    fn start(&mut self, event: MusicEvent);
    /// `Event::setPaused`.
    fn set_paused(&mut self, event: MusicEvent, paused: bool);
    /// `Event::stop`: at once, or over the event's own fade-out.
    fn stop(&mut self, event: MusicEvent, immediate: bool);
    /// `Event::getState`.
    fn state(&self, event: MusicEvent) -> EventState;
    /// The place of the event's first channel, ms (`GetChannelGroupPositionMs` 0x005BF2C0): none without a channel.
    fn position_ms(&self, event: MusicEvent) -> Option<u32>;
    /// `SetChannelGroupPositionMs` (0x005BF470): every channel of the event to this place, ms.
    fn set_position_ms(&mut self, event: MusicEvent, ms: u32);
    /// The sync points of the sound the event's channel plays, ms, in the sound's order (`CollectSyncPoints`
    /// 0x005C47D0).
    fn sync_points_ms(&self, event: MusicEvent) -> Vec<u32>;
    /// The event's `music_state` parameter (`SetMusicStateParameter`).
    fn set_music_state(&mut self, event: MusicEvent, value: f32);
    /// The theme's volume on the event: the playing track's fade (`SetVolume`, slot 6, 0x005BFFC0).
    fn set_volume(&mut self, event: MusicEvent, factor: f32);
    /// The theme's events are let go as the theme changes (state 2 drops every pointer).
    fn release_events(&mut self);
}

/// The explore track (the string at 0x00AFEBD8).
pub const MAIN: &str = "main";
/// The combat track (the string at 0x00AFED3C).
pub const COMBAT: &str = "combat";
/// The death screen's track.
pub const DEATH: &str = "death";

/// How far past the old track's place the new track starts, ms (the `ADD EAX, 0x190` at 0x005C4D2E).
pub const SYNC_LEAD_MS: u32 = 400;
/// How far on from the old track's place a sync point is still taken, ms (the `CMP EAX, 0x3a98` at 0x005C4E0D).
pub const SYNC_WINDOW_MS: u32 = 15_000;
/// The frames a theme change waits before it stops the old theme (`MusicController::SetTheme` passes 5 to slot 1).
pub const THEME_CHANGE_FRAMES: i32 = 5;
/// The seconds a switch waits on a loading track, an old track short of its place or a new track that does not move
/// (the float 12.0 at 0x00AFF8A4).
const SWITCH_WAIT_S: f32 = 12.0;
/// The fade factor the new track starts from as it is let go (0x38D1B717 at 0x005C4FBF): just above 0, so the fade
/// runs.
const FADE_START: f32 = 1e-4;

/// The theme's state (+0x128). A script or a save sees none of it; it decides what is heard and when.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemeState {
    /// 1: nothing asked for, or a theme loaded and no track yet.
    #[default]
    Stopped,
    /// 2: a theme change waits for the old theme to fall silent, then loads the new one.
    ChangingTheme,
    /// 3: a switch waits for its stinger to load.
    StingerLoading,
    /// 4: the new track is started paused and waited for.
    TrackLoading,
    /// 5: the new track waits for the old one to reach the place it starts at.
    AwaitingStart,
    /// 6: the new track is let go and the old one waits for it to move.
    CrossingOver,
    /// 7: the stinger plays out.
    StingerEnding,
    /// 8: a track plays.
    Playing,
    /// 9: a theme change waits this many frames before it stops the old theme.
    ThemeChangeDelay { frames: i32 },
}

/// One theme and its crossing between tracks (`CMusicThemeContent_FMOD`, 0x160 bytes).
#[derive(Clone, Debug, Default)]
pub struct Theme {
    /// The project and the group of the theme asked for last (+0x4C, +0x68), written as it is asked for.
    project: String,
    group: String,
    /// The group is loaded (+0x24) and has `stingers` (+0x28).
    loaded: bool,
    stingers: bool,
    /// The theme loaded (+0xBC) and the one asked for and not yet loaded (+0xF4), each `/`-separated; empty for none.
    theme: String,
    pending_theme: String,
    /// The preloaded events (+0x2C, +0x30, +0x34, +0x3C, +0x40).
    main: Option<MusicEvent>,
    combat: Option<MusicEvent>,
    death: Option<MusicEvent>,
    from_main: Option<MusicEvent>,
    to_main: Option<MusicEvent>,
    /// The stinger of the switch under way (+0x38), the track playing (+0x44) and the one being left (+0x48).
    stinger: Option<MusicEvent>,
    playing: Option<MusicEvent>,
    leaving: Option<MusicEvent>,
    /// The names of the track left (+0x84), the track playing (+0xA0) and the one asked for (+0xD8); empty for none.
    previous_track: String,
    current_track: String,
    pending_track: String,
    /// The playing track hands back to `main` when it falls silent (+0x15C); the track asked for will (+0x15D).
    return_to_main: bool,
    pending_return_to_main: bool,
    /// The `music_state` (+0x124), kept across theme changes.
    music_state: f32,
    state: ThemeState,
    /// The seconds a wait of the switch has run (+0x12C).
    waited: f32,
    /// The place the new track starts at, ms (+0x130), the old track's place last seen while waiting for it (+0x134),
    /// and the new track's place as it was let go (+0x148).
    start_ms: u32,
    leaving_seen_ms: u32,
    new_start_ms: u32,
    /// The new track's fade factor (+0x138) and the fade-in it runs over, ms (+0x13C); `combat`'s and `main`'s designed
    /// fade-ins (+0x140, +0x144).
    fade: f32,
    fade_in_ms: i32,
    combat_fade_in_ms: i32,
    main_fade_in_ms: i32,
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
        let name = name.replace('\\', "/");
        if self.pending_theme == name || (self.theme == name && self.state != ThemeState::Stopped) {
            return true;
        }
        let Some((project, group)) = name.split_once('/') else {
            return false;
        };
        self.project = project.to_owned();
        self.group = group.to_owned();
        self.pending_track.clear();
        self.pending_theme = name;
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

    /// States 1 and 8 (0x005C51C7): a hand-back track that no longer sounds (playing with channels) is stopped and asks
    /// for `main` where nothing else is asked for; then a track asked for, with no hand-back pending, is switched to
    /// and the request forgotten, whether the switch was made or not.
    fn at_rest(&mut self, host: &mut impl MusicHost) {
        if self.return_to_main
            && let Some(playing) = self.playing
            && !is_event_playing(host, Some(playing), true)
        {
            if self.pending_track.is_empty() {
                MAIN.clone_into(&mut self.pending_track);
            }
            self.return_to_main = false;
            host.stop(playing, false);
            self.playing = None;
        }
        if !self.pending_track.is_empty() && !self.return_to_main {
            let name = std::mem::take(&mut self.pending_track);
            self.switch_track(&name, host);
            self.pending_return_to_main = false;
        }
    }

    /// `SwitchTrack` (0x005C2D00): nothing for the track playing already. Else the hand-back is cleared and the new
    /// track found: `death` made on first use, `combat` and `main` the preloaded ones (a stinger for `death`, `combat`,
    /// and `main` leaving `combat`), any other name an event of the group taking the asked hand-back, `combat` and
    /// other names taking their designed fade-in (`death` keeps the last). A track the theme lacks changes nothing. The
    /// playing track becomes the one left; the stinger, where wanted and a track is left, replaces any still held,
    /// which is stopped at once (`PUSH 1` at 0x005C2FAB, `Event::stop(true)`), and is started paused; the new track is
    /// paused, its fade at full, and the switch waits for the stinger.
    fn switch_track(&mut self, name: &str, host: &mut impl MusicHost) -> bool {
        if self.current_track == name {
            return false;
        }
        self.return_to_main = false;
        let (new, stinger_wanted) = match name {
            DEATH => {
                if self.death.is_none() && self.loaded {
                    self.death = host.event(DEATH);
                    if let Some(death) = self.death {
                        host.set_music_state(death, self.music_state);
                    }
                }
                let Some(death) = self.death else { return false };
                (Some(death), true)
            }
            COMBAT => {
                let Some(combat) = self.combat else { return false };
                self.fade_in_ms = self.combat_fade_in_ms;
                (Some(combat), true)
            }
            MAIN => {
                self.fade_in_ms = self.main_fade_in_ms;
                (self.main, self.current_track == COMBAT)
            }
            _ => {
                let Some(track) = self.loaded.then(|| host.event(name)).flatten() else {
                    return false;
                };
                host.set_music_state(track, self.music_state);
                self.return_to_main = self.pending_return_to_main;
                self.fade_in_ms = self.main_fade_in_ms;
                (Some(track), false)
            }
        };
        self.leaving = self.playing;
        self.playing = new;
        self.previous_track = std::mem::replace(&mut self.current_track, name.to_owned());
        let Some(playing) = self.playing else { return false };
        if !self.stingers && is_event_playing(host, self.leaving, false) {
            self.stingers = host.stingers();
        }
        if self.stingers && self.leaving.is_some() && stinger_wanted {
            if let Some(old) = self.stinger.take() {
                host.stop(old, true);
            }
            self.stinger = match name {
                COMBAT => self.from_main,
                MAIN => self.to_main,
                _ => host.event("stingers/to_death"),
            };
            if let Some(stinger) = self.stinger {
                host.set_paused(stinger, true);
                host.start(stinger);
            }
        }
        host.set_paused(playing, true);
        self.fade = 1.0;
        self.state = ThemeState::StingerLoading;
        true
    }

    /// State 2 (0x005C512F): once the stinger, the playing track and the one left have all fallen silent, the old
    /// theme's events are let go, the theme loaded is forgotten and the new one loaded.
    fn change_theme(&mut self, host: &mut impl MusicHost) {
        let silent = [self.stinger, self.playing, self.leaving]
            .into_iter()
            .all(|event| !is_event_playing(host, event, false));
        if !silent {
            return;
        }
        if self.loaded {
            self.loaded = false;
            self.stingers = false;
            (self.main, self.combat, self.death) = (None, None, None);
            (self.stinger, self.from_main, self.to_main) = (None, None, None);
            (self.playing, self.leaving) = (None, None);
            host.release_events();
        }
        self.theme.clear();
        self.state = ThemeState::Stopped;
        self.load_theme(host);
    }

    /// `LoadTheme` (0x005C27A0): the group asked for is loaded; a missing project or group forgets the theme asked for
    /// and leaves the theme silent. Loaded, it is the theme, nothing plays yet: `main` and `combat` are made with their
    /// designed fade-ins kept, the stingers `from_main` and `to_main` started paused so they are loaded, and the
    /// `music_state` kept is set on them all. Last, the hand-back to `main` is cleared (`MOV byte [ESI + 0x15C], BL` at
    /// 0x005C2C4F, beside the switch place's zero at 0x005C2C49): a hand-back track that played when the theme changed
    /// never came to rest, so its flag is still set, and left set it would refuse every unforced track of the new
    /// theme.
    fn load_theme(&mut self, host: &mut impl MusicHost) {
        if !host.load_group(&self.project, &self.group) {
            self.pending_theme.clear();
            return;
        }
        self.loaded = true;
        self.theme = std::mem::take(&mut self.pending_theme);
        self.current_track.clear();
        if self.main.is_none() {
            self.main = host.event(MAIN);
            if let Some(main) = self.main {
                self.main_fade_in_ms = host.fade_in_ms(main);
            }
        }
        if self.combat.is_none() {
            self.combat = host.event(COMBAT);
            if let Some(combat) = self.combat {
                self.combat_fade_in_ms = host.fade_in_ms(combat);
            }
        }
        self.stingers = host.stingers();
        if self.stingers {
            for (slot, name) in [
                (&mut self.from_main, "stingers/from_main"),
                (&mut self.to_main, "stingers/to_main"),
            ] {
                *slot = host.event(name);
                if let Some(stinger) = *slot {
                    host.set_paused(stinger, true);
                    host.start(stinger);
                }
            }
        }
        self.set_music_state(self.music_state, host);
        self.return_to_main = false;
    }

    /// State 3 (0x005C4B43): once the stinger has loaded, the new track is started (still paused).
    fn start_new_track(&mut self, host: &mut impl MusicHost) {
        if self.stinger.is_some_and(|stinger| host.state(stinger).loading) {
            return;
        }
        if let Some(playing) = self.playing {
            host.start(playing);
        }
        self.waited = 0.0;
        self.state = ThemeState::TrackLoading;
    }

    /// State 4 (0x005C4BA0): the new track is waited for while it loads (up to 12 s). Before its channels are active, a
    /// track asked for that is not this one abandons the switch at once: the new track and the stinger are stopped, the
    /// old track plays on; the new track asked for again is forgotten, and the wait goes on up to 12 s, after which the
    /// stinger is stopped. Then the place it starts at ([`Theme::start_place`]), and the old track is waited for.
    fn place_new_track(&mut self, dt: f32, in_scene: bool, host: &mut impl MusicHost) {
        if let Some(playing) = self.playing {
            let state = host.state(playing);
            if state.loading && !self.wait(dt) {
                return;
            }
            if !state.channels_active {
                if !self.pending_track.is_empty() {
                    if self.pending_track != self.current_track {
                        self.abandon_switch(host);
                        return;
                    }
                    self.pending_track.clear();
                }
                if !self.wait(dt) {
                    return;
                }
                if let Some(stinger) = self.stinger {
                    host.stop(stinger, false);
                }
            }
            self.start_place(in_scene, host);
        }
        self.waited = 0.0;
        self.leaving_seen_ms = 0;
        self.new_start_ms = 0;
        self.state = ThemeState::AwaitingStart;
    }

    /// The abandon of state 4 (0x005C4DAF): the new track and the stinger let go and stopped at once, the old track the
    /// playing one again under its own name.
    fn abandon_switch(&mut self, host: &mut impl MusicHost) {
        for event in [self.playing, self.stinger].into_iter().flatten() {
            host.set_paused(event, false);
            host.stop(event, true);
        }
        self.playing = self.leaving;
        self.current_track = self.previous_track.clone();
        self.state = ThemeState::Playing;
    }

    /// The start place (0x005C4C1B..0x005C4E4F): only between `main` and `combat`, either way, and not leaving `combat`
    /// in a conversation or a cutscene. The old track's place, where it sounds, 400 ms on; then the first sync point of
    /// the new track's sound past that, taken where it is within 15 s of the old place; the new track is set there. An
    /// old track at its very start (or silent) gives no place, and the new track starts from its own start.
    fn start_place(&mut self, in_scene: bool, host: &mut impl MusicHost) {
        self.start_ms = 0;
        let main_or_combat = |name: &str| name == MAIN || name == COMBAT;
        if !main_or_combat(&self.current_track)
            || !main_or_combat(&self.previous_track)
            || (in_scene && self.previous_track == COMBAT)
        {
            return;
        }
        let Some(playing) = self.playing else { return };
        let old = self
            .leaving
            .filter(|&leaving| is_event_playing(host, Some(leaving), false))
            .and_then(|leaving| host.position_ms(leaving))
            .unwrap_or(0);
        if old > 0 {
            self.start_ms = old + SYNC_LEAD_MS;
        }
        if self.start_ms == 0 {
            return;
        }
        if let Some(point) = sync_point(old, host.sync_points_ms(playing)) {
            self.start_ms = point;
        }
        host.set_position_ms(playing, self.start_ms);
    }

    /// State 5 (0x005C4E79): the new track waits while it loads (up to 12 s), and while the old track moves on toward
    /// the start place still within 15 s of it (up to 12 s of such moving). Then, with the old track still playing, the
    /// stinger is let go (and stopped in a conversation or a cutscene); with it silent, the stinger is stopped. The new
    /// track is let go from a fade of almost 0, its place as it starts kept.
    fn let_new_track_go(&mut self, dt: f32, in_scene: bool, host: &mut impl MusicHost) {
        if let Some(playing) = self.playing {
            if host.state(playing).loading && !self.wait(dt) {
                return;
            }
            if let Some(leaving) = self.leaving
                && self.start_ms != 0
                && let Some(old) = host.position_ms(leaving)
                && self.leaving_seen_ms < old
            {
                self.leaving_seen_ms = old;
                if old < self.start_ms && self.start_ms - old < SYNC_WINDOW_MS && !self.wait(dt) {
                    return;
                }
            }
            if self.leaving.is_some() {
                if is_event_playing(host, self.leaving, false) {
                    if let Some(stinger) = self.stinger {
                        host.set_paused(stinger, false);
                        if in_scene {
                            host.stop(stinger, false);
                        }
                    }
                } else if let Some(stinger) = self.stinger {
                    host.stop(stinger, false);
                }
            }
            self.fade = FADE_START;
            host.set_volume(playing, self.fade);
            host.set_paused(playing, false);
            self.new_start_ms = host.position_ms(playing).unwrap_or(self.new_start_ms);
        }
        self.waited = 0.0;
        self.state = ThemeState::CrossingOver;
    }

    /// State 6 (0x005C5015): the new track's fade is held at almost 0 until its place moves past where it was let go
    /// (at most 12 s); then the old track is stopped over its fade-out.
    fn leave_old_track(&mut self, dt: f32, host: &mut impl MusicHost) {
        self.fade = FADE_START;
        if let Some(playing) = self.playing {
            host.set_volume(playing, self.fade);
            if host.position_ms(playing).is_some_and(|at| at <= self.new_start_ms) && !self.wait(dt) {
                return;
            }
        }
        if let Some(leaving) = self.leaving {
            host.stop(leaving, false);
        }
        self.state = ThemeState::StingerEnding;
    }

    /// State 7 (0x005C50C2): once the stinger has ended it is let go, and the track plays.
    fn end_stinger(&mut self, host: &mut impl MusicHost) {
        if let Some(stinger) = self.stinger {
            if is_event_playing(host, Some(stinger), false) {
                return;
            }
            host.stop(stinger, false);
            self.stinger = None;
        }
        self.state = ThemeState::Playing;
    }

    /// The fade of the new track (`UpdateVolumeAndPitch` 0x005C3E60, first in every update). The volume is set first,
    /// from the fade as the frame before left it (`SetVolume`, the slot +0x18 call at 0x005C3F13), and only then does
    /// the fade step (0x005C3F26 on): between 0 and 1 it rises by dt over the fade-in (in seconds) to 1; a fade-in of 0
    /// or less ends it at once. So what is heard is one frame behind the fade.
    fn step_fade(&mut self, dt: f32, host: &mut impl MusicHost) {
        if let Some(playing) = self.playing {
            host.set_volume(playing, self.fade);
        }
        if self.fade > 0.0 && self.fade < 1.0 {
            let risen = self.fade_in_ms > 0 && {
                self.fade += dt / (self.fade_in_ms as f32 * 0.001);
                self.fade <= 1.0
            };
            if !risen {
                self.fade = 1.0;
            }
        }
    }

    /// One frame of a switch's wait: false while it is under 12 s, true (and the wait reset) once it reaches it.
    fn wait(&mut self, dt: f32) -> bool {
        self.waited += dt;
        if self.waited < SWITCH_WAIT_S {
            return false;
        }
        self.waited = 0.0;
        true
    }

    /// `StopAllEvents` (0x005BFEC0): the playing track, `main`, `combat`, the stinger, `death` and the two preloaded
    /// stingers stopped over their fades; the track being left is not among them.
    fn stop_all_events(&self, host: &mut impl MusicHost) {
        let events = [
            self.playing,
            self.main,
            self.combat,
            self.stinger,
            self.death,
            self.from_main,
            self.to_main,
        ];
        for event in events.into_iter().flatten() {
            host.stop(event, false);
        }
    }
}

/// `IsMusicEventPlaying` (0x005BFE60): an event plays while FMOD says it is playing or has channels active; with
/// `need_channels`, only while both.
fn is_event_playing(host: &impl MusicHost, event: Option<MusicEvent>, need_channels: bool) -> bool {
    event.is_some_and(|event| {
        let state = host.state(event);
        if need_channels {
            state.playing && state.channels_active
        } else {
            state.playing || state.channels_active
        }
    })
}

/// The new track's start on the old one's timeline (state 4, 0x005C4D90..0x005C4E0D): the first of the new track's sync
/// points past the old track's place plus [`SYNC_LEAD_MS`], taken where it is less than [`SYNC_WINDOW_MS`] on from the
/// old place (both compares unsigned); else none.
pub fn sync_point(old_ms: u32, points_ms: impl IntoIterator<Item = u32>) -> Option<u32> {
    let first = points_ms
        .into_iter()
        .find(|&point| old_ms.wrapping_add(SYNC_LEAD_MS) < point)?;
    (first.wrapping_sub(old_ms) < SYNC_WINDOW_MS).then_some(first)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::tests_support::{FakeMusicHost, settle, town_theme};

    // 0x005C0E20 with a delay of 5, then 0x005C50FD and 0x005C512F: the theme change waits five frames, stops the old
    // theme, loads the group once nothing sounds (0x005C27A0) and plays no track until one is asked for.
    #[test]
    fn a_theme_change_waits_five_frames_then_loads_and_plays_nothing() {
        let mut host = FakeMusicHost::town();
        let mut theme = Theme::default();
        assert!(theme.set_theme("music\\town", THEME_CHANGE_FRAMES, &mut host));
        for left in (1..THEME_CHANGE_FRAMES).rev() {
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
        let fading = host.named(MAIN).map(|e| e.volume).unwrap_or_default();
        assert!(fading > 0.0 && fading < 1.0, "fading in: {fading}");
        theme.update(10.0, false, &mut host);
        let heard = host.named(MAIN).map(|e| e.volume).unwrap_or_default();
        assert!(
            heard > 0.0 && heard < 1.0,
            "the long frame sounds the fade it began with: {heard}"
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
        assert_eq!(theme.music_state(), 3.0);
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
}
