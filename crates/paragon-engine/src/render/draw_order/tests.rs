use super::opaque::{order_by_stage, queue_character_draw, rank};
use super::transparent::{eye_key, keep_blended_unbatched, order_by_eye_distance, resolve_transparent_origin};
use super::*;
use bevy::app::SubApp;
use bevy::core_pipeline::core_3d::{Opaque3dBatchSetKey, Opaque3dBinKey, TransparentSortingInfo3d};
use bevy::ecs::system::RunSystemOnce;
use bevy::render::batching::gpu_preprocessing::GpuPreprocessingMode;
use bevy::render::mesh::allocator::MeshSlabs;
use bevy::render::render_phase::{
    BinnedRenderPhaseType, DrawFunctionId, InputUniformIndex, PhaseItem, SortedRenderPhase, ViewBinnedRenderPhases,
};
use bevy::render::render_resource::CachedRenderPipelineId;
use bevy::render::view::RetainedViewEntity;

/// The program's order: the world, the rings, the characters.
#[test]
fn the_stages_are_in_the_programs_order() {
    assert!(rank(None) < rank(Some(DrawStage::Gui3d)));
    assert!(rank(Some(DrawStage::Gui3d)) < rank(Some(DrawStage::Characters)));
}

/// Bins the entities as unbatchable meshes, the nth on pipeline n + 1 (so Bevy's sort keeps the order given),
/// orders them by stage and gives each bin's main entity in the order the draw walks them.
fn drawn_order(
    world: &mut World,
    entities: &[MainEntity],
    stage: impl Fn(MainEntity) -> Option<DrawStage>,
) -> Vec<MainEntity> {
    let view = RetainedViewEntity::new(MainEntity::from(world.spawn_empty().id()), None, 0);
    let mut phases = ViewBinnedRenderPhases::<Opaque3d>::default();
    phases.prepare_for_new_frame(view, GpuPreprocessingMode::None);
    let phase = phases.get_mut(&view).unwrap();
    for (pipeline, &entity) in (1..).zip(entities) {
        phase.add(
            Opaque3dBatchSetKey {
                pipeline: bevy::render::render_resource::CachedRenderPipelineId::new(pipeline),
                draw_function: bevy::render::render_phase::DrawFunctionId(0),
                material_bind_group_index: None,
                slabs: MeshSlabs::default(),
                lightmap_slab: None,
            },
            Opaque3dBinKey {
                asset_id: AssetId::<Mesh>::default().untyped(),
            },
            (Entity::PLACEHOLDER, entity),
            InputUniformIndex::default(),
            BinnedRenderPhaseType::UnbatchableMesh,
        );
    }
    phase.unbatchable_meshes.sort_unstable_keys();
    order_by_stage(phase, &mut Vec::new(), stage);
    phase
        .unbatchable_meshes
        .values()
        .map(|bin| *bin.entities.keys().next().unwrap())
        .collect()
}

/// `Submit` walks its groups first to last and renders each once; the only reordering is between groups. Bins of
/// one stage keep the order they came in (each group's own list is walked as it stands): the world's three, mixed
/// among a ring and two figures, come out first and in their own order, then the ring, then the figures in theirs.
#[test]
fn a_stage_keeps_the_order_of_its_own_bins() {
    let mut world = World::new();
    let [a, ring, b, figure_a, c, figure_b] = [(); 6].map(|_| MainEntity::from(world.spawn_empty().id()));
    let stage = |e: MainEntity| {
        if e == ring {
            Some(DrawStage::Gui3d)
        } else if e == figure_a || e == figure_b {
            Some(DrawStage::Characters)
        } else {
            None
        }
    };
    let order = drawn_order(&mut world, &[figure_a, a, ring, b, figure_b, c], stage);
    assert_eq!(order, [a, b, c, ring, figure_a, figure_b]);
}

/// Bevy sorts bins by pipeline id, which here puts the figure first, the ring next and the world's last: the order
/// brings the world, then the ring, then the figure, looking the stage up by main entity (the bins hold a
/// placeholder render entity).
#[test]
fn the_unbatchable_bins_come_out_world_ring_figure() {
    let mut world = World::new();
    let [figure, ring, ground] = [(); 3].map(|_| MainEntity::from(world.spawn_empty().id()));
    let stage = |e: MainEntity| {
        if e == figure {
            Some(DrawStage::Characters)
        } else if e == ring {
            Some(DrawStage::Gui3d)
        } else {
            None
        }
    };
    let order = drawn_order(&mut world, &[figure, ring, ground], stage);
    assert_eq!(order, [ground, ring, figure]);
}

