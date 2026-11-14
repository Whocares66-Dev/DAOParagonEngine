//! The effects' lights: a node's point light ("nplt") as it runs, and the best effect light each mesh takes as its
//! dynamic light.

use crate::render::figure_light::register_colour;
use crate::render::lamp_flicker::{RandomWave, RandomWaveSeed};
use crate::render::vfx::asset::tag;
use crate::render::vfx::playing::{VisualEffect, node_of};
use bevy::prelude::*;

/// A point light of an effect ("nplt") as it runs: its live colour and radius (its clips' tags 24
/// and 25 write them, 0x0053C890), whom it lights (MMHNodeLightAffectDomain: 1 the figures, 0 or
/// 2 the level and its props).
pub(crate) struct LightSim {
    pub(crate) item: usize,
    /// Which copy of a crust hook's subtree it is (see `EmitterSim::copy`).
    pub(crate) copy: usize,
    pub(crate) colour: Vec4,
    pub(crate) radius: f32,
    pub(crate) domain: u32,
    /// The effect's tint where the light takes it (`ObjectNodeLight::Color`, 0x0053CD90), else 1.
    pub(crate) tint: Vec4,
    /// IntensityVariation, period and period delta (bp+0x148, +0x14C, +0x150), and the flicker (+0x1BC) with its
    /// controller, made on the first tick (`Instantiate`, 0x0055FAC0-0x0055FC5B; the layout lamps' maker too).
    pub(crate) wave: (f32, f32, f32),
    pub(crate) flicker: Option<(RandomWave, f32)>,
    /// The node's intensity (+0x1B4), which a cutscene's SetLightIntensity writes (0x0053C880) and the register multiplies
    /// by. INFERRED: 1.0 until then (the colour already holds the blueprint's).
    pub(crate) intensity: f32,
}

/// What a cutscene's light actions (33 radius, 34 intensity, 35 colour: `EC::Cutscene::Actor::SetLightRadius` 0x007D0B80,
/// `SetLightIntensity` 0x007D0C80, `SetLightColor` 0x007D0C00) last wrote to the lights of an actor's model, on the
/// actor's entity; nothing restores them (the reading of the cut's destructors). Its presence is also the priority mark:
/// `Actor::SetModel` (call 0x007DEAA4) marks every light of the model (`MarkPriority`, 0x0053CC30, node +0x194), and
/// nothing clears the mark.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct CutLight {
    pub(crate) radius: Option<f32>,
    pub(crate) intensity: Option<f32>,
    pub(crate) colour: Option<Vec3>,
}

impl LightSim {
    /// A cutscene's writes to this point light (the actions gate on `ILight` kind 1, 0x007D0BCE): the radius always
    /// (`SetRadius` 0x0053D0E0 writes the cell, or the bound row's, which is the same float), the intensity, and the colour
    /// unless a clip's channel is bound to it (`SetColor` 0x0053CE10 skips the store with a track row, 0x0053CE28).
    /// INFERRED: a radius channel bound by a clip keeps the clip's value, as its next key overwrites the cutscene's.
    pub(crate) fn apply_cut(&mut self, cut: &CutLight, bound: &[(usize, u32)]) {
        let has = |tag: u32| bound.contains(&(self.item, tag));
        if let Some(r) = cut.radius.filter(|_| !has(25)) {
            self.radius = r;
        }
        if let Some(i) = cut.intensity {
            self.intensity = i;
        }
        if let Some(c) = cut.colour.filter(|_| !has(24)) {
            self.colour = c.extend(1.0);
        }
    }

    /// `ObjectNodePointLight::GetExportValue` (0x0053C890) as a clip's channel writes through it: tag 24 is the light's
    /// colour (+0x1A0), 25 its radius (+0x1B0); any other tag is the node's (`ObjectNode::GetExportValue` 0x0055DBE0) and
    /// leaves the light as it was. Whether the tag is the light's own. (The owner flag it always clears, 0x0053C8BE, has
    /// nothing to mark here: a light's channels are its own fields.)
    pub(crate) fn get_export_value(&mut self, parameter: u32, value: [f32; 4]) -> bool {
        match parameter {
            tag::LIGHT_COLOUR => self.colour = Vec4::from_array(value),
            tag::LIGHT_RADIUS => self.radius = value[0],
            _ => return false,
        }
        true
    }

