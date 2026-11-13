//! The engine's sound rules that need no audio device (DAOLib dev/AUDIO.md, "Ambience", Q5 and Q7, and the listener's
//! reverb of 2026-10-31): a sound object's flags, what its fields do to its FMOD event, the audio triggers' enter and
//! leave, the listener's reverb stack, the renderer's three reverb groups with their fade, and which reverb an event
//! sends to. The host plays; these say what to play and when.

use crate::GameMode;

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

/// The length of `v` as the exe sums it (y² + x², then + z², on the x87 stack; `Vector3::Magnitude` 0x00451990, and the
/// same sequence inline elsewhere): the sum stored as a float, its root rounded to a float.
fn magnitude(v: [f32; 3]) -> f32 {
    let [x, y, z] = v.map(f64::from);
    let squared = (y * y + x * x + z * z) as f32;
    f64::from(squared).sqrt() as f32
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}

/// A sounds region's radius (`CCTriggerAudioVolume::Load` 0x0079A490, +0x530): the distance from its place (+0x120) to
/// the farthest of its corners (`at` - corner, each distance a float; a corner not nearer than the radius so far replaces
/// it, so a NaN does), plus [`PANNABLE_MARGIN`]; the margin alone with no corners.
pub fn audio_volume_radius(at: [f32; 3], corners: &[[f32; 3]]) -> f32 {
    let mut radius = 0.0f32;
    for &corner in corners {
        let d = magnitude(sub(at, corner));
        radius = if d < radius { radius } else { d };
    }
    radius + PANNABLE_MARGIN
}

/// `CCTrigger::GetNearestPointOnOutline` (0x00798DE0): the point of the outline (each corner to the next, the last to the
/// first) nearest `point`, in 3D. On each edge `a` to `b` the share t = (p - a) . (b - a) / |b - a|² (each sum a float):
/// over 1 gives `a` + (`b` - `a`), under 0 gives `a`, else `a` + t (`b` - `a`); a NaN share gives a NaN point, never taken. The
/// first point strictly nearer than any before (from [`OUTLINE_SEARCH_START`]) is the answer; none (no corners, or all
/// 10000 or more away) gives (0, 0, 0). The trigger's cache of the last point asked (+0x4E0, +0x4F0) answers the same.
pub fn get_nearest_point_on_outline(outline: &[[f32; 3]], point: [f32; 3]) -> [f32; 3] {
    let mut best = (OUTLINE_SEARCH_START, [0.0f32; 3]);
    let n = outline.len();
    for i in 0..n {
        let (a, b) = (outline[i], outline[if i == n - 1 { 0 } else { i + 1 }]);
        let ap = sub(point, a);
        let ab = sub(b, a);
        let [ax, ay, az] = ab.map(f64::from);
        let [px, py, pz] = ap.map(f64::from);
        let along = (ay * py + ax * px + az * pz) as f32;
        let length = (ay * ay + ax * ax + az * az) as f32;
        let t = along / length;
        let candidate = if t > 1.0 {
            std::array::from_fn(|i| a[i] + ab[i])
        } else if t < 0.0 {
            a
        } else {
            // t in [0, 1], or NaN (0x00798F28: `FLDZ; FCOMP`, an unordered compare falls to the scaling).
            std::array::from_fn(|i| a[i] + t * ab[i])
        };
        let d = magnitude(sub(point, candidate));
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
    Position([f32; 3]),
    /// Set3DPosition to the outline's point, then `Set3DOrientation` (0x005B67F0) to the unit direction from it to the
    /// listener.
    Panned { position: [f32; 3], orientation: [f32; 3] },
}

/// The region a pannable object belongs to, as its tick reads it: its place (+0x120), radius (+0x530,
/// [`audio_volume_radius`]) and outline's corners in the world.
#[derive(Clone, Copy, Debug)]
pub struct PannableRegion<'a> {
    pub at: [f32; 3],
    pub radius: f32,
    pub outline: &'a [[f32; 3]],
}

