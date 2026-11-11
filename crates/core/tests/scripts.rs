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

/// A host that says every object's locals are declared before a script runs (as the exe's template loader does).
struct Declared;

impl Data for Declared {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn locals_declared_first(&self) -> bool {
        true
    }
}

/// `ForScript_SetLocalFloat` (0x00703DF0) and `ForScript_SetLocalString` (0x00703E30) ask for no creation (create 0, 0x00703E03,
/// 0x00703E46): a name the object's table declares takes the value, an undeclared name is left alone.
#[test]
fn set_local_0x00703df0_and_0x00703e30_store_only_a_declared_name() {
    let mut world = World::default();
    let hero = world.hero();
    world
        .get_mut(hero)
        .unwrap()
        .locals
        .floats
        .insert("DECLARED".into(), 0.0);
    world
        .get_mut(hero)
        .unwrap()
        .locals
        .strings
        .insert("DECLARED".into(), String::new());
    let o = |h| Value::Object(h);
    let ops = vec![
        Op::Const(Value::Float(2.5)),
        Op::Const(text("DECLARED")),
        Op::Const(o(hero)),
        Op::Action { command: 67, args: 3 },
        Op::Const(Value::Float(2.5)),
        Op::Const(text("UNDECLARED")),
        Op::Const(o(hero)),
        Op::Action { command: 67, args: 3 },
        Op::Const(text("x")),
        Op::Const(text("DECLARED")),
        Op::Const(o(hero)),
        Op::Action { command: 70, args: 3 },
        Op::Const(text("x")),
        Op::Const(text("UNDECLARED")),
        Op::Const(o(hero)),
        Op::Action { command: 70, args: 3 },
        Op::Retn,
    ];
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = hero;
    let mut functions = Functions::new(&mut world);
    functions.data = Some(&Declared);
    machine.run(&script, &mut functions).unwrap();
    let locals = &world.get(hero).unwrap().locals;
    assert_eq!(locals.floats.get("DECLARED"), Some(&2.5));
    assert_eq!(locals.strings.get("DECLARED").map(String::as_str), Some("x"));
    assert!(!locals.floats.contains_key("UNDECLARED"));
    assert!(!locals.strings.contains_key("UNDECLARED"));
}

/// A script command run by `caller`: what it leaves on the stack.
fn run_command(world: &mut World, caller: u32, ops: Vec<Op>) -> Vec<Value> {
    let mut ops = ops;
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = caller;
    let mut functions = Functions::new(world);
    machine.run(&script, &mut functions).unwrap();
    machine.stack().to_vec()
}

/// `ForScript_GetLocalLocation` (0x00702FE0): a local location never set is the default `CScriptLocation` (0x007ABD00, called at
/// 0x0070301B), whose empty orientation reads back as the facing -90 (GetFacingFromLocation 0x0065B630), not 0.
#[test]
fn get_local_location_0x00702fe0_gives_the_default_location_for_an_unset_name() {
    let mut world = World::default();
    let hero = world.hero();
    let ops = vec![
        Op::Const(text("NEVER_SET")),
        Op::Const(Value::Object(hero)),
        Op::Action { command: 75, args: 2 },
        Op::Action { command: 463, args: 1 },
    ];
    let stack = run_command(&mut world, hero, ops);
    let [Value::Float(facing)] = stack[..] else {
        panic!("{stack:?}")
    };
    assert!((facing + 90.0).abs() < 1e-3, "{facing}");
}

/// `ForScript_SetAutoLevelUp` (0x00719B10): the gate is the creature's party data (+0x1B4, tested at 0x00719B17), not the
/// party pool: the hero has the data and is no pool member, and a creature with none keeps its 0.
#[test]
fn set_auto_level_up_0x00719b10_needs_party_data_not_pool_membership() {
    let mut world = World::default();
    let hero = world.hero();
    world.interface.quickbars.insert(hero, Default::default());
    let set_and_get = |world: &mut World, o: u32| {
        let ops = vec![
            Op::Const(Value::Int(2)),
            Op::Const(Value::Object(o)),
            Op::Action { command: 385, args: 2 },
            Op::Const(Value::Object(o)),
            Op::Action { command: 384, args: 1 },
        ];
        run_command(world, hero, ops)
    };
    assert_eq!(set_and_get(&mut world, hero), [Value::Int(2)]);
    let other = world.add(
        paragon_core::ObjectType::Creature,
        "c",
        "c",
        world.get(hero).unwrap().area,
        [0.0; 3],
    );
    assert_eq!(set_and_get(&mut world, other), [Value::Int(0)]);
}
