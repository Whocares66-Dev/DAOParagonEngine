//! The game's music (#30): core's music controller and theme driven once a frame, and the theme's events played by
//! the mixer (the host behind `CMusicThemeContent_FMOD`'s FMOD calls).
//!
//! The rules are core's: the theme by area and the track by mode
//! ([`paragon_core::audio::music_controller::MusicController`]), the crossing between tracks
//! ([`paragon_core::audio::music_theme::Theme`]); the music-state regions are core's triggers, whose crossings ask for
//! a state ([`MusicCommand::State`]). What stays here is what needs Bevy or the mixer: the area shown, the messages the
//! rest of the game sends, and the theme's events as voices ([`ThemePlayer`]).
//!
//! An event of the theme's group (`music/Mage Origin/main`) lays its pieces along `music_state` (the tower's at 3, the
//! Fade's at 1; 0 plays nothing): the host plays the piece laid at the value set, and a change of value that moves to
//! another piece fades the old voice out and the new one in. The menu's and the credits' themes are set by name
//! ([`MusicCommand::Theme`]): the pregame mode's enter sets `music/_menu` (0x0064CB50), the credits' start
//! `music/_EndOfGameCredits` and their end `music/_menu` again (0x005BBA20, 0x005BBB00; credits.rs).

use crate::audio::mixer::{Mixer, VoiceId, VoiceSpec};
use crate::audio::soundbank::{EventRef, parts};
use bevy::prelude::*;
use paragon_core::audio::event::{MusicOrder, Repeat};
use paragon_core::audio::music_controller::MusicController;
use paragon_core::audio::music_theme::{COMBAT, EventState, MAIN, MusicEvent, MusicHost};
use paragon_core::audio::music_volume_trigger::MusicStateOrder;
use std::collections::BTreeMap;

/// What the rest of the game asks of the music.
#[derive(Message, Clone, Debug)]
pub enum MusicCommand {
    /// `SoundManager::SetMusicIntensity` (0x005B6E80): the `music_state` after the delay (`MusicController::SetIntensity`),
    /// asked by SetMusicIntensity (0x0065D070) and by the music-volume triggers' enters and exits.
    State(MusicStateOrder),
    /// `MusicController::SetTheme` (0x005BB510) by name, as the area's preset is set: `music/_menu`.
    #[cfg_attr(not(feature = "gui"), allow(dead_code))] // the menu's and the credits' (gui_credits.rs)
    Theme(String),
    /// A track by name (a sound's `#music:`, the credits'), handing back to `main` when it ends if asked.
    Track {
        name: String,
        return_to_main: bool,
        delay: f32,
    },
    /// A cut's skip with no marker left (`CutscenePlayer::SeekToNextSkipMarker` 0x007CF2E0, 0x005B73F0).
    ReturnToMain,
}

/// One event of the theme, as the mixer plays it.
struct ThemeEvent {
    name: String,
    event: EventRef,
    /// FMOD's `PLAYING`: started, and neither stopped nor played out.
    playing: bool,
    paused: bool,
    music_state: f32,
    /// Last `music_state` whose `parts()` were evaluated while `voice` was live, avoiding per-frame `parts()` allocs.
    evaluated_state: Option<f32>,
    volume: f32,
    /// The voice of the piece sounding, and which piece (layer, instance) it is; none where the value lays none.
    voice: Option<VoiceId>,
    piece: Option<(usize, usize)>,
    last_entry: Option<usize>,
    /// When its voice began and when a spawner's next wave is due (the game's clock).
    began: f32,
    next_wave: Option<f32>,
    /// Voices stopped and still fading: the event's channels stay active until they end.
    fading: Vec<VoiceId>,
}

/// The theme's events (the theme's FMOD project and group) and the clock their waves run on.
#[derive(Default)]
struct ThemeEvents {
    project: String,
    group: String,
    events: BTreeMap<MusicEvent, ThemeEvent>,
    next: MusicEvent,
    clock: f32,
}

/// The music.
#[derive(Resource, Default)]
pub struct Music {
    controller: MusicController,
    events: ThemeEvents,
    /// The track sounding as the frame's update left it, which the music's ducking events follow the next frame.
    sounding: Option<String>,
}

pub(crate) fn register(app: &mut App) {
    app.init_resource::<Music>().add_message::<MusicCommand>().add_systems(
        Update,
        (area_theme, commands, update)
            .chain()
            .after(crate::audio::gamesound::start_music),
    );
}

impl Music {
    /// The track sounding (`main`, `combat`, a scene's), for the music's ducking events (0x005BCCD0).
    pub fn sounding_track(&self) -> Option<&str> {
        self.sounding.as_deref()
    }
}

