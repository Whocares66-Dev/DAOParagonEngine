//! Focus vector ease (`Camera::VectorEase`) and pivot height ramp (`Math::SineFade`) used on target switches.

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
