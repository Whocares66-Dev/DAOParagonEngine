//! `CameraRig`, the one camera every game mode moves (0x120 bytes, no vtable; constructor 0x006C3E80): a place, an
//! orientation and a field of view, a list of behaviour records kept in key order, the orbit's angles and eased zoom,
//! the pull-in out of walls, the trail behind a walking creature and the shake. The near fade's list, the rig's seventh
//! part (+0xA8), is kept by the host by its own key.
//!
//! A behaviour record ([`Behaviour`], the exe's 0xA0-byte `CameraRigBehaviour`, constructor 0x006C23F0) is a kind, a
//! key and the kind's data ([`Data`]): position blend (0), rotation blend (1), orbit (2), look-at (3), the cutscene
//! player's camera (4), scalar blend (5, the field of view). The exe's variation among cameras is that kind number and
//! the switch in `CameraRig::Update` (0x006C4C60), not a class hierarchy; [`CameraRig::update_around`] is that update.
//!
//! The ease kinds of a blend (the record's +0x90): 1 is [`sine_ease_lookup`] of the progress p, 2 is the mean of it and
//! p, 3 is 2 (table(p / 2 + 0.5) - 0.5), anything else is linear. A kind of 4 or more also leaves the progress where it
//! is, which only a caller that sets it by hand uses.

mod behaviours;
mod ease;
mod shake;
#[cfg(test)]
mod tests;
mod trail;
mod update;

pub use behaviours::{
    Behaviour, CUTSCENE_CAMERA, CollisionMode, Data, FOV_KEY, LOOK_AT, LOOK_AT_KEY, LookAt, NO_OBJECT, ORBIT, Orbit,
    POSITION_BLEND, POSITION_KEY, ROTATION_BLEND, SCALAR_BLEND, looking_along,
};
pub use ease::{eased, sine_ease_lookup};
pub use shake::CameraShake;
pub use trail::Trail;

use behaviours::centre_of;
#[cfg(test)]
use behaviours::{lanes, point};
#[cfg(test)]
use ease::TABLE_STEPS;

#[cfg(test)]
use super::{
    MANAGER_STEP, PULL_EPSILON, PULL_IN, RELEASE_BAND, RELEASE_GAIN, RELEASE_MAX, ZOOM_EASE_GAIN, ZOOM_EASE_MAX,
    substeps,
};
use super::{PULL_MASK, PULL_RADIUS, Sweeps, WIDE_SCALE, from_spherical};
use paragon_math::math::{Quat, Vec3};

/// What the rig's update asks of other areas: the physics scene's sweeps (none: a world with no scene, where every test
/// passes) and an object's place by its id (`CameraRig::FindObject` 0x006C2850, the place at the object's +0x120).
pub struct Around<'a> {
    pub scene: Option<&'a dyn Sweeps>,
    pub find: &'a dyn Fn(u32) -> Option<[f32; 4]>,
}

fn no_object(_: u32) -> Option<[f32; 4]> {
    None
}

impl Around<'static> {
    /// No scene, no object.
    pub fn nothing() -> Self {
        Self {
            scene: None,
            find: &no_object,
        }
    }
}

/// The rig. Its place and look are open to every mode, as the exe's modes read and write them: the final place (+0x70),
/// the place the behaviours write (+0x80), the orientation (+0x90, a unit quaternion whose y axis is the way the camera
/// looks and z its up) and the vertical field of view (+0xA0, degrees). The rest is the rig's own.
///
/// Not kept, the exe having no reader for them: the measured radius (+0x28), the snap-zoom byte (+0x3D, which no
/// function sets), +0x10, +0x14, +0x2C and +0x60.
#[derive(Clone, Debug, PartialEq, bevy_reflect::Reflect)]
pub struct CameraRig {
    pub place: [f32; 4],
    pub blended: [f32; 4],
    pub orientation: Quat,
    pub fov: f32,
    /// The trail behind a creature walking a path (+0, +4), which the steering and the creature's movement arm and
    /// clear.
    #[reflect(ignore)]
    pub trail: Trail,
    /// The shake (+0x114).
    #[reflect(ignore)]
    pub shake: CameraShake,
    #[reflect(ignore)]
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
    /// The orbit's radius mode is 1 (+0x40, the controller's pitch lock): radius and pitch are both blended by the
    /// zoom.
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

impl CameraRig {
    /// `SetYaw` (0x006C2B90): the orbit's yaw, measured and placed alike.
    pub fn set_yaw(&mut self, yaw: f32) {
        self.measured_yaw = yaw;
        self.yaw = yaw;
    }

    /// `SetPitch` (0x006C2BC0): the orbit record's live pitch if there is one, the rig's measured pitch and the pitch
    /// kept.
    pub fn set_pitch(&mut self, pitch: f32) {
        if let Some(orbit) = self.orbit_mut() {
            orbit.pitch = pitch;
        }
        self.measured_pitch = pitch;
        self.pitch_kept = pitch;
    }

    /// `SetZoom` (0x006C2BF0): with an orbit record, the zoom the rig's eases toward; with none (a switch of mode
    /// cleared the list), the rig's zoom itself, at once.
    pub fn set_zoom(&mut self, zoom: f32) {
        match self.orbit_mut() {
            Some(orbit) => orbit.zoom_target = zoom,
            None => self.zoom = zoom,
        }
    }

    /// `SetCollisionMode` (0x006C2890), with `ClearPullIn` (0x006C2350) when asked: the pull and its release speed
    /// to 0.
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

    /// What the controller's base update hands the rig each frame (0x007EEB70): whether the orbit blends its pitch by
    /// the zoom (+0x40, the pitch lock) and the frame's yaw and pitch rates (+0x44, +0x48).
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

    /// The orbit's live pitch (radians from straight above), falling back to [`Self::measured_pitch`] when no orbit
    /// behaviour is active.
    pub fn orbit_pitch(&self) -> f32 {
        self.orbit().map_or(self.measured_pitch, |orbit| orbit.pitch)
    }

    /// Zeroes any residual orbit yaw/pitch velocity so a programmatic angle transition does not overshoot.
    pub fn clear_orbit_velocity(&mut self) {
        if let Some(orbit) = self.orbit_mut() {
            orbit.yaw_speed = 0.0;
            orbit.pitch_speed = 0.0;
        }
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
        if yaw == 0.0 && pitch == 0.0 {
            return self.orientation;
        }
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
}
