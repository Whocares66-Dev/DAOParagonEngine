//! Lock-free voice controls and synchronous block-based voice resampling/filtering for the software mixer.

use crate::audio::mpeg_stream::{MpegStreamHandle, WaveAudio};
use crate::audio::reverb::NO_SEND;
use crate::audio::soundbank::PcmData;
use paragon_core::audio::reverb::INSTANCES;
use paragon_core::audio::voice::{MAX_SPEAKERS, SpeakerMode, lowpass_simple_coeff};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

/// Maximum frames processed per control poll inside a mixer block (~5.8 ms at 44.1 kHz).
const MAX_SUBBLOCK: usize = 256;

/// Lock-free per-voice parameters shared between [`super::Mixer`] (main thread) and [`VoiceStream`] (audio thread).
#[derive(Debug)]
pub struct Controls {
    /// The speaker layout fixed at voice start (`speaker_mode`).
    pub(super) speakers: SpeakerMode,
    /// Per-speaker dry gain in the layout's channel order.
    gain: [AtomicU32; MAX_SPEAKERS],
    speed: AtomicU32,
    cutoff: [AtomicU32; 2],
    /// Dry-only low-pass cutoff in Hz (`0.0` for bypassed), applied strictly after the wet reverb send so occluded
    /// and distant direct sound is muffled (`fmodex.dll` `0x10007209`, `0x1004ad59`) while reverb sends stay open.
    dry_lowpass: AtomicU32,
    /// Unpanned mono wet send gain (after volume, 3-D attenuation, cone, and `reverb_wet`; unaffected by dry occlusion)
    /// and the target reverb instance (`0..3`, or [`NO_SEND`]).
    wet: AtomicU32,
    send: AtomicU32,
    /// The voice is held where it is (`Event::setPaused`): plays silence and does not advance.
    paused: AtomicBool,
    /// A virtual voice keeps its playback clock, but skips sampling, filtering, and reverb.
    virtualized: AtomicBool,
    /// Target frame to seek to, plus one (`0` for none): `SetChannelGroupPositionMs` (0x005BF470).
    seek: AtomicU64,
    /// Hardware playback position in microseconds, written by the audio thread (`0` until first rendered block).
    position_us: AtomicU64,
    /// Set to `true` by the audio thread once at least one block has been rendered for this voice.
    rendered: AtomicBool,
    /// Set to `true` by the audio thread when a non-looping voice reaches the end of its wave.
    finished: AtomicBool,
}

impl Default for Controls {
    fn default() -> Self {
        Self::new(SpeakerMode::Stereo)
    }
}

impl Controls {
    pub(crate) fn new(speakers: SpeakerMode) -> Self {
        Self {
            speakers,
            gain: Default::default(),
            speed: AtomicU32::new(1.0f32.to_bits()),
            cutoff: Default::default(),
            dry_lowpass: AtomicU32::new(0.0f32.to_bits()),
            wet: AtomicU32::new(0.0f32.to_bits()),
            send: AtomicU32::new(NO_SEND),
            paused: AtomicBool::new(false),
            virtualized: AtomicBool::new(false),
            seek: AtomicU64::new(0),
            position_us: AtomicU64::new(0),
            rendered: AtomicBool::new(false),
            finished: AtomicBool::new(false),
        }
    }

    pub(super) fn set_modulation(&self, modulation: super::timeline::Modulation) {
        self.speed.store(modulation.speed.to_bits(), Ordering::Relaxed);
        store_pair(&self.cutoff, modulation.lowpass, modulation.highpass);
    }

    pub(super) fn set_dry_lowpass(&self, hz: f32) {
        self.dry_lowpass.store(hz.to_bits(), Ordering::Relaxed);
    }

    pub(super) fn dry_lowpass(&self) -> f32 {
        f32::from_bits(self.dry_lowpass.load(Ordering::Relaxed))
    }

