use super::{creature_of, placeable_of};
use crate::save::savegame;
use crate::save::test_support::bare_area;
use paragon_core::math::Vec3;
use paragon_core::scripting::delivery::functions;
use paragon_core::world::World;
use paragon_core::world::state::object::ObjectType;
use paragon_formats::save::SavedPlaceable;

/// The placeable `tag` in an area of a world of its own: (world, placeable).
fn placeable_world(tag: &str) -> (World, u32) {
    let (mut world, area) = bare_area();
    let id = world.add(ObjectType::Placeable, tag, tag, area, paragon_core::math::Vec3::ZERO);
    (world, id)
}

/// The record `CCPlaceable::SaveToStruct` (0x0074D600) writes for the placeable `id`.
fn saved_placeable(world: &World, id: u32) -> SavedPlaceable {
    placeable_of(world, id, world.get(id).unwrap(), world.place(id).unwrap(), &|_, _| {
        None
    })
}

/// `saved` applied as a load applies it to the placeable `tag` added under `id` to a world of its own, after
/// `before` has set it as its template would: (world, placeable).
fn loaded_placeable(id: u32, tag: &str, saved: &SavedPlaceable, before: impl FnOnce(&mut World, u32)) -> (World, u32) {
    let (mut world, area) = bare_area();
    let id = world.add_as(
        Some(id),
        ObjectType::Placeable,
        tag,
        tag,
        area,
        paragon_core::math::Vec3::ZERO,
    );
    before(&mut world, id);
    savegame::saved_objects::apply_placeable(&mut functions(&mut world), id, saved, None);
    (world, id)
}

/// A corpse's clock and body bag, a bag's corpse and its loot, and the hostility of a group above 8 come back
/// from what is captured (#186).
#[test]
fn a_body_bag_its_corpse_and_the_groups_round_trip() {
    let (mut world, area) = bare_area();
    let corpse = world.add(
        ObjectType::Creature,
        "dead_one",
        "tst_corpse",
        area,
        Vec3::new(1.0, 2.0, 0.0),
    );
    let bag = world.add(
        ObjectType::Placeable,
        "gen_ip_bodybag",
        "gen_ip_bodybag",
        area,
        Vec3::new(1.0, 2.0, 0.0),
    );
    world.creature_mut(corpse).unwrap().corpse.body_bag = Some(bag);
    world.creature_mut(corpse).unwrap().decay.dead_ms = 45_000.0;
    if let Some(h) = world.placeable_mut(bag) {
        h.container.lootable_object = Some(corpse);
        h.container.is_body_bag = 1;
    }
    world.set_group_hostility(18, 0, 1);
    world.set_group_hostility(18, 4, 1);

    let creature = creature_of(&world, corpse, false, &|_, _| None).unwrap();
    assert_eq!(
        (creature.body_bag_id, creature.time_since_death),
        (Some(bag), Some(45_000))
    );
    let placeable = saved_placeable(&world, bag);
    assert_eq!(placeable.body_bag, Some(true));
    assert_eq!(placeable.lootable_object, Some(corpse));

    let (mut fresh, area) = bare_area();
    let corpse = fresh.add_as(
        Some(corpse),
        ObjectType::Creature,
        "dead_one",
        "tst_corpse",
        area,
        paragon_core::math::Vec3::ZERO,
    );
    let bag = fresh.add_as(
        Some(bag),
        ObjectType::Placeable,
        "gen_ip_bodybag",
        "gen_ip_bodybag",
        area,
        paragon_core::math::Vec3::ZERO,
    );
    {
        let mut f = functions(&mut fresh);
        savegame::saved_objects::apply_creature(&mut f, corpse, &creature);
        savegame::saved_objects::apply_placeable(&mut f, bag, &placeable, None);
    }
    assert_eq!(fresh.creature(corpse).unwrap().corpse.body_bag, Some(bag));
    assert_eq!(fresh.creature(corpse).unwrap().decay.dead_ms, 45_000.0);
    assert_eq!(
        fresh
            .placeable(bag)
            .and_then(|h| h.container.lootable_object.map(|o| o as i32))
            .as_ref(),
        Some(&(corpse as i32))
    );

    let groups = world.saved_hostility_rows();
    let hostile_to = |a: i32| groups.iter().find(|(g, _)| *g == a).map(|(_, h)| h.clone()).unwrap();
    assert_eq!(hostile_to(18), vec![0, 4]);
    assert!(!hostile_to(0).contains(&18) && groups.iter().all(|(g, _)| *g != 4));
}

