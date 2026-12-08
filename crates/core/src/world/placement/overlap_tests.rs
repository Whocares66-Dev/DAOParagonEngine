use super::{SafeProbe, controller_of, placement_overlaps, safe_probe_at};
use crate::game::NoTables;
use crate::math::Vec3;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// A host's physics answer must be used even when false; no host retains the standalone reference behavior.
#[test]
fn placement_uses_the_physics_hosts_controller_overlap() {
    let mut world = World::default();
    let (hero, area) = hero_in_an_area(&mut world);
    world.add(ObjectType::Creature, "other", "other", area, Vec3::ZERO);
    let separate = crate::test_support::Collision {
        controllers_overlap: Some(false),
        ..Default::default()
    };
    let overlapping = crate::test_support::Collision {
        controllers_overlap: Some(true),
        ..Default::default()
    };
    assert!(placement_overlaps(&world, &NoTables, hero, Vec3::ZERO));
    assert!(!placement_overlaps(&world, &separate, hero, Vec3::ZERO));
    assert!(placement_overlaps(
        &world,
        &overlapping,
        hero,
        Vec3::new(20.0, 20.0, 20.0)
    ));
}

/// A host whose level shapes and controllers answer as given: the overlap test's two kinds of shape.
pub(super) const fn shapes(statics: bool, controllers: bool) -> crate::test_support::Collision {
    crate::test_support::Collision {
        ground: None,
        capsule_overlaps: Some(statics),
        controllers_overlap: Some(controllers),
        line_of_sight: None,
        attack_line_of_sight: None,
        location_safe: None,
        walk_straight: None,
        snap: None,
        safe: None,
    }
}

/// Fixture: the default world's hero (made in no area) put into a new area, active. Answers the hero and the area.
pub(super) fn hero_in_an_area(world: &mut World) -> (u32, u32) {
    let hero = world.hero();
    let area = world.add(ObjectType::Area, "area", "area", world.module(), Vec3::ZERO);
    world.put_in_area(hero, area);
    world.activity_mut(hero).unwrap().active = true;
    (hero, area)
}

/// Fixture: a host under which everything the capsule could meet overlaps it.
const EVERYTHING: crate::test_support::Collision = shapes(true, true);

/// 0x006B1600 tests +0x770 first (JZ 0x006B1636 to `XOR AL, AL`): a creature with no controller (inactive, or with
/// PHYSICS_DISABLED set) overlaps nothing, even where every shape and controller would meet it.
#[test]
fn a_creature_with_no_controller_overlaps_nothing() {
    let mut world = World::default();
    let (hero, area) = hero_in_an_area(&mut world);
    let other = world.add(ObjectType::Creature, "other", "other", area, Vec3::ZERO);
    world.activity_mut(other).unwrap().active = true;
    assert!(placement_overlaps(&world, &EVERYTHING, hero, Vec3::ZERO));
    world.activity_mut(hero).unwrap().active = false;
    assert!(!placement_overlaps(&world, &EVERYTHING, hero, Vec3::ZERO));
    assert!(!placement_overlaps(&world, &NoTables, hero, Vec3::ZERO));
    world.activity_mut(hero).unwrap().active = true;
    world
        .script_state_mut(hero)
        .unwrap()
        .locals
        .ints
        .insert(crate::gui::PHYSICS_DISABLED.into(), 1);
    assert!(!placement_overlaps(&world, &EVERYTHING, hero, Vec3::ZERO));
}

/// 0x006B1600 then asks slot 0xA0 (`GetArea` 0x00695CD0, JZ 0x006B1648): a creature whose area id names nothing, or
/// names an object that is not an area, overlaps nothing, even with a creature on the spot in that same id.
#[test]
fn a_creature_in_no_area_overlaps_nothing() {
    let mut world = World::default();
    let hero = world.hero();
    world.activity_mut(hero).unwrap().active = true;
    let other = world.add(ObjectType::Creature, "other", "other", OBJECT_INVALID, Vec3::ZERO);
    world.activity_mut(other).unwrap().active = true;
    assert!(!placement_overlaps(&world, &NoTables, hero, Vec3::ZERO));
    assert!(!placement_overlaps(&world, &EVERYTHING, hero, Vec3::ZERO));
    let area = world.add(ObjectType::Area, "area", "area", world.module(), Vec3::ZERO);
    let not_an_area = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    world.put_in_area(hero, not_an_area);
    world.put_in_area(other, not_an_area);
    assert!(!placement_overlaps(&world, &EVERYTHING, hero, Vec3::ZERO));
}

