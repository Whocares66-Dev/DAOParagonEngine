//! The oracle for paragon-formats' conversation reader: every `.dlg` of the install read both ways, by DAOLib (through
//! daolib-sys) and by `paragon_formats::conversation`, and every value of every line compared. Skipped where there is
//! no install (PARAGON_GAME names another).
//!
//! A field the file lacks is none in the new reader and is compared as DAOLib's default for it (0, "", no string id,
//! a missing check as DAOLib's empty one). Where the exe's rule differs from DAOLib's by design the test states the
//! exe's and counts the files where it shows instead of failing:
//!
//! - the exe opens a conversation only where its header is GFF `V4.0` of type `CONV` version `V0.1`
//!   (`Conversation::HasConvHeader` 0x007EF150); DAOLib asks only for the type;
//! - the exe reads a cut's resource name only from a `CUTR` (`Conversation::GetLineCutResRef` 0x007EFD80); DAOLib from
//!   any cut struct;
//! - a plot check's test is 1 where the exe finds none (`LineCondPlotTest` 0x007EF7D0, `GetLineActionPlotTest`
//!   0x007EFA90), 255 in DAOLib's reading: the new reader gives none, compared as DAOLib's 255.

use std::collections::BTreeSet;
use std::path::PathBuf;

use daolib_sys::{Conversation as TheirConversation, ConversationLine as TheirLine, Index, PlotCheck as TheirCheck};
use paragon_formats::conversation::{Conversation, Cut, Kind, Line, PlotCheck};
use paragon_formats::gff4::NULL;

/// DAOLib's test for a check that has no field of it (`ReadCheck`'s 0xFF).
const DAOLIB_TEST: u8 = 0xFF;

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

fn names(index: &Index, extension: &str) -> BTreeSet<String> {
    index
        .names()
        .filter(|n| {
            n.rsplit_once('.')
                .is_some_and(|(_, e)| e.eq_ignore_ascii_case(extension))
        })
        .collect()
}

fn text(v: &Option<String>) -> String {
    v.clone().unwrap_or_default()
}

/// A check of the new reader as DAOLib's reading gives it, `test` taken for a test the check lacks.
fn as_theirs(check: Option<&PlotCheck>, test: u8) -> TheirCheck {
    match check {
        None => TheirCheck {
            test,
            ..TheirCheck::default()
        },
        Some(c) => TheirCheck {
            plot: text(&c.plot),
            flag: c.flag.unwrap_or(0),
            test: c.test.unwrap_or(test),
            script: text(&c.script),
            parameter: c.parameter.unwrap_or(0),
        },
    }
}

/// What a comparison counted.
#[derive(Default)]
struct Tally {
    files: usize,
    lines: usize,
    /// Files the exe would not open that DAOLib reads.
    refused_by_header: usize,
    /// Lines whose cut is no CUTR but holds a resource name DAOLib reads.
    name_of_another_cut: usize,
}

/// One line read both ways; the error names the first field that differs.
fn same_line(theirs: &TheirLine, ours: &Line, tally: &mut Tally) -> Result<(), String> {
    let byte = |v: Option<u8>| v.unwrap_or(0) != 0;
    let differs = |what: &str| Err(format!("{what} differs"));
    if theirs.player != (ours.kind == Kind::Player) {
        return differs("the kind");
    }
    if theirs.text != ours.text.as_ref().map_or(NULL, |t| t.strref) {
        return differs("the text");
    }
    if theirs.speaker != text(&ours.speaker) || theirs.listener != text(&ours.listener) {
        return differs("the speaker or listener");
    }
    if theirs.icon != ours.icon.unwrap_or(0) || theirs.visibility != ours.visibility.unwrap_or(0) {
        return differs("the icon or visibility");
    }
    if theirs.condition != as_theirs(ours.condition.as_ref(), DAOLIB_TEST) {
        return differs("the condition");
    }
    if theirs.action != as_theirs(ours.action.as_ref(), DAOLIB_TEST) {
        return differs("the action");
    }
    if theirs.children != ours.children {
        return differs("the children");
    }
    let flags = (
        byte(ours.fast_path),
        byte(ours.skip),
        byte(ours.ambient),
        byte(ours.no_vo_in_game),
        byte(ours.revert_animation),
    );
    if (
        theirs.fast_path,
        theirs.skip,
        theirs.ambient,
        theirs.no_vo_in_game,
        theirs.revert_animation,
    ) != flags
    {
        return differs("a play flag");
    }
    let animation = ours.animation.unwrap_or(u32::MAX);
    if theirs.animation != (animation != u32::MAX).then_some(animation) {
        return differs("the animation");
    }
    let switches: Vec<(String, i32)> = ours
        .switches
        .iter()
        .filter(|s| s.value.unwrap_or(0) != 0)
        .map(|s| (text(&s.tag), s.value.unwrap_or(0)))
        .collect();
    if theirs.switches != switches {
        return differs("the switches");
    }
    if theirs.cutscene != ours.cut.is_some() || theirs.cutscene_in_line != matches!(ours.cut, Some(Cut::InLine)) {
        return differs("the cut's kind");
    }
    match &ours.cut {
        Some(Cut::Named(name)) if theirs.cutscene_name != text(name) => return differs("the cut's name"),
        Some(Cut::InLine | Cut::Other) if !theirs.cutscene_name.is_empty() => tally.name_of_another_cut += 1,
        _ => {}
    }
    if theirs.stage != text(&ours.stage_name) || theirs.stage_at_speaker != byte(ours.stage_at_current_location) {
        return differs("the stage");
    }
    if theirs.slideshow != text(&ours.slide_show_texture) {
        return differs("the slide");
    }
    Ok(())
}