    pub(super) fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::Relaxed);
    }

    pub(super) fn set_virtual(&self, silent: bool) {
        if silent {
            self.set(0.0, 0.0);
            self.set_wet(0.0, NO_SEND);
        }
        self.virtualized.store(silent, Ordering::Relaxed);
    }

    fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }

    pub(super) fn seek_to(&self, frame: usize) {
        self.finished.store(false, Ordering::Relaxed);
        self.seek.store(frame as u64 + 1, Ordering::Relaxed);
    }

    fn take_seek(&self) -> Option<usize> {
        match self.seek.swap(0, Ordering::Relaxed) {
            0 => None,
            frame => Some((frame - 1) as usize),
        }
    }

    pub(crate) fn set_wet(&self, gain: f32, send: u32) {
        self.wet.store(gain.to_bits(), Ordering::Relaxed);
        self.send.store(send, Ordering::Relaxed);
    }

    pub(crate) fn wet(&self) -> (f32, u32) {
        (
            f32::from_bits(self.wet.load(Ordering::Relaxed)),
            self.send.load(Ordering::Relaxed),
        )
    }

    #[cfg(test)]
    pub(super) fn speed(&self) -> f32 {
        f32::from_bits(self.speed.load(Ordering::Relaxed))
    }

    /// Set only the front pair, clearing every other speaker.
    pub(crate) fn set(&self, left: f32, right: f32) {
        let mut gains = [0.0; MAX_SPEAKERS];
        (gains[0], gains[1]) = (left, right);
        self.set_speakers(gains);
    }

    pub(crate) fn set_speakers(&self, gains: [f32; MAX_SPEAKERS]) {
        for (a, g) in self.gain.iter().zip(gains) {
            a.store(g.to_bits(), Ordering::Relaxed);
        }
    }

    pub(crate) fn get(&self) -> [f32; MAX_SPEAKERS] {
        load_array(&self.gain)
    }

    /// Playback position reported by the audio thread, in seconds, once the voice has begun rendering.
    pub(crate) fn hardware_position_secs(&self) -> Option<f32> {
        self.rendered
            .load(Ordering::Acquire)
            .then(|| self.position_us.load(Ordering::Relaxed) as f32 * 1e-6)
    }

    /// Whether the audio thread has reached the end of this non-looping voice.
    pub(crate) fn is_finished(&self) -> bool {
        self.finished.load(Ordering::Acquire)
    }

    /// Marks a voice finished (used in unit tests simulating hardware playback completion).
    #[cfg(test)]
    pub(crate) fn mark_finished(&self) {
        self.finished.store(true, Ordering::Release);
    }
}

/// Writes a left and right float as the bits of two atomics.
fn store_pair(pair: &[AtomicU32; 2], a: f32, b: f32) {
    pair[0].store(a.to_bits(), Ordering::Relaxed);
    pair[1].store(b.to_bits(), Ordering::Relaxed);
}

/// Loads `N` float atomics.
fn load_array<const N: usize>(pair: &[AtomicU32; N]) -> [f32; N] {
    pair.each_ref().map(|a| f32::from_bits(a.load(Ordering::Relaxed)))
}

/// One-pole high-pass DC-blocker smoothing coefficient for cutoff `hz` at sample rate `rate`.
#[inline]
fn highpass_coeff(hz: f32, rate: f32) -> f32 {
    if !hz.is_finite() || hz <= 0.0 {
        0.0
    } else {
        1.0 - f64::from(-std::f32::consts::TAU * hz / rate.max(1.0)).exp() as f32
    }
}

/// Flushes subnormals and non-finite values in recursive filter state.
#[inline]
fn flush_denormal(x: f32) -> f32 {
    if x.is_finite() && x.abs() >= 1e-30 { x } else { 0.0 }
}

enum StreamPull {
    Frame([i16; 2]),
    Underrun,
    Eof,
}

/// Real-time audio-thread consumer over a bounded background [`MpegStreamHandle`].
struct StreamReader {
    handle: Arc<MpegStreamHandle>,
    chunk: Vec<i16>,
    at: usize,
    curr: [i16; 2],
    next: [i16; 2],
    primed: bool,
    eof: bool,
    pending_seek: Option<usize>,
}

impl StreamReader {
    fn new(handle: Arc<MpegStreamHandle>) -> Self {
        let ch = usize::from(handle.channels().max(1));
        Self {
            handle,
            chunk: Vec::with_capacity(4096 * ch),
            at: 0,
            curr: [0; 2],
            next: [0; 2],
            primed: false,
            eof: false,
            pending_seek: None,
        }
    }

    fn flush_pending_seek(&mut self) {
        if let Some(frame) = self.pending_seek
            && self.handle.try_request_seek(frame)
        {
            self.pending_seek = None;
        }
    }

    fn request_seek(&mut self, frame: usize) {
        self.chunk.clear();
        self.at = 0;
        self.primed = false;
        self.eof = false;
        self.pending_seek = (!self.handle.try_request_seek(frame)).then_some(frame);
    }

