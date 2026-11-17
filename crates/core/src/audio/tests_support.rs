//! Fixtures the audio tests share.

use crate::audio::ducking::Ducking;
use crate::audio::event_properties::EventProperties;
use crate::audio::event_properties::SoundObjectFields;
use crate::audio::playback_limits::LimitedVoice;
use crate::audio::sound_object::SoundObjectState;
use crate::gui::GameMode;
use crate::math::Vec2;
use crate::math::Vec3;

/// A test's source: a music instance by its number and path.
pub(crate) type Source = (u32, &'static str);

/// The ducking after these modes, one frame each, no music sounding.
pub(crate) fn ducking_after(modes: &[GameMode]) -> Ducking<Source> {
    let mut d = Ducking::default();
    for &mode in modes {
        d.update_ducking(mode, None, 1.0);
    }
    d
}

pub(crate) fn fields() -> SoundObjectFields {
    SoundObjectFields {
        volume_db: -20.0,
        pitch: 0.5,
        fade_in_ms: 10,
        fade_out_ms: 34,
        max_distance_mult: 0.5,
        cone_inside: 360.0,
        cone_outside: 360.0,
        cone_volume_db: 0.0,
    }
}

pub(crate) fn event() -> EventProperties {
    EventProperties {
        volume: 1.0,
        pitch: 0.0,
        fade_in_ms: 0,
        fade_out_ms: 0,
        min_distance: 2.0,
        max_distance: 100.0,
        cone_inside: 90.0,
        cone_outside: 180.0,
        cone_outside_volume: 0.5,
        custom_rolloff: false,
    }
}

/// An object the tick would start: active, not playing, in the world, with an instance.
pub(crate) fn startable() -> SoundObjectState {
    SoundObjectState {
        active: true,
        playing: false,
        in_world: true,
        has_instance: true,
    }
}

pub(crate) fn square_at(x: f32, y: f32, half: f32) -> Vec<Vec2> {
    vec![
        Vec2::new(x - half, y - half),
        Vec2::new(x + half, y - half),
        Vec2::new(x + half, y + half),
        Vec2::new(x - half, y + half),
    ]
}

pub(crate) fn at(p: Vec3, max_playbacks: i32, playing: bool) -> LimitedVoice {
    LimitedVoice {
        at: p,
        max_distance: 20.0,
        max_playbacks,
        playing,
        valid: true,
        stopped: false,
    }
}
