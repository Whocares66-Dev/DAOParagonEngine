//! The game's reverb in Paragon's mixer: FMOD's three global reverb instances as three effect buses, the voices'
//! wet sends into them, and the presets they hold (DAOLib dev/AUDIO.md, "Reverb"; core's `reverb` and `audio`).
//!
//! The exe: the renderer's groups 1 to 3 each hold a preset's name and drive FMOD's reverb instance `group - 1` (the
//! listener's preset on group 1, two other configured ones on 2 and 3; 0x005C30A0, 0x005C23E0, 0x005C37F0, 0x005B6B80);
//! an event is wet into exactly one instance, at full send, and dry in the gui, music and master groups (0x005C1B40,
//! 0x005BE6A0, 0x005B69D0, 0x005B69A0; [`paragon_core::audio::reverb_send`]). The wet signal is the channel's, after its
//! volume and 3-D gain, and the occlusion lowers only the dry (the reverb occlusion the exe hands FMOD is always 0,
//! 0x005B6EB0, `occlusion.rs`). The reverb is FMOD's own closed DSP, so the effect here is a design of ours, not a port:
//! a network of eight delay lines in the manner of Jot's feedback delay networks (a Householder feedback matrix, a loop
//! gain per line from the decay time, a one-pole low-pass per line for the high-frequency decay), early taps and
//! two input allpass stages, textbook structures with no code from elsewhere. How the preset's values map onto it is
//! core's [`ReverbDesign`] (INFERRED).
//!
//! Routing in the mixer: a voice's source ([`crate::audio::mixer::ClipDecoder`]) writes its wet signal, resampled to the
//! buses' rate by nearest sample, into the instance's ring ([`ReverbInstance::write`]); the instance's own source
//! ([`BusOut`]) reads the ring, runs the effect and is mixed with the voices by the device's mixer. The wet is sent
//! ahead of the read position by [`LATENCY`] frames, so the order the device pulls its sources in does not matter.

use bevy::prelude::*;
use paragon_core::audio::{ReverbApply, ReverbGroups, ReverbSet};
use paragon_core::reverb::{ReverbDesign, ReverbProps};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// The buses' sample rate.
pub const RATE: f32 = 44100.0;
/// The frames of a bus's ring (a power of two) and how far ahead of the read position a voice writes.
pub const RING: usize = 1 << 14;
pub const LATENCY: u64 = 512;
/// The frames a voice sends in one write, and a bus reads in one go.
pub const BATCH: usize = 128;
pub const BLOCK: usize = 64;
/// FMOD's reverb instances the game uses (groups 1 to 3).
pub const INSTANCES: usize = 3;

const LINES: usize = 8;
/// The network's delay lengths in milliseconds (mutually prime sample counts, 30 to 73 ms), before density's scale.
const LINE_MS: [f32; LINES] = [29.7, 37.1, 41.1, 43.7, 53.3, 59.9, 67.1, 73.3];
const LINE_CAP: usize = 8192;
const INPUT_CAP: usize = 1 << 15;
/// The early reflections' taps: milliseconds after the first, and level.
const TAPS: [(f32, f32); 6] = [
    (0.0, 1.0),
    (3.1, 0.8),
    (7.3, 0.65),
    (11.9, 0.5),
    (17.3, 0.4),
    (23.9, 0.3),
];
const ALLPASS: [usize; 2] = [142, 107];
/// The samples between recomputations of the line coefficients while the length scale glides: our reverb's own design (FMOD's
/// reverb DSP is closed, so the exe holds no value to cite).
const REFRESH_EVERY: usize = 256;

/// One reverb instance: the wet signals voices send, and the design it is to sound by.
pub struct ReverbInstance {
    ring: Mutex<Vec<[f32; 2]>>,
    head: AtomicU64,
    design: Mutex<ReverbDesign>,
}

impl Default for ReverbInstance {
    fn default() -> Self {
        Self {
            ring: Mutex::new(vec![[0.0; 2]; RING]),
            head: AtomicU64::new(0),
            design: Mutex::new(ReverbDesign::of(&ReverbProps::OFF)),
        }
    }
}

impl ReverbInstance {
    /// The frame the bus reads next.
    pub fn head(&self) -> u64 {
        self.head.load(Ordering::Relaxed)
    }

