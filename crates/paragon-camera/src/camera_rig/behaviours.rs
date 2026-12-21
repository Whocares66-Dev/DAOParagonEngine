//! Behaviour records, collision modes, and [`CameraRig`] behaviour list management.

use super::{Around, CameraRig};
use paragon_math::math::{Quat, Vec3};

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

/// The look-at record's data (`StartLookAt` 0x006C4A00): the object looked at (-1 for none), the offset added to it and
/// the focus point used when there is no object.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LookAt {
    pub object: u32,
    pub offset: [f32; 4],
    pub focus: [f32; 4],
}

/// The orbit record's data (`StartOrbit` 0x006C4790, refreshed by `SetOrbit` 0x006C30D0): the object orbited (-1 from
/// the explore controller: the focus point, +0x90 and +0x50), the pivot's offset from it (+0x10), the close and far
/// radii (+0x40, +0x30) and the close pitch (+0x48) of the two blends, the live pitch from straight above (+0x38), the
/// lag's yaw and pitch speeds (+0x80, +0x84), and the zoom the rig's eases toward with the ease's speed (+0x88, +0x8C).
/// The record's yaw at the start (+0x34) is written by the exe and read by nothing, so it is not kept.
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
    /// +0x60 the end, +0x70 the start, +0x80 the rate (seconds, or degrees a second), +0x84 the angle to cover, +0x88
    /// the progress, +0x90 whether the rate is seconds (nonzero) or degrees a second (0).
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
}

/// One behaviour record: its kind and key (+0 and +4) and its data.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Behaviour {
    pub kind: u32,
    pub key: i32,
    pub data: Data,
}

/// The rig's collision mode (+0x30, written by `SetCollisionMode` 0x006C2890), which `CameraRig::Update` (0x006C4C60)
/// runs the pull-in by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_reflect::Reflect)]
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

/// `Vector3::Lerp` (0x006C2663): (1 - t) a + t b in floats, each lane.
pub(super) fn lerp4(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    std::array::from_fn(|i| (1.0 - t) * a[i] + t * b[i])
}

pub(super) fn point(place: [f32; 4]) -> Vec3 {
    Vec3::new(place[0], place[1], place[2])
}

pub(super) fn lanes(point: Vec3) -> [f32; 4] {
    [point.x, point.y, point.z, 0.0]
}

/// The orientation `UpdateLookAt` (0x006C3010) gives a camera looking along `way`: yaw its bearing, pitch its
/// elevation, no roll, normalized (0x006C309E); a way of no length looks along +x (`Vector3::Normalized`).
pub fn looking_along(way: Vec3) -> Quat {
    let unit = way.normalized();
    Quat::from_yaw_pitch_roll(unit.to_angle(), unit.elevation(), 0.0).normalize()
}

/// `CameraRig::GetBehaviourCentre` (0x006C2950): the orbited object's place if its id finds one, else the record's
/// focus; plus the pivot's offset.
pub(super) fn centre_of(orbit: &Orbit, around: &Around) -> Vec3 {
    (around.find)(orbit.object).map_or(orbit.focus, point) + orbit.pivot_offset
}

impl CameraRig {
    pub fn behaviours(&self) -> &[Behaviour] {
        &self.behaviours
    }