    fn pull_frame(&mut self) -> StreamPull {
        let ch = usize::from(self.handle.channels().max(1));
        if self.at + ch > self.chunk.len() {
            self.chunk.clear();
            self.at = 0;
            let Some(finished) = self.handle.try_drain(&mut self.chunk, 4096 * ch) else {
                return StreamPull::Underrun;
            };
            if self.chunk.len() < ch {
                return if finished {
                    StreamPull::Eof
                } else {
                    StreamPull::Underrun
                };
            }
        }
        let left = self.chunk[self.at];
        let right = if ch > 1 { self.chunk[self.at + 1] } else { left };
        self.at += ch;
        StreamPull::Frame([left, right])
    }

    /// Ensures `curr` and `next` hold valid frames; returns `Some(true)` if ready, `Some(false)` on underrun, or
    /// `None` on EOF.
    fn ensure_primed(&mut self) -> Option<bool> {
        if self.primed {
            return Some(true);
        }
        match self.pull_frame() {
            StreamPull::Frame(first) => {
                self.curr = first;
                match self.pull_frame() {
                    StreamPull::Frame(second) => self.next = second,
                    StreamPull::Eof => {
                        self.next = first;
                        self.eof = true;
                    }
                    StreamPull::Underrun => self.next = first,
                }
                self.primed = true;
                Some(true)
            }
            StreamPull::Underrun => Some(false),
            StreamPull::Eof => None,
        }
    }

    #[inline]
    fn sample_linear(&self, t: f32, scale: f32) -> [f32; 2] {
        [
            (f32::from(self.curr[0]) + (f32::from(self.next[0]) - f32::from(self.curr[0])) * t) * scale,
            (f32::from(self.curr[1]) + (f32::from(self.next[1]) - f32::from(self.curr[1])) * t) * scale,
        ]
    }

    /// Advances the stream by `whole` source frames; returns `false` once EOF is consumed.
    fn advance(&mut self, whole: usize) -> bool {
        for _ in 0..whole {
            if self.eof {
                return false;
            }
            self.curr = self.next;
            match self.pull_frame() {
                StreamPull::Frame(s) => self.next = s,
                StreamPull::Eof => {
                    self.eof = true;
                    self.next = self.curr;
                }
                StreamPull::Underrun => self.next = [0; 2],
            }
        }
        true
    }

    /// Discards `whole` source frames while virtualized; returns `false` on EOF.
    fn skip_virtual(&mut self, whole: usize) -> bool {
        if whole > 0 {
            self.primed = false;
        }
        for _ in 0..whole {
            if matches!(self.pull_frame(), StreamPull::Eof) {
                return false;
            }
        }
        true
    }
}

enum VoiceSource {
    Pcm(Arc<PcmData>),
    Stream(StreamReader),
}

impl VoiceSource {
    fn from_wave(audio: WaveAudio) -> Self {
        match audio {
            WaveAudio::Pcm(pcm) => Self::Pcm(pcm),
            WaveAudio::Stream(handle) => Self::Stream(StreamReader::new(handle)),
        }
    }

    fn rate(&self) -> u32 {
        match self {
            Self::Pcm(p) => p.rate,
            Self::Stream(s) => s.handle.rate(),
        }
    }

    fn channels(&self) -> u16 {
        match self {
            Self::Pcm(p) => p.channels,
            Self::Stream(s) => s.handle.channels(),
        }
    }
}

/// Audio-thread playback state for one mixer voice, rendered synchronously into dry speakers and mono reverb buses.
pub struct VoiceStream {
    pub(crate) id: u64,
    source: VoiceSource,
    controls: Arc<Controls>,
    looping: bool,
    pub(crate) frame: usize,
    fraction: f64,
    lead_frames: f64,
    speed: f32,
    cutoff: [f32; 2],
    lp_coeff: f32,
    hp_coeff: f32,
    low: [f32; 2],
    high_dc: [f32; 2],
    dry_cutoff: f32,
    dry_coeff: f32,
    dry_low: [f32; 2],
    current: [f32; MAX_SPEAKERS],
    target: [f32; MAX_SPEAKERS],
    wet: f32,
    wet_target: f32,
    send: u32,
    paused: bool,
    virtualized: bool,
    removing: bool,
    pause_gain: f32,
    virtual_gain: f32,
    stop_gain: f32,
    last_pair: [f32; 2],
    seek_xfade: f32,
    played_out_frames: u64,
    played_src_frames: f64,
    /// Output sample rate for which cached filter coefficients were computed.
    coeff_rate: f32,
}