    /// Adds the frames of a voice's wet signal at their positions; a position the bus has read already is dropped.
    pub fn write(&self, frames: &[(u64, [f32; 2])]) {
        let Ok(mut ring) = self.ring.lock() else { return };
        let head = self.head();
        for &(at, s) in frames {
            if at >= head && at < head + RING as u64 {
                let slot = &mut ring[at as usize % RING];
                slot[0] += s[0];
                slot[1] += s[1];
            }
        }
    }

    pub fn set_design(&self, design: ReverbDesign) {
        if let Ok(mut d) = self.design.lock() {
            *d = design;
        }
    }

    /// The next block of the wet input, cleared from the ring, and the design now.
    fn take(&self, out: &mut [[f32; 2]; BLOCK]) -> ReverbDesign {
        let head = self.head();
        if let Ok(mut ring) = self.ring.lock() {
            for (i, o) in out.iter_mut().enumerate() {
                let slot = &mut ring[(head as usize + i) % RING];
                *o = *slot;
                *slot = [0.0; 2];
            }
        }
        self.head.store(head + BLOCK as u64, Ordering::Relaxed);
        self.design
            .lock()
            .map(|d| *d)
            .unwrap_or(ReverbDesign::of(&ReverbProps::OFF))
    }
}

/// The three instances.
#[derive(Default)]
pub struct ReverbBuses {
    pub instances: [Arc<ReverbInstance>; INSTANCES],
}

/// Where a voice sends its wet: an instance (0 to 2) or none. Stored as an integer a source reads.
pub const NO_SEND: u32 = 3;

/// The effect: the early taps and the late network, fed by the wet input.
pub struct Fdn {
    design: ReverbDesign,
    // smoothed
    early_gain: f32,
    late_gain: f32,
    scale: f32,
    // input chain
    input: Vec<f32>,
    pos: usize,
    shelf: f32,
    // allpass stages (input diffusion)
    allpass: [(Vec<f32>, usize); 2],
    // the network
    lines: Vec<Vec<f32>>,
    damp: [f32; LINES],
    loop_gain: [f32; LINES],
    damp_k: [f32; LINES],
    lens: [f32; LINES],
}

impl Default for Fdn {
    fn default() -> Self {
        Self::new()
    }
}

impl Fdn {
    pub fn new() -> Self {
        let mut f = Self {
            design: ReverbDesign::of(&ReverbProps::OFF),
            early_gain: 0.0,
            late_gain: 0.0,
            scale: 1.0,
            input: vec![0.0; INPUT_CAP],
            pos: 0,
            shelf: 0.0,
            allpass: [(vec![0.0; ALLPASS[0]], 0), (vec![0.0; ALLPASS[1]], 0)],
            lines: vec![vec![0.0; LINE_CAP]; LINES],
            damp: [0.0; LINES],
            loop_gain: [0.0; LINES],
            damp_k: [0.0; LINES],
            lens: [0.0; LINES],
        };
        f.set_design(ReverbDesign::of(&ReverbProps::OFF));
        f
    }

    /// Takes a new design. The coefficients follow the design (the delay lengths glide, so a change in density never
    /// clicks); an effect that turns off forgets its tail, as FMOD's does at Room -10000.
    pub fn set_design(&mut self, design: ReverbDesign) {
        if self.design.active && !design.active {
            self.clear();
        }
        self.design = design;
        self.coefficients();
    }

    fn clear(&mut self) {
        self.input.fill(0.0);
        for l in &mut self.lines {
            l.fill(0.0);
        }
        for (a, _) in &mut self.allpass {
            a.fill(0.0);
        }
        self.damp = [0.0; LINES];
        self.shelf = 0.0;
        self.early_gain = 0.0;
        self.late_gain = 0.0;
    }

    /// The per-line loop gains from the decay time and the one-pole low-pass that gives the high-frequency decay: a line
    /// of gain `g` at low and `h` at high frequencies is `g (1 - k) / (1 - k z^-1)` with `k = (g - h) / (g + h)`.
    fn coefficients(&mut self) {
        for (i, ms) in LINE_MS.iter().enumerate() {
            // Milliseconds to seconds, then to samples.
            self.lens[i] = ms * 0.001 * RATE * self.scale;
            let (g, h) = self.design.loop_gains(self.lens[i] / RATE);
            self.loop_gain[i] = g;
            self.damp_k[i] = (g - h) / (g + h);
        }
    }

