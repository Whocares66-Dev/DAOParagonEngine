//! Lists the conversations with a reply that has an icon (investigate, persuade, intimidate ...), the icon and the
//! reply's text: `cargo run --example dialog_icons`.
use daolib_sys::{Conversation, Index, Strings};
fn main() {
    let game = std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins");
    let index = Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).unwrap();
    let strings = Strings::build(&index, false).unwrap();
    for name in index.names().filter(|n| n.ends_with(".dlg")) {
        let Ok(c) = index.read(&name).and_then(|b| Conversation::parse(&b)) else {
            continue;
        };
        for (i, line) in c.lines.iter().enumerate() {
            let Some(line) = line else { continue };
            if line.player && line.icon != 0 {
                let text = strings.lookup(line.text).unwrap_or_default();
                println!("{name} line {i} icon {}: {text:?}", line.icon);
            }
        }
    }
}
