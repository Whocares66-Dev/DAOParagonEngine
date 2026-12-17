use super::script_test_support::assert_pop_failure;
use super::script_test_support::script_run;
use super::script_test_support::text;
use crate::math::Vec3;
use crate::scripting::commands::names::GET_APPEARANCE_TYPE;
use crate::scripting::commands::names::GET_CREATURE_PROPERTY;
use crate::scripting::commands::names::GET_CREATURE_PROPERTY_TYPE;
use crate::scripting::commands::names::SET_CREATURE_GORE_LEVEL;
use crate::scripting::commands::names::SET_CREATURE_PROPERTY;
use crate::scripting::commands::names::SET_CREATURES_GLOBAL_MAX_TIME_BEFORE_DECAY;
use crate::scripting::value::OBJECT_INVALID;
use crate::scripting::value::Value;
use crate::test_support::{call, creature, set_health, world};
use crate::world::World;
use crate::world::properties::set::PARTY_FIRST;
use crate::world::properties::{BASE, CURRENT, MODIFIER, TOTAL};
use crate::world::state::object::ObjectType;

/// GETCREATUREPROPERTYTYPE 0x0066D120 rejects non-creatures before the property lookup.
/// 0x0066C770 routes id 2000 to the party set for either creature. Its simple class returns 2
/// (0x004CCAE0). The other class numbers are covered by creature's a_propertys_type_is_its_class.
#[test]
fn get_creature_property_type_checks_the_creature_even_for_party_properties() {
    let (mut w, c, placeable) = set_creature_property_world();
    let hero = w.hero();
    for (object, id, expected) in [
        (placeable, ATTRIBUTE, 0),
        (OBJECT_INVALID, ATTRIBUTE, 0),
        (placeable, 2000, 0),
        (OBJECT_INVALID, 2000, 0),
        (c, -1, 0),
        (c, 3, 0),
        (c, 1500, 0),
        (c, 2000, 2),
        (hero, 2000, 2),
        (c, 2001, 0),
    ] {
        assert_eq!(
            call(
                &mut w,
                hero,
                GET_CREATURE_PROPERTY_TYPE,
                &[Value::Object(object), Value::Int(id)]
            ),
            [Value::Int(expected)],
            "object {object}, property {id}"
        );
    }
}

/// A creature with property 1 (an attribute) at base 10 and modifier 3, and its health's current at 25.
fn creature_with_properties() -> (World, u32, u32) {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
    let o = w.properties_mut(c).unwrap();
    o.store(1, BASE, 10.0);
    o.store(1, MODIFIER, 3.0);
    set_health(&mut w, c, 25.0);
    (w, area, c)
}

/// GetCreatureProperty(o, property, kind) as a script calls it over the int 7: the kind pushed first, the object
/// last. The stack it leaves.
fn get_property(w: &mut World, o: u32, property: i32, kind: impl crate::test_support::ValueKindNumber) -> Vec<Value> {
    let cells = [
        Value::Int(7),
        Value::Int(kind.number()),
        Value::Int(property),
        Value::Object(o),
    ];
    let (run, stack) = script_run(w, None, GET_CREATURE_PROPERTY, &cells, 3);
    assert!(run);
    stack
}

/// GetCreatureProperty 0x0066D0E0 over 0x0066CF60. The jump table at 0x0066CFEF takes
/// script integers 1 to 4 for total, base, current and modifier. The float push leaves the cell below.
#[test]
fn get_creature_property_dispatches_by_script_number() {
    use crate::game::combat::HEALTH;
    let (mut w, _, c) = creature_with_properties();
    for (property, kind, expected) in [(1, 1, 13.0), (1, 2, 10.0), (HEALTH, 3, 25.0), (1, 4, 3.0)] {
        assert_eq!(
            get_property(&mut w, c, property, kind),
            [Value::Int(7), Value::Float(expected)],
            "kind {kind}"
        );
    }
    // Distinguish all four readings of the same depletable.
    let (mut w, c, _) = set_creature_property_world();
    let props = w.properties_mut(c).unwrap();
    props.store(HEALTH, MODIFIER, 6.0);
    props.store(HEALTH, CURRENT, 20.0);
    for (kind, expected) in [(1, 56.0), (2, 50.0), (3, 20.0), (4, 6.0)] {
        assert_eq!(
            get_property(&mut w, c, HEALTH, kind),
            [Value::Int(7), Value::Float(expected)],
            "health kind {kind}"
        );
    }
}

