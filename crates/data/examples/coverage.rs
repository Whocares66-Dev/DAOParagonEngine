//! The baseline's coverage of the script functions (dev/BASELINE.md): every function script.ldf
//! declares, its handler in the exe (DAOLib's dev/script_commands.csv gives its GOG address),
//! whether the address library names that handler (by its address, so a handler shared by several
//! functions counts for each, and a rename does not lose it), whether DAOLib's reading of the
//! engine (its `dev/` notes) names the function, and whether the machine has it:
//! `cargo run -p paragon-data --example coverage > table.tsv`. The siblings are found beside
//! this checkout unless DAOLIB_DIR and DAOADDR_DIR say otherwise; DAOLib's files are read at its
//! origin/master unless DAOLIB_NOTES names another revision. A totals line goes to stderr.
use daolib_sys::{Index, ldf_functions};
use paragon_core::scripting::functions::arity_of;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

fn sibling(variable: &str, name: &str) -> PathBuf {
    std::env::var(variable)
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..").join(name))
}

/// A git command's output in DAOLib, where it succeeds.
fn git(lib: &std::path::Path, args: &[&str]) -> Option<String> {
    std::process::Command::new("git")
        .arg("-C")
        .arg(lib)
        .args(args)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
}

/// A file of DAOLib's at a git revision, or in the working tree for "".
fn show(lib: &std::path::Path, revision: &str, path: &str) -> Option<String> {
    if revision.is_empty() {
        std::fs::read_to_string(lib.join(path)).ok()
    } else {
        git(lib, &["show", &format!("{revision}:{path}")])
    }
}

/// The text of every note under DAOLib's dev/: at a git revision, or in the working tree for "".
fn notes(lib: &std::path::Path, revision: &str) -> Vec<String> {
    if !revision.is_empty()
        && let Some(names) = git(lib, &["ls-tree", "-r", "--name-only", revision, "dev"])
    {
        return names
            .lines()
            .filter(|n| n.ends_with(".md"))
            .filter_map(|n| show(lib, revision, n))
            .collect();
    }
    let mut out = Vec::new();
    let mut folders = vec![lib.join("dev")];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).expect("DAOLib's dev/").flatten() {
            let path = entry.path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|e| e == "md")
                && let Ok(text) = std::fs::read_to_string(&path)
            {
                out.push(text);
            }
        }
    }
    out
}

fn address(text: &str) -> Option<u32> {
    u32::from_str_radix(text.trim_start_matches("0x"), 16).ok()
}

fn main() {
    let game = std::env::var("PARAGON_GAME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"));
    let index = Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).unwrap();
    let functions = ldf_functions(&index.read("script.ldf").unwrap()).unwrap();
    let lib = sibling("DAOLIB_DIR", "DAOLib");
    // DAOLib's files as its master has them (the checkout is often on a branch of lib-agent's);
    // DAOLIB_NOTES names another revision, "" the working tree.
    let revision = std::env::var("DAOLIB_NOTES").unwrap_or_else(|_| "origin/master".to_owned());

    // Each function's handler by its number (0 where none is registered): id, name, function_va, ...
    let commands = show(&lib, &revision, "dev/script_commands.csv").expect("DAOLib's dev/script_commands.csv");
    let handlers: HashMap<i32, u32> = commands
        .lines()
        .skip(1)
        .filter_map(|l| {
            let mut f = l.split(',');
            let id = f.next()?.parse().ok()?;
            Some((id, address(f.nth(1)?)?))
        })
        .filter(|(_, va)| *va != 0)
        .collect();

    // The address library's named functions by their GOG address: id, kind, name, gog-1.05, ...
    // (the first fields have no commas).
    let addresses = std::fs::read_to_string(sibling("DAOADDR_DIR", "DAOAddressLibrary").join("data/addresses.csv"))
        .expect("the address library's data/addresses.csv");
    let named: HashMap<u32, String> = addresses
        .lines()
        .skip(1)
        .filter_map(|l| {
            let f: Vec<&str> = l.splitn(5, ',').collect();
            let va = address(f.get(3)?)?;
            (!f[2].is_empty()).then(|| (va, f[2].to_owned()))
        })
        .collect();

    // DAOLib's notes, for the words they use: dev/ and its folders (dev/script_commands/, a group of
    // handlers to a file).
    let mut words = HashSet::new();
    for text in notes(&lib, &revision) {
        words.extend(
            text.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .map(str::to_owned),
        );
    }

    println!("number\tname\thandler\tnamed\tread\there");
    let (mut with_handler, mut n, mut r, mut h) = (0, 0, 0, 0);
    for f in &functions {
        let handler = handlers.get(&f.number).copied();
        let name = handler.and_then(|va| named.get(&va));
        let is_read = words.contains(&f.name);
        let is_here = u16::try_from(f.number).is_ok_and(|c| arity_of(c).is_some());
        with_handler += usize::from(handler.is_some());
        n += usize::from(name.is_some());
        r += usize::from(is_read);
        h += usize::from(is_here);
        let mark = |b: bool| if b { "y" } else { "" };
        println!(
            "{}\t{}\t{}\t{}\t{}\t{}",
            f.number,
            f.name,
            handler.map_or_else(String::new, |va| format!("{va:#010x}")),
            name.map_or("", String::as_str),
            mark(is_read),
            mark(is_here)
        );
    }
    eprintln!(
        "{} script functions: {with_handler} with a handler in the exe, {n} of those named, {r} in DAOLib's notes, \
         {h} in the machine",
        functions.len()
    );
}
