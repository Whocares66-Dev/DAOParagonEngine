//! The voices of the game's sound (#30), apart from conversation voice (audio.rs): a voice is a
//! wave of a bank, loaded in the background, played with a gain Paragon sets every frame (fades,
//! distance to the listener, pan), looped or once, from a point in the wave.
//!
//! Library: Bevy's own audio (bevy_audio over rodio and cpal), as for the voices. What FMOD gave
//! the game beyond a sink per sound (a voice's volume, fades, 3-D, the music's markers) is done
//! here, in the voice's source: [`ClipDecoder`] reads two atomics Paragon writes each frame (the
//! left and right gains), smoothing them over 15 ms, so a fade or a pan never clicks and rodio's
//! spatial sink (which attenuates by inverse square, not by FMOD's rolloff or a project's envelope
//! over distance) is not used. A mixer crate (kira) would add buses and effects; what the game
//! needs of them (ducking is ducking.rs's), and the voice's gain is the
//! one place they will go.
//!
//! The state of every voice is in [`Mixer`], not in components, so a voice's owner (the music, an
//! ambient sound) asks it by the id `play` gave: whether it still sounds, where it is. A voice's
//! time is Paragon's clock (the frames' `dt`), not the sink's, so a machine without an audio
//! device runs the music and the ambience as one with.
//!
//! The listener is where the game puts FMOD's (DAOLib dev/AUDIO.md, "The listener"): between the
//! controlled creature and the camera, 0.17 of the way to the camera (sound_settings row 17).

use crate::audio::audio_device::AddDeviceAudio;
use crate::audio::occlusion::OcclusionState;
use crate::audio::soundbank::{PcmData, SoundBank, Wave};
use bevy::audio::{ChannelCount, Decodable, SampleRate, Source};
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, futures_lite::future};
use daolib_sys::FevEnvelope;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

/// The gains a voice's source reads each few hundred samples.
#[derive(Debug, Default)]
pub struct Controls {
    gain: [AtomicU32; 2],
}

impl Controls {
    fn set(&self, left: f32, right: f32) {
        self.gain[0].store(left.to_bits(), Ordering::Relaxed);
        self.gain[1].store(right.to_bits(), Ordering::Relaxed);
    }

    fn get(&self) -> [f32; 2] {
        [
            f32::from_bits(self.gain[0].load(Ordering::Relaxed)),
            f32::from_bits(self.gain[1].load(Ordering::Relaxed)),
        ]
    }
}

/// A wave to play: the asset a voice's entity carries.
#[derive(Asset, TypePath, Clone)]
pub struct Clip {
    pcm: Arc<PcmData>,
    controls: Arc<Controls>,
    /// Where in the wave it starts, in frames, and the silence before it (to start on a marker).
    start: usize,
    lead: usize,
    looping: bool,
}

/// [`Clip`] played: stereo out of any channels, each side times its gain.
pub struct ClipDecoder {
    clip: Clip,
    frame: usize,
    lead: usize,
    phase: u8,
    pair: [f32; 2],
    current: [f32; 2],
    target: [f32; 2],
    since: u32,
    ramp: f32,
}

impl ClipDecoder {
    fn new(clip: &Clip) -> Self {
        let ramp = 1.0 / (clip.pcm.rate.max(1) as f32 * 0.015);
        let target = clip.controls.get();
        Self {
            clip: clip.clone(),
            frame: clip.start,
            lead: clip.lead,
            phase: 0,
            pair: [0.0; 2],
            current: target,
            target,
            since: 0,
            ramp,
        }
    }