fn same(theirs: &TheirConversation, ours: &Conversation, tally: &mut Tally) -> Result<(), String> {
    if theirs.starts != ours.starts {
        return Err("the starts differ".to_owned());
    }
    if theirs.voice_bank != text(&ours.voice_bank) {
        return Err("the voice bank differs".to_owned());
    }
    // The end's value is true where the exe and DAOLib find none: both take 1.
    let end = as_theirs(ours.end.as_ref(), 1);
    let end = TheirCheck {
        test: u8::from(end.test != 0),
        ..end
    };
    if theirs.end != end {
        return Err("the end differs".to_owned());
    }
    if theirs.lines.len() != ours.lines.len() {
        return Err(format!("{} lines against {}", theirs.lines.len(), ours.lines.len()));
    }
    for (i, (t, o)) in theirs.lines.iter().zip(&ours.lines).enumerate() {
        tally.lines += 1;
        match (t, o) {
            (Some(t), Some(o)) => same_line(t, o, tally).map_err(|what| format!("line {i}: {what}"))?,
            (None, None) => {}
            _ => return Err(format!("line {i} is read by one reader alone")),
        }
    }
    Ok(())
}

/// Whether a file's header is the one the exe opens a conversation from.
fn exe_header(bytes: &[u8]) -> bool {
    bytes.get(4..8) == Some(b"V4.0") && bytes.get(12..16) == Some(b"CONV") && bytes.get(16..20) == Some(b"V0.1")
}

/// Every conversation of the install shall read through paragon-formats as through DAOLib: the same files read (but
/// where the exe would not open one), and in each the same starts, voice bank, end and lines, every field of every
/// line the same, a field the file lacks as DAOLib's default.
#[test]
fn the_installs_conversations_read_as_daolib_reads_them() {
    let Some(index) = install() else { return };
    let mut tally = Tally::default();
    let mut wrong = Vec::new();
    for name in names(&index, "dlg") {
        let Ok(bytes) = index.read(&name) else { continue };
        tally.files += 1;
        let result = match (TheirConversation::parse(&bytes), Conversation::parse(&bytes)) {
            (Ok(theirs), Ok(ours)) => same(&theirs, &ours, &mut tally),
            (Err(_), Err(_)) => Ok(()),
            (Ok(_), Err(_)) if !exe_header(&bytes) => {
                tally.refused_by_header += 1;
                Ok(())
            }
            (Ok(_), Err(e)) => Err(format!("DAOLib reads it, paragon-formats refuses it: {e}")),
            (Err(_), Ok(_)) => Err("paragon-formats reads it, DAOLib refuses it".to_owned()),
        };
        if let Err(what) = result {
            wrong.push(format!("{name}: {what}"));
        }
    }
    println!(
        "{} conversations, {} lines compared; by the exe's rules: {} files refused for their header, {} lines whose \
         cut is no CUTR but has a name",
        tally.files, tally.lines, tally.refused_by_header, tally.name_of_another_cut
    );
    assert!(
        wrong.is_empty(),
        "{} of {} files differ, the first: {:#?}",
        wrong.len(),
        tally.files,
        &wrong[..wrong.len().min(10)]
    );
    assert!(tally.files > 0, "the install has conversations");
}
