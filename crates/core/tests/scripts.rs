//! Contracts of script commands, through the script machine's public entry point and core's `Data` trait.

use paragon_core::script_commands::{
    ANGLE_TO_VECTOR, FEET_TO_METERS, GET_AUTO_LEVEL_UP, GET_COMMAND_TYPE, GET_FACING_FROM_LOCATION, GET_LOCAL_COMMAND,
    GET_LOCAL_LOCATION, POW, PRINT_TO_LOG_WINDOW, PROBE, RANDOM, READ_INI_ENTRY, SEND_GAME_EVENT_RUN_DATABASE,
    SET_AUTO_LEVEL_UP, SET_LOCAL_FLOAT, SET_LOCAL_PLAYER, SET_LOCAL_STRING, STRING_TO_FLOAT, VECTOR_TO_STRING,
    YARDS_TO_METERS,
};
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
            Op::Action {
                command: READ_INI_ENTRY,
                args: 2,
            },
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
        Op::Action {
            command: SET_LOCAL_FLOAT,
            args: 3,
        },
        Op::Const(Value::Float(2.5)),
        Op::Const(text("UNDECLARED")),
        Op::Const(o(hero)),
        Op::Action {
            command: SET_LOCAL_FLOAT,
            args: 3,
        },
        Op::Const(text("x")),
        Op::Const(text("DECLARED")),
        Op::Const(o(hero)),
        Op::Action {
            command: SET_LOCAL_STRING,
            args: 3,
        },
        Op::Const(text("x")),
        Op::Const(text("UNDECLARED")),
        Op::Const(o(hero)),
        Op::Action {
            command: SET_LOCAL_STRING,
            args: 3,
        },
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
        Op::Action {
            command: GET_LOCAL_LOCATION,
            args: 2,
        },
        Op::Action {
            command: GET_FACING_FROM_LOCATION,
            args: 1,
        },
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
            Op::Action {
                command: SET_AUTO_LEVEL_UP,
                args: 2,
            },
            Op::Const(Value::Object(o)),
            Op::Action {
                command: GET_AUTO_LEVEL_UP,
                args: 1,
            },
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

/// Runs `command` with `cells` pushed (the last on top) and the count the instruction carries.
fn run_action(command: u16, cells: Vec<Value>, count: u8) -> (Result<(), String>, Vec<Value>, Vec<String>) {
    let mut world = World::default();
    let mut ops: Vec<Op> = cells.into_iter().map(Op::Const).collect();
    ops.push(Op::Action { command, args: count });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    let mut functions = Functions::new(&mut world);
    let result = machine.run(&script, &mut functions).map_err(|e| e.to_string());
    let log = functions.log.clone();
    (result, machine.stack().to_vec(), log)
}

/// `ScriptCommand::PRINTTOLOGWINDOW` (0x0064E370): the second string is popped only with 2 arguments or more (`CMP argcount,2 /
/// JL`, 0x0064E3D6), so a call of one leaves the cell below alone.
#[test]
fn printtologwindow_0x0064e370_pops_the_second_string_only_with_two_arguments() {
    let (result, stack, _) = run_action(PRINT_TO_LOG_WINDOW, vec![Value::Int(7), text("hello")], 1);
    result.unwrap();
    assert_eq!(stack, [Value::Int(7)], "one cell popped");
    let (result, stack, _) = run_action(PRINT_TO_LOG_WINDOW, vec![text("prefix"), text("hello")], 2);
    result.unwrap();
    assert!(stack.is_empty());
    let (result, _, _) = run_action(PRINT_TO_LOG_WINDOW, vec![Value::Int(1), text("hello")], 2);
    assert!(result.is_err(), "a wrong-typed second pop fails (-639)");
}

/// `ScriptCommand::SENDGAMEEVENTTORUNDB` (0x0064E4E0): an int, two objects, two ints and two strings, and a third string only
/// with 8 arguments (`CMP argcount,8 / JL`, 0x0064E64D); each pop's type is checked (0x0064E6E9: a failure is -639).
#[test]
fn sendgameeventtorundb_0x0064e4e0_pops_seven_or_eight_cells_by_type() {
    // The top of the stack is the last cell: the first pop is the int.
    let seven = vec![
        text("b"),
        text("a"),
        Value::Int(1),
        Value::Int(2),
        Value::Object(3),
        Value::Object(4),
        Value::Int(5),
    ];
    let mut below = vec![Value::Int(99)];
    below.extend(seven.clone());
    let (result, stack, _) = run_action(SEND_GAME_EVENT_RUN_DATABASE, below, 7);
    result.unwrap();
    assert_eq!(stack, [Value::Int(99)], "seven popped, the cell below kept");
    let mut eight = vec![Value::Int(99), text("c")];
    eight.extend(seven.clone());
    let (result, stack, _) = run_action(SEND_GAME_EVENT_RUN_DATABASE, eight, 8);
    result.unwrap();
    assert_eq!(stack, [Value::Int(99)]);
    let mut wrong = seven;
    wrong[6] = text("not an int");
    let (result, _, _) = run_action(SEND_GAME_EVENT_RUN_DATABASE, wrong, 7);
    assert!(result.is_err());
}

