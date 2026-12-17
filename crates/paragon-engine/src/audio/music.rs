//! The game's music (#30): core's music controller and theme driven once a frame, and the theme's events played by
//! the mixer (the host behind `CMusicThemeContent_FMOD`'s FMOD calls).
//!
//! The rules are core's: the theme by area and the track by mode
//! ([`paragon_core::audio::music_controller::MusicController`]), the crossing between tracks
//! ([`paragon_core::audio::music_theme::Theme`]), the music-state regions
//! ([`paragon_core::audio::music_volume_trigger::MusicRegions`]). What stays here is what needs Bevy or the mixer: the
//! area shown and the controlled creature's place, the messages the rest of the game sends, and the theme's events as
//! voices ([`ThemePlayer`]).
//!
//! An event of the theme's group (`music/Mage Origin/main`) lays its pieces along `music_state` (the tower's at 3, the
//! Fade's at 1; 0 plays nothing): the host plays the piece laid at the value set, and a change of value that moves to
//! another piece fades the old voice out and the new one in. The menu's and the credits' themes are set by name
//! ([`MusicCommand::Theme`]): the pregame mode's enter sets `music/_menu` (0x0064CB50), the credits' start
//! `music/_EndOfGameCredits` and their end `music/_menu` again (0x005BBA20, 0x005BBB00; credits.rs).

use crate::audio::mixer::{Listener, Mixer, VoiceId, VoiceSpec};
use crate::audio::soundbank::{EventRef, parts};
use crate::vector::ToCore;
use bevy::prelude::*;
use paragon_core::audio::event::{MusicOrder, Repeat};
use paragon_core::audio::music_controller::MusicController;
use paragon_core::audio::music_theme::{COMBAT, EventState, MAIN, MusicEvent, MusicHost};
use paragon_core::audio::music_volume_trigger::{MusicRegion, MusicRegions, MusicStateOrder, MusicVolumeTrigger};
use paragon_core::game::party::PartyData;
use paragon_core::world::state::object::place::Place;
use paragon_core::world::state::object_table::Objects;
use std::collections::BTreeMap;

/// What the rest of the game asks of the music.
#[derive(Message, Clone, Debug)]
pub enum MusicCommand {
    /// `SetMusicIntensity` (0x0065D070): the `music_state` now (`MusicController::SetIntensity` with no delay).
    State(i32),
    /// `MusicController::SetTheme` (0x005BB510) by name, as the area's preset is set: `music/_menu`.
    #[cfg_attr(not(feature = "gui"), allow(dead_code))] // the menu's and the credits' (gui_credits.rs)
    Theme(String),
    /// `SetMusicVolumeStateByTag` (488, 0x0065D1B0): the music regions of the tag take the state.
    RegionState { tag: String, state: i32 },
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
    regions: MusicRegions,
    events: ThemeEvents,
    /// The track sounding as the frame's update left it, which the music's ducking events follow the next frame.
    sounding: Option<String>,
}

pub(crate) fn register(app: &mut App) {
    app.init_resource::<Music>().add_message::<MusicCommand>().add_systems(
        Update,
        (area_theme, commands, regions, update)
            .chain()
            .after(crate::audio::gamesound::start_music),
    );
}

impl Music {
    /// The music regions' states as they stand, by the trigger's index among the area's, for a save.
    pub fn saved_regions(&self) -> Vec<(usize, MusicVolumeTrigger)> {
        self.regions.saved()
    }

    /// The track sounding (`main`, `combat`, a scene's), for the music's ducking events (0x005BCCD0).
    pub fn sounding_track(&self) -> Option<&str> {
        self.sounding.as_deref()
    }
}

