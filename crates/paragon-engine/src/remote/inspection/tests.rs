use super::{object, object_component, snapshot};
use bevy::prelude::*;
use paragon_core::game::combat::CreatureData;
use paragon_core::game::commands::mirror_facing;
use paragon_core::world::{
    World as RulesWorld,
    state::{
        movement_controller::Placed,
        object::{Object, ObjectType, model_state::ModelState, place::Place},
        standing::Standing,
    },
};
use serde_json::json;

/// The report mirrors the engine angle as `GetFacing` does: a creature walking +y (engine angle 0) reads 180 and
/// one walking -y (180) reads 0, as Eluvian's do; along x the two angles agree (#376).
#[test]
fn the_facing_reported_is_the_script_facing() {
    assert_eq!(mirror_facing(0.0).abs(), 180.0);
    assert_eq!(mirror_facing(180.0), 0.0);
    assert_eq!(mirror_facing(-90.0), -90.0);
    assert_eq!(mirror_facing(90.0), 90.0);
    assert!((mirror_facing(30.0) - 150.0).abs() < 1e-4);
}

#[test]
fn remote_object_placement_updates_the_component_and_notifies_the_host() {
    let mut world = World::new();
    let id = RulesWorld::install(&mut world).hero();
    world.resource_mut::<Messages<Placed>>().clear();
    let at = [1.0, 2.0, 3.0];
    let answer = object(In(Some(json!({ "id": id, "at": at }))), &mut world).unwrap();

    assert_eq!(answer["position"], json!(at));
    let place = object_component::<Place>(&world, id).unwrap();
    assert_eq!(place.position.to_array(), at);
    let placed = world.resource::<Messages<Placed>>();
    assert_eq!(placed.len(), 1);
    assert_eq!(placed.iter_current_update_messages().next().unwrap().object, id);
}

#[test]
fn object_state_only_marks_components_whose_fields_change() {
    let mut world = World::new();
    let rules = RulesWorld::install(&mut world);
    let id = rules.hero();
    let entity = rules.entity_of(id).unwrap();
    world.clear_trackers();

    let params = json!({
        "id": id,
        "state": { "allegiance.group": 77, "creature.profile.rank": 13, "scene.unknown": 99 },
    });
    object(In(Some(params.clone())), &mut world).unwrap();
    let hero = world.entity(entity);
    assert!(hero.get_ref::<Standing>().unwrap().is_changed());
    assert!(hero.get_ref::<CreatureData>().unwrap().is_changed());
    assert!(!hero.get_ref::<Object>().unwrap().is_changed());
    assert!(!hero.get_ref::<ModelState>().unwrap().is_changed());
    assert!(!hero.get_ref::<Place>().unwrap().is_changed());

    world.clear_trackers();
    object(In(Some(params)), &mut world).unwrap();
    let hero = world.entity(entity);
    assert!(!hero.get_ref::<Standing>().unwrap().is_changed());
    assert!(!hero.get_ref::<CreatureData>().unwrap().is_changed());
}

#[test]
fn snapshot_numbers_duplicate_creatures_in_object_id_order() {
    use paragon_core::scripting::value::OBJECT_INVALID;

    let mut rules = paragon_core::world::World::default();
    for id in [900, 300] {
        let object = rules.add(
            ObjectType::Creature,
            "duplicate",
            "creature",
            OBJECT_INVALID,
            paragon_core::math::Vec3::ZERO,
        );
        rules.rekey(object, id);
    }
    let mut world = World::new();
    rules.move_into(&mut world);
    world.init_resource::<bevy::diagnostic::FrameCount>();

    let answer = snapshot(In(None), &mut world).expect("snapshot");
    assert_eq!(answer["creatures"]["duplicate|creature#0"]["id"], 300);
    assert_eq!(answer["creatures"]["duplicate|creature#1"]["id"], 900);
}
