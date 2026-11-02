//! The pull-in (#151): the camera pulled toward the pivot where the close view's capsule touches, and the release.
//!
//! The pull-in (#151; DAOLib dev/CAMERA.md, "Collision", and SceneCameraManager::Update 0x006C4C60
//! read again for this): after the orbit, the camera is the orbit's place moved toward the pivot by
//! the pull, kept from frame to frame. In the close view (the manager's mode 1) a 0.25 m capsule 0.1 m
//! tall in z is swept from the pivot to the orbit's place under mask 0x1024 (0x006C3710 over 0x006490B0
//! and SweepCapsule 0x0082F600, DAOLib dev/COLLISION.md section 6), the hit nearest the sweep's start
//! taken, as its contact plus its normal times 0.25. The start is the pivot: 0x006C3710's p0 is
//! 0x006C2950 of the orbit behaviour, the followed creature's place plus the behaviour's offset, and
//! its p1 the manager's +0x80, which the orbit (SceneCamera::Update 0x006C2C20) writes as that point
//! plus the orbit's offset and from which 0x006C3010 turns the camera to look at it. Where it
//! touches, 0x006C32C0 takes want = min(|touch - place|, max(|pivot - place| - 0.25, 0)): unless the
//! camera would move back against its look from where it was (then nothing changes), a want nearer
//! the pivot than the pull is eased toward at 15 m/s while the ray from the eased place to the pivot
//! is clear (0x00648DA0), and taken at once otherwise, as is a want further out; the release's speed
//! is zeroed. Every frame after the camera is placed the release (0x006C35A0) lets the pull out by
//! min(speed, 15) dt, held where the same capsule swept from the camera to the new place touches
//! (mode 1 only), the speed growing by 10 a second (300 in the band, mode 2). The tactical view
//! (mode 3) casts nothing. The manager's step is at most 0.15 s. Inferred: the first touch along the
//! sweep is the hit nearest its start, a capsule that overlaps at the pivot touches there (PhysX
//! 2.8's sweep from an overlap was not read), the camera's look the way from the
//! orbit's place to the pivot (the orientation +0x90 tested), and the trees' capsules (0x1000) not in
//! Paragon's scene.

use super::{CLOSE_FROM, GameCamera, MANAGER_STEP};
use bevy::prelude::*;

/// The pull-in capsule's radius (0x3E800000; 0.1 m tall, ground.rs), its mask (level geometry,
/// placeables, trees), its speed in (0x00C038E4), the release's top speed (0x00C038E0) and its gain
/// a second (0x00C038D8; times 0x00C038DC in the band), and the manager's longest step (0x00C038F4).
const PULL_RADIUS: f32 = 0.25;
const PULL_MASK: u32 = 0x1024;
const PULL_IN: f32 = 15.0;
const RELEASE_MAX: f32 = 15.0;
const RELEASE_GAIN: f32 = 10.0;
const RELEASE_BAND: f32 = 30.0;

impl GameCamera {
    /// The camera for the orbit's place `raw` about `pivot` this frame (see the module): the pull-in
    /// where the close view's capsule touches, the camera placed, then the release.
    pub(super) fn pull_in(
        &mut self,
        ground: Option<&crate::movement::ground::Ground>,
        raw: Vec3,
        pivot: Vec3,
        dt: f32,
    ) -> Vec3 {
        let dt = dt.min(MANAGER_STEP);
        let close = self.scene() >= CLOSE_FROM;
        let band = !close && self.scene() > 0.0;
        let dir = (pivot - raw).normalize_or(Vec3::X);
        if close
            && let Some(ground) = ground
            && let Some(touch) = ground.camera_sweep(pivot.into(), raw.into(), PULL_RADIUS, PULL_MASK)
        {
            self.pulled(ground, Vec3::from(touch), raw, pivot, dir, dt);
        }
        let camera = raw + dir * self.pull;
        self.placed = Some(camera);
        // The release (0x006C35A0), skipped while a switch of control's ease runs: the explore set-up clears the scene
        // camera's +0x3C then (0x0076EFA0), which the release tests (0x006C35AC).
        if self.easing.is_some() {
            return camera;
        }
        if self.pull > 1e-6 {
            let out = (self.pull - self.release.min(RELEASE_MAX) * dt).max(0.0);
            if close
                && (out - self.pull).abs() > 1e-6
                && let Some(ground) = ground
                && ground
                    .camera_sweep(camera.into(), (raw + dir * out).into(), PULL_RADIUS, PULL_MASK)
                    .is_some()
            {
                self.release = 0.0;
                return camera;
            }
            self.pull = out;
            self.release += RELEASE_GAIN * if band { RELEASE_BAND } else { 1.0 } * dt;
        } else {
            self.pull = 0.0;
            self.release = 0.0;
        }
        camera
    }

    /// 0x006C32C0: the capsule from the pivot touched at `touch`.
    fn pulled(
        &mut self,
        ground: &crate::movement::ground::Ground,
        touch: Vec3,
        raw: Vec3,
        pivot: Vec3,
        dir: Vec3,
        dt: f32,
    ) {
        let want = touch.distance(raw).min((pivot.distance(raw) - PULL_RADIUS).max(0.0));
        if let Some(was) = self.placed {
            let moved = raw + dir * want - was;
            if moved.length_squared() > 1e-6 && moved.normalize().dot(dir) < 0.0 {
                return;
            }
        }
        if (want - self.pull).abs() > 1e-6 && self.pull < want {
            self.pull = (self.pull + PULL_IN * dt).min(want);
            if !ground.ray_clear((raw + dir * self.pull).into(), pivot.into(), PULL_MASK) {
                self.pull = want;
            }
        } else {
            self.pull = want;
        }
        self.release = 0.0;
    }
}
