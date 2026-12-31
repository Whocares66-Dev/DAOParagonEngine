use super::transparent::{eye_key, keep_blended_unbatched, order_by_eye_distance, resolve_transparent_origin};
use super::*;
use bevy::core_pipeline::core_3d::TransparentSortingInfo3d;
use bevy::ecs::system::RunSystemOnce;
use bevy::render::render_phase::{PhaseItem, SortedRenderPhase};
use bevy::render::render_resource::CachedRenderPipelineId;

#[test]
fn particles_sort_at_the_emitter_and_convert_at_the_cloud() {
    let mut main = bevy::render::MainWorld::default();
    let translation = Vec3::new(100., 5., 42.);
    let node = Vec3::new(0., 1., 0.);
    let cloud = Vec3::new(10., 2., 3.);
    let id = main
        .spawn((
            MeshMaterial3d::<DaoVfx>(default()),
            Aabb::from_min_max(cloud - Vec3::ONE, cloud + Vec3::ONE),
            GlobalTransform::from_translation(translation),
            SortOrigin::Node(node),
            ViewVisibility::VISIBLE,
        ))
        .id();
    let mut render = World::new();
    render.init_resource::<StageEntities>();
    render.insert_resource(main);
    render.run_system_once(extract_stages).unwrap();
    let stages = render.resource::<StageEntities>();
    let entity = MainEntity::from(id);
    assert_eq!(stages.bounds_origins[&entity], translation + node);
    let projected = stages.transfer_boxes[&entity];
    assert_eq!(projected.transform_point3(Vec3::ZERO), translation + cloud);
    assert_eq!(projected.transform_point3(Vec3::ONE), translation + cloud + Vec3::ONE);
    render
        .resource_mut::<bevy::render::MainWorld>()
        .entity_mut(id)
        .insert(ViewVisibility::HIDDEN);
    render.run_system_once(extract_stages).unwrap();
    assert!(!render.resource::<StageEntities>().transfer_boxes.contains_key(&entity));
}

#[test]
fn characters_keep_their_batched_stage() {
    let mut app = App::new();
    app.add_plugins(DrawOrderPlugin);
    let entity = app.world_mut().spawn(MeshMaterial3d::<DaoCharacter>(Handle::default()));
    assert_eq!(entity.get::<DrawStage>(), Some(&DrawStage::Characters));
    assert!(!entity.contains::<NoAutomaticBatching>());
}

#[test]
fn both_reticle_families_use_the_gui_phase_and_keep_individual_draws() {
    use crate::render::material::effects::DaoVfxMeshParams;
    use crate::render::state::Draw;
    let mut app = App::new();
    app.init_resource::<Assets<DaoVfxMesh>>().add_plugins(DrawOrderPlugin);
    for family in [
        DaoVfxMesh::FAMILY_CHUNKY,
        DaoVfxMesh::FAMILY_RETICLE,
        DaoVfxMesh::FAMILY_RETICLE_TINT,
        DaoVfxMesh::FAMILY_CHUNKY_DD,
    ] {
        let material = DaoVfxMesh {
            params: DaoVfxMeshParams {
                fog_scene: UVec4::ZERO,
                misc: Vec4::ZERO,
                family: Vec4::Y * family,
                ..DaoVfxMeshParams::default()
            },
            state: Draw {
                depth_test: false,
                depth_write: false,
                ..Draw::opaque()
            },
            ..DaoVfxMesh::default()
        };
        let gui = family == DaoVfxMesh::FAMILY_RETICLE || family == DaoVfxMesh::FAMILY_RETICLE_TINT;
        assert_eq!(material.alpha_mode() == AlphaMode::Opaque, gui);
        let handle = app.world_mut().resource_mut::<Assets<DaoVfxMesh>>().add(material);
        let entity = app.world_mut().spawn(MeshMaterial3d(handle));
        assert_eq!(entity.get::<DrawStage>().copied(), gui.then_some(DrawStage::Gui3d));
        assert_eq!(entity.contains::<NoAutomaticBatching>(), gui);
    }
}

