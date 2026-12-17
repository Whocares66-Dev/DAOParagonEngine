//! `CCSoundObject::CreateEventInstance` and `SetEventProperties`: the FMOD event properties a sound object changes.

/// An FMOD event's properties a sound object changes (`FMOD_EVENT_PROPERTY` indices 1, 3, 17 to 22, 36 and 37), as
/// `CContent_FMOD::GetEventProperties` 0x005BE8E0 reads them and `SetEventProperties` 0x005BEC30 writes them back.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EventProperties {
    pub volume: f32,
    pub pitch: f32,
    pub fade_in_ms: i32,
    pub fade_out_ms: i32,
    pub min_distance: f32,
    pub max_distance: f32,
    pub cone_inside: f32,
    pub cone_outside: f32,
    pub cone_outside_volume: f32,
    /// The event's mode has the custom rolloff bit (0x04000000).
    pub custom_rolloff: bool,
}

/// A sound object's fields that reach its event (0x007C21C0).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoundObjectFields {
    pub volume_db: f32,
    pub pitch: f32,
    pub fade_in_ms: i32,
    pub fade_out_ms: i32,
    pub max_distance_mult: f32,
    pub cone_inside: f32,
    pub cone_outside: f32,
    pub cone_volume_db: f32,
}

/// Decibels to the linear factor the engine applies to a property (`CreateEventInstance` 0x007C25C0 and 0x007C266F):
/// only for db at or below 0 (`FLDZ; FCOMP; TEST AH,1`, so a positive value and NaN are ignored), the double
/// 10 (0x00AE7D48) to the power db / 20 (the double 0x00AFEBA8, the quotient stored as a float), rounded to a float
/// (pow 0x008E8C50); a factor at or below the float 0.001 (0x00AE7110, `FCOMP; TEST AH,1` keeps only 0.001 < f)
/// becomes 0, so -60 dB is silent.
fn decibel_factor(db: f32) -> Option<f32> {
    if db > 0.0 || db.is_nan() {
        return None;
    }
    Some(decibels_to_gain(db))
}

/// `Audio::DecibelsToGain` (0x005B6110): the double 10 (0x00AE7D48) to the power db / 20 (the double 0x00AFEBA8, the
/// quotient stored as a float), rounded to a float (pow 0x008E8C50); a gain at or below the float 0.001 (0x00AE7110,
/// `TEST AH,0x41`) is 0, one above 1 (`FLD1; FCOM; TEST AH,5`) is 1. NaN fails both tests and comes back as it is.
pub fn decibels_to_gain(db: f32) -> f32 {
    let exponent = (f64::from(db) / DECIBELS_PER_DECADE) as f32;
    let gain = DECIBEL_BASE.powf(f64::from(exponent)) as f32;
    if gain <= SILENT_FACTOR {
        0.0
    } else if gain > 1.0 {
        1.0
    } else {
        gain
    }
}

/// The double 10 at 0x00AE7D48: the base `CreateEventInstance` raises to a decibel value over 20 (0x007C25DF).
const DECIBEL_BASE: f64 = 10.0;

/// The double 20 at 0x00AFEBA8 a decibel value is divided by (`FDIV double`, 0x007C25D5 and 0x007C2684).
const DECIBELS_PER_DECADE: f64 = 20.0;

/// The float 0.001 at 0x00AE7110: a decibel factor not above it becomes 0 (0x007C25FA and 0x007C26A9).
const SILENT_FACTOR: f32 = 0.001;

