use super::map_creatures;
use crate::math::Vec3;
use crate::scripting::commands::names::SHOW_AS_ALLY_ON_MAP;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// A world with an area and its hero, the controlled creature.
fn world() -> (World, u32, u32) {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let hero = w.hero();
    (w, area, hero)
}

/// The maps list what the party perceives, not what is merely hostile and near: a hostile no member has perceived
/// (asleep out of sight) shows no dot, the same one once perceived does, and the controlled creature is last
/// (`CCParty::UpdateHostileIndicators` 0x00633E10).
#[test]
fn a_hostile_is_listed_only_once_a_member_perceives_it() {
    let (mut w, area, hero) = world();
    let foe = w.add(ObjectType::Creature, "f", "f", area, Vec3::new(10.0, 0.0, 0.0));
    w.standing_mut(foe).unwrap().allegiance.group = 1;
    assert_eq!(map_creatures(&w, &[hero], hero), [hero]);
    w.creature_data_mut(hero).perception.insert(foe);
    assert_eq!(map_creatures(&w, &[hero], hero), [foe, hero]);
}

/// A member's listing comes before the creatures it perceives, and a creature a script showed as an ally on the map
/// is listed though it is not hostile (`ShowAsAllyOnMap` 364 sets +0xCB4; 0x00633FC5).
#[test]
fn each_member_is_followed_by_what_it_perceives_and_an_ally_flag_lists_a_friend() {
    use crate::scripting::value::Value;
    let (mut w, area, hero) = world();
    let b = w.add(ObjectType::Creature, "b", "b", area, Vec3::ZERO);
    let foe = w.add(ObjectType::Creature, "f", "f", area, Vec3::new(10.0, 0.0, 0.0));
    let friend = w.add(ObjectType::Creature, "g", "g", area, Vec3::new(10.0, 0.0, 0.0));
    w.standing_mut(foe).unwrap().allegiance.group = 1;
    w.creature_data_mut(hero).perception.replace([foe, friend]);
    assert_eq!(map_creatures(&w, &[hero, b], b), [hero, foe, b]);
    crate::test_support::call(
        &mut w,
        hero,
        SHOW_AS_ALLY_ON_MAP,
        &[Value::Object(friend), Value::Int(1)],
    );
    assert_eq!(map_creatures(&w, &[hero, b], b), [hero, foe, friend, b]);
}

/// What the party's Survival tracks is listed though no member perceives it, after the perceived hostiles and
/// before the controlled creature (0x00634076), once each.
#[test]
fn a_creature_the_party_tracks_is_listed_without_being_perceived() {
    let (mut w, area, hero) = world();
    let far = w.add(ObjectType::Creature, "f", "f", area, Vec3::new(40.0, 0.0, 0.0));
    let near = w.add(ObjectType::Creature, "n", "n", area, Vec3::new(10.0, 0.0, 0.0));
    w.standing_mut(near).unwrap().allegiance.group = 1;
    w.creature_data_mut(hero).perception.insert(near);
    w.tracking_mut().tracked = vec![far, near];
    assert_eq!(map_creatures(&w, &[hero], hero), [near, far, hero]);
}

/// The tracked set is walked in ascending id order, whatever order it was filled in, and a neutral in it is listed
/// though the perception pass left it out (DefaultSet Begin/Next 0x00634094..0x0063411D).
#[test]
fn the_tracked_set_is_listed_in_ascending_id_order() {
    let (mut w, area, hero) = world();
    let low = w.add(ObjectType::Creature, "l", "l", area, Vec3::new(10.0, 0.0, 0.0));
    let high = w.add(ObjectType::Creature, "h", "h", area, Vec3::new(20.0, 0.0, 0.0));
    assert!(low < high);
    w.creature_data_mut(hero).perception.replace([low, high]);
    assert_eq!(map_creatures(&w, &[hero], hero), [hero]);
    w.tracking_mut().tracked = vec![high, low];
    assert_eq!(map_creatures(&w, &[hero], hero), [low, high, hero]);
    w.tracking_mut().tracked = vec![high, low, high];
    assert_eq!(map_creatures(&w, &[hero, high, high], hero), [high, high, low, hero]);
}

/// The controlled creature is not listed in its party place; it comes last, after the other members (0x00633EFC).
#[test]
fn the_controlled_member_is_listed_last_not_in_party_order() {
    let (mut w, area, hero) = world();
    let b = w.add(ObjectType::Creature, "b", "b", area, Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    assert_eq!(map_creatures(&w, &[hero, b, c], hero), [b, c, hero]);
    assert_eq!(map_creatures(&w, &[hero, b, c], b), [hero, c, b]);
}

/// A member the world has no creature for is skipped (GetCreatureById null, 0x00633EED); the rest are listed.
#[test]
fn a_member_with_no_creature_is_skipped() {
    let (mut w, area, hero) = world();
    let b = w.add(ObjectType::Creature, "b", "b", area, Vec3::ZERO);
    let ghost = 0x7777;
    assert!(w.get(ghost).is_none());
    assert_eq!(map_creatures(&w, &[ghost, b], hero), [b, hero]);
}

/// A hostile two members perceive is listed once, after the first member that perceives it (VectorIndexOf
/// 0x00633FFA).
#[test]
fn a_hostile_two_members_perceive_is_listed_once() {
    let (mut w, area, hero) = world();
    let b = w.add(ObjectType::Creature, "b", "b", area, Vec3::ZERO);
    let foe = w.add(ObjectType::Creature, "f", "f", area, Vec3::new(10.0, 0.0, 0.0));
    w.standing_mut(foe).unwrap().allegiance.group = 1;
    w.creature_data_mut(hero).perception.insert(foe);
    w.creature_data_mut(b).perception.insert(foe);
    assert_eq!(map_creatures(&w, &[hero, b], hero), [foe, b, hero]);
    assert_eq!(map_creatures(&w, &[hero, b], b), [hero, foe, b]);
}