/// 0x0066CF60: the getters' party split (an id of 2000 and up, GetTotal's `CMP EDI,0x7d0` at 0x00643606) reads the
/// one party-wide set, whichever creature is asked.
#[test]
fn get_creature_property_0x0066cf60_reads_a_party_id_from_the_party_set() {
    let (mut w, _, c) = creature_with_properties();
    w.store_property(c, PARTY_FIRST, BASE, 5.0);
    for reader in [c, w.hero()] {
        assert_eq!(
            get_property(&mut w, reader, 2000, TOTAL),
            [Value::Int(7), Value::Float(5.0)],
            "reader {reader}"
        );
    }
}

/// The value is pushed as the property's float (FLD/FSTP at 0x0066D0F8-0x0066D102, no `_ftol2_sse`): 12.75 stays
/// 12.75, -2.5 stays -2.5.
#[test]
fn get_creature_property_0x0066d0e0_pushes_the_float_untruncated() {
    let (mut w, _, c) = creature_with_properties();
    let props = w.properties_mut(c).unwrap();
    props.store(1, BASE, 12.75);
    props.store(1, MODIFIER, -2.5);
    assert_eq!(get_property(&mut w, c, 1, BASE)[1], Value::Float(12.75));
    assert_eq!(get_property(&mut w, c, 1, MODIFIER)[1], Value::Float(-2.5));
}

/// 0x0066CF60: anything `GetCreatureById` (0x005D58C0) finds no creature for, a placeable holding properties of its
/// own, an item or no object, skips every write (the `JZ` at 0x0066CFC3), and the answer stays -1.0 (0x00AE2E00,
/// stored at 0x0066D0EB).
#[test]
fn get_creature_property_0x0066cf60_answers_minus_one_for_anything_not_a_creature() {
    let (mut w, area, _) = creature_with_properties();
    let placeable = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(2.0, 0.0, 0.0));
    w.properties_mut(placeable).unwrap().store(1, BASE, 10.0);
    let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
    for o in [placeable, item, OBJECT_INVALID] {
        for kind in [TOTAL, BASE, CURRENT] {
            assert_eq!(
                get_property(&mut w, o, 1, kind),
                [Value::Int(7), Value::Float(-1.0)],
                "{o} {kind:?}"
            );
        }
    }
}

/// 0x0066CF60: a kind outside 1 to 4 falls past the jump table's bound (`ADD EAX,-1; CMP EAX,3; JA` at 0x0066CFE3
/// to 0x0066CFE9), and the answer stays -1.0.
#[test]
fn get_creature_property_0x0066cf60_answers_minus_one_for_a_kind_outside_1_to_4() {
    let (mut w, _, c) = creature_with_properties();
    for kind in [0, 5, -1, 100] {
        assert_eq!(
            get_property(&mut w, c, 1, kind),
            [Value::Int(7), Value::Float(-1.0)],
            "kind {kind}"
        );
    }
}

/// A script that pushes the int 7, then `cell`, then calls GetAppearanceType, run on `world`: whether the run ended
/// without an error, and the stack it leaves.
fn appearance_type_of(world: &mut World, cell: Value) -> (bool, Vec<Value>) {
    script_run(world, None, GET_APPEARANCE_TYPE, &[Value::Int(7), cell], 1)
}

/// GetAppearanceType's answer for a new object of `kind` whose appearance row is `appearance`.
fn appearance_type(kind: ObjectType, appearance: i32) -> Value {
    let mut world = World::default();
    let area = world.module();
    let o = world.add(kind, "o", "o", area, Vec3::ZERO);
    world.model_state_mut(o).unwrap().appearance = appearance;
    let (run, stack) = appearance_type_of(&mut world, Value::Object(o));
    assert!(run, "{kind:?}");
    let [Value::Int(7), answer] = stack.as_slice() else {
        panic!("{kind:?}: {stack:?}");
    };
    answer.clone()
}

