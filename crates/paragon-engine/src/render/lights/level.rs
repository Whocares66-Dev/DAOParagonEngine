//! Dynamic light collection and static lamp flicker for the level's environment shaders.

use super::light_colour;
use crate::render::material::static_mesh::{DynamicLights, SceneLight as GpuSceneLight, SceneLights as GpuSceneLights};
use crate::vector::ToGlam;
use crate::world::level::LevelRoot;
use crate::world::level::drawing::StaticLevelLamps;
use crate::world::level::lights::{LevelLights, SceneLights};
use bevy::prelude::*;
use paragon_core::rendering::lights::manager::ListKind;

/// Collects every active visible dynamic point light from both `LevelDynamic` and `FigureDynamic` (spells, flaming
/// weapons, VFX) into the shared [`DynamicLights`] buffer evaluated per-pixel by `DaoStatic`, `DaoTerrain`, and
/// `DaoTree`. This avoids per-mesh light slot limits, chunk seams where lights overlap, and unlit terrain/foliage.
pub(crate) fn light_level_meshes(
    In(figure_lights): In<Vec<GpuSceneLight>>,
    lights: Option<Res<LevelLights>>,
    roots: Query<&GlobalTransform, With<LevelRoot>>,
    mut dynamic_lights: ResMut<DynamicLights>,
    mut collected: Local<Vec<GpuSceneLight>>,
) {
    collected.clear();
    if let (Some(lights), Ok(root)) = (lights, roots.single()) {
        let manager = &lights.scene.manager;
        for kind in [ListKind::LevelDynamic, ListKind::FigureDynamic] {
            for &id in manager.list(kind) {
                let Some(node) = manager.light(id) else {
                    continue;
                };
                if !node.shown {
                    continue;
                }
                let Some(point) = node.point() else {
                    continue;
                };
                if point.radius <= 0.0 {
                    continue;
                }
                let factor = point.flicker * point.intensity;
                let colour = light_colour(Vec4::from_array(node.colour()), factor);
                if colour.truncate() == Vec3::ZERO {
                    continue;
                }
                let position = root.transform_point(node.place.glam());
                collected.push(GpuSceneLight {
                    pos_reach: position.extend(point.radius),
                    color: colour.truncate().extend(1.0),
                });
            }
        }
    }
    dynamic_lights.set(&collected, &figure_lights);
}

fn flickered_color(scene: &SceneLights, index: usize, color: Vec3) -> Vec4 {
    let flicker = scene
        .lamp_id(index)
        .and_then(|id| scene.manager.light(id))
        .and_then(|light| light.point())
        .map_or(1.0, |point| point.flicker);
    light_colour(color.extend(1.0), flicker)
}

/// The stage has its own lamps and wave state, at a different offset in the same GPU buffer.
#[derive(Component)]
pub(crate) struct StageLampFlicker {
    pub(crate) scene: SceneLights,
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
    if let (Some(lights), Some(level)) = (lights, level) {
        for index in 0..lights.lamp_count() {
            if let Some(lamp) = lights.lamp(index)
                && lamp.flicker.variation > 0.0
            {
                let at = level.first + u32::try_from(index).expect("scene light index fits u32");
                scene_lights.set_color(at, flickered_color(&lights.scene, index, lamp.colour));
            }
        }
    }
    for mut stage in &mut stages {
        let StageLampFlicker { scene, first, lamps } = &mut *stage;
        scene.manager.advance_flicker(time.delta_secs());
        for &(index, color) in &*lamps {
            let at = *first + u32::try_from(index).expect("scene light index fits u32");
            scene_lights.set_color(at, flickered_color(scene, index, color));
        }
    }
}
