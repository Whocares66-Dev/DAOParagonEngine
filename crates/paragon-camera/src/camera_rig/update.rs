//! Per-frame rig substepping, orbit integration, and wall pull-in collision handling.

use super::behaviours::{CollisionMode, Data, Orbit, centre_of, lanes, lerp4, looking_along, point};
use super::ease::{eased, sine_ease_lookup};
use super::{Around, CameraRig};
use crate::{
    MANAGER_STEP, ORBIT_DAMP, ORBIT_GAIN, PULL_BACK_DOT, PULL_EPSILON, PULL_IN, PULL_MASK, PULL_RADIUS, RELEASE_BAND,
    RELEASE_GAIN, RELEASE_MAX, Sweeps, ZOOM_EASE_GAIN, ZOOM_EASE_MAX, from_spherical, substeps, to_spherical,
};
use paragon_math::math::Vec3;

impl CameraRig {
    /// `CameraRig::Update` (0x006C4C60), every mode's each frame; whether the tactical view's sphere test flags the
    /// controller as blocked (`FlagControllerBlocked` 0x006C2930).
    /// 1. `dt` is capped at 0.15 s; the place the behaviours write starts from the final one.
    /// 2. Substeps of at most 0.015 s ([`substeps`]); in each, every record in the list's order by its kind, a record
    ///    that answers true (its blend is over) taken out.
    /// 3. By the collision mode: the pull-in's sweep, or the tactical view's sphere test of the place.
    /// 4. The final place is the behaviours' plus the pull toward the orbit's centre (`GetOrbitDirection` 0x006C31F0).
    /// 5. The pull-in's release, the input rates zeroed, the shake: each with the capped `dt`.
    ///
    /// The near fade (`FadeNearbyObjects` 0x006C4130, between 4 and 5) is the host's pass with the final place: its
    /// sphere is asked of bodies the host alone has.
    pub fn update_around(&mut self, dt: f32, around: &Around) -> bool {
        let dt = dt.min(MANAGER_STEP);
        self.blended = self.place;
        if !self.behaviours.is_empty() {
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
        }
        let raw = point(self.blended);
        let mut cached_centre = None;
        let mut blocked = false;
        match self.collision_mode {
            CollisionMode::Close => {
                if let (Some(scene), Some(orbit)) = (around.scene, self.orbit()) {
                    let centre = centre_of(orbit, around);
                    cached_centre = Some(centre);
                    if let Some(hit) = scene.camera_sweep(centre, raw, PULL_RADIUS, PULL_MASK) {
                        self.apply_pull_in_hit(hit, centre, dt, scene);
                    }
                }
            }
            // `UpdateTacticalCollision` (0x006C3180).
            CollisionMode::Tactical => blocked = !Self::is_sphere_clear(around, raw, false),
            CollisionMode::Off | CollisionMode::Band => {}
        }
        let way = if self.pull_in == 0.0 {
            self.place = self.blended;
            None
        } else {
            let centre = cached_centre.unwrap_or_else(|| self.orbit_centre(around));
            let way = (centre - raw).normalized();
            // The fourth lane rides along as the behaviours left it (0x006C4E6A adds an unset lane to it).
            let fourth = self.blended[3];
            self.place = lanes(raw + way * self.pull_in);
            self.place[3] = fourth;
            Some(way)
        };
        self.release_pull_in_with_way(dt, around, way);
        self.yaw_rate = 0.0;
        self.pitch_rate = 0.0;
        self.shake.update(dt);
        blocked
    }

    /// One record's step: whether it is over.
    fn step_behaviour(&mut self, index: usize, dt: f32, around: &Around) -> bool {
        let mut b = self.behaviours[index];
        let mut mutated = true;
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
                // 0x006C2680: a rate of 0 ends it on the target; in degrees a second the step is rate x dt / angle,
                // else dt / rate. Always the sine table.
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
                mutated = false;
                false
            }
            Data::Orbit(orbit) => {
                self.update_orbit(dt, orbit, around);
                false
            }
            Data::Other => {
                mutated = false;
                false
            }
        };
        if mutated {
            self.behaviours[index] = b;
        }
        over
    }

    /// `UpdateOrbit` (0x006C2C20), the orbit's substep of `h` seconds; it never ends.
    /// 1. The place's offset from the centre is measured as radius, yaw and pitch (`Vector3::ToSpherical` 0x004D4A40).
    /// 2. The lag: each speed += (60 x the rig's rate - 20 x the speed) x h; the turn is the yaw speed x h.
    /// 3. The pitch: the record's plus the pitch speed x h, held to the rig's limits.
    /// 4. The zoom: within 1e-6 of the record's target it is the target and the speed 0; else the speed is
    ///    min(speed + 20 x gap x h, 2) and the zoom moves by min(speed x h, gap) toward the target.
    /// 5. The radius: zoom x close + (1 - zoom) x far (`GetOrbitRadius` 0x006C2360); with the pitch blended too (mode
    ///    1), between the record's close pair and the rig's far pair (`OrbitCloseOffset` 0x006C29B0, `OrbitFarOffset`
    ///    0x006C29D0), which replaces step 3's pitch.
    /// 6. The trail: its countdown falls by h; while it is on the yaw is the measured one (the place's own, turned by
    ///    the step) instead of the yaw last placed with plus the step.
    /// 7. The place is the centre plus the spherical offset (`Vector3::FromSpherical` 0x004D4990); the measured yaw and
    ///    pitch, the yaw used and the record's pitch are kept.
    pub(super) fn update_orbit(&mut self, h: f32, orbit: &mut Orbit, around: &Around) {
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
    #[cfg(test)]
    pub(super) fn update_pull_in(&mut self, dt: f32, around: &Around) {
        let (Some(scene), Some(orbit)) = (around.scene, self.orbit()) else {
            return;
        };
        let centre = centre_of(orbit, around);
        if let Some(hit) = scene.camera_sweep(centre, point(self.blended), PULL_RADIUS, PULL_MASK) {
            self.apply_pull_in_hit(hit, centre, dt, scene);
        }
    }

    /// `ApplyPullInHit` (0x006C32C0): want = min(the hit's distance from the place, the centre's less 0.25). If taking
    /// it would move the camera from where it is against the way it looks (the orientation's y axis), nothing changes.
    /// A want above the pull is approached at 15 m/s, and taken at once where the ray from the new place to the centre
    /// is blocked (`World::IsRayClear` 0x00648DA0); a want at or below the pull is taken at once. The release's speed
    /// is zeroed.
    pub(super) fn apply_pull_in_hit(&mut self, hit: Vec3, centre: Vec3, dt: f32, scene: &dyn Sweeps) {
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

    /// `ReleasePullIn` (0x006C35A0), every frame in every mode, unless the controller holds it (+0x3C): a pull above
    /// 1e-6 lets out by min(speed, 15) x dt; in the close view, if the capsule swept from the camera to the place that
    /// gives hits, the speed is zeroed and the pull kept; else the pull is the new one and the speed grows by 10 a
    /// second (30 times that in the band). A pull at or below 1e-6 is cleared with its speed.
    fn release_pull_in_with_way(&mut self, dt: f32, around: &Around, cached_way: Option<Vec3>) {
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
                let way = cached_way.unwrap_or_else(|| (self.orbit_centre(around) - raw).normalized());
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

    #[cfg(test)]
    pub(super) fn release_pull_in(&mut self, dt: f32, around: &Around) {
        self.release_pull_in_with_way(dt, around, None);
    }
}
