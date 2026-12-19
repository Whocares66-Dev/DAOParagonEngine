//! Audio-thread decoding, atomic controls, and smoothed dry and wet gains.

use crate::audio::reverb::{BusOut, NO_SEND, ReverbBuses, ReverbInstance, SendTap};
use crate::audio::soundbank::PcmData;
use bevy::audio::{ChannelCount, Decodable, SampleRate, Source};
use bevy::prelude::*;
use paragon_core::audio::voice::{MAX_SPEAKERS, SpeakerMode};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

/// The gains a voice's source reads each few hundred samples.
#[derive(Debug)]
pub struct Controls {
    /// The layout its source plays out in, fixed at its start (`speaker_mode`).
    pub(super) speakers: SpeakerMode,
    /// Each of the layout's speakers' gain, in its channel order.
    gain: [AtomicU32; MAX_SPEAKERS],
    speed: AtomicU32,
    cutoff: [AtomicU32; 2],
    /// Dry-only low-pass cutoff in Hz (`0.0` for bypassed), applied strictly after the wet reverb send so occluded
    /// and distant direct sound is muffled while reverb wet sends remain un-occluded.
    dry_lowpass: AtomicU32,
    /// The gains of the wet send (the voice's volume and 3-D gain without the occlusion, which lowers the dry alone),
    /// and the reverb instance it goes to ([`NO_SEND`] for none).
    wet: [AtomicU32; 2],
    send: AtomicU32,
    /// The voice is held where it is (`Event::setPaused`): its source plays silence and does not move on.
    paused: AtomicBool,
    /// A virtual voice keeps its playback clock, but skips sampling, filtering and reverb.
    virtualized: AtomicBool,
    /// A place to move to, in frames, plus one (0 for none): `SetChannelGroupPositionMs` (0x005BF470).
    seek: AtomicU64,
}

impl Default for Controls {
    fn default() -> Self {
        Self::new(SpeakerMode::Stereo)
    }
}

impl Controls {
    pub(super) fn new(speakers: SpeakerMode) -> Self {
        Self {
            speakers,
            gain: Default::default(),
            speed: AtomicU32::new(1.0f32.to_bits()),
            cutoff: Default::default(),
            dry_lowpass: AtomicU32::new(0.0f32.to_bits()),
            wet: Default::default(),
            send: AtomicU32::new(NO_SEND),
            paused: AtomicBool::new(false),
            virtualized: AtomicBool::new(false),
            seek: AtomicU64::new(0),
        }
    }
}

impl Controls {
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
            self.set_wet(0.0, 0.0, NO_SEND);
        }
        self.virtualized.store(silent, Ordering::Relaxed);
    }

    fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }

    pub(super) fn seek_to(&self, frame: usize) {
        self.seek.store(frame as u64 + 1, Ordering::Relaxed);
    }

    fn take_seek(&self) -> Option<usize> {
        match self.seek.swap(0, Ordering::Relaxed) {
            0 => None,
            frame => Some((frame - 1) as usize),
        }
    }

    pub(super) fn set_wet(&self, left: f32, right: f32, send: u32) {
        store_pair(&self.wet, left, right);
        self.send.store(send, Ordering::Relaxed);
    }

    pub(super) fn wet(&self) -> ([f32; 2], u32) {
        (load_pair(&self.wet), self.send.load(Ordering::Relaxed))
    }

    #[cfg(test)]
    pub(super) fn speed(&self) -> f32 {
        f32::from_bits(self.speed.load(Ordering::Relaxed))
    }

    /// Set only the front pair, clearing every other speaker.
    pub(super) fn set(&self, left: f32, right: f32) {
        let mut gains = [0.0; MAX_SPEAKERS];
        (gains[0], gains[1]) = (left, right);
        self.set_speakers(gains);
    }

    pub(super) fn set_speakers(&self, gains: [f32; MAX_SPEAKERS]) {
        for (a, g) in self.gain.iter().zip(gains) {
            a.store(g.to_bits(), Ordering::Relaxed);
        }
    }

    pub(super) fn get(&self) -> [f32; MAX_SPEAKERS] {
        load_pair(&self.gain)
    }
}

/// Writes a left and right gain as the bits of two atomics.
fn store_pair(pair: &[AtomicU32; 2], left: f32, right: f32) {
    pair[0].store(left.to_bits(), Ordering::Relaxed);
    pair[1].store(right.to_bits(), Ordering::Relaxed);
}

/// The gains [`store_pair`] or [`Controls::set_speakers`] wrote.
fn load_pair<const N: usize>(pair: &[AtomicU32; N]) -> [f32; N] {
    pair.each_ref().map(|a| f32::from_bits(a.load(Ordering::Relaxed)))
}

