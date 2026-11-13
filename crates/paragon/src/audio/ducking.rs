//! The ducking of the game's sound categories (#30), as the engine does it (DAOLib dev/AUDIO.md, "The ducking events",
//! lib-agent-2's reading of 0x005B9750, 0x005B6270, 0x005BD220 and 0x005BCCD0).
//!
//! A duck is an order in an event's parameter names, `#duck:<category>,<attack ms>,<hold ms>,<release ms>,<dB>`, taken
//! as the event's instance is made; while the event plays its category's gain goes down to 10^(dB/20) over the attack
//! (1 - (1 - G)·t/A), holds there while the event plays and for the hold after it stops, then comes back over the
//! release (G + (1 - G)·t/R); starting the event again (`SoundDuck::OnStart` 0x005B6240) goes back to the attack from 0
//! only from the release or the end: in the attack it goes on, in the hold it holds on from 0. Of several ducks on a
//! category the smallest gain wins (0x005C3A80).
//!
//! The events that duck, here:
//! - the engine's own in `audio_categories/ducking`, by the game mode as it changes (0x005BD220): `OnDeath` from the
//!   death mode's start to its end, `OnCutscene` through a conversation or a cutscene (one for both, running on between
//!   them), by the pause (0x005D6740) `OnGamePause` while paused in explore, combat, death, conversation or cutscene,
//!   `OnGameloading` through a load (the exe asks for `OnGameLoading` through `EventSystem::getEvent`, vtable slot 0x48 called at 0x005C1C9D, the name from FMOD's header order and DAOLib AUDIO.md; FMOD's lookup taken to ignore case, inferred),
//!   and by the music's track as it changes (0x005BCCD0) `OnExploreMusic` from when `main` sounds, `OnCombatMusic`
//!   from when `combat` does, while the music's volume is above silence;
//! - a voice line's own event (`bhm100_jowan/VO/36451_m`'s `#duck:music,500,0,2000,-6`), while its voice plays;
//! - the events played through [`DuckingVoices`] while their voice sounds: the music's stingers, the cutscenes' sound
//!   actions (`arl100cs_sunset`'s own score ducks the music by 60 dB and the ambience by 45), the scripts' PlaySound.
//!
//! A duck reaches its category's direct children too, and one with no category name every category
//! (`paragon_core::audio::duck_gain`, 0x005C3A80).
//!
//! Not done: the duck's pitch (the sixth field, `SetCategory`'s +0x24 and +0x28), the
//! `CategoryDucking` events by their counts (0x005BD486, their map's builder 0x005BCF60 not read), and the ducks of the other events (effects', creatures', ambience's).

use crate::audio::mixer::{Mixer, VoiceId};
use crate::audio::soundbank::EventRef;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::GameMode;

/// One `#duck:` order.
#[derive(Clone, Debug, PartialEq)]
struct Order {
    category: String,
    attack: f32,
    hold: f32,
    release: f32,
    gain: f32,
}

/// The `#duck:` orders of an event's parameters (0x005B9750): the fields ×0.001 to seconds, the dB to a gain by
/// `Audio::DecibelsToGain` (0x005B6110, `paragon_core::audio::decibels_to_gain`).
fn orders(event: &EventRef) -> Vec<Order> {
    event.event().parameters.iter().filter_map(|p| parse(&p.name)).collect()
}

fn parse(name: &str) -> Option<Order> {
    let order = name.strip_prefix("#duck:")?;
    let fields: Vec<&str> = order.split(',').map(str::trim).collect();
    let number = |i: usize| fields.get(i).and_then(|f| f.parse::<f32>().ok());
    let db = number(4)?;
    let gain = paragon_core::audio::decibels_to_gain(db);
    Some(Order {
        category: fields.first()?.to_ascii_lowercase(), // empty: every category (0x005C3A90)
        attack: number(1)? * 0.001,
        hold: number(2)? * 0.001,
        release: number(3)? * 0.001,
        gain,
    })
}

/// A duck's stage (+0x40; the exe's idle stage 0 is not kept: a duck is made and started at once).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    Attack,
    /// Held at the gain; the hold is counted only once the event has stopped.
    Hold,
    Release,
    /// Released (the exe's stage 4): over until the event starts again.
    Finished,
}

/// An order's envelope (0x005B6270).
#[derive(Clone, Debug)]
struct Envelope {
    order: Order,
    stage: Stage,
    /// The stage's timer (+0x34).
    t: f32,
    /// The event has stopped (+0x44): set by `SoundDuck::OnStop` (0x005B6230, called from `SoundEventInstance::OnStop`
    /// at 0x005B9295), cleared by `OnStart`.
    stopped: bool,
    /// The gain it gives now (+0x38).
    gain: f32,
}

