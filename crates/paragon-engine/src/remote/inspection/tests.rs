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

#[test]
fn area_lock_status_follows_the_controllers_unlock_action() {
    use paragon_core::world::game::Data;

    struct Controller([i32; 2]);
    impl Data for Controller {
        fn placeable_state(&self, _: i32, state: i32) -> Option<[i32; 7]> {
            let action = *self.0.get(state as usize)?;
            Some([action, 0, 0, 0, 0, 0, 0])
        }
    }

    let mut rules = RulesWorld::default();
    let id = rules.add(
        ObjectType::Placeable,
        "chest",
        "chest",
        rules.hero(),
        paragon_core::math::Vec3::ZERO,
    );
    // The Ishal door offers Open and the chest offers Loot in state zero.
    // Both offer Unlock in state one. A lever never offers it.
    for (actions, expected) in [
        ([1, 3], [false, true]),
        ([11, 3], [false, true]),
        ([5, 5], [false, false]),
        ([3, 1], [true, false]),
    ] {
        for (state, locked) in expected.into_iter().enumerate() {
            rules.placeable_mut(id).unwrap().load(state as i32);
            assert_eq!(super::area::locked(&rules, &Controller(actions), id), locked);
        }
    }
}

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

#[test]
fn area_objects_filter_by_area_kind_and_distance_and_measure_trigger() {
    use paragon_core::math::{Vec2 as Point, Vec3 as Position};
    let mut world = World::new();
    let w = RulesWorld::install(&mut world);
    let area = w.add(ObjectType::Area, "town", "", w.module(), Position::ZERO);
    w.put_in_area(w.hero(), area);
    let t = w.add(ObjectType::Trigger, "gate", "", area, Position::ZERO);
    w.script_state_mut(t)
        .unwrap()
        .locals
        .strings
        .insert("TRIGGER_AT_DEST_TAG".into(), "gate_exit".into());
    w.insert_trigger_outline(t, vec![Point::ZERO, Point::new(3., 0.), Point::new(0., 3.)]);
    w.add(ObjectType::Trigger, "far", "", area, Position::new(5., 0., 0.));
    w.add(ObjectType::Trigger, "other", "", w.module(), Position::ZERO);
    let report = super::area_objects(In(Some(json!({"kind":"triggers","near":[0,0,0],"radius":1}))), &world).unwrap();
    assert_eq!(report["area"], "town");
    assert_eq!(report["triggers"].as_array().unwrap().len(), 1);
    assert_eq!(report["triggers"][0]["centroid"], json!([1.0, 1.0, 0.0]));
    assert_eq!(report["triggers"][0]["transition_target"]["waypoint"], "gate_exit");
    assert!(report.get("creatures").is_none());
    assert!(super::area_objects(In(Some(json!({"radius":-1}))), &world).is_err());
}

#[test]
fn journal_preserves_groups_completion_and_party() {
    use paragon_core::world::plots::journal::{JournalEntry, PlotGroup};
    let mut world = World::new();
    let w = RulesWorld::install(&mut world);
    paragon_core::game::party::membership::join_new_game(w);
    let hero = w.hero();
    let j = &mut w.plots_mut().journal;
    j.groups.push(PlotGroup::new("chapter", 1));
    j.in_progress.push(JournalEntry {
        resref: "active".into(),
        group: "chapter".into(),
        ..default()
    });
    j.completed.push(JournalEntry {
        resref: "past".into(),
        completed: true,
        ..default()
    });
    let report = super::journal(In(None), &world).unwrap();
    assert_eq!(report["active"][0]["group"], "chapter");
    assert_eq!(report["completed"][0]["title"], "past");
    assert_eq!(report["party"][0]["id"], hero);
}

