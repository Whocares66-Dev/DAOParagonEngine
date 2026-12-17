//! FMOD SFX reverb parameters ([`ReverbProps`]) and their I3DL2 mapping to a reverb design ([`ReverbDesign`]).

/// A reverb's parameters in the units of the file and of FMOD's SFX reverb: levels in millibels (1/100 dB), times in
/// seconds, diffusion and density in percent, references in Hz.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReverbProps {
    /// 0 DryLevel (mB; not in the file, 0).
    pub dry: i32,
    /// 1 Room: the whole effect's level.
    pub room: i32,
    /// 2 RoomHF: the effect's level at high frequencies, relative to `room`.
    pub room_hf: i32,
    /// 3 RoomRolloffFactor: the effect's rolloff with distance (FMOD's, for its 3-D reverbs).
    pub room_rolloff: f32,
    /// 4 DecayTime (s).
    pub decay_time: f32,
    /// 5 DecayHFRatio: the decay time at high frequencies over `decay_time`.
    pub decay_hf_ratio: f32,
    /// 6 ReflectionsLevel (mB), relative to `room`.
    pub reflections: i32,
    /// 7 ReflectionsDelay (s).
    pub reflect_delay: f32,
    /// 8 ReverbLevel (mB), the late reverberation, relative to `room`.
    pub reverb: i32,
    /// 9 ReverbDelay (s), after the first reflection.
    pub reverb_delay: f32,
    /// 10 Diffusion (%).
    pub diffusion: f32,
    /// 11 Density (%).
    pub density: f32,
    /// 12 HFReference (Hz).
    pub hf_reference: f32,
    /// 13 RoomLF (mB).
    pub room_lf: i32,
    /// 14 LFReference (Hz).
    pub lf_reference: f32,
}

impl ReverbProps {
    /// The properties `ReverbChannelGroup_SetPreset` (0x005C23E0) starts from, kept for an empty or unknown name: Room
    /// and RoomHF -10000 (0xFFFFD8F0 at 0x005C2457), and the other fields as the exe's stack copy of them holds
    /// them, 0x005C2440 to 0x005C24F0: reflections -2602, reflection delay 0.007, reverb 200, reverb delay 0.011,
    /// HF reference 5000, LF reference 250, and diffusion and density 0 (the copy sets neither; the generic preset's
    /// 100 are written only by its own branch).
    pub const OFF: Self = Self {
        dry: 0,
        room: -10000,
        room_hf: -10000,
        room_rolloff: 0.0,
        decay_time: 1.0,
        decay_hf_ratio: 1.0,
        reflections: -2602,
        reflect_delay: 0.007,
        reverb: 200,
        reverb_delay: 0.011,
        diffusion: 0.0,
        density: 0.0,
        hf_reference: 5000.0,
        room_lf: 0,
        lf_reference: 250.0,
    };

    /// The preset of the name `force_generic`, which `ReverbChannelGroup_SetPreset` (0x005C23E0) builds itself instead
    /// of asking the event system (the name compared exactly, 0x005C24FD): Room -1000, RoomHF -100, decay 1.49 s at
    /// 0.83, reflections -2602 after 0.007 s, reverb 200 after 0.011 s, diffusion and density 100, references 5000 and
    /// 250 Hz.
    pub const GENERIC: Self = Self {
        dry: 0,
        room: -1000,
        room_hf: -100,
        room_rolloff: 0.0,
        decay_time: 1.49,
        decay_hf_ratio: 0.83,
        reflections: -2602,
        reflect_delay: 0.007,
        reverb: 200,
        reverb_delay: 0.011,
        diffusion: 100.0,
        density: 100.0,
        hf_reference: 5000.0,
        room_lf: 0,
        lf_reference: 250.0,
    };

    /// Whether the wet output is silent: Room at its floor (`UpdateFade` 0x005C09EF bypasses a DSP at `Room <= -10000`;
    /// FMOD's own instance is silent there too, DAOLib dev/AUDIO.md).
    pub fn is_off(&self) -> bool {
        self.room <= -10000
    }

