//! The oracle for paragon-formats' GFF readers: the install's own files read both ways, by DAOLib (through daolib-sys)
//! and by `paragon_formats::gff4` and `gff3`, and every value compared. While Paragon moves off DAOLib, a reader takes
//! over only once this agrees over the install.
//!
//! The install's resources are sampled by extension (at most [`PER_KIND`] of each, spread evenly through the sorted
//! names), each classified by its own first bytes: a file that opens `GFF V4` is walked as GFF4, one whose version
//! letters are `V3.2` or `V3.3` as GFF3. The counts are printed (`-- --nocapture`). Skipped where there is no install
//! (PARAGON_GAME names another).
//!
//! What DAOLib's generic reading does not offer is not compared and is counted instead: a GFF4 F64, a list of a type
//! its byte reading does not take (U64, S64, F64, Vector3, Quaternion, Color, Matrix, TlkString) or of references to
//! numbers; a GFF3 64-bit number, Void, Vector, Orientation and StrRef.

use std::collections::BTreeMap;
use std::path::PathBuf;

use daolib_sys::{Element, Gff3 as TheirGff3, Gff4 as TheirGff4, Gff4Node, Index};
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
    let game = std::env::var("PARAGON_GAME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"));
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

/// What a comparison did not compare, and how much it did.
#[derive(Default)]
struct Tally {
    files: usize,
    structs: usize,
    values: usize,
    not_offered: usize,
    too_deep: usize,
}

impl Tally {
    fn print(&self) {
        println!(
            "{} files, {} structs, {} fields compared, {} not offered by DAOLib's reading, {} past the depth",
            self.files, self.structs, self.values, self.not_offered, self.too_deep
        );
    }
}

fn bits(floats: &[f32]) -> Vec<u32> {
    floats.iter().map(|f| f.to_bits()).collect()
}

/// The list element type DAOLib's byte reading takes for a raw GFF4 type, with paragon-formats' name for it.
fn element_of(kind: u16) -> Option<(Element, gff4::Type)> {
    Some(match kind {
        0 => (Element::U8, gff4::Type::U8),
        1 => (Element::S8, gff4::Type::S8),
        2 => (Element::U16, gff4::Type::U16),
        3 => (Element::S16, gff4::Type::S16),
        4 => (Element::U32, gff4::Type::U32),
        5 => (Element::S32, gff4::Type::S32),
        8 => (Element::F32, gff4::Type::F32),
        12 => (Element::Vector4, gff4::Type::Vector4),
        _ => return None,
    })
}

