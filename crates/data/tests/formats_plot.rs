//! The oracle for paragon-formats' plot reader: every `.plo` of the install read both ways, by DAOLib (through
//! daolib-sys) and by `paragon_formats::plot`, and every value compared. Skipped where there is no install (PARAGON_GAME
//! names another).
//!
//! Where the rules differ by design the test states the exe's: the new reader reads every plot of a file (the exe's
//! `PlotManager` load registers each), DAOLib the first, so DAOLib's plot is compared with the first; a field the file
//! lacks is none in the new reader, and is compared as DAOLib's default (0, "", no string id); a number is read by its
//! slot whatever its type, as the exe reads it, where DAOLib reads it only as the type it expects (the two agree on
//! every file whose fields have the types the format gives them).

use std::collections::BTreeSet;
use std::path::PathBuf;

use daolib_sys::{Index, Plot as TheirPlot};
use paragon_formats::gff4::NULL;
use paragon_formats::plot::{self, Plot};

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

/// DAOLib's plot and the new reader's first, compared field by field; the error names the first that differs.
fn same(theirs: &TheirPlot, ours: &Plot) -> Result<(), String> {
    let text = |v: &Option<String>| v.clone().unwrap_or_default();
    let byte = |v: Option<u8>| v.unwrap_or(0) != 0;
    let strref = |v: &Option<plot::LocalisedString>| v.as_ref().map_or(NULL, |s| s.strref);
    let differs = |what: &str| Err(format!("the plot's {what} differs"));
    if theirs.resref != text(&ours.resref) {
        return differs("resref");
    }
    if theirs.guid != text(&ours.guid) {
        return differs("GUID");
    }
    if theirs.name != strref(&ours.name) {
        return differs("name");
    }
    if theirs.script != text(&ours.script) {
        return differs("script");
    }
    if theirs.priority != ours.priority.unwrap_or(0) {
        return differs("priority");
    }
    if theirs.stored != ours.stored.map(|w| w.unwrap_or(0)) {
        return differs("stored state");
    }
    if theirs.journal_image != text(&ours.journal_image) {
        return differs("journal image");
    }
    if theirs.parent != text(&ours.parent) || theirs.parent_guid != text(&ours.parent_guid) {
        return differs("parent");
    }
    if theirs.entry_type != ours.entry_type.unwrap_or(0) as i32 {
        return differs("entry type");
    }
    if theirs.allow_pausing != byte(ours.allow_pausing) {
        return differs("pausing");
    }
    if theirs.flags.len() != ours.flags.len() {
        return Err(format!("{} flags against {}", theirs.flags.len(), ours.flags.len()));
    }
    for (i, (t, o)) in theirs.flags.iter().zip(&ours.flags).enumerate() {
        let differs = |what: &str| Err(format!("flag {i}'s {what} differs"));
        if t.id != o.id.unwrap_or(0) {
            return differs("number");
        }
        if t.name != text(&o.name) {
            return differs("name");
        }
        if t.reward != o.reward.unwrap_or(0) {
            return differs("reward");
        }
        if t.journal != strref(&o.journal) {
            return differs("journal text");
        }
        if t.ends_plot != byte(o.ends_plot) || t.multi_reward != byte(o.multi_reward) {
            return differs("ending or multi-reward");
        }
        if t.area_location_tag != text(&o.area_location_tag) || t.offer_id != text(&o.offer_id) {
            return differs("area tag or offer id");
        }
        let assists: Vec<(String, bool)> = o
            .assists
            .iter()
            .map(|a| (text(&a.tag), byte(a.advances_plot)))
            .collect();
        if t.assists != assists {
            return differs("assists");
        }
    }
    Ok(())
}

/// Every plot file of the install shall read through paragon-formats as through DAOLib: the same files read, and in
/// each its (first) plot's every field and every flag's the same, a field the file lacks as DAOLib's default.
#[test]
fn the_installs_plots_read_as_daolib_reads_them() {
    let Some(index) = install() else { return };
    let (mut files, mut flags, mut several) = (0usize, 0usize, 0usize);
    let mut wrong = Vec::new();
    for name in names(&index, "plo") {
        let Ok(bytes) = index.read(&name) else { continue };
        files += 1;
        let result = match (TheirPlot::parse(&bytes), plot::plots(&bytes)) {
            (Ok(theirs), Ok(ours)) => {
                several += usize::from(ours.len() > 1);
                flags += theirs.flags.len();
                match ours.first() {
                    Some(first) => same(&theirs, first),
                    None => Err("DAOLib reads a plot, paragon-formats none".to_owned()),
                }
            }
            // DAOLib refuses a file without a plot, which the new reader reads as no plots.
            (Err(_), Ok(ours)) if ours.is_empty() => Ok(()),
            (Err(_), Err(_)) => Ok(()),
            (Ok(_), Err(e)) => Err(format!("DAOLib reads it, paragon-formats refuses it: {e}")),
            (Err(_), Ok(_)) => Err("paragon-formats reads a plot, DAOLib refuses the file".to_owned()),
        };
        if let Err(what) = result {
            wrong.push(format!("{name}: {what}"));
        }
    }
    println!("{files} plot files, {flags} flags compared; {several} files with more than one plot");
    assert!(
        wrong.is_empty(),
        "{} of {} files differ, the first: {:#?}",
        wrong.len(),
        files,
        &wrong[..wrong.len().min(10)]
    );
    assert!(files > 0, "the install has plot files");
}
