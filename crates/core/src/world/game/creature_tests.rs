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

/// A world whose property rows are 1 an attribute, 2 a simple one, 7 a depletable, 9 a derived one and 2000 a
/// party-wide simple one, with a creature and a placeable in it.
fn world_with_property_rows() -> (World, u32, u32) {
    use crate::world::properties::definitions::{Row, Rows};
    use crate::world::properties::property::Kind;
    let (mut w, area) = world();
    let row = |kind| Row {
        kind,
        min: 0.0,
        max: 100.0,
        link: 0,
        regen: 0,
        regen_combat: 0,
    };
    let rows: Rows = [
        (1, row(Kind::Attribute)),
        (2, row(Kind::Simple)),
        (crate::game::combat::HEALTH, row(Kind::Depletable)),
        (9, row(Kind::Derived)),
        (PARTY_FIRST, row(Kind::Simple)),
    ]
    .into_iter()
    .collect();
    w.set_property_rows(rows);
    let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
    let placeable = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(2.0, 0.0, 0.0));
    (w, c, placeable)
}

fn get_property_type(w: &mut World, o: u32, property: i32) -> Vec<Value> {
    let hero = w.hero();
    call(
        w,
        hero,
        GET_CREATURE_PROPERTY_TYPE,
        &[Value::Object(o), Value::Int(property)],
    )
}

/// `ScriptCommand::GETCREATUREPROPERTYTYPE` (0x0066D120): the object is popped first (0x0066D12D), then the
/// property (0x0066D14C), and one integer is pushed (0x0066D19E). A creature's property answers its class from
/// `ForScript_GetCreaturePropertyType` (0x0066C770, called at 0x0066D18F): attribute 1, simple 2, depletable 3,
/// derived 4.
#[test]
fn get_creature_property_type_0x0066d120_answers_the_class_of_a_creatures_property() {
    use crate::world::properties::property::Kind;
    let (mut w, c, _) = world_with_property_rows();
    for (property, kind) in [
        (1, Kind::Attribute),
        (2, Kind::Simple),
        (crate::game::combat::HEALTH, Kind::Depletable),
        (9, Kind::Derived),
    ] {
        assert_eq!(
            get_property_type(&mut w, c, property),
            [Value::Int(kind.script_number())],
            "{property}"
        );
    }
}

/// 0x0066D120: anything `GetCreatureById` (0x005D58C0) finds no creature for pushes 0 (`XOR EDI,EDI` at 0x0066D165,
/// the `JZ` at 0x0066D169), a property the rows hold too.
#[test]
fn get_creature_property_type_0x0066d120_answers_0_for_anything_not_a_creature() {
    let (mut w, _, placeable) = world_with_property_rows();
    assert_eq!(get_property_type(&mut w, placeable, 1), [Value::Int(0)]);
    assert_eq!(get_property_type(&mut w, OBJECT_INVALID, 1), [Value::Int(0)]);
}

/// 0x0066D120: an id the sets hold no property for answers 0x0066C770's 0, a negative one too.
#[test]
fn get_creature_property_type_0x0066d120_answers_0_for_a_property_the_creature_has_not() {
    let (mut w, c, _) = world_with_property_rows();
    for property in [3, 1500, PARTY_FIRST + 1, -1] {
        assert_eq!(get_property_type(&mut w, c, property), [Value::Int(0)], "{property}");
    }
}

