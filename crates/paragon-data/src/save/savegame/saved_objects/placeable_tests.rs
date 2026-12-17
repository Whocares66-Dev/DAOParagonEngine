use super::*;

/// A world with one active placeable in the module, the object a save's placeable record is restored onto.
fn placeable_in_world() -> (World, u32) {
    let mut world = World::default();
    let module = world.module();
    let id = world.add(ObjectType::Placeable, "p", "p", module, paragon_core::math::Vec3::ZERO);
    world.activity_mut(id).unwrap().active = true;
    (world, id)
}

/// The placeable `saved` is restored onto, with the record's Active set as the world's placeable is.
fn placeable_loaded(saved: SavedPlaceable) -> (World, u32) {
    placeable_loaded_over(|_, _| (), saved)
}

/// The placeable `saved` is restored onto, after `before` has set it as its template would.
fn placeable_loaded_over(before: impl FnOnce(&mut World, u32), saved: SavedPlaceable) -> (World, u32) {
    let (mut world, id) = placeable_in_world();
    before(&mut world, id);
    let saved = SavedPlaceable {
        active: Some(true),
        ..saved
    };
    let mut f = functions(&mut world);
    f.game.tables = &crate::save::test_support::AnyItem;
    apply_placeable(&mut f, id, &saved, None);
    (world, id)
}

fn state_of(world: &World, id: u32, key: &str) -> Option<i32> {
    world.object_field(id, key).and_then(|v| v.word())
}

/// `CCPlaceable::LoadFromStruct` (0x0074FE30): a set body-bag flag (0x40D9) goes through `SetIsBodyBag(1)`
/// (0x0074FF15), so the bag is flagged and hidden at once: drawn at nothing, still in the scene (`SetVisibilityImmediate`
/// 0x00695C20 neither unregisters nor removes it).
#[test]
fn load_from_struct_0x0074fe30_a_saved_body_bag_is_flagged_and_hidden() {
    let (world, id) = placeable_loaded(SavedPlaceable {
        body_bag: Some(true),
        ..Default::default()
    });
    assert_eq!(state_of(&world, id, placeables::IS_BODY_BAG), Some(1));
    assert!(scene::drawn(&world, id));
    assert_eq!(scene::scene_alpha(&world, id), 0.0);
}

/// 0x0074FF0F `MOVZX EDX, AL` then the call with no test: a clear flag goes through `SetIsBodyBag(0)` too, the flag
/// 0 and the placeable shown at once, a bag hidden before the load included.
#[test]
fn load_from_struct_0x0074fe30_a_clear_body_bag_flag_shows_the_placeable() {
    let (world, id) = placeable_loaded_over(
        |world, id| {
            placeables::set_is_body_bag(world, id, 1);
        },
        SavedPlaceable {
            body_bag: Some(false),
            ..Default::default()
        },
    );
    assert_eq!(state_of(&world, id, placeables::IS_BODY_BAG), Some(0));
    assert!(scene::drawn(&world, id));
    assert_eq!(scene::scene_alpha(&world, id), 1.0);
}

/// 0x0074FE62: the saved state (0x3EE4) is stored as the current state (+0x658), not set through SetPlaceableState:
/// no transition is begun.
#[test]
fn load_from_struct_0x0074fe30_the_state_is_stored_without_a_transition() {
    let (world, id) = placeable_loaded(SavedPlaceable {
        state: Some(2),
        ..Default::default()
    });
    let placeable = world.placeable(id).unwrap();
    assert_eq!(placeable.state(), 2);
    assert!(!placeable.transition_playing());
}

/// SetMaxHealth (slot 0x12C) with 0x3F7C and SetCurrentHealth (slot 0x124) with 0x3F7B: the saved maximum and
/// health.
#[test]
fn load_from_struct_0x0074fe30_the_saved_health_and_maximum_come_back() {
    let (world, id) = placeable_loaded(SavedPlaceable {
        health: Some(20),
        max_health: Some(50),
        ..Default::default()
    });
    assert_eq!(state_of(&world, id, "placeable.durability.health"), Some(20));
    assert_eq!(state_of(&world, id, "placeable.durability.max_health"), Some(50));
}

/// SetObjectInteractive with 0x3EE6 (0x0074FEEB) comes after SetCurrentHealth: a saved health of 0 on an empty
/// placeable does not leave it not interactive where the save says it is useable, and a not-useable one stays so.
#[test]
fn load_from_struct_0x0074fe30_interactive_is_the_saved_useable_after_the_health() {
    for useable in [true, false] {
        let (world, id) = placeable_loaded(SavedPlaceable {
            health: Some(0),
            useable: Some(useable),
            ..Default::default()
        });
        assert_eq!(
            state_of(&world, id, "interaction.interactive"),
            Some(useable.into()),
            "useable {useable}"
        );
    }
}