impl Envelope {
    fn new(order: Order) -> Self {
        Self {
            order,
            stage: Stage::Attack,
            t: 0.0,
            stopped: false,
            gain: 1.0,
        }
    }

    /// `SoundDuck::OnStart` (0x005B6240): the stopped flag is cleared and the timer zeroed unless it is attacking (0x005B624A); a
    /// release or a finished duck goes to the attack (0x005B6254, 0x005B6258, 0x005B625D), a hold stays a hold.
    fn on_start(&mut self) {
        self.stopped = false;
        if self.stage != Stage::Attack {
            self.t = 0.0;
        }
        self.stage = match self.stage {
            Stage::Attack | Stage::Release | Stage::Finished => Stage::Attack,
            Stage::Hold => Stage::Hold,
        };
    }

    /// Steps it by dt with the event playing or not (not playing: `SoundDuck::OnStop` 0x005B6230 has set the stopped
    /// flag); its gain now, or none once released.
    fn step(&mut self, dt: f32, playing: bool) -> Option<f32> {
        if !playing {
            self.stopped = true;
        }
        self.update(dt);
        (self.stage != Stage::Finished).then_some(self.gain)
    }

    /// `SoundDuck::Update` (0x005B6270): one step of the stage's timer, at most one change of stage, the timer zeroed by
    /// each; true as the release ends.
    /// - the attack (0x005B6327): gain 1 - (1 - G)·t/A; past the attack (t > A, 0x005B6363) it holds at G from 0;
    /// - the hold (0x005B62EE): its timer runs only once the event has stopped; at the hold (t >= H, 0x005B6311) the
    ///   release begins from 0, the gain still G;
    /// - the release (0x005B628A): gain G + (1 - G)·t/R; past the release (t > R, 0x005B62CF) it is over at gain 1
    ///   (0x005B62D8);
    /// - over: nothing.
    fn update(&mut self, dt: f32) -> bool {
        let o = &self.order;
        match self.stage {
            Stage::Attack => {
                self.t += dt;
                self.gain = 1.0 - self.t * (1.0 - o.gain) / o.attack;
                if o.attack < self.t {
                    self.stage = Stage::Hold;
                    self.gain = o.gain;
                    self.t = 0.0;
                }
                false
            }
            Stage::Hold => {
                if self.stopped {
                    self.t += dt;
                    if o.hold <= self.t {
                        self.stage = Stage::Release;
                        self.t = 0.0;
                    }
                }
                false
            }
            Stage::Release => {
                self.t += dt;
                self.gain = o.gain + self.t * (1.0 - o.gain) / o.release;
                if o.release < self.t {
                    self.stage = Stage::Finished;
                    self.gain = 1.0;
                    return true;
                }
                false
            }
            Stage::Finished => false,
        }
    }
}

/// What ducks: an engine event by its path, or a voice of a line or the stinger by its own key.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Source {
    Engine(&'static str),
    /// An instance of an event the manager played (the game modes' and the music's ducking events), by its number in
    /// [`MusicDucks`], and its path.
    Music(u32, &'static str),
    Voice(Entity),
    Event(VoiceId),
}

/// The voices whose events' `#duck:` orders duck while they sound, one voice for each event played: given by who plays
/// them, dropped here as they end.
#[derive(Resource, Default)]
pub struct DuckingVoices(Vec<(VoiceId, EventRef)>);

impl DuckingVoices {
    /// The event played on these voices (its first stands for it), if it has a `#duck:` order.
    pub fn push(&mut self, voices: &[VoiceId], event: &EventRef) {
        if let Some(&v) = voices.first()
            && event.event().parameters.iter().any(|p| p.name.starts_with("#duck:"))
        {
            self.0.push((v, event.clone()));
        }
    }
}

/// The ducks running, by their source, each with its envelopes.
#[derive(Resource, Default)]
pub struct Ducking {
    running: HashMap<Source, (bool, Vec<Envelope>)>,
    music: MusicDucks,
    /// The mode `update_ducking` last ran with (+0x60, the manager's mode before this frame's: 0x005BD8C5); before any, the
    /// mode the mixer's own starts at.
    last_mode: GameMode,
}

pub struct DuckingPlugin;

impl Plugin for DuckingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Ducking>()
            .init_resource::<DuckingVoices>()
            .add_systems(Update, duck.after(crate::audio::music::MusicSystems));
    }
}

