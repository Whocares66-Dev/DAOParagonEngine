//! Direct `cpal` audio output and synchronous block-based software mixer (#221, #684).
//!
//! Replaces `bevy_audio` and `rodio` with a single synchronous software mix callback:
//! - Every active voice resamples once directly to the output device's sample rate, sums its unpanned mono wet send
//!   synchronously into the three global FDN reverb buses (`0..3`), applies dry-only occlusion + distance air-absorption
//!   low-pass (`fmodex.dll` `0x10007209`, `0x1004ad59`), and sums its dry speaker gains into the master buffer.
//! - The three reverb FDN instances run in lockstep at the device sample rate (zero ring buffers, zero extra latency).
//! - Pre-rendered Bink movie streams and test tones mix directly into the same master buffer.
//! - Window focus mutes the master output smoothly without pausing playback (`fmodex.dll` `OutputDSound::init`
//!   `0x1002fbce..0x1002fbe7` clears `mGlobalFocus` when given a window `HWND`, omitting `DSBCAPS_GLOBALFOCUS`
//!   `0x8000` at `0x1002f054..0x1002f06b`).
//! - A single master soft-limiter caps the final summed mix without premature per-voice or per-bus clipping.
//! - On device loss (`StreamError::DeviceNotAvailable | StreamError::StreamInvalidated`), the stream is dropped, reverb
//!   tails are cleared, and the default output is reopened every 2 s while active voices continue from their current
//!   position (#221).

use crate::audio::Pcm;
use crate::audio::mixer::VoiceStream;
use crate::ui::video::stream::Stream as MovieStream;
use bevy::prelude::*;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, DeviceId, FromSample, SampleFormat, SizedSample, Stream, StreamConfig, StreamError};
use paragon_core::audio::reverb::{Fdn, INSTANCES, RATE, ReverbDesign};
use paragon_core::audio::voice::{MAX_SPEAKERS, soft_limit};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Seconds between attempts to reopen an output while there is none.
const RETRY: f32 = 2.0;

/// Seconds between main-thread checks for a system default audio output switch (e.g., connecting Bluetooth headphones).
const DEVICE_POLL_SECS: f32 = 1.0;

/// Default output sample rate when running headless (no hardware audio stream).
const DEFAULT_RATE: u32 = RATE as u32;

/// Pre-allocated scratch capacity (in frames) on the audio thread so normal callbacks never allocate.
const SCRATCH_FRAMES: usize = 4096;

/// Heap-owning streams retired by the real-time audio thread and dropped safely on the main thread.
#[allow(dead_code)]
enum RetiredAudio {
    Voice(VoiceStream),
    Tone(ToneStream),
    Movie(MoviePlayback),
}

/// Commands sent from the main thread to [`MixerEngine`] on the audio thread without blocking either side.
enum AudioCmd {
    AddVoice(Box<VoiceStream>),
    RemoveVoice(u64),
    SetReverbDesign(usize, Box<ReverbDesign>),
    ClearReverb,
    AddTone(ToneStream),
    RemoveTone(u64),
    SetMovie(Option<MoviePlayback>),
}

/// Active test-tone playback (`PARAGON_VOICE=tone`).
struct ToneStream {
    id: u64,
    pcm: Pcm,
    gain: f32,
    frame: usize,
    frac: f64,
    played_out_frames: u64,
    position_us: Arc<AtomicU64>,
}

impl ToneStream {
    fn mix_block(&mut self, out: &mut [f32], out_channels: usize, device_rate: u32) -> bool {
        let num_frames = out.len() / out_channels.max(1);
        let ch = usize::from(self.pcm.channels.max(1));
        let src_frames = self.pcm.samples.len() / ch;
        if src_frames == 0 {
            return false;
        }
        let step = f64::from(self.pcm.rate.max(1)) / f64::from(device_rate.max(1));
        let mut alive = true;
        for f in 0..num_frames {
            if self.frame >= src_frames {
                alive = false;
                break;
            }
            let next = (self.frame + 1).min(src_frames - 1);
            let t = self.frac as f32;
            let sample_at = |c: usize| -> f32 {
                let c = c.min(ch - 1);
                let a = self.pcm.samples[self.frame * ch + c];
                let b = self.pcm.samples[next * ch + c];
                (a + (b - a) * t) * self.gain
            };
            let base = f * out_channels;
            out[base] += sample_at(0);
            if out_channels > 1 {
                out[base + 1] += sample_at(1);
            }
            self.played_out_frames += 1;
            self.frac += step;
            let whole = self.frac as usize;
            self.frame += whole;
            self.frac -= whole as f64;
        }
        let pos_us = self.played_out_frames.saturating_mul(1_000_000) / u64::from(device_rate.max(1));
        self.position_us.store(pos_us, Ordering::Relaxed);
        alive
    }
}

/// Active Bink movie audio playback inside [`MixerEngine`], preserving `Stream::late` A/V pacing.
struct MoviePlayback {
    stream: Arc<MovieStream>,
    muted: bool,
    chunk: Vec<f32>,
    at: usize,
    prev: [f32; MAX_SPEAKERS],
    curr: [f32; MAX_SPEAKERS],
    frac: f64,
    primed: bool,
    stopping: bool,
    stop_gain: f32,
}

impl MoviePlayback {
    fn new(stream: Arc<MovieStream>, muted: bool) -> Self {
        let cap = 2048 * usize::from(stream.channels.max(1));
        Self {
            stream,
            muted,
            chunk: Vec::with_capacity(cap),
            at: 0,
            prev: [0.0; MAX_SPEAKERS],
            curr: [0.0; MAX_SPEAKERS],
            frac: 0.0,
            primed: false,
            stopping: false,
            stop_gain: 1.0,
        }
    }

