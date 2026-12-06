//! What an area places for sound, through the shim (DAOParagonEngine #30): its music and reverb presets, its sound
//! objects and its triggers' sounds and music states. The sound projects (`.fev`) and sample banks (`.fsb`) are
//! paragon-formats' (#565).

use crate::text;
use std::ffi::c_char;

mod ffi {
    use super::c_char;

    #[repr(C)]
    #[derive(Default)]
    pub struct dl_sound_object {
        pub at: [f32; 3],
        pub turn: [f32; 4],
        pub active: i32,
        pub volume: f32,
        pub pitch: f32,
        pub fade_in: i32,
        pub fade_out: i32,
        pub max_distance_mult: f32,
        pub cone_inside: f32,
        pub cone_outside: f32,
        pub cone_volume: f32,
        pub present: i32,
        pub priority: i32,
        pub occludable: i32,
        pub object_id: i32,
    }

    #[repr(C)]
    #[derive(Default)]
    pub struct dl_area_music_trigger {
        pub enter_state: i32,
        pub enter_delay_ms: i32,
        pub exit_state: i32,
        pub exit_delay_ms: i32,
    }

    unsafe extern "C" {
        pub fn dl_area_music_preset(area: *const crate::ffi::Area) -> *const c_char;
        pub fn dl_area_reverb_preset(area: *const crate::ffi::Area) -> *const c_char;
        pub fn dl_area_sound_count(area: *const crate::ffi::Area) -> u32;
        pub fn dl_area_sound(area: *const crate::ffi::Area, at: u32, out: *mut dl_sound_object) -> i32;
        pub fn dl_area_sound_event(area: *const crate::ffi::Area, at: u32) -> *const c_char;
        pub fn dl_area_sound_tag(area: *const crate::ffi::Area, at: u32) -> *const c_char;
        pub fn dl_area_trigger_sound_count(area: *const crate::ffi::Area, trigger: u32) -> u32;
        pub fn dl_area_trigger_sound(
            area: *const crate::ffi::Area,
            trigger: u32,
            at: u32,
            out: *mut dl_sound_object,
        ) -> i32;
        pub fn dl_area_trigger_sound_event(area: *const crate::ffi::Area, trigger: u32, at: u32) -> *const c_char;
        pub fn dl_area_trigger_reverb(area: *const crate::ffi::Area, trigger: u32) -> *const c_char;
        pub fn dl_area_trigger_music(
            area: *const crate::ffi::Area,
            trigger: u32,
            out: *mut dl_area_music_trigger,
        ) -> i32;
    }
}

pub(crate) use ffi::{dl_area_music_trigger, dl_sound_object};

/// A sound an area places (a `SoundList` entry): an event by its path, where, and how the engine
/// changes the event's own properties (see DAOLib dev/AUDIO.md, "Q5").
#[derive(Clone, Debug, Default)]
pub struct AreaSound {
    /// Its object id: the SoundList entry's ObjectId of a `.are` or the ObjectID a save gave it, as
    /// `CCArea::ReadSoundList` (0x0067DA40) hands it to `CCSoundObject::CCSoundObject` (and so `CCObject`); 0 for an
    /// entry of a `.are` without one (-1 goes on to `CGameObject`'s constructor, which makes the id; the audio host
    /// holds no id counter), and for a sounds region's objects.
    pub id: u32,
    pub event: String,
    pub tag: String,
    pub at: [f32; 3],
    pub turn: [f32; 4],
    pub active: bool,
    /// Decibels, 0 or less.
    pub volume: f32,
    pub pitch: f32,
    pub fade_in_ms: i32,
    pub fade_out_ms: i32,
    pub max_distance_mult: f32,
    pub cone_inside: f32,
    pub cone_outside: f32,
    pub cone_volume: f32,
    /// Which of the four fields above the struct holds (bit 0 `MaxDistanceMult`, 1 `ConeInside`, 2 `ConeOutside`,
    /// 3 `ConeVolume`); the others are 0, as the engine reads them (0x007C21C0).
    pub present: u8,
    pub priority: i32,
    pub occludable: bool,
}

impl AreaSound {
    /// An object id as `ReadSoundList` reads it (`ReadFieldDWORD` default 0xFFFFFFFF, 0x0067DBF2): the id of an entry
    /// that has one, 0 for -1.
    pub(crate) fn id_of(object_id: i32) -> u32 {
        u32::try_from(object_id).unwrap_or(0)
    }

    pub(crate) fn from_raw(event: String, tag: String, o: &dl_sound_object) -> Self {
        Self {
            id: 0,
            event,
            tag,
            at: o.at,
            turn: o.turn,
            active: o.active != 0,
            volume: o.volume,
            pitch: o.pitch,
            fade_in_ms: o.fade_in,
            fade_out_ms: o.fade_out,
            max_distance_mult: o.max_distance_mult,
            cone_inside: o.cone_inside,
            cone_outside: o.cone_outside,
            cone_volume: o.cone_volume,
            present: o.present as u8,
            priority: o.priority,
            occludable: o.occludable != 0,
        }
    }
}

/// A music region's states: the `music_state` set as the party enters and leaves it, after delays.
#[derive(Clone, Copy, Debug, Default)]
pub struct MusicRegion {
    pub enter_state: i32,
    pub enter_delay_ms: i32,
    pub exit_state: i32,
    pub exit_delay_ms: i32,
}

impl From<dl_area_music_trigger> for MusicRegion {
    fn from(m: dl_area_music_trigger) -> Self {
        Self {
            enter_state: m.enter_state,
            enter_delay_ms: m.enter_delay_ms,
            exit_state: m.exit_state,
            exit_delay_ms: m.exit_delay_ms,
        }
    }
}