/// The eye at the origin looking down -Z (Bevy's view axis). `near_side` is 9 m deep and 8 m to the side, so 12.04
/// m from the eye; `ahead` is 10 m deep straight ahead, 10 m from the eye. Bevy's planar depth draws `ahead` first;
/// the game's `CameraDistanceGreater` (0x0046F470's squared distance, farthest first) draws `near_side` first.
/// `water` is nearer than both but in an earlier draw group (`WaterPlanes`, one `GROUP_STEP` before
/// `TransparentGeometry`), so it stays first. Each item's bounds' centre is set off its origin, as Bevy keys by it
/// and the game does not.
#[test]
fn blended_objects_are_drawn_farthest_from_the_eye_first() {
    use bevy::render::render_phase::{DrawFunctionId, PhaseItemExtraIndex};
    use bevy::render::render_resource::CachedRenderPipelineId;
    use paragon_core::rendering::material_instance::GROUP_STEP;

    let mut world = World::new();
    let [ahead, near_side, water, same_distance] = [(); 4].map(|_| MainEntity::from(world.spawn_empty().id()));
    let origins = [
        (same_distance, Vec3::new(8.0, 0.0, -6.0), 0.0),
        (ahead, Vec3::new(0.0, 0.0, -10.0), 0.0),
        (near_side, Vec3::new(8.0, 0.0, -9.0), 0.0),
        (water, Vec3::new(0.0, -1.0, -2.0), -GROUP_STEP),
    ];
    let eye = Vec3::ZERO;
    let rangefinder =
        bevy::render::render_phase::ViewRangefinder3d::from_world_from_view(&bevy::math::Affine3A::IDENTITY);
    let mut phase = SortedRenderPhase::<Transparent3d>::default();
    for (entity, origin, depth_bias) in origins {
        let sorting_info = TransparentSortingInfo3d::Sorted {
            mesh_center: origin + Vec3::new(0.0, 3.0, 0.0),
            depth_bias,
        };
        phase.add_retained(Transparent3d {
            sorting_info,
            distance: sorting_info.sort_distance(&rangefinder),
            pipeline: CachedRenderPipelineId::new(0),
            entity: (Entity::PLACEHOLDER, entity),
            draw_function: DrawFunctionId(0),
            batch_range: 0..1,
            extra_index: PhaseItemExtraIndex::None,
            indexed: true,
        });
    }
    phase.sort();
    let order = |phase: &SortedRenderPhase<Transparent3d>| -> Vec<MainEntity> {
        phase.items.values().map(PhaseItem::main_entity).collect()
    };
    assert_eq!(
        order(&phase),
        [water, ahead, near_side, same_distance],
        "Bevy's planar order, the premise"
    );

    // Reverse the input to verify the radial sort applies Bevy's planar tie-break itself.
    phase.items.reverse();
    order_by_eye_distance(&mut phase, eye, &rangefinder, &mut Vec::new(), |entity| {
        origins
            .iter()
            .find(|(e, ..)| *e == entity)
            .map(|(_, origin, _)| *origin)
    });
    assert_eq!(order(&phase), [water, near_side, ahead, same_distance]);

    let material_draw = DrawFunctionId(0);
    let blended_draws = [DrawFunctionId(1), DrawFunctionId(2)];
    keep_blended_unbatched(&mut phase, material_draw, blended_draws);
    assert_eq!(
        phase.items.values().map(PhaseItem::draw_function).collect::<Vec<_>>(),
        [blended_draws[0], blended_draws[1], blended_draws[0], blended_draws[1]],
    );
}

/// The key keeps the exe's order: farther from the eye (by the squared distance 0x0046F470 compares) is lower, and
/// drawn earlier, at any bias.
#[test]
fn the_key_orders_as_the_squared_distance() {
    let eye = Vec3::new(1.0, 2.0, 3.0);
    let points = [
        Vec3::new(4.0, -2.0, 0.5),
        Vec3::new(-3.0, 2.0, 3.0),
        Vec3::new(1.0, 2.0, -1.0),
    ];
    for a in points {
        for b in points {
            let farther = eye.distance_squared(a) > eye.distance_squared(b);
            assert_eq!(eye_key(eye, a, 0.0) < eye_key(eye, b, 0.0), farther);
            assert_eq!(eye_key(eye, a, 2.0) < eye_key(eye, b, 2.0), farther);
        }
    }
}