/// One struct read both ways: its label, its fields, and every value DAOLib's reading offers. The error names the
/// first field that differs, by the path of labels to it.
fn same_gff4(
    theirs: Gff4Node<'_>,
    ours: gff4::Struct<'_>,
    depth: u32,
    path: &str,
    tally: &mut Tally,
) -> Result<(), String> {
    tally.structs += 1;
    if theirs.label() != ours.label() {
        return Err(format!("{path}: label {:?} against {:?}", theirs.label(), ours.label()));
    }
    let their_fields = theirs.fields();
    let our_fields = ours.fields();
    if their_fields.len() != our_fields.len() {
        return Err(format!(
            "{path}: {} fields against {}",
            their_fields.len(),
            our_fields.len()
        ));
    }
    for (i, (t, f)) in their_fields.iter().zip(our_fields).enumerate() {
        if (t.label, t.kind, t.flags) != (f.label, f.kind, f.flags) {
            return Err(format!("{path}: field {i} is {t:?} against {f:?}"));
        }
        // A getter finds the first field of a label: a later one of the same label is not reached by either reader.
        if our_fields[..i].iter().any(|earlier| earlier.label == f.label) {
            continue;
        }
        let label = f.label;
        let at = format!("{path}/{label}");
        let differs = |what: &str| Err(format!("{at}: {what} differs"));
        tally.values += 1;
        if f.is_list() {
            if f.is_struct() || f.kind == gff4::GENERIC {
                let (a, b) = (theirs.list(label), ours.structs(label));
                if a.len() != b.len() {
                    return Err(format!("{at}: a list of {} structs against {}", a.len(), b.len()));
                }
                if depth == 0 {
                    tally.too_deep += 1;
                    continue;
                }
                for (k, (a, b)) in a.into_iter().zip(b).enumerate() {
                    same_gff4(a, b, depth - 1, &format!("{at}[{k}]"), tally)?;
                }
            } else if f.kind == gff4::Type::String as u16 {
                if theirs.strings(label) != ours.strings(label) {
                    return differs("a list of strings");
                }
            } else if let (Some((element, kind)), false) = (element_of(f.kind), f.is_reference()) {
                if theirs.list_bytes(label, element) != ours.list_bytes(label, kind).unwrap_or_default() {
                    return differs("a list's bytes");
                }
                if matches!(f.kind, 4 | 5) && theirs.numbers(label) != ours.numbers(label) {
                    return differs("a list of numbers");
                }
            } else {
                tally.not_offered += 1;
            }
            continue;
        }
        if f.is_struct() || f.kind == gff4::GENERIC {
            match (theirs.child(label), ours.child(label)) {
                (Some(a), Some(b)) if depth > 0 => same_gff4(a, b, depth - 1, &at, tally)?,
                (Some(_), Some(_)) => tally.too_deep += 1,
                (None, None) => {}
                _ => return differs("a struct's presence"),
            }
            if f.is_struct() {
                continue;
            }
        }
        // A plain value, or a generic field's: each of DAOLib's readings answers for the type the field holds and for
        // no other, as paragon-formats' do, so all of them are asked.
        let generic = f.kind == gff4::GENERIC;
        let is = |kind: gff4::Type| generic || f.kind == kind as u16;
        if is(gff4::Type::String) && theirs.string(label) != ours.string(label) {
            return differs("a string");
        }
        if is(gff4::Type::TlkString) {
            if theirs.strref(label) != ours.tlk(label).map(|t| t.strref) {
                return differs("a talk-table string's id");
            }
            // The bindings answer nothing for a field with no text of its own, the new reader an empty text: the same
            // thing said two ways, so an empty text is compared as none. A text word of 0 is not compared: it means
            // no text (DAOLib's core, its #106: the data's first bytes are the top struct, never a string), which
            // the new reader follows, while the shim's own entry (dl_g4s_tlk_text) still reads 0 as an offset and
            // gives the top struct's bytes as text.
            let own = |text: Option<String>| text.filter(|t| !t.is_empty());
            let has_own_text = ours.tlk(label).is_some_and(|t| t.text != 0);
            if has_own_text && own(theirs.tlk_text(label)) != own(ours.tlk_text(label)) {
                return differs("a talk-table string's own text");
            }
        }
        if bits(&theirs.floats(label)) != bits(ours.floats(label).as_deref().unwrap_or_default()) {
            return differs("the floats");
        }
        if theirs.int(label) != ours.int(label) {
            return differs("a whole number");
        }
        if !generic && f.kind == gff4::Type::F64 as u16 {
            tally.not_offered += 1;
        }
    }
    Ok(())
}

/// A GFF3 String's or ResRef's bytes as DAOLib's path reading hands them back: cut at a NUL, 255 bytes at most.
fn as_their_text(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len()).min(255);
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