    fn request_stop(&mut self) {
        self.stopping = true;
    }

    fn pull_source_frame(&mut self) -> Option<[f32; MAX_SPEAKERS]> {
        let ch = usize::from(self.stream.channels.max(1));
        if self.at + ch > self.chunk.len() {
            self.chunk.clear();
            self.at = 0;
            let Some(over) = self.stream.try_take(&mut self.chunk) else {
                // Decoder thread holds the queue mutex: avoid blocking the real-time audio thread.
                self.stream.late.fetch_add(1, Ordering::Relaxed);
                return Some([0.0; MAX_SPEAKERS]);
            };
            if self.chunk.len() < ch {
                if over || self.stream.cancelled.load(Ordering::Relaxed) {
                    return None;
                }
                self.stream.late.fetch_add(1, Ordering::Relaxed);
                return Some([0.0; MAX_SPEAKERS]);
            }
        }
        let mut frame = [0.0f32; MAX_SPEAKERS];
        if ch == 1 {
            let m = self.chunk[self.at];
            frame[0] = m;
            frame[1] = m;
        } else {
            for (dst, &src) in frame.iter_mut().zip(&self.chunk[self.at..self.at + ch]) {
                *dst = src;
            }
        }
        self.at += ch;
        Some(frame)
    }

    fn mix_block(&mut self, out: &mut [f32], out_channels: usize, device_rate: u32) -> bool {
        if !self.stopping && self.stream.cancelled.load(Ordering::Relaxed) {
            self.stopping = true;
        }
        let num_frames = out.len() / out_channels.max(1);
        let src_ch = usize::from(self.stream.channels.max(1)).min(MAX_SPEAKERS);
        let step = f64::from(self.stream.rate.max(1)) / f64::from(device_rate.max(1));
        let declick = (1.0 / (device_rate.max(1) as f32 * 0.005)).min(1.0);
        if !self.primed {
            if self.stopping {
                return false;
            }
            let Some(first) = self.pull_source_frame() else {
                return false;
            };
            self.prev = first;
            self.curr = first;
            self.primed = true;
        }
        for f in 0..num_frames {
            if self.stopping {
                if self.stop_gain <= 0.0 {
                    return false;
                }
                self.stop_gain = (self.stop_gain - declick).max(0.0);
            }
            let t = self.frac as f32;
            if !self.muted && self.stop_gain > 0.0 {
                let g = self.stop_gain;
                let base = f * out_channels;
                if out_channels == 2 && src_ch > 2 {
                    // Fold 5.1/7.1 movie channels cleanly into stereo (front + 0.707*center + 0.5*surround).
                    let interp = |c: usize| (self.prev[c] + (self.curr[c] - self.prev[c]) * t) * g;
                    let c = interp(2) * std::f32::consts::FRAC_1_SQRT_2;
                    let rl = interp(4) * 0.5 + interp(6) * 0.5;
                    let rr = interp(5) * 0.5 + interp(7) * 0.5;
                    out[base] += interp(0) + c + rl;
                    out[base + 1] += interp(1) + c + rr;
                } else {
                    let count = out_channels.min(src_ch.clamp(2, MAX_SPEAKERS));
                    for c in 0..count {
                        let s = self.prev[c] + (self.curr[c] - self.prev[c]) * t;
                        out[base + c] += s * g;
                    }
                }
            }
            self.frac += step;
            let whole = self.frac as usize;
            self.frac -= whole as f64;
            for _ in 0..whole {
                self.prev = self.curr;
                let Some(next) = self.pull_source_frame() else {
                    return false;
                };
                self.curr = next;
            }
        }
        true
    }
}

/// The synchronous block-based software mixer state rendered inside the `cpal` callback (or headlessly in tests).
struct MixerEngine {
    rate: u32,
    channels: usize,
    voices: Vec<VoiceStream>,
    tones: Vec<ToneStream>,
    movie: Option<MoviePlayback>,
    fdns: [Fdn; INSTANCES],
    reverb_in: [Vec<f32>; INSTANCES],
    mix_scratch: Vec<f32>,
    /// Pre-allocated staging queue so retired streams are moved to the main thread instead of freed on the RT thread.
    local_trash: Vec<RetiredAudio>,
    active: Arc<AtomicBool>,
    focus_gain: f32,
    focus_initialized: bool,
}

impl MixerEngine {
    fn new(rate: u32, channels: usize, active: Arc<AtomicBool>) -> Self {
        let rate = rate.max(1);
        let channels = channels.max(1);
        let rate_f = rate as f32;
        Self {
            rate,
            channels,
            voices: Vec::with_capacity(64),
            tones: Vec::with_capacity(4),
            movie: None,
            fdns: std::array::from_fn(|_| Fdn::with_sample_rate(rate_f)),
            reverb_in: std::array::from_fn(|_| Vec::with_capacity(SCRATCH_FRAMES)),
            mix_scratch: Vec::with_capacity(SCRATCH_FRAMES * channels),
            local_trash: Vec::with_capacity(128),
            active,
            focus_gain: 1.0,
            focus_initialized: false,
        }
    }

    /// Reconfigures output format when an audio device is opened or reopened, resetting FDN buffers cleanly.
    fn reconfigure(&mut self, rate: u32, channels: usize) {
        self.rate = rate.max(1);
        self.channels = channels.max(1);
        let rate_f = self.rate as f32;
        for fdn in &mut self.fdns {
            let design = fdn.design;
            *fdn = Fdn::with_sample_rate(rate_f);
            fdn.set_design(design);
        }
        for bus in &mut self.reverb_in {
            if bus.capacity() < SCRATCH_FRAMES {
                bus.reserve(SCRATCH_FRAMES - bus.len());
            }
        }
        let needed = SCRATCH_FRAMES * self.channels;
        if self.mix_scratch.capacity() < needed {
            self.mix_scratch.reserve(needed - self.mix_scratch.len());
        }
    }

