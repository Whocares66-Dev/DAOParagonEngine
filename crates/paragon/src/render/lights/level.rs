//! Dynamic light bindings and flicker for the level's static materials.

use super::{EffectLit, LevelLit, light_colour};
use crate::render::frame_space::vanilla_gamma_enabled;
use crate::render::material::TakesDynamicLight;
use crate::render::material::static_mesh::{DaoStatic, SceneLights as GpuSceneLights};
use crate::vector::{ToCore, ToGlam};
use crate::world::level::LevelRoot;
use crate::world::level::drawing::StaticLevelLamps;
use crate::world::level::lights::{LevelLights, SceneLights};
use bevy::camera::primitives::Aabb;
use bevy::prelude::*;
use paragon_core::rendering::lights::manager::{LightManager, ListKind};
use paragon_core::rendering::lights::node::Body;
use paragon_core::rendering::lights::state::LightState;

/// The first held point light in register order, with its fade applied in the frame's colour space.
pub(super) fn dynamic_register(
    state: &LightState,
    manager: &LightManager,
    root: &GlobalTransform,
    vanilla_gamma: &mut Option<bool>,
) -> Option<[Vec4; 2]> {
    let (slot, node, point) = state.held()[0].slots().iter().find_map(|slot| {
        let node = manager.light(slot.light)?;
        Some((slot, node, node.point()?))
    })?;
    let position = root.transform_point(node.place.glam()).extend(point.radius);
    let factor = point.flicker * point.intensity * slot.weight();
    let colour = light_colour(
        Vec4::from_array(node.colour()),
        factor,
        *vanilla_gamma.get_or_insert_with(vanilla_gamma_enabled),
    );
    Some([position, colour])
}

/// `ChooseForLevel` (0x00464310) for each level mesh a camera draws, while the level has dynamic lights: its dynamic
/// group chosen each frame, the first held light bound on its own copy of its material (registers 9 and 11), and the
/// shared material put back when it holds none. Its static lamps, probe and ambient are its instance row's, chosen as
/// the level loaded (world/level/lights.rs `level_choice`).
pub(super) fn light_level_meshes(
    mut commands: Commands,
    lights: Option<Res<LevelLights>>,
    time: Res<Time>,
    roots: Query<&GlobalTransform, With<LevelRoot>>,
    mut meshes: Query<(
        Entity,
        &MeshMaterial3d<DaoStatic>,
        &GlobalTransform,
        &Aabb,
        &ViewVisibility,
        Option<&crate::world::rooms::RoomMember>,
        Option<&mut LevelLit>,
        Option<&EffectLit<DaoStatic>>,
    )>,
    tracked: Query<(), With<LevelLit>>,
    mut materials: ResMut<Assets<DaoStatic>>,
) {
    let (Some(lights), Ok(root)) = (lights, roots.single()) else {
        return;
    };
    let manager = &lights.scene.manager;
    let any_dynamic = !manager.list(ListKind::LevelDynamic).is_empty();
    if !any_dynamic && tracked.is_empty() {
        return;
    }
    let to_level = root.affine().inverse();
    let dt = time.delta_secs();
    let mut vanilla_gamma = None;
    for (entity, material, global, aabb, seen, room, lit, effect_lit) in &mut meshes {
        if !seen.get() || (!any_dynamic && lit.is_none()) {
            continue;
        }
        // A copy put aside by another change of the mesh's material is let go.
        let effect_lit = match effect_lit {
            Some(own) if own.own == material.0 => Some(own),
            Some(own) => {
                materials.remove(&own.own);
                commands.entity(entity).remove::<EffectLit<DaoStatic>>();
                None
            }
            None => None,
        };
        let centre = to_level.transform_point3(global.transform_point(Vec3::from(aabb.center)));
        let body = Body {
            centre: centre.core(),
            radius: Vec3::from(aabb.half_extents).length() * global.scale().max_element(),
            room: room.map(|r| r.0),
        };
        let mut new_state = LevelLit::default();
        let needs_state = lit.is_none();
        let state = lit.map_or(&mut new_state, Mut::into_inner);
        manager.choose_for_level(&mut state.0, &body, None, true, false, dt);
        let light = dynamic_register(&state.0, manager, root, &mut vanilla_gamma);
        if needs_state {
            commands.entity(entity).insert(new_state);
        }
        bind_dynamic_light(&mut commands, &mut materials, entity, material, effect_lit, light);
    }
}

