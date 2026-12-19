use super::overlap_tests::hero_in_an_area;
use super::*;
use crate::game::NoTables;
use crate::math::Vec3;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::creature::appearance::size_from_apr_base;
use crate::world::state::object::ObjectType;

/// GetControllerHeight (0x0069EE10) keeps only heights strictly below 1.7.
/// The unordered branch at 0x0069EE2B takes the cap too.
#[test]
fn controller_height_caps_tall_and_unordered_heights() {
    for (height, expected) in [
        (0.0, 0.0),
        (1.5, 1.5),
        (1.7, 1.7),
        (1.9, 1.7),
        (3.0, 1.7),
        (f32::NAN, 1.7),
    ] {
        assert_eq!(get_controller_height(height), expected, "height {height}");
    }
}

/// A host whose apr_base rows give the Height and Height_F cells as set (None: no cell) and PerSpace 0.5.
fn heights(male: Option<f32>, female: Option<f32>) -> crate::test_support::TableRows {
    use crate::test_support::ANY;
    let mut rows = crate::test_support::TableRows::default();
    if let Some(height) = male {
        rows = rows.float(ANY, "Height", ANY, height);
    }
    if let Some(height) = female {
        rows = rows.float(ANY, "Height_F", ANY, height);
    }
    rows.float(ANY, "PerSpace", ANY, 0.5)
}

/// The controller of a creature, not in the party, of the given gender under the given host.
fn controller_under(data: &crate::test_support::TableRows, gender: Option<i32>) -> Controller {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    if let Some(g) = gender {
        w.creature_data_mut(c).identity.gender = g;
    }
    size_from_apr_base(&mut w, data, c);
    controller_of(&w, data, c)
}

/// The height capped is `GetHeight(0)` (slot 0x1B0, the 0 pushed at 0x0069EE1C): the apr_base Height, Height_F for
/// a woman (gender 2, 0x00748A7C), a found 0 kept, and 1.8 with no cell, which the cap makes 1.7.
#[test]
fn the_height_capped_is_get_height_zero() {
    // Height, Height_F, gender, and the resulting cylinder and centre at radius 0.3
    // (0x006B2059..0x006B20CB, 24-bit arithmetic at 0x00865D67).
    for (male, female, gender, cylinder, centre) in [
        (Some(1.2), Some(1.4), None, 0.400_000_04, 0.6),
        (Some(1.2), Some(1.4), Some(2), 0.599_999_96, 0.700_000_05),
        (Some(0.0), None, None, 0.4, 0.6),
        (None, None, None, 0.900_000_04, 0.85),
    ] {
        let c = controller_under(&heights(male, female), gender);
        assert_eq!(
            (c.radius, c.height, c.above),
            (0.3, cylinder, centre),
            "{male:?} {female:?} {gender:?}"
        );
    }
}

/// A host whose apr_base rows give one Height and one PerSpace.
fn apr(height: f32, space: f32) -> crate::test_support::TableRows {
    use crate::test_support::ANY;
    crate::test_support::TableRows::default()
        .float(ANY, "Height", ANY, height)
        .float(ANY, "PerSpace", ANY, space)
}

/// CreatePhysicsController (0x006B1ED0) applies the height and PerSpace floors independently
/// (1.426 at 0x006B1FF2 and 0.35 at 0x006B200D) only for active party members (0x006A2CE0).
#[test]
fn only_active_party_members_get_both_independent_floors() {
    let mut w = World::default();
    let (hero, other) = other_in_an_area(&mut w);
    // Input height and personal space, then the resulting radius, cylinder and centre.
    let small = (0.120_000_005, 0.56, 0.5);
    for (who, height, space, expected) in [
        (hero, 1.0, 0.2, (0.210_000_01, 0.806_000_05, 0.713_000_06)),
        (hero, 1.0, 0.5, (0.3, 0.626, 0.713_000_06)),
        (hero, 1.6, 0.2, (0.210_000_01, 0.980_000_1, 0.800_000_1)),
        (hero, 1.6, 0.5, (0.3, 0.8, 0.800_000_1)),
        (other, 1.0, 0.2, small),
    ] {
        let rows = apr(height, space);
        size_from_apr_base(&mut w, &rows, who);
        let c = controller_of(&w, &rows, who);
        assert_eq!((c.radius, c.height, c.above), expected, "{who}: {height}, {space}");
    }
    let rows = apr(1.0, 0.2);
    size_from_apr_base(&mut w, &rows, hero);
    w.create_physics_controller(&rows, hero);
    let before = controller_of(&w, &rows, hero);
    let party = w.party();
    w.destroy(party);
    assert_eq!(controller_of(&w, &rows, hero), before, "already built");
    w.create_physics_controller(&rows, hero);
    let c = controller_of(&w, &rows, hero);
    assert_eq!((c.radius, c.height, c.above), small, "no party");
}