/// What an area says of its sound: the `.are` fields, read out of the handle as it is parsed.
pub(crate) struct AreaAudio {
    pub music_preset: String,
    pub reverb_preset: String,
    pub sounds: Vec<AreaSound>,
}

pub(crate) fn area_audio(raw: *const crate::ffi::Area) -> AreaAudio {
    let sounds = (0..unsafe { ffi::dl_area_sound_count(raw) })
        .filter_map(|i| {
            let mut o = dl_sound_object::default();
            (unsafe { ffi::dl_area_sound(raw, i, &mut o) } != 0).then(|| AreaSound {
                id: AreaSound::id_of(o.object_id),
                ..AreaSound::from_raw(
                    text(unsafe { ffi::dl_area_sound_event(raw, i) }),
                    text(unsafe { ffi::dl_area_sound_tag(raw, i) }),
                    &o,
                )
            })
        })
        .collect();
    AreaAudio {
        music_preset: text(unsafe { ffi::dl_area_music_preset(raw) }),
        reverb_preset: text(unsafe { ffi::dl_area_reverb_preset(raw) }),
        sounds,
    }
}

/// A trigger's sound: its reverb preset, its sounds and its music states.
pub(crate) fn trigger_audio(raw: *const crate::ffi::Area, trigger: u32) -> (String, Vec<AreaSound>, MusicRegion) {
    let sounds = (0..unsafe { ffi::dl_area_trigger_sound_count(raw, trigger) })
        .filter_map(|i| {
            let mut o = dl_sound_object::default();
            (unsafe { ffi::dl_area_trigger_sound(raw, trigger, i, &mut o) } != 0).then(|| {
                AreaSound::from_raw(
                    text(unsafe { ffi::dl_area_trigger_sound_event(raw, trigger, i) }),
                    String::new(),
                    &o,
                )
            })
        })
        .collect();
    let mut m = dl_area_music_trigger::default();
    unsafe { ffi::dl_area_trigger_music(raw, trigger, &mut m) };
    (
        text(unsafe { ffi::dl_area_trigger_reverb(raw, trigger) }),
        sounds,
        m.into(),
    )
}

#[cfg(test)]
mod tests {
    use super::{AreaSound, dl_sound_object};

    /// `CCSoundObject::ReadFields` (0x007C21C0): each field of the struct lands in the object as read: Volume, Pitch,
    /// MaxDistanceMult and the cones as floats, FadeIn, FadeOut and Priority as ints, the Sound string as the event.
    #[test]
    fn a_sound_objects_fields_are_kept_as_the_struct_gives_them() {
        let raw = dl_sound_object {
            active: 1,
            volume: -6.0,
            pitch: 0.5,
            fade_in: 250,
            fade_out: 1500,
            max_distance_mult: 2.0,
            cone_inside: 30.0,
            cone_outside: 90.0,
            cone_volume: -12.0,
            present: 0b1111,
            priority: 3,
            occludable: 1,
            ..Default::default()
        };
        let s = AreaSound::from_raw("amb/birds".into(), "birds".into(), &raw);
        assert_eq!(s.event, "amb/birds");
        assert_eq!(s.tag, "birds");
        assert!(s.active);
        assert_eq!((s.volume, s.pitch), (-6.0, 0.5));
        assert_eq!((s.fade_in_ms, s.fade_out_ms), (250, 1500));
        assert_eq!(s.max_distance_mult, 2.0);
        assert_eq!((s.cone_inside, s.cone_outside, s.cone_volume), (30.0, 90.0, -12.0));
        assert_eq!(s.present, 0b1111);
        assert_eq!(s.priority, 3);
        assert!(s.occludable);
    }

    /// Active and Occludable are ints whose any nonzero value is true (`TEST EAX,EAX; SETNZ` at 0x007C2219 and
    /// 0x007C239E); 0 is false.
    #[test]
    fn active_and_occludable_are_any_nonzero_int() {
        let on = AreaSound::from_raw(
            String::new(),
            String::new(),
            &dl_sound_object {
                active: 7,
                occludable: -1,
                ..Default::default()
            },
        );
        assert!(on.active && on.occludable);
        let off = AreaSound::from_raw(String::new(), String::new(), &dl_sound_object::default());
        assert!(!off.active && !off.occludable);
    }

    /// A struct without the fields reads every number as 0 (the defaults pushed at 0x007C2288-0x007C2384: FLDZ for the
    /// floats, 0 for the ints), Occludable false over the constructor's 1, and the Sound string empty (0x007C2226): no
    /// event, nothing present.
    #[test]
    fn a_struct_without_the_fields_reads_them_as_zero() {
        let s = AreaSound::from_raw(
            String::new(),
            String::new(),
            &dl_sound_object {
                active: 1,
                ..Default::default()
            },
        );
        assert!(s.event.is_empty());
        assert_eq!((s.volume, s.pitch, s.max_distance_mult), (0.0, 0.0, 0.0));
        assert_eq!((s.cone_inside, s.cone_outside, s.cone_volume), (0.0, 0.0, 0.0));
        assert_eq!((s.fade_in_ms, s.fade_out_ms, s.priority), (0, 0, 0));
        assert_eq!(s.present, 0);
        assert!(!s.occludable);
    }

    /// An area's sound object takes the id its SoundList entry carries (`CCArea::ReadSoundList` 0x0067DA40 passes
    /// `ObjectId` to the object's constructor), so a new game's objects keep their ids; an entry without one (core's
    /// -1) has none to give.
    #[test]
    fn a_sound_object_keeps_the_id_its_entry_carries() {
        assert_eq!(AreaSound::id_of(7), 7);
        assert_eq!(AreaSound::id_of(-1), 0);
    }
}