/// The interactive byte (+0x42C) is taken before the item list's load (0x0075008B) and put back after it
/// (0x007500AD): a placeable saved as not usable stays so though its items are added.
#[test]
fn load_from_struct_0x0074fe30_the_items_leave_the_interactive_flag_as_saved() {
    let (world, id) = placeable_loaded(SavedPlaceable {
        useable: Some(false),
        items: vec![SavedItem {
            template: Some("x".into()),
            stack: Some(1),
            ..Default::default()
        }],
        ..Default::default()
    });
    assert_eq!(world.holdings(id).unwrap().inventory.len(), 1);
    assert_eq!(state_of(&world, id, "interaction.interactive"), Some(0));
}

/// 0x0074FF30: the lootable object (0x40DA, +0x664) is read whatever the body-bag flag: a placeable not flagged
/// keeps it.
#[test]
fn load_from_struct_0x0074fe30_the_lootable_object_is_kept_without_the_flag() {
    let (world, id) = placeable_loaded(SavedPlaceable {
        body_bag: Some(false),
        lootable_object: Some(7),
        ..Default::default()
    });
    assert_eq!(state_of(&world, id, "placeable.container.lootable_object"), Some(7));
}

/// Rank (0x3F7D), PickLock (0x3F82) and TreasureCategory (0x3F7E) replace the template's.
#[test]
fn load_from_struct_0x0074fe30_rank_lock_and_treasure_are_the_saves() {
    let (world, id) = placeable_loaded_over(
        |world, id| {
            if let Some(h) = world.placeable_mut(id) {
                h.lock.pick_lock = 10;
            }
        },
        SavedPlaceable {
            rank: Some(3),
            pick_lock: Some(40),
            treasure_group: Some(6),
            ..Default::default()
        },
    );
    assert_eq!(state_of(&world, id, "placeable.container.treasure_rank"), Some(3));
    assert_eq!(state_of(&world, id, "placeable.lock.pick_lock"), Some(40));
    assert_eq!(state_of(&world, id, "placeable.container.treasure_category"), Some(6));
}

/// 0x0074FFCD: the lootable creature appearance (0x3F81, +0x668) is kept as saved.
#[test]
fn load_from_struct_0x0074fe30_the_lootable_appearance_is_kept() {
    let (world, id) = placeable_loaded(SavedPlaceable {
        lootable_appearance: Some(3),
        ..Default::default()
    });
    assert_eq!(state_of(&world, id, BODY_BAG_APPEARANCE), Some(3));
}

/// SetPlotGiver (slot 0x188) with 0x4047, non-zero as 1 (0x00750005 SETNZ).
#[test]
fn load_from_struct_0x0074fe30_the_plot_giver_flag_comes_back() {
    for giver in [true, false] {
        let (world, id) = placeable_loaded(SavedPlaceable {
            plot_giver: Some(giver),
            ..Default::default()
        });
        assert_eq!(state_of(&world, id, "map_marker.plot_giver"), Some(giver.into()));
    }
}

/// 0x0075003B: the trap-detected flag (0x3F83, +0x5EC) is the saved byte.
#[test]
fn load_from_struct_0x0074fe30_the_trap_detected_flag_comes_back() {
    let (world, id) = placeable_loaded(SavedPlaceable {
        trap_detected: Some(true),
        ..Default::default()
    });
    assert_eq!(world.placeable(id).unwrap().trap_detected(), 1);
}

/// HasField at 0x00750048 and 0x0075006D: the trap's detection (0x3F84) and disarm (0x3F85) difficulties are
/// replaced only where the record has them; otherwise the template's stay.
#[test]
fn load_from_struct_0x0074fe30_trap_difficulties_only_where_saved() {
    let (world, id) = placeable_loaded_over(
        |world, id| {
            if let Some(h) = world.placeable_mut(id) {
                h.trap.checks.detection = 5;
                h.trap.checks.disarm = 6;
            }
        },
        SavedPlaceable {
            detect_check: Some(9),
            disarm_check: None,
            ..Default::default()
        },
    );
    assert_eq!(state_of(&world, id, "placeable.trap.checks.detection"), Some(9));
    assert_eq!(state_of(&world, id, "placeable.trap.checks.disarm"), Some(6));
}