/// World-baked transparent meshes (`SortOrigin`, placed at `Transform::IDENTITY` under the level root, including
/// GPU-computed VFX emitters such as Spell Wisp whose static `RenderMesh.aabb_center` stays at `Vec3::ZERO`) must
/// sort by their extracted world-space ECS `Aabb` centre instead of `Vec3::ZERO`, so they draw in front of both the
/// `SkyDome` clouds (`DaoClouds`, biased behind geometry) and distant transparent foliage.
#[test]
fn sort_by_bounds_uses_extracted_aabb_center_for_gpu_vfx() {
    use bevy::camera::primitives::Aabb;
    use bevy::render::render_phase::{DrawFunctionId, PhaseItemExtraIndex};
    use bevy::render::render_resource::CachedRenderPipelineId;
    use paragon_core::rendering::material_instance::GROUP_STEP;

    // Camera stands far from world origin (like Korcari Wilds ~1338m away), looking along -Z.
    let eye = Vec3::new(1100.0, 10.0, -750.0);
    let wisp_center = Vec3::new(1100.0, 10.0, -754.0); // 4m in front of camera
    let foliage_origin = Vec3::new(1100.0, 10.0, -762.0); // 12m in front of camera (behind wisp)

    let mut main_world = bevy::render::MainWorld::default();
    let wisp_entity = main_world
        .spawn((
            SortOrigin::BoundsCenter,
            Aabb::from_min_max(wisp_center - Vec3::splat(0.5), wisp_center + Vec3::splat(0.5)),
            GlobalTransform::IDENTITY,
        ))
        .id();
    let sky_entity = main_world.spawn_empty().id();
    let clouds_entity = main_world.spawn_empty().id();
    let foliage_entity = main_world.spawn_empty().id();
    let wisp = MainEntity::from(wisp_entity);
    let sky = MainEntity::from(sky_entity);
    let clouds = MainEntity::from(clouds_entity);
    let foliage = MainEntity::from(foliage_entity);

    let mut render_world = World::new();
    render_world.init_resource::<StageEntities>();
    render_world.insert_resource(main_world);
    render_world.run_system_once(extract_stages).unwrap();
    let stages = render_world.resource::<StageEntities>();
    assert_eq!(stages.bounds_origins.get(&wisp), Some(&wisp_center));

    let rangefinder = bevy::render::render_phase::ViewRangefinder3d::from_world_from_view(
        &bevy::math::Affine3A::from_translation(eye),
    );
    let mut phase = SortedRenderPhase::<Transparent3d>::default();
    // GPU-computed VFX keeps Bevy's static `mesh_center` at `Vec3::ZERO`, while `DaoSky` and `DaoClouds` sit at `eye`
    // in the `SkyDome` group (`DaoSky` 1m ahead of `DaoClouds` so sky renders under clouds and every VFX).
    for (entity, mesh_center, depth_bias) in [
        (wisp, Vec3::ZERO, 0.0),
        (clouds, eye, -GROUP_STEP),
        (sky, eye, -GROUP_STEP - 1.0),
        (foliage, foliage_origin, 0.0),
    ] {
        let sorting_info = TransparentSortingInfo3d::Sorted {
            mesh_center,
            depth_bias,
        };
        phase.add_retained(Transparent3d {
            sorting_info,
            distance: sorting_info.sort_distance(&rangefinder),
            pipeline: CachedRenderPipelineId::new(0),
            entity: (Entity::PLACEHOLDER, entity),
            draw_function: DrawFunctionId(0),
            batch_range: 0..1,
            extra_index: PhaseItemExtraIndex::None,
            indexed: true,
        });
    }

    order_by_eye_distance(&mut phase, eye, &rangefinder, &mut Vec::new(), |entity| {
        if let Some(&origin) = stages.bounds_origins.get(&entity) {
            return Some(origin);
        }
        if entity == sky || entity == clouds {
            Some(eye)
        } else if entity == foliage {
            Some(foliage_origin)
        } else {
            Some(Vec3::ZERO)
        }
    });
    let drawn: Vec<MainEntity> = phase.items.values().map(PhaseItem::main_entity).collect();
    assert_eq!(
        drawn,
        [sky, clouds, foliage, wisp],
        "sky, clouds, and distant foliage must draw before the nearer GPU-computed Spell Wisp"
    );

    // Removing SortOrigin removes the cached bounds origin on the next extract.
    render_world
        .resource_mut::<bevy::render::MainWorld>()
        .entity_mut(wisp_entity)
        .remove::<SortOrigin>();
    render_world.run_system_once(extract_stages).unwrap();
    assert!(
        !render_world
            .resource::<StageEntities>()
            .bounds_origins
            .contains_key(&wisp)
    );
}

