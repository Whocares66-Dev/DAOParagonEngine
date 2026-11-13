//! A lamp's flicker: the one model of a lamp's intensity factor.
//!
//! The engine's point light node keeps a flicker multiplier at +0x1BC (1.0 from the constructor, 0x0053CCB4-0x0053CD09), and
//! the light state multiplies the colour register's rgb by `flicker * intensity (+0x1B4) * fade` (`LightState::Fill`,
//! 0x0046B482-0x0046B4E2 for the static group, 0x0046B607 for the dynamic one). The scores that choose the lamps read the
//! intensity (+0x1B4, 0x0053D3B2) and never the flicker, so the choice (figure_light.rs `choose`) does not flicker.
//!
//! The blueprint's instance maker (`ObjectNodePointLightBlueprint::Instantiate`, 0x0055FAC0) makes the node's
//! `Animation::RandomWaveController<float>` (constructor 0x008155F0, `Update` 0x008156E0) only when IntensityVariation
//! (bp+0x148) is above 0 (`fcomp`, `test ah, 5`, `jp`, 0x0055FC08-0x0055FC15), aimed at the node's +0x1BC, with the
//! variation, the period (bp+0x14C) and the period delta (bp+0x150) (0x0055FC31-0x0055FC5B). Layout lamps and effect
//! lamps are made by the same function; this module covers the layout's (the figures' fills and the level's lamps).
//!
//! The wave, as read: a random number is `(rand15 * 2^-14 * (1 + 2^-19)) - 1` (the double at 0x00AF7EB8), in [-1, 1), from
//! the C runtime's generator `seed * 0x343FD + 0x269EC3`, `(seed >> 16) & 0x7FFF`, one seed for all controllers
//! (`Animation::g_randomWaveSeed` 0x00C39778, in the data as 0, touched by nothing else). The constructor draws three:
//! the first cycle's length `period + r * delta` (a double), the value to start from `base + r * variation * base` and the
//! value to go to, likewise. `Update(dt)` adds dt to the time gone; while the time is within the cycle it writes
//! `from * (1 - h) + to * h`, h the smoothstep `x * x * (3 - 2x)` (the 3.0 at 0x00AF0C38) of x = time / cycle. Past the
//! cycle's end the time goes to 0 (no carry), the cycle is redrawn, `from` takes `to`, `to` is redrawn, and `from` is written.
//!
//! **The ease is broken in vanilla and the quirk is kept**: the clamp of x (0x00815791-0x008157B3) takes the branch that
//! stores 0 whenever x is not above 1 (and a time within the cycle never is), so h is always 0 and the light holds `from`
//! the whole cycle, then steps to the next value at the cycle's end (the ease DAOLib's fix/LightFlicker.cpp restores is a
//! later improvement). Hence a torch steps between brightnesses, each held for a cycle (the data's, mostly 0.075 s give or
//! take 0.025: a strobe, as the original's).
//!
//! INFERRED: the controller is updated every frame by the frame's seconds whatever the lamp's visibility (the owner's
//! controller list, +0x1AC, is ticked by the object's per-frame build, not read); the initial value `*param_2` is the
//! node's own +0x1BC, 1.0 (0x0055FC3E: `lea edx, [edi+0x1BC]` is pushed twice); the order the controllers are made in,
//! which the shared seed makes matter to the exact sequence, is this port's (the lamps' order in the level), so the
//! sequence differs from the game's though the distribution is the same.
//!
//! Lightmaps do not flicker: they are baked textures of the level's meshes, which nothing in the light state's fill touches;
//! only the (up to three) lamp registers of a mesh carry the factor. The effects' lamps (vfx/lights.rs) are not covered.

use crate::render::material::{set_static_instance_colours, static_instance_feeds};
use crate::world::level::LevelLights;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

/// `2^-14 * (1 + 2^-19)`, the double at 0x00AF7EB8 a 15-bit random number is scaled by.
const SCALE: f64 = 6.103_701_895_199_438e-5;

/// The generator's seed, `Animation::g_randomWaveSeed` (0x00C39778), 0 at the start.
#[derive(Resource, Default)]
pub(crate) struct RandomWaveSeed(pub u32);

impl RandomWaveSeed {
    /// One draw in [-1, 1) (the constructor's and `Update`'s `rand * 2^-14 - 1`).
    fn draw(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(0x343FD).wrapping_add(0x269EC3);
        let r = (self.0 >> 16) & 0x7FFF;
        (f64::from(r) * SCALE - 1.0) as f32
    }
}

