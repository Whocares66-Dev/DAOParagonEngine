//! One frame effect as the game holds it (`Renderer::FrameBufferEffect`, 0x8C bytes): whether it is enabled, the live
//! values of its float and vector parameters, its effect time, and the effects it requires. Its file's part (its name,
//! layer, detail floor, availability, steps) is the [`Program`] it was made from and never changes.
//!
//! What happens to an effect, in order:
//! 1. It is made off, its parameters at its file's values (the constructor 0x00461400 clears the enabled byte; the
//!    builder ends each effect with `SetEnabled(false)`, 0x00469D20).
//! 2. Its owner sets values: at once, unclamped, any ramp on the parameter stopped (`FBFloat32Resource::SetValue`
//!    0x0045ED90).
//! 3. It is switched on: the start event puts its effect time to 0 unless its owner holds the time (`SetEnabled`
//!    0x0045FA10, `FBEclipseResource::OnEvent` 0x0045EEE0); the list it sits in then sends it events.
//! 4. Each frame it runs ([`Effect::runs`]): its effect time and each running ramp move on by the frame's real seconds
//!    (event 2, `OnEvent` 0x0045EEE0 and 0x0045F4B0).
//! 5. When an area's list becomes current from another, each of its floats eases from the other's value of the same
//!    effect ([`Effect::blend_from`], 0x0045F8A0 and 0x0045EDC0).
//!
//! The requirements' switching on and off is the system's ([`super::requirements`]), since it reaches other effects.

use super::effect_file::Program;
use super::list::EffectId;
use std::sync::Arc;

/// The least difference between the old value and the new that starts a ramp (`FBFloat32Resource::BlendFrom`
/// 0x0045EDC0, the float at 0x00AE7714).
pub const RAMP_LEAST: f32 = 1e-6;

/// A float's linear ramp from where a blend found it to its own value (`FloatRamp`, 0x20 bytes: 0x0045E0C0,
/// 0x0045F080). The target is the float's own value, so the ramp holds only where it started and how far it has run.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ramp {
    pub from: f32,
    pub duration: f32,
    pub elapsed: f32,
}

impl Ramp {
    /// `FloatRamp::Advance` 0x0045F080: while the time is short of the duration, `dt` is added and held at the duration
    /// (0x0045F0B7); the ramp ends once the time over the duration is 1 or more (0x0045F0DB). A ramp not running
    /// forward (no duration, or its time not short of it) is left. Whether it still runs.
    pub fn advance(&mut self, dt: f32) -> bool {
        let short = self.duration > 0.0 && self.elapsed < self.duration;
        if !short {
            return true;
        }
        self.elapsed += dt;
        if self.duration < self.elapsed {
            self.elapsed = self.duration;
        }
        // An unordered time keeps it running (0x0045F0DB's parity jump).
        matches!(
            (self.elapsed / self.duration).partial_cmp(&1.0),
            Some(std::cmp::Ordering::Less) | None
        )
    }
}

/// A float parameter's live state (`FBFloat32Resource` +0x2C and its `FloatRamp` +0x38).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Float {
    pub value: f32,
    pub ramp: Option<Ramp>,
}

impl Float {
    /// `GetValue` 0x0045EDB0: the ramp's value while one runs, else the value.
    pub fn get_value(&self) -> f32 {
        match self.ramp {
            Some(r) => r.from + (self.value - r.from) * (r.elapsed / r.duration).min(1.0),
            None => self.value,
        }
    }
}

/// One effect instance.
#[derive(Clone, Debug)]
pub struct Effect {
    program: Arc<Program>,
    /// +0x04.
    enabled: bool,
    floats: Vec<Float>,
    /// Whether any entry in `floats` currently has an active blend ramp.
    has_ramps: bool,
    vectors: Vec<[f32; 4]>,
    /// `effect_time`: real seconds since it was switched on, while it ran.
    time: f32,
    /// Its owner holds `Time` (`FBEclipseResource` +0x3C): no event moves it, the owner writes it.
    time_held: bool,
    /// The effects its file requires, in the loaded list (+0x70; linked by `ProcessFBEffectRequests` 0x004578D0).
    requires: Vec<EffectId>,
}