/// `ScriptCommand::PROBE` (0x0064E8B0): pops a string and a float and writes nothing, the log included.
#[test]
fn probe_0x0064e8b0_pops_and_logs_nothing() {
    let (result, stack, log) = run_action(PROBE, vec![Value::Float(1.5), text("x")], 2);
    result.unwrap();
    assert!(stack.is_empty());
    assert!(log.is_empty(), "no log line (0x0064E8F0)");
}

/// `ScriptCommand::RANDOM` (0x0064EAB0): n = 0 draws nothing; a negative n divides the next word by 2^32 - |n| unsigned
/// (0x0064EAEA) and negates the remainder (0x0064EAF2), the draw consumed.
#[test]
fn random_0x0064eab0_negative_n_draws_and_negates() {
    let mut world = World::default();
    let mut twin = world.random;
    let word = twin.next_word();
    let ops = vec![
        Op::Const(Value::Int(-10)),
        Op::Action {
            command: RANDOM,
            args: 1,
        },
        Op::Retn,
    ];
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.run(&script, &mut Functions::new(&mut world)).unwrap();
    let expected = ((word % (-10i32 as u32)) as i32).wrapping_neg();
    assert_eq!(machine.stack(), [Value::Int(expected)]);
    assert_eq!(world.random.next_word(), twin.next_word(), "exactly one word was drawn");
    let (_, stack, _) = run_action(RANDOM, vec![Value::Int(0)], 1);
    assert_eq!(stack, [Value::Int(0)]);
}

fn float_of(command: u16, cells: Vec<Value>, count: u8) -> f32 {
    let (result, stack, _) = run_action(command, cells, count);
    result.unwrap();
    match stack.as_slice() {
        [Value::Float(f)] => *f,
        other => panic!("{other:?}"),
    }
}

/// `ScriptCommand::POW` (0x0064EF00): a zero base and an exponent that is not >= 0 (a NaN too: `FCOM`/`TEST AH,1` at
/// 0x0064EF4D counts unordered as less) answer 0.0.
#[test]
fn pow_0x0064ef00_zero_base_with_a_nan_exponent_is_zero() {
    // The base is popped first, so it is pushed last.
    assert_eq!(float_of(POW, vec![Value::Float(f32::NAN), Value::Float(0.0)], 2), 0.0);
    assert_eq!(float_of(POW, vec![Value::Float(-1.0), Value::Float(0.0)], 2), 0.0);
    assert_eq!(float_of(POW, vec![Value::Float(3.0), Value::Float(2.0)], 2), 8.0);
}

/// `ScriptCommand::FEETTOMETERS` (0x0064FD70) and `YARDSTOMETERS` (0x0064FDD0) multiply in double (`FMUL qword ptr`) and round
/// once to a float.
#[test]
fn feettometers_0x0064fd70_and_yardstometers_0x0064fdd0_round_the_double_product_once() {
    for x in [1.0f32, 3.3, 7.77, 12345.678, 0.1, 1e-3, 99.99] {
        assert_eq!(
            float_of(FEET_TO_METERS, vec![Value::Float(x)], 1),
            (f64::from(x) * 0.3048) as f32
        );
        assert_eq!(
            float_of(YARDS_TO_METERS, vec![Value::Float(x)], 1),
            (f64::from(x) * 0.9114) as f32
        );
    }
}

/// `ScriptCommand::ANGLETOVECTOR` (0x0064F260): the angle times the exe's pi/180 is stored to a float (0x0064F2B4) before it
/// is sin/cos'd.
#[test]
fn angletovector_0x0064f260_rounds_the_angle_to_a_float_first() {
    for degrees in [10.0f32, 33.3, 91.7, 359.9, -12.5] {
        let (result, stack, _) = run_action(ANGLE_TO_VECTOR, vec![Value::Float(degrees)], 1);
        result.unwrap();
        let a = f64::from((-f64::from(degrees) * f64::from_bits(0x3F91_DF45_C000_0000)) as f32);
        assert_eq!(
            stack,
            [
                Value::Float(a.sin() as f32),
                Value::Float(a.cos() as f32),
                Value::Float(0.0)
            ]
        );
    }
}

/// `ScriptCommand::STRINGTOFLOAT` (0x0064F7C0): the CRT reads `D` and `d` as exponent letters (0x0064F82B) as it does `E`.
#[test]
fn stringtofloat_0x0064f7c0_reads_d_as_an_exponent() {
    assert_eq!(float_of(STRING_TO_FLOAT, vec![text("1d2")], 1), 100.0);
    assert_eq!(float_of(STRING_TO_FLOAT, vec![text("1.5D-1")], 1), 0.15);
    assert_eq!(float_of(STRING_TO_FLOAT, vec![text("1e2")], 1), 100.0);
    assert_eq!(
        float_of(STRING_TO_FLOAT, vec![text("1d")], 1),
        1.0,
        "no digits after the letter: it is junk"
    );
}

