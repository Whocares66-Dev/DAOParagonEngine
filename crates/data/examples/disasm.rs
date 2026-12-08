//! A compiled script's disassembly (core's), each command call named by script.ldf, optionally only the lines around a
//! byte offset: `cargo run -p paragon-data --example disasm -- den600pt_bigfight 0x8cde 60`; a path ending in .ncs is
//! read from disk.
use paragon_assets::{Index, Ncs, ldf_functions};
use std::collections::HashMap;

fn main() {
    let mut args = std::env::args().skip(1);
    let name = args.next().expect("a script's name");
    let around = args
        .next()
        .map(|a| u32::from_str_radix(a.trim_start_matches("0x"), 16).expect("a hex offset"));
    let span: usize = args.next().map_or(40, |s| s.parse().expect("a line count"));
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
    if name == "bp-census" {
        // Every shipped script that reaches a global through the base pointer, with the offsets it uses.
        let mut users = 0;
        for n in index.names().filter(|n| n.ends_with(".ncs")) {
            let Ok(script) = index.read(&n).and_then(|b| Ncs::parse(&b)) else {
                continue;
            };
            let offsets: std::collections::BTreeSet<i32> = script
                .code
                .iter()
                .filter(|i| (0x26..=0x29).contains(&i.opcode) || i.opcode == 0x31 || i.opcode == 0x33)
                .map(|i| i.value)
                .collect();
            if !offsets.is_empty() {
                users += 1;
                println!("{n} {offsets:?}");
            }
        }
        println!("{users} scripts");
        return;
    }
    // A path to a .ncs on disk (an add-in's dump) is read as it is; a name, from the install.
    let bytes = if name.ends_with(".ncs") && std::path::Path::new(&name).exists() {
        std::fs::read(&name).unwrap()
    } else {
        index.read(&format!("{name}.ncs")).unwrap()
    };
    let script = Ncs::parse(&bytes).unwrap();
    let at = around.map(|o| script.code.iter().position(|i| i.offset >= o).unwrap_or(0));
    for (n, i) in script.code.iter().enumerate() {
        if let Some(at) = at
            && (n + span < at || n > at + span)
        {
            continue;
        }
        let called = if i.opcode == 0x05 {
            names.get(&i.value).map_or("?", String::as_str)
        } else {
            ""
        };
        println!(
            "{:#06x} op {:02x} k {:02x} v {} s {} t {} r {} {:?} {called}",
            i.offset, i.opcode, i.kind, i.value, i.second, i.third, i.real, i.text
        );
    }
}
