//! Fixtures the audio tests share.

use crate::ducking::Ducking;
use crate::event_properties::EventProperties;
use crate::event_properties::SoundObjectFields;
use crate::music_ducks::{DuckSound, stop_sound_matches};
use crate::playback_limits::LimitedVoice;
use crate::sound_object::SoundObjectState;
use paragon_math::math::Vec2;
use paragon_math::math::Vec3;
use paragon_types::GameMode;

/// A test's source: a music instance by its number and path.
pub(crate) type Source = (u32, &'static str);

/// The `audio_categories` tree's categories with a parent below `master` (the shipped project's three).
pub(crate) fn categories() -> crate::categories::CategoryTree {
    let mut tree = crate::categories::CategoryTree::default();
    for (parent, child) in [
        ("vfxambient", "vfxamb_combat"),
        ("CRambient_ss", "rat_ambient"),
        ("dog_main", "dog_ambient"),
    ] {
        tree.add(parent, child);
    }
    tree
}

/// The ducking after these modes, one frame each, no music sounding, and the instances its sounds left playing.
pub(crate) fn ducking_after(modes: &[GameMode]) -> (Ducking<Source>, Played) {
    let (mut d, mut p) = (Ducking::default(), Played::default());
    for &mode in modes {
        p.apply(d.update_ducking(mode, None, 1.0));
    }
    (d, p)
}

/// The sound manager's instances of the ducking events, as the host carries out the [`DuckSound`]s it is given:
/// `ForScript_PlaySound` (0x005BC7F0) makes a new instance, by its own number, at each play; `ForScript_StopSound`
/// (0x005BA100) stops every instance of the name ([`stop_sound_matches`]).
#[derive(Default, Debug)]
pub(crate) struct Played {
    pub instances: Vec<(u32, &'static str)>,
    next: u32,
}

impl Played {
    pub fn apply(&mut self, sounds: impl IntoIterator<Item = DuckSound>) {
        for sound in sounds {
            match sound {
                DuckSound::Play(path) => {
                    self.instances.push((self.next, path));
                    self.next += 1;
                }
                DuckSound::Stop(path) => self.instances.retain(|&(_, p)| !stop_sound_matches(p, path)),
            }
        }
    }

    /// [`crate::ducking::Ducking::pause_changed`]'s sound carried out, its categories answered.
    pub fn paused(
        &mut self,
        (sound, categories): (Option<DuckSound>, Option<(&'static [&'static str], bool)>),
    ) -> Option<(&'static [&'static str], bool)> {
        self.apply(sound);
        categories
    }

    /// The paths of the instances playing, in the order they were played.
    pub fn playing(&self) -> Vec<&'static str> {
        self.instances.iter().map(|&(_, p)| p).collect()
    }
}

pub(crate) fn fields() -> SoundObjectFields {
    SoundObjectFields {
        volume_db: -20.0,
        pitch: 0.5,
        fade_in_ms: 10,
        fade_out_ms: 34,
        max_distance_mult: 0.5,
        cone_inside: 360.0,
        cone_outside: 360.0,
        cone_volume_db: 0.0,
    }
}

pub(crate) fn event() -> EventProperties {
    EventProperties {
        volume: 1.0,
        pitch: 0.0,
        fade_in_ms: 0,
        fade_out_ms: 0,
        min_distance: 2.0,
        max_distance: 100.0,
        cone_inside: 90.0,
        cone_outside: 180.0,
        cone_outside_volume: 0.5,
        custom_rolloff: false,
    }
}

/// An object the tick would start: active, not playing, in the world, with an instance.
pub(crate) fn startable() -> SoundObjectState {
    SoundObjectState {
        active: true,
        playing: false,
        in_world: true,
        has_instance: true,
    }
}

pub(crate) fn square_at(x: f32, y: f32, half: f32) -> Vec<Vec2> {
    vec![
        Vec2::new(x - half, y - half),
        Vec2::new(x + half, y - half),
        Vec2::new(x + half, y + half),
        Vec2::new(x - half, y + half),
    ]
}

pub(crate) fn at(p: Vec3, max_playbacks: i32, playing: bool) -> LimitedVoice {
    LimitedVoice {
        key: 0,
        at: p,
        max_distance: 20.0,
        max_playbacks,
        playing,
        valid: true,
        stopped: false,
    }
}

/// One event of [`FakeMusicHost`].
#[derive(Clone, Debug, Default)]
pub(crate) struct FakeMusicEvent {
    pub name: String,
    pub state: crate::music_theme::EventState,
    pub paused: bool,
    pub position: Option<u32>,
    pub sync_points: Vec<u32>,
    pub music_state: Option<f32>,
    pub volume: f32,
    pub fade_in_ms: i32,
    pub starts: u32,
    /// Where it ends by itself, ms: the stingers play 2 s, the tracks loop.
    pub length: Option<u32>,
}

