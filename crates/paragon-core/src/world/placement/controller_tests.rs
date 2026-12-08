use super::overlap_tests::hero_in_an_area;
use super::*;
use crate::game::NoTables;
use crate::math::Vec3;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// `GetControllerHeight` (0x0069EE10): a height below 1.7 is returned as it is (0x0069EE39).
#[test]
fn a_height_below_the_cap_is_returned_as_it_is() {
    assert_eq!(get_controller_height(1.5), 1.5);
    assert_eq!(get_controller_height(0.0), 0.0);
}

/// 0x0069EE2B taken for a height of 1.7 or more: 1.7 (0x00B0F30C).
#[test]
fn a_height_at_or_over_the_cap_gives_the_cap() {
    assert_eq!(get_controller_height(1.7), 1.7);
    assert_eq!(get_controller_height(3.0), 1.7);
}

/// An unordered compare sets C0 and C2: the parity is even and the JP at 0x0069EE2B is taken, so a NaN gives 1.7.
#[test]
fn a_nan_height_gives_the_cap() {
    assert_eq!(get_controller_height(f32::NAN), 1.7);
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
    let area = w.module();
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    if let Some(g) = gender {
        w.creature_data_mut(c).identity.gender = g;
    }
    controller_of(&w, data, c)
}

/// The height capped is `GetHeight(0)` (slot 0x1B0, the 0 pushed at 0x0069EE1C): the apr_base Height, Height_F for
/// a woman (gender 2, 0x00748A7C), a found 0 kept, and 1.8 with no cell, which the cap makes 1.7.
#[test]
fn the_height_capped_is_get_height_zero() {
    let rows = heights(Some(1.2), Some(1.4));
    assert_eq!(controller_under(&rows, None), Controller::new(1.2, 0.5));
    assert_eq!(controller_under(&rows, Some(2)), Controller::new(1.4, 0.5));
    let zero = heights(Some(0.0), None);
    assert_eq!(controller_under(&zero, None), Controller::new(0.0, 0.5));
    let none = heights(None, None);
    assert_eq!(
        controller_under(&none, None),
        Controller::new(get_controller_height(crate::gui::floaty_stats::APPEARANCE_HEIGHT), 0.5)
    );
    assert_eq!(controller_under(&none, None), Controller::new(1.7, 0.5));
}

/// `CreatePhysicsController` (0x006B1ED0) floors an active party member's height and personal space (0x00B0F280,
/// 0x00B0F284) where `IsActivePartyMember` (0x006A2CE0) is true; with the party gone it is false and no floor
/// applies.
#[test]
fn an_active_party_members_controller_has_the_floors_and_none_without_a_party() {
    const SMALL: crate::test_support::Tables = crate::test_support::Tables {
        floats: &[
            (crate::test_support::ANY, "Height", crate::test_support::ANY, 1.0),
            (crate::test_support::ANY, "PerSpace", crate::test_support::ANY, 0.2),
        ],
        ..crate::test_support::Tables::NONE
    };
    let mut w = World::default();
    let hero = w.hero();
    assert_eq!(controller_of(&w, &SMALL, hero), Controller::new(1.426, 0.35));
    let party = w.party();
    w.destroy(party);
    assert_eq!(controller_of(&w, &SMALL, hero), Controller::new(1.0, 0.2));
}

/// A host whose apr_base rows give one Height and one PerSpace.
fn apr(height: f32, space: f32) -> crate::test_support::TableRows {
    use crate::test_support::ANY;
    crate::test_support::TableRows::default()
        .float(ANY, "Height", ANY, height)
        .float(ANY, "PerSpace", ANY, space)
}

/// Each floor of an active party member is its own compare (0x006B1FF2 for the height against 1.426, 0x006B200D for
/// PerSpace against 0.35): a value under its floor takes it, one over is kept, whatever the other is; a creature
/// outside the party (the JZ at 0x006B1FEC) takes both as they are.
#[test]
fn each_party_floor_applies_alone_and_none_to_a_creature_outside_the_party() {
    let mut w = World::default();
    let hero = w.hero();
    let other = w.add(ObjectType::Creature, "other", "other", w.module(), Vec3::ZERO);
    let of = |who: u32, height: f32, space: f32| controller_of(&w, &apr(height, space), who);
    assert_eq!(of(hero, 1.0, 0.5), Controller::new(1.426, 0.5));
    assert_eq!(of(hero, 1.6, 0.2), Controller::new(1.6, 0.35));
    assert_eq!(of(hero, 1.6, 0.5), Controller::new(1.6, 0.5));
    assert_eq!(of(other, 1.0, 0.2), Controller::new(1.0, 0.2));
    assert_ne!(Controller::new(1.0, 0.2), Controller::new(1.426, 0.35));
}

/// The party's PerSpace floor is a compare an unordered value fails (the JP at 0x006B2018 skips the store): a party
/// member's NaN PerSpace is not floored at 0.35, and its sizes are NaN.
#[test]
fn a_party_members_nan_personal_space_is_not_floored() {
    let w = World::default();
    let hero = w.hero();
    let c = controller_of(&w, &apr(1.6, f32::NAN), hero);
    assert!(c.radius.is_nan());
    assert!(c.height.is_nan());
    assert!(c.above.is_nan());
}

/// 0x006B2059..0x006B207A: s = 0.6 PerSpace at or over 0.1 is the radius itself. A human, its height capped at 1.7,
/// of PerSpace 0.5: radius 0.3, cylinder max(1.7 - 0.6 - 0.2, 0.4) = 0.9, centre 0.3 + 0.45 + 0.1.
#[test]
fn the_capsule_is_sized_as_the_engine_sizes_it() {
    let c = Controller::new(get_controller_height(1.9), 0.5);
    assert!((c.radius - 0.3).abs() < 1e-6);
    assert!((c.height - 0.9).abs() < 1e-6);
    assert!((c.above - 0.85).abs() < 1e-6);
}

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

