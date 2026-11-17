//! The scene camera's behaviour list and its timed blends (`CameraRig`, DAOLib dev/CAMERA.md "The scene camera's behaviours"):
//! a place, an orientation and a field of view that go to a new value over seconds by an ease, as the exe's records do.
//!
//! The rig keeps a list of behaviours sorted by key, one record each (`AddBehaviour` 0x006C4430, `FindBehaviour` 0x006C2A90,
//! `HasBehaviour` 0x006C29F0, `RemoveBehaviour` 0x006C3960, `ReleaseAllBehaviours` 0x006C3D60). Three kinds are timed blends
//! that this module runs: the position blend (kind 0, key 0, `UpdatePositionBlend` 0x006C2580), the rotation blend (kind 1,
//! key 0, `UpdateRotationBlend` 0x006C2680) and the scalar blend (kind 5, key 3, the field of view, `UpdateScalarBlend`
//! 0x006C2220). The orbit (2), the look-at (3) and the cutscene camera (4) are the records the explore camera (camera.rs) and
//! the cutscene player run themselves; here they are only kept in the list, with the look-at's data ([`LookAt`], `StartLookAt`
//! 0x006C4A00). `CameraRigBehaviour::CameraRigBehaviour` 0x006C23F0 zeroes a record, the rotations' w at 1 (the unit quaternion).
//!
//! The ease kinds of a blend (the record's mode word, +0x90): 1 is [`sine_ease_lookup`] of the progress p, 2 is the mean of it
//! and p, 3 is 2 (table(p / 2 + 0.5) - 0.5), anything else is linear. A kind of 4 or more also leaves the progress where it
//! is, unadvanced, which only a caller that sets it by hand uses (the three blends' first step is `p += dt / duration` only
//! below 4). Every caller read in the exe that places the camera for the dialogue (`PlaceDialogueCamera` 0x0068D4B0), a
//! cutscene's end (`GameModeCutscene::Leave` 0x00692450), the party picker (`SetStageCamera` 0x007672C0), the explore
//! camera's field of view (`UpdateFieldOfView` 0x0076F120) and the free camera passes 0 seconds, so the camera is set at once;
//! the timed ones are the paperdoll's (`GUIPaperdoll` 0x007B2430, 0x007B38A0, 0x007B4BB0).

use crate::math::Quat;
use crate::math::Vec3;

/// The sine ease's table size less one: the table has 1001 entries (0x00AF16A8).
const TABLE_STEPS: usize = 1000;

/// `Math::SineEaseLookup` (0x004EDF40): the table entry at `trunc(t x 1000)`, clamped to 0..=1000 (a negative t is entry 0,
/// above 1 is entry 1000). The exe's table is 1001 floats of (1 - cos(pi i / 1000)) / 2, computed here rather than copied: it
/// agrees with the exe's to 3e-8 at most (read from 0x00AF16A8: 21 of the 1001 differ in the last bit or, near 0, by up to 31
/// ulps of a value under 1e-4; no float formula was found that gives the table's bits). That is 3e-8 of a blend's way, no
/// picture, script or state shows it, so the closed form stands. The float to int conversion is the exe's (0x004EDF4E
/// `CVTTSS2SI`): a NaN or a value past the int range is the indefinite 0x80000000, a negative index, which is entry 0
/// (0x004EDF59).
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

/// Which kinds exclude each other under one key (the table at 0x00B107D0, indexed by kind): a new record whose mask meets the
/// mask of the one already under its key takes that one's place.
const KIND_MASKS: [u32; 6] = [1, 2, 3, 2, 7, 4];

/// The key of the position and rotation blends, the look-at, and the field of view's scalar blend.
pub const POSITION_KEY: i32 = 0;
pub const LOOK_AT_KEY: i32 = 1;
pub const FOV_KEY: i32 = 3;

/// The look-at record's data (`StartLookAt` 0x006C4A00): the object looked at (-1 for none), the offset added to it and the
/// focus point used when there is no object.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LookAt {
    pub object: u32,
    pub offset: [f32; 4],
    pub focus: [f32; 4],
}

/// What a record holds besides its kind and key.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Data {
    /// A record whose updater is run elsewhere (the orbit, the cutscene camera), or not filled yet.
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
}

/// One behaviour record: its kind and key (+0 and +4) and its data.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Behaviour {
    pub kind: u32,
    pub key: i32,
    pub data: Data,
}

