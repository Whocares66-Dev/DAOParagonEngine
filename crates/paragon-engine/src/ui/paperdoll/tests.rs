use super::target::{FigureTarget, PICTURE, SIZE};
use bevy::prelude::*;

/// `GUIPaperdoll::BindToMovie` 0x007BC600 asks `GuiMovie::BindRenderTargetImage` 0x0051A5D0 for a target of the
/// paperdoll's size (+0x2D4, +0x2D8, 0x007BC667): the texture given the movie's picture is made that size. Checked
/// on the descriptor, not on a device: a software adapter made on a test thread beside others crashed the test
/// binary.
#[test]
fn bind_render_target_image_0x0051a5d0_makes_the_paperdolls_target_its_size() {
    let size = FigureTarget::descriptor().size;
    assert_eq!((size.width, size.height), SIZE);
    assert_eq!(size.depth_or_array_layers, 1);

    let scaled = FigureTarget::descriptor_for((608, 1033)).size;
    assert_eq!((scaled.width, scaled.height), (608, 1033));
    assert_eq!(scaled.depth_or_array_layers, 1);
}

/// `GUIPaperdoll::BindToMovie` 0x007BC600 binds the movie's picture named `paperdoll` (the wide string at
/// 0x00AECC9C, pushed at 0x007BC659) as the render target.
#[test]
fn bind_to_movie_0x007bc600_binds_the_picture_named_paperdoll() {
    assert_eq!(PICTURE, "paperdoll");
}

/// `BindToMovie` 0x007BC600 with no movie gives `SetTextureHandle` 0x007BBF80 a null handle (0x007BC639,
/// 0x007BC640): what the paperdoll held is let go.
#[test]
fn bind_to_movie_0x007bc600_with_no_movie_clears_the_paperdolls_texture() {
    let target = FigureTarget::default();
    target.set_figure(Some(AssetId::<Image>::default()));
    target.set_figure(None);
    assert!(target.0.lock().unwrap().figure.is_none());
    assert!(target.0.lock().unwrap().texture.is_none());
}

/// `BindToMovie` 0x007BC600 with a movie hands `SetTextureHandle` 0x007BBF80 the new target (0x007BC695), which
/// replaces the one held before.
#[test]
fn bind_to_movie_0x007bc600_with_a_movie_replaces_the_held_texture() {
    let target = FigureTarget::default();
    let first = AssetId::<Image>::Uuid {
        uuid: bevy::asset::uuid::Uuid::from_u128(1),
    };
    let second = AssetId::<Image>::Uuid {
        uuid: bevy::asset::uuid::Uuid::from_u128(2),
    };
    target.set_figure(Some(first));
    target.set_figure(Some(second));
    assert_eq!(target.0.lock().unwrap().figure, Some(second));
}

/// Cloning a moving character for the inventory paperdoll must reset any in-world body tilt and mid-action bone
/// transforms back to skeleton rest + standing idle pose rather than freezing mid-run.
#[test]
fn reset_to_rest_and_pose_clears_mid_run_bone_transforms() {
    use crate::ui::portrait::{Rig, pose_sitter, reset_to_rest};
    use crate::world::level::creature_spawn::ClipRest;
    use bevy::ecs::system::RunSystemOnce;
    use std::collections::HashMap;

    let mut world = World::new();
    let body = world.spawn(Transform::from_rotation(Quat::from_rotation_x(0.45))).id();
    let leg = world
        .spawn(Transform {
            translation: Vec3::new(9.0, 9.0, 9.0),
            rotation: Quat::from_rotation_y(1.2),
            scale: Vec3::ONE,
        })
        .id();
    let spine = world.spawn(Transform::from_rotation(Quat::from_rotation_z(0.8))).id();

    let mut rest_t = bevy::platform::collections::HashMap::default();
    rest_t.insert("leg".to_owned(), Vec3::new(0.0, 0.0, 0.5));
    rest_t.insert("spine".to_owned(), Vec3::new(0.0, 0.0, 1.0));
    let mut rest_r = bevy::platform::collections::HashMap::default();
    rest_r.insert("leg".to_owned(), Quat::IDENTITY);
    rest_r.insert("spine".to_owned(), Quat::IDENTITY);
    let rest = ClipRest(rest_t, Vec3::ONE, rest_r);

    let bones = HashMap::from([
        ("body".to_owned(), body),
        ("leg".to_owned(), leg),
        ("spine".to_owned(), spine),
    ]);
    let standing_rot = Quat::from_rotation_z(0.1).normalize();
    let idle = paragon_assets::Clip {
        length: 1.0,
        additive: false,
        is_override: false,
        ignore_scale: false,
        channels: vec![paragon_assets::ClipChannel {
            node: "spine".to_owned(),
            what: "rotation".to_owned(),
            is_rotation: true,
            keys: vec![(0.0, standing_rot.to_array())],
        }],
    };

    world
        .run_system_once(move |mut locals: Query<&mut Transform, Without<Rig>>| {
            reset_to_rest(Some(&rest), &bones, &mut locals);
            pose_sitter(&idle, 0.0, Some(&rest), &bones, &mut locals);
        })
        .unwrap();

    assert_eq!(*world.get::<Transform>(body).unwrap(), Transform::IDENTITY);
    assert_eq!(
        world.get::<Transform>(leg).unwrap().translation,
        Vec3::new(0.0, 0.0, 0.5)
    );
    assert_eq!(world.get::<Transform>(leg).unwrap().rotation, Quat::IDENTITY);
    assert!((world.get::<Transform>(spine).unwrap().rotation.dot(standing_rot)).abs() > 0.9999);
}