/// The item list (0x3F5F, the item location's load at 0x007500AB) puts the saved items in the placeable, in order.
#[test]
fn load_from_struct_0x0074fe30_the_saved_items_are_held() {
    let item = |id: u32| SavedItem {
        id: Some(id),
        template: Some("x".into()),
        stack: Some(1),
        ..Default::default()
    };
    let (world, id) = placeable_loaded(SavedPlaceable {
        useable: Some(true),
        items: vec![item(500), item(501)],
        ..Default::default()
    });
    assert_eq!(world.holdings(id).unwrap().inventory, vec![500, 501]);
}

/// 0x0074FE50: a record loaded sets the first-entry flag (+0x6D0) to 1, so the placeable's entry into its area
/// sends no SPAWN (the area's loader marks it, `World::mark_spawned`); with no record (0x0074FE3B, the flag 0 at
/// 0x007500BF) the first entry sends one.
#[test]
fn load_from_struct_0x0074fe30_a_loaded_placeable_sends_no_spawn_and_a_fresh_one_does() {
    let (mut world, id) = placeable_loaded(SavedPlaceable::default());
    world.mark_spawned(id);
    let queued = world.queue_len();
    world.add_to_area(id);
    assert_eq!(world.queue_len(), queued, "loaded: no SPAWN");
    let (mut world, fresh) = placeable_in_world();
    world.script_state_mut(fresh).unwrap().disabled_events.clear();
    let queued = world.queue_len();
    world.add_to_area(fresh);
    assert_eq!(world.queue_len(), queued + 1, "no record: its SPAWN");
}

/// SetMaxHealth (slot 0x12C, 0x00750F70) leaves the current health, and SetCurrentHealth (0x0074E8E0) stores the
/// saved one with no clamp: a saved health above the saved maximum is kept.
#[test]
fn load_from_struct_0x0074fe30_the_saved_health_is_not_clamped_to_the_maximum() {
    let (world, id) = placeable_loaded(SavedPlaceable {
        health: Some(30),
        max_health: Some(10),
        useable: Some(true),
        ..Default::default()
    });
    assert_eq!(state_of(&world, id, "placeable.durability.health"), Some(30));
    assert_eq!(state_of(&world, id, "placeable.durability.max_health"), Some(10));
}

/// SetCurrentHealth (slot 0x124, 0x0074E8E0) with a saved 0: a type removed when dead has its shapes take Items
/// alone; a type that stays keeps them; a saved health above 0 keeps them for either type. (Its walk patch at the
/// same health is `ApplyWalkPatch`'s, asked in core's `world/objects/walk_patch.rs`.)
#[test]
fn load_from_struct_0x0074fe30_a_saved_dead_placeable_of_a_removed_type_has_no_collision() {
    let (world, id) = placeable_loaded(SavedPlaceable {
        health: Some(0),
        useable: Some(true),
        ..Default::default()
    });
    let activity = world.activity(id).unwrap();
    assert_eq!(
        placeables::placeable_shapes(world.placeable(id), activity, false, false, || true),
        placeables::Shapes::Dead
    );
    assert_eq!(
        placeables::placeable_shapes(world.placeable(id), activity, false, false, || false),
        placeables::Shapes::Own
    );
    let (world, id) = placeable_loaded(SavedPlaceable {
        health: Some(5),
        useable: Some(true),
        ..Default::default()
    });
    let activity = world.activity(id).unwrap();
    assert_eq!(
        placeables::placeable_shapes(world.placeable(id), activity, false, false, || true),
        placeables::Shapes::Own
    );
}

/// HasField at 0x0074FFB1: with no corpse appearance in the record (0x3F81), the one the placeable had stays.
#[test]
fn load_from_struct_0x0074fe30_no_saved_lootable_appearance_keeps_the_one_it_had() {
    let (world, id) = placeable_loaded_over(
        |world, id| {
            if let Some(h) = world.placeable_mut(id) {
                h.container.body_bag_appearance = 4;
            }
        },
        SavedPlaceable {
            lootable_appearance: None,
            ..Default::default()
        },
    );
    assert_eq!(state_of(&world, id, BODY_BAG_APPEARANCE), Some(4));
}

/// 0x0074FF3C: with no lootable object in the record, the corpse link the placeable had stays.
#[test]
fn load_from_struct_0x0074fe30_no_saved_lootable_object_keeps_the_link() {
    let (world, id) = placeable_loaded_over(
        |world, id| {
            if let Some(h) = world.placeable_mut(id) {
                h.container.lootable_object = Some(9_u32);
            }
        },
        SavedPlaceable {
            lootable_object: None,
            ..Default::default()
        },
    );
    assert_eq!(state_of(&world, id, "placeable.container.lootable_object"), Some(9));
}