/// The area shown: the old area's music state goes to 0 (`CCArea::SetSoundsAndMusicActive(false)` from the load's
/// reset: `SetIntensity(0, 0)`, 0x0067C1F6) and its `MusicPreset` is the theme
/// (`SetSoundsAndMusicActive(true)`, 0x0067C201).
pub(super) fn area_theme(
    shown: Res<crate::world::level::AreaToShow>,
    mut music: ResMut<Music>,
    mut mixer: ResMut<Mixer>,
) {
    if !shown.is_changed() {
        return;
    }
    let Some(area) = &shown.0 else { return };
    let music = &mut *music;
    music
        .controller
        .set_intensity(MusicStateOrder { state: 0, delay_s: 0.0 });
    info!("music: area {} asks the theme {:?}", area.tag, area.music_preset);
    let mut player = ThemePlayer::new(&mut music.events, &mut mixer);
    music.controller.set_theme(&area.music_preset, &mut player);
}

/// The messages of the frame, in the order they came.
fn commands(mut reader: MessageReader<MusicCommand>, mut music: ResMut<Music>, mut mixer: ResMut<Mixer>) {
    let music = &mut *music;
    for c in reader.read() {
        match c {
            MusicCommand::Theme(name) => {
                info!("music: the theme {name:?} asked");
                let mut player = ThemePlayer::new(&mut music.events, &mut mixer);
                music.controller.set_theme(name, &mut player);
            }
            MusicCommand::State(order) => {
                info!("music: state {} asked, after {} s", order.state, order.delay_s);
                music.controller.set_intensity(*order);
            }
            MusicCommand::Track {
                name,
                return_to_main,
                delay,
            } => {
                info!("music: track {name} asked, after {delay} s");
                music.controller.play_track(&MusicOrder {
                    track: name.clone(),
                    return_to_main: *return_to_main,
                    delay: *delay,
                });
            }
            MusicCommand::ReturnToMain => music.controller.return_to_main_if_flagged(),
        }
    }
}

/// `MusicController::Update` (0x005BB630) with the frame's mode, then the theme's events kept to their `music_state`.
/// Uses `Time<Frame>` (never paused by `WorldClock::paused()`) so music transitions, crossfades, and spawner waves
/// keep advancing smoothly during tactical pause, matching `mixer::drive` and `ducking`.
fn update(
    time: Res<Time<crate::frame::Frame>>,
    mode: Res<State<paragon_core::gui::GameMode>>,
    mut music: ResMut<Music>,
    mut mixer: ResMut<Mixer>,
) {
    let _phase = paragon_assets::profile::phase("sys music::update");
    let music = &mut *music;
    music.events.clock += time.delta_secs();
    let mut player = ThemePlayer::new(&mut music.events, &mut mixer);
    music.controller.update(*mode.get(), time.delta_secs(), &mut player);
    player.follow_all();
    music.sounding = music.controller.sounding_track(&player).map(str::to_owned);
}

/// The theme's events played by the mixer: what `CMusicThemeContent_FMOD` asks of FMOD.
struct ThemePlayer<'a> {
    events: &'a mut ThemeEvents,
    mixer: &'a mut Mixer,
}

impl<'a> ThemePlayer<'a> {
    fn new(events: &'a mut ThemeEvents, mixer: &'a mut Mixer) -> Self {
        Self { events, mixer }
    }

    /// Every playing event's voice kept to the piece its `music_state` lays, its played-out voices noted.
    fn follow_all(&mut self) {
        let ids: Vec<MusicEvent> = self.events.events.keys().copied().collect();
        for id in ids {
            self.follow(id);
        }
    }

