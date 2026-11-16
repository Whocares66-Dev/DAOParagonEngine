//! Every shipped compiled script decoded by core and taken by the machine, and which script
//! functions they call how often: `cargo run -p paragon-data --example census`. Prints the
//! scripts core could not decode whole, the instructions the machine does not take, and the
//! script functions by calls, the most called first (dev/plan.md, workstream 3's order), marked
//! where the machine has them, and every call whose argument count is not the machine's.
use daolib_sys::{Index, Ncs};
use paragon_core::scripting::{
    decode::{Fields, op_of},
    functions::arity_of,
    machine::Op,
};
use std::collections::HashMap;

fn main() {
    let game = std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins");
    let index = Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).unwrap();
    let names: Vec<String> = index.names().filter(|n| n.ends_with(".ncs")).collect();
    let (mut scripts, mut partial, mut instructions) = (0, 0, 0usize);
    let mut refused: HashMap<String, usize> = HashMap::new();
    let mut calls: HashMap<u16, (usize, usize)> = HashMap::new();
    for name in &names {
        let Ok(script) = index.read(name).and_then(|b| Ncs::parse(&b)) else {
            println!("unread: {name}");
            continue;
        };
        scripts += 1;
        if !script.whole {
            partial += 1;
            println!("partial: {name} stops at {}", script.stopped);
        }
        let mut called_here = std::collections::HashSet::new();
        for i in &script.code {
            instructions += 1;
            let fields = Fields {
                opcode: i.opcode,
                kind: i.kind,
                value: i.value,
                second: i.second,
                third: i.third,
                real: i.real,
                text: &i.text,
            };
            match op_of(&fields) {
                Ok(Op::Action { command, args }) => {
                    // A call whose count is not the machine's: refused in a run ("takes N arguments, given M").
                    if arity_of(command).is_some_and(|wanted| wanted != args) {
                        println!(
                            "arity: {name} calls {command} with {args}, the machine takes {:?}",
                            arity_of(command)
                        );
                    }
                    let c = calls.entry(command).or_default();
                    c.0 += 1;
                    if called_here.insert(command) {
                        c.1 += 1;
                    }
                }
                Ok(_) => {}
                Err(e) => *refused.entry(e).or_default() += 1,
            }
        }
    }
    println!("{scripts} scripts ({partial} partial), {instructions} instructions");
    let mut refused: Vec<_> = refused.into_iter().collect();
    refused.sort_by_key(|r| std::cmp::Reverse(r.1));
    for (why, n) in &refused {
        println!("refused {n}: {why}");
    }
    let mut calls: Vec<_> = calls.into_iter().collect();
    calls.sort_by(|a, b| b.1.1.cmp(&a.1.1).then(b.1.0.cmp(&a.1.0)));
    let here = calls.iter().filter(|c| arity_of(c.0).is_some()).count();
    println!(
        "{} script functions called, {here} of them here; by the scripts calling each (number, scripts, calls, here):",
        calls.len()
    );
    for (command, (n, in_scripts)) in &calls {
        let mark = if arity_of(*command).is_some() { "here" } else { "-" };
        println!("{command}\t{in_scripts}\t{n}\t{mark}");
    }
}