/// The sizes take s = 0.6 PerSpace (0x006B2028): the radius is floored at [`LEAST_RADIUS`], the cylinder and the
/// centre take s unfloored (the FLD ST4 at 0x006B2086, the FADDP ST3 at 0x006B20BD). PerSpace 0.1: s 0.06, radius
/// 0.1, cylinder 1.7 - 0.12 - 0.2 = 1.38, centre 0.06 + 0.69 + 0.1 = 0.85.
#[test]
fn the_cylinder_and_centre_take_the_unfloored_share_of_personal_space() {
    let c = Controller::new(get_controller_height(1.9), 0.1);
    assert_eq!(c.radius, LEAST_RADIUS);
    assert!((c.height - 1.38).abs() < 1e-6);
    assert!((c.above - 0.85).abs() < 1e-6);
    // The cylinder's floor is the floored radius + 0.1: a short creature of PerSpace 0.1 (h 0.3: 0.3 - 0.12 - 0.2 <
    // 0.2).
    let short = Controller::new(0.3, 0.1);
    assert!((short.height - 0.2).abs() < 1e-6);
    assert!((short.above - (0.06 + 0.1 + 0.1)).abs() < 1e-6);
}

/// Each floor is the exe's compare: a NaN PerSpace fails `s < 0.1` (the JNZ at 0x006B2066 takes s) and the
/// cylinder's compare (the JP at 0x006B2099 keeps it), so all three sizes are NaN, not floored.
#[test]
fn a_nan_personal_space_survives_the_floors() {
    let c = Controller::new(1.7, f32::NAN);
    assert!(c.radius.is_nan());
    assert!(c.height.is_nan());
    assert!(c.above.is_nan());
}

/// A host whose apr_base gives a height of 1.5 and a personal space of 0.5 (a controller of radius 0.3 and cylinder
/// 0.7), and whose collision overlaps a capsule of a radius above `blocked_over`.
struct Walled {
    blocked_over: std::sync::Mutex<f32>,
}
impl Walled {
    fn new(blocked_over: f32) -> Self {
        Self {
            blocked_over: std::sync::Mutex::new(blocked_over),
        }
    }
}
impl crate::world::game::Data for Walled {
    fn m2da_float(&self, _: i32, column: &str, _: i32, _: &str) -> Option<f32> {
        match column {
            "Height" => Some(1.5),
            "PerSpace" => Some(0.5),
            _ => None,
        }
    }
    fn controller_extents_overlap(&self, _: Vec3, radius: f32, _: f32, _: f32) -> Option<bool> {
        Some(radius > *self.blocked_over.lock().unwrap())
    }
}

/// The hero's controller as it stands under `host` after one more `UpdateControllerExtents`.
fn grown(world: &mut World, host: &Walled, hero: u32) -> Controller {
    let mut f = crate::scripting::delivery::functions(world);
    f.game.tables = Some(host);
    update_controller_extents(&mut f.game, hero);
    controller_of(f.game.world, f.game.tables(), hero)
}

/// Whenever a creature with a controller is updated where nothing overlaps its capsule, the creature's controller
/// shall stand at the creature's own radius and height. [CCCreature::UpdateControllerExtents 0x006B11D0]
#[test]
fn a_controller_in_the_clear_grows_to_the_creatures_own_extents() {
    let mut world = World::default();
    let (hero, _) = hero_in_an_area(&mut world);
    let host = Walled::new(f32::INFINITY);
    let own = controller_wanted(&world, &host, hero);
    assert_eq!(grown(&mut world, &host, hero), own);
}

/// While a size a tenth on toward a creature's own extents overlaps a shape, the creature's controller shall keep
/// the last size that overlapped nothing, and when the shape overlaps no more, the next update shall grow it on.
/// [CCCreature::UpdateControllerExtents 0x006B11D0: the tenth 0x006B12FD, the loop's end on an overlap, the own
/// extent put aside only within 1e-6 of it 0x006B14CA]
#[test]
fn a_controller_against_a_shape_stays_small_until_it_is_clear() {
    let mut world = World::default();
    let (hero, _) = hero_in_an_area(&mut world);
    let host = Walled::new(0.25);
    let held = grown(&mut world, &host, hero);
    assert!(
        held.radius > 0.19 && held.radius < 0.21,
        "two tenths fit, the third does not: {}",
        held.radius
    );
    assert_eq!(grown(&mut world, &host, hero), held, "still held at the next update");
    *host.blocked_over.lock().unwrap() = f32::INFINITY;
    let free = grown(&mut world, &host, hero);
    assert_eq!((free.radius, free.height), (0.3, 0.7));
}

/// When a creature that lost its controller has one again, the controller shall start as made, not at the size the
/// old one had grown to. [CCCreature::CreatePhysicsController 0x006B1ED0: radius and height 1e-6 in the
/// description]
#[test]
fn a_controller_made_again_starts_as_made() {
    let mut world = World::default();
    let (hero, _) = hero_in_an_area(&mut world);
    let host = Walled::new(0.25);
    let old = grown(&mut world, &host, hero);
    world.activity_mut(hero).unwrap().active = false;
    grown(&mut world, &host, hero);
    world.activity_mut(hero).unwrap().active = true;
    // Now even the first tenth overlaps: the new controller cannot grow at all.
    *host.blocked_over.lock().unwrap() = 0.05;
    let new = grown(&mut world, &host, hero);
    assert!(
        new.radius < 0.01 && new.radius < old.radius,
        "as made, {} against {}",
        new.radius,
        old.radius
    );
}
