//! Pure 6-DoF free-fly camera math matching `DAOPhotoCam`'s `FlyCamera`.
//!
//! Coordinates are Dragon Age's: meters, Z-up.
//! - `heading`: radians from `+X` toward `+Y` (wrapped to `[-pi, pi]`).
//! - `pitch`: radians above horizon (clamped to `±89°`).

use std::f32::consts::{PI, TAU};

use paragon_plugin::prelude::Vec3;

/// Camera position and orientation in Dragon Age world coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FlyPose {
    pub eye: Vec3,
    pub heading: f32,
    pub pitch: f32,
}

/// Limits and sensitivities matching `DAOPhotoCam/src/core/FlyCamera.h`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlyLimits {
    /// Maximum pitch above/below horizontal (`89°` in radians).
    pub max_pitch: f32,
    pub min_speed: f32,
    pub max_speed: f32,
    pub default_speed: f32,
    pub min_fov: f32,
    pub max_fov: f32,
    /// Radians per mouse pixel/count.
    pub radians_per_count: f32,
    /// Speed multiplier per mouse wheel notch (`1.25`).
    pub speed_step: f32,
    /// Vertical FOV degrees per Shift+wheel notch (`5.0`).
    pub fov_step: f32,
    /// Clamped max frame step in seconds (`0.1`).
    pub max_seconds: f32,
}

impl Default for FlyLimits {
    fn default() -> Self {
        Self {
            max_pitch: 89.0_f32.to_radians(),
            min_speed: 0.5,
            max_speed: 40.0,
            default_speed: 4.0,
            min_fov: 15.0,
            max_fov: 120.0,
            radians_per_count: 0.0025,
            speed_step: 1.25,
            fov_step: 5.0,
            max_seconds: 0.1,
        }
    }
}

/// Per-frame flight & look input.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FlyInput {
    pub forward: bool,
    pub back: bool,
    pub left: bool,
    pub right: bool,
    pub up: bool,
    pub down: bool,
    pub look: bool,
    pub mouse_x: f32,
    pub mouse_y: f32,
    pub wheel_notches: i32,
    pub shift: bool,
    pub seconds: f32,
}

/// Free-flying camera state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlyCamera {
    pose: FlyPose,
    fov: f32,
    speed: f32,
    limits: FlyLimits,
}

impl FlyCamera {
    pub fn new(start: FlyPose, fov_degrees: f32, speed: Option<f32>, limits: FlyLimits) -> Self {
        let mut cam = Self {
            pose: start,
            fov: fov_degrees.clamp(limits.min_fov, limits.max_fov),
            speed: speed
                .unwrap_or(limits.default_speed)
                .clamp(limits.min_speed, limits.max_speed),
            limits,
        };
        cam.place(start);
        cam
    }

    pub fn place(&mut self, pose: FlyPose) {
        self.pose = FlyPose {
            eye: pose.eye,
            heading: wrap_radians(pose.heading),
            pitch: pose.pitch.clamp(-self.limits.max_pitch, self.limits.max_pitch),
        };
    }

    pub fn current(&self) -> FlyPose {
        self.pose
    }

    pub fn fov_degrees(&self) -> f32 {
        self.fov
    }

    pub fn speed(&self) -> f32 {
        self.speed
    }

    pub fn limits(&self) -> FlyLimits {
        self.limits
    }

    pub fn set_fov(&mut self, degrees: f32) {
        if degrees.is_finite() {
            self.fov = degrees.clamp(self.limits.min_fov, self.limits.max_fov);
        }
    }

    pub fn set_speed(&mut self, meters_per_second: f32) {
        if meters_per_second.is_finite() {
            self.speed = meters_per_second.clamp(self.limits.min_speed, self.limits.max_speed);
        }
    }

    /// Unit forward vector for `pose` in Dragon Age world coordinates (Z-up).
    pub fn forward(pose: FlyPose) -> Vec3 {
        let level = pose.pitch.cos();
        Vec3::new(pose.heading.cos() * level, pose.heading.sin() * level, pose.pitch.sin())
    }

    /// Unit horizontal right vector (`forward x up`, Z-up): looking along `+X`, right is `-Y`.
    pub fn right(pose: FlyPose) -> Vec3 {
        Vec3::new(pose.heading.sin(), -pose.heading.cos(), 0.0)
    }

