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

use crate::audio::mixer::{EventOwner, Mixer, VoiceId, VoiceSpec};
use crate::audio::soundbank::EventRef;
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
    paused: bool,
    music_state: f32,
    volume: f32,
    /// The mixer's stable slots for all layers, including pieces waiting for another music_state.
    voices: Vec<VoiceId>,
    /// Voices stopped and still fading: the event's channels stay active until they end.
    fading: Vec<VoiceId>,
}

/// The theme's events (the theme's FMOD project and group).
#[derive(Default)]
struct ThemeEvents {
    project: String,
    group: String,
    events: BTreeMap<MusicEvent, ThemeEvent>,
    next: MusicEvent,
}

/// The music.
#[derive(Resource, Default)]
pub struct Music {
    controller: MusicController,
    events: ThemeEvents,
}

pub(crate) fn register(app: &mut App) {
    let options =
        crate::ui::options::load_from(crate::settings::Settings::in_world(app.world()).options_file.as_deref());
    let mut music = Music::default();
    // `EclipseGame::InitializeSound` (0x00404260) -> `MusicController::Initialize` (0x005B6CB0).
    music
        .controller
        .set_disabled(options.number("AudioOptions.MusicSystemDisabled") != 0.0);
    app.insert_resource(music).add_systems(
        Update,
        (area_theme, drive_music)
            .chain()
            .after(crate::audio::gamesound::start_music),
    );
}

