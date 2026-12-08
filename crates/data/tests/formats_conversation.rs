//! paragon-formats' conversation reader over the install: every `.dlg` read by `paragon_formats::conversation`, and what
//! the game's conversations are known to hold checked. Skipped where there is no install (PARAGON_GAME names another).
//!
//! DAOLib's conversation reader was its oracle until the conversations' switch (#565), which found the two equal over
//! every conversation of the install, but where the exe's rule differs from DAOLib's (the header the exe opens, a cut's
//! name read from a CUTR alone, a check's test where the file has none); what that comparison stated of the format is
//! the reader's own tests now (`paragon_formats::conversation`).

use std::collections::BTreeSet;
use std::path::PathBuf;

use paragon_assets::Index;
use paragon_formats::conversation::{Conversation, Cut};

fn install() -> Option<Index> {
    let game = std::env::var("PARAGON_GAME").map_or_else(
        |_| PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"),
        PathBuf::from,
    );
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

/// Whether a file's header is the one the exe opens a conversation from (`Conversation::HasConvHeader` 0x007EF150).
fn exe_header(bytes: &[u8]) -> bool {
    bytes.get(4..8) == Some(b"V4.0") && bytes.get(12..16) == Some(b"CONV") && bytes.get(16..20) == Some(b"V0.1")
}

/// Every conversation of the install with the header the exe opens shall read; a file of another header shall be
/// refused.
#[test]
fn the_installs_conversations_read() {
    let Some(index) = install() else { return };
    let (mut files, mut lines, mut refused, mut named_cuts) = (0usize, 0usize, 0usize, 0usize);
    let mut wrong = Vec::new();
    for name in names(&index, "dlg") {
        let Ok(bytes) = index.read(&name) else { continue };
        files += 1;
        match (Conversation::parse(&bytes), exe_header(&bytes)) {
            (Ok(c), true) => {
                lines += c.lines.iter().flatten().count();
                named_cuts += c
                    .lines
                    .iter()
                    .flatten()
                    .filter(|l| matches!(l.cut, Some(Cut::Named(_))))
                    .count();
            }
            (Err(_), false) => refused += 1,
            (Ok(_), false) => wrong.push(format!("{name}: read with a header the exe does not open")),
            (Err(e), true) => wrong.push(format!("{name}: {e}")),
        }
    }
    println!("{files} conversations, {lines} lines, {named_cuts} cuts by name; {refused} refused for their header");
    assert!(
        wrong.is_empty(),
        "{} faults, the first: {:#?}",
        wrong.len(),
        &wrong[..wrong.len().min(10)]
    );
    assert!(files > 0, "the install has conversations");
}

/// Jowan's conversation in the mage origin: its lines' voice is `bhm100_jowan/VO/<strref>_m`, line 0's 36667; line 0
/// stores its condition's flag 14 and, with no plot, its action's -1, which `LineCondPlotFlag` (0x007EF740) and
/// `GetLineActionPlotFlag` (0x007EFA00) answer as stored.
#[test]
fn jowans_voice_bank_and_first_lines_flags() {
    let Some(index) = install() else { return };
    let c = Conversation::parse(&index.read("bhm100_jowan.dlg").expect("conversation")).expect("parse");
    assert_eq!(c.voice_bank.as_deref(), Some("bhm100_jowan"));
    let first = c.lines[0].as_ref().expect("line 0");
    assert_eq!(first.text.as_ref().map(|t| t.strref), Some(36667));
    assert_eq!(
        (
            first.condition.as_ref().and_then(|c| c.flag),
            first.action.as_ref().and_then(|a| a.flag)
        ),
        (Some(14), Some(-1)),
        "flags as stored (0x007EF7AE, 0x007EFA6E)"
    );
}