    /// One event: a voice that ended is a spawner's wave (the next due its interval after the last began) or the event
    /// played out; then the piece the value lays now, a change fading the old voice out and starting the new one.
    fn follow(&mut self, id: MusicEvent) {
        let now = self.events.clock;
        let mixer = &mut *self.mixer;
        let Some(e) = self.events.events.get_mut(&id) else {
            return;
        };
        e.fading.retain(|&v| mixer.alive(v));
        if !e.playing {
            return;
        }
        let voice_alive = e.voice.is_some_and(|v| mixer.alive(v));
        if voice_alive && e.next_wave.is_none() && e.evaluated_state == Some(e.music_state) {
            return;
        }
        let pieces = parts(&e.event, &[("music_state", e.music_state)]);
        e.evaluated_state = Some(e.music_state);
        let piece = pieces.first();
        if e.voice.is_some() && !voice_alive {
            e.voice = None;
            match piece.map(|p| p.repeat) {
                Some(Repeat::Spawn { min_ms, max_ms }) => {
                    let wait = Repeat::spawn_wait(min_ms, max_ms, mixer.rng.next_f32());
                    e.next_wave = Some((e.began + wait).max(now));
                }
                Some(Repeat::Loop) => {}
                _ => {
                    e.playing = false;
                    e.evaluated_state = None;
                    return;
                }
            }
        }
        if e.voice.is_none() && e.next_wave.is_some_and(|t| now >= t) {
            e.next_wave = None;
            e.piece = None;
        }
        let key = piece.map(|p| (p.layer, p.instance));
        if key == e.piece || e.next_wave.is_some() {
            return;
        }
        if let Some(v) = e.voice.take() {
            mixer.stop_event(v, false);
            e.fading.push(v);
        }
        e.piece = key;
        let Some(piece) = piece else { return };
        let Some(i) = piece.pick(e.last_entry, &mut mixer.rng) else {
            return;
        };
        e.last_entry = Some(i);
        let (wave, _, file) = &piece.entries[i];
        let mut spec = VoiceSpec::new(format!("music {} [{file}]", e.event.path()), wave.clone(), piece.gain);
        spec.music = true;
        spec.category = e.event.event().category.to_ascii_lowercase();
        spec.looping = piece.repeat == Repeat::Loop;
        // `LoadTheme` sets FMOD's own fade-in to 0 on `main` and `combat`, whose fade the theme runs (0x005C27A0).
        if !(e.name.eq_ignore_ascii_case(MAIN) || e.name.eq_ignore_ascii_case(COMBAT)) {
            spec.fade_in = e.event.event().fade_in_ms as f32 / 1000.0;
        }
        spec.fade_out = paragon_core::audio::event::fade_out_seconds(e.event.event().fade_out_ms);
        spec.pitch = piece.pitch;
        let voice = mixer.play_music_piece(piece.clone(), i, e.music_state, spec);
        mixer.set_paused(voice, e.paused);
        mixer.set_volume(voice, e.volume);
        e.voice = Some(voice);
        e.began = now;
    }

    fn event_mut(&mut self, id: MusicEvent) -> Option<&mut ThemeEvent> {
        self.events.events.get_mut(&id)
    }

    /// Whether `project` holds an event under `prefix`, compared ignoring ASCII case.
    fn has_events_under(&self, project: &str, prefix: &str) -> bool {
        self.mixer.bank.project(project).is_some_and(|fev| {
            fev.events.iter().any(|e| {
                e.path
                    .get(..prefix.len())
                    .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
            })
        })
    }
}

/// Improvement over the exe: a scripted cue can be filed under a neighbouring area's theme, which
/// `CMusicThemeContent_FMOD::SwitchTrack` (0x005C2D00) asks only of its own group, and refuses. For example,
/// Prelude_witch asks for flemmeth_conv, which music.fev puts in Prelude_kwilds.
/// Only accept an unambiguous track in this project, never a mode or a stinger.
fn shared_cue<'a>(name: &str, paths: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    use paragon_core::audio::music_theme::DEATH;
    if name.is_empty() || [MAIN, COMBAT, DEATH].iter().any(|mode| mode.eq_ignore_ascii_case(name)) {
        return None;
    }
    let mut matches = paths.filter(|path| {
        path.split_once('/')
            .and_then(|(_, rest)| rest.split_once('/'))
            .is_some_and(|(_, track)| !track.contains('/') && track.eq_ignore_ascii_case(name))
    });
    let path = matches.next()?;
    matches.next().is_none().then_some(path)
}

