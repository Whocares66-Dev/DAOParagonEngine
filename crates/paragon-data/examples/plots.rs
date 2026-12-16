//! Every plot of the install with its GUID, script and flags (id, name, journal text):
//! `cargo run -p paragon-data --example plots` (a QA aid: a conversation names its plots by GUID).
use paragon_assets::Index;
use paragon_formats::plot::plots;

fn main() {
    let game = paragon_assets::game_install();
    let index = Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).unwrap();
    let mut names: Vec<String> = index.names().filter(|n| n.ends_with(".plo")).collect();
    names.sort();
    for name in names {
        let Ok(bytes) = index.read(&name) else { continue };
        let Ok(found) = plots(&bytes) else { continue };
        for plot in found {
            println!(
                "PLOT {name} guid={} script={} parent={}",
                plot.guid.as_deref().unwrap_or(""),
                plot.script.as_deref().unwrap_or(""),
                plot.parent.as_deref().unwrap_or("")
            );
            for flag in &plot.flags {
                let journal = flag.journal.as_ref().map_or_default(|j| j.text.replace('\n', " "));
                println!(
                    "  {} {} reward={:?} ends={:?} journal={:?}",
                    flag.id.unwrap_or(-1),
                    flag.name.as_deref().unwrap_or(""),
                    flag.reward,
                    flag.ends_plot,
                    journal.chars().take(160).collect::<String>()
                );
            }
        }
    }
}