/// The rig's place and look: the final place (+0x70), the place the blends write (+0x80), the orientation (+0x90, a unit
/// quaternion) and the vertical field of view (+0xA0, degrees as the game keeps it), with the list of behaviours.
#[derive(Clone, Debug, PartialEq)]
pub struct Rig {
    pub place: [f32; 4],
    pub blended: [f32; 4],
    pub orientation: Quat,
    pub fov: f32,
    behaviours: Vec<Behaviour>,
}

impl Default for Rig {
    fn default() -> Self {
        Self {
            place: [0.0; 4],
            blended: [0.0; 4],
            orientation: Quat::IDENTITY,
            fov: 0.0,
            behaviours: Vec::new(),
        }
    }
}

/// `Vector3::Lerp` (0x006C2663): (1 - t) a + t b in floats, each lane.
fn lerp4(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    std::array::from_fn(|i| (1.0 - t) * a[i] + t * b[i])
}

impl Rig {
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
    /// (its index is not held back), so of two such records in a row the second stays; with one record per kind and key,
    /// which `add_behaviour` keeps for the kinds that exclude themselves, that is no difference.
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

    /// `IsPositionBlending` (0x006C3240): a position blend (kind 0, key 0) is in the list.
    pub fn is_position_blending(&self) -> bool {
        self.has_behaviour(POSITION_BLEND, POSITION_KEY)
    }