impl VoiceStream {
    #[cfg(test)]
    pub(crate) fn new(
        id: u64,
        pcm: Arc<PcmData>,
        controls: Arc<Controls>,
        start: usize,
        lead: usize,
        looping: bool,
    ) -> Self {
        Self::from_wave(id, WaveAudio::Pcm(pcm), controls, start, lead, looping)
    }

    pub(crate) fn from_wave(
        id: u64,
        audio: WaveAudio,
        controls: Arc<Controls>,
        start: usize,
        lead: usize,
        looping: bool,
    ) -> Self {
        let target = controls.get();
        Self {
            id,
            source: VoiceSource::from_wave(audio),
            controls,
            looping,
            frame: start,
            fraction: 0.0,
            lead_frames: lead as f64,
            speed: 1.0,
            cutoff: [0.0; 2],
            lp_coeff: 1.0,
            hp_coeff: 0.0,
            low: [0.0; 2],
            high_dc: [0.0; 2],
            dry_cutoff: 0.0,
            dry_coeff: 1.0,
            dry_low: [0.0; 2],
            current: target,
            target,
            wet: 0.0,
            wet_target: 0.0,
            send: NO_SEND,
            paused: false,
            virtualized: false,
            removing: false,
            pause_gain: 1.0,
            virtual_gain: 1.0,
            stop_gain: 1.0,
            last_pair: [0.0; 2],
            seek_xfade: 0.0,
            played_out_frames: 0,
            played_src_frames: start as f64,
            coeff_rate: 0.0,
        }
    }

    /// Requests a short de-clicked fade-out (~5 ms) before retiring this voice, preventing mid-waveform pops on
    /// immediate stops and channel steals.
    pub(crate) fn request_stop(&mut self) {
        self.removing = true;
    }

    #[inline]
    fn is_silent(&self, mix_channels: usize) -> bool {
        self.wet.abs() < 1e-5 && self.current[..mix_channels].iter().all(|g| g.abs() < 1e-5)
    }

    fn poll_controls(&mut self, device_rate: f32) {
        let speed = f32::from_bits(self.controls.speed.load(Ordering::Relaxed));
        self.speed = if speed.is_finite() { speed.max(0.0) } else { 1.0 };

        let rate_changed = self.coeff_rate != device_rate;
        let cutoff = load_array(&self.controls.cutoff);
        if rate_changed || cutoff != self.cutoff {
            self.cutoff = cutoff;
            self.lp_coeff = lowpass_simple_coeff(cutoff[0], device_rate);
            self.hp_coeff = highpass_coeff(cutoff[1], device_rate);
        }
        let dry_cutoff = self.controls.dry_lowpass();
        if rate_changed || dry_cutoff != self.dry_cutoff {
            self.dry_cutoff = dry_cutoff;
            self.dry_coeff = lowpass_simple_coeff(dry_cutoff, device_rate);
        }
        self.coeff_rate = device_rate;

        self.target = self.controls.get();
        (self.wet_target, self.send) = self.controls.wet();
        self.paused = self.controls.is_paused();
        let silent = self.controls.virtualized.load(Ordering::Relaxed);
        if self.played_out_frames == 0 {
            if self.paused {
                self.pause_gain = 0.0;
            }
            if silent {
                self.virtual_gain = 0.0;
                self.current.fill(0.0);
                self.wet = 0.0;
                self.low.fill(0.0);
                self.high_dc.fill(0.0);
                self.dry_low.fill(0.0);
            }
        }
        self.virtualized = silent;

        if let VoiceSource::Stream(stream) = &mut self.source {
            stream.flush_pending_seek();
        }

        if let Some(frame) = self.controls.take_seek() {
            if self.played_out_frames > 0 {
                self.seek_xfade = 1.0;
            }
            self.frame = frame;
            self.lead_frames = 0.0;
            self.fraction = 0.0;
            self.low = [0.0; 2];
            self.high_dc = [0.0; 2];
            self.dry_low = [0.0; 2];
            let pcm_rate = u64::from(self.source.rate().max(1));
            self.played_out_frames = (frame as u64).saturating_mul(device_rate as u64) / pcm_rate;
            self.played_src_frames = frame as f64;
            if let VoiceSource::Stream(stream) = &mut self.source {
                stream.request_seek(frame);
            }
        }
    }

    #[inline]
    fn advance(&mut self, step: f64) {
        self.fraction += step;
        let whole = self.fraction as usize;
        self.frame += whole;
        self.fraction -= whole as f64;
    }

