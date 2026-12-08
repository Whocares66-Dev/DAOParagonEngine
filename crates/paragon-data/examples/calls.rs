//! The script functions a compiled script calls, in its code's order, by number and script.ldf's
//! name, each with the strings pushed just before it (a plot's or a tag's name): `cargo run -p
//! paragon-data --example calls -- bhm600pt_harrowing`.
use paragon_assets::{Index, Ncs, ldf_functions};
use paragon_core::scripting::{
    decode::{Fields, op_of},
    machine::Op,
};
use std::collections::HashMap;

fn main() {
    let name = std::env::args().nth(1).expect("a script's name");
    let game = std::env::var_os("PARAGON_GAME").map_or_else(
        || std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"),
        std::path::PathBuf::from,
    );
    let index = Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).unwrap();
    let names: HashMap<i32, String> = ldf_functions(&index.read("script.ldf").unwrap())
        .unwrap()
        .into_iter()
        .map(|f| (f.number, f.name))
        .collect();
    let script = Ncs::parse(&index.read(&format!("{name}.ncs")).unwrap()).unwrap();
    let mut texts: Vec<String> = Vec::new();
    for (at, i) in script.code.iter().enumerate() {
        let fields = Fields {
            opcode: i.opcode,
            kind: i.kind,
            value: i.value,
            second: i.second,
            third: i.third,
            real: i.real,
            text: &i.text,
        };
        if !i.text.is_empty() {
            texts.push(i.text.clone());
        }
        if let Ok(Op::Action { command, .. }) = op_of(&fields) {
            let called = names.get(&i32::from(command)).map_or("?", String::as_str);
            println!("{at:6} {command:4} {called:32} {}", texts.join(" | "));
            texts.clear();
        }
    }
}