/// GetAppearanceType 0x0065D6D0 zero-extends the 16-bit appearance row of a creature
/// (0x0065D740) or placeable (0x0065D722), preserving the cell below the object.
#[test]
fn get_appearance_type_zero_extends_creature_and_placeable_rows() {
    use ObjectType::{Creature, Placeable};
    for (kind, row, expected) in [
        (Creature, 0, 0),
        (Creature, 12, 12),
        (Creature, 0x8000, 0x8000),
        (Creature, 0xFFFF, 0xFFFF),
        (Creature, 0x1_0005, 5),
        (Placeable, 40, 40),
        (Placeable, 0xFFFF, 0xFFFF),
        (Placeable, 0x2_0007, 7),
    ] {
        assert_eq!(appearance_type(kind, row), Value::Int(expected), "{kind:?} {row:#x}");
    }
}

/// 0x0065D715: only a creature or a placeable writes the answer, which starts at -1 (0x0065D6DD): any other kind
/// answers -1 whatever row it holds. 0x0065D707: an id that is no object (OBJECT_INVALID, or one never made) pushes
/// the starting -1, and succeeds.
#[test]
fn get_appearance_type_0x0065d6d0_answers_minus_one_for_any_other_kind_or_no_object() {
    for kind in [
        ObjectType::Item,
        ObjectType::Waypoint,
        ObjectType::Trigger,
        ObjectType::Sound,
    ] {
        assert_eq!(appearance_type(kind, 12), Value::Int(-1), "{kind:?}");
    }
    let mut world = World::default();
    for id in [world.module(), OBJECT_INVALID, 0x7FFF_FFF0] {
        let answer = appearance_type_of(&mut world, Value::Object(id));
        assert_eq!(answer, (true, vec![Value::Int(7), Value::Int(-1)]), "{id:#x}");
    }
}

/// 0x0065D6E7: a top cell that is no object fails StackPopObject and the command (0xFFFFFD81), with no int pushed.
#[test]
fn get_appearance_type_0x0065d6d0_fails_without_a_push_where_the_cell_is_no_object() {
    let mut world = World::default();
    for cell in [Value::Int(3), text("c")] {
        assert_pop_failure(&mut world, None, GET_APPEARANCE_TYPE, &[cell], 1);
    }
}

/// A world holding a creature and a placeable with gore levels 0.125 and 0.25, and a script that pushes the int 7, then
/// the cells `args(creature, placeable)` gives (the last pushed is the first popped), then calls
/// SetCreatureGoreLevel: whether the run ended without an error, the stack it leaves, and the creature's and the
/// placeable's gore after.
fn set_creature_gore_level(args: impl Fn(u32, u32) -> [Value; 2]) -> (bool, Vec<Value>, f32, f32) {
    let mut world = World::default();
    let area = world.module();
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    world.model_state_mut(c).unwrap().gore = 0.125;
    world.model_state_mut(p).unwrap().gore = 0.25;
    let [below, top] = args(c, p);
    let (run, stack) = script_run(
        &mut world,
        None,
        SET_CREATURE_GORE_LEVEL,
        &[Value::Int(7), below, top],
        2,
    );
    let gore = |o| world.model_state(o).unwrap().gore;
    (run, stack, gore(c), gore(p))
}

/// SetCreatureGoreLevel 0x0065D650 pops an object and float and leaves the cell beneath.
/// 0x0065D6AD, `CAppearance::SetGore` 0x00747C40: the level is kept within 0 and 1; a value between is kept as
/// given. 0x00747C4D: SetGore's compare with 1.0 is unordered for a NaN, and the jump it takes stores the 1.0
/// (0x00747C57). Negative zero compares equal to zero and keeps its sign.
#[test]
fn set_creature_gore_level_0x0065d650_keeps_a_creatures_gore_within_zero_and_one() {
    for (given, kept) in [
        (0.0, 0.0_f32),
        (-0.0, -0.0),
        (0.25, 0.25),
        (0.5, 0.5),
        (0.75, 0.75),
        (0.999, 0.999),
        (1.0, 1.0),
        (1.5, 1.0),
        (2.0, 1.0),
        (2.5, 1.0),
        (f32::INFINITY, 1.0),
        (-0.001, 0.0),
        (-0.5, 0.0),
        (-1.0, 0.0),
        (f32::NEG_INFINITY, 0.0),
        (f32::NAN, 1.0),
    ] {
        let (run, stack, c, p) = set_creature_gore_level(|c, _| [Value::Float(given), Value::Object(c)]);
        assert!(run, "{given}");
        assert_eq!(stack, [Value::Int(7)], "{given}");
        assert_eq!(c.to_bits(), kept.to_bits(), "{given}");
        assert_eq!(p, 0.25, "{given}");
    }
}