    fn next_pair(&mut self) -> Option<[f32; 2]> {
        if self.lead > 0 {
            self.lead -= 1;
            return Some([0.0; 2]);
        }
        let frames = self.clip.pcm.frames();
        if frames == 0 {
            return None;
        }
        if self.frame >= frames {
            if !self.clip.looping {
                return None;
            }
            self.frame = 0;
        }
        let ch = usize::from(self.clip.pcm.channels.max(1));
        let at = self.frame * ch;
        let s = &self.clip.pcm.samples;
        let scale = 1.0 / f32::from(i16::MAX);
        let left = f32::from(s[at]) * scale;
        let right = if ch > 1 { f32::from(s[at + 1]) * scale } else { left };
        self.frame += 1;
        Some([left, right])
    }
}

impl Iterator for ClipDecoder {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.phase == 0 {
            self.pair = self.next_pair()?;
            if self.since == 0 {
                self.target = self.clip.controls.get();
            }
            self.since = (self.since + 1) % 256;
            for i in 0..2 {
                self.current[i] += (self.target[i] - self.current[i]) * self.ramp.min(1.0);
            }
        }
        let side = usize::from(self.phase);
        self.phase = 1 - self.phase;
        Some(self.pair[side] * self.current[side])
    }
}

impl Source for ClipDecoder {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        ChannelCount::new(2).unwrap_or(ChannelCount::MIN)
    }

    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(self.clip.pcm.rate.max(1)).unwrap_or(SampleRate::MIN)
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

impl Decodable for Clip {
    type Decoder = ClipDecoder;

    fn decoder(&self) -> ClipDecoder {
        ClipDecoder::new(self)
    }
}

/// Where a voice is heard from (the game's space, Z up), with the distances FMOD rolls it off by.
#[derive(Clone, Debug)]
pub struct Spatial {
    pub at: Vec3,
    pub min: f32,
    pub max: f32,
    /// The event's own curve of volume over distance (x the distance over `max`); FMOD's
    /// rolloff (1 within `min`, `min` over the distance beyond) where it has none.
    pub envelope: Option<FevEnvelope>,
    /// Whether the occlusion test applies (the instance's +0xBD: a sound object's `Occludable`; set for every event but
    /// the conversation and narration voices, which `Load` 0x005BAB98 clears).
    pub occludable: bool,
}

/// What to play.
#[derive(Clone, Debug)]
pub struct VoiceSpec {
    /// The event or file it is for, for the log.
    pub label: String,
    pub wave: Wave,
    pub gain: f32,
    /// Octaves.
    pub pitch: f32,
    pub looping: bool,
    pub fade_in: f32,
    /// Where in the wave it starts, in seconds, and the silence before it.
    pub start: f32,
    pub lead: f32,
    pub spatial: Option<Spatial>,
    /// Starts on a marker of another voice's timeline (the music's switch from `main` to `combat`):
    /// where that voice will be 0.4 s on, snapped forward to a sync point of this wave within 15 s,
    /// with the silence until the other voice gets there.
    pub sync: Option<VoiceId>,
    /// A music voice: the music volume's, not the effects'.
    pub music: bool,
    /// The FMOD category of its event, lower case (`music`, `ambient`, `footsteps`), whose duck it takes.
    pub category: String,
    /// The event's fade-out in seconds, which stopping it runs (`Event::stop(e, false)`); at least 34 ms (`Load`
    /// 0x005BAB36 raises every event's to it, `sound_settings` row 5).
    pub fade_out: f32,
}

impl VoiceSpec {
    pub fn new(label: impl Into<String>, wave: Wave, gain: f32) -> Self {
        Self {
            label: label.into(),
            wave,
            gain,
            pitch: 0.0,
            looping: false,
            fade_in: 0.0,
            start: 0.0,
            lead: 0.0,
            spatial: None,
            sync: None,
            music: false,
            category: String::new(),
            fade_out: MIN_FADE_OUT,
        }
    }
}

/// The old voice's lead before a voice on a marker starts, and how far on a marker is looked for (the
/// exe's constants, 0x005C4E79: 400 ms and 15 s).
const SYNC_LEAD: f32 = 0.4;
const SYNC_WINDOW: f32 = 15.0;

/// A voice's id, from [`Mixer::play`].
pub type VoiceId = u64;

