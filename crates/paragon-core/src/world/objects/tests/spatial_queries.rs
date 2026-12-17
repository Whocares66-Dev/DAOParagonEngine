//! Object height and melee approach positions.

use crate::math::Vec3;
use crate::world::World;
use crate::world::objects::{creature_get_height, followed_height, get_height, melee_ring_spot};
use crate::world::state::object::ObjectType;

/// apr_base's Height and Height_F of appearance 1, and placeable_types' Height of appearance 7.
const HEIGHTS: crate::test_support::Tables = crate::test_support::Tables {
    floats: &[(2, "Height", 1, 1.75), (2, "Height_F", 1, 1.6), (93, "Height", 7, 2.5)],
    ..crate::test_support::Tables::NONE
};

/// `UpdateRoom` 0x00695DA5: a creature's ray starts its appearance's height above it (`CCCreature::GetHeight`
/// 0x006A1A30, the appearance's +0x64), the female column for a woman (`SizeFromAprBase` 0x00748A7C) and 1.8 for a row
/// with none (0x00AFEBA0); a placeable's its type's height where it has a model (`CCPlaceable::GetHeight` 0x00750F80,
/// +0x6C8 from `GetModelTopHeight` 0x0074CCA1), 0 with none; any other object's at its place (`CCObject::GetHeight`
/// 0x0069A030).
#[test]
fn update_room_starts_the_ray_at_the_objects_height() {
    use crate::test_support::{creature, world};
    let (mut w, area) = world();
    let man = creature(&mut w, area, 0, Vec3::ZERO);
    w.model_state_mut(man).unwrap().appearance = 1;
    let woman = creature(&mut w, area, 0, Vec3::ZERO);
    w.model_state_mut(woman).unwrap().appearance = 1;
    w.creature_data_mut(woman).identity.gender = 2;
    let unknown = creature(&mut w, area, 0, Vec3::ZERO);
    w.model_state_mut(unknown).unwrap().appearance = 99;
    let chest = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(0.0, 0.0, 3.0));
    w.model_state_mut(chest).unwrap().appearance = 7;
    let waypoint = w.add(ObjectType::Waypoint, "w", "w", area, Vec3::ZERO);
    let d: &dyn crate::world::game::Data = &HEIGHTS;
    assert_eq!(get_height(&w, d, man, true), 1.75);
    assert_eq!(get_height(&w, d, woman, true), 1.6);
    assert_eq!(get_height(&w, d, unknown, true), 1.8);
    assert_eq!(get_height(&w, d, chest, true), 2.5);
    assert_eq!(get_height(&w, d, chest, false), 0.0, "a placeable with no model");
    assert_eq!(get_height(&w, d, waypoint, true), 0.0);
}

/// `CCCreature::GetHeight` (0x006A1A30) with an appearance object (+0x7B0, 0x006A1A61) and the argument 0 (0x006A1A65):
/// the appearance's height ([+0x7B0]+0x64, 0x006A1A6B), the head node not looked at.
#[test]
fn creature_get_height_0x006a1a30_zero_answers_the_appearance() {
    assert_eq!(creature_get_height(Some(1.55), false, Some(1.6)), 1.55);
    assert_eq!(creature_get_height(Some(3.03), false, None), 3.03);
}

/// `CCCreature::GetHeight` (0x006A1A30): the argument 1 (0x006A1A69), or no appearance object (+0x7B0 null,
/// 0x006A1A63), answers the `head` node's z over the model's (0x006A1B3C), whatever the appearance's height.
#[test]
fn creature_get_height_0x006a1a30_one_or_no_appearance_answers_the_head() {
    assert_eq!(creature_get_height(Some(1.55), true, Some(1.6)), 1.6);
    assert_eq!(creature_get_height(None, false, Some(2.9)), 2.9);
    assert_eq!(creature_get_height(None, true, Some(2.9)), 2.9);
}

/// `UpdateTargetHeight` (0x007EEA70) asks `GetHeight` (0x006A1A30) with the follow list's answer: off the list, a
/// creature with an appearance (a row above 0) is the height its sizing stored, else its row's, the head not looked
/// at; on the list, or with no appearance, its head's, 1.75 with none.
#[test]
fn update_target_height_0x007eea70_asks_the_appearance_off_the_follow_list_else_the_head() {
    let no_head = || -> Option<f32> { panic!("the head is not looked at") };
    let no_row = || -> f32 { panic!("GetHeight answers here without the row") };
    assert_eq!(followed_height(false, 4, Some(1.55), no_row, no_head), 1.55, "sized");
    assert_eq!(followed_height(false, 4, None, || 2.1, no_head), 2.1, "never sized");
    for (case, on_list, appearance) in [("on the list", true, 4), ("no appearance", false, 0)] {
        assert_eq!(
            followed_height(on_list, appearance, Some(1.55), no_row, || Some(1.9)),
            1.9,
            "{case}"
        );
        assert_eq!(
            followed_height(on_list, appearance, Some(1.55), no_row, || None),
            crate::game::combat::attack::line_of_sight::DEFAULT_HEAD,
            "{case}, no head"
        );
    }
}

/// `CCCreature::GetHeight` (0x006A1A30): on the head path with no model, animation base or `head` node (0x006A1A8F,
/// 0x006A1A9D, 0x006A1AAE, 0x006A1AF6), 1.75 (0x00B0F44C), even with an appearance asked past.
#[test]
fn creature_get_height_0x006a1a30_no_head_is_one_seventy_five() {
    assert_eq!(crate::game::combat::attack::line_of_sight::DEFAULT_HEAD, 1.75);
    assert_eq!(
        creature_get_height(Some(1.55), true, None),
        crate::game::combat::attack::line_of_sight::DEFAULT_HEAD
    );
    assert_eq!(
        creature_get_height(None, false, None),
        crate::game::combat::attack::line_of_sight::DEFAULT_HEAD
    );
}