/// 0x0065D699: `GetCreatureById` (0x005D58C0) answers none for anything but a creature, so a placeable, or an id
/// that is no object, changes nothing, and the command still succeeds (0x0065D6C0).
#[test]
fn set_creature_gore_level_0x0065d650_leaves_anything_but_a_creature_untouched() {
    for target in [None, Some(OBJECT_INVALID)] {
        let (run, stack, c, p) =
            set_creature_gore_level(|_, p| [Value::Float(1.0), Value::Object(target.unwrap_or(p))]);
        assert!(run);
        assert_eq!(stack, [Value::Int(7)]);
        assert_eq!((c, p), (0.125, 0.25));
    }
}

/// 0x0065D664 and 0x0065D683: a pop that fails (the object no object, or the gore no float) fails the command
/// (0xFFFFFD81) and no gore is set.
#[test]
fn set_creature_gore_level_0x0065d650_sets_nothing_where_a_pop_fails() {
    let (run, _, c, _) = set_creature_gore_level(|c, _| [Value::Object(c), Value::Float(0.5)]);
    assert!(!run);
    assert_eq!(c, 0.125);
    let (run, _, c, _) = set_creature_gore_level(|_, _| [Value::Float(1.0), Value::Int(1)]);
    assert!(!run);
    assert_eq!(c, 0.125);
    let (run, _, c, _) = set_creature_gore_level(|c, _| [Value::Int(1), Value::Object(c)]);
    assert!(!run);
    assert_eq!(c, 0.125);
}

/// Fixture: an attribute property, neither health nor mana or stamina.
const ATTRIBUTE: i32 = 1;

/// A world whose property rows hold `ATTRIBUTE` as an attribute and health as a depletable, each 0 to 999; a
/// party-wide simple row at 2000, a creature and a placeable both at 50 health, and a creature attribute at base 10.
fn set_creature_property_world() -> (World, u32, u32) {
    use crate::world::properties::definitions::{Row, Rows};
    use crate::world::properties::property::Kind;
    let row = |kind| Row {
        kind,
        min: 0.0,
        max: 999.0,
        link: 0,
        regen: 0,
        regen_combat: 0,
    };
    let mut rows = Rows::new();
    rows.insert(ATTRIBUTE, row(Kind::Attribute));
    rows.insert(2000, row(Kind::Simple));
    rows.insert(crate::game::combat::HEALTH, row(Kind::Depletable));
    let mut world = World::default();
    world.set_property_rows(rows);
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let hero = world.hero();
    world.put_in_area(hero, area);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    world.standing_mut(c).unwrap().allegiance.group = 0;
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    for o in [c, p] {
        let props = world.properties_mut(o).unwrap();
        props.store(crate::game::combat::HEALTH, BASE, 50.0);
        props.store(crate::game::combat::HEALTH, CURRENT, 50.0);
    }
    world.properties_mut(c).unwrap().store(ATTRIBUTE, BASE, 10.0);
    (world, c, p)
}

/// A script that pushes the int 7, then `cells` (the last pushed is the first popped), then calls
/// SetCreatureProperty: whether the run ended without an error, and the stack it leaves.
fn run_set_creature_property(world: &mut World, cells: [Value; 4]) -> (bool, Vec<Value>) {
    let mut all = vec![Value::Int(7)];
    all.extend(cells);
    script_run(world, None, SET_CREATURE_PROPERTY, &all, 4)
}

/// SetCreatureProperty(o, property, value, kind) as a script calls it: the kind pushed first, the object last.
fn set_creature_property(
    world: &mut World,
    o: u32,
    property: i32,
    value: f32,
    kind: impl crate::test_support::ValueKindNumber,
) {
    let cells = [
        Value::Int(kind.number()),
        Value::Float(value),
        Value::Int(property),
        Value::Object(o),
    ];
    assert_eq!(run_set_creature_property(world, cells), (true, vec![Value::Int(7)]));
}

