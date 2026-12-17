//! Install smoke tests for `paragon_formats`' GFF4 and GFF3 readers over the install's own files.
//!
//! The install's resources are sampled by extension (at most [`PER_KIND`] of each, spread evenly through the sorted
//! names), each classified by its own first bytes: a file that opens `GFF V4` is walked as GFF4, one whose version
//! letters are `V3.2` or `V3.3` as GFF3. The counts are printed (`-- --nocapture`). Skipped where there is no install
//! (`PARAGON_GAME` names another).

use std::collections::BTreeMap;

use paragon_assets::Index;
use paragon_formats::{gff3, gff4};

/// How many files of one extension are read.
const PER_KIND: usize = 150;
/// How deep a walk goes: a struct may name itself through a reference.
const DEPTH: u32 = 48;

/// The extensions looked at: the kinds DAOLib's notes name as GFF, and their neighbours. One that is neither GFF
/// version is counted as such and left.
const EXTENSIONS: &[&str] = &[
    "gda", "tlk", "dlg", "dlb", "cut", "cub", "plo", "cif", "arl", "rml", "are", "mmh", "msh", "phy", "ani", "gad",
    "mor", "mop", "chr", "tnt", "stg", "cam", "utc", "uti", "utp", "utt", "utm", "utw", "uts", "bic", "lst", "ifo",
    "fxa", "fxm", "vfx", "mao", "mat", "evt", "sav", "das", "gff", "erf",
];

fn install() -> Option<Index> {
    let game = paragon_assets::game_install();
    if !game.join("bin_ship").exists() {
        return None;
    }
    let cache = std::env::temp_dir().join("paragon-index");
    Some(Index::build(&game, None, Some(&cache)).expect("index"))
}

/// The sampled names, by extension.
fn sample(index: &Index) -> BTreeMap<String, Vec<String>> {
    let mut by_kind: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for name in index.names() {
        let Some((_, extension)) = name.rsplit_once('.') else {
            continue;
        };
        if EXTENSIONS.contains(&extension) {
            by_kind.entry(extension.to_owned()).or_default().push(name);
        }
    }
    for names in by_kind.values_mut() {
        let step = (names.len() / PER_KIND).max(1);
        *names = names.iter().step_by(step).take(PER_KIND).cloned().collect();
    }
    by_kind
}

/// What a walk read, and how much it skipped or could not resolve.
#[derive(Default)]
struct Tally {
    files: usize,
    structs: usize,
    values: usize,
    missing: usize,
    too_deep: usize,
}

impl Tally {
    fn print(&self) {
        println!(
            "{} files, {} structs, {} fields walked, {} missing/null, {} past the depth",
            self.files, self.structs, self.values, self.missing, self.too_deep
        );
    }
}

/// One GFF4 struct walked whole: every field read through [`gff4::Struct::value_of`], every child struct and list
/// entry walked in turn to `depth`.
fn walk_gff4(s: &gff4::Struct<'_>, depth: u32, tally: &mut Tally) {
    tally.structs += 1;
    for f in s.fields() {
        tally.values += 1;
        match s.value_of(f) {
            Some(gff4::Value::Struct(child)) => {
                if depth > 0 {
                    walk_gff4(&child, depth - 1, tally);
                } else {
                    tally.too_deep += 1;
                }
            }
            Some(gff4::Value::List(list)) => {
                for item in list.iter() {
                    match item {
                        Some(gff4::Value::Struct(child)) if depth > 0 => walk_gff4(&child, depth - 1, tally),
                        Some(gff4::Value::Struct(_)) => tally.too_deep += 1,
                        Some(_) => {}
                        None => tally.missing += 1,
                    }
                }
            }
            Some(_) => {}
            None => tally.missing += 1,
        }
    }
}

