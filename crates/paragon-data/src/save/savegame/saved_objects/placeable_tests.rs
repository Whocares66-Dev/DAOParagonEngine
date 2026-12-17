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

/// CCPlaceable::LoadFromStruct (0x0074FE30) calls SetMaxHealth (0x00750F70), then SetCurrentHealth
/// (0x0074E8E0), preserving even a health value above the saved maximum.
#[test]
fn saved_health_is_restored_without_clamping_to_the_maximum() {
    for (health, maximum, useable) in [(20, 50, None), (30, 10, Some(true))] {
        let (world, id) = placeable_loaded(SavedPlaceable {
            health: Some(health),
            max_health: Some(maximum),
            useable,
            ..Default::default()
        });
        let durability = &world.placeable(id).unwrap().durability;
        assert_eq!((durability.health, durability.max_health), (health, maximum));
    }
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

/// Loading the item makes even a disabled crate interactive for the duration of the add. FinishLoad
/// (0x007528D0) must reconcile its marker with the restored flag, including while a model is loading.
#[test]
fn finish_load_matches_a_filled_crates_marker_to_its_saved_useable_flag() {
    use paragon_core::game::effects::shimmer;
    use paragon_core::world::game::Data;

    struct Crate {
        model: bool,
    }
    impl Data for Crate {
        fn item_template(&self, name: &str) -> Option<paragon_core::game::items::ItemTemplate> {
            crate::save::test_support::AnyItem.item_template(name)
        }
        fn placeable_state(&self, _: i32, _: i32) -> Option<[i32; 7]> {
            Some([11, 0, 0, 0, 0, 0, 0]) // Open inventory
        }
        fn m2da_string(&self, table: i32, column: &str, _: i32, _: &str) -> Option<String> {
            (self.model && table == 93 && column == "ModelName").then(|| "crate".into())
        }
    }

    for model in [true, false] {
        for useable in [false, true] {
            let (mut world, id) = placeable_in_world();
            let saved = SavedPlaceable {
                active: Some(true),
                useable: Some(useable),
                items: vec![SavedItem {
                    template: Some("elfroot".into()),
                    stack: Some(1),
                    ..Default::default()
                }],
                ..Default::default()
            };
            let tables = Crate { model };
            let mut f = functions(&mut world);
            f.game.tables = &tables;
            apply_placeable(&mut f, id, &saved, None);
            assert!(shimmer::has_marker(f.game.world, id), "item added before FinishLoad");
            placeables::finish_load(&mut f.game, id);
            assert_eq!(shimmer::has_marker(&world, id), useable, "model={model}");
            assert_eq!(world.standing(id).unwrap().interaction.interactive, useable);
            assert_eq!(world.holdings(id).unwrap().inventory.len(), 1);
        }
    }
}

/// CCPlaceable::LoadFromStruct (0x0074FE30) reads the corpse link even without a body bag (0x0074FF30)
/// and takes its appearance where present (0x0074FFB1), including zero. Missing fields preserve the template.
#[test]
fn lootable_object_and_appearance_override_the_template_independently() {
    for (link, appearance, expected) in [
        (Some(7), None, (Some(7), 4)),
        (None, Some(3), (Some(9), 3)),
        (None, Some(0), (Some(9), 0)),
        (None, None, (Some(9), 4)),
    ] {
        let (world, id) = placeable_loaded_over(
            |world, id| {
                let container = &mut world.placeable_mut(id).unwrap().container;
                container.lootable_object = Some(9);
                container.body_bag_appearance = 4;
            },
            SavedPlaceable {
                body_bag: Some(false),
                lootable_object: link,
                lootable_appearance: appearance,
                ..Default::default()
            },
        );
        let container = &world.placeable(id).unwrap().container;
        assert_eq!(
            (container.lootable_object, container.body_bag_appearance),
            expected,
            "{link:?}, {appearance:?}"
        );
    }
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

/// CCPlaceable::LoadFromStruct (0x0074FE30) stores the trap flag directly at 0x0075003B.
#[test]
fn saved_detection_replaces_the_templates_trap_flag() {
    for detected in [true, false] {
        let (world, id) = placeable_loaded_over(
            |world, id| {
                world
                    .placeable_mut(id)
                    .unwrap()
                    .load_trap_detected(i32::from(!detected));
            },
            SavedPlaceable {
                trap_detected: Some(detected),
                ..Default::default()
            },
        );
        assert_eq!(world.placeable(id).unwrap().trap_detected(), i32::from(detected));
    }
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
/// sends no SPAWN. With no record (0x0074FE3B, the flag 0 at 0x007500BF) the first entry sends one.
#[test]
fn load_from_struct_0x0074fe30_a_loaded_placeable_sends_no_spawn_and_a_fresh_one_does() {
    let (mut world, id) = placeable_loaded(SavedPlaceable::default());
    world.script_state_mut(id).unwrap().disabled_events.clear();
    let queued = world.queue_len();
    world.add_to_area(id);
    assert_eq!(world.queue_len(), queued, "loaded: no SPAWN");
    let (mut world, fresh) = placeable_in_world();
    world.script_state_mut(fresh).unwrap().disabled_events.clear();
    let queued = world.queue_len();
    world.add_to_area(fresh);
    assert_eq!(world.queue_len(), queued + 1, "no record: its SPAWN");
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
        id: 42,
        kind: MARKER_TYPE,
        duration_type: DURATION_INNATE,
        ..saved_effect()
    };
    let (world, id) = placeable_loaded(SavedPlaceable {
        useable: Some(false),
        effects: vec![marker, saved_effect()],
        ..Default::default()
    });
    assert!(!world.standing(id).unwrap().interaction.interactive);
    let remaining: Vec<_> = world.effects(id).unwrap().valid().map(|e| (e.id, e.kind)).collect();
    assert_eq!(remaining, [(41, 1014)], "only the innate marker is taken away");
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