    fn apply_commands(&mut self, commands: &mut Vec<AudioCmd>) {
        for cmd in commands.drain(..) {
            match cmd {
                AudioCmd::AddVoice(v) => self.voices.push(*v),
                AudioCmd::RemoveVoice(id) => {
                    for voice in &mut self.voices {
                        if voice.id == id {
                            voice.request_stop();
                        }
                    }
                }
                AudioCmd::SetReverbDesign(idx, design) => {
                    if let Some(fdn) = self.fdns.get_mut(idx) {
                        fdn.set_design(*design);
                    }
                }
                AudioCmd::ClearReverb => {
                    for fdn in &mut self.fdns {
                        fdn.clear();
                    }
                }
                AudioCmd::AddTone(t) => self.tones.push(t),
                AudioCmd::RemoveTone(id) => {
                    let mut i = 0;
                    while i < self.tones.len() {
                        if self.tones[i].id == id {
                            self.local_trash.push(RetiredAudio::Tone(self.tones.swap_remove(i)));
                        } else {
                            i += 1;
                        }
                    }
                }
                AudioCmd::SetMovie(None) => {
                    if let Some(movie) = &mut self.movie {
                        movie.request_stop();
                    }
                }
                AudioCmd::SetMovie(Some(m)) => {
                    if let Some(old) = self.movie.replace(m) {
                        self.local_trash.push(RetiredAudio::Movie(old));
                    }
                }
            }
        }
    }

    /// Moves staged retired audio objects into the shared trash queue (non-blocking) for main-thread deallocation.
    fn flush_retired(&mut self, trash: &Mutex<Vec<RetiredAudio>>) {
        if self.local_trash.is_empty() {
            return;
        }
        if let Ok(mut shared) = trash.try_lock() {
            shared.append(&mut self.local_trash);
        }
    }

    /// Renders one interleaved `f32` block: dry voices + tones + movie + 3 synchronous FDN buses + focus ramp + master
    /// soft-limiter.
    fn render_block(&mut self, out: &mut [f32]) {
        let ch = self.channels.max(1);
        let num_frames = out.len() / ch;
        out.fill(0.0);
        if num_frames == 0 {
            return;
        }
        for bus in &mut self.reverb_in {
            bus.resize(num_frames, 0.0);
            bus.fill(0.0);
        }

        let rate = self.rate;
        let reverb_in = &mut self.reverb_in;
        let mut i = 0;
        while i < self.voices.len() {
            if self.voices[i].mix_block(out, reverb_in, ch, rate) {
                i += 1;
            } else {
                self.local_trash.push(RetiredAudio::Voice(self.voices.swap_remove(i)));
            }
        }
        let mut i = 0;
        while i < self.tones.len() {
            if self.tones[i].mix_block(out, ch, rate) {
                i += 1;
            } else {
                self.local_trash.push(RetiredAudio::Tone(self.tones.swap_remove(i)));
            }
        }
        if let Some(movie) = &mut self.movie
            && !movie.mix_block(out, ch, rate)
            && let Some(done) = self.movie.take()
        {
            self.local_trash.push(RetiredAudio::Movie(done));
        }

        // Run all three FDN reverb instances synchronously at device sample rate (no per-bus soft limiter).
        // On 5.1/7.1 outputs, feed decorrelated surround channels alongside front L/R.
        for (i, fdn) in self.fdns.iter_mut().enumerate() {
            let input = &self.reverb_in[i];
            for (f, &mono) in input.iter().enumerate() {
                let [rl, rr] = fdn.tick_mono(mono);
                let base = f * ch;
                out[base] += rl;
                if ch > 1 {
                    out[base + 1] += rr;
                }
                if ch >= 6 {
                    let s = std::f32::consts::FRAC_1_SQRT_2;
                    out[base + 4] += rr * s;
                    out[base + 5] -= rl * s;
                    if ch >= 8 {
                        out[base + 6] -= rl * s;
                        out[base + 7] += rr * s;
                    }
                }
            }
        }

        // Smooth focus-mute ramp (15 ms) and single master soft-limiter.
        // Improvement over the exe: DirectSound hard-mutes unfocused secondary buffers without `DSBCAPS_GLOBALFOCUS`
        // (`fmodex.dll` `0x1002f054..0x1002f06b`) and FMOD Ex hard-clips float32 output to `[-1.0, 1.0]` on conversion;
        // Paragon ramps focus transitions over 15 ms (starting at exact 0.0 when launched unfocused) to avoid alt-tab
        // clicks and applies one C1-continuous `soft_limit` at the master output. Pinned by
        // `inactive_silences_every_sound_and_active_restores_it` and
        // `synchronous_reverb_and_master_limiter_bound_hot_peaks`.
        let target_focus = if self.active.load(Ordering::Relaxed) { 1.0 } else { 0.0 };
        if !self.focus_initialized {
            self.focus_gain = target_focus;
            self.focus_initialized = true;
        }
        let ramp = (1.0 / (rate as f32 * 0.015)).min(1.0);
        for f in 0..num_frames {
            self.focus_gain += (target_focus - self.focus_gain) * ramp;
            if (target_focus - self.focus_gain).abs() < 1e-6 {
                self.focus_gain = target_focus;
            }
            let base = f * ch;
            for c in 0..ch {
                out[base + c] = soft_limit(out[base + c] * self.focus_gain);
            }
        }
    }

    fn render_into_samples<T: SizedSample + FromSample<f32>>(&mut self, data: &mut [T]) {
        if self.mix_scratch.len() != data.len() {
            self.mix_scratch.resize(data.len(), 0.0);
        }
        let mut scratch = std::mem::take(&mut self.mix_scratch);
        self.render_block(&mut scratch);
        for (dst, &src) in data.iter_mut().zip(&scratch) {
            *dst = T::from_sample(src);
        }
        self.mix_scratch = scratch;
    }
}

