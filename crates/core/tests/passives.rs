//! The passive abilities' properties: `CCCreatureStats::ApplyPassive` (0x0071B600).

mod common;

use paragon_core::script_commands::ADD_ABILITY;
use std::sync::Arc;

use common::{creature, world};
use paragon_core::{Data, Functions, Machine, Op, Script, Value};

/// Passive 30 of the shipped table (Prop1 11, Prop2 0, Prop3 45), given by an ability that has it as its Passive_ID.
struct Passive;

impl Data for Passive {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        match (table, column, row) {
            (1, "Passive_ID", 90_300) => Some(30),
            (1, "AbilityType", _) => Some(1),
            (117, "Prop1", 30) => Some(11),
            (117, "Prop2", 30) => Some(0),
            (117, "Prop3", 30) => Some(45),
            _ => None,
        }
    }
    fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
        match (table, column, row) {
            (117, "Modifier1", 30) => Some(10.0),
            (117, "Modifier3", 30) => Some(7.0),
            _ => None,
        }
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

/// The Prop/Modifier loop leaves at the first Prop that is 0 (0x0071B7DA), so a passive with Prop1 set, Prop2 empty and Prop3 set
/// gives its first property alone.
#[test]
fn apply_passive_0x0071b600_gives_nothing_past_an_empty_prop() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, [0.0; 3]);
    // AddAbility (script command 253) on the creature.
    let ops = vec![
        Op::Const(Value::Int(0)),
        Op::Const(Value::Int(90_300)),
        Op::Const(Value::Object(c)),
        Op::Action {
            command: ADD_ABILITY,
            args: 3,
        },
        Op::Retn,
    ];
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = c;
    let mut f = Functions::new(&mut w);
    f.data = Some(&Passive);
    machine.run(&script, &mut f).unwrap();
    let modifier = |p| paragon_core::property(&w, c, p, 4);
    assert_eq!(modifier(11), 10.0);
    assert_eq!(modifier(45), 0.0);
}