/// A NaN PerSpace fails the party floor (0x006B2018) and both capsule floors
/// (0x006B2066, 0x006B2099). All three dimensions stay unordered.
#[test]
fn nan_personal_space_survives_the_party_and_capsule_floors() {
    let mut w = World::default();
    let (hero, _) = hero_in_an_area(&mut w);
    let rows = apr(1.6, f32::NAN);
    size_from_apr_base(&mut w, &rows, hero);
    for c in [controller_of(&w, &rows, hero), Controller::new(1.7, f32::NAN)] {
        assert!(c.radius.is_nan());
        assert!(c.height.is_nan());
        assert!(c.above.is_nan());
    }
}

/// CreatePhysicsController (0x006B1ED0, 0x006B2059..0x006B20CB) floors the radius at 0.1.
/// The cylinder and centre use the unfloored share of personal space (0.06 for a space of 0.1).
/// A short creature gets a cylinder one tenth taller than the floored radius.
#[test]
fn capsule_dimensions_use_the_unfloored_share_of_personal_space() {
    for (height, space, expected) in [
        (1.7, 0.5, (0.3, 0.900_000_04, 0.85)),
        (1.7, 0.1, (0.1, 1.38, 0.85)),
        (0.3, 0.1, (0.1, 0.2, 0.26)),
    ] {
        let c = Controller::new(height, space);
        assert_eq!((c.radius, c.height, c.above), expected, "{height}, {space}");
    }
}

/// The capsule overlap fallback used by placement when the host supplies no physics query.
#[test]
fn two_controllers_overlap_within_their_radii_and_not_beyond() {
    let c = Controller::new(1.7, 0.5);
    assert!(c.overlaps(Vec3::ZERO, &c, Vec3::new(0.5, 0.0, 0.0)));
    assert!(!c.overlaps(Vec3::ZERO, &c, Vec3::new(0.7, 0.0, 0.0)));
    // One stood on the other's head: the segments are apart by more than the radii.
    assert!(!c.overlaps(Vec3::ZERO, &c, Vec3::new(0.0, 0.0, 3.0)));
    assert!(c.overlaps(Vec3::ZERO, &c, Vec3::new(0.0, 0.0, 0.5)));
}

/// A creature in an area beside the hero, active: one `CreatePhysicsController` (0x006B1ED0) gives a controller.
fn other_in_an_area(world: &mut World) -> (u32, u32) {
    let (hero, area) = hero_in_an_area(world);
    let other = world.add(ObjectType::Creature, "other", "other", area, Vec3::ZERO);
    world.activity_mut(other).unwrap().active = true;
    (hero, other)
}

/// A host whose DecayBehaviour is 2 for appearance 2 and 0 for any other.
struct Decays;
impl crate::world::game::Data for Decays {
    fn decay_behaviour(&self, appearance: i32) -> Option<i32> {
        Some(if appearance == 2 { 2 } else { 0 })
    }
}

