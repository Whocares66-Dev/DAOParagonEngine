//! Every script command Paragon implements, called through the VM's host with arguments built from the types
//! script.ldf declares, on a fresh World: no "<type> wanted, <other> found", the stack down by exactly the declared
//! arguments, and what is pushed back the declared return (nothing for void, one value of the kind otherwise; a
//! vector three floats). The original compiler typed every push from script.ldf, so a handler that pops another type
//! than the file declares (LoadCutscene's cut popped as a string where the exe pops a resource, 0x0066D2A3) or returns
//! early with the stack unbalanced fails here, not in a script's run. What cannot be tested is printed, by count and
//! name (`-- --nocapture`). Skipped where there is no install (PARAGON_GAME names another).

use daolib_sys::{Index, LdfFunction, ldf_functions};
use paragon_core::scripting::functions::Functions;
use paragon_core::scripting::functions::arity_of;
use paragon_core::scripting::machine::Host;
use paragon_core::scripting::machine::Machine;
use paragon_core::scripting::value::Engine;
use paragon_core::scripting::value::Value;
use paragon_core::world::World;
use paragon_core::world::state::object::ObjectType;
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;

fn game() -> Option<PathBuf> {
    let path = std::env::var("PARAGON_GAME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"));
    path.join("bin_ship").exists().then_some(path)
}

/// What a declared type is on the stack: the cells it takes and the cell its handler must pop or push.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Declared {
    Int,
    Float,
    String,
    Object,
    Vector,
    Resource,
    /// An engine structure by its type byte: 0x10 event, 0x11 location, 0x12 command, 0x13 effect, 0x14 itemproperty,
    /// 0x15 player (script.ldf's six, DAOLib dev/NCS.md). Built as `RSADD` reserves one: the null handle (id 0).
    Engine(u8),
    /// An array by its tag (0x40 int, 0x41 float, 0x42 string, 0x43 object, 0x44 resource, 0x50 + n engine structure n),
    /// built empty as `NewArray` (0x00A2F140) makes one.
    Array(u8),
    /// script.ldf's `any` (ToString, GetArraySize): tried as an int, then as an empty int array.
    Any,
}

/// The tag of the array of a declared element type.
fn array_tag(element: &str) -> Option<u8> {
    Some(match element {
        "int" => 0x40,
        "float" => 0x41,
        "string" => 0x42,
        "object" => 0x43,
        "resource" => 0x44,
        other => 0x40 + engine_kind(other)?,
    })
}

fn engine_kind(name: &str) -> Option<u8> {
    Some(match name {
        "event" => 0x10,
        "location" => 0x11,
        "command" => 0x12,
        "effect" => 0x13,
        "itemproperty" => 0x14,
        "player" => 0x15,
        _ => return None,
    })
}

impl Declared {
    /// A declaration is "type name" or "type name = default", the type possibly "object[]" or "int []": the type is
    /// all before the name.
    fn type_of(declaration: &str) -> String {
        let head = declaration.split(" = ").next().unwrap_or(declaration).trim();
        let type_end = head.rfind(char::is_whitespace).unwrap_or(head.len());
        head[..type_end].split_whitespace().collect()
    }

    fn of(declaration: &str) -> Option<Self> {
        let name = Self::type_of(declaration);
        if let Some(element) = name.strip_suffix("[]") {
            return array_tag(element).map(Self::Array);
        }
        Some(match name.as_str() {
            "int" => Self::Int,
            "float" => Self::Float,
            "string" => Self::String,
            "object" => Self::Object,
            "vector" => Self::Vector,
            "resource" => Self::Resource,
            "any" => Self::Any,
            other => Self::Engine(engine_kind(other)?),
        })
    }

    fn cells(self) -> usize {
        if self == Self::Vector { 3 } else { 1 }
    }

    /// The cells of an argument of this type. `valid`: a creature and non-zero values, else the invalid object, zeros
    /// and empty strings (a handler's early return on an unusable argument must still leave the stack balanced).
    /// `any` is what an `any` parameter is tried as.
    fn argument(self, valid: bool, creature: u32, any: Self) -> Vec<Value> {
        let text = if valid { "a" } else { "" };
        match self {
            Self::Int => vec![Value::Int(i32::from(valid))],
            Self::Float => vec![Value::Float(if valid { 1.0 } else { 0.0 })],
            Self::String => vec![Value::String(text.into())],
            Self::Object => vec![Value::Object(if valid {
                creature
            } else {
                paragon_core::scripting::value::OBJECT_INVALID
            })],
            Self::Vector => vec![Value::Float(0.0); 3],
            Self::Resource => vec![Value::Resource(text.into())],
            Self::Engine(kind) => vec![Value::Engine(Engine { kind, id: 0 })],
            Self::Array(tag) => vec![Value::array(tag, Vec::new())],
            Self::Any => any.argument(valid, creature, any),
        }
    }

