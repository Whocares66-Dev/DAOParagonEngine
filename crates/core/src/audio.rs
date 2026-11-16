//! The engine's sound rules that need no audio device (DAOLib dev/AUDIO.md, "Ambience", Q5 and Q7, and the listener's
//! reverb of 2026-10-31): a sound object's flags, what its fields do to its FMOD event, the audio triggers' enter and
//! leave, the listener's reverb stack, the renderer's three reverb groups with their fade, and which reverb an event
//! sends to. The host plays; these say what to play and when.

use crate::gui::GameMode;
use crate::math::{Vec2, Vec3};

pub mod emitters;
pub mod event;
pub mod materials;
pub mod reverb;
pub mod sound_set;
pub mod voice;

// --- A sound object (CCSoundObject, 0x4B0 bytes) ---------------------------------------------------------------------

/// What the host does after [`SoundObjectState::set_in_world`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InWorldOrder {
    Nothing,
    /// The event is made (vtable +0x1C0, `CreateEventInstance` 0x007C23D0).
    MakeEvent,
    /// `StopSoundObject`, then the instance is deleted at once (which likely cuts the fade-out).
    StopAndDelete,
}

/// What the host does after [`SoundObjectState::set_active`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActiveOrder {
    /// `ForScript_PlaySoundObject`.
    Play,
    /// `ForScript_StopSoundObject`.
    Stop,
}

/// A sound object's flags: `Active` (+0x4A0, the template's and saved), playing (+0x4A1), in the world (+0x4A2), and
/// whether it holds an event instance (+0x440).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SoundObjectState {
    pub active: bool,
    pub playing: bool,
    pub in_world: bool,
    pub has_instance: bool,
}

impl SoundObjectState {
    /// The vtable +0x140 setter (0x007C2090; the ledger calls it `SetActive`, it sets the +0x4A2 flag): the area's load
    /// ends with it true for every sound object (0x0067C160), its teardown with it false. True makes the event if
    /// there is none; false stops the object and deletes the instance.
    pub fn set_in_world(&mut self, in_world: bool) -> InWorldOrder {
        self.in_world = in_world;
        if in_world {
            if self.has_instance {
                return InWorldOrder::Nothing;
            }
            return InWorldOrder::MakeEvent;
        }
        // The stop that goes first clears the flag where there was an instance to stop (0x007C1FF0).
        self.stop_sound_object();
        self.has_instance = false;
        InWorldOrder::StopAndDelete
    }

    /// `ForScript_PlaySoundObject` (0x007C20F0): with an event instance, the playing flag (+0x4A1) is set and the event
    /// started (the host's, again if it plays: no check); without one, nothing. Active (+0x4A0) is left as it is, so a
    /// script's play does not save the object as on. Whether the host has an event to start.
    pub fn play_sound_object(&mut self) -> bool {
        if self.has_instance {
            self.playing = true;
        }
        self.has_instance
    }

    /// `ForScript_StopSoundObject` (0x007C1FF0): with an instance, the playing flag cleared and the event stopped; Active
    /// is left set, so the tick ([`Self::ai_update_plays`]) starts an active object again. The flag is a latch: nothing
    /// else clears it, not an event ending or going out of earshot (FMOD's own). Whether the host has an event to stop.
    pub fn stop_sound_object(&mut self) -> bool {
        if self.has_instance {
            self.playing = false;
        }
        self.has_instance
    }

    /// `CCSoundObject::SetActive` (0x007C2190): a changed value is kept and starts (`Play`) or stops (`Stop`) the
    /// object; the same value does nothing.
    pub fn set_active(&mut self, active: bool) -> Option<ActiveOrder> {
        if active == self.active {
            return None;
        }
        self.active = active;
        if active {
            self.play_sound_object();
            Some(ActiveOrder::Play)
        } else {
            self.stop_sound_object();
            Some(ActiveOrder::Stop)
        }
    }

    /// The tick (vtable +0x160, `AIUpdate` 0x007C2150): the object plays when it is active, not playing and in the
    /// world, unless the game is loading. No range test: distance is FMOD's.
    pub fn ai_update_plays(&self, mode: GameMode) -> bool {
        self.active && !self.playing && self.in_world && mode != GameMode::Loading
    }
}

// --- A sounds region's sound object (CCSoundObjectPannable, 0x4E0 bytes) -------------------------------------------------

/// The float 4.0 at 0x00ADEF1C: the margin a sounds region's radius has beyond its farthest corner (the constructor
/// 0x0079B550 stores it at +0x534, `Load` adds it), and how far the listener moves before a pannable object is placed again
/// before its time (0x007C3034).
pub const PANNABLE_MARGIN: f32 = 4.0;

/// The double 0.06 at 0x00B0E1F0: the seconds a pannable object waits before it is placed again (0x007C3027).
const PANNABLE_WAIT_S: f64 = 0.06;

/// The float 0x3D75C28F (0.06) at 0x00B225A8: the timer a placing leaves (0x007C30FC), so the next tick looks again.
const PANNABLE_WAIT_AFTER_MOVE_S: f32 = 0.06;

/// The double at 0x00B225B8: the seconds per step of the timer's random start (0x007C305E).
const PANNABLE_JITTER_STEP_S: f64 = 0.000_299_999_99;

/// The double 0.005 at 0x00B225B0 the random start is lowered by (0x007C3064).
const PANNABLE_JITTER_OFFSET_S: f64 = 0.005;

/// The 100 at 0x007C304F the random draw is taken modulo.
const PANNABLE_JITTER_STEPS: u32 = 100;

/// The float 0.25 at 0x00AFF3E8: the listener must have moved further than this since the last placing to be placed
/// again (0x007C3070).
const PANNABLE_MIN_MOVE: f32 = 0.25;

/// The float 10000 at 0x00AFB900: the nearest distance `GetNearestPointOnOutline` starts from; no corner farther counts.
const OUTLINE_SEARCH_START: f32 = 10000.0;

/// A sounds region's radius (`CCTriggerAudioVolume::Load` 0x0079A490, +0x530): the distance from its place (+0x120) to
/// the farthest of its corners (`at` - corner, each distance a float; a corner not nearer than the radius so far replaces
/// it, so a NaN does), plus [`PANNABLE_MARGIN`]; the margin alone with no corners.
pub fn audio_volume_radius(at: Vec3, corners: &[Vec3]) -> f32 {
    let mut radius = 0.0f32;
    for &corner in corners {
        let d = (at - corner).length();
        radius = if d < radius { radius } else { d };
    }
    radius + PANNABLE_MARGIN
}

/// `CCTrigger::GetNearestPointOnOutline` (0x00798DE0): the point of the outline (each corner to the next, the last to the
/// first) nearest `point`, in 3D. On each edge `a` to `b` the share t = (p - a) . (b - a) / |b - a|² (each sum a float):
/// over 1 gives `a` + (`b` - `a`), under 0 gives `a`, else `a` + t (`b` - `a`); a NaN share gives a NaN point, never taken. The
/// first point strictly nearer than any before (from [`OUTLINE_SEARCH_START`]) is the answer; none (no corners, or all
/// 10000 or more away) gives (0, 0, 0). The trigger's cache of the last point asked (+0x4E0, +0x4F0) answers the same.
pub fn get_nearest_point_on_outline(outline: &[Vec3], point: Vec3) -> Vec3 {
    let mut best = (OUTLINE_SEARCH_START, Vec3::ZERO);
    let n = outline.len();
    for i in 0..n {
        let (a, b) = (outline[i], outline[if i == n - 1 { 0 } else { i + 1 }]);
        let ap = point - a;
        let ab = b - a;
        let [ax, ay, az] = ab.to_array().map(f64::from);
        let [px, py, pz] = ap.to_array().map(f64::from);
        let along = (ay * py + ax * px + az * pz) as f32;
        let length = (ay * ay + ax * ax + az * az) as f32;
        let t = along / length;
        let candidate = if t > 1.0 {
            a + ab
        } else if t < 0.0 {
            a
        } else {
            // t in [0, 1], or NaN (0x00798F28: `FLDZ; FCOMP`, an unordered compare falls to the scaling).
            a + ab * t
        };
        let d = (point - candidate).length();
        if d < best.0 {
            best = (d, candidate);
        }
    }
    best.1
}

/// What the host does to a pannable object's event after [`Pannable::ai_update`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PannableOrder {
    /// `SoundEventInstance::Set3DPosition` (0x005B67D0) only: the listener stands in the region.
    Position(Vec3),
    /// Set3DPosition to the outline's point, then `Set3DOrientation` (0x005B67F0) to the unit direction from it to the
    /// listener.
    Panned { position: Vec3, orientation: Vec3 },
}

/// The region a pannable object belongs to, as its tick reads it: its place (+0x120), radius (+0x530,
/// [`audio_volume_radius`]) and outline's corners in the world.
#[derive(Clone, Copy, Debug)]
pub struct PannableRegion<'a> {
    pub at: Vec3,
    pub radius: f32,
    pub outline: &'a [Vec3],
}

/// A sounds region's sound object's own state (`CCSoundObjectPannable`, constructor 0x007C2B20 zeroes both): the listener's
/// place at the last placing (+0x4C0) and the seconds since (+0x4D0).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pannable {
    pub listener_at: Vec3,
    pub timer: f32,
}

impl Pannable {
    /// `CCSoundObjectPannable::AIUpdate` (0x007C2EE0), with an event instance and a region (else nothing, not even the
    /// timer): the timer gains `seconds`, then the base tick runs ([`SoundObjectState::ai_update_plays`], the host's).
    /// Not while loading ([`GameMode::Loading`], the manager's +0x5C), and only while the listener is within the event's
    /// `max_distance` (instance +0x10) of the region's radius (distance to its place less `max_distance` not above the
    /// radius; a NaN passes): with the listener inside the region (`inside`, the area's list at +0x368 of the sounds
    /// regions holding it, `CCArea::UpdateTriggersAtListener` 0x00682020) the event is at the listener, timer untouched.
    /// Else, once the timer is 0.06 or more or the listener has moved more than 4 since the last placing, the timer restarts
    /// at `rand() % 100` x 0.0003 - 0.005 (`rand` drawn only then), and if that move is over 0.25 the listener's place is
    /// kept, the event goes to the outline's nearest point ([`get_nearest_point_on_outline`]) at the listener's height,
    /// facing the listener ([`Vec3::normalized`]), and the timer is set to 0.06. Otherwise the event stays where it
    /// was.
    pub fn ai_update(
        &mut self,
        seconds: f32,
        mode: GameMode,
        listener: Vec3,
        region: PannableRegion<'_>,
        max_distance: f32,
        inside: bool,
        rand: impl FnOnce() -> u32,
    ) -> Option<PannableOrder> {
        self.timer += seconds;
        if mode == GameMode::Loading {
            return None;
        }
        let reach = f64::from((region.at - listener).length()) - f64::from(max_distance);
        if f64::from(region.radius) < reach {
            return None;
        }
        if inside {
            return Some(PannableOrder::Position(listener));
        }
        let moved = (listener - self.listener_at).length();
        if !(f64::from(self.timer) >= PANNABLE_WAIT_S || PANNABLE_MARGIN < moved) {
            return None;
        }
        let step = rand() % PANNABLE_JITTER_STEPS;
        self.timer = (f64::from(step) * PANNABLE_JITTER_STEP_S - PANNABLE_JITTER_OFFSET_S) as f32;
        // 0x007C3070: `FLD 0.25; FCOMP moved; TEST AH,5; JP` places only for 0.25 < moved (a NaN move does not).
        let moved_enough = PANNABLE_MIN_MOVE < moved;
        if !moved_enough {
            return None;
        }
        self.listener_at = listener;
        // The outline's point at the listener's height (0x007C30B4).
        let Vec3 { x, y, z: _ } = get_nearest_point_on_outline(region.outline, listener);
        let Vec3 { x: _, y: _, z } = listener;
        let position = Vec3::new(x, y, z);
        let orientation = (listener - position).normalized();
        self.timer = PANNABLE_WAIT_AFTER_MOVE_S;
        Some(PannableOrder::Panned { position, orientation })
    }
}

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
    /// Flag 2 (0x005BC8B1): the pitch offset at +8, given to `SoundEventInstance::SetPitchOffset` (0x005B6980), which the
    /// content keeps (`CContent_FMOD::SetPitchOffset` 0x005BF580, +0xD8) and adds to the event's own pitch, in the raw units
    /// the event's pitch is read in (`ApplyVolumeAndPitch` 0x005C3D10: `setPitch` with units 0, 0x005C3E18).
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
    /// Part of `CCSoundObject::CreateEventInstance`: `CCSoundObject::CreateEventInstance` (0x007C23D0), step 5: only with `MaxDistanceMult` above 0 (a missing field
    /// reads 0 and leaves the designer's event). Volume times the decibel factor, pitch added, fades replaced, both
    /// distances times the multiplier, cones replaced and the cone's outside volume times the factor of `ConeVolume`.
    /// `SetEventProperties` writes the minimum distance only when it is 0 or more, and for a custom rolloff the maximum
    /// as the ratio to the event's own, which is the multiplier ([`Self::max_distance_property`]).
    /// The pannable class (a sounds region's, 0x007C2750) then sets the outside volume to 1: its cone never attenuates.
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
    /// `this_instance` 0, the `PUSH EBX`, where every other read passes 1, and divided by with no test, 0x005BED0E), the
    /// curve being scaled rather than cut. Paragon's mixer takes a voice's reach in metres (`voice::rolloff_reach`), so
    /// the sound object's voice is given the scaled maximum itself, which is this ratio times the event's own.
    pub fn max_distance_property(&self, event_max: f32) -> f32 {
        if self.custom_rolloff {
            self.max_distance / event_max
        } else {
            self.max_distance
        }
    }
}

/// The reverb preset of a point (`CCArea::GetReverbPresetAtPoint` 0x0067DCB0): of the reverb-capable triggers
/// (`CCTriggerAudioReverb` and `CCTriggerAudioVolume`, cast +0x1D4) whose shape holds the point, the one whose x-y
/// bounding rectangle has the smallest area, the first of equals and only below 9,999,999 (0x00B0DACC); else the
/// area's own. `regions` gives each reverb-capable trigger's preset and whether it holds the point, with its rectangle's
/// width and height.
pub fn reverb_preset_at<'a>(own: &'a str, regions: impl IntoIterator<Item = (&'a str, bool, f32, f32)>) -> &'a str {
    let mut smallest = 9_999_999.0_f32;
    let mut preset = own;
    for (reverb, holds, width, height) in regions {
        if !holds {
            continue;
        }
        let size = width * height;
        if size < smallest {
            smallest = size;
            preset = reverb;
        }
    }
    preset
}

/// A trigger's Type whose class is `CCTriggerAudioReverb` (a reverb region).
pub const TRIGGER_AUDIO_REVERB: i32 = 3;

/// A trigger's Type whose class is `CCTriggerAudioVolume` (a sounds region).
pub const TRIGGER_AUDIO_VOLUME: i32 = 4;

/// [`reverb_preset_at`] over an area's triggers as its file gives them, each (Type, outline on the ground, preset): the
/// two reverb-capable classes ([`TRIGGER_AUDIO_REVERB`], [`TRIGGER_AUDIO_VOLUME`]: the cast at slot 0x1D4 answers for no
/// other), each holding the point by `CCTrigger::ContainsPoint` (0x00799130, the virtual call at 0x0067DCB0's loop), its
/// rectangle the outline's bounds (`CCTrigger::GetBoundingBox`).
pub fn reverb_preset_at_point<'a, 'o>(
    own: &'a str,
    triggers: impl IntoIterator<Item = (i32, &'o [Vec2], &'a str)>,
    point: Vec2,
) -> &'a str {
    reverb_preset_at(
        own,
        triggers
            .into_iter()
            .filter(|(kind, ..)| matches!(*kind, TRIGGER_AUDIO_REVERB | TRIGGER_AUDIO_VOLUME))
            .map(|(_, outline, reverb)| {
                let bounds = |of: fn(&Vec2) -> f32| {
                    outline
                        .iter()
                        .map(of)
                        .fold((f32::MAX, f32::MIN), |(least, most), v| (least.min(v), most.max(v)))
                };
                let ((left, right), (bottom, top)) = (bounds(|p| p.x), bounds(|p| p.y));
                (
                    reverb,
                    crate::world::interact::contains_point(point, outline),
                    right - left,
                    top - bottom,
                )
            }),
    )
}

#[cfg(test)]
mod reverb_point_tests {
    use super::*;

    fn square(at: f32, half: f32) -> Vec<Vec2> {
        vec![
            Vec2::new(at - half, -half),
            Vec2::new(at + half, -half),
            Vec2::new(at + half, half),
            Vec2::new(at - half, half),
        ]
    }

    /// 0x0067DCB0: the smallest reverb-capable trigger that holds the point, else the area's own.
    #[test]
    fn a_point_takes_the_smallest_reverb_region_that_holds_it_else_the_areas() {
        let (big, small, music) = (square(0.0, 10.0), square(0.0, 2.0), square(0.0, 1.0));
        let triggers = || {
            [
                (TRIGGER_AUDIO_REVERB, big.as_slice(), "hall"),
                (TRIGGER_AUDIO_VOLUME, small.as_slice(), "closet"),
                // A music region (Type 5) has no preset to give, however small.
                (5, music.as_slice(), "music"),
            ]
        };
        assert_eq!(reverb_preset_at_point("own", triggers(), Vec2::new(0.0, 0.0)), "closet");
        assert_eq!(reverb_preset_at_point("own", triggers(), Vec2::new(5.0, 0.0)), "hall");
        assert_eq!(reverb_preset_at_point("own", triggers(), Vec2::new(50.0, 0.0)), "own");
    }

    fn rect(left: f32, bottom: f32, right: f32, top: f32) -> Vec<Vec2> {
        vec![
            Vec2::new(left, bottom),
            Vec2::new(right, bottom),
            Vec2::new(right, top),
            Vec2::new(left, top),
        ]
    }

    /// 0x0067DCB0: with no triggers at all, or none holding the point, the area's own preset (+0x424) is the answer.
    #[test]
    fn get_reverb_preset_at_point_0x0067dcb0_with_no_holding_trigger_gives_the_areas_own() {
        let none: [(i32, &[Vec2], &str); 0] = [];
        assert_eq!(reverb_preset_at_point("own", none, Vec2::new(0.0, 0.0)), "own");
        let away = square(100.0, 1.0);
        assert_eq!(
            reverb_preset_at_point(
                "own",
                [(TRIGGER_AUDIO_REVERB, away.as_slice(), "cave")],
                Vec2::new(0.0, 0.0)
            ),
            "own"
        );
    }

    /// 0x0067DCB0: only the classes answering the cast at slot +0x1D4 give a preset; a smaller trigger of any other Type
    /// holding the point is passed over, both reverb-capable Types counting.
    #[test]
    fn get_reverb_preset_at_point_0x0067dcb0_only_reverb_and_volume_triggers_count() {
        let (big, tiny) = (square(0.0, 10.0), square(0.0, 1.0));
        for other in [0, 1, 2, 5] {
            assert_eq!(
                reverb_preset_at_point(
                    "own",
                    [
                        (other, tiny.as_slice(), "other"),
                        (TRIGGER_AUDIO_REVERB, big.as_slice(), "hall")
                    ],
                    Vec2::new(0.0, 0.0),
                ),
                "hall"
            );
            assert_eq!(
                reverb_preset_at_point("own", [(other, tiny.as_slice(), "other")], Vec2::new(0.0, 0.0)),
                "own"
            );
        }
        assert_eq!(
            reverb_preset_at_point(
                "own",
                [(TRIGGER_AUDIO_VOLUME, tiny.as_slice(), "vol")],
                Vec2::new(0.0, 0.0)
            ),
            "vol"
        );
        assert_eq!(
            reverb_preset_at_point(
                "own",
                [(TRIGGER_AUDIO_REVERB, tiny.as_slice(), "rev")],
                Vec2::new(0.0, 0.0)
            ),
            "rev"
        );
    }

    /// 0x0067DCB0: a trigger counts only where its outline holds the point (slot +0x180, `ContainsPoint` 0x00799130,
    /// even-odd): a smaller L-shaped trigger whose bounding box covers the point but whose notch leaves it out is passed
    /// over for the larger one that holds it.
    #[test]
    fn get_reverb_preset_at_point_0x0067dcb0_a_trigger_must_hold_the_point_not_just_its_box() {
        let ell = vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(4.0, 0.0),
            Vec2::new(4.0, 1.0),
            Vec2::new(1.0, 1.0),
            Vec2::new(1.0, 4.0),
            Vec2::new(0.0, 4.0),
        ];
        let hall = square(0.0, 20.0);
        let triggers = || {
            [
                (TRIGGER_AUDIO_REVERB, ell.as_slice(), "ell"),
                (TRIGGER_AUDIO_REVERB, hall.as_slice(), "hall"),
            ]
        };
        assert_eq!(reverb_preset_at_point("own", triggers(), Vec2::new(3.0, 3.0)), "hall");
        assert_eq!(reverb_preset_at_point("own", triggers(), Vec2::new(0.5, 3.0)), "ell");
    }

    /// 0x0067DCB0: the size compared is the x-y bounding rectangle's area (maxX-minX)*(maxY-minY), `GetBoundingBox`
    /// 0x00799010, not either side alone: a long thin trigger (20 x 1 = 20) beats a square one (5 x 5 = 25) though it
    /// is the longer, wherever they lie off the origin.
    #[test]
    fn get_reverb_preset_at_point_0x0067dcb0_the_smallest_bounding_area_wins() {
        let (thin, sq) = (rect(10.0, 30.0, 30.0, 31.0), rect(18.0, 28.0, 23.0, 33.0));
        let point = Vec2::new(20.0, 30.5);
        assert_eq!(
            reverb_preset_at_point(
                "own",
                [
                    (TRIGGER_AUDIO_REVERB, sq.as_slice(), "square"),
                    (TRIGGER_AUDIO_VOLUME, thin.as_slice(), "thin")
                ],
                point,
            ),
            "thin"
        );
        assert_eq!(
            reverb_preset_at_point(
                "own",
                [
                    (TRIGGER_AUDIO_VOLUME, thin.as_slice(), "thin"),
                    (TRIGGER_AUDIO_REVERB, sq.as_slice(), "square")
                ],
                point,
            ),
            "thin"
        );
    }

    /// 0x0067DCB0: a candidate replaces the choice only when strictly smaller (TEST AH,0x41 at 0x0067DDD4): of equal
    /// areas the first in the area's order wins.
    #[test]
    fn get_reverb_preset_at_point_0x0067dcb0_the_first_of_equal_areas_wins() {
        let (a, b) = (rect(0.0, 0.0, 4.0, 2.0), rect(1.0, -1.0, 3.0, 3.0));
        let point = Vec2::new(2.0, 1.0);
        assert_eq!(
            reverb_preset_at_point(
                "own",
                [
                    (TRIGGER_AUDIO_REVERB, a.as_slice(), "first"),
                    (TRIGGER_AUDIO_VOLUME, b.as_slice(), "second")
                ],
                point,
            ),
            "first"
        );
        assert_eq!(
            reverb_preset_at_point(
                "own",
                [
                    (TRIGGER_AUDIO_VOLUME, b.as_slice(), "second"),
                    (TRIGGER_AUDIO_REVERB, a.as_slice(), "first")
                ],
                point,
            ),
            "second"
        );
    }

    /// 0x0067DCB0: the smallest-so-far starts at 9,999,999 (0x00B0DACC): a holding trigger of that area or more never
    /// replaces the area's own preset; just under it does.
    #[test]
    fn get_reverb_preset_at_point_0x0067dcb0_an_area_of_9999999_or_more_never_wins() {
        let point = Vec2::new(1.0, 0.5);
        let at = rect(0.0, 0.0, 9_999_999.0, 1.0);
        assert_eq!(
            reverb_preset_at_point("own", [(TRIGGER_AUDIO_REVERB, at.as_slice(), "vast")], point),
            "own"
        );
        let over = rect(0.0, 0.0, 4000.0, 4000.0);
        assert_eq!(
            reverb_preset_at_point("own", [(TRIGGER_AUDIO_REVERB, over.as_slice(), "vast")], point),
            "own"
        );
        let under = rect(0.0, 0.0, 9_999_998.0, 1.0);
        assert_eq!(
            reverb_preset_at_point("own", [(TRIGGER_AUDIO_REVERB, under.as_slice(), "big")], point),
            "big"
        );
    }
}

// --- The music-volume trigger (CCTriggerAudioMusicVolume, Type 5) ----------------------------------------------------

/// A music state to set after a delay: the two arguments of `SoundManager::SetMusicIntensity` (0x005B6E80), which
/// [`set_music_intensity`] stores.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MusicStateOrder {
    pub state: i32,
    pub delay_s: f32,
}

/// `SoundManager::SetMusicIntensity` (0x005B6E80): the order handed to the manager's music controller (+0x120), whose
/// `MusicController::SetIntensity` (0x005B6CD0) is two stores and a return: the delay at +0x88 (0x005B6CD6) and the state at +0x8C (0x005B6CE0). The order so
/// replaces the one before it, delay and state both, with a theme or without one; the theme (the controller's +0x58)
/// is tested by the controller's update (`MusicController::Update` 0x005BB630, at 0x005BB65E), which counts the delay
/// down and sets the state.
///
/// Left: the manager without a controller (0x005B6E88) stores nothing, and no trigger reaches it, the controller being
/// made by `SoundManager::Initialize` (stored at 0x005BD789) before any area's triggers exist. The byte handed back is
/// 0 on both paths (0x005B6CD4, 0x005B6EA4) and neither caller reads it (0x007993B4, 0x00799AC4), so nothing is
/// returned.
pub fn set_music_intensity(pending: &mut Option<MusicStateOrder>, order: MusicStateOrder) {
    *pending = Some(order);
}

/// The music-volume trigger (0x510 to 0x520): its states, its delays in seconds and the byte that the controlled
/// creature is inside.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MusicVolumeTrigger {
    pub enter_state: i32,
    pub exit_state: i32,
    pub enter_delay_s: f32,
    pub exit_delay_s: f32,
    /// +0x520.
    pub inside: bool,
}

impl MusicVolumeTrigger {
    /// A trigger as its `.are` gives it (`CCTriggerAudioMusicVolume::ReadFields` 0x00799AD0): the delays are milliseconds
    /// there and seconds once loaded, the integer times the double 0.001 ([`SECONDS_PER_MS`](crate::ai::ai_slice::SECONDS_PER_MS),
    /// 0x00AE7118) rounded to a float (`FILD`, `FMUL double`, `FSTP float` at 0x00799B29 and 0x00799B56).
    pub fn from_file(enter_state: i32, exit_state: i32, enter_delay_ms: i32, exit_delay_ms: i32) -> Self {
        let seconds = |ms: i32| (f64::from(ms) * crate::ai::ai_slice::SECONDS_PER_MS) as f32;
        Self {
            enter_state,
            exit_state,
            enter_delay_s: seconds(enter_delay_ms),
            exit_delay_s: seconds(exit_delay_ms),
            inside: false,
        }
    }

    /// The enter slot (+0x1E4, 0x00799380): for the controlled creature only, the enter state after its delay, and the
    /// inside byte set.
    pub fn enter(&mut self, controlled: bool) -> Option<MusicStateOrder> {
        if !controlled {
            return None;
        }
        self.inside = true;
        Some(MusicStateOrder {
            state: self.enter_state,
            delay_s: self.enter_delay_s,
        })
    }

    /// The leave slot (+0x1E8, 0x00799A80): for the controlled creature only, and not while the game is loading (the
    /// exit state is then lost and the inside byte stays set), the exit state after its delay and the byte cleared.
    pub fn leave(&mut self, controlled: bool, mode: GameMode) -> Option<MusicStateOrder> {
        if !controlled || mode == GameMode::Loading {
            return None;
        }
        self.inside = false;
        Some(MusicStateOrder {
            state: self.exit_state,
            delay_s: self.exit_delay_s,
        })
    }

    /// `SetMusicVolumeStateByTag` on one trigger (0x00799350 under 0x0067C380): the new state becomes the enter state,
    /// and with the creature inside, the enter slot runs at once with the new state (and the enter delay).
    pub fn set_state(&mut self, state: i32) -> Option<MusicStateOrder> {
        self.enter_state = state;
        if self.inside { self.enter(true) } else { None }
    }
}

// --- The music controller's track and theme (MusicController::PlayTrack 0x005B70C0, SetTrack 0x005BFDF0, SetTheme
// 0x005BB510) -----------------------------------------------------------------------------------------------------------

/// What `MusicController::PlayTrack` (0x005B70C0) does with a track asked for by name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayTrack {
    /// There is no theme (+0x58 null, 0x005B70C8): nothing is stored or played.
    Refused,
    /// A delay of 0 or less (0x005B70D9): `SetTrack` at once.
    Now,
    /// A delay above 0: the name, the delay and the hand-back byte are stored (+0x5C, +0x7C, +0x78) for the controller's update.
    After,
}

pub fn play_track(theme: bool, delay: f32) -> PlayTrack {
    if !theme {
        PlayTrack::Refused
    } else if delay <= 0.0 {
        PlayTrack::Now
    } else {
        PlayTrack::After
    }
}

/// The guard of `SetTrack` (0x005BFDF0): nothing is asked for yet (+0xD8 empty), the track playing is the one named (+0xA0,
/// compared as written) and its state is 8, playing (+0x128).
pub fn set_track_is_repeat(asked_for: bool, current: Option<&str>, playing: bool, name: &str) -> bool {
    !asked_for && current == Some(name) && playing
}

/// `SetTrack` clears the hand-back flag (+0x15C) when it is forced or the track is `death` (0x005BFE3F).
pub fn set_track_clears_hand_back(force: bool, name: &str) -> bool {
    force || name == "death"
}

/// What `MusicController::SetTheme` (0x005BB510) does with a theme's name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SetTheme {
    /// The name is empty (+0x14 is 0, 0x005BB552): `StopTheme(0)` (0x005BB60D) and false. Nothing kept changes: not the
    /// name (+0x1C), not the mode the track was last applied for (+0x54).
    Stop,
    /// The name is the one kept (+0x1C, `std::operator==` 0x004C0DE0 at 0x005BB5A5: as written, the slashes and the case
    /// too): nothing, and true.
    Same,
    /// The theme's content refuses the name (`CMusicThemeContent_FMOD::SetTheme` 0x005C0E20: no `/` in it once each `\`
    /// is one, 0x005C0F0A): the name kept stays, and the mode's track is applied again (+0x54 = -1, 0x005BB5EE).
    Refused,
    /// The content takes it: the name is kept (+0x1C, 0x005BB5D2) and the mode's track is applied again (+0x54 = -1).
    /// The project is what stands before the first `/` (0x005C0F2E) and the group what follows it (0x005C0F5D); the
    /// content changes nothing of its own where both are those it has.
    Taken { project: String, group: String },
}

/// `MusicController::SetTheme` (0x005BB510) on the name kept (+0x1C; none before the first theme, when the wrapper at
/// +0x58 is made and the compare skipped, 0x005BB560) and the name asked for.
///
/// The guard's two bytes are `MusicController::Initialize`'s (0x005B6CB0): +0x90 is set by it, and it runs as the
/// controller is made (0x005BD78F), so no caller meets it clear. +0x91 is the client option at +0x3D0 (0x004042EF), which
/// refuses every theme; no option here is known to be it, so it is not a parameter.
///
/// The volume laid again on a theme taken (`SetVolume` 0x005B7130 with +0x80, 0x005BB5C9) is the mixer's, which keeps
/// the music's gain itself. `oneShot` (+0x92, with the theme to come back to at +0x38) is false at every call (0x005BB9C8,
/// 0x005BBA5D, 0x005BBB00's, 0x0064CC88, 0x0067C1F8), so `Update`'s return to the kept theme (0x005BB9B3) never runs and
/// neither is kept here.
pub fn set_theme(kept: Option<&str>, name: &str) -> SetTheme {
    if name.is_empty() {
        return SetTheme::Stop;
    }
    if kept == Some(name) {
        return SetTheme::Same;
    }
    match name.replace('\\', "/").split_once('/') {
        None => SetTheme::Refused,
        Some((project, group)) => SetTheme::Taken {
            project: project.to_owned(),
            group: group.to_owned(),
        },
    }
}

#[cfg(test)]
mod music_tests {
    use super::*;

    // MusicController::PlayTrack 0x005B70C8 → 0x005B7109: with no theme a track is refused, whatever its delay.
    #[test]
    fn without_a_theme_a_track_is_refused_whatever_its_delay() {
        for delay in [-1.0, 0.0, 0.5, 5.0, f32::NAN] {
            assert_eq!(play_track(false, delay), PlayTrack::Refused);
        }
    }

    // MusicController::PlayTrack 0x005B70D9 falls through to SetTrack (0x005B70E3): a delay of 0 or less plays at once.
    #[test]
    fn a_track_with_no_delay_plays_at_once() {
        assert_eq!(play_track(true, 0.0), PlayTrack::Now);
        assert_eq!(play_track(true, -0.0), PlayTrack::Now);
        assert_eq!(play_track(true, -1.0), PlayTrack::Now);
    }

    // MusicController::PlayTrack 0x005B70D9 → 0x005B70EE: a delay above 0, however small, is stored for later.
    #[test]
    fn a_track_with_a_delay_waits_for_it() {
        assert_eq!(play_track(true, f32::MIN_POSITIVE), PlayTrack::After);
        assert_eq!(play_track(true, 0.5), PlayTrack::After);
        assert_eq!(play_track(true, 5.0), PlayTrack::After);
    }

    // MusicController::PlayTrack 0x005B70D1..0x005B70D9: FCOMP of 0 with a NaN is unordered, C0 set, so it is stored.
    #[test]
    fn a_track_with_a_nan_delay_is_stored_not_played() {
        assert_eq!(play_track(true, f32::NAN), PlayTrack::After);
    }

    // SetTrack 0x005BFDF0: 0x005BFE0D nothing asked for (the pending name is empty), 0x005BFE1D the same track (compared as
    // written), 0x005BFE26 state 8: it returns only with all three.
    #[test]
    fn a_repeat_of_the_playing_track_is_ignored_only_with_nothing_else_asked_for() {
        assert!(set_track_is_repeat(false, Some("main"), true, "main"));
        // Another track is asked for: the repeat replaces it.
        assert!(!set_track_is_repeat(true, Some("main"), true, "main"));
        // The state is not 8.
        assert!(!set_track_is_repeat(false, Some("main"), false, "main"));
        // A different track, none playing, a name differing in case.
        assert!(!set_track_is_repeat(false, Some("main"), true, "combat"));
        assert!(!set_track_is_repeat(false, None, true, "main"));
        assert!(!set_track_is_repeat(false, Some("main"), true, "Main"));
    }

    // SetTrack 0x005BFE2D and 0x005BFE3D then 0x005BFE3F: the hand-back flag is cleared when forced or for `death`.
    #[test]
    fn the_hand_back_flag_is_cleared_by_force_and_by_death() {
        assert!(set_track_clears_hand_back(true, "main"));
        assert!(set_track_clears_hand_back(false, "death"));
        assert!(!set_track_clears_hand_back(false, "main"));
        assert!(!set_track_clears_hand_back(false, "Death"));
    }

    fn taken(project: &str, group: &str) -> SetTheme {
        SetTheme::Taken {
            project: project.to_owned(),
            group: group.to_owned(),
        }
    }

    // MusicController::SetTheme 0x005BB552: a name of no length goes to StopTheme(0) at 0x005BB60D, whatever is kept,
    // before the compare with the kept name.
    #[test]
    fn an_empty_theme_name_is_the_stop() {
        assert_eq!(set_theme(None, ""), SetTheme::Stop);
        assert_eq!(set_theme(Some("music/town"), ""), SetTheme::Stop);
        assert_eq!(set_theme(Some(""), ""), SetTheme::Stop);
    }

    // 0x005BB5A5: the name equal to the one kept (+0x1C) jumps to the end at 0x005BB5AC, the content never asked.
    #[test]
    fn the_theme_name_kept_asked_again_changes_nothing() {
        assert_eq!(set_theme(Some("music/town"), "music/town"), SetTheme::Same);
        assert_eq!(set_theme(Some("music\\town"), "music\\town"), SetTheme::Same);
        // The compare comes before the content's refusal: a kept name with no slash is still the same.
        assert_eq!(set_theme(Some("town"), "town"), SetTheme::Same);
    }

    // 0x005BB5A5 is std::operator== on the names as written: another slash or another case is another name, which goes
    // on to the content (0x005BB5B4).
    #[test]
    fn a_theme_name_of_another_slash_or_case_is_not_the_one_kept() {
        assert_eq!(set_theme(Some("music\\town"), "music/town"), taken("music", "town"));
        assert_eq!(set_theme(Some("music/town"), "music\\town"), taken("music", "town"));
        assert_eq!(set_theme(Some("music/town"), "Music/Town"), taken("Music", "Town"));
    }

    // CMusicThemeContent_FMOD::SetTheme 0x005C0F0A: no '/' in the name, each '\' read as one, and the content returns
    // false (0x005C0F1D); the controller then skips the kept name's write (JZ at 0x005BB5BB).
    #[test]
    fn a_theme_name_with_no_slash_is_refused() {
        assert_eq!(set_theme(None, "town"), SetTheme::Refused);
        assert_eq!(set_theme(Some("music/town"), "town"), SetTheme::Refused);
        assert_eq!(set_theme(Some("music/town"), "music town"), SetTheme::Refused);
    }

    // 0x005C0F2E and 0x005C0F5D: the project is what stands before the first '/', the group all that follows it, each
    // '\' a '/' first (ReplaceAll at 0x005C0E9C).
    #[test]
    fn a_theme_taken_is_split_at_its_first_slash_into_project_and_group() {
        assert_eq!(set_theme(Some("music/town"), "music/camp"), taken("music", "camp"));
        assert_eq!(set_theme(Some("music/town"), "music\\camp"), taken("music", "camp"));
        assert_eq!(set_theme(None, "a\\b/c\\d"), taken("a", "b/c/d"));
        // The find's result 0 is not below 0 (JGE at 0x005C0F0A): an empty project is taken.
        assert_eq!(set_theme(None, "/camp"), taken("", "camp"));
        assert_eq!(set_theme(None, "music/"), taken("music", ""));
    }

    // 0x005BB560: with no wrapper yet the compare is skipped, so the first name asked for is never "the same".
    #[test]
    fn the_first_theme_asked_for_goes_to_the_content() {
        assert_eq!(set_theme(None, "music/town"), taken("music", "town"));
        assert_eq!(set_theme(None, "town"), SetTheme::Refused);
    }

    // The stop's path (0x005BB60B) and the refusal's (JZ at 0x005BB5BB) never write +0x1C: the caller's kept name is as
    // it was, so the same theme asked for after either is still the one kept (0x005BB5A5).
    #[test]
    fn the_theme_kept_stands_through_a_stop_and_a_refusal() {
        let kept = Some("music/town");
        assert_eq!(set_theme(kept, ""), SetTheme::Stop);
        assert_eq!(set_theme(kept, "music/town"), SetTheme::Same);
        assert_eq!(set_theme(kept, "camp"), SetTheme::Refused);
        assert_eq!(set_theme(kept, "music/town"), SetTheme::Same);
    }
}

// --- The listener's reverb (CCTriggerAudioReverb, Type 3, and the sounds region, Type 4) -----------------------------

/// The seconds a trigger's change of preset cross-fades (the fade `time` of -1 becomes 0.33, 0x00AFF1C8).
pub const REVERB_BLEND_S: f32 = 0.33;

/// A preset to give the renderer's first reverb group, and the `time` argument (`< 0` takes [`REVERB_BLEND_S`]).
#[derive(Clone, Debug, PartialEq)]
pub struct ReverbOrder {
    pub preset: String,
    pub time: f32,
}

/// The area's list of reverb regions the listener stands in (area +0x12C, a `std::list<int>`, appended in the order
/// entered): the most recently entered one still occupied wins, and `Priority` is never read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListenerReverb {
    stack: Vec<u32>,
}

impl ListenerReverb {
    /// The regions stood in, oldest first.
    pub fn regions(&self) -> &[u32] {
        &self.stack
    }

    /// The enter slot (+0x1E4, 0x0079B3D0): for the controlled creature, the region's preset is set (cross-fading) and
    /// the region's id appended.
    pub fn enter(&mut self, region: u32, preset: &str, controlled: bool) -> Option<ReverbOrder> {
        if !controlled {
            return None;
        }
        self.stack.push(region);
        Some(ReverbOrder {
            preset: preset.to_owned(),
            time: -1.0,
        })
    }

    /// The leave slot (+0x1E8, 0x0079AB70): for the controlled creature, every node of the region's id is removed;
    /// then the last one left gives its preset (`preset_of`), else the area's own (`area_preset`; `None` for a trigger
    /// with no area gives the empty name). All cross-fade.
    pub fn leave(
        &mut self,
        region: u32,
        controlled: bool,
        preset_of: impl Fn(u32) -> Option<String>,
        area_preset: Option<&str>,
    ) -> Option<ReverbOrder> {
        if !controlled {
            return None;
        }
        self.stack.retain(|&r| r != region);
        let preset = match self.stack.last() {
            Some(&last) => preset_of(last)?,
            None => area_preset.unwrap_or("").to_owned(),
        };
        Some(ReverbOrder { preset, time: -1.0 })
    }

    /// `~CCTriggerAudioReverb` (0x0079AF50): the id leaves the list and no preset is set, so a listener in a destroyed
    /// region keeps its reverb until the next enter or leave.
    pub fn destroy_reverb_region(&mut self, region: u32) {
        self.stack.retain(|&r| r != region);
    }
}

// --- The renderer's reverb groups (CContentRenderer_FMOD) ------------------------------------------------------------

/// The groups the renderer makes (`Init` 0x005C54B0): `0_master`, `1_masterDSP`, `0_slaveDSP`, `1_slaveDSP`. Group 0
/// is FMOD's master channel group and never a reverb; groups 1 to 3 drive FMOD reverb instances 0 to 2.
pub const REVERB_GROUPS: usize = 4;

/// How a group's preset reaches FMOD.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReverbApply {
    /// Sent at once (the fade gate was 0): start, target and current all take the preset (0x005C2729), and the fade
    /// that still runs blends the preset with itself.
    Now,
    /// Faded to over [`REVERB_BLEND_S`] by [`ReverbGroups::update_fade`], from the properties the group had
    /// (0x005C275C).
    Fade,
}

/// A group's sets so far (`ReverbChannelGroup_SetPreset` 0x005C23E0): how many, and how the last one applied. Every
/// set takes a new target and restarts the fade, even of the name the group already holds (nothing compares the names).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReverbSet {
    pub count: u32,
    pub apply: Option<ReverbApply>,
}

/// The three presets the renderer holds (names at +0x48), the names of the groups, and each group's fade.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReverbGroups {
    names: [String; REVERB_GROUPS],
    configured: [String; 3],
    /// Each group's +0x198: 1 as a fade starts, 0 when none runs.
    remaining: [f32; REVERB_GROUPS],
    /// Each group's sets, for the host that keeps the properties.
    sets: [ReverbSet; REVERB_GROUPS],
}

impl ReverbGroups {
    /// The preset a group holds.
    pub fn name(&self, group: usize) -> &str {
        self.names.get(group).map_or("", String::as_str)
    }

    /// The group's sets so far: the host takes a new target whenever it changes.
    pub fn last_set(&self, group: usize) -> ReverbSet {
        self.sets.get(group).copied().unwrap_or_default()
    }

    /// How far the group's fade has come, 1 less its +0x198 (0 just set, 1 done), while one runs; `None` when none
    /// does, the group then holding its target (`ReverbChannelGroup_UpdateFade` copies it at the fade's end,
    /// 0x005C0CE7).
    pub fn fade_progress(&self, group: usize) -> Option<f64> {
        let remaining = *self.remaining.get(group)?;
        (remaining > 0.0).then_some(1.0 - f64::from(remaining))
    }

    /// `FindReverbChannelGroupIndex` (0x005C18C0): the first group whose name equals `name` exactly, from group 0.
    pub fn find_reverb_channel_group_index(&self, name: &str) -> Option<usize> {
        self.names.iter().position(|n| n == name)
    }

    /// `SetReverbChannelGroupPreset` (0x005C30A0) over `ReverbChannelGroup_SetPreset` (0x005C23E0): a group 1 to 3
    /// takes the name; a `time` not at least 0 (below 0, or NaN: the FCOM at 0x005C30F5) becomes [`REVERB_BLEND_S`]; the
    /// gate is that time, and 0 sends the preset at once while any other fades to it from the properties the group has.
    /// Either way the group's fade starts (1.0 remaining, stored at 0x005C26FA before the gate is tested and cleared by
    /// neither branch), and it always runs [`REVERB_BLEND_S`]: the gate only chooses between the two. Group 0 and groups
    /// beyond are refused (0x005C30C2, 0x005C30C6). The host resolves the name to FMOD's properties (`force_generic` its
    /// own, else the event system's preset, else "off") and keeps the start and target, taking a new target at each set
    /// ([`Self::last_set`]).
    ///
    /// Left out: the null vector, null group and checked-index guards (0x005C30A6, 0x005C30E1, 0x005C30DA), the groups
    /// here being fixed arrays; the unused third argument and the 0.0 handed on (0x005C310D), read by neither function;
    /// the callee's no-event-system return (0x005C2437) and FMOD's result as the bool (0x005C2751), Paragon having no
    /// FMOD to be missing or to fail; and the callee's instance test (0x005C26EA), true of groups 1 to 3.
    pub fn set_reverb_channel_group_preset(&mut self, group: usize, name: &str, time: f32) -> Option<ReverbApply> {
        if group == 0 || group >= REVERB_GROUPS {
            return None;
        }
        let gate = if time >= 0.0 { time } else { REVERB_BLEND_S };
        self.names[group] = name.to_owned();
        self.remaining[group] = 1.0;
        let apply = if gate == 0.0 {
            ReverbApply::Now
        } else {
            ReverbApply::Fade
        };
        let set = &mut self.sets[group];
        set.count = set.count.wrapping_add(1);
        set.apply = Some(apply);
        Some(apply)
    }

    /// `SetReverbPresets` (0x005C37F0): the three configured names (+0x48, 0x1C apart up to 0x54), each set on its group,
    /// 1 to 3, at once. The list is of any length: a name past its end is empty (the wstring built at 0x005C3834 and
    /// assigned only below the size, 0x005C384A), and names beyond the third are ignored.
    pub fn set_reverb_presets(&mut self, names: &[String]) {
        for (i, configured) in self.configured.iter_mut().enumerate() {
            *configured = names.get(i).cloned().unwrap_or_default();
        }
        for i in 0..self.configured.len() {
            let name = self.configured[i].clone();
            self.set_reverb_channel_group_preset(i + 1, &name, 0.0);
        }
    }

    /// `CContentRenderer_FMOD::SetReverb` (0x005C35F0), the listener's preset: group 1 takes `name` (`time` as given).
    /// If group 2 or 3 held `name`, that group takes group 1's old name instead, with a fade whatever the caller
    /// passed (-1), when the old name is one of the configured three; otherwise (the old name is not configured) groups 2
    /// and 3 take the configured names other than `name`, in order, with the caller's `time`. If no other group held
    /// `name`, nothing more. Returns whether group 1 was set.
    pub fn set_reverb(&mut self, name: &str, time: f32) -> bool {
        let old = self.names[1].clone();
        if self.set_reverb_channel_group_preset(1, name, time).is_none() {
            return false;
        }
        let Some(k) = (2..REVERB_GROUPS).find(|&g| self.names[g] == name) else {
            return true;
        };
        if self.configured.contains(&old) {
            self.set_reverb_channel_group_preset(k, &old, -1.0);
        } else {
            let mut next = 2;
            for c in self.configured.clone() {
                if c != name {
                    self.set_reverb_channel_group_preset(next, &c, time);
                    next += 1;
                    if next > 3 {
                        break;
                    }
                }
            }
        }
        true
    }

    /// `ReverbChannelGroup_UpdateFade` (0x005C09A0) for every group, each frame. Only a group whose +0x198 is above 0
    /// runs (0x005C09B0). It loses `dt / 0.33` (the group's +0x19C), worked at the x87's double precision and rounded
    /// to a float once as it is stored (0x005C09DD). Then either it is still above 0 and the fields are blended at
    /// `1 - remaining` (0x005C0A10), or the fade is over: +0x198 becomes 0 and the group takes its target whole
    /// (0x005C0CE7). Either way the group goes to FMOD this frame (0x005C0D42). Returns those groups and how far each
    /// has come: 0 at the start, 1 when done. The progress stays unrounded, as on the x87 stack the blends read it
    /// from; see [`blend`].
    pub fn update_fade(&mut self, dt: f32) -> Vec<(usize, f64)> {
        let mut sent = Vec::new();
        for g in 1..REVERB_GROUPS {
            if self.remaining[g] <= 0.0 {
                continue;
            }
            let remaining = (f64::from(self.remaining[g]) - f64::from(dt) / f64::from(REVERB_BLEND_S)) as f32;
            self.remaining[g] = if remaining <= 0.0 { 0.0 } else { remaining };
            sent.push((g, 1.0 - f64::from(self.remaining[g])));
        }
        sent
    }
}

/// One numeric field of a preset mid-fade (`ReverbChannelGroup_BlendFloat` 0x005BFC40): `start + (target - start) *
/// progress`, worked on the x87 stack at double precision and rounded to a float once as it is stored (0x005BFC60).
/// The progress is `1 - remaining`, computed on the stack and never rounded to a float (0x005BFC4C).
/// The integer fields are [`blend_int`] (`BlendInt` 0x005BFC00).
pub fn blend(start: f32, target: f32, progress: f64) -> f32 {
    let start = f64::from(start);
    (start + (f64::from(target) - start) * progress) as f32
}

/// `ReverbChannelGroup_BlendInt` (0x005BFC00): `start + (target - start) * progress`, truncated toward zero (`_ftol2_sse`
/// 0x008E34F0). Only `start` is rounded to a float first (0x005BFC04); `target` is loaded as it is (0x005BFC12), the sum
/// is worked at the x87's double precision and rounded to a float once (0x005BFC24) before it is truncated. The
/// progress is `1 - remaining` as it stands on the stack (0x005BFC10).
pub fn blend_int(start: i32, target: i32, progress: f64) -> i32 {
    let start = f64::from(start as f32);
    let blended = (start + (f64::from(target) - start) * progress) as f32;
    blended as i32
}

/// Which reverb an event sends to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReverbSend {
    /// A path with `audio_cat`: the event's authored sends are kept.
    Authored,
    /// Muted on every instance (a `gui`, `music` or `master` group's event, +0xCC).
    Dry,
    /// Wet into exactly this FMOD reverb instance (0 to 2).
    Instance(u8),
}

/// The dry flag (+0xCC) [`reverb_send`] takes: set when the event's parent group is named `gui`, `music` or `master` (`Play`,
/// compared as whole strings), and for a voice of the music (whose events are made with their reverb wet at -60 dB, DAOLib
/// dev/AUDIO.md, "Music": the same silence).
pub fn reverb_dry(path: &str, music: bool) -> bool {
    let parent = path.rsplit('/').nth(1).unwrap_or("");
    music || matches!(parent, "gui" | "music" | "master")
}

/// `ApplyReverbInstance` (0x005C1B40) and `SetEventReverbInstance` (0x005BE6A0). The instance is the index of the group
/// holding the event's own preset (+0x70) when it has one and a group holds it, else group 1, less one; a result outside
/// 0 to 3, or `dry`, leaves the event muted on all of them.
pub fn reverb_send(path: &str, event_preset: &str, dry: bool, groups: &ReverbGroups) -> ReverbSend {
    if path.contains("audio_cat") {
        return ReverbSend::Authored;
    }
    if dry {
        return ReverbSend::Dry;
    }
    let group = if event_preset.is_empty() {
        Some(1)
    } else {
        groups.find_reverb_channel_group_index(event_preset).or(Some(1))
    };
    match group {
        Some(g) if (1..=3).contains(&g) => ReverbSend::Instance((g - 1) as u8),
        _ => ReverbSend::Dry,
    }
}

// --- Playback limits (SoundManager::UpdatePlaybackLimits 0x005BBFF0, SoundEventInstance::LessByDistance 0x005B6180) ---

/// The fade-out the engine gives an event under the max-playbacks fix when it is 3-D and not head-relative and its own
/// is shorter (the literal at `Resolve` 0x005BA530, "fade out for max playback hack"): ms.
pub const LIMITED_MIN_FADE_OUT_MS: i32 = 100;

/// `Resolve` 0x005BA530, after the event is registered for limits: the fade-out its event gets. Only a 3-D event that
/// is not head-relative, with a fade-out under [`LIMITED_MIN_FADE_OUT_MS`], is raised (then `SetEventProperties`).
pub fn limited_fade_out_ms(is_3d: bool, head_relative: bool, fade_out_ms: i32) -> i32 {
    if is_3d && !head_relative && fade_out_ms < LIMITED_MIN_FADE_OUT_MS {
        LIMITED_MIN_FADE_OUT_MS
    } else {
        fade_out_ms
    }
}

/// One instance of an event that is registered for limits (`Resolve` registers an instance, by its event's name, only
/// when the event's user property `UseMaxPlaybacksFix` is 1, instance +0xBF).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LimitedVoice {
    /// Where it is (`GetPosition` 0x005B67A0, the content's 3-D position; the origin without content).
    pub at: Vec3,
    /// The event's maximum distance (instance +0x10).
    pub max_distance: f32,
    /// The event's maximum playbacks (instance +0x14); read from the last instance of the group that has one above 0.
    pub max_playbacks: i32,
    /// `IsPlaying` (0x005B6560).
    pub playing: bool,
    /// `IsValid` (0x005B6580): it has an event to stop.
    pub valid: bool,
    /// Instance +0xC0: stopped on purpose (`Stop` sets it, `Start` clears it), so the limits leave it alone.
    pub stopped: bool,
}

/// What `UpdatePlaybackLimits` does to the instance at `index` of the group it was given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LimitOrder {
    /// `SoundEventInstance::Stop(false)`, then the instance's +0xC0 is cleared again so a later pass may restart it.
    Stop(usize),
    /// `SoundEventInstance::Start(0, false)`.
    Start(usize),
}

/// A farther instance than the nth one's is stopped only by more than this (metres; 0x00AE7104).
const LIMIT_STOP_MARGIN: f32 = 0.5;
/// An instance within its maximum distance times this, plus [`LIMIT_START_SLACK`], is started (0x00AFEDB0, 0x00AE7108).
const LIMIT_START_SCALE: f64 = 1.1;
const LIMIT_START_SLACK: f64 = 2.0;

/// The per-event maximum playbacks, by distance (`UpdatePlaybackLimits`, once per event name's group each frame): each
/// instance's distance to the listener is taken, the group is ordered nearest first (`LessByDistance`: `a` before `b`
/// only when `a`'s distance is less), and the nearest `max_playbacks` stay. Walking from the farthest, an instance
/// past the limit that is not stopped on purpose, is valid and is more than 0.5 m beyond the nth one's distance is
/// stopped; one within the limit that is not playing, not stopped on purpose, and nearer than 1.1 times its maximum
/// distance plus 2 m is started (a playing one within the limit is left, but for a negative distance, which the
/// square root never gives). With no maximum playbacks above 0 in the group the limit is 0: every instance is past it
/// and the threshold distance 0.
///
/// `group` is the engine's vector of the event's instances, and is left sorted nearest first, as the exe sorts its
/// vector in place (so the next pass starts from this order); the orders are for indices of the sorted group. The sort
/// is the exe's own `std::sort` (`std::_Sort` 0x007C51D0, [`crate::msvc_sort`]), so which of two instances at exactly
/// the same distance is nearer is the exe's: the group's order up to 32 instances, the introsort's beyond. The distance
/// (instance +0xC4) is the square root of the squared offsets summed at the x87's double precision (0x005BC0E3..0x005BC0FD)
/// and stored as a float (0x005BC0FF) before `_CIsqrt`.
pub fn update_playback_limits(group: &mut [LimitedVoice], listener: Vec3) -> Vec<LimitOrder> {
    let mut limit = 0;
    let mut by_distance: Vec<(f32, LimitedVoice)> = Vec::with_capacity(group.len());
    for v in group.iter() {
        let [dx, dy, dz] = (v.at - listener).to_array().map(f64::from);
        let squared = (dx * dx + dy * dy + dz * dz) as f32;
        by_distance.push((squared.sqrt(), *v));
        if v.max_playbacks > 0 {
            limit = v.max_playbacks;
        }
    }
    crate::msvc_sort::sort(&mut by_distance, |a, b| a.0 < b.0);
    for (slot, &(_, v)) in group.iter_mut().zip(&by_distance) {
        *slot = v;
    }
    let nth = if limit > 0 && (limit as usize) <= by_distance.len() {
        by_distance[limit as usize - 1].0
    } else {
        0.0
    };
    let mut orders = Vec::new();
    for (i, &(distance, v)) in by_distance.iter().enumerate().rev() {
        if i as i64 >= i64::from(limit) {
            if !v.stopped && distance - nth > LIMIT_STOP_MARGIN && v.valid {
                orders.push(LimitOrder::Stop(i));
            }
        } else if !v.playing
            && !v.stopped
            && f64::from(distance) < f64::from(v.max_distance) * LIMIT_START_SCALE + LIMIT_START_SLACK
        {
            orders.push(LimitOrder::Start(i));
        }
    }
    orders
}

// --- The sound manager's rules over its event instances -----------------------------------------------------------------

/// What `SoundEventInstance::Start`'s cutscene block (0x005BAD48..0x005BADF9) does to an event as it starts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CutsceneStart {
    /// The instance's max-distance scale (+0x34) becomes this (`sound_settings` row 14 through the manager's +0x2C) and
    /// `ApplyMaxDistanceScale` (0x005B6AF0) runs; none for the three categories left out.
    pub scale: Option<f32>,
    /// The event's parameter `cutscene` (0x00AFEC68) is set to 1.0 in every case of the block (0x005BAD86 is the last test
    /// before it).
    pub cutscene_parameter: bool,
}

/// The block, for an event started with the cutscene scale asked (0x005BAD48): in the manager's modes 4 and 5 (0x005BAD56,
/// 0x005BAD5B), the category without `VO` anywhere in it (0x005BAD6F: `Find` below 0), with the scale still 1.0 (0x005BAD7E).
/// Of the categories `CRambient_ss` (0x00AFECF4), `dog_main` (0x00AFECE0) and `dog_ambient` (0x00AFECC8) none is widened
/// (0x005BAD98, 0x005BADAA, 0x005BADBC); the parameter is set for them too. `None` where the block is skipped.
pub fn cutscene_start(
    asked: bool,
    mode: GameMode,
    category: &str,
    scale_now: f32,
    conversation_scale: Option<f32>,
) -> Option<CutsceneStart> {
    if !asked || !mode.is_dialog_or_cutscene() || category.contains("VO") || scale_now != 1.0 {
        return None;
    }
    let left_out = matches!(category, "CRambient_ss" | "dog_main" | "dog_ambient");
    Some(CutsceneStart {
        scale: if left_out { None } else { conversation_scale },
        cutscene_parameter: true,
    })
}

/// The scale an instance holds once the manager's mode is neither 4 nor 5 (`SoundManager::Update` 0x005BD970): back to 1.0,
/// answered only when it changes (the scale is not 1.0 there), for `ApplyMaxDistanceScale` (0x005B6AF0) and the `cutscene`
/// parameter's reset to 0.0 to follow.
pub fn scale_after_cutscene(mode: GameMode, scale: f32) -> Option<f32> {
    (!mode.is_dialog_or_cutscene() && scale != 1.0).then_some(1.0)
}

// --- The listener -------------------------------------------------------------------------------------------------------

/// The height above the controlled creature's place the listener's blend starts from (`UpdateSoundListener`, the double at
/// 0x00B004D8 added at 0x005D66C1).
pub const LISTENER_PLAYER_HEIGHT: f32 = 1.8;

/// Where a frame puts FMOD's listener.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ListenerPlace {
    /// Left where it was (`UpdateSoundListener` in a conversation or a cutscene, 0x005D6657 and 0x005D6660, with no cut
    /// placing it).
    Keep,
    /// At this point, the game's space.
    At(Vec3),
}

/// `CClientExoApp::UpdateSoundListener` (0x005D6610), each frame, with a cut's own placing (`CutscenePlayer::Update`
/// 0x007E3D30 and `Step` 0x007DD4C0) where one plays. `camera` is the game camera's position (+0x70), `cut` the place a playing
/// cut gives: its camera actor's (`Step`'s `SetListenerPosition` at 0x007DD717), else the game camera's (`Update`'s at
/// 0x007E3DAC, taken where the cut has no camera actor, 0x007E3D8A). `blend` is the sound manager's +0x38, the share of the
/// way from the creature to the camera (`sound_settings` row 17), none where the table lacks it, which draws nothing.
/// - In a load, the start menu or no mode (9, 8, -1: 0x005D663C, 0x005D6645, 0x005D664E) the listener goes to the origin, with
///   no creature.
/// - In a conversation or a cutscene (4, 5: 0x005D6660, 0x005D6657) the frame leaves it: only a playing cut moves it.
/// - Otherwise it goes to the camera (none where there is no camera, 0x005D6693), drawn toward the controlled creature's place
///   1.8 m up (0x005D66B1..0x005D66C9) except in the fly camera (6, 0x005D6698) and the party picker (12, 0x005D66A6):
///   `SetListenerPosition` (0x005B6390) puts it at `player + (camera - player) * blend`.
pub fn update_sound_listener(
    mode: GameMode,
    camera: Option<Vec3>,
    controlled: Option<Vec3>,
    cut: Option<Vec3>,
    blend: Option<f32>,
) -> ListenerPlace {
    match mode {
        GameMode::Loading | GameMode::Pregame | GameMode::Invalid => ListenerPlace::At(Vec3::ZERO),
        GameMode::Dialog | GameMode::Cutscene => cut.map_or(ListenerPlace::Keep, ListenerPlace::At),
        _ => {
            let Some(camera) = camera else {
                return ListenerPlace::At(Vec3::ZERO);
            };
            let player = match mode {
                GameMode::FlyCam | GameMode::PartyPicker => None,
                _ => controlled.map(|Vec3 { x, y, z }| Vec3::new(x, y, z + LISTENER_PLAYER_HEIGHT)),
            };
            ListenerPlace::At(match (player, blend) {
                (Some(p), Some(b)) => p + (camera - p) * b,
                _ => camera,
            })
        }
    }
}

/// A group of FMOD channels (`FMOD::ChannelGroup`), as `GetChannelGroupPositionMs` (0x005BF2C0) walks it: each channel by
/// the position `Channel::getPosition(.., FMOD_TIMEUNIT_MS)` gave, none where `getChannel` or `getPosition` failed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChannelGroup {
    pub channels: Vec<Option<u32>>,
    pub groups: Vec<ChannelGroup>,
}

/// The playback position, in ms, of the first channel that gives one: the group's channels in order (0x005BF313), then
/// each child group depth first (0x005BF359); none for no group (0x005BF2C0).
pub fn channel_group_position_ms(group: Option<&ChannelGroup>) -> Option<u32> {
    let group = group?;
    group
        .channels
        .iter()
        .find_map(|c| *c)
        .or_else(|| group.groups.iter().find_map(|g| channel_group_position_ms(Some(g))))
}

// --- The game's own category pauses -------------------------------------------------------------------------------------

/// The categories `CClientExoApp::SetPaused` (0x005D6740) holds in the GUI mode (mode 3): the speech, so a full-screen screen
/// is quiet of it (0x005D687B, 0x005D68B1, 0x005D68E3), and gives back at every unpause (0x005D6956, 0x005D698C, 0x005D69C2).
pub const PAUSE_SPEECH_CATEGORIES: [&str; 3] = ["VOambient", "VOconversation", "VOnarration"];

/// The categories `GameModePartyPicker::Enter` (0x0076CF40) holds, and `Leave` (0x0076BEC0) gives back: the ambience under the
/// picker's stage (0x0076C0B8, 0x0076C0F0, 0x0076CFD5, 0x0076D00B).
pub const PARTY_PICKER_CATEGORIES: [&str; 2] = ["ambient", "vfxamb_combat"];

/// The category a category sits under, below `master`'s own (`audio_categories.fev`: of `master`'s 20 children three have one
/// each, nothing is deeper), by lower-case name. `EventCategoryI::setPaused` (`fmod_event.dll` 0x10008D10) pauses the category's
/// own channel group, which was added under its parent's (0x10008555), so a pause reaches the children (that FMOD Ex's
/// `ChannelGroup::setPaused` holds the groups beneath is inferred, DAOLib dev/AUDIO.md).
pub fn parent_category(category: &str) -> Option<&'static str> {
    match category.to_ascii_lowercase().as_str() {
        "vfxamb_combat" => Some("vfxambient"),
        "rat_ambient" => Some("crambient_ss"),
        "dog_ambient" => Some("dog_main"),
        _ => None,
    }
}

/// The gain a category's voices take from the ducks standing, by lower-case category name (`CContentRenderer_FMOD::SetCategory`
/// 0x005C3A80): a duck on a named category is stored on it and, the same update, on each of its direct children and no
/// deeper (the child set at +0x2C, 0x005C3BF7; [`parent_category`] has the tree), the lesser gain standing (0x005C3BB3); a duck
/// with no category name is stored on every category (the empty-name walk, 0x005C3A90, under [`ALL_CATEGORIES`]).
/// `ducks` is what [`set_category`] stored, where no named gain is above the empty name's.
pub fn duck_gain(category: &str, ducks: &std::collections::HashMap<String, f32>) -> f32 {
    let held = |name: &str| ducks.get(name).copied().unwrap_or(1.0);
    held(category)
        .min(parent_category(category).map_or(1.0, held))
        .min(held(ALL_CATEGORIES))
}

/// The name a duck gives for every category at once: the empty name `SetCategory` takes (the name's length at +0x14 zero,
/// 0x005C3A8C).
pub const ALL_CATEGORIES: &str = "";

/// `CContentRenderer_FMOD::SetCategory` (0x005C3A80), its gain (the category node's +0x20), into the frame's gains by
/// lower-case category name that [`duck_gain`] reads:
/// - a named category takes the gain only where it is below the one it holds (`TEST AH,0x5; JP` at 0x005C3BB3 keeps the
///   held one, an equal one too). Its direct children take it by the same test (0x005C3C75); here they read it through
///   their parent in [`duck_gain`], which gives the same gain as they are written at no other time;
/// - the empty name ([`ALL_CATEGORIES`]) writes every category, whatever each holds (0x005C3AF1, no compare): what the
///   named ducks before it stored is gone, and the gain stands for every category until a named duck lowers one.
///
/// A category that holds nothing here holds what the last empty-name write gave, 1 before any.
///
/// Left: the options' volume (+0x24, written with no compare to the category and its children, 0x005C3BC3 and 0x005C3C85),
/// which `ApplyVolumeOptions` (0x005BC2F0) alone passes and [`voice_category_gain`] gives; the pitch (+0x28, the largest
/// magnitude kept, 0x005C3BF0), which no duck the game plays has ([`parse_duck_order`]); and the answer, false for a
/// name the category table lacks (0x005C3B7C), which no caller reads (0x005BD571): such a name is held here and no
/// voice reads it.
pub fn set_category(ducks: &mut std::collections::HashMap<String, f32>, name: &str, gain: f32) {
    if name == ALL_CATEGORIES {
        ducks.clear();
        ducks.insert(ALL_CATEGORIES.to_owned(), gain);
        return;
    }
    let every = ducks.get(ALL_CATEGORIES).copied().unwrap_or(1.0);
    let held = ducks.entry(name.to_owned()).or_insert(every);
    if gain < *held {
        *held = gain;
    }
}

/// Whether a category is paused given the categories paused by name (lower case): by its own pause or its parent's.
pub fn category_is_paused(category: &str, paused: impl Fn(&str) -> bool) -> bool {
    let lower = category.to_ascii_lowercase();
    paused(&lower) || parent_category(&lower).is_some_and(&paused)
}

/// What `SetPaused(paused)` does to the sound manager's categories when the game's pause flag really changes (a call that
/// changes nothing returns first, 0x005D6757): pausing in the GUI mode holds the speech categories, and unpausing, in any
/// mode, lets them go (the other modes play or stop the `OnGamePause` duck, which is the ducking's). The answer is the
/// categories and the flag given to `SoundManager::SetCategoryPaused` (0x005B7540), or none.
pub fn set_paused_categories(paused: bool, mode: GameMode) -> Option<(&'static [&'static str], bool)> {
    match (paused, mode) {
        (true, GameMode::Gui) => Some((&PAUSE_SPEECH_CATEGORIES, true)),
        (true, _) => None,
        (false, _) => Some((&PAUSE_SPEECH_CATEGORIES, false)),
    }
}

/// What a switch of the game mode does to the categories: `GameModePartyPicker::Enter` holds the ambience, `Leave` lets it go.
pub fn party_picker_categories(from: GameMode, to: GameMode) -> Option<(&'static [&'static str], bool)> {
    match (from == GameMode::PartyPicker, to == GameMode::PartyPicker) {
        (false, true) => Some((&PARTY_PICKER_CATEGORIES, true)),
        (true, false) => Some((&PARTY_PICKER_CATEGORIES, false)),
        _ => None,
    }
}

// --- The creature's movement sounds (the animation-event handler 0x006B6290, SetSoundMaterials 0x006A0910) ---------------

/// A foot's steps are more than this many milliseconds apart by `GetTickCount` (the creature's animation-event handler
/// 0x006B6290, event 0xD: `last < now - 0x230` for each of the two timestamps +0x940, +0x944, set only when the sound
/// played). It is a literal of the exe: `sound_settings` rows 3 (560) and 4 (260) say the same and are never read ("NOT
/// IMPLEMENTED YET", Settings::Load 0x005B5F20 reads rows 0, 1, 9, 14, 15, 17 and 20 only).
pub const STEP_GAP_MS: u32 = 0x230;
/// The foley's (event 0x10, timestamp +0x964: `last < now - 0x104`; the slot toggle +0x968 flips with the stamp).
pub const FOLEY_GAP_MS: u32 = 0x104;

/// The handler's gate (0x006B6290): a sound is let through when its last was before `now - gap`, in `GetTickCount`'s
/// wrapping milliseconds (the unsigned compare: a clock below the gap wraps and lets it through).
pub fn gap_passed(last: u32, now: u32, gap: u32) -> bool {
    last < now.wrapping_sub(gap)
}

/// The armour material values the sound tables have rows for (AUDIO.md 8.2); the rest is Flesh (16).
pub fn clamp_armour(v: i32) -> i32 {
    if matches!(v, 10..=13 | 16..=18 | 23..=25) {
        v
    } else {
        16
    }
}

#[cfg(test)]
mod movement_sound_tests {
    use super::*;

    /// 0x006B6290: a step passes when the foot's last was before now - 560 ms (foley 260); a clock below the gap wraps and
    /// lets the first through; a step 560 ms after the last is not past it (the compare is strict).
    #[test]
    fn a_step_and_a_foley_are_gated_by_the_exes_literal_gaps() {
        assert_eq!((STEP_GAP_MS, FOLEY_GAP_MS), (560, 260));
        assert!(gap_passed(0, 100, STEP_GAP_MS));
        assert!(!gap_passed(1000, 1560, STEP_GAP_MS));
        assert!(gap_passed(1000, 1561, STEP_GAP_MS));
        assert!(!gap_passed(1000, 1260, FOLEY_GAP_MS));
        assert!(gap_passed(1000, 1261, FOLEY_GAP_MS));
    }

    #[test]
    fn an_armour_material_the_tables_have_no_row_for_is_flesh() {
        for v in [10, 13, 16, 18, 23, 25] {
            assert_eq!(clamp_armour(v), v);
        }
        for v in [0, 9, 14, 15, 19, 22, 26, 99] {
            assert_eq!(clamp_armour(v), 16);
        }
    }
}

// --- A clip's sounds (AnimBase::KeepClipEventHandle 0x00A60260, ReleaseClipAttachments 0x00A603C0) -------------------------------------------

/// A clip's name: its file's, without the extension.
pub fn clip_name(file: &str) -> std::sync::Arc<str> {
    std::sync::Arc::from(file.strip_suffix(".ani").unwrap_or(file))
}

/// `AnimBase::KeepClipEventHandle` (0x00A60260): the sound `handle` is kept under the clip `name` (the multimap at the
/// AnimBase's +0x110, inserted at the end of the name's range by 0x00A5F570), unless the name's range already holds that
/// handle (the walk from `_Lbound` to `_Ubound` comparing each entry's +0x28 with it, 0x00A60328), so the same sound is
/// kept once per clip. A sound kept under another name is kept under this one too.
///
/// The exe's handle is the event the movement slot's instance holds (`SoundEventInstance::GetEvent`, written by
/// `PlayMovementSoundInstance` 0x006AA940 where `Start` succeeded), so a slot that plays again the event it holds passes
/// the handle it passed before. The app's handle is the voice a start made, new with each start: there the compare holds
/// only for a voice handed over twice, and a slot's earlier voices stay under the name, already stopped, until the clip's release.
///
/// Not ported: the null handle's early return (0x00A6028C): `PlayAnimationEventSound` (0x006B6290) passes the handle its
/// movement slot's `PlayMovementSoundInstance` set, null where nothing started, and the app keeps only sounds that started.
/// Nor the checked iterators' `_invalid_parameter_noinfo` guards, which never fire.
pub fn keep_clip_event_handle<V: PartialEq>(
    attached: &mut Vec<(std::sync::Arc<str>, V)>,
    name: &std::sync::Arc<str>,
    handle: V,
) {
    if !attached.iter().any(|(n, v)| **n == **name && *v == handle) {
        attached.push((name.clone(), handle));
    }
}

/// The parameter a movement slot's sound is given before it starts (`PlayMovementSoundInstance` 0x006AA940: the wide string
/// at 0x00B0FC08, built at 0x006AA9FE).
pub const WALK_RUN_PARAMETER: &str = "walk/run";

/// `PlayMovementSoundInstance` (0x006AA940), the parameters of a movement slot's sound: `walk/run` at the creature's gait
/// (+0x954, `SetParameter` at 0x006AAA1B), its only one.
pub fn movement_sound_parameters(gait: f32) -> [(&'static str, f32); 1] {
    [(WALK_RUN_PARAMETER, gait)]
}

/// `PlayMovementSoundInstance` (0x006AA940), its slot, once its caller has an event path to play: the sound the slot held
/// goes into `stopped` first (`SoundEventInstance::Stop(instance, 0)` at 0x006AA9A7, before `Resolve` and `Start`), whether
/// or not the new one starts. Where `started` holds a sound (`Start` succeeded, 0x006AAA39) it is the slot's and is kept
/// under the clip `name` ([`keep_clip_event_handle`], the handle `GetEvent` 0x006AAA3F wrote), and the answer is true
/// (0x006AAA5B); else the slot is left empty, nothing is kept, and the answer is false (0x006AAA70).
pub fn play_movement_sound_slot<V: Copy + PartialEq>(
    slot: &mut Vec<V>,
    attached: &mut Vec<(std::sync::Arc<str>, V)>,
    name: &std::sync::Arc<str>,
    started: Vec<V>,
    stopped: &mut Vec<V>,
) -> bool {
    stopped.append(slot);
    if started.is_empty() {
        return false;
    }
    for &v in &started {
        keep_clip_event_handle(attached, name, v);
    }
    *slot = started;
    true
}

/// The sounds kept under `name` leave `attached`, in the order they were kept: `ReleaseClipAttachments` stops each handle of
/// the key and erases it.
pub fn release_named<V>(attached: &mut Vec<(std::sync::Arc<str>, V)>, name: &str) -> Vec<V> {
    let (gone, kept): (Vec<_>, Vec<_>) = std::mem::take(attached).into_iter().partition(|(n, _)| &**n == name);
    *attached = kept;
    gone.into_iter().map(|(_, v)| v).collect()
}

/// `AnimBase::ReleaseClipAttachments` (0x00A603C0): the sounds kept under the clip `name` all leave `attached` (the map's
/// `erase` of the key at 0x00A6048F), but they are stopped (`SoundManager::StopEvent`, 0x00A60474) only where the clip's
/// length in whole milliseconds is above 0 (`GetNodeLengthByName` 0x00A5EE50, the `JLE` at 0x00A6043F): `length_seconds`
/// times the double 1000.0 at 0x00AEBC00 (the `FMUL` at 0x00A5EEA0), truncated (`_ftol2_sse`). The sounds of a shorter clip
/// are dropped but play on to their own end. Answers the sounds to stop, in the order they were kept.
///
/// Not ported: a clip no tree has (`GetNodeLengthByName`'s branch at 0x00A5EEC0, -1000 ms, nothing stopped). Each caller
/// finds the clip's tree first (`SetWeight` 0x00A6062C, `StopAnimation` 0x00A60716, `StopClipGroup` 0x00A60783), and
/// Paragon releases only clips that are nodes of the creature's graph, each with its own length. Nor the checked
/// iterators' `_invalid_parameter_noinfo` guards (0x00A603E3 to 0x00A60464), which never fire.
pub fn release_clip_attachments<V>(
    attached: &mut Vec<(std::sync::Arc<str>, V)>,
    name: &str,
    length_seconds: f32,
) -> Vec<V> {
    let gone = release_named(attached, name);
    let length_ms = (f64::from(length_seconds) * f64::from(crate::ai::ai_slice::MS_PER_SECOND)) as i32;
    if length_ms > 0 { gone } else { Vec::new() }
}

#[cfg(test)]
mod clip_sound_tests {
    use super::*;

    // AnimBase::KeepClipEventHandle 0x00A60260 files a sound under its clip's name and ReleaseClipAttachments 0x00A603C0 stops
    // those of the name it is given, so a sound kept by one clip is not let go with another's.
    #[test]
    fn a_clip_let_go_releases_only_the_sounds_kept_under_its_name() {
        let walk: std::sync::Arc<str> = clip_name("mh_walk.ani");
        let idle: std::sync::Arc<str> = clip_name("mh_idle");
        assert_eq!(&*walk, "mh_walk");
        let mut attached = vec![(walk.clone(), 1), (idle.clone(), 2), (walk.clone(), 3)];
        assert_eq!(release_named(&mut attached, "mh_walk"), vec![1, 3]);
        assert_eq!(attached, vec![(idle, 2)]);
        assert!(release_named(&mut attached, "mh_walk").is_empty());
    }

    fn kept() -> Vec<(std::sync::Arc<str>, u32)> {
        let (walk, idle) = (clip_name("mh_walk"), clip_name("mh_idle"));
        vec![(walk.clone(), 1), (idle, 2), (walk, 3)]
    }

    /// `ReleaseClipAttachments` (0x00A603C0, the erase at 0x00A6048F): every sound under the clip's name leaves the kept sounds,
    /// whatever the clip's length; the others' stay.
    #[test]
    fn release_clip_attachments_0x00a603c0_erases_the_clips_sounds_at_any_length() {
        for length in [1.0, 0.0, -1.0] {
            let mut attached = kept();
            release_clip_attachments(&mut attached, "mh_walk", length);
            assert_eq!(attached, vec![(clip_name("mh_idle"), 2)], "length {length}");
        }
    }

    /// 0x00A603C0: a clip with length above 0 ms (the JLE at 0x00A6043F) has its sounds stopped (StopEvent at 0x00A60474), in the
    /// order they were kept.
    #[test]
    fn release_clip_attachments_0x00a603c0_stops_a_clips_sounds_in_order() {
        let mut attached = kept();
        assert_eq!(release_clip_attachments(&mut attached, "mh_walk", 1.5), vec![1, 3]);
    }

    /// 0x00A603C0: a clip of 0 ms or less has its sounds dropped unstopped: they play on.
    #[test]
    fn release_clip_attachments_0x00a603c0_stops_nothing_of_a_clip_without_length() {
        for length in [0.0, -1.0] {
            let mut attached = kept();
            assert!(
                release_clip_attachments(&mut attached, "mh_walk", length).is_empty(),
                "length {length}"
            );
            assert_eq!(attached.len(), 1);
        }
    }

    /// `GetNodeLengthByName` (0x00A5EE50): seconds times 1000 (0x00A5EEA0), truncated (`_ftol2_sse`). A clip under 1 ms is 0 ms
    /// and stops nothing; one of 1 ms stops its sounds.
    #[test]
    fn release_clip_attachments_0x00a603c0_truncates_the_length_to_whole_milliseconds() {
        let one_ms = 1.0 / crate::ai::ai_slice::MS_PER_SECOND;
        let mut attached = kept();
        assert!(release_clip_attachments(&mut attached, "mh_walk", 0.9 * one_ms).is_empty());
        let mut attached = kept();
        assert_eq!(release_clip_attachments(&mut attached, "mh_walk", one_ms), vec![1, 3]);
        let mut attached = kept();
        assert!(release_clip_attachments(&mut attached, "mh_walk", -0.9 * one_ms).is_empty());
    }

    /// `KeepClipEventHandle` (0x00A60260, the insert at 0x00A60381): a handle new to the clip's name is kept under it, and
    /// its release answers it.
    #[test]
    fn keep_clip_event_handle_0x00a60260_keeps_a_new_handle_under_the_name() {
        let walk = clip_name("mh_walk");
        let mut attached: Vec<(std::sync::Arc<str>, u32)> = Vec::new();
        keep_clip_event_handle(&mut attached, &walk, 7);
        assert_eq!(attached, vec![(walk.clone(), 7)]);
        assert_eq!(release_named(&mut attached, "mh_walk"), vec![7]);
    }

    /// 0x00A60260 (the compare at 0x00A60328): a handle the name already holds is not kept again, so its release answers it once.
    #[test]
    fn keep_clip_event_handle_0x00a60260_keeps_a_handle_once_per_name() {
        let walk = clip_name("mh_walk");
        let mut attached: Vec<(std::sync::Arc<str>, u32)> = Vec::new();
        keep_clip_event_handle(&mut attached, &walk, 7);
        keep_clip_event_handle(&mut attached, &walk, 7);
        assert_eq!(attached.len(), 1);
        assert_eq!(release_named(&mut attached, "mh_walk"), vec![7]);
    }

    /// 0x00A60260: only the name's own range is searched (`_Lbound` to `_Ubound`), so a handle another clip holds is kept
    /// under this one too.
    #[test]
    fn keep_clip_event_handle_0x00a60260_keeps_a_handle_another_name_holds() {
        let (walk, idle) = (clip_name("mh_walk"), clip_name("mh_idle"));
        let mut attached: Vec<(std::sync::Arc<str>, u32)> = Vec::new();
        keep_clip_event_handle(&mut attached, &idle, 7);
        keep_clip_event_handle(&mut attached, &walk, 7);
        assert_eq!(release_named(&mut attached, "mh_walk"), vec![7]);
        assert_eq!(release_named(&mut attached, "mh_idle"), vec![7]);
    }

    /// 0x00A5F570 inserts at the end of the key's range: a name's handles are released in the order they were kept.
    #[test]
    fn keep_clip_event_handle_0x00a60260_releases_in_the_order_kept() {
        let walk = clip_name("mh_walk");
        let mut attached: Vec<(std::sync::Arc<str>, u32)> = Vec::new();
        for h in [3, 1, 2] {
            keep_clip_event_handle(&mut attached, &walk, h);
        }
        assert_eq!(release_clip_attachments(&mut attached, "mh_walk", 1.0), vec![3, 1, 2]);
    }

    /// 0x00A60260 after `ReleaseClipAttachments` (0x00A603C0, the erase at 0x00A6048F): the release empties the name's range,
    /// so a handle the name held before it is kept anew (the range's emptiness at 0x00A602EC), at any clip length.
    #[test]
    fn keep_clip_event_handle_0x00a60260_keeps_a_handle_again_after_the_names_release() {
        let walk = clip_name("mh_walk");
        for length in [1.0, 0.0] {
            let mut attached: Vec<(std::sync::Arc<str>, u32)> = Vec::new();
            keep_clip_event_handle(&mut attached, &walk, 7);
            release_clip_attachments(&mut attached, "mh_walk", length);
            keep_clip_event_handle(&mut attached, &walk, 7);
            assert_eq!(attached, vec![(walk.clone(), 7)], "length {length}");
        }
    }

    /// 0x00A60260: keeping under one name leaves the other names' handles as they were.
    #[test]
    fn keep_clip_event_handle_0x00a60260_leaves_other_names_alone() {
        let (walk, idle) = (clip_name("mh_walk"), clip_name("mh_idle"));
        let mut attached: Vec<(std::sync::Arc<str>, u32)> = Vec::new();
        keep_clip_event_handle(&mut attached, &idle, 2);
        keep_clip_event_handle(&mut attached, &walk, 5);
        keep_clip_event_handle(&mut attached, &walk, 6);
        assert_eq!(release_named(&mut attached, "mh_idle"), vec![2]);
        assert_eq!(release_named(&mut attached, "mh_walk"), vec![5, 6]);
    }

    /// 0x00A603C0 (0x00A6042D): a clip with nothing kept under its name does nothing.
    #[test]
    fn release_clip_attachments_0x00a603c0_of_a_clip_with_nothing_kept_does_nothing() {
        let mut attached = kept();
        assert!(release_clip_attachments(&mut attached, "mh_run", 1.0).is_empty());
        assert_eq!(attached, kept());
    }

    // PlayMovementSoundInstance 0x006AA940: +0xBD set at 0x006AA98C, cleared for the controlled creature at 0x006AA99C.
    #[test]
    fn a_movement_sound_is_occludable_unless_its_creature_is_the_controlled_one() {
        assert!(play_movement_sound_instance(false, "footsteps"));
        assert!(!play_movement_sound_instance(true, "footsteps"));
        assert!(play_movement_sound_instance(false, "foley"));
        assert!(!play_movement_sound_instance(true, "foley"));
    }

    // The flag is set before Resolve; Load (0x005BAB98) only clears it, for the conversation and narration voices.
    #[test]
    fn a_movement_sound_of_a_voice_category_is_not_occludable_even_uncontrolled() {
        for category in ["voconversation", "vonarration"] {
            assert!(!play_movement_sound_instance(false, category), "{category}");
            assert!(!play_movement_sound_instance(true, category), "{category}");
        }
        assert!(
            play_movement_sound_instance(false, "voambient"),
            "only those two are cleared"
        );
    }

    // 0x006AA9A7: Stop(instance, 0) comes before Resolve and Start, so the slot's old sound goes whether or not one starts.
    #[test]
    fn the_slots_old_sound_is_stopped_first_even_when_nothing_new_starts() {
        let walk = clip_name("mh_walk");
        let (mut slot, mut attached, mut stopped) = (vec![1u32, 2], Vec::new(), Vec::new());
        assert!(!play_movement_sound_slot(
            &mut slot,
            &mut attached,
            &walk,
            Vec::new(),
            &mut stopped
        ));
        assert_eq!(stopped, vec![1, 2]);
        assert!(slot.is_empty() && attached.is_empty());
        let mut stopped = Vec::new();
        assert!(play_movement_sound_slot(
            &mut slot,
            &mut attached,
            &walk,
            vec![3],
            &mut stopped
        ));
        assert!(stopped.is_empty(), "an empty slot has nothing to stop");
        let mut stopped = Vec::new();
        assert!(play_movement_sound_slot(
            &mut slot,
            &mut attached,
            &walk,
            vec![4],
            &mut stopped
        ));
        assert_eq!(stopped, vec![3], "the one before is stopped as the next plays");
        assert_eq!(slot, vec![4]);
    }

    // 0x006AAA1B: SetParameter("walk/run", +0x954) before Start; the string at 0x00B0FC08.
    #[test]
    fn a_movement_sound_takes_the_creatures_gait_as_its_walk_run() {
        assert_eq!(WALK_RUN_PARAMETER, "walk/run");
        assert_eq!(movement_sound_parameters(0.0), [(WALK_RUN_PARAMETER, 0.0)]);
        assert_eq!(movement_sound_parameters(0.75), [(WALK_RUN_PARAMETER, 0.75)]);
        assert_eq!(movement_sound_parameters(1.0), [(WALK_RUN_PARAMETER, 1.0)]);
    }

    // 0x006AAA39..0x006AAA5B: only a Start that succeeds writes the handle (GetEvent, kept under the clip) and answers true;
    // 0x006AAA70 answers false and keeps nothing.
    #[test]
    fn the_handle_is_kept_and_the_answer_true_only_when_the_start_succeeds() {
        let (walk, run) = (clip_name("mh_walk"), clip_name("mh_run"));
        let (mut slot, mut attached, mut stopped) = (Vec::new(), Vec::new(), Vec::new());
        assert!(!play_movement_sound_slot(
            &mut slot,
            &mut attached,
            &walk,
            Vec::<u32>::new(),
            &mut stopped
        ));
        assert!(attached.is_empty());
        assert!(play_movement_sound_slot(
            &mut slot,
            &mut attached,
            &walk,
            vec![7, 8],
            &mut stopped
        ));
        assert_eq!(attached, vec![(walk.clone(), 7), (walk.clone(), 8)]);
        assert!(play_movement_sound_slot(
            &mut slot,
            &mut attached,
            &run,
            vec![9],
            &mut stopped
        ));
        assert_eq!(attached.last(), Some(&(run, 9)), "kept under the clip that played it");
        assert_eq!(
            stopped,
            vec![7, 8],
            "the old sounds are stopped but stay kept until their clip's release"
        );
        assert_eq!(attached.len(), 3);
    }
}

// --- The mixer's settings, orders and options --------------------------------------------------------------------------

/// The sound settings the manager reads from `sound_settings.gda` (table 273, column `Value`) at its start: `Settings::Load`
/// 0x005B5F20 reads rows 0, 1, 9, 14, 15, 17 and 20 into the manager's +0x28 block and no others (DAOLib dev/AUDIO.md section
/// 4: rows 2 to 4 and 7 to 9 are marked "NOT IMPLEMENTED" and never read). Those this mixer uses are kept; a row the table
/// lacks is none, as no setting.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SoundSettings {
    /// Row 0, "Stealth Ducking" (the manager's +0x28): a stealthed creature's footsteps and movement foley, in dB
    /// (`SetStealthEnabled` 0x006A2400 sets the creature's four movement emitters' volume to it).
    pub stealth_db: Option<f32>,
    /// Row 1, "Max ambient Soundset VO playback" (+0x34, as an int by `ftol`): the resolver (0x005BA66C..0x005BA691) applies it
    /// only when it is 0 or more.
    pub ambient_vo_limit: Option<usize>,
    /// `internal_soundsettings.gda` (table 274) row 1, "Virtual Channels" (+0x44, read by the same loader): the event system's
    /// maxchannels at `EventSystem::init`, FMOD's bound on the sounds playing at once.
    pub virtual_channels: Option<usize>,
    /// Row 14, "Sound radius multiplier for conversations" (+0x2C): what a cutscene's sound's max distance is widened by
    /// (`SoundEventInstance::Start` 0x005BAC80, [`cutscene_start`]).
    pub conversation_scale: Option<f32>,
    /// Row 17 (+0x38): the share of the way from the controlled creature to the camera the listener stands
    /// (`SoundManager::SetListenerPosition` 0x005B6390, DAOLib dev/AUDIO.md, "The sound manager's forwarders").
    pub listener_blend: Option<f32>,
}

impl SoundSettings {
    /// The rows' `Value`s (`stealth_row`, `vo_row`) as the loader takes them.
    pub fn from_values(
        stealth_row: Option<f64>,
        vo_row: Option<f64>,
        virtual_channels_row: Option<f64>,
        conversation_row: Option<f64>,
        listener_row: Option<f64>,
    ) -> Self {
        Self {
            listener_blend: listener_row.map(|v| v as f32),
            conversation_scale: conversation_row.map(|v| v as f32),
            virtual_channels: virtual_channels_row.and_then(|v| usize::try_from(v as i64).ok()),
            stealth_db: stealth_row.map(|v| v as f32),
            ambient_vo_limit: vo_row.map(|v| v as i32).and_then(|n| usize::try_from(n).ok()),
        }
    }
}

/// The prefix of a duck order in an event's parameter name (the wide string at 0x00AFEC58).
pub const DUCK_PREFIX: &str = "#duck:";
/// The prefix of a pause order (the wide string at 0x00AFEC48).
pub const PAUSE_PREFIX: &str = "#pause:";
/// The prefix of a music order (the wide string at 0x00AFEC38).
pub const MUSIC_PREFIX: &str = "#music:";

/// The rest of a parameter name that holds an order, as `SoundEventInstance::ParseEventParameters` (0x005B9750) takes it:
/// `std::wstring::find` looks for the prefix anywhere in the name (0x005B9802, 0x005B9C01, 0x005B9D4A, `JL` on -1), and the
/// rest is the name less as many characters from its front as the prefix has (`Right(len - prefix len)`, 0x005B9866,
/// 0x005B9C15, 0x005B9D5E), wherever the prefix was found.
pub fn order_rest<'a>(name: &'a str, prefix: &str) -> Option<&'a str> {
    if !name.contains(prefix) {
        return None;
    }
    let skip = prefix.chars().count();
    Some(name.char_indices().nth(skip).map_or("", |(i, _)| &name[i..]))
}

/// What follows a string's first comma, the whole string where it has none: `Right(len - Find(",") - 1)` (0x005B9994), so
/// with no comma (`Find`'s -1) the string is kept and read again.
fn past_comma(s: &str) -> &str {
    s.find(',').map_or(s, |i| &s[i + 1..])
}

/// A string with its spaces removed: `ECString::ReplaceAll(" ", "")` (0x005B9922, 0x005B9C76, 0x005B9DDA). Only the space is
/// removed; other blanks stay.
fn without_spaces(s: &str) -> String {
    s.chars().filter(|c| *c != ' ').collect()
}

/// The categories a `#pause:` order names in an event's parameter names (`SoundEventInstance::Start` 0x005B9170 and `OnStop`
/// 0x005B9250 pause and give back each; `ParseEventParameters` 0x005B9750 parses them): the order's rest ([`order_rest`])
/// with its spaces removed (0x005B9C76), cut before its first comma where the comma is past the first character (`JLE` at
/// 0x005B9CB2: a comma at 0, or none, keeps it all), added to the instance's list at +0x88 where it is not there yet
/// (`VectorIndexOf` 0x005B9CF9, the push at 0x005B9D0A). An empty name is added like any other.
pub fn pause_names<'a>(parameters: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for name in parameters {
        let Some(rest) = order_rest(name, PAUSE_PREFIX) else {
            continue;
        };
        let mut category = without_spaces(rest);
        if let Some(cut) = category.find(',').filter(|&i| i > 0) {
            category.truncate(cut);
        }
        if !out.contains(&category) {
            out.push(category);
        }
    }
    out
}

/// The categories the options' voice volume sets (ApplyVolumeOptions 0x005BC2F0; the table at 0x00BF9820 and the two named
/// after it), in lower case as a voice's is. The function names every category of `audio_categories.fev` that sits directly
/// under `master` (the effects' footsteps, movement, gui, combat, vfx, placeables, ambient, vfxambient, unducked, cutscene,
/// amb_oneshots and dog_main, and the music's through the music controller; the file holds no other), and the three
/// categories beneath those ([`parent_category`]) take the volume of the one they sit under, as
/// FMOD's category volumes multiply down the tree.
pub const VOICE_CATEGORIES: [&str; 6] = [
    "voconversation",
    "voambient",
    "voambient_ss",
    "vonarration",
    "crambient_ss",
    "hespith_duck",
];

/// A slider's gain (0x005B61B0, 0x005B6110): above 9.99 0 dB, at or below 0.01 -60 dB (the float at 0x00AF7498 against
/// the slider, `TEST AH,0x5; JP` at 0x005B61E7: only a slider above it takes the line), else (10 - x) x -3 dB; that dB's
/// gain ([`decibels_to_gain`]), which at or below 0.001 (-60 dB) is silence.
pub fn slider_gain(x: f32) -> f32 {
    let db = if x > 9.99 {
        0.0
    } else if x <= 0.01 {
        -60.0
    } else {
        (10.0 - x) * -3.0
    };
    decibels_to_gain(db)
}

/// The gain of a voice of a category under the options' volumes (`AudioOptions`): the music's its own, a spoken one's the
/// dialogue's ([`VOICE_CATEGORIES`], or the one it sits under), the rest the effects'.
pub fn voice_category_gain(music: bool, category: &str, music_gain: f32, dialog_gain: f32, effects_gain: f32) -> f32 {
    if music {
        music_gain
    } else if VOICE_CATEGORIES.contains(&parent_category(category).unwrap_or(category)) {
        dialog_gain
    } else {
        effects_gain
    }
}

/// Where a voice is, in ms, as `GetChannelGroupPositionMs` (0x005BF2C0) answers for its one-channel group: its age plus its
/// start less its lead, not below 0, wrapped in its wave's seconds where it has any;
/// `Channel::getPosition(.., FMOD_TIMEUNIT_MS)` (0x005BF2FE) answers milliseconds.
pub fn voice_position_ms(age: f32, start: f32, lead: f32, seconds: f32) -> u32 {
    let at = (age + start - lead).max(0.0);
    let at = if seconds > 0.0 { at % seconds } else { at };
    std::time::Duration::from_secs_f32(at).as_millis() as u32
}

#[cfg(test)]
mod mixer_tests {
    use super::*;

    /// The settings loader's rows 0, 1, 14 and 17: the stealth volume, the conversation scale and the listener's share as
    /// read; the ambient VO limit as an int, applied only from 0 up; no row, no setting (so no limit).
    #[test]
    fn the_sound_settings_are_the_tables_rows() {
        /// Fixture: row 0's stealth volume, dB.
        const STEALTH_DB: f32 = -12.0;
        /// Fixture: row 1's ambient VO limit.
        const VO_LIMIT: usize = 5;
        /// Fixture: internal row 1's virtual channels.
        const CHANNELS: usize = 384;
        /// Fixture: row 14's conversation scale.
        const CONVERSATION: f32 = 1.8;
        /// Fixture: row 17's listener share.
        const LISTENER: f32 = 0.17;
        /// Fixture: a negative ambient VO limit, which sets none.
        const NO_LIMIT: f64 = -1.0;
        /// Fixture: a fractional ambient VO limit, and the int it is cut to.
        const FRACTIONAL: (f64, usize) = (4.9, 4);
        let s = SoundSettings::from_values(
            Some(f64::from(STEALTH_DB)),
            Some(VO_LIMIT as f64),
            Some(CHANNELS as f64),
            Some(f64::from(CONVERSATION)),
            Some(f64::from(LISTENER)),
        );
        assert_eq!(s.conversation_scale, Some(CONVERSATION));
        assert_eq!(s.listener_blend, Some(LISTENER));
        assert_eq!((s.stealth_db, s.ambient_vo_limit), (Some(STEALTH_DB), Some(VO_LIMIT)));
        assert_eq!(s.virtual_channels, Some(CHANNELS));
        assert_eq!(
            SoundSettings::from_values(None, Some(NO_LIMIT), None, None, None),
            SoundSettings::default()
        );
        assert_eq!(
            SoundSettings::from_values(None, Some(FRACTIONAL.0), None, None, None).ambient_vo_limit,
            Some(FRACTIONAL.1)
        );
    }

    #[test]
    fn a_slider_is_three_decibels_a_step_silent_at_its_foot() {
        assert_eq!(slider_gain(10.0), 1.0);
        assert_eq!(slider_gain(9.995), 1.0);
        assert!((slider_gain(5.0) - 10f32.powf(-0.75)).abs() < 1e-6);
        assert_eq!(slider_gain(0.0), 0.0);
        assert!((slider_gain(1.0) - 10f32.powf(-27.0 / 20.0)).abs() < 1e-6);
        // 0x005B61E3..0x005B61EA: only a slider above 0.01 takes the line; at it, -60 dB.
        assert_eq!(slider_gain(0.01), 0.0);
        assert!((slider_gain(0.02) - 10f32.powf(-29.94 / 20.0)).abs() < 1e-6);
    }

    // ApplyVolumeOptions 0x005BC347..0x005BC365 (and the same at 0x005BC449, 0x005BC716): an option's gain is its slider's,
    // or -60 dB's (the float at 0x00AFEBBC) where its disabled byte is set, whatever the slider.
    #[test]
    fn apply_volume_options_takes_a_disabled_option_as_silent_whatever_its_slider() {
        use crate::audio::voice::options_gain;
        assert_eq!(options_gain(true, false, 10.0), 0.0);
        assert_eq!(options_gain(true, false, 5.0), decibels_to_gain(-60.0));
        assert_eq!(options_gain(false, false, 5.0), slider_gain(5.0));
        assert_eq!(options_gain(false, false, 0.01), 0.0);
    }

    // 0x005BC735: the music's gain goes to the music controller alone, so a music voice takes it whatever its category.
    #[test]
    fn apply_volume_options_gives_the_music_gain_to_the_music_alone() {
        for c in ["voconversation", "footsteps", "music"] {
            assert_eq!(voice_category_gain(true, c, 0.2, 0.3, 0.1), 0.2, "{c}");
            assert_ne!(voice_category_gain(false, c, 0.2, 0.3, 0.1), 0.2, "{c}");
        }
    }

    #[test]
    fn a_voice_takes_the_volume_of_its_category() {
        let of = |music, category| voice_category_gain(music, category, 0.2, 0.3, 0.1);
        assert_eq!(of(true, "music"), 0.2);
        assert_eq!(of(false, "voambient"), 0.3);
        assert_eq!(of(false, "hespith_duck"), 0.3);
        assert_eq!(of(false, "footsteps"), 0.1);
    }

    // ApplyVolumeOptions sets the voice volume on `CRambient_ss`; `rat_ambient` sits under it, so its voices take
    // that volume, while `vfxamb_combat` and `dog_ambient` take their parents' effects volume.
    #[test]
    fn apply_volume_options_reaches_the_categories_beneath_those_it_names() {
        let (effects, music, dialog) = (1.0, 0.0, -1.0);
        let of = |category| voice_category_gain(false, category, music, dialog, effects);
        assert_eq!(of("rat_ambient"), dialog);
        assert_eq!(of("vfxamb_combat"), effects);
        assert_eq!(of("dog_ambient"), effects);
    }

    // ApplyVolumeOptions 0x005BC373..0x005BC40B: the voice gain goes to the table at 0x00BF9820's four and to CRambient_ss
    // and hespith_duck; 0x005BC46B..0x005BC6C9: the effects gain to the twelve named after; neither crosses to the other.
    #[test]
    fn apply_volume_options_gives_the_voice_and_the_effects_gains_their_own_categories() {
        /// Fixture: the music option's gain.
        const MUSIC: f32 = 0.2;
        /// Fixture: the voice option's gain.
        const DIALOG: f32 = 0.3;
        /// Fixture: the effects option's gain.
        const EFFECTS: f32 = 0.1;
        let of = |category: &str| voice_category_gain(false, category, MUSIC, DIALOG, EFFECTS);
        for c in VOICE_CATEGORIES {
            assert_eq!(of(c), DIALOG, "{c}");
        }
        for c in [
            "footsteps",
            "movement",
            "gui",
            "combat",
            "vfx",
            "placeables",
            "ambient",
            "vfxambient",
            "unducked",
            "cutscene",
            "amb_oneshots",
            "dog_main",
        ] {
            assert_eq!(of(c), EFFECTS, "{c}");
        }
        assert_eq!(
            voice_category_gain(true, "voconversation", MUSIC, DIALOG, EFFECTS),
            MUSIC
        );
    }

    // 0x005BC754..0x005BC7AD: a music option changed to -60 dB or less (a slider at or below 0.01, or disabled: the float
    // at 0x00AFEBBC) stops every instance of OnCombatMusic and OnExploreMusic.
    #[test]
    fn a_silenced_music_option_stops_both_music_ducking_events() {
        for silent in [
            slider_gain(0.0),
            slider_gain(0.01),
            crate::audio::voice::options_gain(true, false, 10.0),
        ] {
            assert_eq!(silent, 0.0);
            let mut m = MusicDucks::default();
            m.apply_volume_options(1.0);
            m.play_sound(ON_COMBAT_MUSIC);
            m.play_sound(ON_EXPLORE_MUSIC);
            m.play_sound(ON_DEATH);
            m.play_sound(ON_COMBAT_MUSIC);
            m.apply_volume_options(silent);
            assert_eq!(m.playing(), vec![ON_DEATH], "the game modes' events play on");
        }
    }

    // JP at 0x005BC75F: an audible music option (a slider just above its silent foot) stops nothing.
    #[test]
    fn an_audible_music_option_stops_neither_ducking_event() {
        let mut m = MusicDucks::default();
        m.apply_volume_options(1.0);
        m.play_sound(ON_EXPLORE_MUSIC);
        m.play_sound(ON_COMBAT_MUSIC);
        let quiet = slider_gain(0.02);
        assert!(quiet > 0.0);
        m.apply_volume_options(quiet);
        assert_eq!(m.playing(), vec![ON_EXPLORE_MUSIC, ON_COMBAT_MUSIC]);
    }

    // With `MusicController::UpdateDucks` (0x005BCCD0): the stop leaves the controller's track as it was, so the music
    // made audible again plays neither event until the track sounding changes (0x005BCD2F), and then plays it.
    #[test]
    fn a_music_option_made_audible_again_plays_no_ducking_event_until_the_track_changes() {
        let mut m = MusicDucks::default();
        m.apply_volume_options(1.0);
        m.update_ducks(Some(MAIN_TRACK), 1.0);
        assert_eq!(m.playing(), vec![ON_EXPLORE_MUSIC]);
        m.apply_volume_options(0.0);
        m.update_ducks(Some(MAIN_TRACK), 0.0);
        assert!(m.playing().is_empty());
        m.apply_volume_options(1.0);
        m.update_ducks(Some(MAIN_TRACK), 1.0);
        assert!(m.playing().is_empty());
        m.update_ducks(Some(COMBAT_TRACK), 1.0);
        assert_eq!(m.playing(), vec![ON_COMBAT_MUSIC]);
    }

    // 0x005BC6E1..0x005BC6F0 and 0x005BC7BF..0x005BC7D3: only a changed option acts; the same one again does nothing, so an
    // event played after a silencing is not stopped by the same silent option applied again, and is by a later silencing.
    #[test]
    fn the_same_music_option_applied_again_does_nothing() {
        let mut m = MusicDucks::default();
        m.apply_volume_options(0.0);
        m.play_sound(ON_COMBAT_MUSIC);
        m.apply_volume_options(0.0);
        assert_eq!(m.playing(), vec![ON_COMBAT_MUSIC]);
        m.apply_volume_options(1.0);
        m.apply_volume_options(0.0);
        assert!(
            m.playing().is_empty(),
            "silenced again after an audible option, it is a change again"
        );
    }

    // 0x005B9C76 and 0x005B9CB2: the spaceless rest, cut before a comma past its first character; a comma first, or none,
    // keeps it all. Only spaces go (`ReplaceAll(" ", "")`): a tab stays.
    #[test]
    fn a_pause_category_is_its_spaceless_rest_cut_before_a_comma_past_the_first_character() {
        assert_eq!(pause_names(["#pause: mu sic , 0"].into_iter()), ["music"]);
        assert_eq!(pause_names(["#pause:ambient"].into_iter()), ["ambient"]);
        assert_eq!(pause_names(["#pause:,ambient"].into_iter()), [",ambient"]);
        assert_eq!(pause_names(["#pause:\tambient"].into_iter()), ["\tambient"]);
        assert_eq!(pause_names(["#duck:music,1,2,3,-6"].into_iter()), Vec::<String>::new());
    }

    // 0x005B9CF9 and 0x005B9D0A: a name already on the list is not added again (case counts); an empty one is added.
    #[test]
    fn a_pause_category_is_added_once_and_an_empty_one_is_added() {
        let names = pause_names(
            [
                "#pause:music, 0",
                "#pause: music",
                "#pause:Music",
                "#pause:",
                "#pause: ",
            ]
            .into_iter(),
        );
        assert_eq!(names, ["music", "Music", ""]);
    }

    // 0x005B9802, 0x005B9C01, 0x005B9D4A: the prefix is found anywhere in the name; the rest is the name less as many
    // characters as the prefix has, from its front, wherever the prefix stood.
    #[test]
    fn an_order_prefix_is_found_anywhere_and_the_rest_drops_as_many_leading_characters() {
        assert_eq!(order_rest("#pause:music", PAUSE_PREFIX), Some("music"));
        assert_eq!(order_rest("ab#pause:music", PAUSE_PREFIX), Some("e:music"));
        assert_eq!(order_rest("#pause:", PAUSE_PREFIX), Some(""));
        assert_eq!(order_rest("pause:music", PAUSE_PREFIX), None);
        assert_eq!(order_rest("x#duck:a,1", DUCK_PREFIX), Some(":a,1"));
        assert_eq!(pause_names(["ab#pause:music"].into_iter()), ["e:music"]);
    }

    // 0x005B9BD7 and 0x005B9D20: each name is tried for a duck, a pause and a music order in turn, so one name may hold all.
    #[test]
    fn one_name_is_read_for_a_duck_a_pause_and_a_music_order_alike() {
        let name = "#duck:music,1,2,3,-6#pause:x#music:y";
        assert!(parse_duck_order(name).is_some());
        assert_eq!(pause_names([name].into_iter()).len(), 1);
        assert!(crate::audio::event::music_order([name].into_iter()).is_some());
    }

    // `Play` 0x005BE6A0's dry flag: the parent group `gui`, `music` or `master`, or the music's own voice.
    #[test]
    fn gui_music_and_master_groups_and_the_musics_voice_are_dry() {
        assert!(!reverb_dry("bhm100/amb/wind", false));
        assert!(reverb_dry("glo_gui/gui/click", false));
        assert!(reverb_dry("x/music/theme", false));
        assert!(reverb_dry("x/master/y", false));
        assert!(reverb_dry("a/b/c", true));
    }

    // GetChannelGroupPositionMs 0x005BF2C0 for the one-channel group: the age from its start, wrapped in the wave.
    #[test]
    fn a_voices_position_is_its_age_from_its_start_wrapped_in_its_wave() {
        assert_eq!(voice_position_ms(0.5, 1.0, 0.0, 4.0), 1500);
        assert_eq!(voice_position_ms(3.5, 1.0, 0.0, 4.0), 500);
        assert_eq!(voice_position_ms(0.0, 0.0, 1.0, 0.0), 0);
        assert_eq!(voice_position_ms(2.0, 0.0, 0.5, 0.0), 1500);
    }
}

// --- Occlusion (SoundManager::TestOcclusion 0x005B7220, SoundEventInstance::SmoothOcclusion 0x005B6EB0, SoundOcclusionCache::Query 0x00A2C700) ---
//
// The engine casts a ray from the listener to the event itself (`World::CollectRayHits` 0x00648BD0 under mask 0x1024,
// every shape met) and folds the shapes' factors into a direct occlusion in 0 to 1, which it smooths at 1.2 per second
// and hands to FMOD. The host casts the ray and reads the tables; these are the fold, the test and the smoothing.

/// How fast the applied occlusion follows its target, per second (the double at 0x00AFEBC0; `sound_settings` row 2 says the
/// same and the loader skips it).
const SPEED: f64 = 1.2;
/// At its start a sound farther than this times its farthest distance is not tested (the double at 0x00AFEBD0).
const START_REACH: f64 = 1.25;
/// The modulus of the roll, `rand() % 100` (0x005B7378).
pub const ROLL_MODULUS: i32 = 0x64;
/// `TestOcclusion::s_testPercent` (0x00BF981C holds 100): a roll of `rand() % 100` above it is not cast for.
const TEST_PERCENT: i32 = 100;
/// Within this of the listener the occlusion is 0 (0x00AF70B0).
const NEAR: f32 = 0.05;
/// A static hit within this of an earlier one's `reach` is full occlusion (0x00AE7104).
const CLOSE: f32 = 0.5;

/// Whether an event of this category (lower case) is occludable: `Load` (0x005BAB98..0x005BABBC) clears the flag for the
/// conversation and narration voices, which are heard as spoken to the player.
pub fn occludable_category(category: &str) -> bool {
    !matches!(category, "voconversation" | "vonarration")
}

/// `CCCreature::PlayMovementSoundInstance` (0x006AA940): the occludable byte (+0xBD) a footstep's or a foley's slot instance
/// is given before it is stopped, resolved and started: set (0x006AA98C), and cleared where the creature is the controlled
/// one (`IsControlled` 0x006A7D30, the party's controlled creature, 0x006AA99C). `Load` may clear it again for a voice
/// category ([`occludable_category`]); nothing sets it back. The instance stays 3-D at the body's emitter either way: only
/// the occlusion test (`TestOcclusion` 0x005B7220, [`occlusion_passes_gates`]) is refused.
pub fn play_movement_sound_instance(controlled: bool, category: &str) -> bool {
    !controlled && occludable_category(category)
}

/// A shape the ray met, as `Query` kinds it from the shape's mask (bit 0x4 first, then 0x1000, then 0x20).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Occluder {
    /// A placeable, with its `placeable_types` `OcclusionFactor` (the object's +0x674; 0 for none).
    Placeable(f32),
    /// A tree (mask bit 0x1000) with its hit's edge angle in degrees (record +0x30).
    Tree { angle: f32 },
    /// The level's static geometry, with the length of the hit's position vector ([`occluder_reach`]: `Query` takes the
    /// square root of the squared position at hit +0x08..0x10, not of the offset from the ray's start: the exe's own
    /// distance).
    ///
    /// Its factor is the hit's edge angle over 45 (`RaycastReportAll::onHit` 0x00828400 writes it for a sphere, box and
    /// capsule; a box's is capped at 45), times the surface's `LowOcclusionFactor` x 0.01 (`sound_geometry_mat_types`
    /// row at hit +0x38) when that row is read (0x00A2CA7E..0x00A2CAB0).
    Static { reach: f32, angle: f32, low: Option<f32> },
    /// Any other shape.
    Other,
}

/// A static hit's reach as `SoundOcclusionCache::Query` (0x00A2C700) works it out: the hit's position (+0x08..0x10,
/// copied at 0x00A2C964) squared and summed on the x87 stack (0x00A2C975..0x00A2C983) and stored as a float, then its
/// square root (`_CIsqrt` 0x00A2C98D) stored as a float: one rounding for the sum, one for the root.
pub fn occluder_reach(point: Vec3) -> f32 {
    let (x, y, z) = (f64::from(point.x), f64::from(point.y), f64::from(point.z));
    let squared = (x * x + y * y + z * z) as f32;
    f64::from(squared).sqrt() as f32
}

/// The direct occlusion of the shapes a ray met (`SoundOcclusionCache::Query` 0x00A2C700's fold), in the order met:
/// `occ + (1 - occ) f` for each shape's factor f, worked on the x87 stack and stored as a float each step (0x00A2CAAE..
/// 0x00A2CABE), stopping once it is 1 or more (0x00A2CACF). A static shape within half a metre of an earlier static one's
/// reach is f = 1 (the exe's own test, whatever its intent); else its factor is its edge angle over 45, times the surface's
/// `LowOcclusionFactor` x 0.01 (the double at 0x00AE7FF0, 0x00A2CA9C) where its row is read. The answer is the fold
/// where it is below 1 and 1 otherwise, a NaN included (0x00A2CAEF..0x00A2CAF6: `JP` takes both 1 or more and unordered to the 1).
pub fn direct_occlusion(hits: &[Occluder]) -> f32 {
    let mut occlusion = 0.0f32;
    let mut reaches: Vec<f32> = Vec::new();
    for hit in hits {
        let f = match *hit {
            Occluder::Placeable(f) => f,
            Occluder::Tree { angle } => angle / 45.0,
            Occluder::Static { reach, angle, low } => {
                let near = reaches.iter().any(|r| (reach - r).abs() < CLOSE);
                reaches.push(reach);
                if near {
                    1.0
                } else {
                    let slope = angle / 45.0;
                    low.map_or(slope, |low| (f64::from(low) * 0.01 * f64::from(slope)) as f32)
                }
            }
            Occluder::Other => 0.0,
        };
        let occ = f64::from(occlusion);
        occlusion = ((1.0 - occ) * f64::from(f) + occ) as f32;
        if occlusion >= 1.0 {
            break;
        }
    }
    if occlusion < 1.0 { occlusion } else { 1.0 }
}

/// What `SoundManager::TestOcclusion` (0x005B7220) decided for a sound this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Nothing is changed (a gate, the reach at the start, an inaudible sound, the roll).
    Return,
    /// The ray is of no length: both occlusions are 0 with no ray cast (0x005B7370).
    Clear,
    /// The ray is cast through `SoundOcclusionCache::Query` (0x00A2C700).
    Query,
}

/// What the test reads of a sound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TestInputs {
    /// How far the sound is from the listener for the start's reach test: its position itself when it is head-relative.
    pub start_distance: f32,
    /// The instance's max distance (+0x10).
    pub max: f32,
    /// The event's audibility (`GetInfo`'s first output, 0x005B72F9).
    pub audibility: f32,
    /// The direct occlusion FMOD holds for the event now (`GetOcclusion`, 0x005B7306).
    pub occlusion: f32,
    /// The length of the ray from the listener to the sound's position (0x005B7370).
    pub ray_length: f32,
    /// The roll `rand() % 100` (0x005B7385).
    pub roll: i32,
}

/// One sound's occlusion: the target the last test gave and the value applied (the instance's +0x24 and +0x2C).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OcclusionState {
    target: f32,
    applied: f32,
    /// The next test snaps instead of gliding: set at the start and after a test was skipped (+0xC1).
    snap: bool,
    /// No frame has run yet: the sound is at its start (0x005BAC80's test, which has a reach limit).
    fresh: bool,
}

impl Default for OcclusionState {
    fn default() -> Self {
        Self {
            target: 0.0,
            applied: 0.0,
            snap: true,
            fresh: true,
        }
    }
}

impl OcclusionState {
    /// The occlusion applied to the voice.
    pub fn applied(&self) -> f32 {
        self.applied
    }

    /// Whether this is the sound's first test, taken as it starts; asking ends it (the exe's start call, 0x005BAC80, is the
    /// one with `atStart` set).
    pub fn take_start(&mut self) -> bool {
        std::mem::take(&mut self.fresh)
    }

    /// `SoundManager::TestOcclusion` (0x005B7220) past its gates (the manager's occlusion switch, the instance's occludable
    /// byte, the mode, the instance being 3-D: the caller's). At its start a sound beyond 1.25 times its max distance is not
    /// tested (0x005B72BF, the double at 0x00AFEBD0). Later one the event reports inaudible, whose occlusion is not 1.0,
    /// is not tested and snaps at its next test (0x005B730A, 0x005B72F9, 0x005B7306); at its start it is. A ray of no
    /// length (0.05 or less, 0x005B7370) gives occlusion 0; else the roll against `s_testPercent` (0x005B7385) lets the
    /// ray be cast or not.
    pub fn test_occlusion(&mut self, at_start: bool, i: &TestInputs) -> Verdict {
        if at_start && f64::from(i.max) * START_REACH < f64::from(i.start_distance) {
            return Verdict::Return;
        }
        if i.audibility <= 0.0 && i.occlusion != 1.0 && !at_start {
            self.snap = true;
            return Verdict::Return;
        }
        if f64::from(i.ray_length) <= f64::from(NEAR) {
            Verdict::Clear
        } else if TEST_PERCENT < i.roll {
            Verdict::Return
        } else {
            Verdict::Query
        }
    }

    /// The end of a test that gave a direct occlusion (0x005B73C7): it is the target; when the snap is set the applied value
    /// goes onto it (`SmoothOcclusion(-1.0)`, 0x00AE2E00) and the flag is cleared.
    pub fn store(&mut self, direct: f32) {
        self.target = direct;
        if self.snap {
            self.smooth_occlusion(-1.0);
            self.snap = false;
        }
    }

    /// `SoundEventInstance::SmoothOcclusion` (0x005B6EB0), run for every instance each frame before its test. The applied value
    /// (+0x2C) equal to the target (+0x24) returns at once (0x005B6EBD, `JNP` to the `RET` at 0x005B6F53, past everything
    /// below). Otherwise: with `dt` above 0 (0x005B6ED2: `dt` of 0 or less, or not a number, jumps to the snap) it moves toward
    /// the target by `dt` x 1.2 per second (0x00AFEBC0) and stays there unless it passed it (0x005B6F05, 0x005B6F27); else it
    /// is the target (0x005B6F2D). Then the reverb part (0x005B6F33: +0x30 = +0x28, `SetOcclusion`) runs; the reverb
    /// occlusion is 0 on every path that writes it (0x005B7370, `Query`'s flag), so it has nothing to apply here and the
    /// voice takes the direct value alone.
    pub fn smooth_occlusion(&mut self, dt: f32) {
        if self.applied == self.target {
            return;
        }
        if 0.0 < dt {
            let step = f64::from(dt) * SPEED;
            if self.applied <= self.target {
                self.applied = (step + f64::from(self.applied)) as f32;
                if self.applied <= self.target {
                    return;
                }
            } else {
                self.applied = (f64::from(self.applied) - step) as f32;
                if self.target <= self.applied {
                    return;
                }
            }
        }
        self.applied = self.target;
    }
}

/// The gates of `SoundManager::TestOcclusion` (0x005B7220), each a return that leaves the instance alone: the manager's
/// occlusion switch (+0x55, 0x005B7235), the instance's occludable byte (+0xBD, 0x005B7242), the mode not being the party
/// picker's (0x005B724C: 0xC) and the instance being 3-D (+0x18 equal to 1, 0x005B7256).
pub fn occlusion_passes_gates(enabled: bool, occludable: bool, mode: GameMode, spatial: bool) -> bool {
    enabled && occludable && mode != GameMode::PartyPicker && spatial
}

/// The ends of the ray `SoundOcclusionCache::Query` casts: from its first argument, the sound's position, to its second, the
/// listener's (0x00A2C852: `World::CollectRayHits` from = the sound, to = the listener; the caller 0x005B7220 passes them so).
pub fn occlusion_ray_ends(sound: Vec3, listener: Vec3) -> (Vec3, Vec3) {
    (sound, listener)
}

#[cfg(test)]
mod occlusion_tests {
    use super::*;

    fn wall(reach: f32, angle: f32, low: Option<f32>) -> Occluder {
        Occluder::Static { reach, angle, low }
    }

    // 0x00A2C898: no shapes on the ray, the fold is never entered and the answer is the 0 it started from.
    #[test]
    fn query_0x00a2c700_with_no_shapes_is_zero() {
        assert_eq!(direct_occlusion(&[]), 0.0);
    }

    // 0x00A2CAAE..0x00A2CABE: occ + (1 - occ) f for each shape in the order met, worked wide and stored as a float.
    #[test]
    fn query_0x00a2c700_folds_each_factor_into_what_is_left() {
        assert_eq!(
            direct_occlusion(&[Occluder::Placeable(0.5), Occluder::Placeable(0.5)]),
            0.75
        );
        let (a, b) = (0.1f32, 0.3f32);
        let wide = ((1.0 - f64::from(a)) * f64::from(b) + f64::from(a)) as f32;
        assert_eq!(
            direct_occlusion(&[Occluder::Placeable(a), Occluder::Placeable(b)]),
            wide
        );
    }

    // 0x00A2C913: a placeable's factor is its OcclusionFactor; one with no object gives 0 and leaves the fold alone.
    #[test]
    fn query_0x00a2c700_a_placeable_gives_its_occlusion_factor() {
        assert_eq!(direct_occlusion(&[Occluder::Placeable(0.25)]), 0.25);
        assert_eq!(
            direct_occlusion(&[Occluder::Placeable(0.5), Occluder::Placeable(0.0)]),
            0.5
        );
    }

    // 0x00A2C92B: a tree's factor is its edge angle over 45.
    #[test]
    fn query_0x00a2c700_a_tree_gives_its_edge_angle_over_45() {
        assert_eq!(direct_occlusion(&[Occluder::Tree { angle: 9.0 }]), 9.0 / 45.0);
        assert_eq!(direct_occlusion(&[Occluder::Tree { angle: 22.5 }]), 0.5);
    }

    // 0x00A2CA5A..0x00A2CAA2: a static shape's angle over 45, times LowOcclusionFactor x 0.01 where the row is read.
    #[test]
    fn query_0x00a2c700_a_static_shape_is_its_angle_scaled_by_its_surface() {
        assert_eq!(direct_occlusion(&[wall(10.0, 22.5, None)]), 0.5);
        let slope = 30.0f32 / 45.0;
        let scaled = (f64::from(40.0f32) * 0.01 * f64::from(slope)) as f32;
        assert_eq!(direct_occlusion(&[wall(10.0, 30.0, Some(40.0))]), scaled);
        assert_eq!(direct_occlusion(&[wall(10.0, 30.0, Some(0.0))]), 0.0);
    }

    // 0x00A2C9E2: a static reach strictly within 0.5 of an earlier one's is a factor of 1; at 0.5 or more it is scaled.
    #[test]
    fn query_0x00a2c700_a_static_shape_near_an_earlier_one_is_full() {
        assert_eq!(direct_occlusion(&[wall(10.0, 0.0, None), wall(10.4, 0.0, None)]), 1.0);
        assert_eq!(direct_occlusion(&[wall(10.0, 0.0, None), wall(9.6, 0.0, None)]), 1.0);
        assert_eq!(direct_occlusion(&[wall(10.0, 0.0, None), wall(10.5, 0.0, None)]), 0.0);
        // Any earlier static reach counts, not only the last.
        assert_eq!(
            direct_occlusion(&[wall(10.0, 0.0, None), wall(20.0, 0.0, None), wall(10.2, 0.0, None)]),
            1.0
        );
        // A tree or a placeable between has no reach.
        assert_eq!(
            direct_occlusion(&[Occluder::Tree { angle: 0.0 }, wall(10.0, 0.0, None)]),
            0.0
        );
    }

    // 0x00A2C941..0x00A2C98D: a static reach is the length of the hit's position, summed once and rooted once.
    #[test]
    fn query_0x00a2c700_a_static_reach_is_the_length_of_the_hits_position() {
        assert_eq!(occluder_reach(Vec3 { x: 3.0, y: 4.0, z: 0.0 }), 5.0);
        assert_eq!(
            occluder_reach(Vec3 {
                x: 0.0,
                y: -12.0,
                z: 5.0
            }),
            13.0
        );
        let (x, y, z) = (1.1f32, 2.2f32, 3.3f32);
        let sum = (f64::from(x) * f64::from(x) + f64::from(y) * f64::from(y) + f64::from(z) * f64::from(z)) as f32;
        assert_eq!(occluder_reach(Vec3 { x, y, z }), f64::from(sum).sqrt() as f32);
    }

    // 0x00A2C93B: a shape of none of the three kinds is a factor of 0.
    #[test]
    fn query_0x00a2c700_another_shape_leaves_the_fold() {
        assert_eq!(direct_occlusion(&[Occluder::Other]), 0.0);
        assert_eq!(
            direct_occlusion(&[Occluder::Placeable(0.5), Occluder::Other, Occluder::Other]),
            0.5
        );
    }

    // 0x00A2CACF and 0x00A2CAEF: the walk stops at the first shape that brings it to 1 or more, and the answer is 1.
    #[test]
    fn query_0x00a2c700_stops_at_one_and_never_passes_it() {
        assert_eq!(
            direct_occlusion(&[Occluder::Placeable(1.0), Occluder::Placeable(-5.0)]),
            1.0,
            "a later shape counts for nothing"
        );
        assert_eq!(direct_occlusion(&[Occluder::Placeable(2.0)]), 1.0);
        assert_eq!(
            direct_occlusion(&[Occluder::Placeable(0.5), Occluder::Tree { angle: 90.0 }]),
            1.0
        );
    }

    // 0x00A2C560 (called each pass by SoundManager::Update 0x005BD880): every cached ray is marked empty, so the next
    // pass's query of the same segment casts it afresh: a wall added, moved or removed since gives the new answer, and
    // the sound's target follows it.
    #[test]
    fn invalidate_0x00a2c560_a_later_pass_answers_the_walls_as_they_are_now() {
        let mut state = OcclusionState::default();
        // First pass: a wall stands on the ray.
        state.store(direct_occlusion(&[wall(5.0, 22.5, None)]));
        assert_eq!(state.applied(), 0.5);
        // Next pass, same two ends: the wall is gone, and the answer is not the earlier pass's.
        let now = direct_occlusion(&[]);
        assert_eq!(now, 0.0);
        state.store(now);
        state.smooth_occlusion(10.0);
        assert_eq!(state.applied(), 0.0);
        // A pass later the wall is back, moved and turned: its new factor, not either earlier answer.
        let back = direct_occlusion(&[wall(7.0, 9.0, None)]);
        assert_eq!(back, 9.0 / 45.0);
        state.store(back);
        state.smooth_occlusion(10.0);
        assert_eq!(state.applied(), back);
    }

    // 0x00A2CAF6: an unordered compare takes the JP to the 1, so a fold that is not a number answers 1.
    #[test]
    fn query_0x00a2c700_a_fold_that_is_not_a_number_is_one() {
        assert_eq!(direct_occlusion(&[Occluder::Placeable(f32::NAN)]), 1.0);
        assert_eq!(
            direct_occlusion(&[Occluder::Placeable(f32::NAN), Occluder::Placeable(0.0)]),
            1.0
        );
    }

    // 0x00A2C852 with 0x005B7387: the ray runs from the sound's position to the listener's.
    #[test]
    fn query_0x00a2c700_casts_from_the_sound_to_the_listener() {
        let sound = Vec3 { x: 1.0, y: 2.0, z: 3.0 };
        let listener = Vec3 {
            x: -4.0,
            y: 5.0,
            z: 0.5,
        };
        assert_eq!(occlusion_ray_ends(sound, listener), (sound, listener));
    }

    fn inputs() -> TestInputs {
        TestInputs {
            start_distance: 10.0,
            max: 20.0,
            audibility: 1.0,
            occlusion: 0.0,
            ray_length: 10.0,
            roll: 0,
        }
    }

    /// A state applying `applied` with `target` as its target: the first test snaps, the second only sets the target.
    fn occlusion_at(applied: f32, target: f32) -> OcclusionState {
        let mut s = OcclusionState::default();
        s.store(applied);
        assert_eq!(s.applied(), applied, "the first test snaps");
        s.store(target);
        assert_eq!(s.applied(), applied, "a test after it only sets the target");
        s
    }

    /// One step of the glide as the exe computes it: dt x 1.2 (the double), the sum stored as a float.
    fn glided(applied: f32, dt: f32, up: bool) -> f32 {
        let step = f64::from(dt) * SPEED;
        (if up {
            f64::from(applied) + step
        } else {
            f64::from(applied) - step
        }) as f32
    }

    // SmoothOcclusion 0x005B6EBD: at the target it returns at once, whatever dt.
    #[test]
    fn at_its_target_the_occlusion_does_not_move() {
        let mut s = occlusion_at(0.3, 0.3);
        for dt in [1.0, 0.0, -1.0] {
            s.smooth_occlusion(dt);
            assert_eq!(s.applied(), 0.3);
        }
    }

    // SmoothOcclusion 0x005B6ED2 → 0x005B6F2D: dt of 0 or less snaps to the target.
    #[test]
    fn no_time_snaps_the_occlusion_to_its_target() {
        let mut s = occlusion_at(0.8, 0.2);
        s.smooth_occlusion(0.0);
        assert_eq!(s.applied(), 0.2);
        let mut s = occlusion_at(0.2, 0.8);
        s.smooth_occlusion(-0.5);
        assert_eq!(s.applied(), 0.8);
    }

    // SmoothOcclusion 0x005B6F09..0x005B6F27: below the target it rises by dt x 1.2 (0x00AFEBC0) and stays short of it.
    #[test]
    fn below_its_target_the_occlusion_rises_at_1_2_a_second() {
        let mut s = occlusion_at(0.0, 1.0);
        s.smooth_occlusion(0.25);
        let first = glided(0.0, 0.25, true);
        assert_eq!(s.applied(), first);
        assert!((first - 0.3).abs() < 1e-6);
        s.smooth_occlusion(0.25);
        assert_eq!(s.applied(), glided(first, 0.25, true));
    }

    // SmoothOcclusion 0x005B6EE3..0x005B6F05: above the target it falls by dt x 1.2 and stays short of it.
    #[test]
    fn above_its_target_the_occlusion_falls_at_1_2_a_second() {
        let mut s = occlusion_at(0.8, 0.0);
        s.smooth_occlusion(0.25);
        let first = glided(0.8, 0.25, false);
        assert_eq!(s.applied(), first);
        assert!((first - 0.5).abs() < 1e-6);
        s.smooth_occlusion(0.25);
        assert_eq!(s.applied(), glided(first, 0.25, false));
    }

    // SmoothOcclusion 0x005B6F07, 0x005B6F29 → 0x005B6F2D: a step past the target lands on it, rising or falling.
    #[test]
    fn a_step_past_the_target_lands_on_it() {
        let mut s = occlusion_at(0.0, 0.5);
        s.smooth_occlusion(1.0);
        assert_eq!(s.applied(), 0.5);
        let mut s = occlusion_at(1.0, 0.25);
        s.smooth_occlusion(1.0);
        assert_eq!(s.applied(), 0.25);
    }

    // SmoothOcclusion 0x005B6F05 (falling) and 0x005B6F27 (rising) keep a step that lands exactly on the target; then
    // 0x005B6EBD holds it.
    #[test]
    fn a_step_landing_on_the_target_is_kept_and_held() {
        let target = glided(0.0, 0.5, true);
        let mut s = occlusion_at(0.0, target);
        s.smooth_occlusion(0.5);
        assert_eq!(s.applied(), target);
        s.smooth_occlusion(0.5);
        assert_eq!(s.applied(), target);
        let target = glided(1.0, 0.5, false);
        let mut s = occlusion_at(1.0, target);
        s.smooth_occlusion(0.5);
        assert_eq!(s.applied(), target);
        s.smooth_occlusion(0.5);
        assert_eq!(s.applied(), target);
    }

    // 0x005B7261 and 0x005B72BF: the start's reach test, 1.25 times the max distance, the double at 0x00AFEBD0.
    #[test]
    fn at_its_start_a_sound_beyond_1_25_times_its_max_distance_is_not_tested() {
        let mut s = OcclusionState::default();
        let far = TestInputs {
            start_distance: 25.5,
            ..inputs()
        };
        assert_eq!(s.test_occlusion(true, &far), Verdict::Return);
        let edge = TestInputs {
            start_distance: 25.0,
            ..inputs()
        };
        assert_eq!(s.test_occlusion(true, &edge), Verdict::Query);
        // Later frames have no reach test (0x005B7261: not at the start goes on).
        assert_eq!(s.test_occlusion(false, &far), Verdict::Query);
    }

    // 0x005B72F9, 0x005B7306 and 0x005B730A: an inaudible sound is not tested later unless fully occluded, and then it snaps;
    // at its start it is tested all the same.
    #[test]
    fn an_inaudible_sound_is_tested_at_its_start_and_later_only_when_fully_occluded() {
        let mut s = OcclusionState::default();
        s.store(0.4);
        let quiet = TestInputs {
            audibility: 0.0,
            ..inputs()
        };
        assert_eq!(
            s.test_occlusion(true, &quiet),
            Verdict::Query,
            "0x005B730A: at the start it goes on"
        );
        assert_eq!(s.test_occlusion(false, &quiet), Verdict::Return);
        // The snap flag is set, so the next test's answer lands at once.
        s.store(0.9);
        assert_eq!(s.applied(), 0.9);
        // 0x005B7306: the occlusion FMOD holds is what is compared, and at 1.0 the sound is tested to come out.
        let shut = TestInputs {
            occlusion: 1.0,
            ..quiet
        };
        assert_eq!(s.test_occlusion(false, &shut), Verdict::Query);
        // 0x005B72F9: an audible one is tested.
        assert_eq!(s.test_occlusion(false, &inputs()), Verdict::Query);
        // The stored target is not what is compared: a target of 1.0 with the applied value below it is still skipped.
        let mut t = OcclusionState::default();
        t.store(0.2);
        t.store(1.0);
        let gliding = TestInputs {
            audibility: 0.0,
            occlusion: t.applied(),
            ..inputs()
        };
        assert_eq!(t.test_occlusion(false, &gliding), Verdict::Return);
    }

    // 0x005B7370 and 0x005B7385: a ray of 0.05 or less is occlusion 0 with no cast; else the roll against s_testPercent
    // (0x00BF981C, 100) lets it be cast.
    #[test]
    fn a_ray_of_no_length_clears_and_the_roll_decides_the_cast() {
        let mut s = OcclusionState::default();
        let near = TestInputs {
            ray_length: 0.05,
            ..inputs()
        };
        assert_eq!(s.test_occlusion(false, &near), Verdict::Clear);
        let past = TestInputs {
            ray_length: 0.051,
            ..inputs()
        };
        assert_eq!(s.test_occlusion(false, &past), Verdict::Query);
        let rolled_99 = TestInputs { roll: 99, ..inputs() };
        assert_eq!(s.test_occlusion(false, &rolled_99), Verdict::Query);
        let over = TestInputs { roll: 101, ..inputs() };
        assert_eq!(
            s.test_occlusion(false, &over),
            Verdict::Return,
            "a roll above s_testPercent is not cast for"
        );
    }

    // 0x005B7385: `JG` refuses only a roll above s_testPercent; one equal to it is cast for, and every roll of
    // `rand() % 100` is below the shipped 100 (0x00BF981C).
    #[test]
    fn a_roll_equal_to_s_test_percent_is_cast_for_and_every_roll_is() {
        let mut s = OcclusionState::default();
        let equal = TestInputs {
            roll: TEST_PERCENT,
            ..inputs()
        };
        assert_eq!(s.test_occlusion(false, &equal), Verdict::Query);
        for roll in 0..ROLL_MODULUS {
            assert_eq!(
                s.test_occlusion(false, &TestInputs { roll, ..inputs() }),
                Verdict::Query
            );
        }
    }

    // 0x005B730C: an inaudible sound's skip sets the snap flag alone; its target (+0x24) is not written.
    #[test]
    fn an_inaudible_skip_leaves_the_target_where_it_was() {
        let mut s = occlusion_at(0.2, 0.6);
        let quiet = TestInputs {
            audibility: 0.0,
            occlusion: s.applied(),
            ..inputs()
        };
        assert_eq!(s.test_occlusion(false, &quiet), Verdict::Return);
        s.smooth_occlusion(-1.0);
        assert_eq!(s.applied(), 0.6, "the target the last store gave is still the target");
    }

    // 0x005B72A4..0x005B72BF: at its start, a sound whose position is beyond 1.25 times its max from the listener is not
    // tested, and the reach test runs before the inaudible test, so the snap flag is not set by it.
    #[test]
    fn the_start_reach_test_returns_before_the_inaudible_test_and_sets_no_snap() {
        let mut s = occlusion_at(0.2, 0.2);
        let far_and_quiet = TestInputs {
            start_distance: 30.0,
            audibility: 0.0,
            occlusion: 0.2,
            ..inputs()
        };
        assert_eq!(s.test_occlusion(true, &far_and_quiet), Verdict::Return);
        s.store(0.7);
        assert_eq!(s.applied(), 0.2, "no snap was set: the result only becomes the target");
    }

    // SoundManager::Update 0x005BD952 then 0x005BDBEB: each call smooths the instance by its dt first and tests it after, so
    // the test's answer is only the target of the next call's glide.
    #[test]
    fn update_0x005bd880_smooths_an_instance_by_dt_before_it_tests_it() {
        let mut s = occlusion_at(0.0, 1.0);
        s.smooth_occlusion(0.25);
        let after_one = glided(0.0, 0.25, true);
        assert_eq!(s.applied(), after_one, "0x005BD952: by the call's dt");
        s.store(0.0);
        assert_eq!(s.applied(), after_one, "the test after it moves nothing this call");
        s.smooth_occlusion(0.5);
        assert_eq!(
            s.applied(),
            0.0,
            "the next call glides to the new target and stops on it"
        );
        // An instance that never played is smoothed as well (the call is before `IsPlaying`): at its target, nothing moves.
        let mut idle = OcclusionState::default();
        idle.smooth_occlusion(0.25);
        assert_eq!(idle.applied(), 0.0);
    }

    // SoundManager::Update 0x005BDBE3: the walk's test passes `atStart` false (PUSH 0x0), so a playing instance beyond the
    // start's reach is still tested, and an inaudible one is not.
    #[test]
    fn update_0x005bd880_tests_a_playing_instance_as_past_its_start() {
        let mut s = OcclusionState::default();
        assert!(s.take_start(), "the start's own test, 0x005BAE11");
        let at_start = s.take_start();
        assert!(!at_start, "every call of the walk after it");
        let far = TestInputs {
            start_distance: 30.0,
            ..inputs()
        };
        assert_eq!(s.test_occlusion(at_start, &far), Verdict::Query);
        let quiet = TestInputs {
            audibility: 0.0,
            ..inputs()
        };
        assert_eq!(s.test_occlusion(at_start, &quiet), Verdict::Return);
    }

    // SoundManager::Update 0x005BD9EC: an instance that is not playing has its snap byte (+0xC1) set, so the first test once
    // it plays lands at once instead of gliding.
    #[test]
    fn update_0x005bd880_an_instance_that_was_not_playing_snaps_at_its_next_test() {
        let mut s = OcclusionState::default();
        s.smooth_occlusion(1.0);
        s.store(0.75);
        assert_eq!(s.applied(), 0.75, "the first result is applied whole");
        s.store(0.25);
        assert_eq!(s.applied(), 0.75, "while it plays on, a result only moves the target");
    }

    // 0x005B73C7: the snap flag is read when the result is stored, and cleared.
    #[test]
    fn the_snap_flag_is_cleared_once_a_result_lands() {
        let mut s = OcclusionState::default();
        s.store(0.5);
        assert_eq!(s.applied(), 0.5);
        s.store(0.0);
        assert_eq!(
            s.applied(),
            0.5,
            "0x005B73C7: the flag is clear, the result only becomes the target"
        );
        assert!(s.take_start());
        assert!(!s.take_start(), "the start is taken once");
    }

    // 0x005B7235, 0x005B7242, 0x005B724C, 0x005B7256: the gates, each a return that touches nothing.
    #[test]
    fn the_four_gates_each_leave_the_sound_alone() {
        assert!(occlusion_passes_gates(true, true, GameMode::Explore, true));
        assert!(
            !occlusion_passes_gates(false, true, GameMode::Explore, true),
            "0x005B7235"
        );
        assert!(
            !occlusion_passes_gates(true, false, GameMode::Explore, true),
            "0x005B7242"
        );
        assert!(
            !occlusion_passes_gates(true, true, GameMode::PartyPicker, true),
            "0x005B724C"
        );
        assert!(
            !occlusion_passes_gates(true, true, GameMode::Explore, false),
            "0x005B7256"
        );
    }

    // SoundOcclusionCache::Query 0x00A2C700, the fold of what the ray met. 0x00A2C74E and 0x00A2C773: with no area there is no
    // ray and the occlusion is 0 (an empty list here); 0x00A2C863 and 0x00A2C898: no hits, 0; 0x00A2C8BA and 0x00A2C8C6 are the
    // hit vector's bounds (Rust's slices). The cache of eight rays (0x00A2C79B, 0x00A2C7AE, 0x00A2C7BF, 0x00A2C7CC, 0x00A2C7FB,
    // 0x00A2C80F, 0x00A2C81A, 0x00A2CB11) only hands back the value an earlier cast of the same two points gave, which the
    // fold gives again from the same hits. 0x00A2C8E0, 0x00A2C8F3 and 0x00A2C904: a placeable's factor, 0 for no object or one
    // that is not a placeable; 0x00A2C926: a tree's angle over 45; 0x00A2C93B: a static shape, else 0. 0x00A2C9AF, 0x00A2C9B3,
    // 0x00A2C9C3, 0x00A2C9ED, 0x00A2C9FD, 0x00A2CA0C, 0x00A2CA20 and 0x00A2CA35: the list of earlier static lengths and the
    // 0.5 test; 0x00A2CA58: near gives 1; 0x00A2CA7E and 0x00A2CA96: the surface row scales the angle where it is read.
    // 0x00A2CACF, 0x00A2CAE5 and 0x00A2CAF6: the walk stops at 1 and answers 1.
    #[test]
    fn the_query_folds_what_the_ray_meets_and_the_same_hits_give_the_same_answer() {
        assert_eq!(direct_occlusion(&[]), 0.0);
        let hits = [
            Occluder::Placeable(0.0),
            Occluder::Tree { angle: 22.5 },
            Occluder::Static {
                reach: 3.0,
                angle: 45.0,
                low: Some(50.0),
            },
            Occluder::Other,
        ];
        let once = direct_occlusion(&hits);
        assert_eq!(once, direct_occlusion(&hits), "what the cache would give back");
        // 0.5 from the tree, then half of what is left from the wall.
        assert!((once - 0.75).abs() < 1e-6);
        // A static hit near an earlier one is 1 and ends the walk, whatever follows.
        let near = [
            Occluder::Static {
                reach: 3.0,
                angle: 0.0,
                low: None,
            },
            Occluder::Static {
                reach: 3.4,
                angle: 0.0,
                low: None,
            },
            Occluder::Placeable(0.2),
        ];
        assert_eq!(direct_occlusion(&near), 1.0);
    }

    // 0x00A2C852: CollectRayHits(from = the sound, to = the listener), not the other way.
    #[test]
    fn the_ray_runs_from_the_sound_to_the_listener() {
        let (from, to) = occlusion_ray_ends(Vec3::new(1.0, 2.0, 3.0), Vec3::new(4.0, 5.0, 6.0));
        assert_eq!(from, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(to, Vec3::new(4.0, 5.0, 6.0));
    }
}

// --- A line's voice (AnimBase::PlayVO 0x00A5DA60) -------------------------------------------------------------------------

/// The metres above a speaker's position that its voice's emitter sits (`PlayVO` 0x00A5DA60 places it at the object's position
/// plus (0, 0, 1.8), the double at 0x00AFEBA0, again whenever the position changes: 0x00A5CD50, 0x00A5CDF0).
pub const VOICE_EMITTER_HEIGHT: f32 = 1.8;

/// The voice event of a clip, `<bank>/VO/<line>` for the clip `<bank>/<line>.wav`.
pub fn voice_event_path(clip: &str) -> Option<String> {
    let (bank, line) = clip.trim_end_matches(".wav").split_once('/')?;
    Some(format!("{bank}/VO/{line}"))
}

/// Where a speaker's voice is heard from: its position plus (0, 0, 1.8) (`PlayVO` 0x00A5DC05), in the game's z.
pub fn emitter_at(position: Vec3) -> Vec3 {
    Vec3::new(position.x, position.y, position.z + VOICE_EMITTER_HEIGHT)
}

/// Where `AnimBase::PlayVoice` (0x00A5DA60) puts a model's voice's emitter as it is made: a model whose voice-at-listener
/// byte (+0x1A8, tested at 0x00A5DBD7) is set has it at the listener's position (`SoundManager::GetListenerPosition`
/// 0x005B5E70, CALL at 0x00A5DBEC), any other at its own position plus (0, 0, 1.8) ([`emitter_at`]). The byte is set on a
/// paperdoll's paper creature alone ([`crate::game_modes::chargen::paper_creature_voice_at_listener`]).
pub fn play_voice_emitter(position: Vec3, voice_at_listener: bool, listener: Vec3) -> Vec3 {
    if voice_at_listener {
        listener
    } else {
        emitter_at(position)
    }
}

/// What `AnimBase::PlayVoice` (0x00A5DA60) does with a model's voice before its new event sounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayVoice {
    /// The model's voice is stopped (`StopVoice(false, false)` 0x00A5D360) and every instance of the new event playing,
    /// whoever started it, with it (`ForScript_StopSound` 0x005BA100 of the event's name).
    pub stop_previous: bool,
    /// The new event becomes the model's voice and is started (or handed to the face).
    pub start: bool,
}

/// `AnimBase::PlayVoice` (0x00A5DA60): `keep_previous` the caller's argument, `previous_playing` whether the model's voice
/// event plays (`IsPlaying(1)` 0x005B6560, asked only where keeping), `resolves` whether the new event resolves
/// (`SoundEventInstance::Resolve` 0x005BA530). Keeping, a voice that plays refuses the new one with nothing stopped
/// (0x00A5DAC5); otherwise the old voice and the event's instances are stopped only once the new event resolved (0x00A5DB4B..
/// 0x00A5DB64). Not keeping, they are stopped before the resolve (0x00A5DACC..0x00A5DADD), whether or not it then resolves.
/// An empty event name is not asked whether the old voice plays (0x00A5DAAB), and never resolves: the same answer.
///
/// The reverb preset the caller gives (non-null, 0x00A5DB75) is the new instance's (`SetReverbPresetName` 0x005B69A0 at
/// 0x00A5DB7A); with none it keeps the empty one it was made with, so the host hands the name, empty for none.
///
/// Left: the host keeps a voice by the slot that asked for it (the conversation, a bark, a creature), not by its model,
/// so `previous_playing` and the old voice stopped are the slot's: a model's voice from another slot (a creature's cry
/// as its ambient line begins, 0x006FE71B, or as it speaks in a conversation, 0x0068E916) neither refuses the line nor
/// is stopped by it. The emitter made once and left where it was put for a model at the listener (0x00A5DB86,
/// 0x00A5DBD7): the host places each voice anew ([`play_voice_emitter`]), the same while the paperdoll's listener
/// stays where it is. The emitter's facing (0x00A5DBD2) aims a cone, and the mixer has none. The empty face names
/// (0x00A5DC5B, 0x00A5DC69): each caller's are a line's `<strref>_m` or a sound set's name it has tested (0x0069FE82).
pub fn play_voice(keep_previous: bool, previous_playing: bool, resolves: bool) -> PlayVoice {
    if keep_previous && previous_playing {
        return PlayVoice {
            stop_previous: false,
            start: false,
        };
    }
    PlayVoice {
        stop_previous: !keep_previous || resolves,
        start: resolves,
    }
}

/// Who starts a voice `AnimBase::PlayVoice` (0x00A5DA60) made: its face, or the call itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceStart {
    /// The face plays and `PlayVoice` answers true without starting the voice (0x00A5DCDA). With `voice` the face was handed
    /// the voice event and starts it as it begins; without, it was handed none (faceSync clear, 0x00A5DCC0).
    Face { voice: bool },
    /// No face plays: the voice is started at once (`Start(0, false)` 0x00A5DCFB), its answer `PlayVoice`'s.
    Now,
}

/// `AnimBase::PlayVoice` (0x00A5DA60)'s end: `face_played` whether the model's face player took the line's face (its model,
/// player, the manager's animation and `AddModelByName`, 0x00A5DC77..0x00A5DCD8), `face_sync` the caller's.
pub fn play_voice_start(face_played: bool, face_sync: bool) -> VoiceStart {
    if face_played {
        VoiceStart::Face { voice: face_sync }
    } else {
        VoiceStart::Now
    }
}

/// Whether a voice's emitter follows its model as it moves: `AnimBase`'s position setters store the new position plus 1.8
/// in the emitter only where the voice-at-listener byte (+0x1A8) is clear (0x00A5CD85 in 0x00A5CD50, the same test in
/// 0x00A5CDF0).
pub fn voice_follows_model(voice_at_listener: bool) -> bool {
    !voice_at_listener
}

#[cfg(test)]
mod voice_tests {
    use super::*;

    // 0x00A5DAC5: keeping, a voice that still plays refuses the new line; nothing is stopped, whether or not it resolves.
    #[test]
    fn play_voice_0x00a5da60_keeping_a_playing_voice_refuses_the_line() {
        for resolves in [false, true] {
            assert_eq!(
                play_voice(true, true, resolves),
                PlayVoice {
                    stop_previous: false,
                    start: false
                }
            );
        }
    }

    // 0x00A5DB4B..0x00A5DB6F: keeping, with the old voice silent, a resolved event stops the old voice and the event's
    // instances, then becomes the voice.
    #[test]
    fn play_voice_0x00a5da60_keeping_a_silent_voice_stops_it_once_the_line_resolves() {
        assert_eq!(
            play_voice(true, false, true),
            PlayVoice {
                stop_previous: true,
                start: true
            }
        );
    }

    // 0x00A5DB1E: keeping, an event that does not resolve stops nothing and starts nothing.
    #[test]
    fn play_voice_0x00a5da60_keeping_an_unresolved_line_stops_nothing() {
        assert_eq!(
            play_voice(true, false, false),
            PlayVoice {
                stop_previous: false,
                start: false
            }
        );
    }

    // 0x00A5DACC..0x00A5DADD: not keeping, the stops come before the resolve, so they are made whether it resolves or not,
    // and whether the old voice plays (IsPlaying is not asked).
    #[test]
    fn play_voice_0x00a5da60_not_keeping_stops_before_the_resolve() {
        for playing in [false, true] {
            assert_eq!(
                play_voice(false, playing, false),
                PlayVoice {
                    stop_previous: true,
                    start: false
                }
            );
            assert_eq!(
                play_voice(false, playing, true),
                PlayVoice {
                    stop_previous: true,
                    start: true
                }
            );
        }
    }

    // ForScript_StopSound 0x005BA100 of the event's name: another instance of the same event never refuses the line, it is
    // stopped (every instance whose name is the one asked, case and all), and other events are left.
    #[test]
    fn play_voice_0x00a5da60_stops_the_events_other_instances_instead_of_refusing() {
        assert!(play_voice(false, false, true).start);
        assert!(play_voice(true, false, true).stop_previous);
        assert!(stop_sound_matches("bank/VO/1_m", "bank/VO/1_m"));
        assert!(!stop_sound_matches("bank/VO/2_m", "bank/VO/1_m"));
        assert!(!stop_sound_matches("Bank/VO/1_m", "bank/VO/1_m"));
    }

    // 0x00A5DBD7..0x00A5DC20: the emitter is at the listener for a model with the voice-at-listener byte, else at its own
    // position plus (0, 0, 1.8), the double at 0x00AFEBA0.
    #[test]
    fn play_voice_0x00a5da60_places_the_emitter_at_the_listener_or_above_the_model() {
        let (model, listener) = (Vec3::new(1.0, 2.0, 3.0), Vec3::new(7.0, 8.0, 9.0));
        assert_eq!(play_voice_emitter(model, true, listener), listener);
        assert_eq!(
            play_voice_emitter(model, false, listener),
            Vec3::new(1.0, 2.0, 3.0 + VOICE_EMITTER_HEIGHT)
        );
    }

    // 0x00A5DCB2..0x00A5DCDA: a face played answers true without starting the voice; with faceSync it is handed the voice,
    // without it none.
    #[test]
    fn play_voice_0x00a5da60_a_played_face_takes_the_voice_with_face_sync() {
        assert_eq!(play_voice_start(true, true), VoiceStart::Face { voice: true });
        assert_eq!(play_voice_start(true, false), VoiceStart::Face { voice: false });
    }

    // 0x00A5DCF1/0x00A5DCFB: no face played, the voice is started at once, whatever faceSync says.
    #[test]
    fn play_voice_0x00a5da60_with_no_face_the_voice_starts_at_once() {
        assert_eq!(play_voice_start(false, true), VoiceStart::Now);
        assert_eq!(play_voice_start(false, false), VoiceStart::Now);
    }

    // PlayVO 0x00A5DA60 plays the event `<bank>/VO/<strref>_m` of a clip `<bank>/<strref>_m.wav`.
    #[test]
    fn a_clips_voice_event_is_its_banks_vo_group() {
        assert_eq!(
            voice_event_path("bhm100_jowan/36451_m.wav").as_deref(),
            Some("bhm100_jowan/VO/36451_m")
        );
        assert_eq!(voice_event_path("36667_m (tone)"), None);
    }

    // PlayVO 0x00A5DC05: the emitter is 1.8 m above the speaker (the double at 0x00AFEBA0), in the game's z.
    #[test]
    fn a_voices_emitter_sits_1_8_metres_above_its_speaker() {
        assert_eq!(emitter_at(Vec3::new(1.0, 2.0, 3.0)), Vec3::new(1.0, 2.0, 4.8));
    }
}

// --- The ducking (SoundDuck 0x005B6270, SoundManager::UpdateDucking 0x005BD220, MusicController::UpdateDucks 0x005BCCD0) ---
//
// A duck is an order in an event's parameter names, `#duck:<category>,<attack ms>,<hold ms>,<release ms>,<dB>`, taken
// as the event's instance is made; while the event plays its category's gain goes down to 10^(dB/20) over the attack
// (1 - (1 - G)·t/A), holds there while the event plays and for the hold after it stops, then comes back over the
// release (G + (1 - G)·t/R); starting the event again (`SoundDuck::OnStart` 0x005B6240) goes back to the attack from 0
// only from the release or the end: in the attack it goes on, in the hold it holds on from 0. Of several ducks on a
// category the smallest gain wins (0x005C3A80). The host says which sources play (the engine's events by the mode and the
// pause, the music's, the voices'); [`Ducking`] keeps their envelopes by the host's key.

/// One `#duck:` order.
#[derive(Clone, Debug, PartialEq)]
pub struct DuckOrder {
    pub category: String,
    pub attack: f32,
    pub hold: f32,
    pub release: f32,
    pub gain: f32,
}

/// A `#duck:` order of an event's parameter name (`SoundEventInstance::ParseEventParameters` 0x005B9750). The order's rest
/// ([`order_rest`]) before its first comma, its spaces removed (0x005B98BB, 0x005B9922), is the category (the whole rest where
/// it has no comma: `Left` with `Find`'s -1, read as `substr`'s keeping all, INFERRED). Each of the attack, hold and release
/// (+0x24, +0x28, +0x2C) is then the number the rest past the next comma starts with (`ForScript_StringToFloat` 0x004C09D0,
/// [`crate::scripting::strings::wcstod_f32`]) times 0.001 to seconds, and the dB after them (+0x1C) a gain by `Audio::DecibelsToGain`
/// (0x005B6110, [`decibels_to_gain`]); where a comma is missing the rest is kept and read again (`past_comma`), so the last
/// number present stands for those after it. An order with a negative release, hold or attack, or a gain outside 0 to 1, is
/// dropped, not kept on the instance (the tests at 0x005B9B24..0x005B9B50, the record deleted and the project's name logged
/// instead of the `push_back` into +0x78).
///
/// The optional sixth field, the duck's pitch (+0x20, which `SoundDuck::Update` 0x005B6270 ramps and `SetCategory` 0x005C3A80
/// keeps the largest of), is not kept: of the game's events only `audio_categories/CustomDucking/TestDuck` has one, and nothing
/// in the exe plays it (DAOLib dev/AUDIO.md, "What each does"), so no duck the game makes moves a pitch.
pub fn parse_duck_order(name: &str) -> Option<DuckOrder> {
    let rest = order_rest(name, DUCK_PREFIX)?;
    let category = without_spaces(rest.find(',').map_or(rest, |cut| &rest[..cut]));
    let attack_field = past_comma(rest);
    let hold_field = past_comma(attack_field);
    let release_field = past_comma(hold_field);
    let db_field = past_comma(release_field);
    let order = DuckOrder {
        category: category.to_ascii_lowercase(), // empty: every category (0x005C3A90)
        attack: crate::scripting::strings::wcstod_f32(attack_field) * MS_TO_SECONDS,
        hold: crate::scripting::strings::wcstod_f32(hold_field) * MS_TO_SECONDS,
        release: crate::scripting::strings::wcstod_f32(release_field) * MS_TO_SECONDS,
        gain: decibels_to_gain(crate::scripting::strings::wcstod_f32(db_field)),
    };
    let refused = order.release < 0.0 || order.hold < 0.0 || order.attack < 0.0 || order.gain > 1.0 || order.gain < 0.0;
    (!refused).then_some(order)
}

/// The float 0.001 (0x00AE7118) the parse multiplies a duck's attack, hold and release by: milliseconds to seconds.
const MS_TO_SECONDS: f32 = 0.001;

/// A duck's stage (+0x40; the exe's idle stage 0 is not kept: a duck is made and started at once).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DuckStage {
    Attack,
    /// Held at the gain; the hold is counted only once the event has stopped.
    Hold,
    Release,
    /// Released (the exe's stage 4): over until the event starts again.
    Finished,
}

/// An order's envelope (0x005B6270).
#[derive(Clone, Debug)]
pub struct DuckEnvelope {
    pub order: DuckOrder,
    pub stage: DuckStage,
    /// The stage's timer (+0x34).
    t: f32,
    /// The event has stopped (+0x44): set by `SoundDuck::OnStop` (0x005B6230, called from `SoundEventInstance::OnStop`
    /// at 0x005B9295), cleared by `OnStart`.
    stopped: bool,
    /// The gain it gives now (+0x38).
    gain: f32,
}

impl DuckEnvelope {
    pub fn new(order: DuckOrder) -> Self {
        Self {
            order,
            stage: DuckStage::Attack,
            t: 0.0,
            stopped: false,
            gain: 1.0,
        }
    }

    /// `SoundDuck::OnStart` (0x005B6240): the stopped flag is cleared and the timer zeroed unless it is attacking (0x005B624A); a
    /// release or a finished duck goes to the attack (0x005B6254, 0x005B6258, 0x005B625D), a hold stays a hold.
    pub fn on_start(&mut self) {
        self.stopped = false;
        if self.stage != DuckStage::Attack {
            self.t = 0.0;
        }
        self.stage = match self.stage {
            DuckStage::Attack | DuckStage::Release | DuckStage::Finished => DuckStage::Attack,
            DuckStage::Hold => DuckStage::Hold,
        };
    }

    /// Steps it by dt with the event playing or not (not playing: `SoundDuck::OnStop` 0x005B6230 has set the stopped
    /// flag); its gain now, or none once released.
    pub fn step(&mut self, dt: f32, playing: bool) -> Option<f32> {
        if !playing {
            self.stopped = true;
        }
        self.update(dt);
        (self.stage != DuckStage::Finished).then_some(self.gain)
    }

    /// `SoundDuck::Update` (0x005B6270): one step of the stage's timer, at most one change of stage, the timer zeroed by
    /// each; true as the release ends.
    /// - the attack (0x005B6327): gain 1 - (1 - G)·t/A; past the attack (t > A, 0x005B6363) it holds at G from 0;
    /// - the hold (0x005B62EE): its timer runs only once the event has stopped; at the hold (t >= H, 0x005B6311) the
    ///   release begins from 0, the gain still G;
    /// - the release (0x005B628A): gain G + (1 - G)·t/R; past the release (t > R, 0x005B62CF) it is over at gain 1
    ///   (0x005B62D8);
    /// - over: nothing.
    pub fn update(&mut self, dt: f32) -> bool {
        let o = &self.order;
        match self.stage {
            DuckStage::Attack => {
                self.t += dt;
                self.gain = 1.0 - self.t * (1.0 - o.gain) / o.attack;
                if o.attack < self.t {
                    self.stage = DuckStage::Hold;
                    self.gain = o.gain;
                    self.t = 0.0;
                }
                false
            }
            DuckStage::Hold => {
                if self.stopped {
                    self.t += dt;
                    if o.hold <= self.t {
                        self.stage = DuckStage::Release;
                        self.t = 0.0;
                    }
                }
                false
            }
            DuckStage::Release => {
                self.t += dt;
                self.gain = o.gain + self.t * (1.0 - o.gain) / o.release;
                if o.release < self.t {
                    self.stage = DuckStage::Finished;
                    self.gain = 1.0;
                    return true;
                }
                false
            }
            DuckStage::Finished => false,
        }
    }
}

/// The explore music's ducking event (the string at 0x00AFEDB8).
pub const ON_EXPLORE_MUSIC: &str = "audio_categories/ducking/OnExploreMusic";
/// The combat music's ducking event (the string at 0x00AFEE08).
pub const ON_COMBAT_MUSIC: &str = "audio_categories/ducking/OnCombatMusic";
/// The explore track's name (the string at 0x00AFEBD8).
pub const MAIN_TRACK: &str = "main";
/// The combat track's name (the string at 0x00AFED3C).
pub const COMBAT_TRACK: &str = "combat";

/// `SoundEventInstance::GetProjectName` (0x005B6860): the name an instance of an event goes by, which `ForScript_StopSound`
/// compares. It is the path the event was asked by, kept as it was asked (`CContent_FMOD::LoadEvent` 0x005C3390 copies it
/// into the content's +0x1C at 0x005C33DD; 0x005B68A7 copies that out), with what follows its last slash (the string at
/// 0x00AEBF7C, searched from the end: 0x005B68EC, 0x004C0640) replaced by the event's own name as its project holds it
/// (0x005B6904..0x005B6927). A path with no slash past its first character stays whole (`JLE` at 0x005B68F7). So the
/// folders keep the asker's case and the event's name takes the project's.
pub fn get_project_name(asked: &str, event_name: &str) -> String {
    match asked.rfind('/') {
        Some(slash) if slash > 0 => format!("{}{event_name}", &asked[..=slash]),
        _ => asked.to_owned(),
    }
}

/// Whether `ScriptBackend::ForScript_StopSound` (0x005BA100) stops an instance: its name ([`get_project_name`]) equal to
/// the one asked as `std::operator==` compares (0x005BA1A9, `TEST AL,AL` at 0x005BA1B0): the same characters, case and
/// all, so a name differing in case or in its slashes stops nothing. Every instance the manager holds is walked (+0xAC,
/// 0x005BA13B..0x005BA1F4), whoever started it (`SoundEventInstance::Start` puts each that sounds there, 0x005BAE4D), and
/// each that matches is stopped.
pub fn stop_sound_matches(instance: &str, asked: &str) -> bool {
    instance == asked
}

/// The music controller's ducking: the track it last saw sounding (+0x93 whether a theme played, +0x00 its track's name)
/// and the instances of the ducking events playing, each by its own number: the music's own, and the game modes'
/// ([`Ducking::update_ducking`]), which the manager plays and stops the same way.
#[derive(Default, Debug)]
pub struct MusicDucks {
    pub track: Option<String>,
    pub instances: Vec<(u32, &'static str)>,
    next: u32,
    /// The music's options gain the last [`MusicDucks::apply_volume_options`] applied (the manager's +0x66 and +0x70, the
    /// disabled byte and the slider, kept at 0x005BC7BF..0x005BC7D3); none before the first.
    options_gain: Option<f32>,
}

impl MusicDucks {
    /// `SoundManager::ApplyVolumeOptions` (0x005BC2F0), its music block: where the music's option differs from the one last
    /// applied (the slider by `FUCOMPP`, a NaN differing, or the disabled byte: 0x005BC6E1..0x005BC6F0) the controller takes
    /// the new gain, and where the option's dB is -60 or less (the double at 0x00AFEE58, `TEST AH,0x41` at 0x005BC75C;
    /// a disabled music is -60, the float at 0x00AFEBBC) both music ducking events are stopped (`ForScript_StopSound`
    /// 0x005BA100 of `OnCombatMusic`, then `OnExploreMusic`, 0x005BC77E and 0x005BC7AD). The option comes here as its gain
    /// (`DecibelsToGain` 0x005B6110 of that dB, the controller's +0x84), which is 0 exactly where the dB is -60 or less
    /// ([`decibels_to_gain`]'s floor of 0.001), so a silent gain stands for the test; a change between two silent options
    /// stops what is already stopped, as [`MusicDucks::update_ducks`] plays neither while the gain is 0.
    pub fn apply_volume_options(&mut self, music_gain: f32) {
        if self.options_gain == Some(music_gain) {
            return;
        }
        self.options_gain = Some(music_gain);
        if music_gain == 0.0 {
            self.stop_sound(ON_COMBAT_MUSIC);
            self.stop_sound(ON_EXPLORE_MUSIC);
        }
    }

    /// `MusicController::UpdateDucks` (0x005BCCD0): nothing unless the track sounding, or whether one does, has changed
    /// (0x005BCD2F, 0x005BCD3E). Then with `main` sounding `OnExploreMusic` plays and `OnCombatMusic` stops, with `combat`
    /// the other way round, but only while the music's options gain (+0x84) is above 0 (0x005BCD69, 0x005BCDE9): at or
    /// below it neither changes. With another track, or none sounding, both stop. The track is kept either way (0x005BCF19).
    pub fn update_ducks(&mut self, track: Option<&str>, music_gain: f32) {
        if self.track.as_deref() == track {
            return;
        }
        match track {
            Some(MAIN_TRACK) if music_gain > 0.0 => {
                self.play_sound(ON_EXPLORE_MUSIC);
                self.stop_sound(ON_COMBAT_MUSIC);
            }
            Some(COMBAT_TRACK) if music_gain > 0.0 => {
                self.play_sound(ON_COMBAT_MUSIC);
                self.stop_sound(ON_EXPLORE_MUSIC);
            }
            Some(MAIN_TRACK | COMBAT_TRACK) => {}
            _ => {
                self.stop_sound(ON_COMBAT_MUSIC);
                self.stop_sound(ON_EXPLORE_MUSIC);
            }
        }
        self.track = track.map(str::to_owned);
    }

    /// `ForScript_PlaySound` (0x005BC7F0): a new instance every time, with its own ducks, even while another of the event
    /// plays.
    pub fn play_sound(&mut self, path: &'static str) {
        self.instances.push((self.next, path));
        self.next += 1;
    }

    /// `ForScript_StopSound` (0x005BA100): every instance of the event stops ([`stop_sound_matches`]).
    pub fn stop_sound(&mut self, path: &str) {
        self.instances.retain(|&(_, p)| !stop_sound_matches(p, path));
    }

    /// The paths of the instances playing, in the order they were played.
    pub fn playing(&self) -> Vec<&'static str> {
        self.instances.iter().map(|&(_, p)| p).collect()
    }
}

/// The event played through the death mode (the string at 0x00AFEFB0).
pub const ON_DEATH: &str = "audio_categories/ducking/OnDeath";
/// The event played through a conversation and a cutscene, one for both (the string at 0x00AFEFF8).
pub const ON_CUTSCENE: &str = "audio_categories/ducking/OnCutscene";
/// The event played through a load (the string at 0x00AFEF60).
pub const ON_GAME_LOADING: &str = "audio_categories/ducking/OnGameLoading";
/// The pause's ducking event (`CClientExoApp::SetPaused` 0x005D6740, the string at 0x00B004E0; [`Ducking::set_paused`]).
pub const ON_GAME_PAUSE: &str = "audio_categories/ducking/OnGamePause";
/// The event a movie plays as it is asked for (the string at 0x00B11538, `ForScript_PlayMovie` 0x006DC680's PUSH at 0x006DC6D5).
pub const ON_MOVIE: &str = "audio_categories/ducking/OnMovie";

/// The ducks running, by their source (the host's key: an instance of the manager's ducking events by its number, a
/// voice), each with its envelopes.
#[derive(Debug)]
pub struct Ducking<K> {
    running: std::collections::HashMap<K, (bool, Vec<DuckEnvelope>)>,
    pub music: MusicDucks,
    /// The mode `update_ducking` last ran with (+0x60, the manager's mode before this frame's: 0x005BD8C5); before any, the
    /// mode the mixer's own starts at.
    last_mode: GameMode,
    /// The game's pause flag (`CClientExoApp` +0xD8) as [`Ducking::set_paused`] last saw it: the host's world keeps the flag
    /// itself, and its change is what the sounds are made at.
    game_paused: bool,
}

impl<K> Default for Ducking<K> {
    fn default() -> Self {
        Self {
            running: std::collections::HashMap::new(),
            music: MusicDucks::default(),
            last_mode: GameMode::default(),
            game_paused: false,
        }
    }
}

impl<K: Eq + std::hash::Hash + Clone> Ducking<K> {
    /// `SoundManager::UpdateDucking` (0x005BD220), with the frame's mode (+0x5C), the music's track sounding and its options
    /// gain. Only as the mode changes from the last frame's (+0x60, 0x005BD265):
    /// - the mode entered plays its event (the table at 0x005BD618): `OnDeath` for death (2, 0x005BD30D), `OnCutscene` for a
    ///   conversation (4) unless it comes from a cutscene (0x005BD286) and for a cutscene (5) unless it comes from a
    ///   conversation (0x005BD2CB), `OnGameLoading` for a load (9, 0x005BD33E); no other mode has one;
    /// - then the mode left stops its own (the table at 0x005BD638): `OnDeath` (0x005BD3FF), `OnCutscene` unless the other
    ///   of the two is entered (0x005BD39C, 0x005BD3CF), `OnGameLoading` (0x005BD433).
    ///
    /// A play is a new instance with its own ducks (`ForScript_PlaySound` 0x005BC7F0), a stop ends every instance of the
    /// event (`ForScript_StopSound` 0x005BA100), whose ducks then hold and release on their own. Then, every frame, the
    /// music's ducks ([`MusicDucks::update_ducks`], 0x005BD481). The rest of the frame is [`Ducking::step`].
    ///
    /// Left: the `CategoryDucking` events (0x005BD486..0x005BD52C), each of the map at +0xF4 started while its count is
    /// above 0 and stopped otherwise. The map is filled by 0x005BCF60 (called from `SoundManager::Initialize` at
    /// 0x005BD79A), which is outside this port, and nothing here holds that map or a category's count of instances.
    pub fn update_ducking(&mut self, mode: GameMode, track: Option<&str>, music_gain: f32) {
        let last = std::mem::replace(&mut self.last_mode, mode);
        if last != mode {
            let entered = match mode {
                GameMode::Dead => Some(ON_DEATH),
                GameMode::Dialog if last != GameMode::Cutscene => Some(ON_CUTSCENE),
                GameMode::Cutscene if last != GameMode::Dialog => Some(ON_CUTSCENE),
                GameMode::Loading => Some(ON_GAME_LOADING),
                _ => None,
            };
            if let Some(path) = entered {
                self.music.play_sound(path);
            }
            let left = match last {
                GameMode::Dead => Some(ON_DEATH),
                GameMode::Dialog if mode != GameMode::Cutscene => Some(ON_CUTSCENE),
                GameMode::Cutscene if mode != GameMode::Dialog => Some(ON_CUTSCENE),
                GameMode::Loading => Some(ON_GAME_LOADING),
                _ => None,
            };
            if let Some(path) = left {
                self.music.stop_sound(path);
            }
        }
        self.music.update_ducks(track, music_gain);
    }

    /// `CClientExoApp::SetPaused` (0x005D6740), what it does to the sound once the pause is let (the flag itself, the
    /// training mode's refusal and the clocks are [`crate::world::World::set_paused`]'s): given the game's flag and the mode it is
    /// in, nothing where the flag is as it was (0x005D677A). The sounds are made at the change, not held by the state:
    /// - a pause in explore, combat, death, a conversation or a cutscene (modes 0, 1, 2, 4, 5: 0x005D67FC..0x005D6812) plays
    ///   `OnGamePause` (`ForScript_PlaySound` at 0x005D683C: a new instance with its own ducks, as the modes' events are
    ///   played by [`Ducking::update_ducking`]), and in the GUI mode (3, 0x005D684E) holds the speech categories; in any
    ///   other mode it does neither;
    /// - an unpause, whatever the mode then is, stops every instance of `OnGamePause` (`ForScript_StopSound` at
    ///   0x005D691D) and lets the speech go.
    ///
    /// So a pause held into another mode (a screen opened over the player's pause, whose own `SetPaused(1)` changes
    /// nothing) keeps its duck until the unpause, and one begun in a screen starts none on the way back. The answer is the
    /// categories and the flag for the host to give `SoundManager::SetCategoryPaused` ([`set_paused_categories`]).
    ///
    /// Left: the `UserPaused` attribute (+0xE8, set to byPlayer at 0x005D69FA), which only a binding reads, and the
    /// paused ticks (+0xF8 and +0xFC, 0x005D6A07 and 0x005D6A1D), which only the shutdown telemetry (0x005D5640) reads.
    pub fn set_paused(&mut self, paused: bool, mode: GameMode) -> Option<(&'static [&'static str], bool)> {
        if self.game_paused == paused {
            return None;
        }
        self.game_paused = paused;
        if !paused {
            self.music.stop_sound(ON_GAME_PAUSE);
        } else if matches!(
            mode,
            GameMode::Explore | GameMode::Combat | GameMode::Dead | GameMode::Dialog | GameMode::Cutscene
        ) {
            self.music.play_sound(ON_GAME_PAUSE);
        }
        set_paused_categories(paused, mode)
    }

    /// Whether the source has ducks (playing, or released and kept for its next start).
    pub fn is_running(&self, source: &K) -> bool {
        self.running.contains_key(source)
    }

    /// Whether the source's event was playing at the last step.
    pub fn is_playing(&self, source: &K) -> bool {
        self.running.get(source).is_some_and(|(playing, _)| *playing)
    }

    /// A source started (again): its orders from its event, the attack from 0 (0x005B9170 → 0x005B6240). A duck the event
    /// already made is restarted by `OnStart`; else the orders are made as the instance is (`orders`, asked only then).
    /// How many envelopes it has.
    pub fn start(&mut self, source: K, orders: impl FnOnce() -> Vec<DuckOrder>) -> usize {
        let envelopes: Vec<DuckEnvelope> = match self.running.remove(&source) {
            Some((_, mut old)) if !old.is_empty() => {
                old.iter_mut().for_each(DuckEnvelope::on_start);
                old
            }
            _ => orders().into_iter().map(DuckEnvelope::new).collect(),
        };
        let count = envelopes.len();
        self.running.insert(source, (true, envelopes));
        count
    }

    /// The end of `SoundManager::UpdateDucking` (0x005BD52E..0x005BD5D2): every category's duck back to 1 (`SetCategory` of
    /// the empty name with gain 1, 0x005BD56C), then each instance's ducks updated by dt
    /// (`SoundEventInstance::UpdateDucks` 0x005B90E0, called at 0x005BD5C8), the sources in `on` playing and the others
    /// stopped; each duck's gain stored by [`set_category`] (0x005C3A80): of several ducks on a category the smallest gain
    /// wins. The frame's gains by category.
    ///
    /// Left: the order the instances are walked in (the manager's vector at +0xAC), and whether a finished duck still
    /// stores its gain of 1. Neither changes what named ducks give, as the smaller gain stands whatever the order; they
    /// would decide the frame only for a duck with no category name, which writes over the others. That is
    /// `SoundEventInstance::UpdateDucks` (0x005B90E0), whose code is not in the facts store: here the sources are walked
    /// in no kept order and a finished duck stores nothing.
    pub fn step(&mut self, on: &[K], dt: f32) -> std::collections::HashMap<String, f32> {
        let mut gains: std::collections::HashMap<String, f32> = std::collections::HashMap::new();
        set_category(&mut gains, ALL_CATEGORIES, 1.0); // 0x005BD56C
        self.running.retain(|source, (playing, envelopes)| {
            *playing = on.contains(source);
            let still = *playing;
            // A released duck stays (its stage 4) for the event's next start to revive.
            for e in envelopes.iter_mut() {
                if let Some(g) = e.step(dt, still) {
                    set_category(&mut gains, &e.order.category, g);
                }
            }
            still || envelopes.iter().any(|e| e.stage != DuckStage::Finished)
        });
        gains
    }
}

#[cfg(test)]
mod ducking_tests {
    use super::*;

    #[test]
    fn an_order_reads_as_the_engine_parses_it() {
        let o = parse_duck_order("#duck:music, 1000,0,2000,-6").unwrap();
        assert_eq!(o.category, "music");
        assert!((o.attack - 1.0).abs() < 1e-6 && o.hold == 0.0 && (o.release - 2.0).abs() < 1e-6);
        assert!((o.gain - 0.501_187).abs() < 1e-4);
        assert_eq!(parse_duck_order("#duck:ambient,500,0,1000,-60").unwrap().gain, 0.0);
        assert_eq!(parse_duck_order("#duck:ambient,500,0,1000,0").unwrap().gain, 1.0);
        // A positive dB is capped at 1 by DecibelsToGain (0x005B6110): a duck never boosts.
        assert_eq!(parse_duck_order("#duck:ambient,500,0,1000,6").unwrap().gain, 1.0);
        assert!(parse_duck_order("#music:bhm_mage_end").is_none());
    }

    /// `ParseEventParameters` 0x005B9750: a negative release (0x005B9B26), hold (0x005B9B30) or attack (0x005B9B3A) drops the
    /// order instead of keeping it on the instance; zero is kept. The optional sixth field (the pitch) changes nothing kept.
    #[test]
    fn an_order_with_a_negative_time_is_dropped() {
        assert!(parse_duck_order("#duck:music,500,0,-1,-6").is_none(), "release");
        assert!(parse_duck_order("#duck:music,500,-1,500,-6").is_none(), "hold");
        assert!(parse_duck_order("#duck:music,-1,0,500,-6").is_none(), "attack");
        assert!(parse_duck_order("#duck:music,0,0,0,-6").is_some());
        assert_eq!(
            parse_duck_order("#duck:footsteps,1,1,1,-20,-0.2"),
            parse_duck_order("#duck:footsteps,1,1,1,-20")
        );
    }

    /// 0x005B98A4..0x005B9922: the category is the rest before the first comma with its spaces removed; other blanks stay.
    #[test]
    fn a_duck_category_is_the_rest_before_the_first_comma_without_spaces() {
        assert_eq!(parse_duck_order("#duck: mu sic ,1,1,1,-6").unwrap().category, "music");
        assert_eq!(parse_duck_order("#duck:\tmusic,1,1,1,-6").unwrap().category, "\tmusic");
        assert_eq!(parse_duck_order("#duck:,1,1,1,-6").unwrap().category, ALL_CATEGORIES);
        assert_eq!(parse_duck_order("x#duck:music,1,1,1,-6").unwrap().category, ":music");
    }

    /// 0x005B997B, 0x005B99E1, 0x005B9A47: each time is the number its field starts with (`wcstod`: blanks skipped, junk
    /// after it ignored, 0 for none) times 0.001 (0x00AE7118).
    #[test]
    fn a_duck_time_is_the_number_its_field_starts_with_in_thousandths() {
        let o = parse_duck_order("#duck:music,  500ms,x,1e3 ,-6").unwrap();
        assert_eq!(o.attack, 500.0 * MS_TO_SECONDS);
        assert_eq!(o.hold, 0.0);
        assert_eq!(o.release, 1000.0 * MS_TO_SECONDS);
    }

    /// 0x005B9AB8: the field after the release is a dB, given as a gain by `DecibelsToGain`; junk after the number is ignored.
    #[test]
    fn a_duck_gain_is_its_db_field_through_decibels_to_gain() {
        assert_eq!(
            parse_duck_order("#duck:music,1,1,1,-12 x").unwrap().gain,
            decibels_to_gain(-12.0)
        );
        assert_eq!(
            parse_duck_order("#duck:music,1,1,1,").unwrap().gain,
            decibels_to_gain(0.0)
        );
    }

    /// 0x005B9994: a missing comma keeps the rest, which is read again: the last number present fills the fields after it.
    #[test]
    fn a_missing_duck_field_reads_the_last_number_again() {
        let o = parse_duck_order("#duck:music,500,250").unwrap();
        assert_eq!(o.attack, 500.0 * MS_TO_SECONDS);
        assert_eq!(o.hold, 250.0 * MS_TO_SECONDS);
        assert_eq!(o.release, 250.0 * MS_TO_SECONDS);
        assert_eq!(o.gain, decibels_to_gain(250.0));
        // No comma at all: the category is the whole rest and every field reads it, which starts with no number.
        let bare = parse_duck_order("#duck:music").unwrap();
        assert_eq!(bare.category, "music");
        assert_eq!((bare.attack, bare.hold, bare.release), (0.0, 0.0, 0.0));
        assert_eq!(bare.gain, decibels_to_gain(0.0));
        // A negative number repeated into the later fields drops the order (0x005B9B26).
        assert!(parse_duck_order("#duck:music,-5").is_none());
    }

    /// An envelope of attack A, hold H, release R (seconds) down to gain G.
    fn envelope(attack: f32, hold: f32, release: f32, gain: f32) -> DuckEnvelope {
        DuckEnvelope::new(DuckOrder {
            category: "music".into(),
            attack,
            hold,
            release,
            gain,
        })
    }

    /// An envelope taken to its release's start (timer 0) by its own updates.
    fn released(attack: f32, hold: f32, release: f32, gain: f32) -> DuckEnvelope {
        let mut e = envelope(attack, hold, release, gain);
        e.step(attack + 1.0, false);
        e.step(hold + 1.0, false);
        assert_eq!((e.stage, e.t), (DuckStage::Release, 0.0));
        e
    }

    // 0x005B6327..0x005B634D: t += dt, gain = 1 - t·(1 - G)/A.
    #[test]
    fn the_attack_lowers_the_gain_from_1_by_its_timer() {
        let mut e = envelope(1.0, 0.5, 2.0, 0.5);
        assert_eq!(e.step(0.25, true), Some(0.875));
        assert_eq!(e.step(0.25, true), Some(0.75));
        assert_eq!((e.stage, e.t), (DuckStage::Attack, 0.5));
    }

    // 0x005B635F..0x005B6366: the attack ends only when the timer is strictly past it.
    #[test]
    fn the_attack_ends_only_strictly_past_its_length() {
        let mut e = envelope(1.0, 0.5, 2.0, 0.5);
        assert_eq!(e.step(1.0, true), Some(0.5));
        assert_eq!((e.stage, e.t), (DuckStage::Attack, 1.0));
        e.step(0.25, true);
        assert_eq!(e.stage, DuckStage::Hold);
    }

    // 0x005B6368..0x005B6380: into the hold at exactly G, the timer zeroed, nothing carried over, no further stage.
    #[test]
    fn the_attack_ends_into_the_hold_at_the_gain_from_0() {
        let mut e = envelope(1.0, 0.0, 2.0, 0.5);
        e.stopped = true;
        // Far past the attack and a zero hold: still only the hold on this update.
        assert!(!e.update(5.0));
        assert_eq!((e.stage, e.t, e.gain), (DuckStage::Hold, 0.0, 0.5));
    }

    // 0x005B62EE..0x005B62F2: with the stopped flag clear the hold does nothing.
    #[test]
    fn the_hold_waits_while_the_event_plays() {
        let mut e = envelope(1.0, 0.5, 2.0, 0.5);
        e.step(2.0, true);
        for _ in 0..4 {
            assert_eq!(e.step(10.0, true), Some(0.5));
        }
        assert_eq!((e.stage, e.t), (DuckStage::Hold, 0.0));
    }

    // 0x005B62F8..0x005B6322: stopped, the hold counts; at t >= H (equality too) the release begins from 0, gain still G.
    #[test]
    fn the_hold_counts_once_stopped_and_releases_at_its_length() {
        let mut e = envelope(1.0, 0.5, 2.0, 0.5);
        e.step(2.0, true);
        assert_eq!(e.step(0.25, false), Some(0.5));
        assert_eq!((e.stage, e.t), (DuckStage::Hold, 0.25));
        assert_eq!(e.step(0.25, false), Some(0.5));
        assert_eq!((e.stage, e.t), (DuckStage::Release, 0.0));
    }

    // 0x005B6327 reads no stopped flag: a stop in the attack lets it end, then the hold counts from 0.
    #[test]
    fn a_stop_in_the_attack_does_not_cut_it_short() {
        let mut e = envelope(1.0, 0.5, 2.0, 0.5);
        assert_eq!(e.step(0.5, false), Some(0.75));
        assert_eq!(e.stage, DuckStage::Attack);
        assert_eq!(e.step(0.75, false), Some(0.5));
        assert_eq!((e.stage, e.t), (DuckStage::Hold, 0.0));
        e.step(0.25, false);
        assert_eq!((e.stage, e.t), (DuckStage::Hold, 0.25));
        e.step(0.25, false);
        assert_eq!(e.stage, DuckStage::Release);
    }

    // 0x005B628A..0x005B62B5: t += dt, gain = G + t·(1 - G)/R.
    #[test]
    fn the_release_raises_the_gain_from_g_by_its_timer() {
        let mut e = released(1.0, 0.5, 2.0, 0.5);
        assert_eq!(e.step(0.5, false), Some(0.625));
        assert_eq!(e.step(1.0, false), Some(0.875));
        assert_eq!((e.stage, e.t), (DuckStage::Release, 1.5));
    }

    // 0x005B62C5..0x005B62EB: over only strictly past the release, at gain 1, and that update alone returns true.
    #[test]
    fn the_release_ends_strictly_past_its_length_at_gain_1_returning_true() {
        let mut e = released(1.0, 0.5, 2.0, 0.5);
        assert!(!e.update(2.0));
        assert_eq!((e.stage, e.gain), (DuckStage::Release, 1.0));
        assert!(e.update(0.25));
        assert_eq!((e.stage, e.gain), (DuckStage::Finished, 1.0));
        assert_eq!(e.step(0.0, false), None);
    }

    // 0x005B6322, 0x005B6380: the attack's and the hold's ends, and every other update, return false.
    #[test]
    fn only_the_release_end_returns_true() {
        let mut e = envelope(1.0, 0.5, 2.0, 0.5);
        e.stopped = true;
        assert!(!e.update(0.5));
        assert!(!e.update(1.0)); // into the hold
        assert_eq!(e.stage, DuckStage::Hold);
        assert!(!e.update(0.25));
        assert!(!e.update(0.25)); // into the release
        assert_eq!(e.stage, DuckStage::Release);
        assert!(!e.update(1.0));
        assert!(e.update(1.5));
    }

    // 0x005B6284 → 0x005B6380: a finished duck does nothing.
    #[test]
    fn a_finished_duck_does_nothing() {
        let mut e = released(1.0, 0.5, 2.0, 0.5);
        assert!(e.update(3.0));
        let t = e.t;
        for _ in 0..3 {
            assert!(!e.update(5.0));
            assert_eq!((e.stage, e.t, e.gain), (DuckStage::Finished, t, 1.0));
            assert_eq!(e.step(5.0, false), None);
        }
    }

    // 0x005B6363 (t > A), 0x005B6311 (t >= H), 0x005B62CF (t > R) with zero lengths.
    #[test]
    fn zero_lengths_pass_on_the_next_update() {
        let mut e = envelope(0.0, 0.0, 0.0, 0.5);
        assert_eq!(e.step(0.01, true), Some(0.5));
        assert_eq!(e.stage, DuckStage::Hold);
        // A zero hold: the stopped update with dt 0 starts the release.
        assert_eq!(e.step(0.0, false), Some(0.5));
        assert_eq!(e.stage, DuckStage::Release);
        assert!(e.update(0.01));
        assert_eq!(e.stage, DuckStage::Finished);
    }

    // OnStart 0x005B6240 then Update: from the release or the end the attack runs again from 0.
    #[test]
    fn a_restart_from_the_release_attacks_again_from_1() {
        let mut e = released(1.0, 0.5, 2.0, 0.5);
        e.step(1.0, false);
        e.on_start();
        assert_eq!(e.step(0.5, true), Some(0.75));
        assert_eq!((e.stage, e.t, e.stopped), (DuckStage::Attack, 0.5, false));
        // Finished, then started: the same.
        let mut e = released(1.0, 0.5, 2.0, 0.5);
        e.step(3.0, false);
        assert_eq!(e.stage, DuckStage::Finished);
        e.on_start();
        assert_eq!(e.step(0.5, true), Some(0.75));
    }

    // SoundDuck::OnStart 0x005B6246: the stopped flag is cleared in every stage.
    #[test]
    fn a_start_clears_the_stopped_flag_in_every_stage() {
        // Attack.
        let mut e = envelope(1.0, 0.5, 2.0, 0.5);
        e.step(0.25, false);
        assert!(e.stage == DuckStage::Attack && e.stopped);
        e.on_start();
        assert!(!e.stopped);
        // Hold.
        let mut e = envelope(1.0, 0.5, 2.0, 0.5);
        e.step(2.0, false);
        assert!(e.stage == DuckStage::Hold && e.stopped);
        e.on_start();
        assert!(!e.stopped);
        // Release.
        let mut e = released(1.0, 0.5, 2.0, 0.5);
        assert!(e.stopped);
        e.on_start();
        assert!(!e.stopped);
        // Finished.
        let mut e = released(1.0, 0.5, 2.0, 0.5);
        e.step(3.0, false);
        assert!(e.stage == DuckStage::Finished && e.stopped);
        e.on_start();
        assert!(!e.stopped);
    }

    // SoundDuck::OnStart 0x005B624A: in the attack the timer is kept and the stage stays the attack.
    #[test]
    fn a_start_in_the_attack_keeps_its_timer_and_goes_on() {
        let mut e = envelope(1.0, 0.5, 2.0, 0.5);
        e.step(0.5, true);
        e.on_start();
        assert_eq!((e.stage, e.t), (DuckStage::Attack, 0.5));
        assert_eq!(e.step(0.25, true), Some(0.625));
    }

    // SoundDuck::OnStart 0x005B624C, 0x005B6251..0x005B625D: in the hold the timer is zeroed and it stays held.
    #[test]
    fn a_start_in_the_hold_zeroes_its_timer_and_holds() {
        let mut e = envelope(1.0, 0.5, 2.0, 0.5);
        e.step(2.0, true);
        e.step(0.25, false);
        assert_eq!((e.stage, e.t), (DuckStage::Hold, 0.25));
        e.on_start();
        assert_eq!((e.stage, e.t), (DuckStage::Hold, 0.0));
        // Held at the gain while the event plays, the stopped flag cleared.
        assert_eq!(e.step(10.0, true), Some(0.5));
        assert_eq!((e.stage, e.t), (DuckStage::Hold, 0.0));
    }

    // SoundDuck::OnStart 0x005B624C, 0x005B6254 → 0x005B625F: a release is zeroed and goes to the attack.
    #[test]
    fn a_start_in_the_release_zeroes_its_timer_and_attacks() {
        let mut e = released(1.0, 0.5, 2.0, 0.5);
        e.step(1.0, false);
        assert_eq!((e.stage, e.t), (DuckStage::Release, 1.0));
        e.on_start();
        assert_eq!((e.stage, e.t), (DuckStage::Attack, 0.0));
    }

    // SoundDuck::OnStart 0x005B624C, 0x005B625D → 0x005B625F: a finished duck is zeroed and goes to the attack.
    #[test]
    fn a_start_when_finished_zeroes_its_timer_and_attacks() {
        let mut e = released(1.0, 0.5, 2.0, 0.5);
        e.step(3.0, false);
        assert_eq!(e.stage, DuckStage::Finished);
        assert_ne!(e.t, 0.0);
        e.on_start();
        assert_eq!((e.stage, e.t), (DuckStage::Attack, 0.0));
    }

    /// The music's ducks after these updates, from none sounding.
    fn music_after(updates: &[(Option<&str>, f32)]) -> MusicDucks {
        let mut m = MusicDucks::default();
        for &(track, gain) in updates {
            m.update_ducks(track, gain);
        }
        m
    }

    // 0x005BCD2F..0x005BCD45 → 0x005BCF12: no change of the track, nothing played or stopped, whatever the gain.
    #[test]
    fn an_unchanged_track_plays_and_stops_nothing() {
        let mut m = music_after(&[(Some(MAIN_TRACK), 1.0)]);
        let before = m.instances.clone();
        m.update_ducks(Some(MAIN_TRACK), 1.0);
        m.update_ducks(Some(MAIN_TRACK), 0.0);
        assert_eq!(m.instances, before);
        // Nothing sounding, staying so: nothing.
        let mut m = MusicDucks::default();
        m.update_ducks(None, 1.0);
        assert!(m.playing().is_empty());
    }

    // 0x005BCD4B..0x005BCDC6, 0x005BCE91: to `main` with the gain above 0, explore plays and combat stops.
    #[test]
    fn main_plays_the_explore_duck_and_stops_the_combat_one() {
        let m = music_after(&[(Some(COMBAT_TRACK), 1.0), (Some(MAIN_TRACK), 0.5)]);
        assert_eq!(m.playing(), vec![ON_EXPLORE_MUSIC]);
    }

    // 0x005BCDCB..0x005BCE46, 0x005BCE91: to `combat` with the gain above 0, combat plays and explore stops.
    #[test]
    fn combat_plays_the_combat_duck_and_stops_the_explore_one() {
        let m = music_after(&[(Some(MAIN_TRACK), 1.0), (Some(COMBAT_TRACK), 0.5)]);
        assert_eq!(m.playing(), vec![ON_COMBAT_MUSIC]);
    }

    // 0x005BCD74, 0x005BCDF4 → 0x005BCEAA: at a gain at or below 0 neither changes; what was on stays on.
    #[test]
    fn at_no_music_gain_main_or_combat_changes_neither() {
        let m = music_after(&[(Some(MAIN_TRACK), 1.0), (Some(COMBAT_TRACK), 0.0)]);
        assert_eq!(m.playing(), vec![ON_EXPLORE_MUSIC]);
        let m = music_after(&[(Some(COMBAT_TRACK), 1.0), (Some(MAIN_TRACK), -1.0)]);
        assert_eq!(m.playing(), vec![ON_COMBAT_MUSIC]);
        let m = music_after(&[(Some(MAIN_TRACK), 0.0)]);
        assert!(m.playing().is_empty());
    }

    // 0x005BCF19, 0x005BCF26: the track is kept even when the gain held the events; a later gain starts nothing.
    #[test]
    fn the_track_is_kept_so_a_later_gain_starts_no_duck() {
        let m = music_after(&[(Some(MAIN_TRACK), 0.0), (Some(MAIN_TRACK), 1.0)]);
        assert_eq!(m.track.as_deref(), Some(MAIN_TRACK));
        assert!(m.playing().is_empty());
    }

    // 0x005BCE48..0x005BCEA5: another track sounding stops both.
    #[test]
    fn another_track_stops_both() {
        let m = music_after(&[(Some(MAIN_TRACK), 1.0), (Some("bhm_jowan_mage"), 1.0)]);
        assert!(m.playing().is_empty());
        let m = music_after(&[(Some(COMBAT_TRACK), 1.0), (Some("bhm_jowan_mage"), 0.0)]);
        assert!(m.playing().is_empty());
    }

    // 0x005BCD61, 0x005BCDE1 → 0x005BCEB0: the theme no longer sounding stops both, whatever the gain.
    #[test]
    fn the_theme_stopping_stops_both() {
        let m = music_after(&[(Some(MAIN_TRACK), 1.0), (None, 1.0)]);
        assert!(m.playing().is_empty());
        let m = music_after(&[(Some(COMBAT_TRACK), 1.0), (None, 0.0)]);
        assert!(m.playing().is_empty());
        assert_eq!(m.track, None);
    }

    // std::operator== 0x004C0E10 against 0x00AFEBD8 and 0x00AFED3C: exact, case and all.
    #[test]
    fn the_track_names_are_compared_exactly() {
        let m = music_after(&[(Some(MAIN_TRACK), 1.0), (Some("Main"), 1.0)]);
        assert!(m.playing().is_empty());
        let m = music_after(&[(Some("COMBAT"), 1.0)]);
        assert!(m.playing().is_empty());
    }

    // ForScript_PlaySound 0x005BC7F0 makes a new instance (its ducks fresh, 0x005BA530, 0x005BAC80) at each change.
    #[test]
    fn each_switch_plays_a_new_instance() {
        let mut m = music_after(&[(Some(MAIN_TRACK), 1.0)]);
        let first = m.instances.clone();
        m.update_ducks(Some(COMBAT_TRACK), 1.0);
        m.update_ducks(Some(MAIN_TRACK), 1.0);
        assert_eq!(m.playing(), vec![ON_EXPLORE_MUSIC]);
        assert_ne!(m.instances, first);
    }

    // A replay while the event still plays adds a second instance; ForScript_StopSound 0x005BA100 stops every one.
    #[test]
    fn a_replay_while_playing_adds_an_instance_and_a_stop_ends_all() {
        let mut m = music_after(&[
            (Some(MAIN_TRACK), 1.0),
            (Some(COMBAT_TRACK), 0.0),
            (Some(MAIN_TRACK), 1.0),
        ]);
        assert_eq!(m.playing(), vec![ON_EXPLORE_MUSIC, ON_EXPLORE_MUSIC]);
        assert_ne!(m.instances[0].0, m.instances[1].0);
        m.update_ducks(None, 1.0);
        assert!(m.playing().is_empty());
    }

    // ForScript_StopSound 0x005BA160..0x005BA1F4: the walk covers every instance held, each that matches stopped
    // (0x005BA1D9), so every instance of the event ends, not the first alone, and the others play on (the JZ at 0x005BA1B0).
    #[test]
    fn stop_sound_ends_every_instance_of_the_event_and_leaves_the_others() {
        let mut m = MusicDucks::default();
        m.play_sound(ON_EXPLORE_MUSIC);
        m.play_sound(ON_COMBAT_MUSIC);
        m.play_sound(ON_EXPLORE_MUSIC);
        m.stop_sound(ON_EXPLORE_MUSIC);
        assert_eq!(m.playing(), vec![ON_COMBAT_MUSIC]);
    }

    // 0x005BA1A9 and 0x005BA1B0: `std::operator==`, the same characters case and all.
    #[test]
    fn stop_sound_matches_a_name_exactly_and_not_another_case() {
        assert!(stop_sound_matches(ON_DEATH, ON_DEATH));
        assert!(!stop_sound_matches(ON_DEATH, &ON_DEATH.to_ascii_lowercase()));
        assert!(!stop_sound_matches(ON_DEATH, &ON_DEATH.replace('/', "\\")));
        assert!(!stop_sound_matches(ON_DEATH, ON_CUTSCENE));
        let mut m = MusicDucks::default();
        m.play_sound(ON_DEATH);
        m.stop_sound(&ON_DEATH.to_ascii_uppercase());
        assert_eq!(m.playing(), vec![ON_DEATH], "a name in another case stops nothing");
    }

    // 0x005BA158: no instance held, or none of the name, and the walk does nothing.
    #[test]
    fn stop_sound_with_nothing_of_the_name_changes_nothing() {
        let mut m = MusicDucks::default();
        m.stop_sound(ON_DEATH);
        assert!(m.playing().is_empty());
        m.play_sound(ON_CUTSCENE);
        m.stop_sound(ON_DEATH);
        assert_eq!(m.playing(), vec![ON_CUTSCENE]);
    }

    // GetProjectName 0x005B6860, which 0x005BA19B compares: the path as it was asked (the content's +0x1C, 0x005C33DD) up to
    // its last slash, then the event's own name as its project holds it (0x005B6904..0x005B6927).
    #[test]
    fn an_instances_name_keeps_the_asked_folders_and_takes_the_projects_event_name() {
        assert_eq!(get_project_name("GLO_GUI/Gui/click", "Click"), "GLO_GUI/Gui/Click");
        assert_eq!(get_project_name("glo_gui/gui/click", "click"), "glo_gui/gui/click");
        // So the string an event was played by stops it whatever the case of its folders, and a last segment in another
        // case than the project's does not.
        assert!(stop_sound_matches(
            &get_project_name("GLO_GUI/gui/click", "click"),
            "GLO_GUI/gui/click"
        ));
        assert!(!stop_sound_matches(
            &get_project_name("GLO_GUI/gui/click", "click"),
            "glo_gui/gui/click"
        ));
        assert!(!stop_sound_matches(
            &get_project_name("glo_gui/gui/CLICK", "click"),
            "glo_gui/gui/CLICK"
        ));
    }

    // 0x005B68F7 (`JLE`): only a slash past the first character splits the path; with none the asked path is the name whole.
    #[test]
    fn an_instances_name_with_no_slash_past_its_start_is_the_asked_path_whole() {
        assert_eq!(get_project_name("click", "Click"), "click");
        assert_eq!(get_project_name("/click", "Click"), "/click");
        assert_eq!(get_project_name("a\\b\\click", "Click"), "a\\b\\click");
        assert_eq!(get_project_name("a/", "Click"), "a/Click");
    }

    /// A test's source: a music instance by its number and path.
    type Source = (u32, &'static str);

    /// The ducking after these modes, one frame each, no music sounding.
    fn ducking_after(modes: &[GameMode]) -> Ducking<Source> {
        let mut d = Ducking::default();
        for &mode in modes {
            d.update_ducking(mode, None, 1.0);
        }
        d
    }

    // 0x005BD265: the mode unchanged plays and stops nothing; the instance playing stays the same one.
    #[test]
    fn an_unchanged_mode_plays_and_stops_nothing() {
        let mut d = ducking_after(&[GameMode::Dead]);
        let before = d.music.instances.clone();
        assert_eq!(d.music.playing(), vec![ON_DEATH]);
        d.update_ducking(GameMode::Dead, None, 1.0);
        d.update_ducking(GameMode::Dead, None, 1.0);
        assert_eq!(d.music.instances, before);
        let mut d = ducking_after(&[GameMode::Combat, GameMode::Combat]);
        assert!(d.music.playing().is_empty());
        d.update_ducking(GameMode::Combat, None, 1.0);
        assert!(d.music.playing().is_empty());
    }

    // 0x005BD30D plays OnDeath entering mode 2, 0x005BD3FF stops it leaving.
    #[test]
    fn death_plays_on_death_and_leaving_it_stops_it() {
        let mut d = ducking_after(&[GameMode::Combat, GameMode::Dead]);
        assert_eq!(d.music.playing(), vec![ON_DEATH]);
        d.update_ducking(GameMode::Explore, None, 1.0);
        assert!(d.music.playing().is_empty());
    }

    // 0x005BD286, 0x005BD2CB play OnCutscene entering 4 or 5; 0x005BD39C, 0x005BD3CF stop it leaving them.
    #[test]
    fn a_conversation_or_a_cutscene_plays_on_cutscene_and_leaving_stops_it() {
        for mode in [GameMode::Dialog, GameMode::Cutscene] {
            let mut d = ducking_after(&[mode]);
            assert_eq!(d.music.playing(), vec![ON_CUTSCENE], "{mode:?}");
            d.update_ducking(GameMode::Explore, None, 1.0);
            assert!(d.music.playing().is_empty(), "{mode:?}");
        }
    }

    // 0x005BD288, 0x005BD2CD, 0x005BD39F, 0x005BD3D2: between a conversation and a cutscene OnCutscene is neither played nor
    // stopped: the same instance runs on, either way.
    #[test]
    fn on_cutscene_runs_on_between_a_conversation_and_a_cutscene() {
        let mut d = ducking_after(&[GameMode::Dialog]);
        let first = d.music.instances.clone();
        d.update_ducking(GameMode::Cutscene, None, 1.0);
        assert_eq!(d.music.instances, first);
        d.update_ducking(GameMode::Dialog, None, 1.0);
        assert_eq!(d.music.instances, first);
        d.update_ducking(GameMode::Combat, None, 1.0);
        assert!(d.music.playing().is_empty());
    }

    // 0x005BD33E plays OnGameLoading entering 9, 0x005BD433 stops it leaving.
    #[test]
    fn loading_plays_on_game_loading_and_leaving_it_stops_it() {
        let mut d = ducking_after(&[GameMode::Loading]);
        assert_eq!(d.music.playing(), vec![ON_GAME_LOADING]);
        d.update_ducking(GameMode::Explore, None, 1.0);
        assert!(d.music.playing().is_empty());
    }

    // The jump tables at 0x005BD618 and 0x005BD638, and 0x005BD279, 0x005BD38F for modes outside 2..9: no other mode has one.
    #[test]
    fn no_other_mode_has_a_ducking_event() {
        let others = [
            GameMode::Invalid,
            GameMode::Explore,
            GameMode::Combat,
            GameMode::Gui,
            GameMode::FlyCam,
            GameMode::Fixed,
            GameMode::Pregame,
            GameMode::Movie,
            GameMode::CharGen,
            GameMode::PartyPicker,
        ];
        let mut d: Ducking<Source> = Ducking::default();
        for mode in others.into_iter().chain(others.into_iter().rev()) {
            d.update_ducking(mode, None, 1.0);
            assert!(d.music.playing().is_empty(), "{mode:?}");
        }
    }

    // 0x005BD27F then 0x005BD395 in the one call: the mode entered plays its own and the mode left stops its own.
    #[test]
    fn a_change_between_two_modes_with_events_plays_one_and_stops_the_other() {
        let d = ducking_after(&[GameMode::Dead, GameMode::Loading]);
        assert_eq!(d.music.playing(), vec![ON_GAME_LOADING]);
        let d = ducking_after(&[GameMode::Loading, GameMode::Cutscene]);
        assert_eq!(d.music.playing(), vec![ON_CUTSCENE]);
        let d = ducking_after(&[GameMode::Dialog, GameMode::Dead]);
        assert_eq!(d.music.playing(), vec![ON_DEATH]);
    }

    // ForScript_PlaySound 0x005BC7F0 makes a new instance at each entry, its ducks its own: the earlier instance's, stopped
    // by ForScript_StopSound 0x005BA100, release on beside the new one's attack, not restarted by it.
    #[test]
    fn a_mode_entered_again_plays_a_new_instance_beside_the_old_ones_release() {
        let mut d = ducking_after(&[GameMode::Dead]);
        let (first, path) = d.music.instances[0];
        d.update_ducking(GameMode::Explore, None, 1.0);
        d.update_ducking(GameMode::Dead, None, 1.0);
        assert_eq!(d.music.playing(), vec![ON_DEATH]);
        let (second, _) = d.music.instances[0];
        assert_ne!(second, first);
        // The old instance's duck in its release, the new one's fresh.
        let (old, new) = ((first, path), (second, path));
        d.running.insert(old, (false, vec![released(1.0, 0.0, 2.0, 0.5)]));
        d.running.insert(new, (true, vec![envelope(1.0, 0.0, 2.0, 0.0)]));
        // Release 0.5 + 0.5·0.5/2 = 0.625; attack 1 - 0.5·1/1 = 0.5: each on its own timer, the smaller heard.
        let gains = d.step(std::slice::from_ref(&new), 0.5);
        assert_eq!(gains.get("music"), Some(&0.5));
        // 0.75 s on: the release at 0.5 + 1.25·0.5/2 = 0.8125, still running; the attack is over, held at 0.
        let gains = d.step(&[new], 0.75);
        assert_eq!(gains.get("music"), Some(&0.0));
        assert_eq!(d.running.len(), 2);
    }

    // 0x005BD481: MusicController::UpdateDucks runs every frame, the mode changed or not, after the mode's events.
    #[test]
    fn the_music_ducks_update_every_frame_after_the_modes() {
        let mut d = ducking_after(&[GameMode::Explore]);
        d.update_ducking(GameMode::Explore, Some(MAIN_TRACK), 1.0);
        assert_eq!(d.music.playing(), vec![ON_EXPLORE_MUSIC]);
        d.update_ducking(GameMode::Dead, Some(COMBAT_TRACK), 1.0);
        assert_eq!(d.music.playing(), vec![ON_DEATH, ON_COMBAT_MUSIC]);
        // A stop of a mode's event leaves the music's alone.
        d.update_ducking(GameMode::Explore, Some(COMBAT_TRACK), 1.0);
        assert_eq!(d.music.playing(), vec![ON_COMBAT_MUSIC]);
    }

    // 0x005BD52E..0x005BD5D2: every category back to 1, then each instance's ducks updated by dt, the smallest winning; a
    // category whose ducks are all over has none, so it is back at 1.
    #[test]
    fn each_frame_the_gains_come_only_from_the_ducks_stepped() {
        let mut d: Ducking<Source> = Ducking::default();
        let (a, b) = ((0, ON_DEATH), (1, ON_CUTSCENE));
        d.running.insert(a, (true, vec![envelope(1.0, 0.0, 1.0, 0.5)]));
        d.running.insert(b, (true, vec![envelope(1.0, 0.0, 1.0, 0.0)]));
        let gains = d.step(&[a, b], 0.5);
        assert_eq!(gains.get("music"), Some(&0.5), "the smaller of 0.75 and 0.5");
        // Both stopped: past the attack, through the hold, into the release, past it.
        d.step(&[], 1.0);
        d.step(&[], 0.0);
        d.step(&[], 0.0);
        let gains = d.step(&[], 2.0);
        assert_eq!(gains.get("music"), None);
        assert!(d.running.is_empty());
    }

    // 0x005B9170 → 0x005B6240: a source started again revives its own ducks by OnStart; a new one takes its event's orders.
    #[test]
    fn a_start_revives_the_ducks_kept_and_makes_new_ones_from_the_orders() {
        let mut d: Ducking<Source> = Ducking::default();
        let orders = || vec![parse_duck_order("#duck:music,1000,0,1000,-60").unwrap()];
        assert_eq!(d.start((0, ON_DEATH), orders), 1);
        assert!(d.is_running(&(0, ON_DEATH)) && d.is_playing(&(0, ON_DEATH)));
        d.step(&[], 1.5);
        assert!(d.is_running(&(0, ON_DEATH)) && !d.is_playing(&(0, ON_DEATH)));
        // Revived in its hold: it holds on at its gain, the orders not asked again.
        assert_eq!(d.start((0, ON_DEATH), || panic!("asked")), 1);
        assert_eq!(d.step(&[(0, ON_DEATH)], 0.5).get("music"), Some(&0.0));
    }

    /// What `SetPaused` gives `SoundManager::SetCategoryPaused`: the speech, in the exe's order.
    const SPEECH: [&str; 3] = ["VOambient", "VOconversation", "VOnarration"];

    /// `CClientExoApp::SetPaused` 0x005D6740: a pause in explore, combat, death, a conversation or a cutscene (modes 0, 1,
    /// 2, 4, 5: 0x005D67FC..0x005D6812) plays one instance of OnGamePause (0x005D683C) and pauses no category.
    #[test]
    fn set_paused_0x005d6740_a_pause_in_the_ducking_modes_plays_on_game_pause() {
        for mode in [
            GameMode::Explore,
            GameMode::Combat,
            GameMode::Dead,
            GameMode::Dialog,
            GameMode::Cutscene,
        ] {
            let mut d: Ducking<Source> = Ducking::default();
            assert_eq!(d.set_paused(true, mode), None, "{mode:?}");
            assert_eq!(d.music.playing(), ["audio_categories/ducking/OnGamePause"], "{mode:?}");
        }
    }

    /// 0x005D684E..0x005D68E3: a pause in the GUI mode (3) plays no duck and pauses the three speech categories.
    #[test]
    fn set_paused_0x005d6740_a_gui_pause_holds_the_speech_and_plays_no_duck() {
        let mut d: Ducking<Source> = Ducking::default();
        assert_eq!(d.set_paused(true, GameMode::Gui), Some((&SPEECH[..], true)));
        assert!(d.music.playing().is_empty());
    }

    /// A pause in any other mode plays nothing and pauses nothing (only 0, 1, 2, 4, 5 reach 0x005D6814 and only 3 passes
    /// 0x005D6851), yet the pause is made: the unpause after it is a change.
    #[test]
    fn set_paused_0x005d6740_a_pause_in_another_mode_does_nothing_to_the_sound() {
        for mode in [
            GameMode::FlyCam,
            GameMode::Fixed,
            GameMode::Pregame,
            GameMode::Loading,
            GameMode::Movie,
            GameMode::CharGen,
            GameMode::PartyPicker,
        ] {
            let mut d: Ducking<Source> = Ducking::default();
            assert_eq!(d.set_paused(true, mode), None, "{mode:?}");
            assert!(d.music.playing().is_empty(), "{mode:?}");
            assert_eq!(d.set_paused(false, mode), Some((&SPEECH[..], false)), "{mode:?}");
        }
    }

    /// Every unpause stops OnGamePause (0x005D691D) and releases the speech (0x005D6956, 0x005D698C, 0x005D69C2), whatever
    /// the mode the pause began in or the mode now.
    #[test]
    fn set_paused_0x005d6740_every_unpause_stops_the_duck_and_releases_the_speech() {
        for (from, to) in [
            (GameMode::Explore, GameMode::Explore),
            (GameMode::Gui, GameMode::Gui),
            (GameMode::Combat, GameMode::Loading),
            (GameMode::Dialog, GameMode::Gui),
            (GameMode::Loading, GameMode::Explore),
        ] {
            let mut d: Ducking<Source> = Ducking::default();
            d.set_paused(true, from);
            assert_eq!(d.set_paused(false, to), Some((&SPEECH[..], false)), "{from:?} {to:?}");
            assert!(d.music.playing().is_empty(), "{from:?} {to:?}");
        }
    }

    /// The duck is the change's: a pause begun in explore keeps OnGamePause, the same instance, through a screen opened
    /// over it (whose own SetPaused(1) changes nothing, 0x005D677A) and back, until the unpause; a pause begun in the GUI
    /// mode starts none when the mode is explore again.
    #[test]
    fn set_paused_0x005d6740_the_duck_lasts_from_its_pause_to_the_unpause() {
        let mut d: Ducking<Source> = Ducking::default();
        d.set_paused(true, GameMode::Explore);
        let instances = d.music.instances.clone();
        assert_eq!(
            d.set_paused(true, GameMode::Gui),
            None,
            "the speech is not held: no change"
        );
        d.update_ducking(GameMode::Gui, None, 1.0);
        assert_eq!(d.set_paused(true, GameMode::Explore), None);
        d.update_ducking(GameMode::Explore, None, 1.0);
        assert_eq!(d.music.instances, instances);
        d.set_paused(false, GameMode::Gui);
        assert!(d.music.playing().is_empty());

        let mut d: Ducking<Source> = Ducking::default();
        d.set_paused(true, GameMode::Gui);
        assert_eq!(d.set_paused(true, GameMode::Explore), None);
        assert!(d.music.playing().is_empty());
    }

    /// 0x005D677A: asking for the pause as it is touches no sound: an unpause of a running game releases nothing and
    /// stops nothing, a second pause plays no second instance and holds the speech no second time.
    #[test]
    fn set_paused_0x005d6740_no_change_touches_no_sound() {
        let mut d: Ducking<Source> = Ducking::default();
        assert_eq!(d.set_paused(false, GameMode::Gui), None);
        assert!(d.music.playing().is_empty());
        d.set_paused(true, GameMode::Explore);
        assert_eq!(d.set_paused(true, GameMode::Explore), None);
        assert_eq!(d.music.playing().len(), 1);

        let mut d: Ducking<Source> = Ducking::default();
        d.set_paused(true, GameMode::Gui);
        assert_eq!(d.set_paused(true, GameMode::Gui), None);
    }

    /// ForScript_PlaySound (0x005BC7F0, called at 0x005D683C) makes a new instance at each pause, with its own ducks: the
    /// pause after an unpause is not the instance the unpause stopped.
    #[test]
    fn set_paused_0x005d6740_each_pause_plays_a_new_instance() {
        let mut d: Ducking<Source> = Ducking::default();
        d.set_paused(true, GameMode::Combat);
        let first = d.music.instances.clone();
        d.set_paused(false, GameMode::Combat);
        d.set_paused(true, GameMode::Combat);
        assert_eq!(d.music.playing(), [ON_GAME_PAUSE]);
        assert_ne!(d.music.instances, first);
    }

    /// ForScript_StopSound (0x005BA100, called at 0x005D691D) is asked for OnGamePause alone: the modes' own events
    /// (`UpdateDucking` 0x005BD220) play on through the unpause, and a mode's change stops no OnGamePause.
    #[test]
    fn set_paused_0x005d6740_the_unpause_stops_only_on_game_pause() {
        let mut d: Ducking<Source> = Ducking::default();
        d.set_paused(true, GameMode::Explore);
        d.update_ducking(GameMode::Dead, None, 1.0);
        assert_eq!(d.music.playing(), [ON_GAME_PAUSE, ON_DEATH]);
        d.update_ducking(GameMode::Loading, None, 1.0);
        assert_eq!(d.music.playing(), [ON_GAME_PAUSE, ON_GAME_LOADING]);
        d.set_paused(false, GameMode::Loading);
        assert_eq!(d.music.playing(), [ON_GAME_LOADING]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `ForScript_PlaySound` 0x005BC7F0 makes a new instance at each call (0x005BC83A): two plays of the same path are two
    /// instances, each its own, both sounding.
    #[test]
    fn for_script_play_sound_makes_a_new_instance_every_call() {
        let mut m = MusicDucks::default();
        m.play_sound(ON_DEATH);
        m.play_sound(ON_DEATH);
        assert_eq!(m.playing(), vec![ON_DEATH, ON_DEATH]);
        assert_ne!(m.instances[0].0, m.instances[1].0);
    }

    /// Flag 1 (0x005BC89E): the volume at +4 is decibels, its gain `DecibelsToGain`'s (0x005B6110): 0 dB is 1, a cut is
    /// 10^(dB / 20), a boost is held at 1, -60 dB is silent. A block without the flag leaves the volume at 1.
    #[test]
    fn for_script_play_sound_volume_is_the_gain_of_its_decibels() {
        let at = |db: f32| {
            SoundPlayParams {
                volume: Some(db),
                pitch_offset: None,
            }
            .gain()
        };
        assert_eq!(at(0.0), 1.0);
        assert!((at(-6.0) - 0.501_187).abs() < 1e-5);
        assert_eq!(at(-6.0), decibels_to_gain(-6.0));
        assert_eq!(at(6.0), 1.0);
        assert_eq!(at(-60.0), 0.0);
        assert_eq!(
            SoundPlayParams {
                volume: None,
                pitch_offset: Some(1.0)
            }
            .gain(),
            1.0
        );
    }

    /// Flag 2 (0x005BC8B1): the pitch offset at +8 is added to the event's own pitch (CContent_FMOD +0xD8, summed at
    /// 0x005C3DF7); without the flag nothing is added.
    #[test]
    fn for_script_play_sound_pitch_offset_is_added_where_its_flag_is_set() {
        assert_eq!(
            SoundPlayParams {
                volume: None,
                pitch_offset: Some(0.5)
            }
            .pitch(),
            0.5
        );
        assert_eq!(
            SoundPlayParams {
                volume: None,
                pitch_offset: Some(-1.0)
            }
            .pitch(),
            -1.0
        );
        assert_eq!(
            SoundPlayParams {
                volume: Some(-6.0),
                pitch_offset: None
            }
            .pitch(),
            0.0
        );
    }

    /// A null block, or one whose flags are all clear (the constructor 0x0069F5C0 zeroes them, 0x0069F5CB), changes
    /// neither the volume nor the pitch.
    #[test]
    fn for_script_play_sound_without_settings_changes_neither_volume_nor_pitch() {
        let none = SoundPlayParams::default();
        assert_eq!((none.gain(), none.pitch()), (1.0, 0.0));
    }

    /// Fixture: the gains a test's ducks hold.
    const NEAR_SILENT: f32 = 0.1;
    /// Fixture: a gain between the two.
    const MIDDLE_GAIN: f32 = 0.5;

    // AnimBase::PlayVoice 0x00A5DBD7: a model with the voice-at-listener byte (+0x1A8) set has its voice's emitter at the
    // listener's position (GetListenerPosition 0x005B5E70 at 0x00A5DBEC), not at its own.
    #[test]
    fn a_voice_at_the_listener_is_put_where_the_listener_is() {
        assert_eq!(
            play_voice_emitter(Vec3::new(1.0, 2.0, 3.0), true, Vec3::new(4.0, 5.0, 6.0)),
            Vec3::new(4.0, 5.0, 6.0)
        );
    }

    // PlayVoice 0x00A5DBF4 on: with the byte clear the emitter is the model's position plus (0, 0, 1.8), whatever the
    // listener's.
    #[test]
    fn a_voice_not_at_the_listener_is_above_its_speaker() {
        assert_eq!(
            play_voice_emitter(Vec3::new(1.0, 2.0, 3.0), false, Vec3::new(4.0, 5.0, 6.0)),
            Vec3::new(1.0, 2.0, 3.0 + VOICE_EMITTER_HEIGHT)
        );
    }

    // AnimBase::SetPosition 0x00A5CD85: the emitter is moved with the model only while the byte is clear.
    #[test]
    fn a_voice_follows_its_model_only_when_not_at_the_listener() {
        assert!(!voice_follows_model(true));
        assert!(voice_follows_model(false));
    }

    // CContentRenderer_FMOD::SetCategory 0x005C3A80: a named duck reaches the category and its direct children (0x005C3BF7),
    // not its parent or other categories; an empty name reaches every category (0x005C3A90).
    #[test]
    fn set_category_ducks_the_category_and_its_children_and_an_empty_name_all() {
        let ducks = |entries: &[(&str, f32)]| -> std::collections::HashMap<String, f32> {
            entries.iter().map(|&(n, g)| (n.to_owned(), g)).collect()
        };
        let parent = ducks(&[("vfxambient", NEAR_SILENT)]);
        assert_eq!(duck_gain("vfxambient", &parent), NEAR_SILENT);
        assert_eq!(duck_gain("vfxamb_combat", &parent), NEAR_SILENT);
        assert_eq!(duck_gain("music", &parent), 1.0);
        // A child's own duck does not reach its parent.
        let child = ducks(&[("vfxamb_combat", NEAR_SILENT)]);
        assert_eq!(duck_gain("vfxambient", &child), 1.0);
        // The lesser gain stands.
        let both = ducks(&[("vfxambient", MIDDLE_GAIN), ("vfxamb_combat", NEAR_SILENT)]);
        assert_eq!(duck_gain("vfxamb_combat", &both), NEAR_SILENT);
        assert_eq!(
            duck_gain("music", &ducks(&[(ALL_CATEGORIES, MIDDLE_GAIN)])),
            MIDDLE_GAIN
        );
    }

    // 0x005C3BA6..0x005C3BB8 (`TEST AH,0x5; JP`): a named category takes a gain only where it is below the one it holds,
    // so the smallest of several stands in either order.
    #[test]
    fn set_category_keeps_the_smaller_gain_of_a_named_category() {
        let mut ducks = std::collections::HashMap::new();
        set_category(&mut ducks, "music", 0.5);
        set_category(&mut ducks, "music", 0.75);
        assert_eq!(duck_gain("music", &ducks), 0.5);
        set_category(&mut ducks, "music", 0.5);
        assert_eq!(duck_gain("music", &ducks), 0.5);
        set_category(&mut ducks, "music", 0.25);
        assert_eq!(duck_gain("music", &ducks), 0.25);
        let mut other_way = std::collections::HashMap::new();
        set_category(&mut other_way, "music", 0.75);
        set_category(&mut other_way, "music", 0.5);
        assert_eq!(duck_gain("music", &other_way), 0.5);
    }

    // 0x005C3BF7..0x005C3C7A: the gain goes by the same test to each direct child (the set at +0x2C); a child's own duck
    // stays on the child.
    #[test]
    fn set_category_gives_a_named_gain_to_the_direct_children_by_the_same_test() {
        let mut ducks = std::collections::HashMap::new();
        set_category(&mut ducks, "vfxamb_combat", 0.5);
        set_category(&mut ducks, "vfxambient", 0.75);
        assert_eq!(
            duck_gain("vfxamb_combat", &ducks),
            0.5,
            "the child keeps its lower gain"
        );
        assert_eq!(
            duck_gain("vfxambient", &ducks),
            0.75,
            "the child's duck is not the parent's"
        );
        set_category(&mut ducks, "vfxambient", 0.25);
        assert_eq!(duck_gain("vfxamb_combat", &ducks), 0.25);
        assert_eq!(duck_gain("vfxambient", &ducks), 0.25);
    }

    // 0x005C3AF1..0x005C3AF3: the empty name writes every category with no compare: what was ducked lower comes up to it,
    // and the later of two such writes stands.
    #[test]
    fn set_category_of_the_empty_name_writes_every_category_whatever_it_holds() {
        let mut ducks = std::collections::HashMap::new();
        set_category(&mut ducks, "music", 0.25);
        set_category(&mut ducks, "vfxambient", 0.125);
        set_category(&mut ducks, ALL_CATEGORIES, 0.5);
        for category in ["music", "vfxambient", "vfxamb_combat", "ambient"] {
            assert_eq!(duck_gain(category, &ducks), 0.5, "{category}");
        }
        set_category(&mut ducks, ALL_CATEGORIES, 0.75);
        assert_eq!(duck_gain("music", &ducks), 0.75, "the later write, not the smaller");
        set_category(&mut ducks, ALL_CATEGORIES, 1.0);
        assert_eq!(duck_gain("vfxamb_combat", &ducks), 1.0);
    }

    // 0x005C3AF1 then 0x005C3BB3: after an empty-name write a named duck is compared with the gain that write gave.
    #[test]
    fn set_category_lowers_a_named_category_from_what_the_empty_name_gave() {
        let mut ducks = std::collections::HashMap::new();
        set_category(&mut ducks, ALL_CATEGORIES, 0.5);
        set_category(&mut ducks, "music", 0.75);
        assert_eq!(duck_gain("music", &ducks), 0.5, "a gain above it changes nothing");
        set_category(&mut ducks, "music", 0.25);
        assert_eq!(duck_gain("music", &ducks), 0.25);
        assert_eq!(duck_gain("ambient", &ducks), 0.5, "the others keep the empty name's");
    }

    // 0x005C3B54..0x005C3CF1: only the named node and its child set are written.
    #[test]
    fn set_category_of_a_name_leaves_the_other_categories() {
        let mut ducks = std::collections::HashMap::new();
        set_category(&mut ducks, "ambient", 0.5);
        set_category(&mut ducks, "vfxamb_combat", 0.25);
        assert_eq!(duck_gain("ambient", &ducks), 0.5);
        assert_eq!(
            duck_gain("vfxambient", &ducks),
            1.0,
            "a child's duck does not reach its parent"
        );
        assert_eq!(duck_gain("rat_ambient", &ducks), 1.0);
        assert_eq!(duck_gain("music", &ducks), 1.0);
    }

    // SoundManager::UpdateDucking 0x005BD56C: the frame starts with the empty name at gain 1, then the ducks are stored
    // through SetCategory: a category ducked last frame and not this one is back at 1, and a parent's duck is its child's.
    #[test]
    fn a_frames_ducks_are_stored_from_every_category_at_1() {
        let mut d: Ducking<u32> = Ducking::default();
        d.start(7, || {
            vec![parse_duck_order("#duck:vfxambient,1000,0,1000,-60").unwrap()]
        });
        let gains = d.step(&[7], 0.5);
        assert_eq!(gains.get(ALL_CATEGORIES), Some(&1.0));
        assert_eq!(duck_gain("vfxambient", &gains), 0.5);
        assert_eq!(duck_gain("vfxamb_combat", &gains), 0.5);
        assert_eq!(duck_gain("music", &gains), 1.0);
        // Stopped: through the attack and the hold, then past the release.
        d.step(&[], 1.0);
        d.step(&[], 0.0);
        let gains = d.step(&[], 2.0);
        assert_eq!(duck_gain("vfxambient", &gains), 1.0);
    }

    // SoundEventInstance::Start 0x005BAD48..0x005BADF9.
    #[test]
    fn the_cutscene_block_widens_non_vo_sounds_in_modes_4_and_5_and_sets_the_parameter() {
        let go = |asked, mode, cat: &str, now, row| cutscene_start(asked, mode, cat, now, row);
        let widened = CutsceneStart {
            scale: Some(1.8),
            cutscene_parameter: true,
        };
        // 0x005BAD48: not asked, skipped.
        assert_eq!(go(false, GameMode::Cutscene, "vfx", 1.0, Some(1.8)), None);
        // 0x005BAD59 and 0x005BAD5E: modes 4 and 5 only.
        assert_eq!(go(true, GameMode::Dialog, "vfx", 1.0, Some(1.8)), Some(widened));
        assert_eq!(go(true, GameMode::Cutscene, "vfx", 1.0, Some(1.8)), Some(widened));
        assert_eq!(go(true, GameMode::Explore, "vfx", 1.0, Some(1.8)), None);
        // 0x005BAD76: a category with VO in it is skipped, wherever it is.
        assert_eq!(go(true, GameMode::Dialog, "VOambient", 1.0, Some(1.8)), None);
        assert_eq!(go(true, GameMode::Dialog, "xVOx", 1.0, Some(1.8)), None);
        assert!(go(true, GameMode::Dialog, "vo_lower", 1.0, Some(1.8)).is_some());
        // 0x005BAD86: a scale already set is skipped.
        assert_eq!(go(true, GameMode::Dialog, "vfx", 1.8, Some(1.8)), None);
        // 0x005BAD98, 0x005BADAA, 0x005BADBC: three categories keep their scale but get the parameter.
        for cat in ["CRambient_ss", "dog_main", "dog_ambient"] {
            assert_eq!(
                go(true, GameMode::Cutscene, cat, 1.0, Some(1.8)),
                Some(CutsceneStart {
                    scale: None,
                    cutscene_parameter: true
                })
            );
        }
        // No row 14 in the table: nothing to widen by.
        assert_eq!(go(true, GameMode::Dialog, "vfx", 1.0, None).unwrap().scale, None);
    }

    // SoundManager::Update 0x005BD970.
    #[test]
    fn the_scale_goes_back_to_1_once_the_mode_is_neither_dialog_nor_cutscene() {
        assert_eq!(scale_after_cutscene(GameMode::Explore, 1.8), Some(1.0));
        assert_eq!(scale_after_cutscene(GameMode::Explore, 1.0), None);
        assert_eq!(scale_after_cutscene(GameMode::Dialog, 1.8), None);
        assert_eq!(scale_after_cutscene(GameMode::Cutscene, 1.8), None);
    }

    // GetChannelGroupPositionMs 0x005BF2C0.
    #[test]
    fn a_channel_groups_position_is_the_first_channels_then_the_children_depth_first() {
        // 0x005BF2CA: no group; 0x005BF2E0: a group whose channel count cannot be had has no channels here; 0x005BF2EE: no
        // channels, so the children; 0x005BF2FE and 0x005BF306: a channel `getChannel` fails on, or that is null, is a None.
        assert_eq!(channel_group_position_ms(None), None);
        let leaf = |c: Vec<Option<u32>>| ChannelGroup {
            channels: c,
            groups: vec![],
        };
        // 0x005BF313: the first channel that answers, the failed ones skipped.
        assert_eq!(
            channel_group_position_ms(Some(&leaf(vec![None, Some(250), Some(900)]))),
            Some(250)
        );
        // 0x005BF31C: the next channel; 0x005BF32B and 0x005BF333: no groups (getNumGroups failing, or none) is false; 0x005BF343
        // and 0x005BF34B: a child `getGroup` fails on, or that is null, is not in the tree; 0x005BF359: a child that answers
        // ends the walk; 0x005BF362: the next child. No channel answers, the children are asked in order, each down to its
        // own children first.
        let tree = ChannelGroup {
            channels: vec![None],
            groups: vec![
                ChannelGroup {
                    channels: vec![],
                    groups: vec![leaf(vec![Some(7)])],
                },
                leaf(vec![Some(9)]),
            ],
        };
        assert_eq!(channel_group_position_ms(Some(&tree)), Some(7));
        assert_eq!(channel_group_position_ms(Some(&ChannelGroup::default())), None);
        // The channels come before the children.
        let both = ChannelGroup {
            channels: vec![Some(3)],
            groups: vec![leaf(vec![Some(9)])],
        };
        assert_eq!(channel_group_position_ms(Some(&both)), Some(3));
    }

    fn fields() -> SoundObjectFields {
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

    fn event() -> EventProperties {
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

    // CreateEventInstance 0x007C23D0: an object with no MaxDistanceMult leaves the designer's event alone; with one,
    // the object's fields are the event's.
    #[test]
    fn an_object_changes_its_event_only_with_a_distance_multiplier() {
        let mut untouched = event();
        untouched.apply_object_fields_to_event(
            &SoundObjectFields {
                max_distance_mult: 0.0,
                ..fields()
            },
            false,
        );
        assert_eq!(untouched, event());

        let mut e = event();
        e.apply_object_fields_to_event(&fields(), false);
        assert!((e.volume - 0.1).abs() < 1e-6, "-20 dB is a tenth");
        assert_eq!((e.pitch, e.fade_out_ms), (0.5, 34));
        assert_eq!((e.min_distance, e.max_distance), (1.0, 50.0));
        // A louder-than-0 dB value is ignored, and under -60 dB is silent.
        let mut loud = event();
        loud.apply_object_fields_to_event(
            &SoundObjectFields {
                volume_db: 6.0,
                ..fields()
            },
            false,
        );
        assert_eq!(loud.volume, 1.0);
        let mut quiet = event();
        quiet.apply_object_fields_to_event(
            &SoundObjectFields {
                volume_db: -70.0,
                ..fields()
            },
            false,
        );
        assert_eq!(quiet.volume, 0.0);
    }

    fn applied(f: SoundObjectFields) -> EventProperties {
        let mut e = event();
        e.apply_object_fields_to_event(&f, false);
        e
    }

    // 0x007C2593-0x007C25A0: MaxDistanceMult at or below 0, or NaN, leaves the designer's event.
    #[test]
    fn an_object_without_a_positive_distance_multiplier_leaves_its_event() {
        for m in [0.0, -1.0, f32::NAN] {
            assert_eq!(
                applied(SoundObjectFields {
                    max_distance_mult: m,
                    ..fields()
                }),
                event(),
                "{m}"
            );
        }
    }

    // 0x007C25C0-0x007C2619: the volume times 10^(dB/20) (the double 10 to the float dB/20, rounded to a float) for 0 dB
    // or below; a positive or NaN Volume is ignored.
    #[test]
    fn an_objects_volume_scales_its_event_by_decibels_at_or_below_0() {
        assert_eq!(
            applied(SoundObjectFields {
                volume_db: -20.0,
                ..fields()
            })
            .volume,
            0.1
        );
        let six = 10f64.powf(f64::from(-6.0f32 / 20.0)) as f32;
        assert_eq!(
            applied(SoundObjectFields {
                volume_db: -6.0,
                ..fields()
            })
            .volume,
            six
        );
        assert_eq!(
            applied(SoundObjectFields {
                volume_db: 0.0,
                ..fields()
            })
            .volume,
            1.0
        );
        for db in [6.0, f32::NAN] {
            assert_eq!(
                applied(SoundObjectFields {
                    volume_db: db,
                    ..fields()
                })
                .volume,
                1.0,
                "{db}"
            );
        }
    }

    // 0x007C25FA: a factor is kept only when the float 0.001 (0x00AE7110) is below it: -60 dB and quieter are silent.
    #[test]
    fn a_decibel_factor_at_or_below_a_thousandth_silences() {
        for db in [-60.0, -70.0, -200.0] {
            assert_eq!(
                applied(SoundObjectFields {
                    volume_db: db,
                    ..fields()
                })
                .volume,
                0.0,
                "{db}"
            );
        }
        assert!(
            applied(SoundObjectFields {
                volume_db: -59.0,
                ..fields()
            })
            .volume
                > 0.001
        );
    }

    // 0x007C2629: the object's pitch is added to the event's.
    #[test]
    fn an_objects_pitch_is_added_to_its_events() {
        let mut e = EventProperties { pitch: 0.25, ..event() };
        e.apply_object_fields_to_event(&fields(), false);
        assert_eq!(e.pitch, 0.75);
    }

    // 0x007C2623-0x007C2637: the fades are the object's.
    #[test]
    fn an_objects_fades_replace_its_events() {
        let mut e = EventProperties {
            fade_in_ms: 500,
            fade_out_ms: 700,
            ..event()
        };
        e.apply_object_fields_to_event(&fields(), false);
        assert_eq!((e.fade_in_ms, e.fade_out_ms), (10, 34));
    }

    // 0x007C263F-0x007C2657: both distances times MaxDistanceMult.
    #[test]
    fn an_objects_multiplier_scales_both_distances() {
        let e = applied(SoundObjectFields {
            max_distance_mult: 3.0,
            ..fields()
        });
        assert_eq!((e.min_distance, e.max_distance), (6.0, 300.0));
    }

    // 0x007C265B-0x007C266B: the cone's angles are the object's.
    #[test]
    fn an_objects_cone_angles_replace_its_events() {
        let e = applied(SoundObjectFields {
            cone_inside: 30.0,
            cone_outside: 60.0,
            ..fields()
        });
        assert_eq!((e.cone_inside, e.cone_outside), (30.0, 60.0));
    }

    // 0x007C266F-0x007C26C8: the cone's outside volume times ConeVolume's factor, as Volume's: positive ignored,
    // 0.001 or less silent.
    #[test]
    fn an_objects_cone_volume_scales_the_outside_volume_by_decibels() {
        assert_eq!(
            applied(SoundObjectFields {
                cone_volume_db: -20.0,
                ..fields()
            })
            .cone_outside_volume,
            0.05
        );
        assert_eq!(
            applied(SoundObjectFields {
                cone_volume_db: 3.0,
                ..fields()
            })
            .cone_outside_volume,
            0.5
        );
        assert_eq!(
            applied(SoundObjectFields {
                cone_volume_db: -60.0,
                ..fields()
            })
            .cone_outside_volume,
            0.0
        );
    }

    // CCSoundObjectPannable::CreateEventInstance 0x007C2750 (FLD1, FSTP to block +0x30 at 0x007C2778): after the base
    // step, the cone's outside volume is 1, whether or not the base step applied the object's fields.
    #[test]
    fn a_pannable_objects_cone_outside_volume_is_1_after_the_step() {
        for m in [0.0, -1.0, f32::NAN, 0.5, 3.0] {
            for db in [0.0, -20.0, 3.0] {
                let mut e = event();
                e.apply_object_fields_to_event(
                    &SoundObjectFields {
                        max_distance_mult: m,
                        cone_volume_db: db,
                        ..fields()
                    },
                    true,
                );
                assert_eq!(e.cone_outside_volume, 1.0, "{m} {db}");
            }
        }
    }

    // 0x007C2750: the 1 replaces what the base step left, so a ConeVolume of -60 dB, which silences a plain object's
    // outside volume, leaves a pannable one's at 1.
    #[test]
    fn a_pannable_objects_1_overrides_a_silencing_cone_volume() {
        let silencing = SoundObjectFields {
            cone_volume_db: -60.0,
            ..fields()
        };
        let mut plain = event();
        plain.apply_object_fields_to_event(&silencing, false);
        assert_eq!(plain.cone_outside_volume, 0.0);
        let mut pannable = event();
        pannable.apply_object_fields_to_event(&silencing, true);
        assert_eq!(pannable.cone_outside_volume, 1.0);
    }

    // 0x007C276F-0x007C2791: the block is read back and written whole with only the outside volume changed (the 0 at
    // +0x4C reaches no FMOD property), so every other property is the base step's; a custom rolloff still scales.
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
            assert_eq!(
                pannable,
                EventProperties {
                    cone_outside_volume: 1.0,
                    ..plain
                },
                "{m}"
            );
        }
        let mut e = event();
        e.apply_object_fields_to_event(&fields(), true);
        e.custom_rolloff = true;
        assert_eq!(e.max_distance_property(100.0), 0.5);
        assert_eq!(e.min_distance_property(2.0), 1.0);
    }

    /// `SetEventProperties` 0x005BEC30 writes 3D_MINDISTANCE where the block's minimum is 0 or more (`FLDZ; FCOMP; TEST
    /// AH,0x41; JP` at 0x005BED1F..0x005BED2B): 0 itself is written, not the event's own.
    #[test]
    fn set_event_properties_writes_a_minimum_of_nought_or_more() {
        let at = |min: f32| {
            EventProperties {
                min_distance: min,
                ..event()
            }
            .min_distance_property(5.0)
        };
        assert_eq!(at(0.0), 0.0);
        assert_eq!(at(1.5), 1.5);
        assert_eq!(at(10.0), 10.0);
    }

    /// A negative or NaN minimum takes the JP at 0x005BED2B: nothing written, the event keeps its own.
    #[test]
    fn set_event_properties_keeps_the_events_minimum_for_a_negative_or_nan_one() {
        let at = |min: f32| {
            EventProperties {
                min_distance: min,
                ..event()
            }
            .min_distance_property(5.0)
        };
        assert_eq!(at(-1.0), 5.0);
        assert_eq!(at(-0.001), 5.0);
        assert_eq!(at(f32::NAN), 5.0);
    }

    /// Without the custom rolloff bit (the JZ at 0x005BECEF) 3D_MAXDISTANCE is the block's maximum, whatever the event's.
    #[test]
    fn set_event_properties_writes_the_maximum_as_given_without_a_custom_rolloff() {
        let e = EventProperties {
            max_distance: 40.0,
            custom_rolloff: false,
            ..event()
        };
        assert_eq!(e.max_distance_property(20.0), 40.0);
        assert_eq!(e.max_distance_property(0.0), 40.0);
    }

    /// With the custom rolloff bit the maximum written is the block's over the event's maximum as it stands (0x005BED0E),
    /// with no test of it: a doubled maximum writes 2, and an event's maximum of 0 is divided by as it is.
    #[test]
    fn set_event_properties_writes_a_custom_rolloffs_maximum_as_its_ratio() {
        let e = EventProperties {
            max_distance: 40.0,
            custom_rolloff: true,
            ..event()
        };
        assert_eq!(e.max_distance_property(20.0), 2.0);
        assert_eq!(e.max_distance_property(80.0), 0.5);
        assert_eq!(e.max_distance_property(0.0), f32::INFINITY);
    }

    /// `CreateEventInstance` 0x007C23D0 scales both distances by `MaxDistanceMult` before the write: for a custom rolloff
    /// the maximum written is the multiplier itself, and the minimum is the scaled one.
    #[test]
    fn set_event_properties_after_an_objects_multiplier_writes_it_as_the_custom_ratio() {
        let mut e = EventProperties {
            custom_rolloff: true,
            ..event()
        };
        e.apply_object_fields_to_event(
            &SoundObjectFields {
                max_distance_mult: 3.0,
                ..fields()
            },
            false,
        );
        assert_eq!(e.max_distance_property(100.0), 3.0);
        assert_eq!(e.min_distance_property(2.0), 6.0);
    }

    // AIUpdate 0x007C2150 and the two setters: a sound plays once active and in the world, never while loading.
    #[test]
    fn a_sound_object_plays_when_active_and_in_the_world_but_not_while_loading() {
        let mut s = SoundObjectState::default();
        assert_eq!(s.set_in_world(true), InWorldOrder::MakeEvent);
        assert!(!s.ai_update_plays(GameMode::Explore), "not active");
        assert_eq!(s.set_active(true), Some(ActiveOrder::Play));
        assert_eq!(s.set_active(true), None);
        assert!(s.ai_update_plays(GameMode::Explore));
        assert!(!s.ai_update_plays(GameMode::Loading));
        s.playing = true;
        assert!(!s.ai_update_plays(GameMode::Explore));
        s.has_instance = true;
        assert_eq!(s.set_in_world(false), InWorldOrder::StopAndDelete);
        assert!(!s.has_instance);
    }

    // ReadFields 0x007C21C0 reads Active with the object's own Active as the default (0x007C21FF) and hands it to SetActive
    // (0x007C2221). A new object is active and not playing, with no event yet (constructor 0x007C1F10: +0x4A0 = 1 at
    // 0x007C1FAE, +0x4A1 = 0): an Active of 1 (or none) changes nothing, an Active of 0 leaves it inactive and not playing,
    // and the area's tick then starts only the active one.
    #[test]
    fn reading_active_into_a_new_sound_object_plays_nothing_and_inactive_stays_silent() {
        let new = || SoundObjectState {
            active: true,
            ..Default::default()
        };
        let mut on = new();
        assert_eq!(on.set_active(true), None);
        assert_eq!((on.active, on.playing), (true, false));
        let mut off = new();
        assert_eq!(off.set_active(false), Some(ActiveOrder::Stop));
        assert_eq!((off.active, off.playing), (false, false));
        for s in [&mut on, &mut off] {
            assert_eq!(s.set_in_world(true), InWorldOrder::MakeEvent);
            s.has_instance = true;
        }
        assert!(on.ai_update_plays(GameMode::Explore));
        assert!(!off.ai_update_plays(GameMode::Explore));
    }

    // 0x007C2099: the in-world flag (+0x4A2) is stored before either branch, with or without an instance.
    #[test]
    fn the_in_world_setter_always_stores_the_flag() {
        for has_instance in [false, true] {
            let mut s = SoundObjectState {
                has_instance,
                ..Default::default()
            };
            s.set_in_world(true);
            assert!(s.in_world);
            s.has_instance = has_instance;
            s.set_in_world(false);
            assert!(!s.in_world);
        }
    }

    // 0x007C20D0-0x007C20E1: in the world with no instance, the event is made (+0x1C0).
    #[test]
    fn putting_a_sound_object_without_an_instance_in_the_world_makes_its_event() {
        let mut s = SoundObjectState::default();
        assert_eq!(s.set_in_world(true), InWorldOrder::MakeEvent);
    }

    // 0x007C20D7: in the world with an instance already, nothing: no event, the flags and the instance kept.
    #[test]
    fn putting_a_sound_object_with_an_instance_in_the_world_does_nothing_more() {
        let mut s = SoundObjectState {
            has_instance: true,
            playing: true,
            ..Default::default()
        };
        assert_eq!(s.set_in_world(true), InWorldOrder::Nothing);
        assert!(s.has_instance && s.playing);
    }

    // 0x007C20A2 calls StopSoundObject 0x007C1FF0: the playing flag cleared only where there is an instance.
    #[test]
    fn taking_a_sound_object_out_of_the_world_stops_it_only_where_it_has_an_instance() {
        let mut s = SoundObjectState {
            has_instance: true,
            playing: true,
            in_world: true,
            ..Default::default()
        };
        assert_eq!(s.set_in_world(false), InWorldOrder::StopAndDelete);
        assert!(!s.playing);
        let mut s = SoundObjectState {
            playing: true,
            in_world: true,
            ..Default::default()
        };
        s.set_in_world(false);
        assert!(s.playing, "no instance: the stop leaves the flag");
    }

    // 0x007C20B3-0x007C20C1: the instance is destroyed and cleared, so the next entry into the world makes a new event.
    #[test]
    fn taking_a_sound_object_out_of_the_world_deletes_its_instance() {
        let mut s = SoundObjectState {
            has_instance: true,
            in_world: true,
            ..Default::default()
        };
        assert_eq!(s.set_in_world(false), InWorldOrder::StopAndDelete);
        assert!(!s.has_instance);
        assert_eq!(s.set_in_world(true), InWorldOrder::MakeEvent);
    }

    // 0x007C2090 never writes Active (+0x4A0): after out and back in, an active object not playing is started by the
    // tick (AIUpdate 0x007C2150).
    #[test]
    fn the_in_world_setter_leaves_active_so_the_tick_starts_the_object_again() {
        let mut s = SoundObjectState {
            active: true,
            playing: true,
            in_world: true,
            has_instance: true,
        };
        s.set_in_world(false);
        assert!(s.active);
        assert!(!s.ai_update_plays(GameMode::Explore), "out of the world");
        s.set_in_world(true);
        s.has_instance = true;
        assert!(s.active);
        assert!(s.ai_update_plays(GameMode::Explore));
    }

    /// An object the tick would start: active, not playing, in the world, with an instance.
    fn startable() -> SoundObjectState {
        SoundObjectState {
            active: true,
            playing: false,
            in_world: true,
            has_instance: true,
        }
    }

    // 0x007C215A: an object not Active is never started.
    #[test]
    fn the_sound_object_tick_starts_nothing_inactive() {
        let s = SoundObjectState {
            active: false,
            ..startable()
        };
        assert!(!s.ai_update_plays(GameMode::Explore));
        assert!(!s.ai_update_plays(GameMode::Combat));
    }

    // 0x007C2163: an object already playing is not started again.
    #[test]
    fn the_sound_object_tick_does_not_restart_a_playing_object() {
        let s = SoundObjectState {
            playing: true,
            ..startable()
        };
        assert!(!s.ai_update_plays(GameMode::Explore));
    }

    // 0x007C216C: an object out of the world is not started.
    #[test]
    fn the_sound_object_tick_does_not_start_an_object_out_of_the_world() {
        let s = SoundObjectState {
            in_world: false,
            ..startable()
        };
        assert!(!s.ai_update_plays(GameMode::Explore));
    }

    // 0x007C2173: only the mode 9, Loading, holds the tick back; every other mode lets it start the object.
    #[test]
    fn the_sound_object_tick_waits_out_only_a_load() {
        let s = startable();
        assert!(!s.ai_update_plays(GameMode::Loading));
        for mode in [
            GameMode::Invalid,
            GameMode::Explore,
            GameMode::Combat,
            GameMode::Dead,
            GameMode::Gui,
            GameMode::Dialog,
            GameMode::Cutscene,
            GameMode::FlyCam,
            GameMode::Fixed,
            GameMode::Pregame,
            GameMode::Movie,
            GameMode::CharGen,
            GameMode::PartyPicker,
        ] {
            assert!(s.ai_update_plays(mode), "{mode:?}");
        }
    }

    // 0x007C217B calls PlaySoundObject 0x007C20F0: with an instance the playing flag is set, so the next tick starts
    // nothing; without one nothing changes and the next tick tries again. Active and in-world stay.
    #[test]
    fn the_sound_object_ticks_start_is_the_scripts_play() {
        let mut s = startable();
        assert!(s.ai_update_plays(GameMode::Explore));
        assert!(s.play_sound_object());
        assert!(s.playing && s.active && s.in_world);
        assert!(!s.ai_update_plays(GameMode::Explore));

        let mut s = SoundObjectState {
            has_instance: false,
            ..startable()
        };
        assert!(s.ai_update_plays(GameMode::Explore));
        assert!(!s.play_sound_object());
        assert!(!s.playing && s.active && s.in_world);
        assert!(s.ai_update_plays(GameMode::Explore));
    }

    // Play 0x007C20F0 and Stop 0x007C1FF0 keep the playing flag (+0x4A1) apart from Active (+0x4A0): a script's play
    // does not make the object active, and an active object a script stopped is started again by the tick.
    #[test]
    fn a_scripts_play_and_stop_move_the_playing_flag_and_never_active() {
        let mut s = SoundObjectState::default();
        assert!(!s.play_sound_object(), "no instance: nothing");
        assert!(!s.playing);
        s.set_in_world(true);
        s.has_instance = true;
        assert!(s.play_sound_object());
        assert!((s.playing, s.active) == (true, false), "played but not saved as on");
        assert!(s.stop_sound_object());
        assert!(!s.playing);
        s.set_active(true);
        assert!(s.playing && s.active);
        s.stop_sound_object();
        assert!(
            s.ai_update_plays(GameMode::Explore),
            "an active sound stopped by a script is restarted"
        );
        s.set_active(false);
        assert!(!s.playing && !s.active);
    }

    // 0x007C20F3: with no event instance (+0x440 null) the play jumps to the return: the playing flag is not written,
    // whether it was clear or set, and there is no event to start.
    #[test]
    fn play_sound_object_0x007c20f0_without_an_instance_does_nothing() {
        for playing in [false, true] {
            let mut s = SoundObjectState {
                active: true,
                playing,
                in_world: true,
                has_instance: false,
            };
            let before = s;
            assert!(!s.play_sound_object(), "nothing to start");
            assert_eq!(s, before);
        }
    }

    // 0x007C2104 and 0x007C213E: with an instance the playing flag is set and the event started, with no test of the flag
    // first, so a second play starts the event again.
    #[test]
    fn play_sound_object_0x007c20f0_with_an_instance_sets_playing_and_starts_every_time() {
        let mut s = SoundObjectState {
            has_instance: true,
            in_world: true,
            ..SoundObjectState::default()
        };
        assert!(s.play_sound_object());
        assert!(s.playing);
        assert!(s.play_sound_object(), "already playing: started again");
        assert!(s.playing);
    }

    // 0x007C20F0 writes +0x4A1 alone, never Active (+0x4A0): an inactive object stays inactive, an active one active.
    #[test]
    fn play_sound_object_0x007c20f0_never_writes_active() {
        for active in [false, true] {
            let mut s = SoundObjectState {
                active,
                playing: false,
                in_world: true,
                has_instance: true,
            };
            assert!(s.play_sound_object());
            assert!(s.playing);
            assert_eq!(s.active, active);
        }
    }

    fn square_at(x: f32, y: f32, half: f32) -> Vec<Vec2> {
        vec![
            Vec2::new(x - half, y - half),
            Vec2::new(x + half, y - half),
            Vec2::new(x + half, y + half),
            Vec2::new(x - half, y + half),
        ]
    }

    // 0x007C2122 then 0x007C212E: the instance takes the preset GetReverbPresetAtPoint (0x0067DCB0) gives for the object's
    // own place (+0x120): a reverb region's where one holds it, else the area's own.
    #[test]
    fn play_sound_object_0x007c20f0_takes_the_preset_of_the_objects_place() {
        let cave = square_at(0.0, 0.0, 5.0);
        let triggers = || [(TRIGGER_AUDIO_REVERB, cave.as_slice(), "cave")];
        assert_eq!(reverb_preset_at_point("area", triggers(), Vec2::new(1.0, 1.0)), "cave");
        assert_eq!(reverb_preset_at_point("area", triggers(), Vec2::new(20.0, 0.0)), "area");
    }

    // The preset is looked up at each object's own place and written to its own instance (+0x460, +0x440): two objects of
    // one area in different regions play under different presets, and one outside both under the area's.
    #[test]
    fn play_sound_object_0x007c20f0_each_object_takes_its_own_places_preset() {
        let (hall, closet) = (square_at(0.0, 0.0, 5.0), square_at(30.0, 0.0, 2.0));
        let triggers = || {
            [
                (TRIGGER_AUDIO_REVERB, hall.as_slice(), "hall"),
                (TRIGGER_AUDIO_VOLUME, closet.as_slice(), "closet"),
            ]
        };
        let places = [Vec2::new(0.0, 0.0), Vec2::new(30.0, 0.0), Vec2::new(-30.0, 0.0)];
        let presets: Vec<&str> = places
            .iter()
            .map(|&p| reverb_preset_at_point("area", triggers(), p))
            .collect();
        assert_eq!(presets, ["hall", "closet", "area"]);
    }

    // `ForScript_StopSoundObject` (0x007C1FF0) tests the instance (+0x440, 0x007C1FFA) before it clears +0x4A1: without one
    // the playing flag stays and there is no event to stop; Active is never written.
    #[test]
    fn stop_sound_object_0x007c1ff0_without_an_instance_keeps_the_playing_flag() {
        let mut s = SoundObjectState {
            active: true,
            playing: true,
            in_world: true,
            has_instance: false,
        };
        assert!(!s.stop_sound_object());
        assert!(s.playing && s.active);
        s.has_instance = true;
        assert!(s.stop_sound_object());
        assert!(!s.playing && s.active);
    }

    /// 0x007C1FFE: an object with an event instance (+0x440) has its playing flag (+0x4A1) cleared, and the host is told
    /// there is an event to stop (CALL 0x005B9330 at 0x007C2005).
    #[test]
    fn stop_sound_object_0x007c1ff0_with_an_instance_clears_the_playing_flag_and_stops_the_event() {
        let mut s = SoundObjectState {
            playing: true,
            in_world: true,
            has_instance: true,
            ..Default::default()
        };
        assert!(s.stop_sound_object());
        assert!(!s.playing);
        assert!(s.has_instance && s.in_world, "the instance is stopped, not deleted");
    }

    /// 0x007C1FFA: without an instance the stop touches nothing, whatever the flags hold.
    #[test]
    fn stop_sound_object_0x007c1ff0_without_an_instance_changes_nothing() {
        for (active, playing, in_world) in [(false, false, false), (true, true, true), (false, true, false)] {
            let before = SoundObjectState {
                active,
                playing,
                in_world,
                has_instance: false,
            };
            let mut s = before;
            assert!(!s.stop_sound_object());
            assert_eq!(s, before);
        }
    }

    /// 0x007C1FF0 never writes Active (+0x4A0): an active object stopped stays active, and the tick (0x007C2173) starts it
    /// again; an inactive one stopped stays inactive and is not started.
    #[test]
    fn stop_sound_object_0x007c1ff0_leaves_active_so_the_tick_restarts_an_active_object() {
        let mut s = SoundObjectState {
            active: true,
            playing: true,
            in_world: true,
            has_instance: true,
        };
        s.stop_sound_object();
        assert!(s.active);
        assert!(s.ai_update_plays(GameMode::Explore));
        let mut s = SoundObjectState {
            active: false,
            playing: true,
            in_world: true,
            has_instance: true,
        };
        s.stop_sound_object();
        assert!(!s.active);
        assert!(!s.ai_update_plays(GameMode::Explore));
    }

    /// The playing flag is a latch: a second stop of an object with an instance keeps it cleared and stops the event again.
    #[test]
    fn stop_sound_object_0x007c1ff0_a_second_stop_keeps_the_flag_cleared() {
        let mut s = SoundObjectState {
            playing: true,
            in_world: true,
            has_instance: true,
            ..Default::default()
        };
        assert!(s.stop_sound_object());
        assert!(s.stop_sound_object());
        assert!(!s.playing);
    }

    // `CCSoundObject::SetActive` (0x007C2190): the value Active already holds (`CMP` / `JZ` at 0x007C219A) changes nothing,
    // plays and stops nothing, whatever the other flags.
    #[test]
    fn set_active_0x007c2190_the_same_value_does_nothing() {
        for active in [false, true] {
            for playing in [false, true] {
                let before = SoundObjectState {
                    active,
                    playing,
                    in_world: true,
                    has_instance: true,
                };
                let mut s = before;
                assert_eq!(s.set_active(active), None);
                assert_eq!(s, before);
            }
        }
    }

    // 0x007C219E: a changed value is stored, with or without an instance, before the play or the stop.
    #[test]
    fn set_active_0x007c2190_a_changed_value_is_stored() {
        for has_instance in [false, true] {
            let mut s = SoundObjectState {
                has_instance,
                ..Default::default()
            };
            s.set_active(true);
            assert!(s.active, "{has_instance}");
            s.set_active(false);
            assert!(!s.active, "{has_instance}");
        }
    }

    // 0x007C21A6: going to true calls ForScript_PlaySoundObject: the playing flag set where there is an instance.
    #[test]
    fn set_active_0x007c2190_going_on_plays_the_object() {
        let mut s = SoundObjectState {
            in_world: true,
            has_instance: true,
            ..Default::default()
        };
        assert_eq!(s.set_active(true), Some(ActiveOrder::Play));
        assert!(s.active && s.playing);
    }

    // 0x007C21AE: going to false calls ForScript_StopSoundObject: the playing flag cleared where there is an instance.
    #[test]
    fn set_active_0x007c2190_going_off_stops_the_object() {
        let mut s = SoundObjectState {
            active: true,
            playing: true,
            in_world: true,
            has_instance: true,
        };
        assert_eq!(s.set_active(false), Some(ActiveOrder::Stop));
        assert!(!s.active && !s.playing);
    }

    // Without an instance (+0x440 null) the play and the stop leave the playing flag (0x007C1FF8, and PlaySoundObject's own
    // test): Active changes, playing does not, and the order still goes to the host.
    #[test]
    fn set_active_0x007c2190_without_an_instance_leaves_the_playing_flag() {
        let mut s = SoundObjectState::default();
        assert_eq!(s.set_active(true), Some(ActiveOrder::Play));
        assert!(s.active && !s.playing);
        let mut s = SoundObjectState {
            active: true,
            playing: true,
            ..Default::default()
        };
        assert_eq!(s.set_active(false), Some(ActiveOrder::Stop));
        assert!(!s.active && s.playing);
    }

    // SetActive never writes the in-world flag (+0x4A2) nor the instance: only +0x4A0 and, through the two calls, +0x4A1.
    #[test]
    fn set_active_0x007c2190_leaves_in_world_and_the_instance() {
        for (in_world, has_instance) in [(false, false), (false, true), (true, false), (true, true)] {
            let mut s = SoundObjectState {
                in_world,
                has_instance,
                ..Default::default()
            };
            s.set_active(true);
            assert_eq!((s.in_world, s.has_instance), (in_world, has_instance));
            s.set_active(false);
            assert_eq!((s.in_world, s.has_instance), (in_world, has_instance));
        }
    }

    #[test]
    fn the_smallest_holding_reverb_region_gives_the_preset_else_the_areas() {
        let regions = [
            ("hall", true, 20.0, 20.0),
            ("closet", true, 4.0, 4.0),
            ("far", false, 1.0, 1.0),
        ];
        assert_eq!(reverb_preset_at("own", regions), "closet");
        assert_eq!(reverb_preset_at("own", [("far", false, 1.0, 1.0)]), "own");
    }

    // 0x00799380 and 0x00799A80: only the controlled creature moves the music; a leave during a load is lost and the
    // trigger stays held, so a later SetMusicVolumeStateByTag applies at once (0x00799350).
    #[test]
    fn a_music_trigger_obeys_only_the_controlled_creature_and_loses_a_leave_in_a_load() {
        let mut t = MusicVolumeTrigger::from_file(3, 1, 500, 0);
        assert_eq!(t.enter(false), None);
        let order = t.enter(true).unwrap();
        assert_eq!((order.state, order.delay_s), (3, 0.5));
        assert_eq!(t.leave(true, GameMode::Loading), None);
        assert!(t.inside);
        assert_eq!(t.set_state(2).map(|o| o.state), Some(2));
        let order = t.leave(true, GameMode::Explore).unwrap();
        assert_eq!(order.state, 1);
        assert!(!t.inside);
        assert_eq!(t.set_state(4), None);
        assert_eq!(t.enter_state, 4);
    }

    // 0x00799B00 and 0x00799B1A: EnterState and ExitState are stored as read, negatives too.
    #[test]
    fn a_music_trigger_read_keeps_its_states_as_they_are() {
        let t = MusicVolumeTrigger::from_file(-2, 7, 0, 0);
        assert_eq!((t.enter_state, t.exit_state), (-2, 7));
    }

    // 0x00799B29 and 0x00799B56: each delay is its milliseconds times the double 0.001 (0x00AE7118), rounded once to
    // a float.
    #[test]
    fn a_music_trigger_reads_its_delays_as_milliseconds_times_the_double_thousandth() {
        let seconds = |ms: i32| (f64::from(ms) * crate::ai::ai_slice::SECONDS_PER_MS) as f32;
        for ms in [0, 1, 3, 500, 1234, 16_777_217, i32::MAX, -250] {
            let t = MusicVolumeTrigger::from_file(0, 0, ms, ms);
            assert_eq!(t.enter_delay_s, seconds(ms), "{ms}");
            assert_eq!(t.exit_delay_s, seconds(ms), "{ms}");
        }
        let t = MusicVolumeTrigger::from_file(0, 0, 500, 0);
        assert_eq!((t.enter_delay_s, t.exit_delay_s), (0.5, 0.0));
    }

    // 0x00799B42 and 0x00799B60: each delay comes from its own field and touches nothing else.
    #[test]
    fn a_music_triggers_delays_are_read_each_from_its_own_field() {
        let t = MusicVolumeTrigger::from_file(3, 1, 500, 2000);
        assert_eq!(t.enter_delay_s, 0.5);
        assert_eq!(t.exit_delay_s, 2.0);
        assert_eq!((t.enter_state, t.exit_state), (3, 1));
    }

    // 0x00799AD0 does not write +0x520: a trigger just read is not held, so setting its state asks nothing and the
    // first controlled enter asks the enter state after the enter delay.
    #[test]
    fn a_music_trigger_just_read_is_not_held() {
        let mut t = MusicVolumeTrigger::from_file(3, 1, 500, 0);
        assert!(!t.inside);
        assert_eq!(t.set_state(4), None);
        assert_eq!(t.enter(true), Some(MusicStateOrder { state: 4, delay_s: 0.5 }));
    }

    // 0x00799350: the state is stored (+0x510) whether or not the trigger is held.
    #[test]
    fn setting_a_music_triggers_state_always_stores_the_enter_state() {
        let mut t = MusicVolumeTrigger::from_file(3, 1, 500, 250);
        t.set_state(7);
        assert_eq!(t.enter_state, 7);
        t.enter(true);
        t.set_state(9);
        assert_eq!(t.enter_state, 9);
    }

    // 0x00799361: with the inside byte clear, no music change is asked and the byte stays clear.
    #[test]
    fn setting_the_state_of_a_trigger_not_held_asks_no_music() {
        let mut t = MusicVolumeTrigger::from_file(3, 1, 500, 250);
        assert_eq!(t.set_state(7), None);
        assert!(!t.inside);
    }

    // 0x0079936B-0x00799373: with the inside byte set, the enter slot runs with controlled = 1: the new state after the
    // enter delay (+0x518), and the byte stays set.
    #[test]
    fn setting_the_state_of_a_held_trigger_asks_the_new_state_after_the_enter_delay() {
        let mut t = MusicVolumeTrigger::from_file(3, 1, 500, 250);
        t.enter(true);
        assert_eq!(t.set_state(7), Some(MusicStateOrder { state: 7, delay_s: 0.5 }));
        assert!(t.inside);
    }

    // 0x00799350 writes only +0x510 (and OnEnter +0x520): the exit state and the delays stay, so a leave still asks the
    // exit state after the exit delay and a later enter the new state.
    #[test]
    fn setting_the_state_leaves_the_exit_state_and_the_delays() {
        let mut t = MusicVolumeTrigger::from_file(3, 1, 500, 250);
        t.enter(true);
        t.set_state(7);
        assert_eq!(
            t.leave(true, GameMode::Explore),
            Some(MusicStateOrder {
                state: 1,
                delay_s: 0.25
            })
        );
        assert_eq!(t.set_state(8), None);
        assert_eq!(t.enter(true), Some(MusicStateOrder { state: 8, delay_s: 0.5 }));
        assert_eq!((t.exit_state, t.enter_delay_s, t.exit_delay_s), (1, 0.5, 0.25));
    }

    // 0x005B6CD6 and 0x005B6CE0: the delay and the state asked are stored as they are (+0x88, +0x8C).
    #[test]
    fn a_music_intensity_asked_is_the_order_waiting() {
        let mut pending = None;
        set_music_intensity(&mut pending, MusicStateOrder { state: 4, delay_s: 2.5 });
        assert_eq!(pending, Some(MusicStateOrder { state: 4, delay_s: 2.5 }));
    }

    // 0x005B6CD0 reads neither +0x88 nor +0x8C before writing them: the order waiting is replaced whole, whether the new
    // delay is longer, shorter or the same and whether the state is the same.
    #[test]
    fn a_music_intensity_asked_replaces_the_order_waiting_whole() {
        let mut pending = Some(MusicStateOrder { state: 4, delay_s: 0.5 });
        set_music_intensity(&mut pending, MusicStateOrder { state: 1, delay_s: 3.0 });
        assert_eq!(pending, Some(MusicStateOrder { state: 1, delay_s: 3.0 }));
        set_music_intensity(
            &mut pending,
            MusicStateOrder {
                state: 2,
                delay_s: 0.25,
            },
        );
        assert_eq!(
            pending,
            Some(MusicStateOrder {
                state: 2,
                delay_s: 0.25
            })
        );
        set_music_intensity(&mut pending, MusicStateOrder { state: 2, delay_s: 3.0 });
        assert_eq!(pending, Some(MusicStateOrder { state: 2, delay_s: 3.0 }));
    }

    // 0x005B6CD0 tests no delay: one of 0 is stored as 0 and still waits for the controller's update.
    #[test]
    fn a_music_intensity_with_no_delay_is_stored_and_not_applied() {
        let mut pending = Some(MusicStateOrder { state: 4, delay_s: 2.0 });
        set_music_intensity(&mut pending, MusicStateOrder { state: 0, delay_s: 0.0 });
        assert_eq!(pending, Some(MusicStateOrder { state: 0, delay_s: 0.0 }));
    }

    // CCTriggerAudioMusicVolume's slots call SetMusicIntensity with their order (0x00799380, 0x00799A80): a leave
    // straight after an enter leaves only the exit state waiting, after the exit delay alone.
    #[test]
    fn a_music_triggers_leave_after_its_enter_leaves_only_the_exit_order_waiting() {
        let mut t = MusicVolumeTrigger::from_file(3, 1, 500, 250);
        let mut pending = None;
        let enter = t.enter(true).unwrap();
        set_music_intensity(&mut pending, enter);
        let leave = t.leave(true, GameMode::Explore).unwrap();
        set_music_intensity(&mut pending, leave);
        assert_eq!(
            pending,
            Some(MusicStateOrder {
                state: 1,
                delay_s: 0.25
            })
        );
    }

    /// `CCTriggerAudioMusicVolume::OnExit` (0x00799A80): a creature not controlled returns at once (JZ at 0x00799A88):
    /// no order, and the inside byte as it was, set or clear.
    #[test]
    fn on_exit_0x00799a80_ignores_a_creature_not_controlled() {
        let mut t = MusicVolumeTrigger::from_file(3, 1, 500, 250);
        assert_eq!(t.leave(false, GameMode::Explore), None);
        assert!(!t.inside);
        t.enter(true);
        assert_eq!(t.leave(false, GameMode::Explore), None);
        assert!(t.inside);
    }

    /// 0x00799A95: in mode 9, Loading, the leave is dropped: no order, and the inside byte stays set.
    #[test]
    fn on_exit_0x00799a80_does_nothing_while_loading() {
        let mut t = MusicVolumeTrigger::from_file(3, 1, 500, 250);
        t.enter(true);
        assert_eq!(t.leave(true, GameMode::Loading), None);
        assert!(t.inside);
    }

    /// 0x00799A9A to 0x00799ABF: in every other mode, including GetGameMode's -1 with no mode object (0x005D5E7F), the
    /// order is the exit state (+0x514) after the exit delay (+0x51C), not the enter ones.
    #[test]
    fn on_exit_0x00799a80_orders_the_exit_state_and_delay_in_every_mode_but_loading() {
        let modes = [
            GameMode::Invalid,
            GameMode::Explore,
            GameMode::Combat,
            GameMode::Dead,
            GameMode::Gui,
            GameMode::Dialog,
            GameMode::Cutscene,
            GameMode::FlyCam,
            GameMode::Fixed,
            GameMode::Pregame,
            GameMode::Movie,
            GameMode::CharGen,
            GameMode::PartyPicker,
        ];
        for mode in modes {
            let mut t = MusicVolumeTrigger::from_file(3, 1, 500, 250);
            t.enter(true);
            assert_eq!(
                t.leave(true, mode),
                Some(MusicStateOrder {
                    state: 1,
                    delay_s: 0.25
                }),
                "{mode:?}"
            );
        }
    }

    /// 0x00799AC4: the leave clears the inside byte, so a later SetMusicVolumeStateByTag (0x00799350) only changes the
    /// enter state and gives no order.
    #[test]
    fn on_exit_0x00799a80_clears_the_inside_byte_so_a_new_state_waits_for_the_next_enter() {
        let mut t = MusicVolumeTrigger::from_file(3, 1, 500, 250);
        t.enter(true);
        assert!(t.leave(true, GameMode::Explore).is_some());
        assert!(!t.inside);
        assert_eq!(t.set_state(7), None);
        assert_eq!(t.enter_state, 7);
        assert_eq!(t.enter(true).map(|o| o.state), Some(7));
    }

    /// `CCTriggerAudioMusicVolume::OnEnter` (0x00799380): a creature not controlled returns at once (JZ at 0x00799388):
    /// no order, and the inside byte as it was, set or clear.
    #[test]
    fn on_enter_0x00799380_ignores_a_creature_not_controlled() {
        let mut t = MusicVolumeTrigger::from_file(3, 1, 500, 250);
        assert_eq!(t.enter(false), None);
        assert!(!t.inside);
        t.enter(true);
        assert_eq!(t.enter(false), None);
        assert!(t.inside);
    }

    /// 0x00799380: the controlled creature's enter orders the enter state (+0x510) after the enter delay (+0x518), not the
    /// exit's.
    #[test]
    fn on_enter_0x00799380_orders_the_enter_state_after_the_enter_delay() {
        let mut t = MusicVolumeTrigger::from_file(7, 2, 1500, 250);
        assert_eq!(t.enter(true), Some(MusicStateOrder { state: 7, delay_s: 1.5 }));
        // Entering again while inside orders the same again.
        assert_eq!(t.enter(true).map(|o| (o.state, o.delay_s)), Some((7, 1.5)));
    }

    /// 0x00799380 sets +0x520 (0x007993B4): once inside, a SetMusicVolumeStateByTag (0x00799350) runs the enter at once
    /// with the new state.
    #[test]
    fn on_enter_0x00799380_sets_the_inside_byte() {
        let mut t = MusicVolumeTrigger::from_file(3, 1, 500, 250);
        assert_eq!(t.set_state(4), None);
        t.enter(true);
        assert!(t.inside);
        assert_eq!(t.set_state(6), Some(MusicStateOrder { state: 6, delay_s: 0.5 }));
    }

    /// 0x00799380 through SetMusicIntensity (0x005B6E80, `SetIntensity` 0x005B6CD0's two stores): the enter's order replaces
    /// the one waiting, state and delay both, so after a leave and an enter only the enter's waits.
    #[test]
    fn on_enter_0x00799380_replaces_the_order_waiting() {
        let mut t = MusicVolumeTrigger::from_file(3, 1, 500, 250);
        let mut pending = None;
        t.enter(true);
        set_music_intensity(&mut pending, t.leave(true, GameMode::Explore).unwrap());
        set_music_intensity(&mut pending, t.enter(true).unwrap());
        assert_eq!(pending, Some(MusicStateOrder { state: 3, delay_s: 0.5 }));
    }

    // The listener's reverb is a stack by entry: the most recently entered region still occupied wins; the area's
    // preset returns when none is left; a destroyed region sets nothing.
    #[test]
    fn the_listeners_reverb_is_the_last_entered_region_still_occupied() {
        let preset = |id: u32| Some(format!("p{id}"));
        let mut l = ListenerReverb::default();
        assert_eq!(l.enter(1, "p1", false), None);
        assert_eq!(l.enter(1, "p1", true).unwrap().preset, "p1");
        assert_eq!(l.enter(2, "p2", true).unwrap().time, -1.0);
        assert_eq!(l.leave(2, true, preset, Some("area")).unwrap().preset, "p1");
        assert_eq!(l.leave(1, true, preset, Some("area")).unwrap().preset, "area");
        assert_eq!(l.leave(1, true, preset, None).unwrap().preset, "");
        l.enter(3, "p3", true);
        l.destroy_reverb_region(3);
        assert!(l.regions().is_empty());
    }

    fn reverb_in(regions: &[u32]) -> ListenerReverb {
        let mut l = ListenerReverb::default();
        for &r in regions {
            l.enter(r, &format!("p{r}"), true);
        }
        l
    }

    fn named(id: u32) -> Option<String> {
        Some(format!("p{id}"))
    }

    /// `CCTriggerAudioReverb::OnExit` (0x0079AB70): a creature not controlled returns at once (JZ at 0x0079ABA7): no
    /// preset, and the list as it was.
    #[test]
    fn on_exit_0x0079ab70_ignores_a_creature_not_controlled() {
        let mut l = reverb_in(&[1, 2]);
        assert_eq!(l.leave(2, false, named, Some("area")), None);
        assert_eq!(l.regions(), [1, 2]);
    }

    /// 0x0079ABDA: `ListRemoveValue` (0x00745230, `std::list::remove`) takes every copy of the id, wherever it stands.
    #[test]
    fn on_exit_0x0079ab70_removes_every_copy_of_the_region() {
        let mut l = reverb_in(&[1, 2, 1, 3, 1]);
        assert_eq!(l.leave(1, true, named, Some("area")).unwrap().preset, "p3");
        assert_eq!(l.regions(), [2, 3]);
    }

    /// 0x0079ABEF: the top of the list (`ECStack::Top` 0x00469870, the head's previous node) is the newest region left,
    /// and its preset is set with the time -1 (0x00AE2E00), not the one left nor the oldest.
    #[test]
    fn on_exit_0x0079ab70_sets_the_newest_remaining_regions_preset_cross_fading() {
        let mut l = reverb_in(&[1, 2, 3]);
        assert_eq!(
            l.leave(2, true, named, Some("area")),
            Some(ReverbOrder {
                preset: "p3".into(),
                time: -1.0
            })
        );
        assert_eq!(l.regions(), [1, 3]);
        assert_eq!(l.leave(3, true, named, Some("area")).unwrap().preset, "p1");
    }

    /// 0x0079AC75: with the list empty the area's own preset (`CCArea::ApplyReverbPreset` 0x0067A080) is set, time -1.
    #[test]
    fn on_exit_0x0079ab70_returns_to_the_areas_preset_when_no_region_is_left() {
        let mut l = reverb_in(&[4]);
        assert_eq!(
            l.leave(4, true, named, Some("area")),
            Some(ReverbOrder {
                preset: "area".into(),
                time: -1.0
            })
        );
        assert!(l.regions().is_empty());
    }

    /// 0x0079AC19: a top region whose trigger is no longer found sets nothing, and the removal stands.
    #[test]
    fn on_exit_0x0079ab70_sets_nothing_when_the_top_regions_trigger_is_gone() {
        let mut l = reverb_in(&[1, 2]);
        assert_eq!(l.leave(2, true, |_| None, Some("area")), None);
        assert_eq!(l.regions(), [1]);
    }

    /// `CCTriggerAudioReverb::OnEnter` (0x0079B3D0): a creature not controlled returns at once (JZ at 0x0079B3D8): no
    /// preset, and the list as it was.
    #[test]
    fn on_enter_0x0079b3d0_ignores_a_creature_not_controlled() {
        let mut l = reverb_in(&[1]);
        assert_eq!(l.enter(2, "p2", false), None);
        assert_eq!(l.regions(), [1]);
    }

    /// 0x0079B3DA: the controlled creature sets the trigger's own preset with the time -1 (0x00AE2E00), a cross-fade.
    #[test]
    fn on_enter_0x0079b3d0_sets_the_regions_preset_cross_fading() {
        let mut l = ListenerReverb::default();
        assert_eq!(
            l.enter(4, "cave", true),
            Some(ReverbOrder {
                preset: "cave".into(),
                time: -1.0
            })
        );
    }

    /// No priority and no look at the top: the region entered sets its preset over any already stood in.
    #[test]
    fn on_enter_0x0079b3d0_sets_its_preset_over_the_regions_already_in() {
        let mut l = reverb_in(&[1, 2]);
        assert_eq!(l.enter(3, "p3", true).unwrap().preset, "p3");
        assert_eq!(l.regions(), [1, 2, 3]);
    }

    /// 0x0079B429: the id goes to the back of the list, so a leave of another region falls back to it first.
    #[test]
    fn on_enter_0x0079b3d0_appends_the_region_at_the_back() {
        let mut l = reverb_in(&[1, 2]);
        l.enter(3, "p3", true);
        assert_eq!(l.regions(), [1, 2, 3]);
        assert_eq!(l.leave(2, true, named, Some("area")).unwrap().preset, "p3");
    }

    /// `push_back` (0x00698C30) searches nothing: an id already in the list is appended again, and the leave
    /// (`ListRemoveValue` 0x00745230) then takes every copy.
    #[test]
    fn on_enter_0x0079b3d0_appends_an_id_already_in_the_list_again() {
        let mut l = reverb_in(&[1, 2]);
        l.enter(1, "p1", true);
        assert_eq!(l.regions(), [1, 2, 1]);
        assert_eq!(l.leave(1, true, named, Some("area")).unwrap().preset, "p2");
        assert_eq!(l.regions(), [2]);
    }

    /// `~CCTriggerAudioReverb` (0x0079AF50): every copy of the destroyed region's id leaves the list (`ListRemoveValue`
    /// 0x00745230 at 0x0079AFCE), the others untouched.
    #[test]
    fn destroy_0x0079af50_removes_every_copy_of_the_region_only() {
        let mut l = reverb_in(&[3, 1, 3, 2, 3]);
        l.destroy_reverb_region(3);
        assert_eq!(l.regions(), [1, 2]);
    }

    /// 0x0079AF50 calls no `SetReverbPreset`: the destruction hands back no order, even of the top region, so the
    /// listener's reverb stays as it was.
    #[test]
    fn destroy_0x0079af50_sets_no_preset() {
        let destroy: fn(&mut ListenerReverb, u32) = ListenerReverb::destroy_reverb_region;
        let mut l = reverb_in(&[1, 2]);
        destroy(&mut l, 2);
        assert_eq!(l.regions(), [1]);
    }

    /// After a destruction the rest keep their order: the next leave sets the newest one left, never the destroyed one.
    #[test]
    fn destroy_0x0079af50_keeps_the_others_order_for_the_next_leave() {
        let mut l = reverb_in(&[1, 2, 3, 4]);
        l.destroy_reverb_region(4);
        assert_eq!(l.regions(), [1, 2, 3]);
        assert_eq!(l.leave(2, true, named, Some("area")).unwrap().preset, "p3");
        assert_eq!(l.leave(3, true, named, Some("area")).unwrap().preset, "p1");
    }

    /// An id not in the list changes nothing (`ListRemoveValue` finds none; an empty list returns at 0x00745234).
    #[test]
    fn destroy_0x0079af50_of_a_region_not_in_the_list_changes_nothing() {
        let mut l = reverb_in(&[1, 2]);
        l.destroy_reverb_region(9);
        assert_eq!(l.regions(), [1, 2]);
        let mut empty = ListenerReverb::default();
        empty.destroy_reverb_region(9);
        assert!(empty.regions().is_empty());
    }

    /// 0x0079ABBB: a trigger with no area sets the empty name (0x0079AC7C), time -1.
    #[test]
    fn on_exit_0x0079ab70_with_no_area_sets_the_empty_name() {
        let mut l = ListenerReverb::default();
        assert_eq!(
            l.leave(5, true, named, None),
            Some(ReverbOrder {
                preset: String::new(),
                time: -1.0
            })
        );
    }

    // SetReverb 0x005C35F0: the listener's preset is group 1's; a preset already on another group swaps that group to
    // group 1's old one, fading, so no two groups hold one preset.
    #[test]
    fn the_listeners_preset_never_sits_on_two_groups() {
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&["a".into(), "b".into(), "c".into()]);
        assert!(g.set_reverb("b", -1.0));
        assert_eq!((g.name(1), g.name(2)), ("b", "a"));
        // The old name not configured: the others are refilled from the configured names.
        assert!(g.set_reverb("z", 0.0));
        assert_eq!(g.name(1), "z");
        assert!(g.set_reverb("a", 0.0));
        assert_eq!(g.name(1), "a");
        assert_ne!(g.name(2), "a");
        assert_ne!(g.name(3), "a");
    }

    // The fade lasts 0.33 s whatever the frame, and an immediate set runs one too (+0x198 = 1 at 0x005C26FA, before
    // the gate is tested): the preset blended with itself.
    #[test]
    fn a_reverb_fade_lasts_a_third_of_a_second_even_after_a_zero_gate() {
        let mut g = ReverbGroups::default();
        assert_eq!(g.set_reverb_channel_group_preset(1, "x", 0.0), Some(ReverbApply::Now));
        assert_eq!(g.update_fade(0.1).len(), 1);
        for (time, apply) in [(0.0, ReverbApply::Now), (-1.0, ReverbApply::Fade)] {
            assert_eq!(g.set_reverb_channel_group_preset(1, "y", time), Some(apply));
            let mut t = 0.0;
            let mut last = 0.0;
            while let Some(&(_, p)) = g.update_fade(0.1).first() {
                t += 0.1;
                last = p;
            }
            assert!((0.3..0.45).contains(&t) && last == 1.0, "{t} {last}");
        }
    }

    // ReverbChannelGroup_BlendInt 0x005BFC00: start + (target - start) * progress, from the start at 0 to the target at 1,
    // either way round.
    #[test]
    fn blend_int_runs_from_the_start_at_nought_to_the_target_at_one() {
        assert_eq!(blend_int(100, 200, 0.0), 100);
        assert_eq!(blend_int(100, 200, 1.0), 200);
        assert_eq!(blend_int(100, 200, 0.25), 125);
        assert_eq!(blend_int(200, 100, 0.25), 175);
        assert_eq!(blend_int(-10000, 0, 0.5), -5000);
    }

    // The progress is 1 less the group's fade still to run (+0x198), as update_fade hands it on: half the fade run is
    // halfway, the whole fade is the target.
    #[test]
    fn blend_int_takes_the_progress_of_the_groups_fade() {
        let mut g = ReverbGroups::default();
        assert_eq!(g.set_reverb_channel_group_preset(1, "x", -1.0), Some(ReverbApply::Fade));
        let half = g.update_fade(REVERB_BLEND_S / 2.0);
        assert_eq!(half, vec![(1, 0.5)]);
        assert_eq!(blend_int(0, 11, half[0].1), 5);
        let done = g.update_fade(REVERB_BLEND_S / 2.0);
        assert_eq!(done, vec![(1, 1.0)]);
        assert_eq!(blend_int(-10000, -2000, done[0].1), -2000);
    }

    // The blend is cut toward zero (_ftol2_sse), never rounded to the nearest.
    #[test]
    fn blend_int_cuts_toward_zero() {
        assert_eq!(blend_int(0, 11, 0.5), 5);
        assert_eq!(blend_int(0, -11, 0.5), -5);
        assert_eq!(blend_int(0, 10, 0.99), 9);
        assert_eq!(blend_int(0, -10, 0.99), -9);
    }

    // The start is rounded to a float before the blend (0x005BFC04): 2^24 + 1 enters as 2^24, even at progress 0.
    #[test]
    fn blend_int_rounds_the_start_to_a_float_first() {
        let start = (1 << 24) + 1;
        assert_eq!(blend_int(start, start, 0.0), 1 << 24);
    }

    // The target is taken as the integer it is (0x005BFC12): from 0 toward 2^24 + 1 by just under 2^-24 the blend is
    // 1 - 2^-48, which the float rounds to 1; a target rounded to 2^24 first would give 1 - 2^-24, cut to 0.
    #[test]
    fn blend_int_takes_the_target_exactly() {
        let progress = ((1u32 << 24) - 1) as f64 / (1u64 << 48) as f64;
        assert_eq!(blend_int(0, (1 << 24) + 1, progress), 1);
    }

    // The blend is worked at double precision and rounded to a float once (0x005BFC24): 1 + 25165824 * (2/3 as a float)
    // is 16777217.5, which rounds to 16777218; rounding the product first (16777216) would give a tie, kept at 16777216.
    #[test]
    fn blend_int_rounds_the_blend_to_a_float_once() {
        assert_eq!(blend_int(1, 1 + 3 * (1 << 23), f64::from(2.0f32 / 3.0)), 16_777_218);
    }

    fn names(g: &ReverbGroups) -> (&str, &str, &str) {
        (g.name(1), g.name(2), g.name(3))
    }

    // The groups whose last set fades (a set sent at once runs its fade's clock too, so the clock does not tell).
    fn fading(g: &mut ReverbGroups) -> Vec<usize> {
        (1..REVERB_GROUPS)
            .filter(|&i| g.last_set(i).apply == Some(ReverbApply::Fade))
            .collect()
    }

    fn list(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    // CContentRenderer_FMOD::SetReverbPresets 0x005C37F0: name i goes on group i + 1.
    #[test]
    fn set_reverb_presets_puts_each_name_on_its_group() {
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&list(&["a", "b", "c"]));
        assert_eq!(names(&g), ("a", "b", "c"));
        assert_eq!(g.name(0), "");
    }

    // Each group is set with a time of 0: the presets are sent at once, a fade already running included.
    #[test]
    fn set_reverb_presets_sends_the_presets_at_once() {
        let mut g = ReverbGroups::default();
        g.set_reverb_channel_group_preset(1, "x", -1.0);
        g.set_reverb_channel_group_preset(2, "y", -1.0);
        g.set_reverb_presets(&list(&["a", "b", "c"]));
        for group in 1..REVERB_GROUPS {
            assert_eq!(g.last_set(group).apply, Some(ReverbApply::Now), "{group}");
        }
    }

    // The names become the configured three that SetReverb swaps and refills from: group 1's old "a" is configured, so
    // the group holding the new name takes it.
    #[test]
    fn set_reverb_presets_configures_the_names_set_reverb_reads() {
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&list(&["a", "b", "c"]));
        assert!(g.set_reverb("b", -1.0));
        assert_eq!(names(&g), ("b", "a", "c"));
    }

    // A short list leaves the missing names empty: groups 2 and 3 hold "", and "" is configured (group 2 holding the
    // new listener's "" takes the configured old "a").
    #[test]
    fn set_reverb_presets_leaves_the_names_past_a_short_list_empty() {
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&list(&["b", "b", "c"]));
        g.set_reverb_presets(&list(&["a"]));
        assert_eq!(names(&g), ("a", "", ""));
        assert!(g.set_reverb("", -1.0));
        assert_eq!(names(&g), ("", "a", ""));
        let mut e = ReverbGroups::default();
        e.set_reverb_presets(&[]);
        assert_eq!(names(&e), ("", "", ""));
    }

    // Names past the third are ignored: "d" is neither on a group nor configured (group 1's old "d" is not swapped
    // back; the configured names refill instead).
    #[test]
    fn set_reverb_presets_ignores_names_past_the_third() {
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&list(&["a", "b", "c", "d"]));
        assert_eq!(names(&g), ("a", "b", "c"));
        assert_eq!(g.find_reverb_channel_group_index("d"), None);
        g.set_reverb_channel_group_preset(1, "d", 0.0);
        g.set_reverb_channel_group_preset(2, "x", 0.0);
        assert!(g.set_reverb("x", 0.0));
        assert_eq!(names(&g), ("x", "a", "b"));
    }

    // A later call replaces every slot: the old configured "a" is gone, so SetReverb refills from the new names.
    #[test]
    fn set_reverb_presets_replaces_every_slot() {
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&list(&["a", "b", "c"]));
        g.set_reverb_presets(&list(&["d"]));
        assert_eq!(names(&g), ("d", "", ""));
        g.set_reverb_channel_group_preset(1, "a", 0.0);
        g.set_reverb_channel_group_preset(2, "x", 0.0);
        assert!(g.set_reverb("x", 0.0));
        assert_eq!(names(&g), ("x", "d", ""));
    }

    // CContentRenderer_FMOD::SetReverb 0x005C35F0: group 1 takes the name with the caller's time, and true comes back.
    #[test]
    fn set_reverb_gives_group_one_the_name_with_the_callers_time() {
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&["a".into(), "b".into(), "c".into()]);
        assert!(g.set_reverb("z", -1.0));
        assert_eq!(g.name(1), "z");
        assert!(fading(&mut g).contains(&1));
    }

    // Neither group 2 nor 3 holds the name: they keep their presets.
    #[test]
    fn set_reverb_leaves_groups_two_and_three_when_neither_holds_the_name() {
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&["a".into(), "b".into(), "c".into()]);
        assert!(g.set_reverb("z", 0.0));
        assert_eq!(names(&g), ("z", "b", "c"));
    }

    // Group 2 is looked at before group 3: with both holding the name, only group 2 takes the old one.
    #[test]
    fn set_reverb_deals_with_group_two_before_group_three() {
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&["a".into(), "b".into(), "c".into()]);
        g.set_reverb_channel_group_preset(2, "x", 0.0);
        g.set_reverb_channel_group_preset(3, "x", 0.0);
        assert!(g.set_reverb("x", 0.0));
        assert_eq!(names(&g), ("x", "a", "x"));
    }

    // The old name read before group 1 is set, and configured: the group that held the name takes it, faded to (-1).
    #[test]
    fn set_reverb_swaps_a_configured_old_name_onto_the_group_holding_the_name_with_a_fade() {
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&["a".into(), "b".into(), "c".into()]);
        assert!(g.set_reverb("c", 0.0));
        assert_eq!(names(&g), ("c", "b", "a"));
        assert!(fading(&mut g).contains(&3));
    }

    // The old name not configured: groups 2 and 3 take, in order, the configured names other than the name, with the
    // caller's time.
    #[test]
    fn set_reverb_refills_from_the_configured_names_when_the_old_one_is_not_configured() {
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&["a".into(), "b".into(), "c".into()]);
        assert!(g.set_reverb("z", 0.0));
        assert!(g.set_reverb("b", -1.0));
        assert_eq!(names(&g), ("b", "a", "c"));
        let f = fading(&mut g);
        assert!(f.contains(&2) && f.contains(&3), "{f:?}");
    }

    // The refill stops once group 3 is set: with no configured name equal to the name, the third is never used.
    #[test]
    fn set_reverb_refills_no_further_than_group_three() {
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&["a".into(), "b".into(), "c".into()]);
        g.set_reverb_channel_group_preset(1, "y", 0.0);
        g.set_reverb_channel_group_preset(2, "x", 0.0);
        assert!(g.set_reverb("x", 0.0));
        assert_eq!(names(&g), ("x", "a", "b"));
        assert_eq!(g.find_reverb_channel_group_index("c"), None);
    }

    // The names compare exactly: "B" is not "b", so group 2 holding "b" is not touched.
    #[test]
    fn set_reverb_compares_names_exactly() {
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&["a".into(), "b".into(), "c".into()]);
        assert!(g.set_reverb("B", 0.0));
        assert_eq!(names(&g), ("B", "b", "c"));
    }

    // SoundManager::SetReverbPreset 0x005B7790 hands the name and time to the renderer's SetReverb (slot +0x38, call at
    // 0x005B77C3): an area's cut (time 0) sends group 1's preset at once, a trigger's enter or leave (-1) fades to it.
    #[test]
    fn sound_manager_set_reverb_preset_gives_group_one_the_name_with_the_callers_time() {
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&list(&["a", "b", "c"]));
        g.set_reverb("hall", 0.0);
        assert_eq!(g.name(1), "hall");
        assert_eq!(g.last_set(1).apply, Some(ReverbApply::Now));
        g.set_reverb("cave", -1.0);
        assert_eq!(g.name(1), "cave");
        assert_eq!(g.last_set(1).apply, Some(ReverbApply::Fade));
        assert_eq!(g.fade_progress(1), Some(0.0));
        g.update_fade(REVERB_BLEND_S / 2.0);
        assert_eq!(g.fade_progress(1), Some(0.5));
    }

    // It returns the renderer's bool (0x005B77C5, 0x005B7836): true, group 1 being always set, whatever the name.
    #[test]
    fn sound_manager_set_reverb_preset_returns_true_when_group_one_is_set() {
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&list(&["a", "b", "c"]));
        assert!(g.set_reverb("hall", 0.0));
        assert!(g.set_reverb("", -1.0));
        assert!(g.set_reverb("b", -1.0));
    }

    // On success every live event's send is applied again (0x005B77F0..0x005B7825, ApplyReverbInstance 0x005B69D0): one
    // with no preset of its own follows group 1, now holding the new name, and one whose preset a group holds stays there.
    #[test]
    fn sound_manager_set_reverb_preset_resends_every_event_by_the_new_groups() {
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&list(&["a", "b", "c"]));
        g.set_reverb("hall", 0.0);
        assert_eq!(reverb_send("x/amb/wind", "", false, &g), ReverbSend::Instance(0));
        assert_eq!(reverb_send("x/amb/drip", "hall", false, &g), ReverbSend::Instance(0));
        assert_eq!(reverb_send("x/amb/drip", "b", false, &g), ReverbSend::Instance(1));
        g.set_reverb("cave", -1.0);
        assert_eq!(reverb_send("x/amb/wind", "", false, &g), ReverbSend::Instance(0));
        // "hall" is held by no group now: the event falls back to group 1.
        assert_eq!(reverb_send("x/amb/drip", "hall", false, &g), ReverbSend::Instance(0));
        assert_eq!(reverb_send("x/amb/drip", "c", false, &g), ReverbSend::Instance(2));
        // A dry event stays dry.
        assert_eq!(reverb_send("x/music/theme", "", true, &g), ReverbSend::Dry);
    }

    // The swap SetReverb makes moves the events of the swapped names: group 1 takes "c" from group 3, which takes the
    // configured old "a", so an event of "c" moves to instance 0 and one of "a" to instance 2.
    #[test]
    fn sound_manager_set_reverb_preset_moves_events_with_the_swapped_names() {
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&list(&["a", "b", "c"]));
        assert_eq!(reverb_send("x/amb/drip", "a", false, &g), ReverbSend::Instance(0));
        assert_eq!(reverb_send("x/amb/drip", "c", false, &g), ReverbSend::Instance(2));
        assert!(g.set_reverb("c", 0.0));
        assert_eq!(names(&g), ("c", "b", "a"));
        assert_eq!(reverb_send("x/amb/drip", "c", false, &g), ReverbSend::Instance(0));
        assert_eq!(reverb_send("x/amb/drip", "a", false, &g), ReverbSend::Instance(2));
        assert_eq!(reverb_send("x/amb/drip", "b", false, &g), ReverbSend::Instance(1));
    }

    // The name kept as the manager's current preset (+0x74, 0x005B782F) is the name group 1 holds after the call, a swap
    // or a refill of groups 2 and 3 included.
    #[test]
    fn sound_manager_set_reverb_preset_keeps_the_name_group_one_holds() {
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&list(&["a", "b", "c"]));
        for name in ["c", "z", "b", "", "a"] {
            assert!(g.set_reverb(name, -1.0));
            assert_eq!(g.name(1), name);
        }
    }

    // SetReverbChannelGroupPreset 0x005C30A0: only groups 1 to 3 are taken (0 < index < size, 0x005C30C2/0x005C30C6);
    // group 0 and those past the last are refused and nothing changes.
    #[test]
    fn set_reverb_channel_group_preset_refuses_group_nought_and_groups_past_the_last() {
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&list(&["a", "b", "c"]));
        g.set_reverb_channel_group_preset(2, "y", -1.0);
        g.update_fade(REVERB_BLEND_S / 2.0);
        let before = g.clone();
        for group in [0, REVERB_GROUPS, REVERB_GROUPS + 1, usize::MAX] {
            assert_eq!(g.set_reverb_channel_group_preset(group, "z", -1.0), None, "{group}");
            assert_eq!(g.set_reverb_channel_group_preset(group, "z", 0.0), None, "{group}");
        }
        assert_eq!(g, before);
        assert_eq!(g.name(0), "");
        assert_eq!(g.find_reverb_channel_group_index("z"), None);
        assert_eq!(g.fade_progress(0), None);
        assert_eq!(g.last_set(0), ReverbSet::default());
        for group in 1..REVERB_GROUPS {
            assert!(g.set_reverb_channel_group_preset(group, "z", 0.0).is_some(), "{group}");
        }
    }

    // CContentRenderer_FMOD::Init 0x005C54B0 makes four groups by index: `0_master` at 0 (0x005C58E7), `1_masterDSP`
    // at 1 (0x005C5933) and the two `%d_slaveDSP` at 2 and 3 (0x005C5995). The master is no reverb: presets go to
    // groups 1 to 3, each its own, and there is no fifth.
    #[test]
    fn init_makes_four_reverb_groups_of_which_the_last_three_take_presets() {
        assert_eq!(crate::audio::REVERB_GROUPS, 4);
        let mut g = crate::audio::ReverbGroups::default();
        for group in 0..crate::audio::REVERB_GROUPS {
            assert_eq!(g.name(group), "", "a new group holds no preset: {group}");
            assert_eq!(g.fade_progress(group), None, "{group}");
        }
        assert_eq!(g.set_reverb_channel_group_preset(0, "master", 0.0), None, "0_master");
        for (group, preset) in [(1, "one"), (2, "two"), (3, "three")] {
            assert!(
                g.set_reverb_channel_group_preset(group, preset, 0.0).is_some(),
                "{group}"
            );
        }
        assert_eq!(
            g.set_reverb_channel_group_preset(4, "five", 0.0),
            None,
            "no fifth group"
        );
        assert_eq!(g.name(0), "");
        assert_eq!((g.name(1), g.name(2), g.name(3)), ("one", "two", "three"));
        assert_eq!(g.name(4), "");
        assert_eq!(g.find_reverb_channel_group_index("two"), Some(2));
    }

    // ReverbChannelGroup_CreateGroupAndDSP 0x005BFB40 stores the group's index (+0x1A0, 0x005BFB53) whatever order the
    // groups are made or set in: a preset on group g sends to FMOD reverb instance g - 1.
    #[test]
    fn create_group_and_dsp_keeps_each_groups_index_as_its_reverb_instance() {
        let mut g = ReverbGroups::default();
        for (group, preset) in [(3, "c"), (1, "a"), (2, "b")] {
            assert!(
                g.set_reverb_channel_group_preset(group, preset, 0.0).is_some(),
                "{group}"
            );
        }
        assert_eq!(reverb_send("amb/x", "a", false, &g), ReverbSend::Instance(0));
        assert_eq!(reverb_send("amb/x", "b", false, &g), ReverbSend::Instance(1));
        assert_eq!(reverb_send("amb/x", "c", false, &g), ReverbSend::Instance(2));
        assert_eq!(g.find_reverb_channel_group_index("c"), Some(3));
    }

    // 0x005BFB40 with no parent and no DSP (0x005BFB59/0x005BFB5D) takes FMOD's master channel group itself
    // (getMasterChannelGroup, 0x005BFB6B): group 0, `0_master`, is no reverb. It takes no preset, and an event whose
    // preset nothing else holds goes to group 1's instance, never to the master.
    #[test]
    fn create_group_and_dsp_makes_group_nought_the_master_and_no_reverb() {
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&["a".to_owned(), "b".to_owned(), "c".to_owned()]);
        assert_eq!(g.set_reverb_channel_group_preset(0, "master", 0.0), None);
        assert_eq!(g.set_reverb_channel_group_preset(0, "master", -1.0), None);
        assert_eq!(g.name(0), "");
        assert_eq!(g.fade_progress(0), None);
        assert_eq!(g.last_set(0), ReverbSet::default());
        assert_eq!(g.find_reverb_channel_group_index("master"), None);
        assert_eq!(reverb_send("amb/x", "master", false, &g), ReverbSend::Instance(0));
        assert!(g.update_fade(0.01).iter().all(|&(group, _)| group != 0));
    }

    // 0x005BFB40 makes its reverb DSP only when the last argument is set (0x005BFBA0), and CreateReverbChannelGroup
    // 0x005C4140 always passes 0 (0x005C41DA): no group carries a DSP of the game's, and the only reverb an event reaches
    // is one of FMOD's global instances, one for each of groups 1 to 3.
    #[test]
    fn create_group_and_dsp_gives_no_group_a_dsp_so_every_send_is_one_of_fmods_instances() {
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&["a".to_owned(), "b".to_owned(), "c".to_owned()]);
        let instances = (REVERB_GROUPS - 1) as u8;
        for preset in ["", "a", "b", "c", "none"] {
            match reverb_send("amb/x", preset, false, &g) {
                ReverbSend::Instance(i) => assert!(i < instances, "{preset}: {i}"),
                other => panic!("{preset}: {other:?}"),
            }
        }
        let mut reached: Vec<_> = ["a", "b", "c"]
            .iter()
            .map(|p| reverb_send("amb/x", p, false, &g))
            .collect();
        reached.dedup();
        assert_eq!(reached.len(), REVERB_GROUPS - 1);
    }

    // Init starts the event system with the settings' +0x1C as maxchannels (0x005C5841; the retries read it again,
    // 0x005C5876 and 0x005C58A8): the "Virtual Channels" value whole, and no bound where the table lacks the row.
    #[test]
    fn init_takes_maxchannels_from_the_virtual_channels_row() {
        let with = |row| crate::audio::SoundSettings::from_values(None, None, row, None, None).virtual_channels;
        assert_eq!(with(Some(64.0)), Some(64));
        assert_eq!(with(Some(1.0)), Some(1));
        assert_eq!(with(None), None, "no row, no bound");
        let others = crate::audio::SoundSettings::from_values(Some(-6.0), Some(3.0), None, Some(2.0), Some(0.5));
        assert_eq!(others.virtual_channels, None, "no other row gives the bound");
    }

    // An accepted group takes the name given (0x005C26DD), whatever it held, and no other group does.
    #[test]
    fn set_reverb_channel_group_preset_gives_the_group_the_name() {
        let mut g = ReverbGroups::default();
        for i in 1..REVERB_GROUPS {
            assert!(g.set_reverb_channel_group_preset(i, &format!("p{i}"), 0.0).is_some());
        }
        assert_eq!(names(&g), ("p1", "p2", "p3"));
        g.set_reverb_channel_group_preset(2, "Hall", -1.0);
        assert_eq!(names(&g), ("p1", "Hall", "p3"));
        g.set_reverb_channel_group_preset(2, "", 0.5);
        assert_eq!(names(&g), ("p1", "", "p3"));
    }

    // A time not at least 0 (below 0 or NaN: FCOM at 0x005C30F5, C0 tested at 0x005C30F9) becomes the gate 0.33
    // (0x00AFF1C8), so it fades; a time of 0 or more is the gate: 0 is sent at once (-0 too, it is not below 0 and
    // compares equal to it), any time above 0 fades.
    #[test]
    fn set_reverb_channel_group_preset_takes_a_time_below_nought_or_nan_as_a_fade() {
        let mut g = ReverbGroups::default();
        for time in [
            -1.0,
            -0.001,
            f32::NEG_INFINITY,
            f32::NAN,
            0.001,
            0.5,
            5.0,
            f32::INFINITY,
        ] {
            assert_eq!(
                g.set_reverb_channel_group_preset(1, "x", time),
                Some(ReverbApply::Fade),
                "{time}"
            );
            assert_eq!(g.last_set(1).apply, Some(ReverbApply::Fade), "{time}");
        }
        for time in [0.0, -0.0] {
            assert_eq!(
                g.set_reverb_channel_group_preset(1, "x", time),
                Some(ReverbApply::Now),
                "{time}"
            );
            assert_eq!(g.last_set(1).apply, Some(ReverbApply::Now), "{time}");
        }
    }

    // The fade runs REVERB_BLEND_S whatever the time passed (UpdateFade divides by the group's +0x19C at 0x005C09C9,
    // never by the time): half of it is halfway, for a long time, a short one, the default and an immediate set alike.
    #[test]
    fn set_reverb_channel_group_preset_fades_over_the_blend_time_whatever_the_time() {
        for time in [5.0, 0.01, -1.0, 0.0] {
            let mut g = ReverbGroups::default();
            g.set_reverb_channel_group_preset(3, "x", time);
            assert_eq!(g.update_fade(REVERB_BLEND_S / 2.0), vec![(3, 0.5)], "{time}");
            assert_eq!(g.update_fade(REVERB_BLEND_S / 2.0), vec![(3, 1.0)], "{time}");
            assert!(g.update_fade(REVERB_BLEND_S).is_empty(), "{time}");
            assert_eq!(g.fade_progress(3), None, "{time}");
        }
    }

    // ReverbChannelGroup_SetPreset 0x005C23E0 assigns the name to the group (0x005C26DD) whatever it resolves to and
    // however it applies: empty, unknown, at once or fading, the group holds the name it was given.
    #[test]
    fn reverb_channel_group_set_preset_gives_the_group_the_name_however_it_applies() {
        let mut g = ReverbGroups::default();
        for (name, time) in [("hall", 0.0), ("nowhere", -1.0), ("force_generic", 2.0), ("", 0.0)] {
            assert!(g.set_reverb_channel_group_preset(2, name, time).is_some(), "{name}");
            assert_eq!(g.name(2), name);
        }
        assert_eq!((g.name(1), g.name(3)), ("", ""));
    }

    // ReverbChannelGroup_UpdateFade 0x005C09A0 runs only for a group whose +0x198 is above 0 (0x005C09B0): one never
    // set, or whose fade has ended, is not sent and its fade stays ended, however long the frame.
    #[test]
    fn update_fade_leaves_a_group_with_no_fade_alone() {
        let mut g = ReverbGroups::default();
        assert!(g.update_fade(0.1).is_empty());
        assert!(g.update_fade(10.0).is_empty());
        g.set_reverb_channel_group_preset(1, "x", -1.0);
        assert_eq!(g.update_fade(REVERB_BLEND_S), vec![(1, 1.0)]);
        for dt in [0.0, 0.1, 10.0] {
            assert!(g.update_fade(dt).is_empty(), "{dt}");
            assert_eq!(g.fade_progress(1), None, "{dt}");
        }
        assert_eq!((g.fade_progress(2), g.fade_progress(3)), (None, None));
    }

    // Each frame takes dt over the group's +0x19C (REVERB_BLEND_S) off the fade (0x005C09C9..0x005C09DD): the frames
    // add up, uneven or not, a frame of no time takes nothing, and the fade is over when they come to REVERB_BLEND_S.
    #[test]
    fn update_fade_takes_dt_over_the_blend_time_off_the_fade() {
        let mut g = ReverbGroups::default();
        g.set_reverb_channel_group_preset(2, "x", -1.0);
        assert_eq!(g.update_fade(0.0), vec![(2, 0.0)]);
        assert_eq!(g.update_fade(REVERB_BLEND_S / 2.0), vec![(2, 0.5)]);
        assert_eq!(g.update_fade(REVERB_BLEND_S / 8.0), vec![(2, 0.625)]);
        assert_eq!(g.update_fade(0.0), vec![(2, 0.625)]);
        assert_eq!(g.update_fade(REVERB_BLEND_S / 8.0), vec![(2, 0.75)]);
        assert_eq!(g.fade_progress(2), Some(0.75));
        assert_eq!(g.update_fade(REVERB_BLEND_S / 4.0), vec![(2, 1.0)]);
        assert_eq!(g.fade_progress(2), None);
    }

    // Every accepted set starts the group's fade anew (+0x198 = 1 at 0x005C26FA, before the gate is tested): the
    // progress is 0 just after it, at once or fading, and a set during a fade starts it over.
    #[test]
    fn set_reverb_channel_group_preset_starts_the_fade_anew_at_every_set() {
        let mut g = ReverbGroups::default();
        assert_eq!(g.fade_progress(1), None);
        g.set_reverb_channel_group_preset(1, "x", 0.0);
        assert_eq!(g.fade_progress(1), Some(0.0));
        g.update_fade(REVERB_BLEND_S / 2.0);
        assert_eq!(g.fade_progress(1), Some(0.5));
        g.set_reverb_channel_group_preset(1, "y", -1.0);
        assert_eq!(g.fade_progress(1), Some(0.0));
        g.update_fade(REVERB_BLEND_S / 2.0);
        g.set_reverb_channel_group_preset(1, "z", 0.0);
        assert_eq!(g.fade_progress(1), Some(0.0));
        assert_eq!(g.fade_progress(2), None);
    }

    // Setting the name the group holds is a full set: nothing compares it with the old name, so it counts as a new set
    // (the host takes the preset again) and the fade starts over.
    #[test]
    fn set_reverb_channel_group_preset_of_the_name_held_is_a_new_set() {
        let mut g = ReverbGroups::default();
        g.set_reverb_channel_group_preset(2, "cave", -1.0);
        let first = g.last_set(2);
        g.update_fade(REVERB_BLEND_S / 2.0);
        assert_eq!(
            g.set_reverb_channel_group_preset(2, "cave", -1.0),
            Some(ReverbApply::Fade)
        );
        let second = g.last_set(2);
        assert_ne!(second, first);
        assert_eq!(g.fade_progress(2), Some(0.0));
        g.set_reverb_channel_group_preset(2, "cave", 0.0);
        assert_ne!(g.last_set(2), second);
        assert_eq!(g.last_set(2).apply, Some(ReverbApply::Now));
        assert_eq!(g.name(2), "cave");
    }

    // SetReverb 0x005C35F0 over it: the listener's cut (0) and the swap's fade (-1) each reach their own group as given.
    #[test]
    fn set_reverb_channel_group_preset_under_set_reverb_cuts_group_one_and_fades_the_swap() {
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&list(&["a", "b", "c"]));
        assert!(g.set_reverb("c", 0.0));
        assert_eq!(g.last_set(1).apply, Some(ReverbApply::Now));
        assert_eq!(g.last_set(3).apply, Some(ReverbApply::Fade));
        assert_eq!((g.fade_progress(1), g.fade_progress(3)), (Some(0.0), Some(0.0)));
    }

    // FindReverbChannelGroupIndex 0x005C18C0: a group holding the name is found at its index.
    #[test]
    fn find_reverb_channel_group_index_finds_the_group_holding_the_name() {
        let mut g = ReverbGroups::default();
        g.set_reverb_channel_group_preset(1, "cave", 0.0);
        g.set_reverb_channel_group_preset(2, "hall", 0.0);
        g.set_reverb_channel_group_preset(3, "forest", 0.0);
        assert_eq!(g.find_reverb_channel_group_index("cave"), Some(1));
        assert_eq!(g.find_reverb_channel_group_index("hall"), Some(2));
        assert_eq!(g.find_reverb_channel_group_index("forest"), Some(3));
    }

    // The search runs from group 0 up and stops at the first match: the lowest index holding the name wins.
    #[test]
    fn find_reverb_channel_group_index_takes_the_lowest_group() {
        let mut g = ReverbGroups::default();
        g.set_reverb_channel_group_preset(1, "a", 0.0);
        g.set_reverb_channel_group_preset(2, "hall", 0.0);
        g.set_reverb_channel_group_preset(3, "hall", 0.0);
        assert_eq!(g.find_reverb_channel_group_index("hall"), Some(2));
    }

    // std::operator== on the whole string: another case, a prefix or a longer name does not match.
    #[test]
    fn find_reverb_channel_group_index_matches_the_whole_name_exactly() {
        let mut g = ReverbGroups::default();
        g.set_reverb_channel_group_preset(1, "hall", 0.0);
        g.set_reverb_channel_group_preset(2, "x", 0.0);
        g.set_reverb_channel_group_preset(3, "y", 0.0);
        assert_eq!(g.find_reverb_channel_group_index("Hall"), None);
        assert_eq!(g.find_reverb_channel_group_index("hal"), None);
        assert_eq!(g.find_reverb_channel_group_index("halls"), None);
        assert_eq!(g.find_reverb_channel_group_index("hall"), Some(1));
    }

    // No group holding the name: nothing is found.
    #[test]
    fn find_reverb_channel_group_index_finds_nothing_without_a_match() {
        let mut g = ReverbGroups::default();
        g.set_reverb_channel_group_preset(1, "a", 0.0);
        g.set_reverb_channel_group_preset(2, "b", 0.0);
        g.set_reverb_channel_group_preset(3, "c", 0.0);
        assert_eq!(g.find_reverb_channel_group_index("d"), None);
    }

    // Group 0 is searched too: it never takes a preset, so the empty name every group starts with finds index 0.
    #[test]
    fn find_reverb_channel_group_index_searches_group_nought() {
        let mut g = ReverbGroups::default();
        assert_eq!(g.find_reverb_channel_group_index(""), Some(0));
        for i in 1..REVERB_GROUPS {
            g.set_reverb_channel_group_preset(i, "set", 0.0);
        }
        assert_eq!(g.find_reverb_channel_group_index(""), Some(0));
    }

    // The name looked up is the preset the group was last given (+0x8, written by SetPreset): a new preset replaces
    // the old name, whether sent at once or faded to.
    #[test]
    fn find_reverb_channel_group_index_follows_the_groups_last_preset() {
        let mut g = ReverbGroups::default();
        g.set_reverb_channel_group_preset(2, "old", 0.0);
        assert_eq!(g.find_reverb_channel_group_index("old"), Some(2));
        g.set_reverb_channel_group_preset(2, "new", -1.0);
        assert_eq!(g.find_reverb_channel_group_index("old"), None);
        assert_eq!(g.find_reverb_channel_group_index("new"), Some(2));
    }

    // ReverbChannelGroup_BlendFloat 0x005BFC40: with the fade just started (+0x198 at 1, progress 0) the field is the start.
    #[test]
    fn blend_is_the_start_as_the_fade_starts() {
        assert_eq!(blend(2.5, 7.0, 0.0), 2.5);
        assert_eq!(blend(0.1, 1000.0, 0.0), 0.1);
    }

    // With the fade done (+0x198 at 0, progress 1) the field is the target exactly.
    #[test]
    fn blend_is_the_target_exactly_when_the_fade_is_done() {
        assert_eq!(blend(2.5, 7.0, 1.0), 7.0);
        assert_eq!(blend(0.1, 0.3, 1.0), 0.3);
        assert_eq!(blend(1000.0, 0.001, 1.0), 0.001);
    }

    // In between, start + (target - start) * progress: linear in the progress.
    #[test]
    fn blend_runs_linearly_from_the_start_to_the_target() {
        assert_eq!(blend(2.0, 6.0, 0.5), 4.0);
        assert_eq!(blend(2.0, 6.0, 0.25), 3.0);
        assert_eq!(blend(2.0, 6.0, 0.75), 5.0);
    }

    // No clamp and no abs: a target below the start and negative values blend the same way.
    #[test]
    fn blend_runs_down_and_through_negative_values() {
        assert_eq!(blend(6.0, 2.0, 0.25), 5.0);
        assert_eq!(blend(-4.0, 4.0, 0.5), 0.0);
        assert_eq!(blend(-1.0, -5.0, 0.75), -4.0);
    }

    // The progress is 1 less the group's fade still to run (+0x198), as update_fade hands it on: half the fade run is
    // halfway, the whole fade is the target.
    #[test]
    fn blend_takes_the_progress_of_the_groups_fade() {
        let mut g = ReverbGroups::default();
        assert_eq!(g.set_reverb_channel_group_preset(2, "x", -1.0), Some(ReverbApply::Fade));
        let half = g.update_fade(REVERB_BLEND_S / 2.0);
        assert_eq!(half, vec![(2, 0.5)]);
        assert_eq!(blend(1.0, 3.0, half[0].1), 2.0);
        let done = g.update_fade(REVERB_BLEND_S / 2.0);
        assert_eq!(done, vec![(2, 1.0)]);
        assert_eq!(blend(1.0, 0.3, done[0].1), 0.3);
    }

    // 0x005C1B40: audio_cat events keep their sends, gui/music/master events are dry, every other event is wet into one
    // reverb: its own preset's group, else the listener's.
    #[test]
    fn an_event_sends_to_exactly_one_reverb_unless_authored_or_dry() {
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&["a".into(), "b".into(), "c".into()]);
        assert_eq!(reverb_send("audio_cat/x", "", false, &g), ReverbSend::Authored);
        assert_eq!(reverb_send("amb/x", "", true, &g), ReverbSend::Dry);
        assert_eq!(reverb_send("amb/x", "", false, &g), ReverbSend::Instance(0));
        assert_eq!(reverb_send("amb/x", "c", false, &g), ReverbSend::Instance(2));
    }

    fn three_presets() -> ReverbGroups {
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&["a".into(), "b".into(), "c".into()]);
        g
    }

    /// `SetEventReverbInstance` 0x005BE6A0: a negative instance mutes the event on every instance (0x005BE6C3, flags 0xF7,
    /// Room -10000) and skips the send (JL at 0x005BE6EA). The dry byte's -1 (0x005C1B86) does it even for an event whose
    /// own preset a group holds.
    #[test]
    fn set_event_reverb_instance_negative_mutes_every_instance() {
        let g = three_presets();
        assert_eq!(reverb_send("amb/x", "", true, &g), ReverbSend::Dry);
        assert_eq!(reverb_send("amb/x", "b", true, &g), ReverbSend::Dry);
    }

    /// An instance of 0 to 2 is sent to alone (Room 0 with flag 0x10 << instance, 0x005BE6F8..0x005BE706): the group
    /// holding the event's preset, less one (0x005C1B7A).
    #[test]
    fn set_event_reverb_instance_sends_to_the_one_instance_of_the_presets_group() {
        let g = three_presets();
        assert_eq!(reverb_send("amb/x", "a", false, &g), ReverbSend::Instance(0));
        assert_eq!(reverb_send("amb/x", "b", false, &g), ReverbSend::Instance(1));
        assert_eq!(reverb_send("amb/x", "c", false, &g), ReverbSend::Instance(2));
    }

    /// No preset of the event's own (+0x84 is 0, 0x005C1B5F): group 1 (0x005C1B5A), instance 0, whatever group 1 holds.
    #[test]
    fn set_event_reverb_instance_without_a_preset_sends_to_instance_nought() {
        let g = three_presets();
        assert_eq!(reverb_send("amb/x", "", false, &g), ReverbSend::Instance(0));
        assert_eq!(
            reverb_send("amb/x", "", false, &ReverbGroups::default()),
            ReverbSend::Instance(0)
        );
    }

    /// A preset no group holds: the search answers false (JZ at 0x005C1B74) and the group stays 1, instance 0. The name is
    /// compared exactly, so another case is not found.
    #[test]
    fn set_event_reverb_instance_with_a_preset_no_group_holds_sends_to_instance_nought() {
        let g = three_presets();
        assert_eq!(reverb_send("amb/x", "nowhere", false, &g), ReverbSend::Instance(0));
        assert_eq!(reverb_send("amb/x", "C", false, &g), ReverbSend::Instance(0));
    }

    /// The music themes pass -1 (0x005C303C, 0x005C4F76, 0x005C4FC0), and so does an event of a `gui`, `music` or `master`
    /// group through the dry byte (+0xCC): dry, whatever their preset.
    #[test]
    fn set_event_reverb_instance_music_and_dry_groups_are_dry() {
        let g = three_presets();
        assert_eq!(
            reverb_send("x/theme/y", "c", reverb_dry("x/theme/y", true), &g),
            ReverbSend::Dry
        );
        for path in ["glo_gui/gui/click", "x/music/theme", "x/master/y"] {
            assert_eq!(
                reverb_send(path, "c", reverb_dry(path, false), &g),
                ReverbSend::Dry,
                "{path}"
            );
        }
        assert_eq!(
            reverb_send("x/amb/y", "c", reverb_dry("x/amb/y", false), &g),
            ReverbSend::Instance(2)
        );
    }

    /// `ApplyReverbInstance` 0x005C1B40: a path with `audio_cat` returns before `SetEventReverbInstance` (0x005C1B9A), so
    /// the authored sends are kept even where the dry byte (+0xCC) is set or a group holds the event's preset.
    #[test]
    fn apply_reverb_instance_keeps_an_audio_cat_events_sends_over_dry_and_preset() {
        let g = three_presets();
        for (preset, dry) in [("", false), ("", true), ("b", false), ("b", true), ("nowhere", false)] {
            assert_eq!(
                reverb_send("audio_categories/ducking/OnDeath", preset, dry, &g),
                ReverbSend::Authored,
                "{preset} {dry}"
            );
        }
    }

    /// The test is `ECString::Find(L"audio_cat", 0)` (0x005C1B89): a case-sensitive search anywhere in the path.
    #[test]
    fn apply_reverb_instance_finds_audio_cat_anywhere_and_in_its_own_case_only() {
        let g = three_presets();
        assert_eq!(reverb_send("x/audio_cat/y", "", false, &g), ReverbSend::Authored);
        assert_eq!(reverb_send("my_audio_cats/y", "", false, &g), ReverbSend::Authored);
        assert_eq!(reverb_send("AUDIO_CAT/x", "", false, &g), ReverbSend::Instance(0));
        assert_eq!(reverb_send("audio/cat/x", "", false, &g), ReverbSend::Instance(0));
    }

    /// `FindReverbChannelGroupIndex` (0x005C18C0) takes the first group holding the name: a preset on groups 2 and 3 sends to
    /// instance 1 only.
    #[test]
    fn set_event_reverb_instance_takes_the_first_group_holding_the_preset() {
        let mut g = ReverbGroups::default();
        g.set_reverb_channel_group_preset(2, "same", 0.0);
        g.set_reverb_channel_group_preset(3, "same", 0.0);
        assert_eq!(reverb_send("amb/x", "same", false, &g), ReverbSend::Instance(1));
    }

    fn limited(x: f32, playing: bool) -> LimitedVoice {
        LimitedVoice {
            at: Vec3::new(x, 0.0, 0.0),
            max_distance: 20.0,
            max_playbacks: 2,
            playing,
            valid: true,
            stopped: false,
        }
    }

    // UpdatePlaybackLimits 0x005BBFF0: of the instances of one event only the nearest `max_playbacks` sound. Farther
    // ones are stopped, and a near one that was stopped by the limit starts again once it is among the nearest.
    #[test]
    fn only_the_nearest_instances_of_an_event_sound_and_a_near_one_restarts() {
        let mut group = [
            limited(30.0, true),
            limited(2.0, true),
            limited(10.0, true),
            limited(4.0, false),
        ];
        let orders = update_playback_limits(&mut group, Vec3::ZERO);
        // Sorted in place: 2, 4, 10, 30 m. The 10 m and 30 m instances are past the limit of 2 (the 4 m one is second);
        // the 10 m is 6 m beyond it.
        assert!(
            orders.contains(&LimitOrder::Stop(3)) && orders.contains(&LimitOrder::Stop(2)),
            "{orders:?}"
        );
        assert!(orders.contains(&LimitOrder::Start(1)), "{orders:?}");
        assert!(
            !orders
                .iter()
                .any(|o| matches!(o, LimitOrder::Stop(0) | LimitOrder::Stop(1))),
            "{orders:?}"
        );
    }

    // The same pass leaves an instance stopped on purpose alone, and one just beyond the nth's distance (under 0.5 m).
    #[test]
    fn a_limit_never_touches_what_was_stopped_on_purpose_or_ties_within_half_a_metre() {
        let mut far = limited(30.0, true);
        far.stopped = true;
        let mut group = [limited(1.0, true), limited(2.0, true), far, limited(2.3, true)];
        assert!(update_playback_limits(&mut group, Vec3::ZERO).is_empty());
        // A stopped near instance is not restarted either.
        let mut near = limited(1.0, false);
        near.stopped = true;
        assert!(update_playback_limits(&mut [near], Vec3::ZERO).is_empty());
        assert_eq!(limited_fade_out_ms(true, false, 34), 100);
        assert_eq!(limited_fade_out_ms(true, true, 34), 34);
        assert_eq!(limited_fade_out_ms(false, false, 34), 34);
    }

    // LessByDistance 0x005B6180: `a` goes before `b` only when its distance is strictly less, so the nearer instance
    // ranks first wherever it sits in the group, and two at the same distance keep the group's order.
    #[test]
    fn the_nearer_instance_ranks_first_and_equal_distances_keep_the_group_order() {
        let mut far = limited(5.0, false);
        far.max_playbacks = 1;
        let mut near = limited(3.0, false);
        near.max_playbacks = 1;
        // The nearer comes first whichever order the group had; the farther, 2 m beyond it, is past the limit of 1.
        for mut group in [[far, near], [near, far]] {
            assert_eq!(
                update_playback_limits(&mut group, Vec3::ZERO),
                vec![LimitOrder::Stop(1), LimitOrder::Start(0)]
            );
            assert_eq!(group, [near, far]);
        }
        // Same distance on either side of the listener: neither is less, so the group's order stands, and the second,
        // 0 m beyond the first, is not stopped.
        let mut other = limited(-5.0, false);
        other.max_playbacks = 1;
        for (a, b) in [(far, other), (other, far)] {
            let mut group = [a, b];
            assert_eq!(
                update_playback_limits(&mut group, Vec3::ZERO),
                vec![LimitOrder::Start(0)]
            );
            assert_eq!(group, [a, b]);
        }
    }

    fn at(p: Vec3, max_playbacks: i32, playing: bool) -> LimitedVoice {
        LimitedVoice {
            at: p,
            max_distance: 20.0,
            max_playbacks,
            playing,
            valid: true,
            stopped: false,
        }
    }

    // UpdatePlaybackLimits 0x005BBFF0: the distance is from the listener's position, in three dimensions. Seen from the
    // listener (1, 2, 3) the instances are 4 m and 5 m away, so the farther one is more than 0.5 m beyond the nth and
    // stops; seen from the origin they would be 7.35 m and 7.81 m, under 0.5 m apart, and none would.
    #[test]
    fn the_distance_is_from_the_listener_in_three_dimensions() {
        let near = at(Vec3::new(1.0, 2.0, 7.0), 1, true);
        let far = at(Vec3::new(4.0, 6.0, 3.0), 1, true);
        let mut group = [far, near];
        assert_eq!(
            update_playback_limits(&mut group, Vec3::new(1.0, 2.0, 3.0)),
            vec![LimitOrder::Stop(1)]
        );
        assert_eq!(group, [near, far]);
        assert!(update_playback_limits(&mut [far, near], Vec3::ZERO).is_empty());
    }

    // The exe sorts the group's own vector, nearest first, and leaves it so: the next pass starts from that order.
    // Instances at the same distance keep the order they had.
    #[test]
    fn the_group_is_left_sorted_nearest_first_and_ties_keep_their_order() {
        let mut group = [
            limited(30.0, true),
            limited(2.0, true),
            limited(10.0, true),
            limited(4.0, true),
        ];
        update_playback_limits(&mut group, Vec3::ZERO);
        assert_eq!(group.map(|v| v.at.x), [2.0, 4.0, 10.0, 30.0]);
        let (a, b) = (limited(5.0, true), limited(-5.0, true));
        let mut tie = [a, b];
        update_playback_limits(&mut tie, Vec3::ZERO);
        assert_eq!(tie, [a, b]);
        let mut tie = [b, a];
        update_playback_limits(&mut tie, Vec3::ZERO);
        assert_eq!(tie, [b, a]);
        // The sorted group is what the next pass takes, and it stays as it is.
        let mut again = group;
        update_playback_limits(&mut again, Vec3::ZERO);
        assert_eq!(again, group);
    }

    // The limit is the max playbacks of the last instance above 0 in the group's order before it is sorted.
    #[test]
    fn the_limit_is_the_last_positive_max_playbacks_before_the_sort() {
        // In the vector's order: 3 (at 1 m), 1 (at 2 m), 0 and -1: the limit is 1, and all but the nearest stop.
        let mut group = [
            at(Vec3::new(1.0, 0.0, 0.0), 3, true),
            at(Vec3::new(2.0, 0.0, 0.0), 1, true),
            at(Vec3::new(3.0, 0.0, 0.0), 0, true),
            at(Vec3::new(4.0, 0.0, 0.0), -1, true),
        ];
        assert_eq!(
            update_playback_limits(&mut group, Vec3::ZERO),
            vec![LimitOrder::Stop(3), LimitOrder::Stop(2), LimitOrder::Stop(1)]
        );
        // Before the sort the 3 is last (the sorted group would end on the 1): with a limit of 3 none is past it.
        assert!(
            update_playback_limits(
                &mut [
                    at(Vec3::new(2.0, 0.0, 0.0), 1, true),
                    at(Vec3::new(1.0, 0.0, 0.0), 3, true)
                ],
                Vec3::ZERO
            )
            .is_empty()
        );
    }

    // With no max playbacks above 0 the limit is 0: every instance is past it, measured from 0 m.
    #[test]
    fn without_a_positive_max_playbacks_every_instance_is_past_a_limit_of_nought() {
        let mut group = [
            at(Vec3::new(0.3, 0.0, 0.0), 0, true),
            at(Vec3::new(1.0, 0.0, 0.0), 0, true),
        ];
        assert_eq!(
            update_playback_limits(&mut group, Vec3::ZERO),
            vec![LimitOrder::Stop(1)]
        );
        // Not playing and near, but past a limit of 0: not started.
        assert!(update_playback_limits(&mut [at(Vec3::new(0.1, 0.0, 0.0), 0, false)], Vec3::ZERO).is_empty());
    }

    // The reference distance is the limit-th nearest's; with a limit above the group's size nothing is past it.
    #[test]
    fn the_reference_distance_is_the_limit_th_nearest_instance() {
        let mut group = [
            at(Vec3::new(1.0, 0.0, 0.0), 2, true),
            at(Vec3::new(3.0, 0.0, 0.0), 2, true),
            at(Vec3::new(3.0 + LIMIT_STOP_MARGIN, 0.0, 0.0), 2, true),
            at(Vec3::new(3.6, 0.0, 0.0), 2, true),
        ];
        assert_eq!(
            update_playback_limits(&mut group, Vec3::ZERO),
            vec![LimitOrder::Stop(3)]
        );
        let mut few = [
            at(Vec3::new(1.0, 0.0, 0.0), 5, true),
            at(Vec3::new(30.0, 0.0, 0.0), 5, true),
        ];
        assert!(update_playback_limits(&mut few, Vec3::ZERO).is_empty());
    }

    // Past the limit an instance is stopped only when it is more than 0.5 m beyond the nth (exactly 0.5 m is left), not
    // stopped on purpose, and valid (IsValid 0x005B6580: it has an event to stop).
    #[test]
    fn past_the_limit_only_a_valid_instance_beyond_the_margin_is_stopped() {
        let nth = at(Vec3::new(2.0, 0.0, 0.0), 1, true);
        let edge = at(Vec3::new(2.0 + LIMIT_STOP_MARGIN, 0.0, 0.0), 1, true);
        assert!(update_playback_limits(&mut [nth, edge], Vec3::ZERO).is_empty());
        let beyond = at(Vec3::new(3.0, 0.0, 0.0), 1, true);
        assert_eq!(
            update_playback_limits(&mut [nth, beyond], Vec3::ZERO),
            vec![LimitOrder::Stop(1)]
        );
        let mut invalid = beyond;
        invalid.valid = false;
        assert!(update_playback_limits(&mut [nth, invalid], Vec3::ZERO).is_empty());
        let mut kept = beyond;
        kept.stopped = true;
        assert!(update_playback_limits(&mut [nth, kept], Vec3::ZERO).is_empty());
        // Not playing does not spare it: a stop goes to every valid one past the limit.
        let mut silent = beyond;
        silent.playing = false;
        assert_eq!(
            update_playback_limits(&mut [nth, silent], Vec3::ZERO),
            vec![LimitOrder::Stop(1)]
        );
    }

    // IsValid 0x005B6580..0x005B6584, 0x005B6590: an instance with no content answers false, so UpdatePlaybackLimits
    // does not stop it by the limit, however far past the limit it is, playing or not.
    #[test]
    fn an_instance_with_no_content_is_never_stopped_by_the_limit() {
        let nth = at(Vec3::new(2.0, 0.0, 0.0), 1, true);
        for playing in [true, false] {
            for x in [3.0, 10.0, 1000.0] {
                let mut bare = at(Vec3::new(x, 0.0, 0.0), 1, playing);
                bare.valid = false;
                let mut group = [bare, nth];
                assert!(
                    update_playback_limits(&mut group, Vec3::ZERO).is_empty(),
                    "{x} {playing}"
                );
                assert_eq!(group, [nth, bare]);
            }
        }
    }

    // IsValid 0x005B6586..0x005B658E: an instance with content answers its own content's validity, unchanged. Past the
    // limit each instance is stopped by its own answer alone, and the answer is asked only there: an instance within
    // the limit is started whatever its validity.
    #[test]
    fn each_instance_past_the_limit_is_stopped_by_its_own_validity_alone() {
        let mut near = at(Vec3::new(2.0, 0.0, 0.0), 1, true);
        near.valid = false;
        let valid = at(Vec3::new(10.0, 0.0, 0.0), 1, true);
        let mut farthest = at(Vec3::new(30.0, 0.0, 0.0), 1, true);
        farthest.valid = false;
        // Neither the invalid nth nor the invalid farthest decides the valid one's stop.
        assert_eq!(
            update_playback_limits(&mut [near, valid, farthest], Vec3::ZERO),
            vec![LimitOrder::Stop(1)]
        );
        let mut all_valid = [
            at(Vec3::new(2.0, 0.0, 0.0), 1, true),
            valid,
            at(Vec3::new(30.0, 0.0, 0.0), 1, true),
        ];
        assert_eq!(
            update_playback_limits(&mut all_valid, Vec3::ZERO),
            vec![LimitOrder::Stop(2), LimitOrder::Stop(1)]
        );
        // Within the limit and not playing: started, valid or not.
        near.playing = false;
        assert_eq!(
            update_playback_limits(&mut [near, valid], Vec3::ZERO),
            vec![LimitOrder::Stop(1), LimitOrder::Start(0)]
        );
    }

    // A stop by the limits clears the instance's +0xC0 again, so it is not "stopped on purpose": once it is among the
    // nearest again (and not playing) the next pass starts it.
    #[test]
    fn an_instance_the_limit_stopped_is_started_again_once_it_is_near() {
        let mut group = [
            at(Vec3::new(1.0, 0.0, 0.0), 1, true),
            at(Vec3::new(5.0, 0.0, 0.0), 1, true),
        ];
        assert_eq!(
            update_playback_limits(&mut group, Vec3::ZERO),
            vec![LimitOrder::Stop(1)]
        );
        group[1].playing = false;
        assert!(!group[1].stopped);
        // The listener walks over to it: it is now the nearest, and the other one is 4 m beyond it.
        assert_eq!(
            update_playback_limits(&mut group, Vec3::new(5.0, 0.0, 0.0)),
            vec![LimitOrder::Stop(1), LimitOrder::Start(0)]
        );
        assert_eq!(group[0].at, Vec3::new(5.0, 0.0, 0.0));
    }

    // Within the limit an instance not playing (IsPlaying 0x005B6560 with 0) is started when strictly nearer than its
    // maximum distance times 1.1 plus 2 m.
    #[test]
    fn within_the_limit_a_silent_instance_starts_only_inside_its_widened_maximum_distance() {
        let mut v = at(Vec3::new(LIMIT_START_SLACK as f32, 0.0, 0.0), 1, false);
        v.max_distance = 0.0;
        assert!(update_playback_limits(&mut [v], Vec3::ZERO).is_empty());
        v.at = Vec3::new(1.9, 0.0, 0.0);
        assert_eq!(update_playback_limits(&mut [v], Vec3::ZERO), vec![LimitOrder::Start(0)]);
        v.max_distance = 10.0;
        v.at = Vec3::new(12.9, 0.0, 0.0);
        assert_eq!(update_playback_limits(&mut [v], Vec3::ZERO), vec![LimitOrder::Start(0)]);
        v.at = Vec3::new(13.1, 0.0, 0.0);
        assert!(update_playback_limits(&mut [v], Vec3::ZERO).is_empty());
    }

    // A playing instance within the limit is left as it is, however far it is.
    #[test]
    fn a_playing_instance_within_the_limit_is_left_alone() {
        let mut group = [
            at(Vec3::new(1.0, 0.0, 0.0), 2, true),
            at(Vec3::new(500.0, 0.0, 0.0), 2, true),
        ];
        assert!(update_playback_limits(&mut group, Vec3::ZERO).is_empty());
    }

    // An instance stopped on purpose (+0xC0) is neither stopped past the limit nor started within it.
    #[test]
    fn the_limits_never_touch_an_instance_stopped_on_purpose() {
        let mut near = at(Vec3::new(1.0, 0.0, 0.0), 1, false);
        near.stopped = true;
        let mut far = at(Vec3::new(30.0, 0.0, 0.0), 1, true);
        far.stopped = true;
        assert!(update_playback_limits(&mut [far, near], Vec3::ZERO).is_empty());
    }

    // The pass walks the sorted group from the farthest to the nearest, and its orders come in that order.
    #[test]
    fn the_orders_come_from_the_farthest_instance_to_the_nearest() {
        let mut group = [
            at(Vec3::new(20.0, 0.0, 0.0), 2, true),
            at(Vec3::new(1.0, 0.0, 0.0), 2, false),
            at(Vec3::new(30.0, 0.0, 0.0), 2, true),
            at(Vec3::new(2.0, 0.0, 0.0), 2, false),
            at(Vec3::new(10.0, 0.0, 0.0), 2, true),
        ];
        assert_eq!(
            update_playback_limits(&mut group, Vec3::ZERO),
            vec![
                LimitOrder::Stop(4),
                LimitOrder::Stop(3),
                LimitOrder::Stop(2),
                LimitOrder::Start(1),
                LimitOrder::Start(0),
            ]
        );
    }

    // Each event name's group is limited on its own: one event's instances do not count against another's.
    #[test]
    fn each_event_group_is_limited_on_its_own() {
        let mut first = [
            at(Vec3::new(1.0, 0.0, 0.0), 1, true),
            at(Vec3::new(5.0, 0.0, 0.0), 1, true),
        ];
        let mut second = [at(Vec3::new(3.0, 0.0, 0.0), 1, false)];
        assert_eq!(
            update_playback_limits(&mut first, Vec3::ZERO),
            vec![LimitOrder::Stop(1)]
        );
        assert_eq!(
            update_playback_limits(&mut second, Vec3::ZERO),
            vec![LimitOrder::Start(0)]
        );
    }

    // --- CCSoundObjectPannable::AIUpdate 0x007C2EE0 and what it calls ---

    /// Fixture: a 20 by 20 square region on the ground about the origin, corners in order.
    const SQUARE: [Vec3; 4] = [
        Vec3::new(-10.0, -10.0, 0.0),
        Vec3::new(10.0, -10.0, 0.0),
        Vec3::new(10.0, 10.0, 0.0),
        Vec3::new(-10.0, 10.0, 0.0),
    ];

    /// Fixture: the event's max distance, long enough that the listeners below are within reach.
    const REACH: f32 = 50.0;

    fn square_region(radius: f32) -> PannableRegion<'static> {
        PannableRegion {
            at: Vec3::ZERO,
            radius,
            outline: &SQUARE,
        }
    }

    fn no_rand() -> u32 {
        panic!("rand() is drawn only when the timer restarts")
    }

    /// 0x007C2F07-0x007C2F13: the timer gains the seconds first, even while loading or out of reach.
    #[test]
    fn a_pannable_tick_adds_its_seconds_to_the_timer_whatever_follows() {
        let mut loading = Pannable::default();
        assert_eq!(
            loading.ai_update(
                0.25,
                GameMode::Loading,
                Vec3::new(20.0, 0.0, 0.0),
                square_region(18.0),
                REACH,
                false,
                no_rand
            ),
            None
        );
        assert_eq!(loading.timer, 0.25);
        let mut far = Pannable::default();
        assert_eq!(
            far.ai_update(
                0.5,
                GameMode::Explore,
                Vec3::new(1000.0, 0.0, 0.0),
                square_region(18.0),
                REACH,
                false,
                no_rand
            ),
            None
        );
        assert_eq!(far.timer, 0.5);
    }

    /// 0x007C2F26: while the manager's mode is Loading (9) nothing is placed, not even for a listener inside or far moved.
    #[test]
    fn a_pannable_object_is_not_placed_while_loading() {
        let mut p = Pannable::default();
        assert_eq!(
            p.ai_update(
                1.0,
                GameMode::Loading,
                Vec3::new(20.0, 0.0, 0.0),
                square_region(18.0),
                REACH,
                true,
                no_rand
            ),
            None
        );
        assert_eq!(
            p.ai_update(
                1.0,
                GameMode::Loading,
                Vec3::new(20.0, 0.0, 0.0),
                square_region(18.0),
                REACH,
                false,
                no_rand
            ),
            None
        );
        assert_eq!(p.listener_at, Vec3::ZERO);
    }

    /// 0x007C2F8C-0x007C2FA2: the distance to the region's place less the event's max distance must not be above the
    /// radius; exactly the radius passes.
    #[test]
    fn a_pannable_object_is_placed_only_within_its_max_distance_of_the_regions_radius() {
        let mut edge = Pannable::default();
        assert_eq!(
            edge.ai_update(
                0.0,
                GameMode::Explore,
                Vec3::new(30.0, 0.0, 0.0),
                square_region(10.0),
                20.0,
                true,
                no_rand
            ),
            Some(PannableOrder::Position(Vec3::new(30.0, 0.0, 0.0)))
        );
        let mut beyond = Pannable::default();
        assert_eq!(
            beyond.ai_update(
                0.0,
                GameMode::Explore,
                Vec3::new(30.5, 0.0, 0.0),
                square_region(10.0),
                20.0,
                true,
                no_rand
            ),
            None
        );
        assert_eq!(
            beyond.ai_update(
                0.0,
                GameMode::Explore,
                Vec3::new(30.5, 0.0, 0.0),
                square_region(10.0),
                20.0,
                false,
                no_rand
            ),
            None,
            "out of reach the timer is not restarted however far the listener moved"
        );
        assert_eq!(beyond.listener_at, Vec3::ZERO);
    }

    /// 0x007C2FC7-0x007C2FF9: inside the region the event is at the listener every tick; timer and kept place untouched.
    #[test]
    fn inside_its_region_a_pannable_object_is_at_the_listener() {
        let mut p = Pannable {
            listener_at: Vec3::new(1.0, 2.0, 3.0),
            timer: 0.5,
        };
        assert_eq!(
            p.ai_update(
                0.1,
                GameMode::Explore,
                Vec3::new(2.0, -3.0, 1.5),
                square_region(18.0),
                REACH,
                true,
                no_rand
            ),
            Some(PannableOrder::Position(Vec3::new(2.0, -3.0, 1.5)))
        );
        assert_eq!(p.timer, 0.5 + 0.1);
        assert_eq!(p.listener_at, Vec3::new(1.0, 2.0, 3.0));
    }

    /// 0x007C3027-0x007C3043: outside, a timer under 0.06 and a move of 4 or less (exactly 4 included) do nothing.
    #[test]
    fn outside_a_pannable_object_waits_for_its_time_or_a_move_over_4() {
        let mut p = Pannable {
            listener_at: Vec3::new(20.0, 0.0, 0.0),
            timer: 0.0,
        };
        let at = Vec3::new(20.0 + PANNABLE_MARGIN, 0.0, 0.0);
        assert_eq!(
            p.ai_update(0.01, GameMode::Explore, at, square_region(18.0), REACH, false, no_rand),
            None
        );
        assert_eq!(p.timer, 0.01);
        assert_eq!(p.listener_at, Vec3::new(20.0, 0.0, 0.0));
    }

    /// 0x007C3049-0x007C306A: the time reached, the timer restarts at rand() % 100 x 0.0003 - 0.005.
    #[test]
    fn a_pannable_timer_restarts_at_a_random_hundredth_step() {
        let mut p = Pannable {
            listener_at: Vec3::new(20.0, 0.0, 0.0),
            timer: 0.0,
        };
        assert_eq!(
            p.ai_update(
                0.07,
                GameMode::Explore,
                Vec3::new(20.0, 0.0, 0.0),
                square_region(18.0),
                REACH,
                false,
                || 150
            ),
            None,
            "no move, so the event stays"
        );
        let want = (50.0 * PANNABLE_JITTER_STEP_S - PANNABLE_JITTER_OFFSET_S) as f32;
        assert_eq!(p.timer, want);
        assert!((p.timer - 0.01).abs() < 1e-6);
        let mut zero = Pannable {
            listener_at: Vec3::new(20.0, 0.0, 0.0),
            timer: 0.0,
        };
        zero.ai_update(
            0.07,
            GameMode::Explore,
            Vec3::new(20.0, 0.0, 0.0),
            square_region(18.0),
            REACH,
            false,
            || 0,
        );
        assert_eq!(zero.timer, -PANNABLE_JITTER_OFFSET_S as f32);
    }

    /// 0x007C303A: a move over 4 restarts the timer however little time passed.
    #[test]
    fn a_move_over_4_restarts_the_pannable_timer_before_its_time() {
        let mut p = Pannable {
            listener_at: Vec3::new(20.0, 0.0, 0.0),
            timer: 0.0,
        };
        let order = p.ai_update(
            0.0,
            GameMode::Explore,
            Vec3::new(20.0, 4.5, 0.0),
            square_region(18.0),
            REACH,
            false,
            || 0,
        );
        assert!(matches!(order, Some(PannableOrder::Panned { .. })));
        assert_eq!(p.listener_at, Vec3::new(20.0, 4.5, 0.0));
    }

    /// 0x007C3070-0x007C307F: after the restart, a move of 0.25 or less leaves the event and the kept place.
    #[test]
    fn a_move_of_a_quarter_or_less_leaves_a_pannable_object_where_it_was() {
        let mut p = Pannable {
            listener_at: Vec3::new(20.0, 0.0, 0.0),
            timer: 0.0,
        };
        let at = Vec3::new(20.0 + PANNABLE_MIN_MOVE, 0.0, 0.0);
        assert_eq!(
            p.ai_update(0.07, GameMode::Explore, at, square_region(18.0), REACH, false, || 0),
            None
        );
        assert_eq!(p.listener_at, Vec3::new(20.0, 0.0, 0.0));
        assert_eq!(
            p.timer, -PANNABLE_JITTER_OFFSET_S as f32,
            "the timer restarted all the same"
        );
    }

    /// 0x007C3085-0x007C3102: a move over 0.25 keeps the listener's place, puts the event at the outline's nearest point
    /// at the listener's height facing the listener, and sets the timer to 0.06.
    #[test]
    fn a_pannable_object_moves_to_its_outlines_nearest_point_facing_the_listener() {
        let mut p = Pannable {
            listener_at: Vec3::new(20.0, 0.0, 0.0),
            timer: 0.0,
        };
        let listener = Vec3::new(20.0, 0.0, 5.0);
        assert_eq!(
            p.ai_update(
                0.07,
                GameMode::Explore,
                listener,
                square_region(18.0),
                REACH,
                false,
                || 0
            ),
            Some(PannableOrder::Panned {
                position: Vec3::new(10.0, 0.0, 5.0),
                orientation: Vec3::new(1.0, 0.0, 0.0),
            })
        );
        assert_eq!(p.listener_at, listener);
        assert_eq!(p.timer, PANNABLE_WAIT_AFTER_MOVE_S);
    }

    /// 0x007C30FC and 0x007C3027: the float 0.06 left after a placing is below the double 0.06, so a tick with no time
    /// waits, and the next with any time restarts the timer.
    #[test]
    fn after_a_placing_the_next_tick_with_time_looks_again() {
        let mut p = Pannable {
            listener_at: Vec3::new(20.0, 3.0, 5.0),
            timer: PANNABLE_WAIT_AFTER_MOVE_S,
        };
        let listener = Vec3::new(20.0, 3.0, 5.0);
        assert_eq!(
            p.ai_update(
                0.0,
                GameMode::Explore,
                listener,
                square_region(18.0),
                REACH,
                false,
                no_rand
            ),
            None
        );
        assert_eq!(p.timer, PANNABLE_WAIT_AFTER_MOVE_S);
        let mut drawn = false;
        p.ai_update(
            0.001,
            GameMode::Explore,
            listener,
            square_region(18.0),
            REACH,
            false,
            || {
                drawn = true;
                0
            },
        );
        assert!(drawn);
        assert_eq!(p.timer, -PANNABLE_JITTER_OFFSET_S as f32);
    }

    /// Constructor 0x007C2B20: kept place (0, 0, 0) and timer 0, so a listener away from the origin is placed at once.
    #[test]
    fn a_new_pannable_object_is_placed_on_its_first_tick() {
        let mut p = Pannable::default();
        assert_eq!(
            p,
            Pannable {
                listener_at: Vec3::ZERO,
                timer: 0.0
            }
        );
        assert_eq!(
            p.ai_update(
                0.0,
                GameMode::Explore,
                Vec3::new(20.0, 0.0, 0.0),
                square_region(18.0),
                REACH,
                false,
                || 0
            ),
            Some(PannableOrder::Panned {
                position: Vec3::new(10.0, 0.0, 0.0),
                orientation: Vec3::new(1.0, 0.0, 0.0),
            })
        );
    }

    /// 0x00798DE0: each edge corner to corner, the last to the first, in 3D; past an end the end, before a start the
    /// start, else the projection; the first strictly nearest wins.
    #[test]
    fn the_nearest_point_on_an_outline_is_sought_on_every_edge_in_3d() {
        // The closing edge (the last corner to the first) is an edge.
        assert_eq!(
            get_nearest_point_on_outline(&SQUARE, Vec3::new(-20.0, 0.0, 0.0)),
            Vec3::new(-10.0, 0.0, 0.0)
        );
        // Past both edges at a corner: the corner, from the edge ending there.
        assert_eq!(
            get_nearest_point_on_outline(&SQUARE, Vec3::new(20.0, 20.0, 0.0)),
            Vec3::new(10.0, 10.0, 0.0)
        );
        // Equally near all four edges: the first edge's point.
        assert_eq!(
            get_nearest_point_on_outline(&SQUARE, Vec3::new(0.0, 0.0, 0.0)),
            Vec3::new(0.0, -10.0, 0.0)
        );
        // Height counts: an upright edge.
        let upright = [Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 10.0)];
        assert_eq!(
            get_nearest_point_on_outline(&upright, Vec3::new(1.0, 0.0, 5.0)),
            Vec3::new(0.0, 0.0, 5.0)
        );
        assert_eq!(
            get_nearest_point_on_outline(&upright, Vec3::new(1.0, 0.0, -5.0)),
            Vec3::new(0.0, 0.0, 0.0)
        );
    }

    /// 0x00798DE0: from 10000 with nothing found, (0, 0, 0): no corners, or every edge 10000 or more away.
    #[test]
    fn an_outline_with_nothing_within_10000_gives_the_origin() {
        assert_eq!(get_nearest_point_on_outline(&[], Vec3::new(5.0, 5.0, 5.0)), Vec3::ZERO);
        let far = [
            Vec3::new(OUTLINE_SEARCH_START + 100.0, 0.0, 0.0),
            Vec3::new(OUTLINE_SEARCH_START + 100.0, 10.0, 0.0),
        ];
        assert_eq!(get_nearest_point_on_outline(&far, Vec3::ZERO), Vec3::ZERO);
    }

    /// CCTriggerAudioVolume::Load 0x0079A490 with +0x534 (0x0079B550): the farthest corner's distance plus 4.
    #[test]
    fn a_sounds_regions_radius_is_its_farthest_corner_plus_4() {
        assert_eq!(
            audio_volume_radius(
                Vec3::new(1.0, 1.0, 1.0),
                &[
                    Vec3::new(4.0, 5.0, 1.0),
                    Vec3::new(1.0, 1.0, 13.0),
                    Vec3::new(0.0, 1.0, 1.0)
                ]
            ),
            12.0 + PANNABLE_MARGIN
        );
        assert_eq!(audio_volume_radius(Vec3::new(1.0, 1.0, 1.0), &[]), PANNABLE_MARGIN);
    }

    // 0x005B6110: between the floors the gain is 10^(dB/20), the exponent dB / 20 taken in doubles.
    #[test]
    fn decibels_to_gain_is_ten_to_the_twentieth_of_the_decibels() {
        assert!((decibels_to_gain(-6.0) - 0.501_187).abs() < 1e-6);
        assert!((decibels_to_gain(-20.0) - 0.1).abs() < 1e-7);
        assert!((decibels_to_gain(-40.0) - 0.01).abs() < 1e-8);
    }

    // 0x005B6149: a gain at or below the float 0.001 (0x00AE7110) is 0, so -60 dB and quieter are silent.
    #[test]
    fn decibels_to_gain_silences_a_gain_at_or_below_a_thousandth() {
        for db in [-60.0, -61.0, -80.0, -200.0, f32::NEG_INFINITY] {
            assert_eq!(decibels_to_gain(db), 0.0, "{db}");
        }
        assert!(decibels_to_gain(-59.9) > SILENT_FACTOR);
    }

    // 0x005B615D: a gain above 1 is 1, so a positive dB never amplifies.
    #[test]
    fn decibels_to_gain_caps_a_positive_decibel_at_one() {
        for db in [0.001, 6.0, 60.0, f32::INFINITY] {
            assert_eq!(decibels_to_gain(db), 1.0, "{db}");
        }
    }

    #[test]
    fn decibels_to_gain_of_zero_decibels_is_one() {
        assert_eq!(decibels_to_gain(0.0), 1.0);
        assert_eq!(decibels_to_gain(-0.0), 1.0);
    }

    // 0x005B614C, 0x005B6166: NaN is unordered, fails both tests and comes back.
    #[test]
    fn decibels_to_gain_passes_nan_through() {
        assert!(decibels_to_gain(f32::NAN).is_nan());
    }
}

/// The sound manager's contracts, through core's public API only (DAOLib dev/AUDIO.md; the exe's addresses in each name).
/// A refactor that breaks one of these changes what is heard, so the test names the exe function it holds.
#[cfg(test)]
mod audio_tests {
    use crate::audio::{ChannelGroup, CutsceneStart, channel_group_position_ms, cutscene_start, scale_after_cutscene};
    use crate::gui::GameMode;
    use crate::math::Vec3;

    /// SoundEventInstance::Start 0x005BAC80, the cutscene block: in a conversation or a cutscene, an event whose category has no
    /// VO in it is widened by the conversation scale and gets the `cutscene` parameter; three categories get the parameter only.
    #[test]
    fn sound_event_instance_start_cutscene_block() {
        let widened = CutsceneStart {
            scale: Some(1.8),
            cutscene_parameter: true,
        };
        for mode in [GameMode::Dialog, GameMode::Cutscene] {
            assert_eq!(cutscene_start(true, mode, "vfx", 1.0, Some(1.8)), Some(widened));
            assert_eq!(cutscene_start(true, mode, "VOambient", 1.0, Some(1.8)), None);
            for left_out in ["CRambient_ss", "dog_main", "dog_ambient"] {
                let block = cutscene_start(true, mode, left_out, 1.0, Some(1.8)).unwrap();
                assert_eq!((block.scale, block.cutscene_parameter), (None, true));
            }
        }
        assert_eq!(cutscene_start(true, GameMode::Explore, "vfx", 1.0, Some(1.8)), None);
        assert_eq!(cutscene_start(false, GameMode::Dialog, "vfx", 1.0, Some(1.8)), None);
        assert_eq!(cutscene_start(true, GameMode::Dialog, "vfx", 1.8, Some(1.8)), None);
    }

    /// SoundEventInstance::Start 0x005BAD56/0x005BAD5B: only the modes 4 and 5; 0x005BAD76: `VO` found anywhere, case and
    /// all; 0x005BAD86: a scale of NaN fails the equality (`JP`) and skips the block.
    #[test]
    fn the_cutscene_block_asks_modes_4_and_5_no_vo_and_a_scale_of_exactly_one() {
        /// Fixture: the conversation scale.
        const WIDE: f32 = 1.8;
        for mode in [
            GameMode::Explore,
            GameMode::Combat,
            GameMode::Dead,
            GameMode::Gui,
            GameMode::Loading,
        ] {
            assert_eq!(cutscene_start(true, mode, "vfx", 1.0, Some(WIDE)), None, "{mode:?}");
        }
        assert_eq!(
            cutscene_start(true, GameMode::Cutscene, "creatureVO_x", 1.0, Some(WIDE)),
            None
        );
        let lower = cutscene_start(true, GameMode::Cutscene, "voambient", 1.0, Some(WIDE)).unwrap();
        assert_eq!(lower.scale, Some(WIDE), "`vo` in lower case is no `VO`");
        assert_eq!(
            cutscene_start(true, GameMode::Dialog, "vfx", f32::NAN, Some(WIDE)),
            None
        );
        assert_eq!(cutscene_start(true, GameMode::Dialog, "vfx", 0.5, Some(WIDE)), None);
    }

    /// 0x005BAD98..0x005BADC7: the three categories are left unwidened by exact, case-sensitive name (the whole-string
    /// not-equal 0x004C0E80); another case is widened. 0x005BADCC..0x005BADF1: the `cutscene` parameter in every case.
    #[test]
    fn the_three_left_out_categories_are_matched_exactly_and_all_get_the_parameter() {
        /// Fixture: the conversation scale.
        const WIDE: f32 = 1.8;
        for name in ["crambient_ss", "Dog_main", "dog_ambient2", "CRambient"] {
            let block = cutscene_start(true, GameMode::Dialog, name, 1.0, Some(WIDE)).unwrap();
            assert_eq!(
                block,
                CutsceneStart {
                    scale: Some(WIDE),
                    cutscene_parameter: true
                },
                "{name}"
            );
        }
        for name in ["CRambient_ss", "dog_main", "dog_ambient"] {
            let block = cutscene_start(true, GameMode::Cutscene, name, 1.0, Some(WIDE)).unwrap();
            assert_eq!(
                block,
                CutsceneStart {
                    scale: None,
                    cutscene_parameter: true
                },
                "{name}"
            );
        }
    }

    /// SoundManager::Update 0x005BD970: the widening ends with the conversation or the cutscene.
    #[test]
    fn sound_manager_update_ends_the_widening_outside_a_conversation() {
        assert_eq!(scale_after_cutscene(GameMode::Explore, 1.8), Some(1.0));
        assert_eq!(scale_after_cutscene(GameMode::Dialog, 1.8), None);
        assert_eq!(scale_after_cutscene(GameMode::Explore, 1.0), None);
    }

    /// GetChannelGroupPositionMs 0x005BF2C0: the first channel that answers, then the child groups depth first.
    #[test]
    fn get_channel_group_position_ms_asks_channels_then_children() {
        assert_eq!(channel_group_position_ms(None), None);
        let group = ChannelGroup {
            channels: vec![None, Some(40)],
            groups: vec![ChannelGroup {
                channels: vec![Some(7)],
                groups: vec![],
            }],
        };
        assert_eq!(channel_group_position_ms(Some(&group)), Some(40));
        let children = ChannelGroup {
            channels: vec![],
            groups: group.groups.clone(),
        };
        assert_eq!(channel_group_position_ms(Some(&children)), Some(7));
    }

    /// CClientExoApp::SetPaused 0x005D6740: pausing in the GUI mode holds the three speech categories, unpausing releases them in
    /// every mode, and pausing in any other mode holds none (it plays the OnGamePause duck instead).
    #[test]
    fn client_exo_app_set_paused_categories() {
        use crate::audio::set_paused_categories;
        let speech = ["VOambient", "VOconversation", "VOnarration"];
        let (names, held) = set_paused_categories(true, GameMode::Gui).unwrap();
        assert_eq!((names, held), (&speech[..], true));
        for mode in [
            GameMode::Explore,
            GameMode::Combat,
            GameMode::Dialog,
            GameMode::Cutscene,
            GameMode::Loading,
        ] {
            assert_eq!(set_paused_categories(true, mode), None);
            assert_eq!(set_paused_categories(false, mode), Some((&speech[..], false)));
        }
        assert_eq!(set_paused_categories(false, GameMode::Gui), Some((&speech[..], false)));
    }

    /// GameModePartyPicker::Enter 0x0076CF40 and Leave 0x0076BEC0: entering holds `ambient` and `vfxamb_combat`, leaving releases them.
    #[test]
    fn game_mode_party_picker_enter_and_leave_hold_the_ambience() {
        use crate::audio::party_picker_categories;
        let held = ["ambient", "vfxamb_combat"];
        assert_eq!(
            party_picker_categories(GameMode::Explore, GameMode::PartyPicker),
            Some((&held[..], true))
        );
        assert_eq!(
            party_picker_categories(GameMode::PartyPicker, GameMode::Explore),
            Some((&held[..], false))
        );
        assert_eq!(party_picker_categories(GameMode::Explore, GameMode::Combat), None);
        assert_eq!(
            party_picker_categories(GameMode::PartyPicker, GameMode::PartyPicker),
            None
        );
    }

    /// GameModePartyPicker::Leave 0x0076BEC0: `SetCategoryPaused(.., false)` on `ambient` (0x0076C0B8) and `vfxamb_combat`
    /// (0x0076C0F0), whatever mode the picker gives way to; leaving any other mode does not touch them.
    #[test]
    fn game_mode_party_picker_leave_0x0076bec0_unpauses_the_ambience_for_any_next_mode() {
        use crate::audio::{PARTY_PICKER_CATEGORIES, party_picker_categories};
        assert_eq!(PARTY_PICKER_CATEGORIES, ["ambient", "vfxamb_combat"]);
        for next in [
            GameMode::Explore,
            GameMode::Combat,
            GameMode::Gui,
            GameMode::Dialog,
            GameMode::Cutscene,
            GameMode::Loading,
        ] {
            assert_eq!(
                party_picker_categories(GameMode::PartyPicker, next),
                Some((&PARTY_PICKER_CATEGORIES[..], false))
            );
            assert_eq!(party_picker_categories(next, GameMode::Explore), None);
        }
    }

    /// EventCategoryI::setPaused (fmod_event.dll 0x10008D10) on a channel group under its parent's (0x10008555): a pause reaches
    /// the three categories that have a parent, and no others; the child's own pause is its own.
    #[test]
    fn event_category_set_paused_reaches_the_children() {
        use crate::audio::{category_is_paused, parent_category};
        for (child, parent) in [
            ("vfxamb_combat", "vfxambient"),
            ("rat_ambient", "CRambient_ss"),
            ("dog_ambient", "dog_main"),
        ] {
            assert_eq!(parent_category(child), Some(&parent.to_ascii_lowercase()[..]));
            let parent_lower = parent.to_ascii_lowercase();
            assert!(
                category_is_paused(child, |c| c == parent_lower),
                "{child} under {parent}"
            );
            assert!(
                !category_is_paused(parent, |c| c == child),
                "a child's pause does not reach its parent"
            );
            assert!(category_is_paused(child, |c| c == child));
        }
        assert_eq!(parent_category("ambient"), None);
        assert!(!category_is_paused("ambient", |c| c == "vfxambient"));
    }

    /// SetSoundSet 0x006BD0E0 at 0x006BD1EB: a project with `Disable2DAProbabilities` at 1 raises the creature's flag (+0x969),
    /// and nothing lowers it, though its set is changed; a thing that is not a creature has none.
    #[test]
    fn set_sound_set_disable_2da_probabilities_flag_is_raised_and_stays() {
        use crate::world::{
            World,
            creature::{ignores_2da_probabilities, set_ignores_2da_probabilities, set_sound_set},
        };
        let mut world = World::default();
        let hero = world.hero();
        assert!(!ignores_2da_probabilities(&world, hero));
        set_sound_set(&mut world, hero, "ss_pc_mhuman_wise", false);
        set_ignores_2da_probabilities(&mut world, hero);
        assert!(ignores_2da_probabilities(&world, hero));
        set_sound_set(&mut world, hero, "ss_pc_default", false);
        assert!(ignores_2da_probabilities(&world, hero));
        assert!(!ignores_2da_probabilities(&world, 999_999));
    }

    /// The vegetation rustle's trigger (`PlayVegetationSound`): the squared 3-D distance from the last rustle is compared with the
    /// threshold (0x006A55C9: taken, a return, unless the threshold is below the squared distance), so a climb counts, and a creature
    /// that goes away and comes back to the place rustles nowhere. The callers pass no position (0x006A557D: the creature's own).
    #[test]
    fn vegetation_rustle_is_due_by_the_squared_3d_distance_0x006a55c9() {
        use crate::game::creature_update::Rustle;
        let mut r = Rustle::default();
        r.rustled(Vec3::ZERO, 50); // threshold 0.8 + 0.004 * 50 = 1.0
        assert!((r.threshold - 1.0).abs() < 1e-6);
        // 0.9 m along the ground: squared 0.81, not past 1.0; the same by the horizontal distance a path would have summed to 1.2.
        assert!(!r.due(Vec3::new(0.9, 0.0, 0.0), 3));
        // 0.9 m horizontally and 0.5 m up: squared 1.06, past it (the 2-D distance would not have been).
        assert!(r.due(Vec3::new(0.9, 0.0, 0.5), 3));
        // Equal is not past it (the compare takes the return when the threshold is not below the squared distance).
        assert!(!r.due(Vec3::new(1.0, 0.0, 0.0), 3));
        // Away and back: the place is what counts, not the path.
        assert!(!r.due(Vec3::ZERO, 3));
    }

    /// A vegetation row of 0 or less ends the call before anything is renewed (0x006A55DA): the place and the threshold stay, so the
    /// first step onto vegetation after bare ground rustles at once, with the table present (0x006A55E7, 0x006A55FE: the install always
    /// has sound_vegetation_type.gda). Past the checks the call renews both whether or not the table has a sound for the row
    /// (0x006A562D), the threshold as `0.8 + 0.004 * (rand() % 100)` of the C runtime's 15-bit generator (0x006A5655); the movement
    /// sound's own gate (0x006A5557) is asked by the caller before any of it.
    #[test]
    fn vegetation_rustle_renews_only_in_vegetation_0x006a55da() {
        use crate::game::creature_update::Rustle;
        let mut r = Rustle::default();
        assert!(
            !r.due(Vec3::new(5.0, 0.0, 0.0), 0),
            "bare ground: no rustle, nothing renewed"
        );
        assert_eq!(r, Rustle::default());
        assert!(r.due(Vec3::new(5.0, 0.0, 0.0), 2), "the first step in vegetation");
        r.rustled(Vec3::new(5.0, 0.0, 0.0), 32767 + 7); // 32774 % 100 = 74
        assert_eq!(r.last, Vec3::new(5.0, 0.0, 0.0));
        assert!((r.threshold - (0.8 + 0.004 * 74.0)).abs() < 1e-6);
    }

    /// CClientExoApp::UpdateSoundListener 0x005D6610 with the cut player's placing (CutscenePlayer::Update 0x007E3D30): in explore
    /// the listener is drawn from the controlled creature 1.8 m up toward the camera; the fly camera draws nothing; a conversation
    /// or a cutscene leaves it unless a cut places it (at the game camera where the cut has no camera actor, 0x007E3D8A); a load
    /// puts it at the origin.
    #[test]
    fn update_sound_listener_0x005d6610() {
        use crate::audio::{LISTENER_PLAYER_HEIGHT, ListenerPlace, update_sound_listener};
        /// Fixture: a camera 10 m up over the origin.
        const CAMERA: Vec3 = Vec3::new(0.0, 0.0, 10.0);
        /// Fixture: the controlled creature on the ground at the origin.
        const PLAYER: Vec3 = Vec3::new(0.0, 0.0, 0.0);
        /// Fixture: a share of the way to the camera.
        const BLEND: f32 = 0.5;
        let Vec3 {
            x: _,
            y: _,
            z: camera_z,
        } = CAMERA;
        let drawn = LISTENER_PLAYER_HEIGHT + (camera_z - LISTENER_PLAYER_HEIGHT) * BLEND;
        assert_eq!(
            update_sound_listener(GameMode::Explore, Some(CAMERA), Some(PLAYER), None, Some(BLEND)),
            ListenerPlace::At(Vec3::new(0.0, 0.0, drawn))
        );
        assert_eq!(
            update_sound_listener(GameMode::FlyCam, Some(CAMERA), Some(PLAYER), None, Some(BLEND)),
            ListenerPlace::At(CAMERA)
        );
        for mode in [GameMode::Dialog, GameMode::Cutscene] {
            assert_eq!(
                update_sound_listener(mode, Some(CAMERA), Some(PLAYER), None, Some(BLEND)),
                ListenerPlace::Keep
            );
            assert_eq!(
                update_sound_listener(mode, Some(CAMERA), Some(PLAYER), Some(CAMERA), Some(BLEND)),
                ListenerPlace::At(CAMERA)
            );
        }
        assert_eq!(
            update_sound_listener(GameMode::Loading, Some(CAMERA), Some(PLAYER), None, Some(BLEND)),
            ListenerPlace::At(Vec3::ZERO)
        );
    }
}
