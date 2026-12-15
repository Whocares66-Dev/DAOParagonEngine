//! Transparent distance ordering and batching boundaries for blended meshes.

use super::apply_order;
use bevy::core_pipeline::core_3d::{Transparent3d, TransparentSortingInfo3d};
use bevy::math::{Affine3, Affine3Ext, FloatOrd};
use bevy::pbr::{DrawMaterial, MeshInputUniform, MeshUniform, RenderMeshInstances};
use bevy::prelude::*;
use bevy::render::batching::gpu_preprocessing::BatchedInstanceBuffers;
use bevy::render::render_phase::{
    DrawFunctionId, DrawFunctions, PhaseItem, SortedRenderPhase, ViewRangefinder3d, ViewSortedRenderPhases,
};
use bevy::render::render_resource::PipelineCache;
use bevy::render::sync_world::{MainEntity, MainEntityHashMap};
use bevy::render::view::ExtractedView;
// Bevy includes the draw function ID in its batch key. These commands both delegate to DrawMaterial.
pub(super) type DrawBlended = (DrawMaterial,);
pub(super) type DrawNextBlended = (DrawBlended,);

/// The game sorts its blended objects farthest first (`SODistanceSort::SortFarthestFirst` 0x00472060, `std::_Sort` by
/// `CameraDistanceGreater`). The key is `SODistanceSort::DistanceSquaredToEye` (0x0046F470): the squared distance from
/// the eye (`s_eyePosition`, 0x00C1F570) to the translation of the node's matrix (+0xc, +0x1c, +0x2c), i.e. its origin.
/// Bevy uses planar depth of the mesh bounds instead. Use the mesh's translation, which is also the node's
/// translation (the node owns the mesh or draws it through an identity child). Planar depth breaks exact radial ties
/// just as it did when Bevy's stable sort ran before ours.
///
/// Linear transparents (`!VFX_AUTHORED`, e.g. hair/glass/water) are grouped ahead of authored-space VFX
/// (`VFX_AUTHORED`) so `composite.rs` performs at most one 4K MSAA `encode -> draw -> decode` round-trip
/// per frame instead of splitting into 3+ full-screen MSAA round-trips when emitters interleave with hair
/// or translucent props, while preserving exact farthest-first order and opaque depth testing within each group.
#[allow(clippy::too_many_arguments)]
pub(super) fn order_transparent(
    views: Query<&ExtractedView>,
    mut phases: ResMut<ViewSortedRenderPhases<Transparent3d>>,
    instances: Res<RenderMeshInstances>,
    buffers: Option<Res<BatchedInstanceBuffers<MeshUniform, MeshInputUniform>>>,
    stages: Res<super::StageEntities>,
    draws: Res<DrawFunctions<Transparent3d>>,
    cache: Res<PipelineCache>,
    mut order: Local<Vec<((bool, FloatOrd, FloatOrd, u32), usize)>>,
) {
    let (draw_material, blended_draws) = {
        let draws = draws.read();
        (
            draws.id::<DrawMaterial>(),
            [draws.id::<DrawBlended>(), draws.id::<DrawNextBlended>()],
        )
    };
    for view in &views {
        let Some(phase) = phases.get_mut(&view.retained_view_entity) else {
            continue;
        };
        order_by_eye_distance_with_domain(
            phase,
            view.world_from_view.translation(),
            &view.rangefinder3d(),
            &mut order,
            |entity| resolve_transparent_origin(entity, &stages.bounds_origins, instances.as_ref(), buffers.as_deref()),
            |entity| stages.sub_orders.get(&entity).copied().unwrap_or(0),
            |item| {
                cache.get_render_pipeline(item.pipeline).is_some()
                    && super::composite::uses_authored_target(cache.get_render_pipeline_descriptor(item.pipeline))
            },
        );
        keep_blended_unbatched(phase, draw_material, blended_draws);
    }
}

