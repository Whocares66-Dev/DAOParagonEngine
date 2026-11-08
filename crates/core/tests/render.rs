//! Contracts of the renderer's rules held in core, through its public API. Each test is named for the exe function whose
//! behaviour it holds.

use paragon_core::GameMode;
use paragon_core::material_instance::{
    DEFAULT_MATERIAL_OBJECT, apply_pass_parameters, instance_draws, set_material_object,
};
use paragon_core::object_node::{ActorType, NodeWorld, update_node};
use paragon_core::tree_lod::TreeLodFactor;

fn factor(detail: f32) -> TreeLodFactor {
    TreeLodFactor {
        detail,
        ..TreeLodFactor::default()
    }
}

/// SpeedTree::SetCameraAndLodFactor 0x0052E8F0, explore and combat (0x0052E9DC game mode 0, 0x0052E9E1 mode 1): the squared factor is the
/// graphics detail's squared, whatever the camera's fov.
#[test]
fn set_camera_and_lod_factor_0x0052e8f0_in_explore_and_combat_is_the_detail_squared() {
    for mode in [GameMode::Explore, GameMode::Combat] {
        let mut lod = factor(1.5);
        lod.apply_camera(Some(0.2), mode);
        assert_eq!(lod.squared, 2.25);
    }
}

/// 0x0052E8F0 in any other mode: min(3, 1 / (fov / 60 degrees)) times the detail, squared. A camera of 60 degrees changes
/// nothing, 30 degrees doubles the factor, and 10 degrees is held by the cap (0x0052EA0E: the cap is kept when the
/// reciprocal is not below 3).
#[test]
fn set_camera_and_lod_factor_0x0052e8f0_elsewhere_scales_by_the_capped_fov() {
    let mut lod = factor(1.0);
    lod.apply_camera(Some(60f32.to_radians()), GameMode::Dialog);
    assert!((lod.squared - 1.0).abs() < 1e-5);
    lod.apply_camera(Some(30f32.to_radians()), GameMode::Cutscene);
    assert!((lod.squared - 4.0).abs() < 1e-4);
    lod.apply_camera(Some(10f32.to_radians()), GameMode::Cutscene);
    assert!((lod.squared - 9.0).abs() < 1e-4);
    let mut lod = factor(0.5);
    lod.apply_camera(Some(30f32.to_radians()), GameMode::Gui);
    assert!((lod.squared - 1.0).abs() < 1e-4);
}

/// 0x0052E8F0 with a fov of zero: the reciprocal is infinite and the cap of 3 holds (0x0052EA0E, the divide at 0x0052E9EF), where a
/// fov below zero keeps its negative reciprocal.
#[test]
fn set_camera_and_lod_factor_0x0052e8f0_a_zero_fov_takes_the_cap() {
    let mut lod = factor(1.0);
    lod.apply_camera(Some(0.0), GameMode::Dialog);
    assert_eq!(lod.squared, 9.0);
}

/// 0x0052E8F0 with no game mode controller: `GetGameMode` (0x005D5E70) answers -1, which is neither mode 0 (0x0052E9DC)
/// nor 1 (0x0052E9E1), so the fov's scale applies.
#[test]
fn set_camera_and_lod_factor_0x0052e8f0_an_unknown_mode_scales_by_the_fov() {
    let mut lod = factor(1.0);
    lod.apply_camera(Some(30f32.to_radians()), GameMode::Invalid);
    assert!((lod.squared - 4.0).abs() < 1e-4);
}

/// 0x0052E8F0 while the game does not render (the graphics slot 0xF8, 0x0052E9C3): the factor is 1 whatever the detail
/// or mode.
#[test]
fn set_camera_and_lod_factor_0x0052e8f0_without_rendering_is_one() {
    let mut lod = factor(1.5);
    lod.rendering_enabled = false;
    lod.apply_camera(Some(30f32.to_radians()), GameMode::Cutscene);
    assert_eq!(lod.squared, 1.0);
}

/// 0x0052E8F0 keeps the factor it had while a movie is captured (0x0052E9A3), when no camera was chosen (0x0052E9AB: a
/// camera of kind 3, 0x0052E90D, or kinds 0x0052E92E, 0x0052E93C, 0x0052E94A and a wrapped camera 0x0052E951 that give
/// none), and refreshes it only when a camera is applied. The trees' SetCamera call (0x0052EA45) is the DLL's.
#[test]
fn set_camera_and_lod_factor_0x0052e8f0_keeps_the_last_factor_unless_a_camera_is_applied() {
    let mut lod = factor(1.0);
    lod.apply_camera(Some(30f32.to_radians()), GameMode::Dialog);
    let held = lod.squared;
    lod.detail = 1.5;
    lod.apply_camera(None, GameMode::Explore);
    assert_eq!(lod.squared, held);
    lod.capture_movie = true;
    lod.apply_camera(Some(0.2), GameMode::Explore);
    assert_eq!(lod.squared, held);
    lod.capture_movie = false;
    lod.apply_camera(Some(0.2), GameMode::Explore);
    assert_eq!(lod.squared, 2.25);
    assert_eq!(TreeLodFactor::default().squared, 1.0);
}