/// 0x0066D120 over 0x0066C808: a party id (2000 and up) answers the party-wide property's class whichever creature
/// asks.
#[test]
fn get_creature_property_type_0x0066d120_answers_a_party_propertys_class_for_any_creature() {
    use crate::world::properties::property::Kind;
    let (mut w, c, _) = world_with_property_rows();
    let hero = w.hero();
    for o in [c, hero] {
        assert_eq!(
            get_property_type(&mut w, o, PARTY_FIRST),
            [Value::Int(Kind::Simple.script_number())]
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

/// GetCreatureProperty 0x0066D0E0 over `ScriptBackend::GetCreatureProperty` (0x0066CF60): the object is popped
/// first (0x0066CF6E), then the property (0x0066CF8C), then the value kind (0x0066CFA8), and one float is pushed
/// (0x0066D105) over the cell beneath; the kind picks the getter by the jump table at 0x0066CFEF.
#[test]
fn get_creature_property_0x0066cf60_answers_by_the_kind() {
    use crate::game::combat::HEALTH;
    let (mut w, _, c) = creature_with_properties();
    let rows = [
        // Kind 1 answers `CreatureProperties::GetTotal` (0x006435C0, the case at 0x0066CFF6): base and modifier.
        (1, TOTAL, 13.0),
        // Kind 2 answers `CreatureProperties::GetBase` (0x006436B0, the case at 0x0066D01C): property 1's base, not
        // property 2's total.
        (1, BASE, 10.0),
        // Kind 3 answers `CreatureProperties::GetCurrent` (0x006437A0, the case at 0x0066D042).
        (HEALTH, CURRENT, 25.0),
        // Kind 4 answers `CreatureProperties::GetModifier` (0x00643890, the case at 0x0066D068).
        (1, MODIFIER, 3.0),
    ];
    for (property, kind, value) in rows {
        assert_eq!(
            get_property(&mut w, c, property, kind),
            [Value::Int(7), Value::Float(value)],
            "{kind:?}"
        );
    }
}

/// The helper's jump table (0x0066CFEF) over a depletable with a modifier: 1 the total (0x006435C0) is the base and
/// the modifier, 2 the base (0x006436B0), 3 the current (0x006437A0), 4 the modifier (0x00643890).
#[test]
fn get_creature_property_0x0066d0e0_answers_total_base_current_modifier_by_type() {
    use crate::game::combat::HEALTH;
    let (mut w, c, _) = set_creature_property_world();
    let props = w.properties_mut(c).unwrap();
    props.store(HEALTH, MODIFIER, 6.0);
    props.store(HEALTH, CURRENT, 20.0);
    let rows = [(TOTAL, 56.0), (BASE, 50.0), (CURRENT, 20.0), (MODIFIER, 6.0)];
    for (kind, value) in rows {
        assert_eq!(
            get_property(&mut w, c, HEALTH, kind),
            [Value::Int(7), Value::Float(value)],
            "{kind:?}"
        );
    }
}

/// 0x0066CF60: the getters' party split (an id of 2000 and up, GetTotal's `CMP EDI,0x7d0` at 0x00643606) reads the
/// one party-wide set, whichever creature is asked.
#[test]
fn get_creature_property_0x0066cf60_reads_a_party_id_from_the_party_set() {
    let (mut w, _, c) = creature_with_properties();
    w.store_property(c, PARTY_FIRST, BASE, 5.0);
    assert_eq!(
        get_property(&mut w, c, PARTY_FIRST, TOTAL),
        [Value::Int(7), Value::Float(5.0)]
    );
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

/// GetAppearanceType 0x0065D6D0 pops one object (0x0065D6E0) and pushes one int (0x0065D74B): the cell beneath
/// stays. 0x0065D740: a creature's appearance row, read as 16 bits zero-extended (MOVZX of +0x58).
#[test]
fn get_appearance_type_0x0065d6d0_answers_a_creatures_row_in_sixteen_bits() {
    assert_eq!(appearance_type(ObjectType::Creature, 0), Value::Int(0));
    assert_eq!(appearance_type(ObjectType::Creature, 12), Value::Int(12));
    assert_eq!(appearance_type(ObjectType::Creature, 0x8000), Value::Int(0x8000));
    assert_eq!(appearance_type(ObjectType::Creature, 0xFFFF), Value::Int(0xFFFF));
    assert_eq!(appearance_type(ObjectType::Creature, 0x1_0005), Value::Int(5));
}

/// 0x0065D722: a placeable's placeable_types row, read as 16 bits zero-extended (MOVZX of +0x4F0).
#[test]
fn get_appearance_type_0x0065d6d0_answers_a_placeables_row_in_sixteen_bits() {
    assert_eq!(appearance_type(ObjectType::Placeable, 40), Value::Int(40));
    assert_eq!(appearance_type(ObjectType::Placeable, 0xFFFF), Value::Int(0xFFFF));
    assert_eq!(appearance_type(ObjectType::Placeable, 0x2_0007), Value::Int(7));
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
        let (run, stack) = appearance_type_of(&mut world, cell.clone());
        assert!(!run, "{cell:?}");
        assert!(!stack.contains(&Value::Int(-1)), "{cell:?}: {stack:?}");
    }
}

/// A world holding a creature and a placeable, each with a gore of 0.25, and a script that pushes the int 7, then
/// the cells `args(creature, placeable)` gives (the last pushed is the first popped), then calls
/// SetCreatureGoreLevel: whether the run ended without an error, the stack it leaves, and the creature's and the
/// placeable's gore after.
fn set_creature_gore_level(args: impl Fn(u32, u32) -> [Value; 2]) -> (bool, Vec<Value>, f32, f32) {
    let mut world = World::default();
    let area = world.module();
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    world.model_state_mut(c).unwrap().gore = 0.25;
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

/// The creature's gore after SetCreatureGoreLevel(creature, gore), as a script calls it: the gore pushed first.
fn creature_gore_after(gore: f32) -> f32 {
    let (run, _, c, _) = set_creature_gore_level(|c, _| [Value::Float(gore), Value::Object(c)]);
    assert!(run, "gore {gore}");
    c
}

/// SetCreatureGoreLevel 0x0065D650 pops the object (0x0065D65D), then the float (0x0065D67C), and pushes nothing:
/// the cell beneath is all that is left.
#[test]
fn set_creature_gore_level_0x0065d650_pops_the_object_then_the_float_and_pushes_nothing() {
    let (run, stack, c, _) = set_creature_gore_level(|c, _| [Value::Float(0.5), Value::Object(c)]);
    assert!(run);
    assert_eq!(stack, [Value::Int(7)]);
    assert_eq!(c, 0.5);
    // The object is the top cell: with the float on top the object pop fails.
    let (run, _, c, _) = set_creature_gore_level(|c, _| [Value::Object(c), Value::Float(0.5)]);
    assert!(!run);
    assert_eq!(c, 0.25);
}

/// 0x0065D6AD, `CAppearance::SetGore` 0x00747C40: the level is kept within 0 and 1; a value between is kept as
/// given. 0x00747C4D: SetGore's compare with 1.0 is unordered for a NaN, and the jump it takes stores the 1.0
/// (0x00747C57).
#[test]
fn set_creature_gore_level_0x0065d650_keeps_a_creatures_gore_within_zero_and_one() {
    for (given, kept) in [
        (0.0, 0.0),
        (0.5, 0.5),
        (0.75, 0.75),
        (1.0, 1.0),
        (2.5, 1.0),
        (f32::INFINITY, 1.0),
        (-0.5, 0.0),
        (f32::NEG_INFINITY, 0.0),
        (f32::NAN, 1.0),
    ] {
        assert_eq!(creature_gore_after(given), kept, "{given}");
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
        assert_eq!((c, p), (0.25, 0.25));
    }
}

/// 0x0065D664 and 0x0065D683: a pop that fails (the object no object, or the gore no float) fails the command
/// (0xFFFFFD81) and no gore is set.
#[test]
fn set_creature_gore_level_0x0065d650_sets_nothing_where_a_pop_fails() {
    let (run, _, c, _) = set_creature_gore_level(|_, _| [Value::Float(1.0), Value::Int(1)]);
    assert!(!run);
    assert_eq!(c, 0.25);
    let (run, _, c, _) = set_creature_gore_level(|c, _| [Value::Int(1), Value::Object(c)]);
    assert!(!run);
    assert_eq!(c, 0.25);
}

/// Fixture: an attribute property, neither health nor mana or stamina.
const ATTRIBUTE: i32 = 1;

/// A world whose property rows hold `ATTRIBUTE` as an attribute and health as a depletable, each 0 to 999; a
/// creature in it at health 50 of 50 and a placeable holding the same health; and the creature's attribute at base
/// 10.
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

/// 0x0066992B's jump table, cases 1 and 2 (0x00669932): TOTAL and BASE each set the base by `SetBase` 0x0071B230.
#[test]
fn set_creature_property_0x00669890_sets_the_base_for_total_and_base() {
    let (mut w, c, _) = set_creature_property_world();
    set_creature_property(&mut w, c, ATTRIBUTE, 12.0, TOTAL);
    assert_eq!(property_of(&mut w, c, ATTRIBUTE, BASE), Some(12.0));
    set_creature_property(&mut w, c, ATTRIBUTE, 15.0, BASE);
    assert_eq!(property_of(&mut w, c, ATTRIBUTE, BASE), Some(15.0));
}

/// Case 3 (0x00669958, `SetCurrent` 0x0071B320): a depletable's current is set, within its total.
#[test]
fn set_creature_property_0x00669890_sets_a_depletables_current_within_its_total() {
    use crate::game::combat::HEALTH;
    let (mut w, c, _) = set_creature_property_world();
    set_creature_property(&mut w, c, HEALTH, 20.0, CURRENT);
    assert_eq!(property_of(&mut w, c, HEALTH, CURRENT), Some(20.0));
    set_creature_property(&mut w, c, HEALTH, 80.0, CURRENT);
    assert_eq!(property_of(&mut w, c, HEALTH, CURRENT), Some(50.0));
}

/// Case 4 (0x0066997E, `SetModifier` 0x0071B280): the modifier is set, the base kept.
#[test]
fn set_creature_property_0x00669890_sets_the_modifier() {
    let (mut w, c, _) = set_creature_property_world();
    set_creature_property(&mut w, c, ATTRIBUTE, 5.0, MODIFIER);
    assert_eq!(property_of(&mut w, c, ATTRIBUTE, MODIFIER), Some(5.0));
    assert_eq!(property_of(&mut w, c, ATTRIBUTE, BASE), Some(10.0));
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
    let kind = Value::Int(BASE.number());
    for cells in [
        // The value and the property swapped: the int pop meets a float.
        [kind, Value::Int(ATTRIBUTE), Value::Float(20.0), Value::Object(c)],
        // The kind no int.
        [
            Value::Float(2.0),
            Value::Float(20.0),
            Value::Int(ATTRIBUTE),
            Value::Object(c),
        ],
    ] {
        assert!(!run_set_creature_property(&mut w, cells).0);
    }
    assert_eq!(property_of(&mut w, c, ATTRIBUTE, BASE), Some(12.0));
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

/// 0x00665662: the popped int is stored as the global time before decay ([0x00C021C4]), in milliseconds as given;
/// the handler returns 0 (0x00665668) and pushes nothing, the cell beneath left where it was.
#[test]
fn set_creatures_time_before_decay_0x00665630_stores_the_int_and_pushes_nothing() {
    let mut world = World::default();
    let answer = set_time_before_decay(&mut world, Value::Int(90_000));
    assert_eq!(answer, (true, vec![Value::Int(7)]));
    assert_eq!(world.deaths().decay.total_ms, 90_000.0);
}

/// The store replaces the 60000 ms default ([`crate::game::combat::decay::TOTAL_MS`]) that the decay reads, and any
/// int is stored as given (no clamp between 0x0066565F and 0x00665662): 0 and a negative included; a later call
/// replaces it.
#[test]
fn set_creatures_time_before_decay_0x00665630_replaces_the_default_with_any_int() {
    let mut world = World::default();
    assert_eq!(world.deaths().decay.total_ms, crate::game::combat::decay::TOTAL_MS);
    assert_eq!(world.deaths().decay.saved_total(false), None);
    set_time_before_decay(&mut world, Value::Int(5000));
    assert_eq!(world.deaths().decay.total_ms, 5000.0);
    // The save keeps the time once a script changed the default (SavegameCreatureTimeBeforeDecay).
    assert_eq!(world.deaths().decay.saved_total(false), Some(5000));
    for ms in [0, -1, i32::MAX] {
        set_time_before_decay(&mut world, Value::Int(ms));
        assert_eq!(world.deaths().decay.total_ms, f64::from(ms));
    }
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
