//! Every script command Paragon implements, called through the VM's host with arguments built from the types
//! script.ldf declares, on a fresh World: no "<type> wanted, <other> found", the stack down by exactly the declared
//! arguments, and what is pushed back the declared return (nothing for void, one value of the kind otherwise; a
//! vector three floats). The original compiler typed every push from script.ldf, so a handler that pops another type
//! than the file declares (LoadCutscene's cut popped as a string where the exe pops a resource, 0x0066D2A3) or returns
//! early with the stack unbalanced fails here, not in a script's run. What cannot be tested is printed, by count and
//! name (`-- --nocapture`). Skipped where there is no install (PARAGON_GAME names another).

use daolib_sys::{Index, LdfFunction, ldf_functions};
use paragon_core::{Functions, Host, Machine, ObjectType, Value, World, arity_of};
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;

fn game() -> Option<PathBuf> {
    let path = std::env::var("PARAGON_GAME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"));
    path.join("bin_ship").exists().then_some(path)
}

/// What a declared type is on the stack: the cells it takes and the kind its handler must pop or push.
#[derive(Clone, Copy, PartialEq)]
enum Declared {
    Int,
    Float,
    String,
    Object,
    Vector,
    Resource,
}

impl Declared {
    /// A declaration is "type name" or "type name = default", the type possibly "object[]" or "int []": the type is
    /// all before the name. An array is not built (it is named in the untested).
    fn type_of(declaration: &str) -> String {
        let head = declaration.split(" = ").next().unwrap_or(declaration).trim();
        let type_end = head.rfind(char::is_whitespace).unwrap_or(head.len());
        head[..type_end].split_whitespace().collect()
    }

    fn of(declaration: &str) -> Option<Self> {
        Some(match Self::type_of(declaration).as_str() {
            "int" => Self::Int,
            "float" => Self::Float,
            "string" => Self::String,
            "object" => Self::Object,
            "vector" => Self::Vector,
            "resource" => Self::Resource,
            _ => return None,
        })
    }

    fn cells(self) -> usize {
        if self == Self::Vector { 3 } else { 1 }
    }

    /// The cells of an argument of this type. `valid`: a creature and non-zero values, else the invalid object, zeros
    /// and empty strings (a handler's early return on an unusable argument must still leave the stack balanced).
    fn argument(self, valid: bool, creature: u32) -> Vec<Value> {
        let text = if valid { "a" } else { "" };
        match self {
            Self::Int => vec![Value::Int(i32::from(valid))],
            Self::Float => vec![Value::Float(if valid { 1.0 } else { 0.0 })],
            Self::String => vec![Value::String(text.into())],
            Self::Object => vec![Value::Object(if valid {
                creature
            } else {
                paragon_core::OBJECT_INVALID
            })],
            Self::Vector => vec![Value::Float(0.0); 3],
            Self::Resource => vec![Value::Resource(text.into())],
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
            _ => false,
        }
    }
}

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

fn run(f: &LdfFunction, params: &[Declared], ret: Option<Declared>, valid: bool) -> Outcome {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), [0.0; 3]);
    let creature = world.add(ObjectType::Creature, "c", "c", area, [0.0; 3]);
    let mut machine = Machine::default();
    machine.caller = creature;
    // The compiler pushes the last argument first, so the first is on top; a vector's z is on top of its cells.
    for p in params.iter().rev() {
        for cell in p.argument(valid, creature) {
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
            match run(f, &params, ret, valid) {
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
    assert!(
        wrong.is_empty(),
        "{} commands that do not pop or push script.ldf's types:\n{}",
        wrong.len(),
        wrong.iter().map(|w| w.1.as_str()).collect::<Vec<_>>().join("\n")
    );
}