/// MaterialObjectInstance::SetMaterialObject 0x004F49B0: a valid material object is taken as given (0x004F49EC), an
/// invalid one is replaced by the default material object (Default_Miss01.mao, 0x004F6F30's name).
#[test]
fn set_material_object_0x004f49b0_replaces_an_invalid_object_by_the_default() {
    assert_eq!(set_material_object("fvi_brickwall2.mao", true), "fvi_brickwall2.mao");
    assert_eq!(
        set_material_object("fvi_brickwall2.mao", false),
        DEFAULT_MATERIAL_OBJECT
    );
    assert_eq!(DEFAULT_MATERIAL_OBJECT, "Default_Miss01.mao");
}

/// SetMaterialObject 0x004F49B0 and MaterialObjectInstance::Render 0x004F5840: the object is kept whenever its material
/// is valid, whether or not its own semantic is (the other semantics keep the material valid); an object kept with an
/// invalid own semantic draws nothing, and one replaced by the default draws the default's own semantic.
#[test]
fn set_material_object_0x004f49b0_keeps_an_object_whose_own_semantic_is_invalid_in_a_valid_material() {
    // The material is valid (another semantic is), the object's own is not: kept, and drawn as nothing.
    assert_eq!(set_material_object("a.mao", true), "a.mao");
    assert!(!instance_draws(false));
    // The own semantic valid: drawn.
    assert!(instance_draws(true));
    // No valid semantic at all: replaced, whatever the object's own says.
    assert_eq!(set_material_object("a.mao", false), DEFAULT_MATERIAL_OBJECT);
}

/// MaterialObjectInstance::ApplyPassParameters 0x004F3340 (the pass block's choice by index, 0x004F334F with no block vector and
/// 0x004F335F with an index past it, is the exe's own storage: values are returned here, not written into a block): nothing is applied while the instance is not enabled
/// (0x004F3347); a request is given the instance's own value (0x004F339A, 0x004F3050) and the object's only where the
/// instance has none (0x004F33A1, 0x004FF7A0); a request neither has is left out; an empty pass applies nothing
/// (0x004F3392) and the loop ends after the last request (0x004F33BB).
#[test]
fn apply_pass_parameters_0x004f3340_the_instance_value_wins_over_the_objects() {
    let requests = ["tint", "gloss", "glow"];
    let instance = |r: &&str| (*r == "tint").then_some("1 0 0 1");
    let object = |r: &&str| match *r {
        "tint" => Some("0 0 1 1"),
        "gloss" => Some("0.5"),
        _ => None,
    };
    assert!(apply_pass_parameters(false, &requests, instance, object).is_empty());
    let given = apply_pass_parameters(true, &requests, instance, object);
    assert_eq!(given, [(&"tint", "1 0 0 1"), (&"gloss", "0.5")]);
    let none: [&str; 0] = [];
    assert!(apply_pass_parameters(true, &none, instance, object).is_empty());
}

/// ObjectNode::UpdateWorldTransform 0x0055E9D0: a node with no actor (0x0055E9FC) or with a kinematic or static one
/// (0x0055EA0B) composes its world from its own parts, and only the kinematic actor is set to it (0x0055EBC1).
#[test]
fn update_world_transform_0x0055e9d0_composes_the_world_of_a_node_without_a_dynamic_actor() {
    let mut changed = true;
    let none = update_node(None, &mut changed);
    assert_eq!((none.world, none.set_actor_pose), (NodeWorld::Composed, false));
    let kinematic = update_node(Some(ActorType::Kinematic), &mut changed);
    assert_eq!((kinematic.world, kinematic.set_actor_pose), (NodeWorld::Composed, true));
    let fixed = update_node(Some(ActorType::Static), &mut changed);
    assert_eq!((fixed.world, fixed.set_actor_pose), (NodeWorld::Composed, false));
    assert!(changed, "only a dynamic actor's update clears the byte");
}

/// 0x0055E9D0 (the dynamic node's world from the actor's pose, 0x0055EA2F) for a dynamic actor: while its pose-changed byte (+0x160) is set the node takes the actor's global pose and
/// the byte is cleared; with the byte clear (0x0055EA13) the matrices keep their values. Children follow (0x0055EC4F, 0x0055EC6B:
/// Bevy's transform propagation).
#[test]
fn update_world_transform_0x0055e9d0_a_dynamic_actor_drives_the_node_once_per_change() {
    let mut changed = true;
    let first = update_node(Some(ActorType::Dynamic), &mut changed);
    assert_eq!((first.world, first.set_actor_pose), (NodeWorld::FromActor, false));
    assert!(!changed);
    assert_eq!(
        update_node(Some(ActorType::Dynamic), &mut changed).world,
        NodeWorld::Unchanged
    );
}

/// Renderer::ResolveVisibilityAndDraw 0x00467050 applies the frame's camera to the trees (SetCameraAndLodFactor, called at 0x00467075)
/// unless the scene's byte +0x4D is 1 (0x00467057), when it returns at once: no camera is applied and the tree factor keeps its
/// value. The shadow maps' flag (0x004670A2) and Umbra's occlusion (0x00467095, replaced by Bevy's frustum culling and the room graph)
/// do not touch it.
#[test]
fn resolve_visibility_and_draw_0x00467050_a_skipped_frame_applies_no_camera() {
    let mut lod = factor(1.0);
    lod.apply_camera(Some(30f32.to_radians()), GameMode::Dialog);
    let drawn = lod.squared;
    assert!((drawn - 4.0).abs() < 1e-4);
    lod.apply_camera(None, GameMode::Dialog);
    assert_eq!(lod.squared, drawn);
}