/// One GFF3 struct read both ways: every field DAOLib's path reading offers, by the path it reads it with
/// (`"A/B[2]/C"`). `prefix` is the path to this struct, empty or ending in a slash.
fn same_gff3(
    theirs: &TheirGff3,
    ours: &gff3::Struct<'_>,
    prefix: &str,
    depth: u32,
    tally: &mut Tally,
) -> Result<(), String> {
    tally.structs += 1;
    for (i, f) in ours.fields().iter().enumerate() {
        let label = f.label;
        // The path reading cuts at these, and finds the first field of a label.
        if label.is_empty() || label.contains(['/', '[']) || ours.fields()[..i].iter().any(|e| e.label == label) {
            tally.not_offered += 1;
            continue;
        }
        let path = format!("{prefix}{label}");
        let differs = |what: &str| Err(format!("{path}: {what} differs"));
        tally.values += 1;
        match gff3::Type::of(f.kind) {
            Some(
                gff3::Type::Byte
                | gff3::Type::Char
                | gff3::Type::Word
                | gff3::Type::Short
                | gff3::Type::Dword
                | gff3::Type::Int,
            ) => {
                if theirs.int(&path) != ours.int(label) {
                    return differs("a whole number");
                }
            }
            Some(gff3::Type::Float) => {
                if theirs.float(&path).map(f64::to_bits) != ours.f32(label).map(|v| f64::from(v).to_bits()) {
                    return differs("a float");
                }
            }
            Some(gff3::Type::Double) => {
                if theirs.float(&path).map(f64::to_bits) != ours.f64(label).map(f64::to_bits) {
                    return differs("a double");
                }
            }
            Some(gff3::Type::String | gff3::Type::ResRef) => {
                let ours = ours.resref(label).or_else(|| ours.string(label)).map(as_their_text);
                if theirs.text(&path) != ours {
                    return differs("a text");
                }
            }
            Some(gff3::Type::LocString) => {
                let ours = ours.loc(label).map(|l| l.strref).filter(|r| *r != gff3::NO_STRREF);
                if theirs.strref(&path) != ours {
                    return differs("a localised string's reference");
                }
            }
            Some(gff3::Type::Struct) => {
                let child = ours.child(label);
                if theirs.struct_id(&path) != child.as_ref().map(gff3::Struct::id) {
                    return differs("a struct's id");
                }
                match child {
                    Some(child) if depth > 0 => same_gff3(theirs, &child, &format!("{path}/"), depth - 1, tally)?,
                    Some(_) => tally.too_deep += 1,
                    None => {}
                }
            }
            Some(gff3::Type::List) => {
                let count = ours.list_len(label);
                if theirs.count(&path) as usize != count {
                    return differs("a list's count");
                }
                for k in 0..count {
                    let item = ours.list_item(label, k);
                    let entry = format!("{path}[{k}]");
                    if theirs.struct_id(&entry) != item.as_ref().map(gff3::Struct::id) {
                        return differs("a list entry's id");
                    }
                    match item {
                        Some(item) if depth > 0 => same_gff3(theirs, &item, &format!("{entry}/"), depth - 1, tally)?,
                        Some(_) => tally.too_deep += 1,
                        None => {}
                    }
                }
            }
            _ => tally.not_offered += 1,
        }
    }
    Ok(())
}

/// Every sampled GFF4 file of the install shall read the same through paragon-formats as through DAOLib: the same
/// files refused, and in each file read the same structs, the same fields in the same order, and the same value of
/// every field DAOLib's generic reading offers.
#[test]
fn the_installs_gff4_files_read_as_daolib_reads_them() {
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
            let theirs = TheirGff4::parse(&bytes);
            let ours = gff4::File::parse(&bytes);
            let result = match (&theirs, &ours) {
                (Ok(theirs), Ok(ours)) => match (theirs.root(), ours.root()) {
                    (Some(a), Some(b)) => same_gff4(a, b, DEPTH, "", &mut tally),
                    (None, None) => Ok(()),
                    _ => Err("one reader has a top struct, the other none".to_owned()),
                },
                (Err(_), Err(_)) => Ok(()),
                (Ok(_), Err(e)) => Err(format!("DAOLib reads it, paragon-formats refuses it: {e}")),
                (Err(_), Ok(_)) => Err("paragon-formats reads it, DAOLib refuses it".to_owned()),
            };
            if let Err(what) = result {
                wrong.push(format!("{name}: {what}"));
            }
        }
    }
    println!("GFF4 files read by extension: {counts:?}");
    tally.print();
    assert!(
        wrong.is_empty(),
        "{} of {} files differ, the first: {:#?}",
        wrong.len(),
        tally.files,
        &wrong[..wrong.len().min(10)]
    );
    assert!(tally.files > 0, "the install has GFF4 files");
}

/// Every sampled GFF3 file of the install shall read the same through paragon-formats as through DAOLib: the same
/// files refused, and in each file read the same value at every path DAOLib's path reading offers, list counts and
/// struct ids with them.
#[test]
fn the_installs_gff3_files_read_as_daolib_reads_them() {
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
            let theirs = TheirGff3::parse(&bytes);
            let ours = gff3::File::parse(&bytes);
            let result = match (&theirs, &ours) {
                (Ok(theirs), Ok(ours)) => same_gff3(theirs, &ours.root(), "", DEPTH, &mut tally),
                (Err(_), Err(_)) => Ok(()),
                (Ok(_), Err(e)) => Err(format!("DAOLib reads it, paragon-formats refuses it: {e}")),
                (Err(_), Ok(_)) => Err("paragon-formats reads it, DAOLib refuses it".to_owned()),
            };
            if let Err(what) = result {
                wrong.push(format!("{name}: {what}"));
            }
        }
    }
    println!("GFF3 files read by extension: {counts:?}");
    tally.print();
    assert!(
        wrong.is_empty(),
        "{} of {} files differ, the first: {:#?}",
        wrong.len(),
        tally.files,
        &wrong[..wrong.len().min(10)]
    );
    assert!(tally.files > 0, "the install has GFF3 files");
}
