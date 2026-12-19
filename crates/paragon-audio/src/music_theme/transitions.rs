//! Theme loading, track switching, sync-point placement, cross-fade, and state-machine transitions.

use super::host::{FADE_START, SWITCH_WAIT_S, is_event_playing};
use super::{COMBAT, DEATH, MAIN, MusicHost, SYNC_LEAD_MS, SYNC_WINDOW_MS, Theme, ThemeState, sync_point};

impl Theme {
    /// States 1 and 8 (0x005C51C7): a hand-back track that no longer sounds (playing with channels) is stopped and asks
    /// for `main` where nothing else is asked for; then a track asked for, with no hand-back pending, is switched to
    /// and the request forgotten, whether the switch was made or not.
    pub(super) fn at_rest(&mut self, host: &mut impl MusicHost) {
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
            self.switch_track(name, host);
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
    fn switch_track(&mut self, name: String, host: &mut impl MusicHost) -> bool {
        if self.current_track == name {
            return false;
        }
        self.return_to_main = false;
        let (new, stinger_wanted) = match name.as_str() {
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
                let Some(track) = self.loaded.then(|| host.event(&name)).flatten() else {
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
        self.previous_track = std::mem::replace(&mut self.current_track, name);
        let Some(playing) = self.playing else { return false };
        if !self.stingers && is_event_playing(host, self.leaving, false) {
            self.stingers = host.stingers();
        }
        if self.stingers && self.leaving.is_some() && stinger_wanted {
            if let Some(old) = self.stinger.take() {
                host.stop(old, true);
            }
            self.stinger = match self.current_track.as_str() {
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
    pub(super) fn change_theme(&mut self, host: &mut impl MusicHost) {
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
    pub(super) fn start_new_track(&mut self, host: &mut impl MusicHost) {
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
    pub(super) fn place_new_track(&mut self, dt: f32, in_scene: bool, host: &mut impl MusicHost) {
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
        self.current_track.clone_from(&self.previous_track);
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
    pub(super) fn let_new_track_go(&mut self, dt: f32, in_scene: bool, host: &mut impl MusicHost) {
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
            self.apply_volume(host);
            host.set_paused(playing, false);
            self.new_start_ms = host.position_ms(playing).unwrap_or(self.new_start_ms);
        }
        self.waited = 0.0;
        self.state = ThemeState::CrossingOver;
    }

    /// State 6 (0x005C5015): the new track's fade is held at almost 0 until its place moves past where it was let go
    /// (at most 12 s); then the old track is stopped over its fade-out.
    pub(super) fn leave_old_track(&mut self, dt: f32, host: &mut impl MusicHost) {
        self.fade = FADE_START;
        self.apply_volume(host);
        if let Some(playing) = self.playing
            && host.position_ms(playing).is_some_and(|at| at <= self.new_start_ms)
            && !self.wait(dt)
        {
            return;
        }
        if let Some(leaving) = self.leaving {
            host.stop(leaving, false);
        }
        self.state = ThemeState::StingerEnding;
    }

    /// State 7 (0x005C50C2): once the stinger has ended it is let go, and the track plays.
    pub(super) fn end_stinger(&mut self, host: &mut impl MusicHost) {
        if let Some(stinger) = self.stinger {
            if is_event_playing(host, Some(stinger), false) {
                return;
            }
            host.stop(stinger, false);
            self.stinger = None;
        }
        self.state = ThemeState::Playing;
    }

    /// `CMusicThemeContent_FMOD::SetVolume` (0x005BFFC0): apply the fade-in factor to `currentEvent` and full
    /// theme volume (1.0) to `previousEvent`, `deathEvent`, `stingerEvent`, `fromMainStinger`, and `toMainStinger`
    /// in exe order. When `currentEvent == deathEvent`, the second write wins so the death track plays at 1.0
    /// instead of fading in over 2-4 s.
    fn apply_volume(&self, host: &mut impl MusicHost) {
        if let Some(playing) = self.playing {
            host.set_volume(playing, self.fade);
        }
        for event in [self.leaving, self.death, self.stinger, self.from_main, self.to_main]
            .into_iter()
            .flatten()
        {
            host.set_volume(event, 1.0);
        }
    }

    /// The fade of the new track (`UpdateVolumeAndPitch` 0x005C3E60, first in every update). The volume is set first,
    /// from the fade as the frame before left it (`SetVolume`, the slot +0x18 call at 0x005C3F13), and only then does
    /// the fade step (0x005C3F26 on): between 0 and 1 it rises by dt over the fade-in (in seconds) to 1; a fade-in of 0
    /// or less ends it at once. So what is heard is one frame behind the fade.
    pub(super) fn step_fade(&mut self, dt: f32, host: &mut impl MusicHost) {
        self.apply_volume(host);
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
    pub(super) fn stop_all_events(&self, host: &mut impl MusicHost) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_support::{FakeMusicHost, settle, town_theme};

    /// `CMusicThemeContent_FMOD::SetVolume` (0x005BFFC0) writes `currentEvent` at `fadedVolume` first, then
    /// `previousEvent`, `deathEvent`, `stingerEvent`, `fromMainStinger`, and `toMainStinger` at `1.0`. When
    /// `currentEvent == deathEvent`, the second write wins in states 5, 6, and 7, while `main` and `combat`
    /// still fade in smoothly.
    #[test]
    fn death_track_plays_at_full_volume_in_states_5_6_and_7_while_main_and_combat_fade() {
        // 1. Switching from `main` to `death` sets `death` volume to 1.0 in states 5, 6, and 7.
        let mut host = FakeMusicHost::town();
        let mut theme = town_theme(&mut host);
        theme.set_track(MAIN, false, false);
        settle(&mut theme, &mut host, false);

        theme.set_track(DEATH, false, false);
        theme.update(0.1, false, &mut host); // at_rest -> StingerLoading (3)
        theme.update(0.1, false, &mut host); // start_new_track -> TrackLoading (4)
        theme.update(0.1, false, &mut host); // place_new_track -> AwaitingStart (5)
        assert_eq!(theme.state(), ThemeState::AwaitingStart);

        // State 5 (let_new_track_go -> CrossingOver): `death` is unpaused at full volume 1.0.
        theme.update(0.1, false, &mut host);
        assert_eq!(theme.state(), ThemeState::CrossingOver);
        assert_eq!(host.named(DEATH).map(|e| e.volume), Some(1.0));

        // State 6 (leave_old_track, waiting for new track to advance): `death` stays at 1.0.
        theme.update(0.1, false, &mut host);
        assert_eq!(theme.state(), ThemeState::CrossingOver);
        assert_eq!(host.named(DEATH).map(|e| e.volume), Some(1.0));

        // State 6 -> State 7 once `death` advances past `new_start_ms`.
        host.tick(100);
        theme.update(0.1, false, &mut host);
        assert_eq!(theme.state(), ThemeState::StingerEnding);
        assert_eq!(host.named(DEATH).map(|e| e.volume), Some(1.0));

        // State 7 (end_stinger while stinger plays, `step_fade` runs): `death` stays at 1.0.
        host.tick(100);
        theme.update(0.1, false, &mut host);
        assert_eq!(theme.state(), ThemeState::StingerEnding);
        assert_eq!(host.named(DEATH).map(|e| e.volume), Some(1.0));

        // 2. `main` and `combat` are not in the full-volume tail of `SetVolume`, so they still fade smoothly.
        for (initial, target) in [(COMBAT, MAIN), (MAIN, COMBAT)] {
            let mut host = FakeMusicHost::town();
            let mut theme = town_theme(&mut host);
            theme.set_track(initial, false, false);
            settle(&mut theme, &mut host, false);

            theme.set_track(target, false, false);
            theme.update(0.1, false, &mut host); // StingerLoading (3)
            theme.update(0.1, false, &mut host); // TrackLoading (4)
            theme.update(0.1, false, &mut host); // AwaitingStart (5)
            assert_eq!(theme.state(), ThemeState::AwaitingStart);

            // State 5: advance past `SYNC_LEAD_MS` (400 ms) so `let_new_track_go` unpauses the target at `FADE_START`.
            host.tick(500);
            theme.update(0.1, false, &mut host);
            assert_eq!(theme.state(), ThemeState::CrossingOver);
            assert_eq!(host.named(target).map(|e| e.volume), Some(FADE_START));

            // State 6 (waiting): held at FADE_START.
            theme.update(0.1, false, &mut host);
            assert_eq!(theme.state(), ThemeState::CrossingOver);
            assert_eq!(host.named(target).map(|e| e.volume), Some(FADE_START));

            // State 6 -> State 7: still held at FADE_START before the first state-7 step.
            host.tick(100);
            theme.update(0.1, false, &mut host);
            assert_eq!(theme.state(), ThemeState::StingerEnding);
            assert_eq!(host.named(target).map(|e| e.volume), Some(FADE_START));

            // State 7: `step_fade` sounds FADE_START then steps to 0.1001, heard on the next frame.
            host.tick(100);
            theme.update(0.1, false, &mut host);
            assert_eq!(theme.state(), ThemeState::StingerEnding);
            assert_eq!(host.named(target).map(|e| e.volume), Some(FADE_START));
            host.tick(100);
            theme.update(0.1, false, &mut host);
            assert_eq!(theme.state(), ThemeState::StingerEnding);
            let vol = host.named(target).map_or_default(|e| e.volume);
            assert!((vol - (FADE_START + 0.1)).abs() < 1e-6, "{target} fade volume: {vol}");
        }
    }
}