impl MusicHost for ThemePlayer<'_> {
    fn load_group(&mut self, project: &str, group: &str) -> bool {
        let found = self.has_events_under(project, &format!("{project}/{group}/"));
        if found {
            project.clone_into(&mut self.events.project);
            group.clone_into(&mut self.events.group);
        } else {
            info!("music: no theme {project}/{group}");
        }
        found
    }

    fn stingers(&mut self) -> bool {
        let prefix = format!("{}/{}/stingers/", self.events.project, self.events.group);
        self.has_events_under(&self.events.project, &prefix)
    }

    fn event(&mut self, name: &str) -> Option<MusicEvent> {
        if let Some((&id, _)) = self
            .events
            .events
            .iter()
            .find(|(_, e)| e.name.eq_ignore_ascii_case(name))
        {
            return Some(id);
        }
        let path = format!("{}/{}/{name}", self.events.project, self.events.group);
        let bank = &self.mixer.bank;
        let Some(event) = bank.event(&path).or_else(|| {
            let project = bank.project(&self.events.project)?;
            let cue = shared_cue(name, project.events.iter().map(|e| e.path.as_str()))?;
            bank.event(cue)
        }) else {
            info!("music: the theme has no event {path}");
            return None;
        };
        self.events.next += 1;
        let id = self.events.next;
        self.events.events.insert(
            id,
            ThemeEvent {
                name: name.to_owned(),
                event,
                playing: false,
                paused: false,
                music_state: 0.0,
                evaluated_state: None,
                volume: 1.0,
                voice: None,
                piece: None,
                last_entry: None,
                began: 0.0,
                next_wave: None,
                fading: Vec::new(),
            },
        );
        Some(id)
    }

    fn fade_in_ms(&self, event: MusicEvent) -> i32 {
        self.events
            .events
            .get(&event)
            .map_or(0, |e| e.event.event().fade_in_ms as i32)
    }

    fn start(&mut self, event: MusicEvent) {
        let mixer = &mut *self.mixer;
        let Some(e) = self.events.events.get_mut(&event) else {
            return;
        };
        info!(
            "music: {} starts{}",
            e.event.path(),
            if e.paused { ", paused" } else { "" }
        );
        if let Some(v) = e.voice.take() {
            mixer.stop_event(v, true);
        }
        (e.playing, e.piece, e.next_wave, e.evaluated_state) = (true, None, None, None);
        self.follow(event);
    }

    fn set_paused(&mut self, event: MusicEvent, paused: bool) {
        let Some(e) = self.events.events.get_mut(&event) else {
            return;
        };
        e.paused = paused;
        if let Some(v) = e.voice {
            self.mixer.set_paused(v, paused);
        }
    }

    fn stop(&mut self, event: MusicEvent, immediate: bool) {
        let mixer = &mut *self.mixer;
        let Some(e) = self.events.events.get_mut(&event) else {
            return;
        };
        e.playing = false;
        e.evaluated_state = None;
        if let Some(v) = e.voice.take() {
            mixer.stop_event(v, immediate);
            if !immediate {
                e.fading.push(v);
            }
        }
    }

    fn state(&self, event: MusicEvent) -> EventState {
        let Some(e) = self.events.events.get(&event) else {
            return EventState::default();
        };
        let voices = || e.voice.iter().chain(&e.fading);
        EventState {
            loading: voices().any(|&v| self.mixer.is_loading(v)),
            playing: e.playing,
            channels_active: voices().any(|&v| self.mixer.is_sounding(v)),
        }
    }

    fn position_ms(&self, event: MusicEvent) -> Option<u32> {
        self.mixer.position_ms(self.events.events.get(&event)?.voice?)
    }

    fn set_position_ms(&mut self, event: MusicEvent, ms: u32) {
        if let Some(v) = self.event_mut(event).and_then(|e| e.voice) {
            self.mixer.set_position_ms(v, ms);
        }
    }

    fn sync_points_ms(&self, event: MusicEvent) -> Vec<u32> {
        self.events
            .events
            .get(&event)
            .and_then(|e| e.voice)
            .map_or_default(|v| self.mixer.sync_points_ms(v))
    }

    fn set_music_state(&mut self, event: MusicEvent, value: f32) {
        if let Some(e) = self.event_mut(event) {
            e.music_state = value;
            if let Some(id) = e.voice {
                self.mixer.set_parameter(id, "music_state", value);
            }
        }
    }

    fn set_volume(&mut self, event: MusicEvent, factor: f32) {
        let Some(e) = self.events.events.get_mut(&event) else {
            return;
        };
        e.volume = factor;
        if let Some(v) = e.voice {
            self.mixer.set_volume(v, factor);
        }
    }

    fn release_events(&mut self) {
        self.events.events.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_scripted_music_can_use_a_unique_track_in_the_same_project() {
        let cue = "music/Prelude_kwilds/flemmeth_conv";
        let paths = [
            cue,
            "music/Prelude_kwilds/combat",
            "music/Prelude_witch/stingers/to_main",
        ];
        assert_eq!(shared_cue("Flemmeth_Conv", paths.into_iter()), Some(cue));
        assert_eq!(shared_cue("combat", paths.into_iter()), None);
        assert_eq!(shared_cue("to_main", paths.into_iter()), None);
        assert_eq!(shared_cue("unknown", paths.into_iter()), None);
        assert_eq!(
            shared_cue("flemmeth_conv", [cue, "music/other/flemmeth_conv"].into_iter()),
            None
        );
    }
}