/// The explore music's ducking event (the string at 0x00AFEDB8).
const ON_EXPLORE_MUSIC: &str = "audio_categories/ducking/OnExploreMusic";
/// The combat music's ducking event (the string at 0x00AFEE08).
const ON_COMBAT_MUSIC: &str = "audio_categories/ducking/OnCombatMusic";
/// The explore track's name (the string at 0x00AFEBD8).
const MAIN_TRACK: &str = "main";
/// The combat track's name (the string at 0x00AFED3C).
const COMBAT_TRACK: &str = "combat";

/// The music controller's ducking: the track it last saw sounding (+0x93 whether a theme played, +0x00 its track's name)
/// and the instances of the ducking events playing, each by its own number: the music's own, and the game modes'
/// ([`Ducking::update_ducking`]), which the manager plays and stops the same way.
#[derive(Default, Debug)]
struct MusicDucks {
    track: Option<String>,
    instances: Vec<(u32, &'static str)>,
    next: u32,
}

impl MusicDucks {
    /// `MusicController::UpdateDucks` (0x005BCCD0): nothing unless the track sounding, or whether one does, has changed
    /// (0x005BCD2F, 0x005BCD3E). Then with `main` sounding `OnExploreMusic` plays and `OnCombatMusic` stops, with `combat`
    /// the other way round, but only while the music's options gain (+0x84) is above 0 (0x005BCD69, 0x005BCDE9): at or
    /// below it neither changes. With another track, or none sounding, both stop. The track is kept either way (0x005BCF19).
    fn update_ducks(&mut self, track: Option<&str>, music_gain: f32) {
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
    fn play_sound(&mut self, path: &'static str) {
        self.instances.push((self.next, path));
        self.next += 1;
    }

    /// `ForScript_StopSound` (0x005BA100): every instance of the event stops.
    fn stop_sound(&mut self, path: &str) {
        self.instances.retain(|&(_, p)| p != path);
    }

    /// The paths of the instances playing, in the order they were played.
    fn playing(&self) -> Vec<&'static str> {
        self.instances.iter().map(|&(_, p)| p).collect()
    }
}

/// The event played through the death mode (the string at 0x00AFEFB0).
const ON_DEATH: &str = "audio_categories/ducking/OnDeath";
/// The event played through a conversation and a cutscene, one for both (the string at 0x00AFEFF8).
const ON_CUTSCENE: &str = "audio_categories/ducking/OnCutscene";
/// The event played through a load (the string at 0x00AFEF60, `OnGameLoading`; here in the bank's own spelling, see the
/// module's note).
const ON_GAME_LOADING: &str = "audio_categories/ducking/OnGameloading";

impl Ducking {
    /// `SoundManager::UpdateDucking` (0x005BD220), with the frame's mode (+0x5C), the music's track sounding and its options
    /// gain. Only as the mode changes from the last frame's (+0x60, 0x005BD265):
    /// - the mode entered plays its event (the table at 0x005BD618): `OnDeath` for death (2, 0x005BD30D), `OnCutscene` for a
    ///   conversation (4) unless it comes from a cutscene (0x005BD286) and for a cutscene (5) unless it comes from a
    ///   conversation (0x005BD2CB), `OnGameLoading` for a load (9, 0x005BD33E); no other mode has one;
    /// - then the mode left stops its own (the table at 0x005BD638): `OnDeath` (0x005BD3FF), `OnCutscene` unless the other
    ///   of the two is entered (0x005BD39C, 0x005BD3CF), `OnGameLoading` (0x005BD433).
    ///
    /// A play is a new instance with its own ducks (`ForScript_PlaySound` 0x005BC7F0), a stop ends every instance of the
    /// event (`ForScript_StopSound` 0x005BA100), whose ducks then hold and release on their own. Then, every frame, the
    /// music's ducks ([`MusicDucks::update_ducks`], 0x005BD481). The rest of the frame is [`Ducking::step`].
    ///
    /// Left: the `CategoryDucking` events (0x005BD486..0x005BD52C), each of the map at +0xF4 started while its count is
    /// above 0 and stopped otherwise. The map is built by 0x005BCF60, which has not been read: which categories it holds and
    /// which event each owns are not known, and nothing here counts a category's instances yet.
    fn update_ducking(&mut self, mode: GameMode, track: Option<&str>, music_gain: f32) {
        let last = std::mem::replace(&mut self.last_mode, mode);
        if last != mode {
            let entered = match mode {
                GameMode::Dead => Some(ON_DEATH),
                GameMode::Dialog if last != GameMode::Cutscene => Some(ON_CUTSCENE),
                GameMode::Cutscene if last != GameMode::Dialog => Some(ON_CUTSCENE),
                GameMode::Loading => Some(ON_GAME_LOADING),
                _ => None,
            };
            if let Some(path) = entered {
                self.music.play_sound(path);
            }
            let left = match last {
                GameMode::Dead => Some(ON_DEATH),
                GameMode::Dialog if mode != GameMode::Cutscene => Some(ON_CUTSCENE),
                GameMode::Cutscene if mode != GameMode::Dialog => Some(ON_CUTSCENE),
                GameMode::Loading => Some(ON_GAME_LOADING),
                _ => None,
            };
            if let Some(path) = left {
                self.music.stop_sound(path);
            }
        }
        self.music.update_ducks(track, music_gain);
    }