/// The open `cpal` output and handle to the shared synchronous software mixer.
#[derive(Resource)]
pub struct AudioOutput {
    stream: Mutex<Option<Stream>>,
    /// Identifier of the device currently opened by `stream`, used to detect system default output switches
    /// (e.g., connecting a new Bluetooth headset on macOS where `cpal` pins the `AudioUnit` and suppresses callbacks).
    device_id: Option<DeviceId>,
    rate: u32,
    channels: u16,
    engine: Arc<Mutex<MixerEngine>>,
    pending: Arc<Mutex<Vec<AudioCmd>>>,
    trash: Arc<Mutex<Vec<RetiredAudio>>>,
    active: Arc<AtomicBool>,
    lost: Arc<AtomicBool>,
    /// Real seconds until the next attempt to open an output, when there is none.
    wait: f32,
    /// Real seconds until the next main-thread check for a default output device change.
    device_poll_wait: f32,
    next_tone_id: AtomicU64,
}

impl Default for AudioOutput {
    fn default() -> Self {
        let active = Arc::new(AtomicBool::new(true));
        let lost = Arc::new(AtomicBool::new(false));
        let pending = Arc::new(Mutex::new(Vec::with_capacity(64)));
        let trash = Arc::new(Mutex::new(Vec::with_capacity(128)));
        let engine = Arc::new(Mutex::new(MixerEngine::new(DEFAULT_RATE, 2, active.clone())));
        let (stream, device_id, rate, channels) = open(&engine, &pending, &trash, &lost);
        Self {
            stream: Mutex::new(stream),
            device_id,
            rate,
            channels,
            engine,
            pending,
            trash,
            active,
            lost,
            wait: RETRY,
            device_poll_wait: DEVICE_POLL_SECS,
            next_tone_id: AtomicU64::new(1),
        }
    }
}

impl AudioOutput {
    /// The open output's channel count (2 while there is none).
    pub fn channels(&self) -> u16 {
        self.channels
    }

    /// The open output's sample rate in Hz (44100 while there is none).
    pub fn sample_rate(&self) -> u32 {
        self.rate
    }

    /// Whether an audio output stream is currently open and able to consume queued sounds.
    pub fn available(&self) -> bool {
        self.stream
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_some()
    }

    /// Enqueues a voice stream into the software mixer.
    pub(crate) fn add_voice(&self, voice: VoiceStream) {
        self.push_cmd(AudioCmd::AddVoice(Box::new(voice)));
    }

    /// Removes a voice stream from the software mixer by id.
    pub(crate) fn remove_voice(&self, id: u64) {
        self.push_cmd(AudioCmd::RemoveVoice(id));
    }

    /// Updates one of the three global reverb FDN instances (`0..3`).
    pub(crate) fn set_reverb_design(&self, instance: usize, design: ReverbDesign) {
        self.push_cmd(AudioCmd::SetReverbDesign(instance, Box::new(design)));
    }

    /// Starts a one-shot test tone (`PARAGON_VOICE=tone`), returning `(tone_id, position_us_handle)`.
    pub(crate) fn play_tone(&self, pcm: Pcm, gain: f32) -> (u64, Arc<AtomicU64>) {
        let id = self.next_tone_id.fetch_add(1, Ordering::Relaxed);
        let position_us = Arc::new(AtomicU64::new(0));
        self.push_cmd(AudioCmd::AddTone(ToneStream {
            id,
            pcm,
            gain,
            frame: 0,
            frac: 0.0,
            played_out_frames: 0,
            position_us: position_us.clone(),
        }));
        (id, position_us)
    }

    /// Stops a playing test tone by id.
    pub(crate) fn stop_tone(&self, id: u64) {
        self.push_cmd(AudioCmd::RemoveTone(id));
    }

    /// Attaches a Bink movie audio stream to the mixer.
    pub(crate) fn play_movie(&self, stream: Arc<MovieStream>, muted: bool) {
        self.push_cmd(AudioCmd::SetMovie(Some(MoviePlayback::new(stream, muted))));
    }

    /// Detaches any active Bink movie audio stream from the mixer.
    pub(crate) fn stop_movie(&self) {
        self.push_cmd(AudioCmd::SetMovie(None));
    }

    /// Sets the master focus flag (`AppActive`): `false` smoothly silences the master output while keeping time.
    pub(crate) fn set_active(&self, active: bool) {
        self.active.store(active, Ordering::Relaxed);
    }

    fn push_cmd(&self, cmd: AudioCmd) {
        self.pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(cmd);
    }

    /// An offline output with no hardware audio stream, for deterministic unit tests.
    #[cfg(test)]
    pub(crate) fn headless() -> Self {
        Self::headless_with_format(DEFAULT_RATE, 2)
    }

    /// An offline output configured for a specific sample rate and channel count, for deterministic unit tests.
    #[cfg(test)]
    pub(crate) fn headless_with_format(rate: u32, channels: u16) -> Self {
        let active = Arc::new(AtomicBool::new(true));
        let engine = Arc::new(Mutex::new(MixerEngine::new(
            rate,
            usize::from(channels),
            active.clone(),
        )));
        Self {
            stream: Mutex::new(None),
            device_id: None,
            rate,
            channels,
            engine,
            pending: Arc::new(Mutex::new(Vec::new())),
            trash: Arc::new(Mutex::new(Vec::new())),
            active,
            lost: Arc::new(AtomicBool::new(false)),
            wait: 100.0,
            device_poll_wait: DEVICE_POLL_SECS,
            next_tone_id: AtomicU64::new(1),
        }
    }