/// `CCObject::MeleeRingSpot` (0x0069A0E0): an object that is no creature nor placeable answers its own position, x, y
/// and z (+0x120..+0x128, the `MOVAPS` at 0x0069A0E9), always found (0x0069A0F3 `MOV AL, 0x1`).
#[test]
fn melee_ring_spot_0x0069a0e0_answers_the_objects_own_position() {
    let mut w = World::default();
    let at = Vec3::new(3.0, -4.0, 1.5);
    for kind in [
        ObjectType::Item,
        ObjectType::Waypoint,
        ObjectType::Trigger,
        ObjectType::Store,
        ObjectType::Sound,
        ObjectType::AreaOfEffect,
    ] {
        let o = w.add(kind, "o", "o", 0, at);
        assert_eq!(
            melee_ring_spot(w.get(o).unwrap(), w.place(o).unwrap()),
            Some(at),
            "{kind:?}"
        );
    }
}

/// `CCObject::MeleeRingSpot` (0x0069A0E0) reads only the object (ECX and the out pointer): the spot is where the object
/// is now, whoever asks.
#[test]
fn melee_ring_spot_0x0069a0e0_follows_the_object_where_it_is() {
    let mut w = World::default();
    let o = w.add(ObjectType::Item, "o", "o", 0, Vec3::new(1.0, 1.0, 0.0));
    let moved = Vec3::new(-2.0, 5.0, 0.75);
    w.place_mut(o).unwrap().position = moved;
    assert_eq!(melee_ring_spot(w.get(o).unwrap(), w.place(o).unwrap()), Some(moved));
}

/// A creature (`CCCreature::MeleeRingSpot` 0x006A8EE0) and a placeable (`CCPlaceable::MeleeRingSpot` 0x0074F240) answer
/// with their own slot 0x98, not the base's position.
#[test]
fn melee_ring_spot_0x0069a0e0_is_not_a_creatures_nor_a_placeables() {
    let mut w = World::default();
    for kind in [ObjectType::Creature, ObjectType::Placeable] {
        let o = w.add(kind, "o", "o", 0, Vec3::new(2.0, 2.0, 0.0));
        assert_eq!(
            melee_ring_spot(w.get(o).unwrap(), w.place(o).unwrap()),
            None,
            "{kind:?}"
        );
    }
}

/// `CCPlaceable::GetModelTopHeight` (0x0074CC80) for a type with no `Height`: the highest z of its model's box
/// (`MMHBoundingBoxMin`/`Max`, the bounds `ObjectBlueprint::Instantiate` 0x00568590 gives the model object) placed where
/// the placeable stands (`GetWorldBoundingBoxCorners` 0x00543010), less its z: a box 2 m tall stands 2 m over its place,
/// turned on its side its 0.5 m half width. The model is the one the placeable loads: its type's `ModelName`, but for a
/// bag whose corpse decayed the body bag model of its creature's appearance (`InitBodyBagFromCreature` 0x007526F0 over
/// `GetBodyBagModelName` 0x0074CB80), `PLC_BonePile_01_0` where apr_base names none, whatever the bag's type names.
#[test]
fn a_placeable_with_no_height_reaches_its_models_box_top() {
    struct Boxed;
    impl crate::world::game::Data for Boxed {
        fn m2da_string(&self, table: i32, column: &str, _row: i32, _: &str) -> Option<String> {
            (table == crate::tables::placeable_types::ID && column == "ModelName").then(|| "crate".to_owned())
        }
        fn model_box(&self, model: &str) -> Option<[Vec3; 2]> {
            match model {
                "crate" => Some([Vec3::new(-0.5, -0.5, 0.0), Vec3::new(0.5, 0.5, 2.0)]),
                crate::world::doors::BONE_PILE_MODEL => Some([Vec3::new(-0.5, -0.5, 0.0), Vec3::new(0.5, 0.5, 0.1)]),
                _ => None,
            }
        }
    }
    let (mut w, area) = crate::test_support::world();
    let crate_ = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(0.0, 0.0, 3.0));
    assert_eq!(get_height(&w, &Boxed, crate_, true), 2.0);
    assert_eq!(get_height(&w, &Boxed, crate_, false), 0.0, "a placeable with no model");
    let on_its_side = crate::math::Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), std::f32::consts::FRAC_PI_2);
    w.place_mut(crate_).unwrap().rotation = on_its_side;
    assert!((get_height(&w, &Boxed, crate_, true) - 0.5).abs() < 1e-5);
    // A bag whose corpse decayed: its creature's corpse model, the bone pile, whatever its type names or the host built.
    let bag = w.add(ObjectType::Placeable, "b", "b", area, Vec3::new(0.0, 0.0, 3.0));
    let container = &mut w.placeable_mut(bag).unwrap().container;
    container.is_body_bag = 0;
    container.body_bag_appearance = 5;
    assert!((get_height(&w, &Boxed, bag, false) - 0.1).abs() < 1e-6);
    w.placeable_mut(bag).unwrap().container.is_body_bag = 1;
    assert_eq!(
        get_height(&w, &Boxed, bag, false),
        0.0,
        "a fresh body bag loads no model"
    );
}
