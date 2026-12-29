//! The game's reverb presets and bus-send constant (DAOLib dev/AUDIO.md, "Reverb"; core's `reverb` and `audio`).
//!
//! The exe: the renderer's groups 1 to 3 each hold a preset's name and drive FMOD's reverb instance `group - 1` (the
//! listener's preset on group 1, two other configured ones on 2 and 3; 0x005C30A0, 0x005C23E0, 0x005C37F0, 0x005B6B80);
//! an event is wet into exactly one instance, at full send, and dry in the gui, music and master groups (0x005C1B40,
//! 0x005BE6A0, 0x005B69D0, 0x005B69A0; [`paragon_core::audio::reverb_groups::reverb_send`]). The wet signal is the
//! channel's unpanned mono signal after volume and 3-D attenuation, and occlusion affects only the dry path (the reverb
//! occlusion the exe hands FMOD is always 0, 0x005B6EB0, `occlusion.rs`). The three FDN instances run synchronously
//! inside [`crate::audio::audio_device::AudioOutput`] at the output device sample rate, using the parameter clamps,
//! steady-state energy normalization, passive HF damping, and cubic density curve verified against `fmodex.dll`
//! `FMOD_DSP_SFXREVERB` (`0x100854f0`, `0x100514bd..0x10051fc5`, `0x100570b0`).

use bevy::prelude::*;
use paragon_core::audio::reverb::ReverbProps;

/// Where a voice sends its wet signal: an instance (0 to 2) or none (`3`). Stored as an atomic `u32`.
pub const NO_SEND: u32 = 3;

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
