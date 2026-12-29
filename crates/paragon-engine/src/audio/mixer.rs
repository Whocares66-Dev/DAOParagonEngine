//! The voices of the game's sound (#30): a voice is a wave of a bank, loaded in the background,
//! played through Paragon's synchronous `cpal` software mixer ([`crate::audio::audio_device::AudioOutput`])
//! with per-frame gains (fades, 3-D rolloff, pan, occlusion, ducking, category pause, and reverb sends).
//!
//! Each voice's [`VoiceStream`] reads lock-free [`Controls`] atomics Paragon writes each frame,
//! smoothing gains over 15 ms, resampling once directly to the output device's sample rate, sending
//! its unpanned mono wet signal synchronously into one of the three global FDN reverb buses, and
//! applying dry-only occlusion low-pass (`fmodex.dll` `0x10007209`, `0x1004ad59`).
//!
//! The state of every voice is in [`Mixer`], not in components, so a voice's owner (the music, an
//! ambient sound) asks it by the id `play` gave: whether it still sounds, where it is. A voice's
//! fallback clock is Paragon's frame `dt`, so a machine without an audio device runs the music and
//! the ambience as one with.
//!
//! The listener is where the game puts FMOD's (DAOLib dev/AUDIO.md, "The listener"): between the
//! controlled creature and the camera, 0.17 of the way to the camera (sound_settings row 17).

mod bus;
mod decoder;
mod events;
mod limits;
mod spatial;
mod state;
mod systems;
mod timeline;
pub use timeline::EventOwner;
mod voice;
mod volumes;

pub use decoder::{Controls, VoiceStream};
pub use events::pause_orders;
pub use spatial::{Listener, Spatial, audibility, spatial_gains};
pub use state::{Mixer, read_sound_settings};
pub use systems::DriveSet;
pub(crate) use systems::{SoundFrameDt, register};
pub use voice::{VoiceId, VoiceSpec};
pub use volumes::Volumes;

#[cfg(test)]
pub(crate) mod tests;
