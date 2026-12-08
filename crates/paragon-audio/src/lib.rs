//! The game's audio rules (issue #392): every sound-system decision that needs no FMOD, mixer device, or World.

pub mod categories;
pub mod clip_sounds;
#[cfg(test)]
mod contract_tests;
pub mod ducking;
pub mod emitters;
pub mod event;
pub mod event_parameters;
pub mod event_properties;
pub mod listener;
pub mod mixer;
pub mod movement_sounds;
pub mod music_controller;
pub mod music_ducks;
pub mod music_theme;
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
