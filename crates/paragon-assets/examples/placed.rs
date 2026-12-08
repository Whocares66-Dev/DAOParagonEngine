//! Counts the models a level's rooms place, by name, those whose name has any of the words given:
//! `cargo run --example placed -- lak303d fxe fire lamp window`.
use paragon_assets::{Index, Room};
use std::collections::BTreeMap;
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let level = &args[1];
    let words: Vec<String> = args[2..].iter().map(|w| w.to_ascii_lowercase()).collect();
    let game = std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins");
    let index = Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).unwrap();
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for name in index
        .names()
        .filter(|n| n.starts_with(level.as_str()) && n.ends_with(".rml"))
    {
        let room = Room::parse(&index.read(&name).unwrap()).unwrap();
        for m in room.models() {
            let file = m.file.to_ascii_lowercase();
            if words.is_empty() || words.iter().any(|w| file.contains(w)) {
                *counts.entry(file).or_default() += 1;
            }
        }
    }
    for (file, n) in counts {
        println!("{n:5} {file}");
    }
}
