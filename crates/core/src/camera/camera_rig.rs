//! `CameraRig`, the one camera every game mode moves (0x120 bytes, no vtable; constructor 0x006C3E80): a place, an
//! orientation and a field of view, a list of behaviour records kept in key order, the orbit's angles and eased zoom, the
//! pull-in out of walls, the trail behind a walking creature and the shake. The near fade's list, the rig's seventh part
//! (+0xA8), is [`super::near_fade`]'s, kept by the host by its own key.
//!
//! A behaviour record ([`Behaviour`], the exe's 0xA0-byte `CameraRigBehaviour`, constructor 0x006C23F0) is a kind, a key
//! and the kind's data ([`Data`]): position blend (0), rotation blend (1), orbit (2), look-at (3), the cutscene player's
//! camera (4), scalar blend (5, the field of view). The exe's variation among cameras is that kind number and the switch
//! in `CameraRig::Update` (0x006C4C60), not a class hierarchy; [`CameraRig::update_around`] is that update.
//!
//! The ease kinds of a blend (the record's +0x90): 1 is [`sine_ease_lookup`] of the progress p, 2 is the mean of it and p,
//! 3 is 2 (table(p / 2 + 0.5) - 0.5), anything else is linear. A kind of 4 or more also leaves the progress where it is,
//! which only a caller that sets it by hand uses.

use super::{
    MANAGER_STEP, ORBIT_DAMP, ORBIT_GAIN, PULL_BACK_DOT, PULL_EPSILON, PULL_IN, PULL_MASK, PULL_RADIUS, RELEASE_BAND,
    RELEASE_GAIN, RELEASE_MAX, SHAKE_DEGREES, Sweeps, WIDE_SCALE, ZOOM_EASE_GAIN, ZOOM_EASE_MAX, from_spherical,
    substeps, to_spherical,
};
use crate::math::Quat;
use crate::math::Vec3;

/// The sine ease's table size less one: the table has 1001 entries (0x00AF16A8).
const TABLE_STEPS: usize = 1000;

/// `Math::SineEaseLookup` (0x004EDF40): the table entry at `trunc(t x 1000)`, clamped to 0..=1000 (a negative t is entry 0,
/// above 1 is entry 1000). The exe's table is 1001 floats of (1 - cos(pi i / 1000)) / 2, computed here rather than copied: it
/// agrees with the exe's to 3e-8 at most, which no picture, script or state shows. The float to int conversion is the exe's
/// (0x004EDF4E `CVTTSS2SI`): a NaN or a value past the int range is the indefinite 0x80000000, a negative index, which is
/// entry 0 (0x004EDF59).
pub fn sine_ease_lookup(t: f32) -> f32 {
    // The double 1000 at 0x00AEBC00.
    let scaled = t * 1000.0;
    let converted = if scaled.is_nan() || !(-2_147_483_648.0..2_147_483_648.0).contains(&scaled) {
        i32::MIN
    } else {
        scaled as i32
    };
    let index = converted.clamp(0, TABLE_STEPS as i32) as usize;
    (1.0 - (std::f64::consts::PI * index as f64 / TABLE_STEPS as f64).cos()) as f32 * 0.5
}

/// A blend's progress p (0 to 1) eased by its kind (the three updaters' common switch).
pub fn eased(ease: u32, p: f32) -> f32 {
    match ease {
        1 => sine_ease_lookup(p),
        2 => p * 0.5 + sine_ease_lookup(p) * 0.5,
        3 => {
            let s = sine_ease_lookup(p * 0.5 + 0.5);
            (s - 0.5) + (s - 0.5)
        }
        _ => p,
    }
}

/// The kinds of behaviour record, as the dispatch of `CameraRig::Update` (0x006C4C60) numbers them.
pub const POSITION_BLEND: u32 = 0;
pub const ROTATION_BLEND: u32 = 1;
pub const ORBIT: u32 = 2;
pub const LOOK_AT: u32 = 3;
pub const CUTSCENE_CAMERA: u32 = 4;
pub const SCALAR_BLEND: u32 = 5;

/// Which kinds exclude each other under one key (the table at 0x00B107D0, indexed by kind: position 1, orientation 2,
/// field of view 4): a new record whose mask meets the mask of the one already under its key takes that one's place.
const KIND_MASKS: [u32; 6] = [1, 2, 3, 2, 7, 4];

/// The key of the position and rotation blends, the orbit and the cutscene camera; the look-at's; the field of view's
/// scalar blend's.
pub const POSITION_KEY: i32 = 0;
pub const LOOK_AT_KEY: i32 = 1;
pub const FOV_KEY: i32 = 3;

/// The object id that stands for none (-1): the record then works about its focus point.
pub const NO_OBJECT: u32 = u32::MAX;

/// The look-at record's data (`StartLookAt` 0x006C4A00): the object looked at (-1 for none), the offset added to it and the
/// focus point used when there is no object.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LookAt {
    pub object: u32,
    pub offset: [f32; 4],
    pub focus: [f32; 4],
}

/// The orbit record's data (`StartOrbit` 0x006C4790, refreshed by `SetOrbit` 0x006C30D0): the object orbited (-1 from the
/// explore controller: the focus point, +0x90 and +0x50), the pivot's offset from it (+0x10), the close and far radii
/// (+0x40, +0x30) and the close pitch (+0x48) of the two blends, the live pitch from straight above (+0x38), the lag's yaw
/// and pitch speeds (+0x80, +0x84), and the zoom the rig's eases toward with the ease's speed (+0x88, +0x8C). The record's
/// yaw at the start (+0x34) is written by the exe and read by nothing, so it is not kept.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Orbit {
    pub object: u32,
    pub pivot_offset: Vec3,
    pub focus: Vec3,
    pub close: f32,
    pub far: f32,
    pub close_pitch: f32,
    pub pitch: f32,
    pub yaw_speed: f32,
    pub pitch_speed: f32,
    pub zoom_target: f32,
    pub zoom_speed: f32,
}

/// What a record holds besides its kind and key: the fields of its kind.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Data {
    /// A record as `CameraRigBehaviour::CameraRigBehaviour` (0x006C23F0) leaves it, before its starter fills it.
    Other,
    LookAt(LookAt),
    /// +0x10 target, +0x20 start, +0x80 progress, +0x84 duration, +0x90 ease.
    Position {
        target: [f32; 4],
        start: [f32; 4],
        progress: f32,
        duration: f32,
        ease: u32,
    },
    /// +0x60 the end, +0x70 the start, +0x80 the rate (seconds, or degrees a second), +0x84 the angle to cover, +0x88 the
    /// progress, +0x90 whether the rate is seconds (nonzero) or degrees a second (0).
    Rotation {
        to: Quat,
        from: Quat,
        rate: f32,
        angle: f32,
        progress: f32,
        in_seconds: bool,
    },
    /// +0x88 the start, +0x8c the end, +0x80 progress, +0x84 duration, +0x90 ease.
    Scalar {
        from: f32,
        to: f32,
        progress: f32,
        duration: f32,
        ease: u32,
    },
    Orbit(Orbit),
    /// The cutscene player's camera (`SetCutscenePlayer` 0x006C4AF0): it uses no field but its kind and key.
    CutsceneCamera,
}

/// One behaviour record: its kind and key (+0 and +4) and its data.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Behaviour {
    pub kind: u32,
    pub key: i32,
    pub data: Data,
}

/// The rig's collision mode (+0x30, written by `SetCollisionMode` 0x006C2890), which `CameraRig::Update` (0x006C4C60) runs
/// the pull-in by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollisionMode {
    /// 0: nothing cast (every mode but explore and combat; the tactical end in a level of rooms).
    Off = 0,
    /// 1: the close view's capsule sweep and its held release.
    Close = 1,
    /// 2: the band between the views, nothing cast and the release's gain the band's.
    Band = 2,
    /// 3: the tactical end's sphere test of the camera's place.
    Tactical = 3,
}

/// What the rig's update asks of other areas: the physics scene's sweeps (none: a world with no scene, where every test
/// passes), an object's place by its id (`CameraRig::FindObject` 0x006C2850, the place at the object's +0x120), and the
/// cutscene player's camera view while it has one (`CutscenePlayer::GetCameraView` 0x007CDC90: place, orientation, field of
/// view in degrees).
pub struct Around<'a> {
    pub scene: Option<&'a dyn Sweeps>,
    pub find: &'a dyn Fn(u32) -> Option<[f32; 4]>,
    pub cutscene_view: Option<([f32; 4], Quat, f32)>,
}

fn no_object(_: u32) -> Option<[f32; 4]> {
    None
}

impl Around<'static> {
    /// No scene, no object, no cutscene.
    pub fn nothing() -> Self {
        Self {
            scene: None,
            find: &no_object,
            cutscene_view: None,
        }
    }
}

/// The rig. Its place and look are open to every mode, as the exe's modes read and write them: the final place (+0x70),
/// the place the behaviours write (+0x80), the orientation (+0x90, a unit quaternion whose y axis is the way the camera
/// looks and z its up) and the vertical field of view (+0xA0, degrees). The rest is the rig's own.
///
/// Not kept, the exe having no reader for them: the measured radius (+0x28), the snap-zoom byte (+0x3D, which no
/// function sets), +0x10, +0x14, +0x2C and +0x60.
#[derive(Clone, Debug, PartialEq)]
pub struct CameraRig {
    pub place: [f32; 4],
    pub blended: [f32; 4],
    pub orientation: Quat,
    pub fov: f32,
    /// The trail behind a creature walking a path (+0, +4), which the steering and the creature's movement arm and clear.
    pub trail: Trail,
    /// The shake (+0x114).
    pub shake: CameraShake,
    behaviours: Vec<Behaviour>,
    /// The pitch's limits (+0xC, +8), radians from straight above.
    pitch_min: f32,
    pitch_max: f32,
    /// The orbit's yaw as measured from the place plus the substep's turn (+0x18), the yaw the camera is placed with
    /// (+0x1C), and the pitch as measured (+0x20).
    measured_yaw: f32,
    yaw: f32,
    measured_pitch: f32,
    /// The eased zoom, 0 far to 1 close (+0x24).
    zoom: f32,
    collision_mode: CollisionMode,
    /// The pull-in, metres toward the orbit's centre (+0x34), its release speed (+0x38) and whether the release runs
    /// (+0x3C: the controller's "no focus ease is running").
    pull_in: f32,
    release_speed: f32,
    release_allowed: bool,
    /// The orbit's radius mode is 1 (+0x40, the controller's pitch lock): radius and pitch are both blended by the zoom.
    blend_pitch: bool,
    /// This frame's yaw and pitch input rates (+0x44, +0x48).
    yaw_rate: f32,
    pitch_rate: f32,
    /// The orbit's far radius (+0x4C) and the pitch last set (+0x50): the far end of the pitch blend and of
    /// [`CameraRig::orbit_place`].
    far_radius: f32,
    pitch_kept: f32,
}

/// `s_defaultLimits` (0x00B107EC), the pitch's limits the constructor (0x006C3E80) gives: its first float the maximum,
/// 179 degrees in radians (0x4047F1DC), its second the minimum, one degree (0x3C8EFA2E).
const DEFAULT_PITCH_MAX: f32 = 3.124_137;
const DEFAULT_PITCH_MIN: f32 = 0.017_453_28;

/// The constructor (0x006C3E80): the place zero, the orientation the identity, the limits 1 and 179 degrees
/// ([`DEFAULT_PITCH_MIN`], [`DEFAULT_PITCH_MAX`]), the field of view 60, the yaw 0, the pitch a right angle, the zoom
/// 0, the far radius 1, no collision, no trail, the release allowed.
impl Default for CameraRig {
    fn default() -> Self {
        Self {
            place: [0.0; 4],
            blended: [0.0; 4],
            orientation: Quat::IDENTITY,
            fov: 60.0,
            trail: Trail::default(),
            shake: CameraShake::default(),
            behaviours: Vec::new(),
            pitch_min: DEFAULT_PITCH_MIN,
            pitch_max: DEFAULT_PITCH_MAX,
            measured_yaw: 0.0,
            yaw: 0.0,
            measured_pitch: std::f32::consts::FRAC_PI_2,
            zoom: 0.0,
            collision_mode: CollisionMode::Off,
            pull_in: 0.0,
            release_speed: 0.0,
            release_allowed: true,
            blend_pitch: false,
            yaw_rate: 0.0,
            pitch_rate: 0.0,
            far_radius: 1.0,
            pitch_kept: 0.0,
        }
    }
}

/// `Vector3::Lerp` (0x006C2663): (1 - t) a + t b in floats, each lane.
fn lerp4(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    std::array::from_fn(|i| (1.0 - t) * a[i] + t * b[i])
}

fn point(place: [f32; 4]) -> Vec3 {
    Vec3::new(place[0], place[1], place[2])
}

fn lanes(point: Vec3) -> [f32; 4] {
    [point.x, point.y, point.z, 0.0]
}

/// The orientation `UpdateLookAt` (0x006C3010) gives a camera looking along `way`: yaw its bearing, pitch its elevation,
/// no roll, normalized (0x006C309E); a way of no length looks along +x (`Vector3::Normalized`).
pub fn looking_along(way: Vec3) -> Quat {
    let unit = way.normalized();
    Quat::from_yaw_pitch_roll(unit.to_angle(), unit.elevation(), 0.0).normalize()
}

/// `CameraRig::GetBehaviourCentre` (0x006C2950): the orbited object's place if its id finds one, else the record's focus;
/// plus the pivot's offset.
fn centre_of(orbit: &Orbit, around: &Around) -> Vec3 {
    (around.find)(orbit.object).map_or(orbit.focus, point) + orbit.pivot_offset
}

impl CameraRig {
    pub fn behaviours(&self) -> &[Behaviour] {
        &self.behaviours
    }

    /// `AddBehaviour` (0x006C4430): a new record of `kind` under `key`, in the list sorted by key. The scan goes along the
    /// list: at the first record of the same key, a record whose kind excludes the new one (the masks) is dropped, and the new
    /// one is put before it; at the first record of a greater key the new one goes before that; past them all it goes last.
    /// Answers the record's index. A kind past 5 has no mask and excludes nothing (the exe reads past its table).
    pub fn add_behaviour(&mut self, kind: u32, key: i32) -> usize {
        let fresh = Behaviour {
            kind,
            key,
            data: Data::Other,
        };
        let mask = |kind: u32| KIND_MASKS.get(kind as usize).copied().unwrap_or(0);
        let mut index = 0;
        while index < self.behaviours.len() {
            let there = self.behaviours[index];
            if there.key == key {
                if mask(kind) & mask(there.kind) != 0 {
                    self.behaviours.remove(index);
                }
                self.behaviours.insert(index, fresh);
                return index;
            }
            if key < there.key {
                break;
            }
            index += 1;
        }
        self.behaviours.insert(index, fresh);
        index
    }

    /// `FindBehaviour` (0x006C2A90): the first record of that kind and key.
    pub fn find_behaviour(&self, kind: u32, key: i32) -> Option<&Behaviour> {
        self.behaviours.iter().find(|b| b.kind == kind && b.key == key)
    }

    /// `HasBehaviour` (0x006C29F0).
    pub fn has_behaviour(&self, kind: u32, key: i32) -> bool {
        self.find_behaviour(kind, key).is_some()
    }

    /// `RemoveBehaviour` (0x006C3960): the records of that kind and key. The exe's loop steps past the record after a removal
    /// (its index is not held back), so of two such records in a row the second stays.
    pub fn remove_behaviour(&mut self, kind: u32, key: i32) {
        let mut index = 0;
        while index < self.behaviours.len() {
            let b = self.behaviours[index];
            if b.key == key && b.kind == kind {
                self.behaviours.remove(index);
            }
            index += 1;
        }
    }

    /// `ReleaseAllBehaviours` (0x006C3D60).
    pub fn release_all_behaviours(&mut self) {
        self.behaviours.clear();
    }

    /// `ClearBehaviours` (0x006C4410), every switch of game mode's (`GameModeController::SwitchMode` 0x00641D30): no
    /// behaviour survives, and the input rates and the eased zoom are zeroed with them.
    pub fn clear_behaviours(&mut self) {
        self.release_all_behaviours();
        self.pitch_rate = 0.0;
        self.yaw_rate = 0.0;
        self.zoom = 0.0;
    }

    /// `IsPositionBlending` (0x006C3240): a position blend (kind 0, key 0) is in the list.
    pub fn is_position_blending(&self) -> bool {
        self.has_behaviour(POSITION_BLEND, POSITION_KEY)
    }

    /// `HasOrbit` (0x006C3260) and `HasLookAt` (0x006C3250).
    pub fn has_orbit(&self) -> bool {
        self.has_behaviour(ORBIT, POSITION_KEY)
    }

    pub fn has_look_at(&self) -> bool {
        self.has_behaviour(LOOK_AT, LOOK_AT_KEY)
    }

    /// The orbit record's data, if the list holds one.
    pub fn orbit(&self) -> Option<&Orbit> {
        self.behaviours.iter().find_map(|b| match &b.data {
            Data::Orbit(orbit) if b.kind == ORBIT && b.key == POSITION_KEY => Some(orbit),
            _ => None,
        })
    }

    fn orbit_mut(&mut self) -> Option<&mut Orbit> {
        self.behaviours.iter_mut().find_map(|b| match &mut b.data {
            Data::Orbit(orbit) if b.kind == ORBIT && b.key == POSITION_KEY => Some(orbit),
            _ => None,
        })
    }

    /// `StartOrbit` (0x006C4790): with no object and no focus the orbit is removed; else its record (kind 2, key 0) is
    /// made anew, taking the rig's measured pitch as its pitch and the rig's zoom as the zoom it eases toward, its speeds
    /// 0; the rig's far radius is `far`, the pitch kept the measured one, and the yaw the camera is placed with the
    /// measured one.
    pub fn start_orbit(
        &mut self,
        object: u32,
        pivot_offset: Vec3,
        close: f32,
        far: f32,
        close_pitch: f32,
        focus: Option<Vec3>,
    ) {
        if object == NO_OBJECT && focus.is_none() {
            self.remove_behaviour(ORBIT, POSITION_KEY);
            return;
        }
        let at = self.add_behaviour(ORBIT, POSITION_KEY);
        self.behaviours[at].data = Data::Orbit(Orbit {
            object,
            pivot_offset,
            focus: focus.unwrap_or(Vec3::ZERO),
            close,
            far,
            close_pitch,
            pitch: self.measured_pitch,
            yaw_speed: 0.0,
            pitch_speed: 0.0,
            zoom_target: self.zoom,
            zoom_speed: 0.0,
        });
        self.far_radius = far;
        self.pitch_kept = self.measured_pitch;
        self.yaw = self.measured_yaw;
    }

    /// `SetOrbit` (0x006C30D0), each frame of the explore controller: the orbit record's pivot, radii, close pitch and
    /// focus refreshed (not its pitch, speeds or zoom), and the rig's far radius.
    pub fn set_orbit(&mut self, pivot_offset: Vec3, close: f32, far: f32, close_pitch: f32, focus: Vec3) {
        if let Some(orbit) = self.orbit_mut() {
            orbit.pivot_offset = pivot_offset;
            orbit.close = close;
            orbit.far = far;
            orbit.close_pitch = close_pitch;
            orbit.focus = focus;
        }
        self.far_radius = far;
    }

    /// `StartLookAt` (0x006C4A00): with no object (-1) and no focus the look-at is removed; else its record (kind 3, key 1)
    /// is made with the object and the offset, and the focus if one is given. The record is a new one (`AddBehaviour` drops
    /// the look-at it replaces), so with no focus it is the zero `CameraRigBehaviour::CameraRigBehaviour` (0x006C23F0) left.
    pub fn start_look_at(&mut self, object: u32, offset: [f32; 4], focus: Option<[f32; 4]>) {
        if object == NO_OBJECT && focus.is_none() {
            self.remove_behaviour(LOOK_AT, LOOK_AT_KEY);
            return;
        }
        let at = self.add_behaviour(LOOK_AT, LOOK_AT_KEY);
        self.behaviours[at].data = Data::LookAt(LookAt {
            object,
            offset,
            focus: focus.unwrap_or([0.0; 4]),
        });
    }

    /// `SetLookAt` (0x006C3130): an existing look-at's offset and focus refreshed.
    pub fn set_look_at(&mut self, offset: [f32; 4], focus: [f32; 4]) {
        for b in &mut self.behaviours {
            if let Data::LookAt(look) = &mut b.data
                && b.kind == LOOK_AT
                && b.key == LOOK_AT_KEY
            {
                look.offset = offset;
                look.focus = focus;
                return;
            }
        }
    }

    /// `SetCutscenePlayer` (0x006C4AF0): the cutscene player's camera takes the rig (kind 4, key 0, which displaces the
    /// first record of that key), with no collision and the pull-in cleared.
    pub fn set_cutscene_camera(&mut self) {
        let at = self.add_behaviour(CUTSCENE_CAMERA, POSITION_KEY);
        self.behaviours[at].data = Data::CutsceneCamera;
        self.set_collision_mode(CollisionMode::Off, true);
    }

    /// `SetFOV` (0x006C4B20): at once with no seconds (and the blend is removed), else a scalar blend (kind 5, key 3) from the
    /// present field of view to `fov` over `seconds` by ease kind `ease`.
    pub fn set_fov(&mut self, fov: f32, seconds: f32, ease: u32) {
        if seconds == 0.0 {
            self.fov = fov;
            self.remove_behaviour(SCALAR_BLEND, FOV_KEY);
            return;
        }
        let at = self.add_behaviour(SCALAR_BLEND, FOV_KEY);
        self.behaviours[at].data = Data::Scalar {
            from: self.fov,
            to: fov,
            progress: 0.0,
            duration: seconds,
            ease,
        };
    }

