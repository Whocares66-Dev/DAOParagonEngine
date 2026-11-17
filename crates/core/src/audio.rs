//! The engine's sound rules that need no audio device (DAOLib dev/AUDIO.md, "Ambience", Q5 and Q7, and the listener's
//! reverb of 2026-10-31): a sound object's flags, what its fields do to its FMOD event, the audio triggers' enter and
//! leave, the listener's reverb stack, the renderer's three reverb groups with their fade, and which reverb an event
//! sends to. The host plays; these say what to play and when.

pub mod categories;
pub mod clip_sounds;
pub mod ducking;
pub mod emitters;
pub mod event;
pub mod event_properties;
pub mod listener;
pub mod materials;
pub mod mixer;
pub mod movement_sounds;
pub mod music_controller;
pub mod music_ducks;
pub mod music_volume_trigger;
pub mod occlusion;
pub mod playback_limits;
pub mod reverb;
pub mod reverb_groups;
pub mod reverb_regions;
pub mod sound_manager;
pub mod sound_object;
pub mod sound_object_pannable;
pub mod sound_set;
#[cfg(test)]
pub(crate) mod tests_support;
pub mod voice;
pub mod voice_play;