    /// One `Update` of the controller (0x008156E0), made first if the variation is above 0 (0x0055FC08), then the
    /// factor the colour register is multiplied by (1.0 for a steady light).
    pub(crate) fn tick(&mut self, dt: f64, seed: &mut paragon_core::random_wave::RandomWaveSeed) -> f32 {
        let (variation, period, delta) = self.wave;
        if self.flicker.is_none() && variation > 0.0 {
            self.flicker = Some((RandomWave::new(1.0, variation, period, delta, seed), 1.0));
        }
        if let Some((wave, factor)) = &mut self.flicker {
            *factor = wave.update(dt, seed);
        }
        self.flicker.as_ref().map_or(1.0, |f| f.1)
    }
}

/// A clip channel's value on the point lights of `item`, every copy of it: an item that is no point light has no
/// `LightSim`, so its tags 24 and 25 drive nothing (only `ObjectNodePointLight::GetExportValue`, 0x0053C890, maps them).
pub(crate) fn drive_lights(lights: &mut [LightSim], item: usize, parameter: u32, value: [f32; 4]) {
    for l in lights.iter_mut().filter(|l| l.item == item) {
        l.get_export_value(parameter, value);
    }
}

/// A mesh lit by an effect's light: its own copy of its material while lit, and the shared one it
/// had, put back when no effect light reaches it.
#[derive(Component)]
pub struct EffectLit<M: Material> {
    shared: Handle<M>,
    own: Handle<M>,
}

/// An effect light as a mesh's dynamic light takes it: its place (Bevy's space), radius, colour.
#[derive(Clone, Copy)]
pub(crate) struct Lamp {
    /// A cutscene actor's model's light: chosen before any other whatever the score (`LightList::LightBefore`, 0x00461EB0).
    marked: bool,
    at: Vec3,
    radius: f32,
    /// The colour register (`LightState::Fill` 0x0046B260): rgb scaled, w Color's own.
    colour: Vec4,
}

/// `LightSlot::Weight` (0x0046A470) of a full slot (0x0046A4AB): the dynamic group's fade is not ported.
const FULL_WEIGHT: f32 = 1.0;

impl Lamp {
    /// An effect light as `LightState::Fill` (0x0046B260, 0x0046B451-0x0046B4E2) gives it to a mesh's dynamic registers:
    /// `ObjectNodeLight::Color` (0x0053CD90: the colour, times the effect's tint where the light takes it) with its rgb
    /// times flicker, intensity and weight (`register_colour`), its w as it is (0x0046B4DE).
    pub(crate) fn of(light: &LightSim, marked: bool, at: Vec3, flicker: f32) -> Self {
        let colour = light.colour * light.tint;
        Lamp {
            marked,
            at,
            radius: light.radius,
            colour: register_colour(colour.truncate(), flicker, light.intensity, FULL_WEIGHT).extend(colour.w),
        }
    }

    /// Its position register, w its reach (`ObjectNodePointLight::Reach` 0x0053C870, 0x0046B472), and its colour register.
    pub(crate) fn registers(&self) -> [Vec4; 2] {
        [self.at.extend(self.radius), self.colour]
    }
}