/// `ScriptCommand::VECTORTOSTRING` (0x0064F9D0): "%f %f %f" of the CRT, a tie rounded away from zero (Rust's rounds to even)
/// and a value that is not finite in the CRT's words.
#[test]
fn vectortostring_0x0064f9d0_formats_as_the_crt_does() {
    let s = |v: [f32; 3]| {
        let (result, stack, _) = run_action(VECTOR_TO_STRING, v.iter().map(|&f| Value::Float(f)).collect(), 1);
        result.unwrap();
        match stack.as_slice() {
            [Value::String(s)] => s.to_string(),
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(
        s([0.0078125, 1.0, -2.5]),
        "0.007813 1.000000 -2.500000",
        "the tie at 0.0078125 goes up"
    );
    assert_eq!(s([0.0234375, 0.5, 123_456.79]), "0.023438 0.500000 123456.789063");
    assert_eq!(
        s([f32::INFINITY, f32::NEG_INFINITY, 0.0]),
        "1.#INF00 -1.#INF00 0.000000"
    );
    assert_eq!(
        s([f32::from_bits(0xFFC0_0000), f32::NAN, -0.0]),
        "-1.#IND00 1.#QNAN0 -0.000000"
    );
}

/// `CVirtualMachine::RunScript` (0x00A31E70) answers 0 for a run that leaves the stack other than as it began or with one
/// cell more (the compares at 0x00A3201B and 0x00A32061, the answer 0 at 0x00A32075): a script returning a value or nothing is
/// run, one leaving two cells is not.
#[test]
fn run_script_0x00a31e70_counts_only_a_balanced_leaving_as_run() {
    let left = |cells: i32| {
        let mut ops: Vec<Op> = (0..cells).map(|i| Op::Const(Value::Int(i))).collect();
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine
            .run(&script, &mut Functions::new(&mut World::default()))
            .unwrap();
        machine.left_balanced()
    };
    assert!(left(0), "void main");
    assert!(left(1), "a returned value");
    assert!(!left(2), "an unbalanced stack");
}

/// `GetLocalCommand` (0x00657500) pushes the null command (0x00657620, the pointer 0) for a variable never set: a command of
/// type 0, as `GetCommandType` reads a null one. A command set on the object comes back as it was.
#[test]
fn get_local_command_0x00657500_gives_the_null_command_for_an_unset_name() {
    let mut w = World::default();
    let hero = w.hero();
    let get = |w: &mut World| {
        let ops = vec![
            Op::Const(text("never")),
            Op::Const(Value::Object(hero)),
            Op::Action {
                command: GET_LOCAL_COMMAND,
                args: 2,
            },
            Op::Action {
                command: GET_COMMAND_TYPE,
                args: 1,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = hero;
        machine.run(&script, &mut Functions::new(w)).unwrap();
        machine.stack().to_vec()
    };
    assert_eq!(get(&mut w), [Value::Int(0)]);
}

/// `SetLocalPlayer` (0x00657070) leaves an object whose class has no variable table (the party, 0x00657166: slot 0x18 is
/// `Stub::ReturnZero`) as it was, even where the name is declared; a creature's declared name takes the value (0x006571A9,
/// create 0).
#[test]
fn set_local_player_0x00657070_writes_only_where_the_class_has_a_table() {
    use paragon_core::{Engine, ObjectType};
    let mut w = World::default();
    let hero = w.hero();
    let party = w.add(ObjectType::Party, "p", "p", w.module(), [0.0; 3]);
    let before = Value::Engine(Engine { kind: 0x15, id: 0 });
    let given = Value::Engine(Engine { kind: 0x15, id: 9 });
    for o in [hero, party] {
        w.get_mut(o).unwrap().locals.players.insert("P".into(), before.clone());
        let ops = vec![
            Op::Const(given.clone()),
            Op::Const(text("P")),
            Op::Const(Value::Object(o)),
            Op::Action {
                command: SET_LOCAL_PLAYER,
                args: 3,
            },
            Op::Const(given.clone()),
            Op::Const(text("UNDECLARED")),
            Op::Const(Value::Object(o)),
            Op::Action {
                command: SET_LOCAL_PLAYER,
                args: 3,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = hero;
        let mut functions = Functions::new(&mut w);
        functions.data = Some(&Declared);
        machine.run(&script, &mut functions).unwrap();
    }
    assert_eq!(w.get(hero).unwrap().locals.players.get("P"), Some(&given));
    assert_eq!(w.get(party).unwrap().locals.players.get("P"), Some(&before));
    assert!(!w.get(hero).unwrap().locals.players.contains_key("UNDECLARED"));
}
