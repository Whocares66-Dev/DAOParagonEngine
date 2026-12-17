use super::*;
use crate::render::material::{
    distortion::DaoDistortion,
    sky::{DaoClouds, DaoSky},
    static_mesh::{SceneLights, StaticInstances},
    terrain::{DaoTerrain, DaoVista},
    tree::DaoTree,
    water::{DaoFlowingWater, DaoLava, DaoWater},
};
use bevy::ecs::system::RunSystemOnce;

fn draw(
    In(name): In<&'static str>,
    mut commands: Commands,
    install: Res<Install>,
    definitions: Res<MaterialDefinitions>,
    defaults: Res<DefaultTextures>,
    mut assets: DrawAssets,
    lights: Option<Res<super::super::lights::LevelLights>>,
) -> (Entity, PathMaterials) {
    let (mut loader, _) = assets.loader(
        &install.0,
        &definitions.0,
        &defaults,
        AreaLook::default(),
        lights.as_deref(),
    );
    let body = super::super::lights::LevelBody {
        centre: Vec3::ZERO,
        radius: 1.0,
        owner_prop: false,
        room: None,
        kind: loader.room_mesh_inputs(name).1,
    };
    let lighting = ObjectLighting {
        lamps: lights
            .as_ref()
            .map_or_default(|lights| lights.scene.level_choice(body).lamps),
        figure_roles: Vec::new(),
        ambient: Vec3::ZERO,
        probe: None,
        owner_prop: false,
    };
    let part = LightmapPart {
        part: String::new(),
        atlas: String::new(),
        offset_scale: [0.1, 0.2, 0.3, 0.4],
    };
    let (materials, source) = loader.bind_material(name, Some(&part), &lighting, None, false);
    let mesh = commands
        .spawn((source.in_room(body, None), materials.clone(), Mesh3d::default()))
        .id();
    (mesh, materials)
}

fn scene() -> Option<World> {
    let install = crate::test_support::install()?;
    let definitions = paragon_assets::Materials::open(&crate::test_support::game()?).unwrap();
    definitions.set_detail(3);
    let mut world = World::new();
    macro_rules! assets {
        ($($asset:ty),+) => { $(world.init_resource::<Assets<$asset>>();)+ };
    }
    assets!(
        DaoStatic,
        DaoTerrain,
        DaoCharacter,
        DaoTree,
        DaoWater,
        DaoFlowingWater,
        DaoLava,
        DaoSky,
        DaoClouds,
        DaoDistortion,
        DaoVista,
        StandardMaterial,
        Image,
        Mesh
    );
    world.init_resource::<StaticInstances>();
    world.init_resource::<SceneLights>();
    world.init_resource::<super::super::pictures::PictureStats>();
    world.init_resource::<super::super::loader::AreaRenderCache>();
    world.insert_resource(Install(install));
    world.insert_resource(MaterialDefinitions(Arc::new(definitions)));
    world.insert_resource(DefaultTextures {
        black: default(),
        black_zero: default(),
        gray50: default(),
        white: default(),
        flat_normal: default(),
        specular_mask: default(),
        black_cube: default(),
        missing: default(),
        gore: default(),
    });
    world.add_observer(rebind);
    Some(world)
}

fn detail(world: &mut World, level: i32) {
    let definitions = world.resource::<MaterialDefinitions>().clone();
    definitions.set_detail(level, &mut world.commands());
    world.flush();
}