fn property_of(world: &mut World, o: u32, property: i32, kind: crate::world::properties::PropertyValue) -> Option<f32> {
    crate::world::creature::life::property(world, &crate::game::NoTables, o, property, kind)
}

fn death_effects(world: &World, o: u32) -> usize {
    world
        .effects(o)
        .unwrap()
        .iter()
        .filter(|e| e.duration_type == crate::game::effects::DURATION_DEATH && !e.invalid)
        .count()
}

/// SetCreatureProperty 0x00669890 dispatches script numbers 1 and 2 to SetBase,
/// 3 to SetCurrent and 4 to SetModifier (0x0066992B). A current cannot exceed the total.
#[test]
fn set_creature_property_dispatches_by_script_number() {
    use crate::game::combat::HEALTH;
    let (mut w, c, _) = set_creature_property_world();
    for (id, kind, given, field, expected) in [
        (ATTRIBUTE, 4, 5.0, MODIFIER, 5.0),
        (ATTRIBUTE, 1, 12.0, BASE, 12.0),
        (ATTRIBUTE, 2, 15.0, BASE, 15.0),
        (HEALTH, 3, 20.0, CURRENT, 20.0),
        (HEALTH, 3, 80.0, CURRENT, 50.0),
    ] {
        set_creature_property(&mut w, c, id, given, kind);
        assert_eq!(
            property_of(&mut w, c, id, field),
            Some(expected),
            "kind {kind}, value {given}"
        );
        if field == MODIFIER {
            assert_eq!(property_of(&mut w, c, ATTRIBUTE, BASE), Some(10.0));
        }
    }
}

/// The setters' flag 1 (`PUSH 0x1` at 0x00669960) reaches `NotifyPropertyChanged`: a creature's health set to 0
/// from above it kills, with a death effect. The setter reads the old current before it writes and notifies with
/// it: a dead creature's health set above 0 is a revive, its death effect gone.
#[test]
fn set_creature_property_0x00669890_notifies_a_death_and_a_revive() {
    use crate::game::combat::HEALTH;
    let (mut w, c, _) = set_creature_property_world();
    set_creature_property(&mut w, c, HEALTH, 0.0, CURRENT);
    assert!(w.creature_dead(c));
    assert_eq!(death_effects(&w, c), 1);
    set_creature_property(&mut w, c, HEALTH, 20.0, CURRENT);
    assert!(!w.creature_dead(c));
    assert_eq!(death_effects(&w, c), 0);
}

/// `ADD EAX,-1; CMP EAX,3; JA 0x0066999B` (0x00669923): a kind outside 1 to 4 reaches no setter, so nothing is
/// written and nothing notified: a dead creature's death effect stays, its health 0.
#[test]
fn set_creature_property_0x00669890_writes_and_notifies_nothing_for_another_kind() {
    use crate::game::combat::HEALTH;
    let (mut w, c, _) = set_creature_property_world();
    set_creature_property(&mut w, c, HEALTH, 0.0, CURRENT);
    assert_eq!(death_effects(&w, c), 1);
    for kind in [0, 5, -1] {
        set_creature_property(&mut w, c, HEALTH, 20.0, kind);
        assert_eq!(property_of(&mut w, c, HEALTH, CURRENT), Some(0.0), "kind {kind}");
        assert_eq!(death_effects(&w, c), 1, "kind {kind}");
        set_creature_property(&mut w, c, ATTRIBUTE, 99.0, kind);
        assert_eq!(property_of(&mut w, c, ATTRIBUTE, BASE), Some(10.0), "kind {kind}");
    }
}