    /// The end of `SoundManager::UpdateDucking` (0x005BD52E..0x005BD5D2): every category's duck back to 1 (`SetCategory` of
    /// the empty name with gain 1, 0x005BD56C), then each instance's ducks updated by dt
    /// (`SoundEventInstance::UpdateDucks` 0x005B90E0, called at 0x005BD5C8), the sources in `on` playing and the others
    /// stopped; of several ducks on a category the smallest gain wins (0x005C3A80). The frame's gains by category.
    fn step(&mut self, on: &[Source], dt: f32) -> std::collections::HashMap<String, f32> {
        let mut gains: std::collections::HashMap<String, f32> = std::collections::HashMap::new();
        self.running.retain(|source, (playing, envelopes)| {
            *playing = on.contains(source);
            let still = *playing;
            // A released duck stays (its stage 4) for the event's next start to revive.
            for e in envelopes.iter_mut() {
                if let Some(g) = e.step(dt, still) {
                    let slot = gains.entry(e.order.category.clone()).or_insert(1.0);
                    *slot = slot.min(g);
                }
            }
            still || envelopes.iter().any(|e| e.stage != Stage::Finished)
        });
        gains
    }
}

/// The pause's ducking event (`CClientExoApp::SetPaused` 0x005D6740): `OnGamePause` while paused in explore, combat, death,
/// conversation or cutscene. The game modes' own are [`Ducking::update_ducking`]'s.
fn engine_events(mode: GameMode, paused: bool) -> Vec<&'static str> {
    let mut on = Vec::new();
    if paused
        && matches!(
            mode,
            GameMode::Explore | GameMode::Combat | GameMode::Dead | GameMode::Dialog | GameMode::Cutscene
        )
    {
        on.push("audio_categories/ducking/OnGamePause");
    }
    on
}