    /// `StartLookAt` (0x006C4A00): with no object (-1) and no focus the look-at is removed; else its record (kind 3, key 1)
    /// is made with the object and the offset, and the focus if one is given. The record is a new one (`AddBehaviour` drops
    /// the look-at it replaces), so with no focus it is the zero `CameraRigBehaviour::CameraRigBehaviour` (0x006C23F0) left.
    pub fn start_look_at(&mut self, object: u32, offset: [f32; 4], focus: Option<[f32; 4]>) {
        if object == u32::MAX && focus.is_none() {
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

    /// `SetOrientation` (0x006C4EC0): a rotation blend (kind 1, key 0) from the present orientation to `to`. `rate` is seconds
    /// when `in_seconds`, else degrees a second over the angle between them (acos of the dot of the two, times 57.29582: the
    /// exe's measure). With a rate of 0 the camera is turned at once (the rig is updated by 0 seconds, which ends the blend).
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

    /// The blends' share of `CameraRig::Update` (0x006C4C60): the blended place starts each frame as the last final place; `dt`
    /// is capped at 0.15, and each blend runs in steps of at most 0.015 s (at least one, as camera.rs counts them), the records
    /// that answer true (their blend is over) taken out of the list. The orbit, look-at and cutscene camera records are left
    /// to their own updaters, and the pull-in that moves the final place from the blended one is camera.rs's.
    pub fn update_blends(&mut self, dt: f32) {
        self.update(dt, &|_| None);
    }

    /// [`Self::update`] with the world's objects as the look-at finds them: `CameraRig::FindObject` (0x006C2850, called at
    /// 0x006C3027 of `UpdateLookAt` 0x006C3010) takes `CClientExoApp::GetGameObjectById` (0x005D5840) and its virtual +0x18
    /// (the object itself, none for the module, an area or the party: [`World::object`]), and the look-at reads that
    /// object's place (+0x120, [`crate::world::state::object::Object::position`]; the fourth lane is not used by the aim).
    pub fn update_in_world(&mut self, dt: f32, world: &crate::world::World) {
        self.update(dt, &|id| {
            world.object(id).map(|o| {
                let Vec3 { x, y, z } = o.position;
                [x, y, z, 0.0]
            })
        });
    }

    /// [`Self::update_blends`] with the places of the objects a look-at can be on (`FindObject` 0x006C2850, the place at +0x120
    /// of the object): `find` answers an object's place by its id, or none when it is not there.
    pub fn update(&mut self, dt: f32, find: &dyn Fn(u32) -> Option<[f32; 4]>) {
        use crate::camera::{MANAGER_STEP, substeps};
        let dt = dt.min(MANAGER_STEP);
        self.blended = self.place;
        for step in substeps(dt) {
            let mut index = 0;
            while index < self.behaviours.len() {
                if self.step_blend(index, step, find) {
                    self.behaviours.remove(index);
                } else {
                    index += 1;
                }
            }
        }
        // Where no pull-in works the final place is the blended one (0x006C4E1F: + the pull-in's distance along a direction).
        self.place = self.blended;
    }

    /// One record's step: whether it is over.
    fn step_blend(&mut self, index: usize, dt: f32, find: &dyn Fn(u32) -> Option<[f32; 4]>) -> bool {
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
                // 0x006C3010 (the step's length unused): the unit direction from the rig's blended place to the object's
                // place (else the record's focus) plus the offset, (1, 0, 0) when it is of no length (`normalized`), turns the
                // rig: yaw its bearing, pitch its elevation, no roll, the quaternion normalized (0x006C309E). Never over.
                let at = find(look.object).unwrap_or(look.focus);
                let aim = Vec3::from_array(std::array::from_fn(|i| at[i] + look.offset[i] - self.blended[i]));
                let unit = aim.normalized();
                self.orientation = Quat::from_yaw_pitch_roll(unit.to_angle(), unit.elevation(), 0.0).normalize();
                false
            }
            Data::Other => false,
        };
        self.behaviours[index] = b;
        over
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `GameModeCutscene::MarkFinished` (0x00691F40)'s calls on the rig, in its order: the final place, the orientation and the
    /// field of view the rig holds, each set again at once (`SetPosition` 0x00691FA3 with 0 seconds, `SetOrientation`
    /// 0x00691FB8 with rate 0, `SetFOV` 0x00691FD2 with 0 seconds).
    fn mark_finished(rig: &mut Rig) {
        let (place, orientation, fov) = (rig.place, rig.orientation, rig.fov);
        rig.set_position(place, 0.0, 0);
        rig.set_orientation(orientation, 0.0, true);
        rig.set_fov(fov, 0.0, 0);
    }

    /// 0x00691FA3: the place is set to itself at once, so the camera stays where the cut left it.
    #[test]
    fn mark_finished_0x00691f40_keeps_the_place() {
        let mut rig = Rig::default();
        rig.set_position([1.0, 2.0, 3.0, 0.0], 0.0, 0);
        mark_finished(&mut rig);
        assert_eq!(rig.place, [1.0, 2.0, 3.0, 0.0]);
        assert!(!rig.is_position_blending());
    }

    /// 0x00691FB8: a turn under way is replaced by a rotation to the present orientation at rate 0, which runs out at once:
    /// the orientation is where the turn had come to and no rotation record is left.
    #[test]
    fn mark_finished_0x00691f40_ends_a_turn_where_it_stands() {
        let mut rig = Rig::default();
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
        let mut rig = Rig::default();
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
    fn leave(rig: &mut Rig, kept: ([f32; 4], Quat, f32)) {
        rig.set_position(kept.0, 0.0, 0);
        rig.set_orientation(kept.1, 0.0, false);
        rig.set_fov(kept.2, 0.0, 0);
    }

    /// 0x006924C7..0x006924F8: a turn and a field-of-view blend under way in the cut are dropped and the rig stands at once on
    /// what the enter kept, and stays there as it updates. (A 0-second `SetPosition` sets the place and leaves a position
    /// blend in the list, 0x006C45F0's early return; the cut leaves none.)
    #[test]
    fn leave_0x00692450_gives_the_rig_back_the_kept_pose_at_once() {
        let mut rig = Rig::default();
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
        let mut rig = Rig::default();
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
        let mut rig = Rig::default();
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
        let mut rig = Rig::default();
        rig.start_look_at(u32::MAX, [1.0, 2.0, 3.0, 0.0], None);
        assert!(rig.behaviours().is_empty());
        rig.add_behaviour(ORBIT, 2);
        let before = rig.clone();
        rig.start_look_at(u32::MAX, [1.0, 2.0, 3.0, 0.0], None);
        assert_eq!(rig, before);
    }

    fn look_at_of(rig: &Rig) -> LookAt {
        match rig.find_behaviour(LOOK_AT, LOOK_AT_KEY).map(|b| b.data) {
            Some(Data::LookAt(look)) => look,
            other => panic!("no look-at: {other:?}"),
        }
    }

    /// An object makes the look-at record (kind 3, key 1, 0x006C4A30) with the object (+0x90, 0x006C4A5E) and the offset
    /// (+0x10, 0x006C4A96), all four lanes.
    #[test]
    fn start_look_at_records_the_object_and_the_offset() {
        let mut rig = Rig::default();
        rig.start_look_at(42, [1.0, 2.0, 3.0, 4.0], None);
        assert_eq!(kinds_and_keys(&rig), [(LOOK_AT, LOOK_AT_KEY)]);
        let look = look_at_of(&rig);
        assert_eq!((look.object, look.offset), (42, [1.0, 2.0, 3.0, 4.0]));
    }

    /// A focus is written to +0x20 (0x006C4ABF), all four lanes, also with no object: -1 with a focus makes the record.
    #[test]
    fn start_look_at_with_a_focus_records_it_even_with_no_object() {
        let mut rig = Rig::default();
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
        let mut rig = Rig::default();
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
        let mut rig = Rig::default();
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
        let mut rig = Rig::default();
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
        let mut rig = Rig::default();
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
        let mut rig = Rig::default();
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
        let mut rig = Rig::default();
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
        let mut rig = Rig::default();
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
        let mut rig = Rig::default();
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
        let mut rig = Rig::default();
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
        let mut rig = Rig::default();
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
        let mut rig = Rig::default();
        assert!(!rig.is_position_blending());
        rig.add_behaviour(POSITION_BLEND, POSITION_KEY);
        assert!(rig.is_position_blending());
        rig.remove_behaviour(POSITION_BLEND, POSITION_KEY);
        assert!(!rig.is_position_blending());
    }

    /// No other record counts: other kinds under key 0, other kinds under other keys.
    #[test]
    fn position_blending_counts_no_other_record() {
        let mut rig = Rig::default();
        rig.add_behaviour(ROTATION_BLEND, POSITION_KEY);
        rig.add_behaviour(LOOK_AT, LOOK_AT_KEY);
        rig.add_behaviour(SCALAR_BLEND, FOV_KEY);
        rig.add_behaviour(CUTSCENE_CAMERA, 5);
        assert!(!rig.is_position_blending());
        let mut orbit = Rig::default();
        orbit.add_behaviour(ORBIT, POSITION_KEY);
        assert!(!orbit.is_position_blending());
    }

    /// A timed `SetPosition` (0x006C45F0) starts a position blend; one with no seconds or under 1e-6 m starts none; the
    /// blend's end (`UpdatePositionBlend` 0x006C2580 answering over) takes it out of the list.
    #[test]
    fn position_blending_follows_a_timed_move() {
        let mut rig = Rig::default();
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
        let mut rig = Rig::default();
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
        let mut rig = Rig::default();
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
        let mut rig = Rig::default();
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
        let mut rig = Rig::default();
        rig.add_behaviour(6, POSITION_KEY);
        rig.add_behaviour(6, POSITION_KEY);
        assert_eq!(rig.behaviours().len(), 2);
        rig.remove_behaviour(6, POSITION_KEY);
        assert_eq!(rig.behaviours().len(), 1);
        assert!(rig.has_behaviour(6, POSITION_KEY));
        // The orbit (mask 3) and the scalar blend (mask 4) do not exclude each other: orbit, scalar, orbit under one key.
        let mut rig = Rig::default();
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
        let mut rig = Rig::default();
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
        let mut rig = Rig::default();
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
        let mut rig = Rig::default();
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
        let mut rig = Rig::default();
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
        let mut rig = Rig::default();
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
        let mut rig = Rig::default();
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

    fn kinds_and_keys(rig: &Rig) -> Vec<(u32, i32)> {
        rig.behaviours().iter().map(|b| (b.kind, b.key)).collect()
    }

    /// `AddBehaviour` (0x006C4430) on an empty list appends (0x006C4468) and answers size - 1 (0x006C45CE): 0.
    #[test]
    fn add_behaviour_to_an_empty_list_is_its_only_record_at_0() {
        let mut rig = Rig::default();
        assert_eq!(rig.add_behaviour(ORBIT, 2), 0);
        assert_eq!(kinds_and_keys(&rig), [(ORBIT, 2)]);
    }

    /// Past every key, none equal, the record is appended and the answer is the old length (0x006C458F, 0x006C45D7).
    #[test]
    fn add_behaviour_past_every_key_goes_last() {
        let mut rig = Rig::default();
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
        let mut rig = Rig::default();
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
        let mut rig = Rig::default();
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
        let mut rig = Rig::default();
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
        let mut rig = Rig::default();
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
        let mut rig = Rig {
            place: [1.0, 2.0, 3.0, 0.0],
            blended: [4.0, 5.0, 6.0, 0.0],
            orientation: Quat::from_rotation_z(0.5),
            fov: 45.0,
            ..Rig::default()
        };
        let before = (rig.place, rig.blended, rig.orientation, rig.fov);
        rig.add_behaviour(POSITION_BLEND, POSITION_KEY);
        rig.add_behaviour(ORBIT, POSITION_KEY);
        rig.add_behaviour(SCALAR_BLEND, FOV_KEY);
        assert_eq!((rig.place, rig.blended, rig.orientation, rig.fov), before);
    }

    /// The rotation record `SetOrientation` (0x006C4EC0) filled: (to, from, rate, angle, progress, in_seconds).
    fn rotation(rig: &Rig) -> (Quat, Quat, f32, f32, f32, bool) {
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
        let mut rig = Rig::default();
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
        let mut rig = Rig {
            orientation: Quat::from_rotation_z(0.3),
            ..Rig::default()
        };
        rig.set_orientation(Quat::from_rotation_z(1.2), 2.0, true);
        let (to, from, ..) = rotation(&rig);
        assert_eq!(to, Quat::from_rotation_z(1.2));
        assert_eq!(from, Quat::from_rotation_z(0.3));
    }

    /// 0x006C4F3F, 0x006C4F71: the record keeps the rate and whether it is seconds.
    #[test]
    fn set_orientation_0x006c4ec0_keeps_the_rate_and_its_unit() {
        let mut rig = Rig::default();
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
            let mut rig = Rig::default();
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
            let mut rig = Rig {
                orientation: start,
                ..Rig::default()
            };
            rig.set_orientation(Quat::from_rotation_z(1.5), 30.0, in_seconds);
            assert_eq!(rotation(&rig).4, 0.0);
            assert_eq!(rig.orientation, start);
        }
    }

    /// 0x006C5011/0x006C5015: in seconds the angle is 0 and the blend takes `rate` seconds.
    #[test]
    fn set_orientation_0x006c4ec0_in_seconds_has_no_angle_and_takes_the_rate() {
        let mut rig = Rig::default();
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
        let mut rig = Rig {
            orientation: from,
            ..Rig::default()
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
        let mut rig = Rig::default();
        rig.set_orientation(Quat::IDENTITY, 10.0, false);
        assert_eq!(rotation(&rig).3, 0.0);
        rig.update_blends(0.01);
        assert!(!rig.has_behaviour(ROTATION_BLEND, POSITION_KEY));
        assert_eq!(rig.orientation, Quat::IDENTITY);
    }

    /// A rig holding one scalar blend (kind 5, key 3) of the field of view, filled by hand: from, to, progress, duration, ease.
    fn scalar_rig(from: f32, to: f32, progress: f32, duration: f32, ease: u32) -> Rig {
        Rig {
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
            ..Rig::default()
        }
    }

    /// The scalar blend's progress (+0x80), none when the record is gone.
    fn scalar_progress(rig: &Rig) -> Option<f32> {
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
        let mut rig = Rig::default();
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
    fn position_rig(start: [f32; 4], target: [f32; 4], progress: f32, duration: f32, ease: u32) -> Rig {
        Rig {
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
            ..Rig::default()
        }
    }

    /// The position blend's progress (+0x80), none when the record is gone.
    fn position_progress(rig: &Rig) -> Option<f32> {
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
    fn rotation_rig(from: Quat, to: Quat, rate: f32, angle: f32, progress: f32, in_seconds: bool) -> Rig {
        Rig {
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
            ..Rig::default()
        }
    }

    /// The rotation blend's progress (+0x88), none when the record is gone.
    fn rotation_progress(rig: &Rig) -> Option<f32> {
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

    fn rig_of(records: &[Behaviour]) -> Rig {
        Rig {
            behaviours: records.to_vec(),
            ..Rig::default()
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
        assert_eq!(Rig::default().find_behaviour(POSITION_BLEND, POSITION_KEY), None);
        let rig = rig_of(&[tagged(POSITION_BLEND, POSITION_KEY, 1)]);
        assert_eq!(rig.find_behaviour(ROTATION_BLEND, POSITION_KEY), None);
    }

    /// The position record `SetPosition` (0x006C45F0) filled: (target, start, progress, duration, ease).
    fn position_record(rig: &Rig) -> ([f32; 4], [f32; 4], f32, f32, u32) {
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
        let mut rig = Rig::default();
        rig.set_position([4.0, -5.0, 6.0, 7.0], 0.0, 1);
        assert_eq!(rig.place, [4.0, -5.0, 6.0, 7.0]);
        assert!(rig.behaviours().is_empty());
    }

    /// 0x006C4628..0x006C4664: a move shorter than 1e-6 (the float at 0x00B107FC), measured over x, y and z only, is set at
    /// once whatever the seconds; one of 2e-6 blends; a move in the fourth lane alone is of no length and is set at once.
    #[test]
    fn set_position_0x006c45f0_a_move_under_1e_6_is_set_at_once() {
        let mut rig = Rig::default();
        rig.set_position([5e-7, 5e-7, 5e-7, 0.0], 2.0, 0);
        assert_eq!(rig.place, [5e-7, 5e-7, 5e-7, 0.0]);
        assert!(!rig.is_position_blending());

        let mut rig = Rig::default();
        rig.set_position([0.0, 0.0, 0.0, 9.0], 2.0, 0);
        assert_eq!(rig.place, [0.0, 0.0, 0.0, 9.0]);
        assert!(!rig.is_position_blending());

        let mut rig = Rig::default();
        rig.set_position([0.0, 2e-6, 0.0, 0.0], 2.0, 0);
        assert_eq!(rig.place, [0.0; 4]);
        assert!(rig.is_position_blending());
    }

    /// 0x006C4781: the at-once return leaves the list alone, so a position blend under way stays (with its target), and the
    /// next update carries the place on from the new one towards it.
    #[test]
    fn set_position_0x006c45f0_at_once_keeps_a_blend_under_way() {
        let mut rig = Rig::default();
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
        let mut rig = Rig::default();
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
        let mut rig = Rig::default();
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
        let mut rig = Rig::default();
        rig.set_position([1.0, 1.0, 1.0, 0.0], 0.0, 0);
        rig.set_position([5.0, 1.0, 1.0, 0.0], 1.0, 0);
        assert_eq!(rig.place, [1.0, 1.0, 1.0, 0.0]);
        assert_eq!(rig.blended, [0.0; 4]);
    }

    /// 0x006C4617 and 0x006C4664: a NaN of seconds is not 0 and a NaN length is not under 1e-6, so each starts a blend.
    #[test]
    fn set_position_0x006c45f0_nan_seconds_or_length_blends() {
        let mut rig = Rig::default();
        rig.set_position([1.0, 0.0, 0.0, 0.0], f32::NAN, 0);
        assert!(rig.is_position_blending());
        assert!(position_record(&rig).3.is_nan());
        assert_eq!(rig.place, [0.0; 4]);

        let mut rig = Rig::default();
        rig.set_position([f32::NAN, 0.0, 0.0, 0.0], 1.0, 0);
        assert!(rig.is_position_blending());
        assert_eq!(rig.place, [0.0; 4]);
    }

    /// The field of view's scalar record (kind 5, key 3) as (from, to, progress, duration, ease), none when it is gone.
    fn fov_record(rig: &Rig) -> Option<(f32, f32, f32, f32, u32)> {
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
        let mut rig = Rig::default();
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
        let mut rig = Rig::default();
        rig.set_fov(60.0, 0.0, 0);
        rig.set_fov(20.0, 4.0, 1);
        rig.set_fov(35.0, -0.0, 0);
        assert_eq!(rig.fov, 35.0);
        assert_eq!(fov_record(&rig), None);
    }

    /// 0x006C4B3E: `RemoveBehaviour(5, 3)` takes only the field of view's blend; other records stay as they were.
    #[test]
    fn set_fov_0x006c4b20_no_seconds_keeps_the_other_behaviours() {
        let mut rig = Rig::default();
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
        let mut rig = Rig::default();
        rig.set_fov(60.0, 0.0, 0);
        rig.set_fov(30.0, 2.5, 3);
        assert_eq!(rig.fov, 60.0);
        assert_eq!(fov_record(&rig), Some((60.0, 30.0, 0.0, 2.5, 3)));
        assert_eq!(rig.behaviours().len(), 1);
    }

    /// 0x006C4B2E: a NaN of seconds compares unordered (C3 and C2, even parity), so the jump to the blend is taken.
    #[test]
    fn set_fov_0x006c4b20_nan_seconds_blends() {
        let mut rig = Rig::default();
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
        let mut rig = Rig::default();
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
        let mut rig = Rig::default();
        rig.set_fov(60.0, 0.0, 0);
        rig.set_fov(25.0, 0.5, 2);
        for _ in 0..10 {
            rig.update_blends(0.1);
        }
        assert_eq!(rig.fov, 25.0);
        assert_eq!(fov_record(&rig), None);
    }
}