/// Resolves a transparent mesh's world-space sort origin: authored bounds origin first, then the
/// render mesh instance transform, returning `None` when the instance or GPU input buffer entry is
/// unavailable so callers fall back to the draw item's `mesh_center`.
pub(super) fn resolve_transparent_origin(
    entity: MainEntity,
    bounds_origins: &MainEntityHashMap<Vec3>,
    instances: &RenderMeshInstances,
    buffers: Option<&BatchedInstanceBuffers<MeshUniform, MeshInputUniform>>,
) -> Option<Vec3> {
    if let Some(&origin) = bounds_origins.get(&entity) {
        return Some(origin);
    }
    match instances {
        RenderMeshInstances::CpuBuilding(meshes) => Some(meshes.get(&entity)?.transforms.world_from_local.translation),
        RenderMeshInstances::GpuBuilding(meshes) => {
            let index = meshes.get(&entity)?.gpu_specific.current_uniform_index();
            let input = buffers?.current_input_buffer.get(index)?;
            Some(Affine3::from_transpose(input.world_from_local).translation)
        }
    }
}

/// The indirect preprocessing shader can compact instances of one draw in any order. Use distinct draw IDs on
/// adjacent sorted `DrawMaterial` items (blended characters, spider webs, transparent props) so indirect instance
/// compaction never scrambles their farthest-first draw order.
pub(super) fn keep_blended_unbatched(
    phase: &mut SortedRenderPhase<Transparent3d>,
    draw_material: DrawFunctionId,
    blended_draws: [DrawFunctionId; 2],
) {
    for (index, item) in phase.items.values_mut().enumerate() {
        if item.draw_function == draw_material || blended_draws.contains(&item.draw_function) {
            item.draw_function = blended_draws[index % 2];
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
#[cfg(test)]
pub(super) fn order_by_eye_distance(
    phase: &mut SortedRenderPhase<Transparent3d>,
    eye: Vec3,
    rangefinder: &ViewRangefinder3d,
    order: &mut Vec<((FloatOrd, FloatOrd), usize)>,
    origin_of: impl Fn(MainEntity) -> Option<Vec3>,
) {
    let mut scratch = Vec::with_capacity(phase.items.len());
    order_by_eye_distance_with_domain(phase, eye, rangefinder, &mut scratch, origin_of, |_| 0, |_| false);
    order.clear();
    order.extend(scratch.into_iter().map(|((_, d, p, _), i)| ((d, p), i)));
}

#[cfg(test)]
pub(super) fn order_by_eye_distance_with_sub_order(
    phase: &mut SortedRenderPhase<Transparent3d>,
    eye: Vec3,
    rangefinder: &ViewRangefinder3d,
    order: &mut Vec<((FloatOrd, FloatOrd, u32), usize)>,
    origin_of: impl Fn(MainEntity) -> Option<Vec3>,
    sub_order_of: impl Fn(MainEntity) -> u32,
) {
    let mut scratch = Vec::with_capacity(phase.items.len());
    order_by_eye_distance_with_domain(phase, eye, rangefinder, &mut scratch, origin_of, sub_order_of, |_| {
        false
    });
    order.clear();
    order.extend(scratch.into_iter().map(|((_, d, p, s), i)| ((d, p, s), i)));
}

pub(super) fn order_by_eye_distance_with_domain(
    phase: &mut SortedRenderPhase<Transparent3d>,
    eye: Vec3,
    rangefinder: &ViewRangefinder3d,
    order: &mut Vec<((bool, FloatOrd, FloatOrd, u32), usize)>,
    origin_of: impl Fn(MainEntity) -> Option<Vec3>,
    sub_order_of: impl Fn(MainEntity) -> u32,
    authored_of: impl Fn(&Transparent3d) -> bool,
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
        let sub = sub_order_of(item.main_entity());
        let authored = authored_of(item);
        ((authored, FloatOrd(item.distance), FloatOrd(planar), sub), index)
    }));
    apply_order(order, |a, b| phase.items.swap_indices(a, b));
}