impl Music {
    /// The track sounding (`main`, `combat`, a scene's), for the music's ducking events (0x005BCCD0).
    pub fn sounding_track(&mut self, mixer: &mut Mixer) -> Option<&str> {
        self.controller
            .sounding_track(&ThemePlayer::new(&mut self.events, mixer))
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

/// Part of `MusicController::Update` (0x005BB630). Deliver the frame's messages in order, then drive
/// the controller and its mixer voices with the same mode and unpaused clock as ducking.
fn drive_music(
    mut reader: MessageReader<MusicCommand>,
    time: Res<Time<crate::frame::Frame>>,
    sound_dt: Option<Res<crate::audio::mixer::SoundFrameDt>>,
    mut music: ResMut<Music>,
    mut mixer: ResMut<Mixer>,
) {
    let _phase = paragon_assets::profile::phase("sys music::update");
    let music = &mut *music;
    let mode = mixer.mode;
    let mut player = ThemePlayer::new(&mut music.events, &mut mixer);
    for c in reader.read() {
        match c {
            MusicCommand::Theme(name) => {
                info!("music: the theme {name:?} asked");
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
    let dt = crate::audio::mixer::SoundFrameDt::delta_secs(sound_dt.as_deref(), &time);
    music.controller.update(mode, dt, &mut player);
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
                paused: false,
                music_state: 0.0,
                volume: 1.0,
                voices: Vec::new(),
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
        if let Some(&id) = e.voices.first() {
            mixer.stop_event(id, true);
        }
        // LoadTheme (0x005C27A0) leaves main/combat fade-ins to the controller. A transition
        // stinger must end for state 7 (0x005C50C2) to complete, even with a chained layer.
        let track = e.name.eq_ignore_ascii_case(MAIN) || e.name.eq_ignore_ascii_case(COMBAT);
        let repeat = !e.name.starts_with("stingers/");
        let event = &e.event;
        let design = event.event();
        e.voices = mixer.play_fev(
            event,
            &[("music_state", e.music_state)],
            EventOwner::Music,
            repeat,
            |piece, i| {
                let mut spec = VoiceSpec::for_part("music", event.path(), piece, i, design.category_name());
                spec.looping = repeat && piece.repeat == Repeat::Loop;
                if !track {
                    spec.fade_in = design.fade_in_ms as f32 / 1000.0;
                }
                // Theme events come from `EventGroup::getEvent` in `LoadTheme` (0x005C27A0) / `SwitchTrack`
                // (0x005C2D00), not `CContent_FMOD::LoadEvent` (0x005C3390), so there is no 34 ms floor.
                spec.fade_out = design.fade_out_ms as f32 / 1000.0;
                spec
            },
        );
        for &v in &e.voices {
            mixer.set_paused(v, e.paused);
            mixer.set_volume(v, e.volume);
        }
    }

    fn set_paused(&mut self, event: MusicEvent, paused: bool) {
        let Some(e) = self.events.events.get_mut(&event) else {
            return;
        };
        e.paused = paused;
        for &v in &e.voices {
            self.mixer.set_paused(v, paused);
        }
    }

    fn stop(&mut self, event: MusicEvent, immediate: bool) {
        let Some(e) = self.events.events.get_mut(&event) else {
            return;
        };
        // `CMusicThemeContent_FMOD::StopMusicEvent` (0x005BFEA0): clear pause before stopping.
        e.paused = false;
        for &v in &e.voices {
            self.mixer.set_paused(v, false);
        }
        if let Some(&id) = e.voices.first() {
            self.mixer.stop_event(id, immediate);
        }
        if immediate {
            for &id in &e.fading {
                self.mixer.stop_event(id, true);
            }
            e.fading.clear();
            e.voices.clear();
        } else {
            e.fading.retain(|&v| self.mixer.alive(v));
            e.fading.append(&mut e.voices);
        }
    }

    fn state(&self, event: MusicEvent) -> EventState {
        let Some(e) = self.events.events.get(&event) else {
            return EventState::default();
        };
        let voices = || e.voices.iter().chain(&e.fading);
        EventState {
            loading: voices().any(|&v| self.mixer.is_loading(v)),
            // FMOD Ex keeps `FMOD_EVENT_STATE_PLAYING` set on active fading-out channels until the fade completes.
            playing: e.voices.iter().any(|&v| self.mixer.alive(v))
                || e.fading.iter().any(|&v| self.mixer.is_sounding(v)),
            channels_active: voices().any(|&v| self.mixer.is_sounding(v)),
        }
    }

    fn position_ms(&self, event: MusicEvent) -> Option<u32> {
        self.events
            .events
            .get(&event)?
            .voices
            .iter()
            .find_map(|&v| self.mixer.position_ms(v))
    }

    fn set_position_ms(&mut self, event: MusicEvent, ms: u32) {
        let Some(e) = self.events.events.get(&event) else {
            return;
        };
        for &v in &e.voices {
            if self.mixer.is_sounding(v) || self.mixer.is_loading(v) {
                self.mixer.set_position_ms(v, ms);
            }
        }
    }

    fn sync_points_ms(&self, event: MusicEvent) -> Vec<u32> {
        self.events
            .events
            .get(&event)
            .and_then(|e| e.voices.iter().find(|&&v| self.mixer.is_sounding(v)))
            .map_or_default(|&v| self.mixer.sync_points_ms(v))
    }

    fn set_music_state(&mut self, event: MusicEvent, value: f32) {
        let Some(e) = self.events.events.get_mut(&event) else {
            return;
        };
        e.music_state = value;
        if let Some(&id) = e.voices.first() {
            self.mixer.set_parameter(id, "music_state", value);
        }
    }

    fn set_volume(&mut self, event: MusicEvent, factor: f32) {
        let Some(e) = self.events.events.get_mut(&event) else {
            return;
        };
        e.volume = factor;
        for &v in e.voices.iter().chain(&e.fading) {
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
    fn the_cutscene_switch_ducks_but_the_theme_it_starts_does_not() {
        use crate::audio::mixer::tests::{event_named, test_mixer};
        use std::sync::Arc;

        let mut mixer = test_mixer();
        let trigger = event_named(
            "music_cutscene/cutscene/treachery_revealed_swt",
            &["#music:treachery_revealed,1", "#duck:vfxambient,5000,0,2000,-45"],
        );
        let switch = mixer.play_fev(&trigger, &[], EventOwner::Cutscene, false, |_, _| unreachable!())[0];
        let orders = mixer.take_music_orders();
        assert_eq!(orders.len(), 1);

        crate::audio::mixer::tests::cache_test_sound(&mixer);
        let mut track = mixer.bank.event("fixture/loop").unwrap();
        let cue = &mut Arc::make_mut(&mut track.fev).events[0];
        cue.path = "music/Dwarf_Noble_Origin/treachery_revealed".into();
        cue.event.parameters = event_named(
            &cue.path,
            &["#duck:vfxambient,66,0,2000,-65", "#duck:ambient,66,0,1000,-45"],
        )
        .event()
        .parameters
        .clone();
        mixer.bank.cache_test_project("music", track.fev);
        let mut events = ThemeEvents::default();
        let mut player = ThemePlayer::new(&mut events, &mut mixer);
        assert!(player.load_group("music", "Dwarf_Noble_Origin"));
        let track = player.event(&orders[0].track).unwrap();
        player.start(track);
        assert!(player.state(track).playing);
        assert!(matches!(player.mixer.ducking_events().as_slice(), [(id, _)] if *id == switch));
        player.mixer.stop_event(switch, true);
        assert!(player.mixer.ducking_events().is_empty());
        assert!(player.state(track).playing);
    }

    /// The original FMOD 4.24.24 mixer at music_state 1 multiplies the event and sound
    /// definition gains. A controller volume of 1.0 leaves that product unchanged.
    #[test]
    fn lothering_music_reaches_the_output_with_its_authored_gain_once() {
        use crate::audio::mixer::tests::{front_gains_for_voice, test_mixer};
        let Some(game) = crate::test_support::game() else {
            return;
        };
        let bank = std::sync::Arc::new(crate::audio::soundbank::SoundBank::for_campaign(
            &game,
            "Single Player",
            &[],
        ));
        for (name, db) in [("main", -15.0), ("combat", -3.0)] {
            for volume in [1.0, 0.5] {
                let mut mixer = test_mixer();
                mixer.bank = bank.clone();
                let mut events = ThemeEvents::default();
                let mut player = ThemePlayer::new(&mut events, &mut mixer);
                assert!(player.load_group("music", "Lothering"));
                let cue = player.event(name).unwrap();
                player.set_music_state(cue, 1.0);
                player.start(cue);
                player.set_volume(cue, volume);
                let mut active = player.events.events[&cue]
                    .voices
                    .iter()
                    .copied()
                    .filter(|&id| player.mixer.is_loading(id));
                let id = active.next().unwrap();
                assert!(active.next().is_none());
                let expected = 10.0_f32.powf(db / 20.0) * volume;
                for gain in front_gains_for_voice(mixer, id) {
                    assert!(
                        (gain - expected).abs() < 0.0001,
                        "{name} at {volume}: {gain} vs {expected}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_castle_transition_plays_and_stops_both_layers_together() {
        let Some(game) = crate::test_support::game() else {
            return;
        };
        let mut mixer = crate::audio::mixer::tests::test_mixer();
        mixer.bank = std::sync::Arc::new(crate::audio::soundbank::SoundBank::for_campaign(
            &game,
            "Single Player",
            &[],
        ));
        let mut events = ThemeEvents::default();
        let mut player = ThemePlayer::new(&mut events, &mut mixer);
        assert!(player.load_group("music", "ARL_Emon_castle"));
        let cue = player.event("stingers/to_main").unwrap();
        player.set_paused(cue, true);
        player.start(cue);
        let ids = player.events.events[&cue].voices.clone();
        assert_eq!(ids.len(), 2, "transition and glissando");
        assert!(ids.iter().all(|&id| player.mixer.is_loading(id)));
        assert!(player.state(cue).playing);
        player.stop(cue, false);
        assert!(!player.state(cue).playing);
        assert!(ids.iter().all(|&id| player.mixer.is_stopping(id)));
    }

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

    /// `IsMusicEventPlaying` (0x005BFE60) and `StopMusicEvent` (0x005BFEA0): a live music event fading out keeps
    /// `playing: true` and `channels_active: true` until stopped immediately or faded out, and `stop` clears `paused`.
    #[test]
    fn fading_live_music_stays_playing_and_stop_clears_paused() {
        use crate::audio::mixer::tests::{cache_test_sound, make_voice_live, test_mixer};
        use std::sync::Arc;

        let mut mixer = test_mixer();
        cache_test_sound(&mixer);
        let mut track = mixer.bank.event("fixture/loop").unwrap();
        let cue = &mut Arc::make_mut(&mut track.fev).events[0];
        cue.path = "music/test_theme/main".into();
        cue.event.fade_out_ms = 2000;
        mixer.bank.cache_test_project("music", track.fev);

        let mut events = ThemeEvents::default();
        let mut player = ThemePlayer::new(&mut events, &mut mixer);
        assert!(player.load_group("music", "test_theme"));
        let main = player.event("main").unwrap();
        player.set_paused(main, true);
        player.start(main);
        let id = player.events.events[&main].voices[0];
        make_voice_live(player.mixer, id, 10.0);

        player.stop(main, false);
        assert!(!player.events.events[&main].paused, "stop clears paused flag");
        let fading_state = player.state(main);
        assert!(fading_state.playing, "fading-out live channels stay playing");
        assert!(fading_state.channels_active);

        player.set_volume(main, 0.75);
        assert_eq!(player.mixer.voice_volume(id), Some(0.75));

        player.stop(main, true);
        let stopped_state = player.state(main);
        assert!(!stopped_state.playing);
        assert!(!stopped_state.channels_active);
    }
}