    /// Drains pending commands and renders `frames` interleaved `f32` frames synchronously (for deterministic tests).
    #[cfg(test)]
    pub(crate) fn render_frames(&self, frames: usize) -> Vec<f32> {
        let mut out = vec![0.0; frames * usize::from(self.channels.max(1))];
        let mut engine = self.engine.lock().unwrap();
        {
            let mut q = self.pending.lock().unwrap();
            engine.apply_commands(&mut q);
        }
        engine.render_block(&mut out);
        engine.flush_retired(&self.trash);
        out
    }

    /// Drops retired audio streams staged by the audio thread, keeping heap deallocation off the RT thread.
    fn reap_retired(&self) {
        let mut dump = Vec::new();
        if let Ok(mut shared) = self.trash.try_lock()
            && !shared.is_empty()
        {
            std::mem::swap(&mut dump, &mut *shared);
        }
        drop(dump);
    }

    /// Reports the device gone, as the stream's error callback does.
    #[cfg(test)]
    fn report_lost(&self) {
        self.lost.store(true, Ordering::Relaxed);
    }
}

fn build_stream<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: &StreamConfig,
    engine: Arc<Mutex<MixerEngine>>,
    pending: Arc<Mutex<Vec<AudioCmd>>>,
    trash: Arc<Mutex<Vec<RetiredAudio>>>,
    lost: Arc<AtomicBool>,
) -> Result<Stream, cpal::BuildStreamError> {
    let err_flag = lost;
    let err_fn = move |err: StreamError| match err {
        StreamError::DeviceNotAvailable | StreamError::StreamInvalidated => {
            warn!("audio stream error: {err}; the output will be reopened");
            err_flag.store(true, Ordering::Relaxed);
        }
        _ => debug!("audio stream error: {err}"),
    };
    device.build_output_stream(
        config,
        move |data: &mut [T], _| {
            if let Ok(mut eng) = engine.try_lock() {
                if let Ok(mut q) = pending.try_lock()
                    && !q.is_empty()
                {
                    eng.apply_commands(&mut q);
                }
                eng.render_into_samples(data);
                eng.flush_retired(&trash);
            } else {
                for sample in data.iter_mut() {
                    *sample = T::from_sample(0.0);
                }
            }
        },
        err_fn,
        None,
    )
}

fn build_stream_for_format(
    sample_format: SampleFormat,
    device: &cpal::Device,
    config: &StreamConfig,
    engine: &Arc<Mutex<MixerEngine>>,
    pending: &Arc<Mutex<Vec<AudioCmd>>>,
    trash: &Arc<Mutex<Vec<RetiredAudio>>>,
    lost: &Arc<AtomicBool>,
) -> Option<Result<Stream, cpal::BuildStreamError>> {
    macro_rules! open_fmt {
        ($ty:ty) => {
            build_stream::<$ty>(
                device,
                config,
                engine.clone(),
                pending.clone(),
                trash.clone(),
                lost.clone(),
            )
        };
    }
    Some(match sample_format {
        SampleFormat::F32 => open_fmt!(f32),
        SampleFormat::I16 => open_fmt!(i16),
        SampleFormat::U16 => open_fmt!(u16),
        SampleFormat::I32 => open_fmt!(i32),
        SampleFormat::U32 => open_fmt!(u32),
        SampleFormat::I8 => open_fmt!(i8),
        SampleFormat::U8 => open_fmt!(u8),
        SampleFormat::F64 => open_fmt!(f64),
        other => {
            warn!("unsupported audio output sample format: {other:?}");
            return None;
        }
    })
}

fn open(
    engine: &Arc<Mutex<MixerEngine>>,
    pending: &Arc<Mutex<Vec<AudioCmd>>>,
    trash: &Arc<Mutex<Vec<RetiredAudio>>>,
    lost: &Arc<AtomicBool>,
) -> (Option<Stream>, Option<DeviceId>, u32, u16) {
    let host = cpal::default_host();
    let Some(device) = host.default_output_device() else {
        warn!("no default audio output device found");
        return (None, None, DEFAULT_RATE, 2);
    };
    let device_id = device.id().ok();
    let supported = match device.default_output_config() {
        Ok(cfg) => cfg,
        Err(err) => {
            warn!("no audio output config found: {err}");
            return (None, None, DEFAULT_RATE, 2);
        }
    };
    let sample_format = supported.sample_format();
    let mut config: StreamConfig = supported.into();
    // Always keep `BufferSize::Default`: overriding device-wide HAL buffer size via `BufferSize::Fixed` on macOS
    // CoreAudio (`kAudioDevicePropertyBufferFrameSize`) can disrupt Bluetooth A2DP outputs.
    config.buffer_size = BufferSize::Default;
    let rate = config.sample_rate;
    let channels = config.channels;
    {
        let mut eng = engine.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        eng.reconfigure(rate, usize::from(channels));
    }
    let Some(stream_res) = build_stream_for_format(sample_format, &device, &config, engine, pending, trash, lost)
    else {
        return (None, None, DEFAULT_RATE, 2);
    };
    match stream_res {
        Ok(stream) => {
            if let Err(err) = stream.play() {
                warn!("failed to start audio output stream: {err}");
                return (None, None, DEFAULT_RATE, 2);
            }
            let dev_name = device
                .description()
                .map_or_else(|_| "default".to_owned(), |d| d.name().to_owned());
            info!(
                "audio output opened: {dev_name} ({rate} Hz, {channels} ch, {sample_format:?}, buffer={:?})",
                config.buffer_size
            );
            (Some(stream), device_id, rate, channels)
        }
        Err(err) => {
            warn!("failed to open audio output stream: {err}");
            (None, None, DEFAULT_RATE, 2)
        }
    }
}