#[test]
fn live_static_and_terrain_follow_the_selected_pass_at_the_same_handles() {
    let Some(mut world) = scene() else { return };
    let (mesh, static_path) = world.run_system_once_with(draw, "anvil_01").unwrap();
    let (_, terrain) = world.run_system_once_with(draw, "brc300d_67_0").unwrap();
    let Vanilla::Static(base) = static_path.vanilla else {
        panic!("expected static")
    };
    let Vanilla::Terrain(tile) = terrain.vanilla else {
        panic!("expected terrain")
    };
    let mut copy = world.resource::<Assets<DaoStatic>>().get(&base).unwrap().clone();
    copy.params.misc.x = 0.4;
    copy.params.tint = Vec4::ONE;
    let private = world.resource_mut::<Assets<DaoStatic>>().add(copy);
    world.get_mut::<PathMaterials>(mesh).unwrap().vanilla = Vanilla::Static(private.clone());
    let tree = world.resource_mut::<Assets<DaoTree>>().add(DaoTree::default());
    let origin = world
        .resource::<Assets<DaoStatic>>()
        .get(&base)
        .unwrap()
        .origin
        .clone()
        .unwrap();
    detail(&mut world, 3);
    assert!(Arc::ptr_eq(
        &origin,
        world
            .resource::<Assets<DaoStatic>>()
            .get(&base)
            .unwrap()
            .origin
            .as_ref()
            .unwrap()
    ));
    for (level, model) in [(1, 1.0), (0, 2.0), (3, 0.0)] {
        detail(&mut world, level);
        assert_eq!(
            world
                .resource::<Assets<DaoTree>>()
                .get(&tree)
                .unwrap()
                .params
                .receives_sun_shadow,
            u32::from(level >= 2)
        );
        let assets = world.resource::<Assets<DaoStatic>>();
        assert_eq!(assets.get(&base).unwrap().params.variant.z, model);
        let live = assets.get(&private).unwrap();
        assert_eq!(live.params.variant.z, model);
        assert_eq!(live.params.misc.x, 0.4);
        assert_eq!(live.params.tint, Vec4::ONE);
        let ground = world.resource::<Assets<DaoTerrain>>().get(&tile).unwrap();
        assert_eq!(ground.params.model.x, model);
        assert_eq!(ground.params.lightmap_offset_scale, Vec4::new(0.1, 0.2, 0.3, 0.4));
        assert_eq!(world.get::<PathMaterials>(mesh).unwrap().instance, static_path.instance);
    }
}

#[test]
fn a_character_standin_and_its_original_handle_follow_the_same_semantic_on_a_round_trip() {
    let Some(mut world) = scene() else { return };
    let (mesh, initial) = world.run_system_once_with(draw, "c_ashwraith").unwrap();
    let Vanilla::Character(original) = initial.vanilla else {
        panic!("expected character")
    };
    detail(&mut world, 0);
    assert!(matches!(
        world.get::<PathMaterials>(mesh).unwrap().vanilla,
        Vanilla::Standard(_)
    ));
    let (_, fresh) = world.run_system_once_with(draw, "c_ashwraith").unwrap();
    assert!(matches!(fresh.vanilla, Vanilla::Standard(_)));
    detail(&mut world, 3);
    assert!(matches!(&world.get::<PathMaterials>(mesh).unwrap().vanilla, Vanilla::Character(h) if *h == original));
}

#[test]
fn terrain_uses_the_first_static_register() {
    use super::super::drawing::StaticLevelLamps;
    use super::super::lights::{LevelLights, room_lights};

    let Some(mut world) = scene() else { return };
    let install = &world.resource::<Install>().0;
    let room = paragon_assets::Room::parse(&install.read("lak300d_2_3_0.rml").unwrap()).unwrap();
    let mut lamps = Vec::new();
    room_lights(install, &room, None, &mut lamps, &mut Vec::new(), &mut Vec::new());
    // Place the test draw's origin at vertex 649 of lak300d_21_0. fire_RT_1 reaches it.
    assert_eq!(lamps.len(), 1);
    let mut fire = lamps.pop().unwrap();
    fire.at -= Vec3::new(130.0, 198.0, 0.011_137);
    assert!(fire.is_static && fire.at.length() < fire.radius);
    let mut farther = fire.clone();
    farther.at *= 2.0;
    let tile = |world: &mut World, lamps, first| {
        world.insert_resource(LevelLights::of_lamps(lamps, Vec::new(), 3));
        world.insert_resource(StaticLevelLamps { first });
        let (_, path) = world.run_system_once_with(draw, "lak300d_21_0").unwrap();
        let Vanilla::Terrain(handle) = path.vanilla else {
            panic!("expected terrain")
        };
        let params = &world.resource::<Assets<DaoTerrain>>().get(&handle).unwrap().params;
        assert_eq!(params.model.x, 0.0);
        params.static_lamp
    };
    // The same material can occur under different lamp choices and different scene bases.
    assert_eq!(tile(&mut world, vec![farther.clone(), fire.clone()], 7), 9);
    assert_eq!(tile(&mut world, vec![fire.clone(), farther], 7), 8);
    assert_eq!(tile(&mut world, vec![fire], 30), 31);
    assert_eq!(tile(&mut world, Vec::new(), 30), 0);
}

