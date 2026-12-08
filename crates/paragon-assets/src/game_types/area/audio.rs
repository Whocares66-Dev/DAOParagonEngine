use super::{AreaTrigger, objects::object};
use crate::{AreaSound, MusicRegion};
use paragon_formats::{area as file, gff3};

/// A sound object as core reads it into the engine's fields (`CCSoundObject::ReadFields` 0x007C21C0): each of the four
/// optional fields 0 where the struct lacks it, its bit in `present` clear; its id 0 (a trigger's sounds have none).
fn sound(s: file::Sound, region: bool) -> AreaSound {
    AreaSound {
        id: if region {
            0
        } else {
            u32::try_from(s.object_id).unwrap_or(0)
        },
        event: s.sound,
        tag: if region { String::new() } else { s.placed.tag },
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

/// An area's own sound objects: each with the id its SoundList entry carries (`CCArea::ReadSoundList` 0x0067DA40,
/// `ReadFieldDWORD` default 0xFFFFFFFF at 0x0067DBF2), 0 for one without (-1).
pub(super) fn area_sounds(sounds: Vec<file::Sound>) -> Vec<AreaSound> {
    sounds.into_iter().map(|s| sound(s, false)).collect()
}

/// A placed trigger and its audio. A trigger's sounds carry neither a tag nor an object id.
pub(super) fn trigger(t: file::Trigger, vars: Option<gff3::Struct<'_>>) -> AreaTrigger {
    AreaTrigger {
        object: object(t.placed, vars),
        kind: t.kind.unwrap_or(-1),
        script: t.script,
        outline: t.geometry,
        reverb: t.reverb_preset,
        sounds: t.sounds.into_iter().map(|s| sound(s, true)).collect(),
        music: MusicRegion {
            enter_state: t.enter_state,
            enter_delay_ms: t.enter_state_delay,
            exit_state: t.exit_state,
            exit_delay_ms: t.exit_state_delay,
        },
    }
}
