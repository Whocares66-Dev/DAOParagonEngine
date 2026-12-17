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

/// AttachToPhysicsScene (0x00531E96..0x00531F09) adds the same tree only to scenes lacking static physics.
#[test]
fn tree_attachment_depends_on_the_scene() {
    let trees = one_tree();
    assert!(!attach_to_physics_scene(None, &trees));
    let (with, without) = (tree_scene(true), tree_scene(false));
    for (scene, loaded) in [(&with, true), (&without, false), (&with, true)] {
        assert_eq!(scene.is_static_physics_loaded(), loaded);
        assert!(scene.ray_clear(TREE_RAY.0, TREE_RAY.1, SIGHT_MASK));
        assert_eq!(attach_to_physics_scene(Some(scene), &trees), !loaded);
        assert_eq!(scene.ray_clear(TREE_RAY.0, TREE_RAY.1, SIGHT_MASK), loaded);
    }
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
