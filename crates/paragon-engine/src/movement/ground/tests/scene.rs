use super::*;

/// Every area has one scene (`CCArea::CCArea` 0x00688CB0, `EclipseGame::CreateScene` at 0x006892AE), its level's
/// static physics in it or not (`IsStaticPhysicsLoaded` 0x0082D7E0, `LoadEnvStatPhys` 0x00822B10 returning at
/// 0x00822B4E), and every query asks it whatever it holds (`World::CurrentScene` 0x00648B30): an empty one meets
/// nothing, no pull-in sweep, pick or occlusion ray, and GroundHeight keeps the height asked at (0x00685430).
#[test]
fn every_area_has_one_scene_and_an_empty_one_meets_nothing() {
    let with = tree_scene(true);
    assert!(with.is_static_physics_loaded());
    let rays = tree_scene(false);
    assert!(!rays.is_static_physics_loaded());
    assert!(rays.ground_height([1.0, 2.0, 3.0]).is_none() && rays.height([1.0, 2.0, 3.0]) == 3.0);
    assert!(
        rays.camera_sweep([0.0, 0.0, 2.0], [0.0, 3.0, 2.0], 0.25, 0x1024)
            .is_none()
    );
    assert!(rays.cursor_hits([0.0, 0.0, 5.0], [0.0, 0.0, -1.0]).is_empty());
    assert!(rays.sound_ray([0.0, 0.0, 2.0], [0.0, 5.0, 2.0]).is_empty());
}

/// 0x00531E96: with no scene the function answers false and makes nothing.
#[test]
fn attach_to_physics_scene_answers_false_with_no_scene() {
    assert!(!attach_to_physics_scene(None, &one_tree()));
}

/// 0x00531EAD to 0x00531EB1: a scene whose static physics is loaded (slot 0x94) takes no tree actor; false is
/// answered and the scene is as it was.
#[test]
fn attach_to_physics_scene_makes_no_actor_where_static_physics_is_loaded() {
    let scene = tree_scene(true);
    assert!(scene.is_static_physics_loaded());
    assert!(!attach_to_physics_scene(Some(&scene), &one_tree()));
    assert!(
        scene.ray_clear(TREE_RAY.0, TREE_RAY.1, SIGHT_MASK),
        "no tree shape is in the scene"
    );
}

/// 0x00531EB3 to 0x00531F09: a scene without static physics gets the tree's actor (`CreatePhysicsActor` 0x005313E0)
/// and true is answered; the tree's shape is then met by the scene's rays.
#[test]
fn attach_to_physics_scene_makes_the_actor_where_no_static_physics_is_loaded() {
    let scene = tree_scene(false);
    assert!(!scene.is_static_physics_loaded());
    assert!(scene.ray_clear(TREE_RAY.0, TREE_RAY.1, SIGHT_MASK), "an empty scene");
    assert!(attach_to_physics_scene(Some(&scene), &one_tree()));
    assert!(
        !scene.ray_clear(TREE_RAY.0, TREE_RAY.1, SIGHT_MASK),
        "the tree's sphere stops the ray"
    );
}

/// The test at 0x00531EAF is of the scene, not of the tree: the same trees are refused by a scene with static
/// physics and taken by one without, in either order.
#[test]
fn attach_to_physics_scene_goes_by_the_scene_not_the_trees() {
    let trees = one_tree();
    let (with, without) = (tree_scene(true), tree_scene(false));
    assert!(!attach_to_physics_scene(Some(&with), &trees));
    assert!(attach_to_physics_scene(Some(&without), &trees));
    assert!(!attach_to_physics_scene(Some(&with), &trees));
    assert!(with.ray_clear(TREE_RAY.0, TREE_RAY.1, SIGHT_MASK));
    assert!(!without.ray_clear(TREE_RAY.0, TREE_RAY.1, SIGHT_MASK));
}

/// `CreatePhysicsActor` (0x005313E0, called at 0x00531F03) makes no actor for a tree with no collision object
/// (0x00531444), yet the attach itself is done and answers true (0x00531F09).
#[test]
fn attach_to_physics_scene_answers_true_for_a_tree_with_no_collision_object() {
    let scene = tree_scene(false);
    let mut trees = one_tree();
    trees[0].objects = Arc::new(Vec::new());
    assert!(attach_to_physics_scene(Some(&scene), &trees));
    assert!(scene.ray_clear(TREE_RAY.0, TREE_RAY.1, SIGHT_MASK), "nothing to meet");
}

#[test]
fn proof_placement_queries_the_scene_without_static_physics() {
    // CCCreature::ControllerOverlaps 0x006B1600 asks the area scene even when it only contains props. The scene is
    // the only one the queries are given (`current`, the `Ground` resource): no accessor drops one without static
    // physics any longer.
    let g = boxes_at(&[(OWNER, [0.0, 0.0, 0.8])]);
    assert!(!g.is_static_physics_loaded());
    assert!(g.overlaps_capsule([0.0; 3], 0.3, 1.0, 0.8));
}

#[test]
fn proof_embedded_physics_precedes_external_opf() {
    // CCArea::LoadLevelPhysics 0x0067D850 tries LoadEnvStatPhys 0x00822B10 first with
    // UseOptimizedPhysics on (the default). Only a scene still unloaded asks for the OPF.
    let Some(game) = crate::test_support::install() else {
        return;
    };
    let arl = game.read("ost100d.arl").unwrap();
    let grid = paragon_assets::Grid::parse(&arl).unwrap();
    let mut embedded = Collision::new();
    assert!(embedded.add_level(&grid.collision).unwrap() > 0);
    let install = Arc::new(Index::build(&std::env::temp_dir().join("empty-physics"), None, None).unwrap());
    install.add_virtual_file("test", "dual.opf", vec![0_u8; 8]);
    let g = Ground::prepare_with_collision_arl(&install, "dual", true, Some(&arl), Some(&grid));
    assert!(g.is_static_physics_loaded());
}