/// 0x006B1ED0 asks slot 0x6C first (JZ 0x006B1F13): an inactive creature, or one pending deactivation (+0x421), has
/// no controller, and so is no shape the ray or the overlap test meets.
#[test]
fn create_physics_controller_builds_none_for_an_inactive_creature() {
    let mut world = World::default();
    let (hero, other) = other_in_an_area(&mut world);
    assert!(has_controller(&world, &NoTables, other));
    assert_eq!(safe_probe(&world, &NoTables, hero, false).others.len(), 1);
    assert!(placement_overlaps(&world, &NoTables, hero, Vec3::ZERO));
    world.activity_mut(other).unwrap().active = false;
    assert!(!has_controller(&world, &NoTables, other));
    assert!(safe_probe(&world, &NoTables, hero, false).others.is_empty());
    assert!(!placement_overlaps(&world, &NoTables, hero, Vec3::ZERO));
    world.activity_mut(other).unwrap().active = true;
    world.activity_mut(other).unwrap().deactivating = true;
    assert!(!has_controller(&world, &NoTables, other));
}

/// `IsDead` (slot 0x1D0) and `GetDecayBehaviour` (0x006A3A80, `CMP EAX, 2` at 0x006B1F36): a corpse has no
/// controller unless its decay behaviour is 2; a living creature has one whatever its behaviour.
#[test]
fn create_physics_controller_builds_one_for_a_corpse_only_of_decay_behaviour_2() {
    let mut world = World::default();
    let (_, other) = other_in_an_area(&mut world);
    crate::test_support::set_health(&mut world, other, 10.0);
    assert!(has_controller(&world, &Decays, other));
    crate::test_support::set_health(&mut world, other, 0.0);
    assert!(!has_controller(&world, &Decays, other));
    world.model_state_mut(other).unwrap().appearance = 2;
    assert!(has_controller(&world, &Decays, other));
}

/// `HasSimulateDeath` (0x0079FD80 at 0x006B1F49, JNZ 0x006B1F80): a creature playing dead has no controller; an
/// invalid SimulateDeath effect does not count.
#[test]
fn create_physics_controller_builds_none_under_simulate_death() {
    let mut world = World::default();
    let (_, other) = other_in_an_area(&mut world);
    world
        .effects_mut(other)
        .unwrap()
        .push(crate::game::effects::EffectData {
            kind: crate::game::effects::death::TYPE_SIMULATE_DEATH,
            invalid: true,
            ..Default::default()
        });
    assert!(has_controller(&world, &NoTables, other));
    world.effects_mut(other).unwrap()[0].invalid = false;
    assert!(!has_controller(&world, &NoTables, other));
}

/// The script local the gate reads is local int 11, PHYSICS_DISABLED (key {0, 0xB} at 0x006B1F5F, JNZ 0x006B1F6E),
/// not CREATURE_SPAWN_DEAD (key {0, 4}): a creature with the first set has none, one with the second set may.
#[test]
fn create_physics_controller_builds_none_with_local_int_11_set() {
    let mut world = World::default();
    let (_, other) = other_in_an_area(&mut world);
    let set = |w: &mut World, key: &str, v: i32| {
        w.script_state_mut(other).unwrap().locals.ints.insert(key.into(), v);
    };
    set(&mut world, crate::game::effects::death::SPAWN_DEAD, 1);
    assert!(has_controller(&world, &NoTables, other));
    set(&mut world, crate::gui::PHYSICS_DISABLED, 1);
    assert!(!has_controller(&world, &NoTables, other));
    set(&mut world, crate::gui::PHYSICS_DISABLED, 0);
    assert!(has_controller(&world, &NoTables, other));
}

/// While a scene holds a creature it shall have no physics controller, and it shall have one again once the scene
/// lets it go. [Conversation::BindObjectForScene 0x007F2460: +0xAA5 cleared at 0x007F25BD, DestroyPhysicsController
/// at 0x007F25EE; Conversation::ReleaseObjectFromScene 0x007F2800: +0xAA5 set at 0x007F2A9D,
/// CreatePhysicsController at 0x007F2B00]
#[test]
fn a_creature_a_scene_holds_has_no_physics_controller() {
    let mut world = World::default();
    let (_, other) = other_in_an_area(&mut world);
    world.set_movement_enabled(other, false);
    assert!(!has_controller(&world, &NoTables, other));
    assert!(!controller_stands(&world, &NoTables, other));
    world.set_movement_enabled(other, true);
    assert!(has_controller(&world, &NoTables, other));
}

