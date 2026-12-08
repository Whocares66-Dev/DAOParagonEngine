//! The oracle for paragon-formats' campaign reader: every `.cif` of the install (the campaign's, the add-ins' and the
//! offers') read both ways, by DAOLib (through paragon-assets) and by `paragon_formats::campaign`, and every value
//! paragon-assets gives compared. Skipped where there is no install (PARAGON_GAME names another).
//!
//! Where the two differ by design: DAOLib reads a variable's value by the value's own type and gives none where it is
//! unset, where the new reader reads it by the variable's kind as `ReadFromListField17000` (0x00704F60) does; so an
//! object variable, unset in every file, is none in DAOLib's and OBJECT_INVALID in ours. Text crosses the shim as C
//! strings, so ours is compared up to its first NUL.

use std::path::{Path, PathBuf};

use paragon_assets::CampaignValue;
use paragon_formats::campaign::{Campaign, Variable};

/// The install's campaign files: 49 (the campaign's, 40 add-ins' and 8 offers').
const FILES_AT_LEAST: usize = 40;

/// The id of no object (`OBJECT_INVALID`).
const OBJECT_INVALID: u32 = u32::MAX;

fn game() -> Option<PathBuf> {
    let game = std::env::var("PARAGON_GAME").map_or_else(
        |_| PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"),
        PathBuf::from,
    );
    game.join("bin_ship").exists().then_some(game)
}

/// Every `.cif` directly under a subfolder of `dir`, or of its `module` folder.
fn cifs(dir: &Path, sub: Option<&str>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let folder = sub.map_or_else(|| entry.path(), |s| entry.path().join(s));
        for file in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = file.path();
            if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("cif")) {
                out.push(path);
            }
        }
    }
    out
}

/// A text as it crosses the shim: up to its first NUL.
fn c(text: &str) -> String {
    text.split('\0').next().unwrap_or_default().to_owned()
}

/// A variable of ours as paragon-assets gives it: its kind as written, and its value read by the value's own type.
fn as_theirs((name, value): &(String, Variable)) -> (String, u8, CampaignValue) {
    let (kind, value) = match value {
        Variable::Int(v) => (1, CampaignValue::Int(*v)),
        Variable::Float(v) => (2, CampaignValue::Float(*v)),
        Variable::String(v) => (3, CampaignValue::Text(c(v))),
        Variable::Object(v) => {
            assert_eq!(
                *v, OBJECT_INVALID,
                "{name}: every object variable of the install is unset"
            );
            (4, CampaignValue::None)
        }
        Variable::Player(_) => (6, CampaignValue::None),
        Variable::Resource(v) => (12, CampaignValue::Text(c(v))),
    };
    (c(name), kind, value)
}

#[test]
fn every_campaign_file_reads_as_daolib_reads_it() {
    let Some(game) = game() else {
        return;
    };
    let mut files = cifs(&game.join("modules"), None);
    files.extend(cifs(&game.join("Addins"), Some("module")));
    files.extend(cifs(&game.join("Offers"), Some("module")));
    assert!(files.len() >= FILES_AT_LEAST, "{} campaign files", files.len());
    let mut bad = Vec::new();
    for path in &files {
        let bytes = std::fs::read(path).expect("read");
        let theirs = paragon_assets::Campaign::parse(&bytes).expect("DAOLib reads it");
        let ours = Campaign::parse(&bytes).expect("ours reads it");
        let mut wrong = Vec::new();
        if theirs.script != c(&ours.script) || theirs.entry_area != c(&ours.entry_area) {
            wrong.push("script or entry area");
        }
        if theirs.packages != ours.packages.iter().map(|p| c(p)).collect::<Vec<_>>() {
            wrong.push("packages");
        }
        let areas: Vec<(String, String, String)> = ours
            .areas
            .iter()
            .map(|a| (c(&a.resref), c(&a.tag), c(&a.list)))
            .collect();
        let their_areas: Vec<(String, String, String)> = theirs
            .areas
            .iter()
            .map(|a| (a.resref.clone(), a.tag.clone(), a.list.clone()))
            .collect();
        if areas != their_areas {
            wrong.push("areas");
        }
        if theirs.variables != ours.variables.iter().map(as_theirs).collect::<Vec<_>>() {
            wrong.push("variables");
        }
        if !wrong.is_empty() {
            bad.push(format!("{}: {}", path.display(), wrong.join(", ")));
        }
    }
    eprintln!("{} campaign files", files.len());
    assert!(bad.is_empty(), "read otherwise:\n{}", bad.join("\n"));
}