    /// One frame in, one out.
    pub fn tick(&mut self, input: [f32; 2]) -> [f32; 2] {
        if !self.design.active {
            return [0.0; 2];
        }
        let d = self.design;
        // Gains and the length scale glide to the design's.
        self.early_gain += (d.early_gain - self.early_gain) * 0.002;
        self.late_gain += (d.late_gain - self.late_gain) * 0.002;
        if (self.scale - d.length_scale).abs() > 1e-6 {
            self.scale += (d.length_scale - self.scale).clamp(-1e-5, 1e-5);
            if self.pos.is_multiple_of(REFRESH_EVERY) {
                self.coefficients();
            }
        }
        // The wet input: mono, its high frequencies down by RoomHF above the reference (a shelf).
        let mono = 0.5 * (input[0] + input[1]);
        let a = 1.0 - (-2.0 * std::f32::consts::PI * d.hf_reference / RATE).exp();
        self.shelf += a * (mono - self.shelf);
        let wet = self.shelf + (mono - self.shelf) * d.hf_gain;
        self.input[self.pos % INPUT_CAP] = wet;
        let at = |delay_s: f32, pos: usize, buf: &[f32]| -> f32 {
            let n = ((delay_s * RATE) as usize).min(INPUT_CAP - 1);
            buf[(pos + INPUT_CAP - n) % INPUT_CAP]
        };
        // Early reflections: taps after the first reflection's delay, alternately to each side.
        let mut early = [0.0f32; 2];
        let norm = TAPS.iter().map(|t| t.1 * t.1).sum::<f32>().sqrt();
        for (k, (ms, g)) in TAPS.iter().enumerate() {
            early[k % 2] += g / norm * at(d.early_delay + ms * 0.001, self.pos, &self.input);
        }
        // The late input: the wet after the late delay, through the diffusion allpasses.
        let mut x = at(d.late_delay, self.pos, &self.input);
        for (buf, i) in &mut self.allpass {
            let delayed = buf[*i];
            let y = delayed - d.diffusion * x;
            buf[*i] = x + d.diffusion * y;
            *i = (*i + 1) % buf.len();
            x = y;
        }
        // The network.
        let mut y = [0.0f32; LINES];
        for (i, line) in self.lines.iter().enumerate() {
            let read = self.pos as f32 - self.lens[i];
            let n = read.floor();
            let frac = read - n;
            let n = n as isize;
            let s0 = line[n.rem_euclid(LINE_CAP as isize) as usize];
            let s1 = line[(n + 1).rem_euclid(LINE_CAP as isize) as usize];
            let v = s0 + (s1 - s0) * frac;
            let k = self.damp_k[i];
            self.damp[i] = self.loop_gain[i] * (1.0 - k) * v + k * self.damp[i];
            y[i] = self.damp[i];
        }
        let sum: f32 = y.iter().sum();
        let spread = 2.0 / LINES as f32 * sum;
        let feed = x * 0.35;
        for (i, line) in self.lines.iter_mut().enumerate() {
            let sign = if i % 2 == 0 { 1.0 } else { -1.0 };
            line[self.pos % LINE_CAP] = y[i] - spread + feed * sign;
        }
        let mut late = [0.0f32; 2];
        for (i, v) in y.iter().enumerate() {
            let sign = if (i / 2) % 2 == 0 { 1.0 } else { -1.0 };
            late[i % 2] += sign * v * 0.5;
        }
        self.pos = self.pos.wrapping_add(1);
        [
            early[0] * self.early_gain + late[0] * self.late_gain,
            early[1] * self.early_gain + late[1] * self.late_gain,
        ]
    }
}

/// An instance's output: the source the device mixes with the voices.
pub struct BusOut {
    instance: Arc<ReverbInstance>,
    fdn: Fdn,
    block: [[f32; 2]; BLOCK],
    at: usize,
    phase: u8,
    out: [f32; 2],
}

impl BusOut {
    pub fn new(instance: Arc<ReverbInstance>) -> Self {
        Self {
            instance,
            fdn: Fdn::new(),
            block: [[0.0; 2]; BLOCK],
            at: BLOCK,
            phase: 0,
            out: [0.0; 2],
        }
    }