/// `Animation::RandomWaveController<float>` (0x30 bytes): its target is [`LampFlicker::factor`].
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RandomWave {
    base: f32,
    variation: f32,
    period: f32,
    period_delta: f32,
    from: f32,
    to: f32,
    cycle: f64,
    time: f64,
}

impl RandomWave {
    /// The constructor (0x008155F0): three draws, cycle length, `from`, `to`.
    pub(crate) fn new(base: f32, variation: f32, period: f32, period_delta: f32, seed: &mut RandomWaveSeed) -> Self {
        let cycle = f64::from(seed.draw() * period_delta + period);
        let amplitude = base * variation;
        let from = seed.draw() * amplitude + base;
        let to = amplitude * seed.draw() + base;
        Self {
            base,
            variation,
            period,
            period_delta,
            from,
            to,
            cycle,
            time: 0.0,
        }
    }

    /// `Update` (0x008156E0): the value written to the target after `dt` seconds.
    pub(crate) fn update(&mut self, dt: f64, seed: &mut RandomWaveSeed) -> f32 {
        self.time += dt;
        if self.time <= self.cycle {
            let x = quirk_clamp((self.time / self.cycle) as f32);
            let h = x * x * (3.0 - 2.0 * x);
            return (1.0 - h) * self.from + self.to * h;
        }
        self.time = 0.0;
        self.cycle = f64::from(seed.draw() * self.period_delta + self.period);
        self.from = self.to;
        self.to = self.variation * self.base * seed.draw() + self.base;
        self.from
    }
}

/// The clamp of x as vanilla compiles it (0x00815791-0x008157B3): the branch for "x not above 1" stores 0, and so does
/// "x not below 0" after it, whatever x (a number that is not one fails both compares and also stores 0), so the share
/// is always 0 and the ease never leaves its first value. Kept as the game has it.
fn quirk_clamp(_x: f32) -> f32 {
    0.0
}

/// Which lamp of the level a flicker is: an index into `LevelLights`' lamps (the level's) or fills (the figures').
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum LampSlot {
    Lamp(usize),
    Fill(usize),
}

/// A lamp that flickers, on its entity: the factor its colour register is multiplied by (+0x1BC), 1.0 until it is first
/// updated. A lamp with no IntensityVariation above 0 has none of these and is steady.
#[derive(Component, Clone, Debug)]
pub(crate) struct LampFlicker {
    pub(crate) slot: LampSlot,
    pub(crate) factor: f32,
    wave: RandomWave,
}

impl LampFlicker {
    /// The flicker a lamp of that variation, period and period delta has, if any (only above 0, 0x0055FC08).
    pub(crate) fn of(
        slot: LampSlot,
        variation: f32,
        period: f32,
        period_delta: f32,
        seed: &mut RandomWaveSeed,
    ) -> Option<Self> {
        (variation > 0.0).then(|| Self {
            slot,
            factor: 1.0,
            wave: RandomWave::new(1.0, variation, period, period_delta, seed),
        })
    }
}

/// The factors of the lamps that flicker; one that is missing is steady, 1.0.
#[derive(Default)]
pub(crate) struct Factors(HashMap<LampSlot, f32>);

impl Factors {
    pub(crate) fn of(flickers: &Query<&LampFlicker>) -> Self {
        Self(flickers.iter().map(|f| (f.slot, f.factor)).collect())
    }

    pub(crate) fn get(&self, slot: LampSlot) -> f32 {
        self.0.get(&slot).copied().unwrap_or(1.0)
    }
}

pub struct LampFlickerPlugin;

impl Plugin for LampFlickerPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<RandomWaveSeed>()
            .add_systems(Update, advance)
            .add_systems(
                PostUpdate,
                vanilla_statics.before(bevy::light::SimulationLightSystems::CheckLightVisibility),
            );
    }
}

/// Every flickering lamp's controller, one `Update` a frame.
fn advance(time: Res<Time>, mut seed: ResMut<RandomWaveSeed>, mut lamps: Query<&mut LampFlicker>) {
    let dt = time.delta_secs_f64();
    for mut lamp in &mut lamps {
        lamp.factor = lamp.wave.update(dt, &mut seed);
    }
}

