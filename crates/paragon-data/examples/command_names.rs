//! Writes crates/paragon-core/src/scripting/commands/names.rs: one named constant per script command, from the game's script.ldf (its
//! function table, by number and name) and EXE_ONLY (what the exe registers that the ldf lacks): `cargo run -p paragon-data --example command_names`, or with a path to write
//! elsewhere. A name is the ldf's, CamelCase turned to SCREAMING_SNAKE (LoadCutscene -> LOAD_CUTSCENE); where two
//! commands come to one name each has its number appended (`_<number>`), and the doc says so.
use paragon_assets::{Index, ldf_functions};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// CamelCase to SCREAMING_SNAKE: an underscore before an upper-case letter that follows a lower-case letter or digit,
/// or that starts a word after an acronym (`GUIOpen` -> `GUI_OPEN`); anything not alphanumeric is an underscore.
fn screaming(name: &str) -> String {
    let c: Vec<char> = name.chars().collect();
    let mut out = String::new();
    for (i, &ch) in c.iter().enumerate() {
        if !ch.is_ascii_alphanumeric() {
            if !out.ends_with('_') {
                out.push('_');
            }
            continue;
        }
        if ch.is_ascii_uppercase() && i > 0 && c[i - 1].is_ascii_alphanumeric() {
            let prev = c[i - 1];
            // An acronym's plural keeps its `s` (`IDs` -> `IDS`); a digit does not split (`M2DA` stays one word).
            let plural = c.get(i + 1) == Some(&'s') && !c.get(i + 2).is_some_and(char::is_ascii_lowercase);
            let next_lower = c.get(i + 1).is_some_and(char::is_ascii_lowercase) && !plural;
            if (prev.is_ascii_lowercase() || (prev.is_ascii_uppercase() && next_lower)) && !out.ends_with('_') {
                out.push('_');
            }
        }
        out.push(ch.to_ascii_uppercase());
    }
    let mut name = out.trim_matches('_').to_string();
    if name.starts_with(|ch: char| ch.is_ascii_digit()) {
        name.insert(0, '_');
    }
    name
}

/// Commands the exe registers (InitializeCommands 0x00675210) that script.ldf does not list, with the names Paragon's
/// readings give them (each cited where its handler is ported): the table holds them beside the ldf's.
const EXE_ONLY: &[(i32, &str)] = &[
    (396, "AddToParty"),
    (397, "RemoveFromParty"),
    (398, "GetPartySize"),
    (443, "GetConversationEntryParameter"),
    (822, "AddItemSubItem"),
    (823, "RemoveItemSubItem"),
    (859, "GetAbilityList"),
    (860, "RequestTarget"),
    (861, "SetPlotActionCooldown"),
    (862, "IsPackageLoaded"),
];

fn main() {
    let out = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "crates/paragon-core/src/scripting/commands/names.rs".into());
    let game = std::env::var_os("PARAGON_GAME").map_or_else(
        || std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"),
        std::path::PathBuf::from,
    );
    let index = Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).unwrap();
    let functions = ldf_functions(&index.read("script.ldf").unwrap()).unwrap();
    let mut by_number: BTreeMap<i32, String> = BTreeMap::new();
    for f in functions {
        by_number.insert(f.number, f.name);
    }
    let exe_only: Vec<i32> = EXE_ONLY.iter().map(|&(n, _)| n).collect();
    for &(number, name) in EXE_ONLY {
        assert!(
            by_number.insert(number, name.to_string()).is_none(),
            "{number} is in script.ldf"
        );
    }
    let mut count: BTreeMap<String, usize> = BTreeMap::new();
    for name in by_number.values() {
        *count.entry(screaming(name)).or_default() += 1;
    }
    let mut text = String::from(
        "//! The script commands by number, named as the game's script.ldf names them (its function table).\n\
         //!\n\
         //! Generated: `cargo run -p paragon-data --example command_names` writes this file; do not edit it. A name is the\n\
         //! ldf's, CamelCase turned to SCREAMING_SNAKE; where two commands come to one name, each has its number appended.\n\
         //! A command number in code is one of these, never a bare number.

",
    );
    for (number, name) in &by_number {
        let mut id = screaming(name);
        let clash = count[&id] > 1;
        if clash {
            id = format!("{id}_{number}");
        }
        let number = u16::try_from(*number).expect("a command number is 16 bits");
        let listed = if exe_only.contains(&i32::from(number)) {
            ", registered by the exe, not in script.ldf"
        } else {
            ""
        };
        let note = if clash {
            " (its name came to another command's: the number is appended)"
        } else {
            ""
        };
        writeln!(
            text,
            "/// Script command {number}, {name}{listed}{note}.\npub const {id}: u16 = {number};"
        )
        .unwrap();
    }
    std::fs::write(&out, text).unwrap();
    println!("{} commands written to {out}", by_number.len());
}