/// 0x0075003B stores the byte as +0x5EC with no `ForScript_SetTrapDetected` (0x0074FBD0): a trap saved undetected
/// is undetected after the load though the template's was detected.
#[test]
fn load_from_struct_0x0074fe30_a_saved_undetected_trap_is_undetected() {
    let (world, id) = placeable_loaded_over(
        |world, id| {
            world.placeable_mut(id).unwrap().load_trap_detected(1);
        },
        SavedPlaceable {
            trap_detected: Some(false),
            ..Default::default()
        },
    );
    assert_eq!(world.placeable(id).unwrap().trap_detected(), 0);
}

/// SetIsBodyBag (0x0074FF15) after SetObjectInteractive (0x0074FEEB): a body bag saved usable is flagged, hidden
/// and still usable.
#[test]
fn load_from_struct_0x0074fe30_a_usable_body_bag_stays_usable() {
    let (world, id) = placeable_loaded(SavedPlaceable {
        body_bag: Some(true),
        useable: Some(true),
        ..Default::default()
    });
    assert_eq!(state_of(&world, id, placeables::IS_BODY_BAG), Some(1));
    assert_eq!(state_of(&world, id, "interaction.interactive"), Some(1));
}

/// When a saved placeable is loaded, its interaction radius shall be the struct's where the struct has the field,
/// and the one it had where it has none. [CCObject::LoadFromStruct 0x00698ED0: HasField 0x3F86, GetFloat]
#[test]
fn a_loaded_placeables_interaction_radius_is_the_saves() {
    for (saved, after) in [(Some(2.5), 2.5), (None, 1.0)] {
        let (world, id) = placeable_loaded_over(
            |world, id| {
                world.place_mut(id).unwrap().interaction_radius = 1.0;
            },
            SavedPlaceable {
                interaction_radius: saved,
                ..Default::default()
            },
        );
        assert_eq!(world.place(id).unwrap().interaction_radius, after, "saved {saved:?}");
    }
}

/// When a saved placeable is loaded not useable, the load shall make it not interactive and take away the
/// interactive marker it held. [CCPlaceable::LoadFromStruct 0x0074FE30: SetObjectInteractive 0x0069BA70 at
/// 0x0074FEEB; RemoveInnateType2Effects 0x0069B830]
#[test]
fn a_placeable_loaded_not_useable_loses_its_marker() {
    /// The saved marker: an innate effect of the marker's type (2).
    const MARKER_TYPE: i32 = 2;
    let marker = paragon_formats::save::SavedEffect {
        kind: MARKER_TYPE,
        duration_type: DURATION_INNATE,
        ..saved_effect()
    };
    let (world, id) = placeable_loaded(SavedPlaceable {
        useable: Some(false),
        effects: vec![marker],
        ..Default::default()
    });
    assert!(!world.standing(id).unwrap().interaction.interactive);
    assert!(
        !world.effects(id).unwrap().valid().any(|e| e.kind == MARKER_TYPE),
        "the marker is taken away"
    );
}

/// When a saved placeable is loaded, its body bag's appearance shall be the struct's where the struct has the
/// field, 0 included. [CCPlaceable::LoadFromStruct 0x0074FE30: HasField 0x3F81 at 0x0074FFB1, stored at 0x0074FFCD]
#[test]
fn a_loaded_placeables_body_bag_appearance_of_0_is_stored() {
    let (world, id) = placeable_loaded_over(
        |world, id| {
            if let Some(h) = world.placeable_mut(id) {
                h.container.body_bag_appearance = 4;
            }
        },
        SavedPlaceable {
            lootable_appearance: Some(0),
            ..Default::default()
        },
    );
    assert_eq!(state_of(&world, id, BODY_BAG_APPEARANCE), Some(0));
}

/// When a placeable's saved LootableObjectId is 0, the typed record shall hand the DWORD through as a raw struct does,
/// and the container's object store shall read it as no object: `CCPlaceable::LoadFromStruct` (0x0074FE30) copies the
/// DWORD, and no object of the game has the id 0 (`object_from_script`).
#[test]
fn a_lootable_zero_reads_as_no_object_through_either_struct() {
    let (world, id) = placeable_loaded(SavedPlaceable {
        lootable_object: Some(0),
        ..Default::default()
    });
    assert_eq!(world.placeable(id).unwrap().container.lootable_object, None);
}