/// Worn equipment parts (`hm_arm_*`, `hm_hed_*`, `hm_ulm_*`) each spawn non-skeleton `Root`/`GOD`/`GOB` nodes without
/// `AnimationTargetId`. `collect_bones` must keep the animated skeleton `root` so resetting and posing clears any
/// in-world root tilt instead of updating an equipment dummy node.
#[test]
fn collect_bones_keeps_skeleton_root_when_equipment_parts_have_duplicate_root_nodes() {
    use crate::ui::portrait::{Rig, collect_bones, reset_to_rest};
    use crate::world::level::creature_spawn::ClipRest;
    use bevy::animation::AnimationTargetId;
    use bevy::ecs::system::RunSystemOnce;

    let mut world = World::new();
    let tilted = Quat::from_rotation_x(0.25);
    let root = world.spawn(Transform::IDENTITY).id();
    let skeleton_root = world
        .spawn((
            Name::new("Root"),
            AnimationTargetId::from_name(&Name::new("Root")),
            Transform::from_rotation(tilted),
            ChildOf(root),
        ))
        .id();
    let armor_dummy_root = world
        .spawn((Name::new("root"), Transform::IDENTITY, ChildOf(root)))
        .id();

    let mut rest_r = bevy::platform::collections::HashMap::default();
    rest_r.insert("root".to_owned(), Quat::IDENTITY);
    let rest = ClipRest(Default::default(), Vec3::ONE, rest_r);

    let bones = world
        .run_system_once(
            move |children: Query<&Children>, nodes: Query<(&Name, Has<AnimationTargetId>)>| {
                collect_bones(root, &children, &nodes)
            },
        )
        .unwrap();

    assert_eq!(bones.get("root"), Some(&skeleton_root));
    assert_ne!(bones.get("root"), Some(&armor_dummy_root));

    world
        .run_system_once(move |mut locals: Query<&mut Transform, Without<Rig>>| {
            reset_to_rest(Some(&rest), &bones, &mut locals);
        })
        .unwrap();

    assert_eq!(world.get::<Transform>(skeleton_root).unwrap().rotation, Quat::IDENTITY);
}

#[test]
fn dressing_a_copy_handles_new_children_and_clones_face_materials() {
    for with_face in [false, true] {
        dressed_copy(with_face);
    }
}

