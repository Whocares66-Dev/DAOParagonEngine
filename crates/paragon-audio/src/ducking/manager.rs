//! Active ducking manager (`SoundManager::UpdateDucking` 0x005BD220, `CClientExoApp::SetPaused` 0x005D6740).

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use paragon_types::GameMode;

use crate::categories::ALL_CATEGORIES;
use crate::categories::set_category;
use crate::categories::set_paused_categories;
use crate::music_ducks::{DuckSound, MusicDucks};

use super::{DuckEnvelope, DuckOrder, ON_CUTSCENE, ON_DEATH, ON_GAME_LOADING, ON_GAME_PAUSE};

/// The ducks running, by their source (the host's key: an instance of the manager's ducking events by its number, a
/// voice), each with its envelopes.
#[derive(Debug)]
pub struct Ducking<K> {
    pub(super) running: HashMap<K, (bool, Vec<DuckEnvelope>)>,
    pub music: MusicDucks,
    /// The pitches the last [`Ducking::step`] stored by category (the category nodes' +0x28, `SetCategory` 0x005C3A80):
    /// of several on a category the largest in magnitude.
    pub pitches: HashMap<String, f32>,
    /// The mode `update_ducking` last ran with (+0x60, the manager's mode before this frame's: 0x005BD8C5); before any,
    /// the mode the mixer's own starts at.
    last_mode: GameMode,
    /// The game's pause flag (`CClientExoApp` +0xD8) as [`Ducking::pause_changed`] last saw it: the host's world keeps the
    /// flag itself, and its change is what the sounds are made at.
    game_paused: bool,
}

impl<K> Default for Ducking<K> {
    fn default() -> Self {
        Self {
            running: HashMap::new(),
            music: MusicDucks::default(),
            pitches: HashMap::new(),
            last_mode: GameMode::default(),
            game_paused: false,
        }
    }
}

impl<K: Eq + std::hash::Hash + Clone> Ducking<K> {
    /// `SoundManager::UpdateDucking` (0x005BD220), with the frame's mode (+0x5C), the music's track sounding and its
    /// options gain. Only as the mode changes from the last frame's (+0x60, 0x005BD265):
    /// - the mode entered plays its event (the table at 0x005BD618): `OnDeath` for death (2, 0x005BD30D), `OnCutscene`
    ///   for a conversation (4) unless it comes from a cutscene (0x005BD286) and for a cutscene (5) unless it comes
    ///   from a conversation (0x005BD2CB), `OnGameLoading` for a load (9, 0x005BD33E); no other mode has one;
    /// - then the mode left stops its own (the table at 0x005BD638): `OnDeath` (0x005BD3FF), `OnCutscene` unless the
    ///   other of the two is entered (0x005BD39C, 0x005BD3CF), `OnGameLoading` (0x005BD433).
    ///
    /// A play is a new instance with its own ducks (`ForScript_PlaySound` 0x005BC7F0), a stop ends every instance of
    /// the event (`ForScript_StopSound` 0x005BA100), whose ducks then hold and release on their own: the answer, in
    /// order, for the host's manager. Then, every frame, the music's ducks ([`MusicDucks::update_ducks`], 0x005BD481).
    /// The host applies these commands before handing the resulting active categories and instances to
    /// [`Ducking::step_sources`].
    pub fn update_ducking(&mut self, mode: GameMode, track: Option<&str>, music_gain: f32) -> Vec<DuckSound> {
        let mut sounds = self.music.apply_volume_options(music_gain);
        let last = std::mem::replace(&mut self.last_mode, mode);
        if last != mode {
            let mode_event = |m| match m {
                GameMode::Dead => Some(ON_DEATH),
                GameMode::Dialog | GameMode::Cutscene => Some(ON_CUTSCENE),
                GameMode::Loading => Some(ON_GAME_LOADING),
                _ => None,
            };
            let (entered, left) = (mode_event(mode), mode_event(last));
            if entered != left {
                sounds.extend(entered.map(DuckSound::Play));
                sounds.extend(left.map(DuckSound::Stop));
            }
        }
        sounds.extend(self.music.update_ducks(track, music_gain));
        sounds
    }

