//! `ScriptVariableTable::WriteToSave` (0x00705A70): a variable is written only when its record's changed byte (+0x10) is
//! set. The setters set it; a variable a template declared and nothing set has it clear.

use paragon_core::{LocalKind, Locals};

#[test]
fn a_declared_variable_nothing_set_is_not_changed() {
    let mut l = Locals::default();
    l.ints.declare("DECLARED".into(), 5);
    assert!(!l.is_changed(LocalKind::Int, "DECLARED"));
}

#[test]
fn a_variable_a_setter_stored_is_changed() {
    let mut l = Locals::default();
    l.set_int("SET", 3);
    assert_eq!(l.ints["SET"], 3);
    assert!(l.is_changed(LocalKind::Int, "SET"));
}

#[test]
fn the_changed_byte_belongs_to_the_type_and_name() {
    let mut l = Locals::default();
    l.set_int("X", 1);
    assert!(
        !l.is_changed(LocalKind::Float, "X"),
        "one name can be an int and a float apart"
    );
    assert!(!l.is_changed(LocalKind::Int, "Y"));
}

#[test]
fn a_template_declaration_is_not_changed_but_every_other_write_is() {
    let mut l = Locals::default();
    l.ints.declare("DECLARED".into(), 1);
    l.ints.insert("STORED".into(), 2);
    *l.ints.get_mut("DECLARED").unwrap() += 1;
    assert!(
        l.is_changed(LocalKind::Int, "DECLARED"),
        "edited in place: a setter's write"
    );
    assert!(l.is_changed(LocalKind::Int, "STORED"));
    l.floats.declare("F".into(), 1.0);
    assert!(!l.is_changed(LocalKind::Float, "F"));
}

#[test]
fn an_engine_write_sets_the_changed_byte() {
    let mut world = paragon_core::World::default();
    let c = world.add(paragon_core::ObjectType::Creature, "c", "c", 0, [0.0; 3]);
    assert!(paragon_core::conversation::restore_ambient(&mut world, c, 4));
    let l = &world.get(c).unwrap().locals;
    assert!(l.is_changed(LocalKind::Int, "AMBIENT_ANIM_PATTERN"));
    assert!(l.is_changed(LocalKind::Int, "AMBIENT_SYSTEM_STATE"));
}
