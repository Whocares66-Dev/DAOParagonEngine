//! The level wind sample, gust and calm timing, and the cloth random stream.

use paragon_math::math::Vec3;

mod channel;

use channel::Channel;

/// The world sample interval the cloth's blueprint gives (0x00AFB900): the level's wind is read once per cloth.
const SAMPLE_INTERVAL: f32 = 10000.0;

/// A level's `.wnd` cloth block, as DAOLib's reader gives it (the app fills it from the file).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ClothWindBlock {
    pub response: f32,
    pub response_limit: f32,
    pub strength: f32,
    pub gust_strength: [f32; 2],
    pub gust_duration: [f32; 2],
    pub gust_interval: [f32; 2],
    pub gust_direction_change: f32,
    pub gust_axis_ratio: [f32; 3],
    /// The level's wind, `WndStrength` and `WndDirection`.
    pub world_strength: f32,
    pub world_direction: [f32; 3],
}

/// The generator of `RandomFloatInRange` and the gust directions: MSVC's `rand` on its own stream (\[0x00C32238\],
/// 0x00586770), never seeded in the game; the seed is inferred.
#[derive(Debug, Clone)]
pub struct ClothRandom(u32);

impl Default for ClothRandom {
    fn default() -> Self {
        Self(1)
    }
}

impl ClothRandom {
    fn raw(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(0x343FD).wrapping_add(0x269EC3);
        ((self.0 >> 16) & 0x7FFF) as f32
    }

    /// `RandomFloatInRange` (0x00586770): the next 15 bits times the double at 0x00AF7EB0 (1/32767 as a float,
    /// widened), kept as a float (0x00586791-0x0058679A), then `(most - least) * that + least` on the x87, rounded to a
    /// float once (0x0058679D-0x005867B0).
    fn random_float_in_range(&mut self, [least, most]: [f32; 2]) -> f32 {
        let unit = (f64::from(self.raw()) * paragon_math::random::UNIT_SCALE) as f32;
        ((f64::from(most) - f64::from(least)) * f64::from(unit) + f64::from(least)) as f32
    }

    /// A gust direction component (`ClothWind::Update` 0x00586983-0x005869EB): the 15 bits times the double at
    /// 0x00AF7EB8 (2/32767 as a float, widened; read at 0x0058698D), less 1, rounded to a float once.
    fn signed(&mut self) -> f32 {
        (f64::from(self.raw()) * paragon_math::random::SIGNED_UNIT_SCALE - 1.0) as f32
    }
}

/// A cloth's wind (`GraphicsStructures::ClothWind`, 0x005867C0 and 0x00586850): a base wind taken from the level once,
/// and a train of gusts and calms over it, smoothed by four channels (strength and the direction's three).
#[derive(Debug, Clone, Default)]
pub struct GustTrain {
    block: ClothWindBlock,
    /// Seconds to the next sample of the level (+0x5C): 0 at the start, so the first update samples.
    sample_in: f32,
    /// The base direction (+0x00) and strength (+0x60).
    direction: Vec3,
    base_strength: f32,
    /// The current gust's extra strength (+0x64), the seconds left of the gust or calm (+0x68), whether in a gust
    /// (+0x6C) and its direction offset (+0x70).
    extra: f32,
    left: f32,
    in_gust: bool,
    offset: Vec3,
    strength: Channel,
    axes: [Channel; 3],
}

impl GustTrain {
    /// A train over the level's `.wnd` (flags +0x50, +0x51 and +0x52 on, as every cloth's blueprint leaves them
    /// 0x0058E581-0x0058E599). With no wind file, nothing blows.
    ///
    /// The state is `ClothWind::ClothWind`'s (0x005867C0): the direction (+0x00) and everything else zero, and its
    /// `Reset` (0x005864E0, called at 0x00586847) leaves the gust, the sample countdown and all four channels zero.
    pub fn new(block: ClothWindBlock) -> Self {
        Self {
            block,
            ..Self::default()
        }
    }