    /// `AddBehaviour` (0x006C4430): a new record of `kind` under `key`, in the list sorted by key. The scan goes along
    /// the list: at the first record of the same key, a record whose kind excludes the new one (the masks) is dropped,
    /// and the new one is put before it; at the first record of a greater key the new one goes before that; past them
    /// all it goes last. Answers the record's index. A kind past 5 has no mask and excludes nothing (the exe reads past
    /// its table).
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
                    self.behaviours[index] = fresh;
                } else {
                    self.behaviours.insert(index, fresh);
                }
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

    /// `RemoveBehaviour` (0x006C3960): the records of that kind and key. The exe's loop steps past the record after a
    /// removal (its index is not held back), so of two such records in a row the second stays.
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

    /// `HasOrbit` (0x006C3260).
    pub fn has_orbit(&self) -> bool {
        self.has_behaviour(ORBIT, POSITION_KEY)
    }

    /// `HasLookAt` (0x006C3250).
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

    pub(super) fn orbit_mut(&mut self) -> Option<&mut Orbit> {
        self.behaviours.iter_mut().find_map(|b| match &mut b.data {
            Data::Orbit(orbit) if b.kind == ORBIT && b.key == POSITION_KEY => Some(orbit),
            _ => None,
        })
    }

    /// `StartOrbit` (0x006C4790): with no object and no focus the orbit is removed; else its record (kind 2, key 0) is
    /// made anew, taking the rig's measured pitch as its pitch and the rig's zoom as the zoom it eases toward, its
    /// speeds 0; the rig's far radius is `far`, the pitch kept the measured one, and the yaw the camera is placed with
    /// the measured one.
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

    /// Single-pass steady-state refresh of both orbit and look-at records for [`crate::CameraController`].
    /// Returns `true` if both records exist (and were refreshed in place), or `false` if either is absent so the
    /// caller can start them anew.
    pub(crate) fn refresh_orbit_and_look_at(
        &mut self,
        pivot_offset: Vec3,
        close: f32,
        far: f32,
        close_pitch: f32,
        focus: Vec3,
    ) -> bool {
        let mut orbit_index = None;
        let mut look_index = None;
        for (i, b) in self.behaviours.iter().enumerate() {
            if orbit_index.is_none() && b.kind == ORBIT && b.key == POSITION_KEY {
                orbit_index = Some(i);
            } else if look_index.is_none() && b.kind == LOOK_AT && b.key == LOOK_AT_KEY {
                look_index = Some(i);
            }
            if orbit_index.is_some() && look_index.is_some() {
                break;
            }
        }
        let (Some(orbit_index), Some(look_index)) = (orbit_index, look_index) else {
            return false;
        };
        if let Data::Orbit(orbit) = &mut self.behaviours[orbit_index].data {
            orbit.pivot_offset = pivot_offset;
            orbit.close = close;
            orbit.far = far;
            orbit.close_pitch = close_pitch;
            orbit.focus = focus;
        }
        self.far_radius = far;
        if let Data::LookAt(look) = &mut self.behaviours[look_index].data {
            look.offset = lanes(pivot_offset);
            look.focus = lanes(focus);
        }
        true
    }

    /// `StartLookAt` (0x006C4A00): with no object (-1) and no focus the look-at is removed; else its record (kind 3,
    /// key 1) is made with the object and the offset, and the focus if one is given. The record is a new one
    /// (`AddBehaviour` drops the look-at it replaces), so with no focus it is the zero
    /// `CameraRigBehaviour::CameraRigBehaviour` (0x006C23F0) left.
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

    /// `SetFOV` (0x006C4B20): at once with no seconds (and the blend is removed), else a scalar blend (kind 5, key 3)
    /// from the present field of view to `fov` over `seconds` by ease kind `ease`.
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

    /// `SetPosition` (0x006C45F0): at once (the final place) with no seconds or a move shorter than 1e-6 m (x, y, z),
    /// else a position blend (kind 0, key 0) from the present final place to `to` over `seconds` by ease kind `ease`.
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

    /// Part of `GameModeCutscene::MarkFinished` (0x00691F40), its calls on the rig in its order: the final place, the
    /// orientation and the field of view the rig holds, each set again at once (`SetPosition` 0x00691FA3 with 0
    /// seconds, `SetOrientation` 0x00691FB8 with rate 0, `SetFOV` 0x00691FD2 with 0 seconds), so no blend runs on.
    pub fn hold_pose(&mut self) {
        let (place, orientation, fov) = (self.place, self.orientation, self.fov);
        self.set_position(place, 0.0, 0);
        self.set_orientation(orientation, 0.0, false);
        self.set_fov(fov, 0.0, 0);
    }

    /// `SetOrientation` (0x006C4EC0): a rotation blend (kind 1, key 0) from the present orientation to `to`. `rate` is
    /// seconds when `in_seconds`, else degrees a second over the angle between them (acos of the dot of the two, times
    /// 57.29582: the exe's measure). With a rate of 0 the camera is turned at once: the rig is updated by 0 seconds,
    /// which ends the blend.
    ///
    /// That update is `CameraRig::Update(0)` whole in the exe; here it asks nothing of the scene ([`Around::nothing`]),
    /// the callers being the modes that set no collision (the dialogue, the cutscene, the picker, the fly camera, the
    /// paperdoll).
    pub fn set_orientation(&mut self, to: Quat, rate: f32, in_seconds: bool) {
        let at = self.add_behaviour(ROTATION_BLEND, POSITION_KEY);
        let from = self.orientation;
        let angle = if rate == 0.0 || in_seconds {
            0.0
        } else {
            f64::from(self.orientation.dot(to).min(1.0)).acos() as f32 * paragon_math::math::angle::DEGREES_PER_RADIAN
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
}
