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
    // ReadFromGff3 (0x00748AE0) sizes the appearance before GetHeight reads it.
    for id in [man, woman, unknown] {
        crate::world::creature::appearance::size_from_apr_base(&mut w, d, id);
    }
    assert_eq!(get_height(&w, d, man, true), 1.75);
    assert_eq!(get_height(&w, d, woman, true), 1.6);
    assert_eq!(get_height(&w, d, unknown, true), 1.8);
    assert_eq!(get_height(&w, d, chest, true), 2.5);
    assert_eq!(get_height(&w, d, chest, false), 0.0, "a placeable with no model");
    assert_eq!(get_height(&w, d, waypoint, true), 0.0);
}

/// CCCreature::GetHeight (0x006A1A30) takes the appearance height only with the argument
/// clear and an appearance present. The head path falls back to 1.75 (0x00B0F44C).
#[test]
fn creature_height_selects_appearance_head_or_default() {
    for (appearance, use_head, head, expected) in [
        (Some(1.55), false, Some(1.6), 1.55),
        (Some(3.03), false, None, 3.03),
        (Some(1.55), true, Some(1.6), 1.6),
        (None, false, Some(2.9), 2.9),
        (None, true, Some(2.9), 2.9),
        (Some(1.55), true, None, 1.75),
        (None, false, None, 1.75),
        (None, true, None, 1.75),
    ] {
        assert_eq!(
            creature_get_height(appearance, use_head, head),
            expected,
            "{appearance:?} {use_head} {head:?}"
        );
    }
}

/// `UpdateTargetHeight` (0x007EEA70) asks `GetHeight` (0x006A1A30) with the follow list's answer: off the list, a
/// creature with an appearance gives the stored height. The camera host (camera/explore.rs) supplies a
/// lazy row lookup while the height is unavailable and a head lookup on the follow list or without a row.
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
            1.75,
            "{case}, no head"
        );
    }
}

/// CCObject::MeleeRingSpot (0x0069A0E0) answers its current position. Creatures (0x006A8EE0)
/// and placeables (0x0074F240) have their own overrides, so the base helper defers to them.
#[test]
fn melee_ring_spot_uses_the_objects_position_unless_overridden() {
    let mut w = World::default();
    let at = Vec3::new(3.0, -4.0, 1.5);
    for (kind, expected) in [
        (ObjectType::Item, Some(at)),
        (ObjectType::Waypoint, Some(at)),
        (ObjectType::Trigger, Some(at)),
        (ObjectType::Store, Some(at)),
        (ObjectType::Sound, Some(at)),
        (ObjectType::AreaOfEffect, Some(at)),
        (ObjectType::Creature, None),
        (ObjectType::Placeable, None),
    ] {
        let o = w.add(kind, "o", "o", 0, Vec3::ZERO);
        w.place_mut(o).unwrap().position = at;
        assert_eq!(
            melee_ring_spot(w.get(o).unwrap(), w.place(o).unwrap()),
            expected,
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
