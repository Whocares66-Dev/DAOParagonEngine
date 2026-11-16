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
//! The wave itself, its generator and its broken ease are core's (`paragon_core::rendering::random_wave`).
//!
//! INFERRED: the controller is updated every frame by the frame's seconds whatever the lamp's visibility (the owner's
//! controller list, +0x1AC, is ticked by the object's per-frame build, not read); the initial value `*param_2` is the
//! node's own +0x1BC, 1.0 (0x0055FC3E: `lea edx, [edi+0x1BC]` is pushed twice); the order the controllers are made in,
//! which the shared seed makes matter to the exact sequence, is this port's (the lamps' order in the level), so the
//! sequence differs from the game's though the distribution is the same.
//!
//! Lightmaps do not flicker: they are baked textures of the level's meshes, which nothing in the light state's fill touches;
//! only the (up to three) lamp registers of a mesh carry the factor. The effects' lamps (vfx/lights.rs) are not covered.

use crate::render::material::{static_mesh::set_static_instance_colours, static_mesh::static_instance_feeds};
use crate::world::level::lights::LevelLights;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

use paragon_core::rendering::random_wave::RandomWave;

/// The generator's seed, `Animation::g_randomWaveSeed` (0x00C39778), 0 at the start: core's, as the app's resource.
#[derive(Resource, Default)]
pub(crate) struct RandomWaveSeed(pub paragon_core::rendering::random_wave::RandomWaveSeed);

impl std::ops::Deref for RandomWaveSeed {
    type Target = paragon_core::rendering::random_wave::RandomWaveSeed;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for RandomWaveSeed {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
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
        seed: &mut paragon_core::rendering::random_wave::RandomWaveSeed,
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
    use paragon_core::rendering::random_wave::RandomWaveSeed;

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