/// A sounds region's sound object's own state (`CCSoundObjectPannable`, constructor 0x007C2B20 zeroes both): the listener's
/// place at the last placing (+0x4C0) and the seconds since (+0x4D0).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pannable {
    pub listener_at: [f32; 3],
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
    /// facing the listener ([`crate::angle::normalized`]), and the timer is set to 0.06. Otherwise the event stays where it
    /// was.
    #[allow(clippy::too_many_arguments)]
    pub fn ai_update(
        &mut self,
        seconds: f32,
        mode: GameMode,
        listener: [f32; 3],
        region: PannableRegion<'_>,
        max_distance: f32,
        inside: bool,
        rand: impl FnOnce() -> u32,
    ) -> Option<PannableOrder> {
        self.timer += seconds;
        if mode == GameMode::Loading {
            return None;
        }
        let reach = f64::from(magnitude(sub(region.at, listener))) - f64::from(max_distance);
        if f64::from(region.radius) < reach {
            return None;
        }
        if inside {
            return Some(PannableOrder::Position(listener));
        }
        let moved = magnitude(sub(listener, self.listener_at));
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
        let [x, y, _] = get_nearest_point_on_outline(region.outline, listener);
        let [_, _, z] = listener;
        let position = [x, y, z];
        let orientation = crate::angle::normalized(sub(listener, position));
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

impl EventProperties {
    /// Part of `CCSoundObject::CreateEventInstance`: `CCSoundObject::CreateEventInstance` (0x007C23D0), step 5: only with `MaxDistanceMult` above 0 (a missing field
    /// reads 0 and leaves the designer's event). Volume times the decibel factor, pitch added, fades replaced, both
    /// distances times the multiplier, cones replaced and the cone's outside volume times the factor of `ConeVolume`.
    /// `SetEventProperties` writes the minimum distance only when it is above 0, and for a custom rolloff the maximum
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

    /// The value `SetEventProperties` gives FMOD's 3D_MINDISTANCE: the new minimum only when above 0, else the event's
    /// own `original`.
    pub fn min_distance_property(&self, original: f32) -> f32 {
        if self.min_distance > 0.0 {
            self.min_distance
        } else {
            original
        }
    }

    /// The value it gives 3D_MAXDISTANCE (0x005BECE3): the maximum, or for a custom rolloff the maximum over the
    /// event's own (`original_max`), the curve being scaled rather than cut.
    pub fn max_distance_property(&self, original_max: f32) -> f32 {
        if self.custom_rolloff && original_max > 0.0 {
            self.max_distance / original_max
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

// --- The music-volume trigger (CCTriggerAudioMusicVolume, Type 5) ----------------------------------------------------

/// A music state to set after a delay (`SoundManager::SetMusicIntensity` 0x005B6E80, which stores both on the theme
/// when there is one: +0x8C and +0x88; the theme's update counts the delay down unless the game is loading).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MusicStateOrder {
    pub state: i32,
    pub delay_s: f32,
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
    /// there and seconds once loaded, the integer times the double 0.001 ([`SECONDS_PER_MS`](crate::ai_slice::SECONDS_PER_MS),
    /// 0x00AE7118) rounded to a float (`FILD`, `FMUL double`, `FSTP float` at 0x00799B29 and 0x00799B56).
    pub fn from_file(enter_state: i32, exit_state: i32, enter_delay_ms: i32, exit_delay_ms: i32) -> Self {
        let seconds = |ms: i32| (f64::from(ms) * crate::ai_slice::SECONDS_PER_MS) as f32;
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
    pub fn fade_progress(&self, group: usize) -> Option<f32> {
        let remaining = *self.remaining.get(group)?;
        (remaining > 0.0).then_some(1.0 - remaining)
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

    /// Part of `ReverbChannelGroup_UpdateFade`: `ReverbChannelGroup_UpdateFade` (0x005C09A0) for every group, each frame: a running fade loses `dt / 0.33`.
    /// Returns the groups to send to FMOD this frame and how far each has come (0 at the start, 1 done; the fields
    /// are `start + (target - start) * progress`, see [`blend`]): the whole preset goes every frame of the fade.
    pub fn update_fade(&mut self, dt: f32) -> Vec<(usize, f32)> {
        let mut sent = Vec::new();
        for g in 1..REVERB_GROUPS {
            if self.remaining[g] <= 0.0 {
                continue;
            }
            self.remaining[g] -= dt / REVERB_BLEND_S;
            if self.remaining[g] <= 0.0 {
                self.remaining[g] = 0.0;
            }
            sent.push((g, 1.0 - self.remaining[g]));
        }
        sent
    }
}

/// One numeric field of a preset mid-fade (`ReverbChannelGroup_BlendFloat` 0x005BFC40): `start + (target - start) *
/// progress`, worked on the x87 stack at double precision and rounded to a float once as it is stored (0x005BFC60).
/// The integer fields are [`blend_int`] (`BlendInt` 0x005BFC00).
pub fn blend(start: f32, target: f32, progress: f32) -> f32 {
    let start = f64::from(start);
    (start + (f64::from(target) - start) * f64::from(progress)) as f32
}

/// `ReverbChannelGroup_BlendInt` (0x005BFC00): `start + (target - start) * progress`, truncated toward zero (`_ftol2_sse`
/// 0x008E34F0). Only `start` is rounded to a float first (0x005BFC04); `target` is loaded as it is (0x005BFC12), the sum
/// is worked at the x87's double precision and rounded to a float once (0x005BFC24) before it is truncated.
pub fn blend_int(start: i32, target: i32, progress: f32) -> i32 {
    let start = f64::from(start as f32);
    let blended = (start + (f64::from(target) - start) * f64::from(progress)) as f32;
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
    pub at: [f32; 3],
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
pub fn update_playback_limits(group: &mut [LimitedVoice], listener: [f32; 3]) -> Vec<LimitOrder> {
    let mut limit = 0;
    let mut by_distance: Vec<(f32, LimitedVoice)> = Vec::with_capacity(group.len());
    for v in group.iter() {
        let squared =
            v.at.iter()
                .zip(listener)
                .map(|(&a, l)| f64::from(a - l))
                .map(|d| d * d)
                .sum::<f64>() as f32;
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
    At([f32; 3]),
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
    camera: Option<[f32; 3]>,
    controlled: Option<[f32; 3]>,
    cut: Option<[f32; 3]>,
    blend: Option<f32>,
) -> ListenerPlace {
    match mode {
        GameMode::Loading | GameMode::Pregame | GameMode::Invalid => ListenerPlace::At([0.0; 3]),
        GameMode::Dialog | GameMode::Cutscene => cut.map_or(ListenerPlace::Keep, ListenerPlace::At),
        _ => {
            let Some(camera) = camera else {
                return ListenerPlace::At([0.0; 3]);
            };
            let player = match mode {
                GameMode::FlyCam | GameMode::PartyPicker => None,
                _ => controlled.map(|[x, y, z]| [x, y, z + LISTENER_PLAYER_HEIGHT]),
            };
            ListenerPlace::At(match (player, blend) {
                (Some(p), Some(b)) => std::array::from_fn(|i| p[i] + (camera[i] - p[i]) * b),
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
pub fn duck_gain(category: &str, ducks: &std::collections::HashMap<String, f32>) -> f32 {
    let held = |name: &str| ducks.get(name).copied().unwrap_or(1.0);
    held(category)
        .min(parent_category(category).map_or(1.0, held))
        .min(held(ALL_CATEGORIES))
}

/// The name a duck gives for every category at once: the empty name `SetCategory` takes (the name's length at +0x14 zero,
/// 0x005C3A8C).
pub const ALL_CATEGORIES: &str = "";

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

#[cfg(test)]
mod tests {
    use super::*;

    /// Fixture: the gains a test's ducks hold.
    const NEAR_SILENT: f32 = 0.1;
    /// Fixture: a gain between the two.
    const HALF: f32 = 0.5;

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
        let both = ducks(&[("vfxambient", HALF), ("vfxamb_combat", NEAR_SILENT)]);
        assert_eq!(duck_gain("vfxamb_combat", &both), NEAR_SILENT);
        assert_eq!(duck_gain("music", &ducks(&[(ALL_CATEGORIES, HALF)])), HALF);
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
        let seconds = |ms: i32| (f64::from(ms) * crate::ai_slice::SECONDS_PER_MS) as f32;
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
        let progress = ((1u32 << 24) - 1) as f32 / (1u64 << 48) as f32;
        assert_eq!(blend_int(0, (1 << 24) + 1, progress), 1);
    }

    // The blend is worked at double precision and rounded to a float once (0x005BFC24): 1 + 25165824 * (2/3 as a float)
    // is 16777217.5, which rounds to 16777218; rounding the product first (16777216) would give a tie, kept at 16777216.
    #[test]
    fn blend_int_rounds_the_blend_to_a_float_once() {
        assert_eq!(blend_int(1, 1 + 3 * (1 << 23), 2.0 / 3.0), 16_777_218);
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

    fn limited(x: f32, playing: bool) -> LimitedVoice {
        LimitedVoice {
            at: [x, 0.0, 0.0],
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
        let orders = update_playback_limits(&mut group, [0.0; 3]);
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
        assert!(update_playback_limits(&mut group, [0.0; 3]).is_empty());
        // A stopped near instance is not restarted either.
        let mut near = limited(1.0, false);
        near.stopped = true;
        assert!(update_playback_limits(&mut [near], [0.0; 3]).is_empty());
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
                update_playback_limits(&mut group, [0.0; 3]),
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
            assert_eq!(update_playback_limits(&mut group, [0.0; 3]), vec![LimitOrder::Start(0)]);
            assert_eq!(group, [a, b]);
        }
    }

    fn at(p: [f32; 3], max_playbacks: i32, playing: bool) -> LimitedVoice {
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
        let near = at([1.0, 2.0, 7.0], 1, true);
        let far = at([4.0, 6.0, 3.0], 1, true);
        let mut group = [far, near];
        assert_eq!(
            update_playback_limits(&mut group, [1.0, 2.0, 3.0]),
            vec![LimitOrder::Stop(1)]
        );
        assert_eq!(group, [near, far]);
        assert!(update_playback_limits(&mut [far, near], [0.0; 3]).is_empty());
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
        update_playback_limits(&mut group, [0.0; 3]);
        assert_eq!(group.map(|v| v.at[0]), [2.0, 4.0, 10.0, 30.0]);
        let (a, b) = (limited(5.0, true), limited(-5.0, true));
        let mut tie = [a, b];
        update_playback_limits(&mut tie, [0.0; 3]);
        assert_eq!(tie, [a, b]);
        let mut tie = [b, a];
        update_playback_limits(&mut tie, [0.0; 3]);
        assert_eq!(tie, [b, a]);
        // The sorted group is what the next pass takes, and it stays as it is.
        let mut again = group;
        update_playback_limits(&mut again, [0.0; 3]);
        assert_eq!(again, group);
    }

    // The limit is the max playbacks of the last instance above 0 in the group's order before it is sorted.
    #[test]
    fn the_limit_is_the_last_positive_max_playbacks_before_the_sort() {
        // In the vector's order: 3 (at 1 m), 1 (at 2 m), 0 and -1: the limit is 1, and all but the nearest stop.
        let mut group = [
            at([1.0, 0.0, 0.0], 3, true),
            at([2.0, 0.0, 0.0], 1, true),
            at([3.0, 0.0, 0.0], 0, true),
            at([4.0, 0.0, 0.0], -1, true),
        ];
        assert_eq!(
            update_playback_limits(&mut group, [0.0; 3]),
            vec![LimitOrder::Stop(3), LimitOrder::Stop(2), LimitOrder::Stop(1)]
        );
        // Before the sort the 3 is last (the sorted group would end on the 1): with a limit of 3 none is past it.
        assert!(
            update_playback_limits(
                &mut [at([2.0, 0.0, 0.0], 1, true), at([1.0, 0.0, 0.0], 3, true)],
                [0.0; 3]
            )
            .is_empty()
        );
    }

    // With no max playbacks above 0 the limit is 0: every instance is past it, measured from 0 m.
    #[test]
    fn without_a_positive_max_playbacks_every_instance_is_past_a_limit_of_nought() {
        let mut group = [at([0.3, 0.0, 0.0], 0, true), at([1.0, 0.0, 0.0], 0, true)];
        assert_eq!(update_playback_limits(&mut group, [0.0; 3]), vec![LimitOrder::Stop(1)]);
        // Not playing and near, but past a limit of 0: not started.
        assert!(update_playback_limits(&mut [at([0.1, 0.0, 0.0], 0, false)], [0.0; 3]).is_empty());
    }

    // The reference distance is the limit-th nearest's; with a limit above the group's size nothing is past it.
    #[test]
    fn the_reference_distance_is_the_limit_th_nearest_instance() {
        let mut group = [
            at([1.0, 0.0, 0.0], 2, true),
            at([3.0, 0.0, 0.0], 2, true),
            at([3.0 + LIMIT_STOP_MARGIN, 0.0, 0.0], 2, true),
            at([3.6, 0.0, 0.0], 2, true),
        ];
        assert_eq!(update_playback_limits(&mut group, [0.0; 3]), vec![LimitOrder::Stop(3)]);
        let mut few = [at([1.0, 0.0, 0.0], 5, true), at([30.0, 0.0, 0.0], 5, true)];
        assert!(update_playback_limits(&mut few, [0.0; 3]).is_empty());
    }

    // Past the limit an instance is stopped only when it is more than 0.5 m beyond the nth (exactly 0.5 m is left), not
    // stopped on purpose, and valid (IsValid 0x005B6580: it has an event to stop).
    #[test]
    fn past_the_limit_only_a_valid_instance_beyond_the_margin_is_stopped() {
        let nth = at([2.0, 0.0, 0.0], 1, true);
        let edge = at([2.0 + LIMIT_STOP_MARGIN, 0.0, 0.0], 1, true);
        assert!(update_playback_limits(&mut [nth, edge], [0.0; 3]).is_empty());
        let beyond = at([3.0, 0.0, 0.0], 1, true);
        assert_eq!(
            update_playback_limits(&mut [nth, beyond], [0.0; 3]),
            vec![LimitOrder::Stop(1)]
        );
        let mut invalid = beyond;
        invalid.valid = false;
        assert!(update_playback_limits(&mut [nth, invalid], [0.0; 3]).is_empty());
        let mut kept = beyond;
        kept.stopped = true;
        assert!(update_playback_limits(&mut [nth, kept], [0.0; 3]).is_empty());
        // Not playing does not spare it: a stop goes to every valid one past the limit.
        let mut silent = beyond;
        silent.playing = false;
        assert_eq!(
            update_playback_limits(&mut [nth, silent], [0.0; 3]),
            vec![LimitOrder::Stop(1)]
        );
    }

    // IsValid 0x005B6580..0x005B6584, 0x005B6590: an instance with no content answers false, so UpdatePlaybackLimits
    // does not stop it by the limit, however far past the limit it is, playing or not.
    #[test]
    fn an_instance_with_no_content_is_never_stopped_by_the_limit() {
        let nth = at([2.0, 0.0, 0.0], 1, true);
        for playing in [true, false] {
            for x in [3.0, 10.0, 1000.0] {
                let mut bare = at([x, 0.0, 0.0], 1, playing);
                bare.valid = false;
                let mut group = [bare, nth];
                assert!(update_playback_limits(&mut group, [0.0; 3]).is_empty(), "{x} {playing}");
                assert_eq!(group, [nth, bare]);
            }
        }
    }

    // IsValid 0x005B6586..0x005B658E: an instance with content answers its own content's validity, unchanged. Past the
    // limit each instance is stopped by its own answer alone, and the answer is asked only there: an instance within
    // the limit is started whatever its validity.
    #[test]
    fn each_instance_past_the_limit_is_stopped_by_its_own_validity_alone() {
        let mut near = at([2.0, 0.0, 0.0], 1, true);
        near.valid = false;
        let valid = at([10.0, 0.0, 0.0], 1, true);
        let mut farthest = at([30.0, 0.0, 0.0], 1, true);
        farthest.valid = false;
        // Neither the invalid nth nor the invalid farthest decides the valid one's stop.
        assert_eq!(
            update_playback_limits(&mut [near, valid, farthest], [0.0; 3]),
            vec![LimitOrder::Stop(1)]
        );
        let mut all_valid = [at([2.0, 0.0, 0.0], 1, true), valid, at([30.0, 0.0, 0.0], 1, true)];
        assert_eq!(
            update_playback_limits(&mut all_valid, [0.0; 3]),
            vec![LimitOrder::Stop(2), LimitOrder::Stop(1)]
        );
        // Within the limit and not playing: started, valid or not.
        near.playing = false;
        assert_eq!(
            update_playback_limits(&mut [near, valid], [0.0; 3]),
            vec![LimitOrder::Stop(1), LimitOrder::Start(0)]
        );
    }

    // A stop by the limits clears the instance's +0xC0 again, so it is not "stopped on purpose": once it is among the
    // nearest again (and not playing) the next pass starts it.
    #[test]
    fn an_instance_the_limit_stopped_is_started_again_once_it_is_near() {
        let mut group = [at([1.0, 0.0, 0.0], 1, true), at([5.0, 0.0, 0.0], 1, true)];
        assert_eq!(update_playback_limits(&mut group, [0.0; 3]), vec![LimitOrder::Stop(1)]);
        group[1].playing = false;
        assert!(!group[1].stopped);
        // The listener walks over to it: it is now the nearest, and the other one is 4 m beyond it.
        assert_eq!(
            update_playback_limits(&mut group, [5.0, 0.0, 0.0]),
            vec![LimitOrder::Stop(1), LimitOrder::Start(0)]
        );
        assert_eq!(group[0].at, [5.0, 0.0, 0.0]);
    }

    // Within the limit an instance not playing (IsPlaying 0x005B6560 with 0) is started when strictly nearer than its
    // maximum distance times 1.1 plus 2 m.
    #[test]
    fn within_the_limit_a_silent_instance_starts_only_inside_its_widened_maximum_distance() {
        let mut v = at([LIMIT_START_SLACK as f32, 0.0, 0.0], 1, false);
        v.max_distance = 0.0;
        assert!(update_playback_limits(&mut [v], [0.0; 3]).is_empty());
        v.at = [1.9, 0.0, 0.0];
        assert_eq!(update_playback_limits(&mut [v], [0.0; 3]), vec![LimitOrder::Start(0)]);
        v.max_distance = 10.0;
        v.at = [12.9, 0.0, 0.0];
        assert_eq!(update_playback_limits(&mut [v], [0.0; 3]), vec![LimitOrder::Start(0)]);
        v.at = [13.1, 0.0, 0.0];
        assert!(update_playback_limits(&mut [v], [0.0; 3]).is_empty());
    }

    // A playing instance within the limit is left as it is, however far it is.
    #[test]
    fn a_playing_instance_within_the_limit_is_left_alone() {
        let mut group = [at([1.0, 0.0, 0.0], 2, true), at([500.0, 0.0, 0.0], 2, true)];
        assert!(update_playback_limits(&mut group, [0.0; 3]).is_empty());
    }

    // An instance stopped on purpose (+0xC0) is neither stopped past the limit nor started within it.
    #[test]
    fn the_limits_never_touch_an_instance_stopped_on_purpose() {
        let mut near = at([1.0, 0.0, 0.0], 1, false);
        near.stopped = true;
        let mut far = at([30.0, 0.0, 0.0], 1, true);
        far.stopped = true;
        assert!(update_playback_limits(&mut [far, near], [0.0; 3]).is_empty());
    }

    // The pass walks the sorted group from the farthest to the nearest, and its orders come in that order.
    #[test]
    fn the_orders_come_from_the_farthest_instance_to_the_nearest() {
        let mut group = [
            at([20.0, 0.0, 0.0], 2, true),
            at([1.0, 0.0, 0.0], 2, false),
            at([30.0, 0.0, 0.0], 2, true),
            at([2.0, 0.0, 0.0], 2, false),
            at([10.0, 0.0, 0.0], 2, true),
        ];
        assert_eq!(
            update_playback_limits(&mut group, [0.0; 3]),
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
        let mut first = [at([1.0, 0.0, 0.0], 1, true), at([5.0, 0.0, 0.0], 1, true)];
        let mut second = [at([3.0, 0.0, 0.0], 1, false)];
        assert_eq!(update_playback_limits(&mut first, [0.0; 3]), vec![LimitOrder::Stop(1)]);
        assert_eq!(
            update_playback_limits(&mut second, [0.0; 3]),
            vec![LimitOrder::Start(0)]
        );
    }

    // --- CCSoundObjectPannable::AIUpdate 0x007C2EE0 and what it calls ---

    /// Fixture: a 20 by 20 square region on the ground about the origin, corners in order.
    const SQUARE: [[f32; 3]; 4] = [
        [-10.0, -10.0, 0.0],
        [10.0, -10.0, 0.0],
        [10.0, 10.0, 0.0],
        [-10.0, 10.0, 0.0],
    ];

    /// Fixture: the event's max distance, long enough that the listeners below are within reach.
    const REACH: f32 = 50.0;

    fn square_region(radius: f32) -> PannableRegion<'static> {
        PannableRegion {
            at: [0.0; 3],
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
                [20.0, 0.0, 0.0],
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
                [1000.0, 0.0, 0.0],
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
                [20.0, 0.0, 0.0],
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
                [20.0, 0.0, 0.0],
                square_region(18.0),
                REACH,
                false,
                no_rand
            ),
            None
        );
        assert_eq!(p.listener_at, [0.0; 3]);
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
                [30.0, 0.0, 0.0],
                square_region(10.0),
                20.0,
                true,
                no_rand
            ),
            Some(PannableOrder::Position([30.0, 0.0, 0.0]))
        );
        let mut beyond = Pannable::default();
        assert_eq!(
            beyond.ai_update(
                0.0,
                GameMode::Explore,
                [30.5, 0.0, 0.0],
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
                [30.5, 0.0, 0.0],
                square_region(10.0),
                20.0,
                false,
                no_rand
            ),
            None,
            "out of reach the timer is not restarted however far the listener moved"
        );
        assert_eq!(beyond.listener_at, [0.0; 3]);
    }

    /// 0x007C2FC7-0x007C2FF9: inside the region the event is at the listener every tick; timer and kept place untouched.
    #[test]
    fn inside_its_region_a_pannable_object_is_at_the_listener() {
        let mut p = Pannable {
            listener_at: [1.0, 2.0, 3.0],
            timer: 0.5,
        };
        assert_eq!(
            p.ai_update(
                0.1,
                GameMode::Explore,
                [2.0, -3.0, 1.5],
                square_region(18.0),
                REACH,
                true,
                no_rand
            ),
            Some(PannableOrder::Position([2.0, -3.0, 1.5]))
        );
        assert_eq!(p.timer, 0.5 + 0.1);
        assert_eq!(p.listener_at, [1.0, 2.0, 3.0]);
    }

    /// 0x007C3027-0x007C3043: outside, a timer under 0.06 and a move of 4 or less (exactly 4 included) do nothing.
    #[test]
    fn outside_a_pannable_object_waits_for_its_time_or_a_move_over_4() {
        let mut p = Pannable {
            listener_at: [20.0, 0.0, 0.0],
            timer: 0.0,
        };
        let at = [20.0 + PANNABLE_MARGIN, 0.0, 0.0];
        assert_eq!(
            p.ai_update(0.01, GameMode::Explore, at, square_region(18.0), REACH, false, no_rand),
            None
        );
        assert_eq!(p.timer, 0.01);
        assert_eq!(p.listener_at, [20.0, 0.0, 0.0]);
    }

    /// 0x007C3049-0x007C306A: the time reached, the timer restarts at rand() % 100 x 0.0003 - 0.005.
    #[test]
    fn a_pannable_timer_restarts_at_a_random_hundredth_step() {
        let mut p = Pannable {
            listener_at: [20.0, 0.0, 0.0],
            timer: 0.0,
        };
        assert_eq!(
            p.ai_update(
                0.07,
                GameMode::Explore,
                [20.0, 0.0, 0.0],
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
            listener_at: [20.0, 0.0, 0.0],
            timer: 0.0,
        };
        zero.ai_update(
            0.07,
            GameMode::Explore,
            [20.0, 0.0, 0.0],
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
            listener_at: [20.0, 0.0, 0.0],
            timer: 0.0,
        };
        let order = p.ai_update(
            0.0,
            GameMode::Explore,
            [20.0, 4.5, 0.0],
            square_region(18.0),
            REACH,
            false,
            || 0,
        );
        assert!(matches!(order, Some(PannableOrder::Panned { .. })));
        assert_eq!(p.listener_at, [20.0, 4.5, 0.0]);
    }

    /// 0x007C3070-0x007C307F: after the restart, a move of 0.25 or less leaves the event and the kept place.
    #[test]
    fn a_move_of_a_quarter_or_less_leaves_a_pannable_object_where_it_was() {
        let mut p = Pannable {
            listener_at: [20.0, 0.0, 0.0],
            timer: 0.0,
        };
        let at = [20.0 + PANNABLE_MIN_MOVE, 0.0, 0.0];
        assert_eq!(
            p.ai_update(0.07, GameMode::Explore, at, square_region(18.0), REACH, false, || 0),
            None
        );
        assert_eq!(p.listener_at, [20.0, 0.0, 0.0]);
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
            listener_at: [20.0, 0.0, 0.0],
            timer: 0.0,
        };
        let listener = [20.0, 0.0, 5.0];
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
                position: [10.0, 0.0, 5.0],
                orientation: [1.0, 0.0, 0.0],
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
            listener_at: [20.0, 3.0, 5.0],
            timer: PANNABLE_WAIT_AFTER_MOVE_S,
        };
        let listener = [20.0, 3.0, 5.0];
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
                listener_at: [0.0; 3],
                timer: 0.0
            }
        );
        assert_eq!(
            p.ai_update(
                0.0,
                GameMode::Explore,
                [20.0, 0.0, 0.0],
                square_region(18.0),
                REACH,
                false,
                || 0
            ),
            Some(PannableOrder::Panned {
                position: [10.0, 0.0, 0.0],
                orientation: [1.0, 0.0, 0.0],
            })
        );
    }

    /// 0x00798DE0: each edge corner to corner, the last to the first, in 3D; past an end the end, before a start the
    /// start, else the projection; the first strictly nearest wins.
    #[test]
    fn the_nearest_point_on_an_outline_is_sought_on_every_edge_in_3d() {
        // The closing edge (the last corner to the first) is an edge.
        assert_eq!(
            get_nearest_point_on_outline(&SQUARE, [-20.0, 0.0, 0.0]),
            [-10.0, 0.0, 0.0]
        );
        // Past both edges at a corner: the corner, from the edge ending there.
        assert_eq!(
            get_nearest_point_on_outline(&SQUARE, [20.0, 20.0, 0.0]),
            [10.0, 10.0, 0.0]
        );
        // Equally near all four edges: the first edge's point.
        assert_eq!(
            get_nearest_point_on_outline(&SQUARE, [0.0, 0.0, 0.0]),
            [0.0, -10.0, 0.0]
        );
        // Height counts: an upright edge.
        let upright = [[0.0, 0.0, 0.0], [0.0, 0.0, 10.0]];
        assert_eq!(get_nearest_point_on_outline(&upright, [1.0, 0.0, 5.0]), [0.0, 0.0, 5.0]);
        assert_eq!(
            get_nearest_point_on_outline(&upright, [1.0, 0.0, -5.0]),
            [0.0, 0.0, 0.0]
        );
    }

    /// 0x00798DE0: from 10000 with nothing found, (0, 0, 0): no corners, or every edge 10000 or more away.
    #[test]
    fn an_outline_with_nothing_within_10000_gives_the_origin() {
        assert_eq!(get_nearest_point_on_outline(&[], [5.0, 5.0, 5.0]), [0.0; 3]);
        let far = [
            [OUTLINE_SEARCH_START + 100.0, 0.0, 0.0],
            [OUTLINE_SEARCH_START + 100.0, 10.0, 0.0],
        ];
        assert_eq!(get_nearest_point_on_outline(&far, [0.0; 3]), [0.0; 3]);
    }

    /// CCTriggerAudioVolume::Load 0x0079A490 with +0x534 (0x0079B550): the farthest corner's distance plus 4.
    #[test]
    fn a_sounds_regions_radius_is_its_farthest_corner_plus_4() {
        assert_eq!(
            audio_volume_radius([1.0, 1.0, 1.0], &[[4.0, 5.0, 1.0], [1.0, 1.0, 13.0], [0.0, 1.0, 1.0]]),
            12.0 + PANNABLE_MARGIN
        );
        assert_eq!(audio_volume_radius([1.0, 1.0, 1.0], &[]), PANNABLE_MARGIN);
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
    use crate::GameMode;
    use crate::audio::{ChannelGroup, CutsceneStart, channel_group_position_ms, cutscene_start, scale_after_cutscene};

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
        use crate::{World, ignores_2da_probabilities, set_ignores_2da_probabilities, set_sound_set};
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
        use crate::Rustle;
        let mut r = Rustle::default();
        r.rustled([0.0; 3], 50); // threshold 0.8 + 0.004 * 50 = 1.0
        assert!((r.threshold - 1.0).abs() < 1e-6);
        // 0.9 m along the ground: squared 0.81, not past 1.0; the same by the horizontal distance a path would have summed to 1.2.
        assert!(!r.due([0.9, 0.0, 0.0], 3));
        // 0.9 m horizontally and 0.5 m up: squared 1.06, past it (the 2-D distance would not have been).
        assert!(r.due([0.9, 0.0, 0.5], 3));
        // Equal is not past it (the compare takes the return when the threshold is not below the squared distance).
        assert!(!r.due([1.0, 0.0, 0.0], 3));
        // Away and back: the place is what counts, not the path.
        assert!(!r.due([0.0; 3], 3));
    }

    /// A vegetation row of 0 or less ends the call before anything is renewed (0x006A55DA): the place and the threshold stay, so the
    /// first step onto vegetation after bare ground rustles at once, with the table present (0x006A55E7, 0x006A55FE: the install always
    /// has sound_vegetation_type.gda). Past the checks the call renews both whether or not the table has a sound for the row
    /// (0x006A562D), the threshold as `0.8 + 0.004 * (rand() % 100)` of the C runtime's 15-bit generator (0x006A5655); the movement
    /// sound's own gate (0x006A5557) is asked by the caller before any of it.
    #[test]
    fn vegetation_rustle_renews_only_in_vegetation_0x006a55da() {
        use crate::Rustle;
        let mut r = Rustle::default();
        assert!(!r.due([5.0, 0.0, 0.0], 0), "bare ground: no rustle, nothing renewed");
        assert_eq!(r, Rustle::default());
        assert!(r.due([5.0, 0.0, 0.0], 2), "the first step in vegetation");
        r.rustled([5.0, 0.0, 0.0], 32767 + 7); // 32774 % 100 = 74
        assert_eq!(r.last, [5.0, 0.0, 0.0]);
        assert!((r.threshold - (0.8 + 0.004 * 74.0)).abs() < 1e-6);
        // The draw is the C runtime's (the world's shared stream), not another generator.
        let mut w = crate::World::default();
        assert!(w.random.crt_rand() <= 0x7FFF);
    }

    /// CClientExoApp::UpdateSoundListener 0x005D6610 with the cut player's placing (CutscenePlayer::Update 0x007E3D30): in explore
    /// the listener is drawn from the controlled creature 1.8 m up toward the camera; the fly camera draws nothing; a conversation
    /// or a cutscene leaves it unless a cut places it (at the game camera where the cut has no camera actor, 0x007E3D8A); a load
    /// puts it at the origin.
    #[test]
    fn update_sound_listener_0x005d6610() {
        use crate::audio::{LISTENER_PLAYER_HEIGHT, ListenerPlace, update_sound_listener};
        /// Fixture: a camera 10 m up over the origin.
        const CAMERA: [f32; 3] = [0.0, 0.0, 10.0];
        /// Fixture: the controlled creature on the ground at the origin.
        const PLAYER: [f32; 3] = [0.0, 0.0, 0.0];
        /// Fixture: a share of the way to the camera.
        const BLEND: f32 = 0.5;
        let [_, _, camera_z] = CAMERA;
        let drawn = LISTENER_PLAYER_HEIGHT + (camera_z - LISTENER_PLAYER_HEIGHT) * BLEND;
        assert_eq!(
            update_sound_listener(GameMode::Explore, Some(CAMERA), Some(PLAYER), None, Some(BLEND)),
            ListenerPlace::At([0.0, 0.0, drawn])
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
            ListenerPlace::At([0.0; 3])
        );
    }
}