/// Co-located sprite emitters attached to the same bone (e.g. Morrigan's hand smoke + purple fire)
/// sort deterministically by `SortSubOrder` when their node origins tie, keeping alpha-blended
/// smoke (`sub_order` without `ADDITIVE_SUB_ORDER_BIT`) ahead of additive fire.
#[test]
fn colocated_emitters_break_ties_by_sub_order_deterministically() {
    use super::transparent::order_by_eye_distance_with_sub_order;
    use bevy::render::render_phase::{DrawFunctionId, PhaseItemExtraIndex};
    use bevy::render::render_resource::CachedRenderPipelineId;

    let eye = Vec3::new(0.0, 1.5, 3.0);
    let hand = Vec3::new(0.0, 1.2, 0.0);
    let rangefinder = bevy::render::render_phase::ViewRangefinder3d::from_world_from_view(
        &bevy::math::Affine3A::from_translation(eye),
    );
    let mut main_world = bevy::render::MainWorld::default();
    let fire_e = main_world.spawn(SortSubOrder(ADDITIVE_SUB_ORDER_BIT)).id();
    let smoke_e = main_world.spawn(SortSubOrder(1)).id();
    let fire = MainEntity::from(fire_e);
    let smoke = MainEntity::from(smoke_e);

    let mut render_world = World::new();
    render_world.init_resource::<StageEntities>();
    render_world.insert_resource(main_world);
    render_world.run_system_once(extract_stages).unwrap();
    let stages = render_world.resource::<StageEntities>();

    let mut phase = SortedRenderPhase::<Transparent3d>::default();
    // Insert additive fire before alpha-blended smoke; sub_order must still place smoke first.
    for entity in [fire, smoke] {
        let sorting_info = TransparentSortingInfo3d::Sorted {
            mesh_center: hand,
            depth_bias: 0.0,
        };
        phase.add_retained(Transparent3d {
            sorting_info,
            distance: sorting_info.sort_distance(&rangefinder),
            pipeline: CachedRenderPipelineId::new(0),
            entity: (Entity::PLACEHOLDER, entity),
            draw_function: DrawFunctionId(0),
            batch_range: 0..1,
            extra_index: PhaseItemExtraIndex::None,
            indexed: true,
        });
    }
    let mut scratch = Vec::new();
    order_by_eye_distance_with_sub_order(
        &mut phase,
        eye,
        &rangefinder,
        &mut scratch,
        |_| Some(hand),
        |e| stages.sub_orders.get(&e).copied().unwrap_or(0),
    );
    let drawn: Vec<MainEntity> = phase.items.values().map(PhaseItem::main_entity).collect();
    assert_eq!(drawn, [smoke, fire]);
}

#[test]
fn authored_transparents_group_after_linear_while_keeping_distance_order() {
    use super::transparent::order_by_eye_distance_with_domain;
    use bevy::core_pipeline::core_3d::TransparentSortingInfo3d;
    use bevy::render::render_phase::{
        DrawFunctionId, PhaseItem, PhaseItemExtraIndex, SortedRenderPhase, ViewRangefinder3d,
    };
    use bevy::render::render_resource::CachedRenderPipelineId;

    let eye = Vec3::ZERO;
    let rangefinder = ViewRangefinder3d::from_world_from_view(&bevy::math::Affine3A::IDENTITY);
    let mut world = World::new();
    let far_auth = MainEntity::from(world.spawn_empty().id());
    let mid_lin = MainEntity::from(world.spawn_empty().id());
    let near_auth = MainEntity::from(world.spawn_empty().id());
    let far_lin = MainEntity::from(world.spawn_empty().id());

    let mut phase = SortedRenderPhase::<Transparent3d>::default();
    let placements = [
        (far_auth, Vec3::new(0.0, 0.0, -30.0), CachedRenderPipelineId::new(1)),
        (mid_lin, Vec3::new(0.0, 0.0, -20.0), CachedRenderPipelineId::new(0)),
        (near_auth, Vec3::new(0.0, 0.0, -10.0), CachedRenderPipelineId::new(1)),
        (far_lin, Vec3::new(0.0, 0.0, -40.0), CachedRenderPipelineId::new(0)),
    ];
    for (entity, pos, pipeline) in placements {
        let sorting_info = TransparentSortingInfo3d::Sorted {
            mesh_center: pos,
            depth_bias: 0.0,
        };
        phase.add_retained(Transparent3d {
            sorting_info,
            distance: sorting_info.sort_distance(&rangefinder),
            pipeline,
            entity: (Entity::PLACEHOLDER, entity),
            draw_function: DrawFunctionId(0),
            batch_range: 0..1,
            extra_index: PhaseItemExtraIndex::None,
            indexed: true,
        });
    }
    let mut scratch = Vec::new();
    order_by_eye_distance_with_domain(
        &mut phase,
        eye,
        &rangefinder,
        &mut scratch,
        |_| None,
        |_| 0,
        |item| item.pipeline == CachedRenderPipelineId::new(1),
    );
    let drawn: Vec<MainEntity> = phase.items.values().map(PhaseItem::main_entity).collect();
    assert_eq!(drawn, [far_lin, mid_lin, far_auth, near_auth]);
}