    fn is(self, cells: &[Value]) -> bool {
        match (self, cells) {
            (Self::Int, [Value::Int(_)])
            | (Self::Float, [Value::Float(_)])
            | (Self::String, [Value::String(_)])
            | (Self::Object, [Value::Object(_)])
            | (Self::Resource, [Value::Resource(_)]) => true,
            (Self::Vector, [Value::Float(_), Value::Float(_), Value::Float(_)]) => true,
            (Self::Engine(k), [Value::Engine(e)]) => e.kind == k,
            (Self::Array(t), [Value::Array(a, _)]) => *a == t,
            _ => false,
        }
    }
}

/// Handlers the exe itself leaves not as script.ldf declares. The compiler typed the call sites from script.ldf, the
/// exe's handler pops what it pops, so Paragon keeps the exe's: each is read in the handler's decompile, and a
/// mismatch here is not a bug of the port. A listed command that no longer mismatches fails the test (stale).
const EXE_QUIRKS: &[(i32, &str)] = &[
    (
        8,
        "Deprecated_ExecuteScript 0x00653DE0 pops rScript with StackPopString (CALL 0x00A2F4C0 at 0x00653E2A), not a resource",
    ),
    (
        191,
        "SetItemAbilityId 0x0065E330 pops the item and nAbilityId; nPower stays on the stack (items.md)",
    ),
    (
        449,
        "SetStoreMoney is registered with GetStoreMoney's handler 0x0065A980: pops the store, pushes the money, nMoney stays (stores.md)",
    ),
];

fn kind_of(v: &Value) -> &'static str {
    match v {
        Value::Int(_) => "int",
        Value::Float(_) => "float",
        Value::String(_) => "string",
        Value::Object(_) => "object",
        Value::Engine(_) => "engine",
        Value::Resource(_) => "resource",
        Value::Array(..) => "array",
    }
}

fn cells_of(values: &[Value]) -> String {
    format!(
        "{} cells [{}]",
        values.len(),
        values.iter().map(kind_of).collect::<Vec<_>>().join(" ")
    )
}

enum Outcome {
    Fine,
    /// A mismatch, as the line says it.
    Wrong(String),
    /// The command failed for a reason that is not a type: the stack is not measurable.
    Failed(String),
}

fn is_type_error(error: &str) -> bool {
    error.contains(" wanted, ") && error.contains(" found")
}

fn run(f: &LdfFunction, params: &[Declared], ret: Option<Declared>, valid: bool, any: Declared) -> Outcome {
    let mut world = World::default();
    let area = world.add(
        ObjectType::Area,
        "a",
        "a",
        world.module(),
        paragon_core::math::Vec3::ZERO,
    );
    let creature = world.add(ObjectType::Creature, "c", "c", area, paragon_core::math::Vec3::ZERO);
    let mut machine = Machine::default();
    machine.caller = creature;
    // The compiler pushes the last argument first, so the first is on top; a vector's z is on top of its cells.
    for p in params.iter().rev() {
        for cell in p.argument(valid, creature, any) {
            machine.push(cell);
        }
    }
    let before = machine.stack().len();
    let command = u16::try_from(f.number).expect("a command number");
    let mut functions = Functions::new(&mut world);
    let called = catch_unwind(AssertUnwindSafe(|| {
        functions.call(&mut machine, command, params.len() as u8)
    }));
    let how = if valid { "valid arguments" } else { "invalid arguments" };
    let left = machine.stack();
    match called {
        Err(_) => Outcome::Failed(format!("panicked ({how})")),
        Ok(Err(error)) if is_type_error(&error) => Outcome::Wrong(format!(
            "declared ({}), popped otherwise ({how}): {error}",
            f.parameters.join(", ")
        )),
        Ok(Err(error)) => Outcome::Failed(format!("{error} ({how})")),
        Ok(Ok(())) => {
            let taken: usize = params.iter().map(|p| p.cells()).sum();
            let expected = before - taken;
            let pushed = left.get(expected.min(left.len())..).unwrap_or(&[]);
            if left.len() < expected {
                return Outcome::Wrong(format!(
                    "declared {taken} cells of arguments, popped {} ({how})",
                    before - left.len()
                ));
            }
            // Cells below the arguments' place are the caller's: none here, so a deeper stack is left-over arguments.
            let wanted = ret.map_or(0, Declared::cells);
            if left.len() != expected + wanted || ret.is_some_and(|r| !r.is(pushed)) {
                let declared = ret.map_or("void".to_string(), |_| f.returns.clone());
                return Outcome::Wrong(format!(
                    "declared {} arguments and returns {declared}; stack after: {} where {} expected ({how}): {}",
                    taken,
                    left.len(),
                    expected + wanted,
                    cells_of(left)
                ));
            }
            Outcome::Fine
        }
    }
}