    pub fn next_sample(&mut self) -> f32 {
        if self.phase == 0 {
            if self.at >= BLOCK {
                let design = self.instance.take(&mut self.block);
                if design != self.fdn.design {
                    self.fdn.set_design(design);
                }
                self.at = 0;
            }
            self.out = self.fdn.tick(self.block[self.at]);
            self.at += 1;
        }
        let s = self.out[usize::from(self.phase)];
        self.phase = 1 - self.phase;
        s
    }
}

/// A voice's wet send: the frames it holds back to write at once, and where its next lands in the instance's ring.
pub struct SendTap {
    buses: Arc<ReverbBuses>,
    /// Bus frames per source frame.
    step: f64,
    instance: usize,
    cursor: f64,
    placed: bool,
    batch: Vec<(u64, [f32; 2])>,
}

impl SendTap {
    pub fn new(buses: Arc<ReverbBuses>, source_rate: f32, speed: f32) -> Self {
        Self {
            buses,
            step: f64::from(RATE / (source_rate.max(1.0) * speed.max(0.01))),
            instance: 0,
            cursor: 0.0,
            placed: false,
            batch: Vec::with_capacity(BATCH),
        }
    }

    /// One source frame of wet signal to the instance `send` names ([`NO_SEND`] for none).
    pub fn push(&mut self, send: u32, frame: [f32; 2]) {
        let send = send as usize;
        if send >= INSTANCES {
            self.flush();
            self.placed = false;
            return;
        }
        if send != self.instance {
            self.flush();
            self.instance = send;
            self.placed = false;
        }
        let head = self.buses.instances[send].head();
        if !self.placed || self.cursor < head as f64 || self.cursor > (head + RING as u64 / 2) as f64 {
            self.cursor = (head + LATENCY) as f64;
            self.placed = true;
        }
        self.batch.push((self.cursor as u64, frame));
        self.cursor += self.step;
        if self.batch.len() >= BATCH {
            self.flush();
        }
    }

    pub fn flush(&mut self) {
        if !self.batch.is_empty() {
            self.buses.instances[self.instance].write(&self.batch);
            self.batch.clear();
        }
    }
}

impl Drop for SendTap {
    fn drop(&mut self) {
        self.flush();
    }
}

/// The presets of `master_reverb.fev` by name, as FMOD's properties.
#[derive(Resource, Default)]
pub struct ReverbPresets {
    by_name: HashMap<String, ReverbProps>,
}

impl ReverbPresets {
    pub fn from_fev(fev: &daolib_sys::Fev) -> Self {
        Self {
            by_name: fev
                .reverbs
                .iter()
                .map(|r| (r.name.to_ascii_lowercase(), props_of(r)))
                .collect(),
        }
    }

    /// What `ReverbChannelGroup_SetPreset` (0x005C23E0) sends for a name: nothing asked for an empty one (0x005C2540), so
    /// the properties stay the starting "off"; `force_generic`, compared exactly (0x005C24FD), is the generic preset's own;
    /// any other name goes to the event system's `getReverbPreset` (vtable +0x64, whose result is not tested), which
    /// leaves "off" in place for a name it does not know. Names compare without case (INFERRED: FMOD's own lookup, `EventSystem::getReverbPreset` (vtable slot 0x64 called at 0x005C26B2, the name from FMOD's header order and DAOLib AUDIO.md), is closed code).
    pub fn resolve(&self, name: &str) -> ReverbProps {
        if name.is_empty() {
            return ReverbProps::OFF;
        }
        if name == FORCE_GENERIC {
            return ReverbProps::GENERIC;
        }
        self.by_name
            .get(&name.to_ascii_lowercase())
            .copied()
            .unwrap_or(ReverbProps::OFF)
    }
}

/// The preset name `ReverbChannelGroup_SetPreset` (0x005C23E0) builds itself (the wide string it compares with at 0x005C24FD).
const FORCE_GENERIC: &str = "force_generic";

/// A file's preset as the fifteen parameters.
pub fn props_of(r: &daolib_sys::FevReverb) -> ReverbProps {
    ReverbProps {
        dry: 0,
        room: r.room,
        room_hf: r.room_hf,
        room_rolloff: r.room_rolloff,
        decay_time: r.decay_time,
        decay_hf_ratio: r.decay_hf_ratio,
        reflections: r.reflections,
        reflect_delay: r.reflect_delay,
        reverb: r.reverb,
        reverb_delay: r.reverb_delay,
        diffusion: r.diffusion,
        density: r.density,
        hf_reference: r.hf_reference,
        room_lf: r.room_lf,
        lf_reference: r.lf_reference,
    }
}

