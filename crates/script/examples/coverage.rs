//! The baseline's coverage of the script functions (dev/BASELINE.md): every function script.ldf
//! declares, whether the exe's handler of it is named in the address library (its
//! `ScriptCommand::<NAME>`), whether DAOLib's reading of the engine (its `dev/` notes) names it,
//! and whether the machine has it: `cargo run -p paragon-script --example coverage > table.tsv`.
//! The siblings are found beside this checkout unless DAOLIB_DIR and DAOADDR_DIR say otherwise.
//! A totals line goes to stderr.
use daolib_sys::{Index, ldf_functions};
use paragon_script::arity_of;
use std::collections::HashSet;
use std::path::PathBuf;

fn sibling(variable: &str, name: &str) -> PathBuf {
    std::env::var(variable)
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..").join(name))
}

fn main() {
    let game = std::env::var("PARAGON_GAME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"));
    let index = Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).unwrap();
    let functions = ldf_functions(&index.read("script.ldf").unwrap()).unwrap();

    // The handlers the address library names, by the command's name in upper case.
    let addresses = std::fs::read_to_string(sibling("DAOADDR_DIR", "DAOAddressLibrary").join("data/addresses.csv"))
        .expect("the address library's data/addresses.csv");
    let named: HashSet<String> = addresses
        .lines()
        .filter_map(|l| l.split(',').nth(2))
        .filter_map(|n| n.strip_prefix("ScriptCommand::"))
        .map(str::to_ascii_uppercase)
        .collect();

    // DAOLib's notes, for the words they use.
    let mut words = HashSet::new();
    let notes = sibling("DAOLIB_DIR", "DAOLib").join("dev");
    for entry in std::fs::read_dir(&notes).expect("DAOLib's dev/").flatten() {
        if entry.path().extension().is_some_and(|e| e == "md")
            && let Ok(text) = std::fs::read_to_string(entry.path())
        {
            words.extend(
                text.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                    .map(str::to_owned),
            );
        }
    }

    println!("number\tname\tnamed\tread\there");
    let (mut n, mut r, mut h) = (0, 0, 0);
    for f in &functions {
        let is_named = named.contains(&f.name.to_ascii_uppercase());
        let is_read = words.contains(&f.name);
        let is_here = u16::try_from(f.number).is_ok_and(|c| arity_of(c).is_some());
        n += usize::from(is_named);
        r += usize::from(is_read);
        h += usize::from(is_here);
        let mark = |b: bool| if b { "y" } else { "" };
        println!(
            "{}\t{}\t{}\t{}\t{}",
            f.number,
            f.name,
            mark(is_named),
            mark(is_read),
            mark(is_here)
        );
    }
    eprintln!(
        "{} script functions: {n} named in the exe, {r} in DAOLib's notes, {h} in the machine",
        functions.len()
    );
}