    /// The level's block this train was made over.
    pub fn block(&self) -> &ClothWindBlock {
        &self.block
    }

    /// `SampleWorldWind` (0x005865F0): the base direction is the gust offset (+0x70) plus the level's, normalised by
    /// `Vector3::Normalized` (0x00451A30, called at 0x00586727: (1, 0, 0) for a squared length of 1e-6 or less), and
    /// set as the three direction channels' targets (+0x90, +0xA0, +0xB0); the base strength (+0x60) is the level's
    /// (+0x58) times the block's (+0x18).
    pub fn sample_world_wind(&mut self) {
        let world = Vec3::from_array(self.block.world_direction);
        self.direction = (self.offset + world).normalized();
        self.base_strength = self.block.world_strength * self.block.strength;
        self.aim(self.direction);
    }

    /// `direction`'s x, y and z made the three direction channels' targets.
    fn aim(&mut self, direction: Vec3) {
        for (channel, value) in self.axes.iter_mut().zip(direction.to_array()) {
            channel.target = value;
        }
    }

    /// `ClothWind::Update` (0x00586850): the time left of the gust or calm and the sample countdown go down by dt; a
    /// countdown below 0 samples the level (0x00586895-0x005868AB, a NaN does not). Time left below 0 (0x005868B4, a
    /// NaN is not) ends a gust (no extra strength, the base direction as the targets, no offset, a calm of the
    /// interval's length) or ends a calm (a gust's strength and length drawn, its offset the normalised random
    /// direction times the direction change, the targets the base direction plus the offset, normalised). Then the
    /// strength's target is the extra plus the base, and all four channels advance by dt.
    pub fn update(&mut self, dt: f32, random: &mut ClothRandom) {
        self.left -= dt;
        self.sample_in -= dt;
        if self.sample_in < 0.0 {
            self.sample_world_wind();
            self.sample_in = SAMPLE_INTERVAL;
        }
        if self.left < 0.0 {
            if self.in_gust {
                // A calm: no extra strength, the base direction again.
                self.extra = 0.0;
                self.aim(self.direction);
                self.offset = Vec3::ZERO;
                self.left = random.random_float_in_range(self.block.gust_interval);
                self.in_gust = false;
            } else {
                self.extra = random.random_float_in_range(self.block.gust_strength);
                self.left = random.random_float_in_range(self.block.gust_duration);
                // The draws r1, r2, r3 go to z, y, x of the axis ratio's vector (0x0058694D-0x005869FF).
                let (r1, r2, r3) = (random.signed(), random.signed(), random.signed());
                let [ratio_x, ratio_y, ratio_z] = self.block.gust_axis_ratio;
                // Normalised by `Vector3::Normalized` (CALL 0x00451A30 at 0x00586A02: (1, 0, 0) when too short), then
                // scaled by the direction change and kept so (0x00586A0D-0x00586A2F): the offset a later sample adds.
                let unit = Vec3::new(r3 * ratio_x, r2 * ratio_y, r1 * ratio_z).normalized();
                self.offset = unit * self.block.gust_direction_change;
                // The base direction plus the offset, normalised likewise (0x00586A32-0x00586A4A).
                self.aim((self.offset + self.direction).normalized());
                self.in_gust = true;
            }
        }
        self.strength.target = self.extra + self.base_strength;
        let (response, limit) = (self.block.response, self.block.response_limit);
        self.strength.advance(dt, response, limit);
        for channel in &mut self.axes {
            channel.advance(dt, response, limit);
        }
    }

    /// `GetWindVector` (0x005865B0): the direction channels each times the strength channel; the direction is not
    /// renormalised after the smoothing.
    pub fn get_wind_vector(&self) -> Vec3 {
        Vec3::new(self.axes[0].current, self.axes[1].current, self.axes[2].current) * self.strength.current
    }
}

#[cfg(test)]
mod tests;
