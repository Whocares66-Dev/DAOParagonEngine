//! The effects' lights: a node's point light ("nplt") as it runs, and the best effect light each mesh takes as its
//! dynamic light.

use crate::render::figure_light::register_colour;
use crate::render::lamp_flicker::RandomWaveSeed;
use crate::render::vfx::playing::{VisualEffect, node_of};
use bevy::prelude::*;
use paragon_core::rendering::effect_light::LightSim;

/// What a cutscene's light actions (33 radius, 34 intensity, 35 colour: `EC::Cutscene::Actor::SetLightRadius` 0x007D0B80,
/// `SetLightIntensity` 0x007D0C80, `SetLightColor` 0x007D0C00) last wrote to the lights of an actor's model, on the
/// actor's entity; nothing restores them (the reading of the cut's destructors). Its presence is also the priority mark:
/// `Actor::SetModel` (call 0x007DEAA4) marks every light of the model (`MarkPriority`, 0x0053CC30, node +0x194), and
/// nothing clears the mark.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct CutLight(pub(crate) paragon_core::conversation::cutscene::step::Light);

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
    /// `ObjectNodeLight::Color` (0x0053CD90, core's `LightSim::color`) with its rgb times flicker, intensity and weight
    /// (`register_colour`), its w as it is (0x0046B4DE).
    pub(crate) fn of(light: &LightSim, marked: bool, at: Vec3, flicker: f32) -> Self {
        let colour = Vec4::from_array(light.color());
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
pub(crate) fn light_meshes(
    mut commands: Commands,
    time: Res<Time>,
    mut seed: ResMut<RandomWaveSeed>,
    mut effects: Query<&mut VisualEffect>,
    cut: Query<&CutLight>,
    globals: Query<&GlobalTransform>,
    statics: Query<(
        Entity,
        &MeshMaterial3d<crate::render::material::static_mesh::DaoStatic>,
        &GlobalTransform,
        &bevy::camera::primitives::Aabb,
        Option<&EffectLit<crate::render::material::static_mesh::DaoStatic>>,
    )>,
    characters: Query<(
        Entity,
        &MeshMaterial3d<crate::render::material::character::DaoCharacter>,
        &GlobalTransform,
        &bevy::camera::primitives::Aabb,
        Option<&EffectLit<crate::render::material::character::DaoCharacter>>,
    )>,
    mut static_materials: ResMut<Assets<crate::render::material::static_mesh::DaoStatic>>,
    mut character_materials: ResMut<Assets<crate::render::material::character::DaoCharacter>>,
    lights: Option<Res<crate::world::level::lights::LevelLights>>,
) {
    let (mut level, mut figures) = (Vec::new(), Vec::new());
    let dt = time.delta_secs_f64();
    for mut effect in &mut effects {
        let effect = &mut *effect;
        for l in &mut effect.lights {
            // Every controller is updated each frame whatever the node (inferred, as for the layout's lamps).
            if let Ok(cut) = cut.get(effect.owner) {
                l.apply_cut(&cut.0, &effect.bound);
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
    // The dynamic lists' limit (the level's +0xC and the figures' +0x84, `ApplyQuality` 0x00462210): at graphics detail 0
    // they hold none, so no mesh takes an effect's light (and one that had it lets it go).
    if lights.is_some_and(|l| l.limits.dynamic == 0) {
        level.clear();
        figures.clear();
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
            colour: [1.0; 4],
            radius: 5.0,
            domain: 0,
            tint: [1.0; 4],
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
        light.colour = [1.0, 2.0, 4.0, 0.5];
        light.tint = [2.0, 2.0, 2.0, 0.5];
        light.intensity = 0.5;
        let [_, colour] = Lamp::of(&light, false, Vec3::ZERO, 0.5).registers();
        assert_eq!(colour, Vec4::new(0.5, 1.0, 2.0, 0.25));
    }

    /// 0x0046B4DE: a light whose Color has w 0 still lights: the w is carried, and the rgb is not gated by it.
    #[test]
    fn fill_0x0046b260_a_dynamic_light_of_zero_w_keeps_its_colour() {
        let mut light = sim(0.0);
        light.colour = [1.0, 0.5, 0.25, 0.0];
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
}