#[cfg(feature = "gui")]
#[test]
fn watchdog_reports_an_empty_gui_until_its_last_panel_finishes_the_mode() {
    use bevy::ecs::system::RunSystemOnce;
    use paragon_core::gui::GameMode;

    let mut world = World::new();
    let w = RulesWorld::install(&mut world);
    w.game_mode_controller_mut().set_mode_for_test(GameMode::Gui);
    let empty_gui = |world: &mut World| {
        let report = world.run_system_once_with(super::watchdog, None).unwrap().unwrap();
        report["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["kind"] == "empty_gui")
    };
    assert!(empty_gui(&mut world));
    assert!(RulesWorld::from_ecs_mut(&mut world).finish_gui_mode());
    assert!(!empty_gui(&mut world));
}

#[test]
fn ortan_spirit_can_stand_on_the_edge_beside_the_watchdog_ray() {
    let ground = crate::movement::ground::Ground::test_slope(0.);
    let cap = paragon_core::world::placement::Controller::new(1.7, 0.5);
    // At Ortan the upper step was 0.144 m above the spirit's feet, with
    // the centre past the edge. The test box ends at y = 10.
    let supported = |y, z| super::diagnostics::supported_on_edge(&ground, [0., y, z], cap);
    assert!(supported(10.3, -0.144));
    assert!(!supported(10.5, -0.144), "clear of the edge");
    assert!(!supported(10.3, 0.8), "air above the step");
    assert!(!supported(10.3, -0.7), "beside a vertical wall");
}

#[test]
fn watchdog_checks_ground_only_for_active_creatures() {
    use bevy::ecs::system::RunSystemOnce;
    use paragon_core::math::Vec3 as Position;
    let mut world = World::new();
    world.insert_resource(crate::movement::ground::Ground::test_slope(0.0));
    let w = RulesWorld::install(&mut world);
    let area = w.add(ObjectType::Area, "fade", "", w.module(), Position::ZERO);
    w.put_in_area(w.hero(), area);
    let offset = Position::new(1., 1., 1.);
    let waiting = w.add(ObjectType::Creature, "wisp", "", area, offset);
    let active = w.add(ObjectType::Creature, "wisp", "", area, offset);
    w.activity_mut(waiting).unwrap().active = false;
    let report = world.run_system_once_with(super::watchdog, None).unwrap().unwrap();
    let off_ground: Vec<_> = report["issues"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["kind"] == "off_ground")
        .map(|i| i["id"].clone())
        .collect();
    assert_eq!(off_ground, [json!(active)]);
}

#[test]
fn watchdog_separates_off_grid_scenery_from_interactive_actors() {
    use bevy::ecs::system::RunSystemOnce;
    use paragon_core::{
        ai::pathfinding::{grid::WalkGrid, patch_stamp::WalkPatch},
        math::Vec3 as Position,
    };
    use std::sync::Arc;
    struct NoTypes;
    impl paragon_core::world::objects::walk_patch::PlaceableTypes for NoTypes {
        fn walk_patches(&self, _: i32) -> Option<Arc<Vec<WalkPatch>>> {
            None
        }
        fn removed_when_dead(&self, _: i32) -> bool {
            false
        }
    }
    let mut world = World::new();
    world.insert_resource(crate::movement::ground::Ground::test_slope(0.0));
    let w = RulesWorld::install(&mut world);
    let area = w.add(ObjectType::Area, "camp", "", w.module(), Position::ZERO);
    w.put_in_area(w.hero(), area);
    let at = Position::new(1., 1., 7.);
    let guard = w.add(ObjectType::Creature, "guard", "", area, at);
    let merchant = w.add(ObjectType::Creature, "merchant", "", area, at);
    w.standing_mut(guard).unwrap().interaction.interactive = false;
    w.standing_mut(merchant).unwrap().interaction.interactive = true;
    w.set_walk_grid(area, WalkGrid::new(default()), Arc::new(NoTypes));
    let report = world.run_system_once_with(super::watchdog, None).unwrap().unwrap();
    assert_eq!(report["summary"]["scenery"][0]["id"], guard);
    let issues = report["issues"].as_array().unwrap();
    assert!(!issues.iter().any(|i| i["id"] == guard));
    assert!(issues.iter().any(|i| i["kind"] == "off_ground" && i["id"] == merchant));
}

#[test]
fn watchdog_keeps_perched_ambient_actors_in_scenery_only_while_physics_is_disabled() {
    use bevy::ecs::system::RunSystemOnce;
    use paragon_core::{gui::PHYSICS_DISABLED, math::Vec3 as Position};
    let mut world = World::new();
    world.insert_resource(crate::movement::ground::Ground::test_slope(0.0));
    let w = RulesWorld::install(&mut world);
    let area = w.add(ObjectType::Area, "keep", "", w.module(), Position::ZERO);
    w.put_in_area(w.hero(), area);
    let bird = w.add(ObjectType::Creature, "perched", "", area, Position::new(1., 1., 5.));
    w.standing_mut(bird).unwrap().interaction.interactive = true;
    for (enabled, disabled, z, scenery) in [
        (83, 1, 5., true),
        (83, 0, 5., false),
        (0, 1, 5., false),
        // Below the floor but still within the ground ray's three-metre lift.
        (83, 1, -2., false),
    ] {
        let w = RulesWorld::from_ecs_mut(&mut world);
        w.place_mut(bird).unwrap().position.z = z;
        let locals = &mut w.script_state_mut(bird).unwrap().locals.ints;
        locals.insert("AMBIENT_SYSTEM_STATE".into(), enabled);
        locals.insert(PHYSICS_DISABLED.into(), disabled);
        let report = world.run_system_once_with(super::watchdog, None).unwrap().unwrap();
        let contains = |rows: &serde_json::Value| {
            rows.as_array()
                .unwrap()
                .iter()
                .any(|i| i["kind"] == "off_ground" && i["id"] == bird)
        };
        assert_eq!(
            contains(&report["summary"]["scenery"]),
            scenery,
            "{enabled} {disabled} {z}: {report}"
        );
        assert_eq!(
            contains(&report["issues"]),
            !scenery,
            "{enabled} {disabled} {z}: {report}"
        );
    }
}

#[test]
fn watchdog_requires_corpse_shapes_in_visible_rooms_within_draw_distance() {
    use bevy::ecs::system::RunSystemOnce;
    use paragon_core::world::objects::scene::Scene;
    use paragon_core::{game::combat::HEALTH, math::Vec3 as Position, world::properties::PropertyValue};
    let mut world = World::new();
    let w = RulesWorld::install(&mut world);
    let area = w.add(ObjectType::Area, "basement", "", w.module(), Position::ZERO);
    w.put_in_area(w.hero(), area);
    let corpse = w.add(ObjectType::Creature, "sentinel", "", area, Position::ZERO);
    w.store_property(corpse, HEALTH, PropertyValue::Current, 0.);
    w.set_money(corpse, 5);
    for (room, nearby) in [(false, true), (true, true), (true, false), (true, true)] {
        let model = RulesWorld::from_ecs_mut(&mut world).model_state_mut(corpse).unwrap();
        model.shown_in_room = room;
        model.scene = if nearby { Scene::default() } else { Scene::gone() };
        let report = world.run_system_once_with(super::watchdog, None).unwrap().unwrap();
        let invalid = report["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["kind"] == "invalid_loot" && i["id"] == corpse);
        assert_eq!(invalid, room && nearby);
    }
}

#[test]
fn watchdog_distinguishes_a_downed_followers_shared_pack_from_a_pickup() {
    use bevy::ecs::system::RunSystemOnce;
    use paragon_core::{
        game::{Game, combat::HEALTH, effects::shimmer, party::membership},
        math::Vec3 as Position,
        world::properties::PropertyValue,
    };
    let mut world = World::new();
    let w = RulesWorld::install(&mut world);
    let area = w.add(ObjectType::Area, "roof", "", w.module(), Position::ZERO);
    w.put_in_area(w.hero(), area);
    let ally = w.add(ObjectType::Creature, "ally", "", area, Position::ZERO);
    membership::set_follower_state(w, ally, membership::ACTIVE);
    w.set_money(w.party(), 5);
    w.store_property(ally, HEALTH, PropertyValue::Current, 0.);
    let model = w.model_state_mut(ally).unwrap();
    model.shown_in_room = true;
    model.scene = paragon_core::world::objects::scene::Scene::default();
    assert!(paragon_core::game::combat::has_loot(w, w.get(ally).unwrap()));
    let check = |world: &mut World, expected: bool| {
        let report = world.run_system_once_with(super::watchdog, None).unwrap().unwrap();
        let flagged = report["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["kind"] == "invalid_loot" && i["id"] == ally);
        assert_eq!(flagged, expected, "{report}");
    };
    check(&mut world, false);
    let w = RulesWorld::from_ecs_mut(&mut world);
    shimmer::set_object_interactive(&mut Game::bare(w), ally, true);
    assert!(shimmer::has_marker(w, ally));
    check(&mut world, true);
}

#[test]
fn watchdog_distinguishes_a_recruited_replacement_from_unrelated_hidden_loot() {
    use bevy::ecs::system::RunSystemOnce;
    use paragon_core::{
        game::{combat::HEALTH, party::membership::set_follower_state},
        math::Vec3 as Position,
        world::properties::PropertyValue,
    };
    let mut world = World::new();
    let w = RulesWorld::install(&mut world);
    let area = w.add(ObjectType::Area, "road", "", w.module(), Position::ZERO);
    w.put_in_area(w.hero(), area);
    let corpse = w.add(ObjectType::Creature, "enemy", "enemy", area, Position::ZERO);
    let recruit = w.add(ObjectType::Creature, "friend", "friend", area, Position::ZERO);
    for id in [corpse, recruit] {
        let actor = w.get_mut(id).unwrap();
        actor.name.text = Some("Scout".into());
        actor.dialog.conversation = "scout_main".into();
    }
    w.store_property(recruit, HEALTH, PropertyValue::Current, 50.);
    w.store_property(corpse, HEALTH, PropertyValue::Current, 0.);
    w.set_money(corpse, 5);
    w.activity_mut(corpse).unwrap().active = false;
    let check = |world: &mut World, replaced: bool| {
        let report = world.run_system_once_with(super::watchdog, None).unwrap().unwrap();
        let invalid = report["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["kind"] == "invalid_loot" && i["id"] == corpse);
        assert_eq!(invalid, !replaced, "{report}");
        if replaced {
            assert_eq!(report["summary"]["scenery"][0]["replacement"], recruit);
        }
    };
    check(&mut world, false);
    set_follower_state(RulesWorld::from_ecs_mut(&mut world), recruit, 1);
    check(&mut world, true);
    RulesWorld::from_ecs_mut(&mut world)
        .get_mut(recruit)
        .unwrap()
        .dialog
        .conversation
        .clear();
    check(&mut world, false);
}

#[test]
fn watchdog_matches_a_staged_corpse_only_to_its_nearby_dialogue_body() {
    use bevy::ecs::system::RunSystemOnce;
    use paragon_core::{game::combat::HEALTH, math::Vec3 as Position, world::properties::PropertyValue};
    let mut world = World::new();
    let w = RulesWorld::install(&mut world);
    let area = w.add(ObjectType::Area, "forest", "", w.module(), Position::ZERO);
    w.put_in_area(w.hero(), area);
    let corpse = w.add(ObjectType::Creature, "hunter_dead", "hunter", area, Position::ZERO);
    let body = w.add(ObjectType::Placeable, "body", "body", area, Position::ZERO);
    for id in [corpse, body] {
        w.activity_mut(id).unwrap().active = false;
        let actor = w.get_mut(id).unwrap();
        actor.name.text = Some("Scout".into());
        actor.dialog.conversation = "scout_main".into();
    }
    w.store_property(corpse, HEALTH, PropertyValue::Current, 0.);
    w.set_money(corpse, 5);
    for (distance, name, dialog, staged) in [
        (0.34, "Scout", "scout_main", true),
        (2.0, "Scout", "scout_main", false),
        (0.34, "Guard", "scout_main", false),
        (0.34, "Scout", "other", false),
    ] {
        let w = RulesWorld::from_ecs_mut(&mut world);
        w.place_mut(body).unwrap().position.x = distance;
        let actor = w.get_mut(body).unwrap();
        actor.name.text = Some(name.into());
        actor.dialog.conversation = dialog.into();
        let report = world.run_system_once_with(super::watchdog, None).unwrap().unwrap();
        let invalid = report["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["kind"] == "invalid_loot" && i["id"] == corpse);
        assert_eq!(invalid, !staged, "{report}");
        if staged {
            assert_eq!(report["summary"]["scenery"][0]["placeable"], body);
        }
    }
}

#[test]
fn watchdog_checks_preplaced_loot_when_the_encounter_opens() {
    use bevy::ecs::system::RunSystemOnce;
    use paragon_core::{
        game::{combat::HEALTH, effects::death::SPAWN_DEAD},
        math::Vec3 as Position,
        world::properties::PropertyValue,
    };

    let mut world = World::new();
    let w = RulesWorld::install(&mut world);
    let area = w.add(ObjectType::Area, "courtyard", "", w.module(), Position::ZERO);
    w.put_in_area(w.hero(), area);
    let corpse = w.add(ObjectType::Creature, "herald", "", area, Position::ZERO);
    w.store_property(corpse, HEALTH, PropertyValue::Current, 0.);
    w.set_money(corpse, 5);
    let model = w.model_state_mut(corpse).unwrap();
    model.shown_in_room = true;
    model.scene = paragon_core::world::objects::scene::Scene::default();
    for (flag, active, staged) in [(1, false, true), (1, true, false), (0, false, false), (2, false, false)] {
        let w = RulesWorld::from_ecs_mut(&mut world);
        w.activity_mut(corpse).unwrap().active = active;
        w.script_state_mut(corpse)
            .unwrap()
            .locals
            .ints
            .insert(SPAWN_DEAD.into(), flag);
        let report = world.run_system_once_with(super::watchdog, None).unwrap().unwrap();
        let invalid = report["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["kind"] == "invalid_loot" && i["id"] == corpse);
        assert_eq!(invalid, !staged, "{report}");
        if staged {
            assert_eq!(report["summary"]["scenery"][0]["kind"], "inactive_spawn_dead");
        }
    }
}

#[test]
fn watchdog_checks_hidden_loot_until_the_creature_returns_to_its_area_pool() {
    use bevy::ecs::system::RunSystemOnce;
    use paragon_core::{game::combat::HEALTH, math::Vec3 as Position, world::properties::PropertyValue};

    let mut world = World::new();
    let w = RulesWorld::install(&mut world);
    let area = w.add(ObjectType::Area, "courtyard", "", w.module(), Position::ZERO);
    w.put_in_area(w.hero(), area);
    let corpse = w.add(ObjectType::Creature, "pool_scout0", "scout", area, Position::ZERO);
    w.store_property(corpse, HEALTH, PropertyValue::Current, 0.);
    w.set_money(corpse, 9514);
    w.activity_mut(corpse).unwrap().active = false;
    let check = |world: &mut World, returned: bool| {
        let report = world.run_system_once_with(super::watchdog, None).unwrap().unwrap();
        let contains = |list: &serde_json::Value, kind: &str| {
            list.as_array()
                .unwrap()
                .iter()
                .any(|i| i["kind"] == kind && i["id"] == corpse)
        };
        assert_eq!(contains(&report["issues"], "invalid_loot"), !returned, "{report}");
        assert_eq!(
            contains(&report["summary"]["scenery"], "returned_to_pool"),
            returned,
            "{report}"
        );
    };
    check(&mut world, false);
    let w = RulesWorld::from_ecs_mut(&mut world);
    w.ensure_pool_ref(corpse, "scout");
    w.add_pooled_object(area, corpse);
    w.set_pool_available(corpse, false);
    check(&mut world, false);
    RulesWorld::from_ecs_mut(&mut world).set_pool_available(corpse, true);
    check(&mut world, true);
    // Restoring the corpse can reapply its marker without creating a bag.
    let w = RulesWorld::from_ecs_mut(&mut world);
    use paragon_core::game::{Game, effects::shimmer};
    shimmer::set_object_interactive(&mut Game::bare(w), corpse, true);
    assert!(shimmer::has_marker(w, corpse));
    check(&mut world, true);
    let w = RulesWorld::from_ecs_mut(&mut world);
    let bag = w.add(ObjectType::Placeable, "bag", "", area, Position::ZERO);
    w.creature_mut(corpse).unwrap().corpse.body_bag = Some(bag);
    check(&mut world, false);
    // creature_core forces a temporary bag, disables it and schedules its removal.
    let w = RulesWorld::from_ecs_mut(&mut world);
    w.activity_mut(bag).unwrap().active = false;
    w.standing_mut(bag).unwrap().interaction.interactive = false;
    check(&mut world, false);
    paragon_core::world::destroy::queue(RulesWorld::from_ecs_mut(&mut world), bag, 20000);
    check(&mut world, true);
    let w = RulesWorld::from_ecs_mut(&mut world);
    w.standing_mut(bag).unwrap().removal.destroyable = false;
    check(&mut world, false);
    let w = RulesWorld::from_ecs_mut(&mut world);
    w.destroy(bag).unwrap();
    assert_eq!(w.creature(corpse).unwrap().corpse.body_bag, Some(bag));
    check(&mut world, true);
    RulesWorld::from_ecs_mut(&mut world).set_pool_available(corpse, false);
    check(&mut world, false);
}

#[test]
fn only_ignore_hidden_inventory_during_scripted_corpse_removal() {
    use bevy::ecs::system::RunSystemOnce;
    use paragon_core::{game::combat::HEALTH, math::Vec3 as Position, world::properties::PropertyValue};
    let mut world = World::new();
    let w = RulesWorld::install(&mut world);
    let area = w.add(ObjectType::Area, "tower", "", w.module(), Position::ZERO);
    w.put_in_area(w.hero(), area);
    let corpse = w.add(ObjectType::Creature, "abomination", "", area, Position::ZERO);
    w.store_property(corpse, HEALTH, PropertyValue::Current, 0.);
    w.set_money(corpse, 5);
    w.activity_mut(corpse).unwrap().active = false;
    let invalid = |world: &mut World| {
        let report = world.run_system_once_with(super::watchdog, None).unwrap().unwrap();
        report["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["kind"] == "invalid_loot" && i["id"] == corpse)
    };
    assert!(invalid(&mut world));
    paragon_core::world::destroy::queue(RulesWorld::from_ecs_mut(&mut world), corpse, 1500);
    assert!(!invalid(&mut world));
    let w = RulesWorld::from_ecs_mut(&mut world);
    w.standing_mut(corpse).unwrap().removal.destroyable = false;
    assert!(invalid(&mut world));
}

#[test]
fn watchdog_catches_nonfinite_creatures() {
    use bevy::ecs::system::RunSystemOnce;
    let mut world = World::new();
    let w = RulesWorld::install(&mut world);
    let hero = w.hero();
    w.place_mut(hero).unwrap().position.x = f32::NAN;
    let report = world.run_system_once_with(super::watchdog, None).unwrap().unwrap();
    assert_eq!(report["ok"], false);
    assert!(
        report["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["kind"] == "invalid_position" && i["id"] == hero)
    );
}
