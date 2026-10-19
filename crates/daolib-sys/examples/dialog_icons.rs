//! Lists the conversations with a reply that has an icon (investigate, persuade, intimidate ...), the icon and the
//! reply's text: `cargo run --example dialog_icons`.
use daolib_sys::{Conversation, Index, Talk};
fn main() {
    let game = std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins");
    let index = Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).unwrap();
    let mut talks: Vec<Talk> = [
        r"packages\core\data\talktables\core_en-us.tlk",
        r"modules\single player\data\talktables\singleplayer_en-us.tlk",
    ]
    .iter()
    .filter_map(|p| std::fs::read(game.join(p)).ok().and_then(|b| Talk::parse(&b).ok()))
    .collect();
    for name in index.names().filter(|n| n.ends_with(".dlg")) {
        let Ok(c) = index.read(&name).and_then(|b| Conversation::parse(&b)) else {
            continue;
        };
        for (i, line) in c.lines.iter().enumerate() {
            let Some(line) = line else { continue };
            if line.player && line.icon != 0 {
                let text = talks.iter_mut().find_map(|t| t.string(line.text)).unwrap_or_default();
                println!("{name} line {i} icon {}: {text:?}", line.icon);
            }
        }
    }
}