/// The settings block `ScriptBackend::ForScript_PlaySound` (0x005BC7F0) takes after the path and the position
/// (`SoundPlayParams`, whose constructor 0x0069F5C0 zeroes its flags at +0): each setting is applied to the new
/// instance only where its flag is set, after `PinProject` and the position and before `Start`. None is a null block,
/// which the callers but one pass. The one, `CCVisualEffect::PlayPhaseSound` (0x007EA220), sets the flags 3, the
/// volume and the pitch (0x007EA36C, 0x007EA4D1), with its row's impact or cessation volume and pitch.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SoundPlayParams {
    /// Flag 1 (0x005BC89E): the volume in decibels at +4, given to `SoundEventInstance::SetVolume` (0x005B9450), which
    /// stores its gain ([`decibels_to_gain`]) as the content's volume (`CContent_FMOD::SetVolume` 0x005BF570, +0xD4).
    pub volume: Option<f32>,
    /// Flag 2 (0x005BC8B1): the pitch offset at +8, given to `SoundEventInstance::SetPitchOffset` (0x005B6980), which
    /// the content keeps (`CContent_FMOD::SetPitchOffset` 0x005BF580, +0xD8) and adds to the event's own pitch, in the
    /// raw units the event's pitch is read in (`ApplyVolumeAndPitch` 0x005C3D10: `setPitch` with units 0, 0x005C3E18).
    pub pitch_offset: Option<f32>,
}

impl SoundPlayParams {
    /// The factor the instance's volume is: the volume's gain, 1 where the flag is clear (the content's constructor's).
    pub fn gain(&self) -> f32 {
        self.volume.map_or(1.0, decibels_to_gain)
    }

    /// What is added to the event's pitch: the offset, 0 where the flag is clear.
    pub fn pitch(&self) -> f32 {
        self.pitch_offset.unwrap_or(0.0)
    }
}

impl EventProperties {
    /// Part of `CCSoundObject::CreateEventInstance`: `CCSoundObject::CreateEventInstance` (0x007C23D0), step 5: only
    /// with `MaxDistanceMult` above 0 (a missing field reads 0 and leaves the designer's event). Volume times the
    /// decibel factor, pitch added, fades replaced, both distances times the multiplier, cones replaced and the cone's
    /// outside volume times the factor of `ConeVolume`. `SetEventProperties` writes the minimum distance only when it
    /// is 0 or more, and for a custom rolloff the maximum as the ratio to the event's own, which is the multiplier
    /// ([`Self::max_distance_property`]). The pannable class (a sounds region's, 0x007C2750) then sets the outside
    /// volume to 1: its cone never attenuates.
    pub fn apply_object_fields_to_event(&mut self, f: &SoundObjectFields, pannable: bool) {
        if f.max_distance_mult > 0.0 {
            if let Some(k) = decibel_factor(f.volume_db) {
                self.volume *= k;
            }
            self.pitch += f.pitch;
            self.fade_in_ms = f.fade_in_ms;
            self.fade_out_ms = f.fade_out_ms;
            self.min_distance *= f.max_distance_mult;
            self.max_distance *= f.max_distance_mult;
            self.cone_inside = f.cone_inside;
            self.cone_outside = f.cone_outside;
            if let Some(k) = decibel_factor(f.cone_volume_db) {
                self.cone_outside_volume *= k;
            }
        }
        if pannable {
            self.cone_outside_volume = 1.0;
        }
    }

    /// The properties an instance holds once `CContent_FMOD::LoadEvent` (0x005C3390) and `SoundEventInstance::Resolve`
    /// (0x005BA530) have run, before anything else changes them: the fade-out raised to at least
    /// [`crate::event::MIN_FADE_OUT_MS`] by the load, and, for an instance `Resolve` registered under the max-playbacks
    /// fix (`limited`), the fade-in raised for a 3-D event that is not head-relative
    /// ([`crate::playback_limits::limited_fade_in_ms`], 0x005BAB36..0x005BAB5F). A sound object's own fields come after
    /// ([`Self::apply_object_fields_to_event`]).
    pub fn resolved(mut self, limited: bool, three_d: bool, relative: bool) -> Self {
        self.fade_out_ms = crate::event::load_event_fade_out_ms(self.fade_out_ms.max(0) as u32) as i32;
        if limited {
            self.fade_in_ms = crate::playback_limits::limited_fade_in_ms(three_d, relative, self.fade_in_ms);
        }
        self
    }