/// A level mesh's dynamic register on its own copy of its material: made when a light is first held, changed as the
/// light changes, and let go (the shared material put back) when it holds none.
fn bind_dynamic_light<M: TakesDynamicLight>(
    commands: &mut Commands,
    materials: &mut ResMut<Assets<M>>,
    entity: Entity,
    material: &MeshMaterial3d<M>,
    lit: Option<&EffectLit<M>>,
    light: Option<[Vec4; 2]>,
) {
    match (light, lit) {
        (Some(light), Some(lit)) => {
            if materials.get(&lit.own).is_some_and(|m| m.dynamic_light() != light)
                && let Some(mut m) = materials.get_mut(&lit.own)
            {
                m.set_dynamic_light(light);
            }
        }
        (Some(light), None) => {
            let Some(mut own) = materials.get(&material.0).cloned() else {
                return;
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

fn flickered_color(scene: &SceneLights, index: usize, color: Vec3, vanilla_gamma: &mut Option<bool>) -> Vec4 {
    let flicker = scene
        .lamp_id(index)
        .and_then(|id| scene.manager.light(id))
        .and_then(|light| light.point())
        .map_or(1.0, |point| point.flicker);
    light_colour(
        color.extend(1.0),
        flicker,
        *vanilla_gamma.get_or_insert_with(vanilla_gamma_enabled),
    )
}

/// The stage has its own lamps and wave state, at a different offset in the same GPU buffer.
#[derive(Component)]
pub(crate) struct StageLampFlicker {
    scene: SceneLights,
    first: u32,
    lamps: Vec<(usize, Vec3)>,
}

impl StageLampFlicker {
    #[cfg(feature = "gui")]
    pub(crate) fn new(scene: SceneLights, first: u32, lamps: &[crate::world::level::lights::LevelLamp]) -> Self {
        Self {
            scene,
            first,
            lamps: lamps
                .iter()
                .enumerate()
                .filter(|(_, lamp)| lamp.flicker.variation > 0.0)
                .map(|(index, lamp)| (index, lamp.colour))
                .collect(),
        }
    }
}

/// Update each lamp once. Meshes continue to reference the same indices throughout the flicker.
pub(in crate::render) fn flicker_statics(
    lights: Option<Res<LevelLights>>,
    level: Option<Res<StaticLevelLamps>>,
    mut scene_lights: ResMut<GpuSceneLights>,
    mut stages: Query<&mut StageLampFlicker>,
    time: Res<Time>,
) {
    let mut vanilla_gamma = None;
    if let (Some(lights), Some(level)) = (lights, level) {
        for index in 0..lights.lamp_count() {
            if let Some(lamp) = lights.lamp(index)
                && lamp.flicker.variation > 0.0
            {
                let at = level.first + u32::try_from(index).expect("scene light index fits u32");
                scene_lights.set_color(
                    at,
                    flickered_color(&lights.scene, index, lamp.colour, &mut vanilla_gamma),
                );
            }
        }
    }
    for mut stage in &mut stages {
        let StageLampFlicker { scene, first, lamps } = &mut *stage;
        scene.manager.advance_flicker(time.delta_secs());
        for &(index, color) in &*lamps {
            let at = *first + u32::try_from(index).expect("scene light index fits u32");
            scene_lights.set_color(at, flickered_color(scene, index, color, &mut vanilla_gamma));
        }
    }
}