    /// Part of `CClientExoApp::SetPaused` (0x005D6740): what it does to the sound once the pause is let (the flag itself, the
    /// training mode's refusal and the clocks are [`crate::world::World::set_paused`]'s): given the game's flag and the
    /// mode it is in, nothing where the flag is as it was (0x005D677A). The sounds are made at the change, not held by
    /// the state:
    /// - a pause in explore, combat, death, a conversation or a cutscene (modes 0, 1, 2, 4, 5: 0x005D67FC..0x005D6812)
    ///   plays `OnGamePause` (`ForScript_PlaySound` at 0x005D683C: a new instance with its own ducks, as the modes'
    ///   events are played by [`Ducking::update_ducking`]), and in the GUI mode (3, 0x005D684E) holds the speech
    ///   categories; in any other mode it does neither;
    /// - an unpause, whatever the mode then is, stops every instance of `OnGamePause` (`ForScript_StopSound` at
    ///   0x005D691D) and lets the speech go.
    ///
    /// So a pause held into another mode (a screen opened over the player's pause, whose own `SetPaused(1)` changes
    /// nothing) keeps its duck until the unpause, and one begun in a screen starts none on the way back. The answer is
    /// the sound for the host's manager ([`DuckSound`]), and the categories and the flag for the host to give
    /// `SoundManager::SetCategoryPaused` ([`set_paused_categories`]).
    ///
    /// Left: the `UserPaused` attribute (+0xE8, set to byPlayer at 0x005D69FA), which only a binding reads, and the
    /// paused ticks (+0xF8 and +0xFC, 0x005D6A07 and 0x005D6A1D), which only the shutdown telemetry (0x005D5640) reads.
    pub fn pause_changed(
        &mut self,
        paused: bool,
        mode: GameMode,
    ) -> (Option<DuckSound>, Option<(&'static [&'static str], bool)>) {
        if self.game_paused == paused {
            return (None, None);
        }
        self.game_paused = paused;
        let sound = if paused {
            matches!(
                mode,
                GameMode::Explore | GameMode::Combat | GameMode::Dead | GameMode::Dialog | GameMode::Cutscene
            )
            .then_some(DuckSound::Play(ON_GAME_PAUSE))
        } else {
            Some(DuckSound::Stop(ON_GAME_PAUSE))
        };
        (sound, set_paused_categories(paused, mode))
    }

    /// Whether the source has ducks (playing, or released and kept for its next start).
    pub fn is_running(&self, source: &K) -> bool {
        self.running.contains_key(source)
    }

    /// Whether the source's event was playing at the last step.
    pub fn is_playing(&self, source: &K) -> bool {
        self.running.get(source).is_some_and(|(playing, _)| *playing)
    }

    /// A source started (again): its orders from its event, the attack from 0 (0x005B9170 → 0x005B6240). A duck the
    /// event already made is restarted by `OnStart`; else the orders are made as the instance is (`orders`, asked only
    /// then). How many envelopes it has.
    pub fn start(&mut self, source: K, orders: impl FnOnce() -> Vec<DuckOrder>) -> usize {
        match self.running.entry(source) {
            Entry::Occupied(mut entry) => {
                let (playing, envelopes) = entry.get_mut();
                *playing = true;
                if envelopes.is_empty() {
                    *envelopes = orders().into_iter().map(DuckEnvelope::new).collect();
                } else {
                    envelopes.iter_mut().for_each(DuckEnvelope::on_start);
                }
                envelopes.len()
            }
            Entry::Vacant(entry) => {
                let envelopes: Vec<DuckEnvelope> = orders().into_iter().map(DuckEnvelope::new).collect();
                let count = envelopes.len();
                entry.insert((true, envelopes));
                count
            }
        }
    }

    /// Part of `SoundManager::UpdateDucking` (0x005BD220). Only a new source needs its orders read.
    /// A continuing source keeps advancing, and a returning source revives its existing envelopes.
    pub fn step_sources<E>(
        &mut self,
        sources: impl IntoIterator<Item = (K, E)>,
        dt: f32,
        mut orders: impl FnMut(&K, E) -> Vec<DuckOrder>,
    ) -> HashMap<String, f32> {
        let on: Vec<_> = sources
            .into_iter()
            .map(|(source, event)| {
                if !self.is_playing(&source) {
                    self.start(source.clone(), || orders(&source, event));
                }
                source
            })
            .collect();
        self.step(&on, dt)
    }

    /// The end of `SoundManager::UpdateDucking` (0x005BD52E..0x005BD5D2): every category's duck back to 1
    /// (`SetCategory` of the empty name with gain 1, 0x005BD56C), then each instance's ducks updated by dt
    /// (`SoundEventInstance::UpdateDucks` 0x005B90E0, called at 0x005BD5C8), the sources in `on` playing and the others
    /// stopped; each duck's gain stored by [`set_category`] (0x005C3A80): of several ducks on a category the smallest
    /// gain wins. The frame's gains by category.
    ///
    /// `SoundEventInstance::UpdateDucks` (0x005B90E0, daodecomp SoundManager.cpp) stores every duck of every live
    /// instance each frame, a finished one too (its gain 1 and pitch 0 from the release's end, `SoundDuck::Update`
    /// 0x005B6270), the instances in the manager's order (+0xAC, appended at their start). Here the sources are walked
    /// in no kept order and a finished duck stores nothing: the same frame, as a named category keeps the smaller gain
    /// whatever the order and a stored 1 lowers nothing. They would differ only for a duck with no category name, which
    /// writes over every category; none of the install's 7,880 `#duck:` orders has an empty category (a census of every
    /// `.fev`).
    pub fn step(&mut self, on: &[K], dt: f32) -> HashMap<String, f32> {
        let mut gains: HashMap<String, f32> = HashMap::with_capacity(self.running.len().min(16) + 1);
        set_category(&mut gains, ALL_CATEGORIES, 1.0); // 0x005BD56C
        let pitches = &mut self.pitches;
        pitches.clear();
        pitches.insert(ALL_CATEGORIES.to_owned(), 0.0); // 0x005BD56C's pitch 0
        self.running.retain(|source, (playing, envelopes)| {
            *playing = on.contains(source);
            let still = *playing;
            let mut any_unfinished = false;
            // A released duck stays (its stage 4) for the event's next start to revive.
            for e in envelopes.iter_mut() {
                if let Some(g) = e.step(dt, still) {
                    any_unfinished = true;
                    let category = &e.order.category;
                    let pitch = pitches.entry(category.clone()).or_insert(0.0);
                    if pitch.abs() < e.pitch().abs() {
                        *pitch = e.pitch(); // `ApplyCategoryVolumeAndPitch`'s `fabs` compare
                    }
                    set_category(&mut gains, category, g);
                }
            }
            still || any_unfinished
        });
        gains
    }
}