/// GetArea (slot 0xA0, 0x006B1F94) and the area's slot 8 (0x006B1FB1): a creature whose area id names nothing, or
/// an object that is not an area, has no controller.
#[test]
fn create_physics_controller_builds_none_outside_an_area() {
    let mut world = World::default();
    let (_, other) = other_in_an_area(&mut world);
    world.put_in_area(other, OBJECT_INVALID);
    assert!(!has_controller(&world, &NoTables, other));
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let placeable = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    world.put_in_area(other, placeable);
    assert!(!has_controller(&world, &NoTables, other));
    world.put_in_area(other, area);
    assert!(has_controller(&world, &NoTables, other));
}

/// +0xC90, the ghost byte SetCreatureIsGhost sets, ends the build after `DestroyPhysicsController` (JNZ
/// 0x006B1FC5): a ghost has no controller; one whose flag is 0 again has one.
#[test]
fn create_physics_controller_builds_none_for_a_ghost() {
    let mut world = World::default();
    let (_, other) = other_in_an_area(&mut world);
    world.creature_data_mut(other).controller.ghost = 1;
    assert!(!has_controller(&world, &NoTables, other));
    world.creature_data_mut(other).controller.ghost = 0;
    assert!(has_controller(&world, &NoTables, other));
}

/// A host whose apr_base gives a height of 1.5 and a personal space of 0.5 (a controller of radius 0.3 and cylinder
/// 0.7), and whose wall blocks capsules over the given radius.
struct Walled(f32);
impl crate::world::game::Data for Walled {
    fn m2da_float(&self, _: i32, column: &str, _: i32, _: &str) -> Option<f32> {
        match column {
            "Height" => Some(1.5),
            "PerSpace" => Some(0.5),
            _ => None,
        }
    }
    fn controller_extents_overlap(&self, _: &World, _: Vec3, radius: f32, _: f32, _: f32) -> Option<bool> {
        Some(radius > self.0)
    }
}

/// The hero's controller as it stands under `host` after one more `UpdateControllerExtents`.
fn grown(world: &mut World, host: &Walled, hero: u32) -> Controller {
    let mut f = crate::scripting::delivery::functions(world);
    f.game.tables = host;
    update_controller_extents(&mut f.game, hero);
    controller_of(f.game.world, f.game.tables, hero)
}

#[test]
fn unchanged_capsule_extents_leave_creature_data_clean() {
    use crate::game::combat::CreatureData;
    use bevy_ecs::prelude::DetectChanges;

    let mut world = World::default();
    let (hero, _) = hero_in_an_area(&mut world);
    let entity = world.entity_of(hero).unwrap();
    let wall = Walled(0.25);
    size_from_apr_base(&mut world, &wall, hero);
    world.create_physics_controller(&wall, hero);
    let update_changed = |world: &mut World| {
        world.ecs_mut().clear_trackers();
        update_controller_extents(&mut crate::game::Game::new(world, &wall, None), hero);
        world
            .ecs()
            .entity(entity)
            .get_ref::<CreatureData>()
            .unwrap()
            .is_changed()
    };
    let blocked = update_changed(&mut world);
    world.activity_mut(hero).unwrap().active = false;
    assert!(update_changed(&mut world), "the old capsule must be cleared");
    let gone = update_changed(&mut world);
    assert_eq!((blocked, gone), (false, false));
}