/// What each group holds now, with the fade between presets (`ReverbChannelGroup_UpdateFade` 0x005C09A0): the host's side
/// of core's [`ReverbGroups`], which keeps the names and the fade's clock.
#[derive(Default)]
pub struct GroupProps {
    sets: [ReverbSet; 4],
    start: [ReverbProps; 4],
    target: [ReverbProps; 4],
    current: [ReverbProps; 4],
}

impl GroupProps {
    /// One frame, after `groups` has been set and its fade updated. Each set of a group's preset
    /// (`ReverbChannelGroup_SetPreset` 0x005C23E0), even of the name it holds, takes the new target (0x005C2715): one
    /// sent at once makes start and target that preset (0x005C2729), so its fade blends the preset with itself; one that
    /// fades starts from the properties the group has (0x005C275C), so a change during a fade is continuous. The
    /// properties are the blend at the fade's progress (`ReverbChannelGroup_UpdateFade` 0x005C09A0), the target when
    /// none runs. Returns the properties of groups 1 to 3.
    pub fn step(&mut self, groups: &ReverbGroups, presets: &ReverbPresets) -> [ReverbProps; INSTANCES] {
        for g in 1..4 {
            let set = groups.last_set(g);
            if set != self.sets[g] {
                self.sets[g] = set;
                self.target[g] = presets.resolve(groups.name(g));
                self.start[g] = if set.apply == Some(ReverbApply::Now) {
                    self.target[g]
                } else {
                    self.current[g]
                };
            }
            self.current[g] = match groups.fade_progress(g) {
                Some(progress) => ReverbProps::blend(&self.start[g], &self.target[g], progress),
                None => self.target[g],
            };
        }
        [self.current[1], self.current[2], self.current[3]]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::audio::REVERB_BLEND_S;

    fn room(decay: f32) -> ReverbDesign {
        ReverbDesign::of(&ReverbProps {
            room: -500,
            room_hf: -200,
            decay_time: decay,
            decay_hf_ratio: 0.8,
            reflections: -1000,
            reflect_delay: 0.01,
            reverb: -500,
            reverb_delay: 0.02,
            diffusion: 100.0,
            density: 100.0,
            hf_reference: 5000.0,
            ..ReverbProps::OFF
        })
    }

    fn impulse_energy(decay: f32, from: f32, to: f32) -> f32 {
        let mut f = Fdn::new();
        f.set_design(room(decay));
        let mut e = 0.0;
        for i in 0..(RATE * (to + 0.1)) as usize {
            let o = f.tick(if i == 0 { [1.0, 1.0] } else { [0.0; 2] });
            if i as f32 >= from * RATE && (i as f32) < to * RATE {
                e += o[0] * o[0] + o[1] * o[1];
            }
        }
        e
    }

    #[test]
    fn an_off_preset_gives_silence_and_a_room_rings_after_the_impulse() {
        let mut f = Fdn::new();
        assert!((0..2000).all(|i| f.tick(if i == 0 { [1.0; 2] } else { [0.0; 2] }) == [0.0; 2]));
        assert!(impulse_energy(2.0, 0.05, 0.5) > 1e-6);
    }

    #[test]
    fn the_tail_decays_by_about_sixty_decibels_in_the_decay_time() {
        // Energy over 0.1 s windows, 1 s apart, for a decay of 1 s: some 60 dB (a diffuse network, so a wide band).
        let a = impulse_energy(1.0, 0.15, 0.25);
        let b = impulse_energy(1.0, 1.15, 1.25);
        let db = 10.0 * (a / b.max(1e-30)).log10();
        assert!((40.0..85.0).contains(&db), "{db}");
        // A longer decay holds its tail.
        let long = impulse_energy(4.0, 1.15, 1.25);
        assert!(long > b * 10.0);
    }

    #[test]
    fn a_voice_sends_to_the_instance_its_group_names_and_nothing_to_none() {
        let buses = Arc::new(ReverbBuses::default());
        let mut tap = SendTap::new(buses.clone(), RATE, 1.0);
        for _ in 0..BATCH {
            tap.push(1, [0.5, 0.25]);
        }
        let sum = |i: usize| -> f32 { buses.instances[i].ring.lock().unwrap().iter().map(|s| s[0]).sum() };
        assert!((sum(1) - 0.5 * BATCH as f32).abs() < 1e-3);
        assert_eq!(sum(0) + sum(2), 0.0);
        for _ in 0..BATCH {
            tap.push(NO_SEND, [1.0, 1.0]);
        }
        tap.flush();
        assert!((sum(1) - 0.5 * BATCH as f32).abs() < 1e-3);
    }

    #[test]
    fn a_pitched_voice_is_resampled_to_the_buses_rate() {
        let buses = Arc::new(ReverbBuses::default());
        // At twice the speed a source frame is half a bus frame: 128 frames fill 64 slots, summing in pairs.
        let mut tap = SendTap::new(buses.clone(), RATE, 2.0);
        for _ in 0..BATCH {
            tap.push(0, [1.0, 1.0]);
        }
        let ring = buses.instances[0].ring.lock().unwrap();
        let filled = ring.iter().filter(|s| s[0] > 0.0).count();
        assert_eq!(filled, BATCH / 2);
    }

    #[test]
    fn a_bus_reads_what_was_sent_once_and_clears_it() {
        let inst = Arc::new(ReverbInstance::default());
        inst.write(&[(10, [1.0, 2.0])]);
        let mut block = [[0.0; 2]; BLOCK];
        inst.take(&mut block);
        assert_eq!(block[10], [1.0, 2.0]);
        assert_eq!(inst.head(), BLOCK as u64);
        // A frame behind the head is dropped.
        inst.write(&[(3, [1.0, 1.0])]);
        inst.take(&mut block);
        assert!(block.iter().all(|s| *s == [0.0; 2]));
    }

    // ReverbChannelGroup_SetPreset 0x005C23E0: an empty name asks for nothing (off stays), `force_generic` (exact) is built
    // in, an unknown name leaves off, a known one is the event system's.
    #[test]
    fn reverb_channel_group_set_preset_resolves_empty_generic_unknown_and_known_names() {
        let mut presets = ReverbPresets::default();
        let hall = ReverbProps {
            room: -500,
            ..ReverbProps::OFF
        };
        presets.by_name.insert("hall".into(), hall);
        assert_eq!(presets.resolve(""), ReverbProps::OFF);
        assert_eq!(presets.resolve("force_generic"), ReverbProps::GENERIC);
        assert_eq!(presets.resolve("Hall"), hall);
        assert_eq!(presets.resolve("nowhere"), ReverbProps::OFF);
        // The generic preset's values (0x005C2515..0x005C259F): room -1000, room HF -100, decay 1.49 s at 0.83.
        assert_eq!((ReverbProps::GENERIC.room, ReverbProps::GENERIC.room_hf), (-1000, -100));
        assert_eq!(ReverbProps::GENERIC.decay_time, 1.49);
        // The starting properties' diffusion and density are 0 (the stack copy at 0x005C2440 sets neither).
        assert_eq!((ReverbProps::OFF.diffusion, ReverbProps::OFF.density), (0.0, 0.0));
    }

    #[test]
    fn the_listeners_group_fades_between_presets_and_a_cut_goes_at_once() {
        let mut presets = ReverbPresets::default();
        let hall = ReverbProps {
            room: -1000,
            decay_time: 4.0,
            ..ReverbProps::OFF
        };
        presets.by_name.insert("hall".into(), hall);
        let mut groups = ReverbGroups::default();
        let mut props = GroupProps::default();
        // An area's cut: at once.
        groups.set_reverb("Hall", 0.0);
        groups.update_fade(0.016);
        let p = props.step(&groups, &presets);
        assert_eq!(p[0], hall);
        // A trigger back to nothing: 0.33 s from the hall to off, halfway at 0.165 s.
        groups.set_reverb("", -1.0);
        groups.update_fade(0.165);
        let p = props.step(&groups, &presets);
        assert!((p[0].room - (-5500)).abs() <= 1, "{}", p[0].room);
        groups.update_fade(0.2);
        assert_eq!(props.step(&groups, &presets)[0], ReverbProps::OFF);
    }

    fn hall_and_cave() -> (ReverbPresets, ReverbProps, ReverbProps) {
        let mut presets = ReverbPresets::default();
        let hall = ReverbProps {
            room: -1000,
            decay_time: 3.0,
            ..ReverbProps::OFF
        };
        let cave = ReverbProps {
            room: -2000,
            decay_time: 5.0,
            ..ReverbProps::OFF
        };
        presets.by_name.insert("hall".into(), hall);
        presets.by_name.insert("cave".into(), cave);
        (presets, hall, cave)
    }

    // SetReverbChannelGroupPreset 0x005C30A0, a gate of 0: start, target and current all take the preset (0x005C2729),
    // so it holds at once, before any fade step, all through the fade that still runs, and mid-fade too.
    #[test]
    fn a_zero_gate_holds_the_preset_at_once_and_all_through_its_fade() {
        let (presets, hall, _) = hall_and_cave();
        let mut groups = ReverbGroups::default();
        let mut props = GroupProps::default();
        groups.set_reverb_channel_group_preset(2, "hall", 0.0);
        assert_eq!(props.step(&groups, &presets)[1], hall);
        groups.update_fade(REVERB_BLEND_S / 2.0);
        assert_eq!(props.step(&groups, &presets)[1], hall);
        groups.set_reverb_channel_group_preset(2, "cave", -1.0);
        groups.update_fade(REVERB_BLEND_S / 2.0);
        assert_eq!(props.step(&groups, &presets)[1].room, -1500);
        groups.set_reverb_channel_group_preset(2, "hall", 0.0);
        assert_eq!(props.step(&groups, &presets)[1], hall);
        groups.update_fade(REVERB_BLEND_S / 4.0);
        assert_eq!(props.step(&groups, &presets)[1], hall);
        groups.update_fade(REVERB_BLEND_S);
        assert_eq!(props.step(&groups, &presets)[1], hall);
    }

    // Any other gate fades from the properties the group has (0x005C275C): nothing changes until the fade steps, and a
    // set during a fade goes on from where it had got to.
    #[test]
    fn a_fade_starts_from_the_properties_the_group_has() {
        let (presets, hall, _) = hall_and_cave();
        let mut groups = ReverbGroups::default();
        let mut props = GroupProps::default();
        groups.set_reverb_channel_group_preset(1, "hall", 0.0);
        props.step(&groups, &presets);
        groups.update_fade(REVERB_BLEND_S);
        assert_eq!(props.step(&groups, &presets)[0], hall);
        groups.set_reverb_channel_group_preset(1, "cave", 2.0);
        assert_eq!(props.step(&groups, &presets)[0], hall);
        groups.update_fade(REVERB_BLEND_S / 2.0);
        let mid = props.step(&groups, &presets)[0];
        assert_eq!((mid.room, mid.decay_time), (-1500, 4.0));
        // Back to the hall mid-fade: from -1500, not from the cave nor from the hall.
        groups.set_reverb_channel_group_preset(1, "hall", -1.0);
        assert_eq!(props.step(&groups, &presets)[0], mid);
        groups.update_fade(REVERB_BLEND_S / 2.0);
        let p = props.step(&groups, &presets)[0];
        assert_eq!((p.room, p.decay_time), (-1250, 3.5));
        groups.update_fade(REVERB_BLEND_S / 2.0);
        assert_eq!(props.step(&groups, &presets)[0], hall);
    }

    // Setting the name the group holds is a full set (nothing compares the names, 0x005C26DD, 0x005C2715): mid-fade it
    // restarts the fade from where it had got to, never back to the old start; at once, it is the preset straight away.
    #[test]
    fn setting_the_name_held_restarts_the_fade_from_where_it_is() {
        let (presets, hall, _) = hall_and_cave();
        let mut groups = ReverbGroups::default();
        let mut props = GroupProps::default();
        groups.set_reverb_channel_group_preset(3, "cave", 0.0);
        props.step(&groups, &presets);
        groups.update_fade(REVERB_BLEND_S);
        props.step(&groups, &presets);
        groups.set_reverb_channel_group_preset(3, "hall", -1.0);
        groups.update_fade(REVERB_BLEND_S / 2.0);
        let mid = props.step(&groups, &presets)[2];
        assert_eq!(mid.room, -1500);
        groups.set_reverb_channel_group_preset(3, "hall", -1.0);
        assert_eq!(props.step(&groups, &presets)[2], mid);
        groups.update_fade(REVERB_BLEND_S / 2.0);
        assert_eq!(props.step(&groups, &presets)[2].room, -1250);
        groups.set_reverb_channel_group_preset(3, "hall", 0.0);
        assert_eq!(props.step(&groups, &presets)[2], hall);
    }
}