/// The capsule OverlapCapsule is given (0x006B16D7..0x006B173B): at the position passed, not where the creature
/// stands, with the controller's own radius (+0x64), cylinder height (+0x6C) and centre over the feet (+0x784).
#[test]
fn the_capsule_tested_is_the_controllers_at_the_position_given() {
    struct Record(std::sync::Mutex<Option<(Vec3, f32, f32, f32)>>);
    impl crate::world::game::Data for Record {
        fn m2da_float(&self, _: i32, column: &str, _: i32, _: &str) -> Option<f32> {
            match column {
                "Height" => Some(1.5),
                "PerSpace" => Some(0.5),
                _ => None,
            }
        }
        fn capsule_overlaps(&self, feet: Vec3, radius: f32, height: f32, above: f32) -> Option<bool> {
            *self.0.lock().unwrap() = Some((feet, radius, height, above));
            Some(false)
        }
    }
    let mut world = World::default();
    let (hero, _) = hero_in_an_area(&mut world);
    world.place_mut(hero).unwrap().position = Vec3::new(1.0, 1.0, 1.0);
    let record = Record(std::sync::Mutex::new(None));
    let at = Vec3::new(4.0, 5.0, 6.0);
    assert!(!placement_overlaps(&world, &record, hero, at));
    let me = controller_of(&world, &record, hero);
    assert_eq!(*record.0.lock().unwrap(), Some((at, me.radius, me.height, me.above)));
}

/// Only a creature in the mover's own area and with a controller is a controller the capsule can meet: one on the
/// spot in another area, or inactive, is not.
#[test]
fn creatures_in_another_area_or_with_no_controller_are_not_met() {
    let mut world = World::default();
    let (hero, area) = hero_in_an_area(&mut world);
    let elsewhere = world.add(ObjectType::Area, "b", "b", world.module(), Vec3::ZERO);
    let other = world.add(
        ObjectType::Creature,
        "other",
        "other",
        elsewhere,
        Vec3::new(3.0, 0.0, 0.0),
    );
    world.activity_mut(other).unwrap().active = true;
    assert!(!placement_overlaps(&world, &NoTables, hero, Vec3::new(3.0, 0.0, 0.0)));
    world.put_in_area(other, area);
    assert!(placement_overlaps(&world, &NoTables, hero, Vec3::new(3.0, 0.0, 0.0)));
    world.activity_mut(other).unwrap().active = false;
    assert!(!placement_overlaps(&world, &NoTables, hero, Vec3::new(3.0, 0.0, 0.0)));
}

/// GetActorObjectId (0x0081C970) gives -1 for an actor with no owner (0x0081C9A1), so the mover's id on the
/// exclusion list never removes a level shape: a static the capsule meets counts even for a mover alone in its
/// area.
#[test]
fn a_static_shape_has_no_owner_so_the_movers_exclusion_never_removes_it() {
    let mut world = World::default();
    let (hero, _) = hero_in_an_area(&mut world);
    let statics = shapes(true, false);
    let nothing = shapes(false, false);
    assert!(placement_overlaps(&world, &statics, hero, Vec3::ZERO));
    assert!(!placement_overlaps(&world, &nothing, hero, Vec3::ZERO));
}

/// GetActorObjectId (0x0081C970) gives an owned actor its owner's id (0x0081C99A, or the attribute 0x0081C995):
/// another creature's controller is reported under that creature's id, not the mover's, so it counts where it
/// stands.
#[test]
fn another_creatures_controller_is_its_own_id_and_counts() {
    let mut world = World::default();
    let (hero, area) = hero_in_an_area(&mut world);
    let other = world.add(ObjectType::Creature, "other", "other", area, Vec3::new(3.0, 0.0, 0.0));
    world.activity_mut(other).unwrap().active = true;
    assert!(placement_overlaps(&world, &NoTables, hero, Vec3::new(3.0, 0.0, 0.0)));
    assert!(!placement_overlaps(&world, &NoTables, hero, Vec3::new(9.0, 0.0, 0.0)));
}