#[test]
fn every_command_pops_and_pushes_script_ldfs_types() {
    let Some(game) = game() else { return };
    let cache = std::env::temp_dir().join("paragon-index");
    let index = Index::build(&game, None, Some(&cache)).expect("index");
    let functions = ldf_functions(&index.read("script.ldf").expect("script.ldf")).expect("parse script.ldf");
    assert!(functions.len() > 600, "{} functions", functions.len());

    let mut wrong: Vec<(i32, String)> = Vec::new();
    let mut tested = 0;
    let mut untyped: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut failed: Vec<String> = Vec::new();
    let mut not_here: Vec<String> = Vec::new();

    // A panic in a handler is reported as a failure below, not as noise on stderr.
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    for f in &functions {
        let implemented = u16::try_from(f.number).is_ok_and(|n| arity_of(n).is_some());
        if !implemented {
            not_here.push(format!("{} {}", f.number, f.name));
            continue;
        }
        let params: Vec<Option<Declared>> = f.parameters.iter().map(|p| Declared::of(p)).collect();
        let ret = if f.returns.trim() == "void" {
            Some(None)
        } else {
            Declared::of(&format!("{} r", f.returns)).map(Some)
        };
        let mut blocked = false;
        for (name, kind) in f.parameters.iter().zip(&params) {
            if kind.is_none() {
                untyped
                    .entry(format!("parameter type {}", Declared::type_of(name)))
                    .or_default()
                    .push(f.name.clone());
                blocked = true;
            }
        }
        if ret.is_none() {
            untyped
                .entry(format!(
                    "return type {}",
                    f.returns.split_whitespace().collect::<String>()
                ))
                .or_default()
                .push(f.name.clone());
            blocked = true;
        }
        if blocked {
            continue;
        }
        let params: Vec<Declared> = params.into_iter().flatten().collect();
        let ret = ret.flatten();
        tested += 1;
        for valid in [true, false] {
            // An `any` is tried as an int, then as an array: one that suits it is enough.
            let anys: &[Declared] = if params.contains(&Declared::Any) {
                &[Declared::Int, Declared::Array(0x40)]
            } else {
                &[Declared::Int]
            };
            let mut outcomes = anys.iter().map(|any| run(f, &params, ret, valid, *any));
            let first = outcomes.next().expect("one outcome");
            let outcome = if matches!(first, Outcome::Fine) || outcomes.len() == 0 {
                first
            } else {
                outcomes.find(|o| matches!(o, Outcome::Fine)).unwrap_or(first)
            };
            match outcome {
                Outcome::Fine => {}
                Outcome::Wrong(line) => wrong.push((f.number, format!("{} {}: {line}", f.number, f.name))),
                Outcome::Failed(why) => failed.push(format!("{} {}: {why}", f.number, f.name)),
            }
        }
    }
    std::panic::set_hook(hook);

    println!("{tested} of {} declared commands run", functions.len());
    println!("{} declared commands not implemented here:", not_here.len());
    for n in &not_here {
        println!("  not here: {n}");
    }
    for (what, names) in &untyped {
        println!(
            "{} commands not built, {what} cannot be built: {}",
            names.len(),
            names.join(", ")
        );
    }
    println!(
        "{} runs failed for another reason than a type (not measurable):",
        failed.len()
    );
    for line in &failed {
        println!("  {line}");
    }
    wrong.sort();
    wrong.dedup_by_key(|w| w.0);
    println!("exe quirks (the handler is the exe's, not script.ldf's):");
    let mut stale = Vec::new();
    for (number, why) in EXE_QUIRKS {
        let at = wrong.iter().position(|w| w.0 == *number);
        println!(
            "  {number}: {why}{}",
            if at.is_some() { "" } else { " (no longer mismatches)" }
        );
        match at {
            Some(i) => {
                wrong.remove(i);
            }
            None => stale.push(*number),
        }
    }
    assert!(
        stale.is_empty(),
        "EXE_QUIRKS entries that no longer mismatch: {stale:?}"
    );
    assert!(
        wrong.is_empty(),
        "{} commands that do not pop or push script.ldf's types:\n{}",
        wrong.len(),
        wrong.iter().map(|w| w.1.as_str()).collect::<Vec<_>>().join("\n")
    );
}
