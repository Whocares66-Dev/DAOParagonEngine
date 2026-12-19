//! The voices of the game's sound (#30), apart from conversation voice (audio.rs): a voice is a
//! wave of a bank, loaded in the background, played with a gain Paragon sets every frame (fades,
//! distance to the listener, pan), looped or once, from a point in the wave.
//!
//! Library: Bevy's own audio (bevy_audio over rodio and cpal), as for the voices. What FMOD gave
//! the game beyond a sink per sound (a voice's volume, fades, 3-D, the music's markers) is done
//! here, in the voice's source: [`ClipDecoder`] reads two atomics Paragon writes each frame (the
//! left and right gains), smoothing them over 15 ms, so a fade or a pan never clicks and rodio's
//! spatial sink (which attenuates by inverse square, not by FMOD's rolloff or a project's envelope
//! over distance) is not used. The buses and effect the game's reverb needs are reverb.rs's (a voice
//! writes its wet signal into its instance's ring), and ducking is ducking.rs's, which reaches a voice
//! through its gain.
//!
//! The state of every voice is in [`Mixer`], not in components, so a voice's owner (the music, an
//! ambient sound) asks it by the id `play` gave: whether it still sounds, where it is. A voice's
//! time is Paragon's clock (the frames' `dt`), not the sink's, so a machine without an audio
//! device runs the music and the ambience as one with.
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

pub use decoder::{Clip, ClipDecoder, Controls};
pub use events::pause_orders;
pub use spatial::{Listener, Spatial, audibility, spatial_gains};
pub use state::{Mixer, read_sound_settings};
pub use systems::DriveSet;
pub(crate) use systems::{SoundFrameDt, register};
pub use voice::{VoiceId, VoiceSpec};
pub use volumes::Volumes;

#[cfg(test)]
pub(crate) mod tests;