/// A music player for the theme's tests: the group `music/town` with the events named, each starting with its channels
/// active at once and stopping at once, every call logged.
#[derive(Clone, Debug, Default)]
pub(crate) struct FakeMusicHost {
    pub groups: Vec<&'static str>,
    pub names: Vec<&'static str>,
    pub stingers: bool,
    pub events: Vec<FakeMusicEvent>,
    pub log: Vec<String>,
}

impl FakeMusicHost {
    /// The group `music/town` with `main`, `combat`, `death`, a scene's `bhm_mage_end` and the three stingers.
    pub(crate) fn town() -> Self {
        Self {
            groups: vec!["music/town", "music/_menu"],
            names: vec![
                "main",
                "combat",
                "death",
                "bhm_mage_end",
                "chargen",
                "stingers/from_main",
                "stingers/to_main",
                "stingers/to_death",
            ],
            stingers: true,
            ..Self::default()
        }
    }

    /// The event of that name, if the theme made it.
    pub(crate) fn named(&mut self, name: &str) -> Option<&mut FakeMusicEvent> {
        self.events.iter_mut().find(|e| e.name == name)
    }

    /// Whether the event of that name plays.
    pub(crate) fn plays(&self, name: &str) -> bool {
        self.events.iter().any(|e| e.name == name && e.state.playing)
    }
}

impl crate::music_theme::MusicHost for FakeMusicHost {
    fn load_group(&mut self, project: &str, group: &str) -> bool {
        self.log.push(format!("load {project}/{group}"));
        self.groups.contains(&format!("{project}/{group}").as_str())
    }

    fn stingers(&mut self) -> bool {
        self.stingers
    }

    fn event(&mut self, name: &str) -> Option<crate::music_theme::MusicEvent> {
        if let Some(i) = self.events.iter().position(|e| e.name == name) {
            return Some(i as u64);
        }
        if !self.names.contains(&name) {
            return None;
        }
        self.events.push(FakeMusicEvent {
            name: name.to_owned(),
            volume: 1.0,
            fade_in_ms: 1000,
            length: name.starts_with("stingers/").then_some(2000),
            ..FakeMusicEvent::default()
        });
        Some(self.events.len() as u64 - 1)
    }

    fn fade_in_ms(&self, event: u64) -> i32 {
        self.events[event as usize].fade_in_ms
    }

    fn start(&mut self, event: u64) {
        let e = &mut self.events[event as usize];
        self.log.push(format!("start {}", e.name));
        e.state.playing = true;
        e.state.channels_active = true;
        e.position = Some(0);
        e.starts += 1;
    }

    fn set_paused(&mut self, event: u64, paused: bool) {
        self.events[event as usize].paused = paused;
    }

    fn stop(&mut self, event: u64, immediate: bool) {
        let e = &mut self.events[event as usize];
        if e.state.playing {
            self.log
                .push(format!("stop {}{}", e.name, if immediate { " at once" } else { "" }));
        }
        e.state = crate::music_theme::EventState::default();
        e.position = None;
    }

    fn state(&self, event: u64) -> crate::music_theme::EventState {
        self.events[event as usize].state
    }

    fn position_ms(&self, event: u64) -> Option<u32> {
        self.events[event as usize].position
    }

    fn set_position_ms(&mut self, event: u64, ms: u32) {
        let e = &mut self.events[event as usize];
        self.log.push(format!("place {} at {ms}", e.name));
        e.position = Some(ms);
    }

    fn sync_points_ms(&self, event: u64) -> Vec<u32> {
        self.events[event as usize].sync_points.clone()
    }

    fn set_music_state(&mut self, event: u64, value: f32) {
        self.events[event as usize].music_state = Some(value);
    }

    fn set_volume(&mut self, event: u64, factor: f32) {
        self.events[event as usize].volume = factor;
    }

    fn release_events(&mut self) {
        self.log.push("release".to_owned());
        self.events.clear();
    }
}

impl FakeMusicHost {
    /// `ms` of play: every playing event that is not paused moves on.
    pub(crate) fn tick(&mut self, ms: u32) {
        for e in &mut self.events {
            if e.state.playing
                && !e.paused
                && let Some(p) = &mut e.position
            {
                *p += ms;
                if e.length.is_some_and(|length| *p >= length) {
                    e.state = crate::music_theme::EventState::default();
                    e.position = None;
                }
            }
        }
    }
}

/// The theme `music/town` loaded and at rest, nothing asked for yet.
pub(crate) fn town_theme(host: &mut FakeMusicHost) -> crate::music_theme::Theme {
    let mut theme = crate::music_theme::Theme::default();
    theme.set_theme("music/town", 0, host);
    theme.update(0.1, false, host);
    theme
}

/// Frames of 100 ms until the theme is at rest (stopped or playing) with nothing asked for, at most 30 s.
pub(crate) fn settle(theme: &mut crate::music_theme::Theme, host: &mut FakeMusicHost, in_scene: bool) {
    use crate::music_theme::ThemeState;
    for _ in 0..300 {
        host.tick(100);
        theme.update(0.1, in_scene, host);
        if matches!(theme.state(), ThemeState::Playing | ThemeState::Stopped) && theme.pending_track().is_empty() {
            return;
        }
    }
}