struct Live {
    entity: Entity,
    start: f32,
    lead: f32,
    controls: Arc<Controls>,
    seconds: f32,
    age: f32,
    fade: f32,
    target: f32,
    rate: f32,
    stopping: bool,
}

enum State {
    Loading(Task<Result<Arc<PcmData>, String>>),
    Live(Live),
}

struct Entry {
    spec: VoiceSpec,
    occlusion: OcclusionState,
    state: State,
    /// A fade asked for while it loaded.
    stop_after: Option<f32>,
}

/// Every voice, and the sound files they come from.
#[derive(Resource)]
pub struct Mixer {
    pub bank: Arc<SoundBank>,
    next: VoiceId,
    voices: BTreeMap<VoiceId, Entry>,
    /// PARAGON_SOUND=off: nothing is played.
    pub off: bool,
    /// The ducks on the categories now (ducking.rs), by lower-case name: the gain a category's voices are given.
    pub ducks: std::collections::HashMap<String, f32>,
    /// The voices of the ambient VO categories counted at the end of the last frame (the manager's +0x58, recounted by
    /// 0x005BD880 each frame), which the start of another is judged against ([`Mixer::refuses_ambient_vo`]).
    pub ambient_vo: usize,
}

/// The least fade-out of any event (`sound_settings` row 5, "force minimum fadeout", hard-coded as 34 ms in `Load`).
pub const MIN_FADE_OUT: f32 = 0.034;

/// The categories whose voices `sound_settings` row 1 limits (the manager's recount; lower case).
const AMBIENT_VO: [&str; 3] = ["voambient", "voambient_ss", "crambient_ss"];
/// `sound_settings` row 1, "Max ambient Soundset VO playback" (its `Value`, 5; the manager's +0x34).
pub const AMBIENT_VO_LIMIT: usize = 5;

impl Mixer {
    pub fn new(bank: Arc<SoundBank>) -> Self {
        let off = std::env::var("PARAGON_SOUND").is_ok_and(|v| v == "off");
        Self {
            bank,
            next: 1,
            voices: BTreeMap::new(),
            off,
            ducks: Default::default(),
            ambient_vo: 0,
        }
    }

    /// Whether the event is refused at its start: a voice event (its path holds `/VO/`, `CContent_FMOD` slot +0xAC
    /// 0x005C32D0) of the ambient VO categories while `others` (barks outside the mixer) and the voices counted last frame
    /// have reached row 1's limit (the resolver, 0x005BA66C..0x005BA691; silently). The slot's global flag [0x00C32510]
    /// is FMOD being up. INFERRED (#169): the count is of those categories alone, as the recount is said to be.
    pub fn refuses_ambient_vo(&self, path: &str, category: &str, others: usize) -> bool {
        path.contains("/VO/")
            && AMBIENT_VO.iter().any(|c| c.eq_ignore_ascii_case(category))
            && self.ambient_vo + others >= AMBIENT_VO_LIMIT
    }

    /// Every sounding spatial voice with its occlusion (occlusion.rs).
    pub fn each_spatial(&mut self, mut f: impl FnMut(&Spatial, &mut OcclusionState)) {
        for e in self.voices.values_mut() {
            if let (State::Live(_), Some(s)) = (&e.state, &e.spec.spatial) {
                f(s, &mut e.occlusion);
            }
        }
    }

    /// Starts a voice: its wave loads in the background and it sounds once loaded.
    pub fn play(&mut self, spec: VoiceSpec) -> VoiceId {
        let id = self.next;
        self.next += 1;
        if self.off {
            return id;
        }
        let bank = self.bank.clone();
        let wave = spec.wave.clone();
        let task = AsyncComputeTaskPool::get().spawn(async move { bank.load(&wave) });
        self.voices.insert(
            id,
            Entry {
                spec,
                occlusion: OcclusionState::default(),
                state: State::Loading(task),
                stop_after: None,
            },
        );
        id
    }