/// Each mesh's effect light, as the engine chooses one per object into its dynamic light
/// ([9]/[11], `LightList::ChooseFor`, 0x00463E40; lib-agent-2's reading): of the lights of its
/// domain (the figures' for a character, the level's for a level mesh or prop), the best by
/// version 0's score, |intensity| (reach - d) with reach the light's radius plus the object's
/// bounding radius, none past its reach. The shaders read the one ([9]/[11]). The light's
/// colour is the live one times the flicker factor (`flicker * intensity * fade`, 0x0046B482-0x0046B4E2; the choice reads
/// the intensity alone, so does not flicker). Not yet: the 0.25 s fade in and out, CanBeOccluded's room test.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(crate) fn light_meshes(
    mut commands: Commands,
    time: Res<Time>,
    mut seed: ResMut<RandomWaveSeed>,
    mut effects: Query<&mut VisualEffect>,
    cut: Query<&CutLight>,
    globals: Query<&GlobalTransform>,
    statics: Query<(
        Entity,
        &MeshMaterial3d<crate::render::material::DaoStatic>,
        &GlobalTransform,
        &bevy::camera::primitives::Aabb,
        Option<&EffectLit<crate::render::material::DaoStatic>>,
    )>,
    characters: Query<(
        Entity,
        &MeshMaterial3d<crate::render::material::DaoCharacter>,
        &GlobalTransform,
        &bevy::camera::primitives::Aabb,
        Option<&EffectLit<crate::render::material::DaoCharacter>>,
    )>,
    mut static_materials: ResMut<Assets<crate::render::material::DaoStatic>>,
    mut character_materials: ResMut<Assets<crate::render::material::DaoCharacter>>,
) {
    let (mut level, mut figures) = (Vec::new(), Vec::new());
    let dt = time.delta_secs_f64();
    for mut effect in &mut effects {
        let effect = &mut *effect;
        for l in &mut effect.lights {
            // Every controller is updated each frame whatever the node (inferred, as for the layout's lamps).
            if let Ok(cut) = cut.get(effect.owner) {
                l.apply_cut(cut, &effect.bound);
            }
            let flicker = l.tick(dt, &mut seed);
            let Some(at) =
                node_of(&effect.nodes, &effect.extra_nodes, l.item, l.copy).and_then(|n| globals.get(n).ok())
            else {
                continue;
            };
            let lamp = Lamp::of(l, cut.contains(effect.owner), at.translation(), flicker);
            if l.domain == 1 {
                figures.push(lamp);
            } else {
                level.push(lamp);
            }
        }
    }
    light_kind(&mut commands, &statics, &mut static_materials, &level);
    light_kind(&mut commands, &characters, &mut character_materials, &figures);
}

/// The lamp a body of that centre and bounding radius `size` (Bevy's space) takes: of those that reach it, a marked one
/// (`ObjectNodeLight::MarkPriority` 0x0053CC30's mark, ranked first by `LightList::LightBefore` 0x00461EB0) before any
/// other, then the best score.
fn best_lamp(lamps: &[Lamp], centre: Vec3, size: f32) -> Option<&Lamp> {
    lamps
        .iter()
        .filter_map(|l| {
            let reach = l.radius + size;
            let d = l.at.distance(centre);
            (d < reach).then_some(((l.marked, reach - d), l))
        })
        .max_by(|a, b| a.0.0.cmp(&b.0.0).then(a.0.1.total_cmp(&b.0.1)))
        .map(|(_, l)| l)
}

/// The best of `lamps` for a body of that centre and size (Bevy's space), as its dynamic registers: none where no lamp
/// reaches it, its registers then zero (`LightState::Fill` 0x0046B260, 0x0046B4FA-0x0046B53E).
pub(crate) fn best_light(lamps: &[Lamp], centre: Vec3, size: f32) -> Option<[Vec4; 2]> {
    best_lamp(lamps, centre, size).map(Lamp::registers)
}