/// A wave to play: the asset a voice's entity carries.
#[derive(Asset, TypePath, Clone)]
pub struct Clip {
    pub(super) pcm: Arc<PcmData>,
    pub(super) controls: Arc<Controls>,
    /// Where in the wave it starts, in frames, and the silence before it (to start on a marker).
    pub(super) start: usize,
    pub(super) lead: usize,
    pub(super) looping: bool,
    /// The reverb buses its wet send goes to, (reverb.rs).
    pub(super) tap: Option<Arc<ReverbBuses>>,
    /// Not a wave: this reverb instance's output (reverb.rs), which never ends.
    pub(super) bus: Option<Arc<ReverbInstance>>,
}

/// One-pole low-pass filter smoothing coefficient for cutoff `hz` at sample rate `rate`.
#[inline]
fn lowpass_coeff(hz: f32, rate: f32) -> f32 {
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

/// 4-point Catmull-Rom (Hermite) cubic interpolation between `y1` (at `t = 0`) and `y2` (at `t = 1`).
#[inline]
fn hermite_cubic(y0: f32, y1: f32, y2: f32, y3: f32, t: f32) -> f32 {
    let c0 = y1;
    let c1 = 0.5 * (y2 - y0);
    let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
    let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
    ((c3 * t + c2) * t + c1) * t + c0
}

/// [`Clip`] played: its layout's channels out of any channels, each speaker its side of the wave times its gain.
pub struct ClipDecoder {
    clip: Clip,
    pub(super) frame: usize,
    fraction: f32,
    speed: f32,
    cutoff: [f32; 2],
    coefficient: [f32; 2],
    low: [f32; 2],
    high_dc: [f32; 2],
    dry_cutoff: f32,
    dry_coeff: f32,
    dry_low: [f32; 2],
    lead: usize,
    /// The output channel to give next.
    phase: usize,
    pair: [f32; 2],
    current: [f32; MAX_SPEAKERS],
    target: [f32; MAX_SPEAKERS],
    since: u32,
    ramp: f32,
    tap: Option<SendTap>,
    wet: [f32; 2],
    wet_target: [f32; 2],
    send: u32,
    out: Option<BusOut>,
    paused: bool,
    virtualized: bool,
}

impl ClipDecoder {
    fn new(clip: &Clip) -> Self {
        let ramp = (1.0 / (clip.pcm.rate.max(1) as f32 * 0.015)).min(1.0);
        let target = clip.controls.get();
        Self {
            clip: clip.clone(),
            frame: clip.start,
            fraction: 0.0,
            speed: 1.0,
            cutoff: [0.0; 2],
            coefficient: [0.0; 2],
            low: [0.0; 2],
            high_dc: [0.0; 2],
            dry_cutoff: 0.0,
            dry_coeff: 0.0,
            dry_low: [0.0; 2],
            lead: clip.lead,
            phase: 0,
            pair: [0.0; 2],
            current: target,
            target,
            since: 0,
            ramp,
            tap: clip
                .tap
                .as_ref()
                .map(|b| SendTap::new(b.clone(), clip.pcm.rate as f32, 1.0)),
            wet: [0.0; 2],
            wet_target: [0.0; 2],
            send: NO_SEND,
            out: clip.bus.clone().map(BusOut::new),
            paused: false,
            virtualized: false,
        }
    }

    fn advance(&mut self) {
        self.fraction += self.speed;
        self.frame += self.fraction as usize;
        self.fraction = self.fraction.fract();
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
            self.frame %= frames;
        }
        if self.virtualized {
            self.advance();
            return Some([0.0; 2]);
        }
        let ch = usize::from(self.clip.pcm.channels.max(1));
        let s = &self.clip.pcm.samples;
        let scale = 1.0 / f32::from(i16::MAX);
        let mut pair = [0.0; 2];
        if self.speed == 1.0 && self.fraction == 0.0 {
            let at = self.frame * ch;
            for (side, sample) in pair.iter_mut().enumerate() {
                let c = side.min(ch - 1);
                *sample = f32::from(s[at + c]) * scale;
            }
            self.frame += 1;
        } else {
            let (i0, i1, i2, i3) = if self.clip.looping {
                (
                    if self.frame == 0 { frames - 1 } else { self.frame - 1 },
                    self.frame,
                    if self.frame + 1 < frames { self.frame + 1 } else { 0 },
                    (self.frame + 2) % frames,
                )
            } else {
                let last = frames - 1;
                (
                    self.frame.saturating_sub(1),
                    self.frame,
                    (self.frame + 1).min(last),
                    (self.frame + 2).min(last),
                )
            };
            let (b0, b1, b2, b3) = (i0 * ch, i1 * ch, i2 * ch, i3 * ch);
            let t = self.fraction;
            for (side, sample) in pair.iter_mut().enumerate() {
                let c = side.min(ch - 1);
                *sample = hermite_cubic(
                    f32::from(s[b0 + c]),
                    f32::from(s[b1 + c]),
                    f32::from(s[b2 + c]),
                    f32::from(s[b3 + c]),
                    t,
                ) * scale;
            }
            self.advance();
        }
        for (side, sample) in pair.iter_mut().enumerate() {
            if self.cutoff[0] > 0.0 {
                self.low[side] = flush_denormal(self.low[side] + self.coefficient[0] * (*sample - self.low[side]));
                *sample = self.low[side];
            }
            if self.cutoff[1] > 0.0 {
                self.high_dc[side] =
                    flush_denormal(self.high_dc[side] + self.coefficient[1] * (*sample - self.high_dc[side]));
                *sample -= self.high_dc[side];
            }
        }
        Some(pair)
    }
}