    /// Whether the voice has not ended (loading or sounding).
    pub fn alive(&self, id: VoiceId) -> bool {
        self.voices.contains_key(&id)
    }

    /// Fades the voice out over `secs` and ends it.
    pub fn fade_out(&mut self, id: VoiceId, secs: f32) {
        let Some(e) = self.voices.get_mut(&id) else { return };
        match &mut e.state {
            State::Live(l) => {
                l.target = 0.0;
                l.rate = if secs > 0.0 { 1.0 / secs } else { f32::INFINITY };
                l.stopping = true;
            }
            State::Loading(_) => e.stop_after = Some(secs),
        }
    }

    /// Stops the voice as the game stops an event: by its own fade-out (`Event::stop(e, false)`).
    pub fn stop_event(&mut self, id: VoiceId) {
        let fade = self.voices.get(&id).map(|e| e.spec.fade_out);
        if let Some(fade) = fade {
            self.fade_out(id, fade);
        }
    }

    /// Ends the voice at once.
    pub fn stop(&mut self, id: VoiceId) {
        self.fade_out(id, 0.0);
    }

    /// Scales a voice's gain by decibels (`SoundEventInstance::SetVolume` 0x005B9450: the gain of the dB, `DecibelsToGain`).
    pub fn add_decibels(&mut self, id: VoiceId, db: f32) {
        if let Some(e) = self.voices.get_mut(&id) {
            e.spec.gain *= 10f32.powf(db / 20.0);
        }
    }

    /// Moves a voice that is heard from a place.
    pub fn set_at(&mut self, id: VoiceId, at: Vec3) {
        if let Some(Entry {
            spec: VoiceSpec { spatial: Some(s), .. },
            ..
        }) = self.voices.get_mut(&id)
        {
            s.at = at;
        }
    }
}

/// The listener in the game's space: where FMOD's is, and which way is right.
#[derive(Resource, Clone, Copy, Debug)]
pub struct Listener {
    pub at: Vec3,
    pub right: Vec3,
    /// Whether something has placed it yet.
    pub placed: bool,
}

impl Default for Listener {
    fn default() -> Self {
        Self {
            at: Vec3::ZERO,
            right: Vec3::X,
            placed: false,
        }
    }
}

/// A point of Bevy's space in the game's (the level's root is turned -90 degrees about X).
pub fn to_game(p: Vec3) -> Vec3 {
    crate::coords::to_game(p)
}

/// The left and right gains of a voice heard from `at`, and its distance.
pub fn spatial_gains(listener: &Listener, s: &Spatial) -> (f32, f32, f32) {
    let to = s.at - listener.at;
    let d = to.length();
    let level = if let Some(env) = &s.envelope {
        if d >= s.max { 0.0 } else { env.at(d / s.max.max(1e-3)) }
    } else if d >= s.max {
        0.0
    } else if d <= s.min.max(1e-3) {
        1.0
    } else {
        s.min.max(1e-3) / d
    };
    // Pan by the side the voice is on, less as it comes near (a voice at the listener is centred).
    let flat = Vec3::new(to.x, to.y, 0.0);
    let side = if flat.length() > 1e-3 {
        (flat.normalize().dot(listener.right) * (flat.length() / 2.0).min(1.0)).clamp(-1.0, 1.0)
    } else {
        0.0
    };
    let angle = (side * 0.7 + 1.0) * std::f32::consts::FRAC_PI_4;
    let (l, r) = (
        angle.cos() * std::f32::consts::SQRT_2,
        angle.sin() * std::f32::consts::SQRT_2,
    );
    (level * l, level * r, d)
}

pub struct MixerPlugin;

impl Plugin for MixerPlugin {
    fn build(&self, app: &mut App) {
        app.add_device_audio::<Clip>()
            .init_resource::<Listener>()
            .insert_resource(Volumes::from_options(&crate::ui::options::load()))
            .add_systems(PostUpdate, (place_listener, drive.in_set(DriveSet)).chain());
    }
}

