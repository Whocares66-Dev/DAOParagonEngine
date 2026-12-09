//! Dynamic light bindings and flicker for the level's static materials.

use super::{LevelLit, light_colour};
use crate::render::material::static_mesh::{DaoStatic, SceneLights as GpuSceneLights, StaticInstances};
use crate::vector::{ToCore, ToGlam};
use crate::world::level::LevelRoot;
use crate::world::level::drawing::StaticLevelLamps;
use crate::world::level::lights::{LevelLights, SceneLights};
use bevy::camera::primitives::Aabb;
use bevy::mesh::MeshTag;
use bevy::prelude::*;
use paragon_core::rendering::lights::manager::{LightManager, ListKind};
use paragon_core::rendering::lights::node::Body;
use paragon_core::rendering::lights::state::LightState;

/// The first held point light in register order, with its fade applied in linear light.
pub(super) fn dynamic_register(
    state: &LightState,
    manager: &LightManager,
    root: &GlobalTransform,
) -> Option<[Vec4; 2]> {
    let (slot, node, point) = state.held()[0].slots().iter().find_map(|slot| {
        let node = manager.light(slot.light)?;
        Some((slot, node, node.point()?))
    })?;
    let position = root.transform_point(node.place.glam()).extend(point.radius);
    let factor = point.flicker * point.intensity * slot.weight();
    let colour = light_colour(Vec4::from_array(node.colour()), factor);
    Some([position, colour])
}

/// `ChooseForLevel` (0x00464310) for each level mesh a camera draws, while the level has dynamic lights: its dynamic
/// group chosen each frame, and the first held light written straight into its per-instance row in
/// [`StaticInstances`] (registers 9 and 11). Keeping dynamic lights in the per-mesh instance buffer preserves material
/// sharing/batching and avoids mutating or swapping `Assets<DaoStatic>` after `AssetEventSystems` has already run in
/// `PostUpdate`.
pub(super) fn light_level_meshes(
    mut commands: Commands,
    lights: Option<Res<LevelLights>>,
    time: Res<Time>,
    roots: Query<&GlobalTransform, With<LevelRoot>>,
    mut meshes: Query<
        (
            Entity,
            &MeshTag,
            &GlobalTransform,
            &Aabb,
            &ViewVisibility,
            Option<&crate::world::rooms::RoomMember>,
            Option<&mut LevelLit>,
        ),
        With<MeshMaterial3d<DaoStatic>>,
    >,
    tracked: Query<(), With<LevelLit>>,
    mut instances: ResMut<StaticInstances>,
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
    for (entity, tag, global, aabb, seen, room, lit) in &mut meshes {
        if !seen.get() || (!any_dynamic && lit.is_none()) {
            continue;
        }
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
        let light = dynamic_register(&state.0, manager, root).unwrap_or([Vec4::ZERO; 2]);
        if needs_state {
            commands.entity(entity).insert(new_state);
        }
        instances.set_dynamic_light(tag.value, light);
    }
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
