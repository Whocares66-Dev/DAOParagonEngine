//! Contracts of the renderer's rules held in core, through its public API. Each test is named for the exe function whose
//! behaviour it holds.

use paragon_core::GameMode;
use paragon_core::light::low_detail_sun;
use paragon_core::light_group::{Candidate, Fade, LightGroup};
use paragon_core::material_instance::{
    DEFAULT_MATERIAL_OBJECT, apply_pass_parameters, instance_draws, material_object_resource, set_material_object,
};
use paragon_core::object_node::{ActorType, NodeWorld, update_world_transform};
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
        lod.set_camera_and_lod_factor(Some(0.2), mode);
        assert_eq!(lod.squared, 2.25);
    }
}

/// 0x0052E8F0 in any other mode: min(3, 1 / (fov / 60 degrees)) times the detail, squared. A camera of 60 degrees changes
/// nothing, 30 degrees doubles the factor, and 10 degrees is held by the cap (0x0052EA0E: the cap is kept when the
/// reciprocal is not below 3).
#[test]
fn set_camera_and_lod_factor_0x0052e8f0_elsewhere_scales_by_the_capped_fov() {
    let mut lod = factor(1.0);
    lod.set_camera_and_lod_factor(Some(60f32.to_radians()), GameMode::Dialog);
    assert!((lod.squared - 1.0).abs() < 1e-5);
    lod.set_camera_and_lod_factor(Some(30f32.to_radians()), GameMode::Cutscene);
    assert!((lod.squared - 4.0).abs() < 1e-4);
    lod.set_camera_and_lod_factor(Some(10f32.to_radians()), GameMode::Cutscene);
    assert!((lod.squared - 9.0).abs() < 1e-4);
    let mut lod = factor(0.5);
    lod.set_camera_and_lod_factor(Some(30f32.to_radians()), GameMode::Gui);
    assert!((lod.squared - 1.0).abs() < 1e-4);
}

/// 0x0052E8F0 with a fov of zero: the reciprocal is infinite and the cap of 3 holds (0x0052EA0E, the divide at 0x0052E9EF), where a
/// fov below zero keeps its negative reciprocal.
#[test]
fn set_camera_and_lod_factor_0x0052e8f0_a_zero_fov_takes_the_cap() {
    let mut lod = factor(1.0);
    lod.set_camera_and_lod_factor(Some(0.0), GameMode::Dialog);
    assert_eq!(lod.squared, 9.0);
}

/// 0x0052E8F0 with no game mode controller: `GetGameMode` (0x005D5E70) answers -1, which is neither mode 0 (0x0052E9DC)
/// nor 1 (0x0052E9E1), so the fov's scale applies.
#[test]
fn set_camera_and_lod_factor_0x0052e8f0_an_unknown_mode_scales_by_the_fov() {
    let mut lod = factor(1.0);
    lod.set_camera_and_lod_factor(Some(30f32.to_radians()), GameMode::Invalid);
    assert!((lod.squared - 4.0).abs() < 1e-4);
}

/// 0x0052E8F0 while the game does not render (the graphics slot 0xF8, 0x0052E9C3): the factor is 1 whatever the detail
/// or mode.
#[test]
fn set_camera_and_lod_factor_0x0052e8f0_without_rendering_is_one() {
    let mut lod = factor(1.5);
    lod.rendering_enabled = false;
    lod.set_camera_and_lod_factor(Some(30f32.to_radians()), GameMode::Cutscene);
    assert_eq!(lod.squared, 1.0);
}

/// 0x0052E8F0 keeps the factor it had while a movie is captured (0x0052E9A3), when no camera was chosen (0x0052E9AB: a
/// camera of kind 3, 0x0052E90D, or kinds 0x0052E92E, 0x0052E93C, 0x0052E94A and a wrapped camera 0x0052E951 that give
/// none), and refreshes it only when a camera is applied. The trees' SetCamera call (0x0052EA45) is the DLL's.
#[test]
fn set_camera_and_lod_factor_0x0052e8f0_keeps_the_last_factor_unless_a_camera_is_applied() {
    let mut lod = factor(1.0);
    lod.set_camera_and_lod_factor(Some(30f32.to_radians()), GameMode::Dialog);
    let held = lod.squared;
    lod.detail = 1.5;
    lod.set_camera_and_lod_factor(None, GameMode::Explore);
    assert_eq!(lod.squared, held);
    lod.capture_movie = true;
    lod.set_camera_and_lod_factor(Some(0.2), GameMode::Explore);
    assert_eq!(lod.squared, held);
    lod.capture_movie = false;
    lod.set_camera_and_lod_factor(Some(0.2), GameMode::Explore);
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
    let none = update_world_transform(None, &mut changed);
    assert_eq!((none.world, none.set_actor_pose), (NodeWorld::Composed, false));
    let kinematic = update_world_transform(Some(ActorType::Kinematic), &mut changed);
    assert_eq!((kinematic.world, kinematic.set_actor_pose), (NodeWorld::Composed, true));
    let fixed = update_world_transform(Some(ActorType::Static), &mut changed);
    assert_eq!((fixed.world, fixed.set_actor_pose), (NodeWorld::Composed, false));
    assert!(changed, "only a dynamic actor's update clears the byte");
}

