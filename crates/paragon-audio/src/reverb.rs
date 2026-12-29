//! The game's reverb as numbers (DAOLib dev/AUDIO.md, "Reverb"): the presets of `master_reverb.fev`, what a group of
//! the renderer holds, and the design a reverb effect is built from. No audio device is needed here.
//!
//! What the exe does, read (DAOrigins.exe, GOG):
//! - A preset is a name; `SoundEventInstance::SetReverbPresetName` (0x005B69A0) stores it on the event instance and
//!   hands it to the event's content (vtable slot +0x8C; the name is the content's +0x70),
//!   `SoundEventInstance::ApplyReverbInstance` (0x005B69D0) is that content's slot +0x88 (0x005C1B40,
//!   [`crate::reverb_groups::reverb_send`]), and `SoundManager::SetReverbPresets` (0x005B6B80) the renderer's
//!   slot +0x3C (0x005C37F0, `crate::reverb_groups::ReverbGroups::set_presets`); each is a forward to the
//!   renderer, none holds a rule of its own.
//! - A group's FMOD properties (the 31-dword `FMOD_REVERB_PROPERTIES`) come from the event system's preset of that name
//!   (vtable +0x64), else "off" (Room -10000), and go to FMOD's global reverb instance `group - 1` (vtable +0x5C): FMOD
//!   itself is the effect. There is no DSP of the game's: `ReverbChannelGroup_CreateGroupAndDSP` (0x005BFB40) makes a
//!   `createDSPByType(0x12)` only when its last argument is set, and the renderer's `CreateReverbChannelGroup` passes
//!   0, so `ReverbChannelGroup_ApplyToDSP` (0x005BFC70) never runs.
//! - 0x005BFC70, were there a DSP, sets the fifteen parameters of FMOD's SFX reverb in the order of its switch, 0 to
//!   14: DryLevel, Room, RoomHF, RoomRolloffFactor, DecayTime, DecayHFRatio, ReflectionsLevel, ReflectionsDelay,
//!   ReverbLevel, ReverbDelay, Diffusion, Density, HFReference, RoomLF, LFReference (verified against `fmodex.dll`
//!   `FMOD_DSP_SFXREVERB` parameter descriptor table at `0x100854f0`). The same fifteen are [`ReverbProps`]: the
//!   file's fourteen and the dry level, which no preset sets and which is 0.
//! - Routing is [`crate::reverb_groups::reverb_send`]: an event is wet into exactly one instance at full send
//!   (Room 0 on the channel's send), the others muted, and the gui, music and master groups' events dry.
//!
//! Parameter clamps, decay/damping bounds, density scaling, and steady-state energy normalization in [`ReverbDesign`]
//! and [`Fdn`] are verified directly against `fmodex.dll` (`ReverbI::setProperties` `0x1001535b`, `DSPSFXReverb`
//! `0x100514bd..0x10051fc5`, `ASfxDsp::DoReverb` `0x100570b0`).

mod fdn;
mod presets;
mod props;

#[cfg(test)]
mod fdn_tests;
#[cfg(test)]
mod group_tests;

pub use fdn::{ALLPASS, Fdn, INPUT_CAP, LINE_CAP, LINE_MS, LINES, RATE, REFRESH_EVERY, TAPS};
pub use presets::{FORCE_GENERIC, GroupProps, INSTANCES, ReverbPresets};
pub use props::{MIN_DECAY, ReverbDesign, ReverbProps, millibels_to_gain};
