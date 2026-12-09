//! Options volumes and category gains.

use bevy::prelude::*;
use paragon_core::audio::mixer::VOICE_CATEGORIES;
use paragon_core::audio::voice;

/// The options' volumes (`AudioOptions`): each category's gain, -60 dB (silence) where its sounds are disabled.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct Volumes {
    pub effects: f32,
    pub music: f32,
    pub dialog: f32,
    /// Whether a movie's sound is on ([`paragon_core::video::movie_player::sound_enabled`]): the sound effects' switch
    /// and slider alone.
    pub movie_sound: bool,
}

impl Default for Volumes {
    fn default() -> Self {
        Self {
            effects: 1.0,
            music: 1.0,
            dialog: 1.0,
            movie_sound: true,
        }
    }
}

impl Volumes {
    pub fn from_options(o: &paragon_core::gui::panels::options::Options) -> Self {
        let gain = |disabled: &str, volume: &str| {
            voice::options_gain(
                o.number(disabled) != 0.0,
                o.number("AudioOptions.SoundDisabled") != 0.0,
                o.number(volume),
            )
        };
        Self {
            effects: gain("AudioOptions.SFXDisabled", "AudioOptions.SoundFXVolume"),
            music: gain("AudioOptions.MusicDisabled", "AudioOptions.MusicVolume"),
            dialog: gain("AudioOptions.DialogDisabled", "AudioOptions.DialogVolume"),
            movie_sound: paragon_core::video::movie_player::sound_enabled(
                o.number("AudioOptions.SFXDisabled") != 0.0,
                o.number("AudioOptions.SoundFXVolume"),
            ),
        }
    }

    /// The gain of a voice, given its parent category where it has one.
    pub(super) fn of(&self, music: bool, category: &str) -> f32 {
        if music {
            self.music
        } else if VOICE_CATEGORIES.contains(&category) {
            self.dialog
        } else {
            self.effects
        }
    }
}
