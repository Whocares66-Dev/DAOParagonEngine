use super::Header;

/// One key of a curve.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AnimKey {
    /// Seconds, from before the line's start.
    pub time: f32,
    /// About 0 to 1.
    pub value: f32,
    /// Value per second.
    pub slope_in: f32,
    /// Value per second.
    pub slope_out: f32,
}

/// Curve interpolation mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum Interpolation {
    /// Cubic Hermite, by the keys' slopes.
    #[default]
    Hermite = 0,
    Linear = 1,
}

/// A curve over one face graph node, named by it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AnimCurve {
    pub node_name: String,
    /// An [`Interpolation`] value, kept as read.
    pub interpolation: u32,
    pub keys: Vec<AnimKey>,
}

impl AnimCurve {
    /// Returns the curve's value at a time as `FxAnimCurve::Evaluate` (0x00A16890) does: 0 with no keys, the first
    /// value before the first key, the last after the last.
    pub fn evaluate(&self, time: f32) -> f32 {
        if self.keys.is_empty() {
            return 0.0;
        }
        if time <= self.keys[0].time || self.keys.len() == 1 {
            return self.keys[0].value;
        }
        if time >= self.keys[self.keys.len() - 1].time {
            return self.keys[self.keys.len() - 1].value;
        }
        // The first key past the time, so the one before it has time[i] <= t < time[i + 1].
        let after = self.keys.partition_point(|k| k.time <= time);
        if after == 0 {
            return self.keys[0].value;
        }
        if after >= self.keys.len() {
            return self.keys[self.keys.len() - 1].value;
        }
        let k0 = &self.keys[after - 1];
        let k1 = &self.keys[after];
        let dt = k1.time - k0.time;
        if dt <= 0.0 || dt.is_nan() {
            return k0.value;
        }
        let s = (time - k0.time) / dt;
        let d = k1.value - k0.value;
        if self.interpolation == Interpolation::Linear as u32 {
            return k0.value + (s * d);
        }
        // Any type other than Hermite (0) or Linear (1) gives 0 between keys.
        if self.interpolation != Interpolation::Hermite as u32 {
            return 0.0;
        }
        let m0 = k0.slope_out * dt;
        let m1 = k1.slope_in * dt;
        let cubic = (m0 + m1) - (2.0 * d);
        let quadratic = ((3.0 * d) - (2.0 * m0)) - m1;
        k0.value + (s * (m0 + (s * (quadratic + (s * cubic)))))
    }
}

/// A bone's weight in an animation; none are in the game's files.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AnimBoneWeight {
    pub bone: String,
    pub weight: f32,
}

/// An animation: the curves of one line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Anim {
    pub name: String,
    pub curves: Vec<AnimCurve>,
    /// Seconds.
    pub blend_in: f32,
    /// Seconds.
    pub blend_out: f32,
    pub bone_weights: Vec<AnimBoneWeight>,
    /// Empty in every file.
    pub reserved1: String,
    pub reserved2: String,
    /// `0xFFFFFFFF` in every file.
    pub tail: u32,
}

impl Anim {
    /// Returns the latest key's time over the curves, 0 with none.
    pub fn end_time(&self) -> f32 {
        let mut end = 0.0_f32;
        for c in &self.curves {
            if let Some(last) = c.keys.last() {
                end = end.max(last.time);
            }
        }
        end
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AnimGroup {
    pub name: String,
    pub anims: Vec<Anim>,
}

/// What an `.fxe` holds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AnimSet {
    pub header: Header,
    /// The line, e.g. `"100007_m"`.
    pub name: String,
    pub second_slot: u32,
    pub groups: Vec<AnimGroup>,
}