/// A bag whose corpse has decayed keeps the corpse's appearance (+0x668, LootableCreatureAppearanceType) through a
/// save: what names the model it is drawn and met by once loaded.
#[test]
fn a_decayed_bag_keeps_its_corpse_appearance() {
    /// Fixture: the appearance the decayed bag keeps.
    const KEPT: i32 = 3;
    let (mut world, bag) = placeable_world("gen_ip_bodybag");
    world.place_mut(bag).expect("the bag's place").position = paragon_core::math::Vec3::new(1.0, 2.0, 0.0);
    if let Some(h) = world.placeable_mut(bag) {
        h.container.body_bag_appearance = KEPT;
    }
    let placeable = saved_placeable(&world, bag);
    assert_eq!(placeable.lootable_appearance, Some(3));

    let (fresh, bag) = loaded_placeable(bag, "gen_ip_bodybag", &placeable, |_, _| ());
    assert_eq!(
        fresh.placeable(bag).map(|h| h.container.body_bag_appearance).as_ref(),
        Some(&KEPT)
    );
}

/// When a placeable is saved, the save shall write its trap's two checks whether or not anything gave it a trap, 0
/// for one nothing gave. [`CCPlaceable::SaveToStruct` 0x0074D600: `HasField` 0x004D9F90 at 0x0074D7FA and
/// 0x0074D81D, the SetInt32 of +0x644 at 0x0074D811 and of +0x648 at 0x0074D834]
#[test]
fn a_placeable_with_no_trap_still_writes_its_traps_checks() {
    let (world, chest) = placeable_world("chest");
    let saved = saved_placeable(&world, chest);
    assert_eq!((saved.detect_check, saved.disarm_check), (Some(0), Some(0)));
}

/// A trap found (+0x5EC) is saved and given back by a load.
#[test]
fn a_detected_trap_survives_a_save() {
    let (mut world, chest) = placeable_world("chest");
    assert_eq!(saved_placeable(&world, chest).trap_detected, Some(false));
    world.placeable_mut(chest).unwrap().load_trap_detected(1);
    let placeable = saved_placeable(&world, chest);
    assert_eq!(placeable.trap_detected, Some(true));

    let (fresh, chest) = loaded_placeable(chest, "chest", &placeable, |_, _| ());
    assert_eq!(fresh.placeable(chest).unwrap().trap_detected(), 1);
}

#[test]
fn a_placeables_lock_rank_treasure_and_maximum_health_survive_a_save() {
    const KEPT: [(&str, i32); 6] = [
        ("placeable.trap.checks.detection", 30),
        ("placeable.trap.checks.disarm", 35),
        ("placeable.durability.max_health", 40),
        ("placeable.container.treasure_rank", 2),
        ("placeable.container.treasure_category", 7),
        ("placeable.lock.pick_lock", 25),
    ];

    let (mut world, chest) = placeable_world("chest");
    for (key, v) in KEPT {
        world.set_object_field(chest, key, paragon_core::world::state::record::Value::Int(v));
    }
    if let Some(h) = world.placeable_mut(chest) {
        h.durability.health = 10;
    }
    let placeable = saved_placeable(&world, chest);

    let (fresh, chest) = loaded_placeable(chest, "chest", &placeable, |w, id| {
        w.placeable_mut(id).unwrap().lock.pick_lock = 10_000;
    });
    for (key, value) in KEPT {
        assert_eq!(
            fresh.object_field(chest, key).and_then(|v| v.word()),
            Some(value),
            "{key}"
        );
    }
    assert_eq!(
        fresh
            .object_field(chest, "placeable.durability.health")
            .and_then(|v| v.word()),
        Some(10)
    );
}