/// One GFF3 struct walked whole: every value of every field read as its type, every struct it names and every list
/// entry walked in turn to the depth. Counts what it read; a value that names nothing of the file is none, which the
/// walk only counts.
fn walk_gff3(s: &gff3::Struct<'_>, depth: u32, tally: &mut Tally) {
    tally.structs += 1;
    for f in s.fields() {
        let label = f.label;
        tally.values += 1;
        match gff3::Type::of(f.kind) {
            Some(gff3::Type::Struct) => match s.child(label) {
                Some(child) if depth > 0 => walk_gff3(&child, depth - 1, tally),
                Some(_) => tally.too_deep += 1,
                None => tally.missing += 1,
            },
            Some(gff3::Type::List) => {
                for k in 0..s.list_len(label) {
                    match s.list_item(label, k) {
                        Some(item) if depth > 0 => walk_gff3(&item, depth - 1, tally),
                        Some(_) => tally.too_deep += 1,
                        None => tally.missing += 1,
                    }
                }
            }
            Some(gff3::Type::LocString) => _ = s.loc(label),
            Some(gff3::Type::String | gff3::Type::ResRef) => _ = s.text(label),
            Some(gff3::Type::Float) => _ = s.f32(label),
            Some(gff3::Type::Double) => _ = s.f64(label),
            Some(_) => _ = s.int(label),
            None => tally.missing += 1,
        }
    }
}

/// Every sampled GFF4 file of the install shall read through paragon-formats: its header and templates taken, and a
/// walk of its every struct, field and list entry to the depth made without a panic.
#[test]
fn the_installs_gff4_files_read() {
    let Some(index) = install() else { return };
    let mut tally = Tally::default();
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut wrong = Vec::new();
    for (extension, names) in sample(&index) {
        for name in names {
            let Ok(bytes) = index.read(&name) else { continue };
            if !bytes.starts_with(b"GFF V4") {
                continue;
            }
            *counts.entry(extension.clone()).or_default() += 1;
            tally.files += 1;
            match gff4::File::parse(&bytes) {
                Ok(file) => {
                    let root = file.root().unwrap_or_else(|| panic!("{name}: no root struct"));
                    walk_gff4(&root, DEPTH, &mut tally);
                }
                Err(e) => wrong.push(format!("{name}: {e}")),
            }
        }
    }
    println!("GFF4 files read by extension: {counts:?}");
    tally.print();
    assert!(tally.structs > tally.files, "no nested structs read");
    assert!(tally.values > tally.missing, "no fields resolved");
    assert!(
        wrong.is_empty(),
        "{} of {} files are refused, the first: {:#?}",
        wrong.len(),
        tally.files,
        &wrong[..wrong.len().min(10)]
    );
    assert!(tally.files > 0, "the install has GFF4 files");
}

/// Every sampled GFF3 file of the install shall read through paragon-formats: its header and sections taken, and a walk
/// of its every struct, field and list entry to the depth made without a panic.
#[test]
fn the_installs_gff3_files_read() {
    let Some(index) = install() else { return };
    let mut tally = Tally::default();
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut wrong = Vec::new();
    for (extension, names) in sample(&index) {
        for name in names {
            let Ok(bytes) = index.read(&name) else { continue };
            if !matches!(bytes.get(4..8), Some(b"V3.2" | b"V3.3")) {
                continue;
            }
            *counts.entry(extension.clone()).or_default() += 1;
            tally.files += 1;
            match gff3::File::parse(&bytes) {
                Ok(file) => walk_gff3(&file.root(), DEPTH, &mut tally),
                Err(e) => wrong.push(format!("{name}: {e}")),
            }
        }
    }
    println!("GFF3 files read by extension: {counts:?}");
    tally.print();
    assert!(tally.structs > tally.files, "no nested structs read");
    assert!(tally.values > tally.missing, "no fields resolved");
    assert!(
        wrong.is_empty(),
        "{} of {} files are refused, the first: {:#?}",
        wrong.len(),
        tally.files,
        &wrong[..wrong.len().min(10)]
    );
    assert!(tally.files > 0, "the install has GFF3 files");
}
