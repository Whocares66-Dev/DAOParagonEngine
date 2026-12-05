//! The game's reverb in Paragon's mixer: FMOD's three global reverb instances as three effect buses, the voices'
//! wet sends into them, and the presets they hold (DAOLib dev/AUDIO.md, "Reverb"; core's `reverb` and `audio`).
//!
//! The exe: the renderer's groups 1 to 3 each hold a preset's name and drive FMOD's reverb instance `group - 1` (the
//! listener's preset on group 1, two other configured ones on 2 and 3; 0x005C30A0, 0x005C23E0, 0x005C37F0, 0x005B6B80);
//! an event is wet into exactly one instance, at full send, and dry in the gui, music and master groups (0x005C1B40,
//! 0x005BE6A0, 0x005B69D0, 0x005B69A0; [`paragon_core::audio::reverb_groups::reverb_send`]). The wet signal is the channel's, after its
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
use paragon_core::audio::reverb::{ReverbDesign, ReverbProps};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// The frames of a bus's ring (a power of two) and how far ahead of the read position a voice writes.
pub const RING: usize = 1 << 14;
pub const LATENCY: u64 = 512;
/// The frames a voice sends in one write, and a bus reads in one go.
pub const BATCH: usize = 128;
pub const BLOCK: usize = 64;
use paragon_core::audio::reverb::INSTANCES;
use paragon_core::audio::reverb::{Fdn, RATE};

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

/// The presets of `master_reverb.fev` by name, as FMOD's properties ([`paragon_core::audio::reverb::ReverbPresets`]).
#[derive(Resource, Default)]
pub struct ReverbPresets(pub paragon_core::audio::reverb::ReverbPresets);

impl ReverbPresets {
    pub fn from_fev(fev: &paragon_data::sound_files::Project) -> Self {
        Self(paragon_core::audio::reverb::ReverbPresets::new(
            fev.project
                .reverbs
                .iter()
                .map(|r| (r.name.to_ascii_lowercase(), props_of(r))),
        ))
    }
}

impl std::ops::Deref for ReverbPresets {
    type Target = paragon_core::audio::reverb::ReverbPresets;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

/// A file's preset as the fifteen parameters.
pub fn props_of(r: &paragon_formats::fev::Reverb) -> ReverbProps {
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
