//! The room ray's start (`CCObject::UpdateRoom` 0x00695D70): how far above an object the ray that finds its room
//! starts, its class's `GetHeight(0)` (slot 0x1B0, called at 0x00695DA5).

mod common;

use common::{creature, world};
use paragon_core::{ObjectType, get_height};

/// apr_base's Height and Height_F of appearance 1, and placeable_types' Height of appearance 7.
struct Heights;

impl paragon_core::Data for Heights {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
        match (table, column, row) {
            (2, "Height", 1) => Some(1.75),
            (2, "Height_F", 1) => Some(1.6),
            (93, "Height", 7) => Some(2.5),
            _ => None,
        }
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

/// `UpdateRoom` 0x00695DA5: a creature's ray starts its appearance's height above it (`CCCreature::GetHeight` 0x006A1A30,
/// the appearance's +0x64), the female column for a woman (`SizeFromAprBase` 0x00748A7C) and 1.8 for a row with none
/// (0x00AFEBA0); a placeable's its type's height where it has a model (`CCPlaceable::GetHeight` 0x00750F80, +0x6C8 from
/// `GetModelTopHeight` 0x0074CCA1), 0 with none; any other object's at its place (`CCObject::GetHeight` 0x0069A030).
#[test]
fn update_room_starts_the_ray_at_the_objects_height() {
    let (mut w, area) = world();
    let man = creature(&mut w, area, 0, [0.0; 3]);
    w.get_mut(man).unwrap().appearance = 1;
    let woman = creature(&mut w, area, 0, [0.0; 3]);
    w.get_mut(woman).unwrap().appearance = 1;
    w.get_mut(woman).unwrap().state.insert("gender", 2);
    let unknown = creature(&mut w, area, 0, [0.0; 3]);
    w.get_mut(unknown).unwrap().appearance = 99;
    let chest = w.add(ObjectType::Placeable, "p", "p", area, [0.0, 0.0, 3.0]);
    w.get_mut(chest).unwrap().appearance = 7;
    let waypoint = w.add(ObjectType::Waypoint, "w", "w", area, [0.0; 3]);
    let d: Option<&dyn paragon_core::Data> = Some(&Heights);
    assert_eq!(get_height(&w, d, man, true), 1.75);
    assert_eq!(get_height(&w, d, woman, true), 1.6);
    assert_eq!(get_height(&w, d, unknown, true), 1.8);
    assert_eq!(get_height(&w, d, chest, true), 2.5);
    assert_eq!(get_height(&w, d, chest, false), 0.0, "a placeable with no model");
    assert_eq!(get_height(&w, d, waypoint, true), 0.0);
}