fn dressed_copy(with_face: bool) {
    use super::dress::{Pair, Parts, dress};
    use crate::render::material::character::DaoCharacter;
    use crate::render::material::character::{FaceHead, base_character};
    use crate::ui::portrait::{ClonedFrom, Rig, copy_of};
    use bevy::camera::visibility::RenderLayers;
    use bevy::ecs::system::RunSystemOnce;
    use bevy::mesh::skinning::SkinnedMesh;

    let mut world = World::new();
    world.init_resource::<Assets<DaoCharacter>>();
    let source = world.spawn((Transform::IDENTITY, Visibility::default())).id();
    let bone = world
        .spawn((Name::new("spine"), Transform::IDENTITY, ChildOf(source)))
        .id();
    let mesh = world
        .spawn((
            Name::new("armor"),
            Transform::IDENTITY,
            Visibility::default(),
            Mesh3d::default(),
            SkinnedMesh {
                inverse_bindposes: default(),
                joints: vec![bone],
            },
            ChildOf(source),
        ))
        .id();

    if with_face {
        let material = world.resource_mut::<Assets<DaoCharacter>>().add(base_character());
        world
            .entity_mut(mesh)
            .insert((MeshMaterial3d(material.clone()), FaceHead { head: bone, material }));
    }

    let copy = world
        .run_system_once(
            move |mut commands: Commands, locals: Query<&mut Transform, Without<Rig>>| {
                copy_of(&mut commands, source, &locals)
            },
        )
        .unwrap();

    // Simulate selection ring / sustained VFX re-attaching to the redressed companion before dress runs.
    world.spawn((Name::new("selection_ring"), Transform::IDENTITY, ChildOf(source)));
    world.spawn((Name::new("aura_vfx"), Transform::IDENTITY, ChildOf(source)));

    let cloned_map = world.get::<ClonedFrom>(copy).expect("ClonedFrom attached by copy_of");
    let cloned_bone = *cloned_map.0.get(&bone).expect("bone mapped");
    let cloned_mesh = *cloned_map.0.get(&mesh).expect("mesh mapped");

    world
        .run_system_once(
            move |mut commands: Commands,
                  mut characters: ResMut<Assets<DaoCharacter>>,
                  children: Query<&'static Children>,
                  cloned_from: Query<&'static ClonedFrom>,
                  skins: Query<&'static SkinnedMesh>,
                  meshes: Query<(), (With<Mesh3d>, Without<crate::render::vfx::start::EffectVisualMesh>)>,
                  materials: Query<&'static MeshMaterial3d<DaoCharacter>>,
                  path_materials: Query<&'static crate::render::render_path::PathMaterials>,
                  models: crate::creature::figure::Figured<&'static crate::creature::model_lod::ModelLods>| {
                let cloned = cloned_from.get(copy).expect("ClonedFrom present");
                let parts = Parts {
                    children: &children,
                    skins: &skins,
                    meshes: &meshes,
                    materials: &materials,
                    path_materials: &path_materials,
                    models: &models,
                    default_white: None,
                };
                let pair = Pair {
                    root: source,
                    copy,
                    layer: 2,
                };
                dress(&mut commands, &parts, &mut characters, &pair, &cloned.0, |m| m);
            },
        )
        .unwrap();

    assert_eq!(world.get::<SkinnedMesh>(cloned_mesh).unwrap().joints, vec![cloned_bone]);
    assert_eq!(world.get::<RenderLayers>(cloned_mesh), Some(&RenderLayers::layer(2)));
    if with_face {
        let face = world.get::<FaceHead>(cloned_mesh).expect("copied Face0");
        assert_eq!(face.head, cloned_bone);
        assert_eq!(
            face.material,
            world.get::<MeshMaterial3d<DaoCharacter>>(cloned_mesh).unwrap().0
        );
        assert_ne!(face.material, world.get::<FaceHead>(mesh).unwrap().material);
    }
    assert!(world.get::<ClonedFrom>(copy).is_none());
}

#[test]
fn attached_effect_visual_mesh_does_not_block_figure_settlement_or_leak_into_paperdoll_clone() {
    use crate::render::material::character::{DaoCharacter, base_character};
    use crate::render::vfx::start::EffectVisualMesh;
    use crate::ui::portrait::{ClonedFrom, copy_of, figure_meshes};
    use bevy::ecs::system::RunSystemOnce;

    let mut world = World::new();
    let mut characters = Assets::<DaoCharacter>::default();
    let mat = characters.add(base_character());
    world.insert_resource(characters);

    let root = world.spawn(Transform::IDENTITY).id();
    let body = world
        .spawn((Mesh3d(Handle::default()), MeshMaterial3d(mat), ChildOf(root)))
        .id();
    let vfx_mesh = world
        .spawn((
            Name::new("mesh NewGeo_2"),
            EffectVisualMesh,
            Mesh3d(Handle::default()),
            ChildOf(root),
        ))
        .id();

    let (count, settled) = world
        .run_system_once(
            move |children: Query<&'static Children>,
                  meshes: Query<(), (With<Mesh3d>, Without<EffectVisualMesh>)>,
                  materials: Query<&'static MeshMaterial3d<DaoCharacter>>,
                  standards: Query<(), With<MeshMaterial3d<StandardMaterial>>>| {
                figure_meshes(root, &children, &meshes, &materials, &standards)
            },
        )
        .unwrap();
    assert_eq!((count, settled), (1, true));

    let copy = world
        .run_system_once(
            move |mut commands: Commands, locals: Query<&mut Transform, Without<crate::ui::portrait::Rig>>| {
                copy_of(&mut commands, root, &locals)
            },
        )
        .unwrap();
    let cloned_map = world.get::<ClonedFrom>(copy).expect("ClonedFrom attached");
    assert!(cloned_map.0.contains_key(&body));
    assert!(!cloned_map.0.contains_key(&vfx_mesh));
}