#[test]
fn batched_characters_draw_after_world_and_rings_in_the_opaque_pass() {
    let mut app = App::new();
    let mut render_app = SubApp::new();
    render_app
        .add_schedule(Render::base_schedule())
        .init_resource::<DrawFunctions<Opaque3d>>()
        .init_resource::<DrawFunctions<Transparent3d>>()
        .add_systems(Render, sort_phase_system::<Transparent3d>);
    app.insert_sub_app(RenderApp, render_app);
    app.add_plugins(DrawOrderPlugin);
    app.finish();
    let world = app.world_mut();
    let view = RetainedViewEntity::new(world.spawn_empty().id().into(), None, 0);
    let ground = MainEntity::from(world.spawn_empty().id());
    let ring = MainEntity::from(world.spawn_empty().id());
    let world_prop = MainEntity::from(world.spawn_empty().id());
    let figures = [(); 2].map(|_| {
        let entity = world.spawn(MeshMaterial3d::<DaoCharacter>(Handle::default()));
        assert_eq!(entity.get::<DrawStage>(), Some(&DrawStage::Characters));
        assert!(!entity.contains::<NoAutomaticBatching>());
        MainEntity::from(entity.id())
    });
    let mut opaque = ViewBinnedRenderPhases::<Opaque3d>::default();
    let mut characters = ViewBinnedRenderPhases::<CharacterOpaque3d>::default();
    opaque.prepare_for_new_frame(view, GpuPreprocessingMode::None);
    characters.prepare_for_new_frame(view, GpuPreprocessingMode::None);
    let opaque_phase = opaque.get_mut(&view).unwrap();
    let character_phase = characters.get_mut(&view).unwrap();
    let key = |pipeline| Opaque3dBatchSetKey {
        pipeline: CachedRenderPipelineId::new(pipeline),
        draw_function: DrawFunctionId(0),
        material_bind_group_index: None,
        slabs: MeshSlabs::default(),
        lightmap_slab: None,
    };
    let bin = Opaque3dBinKey {
        asset_id: AssetId::<Mesh>::default().untyped(),
    };
    for (pipeline, entity, phase_type) in [
        (3, ground, BinnedRenderPhaseType::BatchableMesh),
        (1, ring, BinnedRenderPhaseType::UnbatchableMesh),
        (2, world_prop, BinnedRenderPhaseType::UnbatchableMesh),
    ] {
        opaque_phase.add(
            key(pipeline),
            bin.clone(),
            (Entity::PLACEHOLDER, entity),
            InputUniformIndex::default(),
            phase_type,
        );
    }
    for figure in figures {
        character_phase.add(
            key(0),
            bin.clone(),
            (Entity::PLACEHOLDER, figure),
            InputUniformIndex::default(),
            BinnedRenderPhaseType::BatchableMesh,
        );
    }
    let world = app.sub_app_mut(RenderApp).world_mut();
    let callback = world
        .resource::<DrawFunctions<Opaque3d>>()
        .read()
        .id::<DrawCharacters>();
    let mut stages = StageEntities::default();
    stages.rings.insert(ring);
    world.insert_resource(stages);
    world.insert_resource(opaque);
    world.insert_resource(characters);

    world.run_system_once(sort_binned_render_phase::<Opaque3d>).unwrap();
    world.run_system_once(order_opaque).unwrap();

    let opaque = &world.resource::<ViewBinnedRenderPhases<Opaque3d>>()[&view];
    let characters = &world.resource::<ViewBinnedRenderPhases<CharacterOpaque3d>>()[&view];
    assert_eq!(characters.batchable_meshes.len(), 1);
    assert!(characters.unbatchable_meshes.is_empty());
    // Bevy renders the three opaque lists in this order. The last list calls DrawCharacters.
    let mut draw_order: Vec<_> = opaque
        .batchable_meshes
        .values()
        .flat_map(|bin| bin.entities().keys().copied())
        .chain(
            opaque
                .unbatchable_meshes
                .values()
                .flat_map(|bin| bin.entities.keys().copied()),
        )
        .collect();
    assert_eq!(opaque.non_mesh_items.len(), 1);
    assert_eq!(opaque.non_mesh_items.keys().next().unwrap().0.draw_function, callback);
    draw_order.extend(
        characters
            .batchable_meshes
            .values()
            .flat_map(|bin| bin.entities().keys().copied()),
    );
    assert_eq!(draw_order, [ground, world_prop, ring, figures[0], figures[1]]);

    let other = world.spawn_empty().id().into();
    let mut opaque = world.resource_mut::<ViewBinnedRenderPhases<Opaque3d>>();
    let phase = opaque.get_mut(&view).unwrap();
    let other_draw = DrawFunctionId(callback.0 + 1);
    phase.add(
        Opaque3dBatchSetKey {
            draw_function: other_draw,
            ..key(3)
        },
        bin,
        (Entity::PLACEHOLDER, other),
        InputUniformIndex::default(),
        BinnedRenderPhaseType::NonMesh,
    );
    queue_character_draw(phase, true, callback);
    assert_eq!(
        phase
            .non_mesh_items
            .keys()
            .map(|(key, _)| key.draw_function)
            .collect::<Vec<_>>(),
        [other_draw, callback],
    );
    queue_character_draw(phase, false, callback);
    assert_eq!(phase.non_mesh_items.len(), 1);
    assert_eq!(phase.non_mesh_items.keys().next().unwrap().0.draw_function, other_draw);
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

/// World-baked transparent meshes (`SortByBounds`, placed at `Transform::IDENTITY` under the level root, including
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
            SortByBounds,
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

    // Removing SortByBounds removes the cached bounds origin on the next extract.
    render_world
        .resource_mut::<bevy::render::MainWorld>()
        .entity_mut(wisp_entity)
        .remove::<SortByBounds>();
    render_world.run_system_once(extract_stages).unwrap();
    assert!(
        !render_world
            .resource::<StageEntities>()
            .bounds_origins
            .contains_key(&wisp)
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
