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

/// What a reverb effect is built from: the `fmodex.dll` `FMOD_DSP_SFXREVERB` parameter mapping of [`ReverbProps`]
/// (`0x100854f0` descriptor clamps, `0x100514bd..0x10051fc5` setters, `0x100570b0` `ASfxDsp::DoReverb`).
///
/// - Levels: `room` clamped to `[-10000, 0]`, `reflections` to `[-10000, 1000]`, `reverb` to `[-10000, 2000]`;
///   early reflections are `room + reflections` mB (`0x1005168f`) and late reverberation `room + reverb` mB (`0x10051718`);
///   `room_hf` is clamped to `[-10000, 0]` above `hf_reference` in `[20, 20000]` Hz (`0x10051ac1`, `0x10051f6d`).
/// - Decay: `decay_time` clamped to `[0.1, 20.0]` s (`0x100854f0`, `0x10051bda`) and `decay_hf_ratio` to `[0.1, 2.0]`
///   (`0x10051ddd`). In `CalculateLowpassCoeff` (`0x100514c1..0x100514df`), any `decay_hf_ratio >= 1.0` (`g_hi >= g_lo`)
///   clamps the damping filter to flat (`damp_k = 0.0`, no high-frequency boost).
/// - Delays: `reflect_delay` clamped to `[0.0, 0.300]` s (`0x10051e23`) and `reverb_delay` to `[0.0, 0.100]` s
///   (`0x100854f0`), so late reverberation starts at `reflect_delay + reverb_delay`.
/// - Diffusion (`[0, 100]` %) sets input diffusion strength (`0` to `0.7`); density (`[0, 100]` %) scales the delay
///   lengths cubically as `clamp(0.1 + 0.9 * (density/100)^3, 0.1, 1.0)` (`SetDensity` `0x10051d23..0x10051dc7`,
///   `100%` = full modal density / longest lines, `0%` = sparse / shortest).
/// - `room_lf` (`[-10000, 0]` mB) below `lf_reference` (`[20, 1000]` Hz) shelves low frequencies into the reverb tank;
///   `room_rolloff` (3-D distance rolloff for FMOD's 3-D reverbs) is unused by the game's global mix.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReverbDesign {
    /// Whether anything sounds.
    pub active: bool,
    /// The early reflections' linear gain (`10^((room + reflections) / 2000)`), and when the first arrives (s).
    pub early_gain: f32,
    pub early_delay: f32,
    /// The late reverberation's linear gain (`10^((room + reverb) / 2000)`), and its delay from the start (s).
    pub late_gain: f32,
    pub late_delay: f32,
    /// The wet input's high-frequency gain (linear) above `hf_reference` (Hz).
    pub hf_gain: f32,
    pub hf_reference: f32,
    /// The wet input's low-frequency gain (linear) below `lf_reference` (Hz).
    pub lf_gain: f32,
    pub lf_reference: f32,
    /// The decay time (s) at low and at high frequencies (`decay_hf <= decay` per `0x100514c1`).
    pub decay: f32,
    pub decay_hf: f32,
    /// The input allpass coefficient, 0 to 0.7.
    pub diffusion: f32,
    /// The cubic factor on the network's delay lengths, `0.1..=1.0` (`SetDensity` `0x10051d23`).
    pub length_scale: f32,
}

/// Minimum decay time clamped by `fmodex.dll` `FMOD_DSP_SFXREVERB` (`0x100854f0`, `0x10051be8`).
pub const MIN_DECAY: f32 = 0.1;

/// Maximum decay time clamped by `fmodex.dll` `FMOD_DSP_SFXREVERB` (`0x100854f0`).
pub const MAX_DECAY: f32 = 20.0;

impl ReverbDesign {
    pub fn of(p: &ReverbProps) -> Self {
        let room = p.room.clamp(-10000, 0);
        let room_hf = p.room_hf.clamp(-10000, 0);
        let room_lf = p.room_lf.clamp(-10000, 0);
        let reflections = p.reflections.clamp(-10000, 1000);
        let reverb = p.reverb.clamp(-10000, 2000);
        let reflect_delay = p.reflect_delay.clamp(0.0, 0.300);
        let reverb_delay = p.reverb_delay.clamp(0.0, 0.100);
        let decay = if p.decay_time.is_finite() {
            p.decay_time.clamp(MIN_DECAY, MAX_DECAY)
        } else {
            1.0
        };
        // `fmodex.dll` clamps `DecayHFRatio` to `[0.1, 2.0]` (`0x10051ddd`) and then `CalculateLowpassCoeff`
        // (`0x100514c1..0x100514df`) clamps `g_hi / g_lo >= 1.0` to `1.0` (`damp_coeff = 0.0`, flat decay).
        let ratio = if p.decay_hf_ratio.is_finite() && p.decay_hf_ratio > 0.0 {
            p.decay_hf_ratio.clamp(0.1, 1.0)
        } else {
            1.0
        };
        let density = p.density.clamp(0.0, 100.0) / 100.0;
        let length_scale = (0.1 + 0.9 * density * density * density).clamp(0.1, 1.0);
        Self {
            active: !p.is_off(),
            early_gain: millibels_to_gain(room + reflections),
            early_delay: reflect_delay,
            late_gain: millibels_to_gain(room + reverb),
            late_delay: reflect_delay + reverb_delay,
            hf_gain: millibels_to_gain(room_hf),
            hf_reference: p.hf_reference.clamp(20.0, 20000.0),
            lf_gain: millibels_to_gain(room_lf),
            lf_reference: p.lf_reference.clamp(20.0, 1000.0),
            decay,
            decay_hf: (decay * ratio).max(MIN_DECAY * 0.1),
            diffusion: p.diffusion.clamp(0.0, 100.0) / 100.0 * 0.7,
            length_scale,
        }
    }

    /// The loop gain of a delay line of `seconds`, at low and at high frequencies: `10^(-3 d / T60)`.
    pub fn loop_gains(&self, seconds: f32) -> (f32, f32) {
        let lo = 10f64.powf(f64::from(-3.0 * seconds / self.decay)) as f32;
        let hi = 10f64.powf(f64::from(-3.0 * seconds / self.decay_hf)) as f32;
        (lo, hi.min(lo))
    }
}
