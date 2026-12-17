use super::{AreaTrigger, objects::object};
use crate::{AreaSound, MusicRegion};
use paragon_formats::area as file;

/// A sound object as core reads it into the engine's fields (`CCSoundObject::ReadFields` 0x007C21C0): each of the four
/// optional fields 0 where the struct lacks it, its bit in `present` clear. Its id is the one its SoundList entry carries,
/// an area's (`CCArea::ReadSoundList` 0x0067DA40) and a sounds region's (`CCTriggerAudioVolume::ReadSoundList`
/// 0x0079A000) alike, `ReadFieldDWORD` with the default 0xFFFFFFFF: 0 for one without, which takes a new id. Its tag is
/// its own (`CCObject::ReadFields` 0x0069AAD0), a region's sounds' too.
pub(super) fn sound(s: file::Sound) -> AreaSound {
    AreaSound {
        id: u32::try_from(s.object_id).unwrap_or(0),
        event: s.sound,
        tag: s.placed.tag,
        at: s.placed.at,
        turn: s.placed.turn,
        // The constructor's 1 (0x00699BA4) stays where the instance lacks Active (ReadFields 0x0069AD39).
        active: s.placed.active.unwrap_or(1) != 0,
        volume: s.volume,
        pitch: s.pitch,
        fade_in_ms: s.fade_in,
        fade_out_ms: s.fade_out,
        max_distance_mult: s.max_distance_mult.unwrap_or(0.0),
        cone_inside: s.cone_inside.unwrap_or(0.0),
        cone_outside: s.cone_outside.unwrap_or(0.0),
        cone_volume: s.cone_volume.unwrap_or(0.0),
        present: u8::from(s.max_distance_mult.is_some())
            | u8::from(s.cone_inside.is_some()) << 1
            | u8::from(s.cone_outside.is_some()) << 2
            | u8::from(s.cone_volume.is_some()) << 3,
        priority: s.priority,
        occludable: s.occludable,
    }
}

/// A placed trigger and its audio.
pub(super) fn trigger(t: file::Trigger) -> AreaTrigger {
    AreaTrigger {
        object: object(t.placed),
        kind: t.kind.unwrap_or(-1),
        script: t.script,
        outline: t.geometry,
        reverb: t.reverb_preset,
        sounds: t.sounds.into_iter().map(sound).collect(),
        music: MusicRegion {
            enter_state: t.enter_state,
            enter_delay_ms: t.enter_state_delay,
            exit_state: t.exit_state,
            exit_delay_ms: t.exit_state_delay,
        },
    }
}