#[test]
fn changing_detail_reselects_the_lamps_in_the_existing_room_draw_row() {
    let Some(mut world) = scene() else { return };
    let lamps = (1..=4)
        .map(|i| LevelLamp {
            at: Vec3::X * i as f32,
            colour: Vec3::ONE,
            radius: 20.0,
            version: 0,
            is_static: true,
            room: None,
            flicker: default(),
        })
        .collect();
    world.insert_resource(super::super::lights::LevelLights::of_lamps(lamps, Vec::new(), 3));
    world.insert_resource(super::super::drawing::StaticLevelLamps { first: 0 });
    let (_, draw) = world.run_system_once_with(draw, "anvil_01").unwrap();
    let tag = draw.instance.unwrap();
    let count = |world: &World| {
        let row = world.resource::<StaticInstances>().row_bytes(tag);
        u32::from_ne_bytes(row[212..216].try_into().unwrap())
    };
    assert_eq!(count(&world), 3);
    detail(&mut world, 0);
    assert_eq!(count(&world), 1);
    detail(&mut world, 3);
    assert_eq!(count(&world), 3);
}

#[test]
fn rebinding_figure_streams_after_render_extraction_does_not_panic_and_reuses_handles() {
    use super::streams::ModelStreams;
    use bevy::asset::RenderAssetUsages;
    use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};

    let Some(mut world) = scene() else { return };

    // Build a skinned figure mesh starting as RENDER_WORLD-only (matching `build_chunk`).
    let skinned_mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(
            Mesh::ATTRIBUTE_POSITION,
            vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; 3])
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0, 0.0]; 3])
        .with_inserted_attribute(
            Mesh::ATTRIBUTE_JOINT_INDEX,
            VertexAttributeValues::Uint16x4(vec![[0, 1, 2, 3]; 3]),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT, vec![[0.4, 0.4, 0.1, 0.1]; 3])
        .with_inserted_indices(Indices::U32(vec![0, 1, 2]));
    let original = world.resource_mut::<Assets<Mesh>>().add(skinned_mesh);

    let make_live = move |install: Res<Install>,
                          definitions: Res<MaterialDefinitions>,
                          defaults: Res<DefaultTextures>,
                          mut assets: DrawAssets| {
        let mut loader = assets.scene_loader(&install.0, &definitions.0, &defaults, AreaLook::default());
        let lighting = ObjectLighting {
            lamps: Vec::new(),
            figure_roles: Vec::new(),
            ambient: Vec3::ZERO,
            probe: None,
            owner_prop: false,
        };
        let (_, mut source) = loader.bind_material("c_ashwraith", None, &lighting, None, false);
        let initial = source.model_mesh(&mut loader, original.clone(), true);
        (source, initial)
    };
    let (mut live, initial) = world.run_system_once(make_live).unwrap();

    // Simulate Bevy's render extraction (`RenderAsset::take_gpu_data` strips every `RENDER_WORLD`-only mesh).
    {
        let mut meshes = world.resource_mut::<Assets<Mesh>>();
        let ids: Vec<_> = meshes.iter().map(|(id, _)| id).collect();
        for id in ids {
            if let Some(mesh) = meshes.get_mut_untracked(id)
                && mesh.asset_usage == RenderAssetUsages::RENDER_WORLD
            {
                let _ = mesh.take_gpu_data();
            }
        }
    }

    // Clear material cache as on `RebindMaterials`, then switch to `two_bone + gore_uv` and round-trip.
    world
        .resource_mut::<super::super::loader::AreaRenderCache>()
        .clear_for_rebind();
    let initial_streams = live.active_streams_for_test().unwrap();
    let other_streams = ModelStreams {
        skinned: true,
        two_bone: !initial_streams.two_bone,
        gore_uv: true,
    };
    let (other_handle, back_handle, other_again) = world
        .run_system_once(
            move |install: Res<Install>,
                  definitions: Res<MaterialDefinitions>,
                  defaults: Res<DefaultTextures>,
                  mut assets: DrawAssets| {
                let mut loader = assets.scene_loader(&install.0, &definitions.0, &defaults, AreaLook::default());
                let other = live.resolve_streams_for_test(&mut loader, other_streams).unwrap();
                let back = live.resolve_streams_for_test(&mut loader, initial_streams).unwrap();
                let other2 = live.resolve_streams_for_test(&mut loader, other_streams).unwrap();
                (other, back, other2)
            },
        )
        .unwrap();
    assert_eq!(back_handle, initial);
    assert_eq!(other_again, other_handle);
    assert_ne!(other_handle, initial);
}