impl Iterator for ClipDecoder {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if let Some(out) = &mut self.out {
            return Some(out.next_sample());
        }
        if self.phase == 0 {
            if self.since == 0 {
                let speed = f32::from_bits(self.clip.controls.speed.load(Ordering::Relaxed));
                self.speed = if speed.is_finite() { speed.max(0.0) } else { 1.0 };
                let rate = self.clip.pcm.rate.max(1) as f32;
                let cutoff = load_pair(&self.clip.controls.cutoff);
                if cutoff != self.cutoff {
                    self.cutoff = cutoff;
                    self.coefficient = cutoff.map(|hz| lowpass_coeff(hz, rate));
                }
                let dry_cutoff = self.clip.controls.dry_lowpass();
                if dry_cutoff != self.dry_cutoff {
                    self.dry_cutoff = dry_cutoff;
                    self.dry_coeff = lowpass_coeff(dry_cutoff, rate);
                }
                self.target = self.clip.controls.get();
                (self.wet_target, self.send) = self.clip.controls.wet();
                self.paused = self.clip.controls.is_paused();
                let silent = self.clip.controls.virtualized.load(Ordering::Relaxed);
                if silent && !self.virtualized {
                    if let Some(tap) = &mut self.tap {
                        tap.push(NO_SEND, [0.0; 2]);
                    }
                    self.current.fill(0.0);
                    self.wet.fill(0.0);
                    self.low.fill(0.0);
                    self.high_dc.fill(0.0);
                    self.dry_low.fill(0.0);
                }
                self.virtualized = silent;
                if let Some(frame) = self.clip.controls.take_seek() {
                    (self.frame, self.lead, self.fraction) = (frame, 0, 0.0);
                    self.low = [0.0; 2];
                    self.high_dc = [0.0; 2];
                    self.dry_low = [0.0; 2];
                }
            }
            // A paused voice holds its place and sounds nothing.
            self.pair = if self.paused { [0.0; 2] } else { self.next_pair()? };
            self.since = (self.since + 1) % 256;
            if self.virtualized {
                self.phase = 1;
                return Some(0.0);
            }
            for (current, target) in self.current.iter_mut().zip(self.target) {
                *current += (target - *current) * self.ramp;
            }
            for i in 0..2 {
                self.wet[i] += (self.wet_target[i] - self.wet[i]) * self.ramp;
            }
            if let Some(tap) = &mut self.tap {
                tap.push(self.send, [self.pair[0] * self.wet[0], self.pair[1] * self.wet[1]]);
            }
            if !self.paused {
                if self.dry_cutoff > 0.0 {
                    for side in 0..2 {
                        self.dry_low[side] = flush_denormal(
                            self.dry_low[side] + self.dry_coeff * (self.pair[side] - self.dry_low[side]),
                        );
                        self.pair[side] = self.dry_low[side];
                    }
                } else {
                    self.dry_low = self.pair;
                }
            }
        }
        let channel = self.phase;
        let speakers = self.clip.controls.speakers;
        self.phase = (channel + 1) % speakers.channels();
        if self.virtualized {
            return Some(0.0);
        }
        Some(paragon_core::audio::voice::soft_limit(
            speakers.source(channel, self.pair) * self.current[channel],
        ))
    }
}

impl Source for ClipDecoder {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        // A reverb bus's output is stereo; a voice's its layout's.
        let n = if self.out.is_some() {
            2
        } else {
            self.clip.controls.speakers.channels()
        };
        ChannelCount::new(n as u16).unwrap_or(ChannelCount::MIN)
    }

    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(self.clip.pcm.rate.max(1)).unwrap_or(SampleRate::MIN)
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

impl Decodable for Clip {
    type Decoder = super::ClipDecoder;

    fn decoder(&self) -> Self::Decoder {
        ClipDecoder::new(self)
    }
}
