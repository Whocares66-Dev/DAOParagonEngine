//! Contracts of script commands, through the script machine's public entry point and core's `Data` trait.

use paragon_core::{Data, Functions, Machine, Op, Script, Value, World};
use std::sync::Arc;

/// A host whose DragonAge.ini holds a few entries of every kind ReadIniEntry meets.
struct Ini;

impl Data for Ini {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn ini_value(&self, section: &str, key: &str) -> Option<String> {
        match (section, key) {
            ("GameOptions", "Locale") => Some("en".into()),
            ("GameOptions", "Edge254") => Some("x".repeat(254)),
            ("GameOptions", "Edge255") => Some("x".repeat(255)),
            ("GameOptions", "Edge253") => Some("x".repeat(253)),
            ("GameOptions", "Unset") => Some("(UNASSIGNED)".into()),
            ("OnlineOptions", _) => Some("secret".into()),
            _ => None,
        }
    }
}

fn text(t: &str) -> Value {
    Value::String(Arc::from(t))
}

/// Runs script command 809 (ReadIniEntry) over each (heading, label) and returns the answers.
fn read_ini_entry(entries: &[(&str, &str)]) -> Vec<Value> {
    let mut world = World::default();
    let mut ops = Vec::new();
    for (heading, label) in entries {
        ops.extend([
            Op::Const(text(label)),
            Op::Const(text(heading)),
            Op::Action { command: 809, args: 2 },
        ]);
    }
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    let mut functions = Functions::new(&mut world);
    functions.data = Some(&Ini);
    machine.run(&script, &mut functions).unwrap();
    machine.stack().to_vec()
}

/// `ReadIniEntry` (script command 809, 0x00674E90): the "OnlineOptions" heading answers "Access Denied" whatever the file
/// holds (0x00674FAB); a value of 0xFE or 0xFF units (0x004E1C66, 0x004E1C6E) or "(UNASSIGNED)" (0x004E1C8B) answers "";
/// any other entry, a missing one excepted (also ""), answers the file's value.
#[test]
fn read_ini_entry_0x00674e90_hides_online_options_and_blanks_unusable_values() {
    assert_eq!(
        read_ini_entry(&[
            ("OnlineOptions", "Anything"),
            ("GameOptions", "Edge254"),
            ("GameOptions", "Edge255"),
            ("GameOptions", "Unset"),
            ("GameOptions", "Edge253"),
            ("GameOptions", "Locale"),
            ("GameOptions", "Missing"),
        ]),
        [
            text("Access Denied"),
            text(""),
            text(""),
            text(""),
            text(&"x".repeat(253)),
            text("en"),
            text(""),
        ]
    );
}