impl Effect {
    /// An effect made off, its parameters at its file's values, linked to what it requires.
    pub(super) fn new(program: Arc<Program>, requires: Vec<EffectId>) -> Self {
        Self {
            floats: program
                .floats
                .iter()
                .map(|f| Float {
                    value: f.value,
                    ramp: None,
                })
                .collect(),
            has_ramps: false,
            vectors: program.vectors.iter().map(|(_, v)| *v).collect(),
            program,
            enabled: false,
            time: 0.0,
            time_held: false,
            requires,
        }
    }

    /// The effect's name, as its file gives it.
    pub fn name(&self) -> &str {
        &self.program.id
    }

    pub fn program(&self) -> &Arc<Program> {
        &self.program
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// The effect time (`effect_time`), or what its owner last wrote to a held `Time`.
    pub fn time(&self) -> f32 {
        self.time
    }

    /// Whether this effect's owner holds `Time` (`FBEclipseResource` +0x3C) so frames do not advance it.
    pub fn is_time_held(&self) -> bool {
        self.time_held
    }

    pub(super) fn requires(&self) -> &[EffectId] {
        &self.requires
    }

    /// The float of exactly that name as the filters read it (`FindResource` 0x004602D0, `GetValue` 0x0045EDB0).
    pub fn float(&self, name: &str) -> Option<f32> {
        self.float_at(name).map(|at| self.floats[at].get_value())
    }

    /// The float's ramp while one runs on it: its start and its time run.
    pub fn ramp(&self, name: &str) -> Option<Ramp> {
        self.float_at(name).and_then(|at| self.floats[at].ramp)
    }

    /// The vector of exactly that name.
    pub fn vector(&self, name: &str) -> Option<[f32; 4]> {
        self.vector_at(name).map(|at| self.vectors[at])
    }

    pub(super) fn vector_at(&self, name: &str) -> Option<usize> {
        self.program.vectors.iter().position(|(n, _)| n == name)
    }

    /// The float at its place in the file, as a draw reads it.
    pub(super) fn float_value(&self, at: usize) -> f32 {
        self.floats[at].get_value()
    }

    pub(super) fn vector_value(&self, at: usize) -> [f32; 4] {
        self.vectors[at]
    }

    fn float_at(&self, name: &str) -> Option<usize> {
        self.program.floats.iter().position(|f| f.name == name)
    }

    /// Sets the float parameter of exactly `name` at once, stopping any running ramp, without touching engine `Time`.
    pub(super) fn set_float(&mut self, name: &str, value: f32) -> bool {
        let Some(at) = self.float_at(name) else {
            return false;
        };
        self.floats[at] = Float { value, ramp: None };
        true
    }

    /// `FBFloat32Resource::SetValue` 0x0045ED90 on the float of exactly that name: the value at once, unclamped, a
    /// running ramp stopped. A `Time` that is an engine value is written directly (+0x30), as `ScreenFade` 0x0064C420
    /// and a cut's action write it. Any other name is passed over. Whether a float of that name took it.
    pub fn set_value(&mut self, name: &str, value: f32) -> bool {
        if self.set_float(name, value) {
            return true;
        }
        if name == "Time" {
            self.time = value;
        }
        false
    }

    /// The vector of exactly that name written whole (`FBVector4fResource` +0x2C); any other name is passed over.
    pub(super) fn set_vector(&mut self, name: &str, value: [f32; 4]) {
        if let Some(at) = self.vector_at(name) {
            self.vectors[at] = value;
        }
    }

    pub(super) fn set_vector_at(&mut self, at: usize, value: [f32; 4]) {
        self.vectors[at] = value;
    }

    /// The owner holds `Time` from now on, where `Time` is the effect time ([`Program::holds_time`]).
    pub(super) fn hold_time(&mut self) {
        self.time_held = self.program.holds_time();
    }

    /// The enabled byte stored (`SetEnabled` 0x0045FA10 stores it first). On a rising edge the start event (event 0,
    /// `Run` 0x004600B0) reaches the effect where its detail floor is met, and puts an unheld effect time to 0. Whether
    /// the byte changed; the requirements are the caller's.
    pub(super) fn store_enabled(&mut self, enabled: bool, detail: i32) -> bool {
        if self.enabled == enabled {
            return false;
        }
        self.enabled = enabled;
        if enabled && self.program.min_lod <= detail && !self.time_held {
            self.time = 0.0;
        }
        true
    }

    /// Whether a list that sends events gives this effect the frame (`SendEvent` 0x00456C10 and `Run` 0x004600B0): the
    /// frame effects option on or the effect available, the effect enabled, and its detail floor not above the detail
    /// level.
    pub fn runs(&self, frame_effects_on: bool, detail: i32) -> bool {
        (frame_effects_on || self.program.available) && self.enabled && self.program.min_lod <= detail
    }

    /// The frame's begin (event 2) on an effect that runs: an unheld effect time adds the frame's real seconds
    /// (0x0045EEE0), and each running ramp its own (0x0045F4B0, `FloatRamp::Advance` 0x0045F080), ended at its end.
    pub(super) fn begin_frame(&mut self, real: f32) {
        if !self.time_held {
            self.time += real;
        }
        if !self.has_ramps {
            return;
        }
        let mut any_ramp = false;
        for float in &mut self.floats {
            if let Some(ramp) = float.ramp.as_mut() {
                if ramp.advance(real) {
                    any_ramp = true;
                } else {
                    float.ramp = None;
                }
            }
        }
        self.has_ramps = any_ramp;
    }

    /// `FBFloat32Resource::BlendFrom` 0x0045EDC0 for each float, from the other effect's float of the same name
    /// (`FrameBufferEffect::BlendFrom` 0x0045F8A0 walks both resource maps in step, in name order; two instances of one
    /// effect have the same resources, so the step pairs the same names): where its own value differs from the other's
    /// current one by more than [`RAMP_LEAST`], a ramp from the other's value starts (`FloatRamp::Begin` 0x0045E0C0,
    /// running only for a duration above 0). Only an exact name match blends (`std::operator==` at 0x0045F8C1).
    pub(super) fn blend_from(&mut self, other: &Self, duration: f32) {
        if other.program.id != self.program.id {
            return;
        }
        let same_program = Arc::ptr_eq(&self.program, &other.program);
        for (at, resource) in self.program.floats.iter().enumerate() {
            let there = if same_program || other.program.floats.get(at).is_some_and(|f| f.name == resource.name) {
                at
            } else if let Some(found) = other.float_at(&resource.name) {
                found
            } else {
                continue;
            };
            let from = other.floats[there].get_value();
            if (from - self.floats[at].value).abs() > RAMP_LEAST {
                self.floats[at].ramp = (duration > 0.0).then_some(Ramp {
                    from,
                    duration,
                    elapsed: 0.0,
                });
                if duration > 0.0 {
                    self.has_ramps = true;
                }
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::frame_effects::effect_file::FloatResource;

    /// A program named `id` with the floats given, at layer 0, running at every detail level, available.
    pub(crate) fn program(id: &str, floats: &[(&str, f32)]) -> Arc<Program> {
        Arc::new(Program {
            id: id.to_owned(),
            available: true,
            floats: floats
                .iter()
                .map(|(name, value)| FloatResource {
                    name: (*name).to_owned(),
                    value: *value,
                })
                .collect(),
            ..Program::default()
        })
    }

    fn ramp(from: f32, duration: f32, elapsed: f32) -> Ramp {
        Ramp {
            from,
            duration,
            elapsed,
        }
    }

    /// FloatRamp::Advance 0x0045F080: dt is added to the time, and the value is from + (to - from) * time / duration.
    #[test]
    fn a_ramp_advances_linearly() {
        let mut float = Float {
            value: 10.0,
            ramp: Some(ramp(2.0, 4.0, 0.0)),
        };
        assert_eq!(float.get_value(), 2.0);
        assert!(float.ramp.as_mut().expect("ramp").advance(1.0));
        assert_eq!(float.get_value(), 4.0);
        assert!(float.ramp.as_mut().expect("ramp").advance(1.0));
        assert_eq!(float.get_value(), 6.0);
    }

    /// FloatRamp::Advance 0x0045F080 holds elapsed at the duration. A finished or zero-length
    /// ramp is skipped. An unordered fraction does not end an active ramp (0x0045F0DB).
    #[test]
    fn advance_stops_at_the_duration_and_skips_inactive_ramps() {
        for (duration, elapsed, dt, running, end) in [
            (2.0, 1.5, 5.0, false, 2.0),
            (2.0, 1.5, 0.5, false, 2.0),
            (0.0, 0.0, 0.5, true, 0.0),
            (1.0, 1.0, 0.5, true, 1.0),
            (1.0, f32::NAN, 0.0, true, f32::NAN),
            (1.0, 0.0, f32::NAN, true, f32::NAN),
        ] {
            let mut r = ramp(0.0, duration, elapsed);
            assert_eq!(r.advance(dt), running, "{duration} {elapsed} {dt}");
            if end.is_nan() {
                assert!(r.elapsed.is_nan());
            } else {
                assert_eq!(r.elapsed, end);
            }
        }
    }

    /// SetValue 0x0045ED90: the value at once, unclamped, a running ramp stopped; a name in another case is no float's.
    #[test]
    fn set_value_sets_at_once_and_stops_a_ramp() {
        let mut e = Effect::new(program("e", &[("Amount", 0.0)]), Vec::new());
        let old = Effect::new(program("e", &[("Amount", 1.0)]), Vec::new());
        e.blend_from(&old, 2.0);
        assert!(e.ramp("Amount").is_some());
        assert!(e.set_value("Amount", 40.0));
        assert_eq!(e.float("Amount"), Some(40.0));
        assert!(e.ramp("Amount").is_none());
        assert!(!e.set_value("amount", 1.0));
        assert_eq!(e.float("Amount"), Some(40.0));
    }

    /// BlendFrom 0x0045EDC0: from the other's current value, only where it differs from this one's own value by more
    /// than 1e-6; a duration of 0 sets nothing running (FloatRamp::Begin 0x0045E0E5); a blend over a running ramp
    /// starts it over from the other's value.
    #[test]
    fn a_blend_ramps_from_the_others_value_where_they_differ() {
        let old = Effect::new(program("e", &[("A", 1.0), ("B", 5.0)]), Vec::new());
        let mut new = Effect::new(program("e", &[("A", 3.0), ("B", 5.000_000_5)]), Vec::new());
        new.blend_from(&old, 2.0);
        assert_eq!(new.ramp("A"), Some(ramp(1.0, 2.0, 0.0)));
        assert_eq!(new.ramp("B"), None, "within the least");
        assert_eq!(new.float("A"), Some(1.0), "it reads the old value at first");
        new.begin_frame(1.0);
        assert_eq!(new.float("A"), Some(2.0));
        new.begin_frame(1.0);
        assert_eq!(new.ramp("A"), None);
        assert_eq!(new.float("A"), Some(3.0));
        let mut none = Effect::new(program("e", &[("A", 3.0)]), Vec::new());
        none.blend_from(&old, 0.0);
        assert_eq!(none.ramp("A"), None);
        assert_eq!(none.float("A"), Some(3.0));
    }

    /// FrameBufferEffect::BlendFrom 0x0045F8A0 compares the names with `==` (0x0045F8C1): another case blends nothing.
    #[test]
    fn a_blend_needs_the_same_name_exactly() {
        let old = Effect::new(program("DA_Bloom", &[("A", 1.0)]), Vec::new());
        let mut new = Effect::new(program("da_bloom", &[("A", 3.0)]), Vec::new());
        new.blend_from(&old, 2.0);
        assert_eq!(new.ramp("A"), None);
    }
}