    /// The preset part-way from `start` to `target` (`ReverbChannelGroup_UpdateFade` 0x005C09A0): every numeric field
    /// `start + (target - start) * progress`, the integers truncated ([`crate::reverb_groups::blend_int`]).
    pub fn blend(start: &Self, target: &Self, progress: f32) -> Self {
        use crate::reverb_groups::blend;
        use crate::reverb_groups::blend_int;
        let p = progress.clamp(0.0, 1.0);
        Self {
            dry: blend_int(start.dry, target.dry, p),
            room: blend_int(start.room, target.room, p),
            room_hf: blend_int(start.room_hf, target.room_hf, p),
            room_rolloff: blend(start.room_rolloff, target.room_rolloff, p),
            decay_time: blend(start.decay_time, target.decay_time, p),
            decay_hf_ratio: blend(start.decay_hf_ratio, target.decay_hf_ratio, p),
            reflections: blend_int(start.reflections, target.reflections, p),
            reflect_delay: blend(start.reflect_delay, target.reflect_delay, p),
            reverb: blend_int(start.reverb, target.reverb, p),
            reverb_delay: blend(start.reverb_delay, target.reverb_delay, p),
            diffusion: blend(start.diffusion, target.diffusion, p),
            density: blend(start.density, target.density, p),
            hf_reference: blend(start.hf_reference, target.hf_reference, p),
            room_lf: blend_int(start.room_lf, target.room_lf, p),
            lf_reference: blend(start.lf_reference, target.lf_reference, p),
        }
    }
}

impl Default for ReverbProps {
    fn default() -> Self {
        Self::OFF
    }
}

/// Millibels to a linear amplitude: `10^(mB / 2000)`.
pub fn millibels_to_gain(mb: i32) -> f32 {
    10f64.powf(f64::from(mb as f32 / 2000.0)) as f32
}

/// What a reverb effect is built from: the I3DL2 mapping of [`ReverbProps`] onto a pre-delayed feedback delay network
/// with early taps (INFERRED throughout: FMOD's reverb is closed, the exe only hands it the values).
///
/// - Levels (I3DL2): the early reflections are `room + reflections` mB and the late reverberation `room + reverb` mB,
///   both relative to the room level; the wet signal's high frequencies are `room_hf` mB down from it, above
///   `hf_reference`.
/// - Decay: a delay line of `d` seconds in the network loses 60 dB in `decay_time`, so its loop gain is
///   `10^(-3 d / decay_time)`; at high frequencies `decay_time * decay_hf_ratio` takes its place.
/// - Delays: the first reflection at `reflect_delay`, the late reverberation `reverb_delay` after it.
/// - Diffusion sets the strength of the allpass stages before the network (0 to 0.7 as 0 to 100 %); density scales the
///   network's delay lengths (100 % the shortest, 0 % one and a half times as long).
/// - `room_rolloff` (a 3-D distance rolloff of FMOD's own reverbs, which the game's mix does not use) and the
///   low-frequency pair (`room_lf`, `lf_reference`) are not modelled.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReverbDesign {
    /// Whether anything sounds.
    pub active: bool,
    /// The early reflections' linear gain, and when the first arrives (s).
    pub early_gain: f32,
    pub early_delay: f32,
    /// The late reverberation's linear gain, and its delay from the start of the effect (s).
    pub late_gain: f32,
    pub late_delay: f32,
    /// The wet input's high-frequency gain (linear) above `hf_reference` (Hz).
    pub hf_gain: f32,
    pub hf_reference: f32,
    /// The decay time (s) at low and at high frequencies.
    pub decay: f32,
    pub decay_hf: f32,
    /// The input allpass coefficient, 0 to 0.7.
    pub diffusion: f32,
    /// The factor on the network's delay lengths, 1 to 1.5.
    pub length_scale: f32,
}

/// The least decay time the design takes (s), so a zero or negative one in a file never divides.
pub const MIN_DECAY: f32 = 0.05;

impl ReverbDesign {
    pub fn of(p: &ReverbProps) -> Self {
        let decay = p.decay_time.max(MIN_DECAY);
        let ratio = if p.decay_hf_ratio > 0.0 { p.decay_hf_ratio } else { 1.0 };
        let density = p.density.clamp(0.0, 100.0) / 100.0;
        Self {
            active: !p.is_off(),
            early_gain: millibels_to_gain(p.room + p.reflections),
            early_delay: p.reflect_delay.max(0.0),
            late_gain: millibels_to_gain(p.room + p.reverb),
            late_delay: p.reflect_delay.max(0.0) + p.reverb_delay.max(0.0),
            hf_gain: millibels_to_gain(p.room_hf.min(0)),
            hf_reference: p.hf_reference.clamp(20.0, 20000.0),
            decay,
            decay_hf: (decay * ratio).max(MIN_DECAY),
            diffusion: p.diffusion.clamp(0.0, 100.0) / 100.0 * 0.7,
            length_scale: 1.0 + (1.0 - density) * 0.5,
        }
    }

    /// The loop gain of a delay line of `seconds`, at low and at high frequencies: `10^(-3 d / T60)`.
    pub fn loop_gains(&self, seconds: f32) -> (f32, f32) {
        (
            10f64.powf(f64::from(-3.0 * seconds / self.decay)) as f32,
            10f64.powf(f64::from(-3.0 * seconds / self.decay_hf)) as f32,
        )
    }
}