/// 0x0055E9D0 (the dynamic node's world from the actor's pose, 0x0055EA2F) for a dynamic actor: while its pose-changed byte (+0x160) is set the node takes the actor's global pose and
/// the byte is cleared; with the byte clear (0x0055EA13) the matrices keep their values. Children follow (0x0055EC4F, 0x0055EC6B:
/// Bevy's transform propagation).
#[test]
fn update_world_transform_0x0055e9d0_a_dynamic_actor_drives_the_node_once_per_change() {
    let mut changed = true;
    let first = update_world_transform(Some(ActorType::Dynamic), &mut changed);
    assert_eq!((first.world, first.set_actor_pose), (NodeWorld::FromActor, false));
    assert!(!changed);
    assert_eq!(
        update_world_transform(Some(ActorType::Dynamic), &mut changed).world,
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
    lod.set_camera_and_lod_factor(Some(30f32.to_radians()), GameMode::Dialog);
    let drawn = lod.squared;
    assert!((drawn - 4.0).abs() < 1e-4);
    lod.set_camera_and_lod_factor(None, GameMode::Dialog);
    assert_eq!(lod.squared, drawn);
}

fn lamp(id: usize, version: u8, score: f32) -> Candidate {
    Candidate {
        id,
        version,
        score,
        marked: false,
    }
}

fn ids(group: &LightGroup) -> Vec<usize> {
    group.slots().iter().map(|s| s.id).collect()
}

/// LightList::ChooseFor 0x00463E40, the count taken (0x00463FF7, 0x00464002): every candidate is sorted by LightBefore
/// (lower version first, 0x00463FA9 and on) and the ones scoring above 0 are counted over all of them, so the head of the sorted
/// list that many long is taken, a lower-version lamp that scores nothing before a scoring one of a higher version
/// (0x00463FF9 counts the scoring over all of them; the scoring and counting loops, 0x00463F65, 0x00464002, 0x0046415D, go over every candidate; the take is 0x00464058's order:
/// the advance first, then the choice).
#[test]
fn choose_for_0x00463e40_takes_as_many_from_the_sorted_head_as_score_above_zero() {
    let mut group = LightGroup::new(3);
    group.choose_for(&[lamp(0, 1, 5.0), lamp(1, 0, 0.0), lamp(2, 0, 2.0)], false, 0.0);
    // Sorted: 2 (v0, 2.0), 1 (v0, 0.0), 0 (v1, 5.0); two score, so two are taken: 2 and 1.
    assert_eq!(ids(&group), [2, 1]);
}

/// 0x00463E40 an empty candidate list clears the group at once (0x00463E55, 0x00463E63, 0x00463E7B, 0x00463E87: no vector, or
/// none in it), with no fade out.
#[test]
fn choose_for_0x00463e40_an_empty_list_clears_the_group_at_once() {
    let mut group = LightGroup::new(3);
    group.choose_for(&[lamp(0, 0, 1.0)], false, 0.0);
    group.choose_for(&[], false, 0.016);
    assert!(group.slots().is_empty());
}

/// 0x00463E40, the group's capacity (0x0046403A: the count taken is held to +0x4; 0x00464113: a newcomer needs a free slot).
#[test]
fn choose_for_0x00463e40_holds_the_group_to_its_capacity() {
    let mut group = LightGroup::new(2);
    group.choose_for(&[lamp(0, 0, 3.0), lamp(1, 0, 2.0), lamp(2, 0, 1.0)], false, 0.0);
    assert_eq!(ids(&group), [0, 1]);
}

/// 0x00463E40 a newcomer fades in only when this call's advance freed a slot (0x0046411A: freed <= 0 leaves the fade off;
/// 0x00464121: force; 0x0046412D: marked): the first choice and a lamp that takes a free slot appear at full strength.
#[test]
fn choose_for_0x00463e40_a_newcomer_into_a_free_slot_appears_at_full_strength() {
    let mut group = LightGroup::new(3);
    group.choose_for(&[lamp(0, 0, 3.0)], false, 0.0);
    group.choose_for(&[lamp(0, 0, 3.0), lamp(1, 0, 2.0)], false, 0.016);
    assert!(group.slots().iter().all(|s| s.fade == Fade::Full && s.weight() == 1.0));
}

/// 0x00463E40 a slot not chosen fades out (0x004641AA, 0x004641AF) holding its place; the advance at the start of the
/// next call (0x0046404E, run before the choice: 0x00464058) counts the time; the fades it starts are not advanced in the call that
/// starts them (0x004641E1, 0x004641E8: only a forced or marked choice advances at its end). A fade out past a quarter second drops the slot, and a
/// newcomer that takes the place that call fades in (0x0046411A taken the other way).
#[test]
fn choose_for_0x00463e40_a_dropped_light_fades_out_and_its_place_goes_to_a_newcomer_fading_in() {
    let mut group = LightGroup::new(1);
    group.choose_for(&[lamp(0, 0, 3.0), lamp(1, 0, 1.0)], false, 0.0);
    assert_eq!(ids(&group), [0]);
    // 1 now outscores 0: 0 turns to fade out this call, and 1 finds no free place.
    group.choose_for(&[lamp(0, 0, 1.0), lamp(1, 0, 3.0)], false, 0.1);
    assert_eq!(group.slots().len(), 1);
    assert_eq!(group.slots()[0].fade, Fade::Out);
    // The advance at the start of the next call runs the fade to 0.2 s, still short of a quarter second.
    group.choose_for(&[lamp(0, 0, 1.0), lamp(1, 0, 3.0)], false, 0.2);
    assert_eq!(ids(&group), [0]);
    // Then to 0.4 s: it ends, the place is freed, 1 takes it fading in.
    group.choose_for(&[lamp(0, 0, 1.0), lamp(1, 0, 3.0)], false, 0.2);
    assert_eq!(ids(&group), [1]);
    assert_eq!(group.slots()[0].fade, Fade::In);
    assert_eq!(group.slots()[0].weight(), 0.0);
}

/// 0x00463E40 a held slot (0x004640F9: the same light as the candidate) fading out that is chosen again turns to fade in
/// (0x00464192) and runs on from where it was:
/// SetFadeState 0x0046A430 gives it the quarter second less the time it had run.
#[test]
fn choose_for_0x00463e40_a_light_chosen_again_while_fading_out_fades_back_in_from_where_it_was() {
    let mut group = LightGroup::new(2);
    group.choose_for(&[lamp(0, 0, 3.0), lamp(1, 0, 2.0)], false, 0.0);
    group.choose_for(&[lamp(0, 0, 3.0), lamp(1, 0, 0.0)], false, 0.0);
    assert_eq!(group.slots()[1].fade, Fade::Out);
    group.choose_for(&[lamp(0, 0, 3.0), lamp(1, 0, 0.0)], false, 0.1);
    let before = group.slots()[1].weight();
    assert!((before - 0.6).abs() < 1e-5);
    group.choose_for(&[lamp(0, 0, 3.0), lamp(1, 0, 2.0)], false, 0.0);
    let slot = group.slots()[1];
    assert_eq!(slot.fade, Fade::In);
    assert!(
        (slot.weight() - before).abs() < 1e-5,
        "the weight goes on from {before}: {slot:?}"
    );
}

/// 0x00463E40 a forced choice (0x0046404E: the at-once flag) clears the group and ends every fade at once: the lights
/// taken are full and nothing fades.
#[test]
fn choose_for_0x00463e40_a_forced_choice_is_at_once() {
    let mut group = LightGroup::new(2);
    group.choose_for(&[lamp(0, 0, 3.0), lamp(1, 0, 2.0)], false, 0.0);
    group.choose_for(&[lamp(2, 0, 3.0), lamp(3, 0, 2.0)], true, 0.016);
    assert_eq!(ids(&group), [2, 3]);
    assert!(group.slots().iter().all(|s| s.fade == Fade::Full));
}

/// 0x00463E40 a marked first candidate (0x00464017) takes the cleared, at-once path with no advance before it.
#[test]
fn choose_for_0x00463e40_a_marked_light_clears_the_group() {
    let mut group = LightGroup::new(2);
    group.choose_for(&[lamp(0, 0, 3.0), lamp(1, 0, 2.0)], false, 0.0);
    let mut marked = lamp(2, 0, 1.0);
    marked.marked = true;
    group.choose_for(&[lamp(0, 0, 3.0), marked], false, 0.016);
    assert_eq!(ids(&group), [2, 0]);
    assert!(group.slots().iter().all(|s| s.fade == Fade::Full));
}

/// ChooseForMoving 0x00464560 at graphics detail 0 (0x0046471D) with a black figure sun (0x00464758, 0x00464766,
/// 0x00464774) and more than one static lamp (0x00464743): the second lamp's colour is the sun and its direction runs from
/// the lamp to the mesh's centre. The colour is the lamp's own (`ObjectNodeLight::Color` 0x0053CD90 multiplies by an effect's tint
/// only for a node that uses one, 0x0053CD97; a layout lamp has none).
#[test]
fn choose_for_moving_0x00464560_at_detail_zero_the_second_lamp_is_the_sun() {
    let lamps = [([0.0; 3], [9.0; 3]), ([0.0, 0.0, 10.0], [1.0, 0.5, 0.25])];
    let (direction, colour) = low_detail_sun(0, [0.0; 3], &lamps, [0.0, 0.0, 0.0]).expect("a sun");
    assert_eq!(colour, [1.0, 0.5, 0.25]);
    assert_eq!(direction, [0.0, 0.0, -1.0]);
}

/// 0x00464560: any other detail (0x00464724), a list of one or none (0x00464732, 0x00464743) and a sun that is not black
/// (0x00464758, 0x00464766, 0x00464774) leave the sun alone.
#[test]
fn choose_for_moving_0x00464560_leaves_the_sun_unless_all_three_hold() {
    let lamps = [([0.0; 3], [9.0; 3]), ([0.0, 0.0, 10.0], [1.0; 3])];
    assert!(low_detail_sun(1, [0.0; 3], &lamps, [0.0; 3]).is_none());
    assert!(low_detail_sun(0, [0.0; 3], &lamps[..1], [0.0; 3]).is_none());
    assert!(low_detail_sun(0, [0.0; 3], &[], [0.0; 3]).is_none());
    for sun in [[0.1, 0.0, 0.0], [0.0, 0.1, 0.0], [0.0, 0.0, 0.1]] {
        assert!(low_detail_sun(0, sun, &lamps, [0.0; 3]).is_none());
    }
}

/// 0x00464560 a mesh within 0.001 of the lamp on every axis (0x00464809, 0x0046482C, 0x0046484D) is lit from straight along
/// +y; one that differs by more on any axis takes the normalised difference.
#[test]
fn choose_for_moving_0x00464560_a_mesh_at_the_lamp_is_lit_along_y() {
    let lamps = [([0.0; 3], [1.0; 3]), ([1.0, 2.0, 3.0], [1.0; 3])];
    let (at, _) = low_detail_sun(0, [0.0; 3], &lamps, [1.0005, 2.0, 3.0005]).expect("a sun");
    assert_eq!(at, [0.0, 1.0, 0.0]);
    let (off, _) = low_detail_sun(0, [0.0; 3], &lamps, [1.0 + 0.002, 2.0, 3.0]).expect("a sun");
    assert!((off[0] - 1.0).abs() < 1e-6 && off[1] == 0.0 && off[2] == 0.0);
}

/// MaterialObjectManager::Load 0x004F72D0 reads "X.mao.xml" before "X.mao" (0x004F7470, 0x004F7485): the name is made a .mao one when
/// it is shorter than 4 characters (0x004F735C) or does not end in ".mao" (0x004F738F, case-insensitive).
#[test]
fn load_0x004f72d0_looks_for_the_xml_copy_before_the_plain_one() {
    let both = |n: &str| matches!(n, "fvi_wall.mao.xml" | "fvi_wall.mao");
    assert_eq!(
        material_object_resource("fvi_wall", both).as_deref(),
        Some("fvi_wall.mao.xml")
    );
    assert_eq!(
        material_object_resource("fvi_wall.mao", both).as_deref(),
        Some("fvi_wall.mao.xml")
    );
    let upper = |n: &str| n == "FVI_WALL.MAO";
    assert_eq!(
        material_object_resource("FVI_WALL.MAO", upper).as_deref(),
        Some("FVI_WALL.MAO")
    );
    let plain = |n: &str| n == "fvi_wall.mao";
    assert_eq!(
        material_object_resource("fvi_wall", plain).as_deref(),
        Some("fvi_wall.mao")
    );
    assert_eq!(
        material_object_resource("ab", |n| n == "ab.mao").as_deref(),
        Some("ab.mao")
    );
}

/// 0x004F72D0 neither resource found (0x004F74FF): nothing is read, the object is null and `GetObject` takes the default.
#[test]
fn load_0x004f72d0_finds_nothing_when_neither_resource_exists() {
    assert_eq!(material_object_resource("fvi_wall", |_| false), None);
}

/// 0x00463E40 a lone candidate takes no sort (0x00463F94) and is taken when its score is above 0 (0x00463F86) and not when it is
/// not.
#[test]
fn choose_for_0x00463e40_a_lone_candidate_is_taken_when_it_scores() {
    let mut group = LightGroup::new(3);
    group.choose_for(&[lamp(0, 0, 0.0)], false, 0.0);
    assert!(group.slots().is_empty());
    group.choose_for(&[lamp(0, 0, 0.5)], false, 0.0);
    assert_eq!(ids(&group), [0]);
}

/// 0x004F72D0 a resource that is found but does not parse gives a null object (0x004F7574, `TakeMaterialObject`; 0x004F75A1 the
/// not taken side), which `GetObject` 0x004F78E0 answers with the default material object: the name asked for is the
/// resource's, and the default's is the one the instance takes (`set_material_object` of an invalid object).
#[test]
fn load_0x004f72d0_a_resource_that_does_not_parse_is_drawn_as_the_default() {
    let found = material_object_resource("fvi_wall", |n| n == "fvi_wall.mao.xml").expect("found");
    assert_eq!(found, "fvi_wall.mao.xml");
    assert_eq!(set_material_object(&found, false), DEFAULT_MATERIAL_OBJECT);
}

/// LightList::AdvanceFades 0x0046AD90: a fade in that has run exactly a quarter second is still a fade in, one past it ends
/// (0x0046AE1D: the test is strict, 0.25 < time), becomes full (0x0046AE26) and its time is set back to 0 (0x0046AE2A).
#[test]
fn advance_fades_0x0046ad90_a_fade_in_ends_past_a_quarter_second_with_its_time_reset() {
    // One place: its light is dropped, fades out, and the call that ends the fade gives the place to a newcomer fading in.
    let mut group = LightGroup::new(1);
    group.choose_for(&[lamp(0, 0, 1.0)], false, 0.0);
    group.choose_for(&[lamp(0, 0, 0.0), lamp(1, 0, 1.0)], false, 0.0);
    assert_eq!(group.slots()[0].fade, Fade::Out);
    group.choose_for(&[lamp(0, 0, 0.0), lamp(1, 0, 1.0)], false, 0.3);
    assert_eq!(ids(&group), [1]);
    assert_eq!(group.slots()[0].fade, Fade::In);
    assert_eq!(group.advance_fades(false, 0.25), 0);
    assert_eq!(group.slots()[0].fade, Fade::In);
    group.advance_fades(false, 0.001);
    assert_eq!((group.slots()[0].fade, group.slots()[0].time), (Fade::Full, 0.0));
}

/// 0x0046AD90 the force flag (0x0046AE10) ends every fade at once whatever its time: a fade in becomes full, a fade out drops its
/// slot and is counted, and a slot that is full is left alone (0x0046ADF6), as is its time; a group nothing re-chose is advanced
/// on its own (0x0046ADE4, through `AdvanceLightGroupFades` 0x00461F20).
#[test]
fn advance_fades_0x0046ad90_forced_ends_every_fade() {
    let mut group = LightGroup::new(2);
    group.choose_for(&[lamp(0, 0, 1.0), lamp(1, 0, 1.0)], false, 0.0);
    group.choose_for(&[lamp(0, 0, 1.0), lamp(1, 0, 0.0)], false, 0.0);
    assert_eq!(group.slots()[1].fade, Fade::Out);
    assert_eq!(group.advance_fades(true, 0.0), 1);
    assert_eq!(ids(&group), [0]);
    assert_eq!(group.slots()[0].fade, Fade::Full);
    assert_eq!(group.advance_fades(true, 5.0), 0);
}

/// 0x0046AD90 an empty group has nothing to advance (0x0046AD98, 0x0046ADA2).
#[test]
fn advance_fades_0x0046ad90_an_empty_group_frees_nothing() {
    assert_eq!(LightGroup::new(3).advance_fades(false, 1.0), 0);
}
