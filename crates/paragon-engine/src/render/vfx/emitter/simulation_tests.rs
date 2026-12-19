use super::super::EmitterSim;
use super::*;
use paragon_core::rendering::emitter::blueprint::Emitter;

/// The opacity the visitor hands on is the scene's own (+0x48, FLD at 0x00466FC1), which `SetCutoff` (0x004670C0)
/// holds at 1 while the cutoff system is off: the value the roof fade keeps as `shown`, 1 until it is given
/// another.
#[test]
fn the_scenes_cutoff_starts_at_one_so_cut_away_emitters_start_whole() {
    let fade = crate::camera::cutoff::RoofFade::default();
    assert_eq!(emitter_cutoff_opacity(true, fade.shown), 1.0);
}

/// The effect of the object `object` with two sprite emitters, items 0 and 1, on the nodes `nodes`.
fn two_sprites(object: Entity, nodes: Vec<Entity>) -> VisualEffect {
    let emitter = Emitter::default();
    let asset = crate::render::vfx::asset::EffectAsset {
        effect: paragon_assets::Effect {
            items: vec![
                paragon_assets::EffectItem {
                    emitter: Some(emitter.clone()),
                    ..Default::default()
                },
                paragon_assets::EffectItem {
                    emitter: Some(emitter.clone()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
        ..Default::default()
    };
    let first = EmitterSim::bare(0, &emitter);
    let second = EmitterSim::bare(1, &emitter);
    let life = crate::render::vfx::playing::life_of(&asset, false);
    VisualEffect {
        nodes,
        emitters: vec![first, second],
        ..VisualEffect::new(std::sync::Arc::new(asset), life, object, object)
    }
}

/// A sprite emitter's node is of kind 6 (`GetKind` 0x00550030), not the 0x15 Umbra's visibility pass skips
/// (0x0045C8E0, command 0x30), so any one of the effect's emitter nodes in view marks its object seen; with none in
/// view it is not, and without a camera it is.
#[test]
fn get_kind_0x00550030_a_sprite_emitter_in_view_marks_its_object_seen() {
    let mut world = World::new();
    let near = world
        .spawn(GlobalTransform::from_translation(Vec3::new(0.0, 0.0, 0.5)))
        .id();
    let far = world
        .spawn(GlobalTransform::from_translation(Vec3::new(100.0, 0.0, 0.5)))
        .id();
    let away = world
        .spawn(GlobalTransform::from_translation(Vec3::new(-100.0, 0.0, 0.5)))
        .id();
    let object = world.spawn(GlobalTransform::IDENTITY).id();
    // The view whose clip space is the world's: x and y within 1 of the origin.
    let frustum = Frustum(bevy::shape::ViewFrustum::from_clip_from_world(&Mat4::IDENTITY));
    let mut state: bevy::ecs::system::SystemState<Query<&GlobalTransform>> =
        bevy::ecs::system::SystemState::new(&mut world);
    let globals = state.get(&world).expect("the query reads the world");
    assert!(effect_seen(
        &two_sprites(object, vec![far, near]),
        Some(&frustum),
        &globals
    ));
    assert!(effect_seen(
        &two_sprites(object, vec![near, far]),
        Some(&frustum),
        &globals
    ));
    assert!(!effect_seen(
        &two_sprites(object, vec![far, away]),
        Some(&frustum),
        &globals
    ));
    assert!(effect_seen(&two_sprites(object, vec![far, away]), None, &globals));
}

/// `SuspendForCutscene` (0x0067C980, with 1 from the cut player) turns the party's flag off and every other
/// object's on, then the cut turns on each object it binds (slot 0x134 with 1, 0x007E4089-0x007E409F): the party's
/// effects stop their births but for the cut's own actors.
#[test]
fn a_cut_silences_the_party_but_its_own_actors() {
    let mut world = paragon_core::world::World::default();
    let hero = world.hero();
    let area = world.place(hero).unwrap().area;
    let other = world.add(
        paragon_core::world::state::object::ObjectType::Creature,
        "o",
        "o",
        area,
        paragon_core::math::Vec3::ZERO,
    );
    paragon_core::world::creature::room_visibility::suspend_for_cutscene(&mut world, area, true);
    assert!(
        !paragon_core::world::creature::room_visibility::holder_emits(&world, Some(hero)),
        "a party member the cut has not bound is silent"
    );
    assert!(
        paragon_core::world::creature::room_visibility::holder_emits(&world, Some(other)),
        "every other object emits"
    );
    paragon_core::world::creature::room_visibility::set_shown_in_room(&mut world, hero, true);
    assert!(
        paragon_core::world::creature::room_visibility::holder_emits(&world, Some(hero)),
        "the cut's own actor emits"
    );
}

/// Hiding a cutscene effect actor (`ChangeVisibility` -> `InheritedVisibility::HIDDEN`) stops emitter simulation and
/// hides its sprite mesh, splat mesh, and mesh-particle entities.
#[test]
fn hidden_cutscene_effect_hides_emitter_meshes_and_skips_emission() {
    use crate::render::dynamic_mesh::VertexWrites;
    use crate::render::material::effects::DaoVfxMesh;
    use crate::render::vfx::emitter::PlaceTeleport;
    use crate::render::vfx::emitter::fill::QuadBudget;
    use bevy::ecs::system::RunSystemOnce;

    bevy::tasks::ComputeTaskPool::get_or_init(Default::default);
    let mut world = World::new();
    world.init_resource::<QuadBudget>();
    world.init_resource::<VertexWrites>();
    world.init_resource::<Assets<DaoVfxMesh>>();
    world.init_resource::<Assets<Mesh>>();
    world.init_resource::<Lcg>();
    world.init_resource::<Time<Real>>();
    world.init_resource::<crate::camera::cutoff::RoofFade>();
    world.init_resource::<Messages<PlaceTeleport>>();
    world.spawn((LevelRoot, GlobalTransform::IDENTITY));
    world.spawn((PathCamera, GlobalTransform::IDENTITY));

    let actor = world.spawn(InheritedVisibility::HIDDEN).id();
    let root = world
        .spawn((GlobalTransform::IDENTITY, InheritedVisibility::VISIBLE))
        .id();
    let mesh_entity = world.spawn(Visibility::Visible).id();
    let splat_entity = world.spawn(Visibility::Visible).id();
    let chunky_entity = world.spawn(Visibility::Visible).id();

    let emitter = Emitter {
        birth_rate: 50.0,
        life: 1.0,
        ..Emitter::default()
    };
    let asset = crate::render::vfx::asset::EffectAsset {
        effect: paragon_assets::Effect {
            items: vec![paragon_assets::EffectItem {
                emitter: Some(emitter.clone()),
                ..Default::default()
            }],
            ..Default::default()
        },
        ..Default::default()
    };
    let mut sim = EmitterSim::bare(0, &emitter);
    sim.mesh_entity = mesh_entity;
    sim.splat_mesh = Some((splat_entity, Handle::default()));
    sim.chunky.push((chunky_entity, Handle::default()));
    let life = crate::render::vfx::playing::life_of(&asset, false);
    let effect_entity = world
        .spawn(VisualEffect {
            nodes: vec![root],
            emitters: vec![sim],
            step: 0.1,
            cutscene_actor: Some(actor),
            ..VisualEffect::new(std::sync::Arc::new(asset), life, root, root)
        })
        .id();

    world
        .run_system_once_with(simulate_emitters, EntityHashSet::default())
        .expect("simulate_emitters runs");

    assert_eq!(*world.get::<Visibility>(mesh_entity).unwrap(), Visibility::Hidden);
    assert_eq!(*world.get::<Visibility>(splat_entity).unwrap(), Visibility::Hidden);
    assert_eq!(*world.get::<Visibility>(chunky_entity).unwrap(), Visibility::Hidden);
    assert!(
        world.get::<VisualEffect>(effect_entity).unwrap().emitters[0]
            .sim
            .particles()
            .is_empty()
    );
}

/// The view whose clip space is the world's moved to `centre`: x and y within 1 of it.
fn frustum_about(centre: Vec3) -> Frustum {
    Frustum(bevy::shape::ViewFrustum::from_clip_from_world(&Mat4::from_translation(
        -centre,
    )))
}

/// A world [`simulate_emitters`] runs in: the level's root, and the world camera at the origin seeing about it.
fn simulated_world() -> World {
    use crate::render::dynamic_mesh::VertexWrites;
    use crate::render::material::effects::DaoVfxMesh;
    use crate::render::vfx::emitter::PlaceTeleport;
    use crate::render::vfx::emitter::fill::QuadBudget;

    bevy::tasks::ComputeTaskPool::get_or_init(Default::default);
    let mut world = World::new();
    world.init_resource::<QuadBudget>();
    world.init_resource::<VertexWrites>();
    world.init_resource::<Assets<DaoVfxMesh>>();
    world.init_resource::<Assets<Mesh>>();
    world.init_resource::<Lcg>();
    world.init_resource::<Time<Real>>();
    world.init_resource::<crate::camera::cutoff::RoofFade>();
    world.init_resource::<Messages<PlaceTeleport>>();
    world.spawn((LevelRoot, GlobalTransform::IDENTITY));
    world.spawn((PathCamera, GlobalTransform::IDENTITY, frustum_about(Vec3::ZERO)));
    world
}

/// An effect of one `emitter`, drawn with `material`, on a node at `at`, a frame of 0.1 s before it: the effect and
/// the entity its emitter's quads are drawn by.
fn spawn_one_emitter(
    world: &mut World,
    emitter: &Emitter,
    material: Option<VfxMaterial>,
    at: Vec3,
) -> (Entity, Entity) {
    let node = world
        .spawn((GlobalTransform::from_translation(at), InheritedVisibility::VISIBLE))
        .id();
    let mesh_entity = world.spawn(Visibility::Visible).id();
    let asset = crate::render::vfx::asset::EffectAsset {
        effect: paragon_assets::Effect {
            items: vec![paragon_assets::EffectItem {
                emitter: Some(emitter.clone()),
                ..Default::default()
            }],
            ..Default::default()
        },
        materials: vec![material],
        ..Default::default()
    };
    let mut sim = EmitterSim::bare(0, emitter);
    sim.mesh_entity = mesh_entity;
    let life = crate::render::vfx::playing::life_of(&asset, false);
    let effect = world
        .spawn(VisualEffect {
            nodes: vec![node],
            emitters: vec![sim],
            step: 0.1,
            ..VisualEffect::new(std::sync::Arc::new(asset), life, node, node)
        })
        .id();
    (effect, mesh_entity)
}

/// How many particles the effect's one emitter holds.
fn particle_count(world: &World, effect: Entity) -> usize {
    world.get::<VisualEffect>(effect).expect("the effect").emitters[0]
        .sim
        .particles()
        .len()
}

/// An effect whose emitter's mesh is on layers the world camera does not draw is its scene's camera's: the active
/// camera drawing those layers. One on the world's layers, with or without layers of its own, is the world camera's,
/// as is one whose layers only a camera that is off draws.
#[test]
fn an_effect_on_layers_of_its_own_is_its_scenes_cameras() {
    use bevy::camera::visibility::DEFAULT_LAYERS;

    let mut world = World::new();
    let object = world.spawn(GlobalTransform::IDENTITY).id();
    let paper_at = Vec3::new(1000.0, 0.0, 0.0);
    world.spawn((
        Camera3d::default(),
        GlobalTransform::from_translation(paper_at),
        RenderLayers::layer(2),
    ));
    world.spawn((
        Camera3d::default(),
        Camera {
            is_active: false,
            ..Default::default()
        },
        GlobalTransform::from_translation(Vec3::new(-1000.0, 0.0, 0.0)),
        RenderLayers::layer(3),
    ));
    let on_paper = world.spawn(RenderLayers::layer(2)).id();
    let on_world = world.spawn_empty().id();
    let on_world_by_name = world.spawn(RenderLayers::layer(0)).id();
    let on_dark = world.spawn(RenderLayers::layer(3)).id();
    let mut state: bevy::ecs::system::SystemState<(Query<&RenderLayers>, ApartCameras)> =
        bevy::ecs::system::SystemState::new(&mut world);
    let (layers, cameras) = state.get(&world).expect("the queries read the world");
    let camera_of = |mesh: Entity, world_layers: &RenderLayers| {
        let mut effect = two_sprites(object, Vec::new());
        effect.emitters[0].mesh_entity = mesh;
        apart_camera(&effect, world_layers, &layers, &cameras).map(|(at, _)| at.translation())
    };
    assert_eq!(camera_of(on_paper, DEFAULT_LAYERS), Some(paper_at));
    assert_eq!(camera_of(on_world, DEFAULT_LAYERS), None);
    assert_eq!(camera_of(on_world_by_name, DEFAULT_LAYERS), None);
    assert_eq!(camera_of(on_dark, DEFAULT_LAYERS), None);
    // A world camera that draws the layer itself keeps the effect.
    assert_eq!(camera_of(on_paper, &RenderLayers::layer(2)), None);
}

/// `Update` 0x00552CF0's gate, with the flag 0x20 its scene's own visibility query sets: an emitter updated only when
/// seen, 1000 m outside the world camera's view, runs when it is drawn on the layers of a camera that has it in view
/// (the paperdoll's copy before its figure camera), and does not run when it is the world camera's to see.
#[test]
fn an_emitter_updated_only_when_seen_is_seen_by_its_own_scenes_camera() {
    use bevy::ecs::system::RunSystemOnce;

    let emitter = Emitter {
        birth_rate: 50.0,
        life: 1.0,
        update_only_when_visible: true,
        ..Emitter::default()
    };
    let far = Vec3::new(1000.0, 0.0, 0.5);
    let mut world = simulated_world();
    let paper_camera = Vec3::new(1000.0, 0.0, 0.0);
    world.spawn((
        Camera3d::default(),
        GlobalTransform::from_translation(paper_camera),
        frustum_about(paper_camera),
        RenderLayers::layer(2),
    ));
    let (paper, paper_mesh) = spawn_one_emitter(&mut world, &emitter, None, far);
    world.entity_mut(paper_mesh).insert(RenderLayers::layer(2));
    let (in_world, _) = spawn_one_emitter(&mut world, &emitter, None, far);
    let (in_view, _) = spawn_one_emitter(&mut world, &emitter, None, Vec3::new(0.0, 0.0, 0.5));

    world
        .run_system_once_with(simulate_emitters, EntityHashSet::default())
        .expect("simulate_emitters runs");

    assert!(particle_count(&world, paper) > 0);
    assert_eq!(particle_count(&world, in_world), 0);
    assert!(particle_count(&world, in_view) > 0);
}

/// A mesh emitter's particles are drawn on the layers its own mesh entity is on: a paperdoll copy's on its scene's
/// layer, so its figure camera draws them, and the world's on none of their own.
#[test]
fn mesh_particles_are_drawn_on_their_emitters_layers() {
    use crate::render::material::effects::{DaoVfxMesh, DaoVfxMeshParams};
    use bevy::ecs::system::RunSystemOnce;
    use paragon_assets::{RenderState, SAMPLER_STAGES, SAMPLER_STATE_COUNT, STATE_COUNT};

    let emitter = Emitter {
        birth_rate: 50.0,
        life: 1.0,
        mesh_particle_model: "chunk".to_owned(),
        ..Emitter::default()
    };
    for layers in [Some(RenderLayers::layer(2)), None] {
        let mut world = simulated_world();
        let base = world.resource_mut::<Assets<DaoVfxMesh>>().add(DaoVfxMesh {
            params: DaoVfxMeshParams {
                user_colour: Vec4::ONE,
                external_colour: Vec4::ONE,
                fog_scene: crate::render::material::scene_fog::FogScene::None.uniform(),
                misc: Vec4::ZERO,
                family: Vec4::ZERO,
            },
            decal: Handle::default(),
            state: crate::render::state::draw(&RenderState {
                device: [None; STATE_COUNT],
                samplers: [[None; SAMPLER_STATE_COUNT]; SAMPLER_STAGES],
            }),
        });
        let material = VfxMaterial::Mesh(vec![Handle::default()], base);
        let (effect, mesh_entity) = spawn_one_emitter(&mut world, &emitter, Some(material), Vec3::new(0.0, 0.0, 0.5));
        if let Some(layers) = &layers {
            world.entity_mut(mesh_entity).insert(layers.clone());
        }

        world
            .run_system_once_with(simulate_emitters, EntityHashSet::default())
            .expect("simulate_emitters runs");

        let born = particle_count(&world, effect);
        assert!(born > 0);
        let mut chunks = world.query_filtered::<Option<&RenderLayers>, With<Mesh3d>>();
        let drawn_on: Vec<Option<RenderLayers>> = chunks.iter(&world).map(Option::<&RenderLayers>::cloned).collect();
        assert_eq!(drawn_on, vec![layers; born]);
    }
}
