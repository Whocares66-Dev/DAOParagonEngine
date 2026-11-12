//! Contracts of script commands of the exe's handlers 0x00666790 (SetZoomLevel), 0x00669C70 (GetItemInEquipSlot), 0x0066A0D0
//! (CharGen_ClearAbilityList) and 0x00668DB0 (CheckLineOfSightObject), through the script machine's public entry point.

mod common;

use paragon_core::script_commands::{
    CHAR_GEN_CLEAR_ABILITY_LIST, CHECK_LINE_OF_SIGHT_OBJECT, GET_ITEM_IN_EQUIP_SLOT, SET_ZOOM_LEVEL,
};
use paragon_core::{OBJECT_INVALID, ObjectType, Value};

#[test]
fn set_zoom_level_0x00666790_stores_minus_one_for_nan() {
    let (mut w, _) = common::world();
    let hero = w.hero();
    common::call(&mut w, hero, SET_ZOOM_LEVEL, &[Value::Float(f32::NAN)]);
    assert_eq!(w.interface.camera_zoom, Some(-1.0));
    common::call(&mut w, hero, SET_ZOOM_LEVEL, &[Value::Float(0.75)]);
    assert_eq!(w.interface.camera_zoom, Some(0.5));
}

#[test]
fn get_item_in_equip_slot_0x00669c70_takes_set_minus_one_for_two_arguments() {
    let (mut w, _) = common::world();
    let hero = w.hero();
    let out = common::call(
        &mut w,
        hero,
        GET_ITEM_IN_EQUIP_SLOT,
        &[Value::Int(0), Value::Object(hero)],
    );
    assert_eq!(out.len(), 1, "no extra pop: {out:?}");
}

#[test]
fn chargen_clear_ability_list_0x0066a0d0_takes_kind_zero_for_one_argument() {
    let (mut w, _) = common::world();
    let hero = w.hero();
    let out = common::call(&mut w, hero, CHAR_GEN_CLEAR_ABILITY_LIST, &[Value::Object(hero)]);
    assert!(out.is_empty(), "{out:?}");
}

#[test]
fn check_line_of_sight_object_0x00668db0_is_false_for_a_source_in_no_area() {
    let (mut w, area) = common::world();
    let a = w.add(ObjectType::Creature, "a", "a", area, [0.0; 3]);
    let b = w.add(ObjectType::Creature, "b", "b", area, [1.0, 0.0, 0.0]);
    w.get_mut(a).unwrap().area = OBJECT_INVALID;
    w.get_mut(b).unwrap().area = OBJECT_INVALID;
    let out = common::call(
        &mut w,
        a,
        CHECK_LINE_OF_SIGHT_OBJECT,
        &[Value::Object(a), Value::Object(b)],
    );
    assert_eq!(out, vec![Value::Int(0)]);
}