    /// `SetPosition` (0x006C45F0): at once (the final place) with no seconds or a move shorter than 1e-6 m (x, y, z), else a
    /// position blend (kind 0, key 0) from the present final place to `to` over `seconds` by ease kind `ease`.
    pub fn set_position(&mut self, to: [f32; 4], seconds: f32, ease: u32) {
        let d = [to[0] - self.place[0], to[1] - self.place[1], to[2] - self.place[2]];
        if seconds == 0.0 || (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() < 1e-6 {
            self.place = to;
            return;
        }
        let at = self.add_behaviour(POSITION_BLEND, POSITION_KEY);
        self.behaviours[at].data = Data::Position {
            target: to,
            start: self.place,
            progress: 0.0,
            duration: seconds,
            ease,
        };
    }

    /// `SetPositionTarget` (0x006C2B60): the target of the position blend, if one runs.
    pub fn set_position_target(&mut self, to: [f32; 4]) {
        for b in &mut self.behaviours {
            if let Data::Position { target, .. } = &mut b.data
                && b.kind == POSITION_BLEND
                && b.key == POSITION_KEY
            {
                *target = to;
                return;
            }
        }
    }

    /// `SetOrientation` (0x006C4EC0): a rotation blend (kind 1, key 0) from the present orientation to `to`. `rate` is seconds
    /// when `in_seconds`, else degrees a second over the angle between them (acos of the dot of the two, times 57.29582: the
    /// exe's measure). With a rate of 0 the camera is turned at once: the rig is updated by 0 seconds, which ends the blend.
    ///
    /// That update is `CameraRig::Update(0)` whole in the exe; here it asks nothing of the scene ([`Around::nothing`]), the
    /// callers being the modes that set no collision (the dialogue, the cutscene, the picker, the fly camera, the paperdoll).
    pub fn set_orientation(&mut self, to: Quat, rate: f32, in_seconds: bool) {
        let at = self.add_behaviour(ROTATION_BLEND, POSITION_KEY);
        let from = self.orientation;
        let angle = if rate == 0.0 || in_seconds {
            0.0
        } else {
            self.orientation.dot(to).min(1.0).acos() * 57.295_826
        };
        self.behaviours[at].data = Data::Rotation {
            to,
            from,
            rate,
            angle,
            progress: 0.0,
            in_seconds,
        };
        if rate == 0.0 {
            self.update_blends(0.0);
        }
    }

    /// `SetYaw` (0x006C2B90): the orbit's yaw, measured and placed alike.
    pub fn set_yaw(&mut self, yaw: f32) {
        self.measured_yaw = yaw;
        self.yaw = yaw;
    }

    /// `SetPitch` (0x006C2BC0): the orbit record's live pitch if there is one, the rig's measured pitch and the pitch kept.
    pub fn set_pitch(&mut self, pitch: f32) {
        if let Some(orbit) = self.orbit_mut() {
            orbit.pitch = pitch;
        }
        self.measured_pitch = pitch;
        self.pitch_kept = pitch;
    }

    /// `SetZoom` (0x006C2BF0): with an orbit record, the zoom the rig's eases toward; with none (a switch of mode cleared
    /// the list), the rig's zoom itself, at once.
    pub fn set_zoom(&mut self, zoom: f32) {
        match self.orbit_mut() {
            Some(orbit) => orbit.zoom_target = zoom,
            None => self.zoom = zoom,
        }
    }

    /// `SetCollisionMode` (0x006C2890), with `ClearPullIn` (0x006C2350) when asked: the pull and its release speed to 0.
    pub fn set_collision_mode(&mut self, mode: CollisionMode, clear_pull_in: bool) {
        self.collision_mode = mode;
        if clear_pull_in {
            self.pull_in = 0.0;
            self.release_speed = 0.0;
        }
    }

    /// The pitch's limits (+0xC, +8), which the close view writes each frame (`UpdatePitch` 0x0076F1B0).
    pub fn set_pitch_limits(&mut self, min: f32, max: f32) {
        self.pitch_min = min;
        self.pitch_max = max;
    }

    /// What the controller's base update hands the rig each frame (0x007EEB70): whether the orbit blends its pitch by the
    /// zoom (+0x40, the pitch lock) and the frame's yaw and pitch rates (+0x44, +0x48).
    pub fn set_input(&mut self, blend_pitch: bool, yaw_rate: f32, pitch_rate: f32) {
        self.blend_pitch = blend_pitch;
        self.yaw_rate = yaw_rate;
        self.pitch_rate = pitch_rate;
    }

    /// Whether the pull-in's release runs (+0x3C, `ApplyOrbit` 0x0076EFA0's last store).
    pub fn set_release_allowed(&mut self, allowed: bool) {
        self.release_allowed = allowed;
    }

    /// The yaw the camera is placed with (+0x1C), radians from +x toward +y of the way from the centre to the camera.
    pub fn yaw(&self) -> f32 {
        self.yaw
    }

    /// The orbit's yaw and pitch as last measured (+0x18, +0x20).
    pub fn measured_yaw(&self) -> f32 {
        self.measured_yaw
    }

    pub fn measured_pitch(&self) -> f32 {
        self.measured_pitch
    }

    /// The eased zoom, 0 far to 1 close (+0x24).
    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    pub fn collision_mode(&self) -> CollisionMode {
        self.collision_mode
    }

    /// The pull-in, metres (+0x34).
    pub fn pull_in(&self) -> f32 {
        self.pull_in
    }

    /// The orientation the scene camera is given (`CClientExoApp::FrameUpdate` 0x005D7560): the rig's, turned by the
    /// shake about its own up and right, `orientation x FromYawPitchRoll(yaw, pitch, 0)` ([`CameraShake::view_turn`]);
    /// the exe's last factor, `FromYawPitchRoll(0, 90, 0)`, only changes into the scene camera's frame.
    pub fn view_orientation(&self) -> Quat {
        let (yaw, pitch) = self.shake.view_turn();
        self.orientation * Quat::from_yaw_pitch_roll(yaw, pitch, 0.0)
    }

    /// `GetOrbitCentre` (0x006C31A0): the orbit record's centre, the zero vector with no orbit.
    pub fn orbit_centre(&self, around: &Around) -> Vec3 {
        self.orbit().map_or(Vec3::ZERO, |orbit| centre_of(orbit, around))
    }

    /// `GetOrbitPlace` (0x006C3270): where the camera would sit all the way out: the centre plus the far offset
    /// (`OrbitFarOffset` 0x006C29D0: the far radius, the measured yaw, the pitch kept) as a point
    /// (`Vector3::FromSphericalVector` 0x004D4A10).
    pub fn orbit_place(&self, around: &Around) -> Vec3 {
        self.orbit_centre(around) + from_spherical(self.far_radius, self.measured_yaw, self.pitch_kept)
    }

    /// `IsSphereClear` (0x006C28B0): a sphere of 0.25 m at `at`, or of 2.5 m when `wide` (10.0 at 0x00C038F0), meets
    /// nothing under 0x1024 (`World::OverlapSphereNearest` 0x006493E0).
    pub fn is_sphere_clear(around: &Around, at: Vec3, wide: bool) -> bool {
        let radius = if wide { WIDE_SCALE * PULL_RADIUS } else { PULL_RADIUS };
        around
            .scene
            .is_none_or(|scene| scene.sphere_clear(at, radius, PULL_MASK))
    }

    /// The rig's update with nothing about it: the blends' share, for a rig that only blends (a screen's stage).
    pub fn update_blends(&mut self, dt: f32) {
        self.update_around(dt, &Around::nothing());
    }

    /// `CameraRig::Update` (0x006C4C60), every mode's each frame; whether the tactical view's sphere test flags the
    /// controller as blocked (`FlagControllerBlocked` 0x006C2930).
    /// 1. `dt` is capped at 0.15 s; the place the behaviours write starts from the final one.
    /// 2. Substeps of at most 0.015 s ([`substeps`]); in each, every record in the list's order by its kind, a record that
    ///    answers true (its blend is over) taken out.
    /// 3. By the collision mode: the pull-in's sweep, or the tactical view's sphere test of the place.
    /// 4. The final place is the behaviours' plus the pull toward the orbit's centre (`GetOrbitDirection` 0x006C31F0).
    /// 5. The pull-in's release, the input rates zeroed, the shake: each with the capped `dt`.
    ///
    /// The near fade (`FadeNearbyObjects` 0x006C4130, between 4 and 5) is the host's pass with the final place
    /// ([`super::near_fade`]): its sphere is asked of bodies the host alone has.
    pub fn update_around(&mut self, dt: f32, around: &Around) -> bool {
        let dt = dt.min(MANAGER_STEP);
        self.blended = self.place;
        for step in substeps(dt) {
            let mut index = 0;
            while index < self.behaviours.len() {
                if self.step_behaviour(index, step, around) {
                    self.behaviours.remove(index);
                } else {
                    index += 1;
                }
            }
        }
        let mut blocked = false;
        match self.collision_mode {
            CollisionMode::Close => self.update_pull_in(dt, around),
            // `UpdateTacticalCollision` (0x006C3180).
            CollisionMode::Tactical => blocked = !Self::is_sphere_clear(around, point(self.blended), false),
            CollisionMode::Off | CollisionMode::Band => {}
        }
        let raw = point(self.blended);
        let way = (self.orbit_centre(around) - raw).normalized();
        // The fourth lane rides along as the behaviours left it (0x006C4E6A adds an unset lane to it).
        let fourth = self.blended[3];
        self.place = lanes(raw + way * self.pull_in);
        self.place[3] = fourth;
        self.release_pull_in(dt, around);
        self.yaw_rate = 0.0;
        self.pitch_rate = 0.0;
        self.shake.update(dt);
        blocked
    }

    /// One record's step: whether it is over.
    fn step_behaviour(&mut self, index: usize, dt: f32, around: &Around) -> bool {
        let mut b = self.behaviours[index];
        let over = match &mut b.data {
            Data::Position {
                target,
                start,
                progress,
                duration,
                ease,
            } => {
                // 0x006C2580: the progress advances for ease kinds below 4; at 1 or more the blend ends on the target.
                if *ease < 4 {
                    *progress += dt / *duration;
                }
                if *progress < 1.0 || progress.is_nan() {
                    self.blended = lerp4(*start, *target, eased(*ease, *progress));
                    false
                } else {
                    self.blended = *target;
                    true
                }
            }
            Data::Rotation {
                to,
                from,
                rate,
                angle,
                progress,
                in_seconds,
            } => {
                // 0x006C2680: a rate of 0 ends it on the target; in degrees a second the step is rate x dt / angle, else
                // dt / rate. Always the sine table.
                let mut over = true;
                if *rate != 0.0 {
                    *progress += if *in_seconds { dt / *rate } else { *rate * dt / *angle };
                    if *progress < 1.0 || progress.is_nan() {
                        self.orientation = from.slerp(*to, sine_ease_lookup(*progress));
                        over = false;
                    }
                }
                if over {
                    self.orientation = *to;
                }
                over
            }
            Data::Scalar {
                from,
                to,
                progress,
                duration,
                ease,
            } => {
                // 0x006C2220: as the position blend, and a duration of 0 ends it at once.
                if *ease < 4 {
                    *progress += dt / *duration;
                }
                if *duration != 0.0 && (*progress < 1.0 || progress.is_nan()) {
                    self.fov = *from + (*to - *from) * eased(*ease, *progress);
                    false
                } else {
                    self.fov = *to;
                    true
                }
            }
            Data::LookAt(look) => {
                // 0x006C3010 (the step's length unused): the camera is turned to look from the place the behaviours
                // wrote, which the orbit (key 0, earlier in the list) has just written, to the object's place (else the
                // record's focus) plus the offset. Never over.
                let at = (around.find)(look.object).unwrap_or(look.focus);
                let aim = Vec3::from_array(std::array::from_fn(|i| at[i] + look.offset[i] - self.blended[i]));
                self.orientation = looking_along(aim);
                false
            }
            Data::Orbit(orbit) => {
                self.update_orbit(dt, orbit, around);
                false
            }
            Data::CutsceneCamera => {
                // `UpdateCutsceneCamera` (0x006C27B0): while the player has a camera view (its +0x94 is 3, 0x006C2320) the
                // view is the rig's place, raw and final, its orientation and its field of view. Never over.
                if let Some((place, orientation, fov)) = around.cutscene_view {
                    self.blended = place;
                    self.place = place;
                    self.orientation = orientation;
                    self.fov = fov;
                }
                false
            }
            Data::Other => false,
        };
        self.behaviours[index] = b;
        over
    }

    /// `UpdateOrbit` (0x006C2C20), the orbit's substep of `h` seconds; it never ends.
    /// 1. The place's offset from the centre is measured as radius, yaw and pitch (`Vector3::ToSpherical` 0x004D4A40).
    /// 2. The lag: each speed += (60 x the rig's rate - 20 x the speed) x h; the turn is the yaw speed x h.
    /// 3. The pitch: the record's plus the pitch speed x h, held to the rig's limits.
    /// 4. The zoom: within 1e-6 of the record's target it is the target and the speed 0; else the speed is
    ///    min(speed + 20 x gap x h, 2) and the zoom moves by min(speed x h, gap) toward the target.
    /// 5. The radius: zoom x close + (1 - zoom) x far (`GetOrbitRadius` 0x006C2360); with the pitch blended too (mode 1),
    ///    between the record's close pair and the rig's far pair (`OrbitCloseOffset` 0x006C29B0, `OrbitFarOffset`
    ///    0x006C29D0), which replaces step 3's pitch.
    /// 6. The trail: its countdown falls by h; while it is on the yaw is the measured one (the place's own, turned by the
    ///    step) instead of the yaw last placed with plus the step.
    /// 7. The place is the centre plus the spherical offset (`Vector3::FromSpherical` 0x004D4990); the measured yaw and
    ///    pitch, the yaw used and the record's pitch are kept.
    fn update_orbit(&mut self, h: f32, orbit: &mut Orbit, around: &Around) {
        let centre = centre_of(orbit, around);
        let (measured_radius, measured_yaw, measured_pitch) = to_spherical(point(self.blended) - centre);
        orbit.yaw_speed += h * (self.yaw_rate * ORBIT_GAIN - orbit.yaw_speed * ORBIT_DAMP);
        orbit.pitch_speed += (self.pitch_rate * ORBIT_GAIN - orbit.pitch_speed * ORBIT_DAMP) * h;
        let turn = h * orbit.yaw_speed;
        let measured_yaw = measured_yaw + turn;
        let mut pitch = (orbit.pitch + orbit.pitch_speed * h)
            .max(self.pitch_min)
            .min(self.pitch_max);
        let mut yaw = self.yaw + turn;
        let gap = (self.zoom - orbit.zoom_target).abs();
        if gap < 1e-6 {
            self.zoom = orbit.zoom_target;
            orbit.zoom_speed = 0.0;
        } else {
            orbit.zoom_speed = (orbit.zoom_speed + h * ZOOM_EASE_GAIN * gap).min(ZOOM_EASE_MAX);
            let by = (orbit.zoom_speed * h).min(gap);
            self.zoom += if orbit.zoom_target < self.zoom { -by } else { by };
        }
        let radius = if self.blend_pitch {
            pitch = self.zoom * orbit.close_pitch + (1.0 - self.zoom) * self.pitch_kept;
            self.zoom * orbit.close + (1.0 - self.zoom) * self.far_radius
        } else {
            self.zoom * orbit.close + (1.0 - self.zoom) * orbit.far
        };
        if self.trail.step(h) {
            let turned = from_spherical(measured_radius, measured_yaw, measured_pitch);
            yaw = turned.y.atan2(turned.x);
        }
        self.blended = lanes(centre + from_spherical(radius, yaw, pitch));
        self.measured_yaw = measured_yaw;
        self.yaw = yaw;
        self.measured_pitch = measured_pitch;
        orbit.pitch = pitch;
    }

    /// `UpdatePullIn` (0x006C3710), the close view's: with an orbit record, a capsule of 0.25 m swept from the orbit's
    /// centre to the place the behaviours wrote, under 0x1024 (`World::SweepCapsuleNearest` 0x006490B0); a hit goes to
    /// [`Self::apply_pull_in_hit`].
    fn update_pull_in(&mut self, dt: f32, around: &Around) {
        let (Some(scene), Some(orbit)) = (around.scene, self.orbit()) else {
            return;
        };
        let centre = centre_of(orbit, around);
        if let Some(hit) = scene.camera_sweep(centre, point(self.blended), PULL_RADIUS, PULL_MASK) {
            self.apply_pull_in_hit(hit, centre, dt, scene);
        }
    }

    /// `ApplyPullInHit` (0x006C32C0): want = min(the hit's distance from the place, the centre's less 0.25). If taking it
    /// would move the camera from where it is against the way it looks (the orientation's y axis), nothing changes. A
    /// want above the pull is approached at 15 m/s, and taken at once where the ray from the new place to the centre is
    /// blocked (`World::IsRayClear` 0x00648DA0); a want at or below the pull is taken at once. The release's speed is
    /// zeroed.
    fn apply_pull_in_hit(&mut self, hit: Vec3, centre: Vec3, dt: f32, scene: &dyn Sweeps) {
        let raw = point(self.blended);
        let way = (centre - raw).normalized();
        let want = (hit - raw)
            .length()
            .min(((centre - raw).length() - PULL_RADIUS).max(0.0));
        let moved = (raw + way * want) - point(self.place);
        if moved.dot(moved) > PULL_EPSILON && moved.normalized().dot(self.orientation.y_axis()) < PULL_BACK_DOT {
            return;
        }
        if (want - self.pull_in).abs() > PULL_EPSILON && self.pull_in < want {
            self.pull_in = (self.pull_in + PULL_IN * dt).min(want);
            if !scene.ray_clear(raw + way * self.pull_in, centre, PULL_MASK) {
                self.pull_in = want;
            }
        } else {
            self.pull_in = want;
        }
        self.release_speed = 0.0;
    }

    /// `ReleasePullIn` (0x006C35A0), every frame in every mode, unless the controller holds it (+0x3C): a pull above 1e-6
    /// lets out by min(speed, 15) x dt; in the close view, if the capsule swept from the camera to the place that gives
    /// hits, the speed is zeroed and the pull kept; else the pull is the new one and the speed grows by 10 a second (30
    /// times that in the band). A pull at or below 1e-6 is cleared with its speed.
    fn release_pull_in(&mut self, dt: f32, around: &Around) {
        if !self.release_allowed {
            return;
        }
        if self.pull_in > PULL_EPSILON {
            let out = (self.pull_in - self.release_speed.min(RELEASE_MAX) * dt).max(0.0);
            if self.collision_mode == CollisionMode::Close
                && (out - self.pull_in).abs() > PULL_EPSILON
                && let Some(scene) = around.scene
            {
                let raw = point(self.blended);
                let way = (self.orbit_centre(around) - raw).normalized();
                if scene
                    .camera_sweep(point(self.place), raw + way * out, PULL_RADIUS, PULL_MASK)
                    .is_some()
                {
                    self.release_speed = 0.0;
                    return;
                }
            }
            self.pull_in = out;
            let band = if self.collision_mode == CollisionMode::Band {
                RELEASE_BAND
            } else {
                1.0
            };
            self.release_speed += RELEASE_GAIN * band * dt;
        } else {
            self.pull_in = 0.0;
            self.release_speed = 0.0;
        }
    }
}

/// The rig's trail behind a creature that walks a click's path (`CameraRig::UpdateOrbit` 0x006C2C20, its tail at 0x006C2F2E).
/// While `following` the orbit's yaw is not the rigid one (the stored yaw and this frame's turn) but the azimuth of the
/// camera's last place about the creature's new centre (plus the turn), so the camera stays where it was and swings round the
/// creature as it walks away: it trails it. The state is the rig's byte +0 and float +4 (a countdown, negative for none).
/// - `CCCreature::UpdateMovement` (0x006BB890): the controlled creature's movement controller answering false clears both
///   ([`Trail::clear`]); answering true, with path points, not driven (+0xB24) and the trail not on and no countdown,
///   starts the countdown at 0.5 s (0x00B0F28C, [`Trail::arm`]).
/// - `CameraControllerBase::ReadInput` (0x007EDC60, at 0x007EE460) clears them on a latched orbit drag or while the controller's
///   slot 2 (`IsTacticalCamera` 0x0076EF50, the view flag equal to 1) holds; `PlayerSteering::UpdateDirection` (0x00763CD0) on
///   any key direction.
/// - The countdown runs in the orbit's update, by each substep's seconds; once it passes below 0 the trail is on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trail {
    pub following: bool,
    pub wait: f32,
}

impl Default for Trail {
    fn default() -> Self {
        Self {
            following: false,
            wait: -1.0,
        }
    }
}

impl Trail {
    /// The seconds a click's walk goes before the camera starts to trail (0x00B0F28C).
    pub const WAIT: f32 = 0.5;

    /// Both cleared (the byte 0, the float -1.0, 0x00AE2E00).
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// `UpdateMovement`'s start of the countdown, for a controlled creature whose controller answered true, with path
    /// points and not driven: only with the trail off and no countdown.
    pub fn arm(&mut self) {
        if !self.following && self.wait < 0.0 {
            self.wait = Self::WAIT;
        }
    }

    /// The orbit's update of the countdown in one substep of `dt` (0x006C2F46..0x006C2F76): a countdown not negative runs
    /// down by `dt`, and passing below 0 turns the trail on. Whether the camera trails in this substep.
    pub fn step(&mut self, dt: f32) -> bool {
        if self.wait >= 0.0 {
            self.wait -= dt;
            if self.wait < 0.0 {
                self.following = true;
            }
        }
        self.following
    }
}

/// The camera rig's shake (`CameraRigShake`, the rig's +0x114): started by a temporary camera shake effect
/// (`EffectsManager::ApplyCameraShake` 0x0079F300 -> `Camera::StartShake` 0x0079D4D0 -> `CameraRig::StartShake` 0x006C2390), advanced
/// each frame (`CameraRigShake::Update` 0x006C2440) and read as an offset (`CameraRig::GetShakeOffset` 0x006C23E0, +0x20), which
/// `CClientExoApp::FrameUpdate` (0x005D7560) hands the scene camera (its slot 0x10; what that does with it is unread).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CameraShake {
    /// The effect's four floats: the frequencies (x, y) then the amplitudes (x, y).
    frequency: [f32; 2],
    amplitude: [f32; 2],
    /// Seconds into the shake, and its length.
    time: f32,
    duration: f32,
    /// The offset of this frame (z is always 0).
    offset: Vec3,
}

impl CameraShake {
    /// `CameraRig::StartShake`: refused (false) while a shake is still running; otherwise it replaces the last one from time 0.
    pub fn start(&mut self, frequency: [f32; 2], amplitude: [f32; 2], seconds: f32) -> bool {
        if self.time < self.duration {
            return false;
        }
        *self = Self {
            frequency,
            amplitude,
            time: 0.0,
            duration: seconds,
            offset: self.offset,
        };
        true
    }