/// The best lamp of `lamps` for each mesh of a material, given as its dynamic light.
#[allow(clippy::type_complexity)]
fn light_kind<M: crate::render::material::TakesDynamicLight>(
    commands: &mut Commands,
    meshes: &Query<(
        Entity,
        &MeshMaterial3d<M>,
        &GlobalTransform,
        &bevy::camera::primitives::Aabb,
        Option<&EffectLit<M>>,
    )>,
    materials: &mut Assets<M>,
    lamps: &[Lamp],
) {
    for (entity, material, global, aabb, lit) in meshes {
        // A copy put aside by another change of the mesh's material is let go.
        let lit = match lit {
            Some(lit) if lit.own == material.0 => Some(lit),
            Some(lit) => {
                materials.remove(&lit.own);
                commands.entity(entity).remove::<EffectLit<M>>();
                None
            }
            None => None,
        };
        if lamps.is_empty() && lit.is_none() {
            continue;
        }
        let centre = global.transform_point(Vec3::from(aabb.center));
        let size = Vec3::from(aabb.half_extents).length() * global.scale().max_element();
        let best = best_light(lamps, centre, size);
        match (best, lit) {
            (Some(light), Some(lit)) => {
                if materials.get(&lit.own).is_some_and(|m| m.dynamic_light() != light)
                    && let Some(mut m) = materials.get_mut(&lit.own)
                {
                    m.set_dynamic_light(light);
                }
            }
            (Some(light), None) => {
                let Some(mut own) = materials.get(&material.0).cloned() else {
                    continue;
                };
                own.set_dynamic_light(light);
                let own = materials.add(own);
                commands.entity(entity).insert((
                    MeshMaterial3d(own.clone()),
                    EffectLit {
                        shared: material.0.clone(),
                        own,
                    },
                ));
            }
            (None, Some(lit)) => {
                commands
                    .entity(entity)
                    .insert(MeshMaterial3d(lit.shared.clone()))
                    .remove::<EffectLit<M>>();
                materials.remove(&lit.own);
            }
            (None, None) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sim(variation: f32) -> LightSim {
        LightSim {
            item: 0,
            copy: 0,
            colour: Vec4::ONE,
            radius: 5.0,
            domain: 0,
            tint: Vec4::ONE,
            wave: (variation, 0.075, 0.025),
            flicker: None,
            intensity: 1.0,
        }
    }

    /// `LightState::Fill` (0x0046B260, 0x0046B451-0x0046B472): a held dynamic light gives the position register its place
    /// and, in w, its reach (`ObjectNodePointLight::Reach` 0x0053C870, the radius).
    #[test]
    fn fill_0x0046b260_a_dynamic_lights_position_register_holds_its_place_and_reach() {
        let light = sim(0.0);
        let [position, _] = Lamp::of(&light, false, Vec3::new(1.0, 2.0, 3.0), 1.0).registers();
        assert_eq!(position, Vec4::new(1.0, 2.0, 3.0, 5.0));
    }

    /// 0x0046B482-0x0046B4E2: a dynamic light's colour register is Color's (the colour times the effect's tint, 0x0053CD90)
    /// rgb times flicker x intensity x weight, and Color's w as it is, not scaled.
    #[test]
    fn fill_0x0046b260_a_dynamic_lights_colour_is_scaled_but_not_its_w() {
        let mut light = sim(0.0);
        light.colour = Vec4::new(1.0, 2.0, 4.0, 0.5);
        light.tint = Vec4::new(2.0, 2.0, 2.0, 0.5);
        light.intensity = 0.5;
        let [_, colour] = Lamp::of(&light, false, Vec3::ZERO, 0.5).registers();
        assert_eq!(colour, Vec4::new(0.5, 1.0, 2.0, 0.25));
    }

    /// 0x0046B4DE: a light whose Color has w 0 still lights: the w is carried, and the rgb is not gated by it.
    #[test]
    fn fill_0x0046b260_a_dynamic_light_of_zero_w_keeps_its_colour() {
        let mut light = sim(0.0);
        light.colour = Vec4::new(1.0, 0.5, 0.25, 0.0);
        let registers = best_light(&[Lamp::of(&light, false, Vec3::ZERO, 1.0)], Vec3::ZERO, 1.0);
        assert_eq!(
            registers,
            Some([Vec4::new(0.0, 0.0, 0.0, 5.0), Vec4::new(1.0, 0.5, 0.25, 0.0)])
        );
    }

    /// 0x0046B4FA-0x0046B53E: with no dynamic light held, no register is filled: a mesh out of every light's reach takes
    /// none.
    #[test]
    fn fill_0x0046b260_no_dynamic_light_in_reach_gives_no_registers() {
        let lamp = Lamp::of(&sim(0.0), false, Vec3::new(10.0, 0.0, 0.0), 1.0);
        assert_eq!(best_light(&[lamp], Vec3::ZERO, 1.0), None);
        assert_eq!(best_light(&[], Vec3::ZERO, 1.0), None);
        assert!(best_light(&[lamp], Vec3::new(8.0, 0.0, 0.0), 1.0).is_some());
    }

    /// `Instantiate` (0x0055FAC0) makes no controller unless the variation is strictly above 0 (0x0055FC08-0x0055FC15):
    /// 0, a negative value and NaN leave the light steady at 1.0 and take no draw of the shared seed.
    #[test]
    fn a_light_without_variation_is_steady() {
        for steady in [0.0, -0.5, f32::NAN] {
            let mut seed = paragon_core::random_wave::RandomWaveSeed(0);
            let mut light = sim(steady);
            for _ in 0..10 {
                assert_eq!(light.tick(0.016, &mut seed), 1.0);
            }
            assert!(light.flicker.is_none());
            assert_eq!(seed.0, 0);
        }
    }

    /// A light whose variation is above 0 gets one controller (0x0055FC31-0x0055FC5B) on its flicker multiplier, whose
    /// value 1.0 is its base, with the light's variation, period and period delta; the constructor takes three draws.
    #[test]
    fn a_flickering_light_waves_about_one_with_its_own_values() {
        let mut seed = paragon_core::random_wave::RandomWaveSeed(0);
        let mut light = sim(0.3);
        let mut reference_seed = paragon_core::random_wave::RandomWaveSeed(0);
        let mut reference = RandomWave::new(1.0, 0.3, 0.075, 0.025, &mut reference_seed);
        for _ in 0..50 {
            assert_eq!(
                light.tick(0.016, &mut seed),
                reference.update(0.016, &mut reference_seed)
            );
            assert_eq!(seed.0, reference_seed.0);
        }
        // Made once: the second tick keeps the first tick's controller.
        let made = light.flicker.clone().map(|f| f.0);
        light.tick(0.0, &mut seed);
        assert_eq!(light.flicker.map(|f| f.0), made);
    }

    /// The constructor's three draws (0x008155F0) are taken when the controller is made: a first tick within the
    /// cycle takes no more.
    #[test]
    fn making_the_controller_takes_three_draws() {
        let mut seed = paragon_core::random_wave::RandomWaveSeed(0);
        sim(0.3).tick(0.0, &mut seed);
        let mut reference = paragon_core::random_wave::RandomWaveSeed(0);
        RandomWave::new(1.0, 0.3, 0.075, 0.025, &mut reference);
        assert_ne!(seed.0, 0);
        assert_eq!(seed.0, reference.0);
    }

    #[test]
    fn a_cutscene_writes_radius_and_intensity_and_colour_unless_a_clip_holds_it() {
        let mut light = sim(0.0);
        let cut = CutLight {
            radius: Some(9.0),
            intensity: Some(2.0),
            colour: Some(Vec3::new(1.0, 0.5, 0.0)),
        };
        light.apply_cut(&cut, &[(0, 24), (0, 25)]);
        assert_eq!((light.radius, light.intensity), (5.0, 2.0));
        assert_eq!(light.colour, Vec4::ONE);
        light.apply_cut(&cut, &[]);
        assert_eq!(light.radius, 9.0);
        assert_eq!(light.colour, Vec4::new(1.0, 0.5, 0.0, 1.0));
    }

    #[test]
    fn set_intensity_stores_even_when_a_clip_holds_radius_and_colour() {
        let mut light = sim(0.0);
        let cut = CutLight {
            intensity: Some(3.0),
            ..CutLight::default()
        };
        light.apply_cut(&cut, &[(0, 24), (0, 25)]);
        assert_eq!(light.intensity, 3.0);
    }

    #[test]
    fn set_intensity_touches_nothing_else_on_the_light() {
        let mut light = sim(0.3);
        light.tint = Vec4::new(0.5, 0.5, 0.5, 1.0);
        let cut = CutLight {
            intensity: Some(4.0),
            ..CutLight::default()
        };
        light.apply_cut(&cut, &[]);
        assert_eq!(light.intensity, 4.0);
        assert_eq!((light.item, light.copy, light.domain), (0, 0, 0));
        assert_eq!(light.radius, 5.0);
        assert_eq!(light.colour, Vec4::ONE);
        assert_eq!(light.tint, Vec4::new(0.5, 0.5, 0.5, 1.0));
        assert_eq!(light.wave, (0.3, 0.075, 0.025));
        assert!(light.flicker.is_none());
    }

    #[test]
    fn set_intensity_keeps_the_value_as_given() {
        for value in [0.0, -2.5, 1000.0, 0.125] {
            let mut light = sim(0.0);
            let cut = CutLight {
                intensity: Some(value),
                ..CutLight::default()
            };
            light.apply_cut(&cut, &[]);
            assert_eq!(light.intensity, value);
        }
    }

    #[test]
    fn get_export_value_tag_24_is_the_lights_colour() {
        let mut light = sim(0.0);
        assert!(light.get_export_value(tag::LIGHT_COLOUR, [0.25, 0.5, 0.75, 0.5]));
        assert_eq!(light.colour, Vec4::new(0.25, 0.5, 0.75, 0.5));
        assert_eq!(light.radius, 5.0);
    }

    #[test]
    fn get_export_value_tag_25_is_the_lights_radius() {
        let mut light = sim(0.0);
        assert!(light.get_export_value(tag::LIGHT_RADIUS, [12.0, 7.0, 7.0, 7.0]));
        assert_eq!(light.radius, 12.0);
        assert_eq!(light.colour, Vec4::ONE);
    }

    #[test]
    fn get_export_value_other_tags_are_the_nodes_and_leave_the_light() {
        for parameter in [
            tag::ROTATION,
            tag::TRANSLATION,
            tag::SCALE,
            tag::BIRTH_RATE,
            tag::COLOUR_MULTIPLIER,
        ] {
            let mut light = sim(0.0);
            assert!(!light.get_export_value(parameter, [3.0, 3.0, 3.0, 3.0]), "{parameter}");
            assert_eq!((light.colour, light.radius, light.intensity), (Vec4::ONE, 5.0, 1.0));
        }
    }

    #[test]
    fn light_channels_drive_only_point_lights_of_their_item() {
        let mut lights = vec![sim(0.0), sim(0.0), sim(0.0)];
        lights[1].item = 2;
        lights[2].item = 2;
        lights[2].copy = 1;
        // Item 1 is no light: nothing takes its channel.
        drive_lights(&mut lights, 1, tag::LIGHT_RADIUS, [9.0, 0.0, 0.0, 0.0]);
        assert!(lights.iter().all(|l| l.radius == 5.0));
        // Item 2's every copy takes it; item 0's light does not.
        drive_lights(&mut lights, 2, tag::LIGHT_RADIUS, [9.0, 0.0, 0.0, 0.0]);
        assert_eq!(lights.iter().map(|l| l.radius).collect::<Vec<_>>(), [5.0, 9.0, 9.0]);
    }

    #[test]
    fn get_export_value_gob_tags_are_not_the_lights() {
        // The base marks tags 2-5 and 26 as the owner's (0x0055DC51); the point light clears that mark (0x0053C8BE), and
        // none of them is the light's own.
        for parameter in [2, 3, tag::GOB_ROTATION, tag::GOB_TRANSLATION, 26] {
            let mut light = sim(0.0);
            assert!(!light.get_export_value(parameter, [2.0; 4]), "{parameter}");
            assert_eq!((light.colour, light.radius), (Vec4::ONE, 5.0));
        }
    }

    #[test]
    fn a_light_with_variation_flickers_within_it() {
        let mut seed = paragon_core::random_wave::RandomWaveSeed(0);
        let mut light = sim(0.3);
        let seen: Vec<f32> = (0..200).map(|_| light.tick(0.016, &mut seed)).collect();
        assert!(seen.iter().all(|v| (0.7 - 1e-4..=1.3 + 1e-4).contains(v)));
        assert!(seen.windows(2).any(|w| w[0] != w[1]));
    }

    fn lamp(marked: bool, x: f32) -> Lamp {
        let mut light = sim(0.0);
        light.radius = 10.0;
        Lamp::of(&light, marked, Vec3::new(x, 0.0, 0.0), 1.0)
    }

    /// `ObjectNodeLight::MarkPriority` (0x0053CC30): a marked light is chosen before any unmarked one whatever their scores
    /// (the mark is what `LightList::LightBefore` 0x00461EB0 ranks first); out of reach it is not chosen; among the unmarked
    /// the best score wins.
    #[test]
    fn mark_priority_0x0053cc30_a_marked_lamp_is_chosen_before_a_better_scored_one() {
        let lamps = [lamp(false, 1.0), lamp(true, 8.0), lamp(false, 0.5)];
        let best = best_lamp(&lamps, Vec3::ZERO, 0.0).unwrap();
        assert!(best.marked);
        assert_eq!(best.at.x, 8.0);
        let lamps = [lamp(false, 1.0), lamp(true, 30.0)];
        assert!(!best_lamp(&lamps, Vec3::ZERO, 0.0).unwrap().marked);
        let lamps = [lamp(false, 4.0), lamp(false, 1.0)];
        assert_eq!(best_lamp(&lamps, Vec3::ZERO, 0.0).unwrap().at.x, 1.0);
    }

    /// `MarkPriority` (0x0053CC30) stores only the mark byte: the light's colour, radius and intensity stay as they were.
    #[test]
    fn mark_priority_0x0053cc30_changes_nothing_else_on_the_light() {
        let mut light = sim(0.0);
        light.intensity = 2.0;
        light.apply_cut(&CutLight::default(), &[]);
        assert_eq!((light.colour, light.radius, light.intensity), (Vec4::ONE, 5.0, 2.0));
    }

    /// `ObjectNodePointLight::SetRadius` (0x0053D0E0): an unbound light takes the cutscene's radius as given, with no clamp
    /// or check (0x0053D104).
    #[test]
    fn set_radius_0x0053d0e0_unbound_takes_the_cutscenes_radius() {
        for value in [7.25, 0.0, -2.0, 1000.0] {
            let mut light = sim(0.0);
            let cut = CutLight {
                radius: Some(value),
                ..CutLight::default()
            };
            light.apply_cut(&cut, &[]);
            assert_eq!(light.radius, value);
        }
    }

    /// `SetRadius` (0x0053D0E0) writes the same float a clip's radius channel drives: while the channel is bound, its next
    /// evaluation writes it again, so the clip's radius shows.
    #[test]
    fn set_radius_0x0053d0e0_bound_shows_the_clips_radius() {
        let mut light = sim(0.0);
        let cut = CutLight {
            radius: Some(9.0),
            ..CutLight::default()
        };
        let bound = [(0, tag::LIGHT_RADIUS)];
        for _ in 0..2 {
            drive_lights(
                std::slice::from_mut(&mut light),
                0,
                tag::LIGHT_RADIUS,
                [3.0, 0.0, 0.0, 0.0],
            );
            light.apply_cut(&cut, &bound);
            assert_eq!(light.radius, 3.0);
        }
    }

    /// `SetRadius` (0x0053D0E0) stores the radius alone: a colour channel bound on the item keeps colour and intensity.
    #[test]
    fn set_radius_0x0053d0e0_writes_only_the_radius() {
        let mut light = sim(0.0);
        light.intensity = 2.0;
        light.colour = Vec4::new(0.5, 0.5, 0.5, 1.0);
        let cut = CutLight {
            radius: Some(8.0),
            ..CutLight::default()
        };
        light.apply_cut(&cut, &[(0, tag::LIGHT_COLOUR)]);
        assert_eq!(light.radius, 8.0);
        assert_eq!((light.colour, light.intensity), (Vec4::new(0.5, 0.5, 0.5, 1.0), 2.0));
    }

    /// `SetRadius` (0x0053D0E0): a radius channel bound on another item does not hold this light's radius.
    #[test]
    fn set_radius_0x0053d0e0_ignores_a_channel_bound_on_another_item() {
        let mut light = sim(0.0);
        let cut = CutLight {
            radius: Some(8.0),
            ..CutLight::default()
        };
        light.apply_cut(&cut, &[(1, tag::LIGHT_RADIUS)]);
        assert_eq!(light.radius, 8.0);
    }
}