#[test]
fn paperdoll_dress_strips_world_vfx_remote_material_fade_and_glow_overrides() {
    use super::dress::{Pair, Parts, dress};
    use crate::render::material::character::{DaoCharacter, base_character, provide_remote_material_params};
    use crate::render::material_fade::{ActiveFade, FadeMode, MaterialOverride};
    use crate::render::render_path::{PathMaterials, Vanilla};
    use crate::ui::portrait::{ClonedFrom, Rig, copy_of};
    use bevy::ecs::system::RunSystemOnce;
    use bevy::mesh::skinning::SkinnedMesh;
    use bevy::render::render_resource::BlendState;

    let mut world = World::new();
    let mut images = Assets::<Image>::default();
    let white = images.add(Image::default());
    let crust_decal = images.add(Image::default());
    world.insert_resource(images);

    let rmp_active = [Vec4::new(0.8, 0.9, 0.3, 1.0), Vec4::new(0.9, 1.5, 0.0, 1.0)];
    let mut authored = base_character();
    authored.params.misc.x = 1.0;
    authored.params.tint = Vec4::ZERO;
    authored.params.rmp = rmp_active;
    authored.remote_decal = crust_decal.clone();
    let authored_state = authored.state;
    let authored_order = authored.order;

    let mut faded = authored.clone();
    faded.params.misc.x = 0.35;
    faded.params.tint = Vec4::new(0.4, 0.3, 0.1, 0.0);
    faded.state.depth_write = false;
    faded.state.blend = Some(BlendState::ALPHA_BLENDING);
    faded.order = -2.0;

    let mut characters = Assets::<DaoCharacter>::default();
    let orig_handle = characters.add(authored);
    let faded_handle = characters.add(faded);
    world.insert_resource(characters);

    let source = world.spawn(Transform::IDENTITY).id();
    let mut pm = PathMaterials::new(Vanilla::Character(faded_handle.clone()), None);
    pm.override_state = Some(Box::new(MaterialOverride {
        original: Vanilla::Character(orig_handle.clone()),
        own: Vanilla::Character(faded_handle.clone()),
        fade: Some(ActiveFade {
            mode: FadeMode::Model,
            snapshot_tint: None,
        }),
        tint: None,
        keep_own: false,
    }));
    let mesh = world
        .spawn((
            Mesh3d(Handle::default()),
            MeshMaterial3d(faded_handle.clone()),
            pm,
            ChildOf(source),
        ))
        .id();

    let copy = world
        .run_system_once(
            move |mut commands: Commands, locals: Query<&mut Transform, Without<Rig>>| {
                copy_of(&mut commands, source, &locals)
            },
        )
        .unwrap();
    let cloned_mesh = *world.get::<ClonedFrom>(copy).unwrap().0.get(&mesh).unwrap();
    let white_for_dress = white.clone();

    world
        .run_system_once(
            move |mut commands: Commands,
                  mut characters: ResMut<Assets<DaoCharacter>>,
                  children: Query<&'static Children>,
                  cloned_from: Query<&'static ClonedFrom>,
                  skins: Query<&'static SkinnedMesh>,
                  meshes: Query<(), (With<Mesh3d>, Without<crate::render::vfx::start::EffectVisualMesh>)>,
                  materials: Query<&'static MeshMaterial3d<DaoCharacter>>,
                  path_materials: Query<&'static PathMaterials>,
                  models: crate::creature::figure::Figured<&'static crate::creature::model_lod::ModelLods>| {
                let cloned = cloned_from.get(copy).expect("ClonedFrom present");
                let parts = Parts {
                    children: &children,
                    skins: &skins,
                    meshes: &meshes,
                    materials: &materials,
                    path_materials: &path_materials,
                    models: &models,
                    default_white: Some(&white_for_dress),
                };
                let pair = Pair {
                    root: source,
                    copy,
                    layer: 2,
                };
                dress(&mut commands, &parts, &mut characters, &pair, &cloned.0, |m| m);
            },
        )
        .unwrap();

    let paper_handle = &world.get::<MeshMaterial3d<DaoCharacter>>(cloned_mesh).unwrap().0;
    assert_ne!(paper_handle, &faded_handle);
    assert_ne!(paper_handle, &orig_handle);
    let characters = world.resource::<Assets<DaoCharacter>>();
    let paper = characters.get(paper_handle).unwrap();
    assert_eq!(paper.params.misc.x, 1.0);
    assert_eq!(paper.params.tint, Vec4::ZERO);
    assert_eq!(paper.state, authored_state);
    assert_eq!(paper.order, authored_order);
    assert_eq!(paper.params.rmp, provide_remote_material_params(None, None));
    assert_eq!(paper.remote_decal, white);

    // The live world figure retains its active Fade Shroud / remote material state untouched.
    let world_mat = characters.get(&faded_handle).unwrap();
    assert_eq!(world_mat.params.misc.x, 0.35);
    assert_eq!(world_mat.params.rmp, rmp_active);
    assert_eq!(world_mat.remote_decal, crust_decal);
}