    /// Mixes `num_frames` output frames at `device_rate` / `out_channels` into `out` and mono `reverb_in`.
    /// Returns `true` while the voice remains active, or `false` once a non-looping voice finishes.
    pub(crate) fn mix_block(
        &mut self,
        out: &mut [f32],
        reverb_in: &mut [Vec<f32>; INSTANCES],
        out_channels: usize,
        device_rate: u32,
    ) -> bool {
        let num_frames = out.len() / out_channels.max(1);
        let rate_f = device_rate.max(1) as f32;
        let rate_d = f64::from(device_rate.max(1));
        let pcm_rate_d = f64::from(self.source.rate().max(1));
        let lead_step = pcm_rate_d / rate_d;
        let ramp = (1.0 / (rate_f * 0.015)).min(1.0);
        let declick = (1.0 / (rate_f * 0.005)).min(1.0);
        let ch = usize::from(self.source.channels().max(1));
        let scale = 1.0 / f32::from(i16::MAX);
        let speakers = self.controls.speakers;
        let speaker_channels = speakers.channels();
        let fold_to_stereo = out_channels == 2 && speaker_channels > 2;
        let mix_channels = out_channels.min(speaker_channels);

        let mut offset = 0;
        let mut alive = true;
        while offset < num_frames {
            self.poll_controls(rate_f);
            let sub_end = (offset + MAX_SUBBLOCK).min(num_frames);
            let step = (pcm_rate_d * f64::from(self.speed)) / rate_d;

            for (local_f, out_frame) in out[offset * out_channels..sub_end * out_channels]
                .chunks_exact_mut(out_channels)
                .enumerate()
            {
                let f = offset + local_f;
                if self.removing {
                    if self.stop_gain <= 0.0 || self.is_silent(speaker_channels) {
                        alive = false;
                        break;
                    }
                    self.stop_gain = (self.stop_gain - declick).max(0.0);
                }
                if self.paused {
                    if self.pause_gain <= 0.0 {
                        if self.removing {
                            alive = false;
                            break;
                        }
                        continue;
                    }
                    self.pause_gain = (self.pause_gain - declick).max(0.0);
                } else if self.pause_gain < 1.0 {
                    self.pause_gain = (self.pause_gain + declick).min(1.0);
                }
                self.played_out_frames += 1;

                if self.lead_frames > 0.0 {
                    self.lead_frames = (self.lead_frames - lead_step).max(0.0);
                    continue;
                }
                if let VoiceSource::Pcm(pcm) = &self.source {
                    let frames = pcm.frames();
                    if frames == 0 {
                        alive = false;
                        break;
                    }
                    if self.frame >= frames {
                        if !self.looping {
                            alive = false;
                            break;
                        }
                        self.frame %= frames;
                    }
                }
                if self.virtualized {
                    if self.virtual_gain <= 0.0 {
                        if self.removing {
                            alive = false;
                            break;
                        }
                        match &mut self.source {
                            VoiceSource::Pcm(_) => self.advance(step),
                            VoiceSource::Stream(stream) => {
                                self.fraction += step;
                                let whole = self.fraction as usize;
                                self.fraction -= whole as f64;
                                self.frame += whole;
                                if !stream.skip_virtual(whole) {
                                    alive = false;
                                    break;
                                }
                            }
                        }
                        self.played_src_frames += step;
                        continue;
                    }
                    self.virtual_gain = (self.virtual_gain - declick).max(0.0);
                    if self.virtual_gain == 0.0 {
                        self.current.fill(0.0);
                        self.wet = 0.0;
                        self.low.fill(0.0);
                        self.high_dc.fill(0.0);
                        self.dry_low.fill(0.0);
                    }
                } else if self.virtual_gain < 1.0 {
                    self.virtual_gain = (self.virtual_gain + declick).min(1.0);
                }

                // Single-pass linear resampling (`FMOD_DSP_RESAMPLER_LINEAR`) from source rate * pitch speed directly
                // to `device_rate` (zero overshoot on low-rate IMA ADPCM transients, matching vanilla FMOD Ex).
                let mut pair = [0.0f32; 2];
                match &mut self.source {
                    VoiceSource::Pcm(pcm) => {
                        let frames = pcm.frames();
                        let samples = &pcm.samples;
                        if (step - 1.0).abs() < 1e-9 && self.fraction == 0.0 {
                            let at = self.frame * ch;
                            for (side, sample) in pair.iter_mut().enumerate() {
                                let c = side.min(ch - 1);
                                *sample = f32::from(samples[at + c]) * scale;
                            }
                            self.frame += 1;
                        } else {
                            let next = if self.looping {
                                if self.frame + 1 < frames { self.frame + 1 } else { 0 }
                            } else {
                                (self.frame + 1).min(frames - 1)
                            };
                            let (b0, b1) = (self.frame * ch, next * ch);
                            let t = self.fraction as f32;
                            for (side, sample) in pair.iter_mut().enumerate() {
                                let c = side.min(ch - 1);
                                let a = f32::from(samples[b0 + c]);
                                let b = f32::from(samples[b1 + c]);
                                *sample = (a + (b - a) * t) * scale;
                            }
                            self.advance(step);
                        }
                    }
                    VoiceSource::Stream(stream) => {
                        match stream.ensure_primed() {
                            Some(true) => {}
                            Some(false) => continue,
                            None => {
                                alive = false;
                                break;
                            }
                        }
                        pair = stream.sample_linear(self.fraction as f32, scale);
                        self.fraction += step;
                        let whole = self.fraction as usize;
                        self.fraction -= whole as f64;
                        self.frame += whole;
                        if !stream.advance(whole) {
                            alive = false;
                            break;
                        }
                    }
                }
                self.played_src_frames += step;
                if self.seek_xfade > 0.0 {
                    let a = self.seek_xfade;
                    pair[0] = self.last_pair[0] * a + pair[0] * (1.0 - a);
                    pair[1] = self.last_pair[1] * a + pair[1] * (1.0 - a);
                    self.seek_xfade = (self.seek_xfade - declick).max(0.0);
                }
                self.last_pair = pair;

                // Layer low-pass (FMOD_DSP_LOWPASS_SIMPLE) and high-pass filters (bumpless bypass on `self.low`).
                for (side, sample) in pair.iter_mut().enumerate() {
                    if self.cutoff[0] > 0.0 {
                        self.low[side] = flush_denormal(self.low[side] + self.lp_coeff * (*sample - self.low[side]));
                        *sample = self.low[side];
                    } else {
                        self.low[side] = *sample;
                    }
                    if self.cutoff[1] > 0.0 {
                        self.high_dc[side] =
                            flush_denormal(self.high_dc[side] + self.hp_coeff * (*sample - self.high_dc[side]));
                        *sample -= self.high_dc[side];
                    }
                }

                // Smooth dry speaker gains and wet send gain over 15 ms at the output device rate.
                for ch_idx in 0..speaker_channels {
                    self.current[ch_idx] += (self.target[ch_idx] - self.current[ch_idx]) * ramp;
                }
                self.wet += (self.wet_target - self.wet) * ramp;

                let env = self.pause_gain * self.virtual_gain * self.stop_gain;

                // Synchronous unpanned mono wet send into the target reverb instance (zero latency, no ring buffer).
                let send = self.send as usize;
                if send < INSTANCES && self.wet != 0.0 && env != 0.0 {
                    let mono = 0.5 * (pair[0] + pair[1]);
                    if mono.is_finite() {
                        reverb_in[send][f] += mono * self.wet * env;
                    }
                }

                // Dry-only occlusion + distance air-absorption low-pass (`fmodex.dll` `0x10007209`, `0x1004ad59`).
                if self.dry_cutoff > 0.0 {
                    for side in 0..2 {
                        self.dry_low[side] =
                            flush_denormal(self.dry_low[side] + self.dry_coeff * (pair[side] - self.dry_low[side]));
                        pair[side] = self.dry_low[side];
                    }
                } else {
                    self.dry_low = pair;
                }

                // Accumulate dry channels into the shared master mix buffer (single master soft-limiter runs later).
                // If a surround voice survives a hot-swap onto a stereo output, fold its speaker gains cleanly.
                if fold_to_stereo {
                    let folded = SpeakerMode::Stereo.event_gains(self.current);
                    out_frame[0] += pair[0] * folded[0] * env;
                    out_frame[1] += pair[1] * folded[1] * env;
                } else {
                    for (ch_idx, dst) in out_frame.iter_mut().enumerate().take(mix_channels) {
                        *dst += speakers.source(ch_idx, pair) * self.current[ch_idx] * env;
                    }
                }
            }

            if !alive {
                break;
            }
            offset = sub_end;
        }

        let pos_us = (self.played_src_frames.max(0.0) * 1_000_000.0 / pcm_rate_d) as u64;
        self.controls.position_us.store(pos_us, Ordering::Relaxed);
        self.controls.rendered.store(true, Ordering::Release);
        if !alive {
            self.controls.finished.store(true, Ordering::Release);
        }
        alive
    }
}