/// OverlapCapsule's report (0x008276B0) skips a shape whose GetActorObjectId (0x0081C970) is on the exclusion list
/// 0x006B1600 fills with the mover's id: the mover's own controller never counts, wherever it stands, even under a
/// host that says every pair of controllers overlaps; another's at the same place still does.
#[test]
fn the_movers_own_controller_never_counts_wherever_it_stands() {
    let mut world = World::default();
    let (hero, area) = hero_in_an_area(&mut world);
    let all = shapes(false, true);
    assert!(!placement_overlaps(&world, &all, hero, Vec3::ZERO));
    let here = world.place(hero).unwrap().position;
    assert!(!placement_overlaps(&world, &all, hero, here));
    let other = world.add(ObjectType::Creature, "other", "other", area, Vec3::ZERO);
    world.activity_mut(other).unwrap().active = true;
    assert!(placement_overlaps(&world, &all, hero, Vec3::ZERO));
}

/// The report 0x008276B0 with no exclusion list (+0x14 null, 0x008276D5) keeps every shape it meets, the mover's
/// own included; with the mover's id on it, the mover's own is dropped and only it.
#[test]
fn with_no_exclusion_list_every_controller_is_kept_the_movers_own_included() {
    let mut world = World::default();
    let (hero, area) = hero_in_an_area(&mut world);
    let other = world.add(ObjectType::Creature, "other", "other", area, Vec3::new(2.0, 0.0, 0.0));
    world.activity_mut(other).unwrap().active = true;
    let hero_at = world.place(hero).unwrap().position;
    let feet = |p: &SafeProbe| {
        let mut v: Vec<Vec3> = p.others.iter().map(|o| o.feet).collect();
        v.sort_by(|a, b| a.to_array().partial_cmp(&b.to_array()).unwrap());
        v
    };
    let mut both = vec![hero_at, Vec3::new(2.0, 0.0, 0.0)];
    both.sort_by(|a, b| a.to_array().partial_cmp(&b.to_array()).unwrap());
    assert_eq!(feet(&safe_probe_at(&world, &NoTables, area, 0.3, None)), both);
    assert_eq!(
        feet(&safe_probe_at(&world, &NoTables, area, 0.3, Some(hero))),
        vec![Vec3::new(2.0, 0.0, 0.0)]
    );
}

/// 0x008276D9 clears the found flag for every shape: the mover's own controller, dropped, does not carry over to
/// another creature's controller standing on the same spot, which counts.
#[test]
fn each_shape_is_judged_on_its_own_an_excluded_one_does_not_drop_the_next() {
    let mut world = World::default();
    let (hero, area) = hero_in_an_area(&mut world);
    world.place_mut(hero).unwrap().position = Vec3::new(5.0, 0.0, 0.0);
    let other = world.add(ObjectType::Creature, "other", "other", area, Vec3::new(5.0, 0.0, 0.0));
    world.activity_mut(other).unwrap().active = true;
    assert!(placement_overlaps(&world, &NoTables, hero, Vec3::new(5.0, 0.0, 0.0)));
}

/// 0x008277BD: the report always answers true, so the query goes on through every shape: with the mover's own
/// controller and one far creature met before it, the last creature, on the spot, still counts.
#[test]
fn the_query_goes_on_past_excluded_and_clear_shapes_to_the_last() {
    let mut world = World::default();
    let (hero, area) = hero_in_an_area(&mut world);
    world.place_mut(hero).unwrap().position = Vec3::new(5.0, 0.0, 0.0);
    let far = world.add(ObjectType::Creature, "far", "far", area, Vec3::new(20.0, 0.0, 0.0));
    world.activity_mut(far).unwrap().active = true;
    assert!(!placement_overlaps(&world, &NoTables, hero, Vec3::new(5.0, 0.0, 0.0)));
    let last = world.add(ObjectType::Creature, "last", "last", area, Vec3::new(5.0, 0.0, 0.0));
    world.activity_mut(last).unwrap().active = true;
    assert!(placement_overlaps(&world, &NoTables, hero, Vec3::new(5.0, 0.0, 0.0)));
}