/// The system that sets every voice's gain for the frame, which the occlusion's pass runs before.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct DriveSet;

/// The categories the options' voice volume sets (ApplyVolumeOptions 0x005BC2F0; the table at 0x00BF9820 and the two named
/// after it), in lower case as a voice's is. Any other that is not the music takes the effects' (the function names footsteps,
/// movement, gui, combat, vfx, placeables, ambient, vfxambient, unducked, cutscene, amb_oneshots, dog_main; the children
/// of those aren't read through the shim, so anything else is taken as one: inferred).
const VOICE_CATEGORIES: [&str; 6] = [
    "voconversation",
    "voambient",
    "voambient_ss",
    "vonarration",
    "crambient_ss",
    "hespith_duck",
];

/// A slider's gain (0x005B61B0, 0x005B6110): above 9.99 0 dB, below 0.01 -60 dB, else (10 - x) x -3 dB; 10^(dB/20), which at
/// or below 0.001 (-60 dB) is silence.
fn slider_gain(x: f32) -> f32 {
    let db = if x > 9.99 {
        0.0
    } else if x < 0.01 {
        -60.0
    } else {
        (10.0 - x) * -3.0
    };
    if db <= -60.0 { 0.0 } else { 10f32.powf(db / 20.0) }
}

/// The options' volumes (`AudioOptions`): each category's gain, -60 dB (silence) where its sounds are disabled.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct Volumes {
    pub effects: f32,
    pub music: f32,
    pub dialog: f32,
}

impl Default for Volumes {
    fn default() -> Self {
        Self {
            effects: 1.0,
            music: 1.0,
            dialog: 1.0,
        }
    }
}

impl Volumes {
    pub fn from_options(o: &crate::ui::options::Options) -> Self {
        let gain = |disabled: &str, volume: &str| {
            if o.number(disabled) != 0.0 || o.number("AudioOptions.SoundDisabled") != 0.0 {
                0.0
            } else {
                slider_gain(o.number(volume))
            }
        };
        Self {
            effects: gain("AudioOptions.SFXDisabled", "AudioOptions.SoundFXVolume"),
            music: gain("AudioOptions.MusicDisabled", "AudioOptions.MusicVolume"),
            dialog: gain("AudioOptions.DialogDisabled", "AudioOptions.DialogVolume"),
        }
    }

    /// The gain of a voice of a category: the music's its own, a spoken one's the dialogue's, the rest the effects'.
    fn of(&self, music: bool, category: &str) -> f32 {
        if music {
            self.music
        } else if VOICE_CATEGORIES.contains(&category) {
            self.dialog
        } else {
            self.effects
        }
    }
}

/// FMOD's listener: 0.17 of the way from the controlled creature to the camera.
fn place_listener(
    mut listener: ResMut<Listener>,
    cameras: Query<&GlobalTransform, With<Camera3d>>,
    player: Query<&GlobalTransform, With<crate::movement::follow::Controlled>>,
) {
    let _phase = daolib_sys::profile::phase("sys mixer::place_listener");
    let Some(cam) = cameras.iter().next() else { return };
    let cam_at = to_game(cam.translation());
    let right = to_game(cam.right().as_vec3());
    listener.right = Vec3::new(right.x, right.y, 0.0).try_normalize().unwrap_or(Vec3::X);
    listener.at = match player.single() {
        Ok(p) => {
            let p = to_game(p.translation());
            p + (cam_at - p) * 0.17
        }
        Err(_) => cam_at,
    };
    listener.placed = true;
}