/// Across `dadefaultsub.sub.xml` submission groups (`GROUP_STEP` buckets), submission-group order takes
/// precedence over the `VFX_AUTHORED` batching key so `TransparentGeometry` emitters (such as Stealth's
/// `fx_smoke_vol_blend`) always draw before `FadeoutGeometry` (+1) and `FadeoutGeometry2` (+2) even if a
/// fadeout pass is linear, and `WaterPlanes` (-8) / `PreEmitterFadeoutGeometry` (-1) stay ahead of emitters.
#[test]
fn submission_group_order_takes_precedence_over_authored_domain() {
    use super::transparent::order_by_eye_distance_with_domain;
    use bevy::core_pipeline::core_3d::TransparentSortingInfo3d;
    use bevy::render::render_phase::{
        DrawFunctionId, PhaseItem, PhaseItemExtraIndex, SortedRenderPhase, ViewRangefinder3d,
    };
    use bevy::render::render_resource::CachedRenderPipelineId;
    use paragon_core::rendering::material_instance::GROUP_STEP;

    let eye = Vec3::ZERO;
    let rangefinder = ViewRangefinder3d::from_world_from_view(&bevy::math::Affine3A::IDENTITY);
    let mut world = World::new();
    let water = MainEntity::from(world.spawn_empty().id());
    let pre_emitter = MainEntity::from(world.spawn_empty().id());
    let prop_lin = MainEntity::from(world.spawn_empty().id());
    let smoke_auth = MainEntity::from(world.spawn_empty().id());
    let stealthed_body_lin = MainEntity::from(world.spawn_empty().id());
    let stealthed_body_auth = MainEntity::from(world.spawn_empty().id());
    let stealthed_hair = MainEntity::from(world.spawn_empty().id());

    let lin_pipe = CachedRenderPipelineId::new(0);
    let auth_pipe = CachedRenderPipelineId::new(1);
    let mut phase = SortedRenderPhase::<Transparent3d>::default();
    let placements = [
        (
            stealthed_hair,
            Vec3::new(0.0, 0.0, -5.0),
            2.0 * GROUP_STEP + 2.0,
            auth_pipe,
        ),
        (stealthed_body_auth, Vec3::new(0.0, 0.0, -5.0), GROUP_STEP, auth_pipe),
        (stealthed_body_lin, Vec3::new(0.0, 0.0, -5.0), GROUP_STEP, lin_pipe),
        (smoke_auth, Vec3::new(0.0, 0.0, -5.0), 0.0, auth_pipe),
        (prop_lin, Vec3::new(0.0, 0.0, -5.0), 0.0, lin_pipe),
        (pre_emitter, Vec3::new(0.0, 0.0, -5.0), -GROUP_STEP, lin_pipe),
        (water, Vec3::new(0.0, 0.0, -5.0), -8.0 * GROUP_STEP, lin_pipe),
    ];
    for (entity, pos, depth_bias, pipeline) in placements {
        let sorting_info = TransparentSortingInfo3d::Sorted {
            mesh_center: pos,
            depth_bias,
        };
        phase.add_retained(Transparent3d {
            sorting_info,
            distance: sorting_info.sort_distance(&rangefinder),
            pipeline,
            entity: (Entity::PLACEHOLDER, entity),
            draw_function: DrawFunctionId(0),
            batch_range: 0..1,
            extra_index: PhaseItemExtraIndex::None,
            indexed: true,
        });
    }
    let mut scratch = Vec::new();
    order_by_eye_distance_with_domain(
        &mut phase,
        eye,
        &rangefinder,
        &mut scratch,
        |_| None,
        |_| 0,
        |item| item.pipeline == auth_pipe,
    );
    let drawn: Vec<MainEntity> = phase.items.values().map(PhaseItem::main_entity).collect();
    assert_eq!(
        drawn,
        [
            water,
            pre_emitter,
            prop_lin,
            smoke_auth,
            stealthed_body_lin,
            stealthed_body_auth,
            stealthed_hair,
        ]
    );
}

