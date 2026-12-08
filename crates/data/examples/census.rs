//! Every shipped compiled script decoded by core and taken by the machine, and which script
//! functions they call how often: `cargo run -p paragon-data --example census`. Prints the
//! scripts core could not decode whole, the instructions the machine does not take, and the
//! script functions by calls, the most called first (dev/plan.md, workstream 3's order), marked
//! where the machine has them, with the counts each is called with, and every call whose count lies outside
//! script.ldf's declaration (the parameters without a default to all of them).
use paragon_assets::{Index, Ncs};
use paragon_core::scripting::{
    commands::is_here,
    decode::{Fields, op_of},
    machine::Op,
};
use std::collections::{BTreeMap, BTreeSet, HashMap};

fn main() {
    let game = std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins");
    let index = Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).unwrap();
    let names: Vec<String> = index.names().filter(|n| n.ends_with(".ncs")).collect();
    let (mut scripts, mut partial, mut instructions) = (0, 0, 0usize);
    let mut refused: HashMap<String, usize> = HashMap::new();
    let mut calls: HashMap<u16, (usize, usize)> = HashMap::new();
    // The counts each function is called with: one called with more than one is a function whose handler reads the
    // call's count (an optional argument the scripts were compiled with or without).
    let mut counts: BTreeMap<u16, BTreeSet<u8>> = BTreeMap::new();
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
                    counts.entry(command).or_default().insert(args);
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
    for (command, counts) in counts.iter().filter(|c| c.1.len() > 1) {
        println!("counts: {command} is called with {counts:?}");
    }
    let mut calls: Vec<_> = calls.into_iter().collect();
    calls.sort_by(|a, b| b.1.1.cmp(&a.1.1).then(b.1.0.cmp(&a.1.0)));
    let here = calls.iter().filter(|c| is_here(c.0)).count();
    println!(
        "{} script functions called, {here} of them here; by the scripts calling each (number, scripts, calls, here, the counts it is called with):",
        calls.len()
    );
    for (command, (n, in_scripts)) in &calls {
        let mark = if is_here(*command) { "here" } else { "-" };
        println!("{command}\t{in_scripts}\t{n}\t{mark}\t{:?}", counts[command]);
    }
    // The declarations' own range for each count: script.ldf gives a function its parameters, those with a default
    // marked by `=`; a call's count lies from the parameters without one to all of them, or it is printed here.
    let functions = paragon_assets::ldf_functions(&index.read("script.ldf").unwrap()).unwrap();
    for f in &functions {
        let most = f.parameters.len();
        let least = f.parameters.iter().filter(|p| !p.contains('=')).count();
        let called = counts.get(&(f.number as u16));
        if least != most {
            println!(
                "defaults: {} {} declared {least}..={most}, called with {called:?}",
                f.number, f.name
            );
        }
        for &n in called.into_iter().flatten() {
            if !(least..=most).contains(&usize::from(n)) {
                println!(
                    "outside: {} {} declared {least}..={most}, called with {n}",
                    f.number, f.name
                );
            }
        }
    }
    if let Some(f) = functions.iter().find(|f| f.number == 24) {
        println!("parameters of 24: {:?}", f.parameters);
    }
}
