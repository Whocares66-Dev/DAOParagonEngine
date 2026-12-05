//! paragon-formats' plot reader over the install: every `.plo` read by `paragon_formats::plot`, and what the game's
//! plots are known to hold checked. Skipped where there is no install (PARAGON_GAME names another).
//!
//! DAOLib's plot reader was its oracle until the plots' switch (#565), which found the two equal over every plot file
//! of the install; what that comparison stated of the format is the reader's own tests now (`paragon_formats::plot`).

use std::collections::BTreeSet;
use std::path::PathBuf;

use daolib_sys::Index;
use paragon_formats::plot::{self, FIRST_DEFINED, Flag};

fn install() -> Option<Index> {
    let game = std::env::var("PARAGON_GAME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"));
    if !game.join("bin_ship").exists() {
        return None;
    }
    let cache = std::env::temp_dir().join("paragon-index");
    Some(Index::build(&game, None, Some(&cache)).expect("index"))
}

/// The resources of an extension, each name once.
fn names(index: &Index, extension: &str) -> BTreeSet<String> {
    index
        .names()
        .filter(|n| {
            n.rsplit_once('.')
                .is_some_and(|(_, e)| e.eq_ignore_ascii_case(extension))
        })
        .collect()
}

/// The plot files the install's index lists and reads, at the least: its readable archives hold 1,199, the enciphered
/// add-ins' copies are listed and not read.
const READABLE_AT_LEAST: usize = 800;

/// The first number the game's plots give a defined flag (DAOLib's survey of them, `dev/PLOTS.md`): the numbers between
/// the last stored flag and it are unused.
const FIRST_DEFINED_USED: i32 = 256;

/// Every plot file the install reads shall parse as a plot file and hold a plot; each `plt_` plot shall have a GUID of
/// 32 hex digits and a script, and each of its flags a number stored (0 to 127) or defined (256 and up) that finds it;
/// and some plot shall have defined flags.
#[test]
fn the_installs_plots_read() {
    let Some(index) = install() else { return };
    let (mut files, mut unread, mut flags) = (0usize, 0usize, 0usize);
    let mut wrong = Vec::new();
    let mut with_defined = None;
    for name in names(&index, "plo") {
        let Ok(bytes) = index.read(&name) else {
            unread += 1;
            continue;
        };
        files += 1;
        let plots = match plot::plots(&bytes) {
            Ok(plots) if !plots.is_empty() => plots,
            Ok(_) => {
                wrong.push(format!("{name}: no plot"));
                continue;
            }
            Err(e) => {
                wrong.push(format!("{name}: {e}"));
                continue;
            }
        };
        for p in &plots {
            flags += p.flags.len();
            if with_defined.is_none() && p.flags.len() > 3 && p.flags.iter().any(Flag::defined) {
                with_defined = Some(name.clone());
            }
            if !name.to_ascii_lowercase().starts_with("plt_") {
                continue;
            }
            let guid = p.guid.as_deref().unwrap_or_default();
            if guid.len() != 32 || !guid.chars().all(|c| c.is_ascii_hexdigit()) {
                wrong.push(format!("{name}: GUID {guid:?}"));
            }
            if p.script.as_deref().unwrap_or_default().is_empty() {
                wrong.push(format!("{name}: no script"));
            }
            for f in &p.flags {
                let id = f.id.unwrap_or(0);
                if !((0..FIRST_DEFINED).contains(&id) || id >= FIRST_DEFINED_USED) {
                    wrong.push(format!("{name}: flag {id}"));
                }
                if p.flag(id).and_then(|found| found.id) != Some(id) {
                    wrong.push(format!("{name}: flag {id} is not found by its number"));
                }
            }
        }
    }
    println!("{files} plot files read ({unread} listed, not readable), {flags} flags; defined in {with_defined:?}");
    assert!(
        wrong.is_empty(),
        "{} faults, the first: {:#?}",
        wrong.len(),
        &wrong[..wrong.len().min(10)]
    );
    assert!(files > READABLE_AT_LEAST, "only {files} plot files read");
    assert!(with_defined.is_some(), "a plot with defined flags");
}