/// While a size a tenth on toward a creature's own extents overlaps a shape, the creature's controller shall keep
/// the last size that overlapped nothing, and when the shape overlaps no more, the next update shall grow it on.
/// [CCCreature::UpdateControllerExtents 0x006B11D0: the tenth 0x006B12FD, the loop's end on an overlap, the own
/// extent put aside only within 1e-6 of it 0x006B14CA]
#[test]
fn a_controller_grows_as_far_as_the_surrounding_space_allows() {
    let full = (0.3, 0.7, 0.75);
    // At 0.25 two steps of 0.1 from the initial 1e-6 fit. The next would cross the wall.
    for (wall, expected) in [(f32::INFINITY, full), (0.25, (0.200_001, 0.200_001, 0.75))] {
        let mut world = World::default();
        let (hero, _) = hero_in_an_area(&mut world);
        let host = Walled(wall);
        size_from_apr_base(&mut world, &host, hero);
        let c = grown(&mut world, &host, hero);
        assert_eq!((c.radius, c.height, c.above), expected, "wall {wall}");
        assert_eq!(grown(&mut world, &host, hero), c, "same wall {wall}");
        let free = grown(&mut world, &Walled(f32::INFINITY), hero);
        assert_eq!((free.radius, free.height, free.above), full, "cleared wall {wall}");
    }
}

/// When a creature that lost its controller has one again, the controller shall start as made, not at the size the
/// old one had grown to. [CCCreature::CreatePhysicsController 0x006B1ED0: radius and height 1e-6 in the
/// description]
#[test]
fn a_controller_made_again_starts_as_made() {
    let mut world = World::default();
    let (hero, _) = hero_in_an_area(&mut world);
    let host = Walled(0.25);
    size_from_apr_base(&mut world, &host, hero);
    assert_eq!(grown(&mut world, &host, hero).radius, 0.200_001);
    world.activity_mut(hero).unwrap().active = false;
    grown(&mut world, &host, hero);
    world.activity_mut(hero).unwrap().active = true;
    // Now even the first tenth overlaps: the new controller cannot grow at all.
    let new = grown(&mut world, &Walled(0.05), hero);
    assert_eq!((new.radius, new.height), (1e-6, 1e-6));
}

/// OnRevive (0x006B3690) makes a new capsule even if the client never updated while the creature was dead.
#[test]
fn revival_regrows_the_capsule_at_the_new_location_before_the_next_frame() {
    let mut world = World::default();
    let (hero, _) = hero_in_an_area(&mut world);
    size_from_apr_base(&mut world, &Walled(0.25), hero);
    world.create_physics_controller(&Walled(0.25), hero);
    assert_eq!(controller_of(&world, &Walled(0.25), hero).radius, 0.200_001);
    crate::ai::movement::set_controller_interaction_count(&mut world, hero, 0);
    world.creature_mut(hero).unwrap().controller.included = Some(true);
    crate::game::effects::death::on_revive(&mut world, &Walled(0.05), hero);
    assert!(!crate::ai::movement::controller_included(&world, hero));
    let capsule = controller_of(&world, &Walled(0.05), hero);
    assert_eq!((capsule.radius, capsule.height), (EXTENTS_AS_MADE, EXTENTS_AS_MADE));
}

/// SetActive destroys a capsule at 0x006B5ED7, after a move scheduled to deactivate has finished.
#[test]
fn a_walk_to_deactivation_keeps_the_existing_capsule_until_the_walk_ends() {
    let mut world = World::default();
    let (_, other) = other_in_an_area(&mut world);
    world.create_physics_controller(&NoTables, other);
    world.activity_mut(other).unwrap().deactivating = true;
    assert!(controller_stands(&world, &NoTables, other));
    world.set_active(other, false);
    assert!(!controller_stands(&world, &NoTables, other));
}

/// SetActive(false) frees the capsule. A blocked reactivation cannot bring the old capsule back.
#[test]
fn a_blocked_rebuild_leaves_the_creature_without_a_controller() {
    let mut world = World::default();
    let (_, other) = other_in_an_area(&mut world);
    world.create_physics_controller(&NoTables, other);
    world.set_active(other, false);
    world
        .effects_mut(other)
        .unwrap()
        .push(crate::game::effects::EffectData {
            kind: crate::game::effects::death::TYPE_SIMULATE_DEATH,
            ..Default::default()
        });
    world.set_active(other, true);
    assert!(!has_controller(&world, &NoTables, other));
    world.effects_mut(other).unwrap()[0].invalid = true;
    assert!(!has_controller(&world, &NoTables, other));
    world.create_physics_controller(&NoTables, other);
    assert!(has_controller(&world, &NoTables, other));
}