#[allow(clippy::too_many_arguments)]
fn duck(
    time: Res<Time<Real>>,
    virtual_time: Res<Time<Virtual>>,
    world: Res<crate::scripting::ScriptWorld>,
    music: Res<crate::audio::music::Music>,
    voices: Query<(Entity, &crate::audio::SpokenClip)>,
    mut played: ResMut<DuckingVoices>,
    mut ducking: ResMut<Ducking>,
    mut mixer: ResMut<Mixer>,
    volumes: Res<crate::audio::mixer::Volumes>,
) {
    let _phase = daolib_sys::profile::phase("sys ducking::duck");
    let dt = time.delta_secs();
    let mode = world.0.interface.game_mode;
    let mut on: Vec<(Source, Option<EventRef>)> = Vec::new();
    for path in engine_events(mode, virtual_time.is_paused()) {
        on.push((Source::Engine(path), None));
    }
    ducking.update_ducking(mixer.mode, music.sounding_track(&mixer), volumes.music);
    for &(id, path) in &ducking.music.instances {
        on.push((Source::Music(id, path), None));
    }
    for (entity, clip) in &voices {
        let source = Source::Voice(entity);
        // A line's own event (`<bank>/VO/<strref>_m`), looked up once, as it starts.
        let event = if ducking.running.contains_key(&source) {
            None
        } else {
            clip.0
                .trim_end_matches(".wav")
                .split_once('/')
                .and_then(|(bank, line)| mixer.bank.event(&format!("{bank}/VO/{line}")))
        };
        on.push((source, event));
    }
    played.0.retain(|(v, _)| mixer.alive(*v));
    for (v, event) in &played.0 {
        on.push((Source::Event(*v), Some(event.clone())));
    }
    for (source, event) in &on {
        if ducking.running.get(source).is_some_and(|(playing, _)| *playing) {
            continue;
        }
        // Started (again): its orders from its event, the attack from 0 (0x005B9170 → 0x005B6240).
        let event = event.clone().or_else(|| match source {
            Source::Engine(path) | Source::Music(_, path) => mixer.bank.event(path),
            _ => None,
        });
        // A duck the event already made is restarted by `OnStart`; the orders are made as the instance is.
        let envelopes: Vec<Envelope> = match (event, ducking.running.remove(source)) {
            (_, Some((_, mut old))) if !old.is_empty() => {
                old.iter_mut().for_each(Envelope::on_start);
                old
            }
            (Some(e), _) => orders(&e).into_iter().map(Envelope::new).collect(),
            _ => Vec::new(),
        };
        if !envelopes.is_empty() {
            debug!("ducking: {source:?} on, {} orders", envelopes.len());
        }
        ducking.running.insert(source.clone(), (true, envelopes));
    }
    let on: Vec<Source> = on.into_iter().map(|(s, _)| s).collect();
    mixer.ducks = ducking.step(&on, dt);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_order_reads_as_the_engine_parses_it() {
        let o = parse("#duck:music, 1000,0,2000,-6").unwrap();
        assert_eq!(o.category, "music");
        assert!((o.attack - 1.0).abs() < 1e-6 && o.hold == 0.0 && (o.release - 2.0).abs() < 1e-6);
        assert!((o.gain - 0.501_187).abs() < 1e-4);
        assert_eq!(parse("#duck:ambient,500,0,1000,-60").unwrap().gain, 0.0);
        assert_eq!(parse("#duck:ambient,500,0,1000,0").unwrap().gain, 1.0);
        // A positive dB is capped at 1 by DecibelsToGain (0x005B6110): a duck never boosts.
        assert_eq!(parse("#duck:ambient,500,0,1000,6").unwrap().gain, 1.0);
        assert!(parse("#music:bhm_mage_end").is_none());
    }

    /// An envelope of attack A, hold H, release R (seconds) down to gain G.
    fn envelope(attack: f32, hold: f32, release: f32, gain: f32) -> Envelope {
        Envelope::new(Order {
            category: "music".into(),
            attack,
            hold,
            release,
            gain,
        })
    }

    /// An envelope taken to its release's start (timer 0) by its own updates.
    fn released(attack: f32, hold: f32, release: f32, gain: f32) -> Envelope {
        let mut e = envelope(attack, hold, release, gain);
        e.step(attack + 1.0, false);
        e.step(hold + 1.0, false);
        assert_eq!((e.stage, e.t), (Stage::Release, 0.0));
        e
    }

    // 0x005B6327..0x005B634D: t += dt, gain = 1 - t·(1 - G)/A.
    #[test]
    fn the_attack_lowers_the_gain_from_1_by_its_timer() {
        let mut e = envelope(1.0, 0.5, 2.0, 0.5);
        assert_eq!(e.step(0.25, true), Some(0.875));
        assert_eq!(e.step(0.25, true), Some(0.75));
        assert_eq!((e.stage, e.t), (Stage::Attack, 0.5));
    }

    // 0x005B635F..0x005B6366: the attack ends only when the timer is strictly past it.
    #[test]
    fn the_attack_ends_only_strictly_past_its_length() {
        let mut e = envelope(1.0, 0.5, 2.0, 0.5);
        assert_eq!(e.step(1.0, true), Some(0.5));
        assert_eq!((e.stage, e.t), (Stage::Attack, 1.0));
        e.step(0.25, true);
        assert_eq!(e.stage, Stage::Hold);
    }

    // 0x005B6368..0x005B6380: into the hold at exactly G, the timer zeroed, nothing carried over, no further stage.
    #[test]
    fn the_attack_ends_into_the_hold_at_the_gain_from_0() {
        let mut e = envelope(1.0, 0.0, 2.0, 0.5);
        e.stopped = true;
        // Far past the attack and a zero hold: still only the hold on this update.
        assert!(!e.update(5.0));
        assert_eq!((e.stage, e.t, e.gain), (Stage::Hold, 0.0, 0.5));
    }

    // 0x005B62EE..0x005B62F2: with the stopped flag clear the hold does nothing.
    #[test]
    fn the_hold_waits_while_the_event_plays() {
        let mut e = envelope(1.0, 0.5, 2.0, 0.5);
        e.step(2.0, true);
        for _ in 0..4 {
            assert_eq!(e.step(10.0, true), Some(0.5));
        }
        assert_eq!((e.stage, e.t), (Stage::Hold, 0.0));
    }

    // 0x005B62F8..0x005B6322: stopped, the hold counts; at t >= H (equality too) the release begins from 0, gain still G.
    #[test]
    fn the_hold_counts_once_stopped_and_releases_at_its_length() {
        let mut e = envelope(1.0, 0.5, 2.0, 0.5);
        e.step(2.0, true);
        assert_eq!(e.step(0.25, false), Some(0.5));
        assert_eq!((e.stage, e.t), (Stage::Hold, 0.25));
        assert_eq!(e.step(0.25, false), Some(0.5));
        assert_eq!((e.stage, e.t), (Stage::Release, 0.0));
    }

    // 0x005B6327 reads no stopped flag: a stop in the attack lets it end, then the hold counts from 0.
    #[test]
    fn a_stop_in_the_attack_does_not_cut_it_short() {
        let mut e = envelope(1.0, 0.5, 2.0, 0.5);
        assert_eq!(e.step(0.5, false), Some(0.75));
        assert_eq!(e.stage, Stage::Attack);
        assert_eq!(e.step(0.75, false), Some(0.5));
        assert_eq!((e.stage, e.t), (Stage::Hold, 0.0));
        e.step(0.25, false);
        assert_eq!((e.stage, e.t), (Stage::Hold, 0.25));
        e.step(0.25, false);
        assert_eq!(e.stage, Stage::Release);
    }

    // 0x005B628A..0x005B62B5: t += dt, gain = G + t·(1 - G)/R.
    #[test]
    fn the_release_raises_the_gain_from_g_by_its_timer() {
        let mut e = released(1.0, 0.5, 2.0, 0.5);
        assert_eq!(e.step(0.5, false), Some(0.625));
        assert_eq!(e.step(1.0, false), Some(0.875));
        assert_eq!((e.stage, e.t), (Stage::Release, 1.5));
    }

    // 0x005B62C5..0x005B62EB: over only strictly past the release, at gain 1, and that update alone returns true.
    #[test]
    fn the_release_ends_strictly_past_its_length_at_gain_1_returning_true() {
        let mut e = released(1.0, 0.5, 2.0, 0.5);
        assert!(!e.update(2.0));
        assert_eq!((e.stage, e.gain), (Stage::Release, 1.0));
        assert!(e.update(0.25));
        assert_eq!((e.stage, e.gain), (Stage::Finished, 1.0));
        assert_eq!(e.step(0.0, false), None);
    }

    // 0x005B6322, 0x005B6380: the attack's and the hold's ends, and every other update, return false.
    #[test]
    fn only_the_release_end_returns_true() {
        let mut e = envelope(1.0, 0.5, 2.0, 0.5);
        e.stopped = true;
        assert!(!e.update(0.5));
        assert!(!e.update(1.0)); // into the hold
        assert_eq!(e.stage, Stage::Hold);
        assert!(!e.update(0.25));
        assert!(!e.update(0.25)); // into the release
        assert_eq!(e.stage, Stage::Release);
        assert!(!e.update(1.0));
        assert!(e.update(1.5));
    }

    // 0x005B6284 → 0x005B6380: a finished duck does nothing.
    #[test]
    fn a_finished_duck_does_nothing() {
        let mut e = released(1.0, 0.5, 2.0, 0.5);
        assert!(e.update(3.0));
        let t = e.t;
        for _ in 0..3 {
            assert!(!e.update(5.0));
            assert_eq!((e.stage, e.t, e.gain), (Stage::Finished, t, 1.0));
            assert_eq!(e.step(5.0, false), None);
        }
    }

    // 0x005B6363 (t > A), 0x005B6311 (t >= H), 0x005B62CF (t > R) with zero lengths.
    #[test]
    fn zero_lengths_pass_on_the_next_update() {
        let mut e = envelope(0.0, 0.0, 0.0, 0.5);
        assert_eq!(e.step(0.01, true), Some(0.5));
        assert_eq!(e.stage, Stage::Hold);
        // A zero hold: the stopped update with dt 0 starts the release.
        assert_eq!(e.step(0.0, false), Some(0.5));
        assert_eq!(e.stage, Stage::Release);
        assert!(e.update(0.01));
        assert_eq!(e.stage, Stage::Finished);
    }

    // OnStart 0x005B6240 then Update: from the release or the end the attack runs again from 0.
    #[test]
    fn a_restart_from_the_release_attacks_again_from_1() {
        let mut e = released(1.0, 0.5, 2.0, 0.5);
        e.step(1.0, false);
        e.on_start();
        assert_eq!(e.step(0.5, true), Some(0.75));
        assert_eq!((e.stage, e.t, e.stopped), (Stage::Attack, 0.5, false));
        // Finished, then started: the same.
        let mut e = released(1.0, 0.5, 2.0, 0.5);
        e.step(3.0, false);
        assert_eq!(e.stage, Stage::Finished);
        e.on_start();
        assert_eq!(e.step(0.5, true), Some(0.75));
    }

    // SoundDuck::OnStart 0x005B6240: 0x005B624A the timer is kept in the attack and zeroed otherwise; 0x005B6254 a release,
    // 0x005B6258 an idle and 0x005B625D a finished duck go to the attack; a hold stays a hold.
    #[test]
    fn a_restart_goes_back_to_the_attack_only_from_the_release_or_the_end() {
        let mut e = Envelope::new(parse("#duck:music,1000,500,1000,-60").unwrap());
        // In the attack: the timer and the level go on.
        e.step(0.5, true);
        e.on_start();
        assert_eq!((e.stage, e.t), (Stage::Attack, 0.5));
        assert!((e.step(0.0, true).unwrap() - 0.5).abs() < 1e-5);
        // In the hold: held at the ducked level, the timer zeroed, not back up to 1.
        e.step(1.0, true);
        assert_eq!(e.stage, Stage::Hold);
        e.step(0.25, true);
        e.on_start();
        assert_eq!((e.stage, e.t), (Stage::Hold, 0.0));
        assert_eq!(e.step(0.0, true), Some(0.0));
        // In the hold after it stopped (the stopped flag set): the flag is cleared, so it holds while the event plays.
        e.step(0.25, false);
        assert!(e.stage == Stage::Hold && e.stopped);
        e.on_start();
        assert_eq!((e.stage, e.t), (Stage::Hold, 0.0));
        // In the release: the timer is zeroed and the attack begins again.
        e.step(0.0, false);
        e.step(0.6, false);
        assert_eq!(e.stage, Stage::Release);
        e.on_start();
        assert_eq!((e.stage, e.t), (Stage::Attack, 0.0));
        // Finished: the attack again (the attack, the hold and the release each take an update).
        e.step(10.0, false);
        e.step(10.0, false);
        assert_eq!(e.step(10.0, false), None);
        assert_eq!(e.stage, Stage::Finished);
        e.on_start();
        assert_eq!((e.stage, e.t), (Stage::Attack, 0.0));
    }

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

    /// The ducking after these modes, one frame each, no music sounding.
    fn ducking_after(modes: &[GameMode]) -> Ducking {
        let mut d = Ducking::default();
        for &mode in modes {
            d.update_ducking(mode, None, 1.0);
        }
        d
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

    // 0x005BD30D plays OnDeath entering mode 2, 0x005BD3FF stops it leaving.
    #[test]
    fn death_plays_on_death_and_leaving_it_stops_it() {
        let mut d = ducking_after(&[GameMode::Combat, GameMode::Dead]);
        assert_eq!(d.music.playing(), vec![ON_DEATH]);
        d.update_ducking(GameMode::Explore, None, 1.0);
        assert!(d.music.playing().is_empty());
    }

    // 0x005BD286, 0x005BD2CB play OnCutscene entering 4 or 5; 0x005BD39C, 0x005BD3CF stop it leaving them.
    #[test]
    fn a_conversation_or_a_cutscene_plays_on_cutscene_and_leaving_stops_it() {
        for mode in [GameMode::Dialog, GameMode::Cutscene] {
            let mut d = ducking_after(&[mode]);
            assert_eq!(d.music.playing(), vec![ON_CUTSCENE], "{mode:?}");
            d.update_ducking(GameMode::Explore, None, 1.0);
            assert!(d.music.playing().is_empty(), "{mode:?}");
        }
    }

    // 0x005BD288, 0x005BD2CD, 0x005BD39F, 0x005BD3D2: between a conversation and a cutscene OnCutscene is neither played nor
    // stopped: the same instance runs on, either way.
    #[test]
    fn on_cutscene_runs_on_between_a_conversation_and_a_cutscene() {
        let mut d = ducking_after(&[GameMode::Dialog]);
        let first = d.music.instances.clone();
        d.update_ducking(GameMode::Cutscene, None, 1.0);
        assert_eq!(d.music.instances, first);
        d.update_ducking(GameMode::Dialog, None, 1.0);
        assert_eq!(d.music.instances, first);
        d.update_ducking(GameMode::Combat, None, 1.0);
        assert!(d.music.playing().is_empty());
    }

    // 0x005BD33E plays OnGameLoading entering 9, 0x005BD433 stops it leaving.
    #[test]
    fn loading_plays_on_game_loading_and_leaving_it_stops_it() {
        let mut d = ducking_after(&[GameMode::Loading]);
        assert_eq!(d.music.playing(), vec![ON_GAME_LOADING]);
        d.update_ducking(GameMode::Explore, None, 1.0);
        assert!(d.music.playing().is_empty());
    }

    // The jump tables at 0x005BD618 and 0x005BD638, and 0x005BD279, 0x005BD38F for modes outside 2..9: no other mode has one.
    #[test]
    fn no_other_mode_has_a_ducking_event() {
        let others = [
            GameMode::Invalid,
            GameMode::Explore,
            GameMode::Combat,
            GameMode::Gui,
            GameMode::FlyCam,
            GameMode::Fixed,
            GameMode::Pregame,
            GameMode::Movie,
            GameMode::CharGen,
            GameMode::PartyPicker,
        ];
        let mut d = Ducking::default();
        for mode in others.into_iter().chain(others.into_iter().rev()) {
            d.update_ducking(mode, None, 1.0);
            assert!(d.music.playing().is_empty(), "{mode:?}");
        }
    }

    // 0x005BD27F then 0x005BD395 in the one call: the mode entered plays its own and the mode left stops its own.
    #[test]
    fn a_change_between_two_modes_with_events_plays_one_and_stops_the_other() {
        let d = ducking_after(&[GameMode::Dead, GameMode::Loading]);
        assert_eq!(d.music.playing(), vec![ON_GAME_LOADING]);
        let d = ducking_after(&[GameMode::Loading, GameMode::Cutscene]);
        assert_eq!(d.music.playing(), vec![ON_CUTSCENE]);
        let d = ducking_after(&[GameMode::Dialog, GameMode::Dead]);
        assert_eq!(d.music.playing(), vec![ON_DEATH]);
    }

    // ForScript_PlaySound 0x005BC7F0 makes a new instance at each entry, its ducks its own: the earlier instance's, stopped
    // by ForScript_StopSound 0x005BA100, release on beside the new one's attack, not restarted by it.
    #[test]
    fn a_mode_entered_again_plays_a_new_instance_beside_the_old_ones_release() {
        let mut d = ducking_after(&[GameMode::Dead]);
        let (first, path) = d.music.instances[0];
        d.update_ducking(GameMode::Explore, None, 1.0);
        d.update_ducking(GameMode::Dead, None, 1.0);
        assert_eq!(d.music.playing(), vec![ON_DEATH]);
        let (second, _) = d.music.instances[0];
        assert_ne!(second, first);
        // The old instance's duck in its release, the new one's fresh.
        let (old, new) = (Source::Music(first, path), Source::Music(second, path));
        d.running.insert(old, (false, vec![released(1.0, 0.0, 2.0, 0.5)]));
        d.running
            .insert(new.clone(), (true, vec![envelope(1.0, 0.0, 2.0, 0.0)]));
        // Release 0.5 + 0.5·0.5/2 = 0.625; attack 1 - 0.5·1/1 = 0.5: each on its own timer, the smaller heard.
        let gains = d.step(std::slice::from_ref(&new), 0.5);
        assert_eq!(gains.get("music"), Some(&0.5));
        // 0.75 s on: the release at 0.5 + 1.25·0.5/2 = 0.8125, still running; the attack is over, held at 0.
        let gains = d.step(&[new], 0.75);
        assert_eq!(gains.get("music"), Some(&0.0));
        assert_eq!(d.running.len(), 2);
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

    // 0x005BD52E..0x005BD5D2: every category back to 1, then each instance's ducks updated by dt, the smallest winning; a
    // category whose ducks are all over has none, so it is back at 1.
    #[test]
    fn each_frame_the_gains_come_only_from_the_ducks_stepped() {
        let mut d = Ducking::default();
        let (a, b) = (Source::Music(0, ON_DEATH), Source::Music(1, ON_CUTSCENE));
        d.running.insert(a.clone(), (true, vec![envelope(1.0, 0.0, 1.0, 0.5)]));
        d.running.insert(b.clone(), (true, vec![envelope(1.0, 0.0, 1.0, 0.0)]));
        let gains = d.step(&[a, b], 0.5);
        assert_eq!(gains.get("music"), Some(&0.5), "the smaller of 0.75 and 0.5");
        // Both stopped: past the attack, through the hold, into the release, past it.
        d.step(&[], 1.0);
        d.step(&[], 0.0);
        d.step(&[], 0.0);
        let gains = d.step(&[], 2.0);
        assert_eq!(gains.get("music"), None);
        assert!(d.running.is_empty());
    }

    // `CClientExoApp::SetPaused` 0x005D6740's event, not the modes': those are `update_ducking`'s.
    #[test]
    fn the_modes_choose_the_engine_events() {
        assert!(engine_events(GameMode::Dialog, false).is_empty());
        assert!(engine_events(GameMode::Explore, true).contains(&"audio_categories/ducking/OnGamePause"));
        assert!(engine_events(GameMode::Gui, true).is_empty());
        assert!(engine_events(GameMode::Combat, false).is_empty());
    }
}