    /// The value `SetEventProperties` (0x005BEC30) leaves FMOD's 3D_MINDISTANCE (index 17) at: the new minimum where it
    /// is 0 or more (`FLDZ; FCOMP; TEST AH,0x41; JP` at 0x005BED1F..0x005BED2B skips only a negative one and NaN), else
    /// the event's own `original`, not written.
    pub fn min_distance_property(&self, original: f32) -> f32 {
        if self.min_distance >= 0.0 {
            self.min_distance
        } else {
            original
        }
    }

    /// The value it gives 3D_MAXDISTANCE (index 18, 0x005BECCB): the maximum, or where the event's mode (index 16) has
    /// the custom rolloff bit (0x005BECE3) the maximum over the event's own (`event_max`, read at 0x005BED05 with
    /// `this_instance` 0, the `PUSH EBX`, where every other read passes 1, and divided by with no test, 0x005BED0E),
    /// the curve being scaled rather than cut. Paragon's mixer takes a voice's reach in metres
    /// (`voice::rolloff_reach`), so the sound object's voice is given the scaled maximum itself, which is this ratio
    /// times the event's own.
    pub fn max_distance_property(&self, event_max: f32) -> f32 {
        if self.custom_rolloff {
            self.max_distance / event_max
        } else {
            self.max_distance
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_support::event;
    use crate::tests_support::fields;

    fn params(volume: Option<f32>, pitch_offset: Option<f32>) -> SoundPlayParams {
        SoundPlayParams { volume, pitch_offset }
    }

    /// The test event with the test object's fields, `change`d, applied (not pannable).
    fn applied(change: impl FnOnce(&mut SoundObjectFields)) -> EventProperties {
        let mut f = fields();
        change(&mut f);
        let mut e = event();
        e.apply_object_fields_to_event(&f, false);
        e
    }

    /// Flag 1 (0x005BC89E): the volume at +4 is decibels, its gain `DecibelsToGain`'s (0x005B6110): 0 dB is 1, a cut is
    /// 10^(dB / 20), a boost is held at 1, -60 dB is silent. A block without the flag leaves the volume at 1. Flag 2
    /// (0x005BC8B1): the pitch offset at +8 is added to the event's own pitch (CContent_FMOD +0xD8, summed at
    /// 0x005C3DF7); without the flag nothing is added. A null block, or one whose flags are all clear (the constructor
    /// 0x0069F5C0 zeroes them, 0x0069F5CB), changes neither the volume nor the pitch.
    #[test]
    fn for_script_play_sound_applies_each_setting_whose_flag_is_set() {
        let at = |db: f32| params(Some(db), None).gain();
        assert_eq!(at(0.0), 1.0);
        assert!((at(-6.0) - 0.501_187).abs() < 1e-5);
        assert_eq!(at(-6.0), decibels_to_gain(-6.0));
        assert_eq!(at(6.0), 1.0);
        assert_eq!(at(-60.0), 0.0);
        assert_eq!(params(None, Some(1.0)).gain(), 1.0);
        assert_eq!(params(None, Some(0.5)).pitch(), 0.5);
        assert_eq!(params(None, Some(-1.0)).pitch(), -1.0);
        assert_eq!(params(Some(-6.0), None).pitch(), 0.0);
        let none = SoundPlayParams::default();
        assert_eq!((none.gain(), none.pitch()), (1.0, 0.0));
    }

    /// `CreateEventInstance` 0x007C23D0: an object with no MaxDistanceMult leaves the designer's event alone; with one,
    /// the object's fields are the event's. 0x007C2593-0x007C25A0: MaxDistanceMult at or below 0, or NaN, leaves the
    /// designer's event.
    #[test]
    fn an_object_changes_its_event_only_with_a_positive_distance_multiplier() {
        for m in [0.0, -1.0, f32::NAN] {
            assert_eq!(applied(|f| f.max_distance_mult = m), event(), "{m}");
        }
        let e = applied(|_| {});
        assert!((e.volume - 0.1).abs() < 1e-6, "-20 dB is a tenth");
        assert_eq!((e.pitch, e.fade_out_ms), (0.5, 34));
        assert_eq!((e.min_distance, e.max_distance), (1.0, 50.0));
    }

    /// 0x007C25C0-0x007C2619: the volume times 10^(dB/20) (the double 10 to the float dB/20, rounded to a float) for 0
    /// dB or below; a positive or NaN Volume is ignored. 0x007C25FA: a factor is kept only when the float 0.001
    /// (0x00AE7110) is below it: -60 dB and quieter are silent.
    #[test]
    fn an_objects_volume_scales_its_event_by_decibels_at_or_below_0() {
        let six = 10f64.powf(f64::from(-6.0f32 / 20.0)) as f32;
        for (db, volume) in [
            (-20.0, 0.1),
            (-6.0, six),
            (0.0, 1.0),
            (6.0, 1.0),
            (f32::NAN, 1.0),
            (-60.0, 0.0),
            (-70.0, 0.0),
            (-200.0, 0.0),
        ] {
            assert_eq!(applied(|f| f.volume_db = db).volume, volume, "{db}");
        }
        assert!(applied(|f| f.volume_db = -59.0).volume > 0.001);
    }

    /// 0x007C2629: the object's pitch is added to the event's. 0x007C2623-0x007C2637: the fades are the object's.
    /// 0x007C263F-0x007C2657: both distances times MaxDistanceMult. 0x007C265B-0x007C266B: the cone's angles are the
    /// object's.
    #[test]
    fn an_objects_pitch_adds_and_its_fades_distances_and_cone_replace_its_events() {
        let mut e = EventProperties {
            pitch: 0.25,
            fade_in_ms: 500,
            fade_out_ms: 700,
            ..event()
        };
        e.apply_object_fields_to_event(&fields(), false);
        assert_eq!(e.pitch, 0.75);
        assert_eq!((e.fade_in_ms, e.fade_out_ms), (10, 34));
        let e = applied(|f| f.max_distance_mult = 3.0);
        assert_eq!((e.min_distance, e.max_distance), (6.0, 300.0));
        let e = applied(|f| (f.cone_inside, f.cone_outside) = (30.0, 60.0));
        assert_eq!((e.cone_inside, e.cone_outside), (30.0, 60.0));
    }

    /// 0x007C266F-0x007C26C8: the cone's outside volume times ConeVolume's factor, as Volume's: positive ignored,
    /// 0.001 or less silent.
    #[test]
    fn an_objects_cone_volume_scales_the_outside_volume_by_decibels() {
        for (db, volume) in [(-20.0, 0.05), (3.0, 0.5), (-60.0, 0.0)] {
            assert_eq!(applied(|f| f.cone_volume_db = db).cone_outside_volume, volume, "{db}");
        }
    }

    /// 0x007C276F-0x007C2791: the block is read back and written whole with only the outside volume changed (the 0 at
    /// +0x4C reaches no FMOD property), so every other property is the base step's; a custom rolloff still scales.
    #[test]
    fn a_pannable_objects_other_properties_are_the_base_steps() {
        for m in [0.0, 0.5, 3.0] {
            let f = SoundObjectFields {
                max_distance_mult: m,
                cone_volume_db: -20.0,
                ..fields()
            };
            let mut plain = event();
            plain.apply_object_fields_to_event(&f, false);
            let mut pannable = event();
            pannable.apply_object_fields_to_event(&f, true);
            plain.cone_outside_volume = 1.0;
            assert_eq!(pannable, plain, "{m}");
        }
        let mut e = event();
        e.apply_object_fields_to_event(&fields(), true);
        e.custom_rolloff = true;
        assert_eq!(e.max_distance_property(100.0), 0.5);
        assert_eq!(e.min_distance_property(2.0), 1.0);
    }

    /// `SetEventProperties` 0x005BEC30 writes 3D_MINDISTANCE where the block's minimum is 0 or more (`FLDZ; FCOMP; TEST
    /// AH,0x41; JP` at 0x005BED1F..0x005BED2B): 0 itself is written, not the event's own. A negative or NaN minimum
    /// takes the JP at 0x005BED2B: nothing written, the event keeps its own.
    #[test]
    fn set_event_properties_writes_a_minimum_of_nought_or_more() {
        for (min, written) in [
            (0.0, 0.0),
            (1.5, 1.5),
            (10.0, 10.0),
            (-1.0, 5.0),
            (-0.001, 5.0),
            (f32::NAN, 5.0),
        ] {
            let e = EventProperties {
                min_distance: min,
                ..event()
            };
            assert_eq!(e.min_distance_property(5.0), written, "{min}");
        }
    }

    /// Without the custom rolloff bit (the JZ at 0x005BECEF) 3D_MAXDISTANCE is the block's maximum, whatever the
    /// event's. With it the maximum written is the block's over the event's maximum as it stands (0x005BED0E), with no
    /// test of it: a doubled maximum writes 2, and an event's maximum of 0 is divided by as it is.
    #[test]
    fn set_event_properties_writes_a_custom_rolloffs_maximum_as_its_ratio() {
        for (custom_rolloff, event_max, written) in [
            (false, 20.0, 40.0),
            (false, 0.0, 40.0),
            (true, 20.0, 2.0),
            (true, 80.0, 0.5),
            (true, 0.0, f32::INFINITY),
        ] {
            let e = EventProperties {
                max_distance: 40.0,
                custom_rolloff,
                ..event()
            };
            assert_eq!(
                e.max_distance_property(event_max),
                written,
                "{custom_rolloff} {event_max}"
            );
        }
    }

    /// `CreateEventInstance` 0x007C23D0 scales both distances by `MaxDistanceMult` before the write: for a custom
    /// rolloff the maximum written is the multiplier itself, and the minimum is the scaled one.
    #[test]
    fn set_event_properties_after_an_objects_multiplier_writes_it_as_the_custom_ratio() {
        let mut e = applied(|f| f.max_distance_mult = 3.0);
        e.custom_rolloff = true;
        assert_eq!(e.max_distance_property(100.0), 3.0);
        assert_eq!(e.min_distance_property(2.0), 6.0);
    }

    /// 0x005B6110: between the floors the gain is 10^(dB/20), the exponent dB / 20 taken in doubles. 0x005B6149: a gain
    /// at or below the float 0.001 (0x00AE7110) is 0, so -60 dB and quieter are silent. 0x005B615D: a gain above 1 is
    /// 1, so a positive dB never amplifies. 0x005B614C, 0x005B6166: NaN is unordered, fails both tests and comes back.
    #[test]
    fn decibels_to_gain_is_ten_to_the_twentieth_of_the_decibels_between_silence_and_one() {
        assert!((decibels_to_gain(-6.0) - 0.501_187).abs() < 1e-6);
        assert!((decibels_to_gain(-20.0) - 0.1).abs() < 1e-7);
        assert!((decibels_to_gain(-40.0) - 0.01).abs() < 1e-8);
        for db in [-60.0, -61.0, -80.0, -200.0, f32::NEG_INFINITY] {
            assert_eq!(decibels_to_gain(db), 0.0, "{db}");
        }
        assert!(decibels_to_gain(-59.9) > SILENT_FACTOR);
        for db in [0.0, -0.0, 0.001, 6.0, 60.0, f32::INFINITY] {
            assert_eq!(decibels_to_gain(db), 1.0, "{db}");
        }
        assert!(decibels_to_gain(f32::NAN).is_nan());
    }
}