/// Returns `true` when the open stream's device ID differs from the current system default output device ID.
fn default_device_changed(current: Option<&DeviceId>, system_default: Option<&DeviceId>) -> bool {
    match (current, system_default) {
        (Some(cur), Some(sys)) => cur != sys,
        (Some(_), None) => true,
        (None, _) => false,
    }
}

/// Polls the system default output device periodically on the main thread so switching output devices (e.g., connecting
/// a Bluetooth headset on macOS, where `cpal` pins `IOType::DefaultOutput` to the old `AudioDeviceID` and installs a
/// no-op `StreamError` callback — #685, `RustAudio/cpal#373`, `RustAudio/cpal#528`) triggers an automatic hot-swap
/// without restarting the game.
fn detect_default_device_change(mut output: ResMut<AudioOutput>, time: Res<Time<Real>>) {
    if !output.available() || output.device_id.is_none() {
        return;
    }
    output.device_poll_wait -= time.delta_secs();
    if output.device_poll_wait > 0.0 {
        return;
    }
    output.device_poll_wait = DEVICE_POLL_SECS;
    let system_default = cpal::default_host().default_output_device().and_then(|d| d.id().ok());
    if default_device_changed(output.device_id.as_ref(), system_default.as_ref()) {
        info!("default audio output device changed: switching output");
        output.lost.store(true, Ordering::Relaxed);
    }
}

/// Drops a lost stream and clears reverb FDN tails so stale pre-loss sound never replays on reconnect.
///
/// Improvement over the exe (#221): vanilla DirectSound/FMOD loses output when the active audio device disappears
/// (headset unplug, RDP disconnect, sleep/wake); Paragon drops the invalidated `cpal` stream, clears reverb tails, and
/// reopens the default output while preserving active voice positions. Pinned by
/// `a_lost_device_clears_reverb_tails_for_clean_reconnect`.
fn drop_lost_output(mut output: ResMut<AudioOutput>) {
    if output.lost.swap(false, Ordering::Relaxed) {
        info!("audio device lost: reopening the default output");
        *output.stream.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        output.device_id = None;
        output.wait = 0.0;
        output.push_cmd(AudioCmd::ClearReverb);
    }
}

/// Opens the default output again when there is none and it is time.
fn reopen_output(mut output: ResMut<AudioOutput>, time: Res<Time<Real>>) {
    if output.available() {
        return;
    }
    output.wait -= time.delta_secs();
    if output.wait > 0.0 {
        return;
    }
    output.wait = RETRY;
    let (stream, device_id, rate, channels) = open(&output.engine, &output.pending, &output.trash, &output.lost);
    if stream.is_some() {
        output.device_id = device_id;
        output.rate = rate;
        output.channels = channels;
        output.device_poll_wait = DEVICE_POLL_SECS;
        *output.stream.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = stream;
        info!("audio output reopened ({rate} Hz, {channels} ch)");
    }
}

/// Drops retired audio streams staged by the real-time audio callback on the main thread.
fn reap_retired(output: Res<AudioOutput>) {
    output.reap_retired();
}

/// Whether the application is the foreground one: the one source of truth for it. Vanilla keeps it as the platform's
/// +0x61 byte (set by WM_ACTIVATEAPP, 0x00414B4E and 0x00414B65, `Eclipse::PlatformWin32::OnWindowMessage` 0x00414970
/// case 0x1C, read by `IsWindowActive` 0x004169A0); here the window's focus, which Bevy reports.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppActive(pub bool);

impl Default for AppActive {
    fn default() -> Self {
        Self(true)
    }
}

/// Whether a sound is silent: its own mute, or the application not being the foreground one. Vanilla's whole game
/// goes on when inactive (`EclipseGame::Update` 0x00412EB0 and `PumpMessages` 0x004147B0 read no active flag), and its
/// sound silences because `CContentRenderer_FMOD::Init` (0x005C54B0) selects DirectSound (`output type 6`) with the
/// game window's `HWND`: `fmodex.dll` `OutputDSound::init` (`0x1002fbce..0x1002fbe7`) clears `mGlobalFocus` when given a
/// non-null `HWND`, and `OutputDSound::createSample` (`0x1002f054..0x1002f06b`) omits `DSBCAPS_GLOBALFOCUS` (`0x8000`),
/// so DirectSound mutes secondary buffers while unfocused while playback continues advancing.
pub fn silenced(own_mute: bool, active: bool) -> bool {
    own_mute || !active
}

/// Takes the window's focus into [`AppActive`].
fn track_focus(mut events: MessageReader<bevy::window::WindowFocused>, mut active: ResMut<AppActive>) {
    for e in events.read() {
        if active.0 != e.focused {
            active.0 = e.focused;
        }
    }
}

/// Syncs [`AppActive`] to the audio thread's master focus mute flag.
fn apply_focus(active: Res<AppActive>, output: Res<AudioOutput>) {
    output.set_active(active.0);
}

/// The audio device plugin owning [`AudioOutput`] and [`AppActive`].
pub struct AudioDevicePlugin;

