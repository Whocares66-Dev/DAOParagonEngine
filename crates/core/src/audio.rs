//! The game's sound as rules, with no audio device: what sounds, when, where and how loud. The player that makes the
//! sound (FMOD behind the exe's content interface; Paragon's mixer) is the host, and these say what it is to do.
//!
//! Two halves, as the exe has them:
//! - sound events: the manager's instances and their orders (`#duck:`, `#pause:`, `#music:`), the ducking by the game
//!   mode, the pause and each category's sounds ([`ducking`], [`categories`], [`mixer`]), the limits on how many play
//!   ([`playback_limits`], the ambient voice count in [`voice`]), occlusion ([`occlusion`]), the listener
//!   ([`listener`]), the options' volumes, a creature's footsteps, movement and clip sounds ([`movement_sounds`],
//!   [`clip_sounds`], [`materials`], [`emitters`], [`movement_sound_state`]), its sound set ([`sound_set`]) and a
//!   line's voice ([`voice_play`]);
//! - music and the area's ambience: the music controller and its theme ([`music_controller`], [`music_theme`]), the
//!   music-state regions ([`music_volume_trigger`]), the area's reverb and its regions ([`reverb_regions`]), the
//!   player's three reverbs ([`reverb_groups`]) and the sound objects ([`sound_object`], [`sound_object_pannable`],
//!   [`event_properties`]).
//!
//! [`event`], [`reverb`] and the mixing half of [`voice`] are the host's own design for the parts FMOD plays (an
//! event's layers, the reverb's sound, rolloff and pan), not rules of the exe.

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
pub mod materials;
pub mod mixer;
pub mod movement_sound_state;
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