/// `GetCreatureById` 0x005D58C0 answers none for anything but a creature (the JZ at 0x00669907): a placeable's
/// health is left as it is with no death effect, and an id that is no object changes nothing; the command still
/// succeeds.
#[test]
fn set_creature_property_0x00669890_leaves_anything_but_a_creature_untouched() {
    use crate::game::combat::HEALTH;
    let (mut w, c, p) = set_creature_property_world();
    set_creature_property(&mut w, p, HEALTH, 0.0, CURRENT);
    set_creature_property(&mut w, p, HEALTH, 70.0, BASE);
    let props = w.properties(p).unwrap();
    assert_eq!(props.value(HEALTH, CURRENT), 50.0);
    assert_eq!(props.value(HEALTH, BASE), 50.0);
    assert_eq!(death_effects(&w, p), 0);
    set_creature_property(&mut w, OBJECT_INVALID, HEALTH, 0.0, CURRENT);
    assert_eq!(property_of(&mut w, c, HEALTH, CURRENT), Some(50.0));
}

/// The pops run object (0x0066989E), int property (0x006698BD), float value (0x006698D0), int kind (0x006698EC),
/// and nothing is pushed; a pop that fails ends the command with its error (0x006698A7) and nothing written.
#[test]
fn set_creature_property_0x00669890_pops_object_property_value_kind_and_pushes_nothing() {
    let (mut w, c, _) = set_creature_property_world();
    set_creature_property(&mut w, c, ATTRIBUTE, 12.0, BASE);
    assert_eq!(property_of(&mut w, c, ATTRIBUTE, BASE), Some(12.0));
    let kind = Value::Int(2);
    for (cells, left) in [
        (
            [kind.clone(), Value::Float(20.0), Value::Int(ATTRIBUTE), Value::Int(7)],
            4,
        ),
        (
            [
                kind.clone(),
                Value::Int(ATTRIBUTE),
                Value::Float(20.0),
                Value::Object(c),
            ],
            3,
        ),
        ([kind, Value::Int(20), Value::Int(ATTRIBUTE), Value::Object(c)], 2),
        (
            [
                Value::Float(2.0),
                Value::Float(20.0),
                Value::Int(ATTRIBUTE),
                Value::Object(c),
            ],
            1,
        ),
    ] {
        assert_pop_failure(&mut w, None, SET_CREATURE_PROPERTY, &cells, left);
        assert_eq!(property_of(&mut w, c, ATTRIBUTE, BASE), Some(12.0));
    }
}

/// SetCreaturesGlobalMaxTimeBeforeDecay(arg) over the int 7: whether the run ended without an error, and the stack
/// it leaves.
fn set_time_before_decay(world: &mut World, arg: Value) -> (bool, Vec<Value>) {
    script_run(
        world,
        None,
        SET_CREATURES_GLOBAL_MAX_TIME_BEFORE_DECAY,
        &[Value::Int(7), arg],
        1,
    )
}

/// 0x00665630 stores the integer unchanged in the global at 0x00C021C4 and pushes
/// nothing. CCModule::WriteToSave (0x005FEC00) writes the same int to field 16499.
#[test]
fn set_creatures_time_before_decay_replaces_the_default_with_any_int() {
    let mut world = World::default();
    assert_eq!(world.deaths().decay.total_ms, 60_000.0);
    for ms in [90_000, 5000, 0, -1, i32::MAX] {
        let answer = set_time_before_decay(&mut world, Value::Int(ms));
        assert_eq!(answer, (true, vec![Value::Int(7)]), "{ms}");
        assert_eq!(world.deaths().decay.total_ms, f64::from(ms));
        assert_eq!(world.deaths().decay.saved_total(), ms);
    }
}

/// DefineModuleStruct (0x00602EF0) includes SavegameCreatureTimeBeforeDecay as a signed
/// integer. WriteToSave (0x005FEC00) writes it unconditionally, even on the first save.
#[test]
fn a_new_campaign_saves_the_default_decay_time() {
    let world = World::default();
    assert_eq!(world.deaths().decay.saved_total(), 60_000);
}

/// 0x0066564A: when StackPopInteger (0x00A2F3C0) fails, the command fails (0xFFFFFD81, 0x0066564C) and the global
/// is left as it was.
#[test]
fn set_creatures_time_before_decay_0x00665630_fails_without_an_int_and_keeps_the_global() {
    let mut world = World::default();
    set_time_before_decay(&mut world, Value::Int(30_000));
    for arg in [text("90000"), Value::Float(1.0)] {
        assert!(!set_time_before_decay(&mut world, arg).0);
        assert_eq!(world.deaths().decay.total_ms, 30_000.0);
    }
}