impl Plugin for AudioDevicePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<AudioOutput>()
            .init_resource::<AppActive>()
            .add_systems(PreUpdate, track_focus)
            .add_systems(PostUpdate, (apply_focus, reap_retired).after(PlaySet))
            .add_systems(
                PostUpdate,
                (detect_default_device_change, drop_lost_output, reopen_output)
                    .chain()
                    .before(PlaySet),
            );
    }
}

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct PlaySet;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::mixer::Controls;
    use crate::audio::soundbank::PcmData;
    use paragon_core::audio::reverb::{ReverbDesign, ReverbProps};
    use paragon_core::audio::voice::SpeakerMode;

    /// A focus loss silences the rendered mix and a focus gain restores it, without pausing playback.
    #[test]
    fn inactive_silences_every_sound_and_active_restores_it() {
        assert!(!silenced(false, true));
        assert!(silenced(false, false));
        assert!(silenced(true, true), "its own mute stays");
        assert!(silenced(true, false));

        let output = AudioOutput::headless();
        output.set_active(false);
        let controls = Arc::new(Controls::new(SpeakerMode::Stereo));
        controls.set(0.5, 0.5);
        let pcm = Arc::new(PcmData {
            samples: vec![i16::MAX / 2; 4096],
            rate: DEFAULT_RATE,
            channels: 1,
            markers: Vec::new(),
        });
        output.add_voice(VoiceStream::new(1, pcm, controls, 0, 0, false));

        // Started while unfocused: first block must be completely silent from sample 0.
        let silent = output.render_frames(512);
        assert!(
            silent.iter().all(|&s| s == 0.0),
            "unfocused startup must be exact silence from sample 0"
        );

        // Regaining focus ramps the output back up to audible level.
        output.set_active(true);
        let audible = output.render_frames(2048);
        let peak = audible.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
        assert!(peak > 0.2, "expected audible output after focus gain, got peak={peak}");
    }

    /// WM_ACTIVATEAPP sets the active byte +0x61 to wParam != 0 (0x00414B4E, 0x00414B65), the byte `IsWindowActive`
    /// (0x004169A0) answers: here the window's focus into [`AppActive`], each change taken, starting active.
    #[test]
    fn the_active_byte_follows_activation() {
        let mut app = App::new();
        app.add_message::<bevy::window::WindowFocused>()
            .init_resource::<AppActive>()
            .add_systems(Update, track_focus);
        assert_eq!(*app.world().resource::<AppActive>(), AppActive(true));
        let window = app.world_mut().spawn_empty().id();
        app.world_mut()
            .write_message(bevy::window::WindowFocused { window, focused: false });
        app.update();
        assert_eq!(*app.world().resource::<AppActive>(), AppActive(false));
        app.world_mut()
            .write_message(bevy::window::WindowFocused { window, focused: true });
        app.update();
        assert_eq!(*app.world().resource::<AppActive>(), AppActive(true));
    }

    /// A lost device clears the flag and wipes reverb FDN tails so stale pre-loss audio never replays on reconnect.
    #[test]
    fn a_lost_device_clears_reverb_tails_for_clean_reconnect() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        let output = AudioOutput::headless();
        output.set_reverb_design(
            0,
            ReverbDesign::of(&ReverbProps {
                room: 0,
                decay_time: 2.0,
                reflections: 0,
                reverb: 0,
                ..ReverbProps::OFF
            }),
        );
        // Excite reverb bus 0 with a short impulse voice (dry = 0, wet = 1).
        let controls = Arc::new(Controls::new(SpeakerMode::Stereo));
        controls.set(0.0, 0.0);
        controls.set_wet(1.0, 0);
        let pcm = Arc::new(PcmData {
            samples: vec![i16::MAX; 512],
            rate: DEFAULT_RATE,
            channels: 1,
            markers: Vec::new(),
        });
        output.add_voice(VoiceStream::new(1, pcm, controls, 0, 0, false));
        let before = output.render_frames(1024);
        assert!(
            before.iter().any(|&s| s.abs() > 1e-3),
            "expected reverb tail before device loss"
        );

        app.insert_resource(output);
        app.add_systems(PostUpdate, drop_lost_output);
        app.world().resource::<AudioOutput>().report_lost();
        app.update();
        assert!(!app.world().resource::<AudioOutput>().lost.load(Ordering::Relaxed));

        let after = app.world().resource::<AudioOutput>().render_frames(512);
        assert!(
            after.iter().all(|&s| s == 0.0),
            "reverb tail must be silent after device loss clears FDN state"
        );
    }

    /// Synchronous mono wet send + FDN + single master soft limiter stays bounded and finite even under extreme peaks.
    #[test]
    fn synchronous_reverb_and_master_limiter_bound_hot_peaks() {
        let output = AudioOutput::headless();
        output.set_reverb_design(
            0,
            ReverbDesign::of(&ReverbProps {
                room: 0,
                room_hf: 0,
                decay_time: 2.0,
                decay_hf_ratio: 1.0,
                reflections: 0,
                reflect_delay: 0.0,
                reverb: 0,
                reverb_delay: 0.0,
                diffusion: 100.0,
                density: 100.0,
                hf_reference: 5000.0,
                ..ReverbProps::OFF
            }),
        );
        let controls = Arc::new(Controls::new(SpeakerMode::Stereo));
        controls.set(0.0, 0.0);
        controls.set_wet(10.0, 0);
        let pcm = Arc::new(PcmData {
            samples: vec![i16::MAX; 1024],
            rate: DEFAULT_RATE,
            channels: 1,
            markers: Vec::new(),
        });
        output.add_voice(VoiceStream::new(1, pcm, controls, 0, 0, false));
        let rendered = output.render_frames(4096);
        let mut peak = 0.0f32;
        for &s in &rendered {
            assert!(
                s.is_finite() && s.abs() < 1.0,
                "master output clipped or non-finite: {s}"
            );
            peak = peak.max(s.abs());
        }
        assert!(
            peak > 0.85,
            "expected hot wet signal to engage master soft limiter: peak={peak}"
        );
    }

    /// Resampling 11/22/44.1/48 kHz voices directly to the device rate preserves smooth sine energy with no gaps.
    #[test]
    fn single_pass_resampling_preserves_sine_energy_across_sample_rates() {
        let freq = 440.0f32;
        let duration = 0.05f32;
        let mut rms_list = Vec::new();
        for source_rate in [11_025u32, 22_050, 44_100, 48_000] {
            let output = AudioOutput::headless_with_format(48_000, 2);
            let controls = Arc::new(Controls::new(SpeakerMode::Stereo));
            controls.set(0.5, 0.5);
            let n = (source_rate as f32 * duration).round() as usize;
            let samples: Vec<i16> = (0..n)
                .map(|i| {
                    let s = (std::f32::consts::TAU * freq * i as f32 / source_rate as f32).sin();
                    (s * f32::from(i16::MAX)) as i16
                })
                .collect();
            let pcm = Arc::new(PcmData {
                samples,
                rate: source_rate,
                channels: 1,
                markers: Vec::new(),
            });
            output.add_voice(VoiceStream::new(1, pcm, controls, 0, 0, false));
            let out = output.render_frames((48_000.0 * duration) as usize);
            // Skip first 200 frames for ramp settling, take left channel.
            let left: Vec<f32> = out
                .as_chunks::<2>()
                .0
                .iter()
                .skip(200)
                .take(1500)
                .map(|f| f[0])
                .collect();
            let rms = (left.iter().map(|s| s * s).sum::<f32>() / left.len() as f32).sqrt();
            rms_list.push((source_rate, rms));
        }
        let reference = rms_list[2].1;
        for (rate, rms) in rms_list {
            assert!(
                (rms - reference).abs() < 0.02,
                "rate={rate}: rms={rms} diverged from 44.1 kHz reference {reference}"
            );
        }
    }

    /// Removing a playing voice de-clicks smoothly over ~5 ms and stages the retired stream for main-thread dropping.
    #[test]
    fn remove_voice_declicks_and_offloads_drop_to_main_thread() {
        let output = AudioOutput::headless();
        let controls = Arc::new(Controls::new(SpeakerMode::Stereo));
        controls.set(0.5, 0.5);
        let pcm = Arc::new(PcmData {
            samples: vec![i16::MAX / 2; 44_100],
            rate: DEFAULT_RATE,
            channels: 1,
            markers: Vec::new(),
        });
        let weak_pcm = Arc::downgrade(&pcm);
        output.add_voice(VoiceStream::new(1, pcm, controls, 0, 0, true));

        let before = output.render_frames(256);
        let prev = before[before.len() - 2];
        assert!(prev > 0.2, "expected steady signal before remove: {prev}");

        output.remove_voice(1);
        let fade = output.render_frames(512);
        // Sample-to-sample step across removal must stay tiny (no hard cut click).
        let mut last = prev;
        let mut max_step = 0.0f32;
        for frame in fade.as_chunks::<2>().0 {
            max_step = max_step.max((frame[0] - last).abs());
            last = frame[0];
        }
        assert!(
            max_step < 0.02,
            "RemoveVoice caused a mid-waveform click: max_step={max_step:.4}"
        );
        assert_eq!(last, 0.0, "voice must reach exact silence after 5 ms de-click");
        // Audio thread must NOT have dropped the PCM buffer yet — it sits in `trash` until main-thread reap.
        assert!(
            weak_pcm.upgrade().is_some(),
            "PCM should be staged in trash, not dropped on RT thread"
        );
        output.reap_retired();
        assert!(
            weak_pcm.upgrade().is_none(),
            "main-thread reap_retired must drop staged PCM"
        );
    }

    #[test]
    fn default_device_switch_triggers_reopen_only_when_active_device_changes() {
        let host = cpal::default_host().id();
        let speakers = DeviceId(host, "BuiltInSpeakerDevice".into());
        let buds = DeviceId(host, "PixelBudsPro".into());
        assert!(!default_device_changed(None, Some(&speakers)));
        assert!(!default_device_changed(None, None));
        assert!(!default_device_changed(Some(&speakers), Some(&speakers)));
        assert!(default_device_changed(Some(&speakers), Some(&buds)));
        assert!(default_device_changed(Some(&speakers), None));
    }

    /// 5.1 surround reverb reaches rear channels, and a 5.1 voice surviving onto stereo folds center/rears instead of
    /// dropping them.
    #[test]
    fn surround_reverb_reaches_rears_and_surround_voice_folds_to_stereo() {
        let out51 = AudioOutput::headless_with_format(48_000, 6);
        out51.set_reverb_design(
            0,
            ReverbDesign::of(&ReverbProps {
                room: 0,
                decay_time: 1.5,
                reflections: 0,
                reverb: 0,
                ..ReverbProps::OFF
            }),
        );
        let controls = Arc::new(Controls::new(SpeakerMode::Surround51));
        controls.set_speakers([0.0; MAX_SPEAKERS]);
        controls.set_wet(0.5, 0);
        let pcm = Arc::new(PcmData {
            samples: vec![i16::MAX / 2; 1024],
            rate: 48_000,
            channels: 1,
            markers: Vec::new(),
        });
        out51.add_voice(VoiceStream::new(1, pcm.clone(), controls, 0, 0, false));
        let rendered = out51.render_frames(4096);
        let rear_peak = rendered
            .as_chunks::<6>()
            .0
            .iter()
            .fold(0.0f32, |m, f| m.max(f[4].abs()).max(f[5].abs()));
        assert!(rear_peak > 1e-3, "expected 5.1 reverb on rear surrounds: {rear_peak}");

        // Surround 5.1 voice with center-only gain playing on a 2-ch stereo output must fold center into L/R.
        let out2 = AudioOutput::headless_with_format(48_000, 2);
        let c_only = Arc::new(Controls::new(SpeakerMode::Surround51));
        c_only.set_speakers([0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        out2.add_voice(VoiceStream::new(2, pcm, c_only, 0, 0, false));
        let folded = out2.render_frames(512);
        let stereo_peak = folded.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
        assert!(
            stereo_peak > 0.2,
            "expected center channel folded to stereo on 2-ch output: {stereo_peak}"
        );
    }
}