#[test]
fn missing_gpu_instance_transform_falls_back_to_mesh_center_instead_of_origin() {
    use bevy::math::{Affine3, Affine3Ext};
    use bevy::pbr::{
        MeshInputUniform, MeshUniform, RenderMeshInstanceGpu, RenderMeshInstances, RenderMeshInstancesGpu,
    };
    use bevy::render::batching::gpu_preprocessing::BatchedInstanceBuffers;
    use bevy::render::render_phase::{DrawFunctionId, PhaseItemExtraIndex};

    // Camera stands far from the world origin (like Korcari Wilds), looking down -Z.
    let eye = Vec3::new(1100.0, 10.0, -750.0);
    let near_center = Vec3::new(1100.0, 10.0, -755.0); // 5 m from eye
    let far_center = Vec3::new(1100.0, 10.0, -770.0); // 20 m from eye

    let mut world = World::new();
    let near = MainEntity::from(world.spawn_empty().id());
    let far = MainEntity::from(world.spawn_empty().id());

    let mut buffers = BatchedInstanceBuffers::<MeshUniform, MeshInputUniform>::default();
    let far_index = buffers.current_input_buffer.add(MeshInputUniform {
        world_from_local: Affine3::from_translation(far_center).to_transpose(),
        ..default()
    });
    let mut gpu_instances = RenderMeshInstancesGpu::default();
    let far_instance = RenderMeshInstanceGpu {
        shared: default(),
        gpu_specific: default(),
        render_layers: None,
    };
    far_instance.gpu_specific.set_current_uniform_index(far_index);
    gpu_instances.insert(far, far_instance);

    // `near` has an instance record pointing past the populated GPU input buffer.
    let near_instance = RenderMeshInstanceGpu {
        shared: default(),
        gpu_specific: default(),
        render_layers: None,
    };
    near_instance.gpu_specific.set_current_uniform_index(far_index + 10);
    gpu_instances.insert(near, near_instance);

    let instances = RenderMeshInstances::GpuBuilding(gpu_instances);
    let bounds = MainEntityHashMap::default();

    // Missing input buffer or missing entry must yield `None`, never `Some(Vec3::ZERO)`.
    assert_eq!(
        resolve_transparent_origin(far, &bounds, &instances, Some(&buffers)),
        Some(far_center)
    );
    assert_eq!(
        resolve_transparent_origin(near, &bounds, &instances, Some(&buffers)),
        None
    );
    assert_eq!(resolve_transparent_origin(far, &bounds, &instances, None), None);
    assert_eq!(resolve_transparent_origin(near, &bounds, &instances, None), None);

    let rangefinder = bevy::render::render_phase::ViewRangefinder3d::from_world_from_view(
        &bevy::math::Affine3A::from_translation(eye),
    );
    let mut phase = SortedRenderPhase::<Transparent3d>::default();
    for (entity, mesh_center) in [(near, near_center), (far, far_center)] {
        let sorting_info = TransparentSortingInfo3d::Sorted {
            mesh_center,
            depth_bias: 0.0,
        };
        phase.add_retained(Transparent3d {
            sorting_info,
            distance: sorting_info.sort_distance(&rangefinder),
            pipeline: CachedRenderPipelineId::new(0),
            entity: (Entity::PLACEHOLDER, entity),
            draw_function: DrawFunctionId(0),
            batch_range: 0..1,
            extra_index: PhaseItemExtraIndex::None,
            indexed: true,
        });
    }

    // With `near` missing its GPU buffer entry, it must fall back to `near_center` (5 m)
    // and draw AFTER `far` (20 m) rather than sorting at `Vec3::ZERO` (~1331 m away).
    order_by_eye_distance(&mut phase, eye, &rangefinder, &mut Vec::new(), |entity| {
        resolve_transparent_origin(entity, &bounds, &instances, Some(&buffers))
    });
    let drawn: Vec<MainEntity> = phase.items.values().map(PhaseItem::main_entity).collect();
    assert_eq!(drawn, [far, near]);

    // With `buffers == None`, both fall back to their mesh centers and still sort farthest-first.
    phase.items.reverse();
    order_by_eye_distance(&mut phase, eye, &rangefinder, &mut Vec::new(), |entity| {
        resolve_transparent_origin(entity, &bounds, &instances, None)
    });
    let drawn_without_buffers: Vec<MainEntity> = phase.items.values().map(PhaseItem::main_entity).collect();
    assert_eq!(drawn_without_buffers, [far, near]);
}