#[test]
fn show_page_tracks_outsider_and_hides_on_container_inventory() {
    use super::view::{View, show_page};
    use crate::ui::gui::SharedTree;
    use bevy::ecs::system::RunSystemOnce;
    use paragon_core::gui::full_screen::Screen;
    use paragon_core::gui::tree::{ContainerView, Member};

    let mut world = World::new();
    let tree = SharedTree::default();
    world.insert_resource(tree.clone());
    world.init_resource::<View>();
    // The stage draws its first twitch's wait from the world's randoms as it is made.
    world.init_resource::<paragon_core::random::Randoms>();
    world.init_resource::<crate::ui::stage::Stage>();

    {
        let mut t = tree.lock();
        t.front_end = 2;
        t.selected = usize::MAX;
        t.outsider = Some(Member {
            id: 77,
            ..Default::default()
        });
        t.full_screens.show_only(Screen::CharacterRecord);
    }
    let res = world.run_system_once(show_page).unwrap();
    assert_eq!(res, (Some(Screen::CharacterRecord), Some(77)));

    {
        let mut t = tree.lock();
        t.full_screens.show_only(Screen::Inventory);
        t.container = None;
    }
    let res = world.run_system_once(show_page).unwrap();
    assert_eq!(res, (Some(Screen::Inventory), Some(77)));

    {
        let mut t = tree.lock();
        t.container = Some(ContainerView::default());
    }
    let res = world.run_system_once(show_page).unwrap();
    assert_eq!(res, (None, None));
}

#[test]
fn copy_of_preserves_crust_hooks_weapon_holders_and_remaps_physics_part_scope() {
    use crate::creature::model_parts::{CrustHook, PhysicsPart, WeaponHolder};
    use crate::ui::portrait::{ClonedFrom, Rig, copy_of};
    use bevy::ecs::system::RunSystemOnce;

    let mut world = World::new();
    let source = world.spawn(Transform::IDENTITY).id();
    let body = world
        .spawn((Name::new("GOB"), Transform::IDENTITY, ChildOf(source)))
        .id();
    let hook = world
        .spawn((
            Name::new("hook"),
            Transform::IDENTITY,
            CrustHook(1),
            PhysicsPart {
                model: "hm_arm".into(),
                scope: body,
                order: 2,
                item: false,
            },
            ChildOf(body),
        ))
        .id();
    let weapon = world
        .spawn((Name::new("weapon"), Transform::IDENTITY, WeaponHolder, ChildOf(body)))
        .id();

    let copy = world
        .run_system_once(
            move |mut commands: Commands, locals: Query<&mut Transform, Without<Rig>>| {
                copy_of(&mut commands, source, &locals)
            },
        )
        .unwrap();

    let map = &world.get::<ClonedFrom>(copy).unwrap().0;
    let cloned_body = *map.get(&body).unwrap();
    let cloned_hook = *map.get(&hook).unwrap();
    let cloned_weapon = *map.get(&weapon).unwrap();

    assert_eq!(world.get::<CrustHook>(cloned_hook).unwrap().0, 1);
    assert!(world.get::<WeaponHolder>(cloned_weapon).is_some());
    let part = world.get::<PhysicsPart>(cloned_hook).unwrap();
    assert_eq!(part.scope, cloned_body);
    assert_eq!(part.model, "hm_arm");
}