/// The factor on the colour registers of the level's static meshes that a flickering lamp feeds (their
/// rows of the instance buffer, the lamps of their registers in order). The figures' are set where they are chosen
/// (figure_light.rs).
fn vanilla_statics(
    flickers: Query<&LampFlicker, Changed<LampFlicker>>,
    all: Query<&LampFlicker>,
    lights: Option<Res<LevelLights>>,
) {
    let (Some(lights), true) = (lights, !flickers.is_empty()) else {
        return;
    };
    let factors = Factors::of(&all);
    for (row, fed_by) in static_instance_feeds() {
        if !fed_by.iter().any(|&i| factors.0.contains_key(&LampSlot::Lamp(i))) {
            continue;
        }
        let colours: Vec<Vec4> = fed_by
            .iter()
            .take(4)
            .map(|&i| {
                lights.lamp(i).map_or(Vec4::ZERO, |lamp| {
                    (lamp.colour * factors.get(LampSlot::Lamp(i))).extend(1.0)
                })
            })
            .collect();
        set_static_instance_colours(row, &colours);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_generator_is_the_c_runtime_s() {
        let mut seed = RandomWaveSeed(0);
        // 0 * 0x343FD + 0x269EC3 = 0x269EC3; >> 16 = 0x26; & 0x7FFF = 38.
        let first = seed.draw();
        assert_eq!(seed.0, 0x0026_9EC3);
        assert!((first - (38.0 * 6.1037e-5 - 1.0)).abs() < 1e-4);
    }

    #[test]
    fn the_ease_is_broken_as_vanilla_s_is() {
        let mut seed = RandomWaveSeed(0);
        let mut wave = RandomWave::new(1.0, 0.4, 0.075, 0.025, &mut seed);
        let from = wave.from;
        // Within a cycle every call writes `from`: the share x is clamped to 0.
        for _ in 0..3 {
            assert_eq!(wave.update(0.001, &mut seed), from);
        }
        // Past the end the next value is stepped to, at once.
        let to = wave.to;
        let stepped = wave.update(1.0, &mut seed);
        assert_eq!(stepped, to);
        assert_eq!(wave.time, 0.0);
        assert_ne!(wave.to, to);
    }

    #[test]
    fn a_value_stays_within_the_variation() {
        let mut seed = RandomWaveSeed(0);
        let mut wave = RandomWave::new(1.0, 0.3, 0.075, 0.025, &mut seed);
        for _ in 0..1000 {
            let v = wave.update(0.02, &mut seed);
            assert!((0.7 - 1e-4..=1.3 + 1e-4).contains(&v), "{v}");
        }
    }

    /// `Instantiate` (0x0055FAC0) makes the controller only for a variation strictly above 0 (`fldz`, `fcomp`,
    /// `test ah, 5`, `jp`, 0x0055FC08-0x0055FC15): 0, a negative value and NaN make none, and use no draw.
    #[test]
    fn only_a_variation_above_zero_flickers() {
        let mut seed = RandomWaveSeed(0);
        for steady in [0.0, -1.0, f32::NAN] {
            assert!(LampFlicker::of(LampSlot::Lamp(0), steady, 0.075, 0.025, &mut seed).is_none());
        }
        assert_eq!(seed.0, 0);
        assert!(LampFlicker::of(LampSlot::Lamp(0), 0.1, 0.075, 0.025, &mut seed).is_some());
    }

    /// The controller (0x0055FC31-0x0055FC5B) aims at the node's flicker multiplier, 1.0, given as its initial value
    /// too, with the lamp's variation, period and period delta; its constructor (0x008155F0) takes three draws.
    #[test]
    fn a_flickering_lamp_starts_at_factor_one_and_waves_about_one() {
        let mut seed = RandomWaveSeed(0);
        let lamp = LampFlicker::of(LampSlot::Fill(2), 0.4, 0.075, 0.025, &mut seed).unwrap();
        assert_eq!(lamp.factor, 1.0);
        assert_eq!(lamp.slot, LampSlot::Fill(2));
        let mut reference = RandomWaveSeed(0);
        assert_eq!(lamp.wave, RandomWave::new(1.0, 0.4, 0.075, 0.025, &mut reference));
        let mut three = RandomWaveSeed(0);
        for _ in 0..3 {
            three.draw();
        }
        assert_eq!(seed.0, three.0);
    }
}
