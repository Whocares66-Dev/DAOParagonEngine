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
        emitters: vec![Some(emitter.clone()), Some(emitter.clone())],
        effect: paragon_assets::Effect {
            items: vec![
                paragon_assets::EffectItem {
                    emitter: Some(paragon_assets::Emitter::default()),
                    ..Default::default()
                },
                paragon_assets::EffectItem {
                    emitter: Some(paragon_assets::Emitter::default()),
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
        emitters: vec![Some(emitter.clone())],
        effect: paragon_assets::Effect {
            items: vec![paragon_assets::EffectItem {
                emitter: Some(paragon_assets::Emitter::default()),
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