/// Co-origin submeshes of a faded multi-mesh model (such as Atredum Overhaul's portcullis uprights and
/// recessed wooden boards in `FadeoutGeometry`) must keep deterministic `SortSubOrder` across camera
/// distances, pitch angles crossing horizontal, and `IndexMap::swap_remove` of earlier phase items (#692).
#[test]
fn co_origin_faded_submeshes_keep_deterministic_order_across_pitch_distance_and_swap_remove() {
    use super::transparent::order_by_eye_distance_with_sub_order;
    use bevy::render::render_phase::{DrawFunctionId, PhaseItemExtraIndex};
    use paragon_core::rendering::material_instance::GROUP_STEP;

    let mut world = World::new();
    // Spawn `boards` before `uprights` so `MainEntity` ordering opposes `SortSubOrder`, proving MMH
    // node order (`SortSubOrder`) drives the tie-break.
    let boards = MainEntity::from(world.spawn_empty().id());
    let uprights = MainEntity::from(world.spawn_empty().id());
    let transient = MainEntity::from(world.spawn_empty().id());

    let origin = Vec3::new(99.5, 47.9, -51.2);
    let uprights_center = origin + Vec3::new(0.0, 3.552, 0.0);
    let boards_center = origin + Vec3::new(0.0, 3.591, 0.0);

    let make_item = |entity: MainEntity, mesh_center: Vec3, depth_bias: f32| Transparent3d {
        sorting_info: TransparentSortingInfo3d::Sorted {
            mesh_center,
            depth_bias,
        },
        distance: 0.0,
        pipeline: CachedRenderPipelineId::new(0),
        entity: (Entity::PLACEHOLDER, entity),
        draw_function: DrawFunctionId(0),
        batch_range: 0..1,
        extra_index: PhaseItemExtraIndex::None,
        indexed: true,
    };

    let mut phase = SortedRenderPhase::<Transparent3d>::default();
    phase.add_retained(make_item(boards, boards_center, GROUP_STEP));
    phase.add_retained(make_item(uprights, uprights_center, GROUP_STEP));

    let mut scratch = Vec::new();
    for pitch_deg in [-15.0_f32, -2.0, 0.0, 2.0, 15.0] {
        for step in 0..20 {
            let dist = 5.0 + step as f32 * 0.002; // 2 mm steps across old 7.8 mm ULP boundaries
            let eye = origin + Vec3::new(0.0, 1.7, dist);
            let view = Transform::from_translation(eye).with_rotation(Quat::from_rotation_x(pitch_deg.to_radians()));
            let rangefinder =
                bevy::render::render_phase::ViewRangefinder3d::from_world_from_view(&view.compute_affine());

            // Simulate a transient earlier-bucket emitter added and swap-removed before sorting.
            phase.add_retained(make_item(transient, origin + Vec3::new(0.0, 1.0, 2.0), 0.0));
            order_by_eye_distance_with_sub_order(
                &mut phase,
                eye,
                &rangefinder,
                &mut scratch,
                |e| Some(if e == transient { origin + Vec3::Z * 2.0 } else { origin }),
                |e| {
                    if e == uprights {
                        1
                    } else if e == boards {
                        3
                    } else {
                        0
                    }
                },
            );
            assert_eq!(
                phase.items.values().map(PhaseItem::main_entity).collect::<Vec<_>>(),
                [transient, uprights, boards],
                "failed with transient at pitch={pitch_deg} dist={dist}"
            );

            // `remove` uses `IndexMap::swap_remove`, pulling the last entry (`boards`) into slot 0.
            phase.remove(Entity::PLACEHOLDER, transient);
            order_by_eye_distance_with_sub_order(
                &mut phase,
                eye,
                &rangefinder,
                &mut scratch,
                |_| Some(origin),
                |e| if e == uprights { 1 } else { 3 },
            );
            assert_eq!(
                phase.items.values().map(PhaseItem::main_entity).collect::<Vec<_>>(),
                [uprights, boards],
                "flipped after swap_remove at pitch={pitch_deg} dist={dist}"
            );
        }
    }
}