    /// `CCObject::ApplyCameraShake` (0x00695FE0), the holder's slot 0x48 that `EffectsManager::ApplyCameraShake` (0x0079F300)
    /// calls for a temporary shake: the effect's length (+0x2C, read at 0x00695FE9, its milliseconds over 1000 as
    /// `VfxManager::StartCameraShake` 0x0079D4E8 divides them, the effect's [`EffectData::duration_ms`] over 1000) and its own
    /// floats 0 to 3 (`CDataArrays::GetFloat` 0x00A5A250 on the effect itself, 0x00695FEE..0x00696017; 0.0 for one the list
    /// has not, the `FLDZ` at 0x00A5A279) handed in that order to `CameraRig::StartShake` (0x006C2390): the frequencies x and
    /// y, then the amplitudes. Whether the rig took it ([`CameraShake::start`]).
    ///
    /// [`EffectData::duration_ms`]: crate::game::effects::EffectData::duration_ms
    pub fn apply_camera_shake(&mut self, effect: &crate::game::effects::EffectData) -> bool {
        let float = |i: usize| effect.script.floats().get(i).copied().unwrap_or(0.0);
        let seconds = effect.duration_ms as f32 / crate::ai::ai_slice::MS_PER_SECOND;
        self.start([float(0), float(1)], [float(2), float(3)], seconds)
    }

    /// Whether a shake is running.
    pub fn running(&self) -> bool {
        self.time < self.duration
    }

    /// `CameraRigShake::Update` (0x006C2440): while the time is short of the length, the offset is `sin(f_x p) a_x (1 -
    /// p)` and `cos(f_y p) a_y (1 - p)` for the progress `p`, so it dies away; at the end the time is set to the length
    /// and the offset to zero. After the end nothing changes. Its one caller, `CameraRig::Update` (0x006C4C60,
    /// [`CameraRig::update_around`]), gives it the frame's time already capped at the manager's step (0x006C4C82; the
    /// shake is stepped last, 0x006C4E90), so a long frame does not run it faster.
    pub fn update(&mut self, dt: f32) {
        if !self.running() {
            return;
        }
        let p = self.time / self.duration;
        if p >= 1.0 {
            self.time = self.duration;
            self.offset = Vec3::ZERO;
            return;
        }
        let fade = 1.0 - p;
        self.offset = Vec3::new(
            (self.frequency[0] * p).sin() * (self.amplitude[0] * fade),
            (self.frequency[1] * p).cos() * (self.amplitude[1] * fade),
            0.0,
        );
        self.time += dt;
    }

    /// The offset `update` last made.
    pub fn offset(&self) -> Vec3 {
        self.offset
    }

