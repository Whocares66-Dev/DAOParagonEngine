//! Lists the conversations with a reply that has an icon (investigate, persuade, intimidate ...), the icon and the
//! reply's text: `cargo run -p paragon-data --example dialog_icons`.
use paragon_assets::Index;
use paragon_data::talk_tables::Talks;
use paragon_formats::conversation::{Conversation, Kind};
use std::sync::Arc;

fn main() {
    let game = std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins");
    let index = Arc::new(Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).unwrap());
    let (talks, _) = Talks::new(index.clone());
    for name in index.names().filter(|n| n.ends_with(".dlg")) {
        let Some(c) = index.read(&name).ok().and_then(|b| Conversation::parse(&b).ok()) else {
            continue;
        };
        for (i, line) in c.lines.iter().enumerate() {
            let Some(line) = line else { continue };
            let icon = line.icon.unwrap_or(0);
            if line.kind == Kind::Player && icon != 0 {
                let text = line
                    .text
                    .as_ref()
                    .and_then(|t| talks.string(t.strref))
                    .unwrap_or_default();
                println!("{name} line {i} icon {icon}: {text:?}");
            }
        }
    }
}
