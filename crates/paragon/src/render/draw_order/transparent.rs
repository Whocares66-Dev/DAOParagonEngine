//! Transparent distance ordering and batching boundaries for blended characters.

use super::{StageEntities, apply_order};
use bevy::core_pipeline::core_3d::{Transparent3d, TransparentSortingInfo3d};
use bevy::math::{Affine3, Affine3Ext, FloatOrd};
use bevy::pbr::{DrawMaterial, MeshInputUniform, MeshUniform, RenderMeshInstances};
use bevy::prelude::*;
use bevy::render::batching::gpu_preprocessing::BatchedInstanceBuffers;
use bevy::render::render_phase::{
    DrawFunctionId, DrawFunctions, PhaseItem, SortedRenderPhase, ViewRangefinder3d, ViewSortedRenderPhases,
};
use bevy::render::sync_world::{MainEntity, MainEntityHashSet};
use bevy::render::view::ExtractedView;
// Bevy includes the draw function ID in its batch key. These commands both delegate to DrawMaterial.
pub(super) type DrawBlendedCharacter = (DrawMaterial,);
pub(super) type DrawNextBlendedCharacter = (DrawBlendedCharacter,);

/// The game sorts its blended objects farthest first (`SODistanceSort::SortFarthestFirst` 0x00472060, `std::_Sort` by
/// `CameraDistanceGreater`). The key is `SODistanceSort::DistanceSquaredToEye` (0x0046F470): the squared distance from
/// the eye (`s_eyePosition`, 0x00C1F570) to the translation of the node's matrix (+0xc, +0x1c, +0x2c), i.e. its origin.
/// Bevy uses planar depth of the mesh bounds instead. Use the mesh's translation, which is also the node's
/// translation (the node owns the mesh or draws it through an identity child). Planar depth breaks exact radial ties
/// just as it did when Bevy's stable sort ran before ours.
pub(super) fn order_transparent(
    views: Query<&ExtractedView>,
    mut phases: ResMut<ViewSortedRenderPhases<Transparent3d>>,
    instances: Res<RenderMeshInstances>,
    buffers: Option<Res<BatchedInstanceBuffers<MeshUniform, MeshInputUniform>>>,
    stages: Res<StageEntities>,
    draws: Res<DrawFunctions<Transparent3d>>,
    mut order: Local<Vec<((FloatOrd, FloatOrd), usize)>>,
) {
    let (draw_material, character_draws) = {
        let draws = draws.read();
        (
            draws.id::<DrawMaterial>(),
            [
                draws.id::<DrawBlendedCharacter>(),
                draws.id::<DrawNextBlendedCharacter>(),
            ],
        )
    };
    for view in &views {
        let Some(phase) = phases.get_mut(&view.retained_view_entity) else {
            continue;
        };
        order_by_eye_distance(
            phase,
            view.world_from_view.translation(),
            &view.rangefinder3d(),
            &mut order,
            |entity| match instances.as_ref() {
                RenderMeshInstances::CpuBuilding(meshes) => {
                    Some(meshes.get(&entity)?.transforms.world_from_local.translation)
                }
                RenderMeshInstances::GpuBuilding(meshes) => {
                    let index = meshes.get(&entity)?.gpu_specific.current_uniform_index();
                    Some(
                        buffers
                            .as_deref()
                            .and_then(|buffers| buffers.current_input_buffer.get(index))
                            .map_or(Vec3::ZERO, |input| {
                                Affine3::from_transpose(input.world_from_local).translation
                            }),
                    )
                }
            },
        );
        keep_blended_characters_unbatched(phase, &stages.characters, draw_material, character_draws);
    }
}

/// The indirect preprocessing shader can compact instances of one draw in any order. Use distinct draw IDs on
/// adjacent character items after sorting so each retains its own position, including characters that are fading.
pub(super) fn keep_blended_characters_unbatched(
    phase: &mut SortedRenderPhase<Transparent3d>,
    characters: &MainEntityHashSet,
    draw_material: DrawFunctionId,
    character_draws: [DrawFunctionId; 2],
) {
    for (index, item) in phase.items.values_mut().enumerate() {
        if item.draw_function == draw_material || character_draws.contains(&item.draw_function) {
            item.draw_function = if characters.contains(&item.main_entity()) {
                character_draws[index % 2]
            } else {
                draw_material
            };
        }
    }
}

/// An item's key in the transparent phase: its draw group's bias (`order_bias`, in metres; a hair card's pass adds one
/// a pass) less the eye's distance from its origin, so the farthest sorts first in Bevy's ascending order. The game's
/// key is the distance squared (0x0046F470); the root keeps its order (the root of a non-negative number grows with it)
/// and keeps it in metres, beside the bias.
pub(super) fn eye_key(eye: Vec3, origin: Vec3, depth_bias: f32) -> f32 {
    depth_bias - eye.distance(origin)
}

/// The rekey and the sort themselves. `origin_of` gives a mesh's origin by its main entity; where it gives none (no
/// mesh instance), the item's own sort centre stands in. An item drawn on top of all (`AlwaysOnTop`) keeps Bevy's key.
pub(super) fn order_by_eye_distance(
    phase: &mut SortedRenderPhase<Transparent3d>,
    eye: Vec3,
    rangefinder: &ViewRangefinder3d,
    order: &mut Vec<((FloatOrd, FloatOrd), usize)>,
    origin_of: impl Fn(MainEntity) -> Option<Vec3>,
) {
    order.clear();
    order.extend(phase.items.values_mut().enumerate().map(|(index, item)| {
        let planar = item.sorting_info.sort_distance(rangefinder);
        item.distance = match item.sorting_info {
            TransparentSortingInfo3d::Sorted {
                mesh_center,
                depth_bias,
            } => {
                let origin = origin_of(item.main_entity()).unwrap_or(mesh_center);
                eye_key(eye, origin, depth_bias)
            }
            TransparentSortingInfo3d::AlwaysOnTop => planar,
        };
        ((FloatOrd(item.distance), FloatOrd(planar)), index)
    }));
    apply_order(order, |a, b| phase.items.swap_indices(a, b));
}