    /// The turn the shake gives the view, (yaw, pitch) in degrees: `CClientExoApp::FrameUpdate` (0x005D7560) builds
    /// `Quaternion::FromYawPitchRoll(SHAKE_DEGREES x offset.x, SHAKE_DEGREES x offset.y, 0)` (0x004EE200, degrees scaled by
    /// 0.0174533), turned about the rig's own up (yaw) and right (pitch) axes, and multiplies it onto the rig's orientation
    /// (`orientation x shake x FromYawPitchRoll(0, 90, 0)`, the last a fixed change of the scene camera's frame) every frame, in
    /// every mode.
    pub fn view_turn(&self) -> (f32, f32) {
        (SHAKE_DEGREES * self.offset.x, SHAKE_DEGREES * self.offset.y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `GameModeCutscene::MarkFinished` (0x00691F40)'s calls on the rig, in its order: the final place, the orientation and the
    /// field of view the rig holds, each set again at once (`SetPosition` 0x00691FA3 with 0 seconds, `SetOrientation`
    /// 0x00691FB8 with rate 0, `SetFOV` 0x00691FD2 with 0 seconds).
    fn mark_finished(rig: &mut CameraRig) {
        let (place, orientation, fov) = (rig.place, rig.orientation, rig.fov);
        rig.set_position(place, 0.0, 0);
        rig.set_orientation(orientation, 0.0, true);
        rig.set_fov(fov, 0.0, 0);
    }

    /// 0x00691FA3: the place is set to itself at once, so the camera stays where the cut left it.
    #[test]
    fn mark_finished_0x00691f40_keeps_the_place() {
        let mut rig = CameraRig::default();
        rig.set_position([1.0, 2.0, 3.0, 0.0], 0.0, 0);
        mark_finished(&mut rig);
        assert_eq!(rig.place, [1.0, 2.0, 3.0, 0.0]);
        assert!(!rig.is_position_blending());
    }

    /// 0x00691FB8: a turn under way is replaced by a rotation to the present orientation at rate 0, which runs out at once:
    /// the orientation is where the turn had come to and no rotation record is left.
    #[test]
    fn mark_finished_0x00691f40_ends_a_turn_where_it_stands() {
        let mut rig = CameraRig::default();
        rig.set_orientation(Quat::from_rotation_z(1.0), 1.0, true);
        for _ in 0..30 {
            rig.update_blends(0.01);
        }
        assert!(rig.has_behaviour(ROTATION_BLEND, POSITION_KEY));
        let midway = rig.orientation;
        mark_finished(&mut rig);
        assert_eq!(rig.orientation, midway);
        assert!(!rig.has_behaviour(ROTATION_BLEND, POSITION_KEY));
        for _ in 0..100 {
            rig.update_blends(0.01);
        }
        assert_eq!(rig.orientation, midway, "nothing turns it on");
    }

    /// 0x00691FD2: a field-of-view blend under way is dropped (its scalar record removed) and the field of view stays at the
    /// value it had come to.
    #[test]
    fn mark_finished_0x00691f40_drops_a_field_of_view_blend() {
        let mut rig = CameraRig::default();
        rig.set_fov(60.0, 0.0, 0);
        rig.set_fov(30.0, 2.0, 0);
        for _ in 0..50 {
            rig.update_blends(0.01);
        }
        let midway = rig.fov;
        assert!(midway < 60.0 && midway > 30.0, "{midway}");
        mark_finished(&mut rig);
        assert_eq!(rig.fov, midway);
        assert!(!rig.has_behaviour(SCALAR_BLEND, FOV_KEY));
        for _ in 0..300 {
            rig.update_blends(0.01);
        }
        assert_eq!(rig.fov, midway);
    }

    /// `GameModeCutscene::Leave` (0x00692450)'s calls on the rig: the place, orientation and field of view kept at the cut's
    /// enter, each given back at once (`SetPosition` 0x006924C7 with 0 seconds, `SetOrientation` 0x006924DD with rate 0 not in
    /// seconds, `SetFOV` 0x006924F8 with 0 seconds).
    fn leave(rig: &mut CameraRig, kept: ([f32; 4], Quat, f32)) {
        rig.set_position(kept.0, 0.0, 0);
        rig.set_orientation(kept.1, 0.0, false);
        rig.set_fov(kept.2, 0.0, 0);
    }

    /// 0x006924C7..0x006924F8: a turn and a field-of-view blend under way in the cut are dropped and the rig stands at once on
    /// what the enter kept, and stays there as it updates. (A 0-second `SetPosition` sets the place and leaves a position
    /// blend in the list, 0x006C45F0's early return; the cut leaves none.)
    #[test]
    fn leave_0x00692450_gives_the_rig_back_the_kept_pose_at_once() {
        let mut rig = CameraRig::default();
        let kept = ([1.0, 2.0, 3.0, 0.0], Quat::from_rotation_z(0.5), 50.0);
        rig.set_position(kept.0, 0.0, 0);
        rig.set_orientation(kept.1, 0.0, true);
        rig.set_fov(kept.2, 0.0, 0);
        rig.set_position([9.0, 9.0, 9.0, 0.0], 0.0, 0);
        rig.set_orientation(Quat::from_rotation_z(2.0), 3.0, true);
        rig.set_fov(20.0, 3.0, 0);
        rig.update_blends(0.5);
        leave(&mut rig, kept);
        assert_eq!(rig.place, kept.0);
        assert_eq!(rig.orientation, kept.1);
        assert_eq!(rig.fov, kept.2);
        assert!(!rig.has_behaviour(ROTATION_BLEND, POSITION_KEY));
        assert!(!rig.has_behaviour(SCALAR_BLEND, FOV_KEY));
        rig.update_blends(0.5);
        assert_eq!(rig.orientation, kept.1);
        assert_eq!(rig.fov, kept.2);
    }

    /// The sine ease table's entry i, (1 - cos(pi i / 1000)) / 2 (0x00AF16A8).
    fn entry(i: usize) -> f32 {
        ((1.0 - (std::f64::consts::PI * i as f64 / TABLE_STEPS as f64).cos()) / 2.0) as f32
    }

    /// Math::SineEaseLookup 0x004EDF40: the entry read is trunc(t x 1000) (0x004EDF44 the double 1000, 0x004EDF4E the
    /// truncating `CVTTSS2SI`, 0x004EDF73 the read), so a t between two steps reads the lower one.
    #[test]
    fn math_sine_ease_lookup_0x004edf40_reads_the_entry_at_the_truncated_index() {
        assert_eq!(sine_ease_lookup(0.0015), entry(1));
        assert_eq!(sine_ease_lookup(0.0019), entry(1));
        assert_eq!(sine_ease_lookup(0.5), 0.5);
        assert_eq!(sine_ease_lookup(0.5009), 0.5);
        assert_eq!(sine_ease_lookup(0.9995), entry(999));
        assert!(sine_ease_lookup(0.9995) < 1.0);
    }

    /// Math::SineEaseLookup 0x004EDF59, 0x004EDF5B-65: a negative index is masked to 0, entry 0.
    #[test]
    fn math_sine_ease_lookup_0x004edf5b_a_negative_index_is_entry_zero() {
        assert_eq!(sine_ease_lookup(-0.002), 0.0);
        assert_eq!(sine_ease_lookup(-0.5), 0.0);
        assert_eq!(sine_ease_lookup(-3.0), 0.0);
        assert_eq!(sine_ease_lookup(-1000.0), 0.0);
    }

    /// Math::SineEaseLookup 0x004EDF67-6E: an index above 1000 is entry 1000, which is 1.
    #[test]
    fn math_sine_ease_lookup_0x004edf6c_an_index_above_1000_is_entry_1000() {
        assert_eq!(sine_ease_lookup(1.0), 1.0);
        assert_eq!(sine_ease_lookup(1.5), 1.0);
        assert_eq!(sine_ease_lookup(7.0), 1.0);
        assert_eq!(sine_ease_lookup(1000.0), 1.0);
        // An index of 2e9, still inside the int range.
        assert_eq!(sine_ease_lookup(2.0e6), 1.0);
    }

    /// Math::SineEaseLookup 0x004EDF4E: `CVTTSS2SI` of a NaN or of a value past the int range is 0x80000000, a negative index,
    /// so entry 0 (0x004EDF5B), not entry 1000.
    #[test]
    fn math_sine_ease_lookup_0x004edf4e_a_nan_or_int_overflow_is_entry_zero() {
        assert_eq!(sine_ease_lookup(f32::NAN), 0.0);
        assert_eq!(sine_ease_lookup(2.2e6), 0.0);
        assert_eq!(sine_ease_lookup(3.0e6), 0.0);
        assert_eq!(sine_ease_lookup(-3.0e6), 0.0);
        assert_eq!(sine_ease_lookup(f32::INFINITY), 0.0);
        assert_eq!(sine_ease_lookup(f32::NEG_INFINITY), 0.0);
    }

    /// Math::SineEaseLookup 0x004EDF73: the table at 0x00AF16A8 rises from 0 to 1 as (1 - cos(pi i / 1000)) / 2, within 3e-8
    /// of the exe's bits (entry 1 is 0x3625959C), and is symmetric about entry 500.
    #[test]
    fn math_sine_ease_lookup_0x004edf73_follows_the_cosine_ease() {
        assert!((sine_ease_lookup(0.0015) - f32::from_bits(0x3625_959c)).abs() < 3e-8);
        assert_eq!(sine_ease_lookup(0.0), 0.0);
        let mut last = -1.0;
        for i in 0..=TABLE_STEPS {
            // Nudged into the step so the float product does not fall below i.
            let got = sine_ease_lookup((i as f32 + 0.25) / 1000.0);
            assert!((got - entry(i)).abs() < 3e-8, "{i}: {got}");
            assert!(got > last, "{i}");
            last = got;
            let mirror = sine_ease_lookup(((TABLE_STEPS - i) as f32 + 0.25) / 1000.0);
            assert!((got + mirror - 1.0).abs() < 1e-6, "{i}");
        }
    }

    #[test]
    fn ease_kinds() {
        assert_eq!(eased(0, 0.3), 0.3);
        assert_eq!(eased(9, 0.3), 0.3);
        assert_eq!(eased(1, 0.5), 0.5);
        assert!((eased(1, 0.25) - 0.146_446_6).abs() < 1e-5);
        assert!((eased(2, 0.25) - (0.25 + 0.146_446_6) / 2.0).abs() < 1e-5);
        // Kind 3 is the second half of the sine, stretched: 0 at 0, 1 at 1.
        assert!(eased(3, 0.0).abs() < 1e-6);
        assert!((eased(3, 1.0) - 1.0).abs() < 1e-6);
        assert!((eased(3, 0.5) - 2.0 * (sine_ease_lookup(0.75) - 0.5)).abs() < 1e-6);
    }

    #[test]
    fn records_are_kept_by_key_and_exclude_by_mask() {
        let mut rig = CameraRig::default();
        rig.add_behaviour(SCALAR_BLEND, FOV_KEY);
        rig.add_behaviour(ORBIT, 0);
        rig.add_behaviour(LOOK_AT, LOOK_AT_KEY);
        let keys: Vec<i32> = rig.behaviours().iter().map(|b| b.key).collect();
        assert_eq!(keys, [0, 1, 3]);
        // The position blend (mask 1) meets the orbit's (3) under key 0: the orbit goes.
        rig.add_behaviour(POSITION_BLEND, POSITION_KEY);
        assert!(!rig.has_behaviour(ORBIT, 0));
        assert!(rig.is_position_blending());
        // The field of view's own kind replaces itself, and nothing else of key 3 exists.
        rig.add_behaviour(SCALAR_BLEND, FOV_KEY);
        assert_eq!(rig.behaviours().iter().filter(|b| b.kind == SCALAR_BLEND).count(), 1);
        // A look-at (mask 2) next to the rotation blend (2) under key 0 is a different key, so both stay.
        rig.add_behaviour(ROTATION_BLEND, 0);
        assert!(rig.has_behaviour(LOOK_AT, LOOK_AT_KEY) && rig.has_behaviour(ROTATION_BLEND, 0));
        rig.remove_behaviour(LOOK_AT, LOOK_AT_KEY);
        assert!(!rig.has_behaviour(LOOK_AT, LOOK_AT_KEY));
        rig.release_all_behaviours();
        assert!(rig.behaviours().is_empty());
    }

    #[test]
    fn a_look_at_with_nothing_to_look_at_is_removed() {
        let mut rig = CameraRig::default();
        rig.start_look_at(7, [0.0, 0.0, 1.0, 0.0], None);
        let Some(Behaviour {
            data: Data::LookAt(look),
            ..
        }) = rig.find_behaviour(LOOK_AT, LOOK_AT_KEY).copied()
        else {
            panic!("no look-at");
        };
        assert_eq!((look.object, look.offset[2]), (7, 1.0));
        rig.add_behaviour(POSITION_BLEND, POSITION_KEY);
        rig.add_behaviour(SCALAR_BLEND, FOV_KEY);
        // No object (-1) and no focus: `RemoveBehaviour(3, 1)` (0x006C4A1E), the others stay.
        rig.start_look_at(u32::MAX, [0.0; 4], None);
        assert!(!rig.has_behaviour(LOOK_AT, LOOK_AT_KEY));
        assert_eq!(
            kinds_and_keys(&rig),
            [(POSITION_BLEND, POSITION_KEY), (SCALAR_BLEND, FOV_KEY)]
        );
    }

    /// `StartLookAt` (0x006C4A00) with no object and no focus on a list holding no look-at changes nothing.
    #[test]
    fn start_look_at_with_nothing_and_no_look_at_changes_nothing() {
        let mut rig = CameraRig::default();
        rig.start_look_at(u32::MAX, [1.0, 2.0, 3.0, 0.0], None);
        assert!(rig.behaviours().is_empty());
        rig.add_behaviour(ORBIT, 2);
        let before = rig.clone();
        rig.start_look_at(u32::MAX, [1.0, 2.0, 3.0, 0.0], None);
        assert_eq!(rig, before);
    }

    fn look_at_of(rig: &CameraRig) -> LookAt {
        match rig.find_behaviour(LOOK_AT, LOOK_AT_KEY).map(|b| b.data) {
            Some(Data::LookAt(look)) => look,
            other => panic!("no look-at: {other:?}"),
        }
    }

    /// An object makes the look-at record (kind 3, key 1, 0x006C4A30) with the object (+0x90, 0x006C4A5E) and the offset
    /// (+0x10, 0x006C4A96), all four lanes.
    #[test]
    fn start_look_at_records_the_object_and_the_offset() {
        let mut rig = CameraRig::default();
        rig.start_look_at(42, [1.0, 2.0, 3.0, 4.0], None);
        assert_eq!(kinds_and_keys(&rig), [(LOOK_AT, LOOK_AT_KEY)]);
        let look = look_at_of(&rig);
        assert_eq!((look.object, look.offset), (42, [1.0, 2.0, 3.0, 4.0]));
    }

    /// A focus is written to +0x20 (0x006C4ABF), all four lanes, also with no object: -1 with a focus makes the record.
    #[test]
    fn start_look_at_with_a_focus_records_it_even_with_no_object() {
        let mut rig = CameraRig::default();
        rig.start_look_at(u32::MAX, [0.5, 0.0, 0.0, 0.0], Some([7.0, 8.0, 9.0, 1.0]));
        let look = look_at_of(&rig);
        assert_eq!(
            (look.object, look.offset, look.focus),
            (u32::MAX, [0.5, 0.0, 0.0, 0.0], [7.0, 8.0, 9.0, 1.0])
        );
        rig.start_look_at(5, [0.0; 4], Some([1.0, 1.0, 1.0, 1.0]));
        assert_eq!(look_at_of(&rig).focus, [1.0, 1.0, 1.0, 1.0]);
    }

    /// A second look-at takes the first one's place (`AddBehaviour` drops it, its mask meeting itself): one record, the new
    /// values, nothing of the old one's offset or object.
    #[test]
    fn start_look_at_again_replaces_the_look_at() {
        let mut rig = CameraRig::default();
        rig.start_look_at(1, [1.0, 1.0, 1.0, 1.0], Some([2.0, 2.0, 2.0, 2.0]));
        rig.start_look_at(3, [4.0, 5.0, 6.0, 0.0], Some([7.0, 7.0, 7.0, 0.0]));
        assert_eq!(rig.behaviours().len(), 1);
        assert_eq!(
            look_at_of(&rig),
            LookAt {
                object: 3,
                offset: [4.0, 5.0, 6.0, 0.0],
                focus: [7.0, 7.0, 7.0, 0.0]
            }
        );
    }

    /// The look-at goes by its key 1 between the key-0 blends and the field of view's key 3, which all stay.
    #[test]
    fn start_look_at_sits_between_the_blends_by_key() {
        let mut rig = CameraRig::default();
        rig.add_behaviour(SCALAR_BLEND, FOV_KEY);
        rig.add_behaviour(POSITION_BLEND, POSITION_KEY);
        rig.add_behaviour(ROTATION_BLEND, POSITION_KEY);
        rig.start_look_at(8, [0.0; 4], None);
        assert_eq!(
            kinds_and_keys(&rig),
            [
                (ROTATION_BLEND, POSITION_KEY),
                (POSITION_BLEND, POSITION_KEY),
                (LOOK_AT, LOOK_AT_KEY),
                (SCALAR_BLEND, FOV_KEY)
            ]
        );
    }

    #[test]
    fn a_position_with_no_seconds_is_set_at_once_and_one_with_seconds_blends() {
        let mut rig = CameraRig::default();
        rig.set_position([1.0, 2.0, 3.0, 0.0], 0.0, 0);
        assert_eq!(rig.place, [1.0, 2.0, 3.0, 0.0]);
        assert!(!rig.is_position_blending());
        // A move to where it already is blends nothing.
        rig.set_position([1.0, 2.0, 3.0, 0.0], 2.0, 0);
        assert!(!rig.is_position_blending());
        rig.set_position([3.0, 2.0, 3.0, 0.0], 2.0, 0);
        assert!(rig.is_position_blending());
        // Linear: after 1 s of 2, half way (frames of 0.1 s).
        for _ in 0..10 {
            rig.update_blends(0.1);
        }
        assert!((rig.place[0] - 2.0).abs() < 1e-3, "{:?}", rig.place);
        for _ in 0..11 {
            rig.update_blends(0.1);
        }
        assert_eq!(rig.place, [3.0, 2.0, 3.0, 0.0]);
        assert!(!rig.is_position_blending());
    }

    #[test]
    fn the_field_of_view_blends_by_its_ease_and_ends_on_the_target() {
        let mut rig = CameraRig::default();
        rig.set_fov(60.0, 0.0, 0);
        rig.set_fov(30.0, 1.0, 1);
        assert!(rig.has_behaviour(SCALAR_BLEND, FOV_KEY));
        // A quarter of a second in, the sine ease has covered 14.6 % of the way.
        for _ in 0..25 {
            rig.update_blends(0.01);
        }
        assert!((rig.fov - (60.0 - 30.0 * 0.146_446_6)).abs() < 0.1, "{}", rig.fov);
        for _ in 0..100 {
            rig.update_blends(0.1);
        }
        assert_eq!(rig.fov, 30.0);
        assert!(!rig.has_behaviour(SCALAR_BLEND, FOV_KEY));
        // No seconds: at once, and a blend under way is dropped.
        rig.set_fov(10.0, 5.0, 0);
        rig.set_fov(45.0, 0.0, 0);
        assert_eq!(rig.fov, 45.0);
        assert!(!rig.has_behaviour(SCALAR_BLEND, FOV_KEY));
    }

    #[test]
    fn an_orientation_turns_at_once_with_no_rate_and_by_slerp_otherwise() {
        let mut rig = CameraRig::default();
        let turned = Quat::from_rotation_z(1.0);
        rig.set_orientation(turned, 0.0, true);
        assert_eq!(rig.orientation, turned);
        assert!(!rig.has_behaviour(ROTATION_BLEND, 0));
        // Over 1 s: the middle is the slerp's half (the sine table is 0.5 at 0.5).
        let back = Quat::IDENTITY;
        rig.set_orientation(back, 1.0, true);
        for _ in 0..50 {
            rig.update_blends(0.01);
        }
        let half = turned.slerp(back, 0.5);
        assert!((rig.orientation.dot(half)).abs() > 0.999_99);
        for _ in 0..60 {
            rig.update_blends(0.01);
        }
        assert_eq!(rig.orientation, back);
        assert!(!rig.has_behaviour(ROTATION_BLEND, 0));
    }

    #[test]
    fn a_rate_in_degrees_covers_the_angle_in_the_time_it_implies() {
        let mut rig = CameraRig::default();
        let to = Quat::from_rotation_z(0.5);
        rig.set_orientation(to, 100.0, false);
        let Some(Behaviour {
            data: Data::Rotation { angle, .. },
            ..
        }) = rig.find_behaviour(ROTATION_BLEND, 0).copied()
        else {
            panic!()
        };
        // The exe's angle: acos(dot) x 57.29582, which is half the turn in degrees (cos of half the 0.5 rad).
        assert!((angle - (0.25f32).cos().acos() * 57.295_826).abs() < 1e-3);
        let seconds = angle / 100.0;
        let mut t = 0.0;
        while rig.has_behaviour(ROTATION_BLEND, 0) {
            rig.update_blends(0.01);
            t += 0.01;
            assert!(t < seconds + 0.05);
        }
        assert!(t > seconds - 0.05);
    }

    /// `HasBehaviour` (0x006C29F0) answers true for a record of the kind (+0, 0x006C2A66) and the key (+4, 0x006C2A3A) asked;
    /// `IsPositionBlending` (0x006C3240) asks it for the position blend under its key.
    #[test]
    fn has_behaviour_finds_a_record_of_that_kind_and_key() {
        let mut rig = CameraRig::default();
        rig.add_behaviour(LOOK_AT, LOOK_AT_KEY);
        assert!(rig.has_behaviour(LOOK_AT, LOOK_AT_KEY));
        assert!(!rig.is_position_blending());
        rig.add_behaviour(POSITION_BLEND, POSITION_KEY);
        assert!(rig.has_behaviour(POSITION_BLEND, POSITION_KEY));
        assert!(rig.is_position_blending());
    }

    /// A record of the key but another kind, or of the kind under another key, is passed by (0x006C2A3D, 0x006C2A68): with
    /// none that has both the answer is false (0x006C2A7B).
    #[test]
    fn has_behaviour_needs_both_the_kind_and_the_key() {
        let mut rig = CameraRig::default();
        rig.add_behaviour(ORBIT, 2);
        rig.add_behaviour(SCALAR_BLEND, FOV_KEY);
        assert!(!rig.has_behaviour(ORBIT, FOV_KEY));
        assert!(!rig.has_behaviour(SCALAR_BLEND, 2));
        assert!(!rig.has_behaviour(LOOK_AT, 2));
        assert!(!rig.has_behaviour(ORBIT, 7));
        // A rotation blend under the position blend's key is not a position blend.
        rig.add_behaviour(ROTATION_BLEND, POSITION_KEY);
        assert!(!rig.is_position_blending());
    }

    /// An empty list answers false: never filled (0x006C2A08) or emptied (0x006C2A17).
    #[test]
    fn has_behaviour_of_an_empty_list_is_false() {
        let mut rig = CameraRig::default();
        assert!(!rig.has_behaviour(POSITION_BLEND, POSITION_KEY));
        rig.add_behaviour(LOOK_AT, LOOK_AT_KEY);
        rig.release_all_behaviours();
        assert!(!rig.has_behaviour(LOOK_AT, LOOK_AT_KEY));
        rig.add_behaviour(ORBIT, 2);
        rig.remove_behaviour(ORBIT, 2);
        assert!(!rig.has_behaviour(ORBIT, 2));
    }

    /// The walk goes over the whole list (0x006C29FE to 0x006C2A6A), so a record is found at any place: first, between and
    /// last, after records of lower keys.
    #[test]
    fn has_behaviour_searches_the_whole_list() {
        let mut rig = CameraRig::default();
        rig.add_behaviour(SCALAR_BLEND, FOV_KEY);
        rig.add_behaviour(ORBIT, 2);
        rig.add_behaviour(LOOK_AT, LOOK_AT_KEY);
        rig.add_behaviour(POSITION_BLEND, POSITION_KEY);
        rig.add_behaviour(CUTSCENE_CAMERA, 9);
        let keys: Vec<i32> = rig.behaviours().iter().map(|b| b.key).collect();
        assert_eq!(keys, [POSITION_KEY, LOOK_AT_KEY, 2, FOV_KEY, 9]);
        for b in rig.behaviours().to_vec() {
            assert!(rig.has_behaviour(b.kind, b.key), "{b:?}");
        }
    }

    /// `IsPositionBlending` (0x006C3240) is `HasBehaviour` (0x006C29F0) of kind 0 under key 0: true exactly while that record
    /// is in the list.
    #[test]
    fn position_blending_is_a_position_blend_in_the_list() {
        let mut rig = CameraRig::default();
        assert!(!rig.is_position_blending());
        rig.add_behaviour(POSITION_BLEND, POSITION_KEY);
        assert!(rig.is_position_blending());
        rig.remove_behaviour(POSITION_BLEND, POSITION_KEY);
        assert!(!rig.is_position_blending());
    }

    /// No other record counts: other kinds under key 0, other kinds under other keys.
    #[test]
    fn position_blending_counts_no_other_record() {
        let mut rig = CameraRig::default();
        rig.add_behaviour(ROTATION_BLEND, POSITION_KEY);
        rig.add_behaviour(LOOK_AT, LOOK_AT_KEY);
        rig.add_behaviour(SCALAR_BLEND, FOV_KEY);
        rig.add_behaviour(CUTSCENE_CAMERA, 5);
        assert!(!rig.is_position_blending());
        let mut orbit = CameraRig::default();
        orbit.add_behaviour(ORBIT, POSITION_KEY);
        assert!(!orbit.is_position_blending());
    }

    /// A timed `SetPosition` (0x006C45F0) starts a position blend; one with no seconds or under 1e-6 m starts none; the
    /// blend's end (`UpdatePositionBlend` 0x006C2580 answering over) takes it out of the list.
    #[test]
    fn position_blending_follows_a_timed_move() {
        let mut rig = CameraRig::default();
        rig.set_position([2.0, 0.0, 0.0, 0.0], 0.0, 0);
        assert!(!rig.is_position_blending());
        rig.set_position([2.0, 0.0, 0.0, 0.0], 1.0, 0);
        assert!(!rig.is_position_blending());
        rig.set_position([2.0, 1.0, 0.0, 0.0], 0.5, 0);
        assert!(rig.is_position_blending());
        rig.update_blends(0.1);
        assert!(rig.is_position_blending());
        for _ in 0..10 {
            rig.update_blends(0.1);
        }
        assert_eq!(rig.place, [2.0, 1.0, 0.0, 0.0]);
        assert!(!rig.is_position_blending());
    }

    /// `RemoveBehaviour` (0x006C3960) takes out the record of the kind (+0, 0x006C39D5) and the key (+4, 0x006C39AB) asked.
    #[test]
    fn remove_behaviour_takes_out_the_record_of_that_kind_and_key() {
        let mut rig = CameraRig::default();
        rig.add_behaviour(POSITION_BLEND, POSITION_KEY);
        rig.add_behaviour(LOOK_AT, LOOK_AT_KEY);
        rig.remove_behaviour(LOOK_AT, LOOK_AT_KEY);
        assert!(!rig.has_behaviour(LOOK_AT, LOOK_AT_KEY));
        assert_eq!(rig.behaviours().len(), 1);
        rig.remove_behaviour(POSITION_BLEND, POSITION_KEY);
        assert!(rig.behaviours().is_empty());
    }

    /// Records of only the key or only the kind stay (0x006C39AE, 0x006C39D7), in their order by key.
    #[test]
    fn remove_behaviour_keeps_the_others_in_order() {
        let mut rig = CameraRig::default();
        rig.add_behaviour(POSITION_BLEND, POSITION_KEY);
        rig.add_behaviour(LOOK_AT, LOOK_AT_KEY);
        rig.add_behaviour(ORBIT, 2);
        rig.add_behaviour(SCALAR_BLEND, FOV_KEY);
        rig.remove_behaviour(ORBIT, POSITION_KEY);
        rig.remove_behaviour(POSITION_BLEND, 2);
        assert_eq!(rig.behaviours().len(), 4);
        rig.remove_behaviour(ORBIT, 2);
        let left: Vec<(u32, i32)> = rig.behaviours().iter().map(|b| (b.kind, b.key)).collect();
        assert_eq!(
            left,
            [
                (POSITION_BLEND, POSITION_KEY),
                (LOOK_AT, LOOK_AT_KEY),
                (SCALAR_BLEND, FOV_KEY)
            ]
        );
    }

    /// No match, or an empty list (0x006C3977, 0x006C3987): nothing changes.
    #[test]
    fn remove_behaviour_with_no_match_changes_nothing() {
        let mut rig = CameraRig::default();
        rig.remove_behaviour(LOOK_AT, LOOK_AT_KEY);
        assert!(rig.behaviours().is_empty());
        rig.set_fov(30.0, 2.0, 1);
        rig.add_behaviour(ORBIT, 2);
        let before = rig.behaviours().to_vec();
        rig.remove_behaviour(CUTSCENE_CAMERA, 2);
        rig.remove_behaviour(SCALAR_BLEND, 2);
        assert_eq!(rig.behaviours(), &before[..]);
    }

    /// The index goes on by 1 after a removal too (0x006C3A16): of two matches side by side the second, moved into the
    /// emptied place, is not looked at and stays; matches apart are all taken out.
    #[test]
    fn remove_behaviour_passes_over_the_match_after_one_it_removes() {
        // A kind past 5 excludes nothing, so two of it under one key sit side by side.
        let mut rig = CameraRig::default();
        rig.add_behaviour(6, POSITION_KEY);
        rig.add_behaviour(6, POSITION_KEY);
        assert_eq!(rig.behaviours().len(), 2);
        rig.remove_behaviour(6, POSITION_KEY);
        assert_eq!(rig.behaviours().len(), 1);
        assert!(rig.has_behaviour(6, POSITION_KEY));
        // The orbit (mask 3) and the scalar blend (mask 4) do not exclude each other: orbit, scalar, orbit under one key.
        let mut rig = CameraRig::default();
        rig.add_behaviour(ORBIT, 5);
        rig.add_behaviour(SCALAR_BLEND, 5);
        rig.add_behaviour(ORBIT, 5);
        let kinds: Vec<u32> = rig.behaviours().iter().map(|b| b.kind).collect();
        assert_eq!(kinds, [ORBIT, SCALAR_BLEND, ORBIT]);
        rig.remove_behaviour(ORBIT, 5);
        let kinds: Vec<u32> = rig.behaviours().iter().map(|b| b.kind).collect();
        assert_eq!(kinds, [SCALAR_BLEND]);
    }

    /// `ReleaseAllBehaviours` (0x006C3D60) empties the list whatever it holds (`ECDynArray::Clear` at 0x006C3DC3); an empty
    /// list stays empty.
    #[test]
    fn release_all_behaviours_empties_the_list() {
        let mut rig = CameraRig::default();
        rig.release_all_behaviours();
        assert!(rig.behaviours().is_empty());
        rig.add_behaviour(POSITION_BLEND, POSITION_KEY);
        rig.add_behaviour(LOOK_AT, LOOK_AT_KEY);
        rig.add_behaviour(ORBIT, 2);
        rig.add_behaviour(SCALAR_BLEND, FOV_KEY);
        rig.add_behaviour(6, 9);
        rig.add_behaviour(6, 9);
        rig.release_all_behaviours();
        assert!(rig.behaviours().is_empty());
    }

    /// Only the list is touched: the place, orientation and field of view keep the values the blends under way had given
    /// them, and the next update moves nothing.
    #[test]
    fn release_all_behaviours_leaves_the_camera_where_it_is() {
        let mut rig = CameraRig::default();
        rig.set_fov(60.0, 0.0, 0);
        rig.set_position([4.0, 0.0, 0.0, 0.0], 1.0, 0);
        rig.set_fov(20.0, 1.0, 0);
        rig.set_orientation(Quat::from_rotation_z(1.0), 1.0, true);
        for _ in 0..5 {
            rig.update_blends(0.1);
        }
        let (place, fov, orientation) = (rig.place, rig.fov, rig.orientation);
        assert!(
            (place[0] - 2.0).abs() < 1e-3 && (fov - 40.0).abs() < 1e-2,
            "{place:?} {fov}"
        );
        rig.release_all_behaviours();
        assert_eq!((rig.place, rig.fov, rig.orientation), (place, fov, orientation));
        rig.update_blends(0.1);
        assert_eq!(
            (rig.place, rig.blended, rig.fov, rig.orientation),
            (place, place, fov, orientation)
        );
    }

    /// The rig works on after it: records are added and run as on a new rig.
    #[test]
    fn release_all_behaviours_leaves_the_rig_usable() {
        let mut rig = CameraRig::default();
        rig.add_behaviour(ORBIT, 2);
        rig.set_fov(30.0, 1.0, 0);
        rig.release_all_behaviours();
        rig.set_fov(60.0, 0.0, 0);
        rig.set_fov(30.0, 1.0, 0);
        assert_eq!(rig.behaviours().len(), 1);
        for _ in 0..11 {
            rig.update_blends(0.1);
        }
        assert_eq!(rig.fov, 30.0);
        assert!(rig.behaviours().is_empty());
    }

    /// `CameraRigBehaviour::CameraRigBehaviour` (0x006C23F0) clears every record the pool hands out: a new record holds no
    /// data, also where it takes the place of a filled one under its key, and running it moves nothing.
    #[test]
    fn a_new_record_holds_nothing_of_the_one_before() {
        let mut rig = CameraRig::default();
        let at = rig.add_behaviour(ORBIT, 2);
        assert_eq!(rig.behaviours()[at].data, Data::Other);
        rig.set_fov(30.0, 2.0, 1);
        let at = rig.add_behaviour(SCALAR_BLEND, FOV_KEY);
        assert_eq!(
            rig.behaviours()[at],
            Behaviour {
                kind: SCALAR_BLEND,
                key: FOV_KEY,
                data: Data::Other
            }
        );
        assert_eq!(rig.behaviours().iter().filter(|b| b.key == FOV_KEY).count(), 1);
        rig.fov = 50.0;
        rig.place = [1.0, 2.0, 3.0, 0.0];
        rig.update_blends(0.1);
        assert_eq!(
            (rig.fov, rig.place, rig.orientation),
            (50.0, [1.0, 2.0, 3.0, 0.0], Quat::IDENTITY)
        );
    }

    /// The rotation blend's end (+0x60) and start (+0x70) begin as the unit quaternion, w = 1 at +0x6C and +0x7C (0x006C242C,
    /// 0x006C242F), with no progress: a blend from the rig's first orientation to that quaternion starts and stays on it.
    #[test]
    fn a_new_rotation_blend_starts_on_the_unit_quaternion() {
        let mut rig = CameraRig::default();
        rig.set_orientation(Quat::IDENTITY, 1.0, true);
        let Some(Behaviour {
            data: Data::Rotation { to, from, progress, .. },
            ..
        }) = rig.find_behaviour(ROTATION_BLEND, POSITION_KEY).copied()
        else {
            panic!("no rotation blend")
        };
        assert_eq!((to, from, progress), (Quat::IDENTITY, Quat::IDENTITY, 0.0));
        for _ in 0..5 {
            rig.update_blends(0.1);
            assert!(rig.orientation.dot(Quat::IDENTITY) > 0.999_99, "{:?}", rig.orientation);
        }
    }

    /// The look-at's focus (+0x20) is written by `StartLookAt` (0x006C4A00) only when one is given (0x006C4A9A); else it is
    /// the zero of the new record (0x006C23FD), also when it replaces a look-at that had a focus.
    #[test]
    fn a_look_at_given_no_focus_has_the_zero_focus() {
        let mut rig = CameraRig::default();
        rig.start_look_at(u32::MAX, [0.0; 4], Some([4.0, 5.0, 6.0, 0.0]));
        rig.start_look_at(9, [0.0; 4], None);
        let Some(Behaviour {
            data: Data::LookAt(look),
            ..
        }) = rig.find_behaviour(LOOK_AT, LOOK_AT_KEY).copied()
        else {
            panic!("no look-at")
        };
        assert_eq!(&look.focus[..3], &[0.0, 0.0, 0.0]);
        assert_eq!(rig.behaviours().len(), 1);
        // With no object found the aim is at that focus: from (0, -1, 0) it looks along +y, bearing 0 and no elevation, the
        // unit orientation.
        rig.place = [0.0, -1.0, 0.0, 0.0];
        rig.update_blends(0.1);
        assert!(
            rig.orientation.dot(Quat::IDENTITY).abs() > 0.999_99,
            "{:?}",
            rig.orientation
        );
    }

    fn kinds_and_keys(rig: &CameraRig) -> Vec<(u32, i32)> {
        rig.behaviours().iter().map(|b| (b.kind, b.key)).collect()
    }

    /// `AddBehaviour` (0x006C4430) on an empty list appends (0x006C4468) and answers size - 1 (0x006C45CE): 0.
    #[test]
    fn add_behaviour_to_an_empty_list_is_its_only_record_at_0() {
        let mut rig = CameraRig::default();
        assert_eq!(rig.add_behaviour(ORBIT, 2), 0);
        assert_eq!(kinds_and_keys(&rig), [(ORBIT, 2)]);
    }

    /// Past every key, none equal, the record is appended and the answer is the old length (0x006C458F, 0x006C45D7).
    #[test]
    fn add_behaviour_past_every_key_goes_last() {
        let mut rig = CameraRig::default();
        rig.add_behaviour(POSITION_BLEND, POSITION_KEY);
        rig.add_behaviour(LOOK_AT, LOOK_AT_KEY);
        rig.add_behaviour(SCALAR_BLEND, FOV_KEY);
        assert_eq!(rig.add_behaviour(CUTSCENE_CAMERA, 5), 3);
        assert_eq!(
            kinds_and_keys(&rig),
            [
                (POSITION_BLEND, POSITION_KEY),
                (LOOK_AT, LOOK_AT_KEY),
                (SCALAR_BLEND, FOV_KEY),
                (CUTSCENE_CAMERA, 5)
            ]
        );
    }

    /// The record goes before the first of a greater key, the keys compared signed (JG at 0x006C44C3), and the answer is
    /// that index.
    #[test]
    fn add_behaviour_goes_before_the_first_greater_key_signed() {
        let mut rig = CameraRig::default();
        rig.add_behaviour(POSITION_BLEND, POSITION_KEY);
        rig.add_behaviour(SCALAR_BLEND, FOV_KEY);
        assert_eq!(rig.add_behaviour(LOOK_AT, LOOK_AT_KEY), 1);
        assert_eq!(rig.add_behaviour(ORBIT, -1), 0);
        assert_eq!(
            kinds_and_keys(&rig),
            [
                (ORBIT, -1),
                (POSITION_BLEND, POSITION_KEY),
                (LOOK_AT, LOOK_AT_KEY),
                (SCALAR_BLEND, FOV_KEY)
            ]
        );
    }

    /// At the first record of its key whose kind's mask meets the new kind's (0x006C44FA), that record is removed
    /// (0x006C4529) and the new one put at its index: the length stays.
    #[test]
    fn add_behaviour_replaces_a_record_of_its_key_whose_mask_meets() {
        let mut rig = CameraRig::default();
        rig.add_behaviour(ORBIT, POSITION_KEY);
        rig.add_behaviour(SCALAR_BLEND, FOV_KEY);
        assert_eq!(rig.add_behaviour(POSITION_BLEND, POSITION_KEY), 0);
        assert_eq!(
            kinds_and_keys(&rig),
            [(POSITION_BLEND, POSITION_KEY), (SCALAR_BLEND, FOV_KEY)]
        );
        // Its own kind always meets itself.
        assert_eq!(rig.add_behaviour(SCALAR_BLEND, FOV_KEY), 1);
        assert_eq!(
            kinds_and_keys(&rig),
            [(POSITION_BLEND, POSITION_KEY), (SCALAR_BLEND, FOV_KEY)]
        );
    }

    /// Masks that do not meet (0x006C4501) keep both: the new record goes before the old one at its index.
    #[test]
    fn add_behaviour_keeps_a_record_of_its_key_whose_mask_does_not_meet() {
        let mut rig = CameraRig::default();
        rig.add_behaviour(POSITION_BLEND, POSITION_KEY);
        rig.add_behaviour(LOOK_AT, LOOK_AT_KEY);
        assert_eq!(rig.add_behaviour(ROTATION_BLEND, POSITION_KEY), 0);
        assert_eq!(
            kinds_and_keys(&rig),
            [
                (ROTATION_BLEND, POSITION_KEY),
                (POSITION_BLEND, POSITION_KEY),
                (LOOK_AT, LOOK_AT_KEY)
            ]
        );
    }

    /// Only the first record of the key is weighed (the return at 0x006C454B): a later one of that key stays even when its
    /// mask meets the new kind's.
    #[test]
    fn add_behaviour_weighs_only_the_first_record_of_its_key() {
        let mut rig = CameraRig::default();
        rig.add_behaviour(POSITION_BLEND, POSITION_KEY);
        rig.add_behaviour(ROTATION_BLEND, POSITION_KEY);
        // The orbit's mask (3) meets the rotation blend's (2) and the position blend's (1); only the first goes.
        assert_eq!(rig.add_behaviour(ORBIT, POSITION_KEY), 0);
        assert_eq!(
            kinds_and_keys(&rig),
            [(ORBIT, POSITION_KEY), (POSITION_BLEND, POSITION_KEY)]
        );
    }

    /// Adding a record touches only the list: the place, the orientation and the field of view stay.
    #[test]
    fn add_behaviour_leaves_the_camera_where_it_is() {
        let mut rig = CameraRig {
            place: [1.0, 2.0, 3.0, 0.0],
            blended: [4.0, 5.0, 6.0, 0.0],
            orientation: Quat::from_rotation_z(0.5),
            fov: 45.0,
            ..CameraRig::default()
        };
        let before = (rig.place, rig.blended, rig.orientation, rig.fov);
        rig.add_behaviour(POSITION_BLEND, POSITION_KEY);
        rig.add_behaviour(ORBIT, POSITION_KEY);
        rig.add_behaviour(SCALAR_BLEND, FOV_KEY);
        assert_eq!((rig.place, rig.blended, rig.orientation, rig.fov), before);
    }

    /// The rotation record `SetOrientation` (0x006C4EC0) filled: (to, from, rate, angle, progress, in_seconds).
    fn rotation(rig: &CameraRig) -> (Quat, Quat, f32, f32, f32, bool) {
        match rig.find_behaviour(ROTATION_BLEND, POSITION_KEY).map(|b| b.data) {
            Some(Data::Rotation {
                to,
                from,
                rate,
                angle,
                progress,
                in_seconds,
            }) => (to, from, rate, angle, progress, in_seconds),
            other => panic!("no rotation blend: {other:?}"),
        }
    }

    /// 0x006C4ECA: `AddBehaviour(1, 0)`. The rotation blend takes the place of an earlier rotation blend under key 0 (mask 2
    /// meets mask 2, 0x00B107D0), but not of the position blend (mask 1): it goes in before it and both stand.
    #[test]
    fn set_orientation_0x006c4ec0_puts_one_rotation_record_under_key_0() {
        let mut rig = CameraRig::default();
        rig.set_position([1.0, 2.0, 3.0, 0.0], 2.0, 0);
        assert!(rig.is_position_blending());
        rig.set_orientation(Quat::from_rotation_z(1.0), 2.0, true);
        rig.set_orientation(Quat::from_rotation_z(0.5), 3.0, true);
        let kinds: Vec<_> = rig.behaviours().iter().map(|b| (b.kind, b.key)).collect();
        assert_eq!(kinds, [(ROTATION_BLEND, POSITION_KEY), (POSITION_BLEND, POSITION_KEY)]);
        assert_eq!(rotation(&rig).0, Quat::from_rotation_z(0.5));
        assert!(rig.is_position_blending());
    }

    /// 0x006C4EFA..0x006C4F13 and 0x006C4F9E..0x006C4FBF: the end is the given orientation, the start the rig's own at the
    /// call.
    #[test]
    fn set_orientation_0x006c4ec0_blends_from_the_present_orientation_to_the_given_one() {
        let mut rig = CameraRig {
            orientation: Quat::from_rotation_z(0.3),
            ..CameraRig::default()
        };
        rig.set_orientation(Quat::from_rotation_z(1.2), 2.0, true);
        let (to, from, ..) = rotation(&rig);
        assert_eq!(to, Quat::from_rotation_z(1.2));
        assert_eq!(from, Quat::from_rotation_z(0.3));
    }

    /// 0x006C4F3F, 0x006C4F71: the record keeps the rate and whether it is seconds.
    #[test]
    fn set_orientation_0x006c4ec0_keeps_the_rate_and_its_unit() {
        let mut rig = CameraRig::default();
        rig.set_orientation(Quat::from_rotation_z(1.0), 2.5, true);
        let (_, _, rate, _, _, in_seconds) = rotation(&rig);
        assert_eq!((rate, in_seconds), (2.5, true));
        rig.set_orientation(Quat::from_rotation_z(1.0), 40.0, false);
        let (_, _, rate, _, _, in_seconds) = rotation(&rig);
        assert_eq!((rate, in_seconds), (40.0, false));
    }

    /// 0x006C4FC2..0x006C4FD5: a rate of 0 updates the rig by 0 seconds, which ends the blend on the target, in either unit and
    /// over a turn under way.
    #[test]
    fn set_orientation_0x006c4ec0_with_rate_0_turns_at_once() {
        for in_seconds in [true, false] {
            let mut rig = CameraRig::default();
            rig.set_orientation(Quat::from_rotation_z(2.0), 1.0, true);
            rig.update_blends(0.1);
            rig.set_orientation(Quat::from_rotation_z(0.7), 0.0, in_seconds);
            assert_eq!(rig.orientation, Quat::from_rotation_z(0.7));
            assert!(!rig.has_behaviour(ROTATION_BLEND, POSITION_KEY));
            assert!(rig.behaviours().is_empty());
        }
    }

    /// 0x006C500B: with a rate the progress starts at 0, and the call itself does not turn the camera.
    #[test]
    fn set_orientation_0x006c4ec0_with_a_rate_starts_at_progress_0_and_does_not_turn() {
        for in_seconds in [true, false] {
            let start = Quat::from_rotation_z(0.2);
            let mut rig = CameraRig {
                orientation: start,
                ..CameraRig::default()
            };
            rig.set_orientation(Quat::from_rotation_z(1.5), 30.0, in_seconds);
            assert_eq!(rotation(&rig).4, 0.0);
            assert_eq!(rig.orientation, start);
        }
    }

    /// 0x006C5011/0x006C5015: in seconds the angle is 0 and the blend takes `rate` seconds.
    #[test]
    fn set_orientation_0x006c4ec0_in_seconds_has_no_angle_and_takes_the_rate() {
        let mut rig = CameraRig::default();
        let to = Quat::from_rotation_z(1.0);
        rig.set_orientation(to, 0.5, true);
        assert_eq!(rotation(&rig).3, 0.0);
        for _ in 0..45 {
            rig.update_blends(0.01);
        }
        assert!(rig.has_behaviour(ROTATION_BLEND, POSITION_KEY));
        for _ in 0..10 {
            rig.update_blends(0.01);
        }
        assert!(!rig.has_behaviour(ROTATION_BLEND, POSITION_KEY));
        assert_eq!(rig.orientation, to);
    }

    /// 0x006C5019..0x006C5055: in degrees a second the angle is acos(dot4(from, to)) x 57.295826 (the double at 0x00AF0E50).
    #[test]
    fn set_orientation_0x006c4ec0_in_degrees_measures_the_angle_by_the_dot() {
        let from = Quat::from_rotation_z(0.4);
        let to = Quat::from_rotation_z(1.4);
        let mut rig = CameraRig {
            orientation: from,
            ..CameraRig::default()
        };
        rig.set_orientation(to, 10.0, false);
        let angle = rotation(&rig).3;
        assert_eq!(angle, from.dot(to).min(1.0).acos() * 57.295_826);
        // The dot of two unit quaternions a turn of 1 rad apart is cos 0.5.
        assert!((angle - 0.5 * 57.295_826).abs() < 1e-3, "{angle}");
    }

    /// 0x006C501E..0x006C502C: a dot of 1 or more is taken as 1, so the same orientation is an angle of 0 (not a NaN); the
    /// blend's first step (rate x dt / 0) then ends it on the target.
    #[test]
    fn set_orientation_0x006c4ec0_in_degrees_to_the_same_orientation_has_angle_0() {
        let mut rig = CameraRig::default();
        rig.set_orientation(Quat::IDENTITY, 10.0, false);
        assert_eq!(rotation(&rig).3, 0.0);
        rig.update_blends(0.01);
        assert!(!rig.has_behaviour(ROTATION_BLEND, POSITION_KEY));
        assert_eq!(rig.orientation, Quat::IDENTITY);
    }

    /// A rig holding one scalar blend (kind 5, key 3) of the field of view, filled by hand: from, to, progress, duration, ease.
    fn scalar_rig(from: f32, to: f32, progress: f32, duration: f32, ease: u32) -> CameraRig {
        CameraRig {
            fov: from,
            behaviours: vec![Behaviour {
                kind: SCALAR_BLEND,
                key: FOV_KEY,
                data: Data::Scalar {
                    from,
                    to,
                    progress,
                    duration,
                    ease,
                },
            }],
            ..CameraRig::default()
        }
    }

    /// The scalar blend's progress (+0x80), none when the record is gone.
    fn scalar_progress(rig: &CameraRig) -> Option<f32> {
        match rig.find_behaviour(SCALAR_BLEND, FOV_KEY).map(|b| b.data) {
            Some(Data::Scalar { progress, .. }) => Some(progress),
            None => None,
            other => panic!("not a scalar blend: {other:?}"),
        }
    }

    /// 0x006C2228..0x006C2243: for an ease kind of 3 or less the step adds dt / duration to the progress (one step of 0.01 s,
    /// under the 0.015 s substep); for 4 or more the progress is left where it is.
    #[test]
    fn update_scalar_blend_0x006c2220_advances_the_progress_only_below_ease_4() {
        for ease in [0, 1, 2, 3] {
            let mut rig = scalar_rig(60.0, 30.0, 0.25, 2.0, ease);
            rig.update_blends(0.01);
            assert_eq!(scalar_progress(&rig), Some(0.25 + 0.01 / 2.0), "ease {ease}");
        }
        for ease in [4, 5, 9] {
            let mut rig = scalar_rig(60.0, 30.0, 0.25, 2.0, ease);
            rig.update_blends(0.01);
            assert_eq!(scalar_progress(&rig), Some(0.25), "ease {ease}");
            assert_eq!(rig.fov, 60.0 + (30.0 - 60.0) * 0.25, "ease {ease}");
        }
    }

    /// 0x006C2249..0x006C2256 to 0x006C2307: a duration of 0 ends the blend on its end value whatever the progress, even a
    /// NaN one (0 / 0 with no time passing), and the record is taken out of the list.
    #[test]
    fn update_scalar_blend_0x006c2220_with_duration_0_ends_on_the_end_value() {
        let mut rig = scalar_rig(60.0, 30.0, 0.1, 0.0, 4);
        rig.update_blends(0.01);
        assert_eq!(rig.fov, 30.0);
        assert_eq!(scalar_progress(&rig), None);

        let mut rig = scalar_rig(60.0, 30.0, 0.0, 0.0, 0);
        rig.update_blends(0.0);
        assert_eq!(rig.fov, 30.0);
        assert_eq!(scalar_progress(&rig), None);
    }

    /// 0x006C225C..0x006C2269 to 0x006C2307: a progress of 1 or more, 1 itself included, ends the blend on the end value and
    /// the record goes; just below 1 it stays.
    #[test]
    fn update_scalar_blend_0x006c2220_ends_at_progress_1_or_more() {
        // 0.5 + 0.01 / 0.02 is exactly 1.
        let mut rig = scalar_rig(60.0, 30.0, 0.5, 0.02, 0);
        rig.update_blends(0.01);
        assert_eq!(rig.fov, 30.0);
        assert_eq!(scalar_progress(&rig), None);

        for progress in [1.0, 1.5] {
            let mut rig = scalar_rig(60.0, 30.0, progress, 2.0, 4);
            rig.update_blends(0.01);
            assert_eq!(rig.fov, 30.0, "{progress}");
            assert_eq!(scalar_progress(&rig), None, "{progress}");
        }

        let mut rig = scalar_rig(60.0, 30.0, 0.999, 2.0, 4);
        rig.update_blends(0.01);
        assert_eq!(scalar_progress(&rig), Some(0.999));
        assert_eq!(rig.fov, 60.0 + (30.0 - 60.0) * 0.999);
    }

    /// 0x006C22E4..0x006C22FC: below 1 the field of view is (to - from) x eased + from and the blend goes on.
    #[test]
    fn update_scalar_blend_0x006c2220_below_1_sets_the_blended_value() {
        let mut rig = scalar_rig(60.0, 30.0, 0.5, 2.0, 4);
        rig.update_blends(0.01);
        assert_eq!(rig.fov, 45.0);
        assert!(rig.has_behaviour(SCALAR_BLEND, FOV_KEY));
        // The start is the record's, not the field of view the rig holds.
        let mut rig = scalar_rig(20.0, 40.0, 0.25, 2.0, 4);
        rig.fov = 99.0;
        rig.update_blends(0.01);
        assert_eq!(rig.fov, 25.0);
    }

    /// 0x006C2275..0x006C22DD: the ease of the record's kind is applied to the advanced progress: 1 the sine table
    /// (0x004EDF40), 2 the mean of the table and p, 3 twice (table(p / 2 + 0.5) - 0.5), any other kind p itself.
    #[test]
    fn update_scalar_blend_0x006c2220_eases_the_progress_by_its_kind() {
        let p: f32 = 0.25 + 0.01 / 2.0;
        let half = sine_ease_lookup(p * 0.5 + 0.5);
        for (ease, e) in [
            (0, p),
            (1, sine_ease_lookup(p)),
            (2, p * 0.5 + sine_ease_lookup(p) * 0.5),
            (3, (half - 0.5) + (half - 0.5)),
        ] {
            let mut rig = scalar_rig(60.0, 30.0, 0.25, 2.0, ease);
            rig.update_blends(0.01);
            let want = 60.0 + (30.0 - 60.0) * e;
            assert!((rig.fov - want).abs() < 1e-4, "ease {ease}: {} {want}", rig.fov);
            assert!(rig.has_behaviour(SCALAR_BLEND, FOV_KEY));
        }
        // The kinds differ: at p = 0.255 the sine table is about 0.154, kind 3 about 0.39.
        let fovs: Vec<f32> = (0..4)
            .map(|ease| {
                let mut rig = scalar_rig(0.0, 1.0, 0.25, 2.0, ease);
                rig.update_blends(0.01);
                rig.fov
            })
            .collect();
        assert!(
            (fovs[1] - 0.154).abs() < 0.01 && (fovs[3] - 0.39).abs() < 0.01,
            "{fovs:?}"
        );
        assert!((fovs[2] - (fovs[0] + fovs[1]) / 2.0).abs() < 1e-6, "{fovs:?}");
    }

    /// 0x006C225C..0x006C2269: a NaN progress (a NaN duration: dt / NaN) is not 1 or more, so the blend goes on, writing the
    /// NaN it computes, and its record stays.
    #[test]
    fn update_scalar_blend_0x006c2220_a_nan_progress_does_not_end_the_blend() {
        let mut rig = CameraRig::default();
        rig.set_fov(60.0, 0.0, 0);
        rig.set_fov(30.0, f32::NAN, 0);
        for _ in 0..10 {
            rig.update_blends(0.1);
        }
        assert!(scalar_progress(&rig).unwrap().is_nan());
        assert!(rig.fov.is_nan());
        assert!(rig.has_behaviour(SCALAR_BLEND, FOV_KEY));
    }

    /// A rig holding one position blend (kind 0, key 0), filled by hand: start, target, progress, duration, ease. The rig's
    /// place is the start.
    fn position_rig(start: [f32; 4], target: [f32; 4], progress: f32, duration: f32, ease: u32) -> CameraRig {
        CameraRig {
            place: start,
            blended: start,
            behaviours: vec![Behaviour {
                kind: POSITION_BLEND,
                key: POSITION_KEY,
                data: Data::Position {
                    target,
                    start,
                    progress,
                    duration,
                    ease,
                },
            }],
            ..CameraRig::default()
        }
    }

    /// The position blend's progress (+0x80), none when the record is gone.
    fn position_progress(rig: &CameraRig) -> Option<f32> {
        match rig.find_behaviour(POSITION_BLEND, POSITION_KEY).map(|b| b.data) {
            Some(Data::Position { progress, .. }) => Some(progress),
            None => None,
            other => panic!("not a position blend: {other:?}"),
        }
    }

    const START: [f32; 4] = [1.0, 2.0, 3.0, 0.0];
    const TARGET: [f32; 4] = [5.0, -2.0, 7.0, 0.0];

    /// 0x006C2590..0x006C25AA: for an ease kind of 3 or less the step adds dt / duration to the progress (one 0.01 s step);
    /// for 4 or more the progress stays and the place is the lerp by it.
    #[test]
    fn update_position_blend_0x006c2580_advances_the_progress_only_below_ease_4() {
        for ease in [0, 1, 2, 3] {
            let mut rig = position_rig(START, TARGET, 0.25, 2.0, ease);
            rig.update_blends(0.01);
            assert_eq!(position_progress(&rig), Some(0.25 + 0.01 / 2.0), "ease {ease}");
        }
        for ease in [4, 5, 9] {
            let mut rig = position_rig(START, TARGET, 0.25, 2.0, ease);
            rig.update_blends(0.01);
            assert_eq!(position_progress(&rig), Some(0.25), "ease {ease}");
            assert_eq!(rig.blended[..3], [2.0, 1.0, 4.0], "ease {ease}");
        }
    }

    /// 0x006C25B0..0x006C25C5: a progress of 1 or more, 1 itself included, puts the blended place on the target and the record
    /// goes; just below 1 it stays.
    #[test]
    fn update_position_blend_0x006c2580_ends_on_the_target_at_progress_1_or_more() {
        // 0.5 + 0.01 / 0.02 is exactly 1.
        let mut rig = position_rig(START, TARGET, 0.5, 0.02, 0);
        rig.update_blends(0.01);
        assert_eq!((rig.blended, rig.place), (TARGET, TARGET));
        assert_eq!(position_progress(&rig), None);
        assert!(!rig.is_position_blending());

        for progress in [1.0, 3.0] {
            let mut rig = position_rig(START, TARGET, progress, 2.0, 4);
            rig.update_blends(0.01);
            assert_eq!(rig.blended, TARGET, "{progress}");
            assert_eq!(position_progress(&rig), None, "{progress}");
        }

        let mut rig = position_rig(START, TARGET, 0.999, 2.0, 4);
        rig.update_blends(0.01);
        assert_eq!(position_progress(&rig), Some(0.999));
        assert_ne!(rig.blended, TARGET);
    }

    /// 0x006C2649..0x006C2669: below 1 the blended place is `Vector3::Lerp` (0x005B0DB0) of the record's start and target, each
    /// lane (1 - t) a + t b in floats, and the blend goes on.
    #[test]
    fn update_position_blend_0x006c2580_below_1_lerps_start_to_target() {
        let mut rig = position_rig(START, TARGET, 0.5, 2.0, 4);
        rig.update_blends(0.01);
        assert_eq!(rig.blended[..3], [3.0, 0.0, 5.0]);
        assert_eq!(rig.place, rig.blended);
        assert!(rig.is_position_blending());
        // The form is (1 - t) a + t b, not a + (b - a) t.
        let (a, b, t) = (-19.5_f32, -19.75_f32, 0.3_f32);
        let mut rig = position_rig([a, 0.0, 0.0, 0.0], [b, 0.0, 0.0, 0.0], t, 2.0, 4);
        rig.update_blends(0.01);
        assert_eq!(rig.blended[0], (1.0 - t) * a + t * b);
        // The start is the record's, not the rig's place as it moves.
        let mut rig = position_rig(START, TARGET, 0.5, 2.0, 4);
        rig.place = [100.0, 100.0, 100.0, 0.0];
        rig.update_blends(0.01);
        assert_eq!(rig.blended[..3], [3.0, 0.0, 5.0]);
    }

    /// 0x006C25DA..0x006C2642: the advanced progress is eased by the record's kind: 1 the sine table (0x004EDF40), 2 the mean
    /// of the table and p, 3 twice (table(p / 2 + 0.5) - 0.5), any other p itself.
    #[test]
    fn update_position_blend_0x006c2580_eases_the_progress_by_its_kind() {
        let p: f32 = 0.25 + 0.01 / 2.0;
        let half = sine_ease_lookup(p * 0.5 + 0.5);
        for (ease, e) in [
            (0, p),
            (1, sine_ease_lookup(p)),
            (2, p * 0.5 + sine_ease_lookup(p) * 0.5),
            (3, (half - 0.5) + (half - 0.5)),
        ] {
            let mut rig = position_rig([0.0; 4], [1.0, 0.0, 0.0, 0.0], 0.25, 2.0, ease);
            rig.update_blends(0.01);
            assert_eq!(rig.blended[0], (1.0 - e) * 0.0 + e * 1.0, "ease {ease}");
            assert!(rig.is_position_blending());
        }
    }

    /// 0x006C25BD: a NaN progress (a NaN duration) is not 1 or more, so the blend goes on and its record stays; there is no
    /// check of the duration, and a duration of 0 makes the progress infinite (dt / 0), which ends it on the target.
    #[test]
    fn update_position_blend_0x006c2580_nan_goes_on_and_duration_0_ends() {
        let mut rig = position_rig(START, TARGET, 0.0, f32::NAN, 0);
        rig.update_blends(0.1);
        assert!(position_progress(&rig).unwrap().is_nan());
        assert!(rig.is_position_blending());

        let mut rig = position_rig(START, TARGET, 0.0, 0.0, 0);
        rig.update_blends(0.01);
        assert_eq!(rig.blended, TARGET);
        assert!(!rig.is_position_blending());
    }

    /// A rig holding one rotation blend (kind 1, key 0), filled by hand, its orientation the start.
    fn rotation_rig(from: Quat, to: Quat, rate: f32, angle: f32, progress: f32, in_seconds: bool) -> CameraRig {
        CameraRig {
            orientation: from,
            behaviours: vec![Behaviour {
                kind: ROTATION_BLEND,
                key: POSITION_KEY,
                data: Data::Rotation {
                    to,
                    from,
                    rate,
                    angle,
                    progress,
                    in_seconds,
                },
            }],
            ..CameraRig::default()
        }
    }

    /// The rotation blend's progress (+0x88), none when the record is gone.
    fn rotation_progress(rig: &CameraRig) -> Option<f32> {
        rig.has_behaviour(ROTATION_BLEND, POSITION_KEY).then(|| rotation(rig).4)
    }

    /// 0x006C26E0..0x006C271D: a rate of 0 ends the blend on the end orientation at once, whatever the progress; a NaN rate
    /// is not 0 and goes on to the step.
    #[test]
    fn update_rotation_blend_0x006c2680_with_rate_0_ends_on_the_end() {
        let (from, to) = (Quat::from_rotation_z(0.2), Quat::from_rotation_z(1.2));
        for in_seconds in [true, false] {
            let mut rig = rotation_rig(from, to, 0.0, 30.0, 0.3, in_seconds);
            rig.update_blends(0.01);
            assert_eq!(rig.orientation, to);
            assert_eq!(rotation_progress(&rig), None);
        }
        let mut rig = rotation_rig(from, to, f32::NAN, 30.0, 0.3, true);
        rig.update_blends(0.01);
        assert!(rotation_progress(&rig).unwrap().is_nan());
    }

    /// 0x006C2729: in seconds (+0x90 nonzero) the step adds dt / rate to the progress.
    #[test]
    fn update_rotation_blend_0x006c2680_in_seconds_steps_by_dt_over_rate() {
        let (from, to) = (Quat::from_rotation_z(0.0), Quat::from_rotation_z(1.0));
        let mut rig = rotation_rig(from, to, 2.0, 50.0, 0.25, true);
        rig.update_blends(0.01);
        let p: f32 = 0.25 + 0.01 / 2.0;
        assert_eq!(rotation_progress(&rig), Some(p));
        assert_eq!(rig.orientation, from.slerp(to, sine_ease_lookup(p)));
    }

    /// 0x006C272F..0x006C2733: in degrees a second (+0x90 zero) the step adds rate x dt / angle to the progress.
    #[test]
    fn update_rotation_blend_0x006c2680_in_degrees_steps_by_rate_dt_over_angle() {
        let (from, to) = (Quat::from_rotation_z(0.0), Quat::from_rotation_z(1.0));
        let mut rig = rotation_rig(from, to, 30.0, 60.0, 0.25, false);
        rig.update_blends(0.01);
        let p: f32 = 0.25 + 30.0 * 0.01 / 60.0;
        assert_eq!(rotation_progress(&rig), Some(p));
        assert_eq!(rig.orientation, from.slerp(to, sine_ease_lookup(p)));
    }

    /// 0x006C274B..0x006C2754: a progress of 1 or more after the step, 1 itself included, ends the blend on the end
    /// orientation; below 1 it goes on.
    #[test]
    fn update_rotation_blend_0x006c2680_ends_at_progress_1_or_more() {
        let (from, to) = (Quat::from_rotation_z(0.0), Quat::from_rotation_z(1.0));
        // 0.5 + 0.01 / 0.02 is exactly 1.
        let mut rig = rotation_rig(from, to, 0.02, 0.0, 0.5, true);
        rig.update_blends(0.01);
        assert_eq!(rig.orientation, to);
        assert_eq!(rotation_progress(&rig), None);

        let mut rig = rotation_rig(from, to, 2.0, 0.0, 1.5, true);
        rig.update_blends(0.01);
        assert_eq!(rig.orientation, to);
        assert_eq!(rotation_progress(&rig), None);

        let mut rig = rotation_rig(from, to, 2.0, 0.0, 0.9, true);
        rig.update_blends(0.01);
        assert_eq!(rotation_progress(&rig), Some(0.9 + 0.01 / 2.0));
        assert_ne!(rig.orientation, to);
    }

    /// 0x006C2756..0x006C27A0: below 1 the orientation is `Quaternion::Slerp` (0x004CBC10) from the record's start (+0x70) to
    /// its end (+0x60) by the sine table (0x004EDF40) of the progress, never the progress itself, and from the record's start
    /// rather than the rig's present orientation.
    #[test]
    fn update_rotation_blend_0x006c2680_slerps_by_the_sine_table() {
        let (from, to) = (Quat::from_rotation_z(0.0), Quat::from_rotation_z(1.0));
        let mut rig = rotation_rig(from, to, 2.0, 0.0, 0.25, true);
        rig.orientation = Quat::from_rotation_z(-2.0);
        rig.update_blends(0.01);
        let p: f32 = 0.25 + 0.01 / 2.0;
        assert_eq!(rig.orientation, from.slerp(to, sine_ease_lookup(p)));
        assert_ne!(rig.orientation, from.slerp(to, p));
        assert!(rig.has_behaviour(ROTATION_BLEND, POSITION_KEY));
    }

    /// 0x006C2754: a NaN progress is not 1 or more, so the blend goes on and its record stays: from a NaN rate, or in degrees
    /// a second from an angle of 0 with no time passing (rate x 0 / 0).
    #[test]
    fn update_rotation_blend_0x006c2680_a_nan_progress_does_not_end_the_blend() {
        let (from, to) = (Quat::from_rotation_z(0.0), Quat::from_rotation_z(1.0));
        let mut rig = rotation_rig(from, to, f32::NAN, 0.0, 0.0, true);
        rig.update_blends(0.01);
        assert!(rotation_progress(&rig).unwrap().is_nan());

        let mut rig = rotation_rig(from, to, 10.0, 0.0, 0.0, false);
        rig.update_blends(0.0);
        assert!(rotation_progress(&rig).unwrap().is_nan());
        assert!(rig.has_behaviour(ROTATION_BLEND, POSITION_KEY));
    }

    /// A record of `kind` under `key`, told apart from others by `tag` (a look-at's object).
    fn tagged(kind: u32, key: i32, tag: u32) -> Behaviour {
        Behaviour {
            kind,
            key,
            data: Data::LookAt(LookAt {
                object: tag,
                offset: [0.0; 4],
                focus: [0.0; 4],
            }),
        }
    }

    fn rig_of(records: &[Behaviour]) -> CameraRig {
        CameraRig {
            behaviours: records.to_vec(),
            ..CameraRig::default()
        }
    }

    fn tag_of(found: Option<&Behaviour>) -> Option<u32> {
        found.map(|b| match b.data {
            Data::LookAt(look) => look.object,
            other => panic!("not a tagged record: {other:?}"),
        })
    }

    /// 0x006C2AE2 and 0x006C2B0E: the first argument is the kind (+0), the second the key (+4); the record matching both is
    /// answered, wherever it stands in the list.
    #[test]
    fn find_behaviour_0x006c2a90_answers_the_record_of_that_kind_and_key() {
        let rig = rig_of(&[
            tagged(POSITION_BLEND, POSITION_KEY, 1),
            tagged(LOOK_AT, LOOK_AT_KEY, 2),
            tagged(SCALAR_BLEND, FOV_KEY, 3),
        ]);
        assert_eq!(tag_of(rig.find_behaviour(POSITION_BLEND, POSITION_KEY)), Some(1));
        assert_eq!(tag_of(rig.find_behaviour(LOOK_AT, LOOK_AT_KEY)), Some(2));
        assert_eq!(tag_of(rig.find_behaviour(SCALAR_BLEND, FOV_KEY)), Some(3));
    }

    /// 0x006C2AE5 and 0x006C2B10: a record of the kind under another key, or of the key with another kind, is passed over;
    /// the kind and the key are not taken for each other.
    #[test]
    fn find_behaviour_0x006c2a90_needs_both_the_kind_and_the_key() {
        let rig = rig_of(&[tagged(SCALAR_BLEND, FOV_KEY, 1), tagged(LOOK_AT, 5, 2)]);
        assert_eq!(rig.find_behaviour(SCALAR_BLEND, LOOK_AT_KEY), None);
        assert_eq!(rig.find_behaviour(LOOK_AT, FOV_KEY), None);
        // The kind 5 and key 3 swapped: kind 3 under key 5 is the second record, not the first.
        assert_eq!(tag_of(rig.find_behaviour(FOV_KEY as u32, SCALAR_BLEND as i32)), Some(2));
    }

    /// 0x006C2AA0..0x006C2B15: the walk is from index 0, so of two matching records the first in the list is answered.
    #[test]
    fn find_behaviour_0x006c2a90_answers_the_first_match() {
        let rig = rig_of(&[
            tagged(ORBIT, POSITION_KEY, 1),
            tagged(SCALAR_BLEND, FOV_KEY, 2),
            tagged(SCALAR_BLEND, FOV_KEY, 3),
        ]);
        assert_eq!(tag_of(rig.find_behaviour(SCALAR_BLEND, FOV_KEY)), Some(2));
    }

    /// 0x006C2AA8 and 0x006C2ABB to 0x006C2B4A: an empty list, or a walk past the last record, answers none.
    #[test]
    fn find_behaviour_0x006c2a90_with_no_match_answers_none() {
        assert_eq!(CameraRig::default().find_behaviour(POSITION_BLEND, POSITION_KEY), None);
        let rig = rig_of(&[tagged(POSITION_BLEND, POSITION_KEY, 1)]);
        assert_eq!(rig.find_behaviour(ROTATION_BLEND, POSITION_KEY), None);
    }

    /// The position record `SetPosition` (0x006C45F0) filled: (target, start, progress, duration, ease).
    fn position_record(rig: &CameraRig) -> ([f32; 4], [f32; 4], f32, f32, u32) {
        match rig.find_behaviour(POSITION_BLEND, POSITION_KEY).map(|b| b.data) {
            Some(Data::Position {
                target,
                start,
                progress,
                duration,
                ease,
            }) => (target, start, progress, duration, ease),
            other => panic!("no position blend: {other:?}"),
        }
    }

    /// 0x006C45F9..0x006C4622 to 0x006C4782: with 0 seconds the final place is the given one at once, all four lanes, and no
    /// record is made.
    #[test]
    fn set_position_0x006c45f0_with_0_seconds_sets_the_place_at_once() {
        let mut rig = CameraRig::default();
        rig.set_position([4.0, -5.0, 6.0, 7.0], 0.0, 1);
        assert_eq!(rig.place, [4.0, -5.0, 6.0, 7.0]);
        assert!(rig.behaviours().is_empty());
    }

    /// 0x006C4628..0x006C4664: a move shorter than 1e-6 (the float at 0x00B107FC), measured over x, y and z only, is set at
    /// once whatever the seconds; one of 2e-6 blends; a move in the fourth lane alone is of no length and is set at once.
    #[test]
    fn set_position_0x006c45f0_a_move_under_1e_6_is_set_at_once() {
        let mut rig = CameraRig::default();
        rig.set_position([5e-7, 5e-7, 5e-7, 0.0], 2.0, 0);
        assert_eq!(rig.place, [5e-7, 5e-7, 5e-7, 0.0]);
        assert!(!rig.is_position_blending());

        let mut rig = CameraRig::default();
        rig.set_position([0.0, 0.0, 0.0, 9.0], 2.0, 0);
        assert_eq!(rig.place, [0.0, 0.0, 0.0, 9.0]);
        assert!(!rig.is_position_blending());

        let mut rig = CameraRig::default();
        rig.set_position([0.0, 2e-6, 0.0, 0.0], 2.0, 0);
        assert_eq!(rig.place, [0.0; 4]);
        assert!(rig.is_position_blending());
    }

    /// 0x006C4781: the at-once return leaves the list alone, so a position blend under way stays (with its target), and the
    /// next update carries the place on from the new one towards it.
    #[test]
    fn set_position_0x006c45f0_at_once_keeps_a_blend_under_way() {
        let mut rig = CameraRig::default();
        rig.set_position([10.0, 0.0, 0.0, 0.0], 2.0, 0);
        rig.set_position([-3.0, 0.0, 0.0, 0.0], 0.0, 0);
        assert_eq!(rig.place, [-3.0, 0.0, 0.0, 0.0]);
        assert!(rig.is_position_blending());
        assert_eq!(position_record(&rig).0, [10.0, 0.0, 0.0, 0.0]);
        // A short move with seconds leaves it too.
        rig.set_position([-3.0, 0.0, 0.0, 0.0], 1.0, 0);
        assert_eq!(position_record(&rig).0, [10.0, 0.0, 0.0, 0.0]);
    }

    /// 0x006C466A..0x006C4754: the record (`AddBehaviour(0, 0)` 0x006C4430) has the given place as its target (+0x10), the
    /// rig's final place as its start (+0x20), progress 0 (+0x80), the seconds as its duration (+0x84) and the ease (+0x90).
    #[test]
    fn set_position_0x006c45f0_fills_the_blend_record() {
        let mut rig = CameraRig::default();
        rig.set_position([1.0, 2.0, 3.0, 0.0], 0.0, 0);
        rig.set_position([4.0, 6.0, 3.0, 1.0], 2.5, 3);
        assert_eq!(
            position_record(&rig),
            ([4.0, 6.0, 3.0, 1.0], [1.0, 2.0, 3.0, 0.0], 0.0, 2.5, 3)
        );
    }

    /// 0x006C4670: `AddBehaviour(0, 0)` puts the new blend in the place of the one under way (mask 1 meets mask 1), its start
    /// the final place as it stands, but beside a rotation blend under the same key (mask 2) that stays.
    #[test]
    fn set_position_0x006c45f0_replaces_a_position_blend_and_keeps_a_rotation() {
        let mut rig = CameraRig::default();
        rig.set_orientation(Quat::from_rotation_z(1.0), 2.0, true);
        rig.set_position([10.0, 0.0, 0.0, 0.0], 2.0, 0);
        rig.update_blends(0.01);
        let place = rig.place;
        rig.set_position([0.0, 8.0, 0.0, 0.0], 4.0, 1);
        let kinds: Vec<_> = rig.behaviours().iter().map(|b| (b.kind, b.key)).collect();
        assert_eq!(kinds, [(POSITION_BLEND, POSITION_KEY), (ROTATION_BLEND, POSITION_KEY)]);
        assert_eq!(position_record(&rig), ([0.0, 8.0, 0.0, 0.0], place, 0.0, 4.0, 1));
    }

    /// 0x006C466A..0x006C475A: starting a blend leaves the final place where it was; the move is the blend's.
    #[test]
    fn set_position_0x006c45f0_with_seconds_does_not_move_the_place() {
        let mut rig = CameraRig::default();
        rig.set_position([1.0, 1.0, 1.0, 0.0], 0.0, 0);
        rig.set_position([5.0, 1.0, 1.0, 0.0], 1.0, 0);
        assert_eq!(rig.place, [1.0, 1.0, 1.0, 0.0]);
        assert_eq!(rig.blended, [0.0; 4]);
    }

    /// 0x006C4617 and 0x006C4664: a NaN of seconds is not 0 and a NaN length is not under 1e-6, so each starts a blend.
    #[test]
    fn set_position_0x006c45f0_nan_seconds_or_length_blends() {
        let mut rig = CameraRig::default();
        rig.set_position([1.0, 0.0, 0.0, 0.0], f32::NAN, 0);
        assert!(rig.is_position_blending());
        assert!(position_record(&rig).3.is_nan());
        assert_eq!(rig.place, [0.0; 4]);

        let mut rig = CameraRig::default();
        rig.set_position([f32::NAN, 0.0, 0.0, 0.0], 1.0, 0);
        assert!(rig.is_position_blending());
        assert_eq!(rig.place, [0.0; 4]);
    }

    /// The field of view's scalar record (kind 5, key 3) as (from, to, progress, duration, ease), none when it is gone.
    fn fov_record(rig: &CameraRig) -> Option<(f32, f32, f32, f32, u32)> {
        match rig.find_behaviour(SCALAR_BLEND, FOV_KEY).map(|b| b.data) {
            Some(Data::Scalar {
                from,
                to,
                progress,
                duration,
                ease,
            }) => Some((from, to, progress, duration, ease)),
            None => None,
            other => panic!("not a scalar blend: {other:?}"),
        }
    }

    /// 0x006C4B30..0x006C4B3E: with 0 seconds the field of view (+0xA0) is set at once and the scalar blend removed.
    #[test]
    fn set_fov_0x006c4b20_no_seconds_sets_at_once_and_drops_the_blend() {
        let mut rig = CameraRig::default();
        rig.set_fov(60.0, 0.0, 0);
        rig.set_fov(20.0, 4.0, 1);
        assert!(fov_record(&rig).is_some());
        rig.set_fov(45.0, 0.0, 2);
        assert_eq!(rig.fov, 45.0);
        assert_eq!(fov_record(&rig), None);
    }

    /// 0x006C4B23..0x006C4B2E: -0 compares equal to 0 (C3 alone, odd parity, no jump), so it is at once too.
    #[test]
    fn set_fov_0x006c4b20_negative_zero_seconds_is_at_once() {
        let mut rig = CameraRig::default();
        rig.set_fov(60.0, 0.0, 0);
        rig.set_fov(20.0, 4.0, 1);
        rig.set_fov(35.0, -0.0, 0);
        assert_eq!(rig.fov, 35.0);
        assert_eq!(fov_record(&rig), None);
    }

    /// 0x006C4B3E: `RemoveBehaviour(5, 3)` takes only the field of view's blend; other records stay as they were.
    #[test]
    fn set_fov_0x006c4b20_no_seconds_keeps_the_other_behaviours() {
        let mut rig = CameraRig::default();
        rig.set_position([1.0, 2.0, 3.0, 0.0], 2.0, 0);
        rig.start_look_at(7, [0.0; 4], None);
        rig.set_fov(20.0, 4.0, 1);
        let before: Vec<Behaviour> = rig.behaviours().to_vec();
        rig.set_fov(50.0, 0.0, 0);
        let after: Vec<Behaviour> = before
            .into_iter()
            .filter(|b| !(b.kind == SCALAR_BLEND && b.key == FOV_KEY))
            .collect();
        assert_eq!(rig.behaviours(), after.as_slice());
        assert!(rig.is_position_blending());
        assert!(rig.has_behaviour(LOOK_AT, LOOK_AT_KEY));
    }

    /// 0x006C4B4C..0x006C4C51: with seconds the field of view is left as it is and a scalar record holds the present field of
    /// view as its start (+0x88), `fov` as its end (+0x8c), progress 0 (+0x80), the seconds (+0x84) and the ease (+0x90).
    #[test]
    fn set_fov_0x006c4b20_seconds_start_a_blend_from_the_present_field_of_view() {
        let mut rig = CameraRig::default();
        rig.set_fov(60.0, 0.0, 0);
        rig.set_fov(30.0, 2.5, 3);
        assert_eq!(rig.fov, 60.0);
        assert_eq!(fov_record(&rig), Some((60.0, 30.0, 0.0, 2.5, 3)));
        assert_eq!(rig.behaviours().len(), 1);
    }

    /// 0x006C4B2E: a NaN of seconds compares unordered (C3 and C2, even parity), so the jump to the blend is taken.
    #[test]
    fn set_fov_0x006c4b20_nan_seconds_blends() {
        let mut rig = CameraRig::default();
        rig.set_fov(60.0, 0.0, 0);
        rig.set_fov(30.0, f32::NAN, 0);
        assert_eq!(rig.fov, 60.0);
        let (from, to, progress, duration, ease) = fov_record(&rig).unwrap();
        assert_eq!((from, to, progress, ease), (60.0, 30.0, 0.0, 0));
        assert!(duration.is_nan());
    }

    /// 0x006C4B4C: `AddBehaviour` drops the blend under way (kind 5's mask meets itself), so a second call leaves one record,
    /// starting from where the first had come to, its progress back at 0.
    #[test]
    fn set_fov_0x006c4b20_a_second_blend_replaces_the_first_from_where_it_stands() {
        let mut rig = CameraRig::default();
        rig.set_fov(60.0, 0.0, 0);
        rig.set_fov(30.0, 2.0, 0);
        for _ in 0..50 {
            rig.update_blends(0.01);
        }
        let midway = rig.fov;
        assert!(midway < 60.0 && midway > 30.0, "{midway}");
        rig.set_fov(80.0, 1.0, 2);
        let records = rig
            .behaviours()
            .iter()
            .filter(|b| b.kind == SCALAR_BLEND && b.key == FOV_KEY)
            .count();
        assert_eq!(records, 1);
        assert_eq!(fov_record(&rig), Some((midway, 80.0, 0.0, 1.0, 2)));
    }

    /// The blend `SetFOV` starts, run by `UpdateScalarBlend` (0x006C2220) past its seconds, ends on `fov` with its record gone.
    #[test]
    fn set_fov_0x006c4b20_the_blend_ends_on_the_target() {
        let mut rig = CameraRig::default();
        rig.set_fov(60.0, 0.0, 0);
        rig.set_fov(25.0, 0.5, 2);
        for _ in 0..10 {
            rig.update_blends(0.1);
        }
        assert_eq!(rig.fov, 25.0);
        assert_eq!(fov_record(&rig), None);
    }

    /// The orbit, the pull-in and its release, the look-at and the rig's whole update: rules of one exe function each,
    /// asked at the function that holds them.
    mod orbit_and_pull_in {

        use super::super::*;
        use crate::camera::fixture::{Asked, Stage};
        use crate::camera::{CLOSE_RADIUS, FAR_RADIUS};

        /// Fixture: the orbit's centre, the place its behaviours leave the camera at (10 m from it along +y), the orbit's
        /// one radius (close and far alike, so the zoom does not move the place) and a frame's seconds.
        const CENTRE: Vec3 = Vec3::ZERO;
        const RAW: Vec3 = Vec3::new(0.0, 10.0, 0.0);
        const RADIUS: f32 = 10.0;
        const DT: f32 = 0.1;
        /// Fixture: a substep's seconds under the rig's 0.015, so one update is one substep.
        const SHORT: f32 = 0.01;
        /// Fixture: the close pitch handed to the orbit, which only the pitch blend reads.
        const CLOSE_PITCH: f32 = 1.0;

        fn close_to(a: f32, b: f32) -> bool {
            (a - b).abs() < 1e-5
        }

        fn near_point(a: Vec3, b: Vec3) -> bool {
            (a - b).length() < 1e-5
        }

        fn same_turn(a: Quat, b: Quat) -> bool {
            a.dot(b).abs() > 0.999_999
        }

        fn z_turn(degrees: f32) -> Quat {
            Quat::from_yaw_pitch_roll(degrees, 0.0, 0.0)
        }

        /// A rig as made, with an orbit record about [`CENTRE`]: an update leaves it at [`RADIUS`] along +x.
        fn orbit_rig() -> CameraRig {
            let mut rig = CameraRig::default();
            rig.start_orbit(NO_OBJECT, Vec3::ZERO, RADIUS, RADIUS, CLOSE_PITCH, Some(CENTRE));
            rig
        }

        /// A rig whose orbit is about [`CENTRE`], the behaviours' place and the final place at [`RAW`], looking at the
        /// centre, with a pull and a release speed.
        fn pulled(pull: f32, release: f32) -> CameraRig {
            let mut rig = orbit_rig();
            rig.blended = lanes(RAW);
            rig.place = lanes(RAW);
            rig.orientation = looking_along(CENTRE - RAW);
            rig.pull_in = pull;
            rig.release_speed = release;
            rig
        }

        /// One substep of the orbit record alone.
        fn orbit_step(rig: &mut CameraRig, h: f32) {
            let mut orbit = *rig.orbit().expect("an orbit");
            rig.update_orbit(h, &mut orbit, &Around::nothing());
            *rig.orbit_mut().expect("an orbit") = orbit;
        }

        /// `SetCollisionMode` (0x006C2890) writes the mode; with the clear asked, `ClearPullIn` (0x006C2350) zeroes the
        /// pull and its release speed, and nothing else of the rig changes either way.
        #[test]
        fn set_collision_mode_0x006c2890_clears_the_pull_and_its_release_only_when_asked() {
            let mut rig = pulled(2.0, 5.0);
            rig.set_yaw(1.25);
            let mut kept = rig.clone();
            kept.collision_mode = CollisionMode::Band;
            rig.set_collision_mode(CollisionMode::Band, false);
            assert_eq!(rig, kept);
            let mut cleared = kept.clone();
            cleared.collision_mode = CollisionMode::Close;
            cleared.pull_in = 0.0;
            cleared.release_speed = 0.0;
            rig.set_collision_mode(CollisionMode::Close, true);
            assert_eq!(rig, cleared);
        }

        /// `UpdateOrbit` (0x006C2C20, its end at 0x006C2FAB): the place the behaviours write is the centre plus
        /// `Vector3::FromSpherical` of the radius, the yaw last placed with plus the substep's turn, and the record's
        /// pitch plus its speed's step; the lag's speed after one substep from rest is 60 x the rate x h.
        #[test]
        fn update_orbit_0x006c2c20_places_the_camera_about_the_centre_at_the_lagged_yaw_and_pitch() {
            let centre = Vec3::new(5.0, -2.0, 1.8);
            let mut rig = CameraRig::default();
            rig.set_yaw(0.4);
            rig.set_pitch(1.1);
            rig.start_orbit(NO_OBJECT, Vec3::ZERO, 7.0, 7.0, CLOSE_PITCH, Some(centre));
            rig.update_blends(SHORT);
            assert!(
                near_point(point(rig.blended), centre + from_spherical(7.0, 0.4, 1.1)),
                "{:?}",
                rig.blended
            );
            rig.set_input(false, 1.0, 0.5);
            rig.update_blends(SHORT);
            let (turn, tilt) = (SHORT * (60.0 * 1.0 * SHORT), SHORT * (60.0 * 0.5 * SHORT));
            assert!(close_to(rig.yaw(), 0.4 + turn), "{}", rig.yaw());
            let pitch = rig.orbit().unwrap().pitch;
            assert!(close_to(pitch, 1.1 + tilt), "{pitch}");
            assert!(
                near_point(point(rig.blended), centre + from_spherical(7.0, rig.yaw(), pitch)),
                "{:?}",
                rig.blended
            );
        }

        /// `UpdateOrbit`'s trail (0x006C2F2E..0x006C2FAB): while the trail is on, the yaw is not the one last placed with
        /// but the azimuth of the camera's last place about the centre, plus the substep's turn. A countdown that runs
        /// out in a frame's first substep gives it from that substep; one that runs out in the second measures the place
        /// the first substep wrote, which is at the yaw last placed with.
        #[test]
        fn update_orbit_0x006c2c20_the_trails_yaw_is_the_azimuth_of_the_last_place_about_the_centre() {
            /// Fixture: the yaw the camera was last placed with, the camera's last place and the creature's new centre.
            const PLACED_YAW: f32 = 0.7;
            const LAST_PLACE: Vec3 = Vec3::new(-3.0, 0.0, 5.0);
            const NEW_CENTRE: Vec3 = Vec3::new(1.0, 2.0, 1.8);
            let run = |trail: Trail, yaw_rate: f32, dt: f32| {
                let mut rig = CameraRig::default();
                rig.set_yaw(PLACED_YAW);
                rig.start_orbit(NO_OBJECT, Vec3::ZERO, 3.0, 3.0, CLOSE_PITCH, Some(NEW_CENTRE));
                rig.place = lanes(LAST_PLACE);
                rig.trail = trail;
                rig.set_input(false, yaw_rate, 0.0);
                rig.update_blends(dt);
                rig.yaw()
            };
            let azimuth = (LAST_PLACE.y - NEW_CENTRE.y).atan2(LAST_PLACE.x - NEW_CENTRE.x);
            let on = Trail {
                following: true,
                wait: -1.0,
            };
            let counting = |wait: f32| Trail { following: false, wait };
            // A frame of 0.02 s is two substeps, 0.015 s and the rest.
            for (name, trail, yaw) in [
                ("on", on, azimuth),
                ("on in the first substep", counting(0.01), azimuth),
                ("on only in the second substep", counting(0.016), PLACED_YAW),
                ("off", Trail::default(), PLACED_YAW),
            ] {
                let got = run(trail, 0.0, 0.02);
                assert!(close_to(got, yaw), "{name}: {got} against {yaw}");
            }
            // The substep's turn is added: one substep from rest turns by 60 x the rate x h x h.
            let turned = run(on, 1.0, SHORT);
            assert!(close_to(turned, azimuth + 60.0 * SHORT * SHORT), "{turned}");
        }

        /// `UpdateOrbit`'s countdown (0x006C2F46..0x006C2F76): a countdown not negative falls by each substep's seconds,
        /// and the substep it passes below 0 in turns the trail on; a negative one does not run.
        #[test]
        fn update_orbit_0x006c2c20_the_trail_counts_down_in_the_substeps() {
            let after = |wait: f32| {
                let mut rig = orbit_rig();
                rig.trail.wait = wait;
                rig.update_blends(0.02);
                rig.trail
            };
            let out = after(0.016);
            assert!(out.following && out.wait < 0.0, "{out:?}");
            let short = after(0.03);
            assert!(!short.following && close_to(short.wait, 0.01), "{short:?}");
            assert_eq!(after(-1.0), Trail::default());
            let zero = after(0.0);
            assert!(zero.following && zero.wait < 0.0, "{zero:?}");
        }

        /// `UpdateOrbit` (0x006C2CE8..0x006C2D2A) holds the pitch to the rig's limits in each substep, the lag's speed
        /// running on: a pitch at the top with a speed upward stays there for the first substep and comes down by the
        /// later ones alone.
        #[test]
        fn update_orbit_0x006c2c20_clamps_the_pitch_in_each_substep() {
            /// Fixture: the rig's pitch limits, radians.
            const LOW: f32 = 0.5;
            const TOP: f32 = 2.6;
            let mut rig = CameraRig::default();
            rig.set_pitch_limits(LOW, TOP);
            rig.set_pitch(TOP);
            rig.start_orbit(NO_OBJECT, Vec3::ZERO, RADIUS, RADIUS, CLOSE_PITCH, Some(CENTRE));
            rig.orbit_mut().unwrap().pitch_speed = 2.0;
            rig.set_input(false, 0.0, -1.0);
            rig.update_blends(0.04);
            let (mut speed, mut pitch) = (2.0_f32, TOP);
            for h in substeps(0.04) {
                speed += (-60.0 - 20.0 * speed) * h;
                pitch = (pitch + speed * h).min(TOP);
            }
            let orbit = rig.orbit().unwrap();
            assert!((orbit.pitch - pitch).abs() < 1e-6, "{} {pitch}", orbit.pitch);
            assert!(close_to(orbit.pitch_speed, speed));
            // The first substep's 0.0075 upward is held at the top; the two after come down.
            assert!(pitch < TOP - 0.005, "{pitch}");
        }

        /// `UpdateOrbit`'s zoom ease (0x006C2DA0..0x006C2E2B), on the rig's 0 to 1: within 1e-6 of the record's target
        /// the zoom is the target and the speed 0; else the speed is min(speed + 20 x gap x h, 2) and the zoom moves by
        /// min(speed x h, gap) toward the target, so never past it.
        #[test]
        fn update_orbit_0x006c2c20_eases_the_zoom_to_its_target() {
            /// Fixture: a target under 1e-6 from a zoom of 0.5.
            const WITHIN: f32 = 0.5 + 5e-7;
            let eased = |zoom: f32, speed: f32, target: f32| {
                let mut rig = orbit_rig();
                rig.zoom = zoom;
                let orbit = rig.orbit_mut().unwrap();
                orbit.zoom_target = target;
                orbit.zoom_speed = speed;
                orbit_step(&mut rig, SHORT);
                (rig.zoom, rig.orbit().unwrap().zoom_speed)
            };
            assert_eq!(eased(0.5, 1.5, WITHIN), (WITHIN, 0.0), "within the least gap");
            let (zoom, speed) = eased(1.0, 0.0, 0.0);
            assert!(
                (speed - 20.0 * SHORT).abs() < 1e-6 && (zoom - (1.0 - 20.0 * SHORT * SHORT)).abs() < 1e-6,
                "from rest: {zoom} {speed}"
            );
            let (zoom, speed) = eased(1.0, 1.95, 0.0);
            assert_eq!(speed, ZOOM_EASE_MAX, "the top speed");
            assert!((zoom - (1.0 - ZOOM_EASE_MAX * SHORT)).abs() < 1e-6, "{zoom}");
            let (zoom, _) = eased(0.0, ZOOM_EASE_MAX, 0.005);
            assert!((zoom - 0.005).abs() < 1e-7, "never past the target: {zoom}");
            assert_eq!((ZOOM_EASE_GAIN, ZOOM_EASE_MAX), (20.0, 2.0));
        }

        /// `CameraRig::Update` (0x006C4C60) runs the orbit in each substep, so the zoom ease's speed is carried from one
        /// substep to the next within a frame.
        #[test]
        fn camera_rig_update_0x006c4c60_the_zoom_ease_runs_in_the_substeps() {
            let mut rig = orbit_rig();
            rig.set_zoom(1.0);
            rig.update_blends(0.02);
            let (mut zoom, mut speed) = (0.0_f32, 0.0_f32);
            for h in substeps(0.02) {
                let gap = 1.0 - zoom;
                speed = (speed + h * 20.0 * gap).min(2.0);
                zoom += (speed * h).min(gap);
            }
            let got = (rig.zoom(), rig.orbit().unwrap().zoom_speed);
            assert!(
                (got.0 - zoom).abs() < 1e-6 && (got.1 - speed).abs() < 1e-6,
                "{got:?} against {zoom} {speed}"
            );
        }

        /// `CameraRig::Update` (0x006C4C60, the store at 0x006C4C9E) starts the place the behaviours write from the final
        /// one, the pull included: the trail's yaw is measured from where the camera was, not from where the orbit had
        /// put it before the pull.
        #[test]
        fn camera_rig_update_0x006c4c60_the_trail_swings_about_the_cameras_last_place() {
            /// Fixture: the pull, and the centre the creature has walked to.
            const PULL: f32 = 4.0;
            const WALKED_TO: Vec3 = Vec3::new(3.0, 3.0, 0.0);
            let mut rig = orbit_rig();
            rig.pull_in = PULL;
            rig.set_release_allowed(false);
            rig.update_blends(SHORT);
            let (last, unpulled) = (point(rig.place), point(rig.blended));
            assert!(near_point(last, Vec3::new(RADIUS - PULL, 0.0, 0.0)), "{last:?}");
            rig.trail = Trail {
                following: true,
                wait: -1.0,
            };
            rig.set_orbit(Vec3::ZERO, RADIUS, RADIUS, CLOSE_PITCH, WALKED_TO);
            rig.update_blends(SHORT);
            let about = |from: Vec3| (from.y - WALKED_TO.y).atan2(from.x - WALKED_TO.x);
            assert!(close_to(rig.yaw(), about(last)), "{}", rig.yaw());
            assert!(!close_to(rig.yaw(), about(unpulled)));
        }

        /// `CameraRig::Update` (0x006C4C82) caps the frame's seconds at the manager's step (0x00C038F4, the float
        /// 0x3E199999, 0.14999999 s) before anything else: a 5 s frame lets the pull out, and grows the release's
        /// speed, by that step only, which is eleven substeps, the last of no length (its quotient by the substep is
        /// 10 in the x87's single precision under D3D9).
        #[test]
        fn camera_rig_update_0x006c4c60_caps_the_step_at_the_managers() {
            let run = |dt: f32| {
                let mut rig = orbit_rig();
                rig.pull_in = 5.0;
                rig.release_speed = 4.0;
                rig.update_blends(dt);
                (rig.pull_in, rig.release_speed)
            };
            let (pull, release) = run(5.0);
            assert!(close_to(pull, 5.0 - 4.0 * MANAGER_STEP), "{pull}");
            assert!(close_to(release, 4.0 + RELEASE_GAIN * MANAGER_STEP), "{release}");
            assert_eq!(run(5.0), run(MANAGER_STEP));
            assert_eq!(MANAGER_STEP.to_bits(), 0x3E19_9999);
            assert_eq!(substeps(MANAGER_STEP).count(), 11);
        }

        /// The constructor (0x006C3E80) takes the pitch's limits from `s_defaultLimits` (0x00B107EC): the maximum is
        /// the float 0x4047F1DC and the minimum 0x3C8EFA2E, by their bits.
        #[test]
        fn camera_rig_0x006c3e80_takes_the_default_limits_bits() {
            let rig = CameraRig::default();
            assert_eq!(rig.pitch_max.to_bits(), 0x4047_F1DC);
            assert_eq!(rig.pitch_min.to_bits(), 0x3C8E_FA2E);
        }

        /// `CameraRig::Update` (0x006C4E2F..0x006C4E6A): the final place is the place the behaviours wrote plus the pull
        /// along `GetOrbitDirection` (0x006C31F0), the unit way from that place to the orbit's centre, +x where the way
        /// has no length (`Vector3::Normalized` 0x00451A30); it is set before the release lets the pull out. With no pull
        /// it is the behaviours' place itself.
        #[test]
        fn camera_rig_update_0x006c4c60_places_the_camera_by_the_pull_toward_the_centre() {
            let mut rig = orbit_rig();
            rig.pull_in = 2.0;
            rig.release_speed = 5.0;
            rig.update_blends(DT);
            let raw = point(rig.blended);
            let way = (CENTRE - raw).normalized();
            assert!(near_point(point(rig.place), raw + way * 2.0), "{:?}", rig.place);
            assert!(near_point(point(rig.place), Vec3::new(RADIUS - 2.0, 0.0, 0.0)));
            assert!(
                close_to(rig.pull_in, 2.0 - 5.0 * DT),
                "the release ran after the place was set"
            );
            // An orbit of no radius leaves the camera on its centre: the pull then runs along +x.
            let on_centre = Vec3::new(5.0, 6.0, 7.0);
            let mut rig = CameraRig::default();
            rig.start_orbit(NO_OBJECT, Vec3::ZERO, 0.0, 0.0, CLOSE_PITCH, Some(on_centre));
            rig.pull_in = 1.0;
            rig.set_release_allowed(false);
            rig.update_blends(DT);
            assert!(
                near_point(point(rig.place), on_centre + Vec3::new(1.0, 0.0, 0.0)),
                "{:?}",
                rig.place
            );
            // No orbit and no pull.
            let mut rig = CameraRig::default();
            rig.set_position([1.0, 2.0, 3.0, 0.0], 1.0, 0);
            rig.update_blends(0.05);
            assert_eq!(rig.place, rig.blended);
        }

        /// `CameraRig::Update`'s order in the close view (0x006C4DF5 `UpdatePullIn`, then the final place, then
        /// 0x006C4E86 `ReleasePullIn`): the pull-in sweeps from the centre to the behaviours' place first, and the
        /// release sweeps after it from the camera's new final place.
        #[test]
        fn camera_rig_update_0x006c4c60_the_release_sweeps_from_the_new_place() {
            let stage = Stage::with_scene();
            let mut rig = orbit_rig();
            rig.set_collision_mode(CollisionMode::Close, false);
            rig.pull_in = 2.0;
            rig.release_speed = 5.0;
            rig.update_around(DT, &stage.around());
            let asked = stage.asked();
            assert_eq!(asked.len(), 2, "{asked:?}");
            let Asked::Sweep { from, to, .. } = asked[0] else {
                panic!("{asked:?}");
            };
            assert_eq!((from, to), (CENTRE, point(rig.blended)), "the pull-in first");
            let Asked::Sweep { from, .. } = asked[1] else {
                panic!("{asked:?}");
            };
            assert_eq!(from, point(rig.place), "then the release, from the final place");
        }

        /// `CameraRig::Update` (0x006C4E8B..0x006C4E97) zeroes the frame's yaw and pitch rates at its end: a rate is
        /// spent in the frame it was handed in, and the next frame's lag only dies away.
        #[test]
        fn camera_rig_update_0x006c4c60_zeroes_the_input_rates() {
            let mut rig = orbit_rig();
            rig.set_input(false, 1.0, 0.5);
            rig.update_blends(SHORT);
            assert_eq!((rig.yaw_rate, rig.pitch_rate), (0.0, 0.0));
            let speed = rig.orbit().unwrap().yaw_speed;
            assert!(close_to(speed, 60.0 * SHORT), "{speed}");
            rig.update_blends(SHORT);
            let after = rig.orbit().unwrap().yaw_speed;
            assert!(close_to(after, speed - 20.0 * speed * SHORT), "{after}");
        }

        /// `CameraRig::Update`'s switch on the collision mode (0x006C4DE9..0x006C4E06): mode 1 sweeps the pull-in's
        /// capsule, mode 3 asks the tactical view's sphere, modes 0 and 2 ask the scene nothing.
        #[test]
        fn camera_rig_update_0x006c4c60_runs_the_collision_of_its_mode() {
            for (mode, sweeps, spheres) in [
                (CollisionMode::Close, 1, 0),
                (CollisionMode::Tactical, 0, 1),
                (CollisionMode::Band, 0, 0),
                (CollisionMode::Off, 0, 0),
            ] {
                let stage = Stage::with_scene();
                let mut rig = orbit_rig();
                rig.set_collision_mode(mode, false);
                rig.update_around(DT, &stage.around());
                let asked = stage.asked();
                let swept = asked.iter().filter(|a| matches!(a, Asked::Sweep { .. })).count();
                let sphered = asked.iter().filter(|a| matches!(a, Asked::Sphere { .. })).count();
                assert_eq!(
                    (swept, sphered, asked.len()),
                    (sweeps, spheres, sweeps + spheres),
                    "{mode:?}"
                );
            }
            assert_eq!(
                [
                    CollisionMode::Off as i32,
                    CollisionMode::Close as i32,
                    CollisionMode::Band as i32,
                    CollisionMode::Tactical as i32
                ],
                [0, 1, 2, 3]
            );
        }

        /// `UpdateTacticalCollision` (0x006C3180), mode 3's: a 0.25 m sphere under 0x1024 at the place the behaviours
        /// wrote; where it meets the level the update answers that the controller is to be flagged
        /// (`FlagControllerBlocked` 0x006C2930), and a clear place, a world with no scene or another mode answer no.
        #[test]
        fn update_tactical_collision_0x006c3180_flags_a_place_in_the_level() {
            let frame = |mode: CollisionMode, stage: &Stage| {
                let mut rig = orbit_rig();
                rig.set_collision_mode(mode, false);
                let blocked = rig.update_around(DT, &stage.around());
                (blocked, point(rig.blended))
            };
            let mut solid = Stage::with_scene();
            solid.scene_mut().sphere_blocked_from = Some(0.0);
            let (blocked, raw) = frame(CollisionMode::Tactical, &solid);
            assert!(blocked);
            assert_eq!(
                solid.asked(),
                vec![Asked::Sphere {
                    at: raw,
                    radius: PULL_RADIUS,
                    mask: PULL_MASK
                }]
            );
            assert!(!frame(CollisionMode::Tactical, &Stage::with_scene()).0, "a clear place");
            assert!(!frame(CollisionMode::Tactical, &Stage::default()).0, "no scene");
            let mut rooms = Stage::with_scene();
            rooms.scene_mut().sphere_blocked_from = Some(0.0);
            assert!(!frame(CollisionMode::Off, &rooms).0, "mode 0 asks nothing");
            assert!(rooms.asked().is_empty());
        }

        /// `CameraRig::Update`'s dispatch (0x006C4CE0..0x006C4DD0): in one update each record steps by its own kind, and
        /// a kind with no updater stays in the list and does nothing.
        #[test]
        fn camera_rig_update_0x006c4c60_dispatches_each_record_by_its_kind() {
            /// Fixture: a kind past the six the rig has, and a key of its own.
            const NO_SUCH_KIND: u32 = 6;
            const ITS_KEY: i32 = 9;
            let mut rig = CameraRig::default();
            rig.update_blends(0.0);
            assert!(rig.behaviours().is_empty());
            rig.add_behaviour(NO_SUCH_KIND, ITS_KEY);
            let before = rig.clone();
            rig.update_blends(DT);
            assert_eq!(rig.behaviours(), before.behaviours());
            assert_eq!(
                (rig.place, rig.orientation, rig.fov),
                (before.place, before.orientation, before.fov)
            );
            rig.release_all_behaviours();
            let focus = [-10.0, 0.0, 0.0, 0.0];
            rig.set_position([1.0, 0.0, 0.0, 0.0], 1.0, 0);
            rig.set_orientation(z_turn(90.0), 1.0, true);
            rig.set_fov(30.0, 1.0, 0);
            rig.start_look_at(5, [0.0; 4], Some(focus));
            assert_eq!(rig.behaviours().len(), 4);
            rig.update_blends(DT);
            // A tenth of each blend's second has gone.
            assert!(close_to(rig.place[0], 0.1), "{}", rig.place[0]);
            assert!((rig.fov - 57.0).abs() < 1e-4, "{}", rig.fov);
            let turned = rig.behaviours().iter().find_map(|b| match b.data {
                Data::Rotation { progress, .. } => Some(progress),
                _ => None,
            });
            assert!(turned.is_some_and(|progress| close_to(progress, 0.1)), "{turned:?}");
            // The look-at, later in the list, has the last word on the orientation.
            let aim = Vec3::new(focus[0] - rig.blended[0], 0.0, 0.0);
            assert!(same_turn(rig.orientation, looking_along(aim)), "{:?}", rig.orientation);
            assert_eq!(rig.behaviours().len(), 4);
        }

        /// `CameraRig::Update` (0x006C4D9B..0x006C4DC6) takes a record that ends out of the list and goes on with the
        /// ones after it, which still run every substep: the seven substeps of 0.1 s sum to a tenth of a second's blend.
        #[test]
        fn camera_rig_update_0x006c4c60_removes_a_finished_record_and_goes_on() {
            let mut rig = CameraRig::default();
            rig.set_position([1.0, 0.0, 0.0, 0.0], 0.001, 0);
            rig.set_fov(30.0, 1.0, 0);
            rig.update_blends(DT);
            assert!(!rig.is_position_blending());
            assert_eq!(rig.place[0], 1.0);
            assert!((rig.fov - 57.0).abs() < 1e-4, "{}", rig.fov);
        }

        /// `ReleasePullIn` (0x006C35A0): a pull above 1e-6 lets out by min(speed, 15) x dt, never under 0, and the speed
        /// grows by 10 a second, 30 times that in mode 2 alone; a let-out that changes nothing still grows the speed.
        #[test]
        fn release_pull_in_0x006c35a0_lets_the_pull_out_and_grows_the_speed_by_its_mode() {
            use CollisionMode::{Band, Close, Off, Tactical};
            for (name, pull, speed, mode, out, grown) in [
                ("by the speed", 2.0, 5.0, Close, 2.0 - 5.0 * DT, 5.0 + RELEASE_GAIN * DT),
                (
                    "by the top speed at most",
                    2.0,
                    100.0,
                    Close,
                    2.0 - RELEASE_MAX * DT,
                    100.0 + RELEASE_GAIN * DT,
                ),
                ("never under 0", 1.0, 50.0, Close, 0.0, 50.0 + RELEASE_GAIN * DT),
                ("mode 3", 2.0, 5.0, Tactical, 2.0 - 5.0 * DT, 5.0 + RELEASE_GAIN * DT),
                ("mode 0", 2.0, 5.0, Off, 2.0 - 5.0 * DT, 5.0 + RELEASE_GAIN * DT),
                (
                    "mode 2",
                    2.0,
                    5.0,
                    Band,
                    2.0 - 5.0 * DT,
                    5.0 + RELEASE_BAND * RELEASE_GAIN * DT,
                ),
                ("from rest", 2.0, 0.0, Close, 2.0, RELEASE_GAIN * DT),
            ] {
                let mut rig = pulled(pull, speed);
                rig.set_collision_mode(mode, false);
                rig.release_pull_in(DT, &Around::nothing());
                assert!(
                    close_to(rig.pull_in, out) && close_to(rig.release_speed, grown),
                    "{name}: {} {}",
                    rig.pull_in,
                    rig.release_speed
                );
            }
            assert_eq!((RELEASE_MAX, RELEASE_GAIN, RELEASE_BAND), (15.0, 10.0, 30.0));
        }

        /// `ReleasePullIn`'s sweep (0x006C3618..0x006C3660), mode 1's alone and only where the let-out changes the pull:
        /// a 0.25 m capsule under 0x1024 from the final place to the behaviours' place plus the way times the let-out
        /// pull; a hit zeroes the speed and keeps the pull.
        #[test]
        fn release_pull_in_0x006c35a0_sweeps_the_way_out_in_the_close_view() {
            let way = (CENTRE - RAW).normalized();
            let released = |mode: CollisionMode, speed: f32, solid: bool| {
                let mut stage = Stage::with_scene();
                stage.scene_mut().sweep = solid.then_some(RAW);
                let mut rig = pulled(2.0, speed);
                rig.place = lanes(RAW + way * 2.0);
                rig.set_collision_mode(mode, false);
                rig.release_pull_in(DT, &stage.around());
                (rig.pull_in, rig.release_speed, stage.asked())
            };
            let (pull, _, asked) = released(CollisionMode::Close, 5.0, false);
            assert!(close_to(pull, 2.0 - 5.0 * DT));
            assert_eq!(asked.len(), 1);
            let Asked::Sweep { from, to, radius, mask } = asked[0] else {
                panic!("{asked:?}");
            };
            assert_eq!((from, radius, mask), (RAW + way * 2.0, PULL_RADIUS, PULL_MASK));
            assert!(near_point(to, RAW + way * (2.0 - 5.0 * DT)), "{to:?}");
            let (pull, speed, _) = released(CollisionMode::Close, 5.0, true);
            assert_eq!((pull, speed), (2.0, 0.0), "a hit holds the pull");
            for mode in [CollisionMode::Band, CollisionMode::Tactical, CollisionMode::Off] {
                let (pull, _, asked) = released(mode, 5.0, true);
                assert!(asked.is_empty() && close_to(pull, 2.0 - 5.0 * DT), "{mode:?}");
            }
            let (pull, speed, asked) = released(CollisionMode::Close, 0.0, true);
            assert!(asked.is_empty(), "a let-out of nothing sweeps nothing");
            assert!(pull == 2.0 && close_to(speed, RELEASE_GAIN * DT));
        }

        /// `ReleasePullIn` (0x006C35A0): nothing moves while the release is not allowed (+0x3C, 0x006C35AC); a pull at or
        /// under 1e-6 is cleared with its speed (`ClearPullIn` 0x006C2350).
        #[test]
        fn release_pull_in_0x006c35a0_is_held_by_the_controller_and_clears_a_pull_of_nothing() {
            let mut rig = pulled(2.0, 5.0);
            rig.set_collision_mode(CollisionMode::Close, false);
            rig.set_release_allowed(false);
            let stage = Stage::with_scene();
            rig.release_pull_in(DT, &stage.around());
            assert_eq!((rig.pull_in, rig.release_speed), (2.0, 5.0));
            assert!(stage.asked().is_empty());
            for pull in [PULL_EPSILON, 1e-7, 0.0] {
                let mut rig = pulled(pull, 5.0);
                rig.release_pull_in(DT, &Around::nothing());
                assert_eq!((rig.pull_in, rig.release_speed), (0.0, 0.0), "pull {pull}");
            }
        }

        /// The scene's side of a hit handed to `ApplyPullInHit` with [`CENTRE`] as the orbit's centre.
        fn apply_hit(rig: &mut CameraRig, stage: &Stage, hit: Vec3, dt: f32) {
            rig.apply_pull_in_hit(hit, CENTRE, dt, stage.scene.as_ref().expect("a stage with a scene"));
        }

        /// `ApplyPullInHit` (0x006C32C0): the pull wanted is the distance from the behaviours' place to the hit, at most
        /// the distance to the centre less 0.25, never under 0; a want at, under or within 1e-6 of the pull is taken at
        /// once.
        #[test]
        fn apply_pull_in_hit_0x006c32c0_wants_the_hits_distance_capped_short_of_the_centre() {
            let stage = Stage::with_scene();
            for (name, raw, hit, pull, want) in [
                ("the hit's distance", RAW, Vec3::new(0.0, 7.0, 0.0), 9.9, 3.0),
                (
                    "short of the centre",
                    RAW,
                    Vec3::new(0.0, -5.0, 0.0),
                    12.0,
                    10.0 - PULL_RADIUS,
                ),
                (
                    "never under 0",
                    Vec3::new(0.0, 0.1, 0.0),
                    Vec3::new(0.0, 0.05, 0.0),
                    0.5,
                    0.0,
                ),
                ("a pull further in", RAW, Vec3::new(0.0, 7.0, 0.0), 5.0, 3.0),
                ("a pull on the want", RAW, Vec3::new(0.0, 7.0, 0.0), 3.0, 3.0),
                (
                    "a pull within the least gap",
                    RAW,
                    Vec3::new(0.0, 7.0, 0.0),
                    2.999_999_5,
                    3.0,
                ),
            ] {
                let mut rig = pulled(pull, 0.0);
                rig.blended = lanes(raw);
                rig.place = lanes(raw);
                apply_hit(&mut rig, &stage, hit, SHORT);
                assert_eq!(rig.pull_in, want, "{name}");
            }
            assert!(stage.asked().is_empty(), "no ray where the want is taken at once");
        }

        /// `ApplyPullInHit`'s back-move test (0x006C33F5..0x006C3478): where taking the want would move the camera from
        /// its final place against the way it looks, nothing changes; a move along the look, or one of under 1e-6
        /// squared, goes on (here to the 15 m/s approach, the release's speed zeroed).
        #[test]
        fn apply_pull_in_hit_0x006c32c0_a_move_back_against_the_look_changes_nothing() {
            let stage = Stage::with_scene();
            let hit = Vec3::new(0.0, 7.0, 0.0);
            for (name, place, pull, release) in [
                ("behind the camera", Vec3::new(0.0, 5.0, 0.0), 1.0, 7.0),
                ("ahead of it", Vec3::new(0.0, 8.0, 0.0), 1.0 + PULL_IN * DT, 0.0),
                (
                    "no move to speak of",
                    Vec3::new(0.0, 6.9995, 0.0),
                    1.0 + PULL_IN * DT,
                    0.0,
                ),
            ] {
                let mut rig = pulled(1.0, 7.0);
                rig.place = lanes(place);
                apply_hit(&mut rig, &stage, hit, DT);
                assert_eq!((rig.pull_in, rig.release_speed), (pull, release), "{name}");
            }
        }

        /// `ApplyPullInHit`'s ray (0x006C3574, `World::IsRayClear` 0x00648DA0): asked once, under 0x1024, from the
        /// behaviours' place moved toward the centre by the pull as just eased to the centre; and every path that sets
        /// the pull zeroes the release's speed.
        #[test]
        fn apply_pull_in_hit_0x006c32c0_asks_the_ray_from_the_eased_place_and_zeroes_the_release() {
            let stage = Stage::with_scene();
            let hit = Vec3::new(0.0, 7.0, 0.0);
            let mut rig = pulled(0.0, 7.0);
            apply_hit(&mut rig, &stage, hit, DT);
            assert_eq!((rig.pull_in, rig.release_speed), (PULL_IN * DT, 0.0));
            let asked = stage.asked();
            assert_eq!(asked.len(), 1, "{asked:?}");
            let Asked::Ray { from, to, mask } = asked[0] else {
                panic!("{asked:?}");
            };
            assert!(near_point(from, Vec3::new(0.0, RAW.y - PULL_IN * DT, 0.0)), "{from:?}");
            assert_eq!((to, mask), (CENTRE, PULL_MASK));
            assert_eq!(PULL_IN, 15.0);
            for (pull, blocked) in [(0.0, true), (5.0, false)] {
                let mut stage = Stage::with_scene();
                stage.scene_mut().ray_blocked = blocked;
                let mut rig = pulled(pull, 7.0);
                apply_hit(&mut rig, &stage, hit, DT);
                assert_eq!(
                    (rig.pull_in, rig.release_speed),
                    (3.0, 0.0),
                    "from {pull}, blocked {blocked}"
                );
            }
        }

        /// `UpdatePullIn` (0x006C3710): one capsule of 0.25 m under 0x1024 swept from the orbit's centre
        /// (`GetBehaviourCentre` 0x006C2950) to the place the behaviours wrote (`World::SweepCapsuleNearest` 0x006490B0);
        /// a sweep that touches nothing, or a world with no scene, leaves the pull and its speed.
        #[test]
        fn update_pull_in_0x006c3710_sweeps_from_the_centre_to_the_place() {
            let stage = Stage::with_scene();
            let mut rig = pulled(2.0, 7.0);
            rig.update_pull_in(DT, &stage.around());
            assert_eq!(
                stage.asked(),
                vec![Asked::Sweep {
                    from: CENTRE,
                    to: RAW,
                    radius: PULL_RADIUS,
                    mask: PULL_MASK
                }]
            );
            assert_eq!((rig.pull_in, rig.release_speed), (2.0, 7.0));
            rig.update_pull_in(DT, &Around::nothing());
            assert_eq!((rig.pull_in, rig.release_speed), (2.0, 7.0));
            assert_eq!((PULL_RADIUS, PULL_MASK), (0.25, 0x1024));
        }

        /// `IsSphereClear` (0x006C28B0): one sphere at the place given under 0x1024, of 0.25 m or, wide, ten times that
        /// (10.0 at 0x00C038F0); clear where it meets nothing (`World::OverlapSphereNearest` 0x006493E0), and in a world
        /// with no scene.
        #[test]
        fn is_sphere_clear_0x006c28b0_asks_a_quarter_metre_sphere_or_ten_times_it_under_0x1024() {
            let at = Vec3::new(1.0, 2.0, 20.0);
            for (wide, radius) in [(false, 0.25), (true, 2.5)] {
                let stage = Stage::with_scene();
                assert!(CameraRig::is_sphere_clear(&stage.around(), at, wide));
                assert_eq!(
                    stage.asked(),
                    vec![Asked::Sphere {
                        at,
                        radius,
                        mask: 0x1024
                    }]
                );
                let mut solid = Stage::with_scene();
                solid.scene_mut().sphere_blocked_from = Some(0.0);
                assert!(!CameraRig::is_sphere_clear(&solid.around(), at, wide));
                assert!(CameraRig::is_sphere_clear(&Around::nothing(), at, wide));
            }
        }

        /// `GetBehaviourCentre` (0x006C2950) and `GetOrbitCentre` (0x006C31A0): the orbited object's place where its id
        /// finds one, else the record's focus; plus the pivot's offset. With no orbit record, the zero vector.
        #[test]
        fn get_behaviour_centre_0x006c2950_is_the_object_or_the_focus_plus_the_offset() {
            /// Fixture: an object's id and its place.
            const OBJECT: u32 = 7;
            const OBJECT_AT: [f32; 4] = [10.0, 0.0, 0.0, 0.0];
            let (focus, offset) = (Vec3::new(3.0, -4.0, 2.0), Vec3::new(0.0, 0.0, 1.5));
            let mut rig = CameraRig::default();
            assert_eq!(rig.orbit_centre(&Around::nothing()), Vec3::ZERO);
            rig.start_orbit(OBJECT, offset, CLOSE_RADIUS, FAR_RADIUS, CLOSE_PITCH, Some(focus));
            assert_eq!(rig.orbit_centre(&Around::nothing()), focus + offset);
            let found = Around {
                scene: None,
                find: &|id| (id == OBJECT).then_some(OBJECT_AT),
                cutscene_view: None,
            };
            assert_eq!(rig.orbit_centre(&found), point(OBJECT_AT) + offset);
        }

        /// `GetOrbitPlace` (0x006C3270): the centre plus `OrbitFarOffset` (0x006C29D0), the far radius at the measured
        /// yaw and the pitch kept: the same place whatever the zoom, and not moved by the player's tilt, which changes
        /// the orbit record's live pitch alone.
        #[test]
        fn get_orbit_place_0x006c3270_is_at_the_far_radius_and_the_pitch_kept() {
            let centre = Vec3::new(1.0, 2.0, 3.0);
            let rig_at = |zoom: f32| {
                let mut rig = CameraRig::default();
                rig.set_yaw(0.3);
                rig.set_pitch(1.0);
                rig.start_orbit(
                    NO_OBJECT,
                    Vec3::ZERO,
                    CLOSE_RADIUS,
                    FAR_RADIUS,
                    CLOSE_PITCH,
                    Some(centre),
                );
                rig.zoom = zoom;
                rig
            };
            let far = centre + from_spherical(FAR_RADIUS, 0.3, 1.0);
            for zoom in [1.0, 0.5, 0.0] {
                let place = rig_at(zoom).orbit_place(&Around::nothing());
                assert!(near_point(place, far), "zoom {zoom}: {place:?}");
            }
            let mut rig = rig_at(1.0);
            for _ in 0..10 {
                rig.set_input(false, 0.0, 0.5);
                rig.update_blends(SHORT);
            }
            assert!(rig.orbit().unwrap().pitch > 1.01, "the tilt moved the live pitch");
            let place = rig.orbit_place(&Around::nothing());
            assert!((place - far).length() < 1e-4, "{place:?}");
            assert_eq!(FAR_RADIUS, 20.0);
        }

        /// `SetPitch` (0x006C2BC0) writes the orbit record's live pitch, the rig's measured pitch and the pitch kept
        /// (+0x50), which is the far pitch `GetOrbitPlace` (0x006C3270) reads; with no orbit record, the rig's two alone.
        #[test]
        fn set_pitch_0x006c2bc0_sets_the_live_the_measured_and_the_kept_pitch() {
            let centre = Vec3::new(5.0, 6.0, 0.0);
            let mut rig = CameraRig::default();
            rig.set_pitch(0.4);
            assert_eq!((rig.measured_pitch(), rig.pitch_kept), (0.4, 0.4));
            rig.set_yaw(1.2);
            rig.start_orbit(
                NO_OBJECT,
                Vec3::ZERO,
                CLOSE_RADIUS,
                FAR_RADIUS,
                CLOSE_PITCH,
                Some(centre),
            );
            rig.set_pitch(0.9);
            assert_eq!(
                (rig.orbit().unwrap().pitch, rig.measured_pitch(), rig.pitch_kept),
                (0.9, 0.9, 0.9)
            );
            let place = rig.orbit_place(&Around::nothing());
            assert!(
                near_point(place, centre + from_spherical(FAR_RADIUS, 1.2, 0.9)),
                "{place:?}"
            );
        }

        /// Fixture: a camera shake effect of a second with its own floats.
        fn shake_effect(seconds: f32, floats: &[f32]) -> crate::game::effects::EffectData {
            crate::game::effects::EffectData {
                duration_ms: (seconds * crate::ai::ai_slice::MS_PER_SECOND) as i32,
                script: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
                    floats: floats.to_vec(),
                    ..crate::game::data_arrays::Lists::default()
                }),
                ..Default::default()
            }
        }

        /// `CCObject::ApplyCameraShake` (0x00695FE0): a float the effect has not is 0.0 (`CDataArrays::GetFloat`
        /// 0x00A5A250, the `FLDZ` at 0x00A5A279), so a shake of fewer than four floats has zero for the rest.
        #[test]
        fn apply_camera_shake_0x00695fe0_a_missing_float_is_0() {
            let (mut one, mut expected) = (CameraShake::default(), CameraShake::default());
            assert!(one.apply_camera_shake(&shake_effect(1.0, &[2.0])));
            assert!(expected.start([2.0, 0.0], [0.0, 0.0], 1.0));
            assert_eq!(one, expected);
            let (mut none, mut zeros) = (CameraShake::default(), CameraShake::default());
            assert!(none.apply_camera_shake(&shake_effect(1.0, &[])));
            assert!(zeros.start([0.0, 0.0], [0.0, 0.0], 1.0));
            assert_eq!(none, zeros);
        }

        /// `CCObject::ApplyCameraShake` (0x00695FE0) answers `CameraRig::StartShake` (0x006C2390): refused, and nothing
        /// changed, while a shake runs; taken once it is over.
        #[test]
        fn apply_camera_shake_0x00695fe0_is_refused_while_a_shake_runs() {
            let mut shake = CameraShake::default();
            assert!(shake.apply_camera_shake(&shake_effect(0.5, &[1.0, 1.0, 1.0, 1.0])));
            shake.update(DT);
            let before = shake;
            assert!(!shake.apply_camera_shake(&shake_effect(2.0, &[7.0, 7.0, 7.0, 7.0])));
            assert_eq!(shake, before);
            for _ in 0..5 {
                shake.update(DT);
            }
            assert!(!shake.running());
            assert!(shake.apply_camera_shake(&shake_effect(2.0, &[7.0, 7.0, 7.0, 7.0])));
            assert!(shake.running());
        }

        /// `CameraRig::StartShake` (0x006C2390) writes the frequencies, the amplitudes, the length and the time, not the
        /// offset (+0x20): a shake taken after another starts with that one's last offset until its first update.
        #[test]
        fn a_start_leaves_the_offset_as_it_was() {
            let mut shake = CameraShake::default();
            assert!(shake.start([0.0, 0.0], [0.0, 1.0], 0.2));
            shake.update(DT);
            shake.update(DT);
            let last = shake.offset();
            assert!(!shake.running());
            assert!((last.y - 0.5).abs() < 1e-6, "{last:?}");
            assert!(shake.start([3.0, 3.0], [5.0, 5.0], 1.0));
            assert_eq!(shake.offset(), last);
        }

        /// The rig's update with no scene and no cutscene, the look-at finding objects by `find`.
        fn update_finding(rig: &mut CameraRig, dt: f32, find: &dyn Fn(u32) -> Option<[f32; 4]>) {
            rig.update_around(
                dt,
                &Around {
                    scene: None,
                    find,
                    cutscene_view: None,
                },
            );
        }

        /// `UpdateLookAt` (0x006C3010, the turn at 0x006C309E): the rig is turned to look from the place the behaviours
        /// wrote to the object's place plus the record's offset (yaw the bearing, pitch the elevation, no roll), and the
        /// record stays. An object at -x is a quarter turn about z; one straight above is pitched a quarter turn.
        #[test]
        fn camera_rig_update_look_at_0x006c3010_turns_the_rig_to_the_object() {
            /// Fixture: the object looked at.
            const OBJECT: u32 = 5;
            let mut rig = CameraRig::default();
            rig.start_look_at(OBJECT, [0.0; 4], None);
            update_finding(&mut rig, SHORT, &|id| (id == OBJECT).then_some([-10.0, 0.0, 0.0, 0.0]));
            assert!(same_turn(rig.orientation, z_turn(90.0)), "{:?}", rig.orientation);
            update_finding(&mut rig, SHORT, &|id| (id == OBJECT).then_some([0.0, 0.0, 10.0, 0.0]));
            assert!(
                same_turn(rig.orientation, Quat::from_yaw_pitch_roll(0.0, 90.0, 0.0)),
                "{:?}",
                rig.orientation
            );
            assert!(rig.has_look_at());
            // The offset is added to the object's place.
            rig.start_look_at(OBJECT, [-10.0, 0.0, -10.0, 0.0], None);
            update_finding(&mut rig, SHORT, &|id| (id == OBJECT).then_some([0.0, 0.0, 10.0, 0.0]));
            assert!(same_turn(rig.orientation, z_turn(90.0)), "{:?}", rig.orientation);
        }

        /// `UpdateLookAt` (0x006C3027): an id that finds no object looks at the record's focus; a way of no length looks
        /// along +x (`Vector3::Normalized` 0x00451A30), a quarter turn back from the +y an unturned rig looks along.
        #[test]
        fn camera_rig_update_look_at_0x006c3010_without_an_object_uses_the_focus() {
            let mut rig = CameraRig::default();
            rig.start_look_at(5, [0.0; 4], Some([0.0, -10.0, 0.0, 0.0]));
            rig.update_blends(SHORT);
            assert!(same_turn(rig.orientation, z_turn(180.0)), "{:?}", rig.orientation);
            rig.start_look_at(5, [0.0; 4], Some([0.0; 4]));
            rig.update_blends(SHORT);
            assert!(same_turn(rig.orientation, z_turn(-90.0)), "{:?}", rig.orientation);
        }

        /// `UpdateLookAt` (0x006C3010) aims from the place the behaviours wrote in this substep (the position's record,
        /// key 0, steps before the look-at, key 1), not from the final place of the frame before.
        #[test]
        fn camera_rig_update_look_at_0x006c3010_aims_from_the_blended_place() {
            let mut rig = CameraRig::default();
            rig.set_position([20.0, 0.0, 0.0, 0.0], SHORT, 0);
            rig.start_look_at(NO_OBJECT, [0.0; 4], Some([10.0, 0.0, 0.0, 0.0]));
            rig.update_blends(SHORT);
            // From (20, 0, 0) the focus is at -x; from the origin it would be at +x.
            assert_eq!(rig.blended, [20.0, 0.0, 0.0, 0.0]);
            assert!(same_turn(rig.orientation, z_turn(90.0)), "{:?}", rig.orientation);
        }

        /// `CameraRig::FindObject` (0x006C2850, called at 0x006C3027 of `UpdateLookAt`) through the world
        /// (`CClientExoApp::GetGameObjectById` 0x005D5840 and its virtual +0x18, [`crate::world::World::object`], as
        /// the camera's frame finds them): a look-at finds an object by its id, and an area is not an object, so the
        /// record's focus is looked at.
        #[test]
        fn camera_rig_update_look_at_0x006c3010_aims_at_an_object_of_the_world() {
            use crate::world::World;
            use crate::world::state::object::ObjectType;
            let mut world = World::default();
            let area = world.add(ObjectType::Area, "area", "", 0, Vec3::ZERO);
            let object = world.add(ObjectType::Placeable, "plc", "plc_x", area, Vec3::new(-10.0, 0.0, 0.0));
            let find = |id: u32| world.object(id).and(world.place(id)).map(|o| lanes(o.position));
            let mut rig = CameraRig::default();
            rig.start_look_at(object, [0.0; 4], Some([0.0, 10.0, 0.0, 0.0]));
            update_finding(&mut rig, SHORT, &find);
            assert!(same_turn(rig.orientation, z_turn(90.0)), "{:?}", rig.orientation);
            rig.start_look_at(area, [0.0; 4], Some([0.0, 10.0, 0.0, 0.0]));
            update_finding(&mut rig, SHORT, &find);
            assert!(same_turn(rig.orientation, z_turn(0.0)), "{:?}", rig.orientation);
        }
    }
}
