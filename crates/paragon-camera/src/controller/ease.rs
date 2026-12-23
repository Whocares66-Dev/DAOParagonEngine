//! Focus vector ease (`Camera::VectorEase`), pivot height ramp (`Math::SineFade`), and smooth
//! shortest-arc yaw ease used on target switches and mod camera framing.

use std::f32::consts::{PI, TAU};

use paragon_math::math::Vec3;
use paragon_math::math::ease::{sine_ease, sine_ease_vector};

/// `Camera::VectorEase` (0x60 bytes; `Start` 0x0076EE00, `Update` 0x0076F7F0): the focus's ease on a change of creature
/// and back from a pan. From, to, length, elapsed, the present value, and whether it runs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct VectorEase {
    pub(super) from: Vec3,
    pub(super) to: Vec3,
    pub(super) seconds: f32,
    pub(super) elapsed: f32,
    pub(super) current: Vec3,
    pub(super) active: bool,
}

impl VectorEase {
    /// `Start` (0x0076EE00): with a length above zero the value is the start and the ease runs; else it is the end.
    pub(super) fn start(&mut self, from: Vec3, to: Vec3, seconds: f32) {
        let active = seconds > 0.0;
        *self = Self {
            from,
            to,
            seconds,
            elapsed: 0.0,
            current: if active { from } else { to },
            active,
        };
    }

    /// `Update` (0x0076F7F0): while it runs, the elapsed time grows to the length at most, and the value is
    /// `Math::SineEaseVector` (0x0076EE60) of the fraction; at the whole length it stops.
    pub(super) fn update(&mut self, dt: f32) {
        if !self.active {
            return;
        }
        self.elapsed = (self.elapsed + dt).min(self.seconds);
        let fraction = self.elapsed / self.seconds;
        self.active = fraction < 1.0;
        self.current = sine_ease_vector(self.from, self.to, fraction.min(1.0));
    }
}

/// The pivot height's ramp beside the focus's ease (the controller's `Math::SineFade` at +0x190: `FloatRamp::Begin`
/// 0x0045E0C0, `Math::SineFade::Advance` 0x005CC4D0).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct HeightRamp {
    pub(super) from: f32,
    pub(super) to: f32,
    pub(super) seconds: f32,
    pub(super) elapsed: f32,
    pub(super) current: f32,
    pub(super) active: bool,
}

impl HeightRamp {
    pub(super) fn begin(&mut self, from: f32, to: f32, seconds: f32) {
        *self = Self {
            from,
            to,
            seconds,
            elapsed: 0.0,
            current: from,
            active: true,
        };
    }

    pub(super) fn advance(&mut self, dt: f32) {
        if !self.active {
            return;
        }
        self.elapsed = (self.elapsed + dt).min(self.seconds);
        let fraction = self.elapsed / self.seconds;
        self.current = sine_ease(self.from, self.to, fraction);
        self.active = fraction < 1.0;
    }
}

/// Signed shortest angular distance in `(-PI, PI]` from `from` to `to` (radians).
pub(super) fn shortest_angle_delta(from: f32, to: f32) -> f32 {
    let mut d = (to - from) % TAU;
    if d > PI {
        d -= TAU;
    } else if d <= -PI {
        d += TAU;
    }
    d
}

/// Smooth shortest-arc orbit yaw transition (cubic smoothstep), cancelled immediately when the
/// player turns or pans the camera or enters tactical view.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct YawEase {
    pub(super) active: bool,
    pub(super) from: f32,
    pub(super) delta: f32,
    pub(super) elapsed: f32,
    pub(super) seconds: f32,
}

impl YawEase {
    /// Starts easing from `from` toward `target` over `seconds`. Returns `Some(target)` without
    /// activating when the angle is already close enough or duration is instantaneous.
    pub(super) fn start(&mut self, from: f32, target: f32, seconds: f32) -> Option<f32> {
        let delta = shortest_angle_delta(from, target);
        if delta.abs() < 1e-4 || seconds <= 0.01 {
            self.active = false;
            return Some(target);
        }
        *self = Self {
            active: true,
            from,
            delta,
            elapsed: 0.0,
            seconds,
        };
        None
    }

    /// Advances the ease by `dt` seconds and returns the current yaw while active.
    pub(super) fn advance(&mut self, dt: f32) -> Option<f32> {
        if !self.active {
            return None;
        }
        self.elapsed += dt.max(0.0);
        let u = (self.elapsed / self.seconds.max(1e-4)).clamp(0.0, 1.0);
        let s = u * u * (3.0 - 2.0 * u);
        if u >= 1.0 {
            self.active = false;
        }
        Some(self.from + self.delta * s)
    }

    pub(super) fn stop(&mut self) {
        self.active = false;
    }
}

/// Smooth shortest-arc yaw and pitch ease behind the controlled creature (console R3 camera reset).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct OrbitResetEase {
    from_yaw: f32,
    delta_yaw: f32,
    from_pitch: f32,
    to_pitch: f32,
    seconds: f32,
    elapsed: f32,
    pub(super) active: bool,
}

impl OrbitResetEase {
    const MIN_SECONDS: f32 = 0.16;
    const EXTRA_SECONDS_PER_HALF_TURN: f32 = 0.18;
    const MIN_ANGLE_GAP: f32 = 1e-4;
    /// Grace window during which analog stick tilt from clicking/releasing R3 cannot cancel the reset.
    pub(super) const ANALOG_CANCEL_GRACE_SECONDS: f32 = 0.15;
    /// Deliberate analog rate threshold (radians/sec) required to cancel an in-progress reset after the grace window.
    pub(super) const ANALOG_CANCEL_YAW_RATE: f32 = 1.4;
    pub(super) const ANALOG_CANCEL_PITCH_RATE: f32 = 0.85;

    pub(super) fn elapsed(&self) -> f32 {
        self.elapsed
    }

    /// Wraps an angle difference in radians into `(-PI, PI]` for shortest-arc rotation.
    pub(super) fn shortest_delta(from: f32, to: f32) -> f32 {
        shortest_angle_delta(from, to)
    }

    /// Starts a smooth ease from `(from_yaw, from_pitch)` to `(to_yaw, to_pitch)`, returning the chosen duration.
    pub(super) fn start(&mut self, from_yaw: f32, to_yaw: f32, from_pitch: f32, to_pitch: f32) -> f32 {
        let delta_yaw = Self::shortest_delta(from_yaw, to_yaw);
        let pitch_gap = (to_pitch - from_pitch).abs();
        let max_gap = delta_yaw.abs().max(pitch_gap);
        if max_gap < Self::MIN_ANGLE_GAP {
            self.active = false;
            return 0.0;
        }
        let seconds = (Self::MIN_SECONDS + Self::EXTRA_SECONDS_PER_HALF_TURN * (max_gap / PI))
            .clamp(Self::MIN_SECONDS, Self::MIN_SECONDS + Self::EXTRA_SECONDS_PER_HALF_TURN);
        *self = Self {
            from_yaw,
            delta_yaw,
            from_pitch,
            to_pitch,
            seconds,
            elapsed: 0.0,
            active: true,
        };
        seconds
    }

    pub(super) fn advance(&mut self, dt: f32) -> (f32, f32) {
        self.elapsed = (self.elapsed + dt).min(self.seconds);
        let fraction = (self.elapsed / self.seconds).clamp(0.0, 1.0);
        let t = sine_ease(0.0, 1.0, fraction);
        self.active = fraction < 1.0;
        (
            self.from_yaw + self.delta_yaw * t,
            self.from_pitch + (self.to_pitch - self.from_pitch) * t,
        )
    }
}