/// Polls the loads, starts what has loaded, and sets every voice's gain for the frame.
fn drive(
    time: Res<Time<Real>>,
    listener: Res<Listener>,
    volumes: Res<Volumes>,
    mut mixer: ResMut<Mixer>,
    mut commands: Commands,
    mut clips: ResMut<Assets<Clip>>,
) {
    let _phase = daolib_sys::profile::phase("sys mixer::drive");
    let dt = time.delta_secs();
    let mut ended = Vec::new();
    // Where the live voices are, for a voice that starts on a marker of one.
    let positions: std::collections::HashMap<VoiceId, (f32, f32)> = mixer
        .voices
        .iter()
        .filter_map(|(&id, e)| match &e.state {
            State::Live(l) => Some((id, (l.age + l.start - l.lead, l.seconds))),
            State::Loading(_) => None,
        })
        .collect();
    let ids: Vec<VoiceId> = mixer.voices.keys().copied().collect();
    let ducks = mixer.ducks.clone();
    for id in ids {
        let Some(entry) = mixer.voices.get_mut(&id) else {
            continue;
        };
        if let State::Loading(task) = &mut entry.state {
            let Some(done) = block_on(future::poll_once(task)) else {
                continue;
            };
            match done {
                Err(e) => {
                    warn!("sound {}: {e}", entry.spec.label);
                    ended.push(id);
                    continue;
                }
                Ok(pcm) => {
                    let spec = &entry.spec;
                    let controls = Arc::new(Controls::default());
                    controls.set(0.0, 0.0);
                    let rate = pcm.rate.max(1) as f32;
                    let (mut start, mut lead) = (spec.start, spec.lead);
                    if let Some(&(pos, len)) = spec.sync.and_then(|o| positions.get(&o)) {
                        let p = if len > 0.0 { pos % len } else { pos };
                        let target = p + SYNC_LEAD;
                        let marker = pcm
                            .markers
                            .iter()
                            .copied()
                            .find(|&m| m > target && m - target < SYNC_WINDOW)
                            .unwrap_or(target);
                        start = marker % pcm.seconds().max(0.001);
                        lead = (marker - p).max(0.0);
                    }
                    let clip = Clip {
                        pcm: pcm.clone(),
                        controls: controls.clone(),
                        start: (start * rate) as usize,
                        lead: (lead * rate) as usize,
                        looping: spec.looping,
                    };
                    let speed = 2f32.powf(spec.pitch);
                    let entity = commands
                        .spawn((
                            Name::new(format!("sound {}", spec.label)),
                            AudioPlayer::<Clip>(clips.add(clip)),
                            PlaybackSettings::ONCE.with_speed(speed),
                        ))
                        .id();
                    info!(
                        "sound: {} ({}#{}, {:.1} s{})",
                        spec.label,
                        spec.wave.bank,
                        spec.wave.index,
                        pcm.seconds(),
                        if spec.looping { ", looped" } else { "" }
                    );
                    let stopping = entry.stop_after.is_some();
                    entry.state = State::Live(Live {
                        entity,
                        start,
                        lead,
                        controls,
                        seconds: pcm.seconds() / speed,
                        age: 0.0,
                        fade: if spec.fade_in > 0.0 { 0.0 } else { 1.0 },
                        target: if stopping { 0.0 } else { 1.0 },
                        rate: match entry.stop_after {
                            Some(s) if s > 0.0 => 1.0 / s,
                            Some(_) => f32::INFINITY,
                            None if spec.fade_in > 0.0 => 1.0 / spec.fade_in,
                            None => f32::INFINITY,
                        },
                        stopping,
                    });
                }
            }
        }
        let State::Live(live) = &mut entry.state else { continue };
        live.age += dt;
        live.fade = if live.fade < live.target {
            (live.fade + live.rate * dt).min(live.target)
        } else {
            (live.fade - live.rate * dt).max(live.target)
        };
        let spec = &entry.spec;
        let category = volumes.of(spec.music, &spec.category) * ducks.get(&spec.category).copied().unwrap_or(1.0);
        let (mut left, mut right) = (spec.gain * live.fade * category, spec.gain * live.fade * category);
        if let Some(s) = &spec.spatial {
            let (l, r, _) = spatial_gains(&listener, s);
            // FMOD's dry gain under a direct occlusion (INFERRED, occlusion.rs).
            let open = 1.0 - entry.occlusion.applied();
            left *= l * open;
            right *= r * open;
        }
        live.controls.set(left, right);
        let length = live.seconds - (live.start / 2f32.powf(spec.pitch)).min(live.seconds) + live.lead;
        let done = !spec.looping && live.age >= length;
        if done || (live.stopping && live.fade <= 0.0) {
            commands.entity(live.entity).try_despawn();
            ended.push(id);
        }
    }
    for id in ended {
        mixer.voices.remove(&id);
    }
    // The manager's recount of the ambient VO voices (0x005BD880), for the next frame's starts.
    mixer.ambient_vo = mixer
        .voices
        .values()
        .filter(|e| AMBIENT_VO.contains(&e.spec.category.as_str()))
        .count();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slider_is_three_decibels_a_step_silent_at_its_foot() {
        assert_eq!(slider_gain(10.0), 1.0);
        assert_eq!(slider_gain(9.995), 1.0);
        assert!((slider_gain(5.0) - 10f32.powf(-0.75)).abs() < 1e-6);
        assert_eq!(slider_gain(0.0), 0.0);
        assert!((slider_gain(1.0) - 10f32.powf(-27.0 / 20.0)).abs() < 1e-6);
        assert!(slider_gain(0.01) > 0.0);
    }

    #[test]
    fn a_voice_takes_the_volume_of_its_category() {
        let v = Volumes {
            effects: 0.1,
            music: 0.2,
            dialog: 0.3,
        };
        assert_eq!(v.of(true, "music"), 0.2);
        assert_eq!(v.of(false, "voambient"), 0.3);
        assert_eq!(v.of(false, "hespith_duck"), 0.3);
        assert_eq!(v.of(false, "footsteps"), 0.1);
    }

    fn clip(samples: Vec<i16>, channels: u16, start: usize, lead: usize, looping: bool) -> Clip {
        let controls = Arc::new(Controls::default());
        controls.set(1.0, 0.5);
        Clip {
            pcm: Arc::new(PcmData {
                samples,
                rate: 100,
                channels,
                markers: vec![],
            }),
            controls,
            start,
            lead,
            looping,
        }
    }

    #[test]
    fn a_mono_clip_plays_to_both_sides_by_their_gains_and_ends() {
        let c = clip(vec![i16::MAX, i16::MAX], 1, 0, 0, false);
        let out: Vec<f32> = c.decoder().collect();
        assert_eq!(out.len(), 4);
        assert!((out[0] - 1.0).abs() < 1e-3 && (out[1] - 0.5).abs() < 1e-3);
    }

    #[test]
    fn a_clip_starts_where_asked_after_its_lead_and_a_loop_wraps() {
        let c = clip(vec![0, 0, i16::MAX, i16::MAX], 2, 1, 2, true);
        let out: Vec<f32> = c.decoder().take(10).collect();
        // Two frames of silence, then frame 1, then frame 0 again.
        assert!(out[..4].iter().all(|s| *s == 0.0));
        assert!(out[4] > 0.9 && out[5] > 0.4);
        assert_eq!(out[6], 0.0);
    }

    #[test]
    fn a_voice_is_louder_near_and_silent_beyond_its_distance_and_panned_to_its_side() {
        let l = Listener {
            at: Vec3::ZERO,
            right: Vec3::X,
            placed: true,
        };
        let at = |x: f32| Spatial {
            at: Vec3::new(x, 0.0, 0.0),
            min: 1.0,
            max: 20.0,
            envelope: None,
            occludable: true,
        };
        let (nl, nr, _) = spatial_gains(&l, &at(2.0));
        let (fl, fr, _) = spatial_gains(&l, &at(10.0));
        assert!(nr > fr && nr > nl);
        assert!(fl < nl);
        assert_eq!(spatial_gains(&l, &at(25.0)).0, 0.0);
    }
}