/// Stripping the integer `GROUP_STEP` bucket from the `f32` sort key preserves sub-millimeter distance
/// precision inside high-bias groups (`FadeoutGeometry`, `WaterPlanes`), and `MainEntity` breaks any
/// remaining exact ties independently of prior `IndexMap` slot order.
#[test]
fn group_step_bias_preserves_millimeter_distance_precision_and_entity_tie_break() {
    use bevy::render::render_phase::{DrawFunctionId, PhaseItemExtraIndex};
    use paragon_core::rendering::material_instance::GROUP_STEP;

    let mut world = World::new();
    let far = MainEntity::from(world.spawn_empty().id());
    let near = MainEntity::from(world.spawn_empty().id());
    let tie_a = MainEntity::from(world.spawn_empty().id());
    let tie_b = MainEntity::from(world.spawn_empty().id());

    let eye = Vec3::ZERO;
    let rangefinder =
        bevy::render::render_phase::ViewRangefinder3d::from_world_from_view(&bevy::math::Affine3A::IDENTITY);
    let far_pos = Vec3::new(0.0, 0.0, -10.002);
    let near_pos = Vec3::new(0.0, 0.0, -10.000); // 2 mm closer (< 7.8 mm ULP of 1e5)

    let mut phase = SortedRenderPhase::<Transparent3d>::default();
    for (entity, pos) in [(near, near_pos), (far, far_pos)] {
        phase.add_retained(Transparent3d {
            sorting_info: TransparentSortingInfo3d::Sorted {
                mesh_center: pos,
                depth_bias: -8.0 * GROUP_STEP, // WaterPlanes (-8e5, old ULP = 62.5 mm)
            },
            distance: 0.0,
            pipeline: CachedRenderPipelineId::new(0),
            entity: (Entity::PLACEHOLDER, entity),
            draw_function: DrawFunctionId(0),
            batch_range: 0..1,
            extra_index: PhaseItemExtraIndex::None,
            indexed: true,
        });
    }
    order_by_eye_distance(&mut phase, eye, &rangefinder, &mut Vec::new(), |e| {
        Some(if e == far { far_pos } else { near_pos })
    });
    assert_eq!(
        phase.items.values().map(PhaseItem::main_entity).collect::<Vec<_>>(),
        [far, near]
    );

    // Exact origin + sub_order tie must not depend on input slice order.
    let mut tied = SortedRenderPhase::<Transparent3d>::default();
    let shared = Vec3::new(0.0, 0.0, -5.0);
    for entity in [tie_b, tie_a] {
        tied.add_retained(Transparent3d {
            sorting_info: TransparentSortingInfo3d::Sorted {
                mesh_center: shared,
                depth_bias: GROUP_STEP,
            },
            distance: 0.0,
            pipeline: CachedRenderPipelineId::new(0),
            entity: (Entity::PLACEHOLDER, entity),
            draw_function: DrawFunctionId(0),
            batch_range: 0..1,
            extra_index: PhaseItemExtraIndex::None,
            indexed: true,
        });
    }
    order_by_eye_distance(&mut tied, eye, &rangefinder, &mut Vec::new(), |_| Some(shared));
    let expected = if tie_a < tie_b { [tie_a, tie_b] } else { [tie_b, tie_a] };
    assert_eq!(
        tied.items.values().map(PhaseItem::main_entity).collect::<Vec<_>>(),
        expected
    );
    tied.items.reverse();
    order_by_eye_distance(&mut tied, eye, &rangefinder, &mut Vec::new(), |_| Some(shared));
    assert_eq!(
        tied.items.values().map(PhaseItem::main_entity).collect::<Vec<_>>(),
        expected
    );
}

#[test]
fn fade_groups_extract_and_remove_cleanly() {
    let mut main = bevy::render::MainWorld::default();
    let owner = main.spawn_empty().id();
    let mesh = main.spawn(FadeGroup(owner)).id();
    let main_mesh = MainEntity::from(mesh);

    let mut render = World::new();
    render.init_resource::<StageEntities>();
    render.insert_resource(main);
    render.run_system_once(extract_stages).unwrap();
    assert_eq!(
        render.resource::<StageEntities>().fade_groups.get(&main_mesh),
        Some(&FadeGroup(owner))
    );

    render
        .resource_mut::<bevy::render::MainWorld>()
        .entity_mut(mesh)
        .remove::<FadeGroup>();
    render.run_system_once(extract_stages).unwrap();
    assert!(!render.resource::<StageEntities>().fade_groups.contains_key(&main_mesh));
}