/// The area shown: the old area's music state goes to 0 (`CCArea::SetSoundsAndMusicActive(false)` from the load's
/// reset: `SetIntensity(0, 0)`, 0x0067C1F6), its music regions are the new area's, and its `MusicPreset` is the theme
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
    music.regions = MusicRegions::new(
        area.triggers
            .iter()
            .enumerate()
            .filter(|(_, t)| t.kind == 5)
            .map(|(index, t)| MusicRegion {
                index,
                tag: t.placed.tag.clone(),
                outline: t.outline.iter().map(|p| p.core()).collect(),
                // A save's trigger holds its delays in seconds already (0x0079AAA0 reads floats); the file's are ms.
                trigger: t.saved_music.map_or_else(
                    || {
                        MusicVolumeTrigger::from_file(
                            t.music.enter_state,
                            t.music.exit_state,
                            t.music.enter_delay_ms,
                            t.music.exit_delay_ms,
                        )
                    },
                    |m| MusicVolumeTrigger {
                        enter_state: m.enter_state.unwrap_or(0),
                        exit_state: m.exit_state.unwrap_or(0),
                        enter_delay_s: m.enter_delay_s.unwrap_or(0.0),
                        exit_delay_s: m.exit_delay_s.unwrap_or(0.0),
                        inside: false,
                    },
                ),
            })
            .collect(),
    );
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
            MusicCommand::State(state) => {
                info!("music: state {state} asked");
                music.controller.set_intensity(MusicStateOrder {
                    state: *state,
                    delay_s: 0.0,
                });
            }
            MusicCommand::RegionState { tag, state } => {
                music.regions.set_state_by_tag(tag, *state, &mut music.controller);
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

/// The controlled creature's crossing of the music regions; each selection set anew leaves the old first creature's and
/// enters the new one's (`CCParty::SetSelection` 0x006368F0, told by core's `SelectionSet` at each call, taken in
/// their order; read every frame, the regions' absence aside, so none waits), at the new one's place in the world,
/// whether the follow has marked it yet or not. Else the controlled creature's drawing's place where it stands this
/// frame, its transforms brought up to date ([`crate::transforms::world_transform`]: this runs in `Update`, before the
/// frame's propagation, where a creature drawn this frame would stand at the origin and leave its region).
fn regions(
    mut music: ResMut<Music>,
    listener: Res<Listener>,
    party: Res<PartyData>,
    objects: Res<Objects>,
    places: Query<&Place>,
    mode: Res<State<paragon_core::gui::GameMode>>,
    player: Query<Entity, With<crate::movement::follow::Controlled>>,
    transforms: bevy::transform::helper::TransformHelper,
    mut sets: MessageReader<paragon_core::game::party::selection::SelectionSet>,
) {
    if music.regions.is_empty() || !listener.placed {
        sets.clear();
        return;
    }
    let mode = *mode.get();
    let music = &mut *music;
    let place = |id: u32| places.get(objects.entity(id)?).ok().map(|c| c.position);
    let drawn = || {
        player
            .single()
            .ok()
            .and_then(|p| crate::transforms::world_transform(&transforms, p))
            .map_or(listener.at, |p| crate::coords::to_game(p.translation()))
            .core()
    };
    let flat = |at: paragon_core::math::Vec3| paragon_core::math::Vec2::new(at.x, at.y);
    let mut switched = false;
    for set in sets.read() {
        let to = place(set.to).or_else(|| place(paragon_core::game::party::selection::controlled(&party)));
        let at = flat(to.unwrap_or_else(drawn));
        music.regions.change_controlled(at, mode, &mut music.controller);
        switched = true;
    }
    if !switched {
        music.regions.cross(flat(drawn()), mode, &mut music.controller);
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
            mixer.stop_event(v);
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

/// A scripted cue can be filed under a neighbouring area's theme. For example,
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
            mixer.stop(v);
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
            if immediate {
                mixer.stop(v);
            } else {
                mixer.stop_event(v);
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

    /// CCParty::SetSelection (0x006368F0) enters and leaves the intermediate creature's
    /// music volume (0x00799380, 0x00799A80) even between two sound updates.
    #[test]
    fn ecs_proof_intermediate_selection_leaves_its_music_volume() {
        use paragon_core::game::party::selection::{SelectionSet, set_selection};
        use paragon_core::math::Vec2;
        use paragon_core::world::state::object::ObjectType;

        let mut app = App::new();
        paragon_core::world::World::install(app.world_mut());
        app.init_resource::<Music>()
            .insert_resource(crate::audio::mixer::tests::test_mixer())
            .insert_resource(Listener {
                placed: true,
                ..default()
            })
            .insert_resource(State::new(paragon_core::gui::GameMode::Explore))
            .init_resource::<Time<crate::frame::Frame>>()
            .add_message::<SelectionSet>()
            .add_message::<MusicCommand>()
            .add_systems(Update, (commands, regions, update).chain());
        app.world_mut().resource_mut::<Music>().regions = MusicRegions::new(vec![MusicRegion {
            index: 0,
            tag: "volume".into(),
            outline: vec![
                Vec2::new(9., 9.),
                Vec2::new(11., 9.),
                Vec2::new(11., 11.),
                Vec2::new(9., 11.),
            ],
            trigger: MusicVolumeTrigger::from_file(7, 3, 0, 0),
        }]);
        app.world_mut().write_message(MusicCommand::Theme("music/test".into()));
        let w = paragon_core::world::World::from_ecs_mut(app.world_mut());
        let hero = w.hero();
        let at = paragon_core::math::Vec3::new(10., 10., 0.);
        let other = w.add(ObjectType::Creature, "inside", "", w.module(), at);
        set_selection(w, hero, false);
        assert!(set_selection(w, other, false));
        assert!(set_selection(w, hero, false));
        app.update();
        let music = app.world().resource::<Music>();
        assert_eq!(music.controller.theme().unwrap().music_state(), 3.0);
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

    /// The music regions of an area made from a whole save holding one music region (class 5) with the given music
    /// fields, as the area shown gives them to the music: the save's load (`overlay_area`) and then `area_theme`.
    fn regions_loaded(music: Option<paragon_formats::save::SavedMusic>) -> Vec<(usize, MusicVolumeTrigger)> {
        use bevy::ecs::system::RunSystemOnce;
        let saved = paragon_formats::save::SavedArea {
            whole: true,
            triggers: vec![paragon_formats::save::SavedTrigger {
                tag: Some("music_region".into()),
                position: Some([10.0, 20.0, 0.0]),
                orientation: Some([0.0, 0.0, 0.0, 1.0]),
                active: Some(true),
                trigger_type: Some(5),
                geometry: vec![[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [0.0, 1.0, 0.0]],
                music,
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut area = crate::world::area::Area::default();
        crate::save::savegame::area_overlay::overlay_area(&mut area, &saved, 1);
        let mut world = World::new();
        world.insert_resource(crate::world::level::AreaToShow(Some(area)));
        world.insert_resource(Music::default());
        world.insert_resource(crate::audio::mixer::tests::test_mixer());
        world.run_system_once(area_theme).expect("the system runs");
        world.resource::<Music>().saved_regions()
    }

    // CCTriggerAudioMusicVolume::LoadFromStruct 0x0079AAA0: 16113 (`PUSH 0x3ef1` at 0x0079AABC) is stored at +0x510,
    // the enter state, 16114 (0x0079AAD5) at +0x514, the exit state, 16115 and 16116 (0x0079AAFA, 0x0079AB1D) the
    // delays as the floats they are, in seconds (`FSTP float` at 0x0079AB0C and 0x0079AB29); each read's default is 0
    // (0x0079AAC3, 0x0079AAE2, `FLDZ` at 0x0079AAEF and 0x0079AB12).
    #[test]
    fn a_saved_music_region_takes_each_field_from_its_own_and_zero_where_the_save_lacks_it() {
        let cases = [
            (
                Some(paragon_formats::save::SavedMusic {
                    enter_state: Some(4),
                    exit_state: Some(2),
                    enter_delay_s: Some(1.5),
                    exit_delay_s: Some(0.000_25),
                }),
                (4, 2, 1.5, 0.000_25),
                "all four",
            ),
            (None, (0, 0, 0.0, 0.0), "none"),
            (
                Some(paragon_formats::save::SavedMusic {
                    exit_state: Some(6),
                    ..Default::default()
                }),
                (0, 6, 0.0, 0.0),
                "the exit state alone",
            ),
        ];
        for (saved, (enter, exit, enter_delay, exit_delay), case) in cases {
            let regions = regions_loaded(saved);
            assert_eq!(regions.len(), 1, "{case}");
            let (index, t) = regions[0];
            assert_eq!(index, 0, "{case}");
            assert_eq!(
                (t.enter_state, t.exit_state, t.enter_delay_s, t.exit_delay_s),
                (enter, exit, enter_delay, exit_delay),
                "{case}"
            );
            // 0x0079AAA0 writes +0x510 to +0x51C and not the inside byte (+0x520).
            assert!(!t.inside, "{case}");
        }
    }
}