    pub fn step(&mut self, input: FlyInput) {
        self.wheel(input.wheel_notches, input.shift);
        if input.look {
            self.turn(input.mouse_x, input.mouse_y);
        }
        self.move_step(input);
    }

    fn wheel(&mut self, notches: i32, shift: bool) {
        if notches == 0 {
            return;
        }
        if shift {
            // Wheel away from user narrows vertical FOV (zooms in).
            self.fov =
                (self.fov - (notches as f32 * self.limits.fov_step)).clamp(self.limits.min_fov, self.limits.max_fov);
        } else {
            self.speed =
                (self.speed * self.limits.speed_step.powi(notches)).clamp(self.limits.min_speed, self.limits.max_speed);
        }
    }

    fn turn(&mut self, mouse_x: f32, mouse_y: f32) {
        // Mouse right turns clockwise seen from above (toward -Y from +X); mouse down looks down.
        self.pose.heading = wrap_radians(self.pose.heading - mouse_x * self.limits.radians_per_count);
        self.pose.pitch = (self.pose.pitch - mouse_y * self.limits.radians_per_count)
            .clamp(-self.limits.max_pitch, self.limits.max_pitch);
    }

    fn move_step(&mut self, input: FlyInput) {
        let along = f32::from(input.forward) - f32::from(input.back);
        let side = f32::from(input.right) - f32::from(input.left);
        let rise = f32::from(input.up) - f32::from(input.down);
        if (along == 0.0 && side == 0.0 && rise == 0.0) || input.seconds <= 0.0 {
            return;
        }
        let fwd = Self::forward(self.pose);
        let right = Self::right(self.pose);
        // Q/E move straight along world Z regardless of pitch.
        let way = Vec3::new(
            fwd.x * along + right.x * side,
            fwd.y * along + right.y * side,
            fwd.z * along + rise,
        );
        let len = (way.x * way.x + way.y * way.y + way.z * way.z).sqrt();
        if len <= 1e-6 {
            return;
        }
        let dist = self.speed * input.seconds.min(self.limits.max_seconds) / len;
        self.pose.eye.x += way.x * dist;
        self.pose.eye.y += way.y * dist;
        self.pose.eye.z += way.z * dist;
    }
}

fn wrap_radians(radians: f32) -> f32 {
    let mut r = radians % TAU;
    if r > PI {
        r -= TAU;
    } else if r < -PI {
        r += TAU;
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_along_basis_and_normalizes_diagonals() {
        let mut cam = FlyCamera::new(
            FlyPose {
                eye: Vec3::ZERO,
                heading: 0.0,
                pitch: 0.0,
            },
            50.0,
            Some(4.0),
            FlyLimits::default(),
        );
        cam.step(FlyInput {
            forward: true,
            seconds: 0.1,
            ..Default::default()
        });
        assert!((cam.current().eye.x - 0.4).abs() < 1e-5);
        assert!(cam.current().eye.y.abs() < 1e-5);

        cam.place(FlyPose::default());
        cam.step(FlyInput {
            forward: true,
            right: true,
            up: true,
            seconds: 0.1,
            ..Default::default()
        });
        let eye = cam.current().eye;
        let moved = (eye.x * eye.x + eye.y * eye.y + eye.z * eye.z).sqrt();
        assert!((moved - 0.4).abs() < 1e-5, "diagonal moved {moved}, expected 0.4");
        assert!(eye.y < 0.0, "right from +X heading is -Y");
        assert!(eye.z > 0.0, "up is +Z");
    }

    #[test]
    fn clamps_pitch_speed_and_fov_on_wheel_and_turn() {
        let limits = FlyLimits::default();
        let mut cam = FlyCamera::new(FlyPose::default(), 50.0, Some(4.0), limits);

        cam.step(FlyInput {
            look: true,
            mouse_y: -10_000.0,
            ..Default::default()
        });
        assert!((cam.current().pitch - limits.max_pitch).abs() < 1e-5);

        cam.step(FlyInput {
            wheel_notches: 1,
            shift: true,
            ..Default::default()
        });
        assert!((cam.fov_degrees() - 45.0).abs() < 1e-5);

        cam.step(FlyInput {
            wheel_notches: 1,
            shift: false,
            ..Default::default()
        });
        assert!((cam.speed() - 5.0).abs() < 1e-5);

        cam.set_fov(1.0);
        assert_eq!(cam.fov_degrees(), limits.min_fov);
        cam.set_speed(999.0);
        assert_eq!(cam.speed(), limits.max_speed);
    }
}
