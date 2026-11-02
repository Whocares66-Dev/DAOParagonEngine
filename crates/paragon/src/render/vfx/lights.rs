//! The effects' lights: a node's point light ("nplt") as it runs, the enhanced path's light for it, and the best
//! effect light each mesh takes as its dynamic light.

use crate::render::vfx::playing::VisualEffect;
use bevy::prelude::*;

/// A point light of an effect ("nplt") as it runs: its live colour and radius (its clips' tags 24
/// and 25 write them, 0x0053C890), whom it lights (MMHNodeLightAffectDomain: 1 the figures, 0 or
/// 2 the level and its props), and the enhanced path's light for it.
pub(crate) struct LightSim {
    pub(crate) item: usize,
    pub(crate) colour: Vec4,
    pub(crate) radius: f32,
    pub(crate) domain: u32,
    /// The effect's tint where the light takes it (`ObjectNodeLight::Color`, 0x0053CD90), else 1.
    pub(crate) tint: Vec4,
    pub(crate) enhanced: Option<Entity>,
}

/// An effect light as the enhanced path's: the level lamps' conversion (level.rs), the colour's
/// peak the intensity, its hue the colour.
pub(crate) fn enhanced_light(colour: Vec4, radius: f32) -> PointLight {
    let peak = colour.truncate().max_element().max(1e-4);
    let half = radius * 0.5;
    let lumens = 4.0 * std::f32::consts::PI * (std::f32::consts::PI * 0.5 * peak * half * half);
    let hue = colour.truncate() / peak;
    PointLight {
        color: Color::srgb(hue.x, hue.y, hue.z),
        intensity: lumens,
        range: radius.max(0.01),
        radius: 0.05,
        ..default()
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
struct Lamp {
    at: Vec3,
    radius: f32,
    colour: Vec3,
}

/// Each mesh's effect light, as the engine chooses one per object into its dynamic light
/// ([9]/[11], `LightList::ChooseFor`, 0x00463E40; lib-agent-2's reading): of the lights of its
/// domain (the figures' for a character, the level's for a level mesh or prop), the best by
/// version 0's score, |intensity| (reach - d) with reach the light's radius plus the object's
/// bounding radius, none past its reach. The shaders read the one ([9]/[11]). The enhanced path's
/// lights follow the live colour and radius. Not yet: the 0.25 s fade in and out, the flicker
/// (IntensityVariation), CanBeOccluded's room test.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(crate) fn light_meshes(
    mut commands: Commands,
    effects: Query<&VisualEffect>,
    globals: Query<&GlobalTransform>,
    mut enhanced: Query<&mut PointLight>,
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
    for effect in &effects {
        for l in &effect.lights {
            let Some(at) = effect.nodes.get(l.item).and_then(|n| globals.get(*n).ok()) else {
                continue;
            };
            let lamp = Lamp {
                at: at.translation(),
                radius: l.radius,
                colour: (l.colour * l.tint).truncate(),
            };
            if l.domain == 1 {
                figures.push(lamp);
            } else {
                level.push(lamp);
            }
            if let Some(mut light) = l.enhanced.and_then(|e| enhanced.get_mut(e).ok()) {
                let made = enhanced_light(l.colour, l.radius);
                if light.intensity != made.intensity || light.range != made.range || light.color != made.color {
                    *light = made;
                }
            }
        }
    }
    light_kind(&mut commands, &statics, &mut static_materials, &level);
    light_kind(&mut commands, &characters, &mut character_materials, &figures);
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
        // A copy put aside by the render path's swap (F2) is let go.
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
        let best = lamps
            .iter()
            .filter_map(|l| {
                let reach = l.radius + size;
                let d = l.at.distance(centre);
                (d < reach).then_some((reach - d, l))
            })
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, l)| [l.at.extend(l.radius), l.colour.extend(1.0)]);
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
