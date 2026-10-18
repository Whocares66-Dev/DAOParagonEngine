//! Prints a conversation's lines with their text, conditions and actions, and what follows each:
//! `cargo run --example dialog -- bhm100_child_m_1`.
use daolib_sys::{Conversation, Index, Talk};
fn main() {
    let name = std::env::args().nth(1).expect("a conversation's name");
    let game = std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins");
    let index = Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).unwrap();
    let mut talks: Vec<Talk> = [
        r"packages\core\data\talktables\core_en-us.tlk",
        r"modules\single player\data\talktables\singleplayer_en-us.tlk",
    ]
    .iter()
    .filter_map(|p| std::fs::read(game.join(p)).ok().and_then(|b| Talk::parse(&b).ok()))
    .collect();
    let conversation = Conversation::parse(&index.read(&format!("{name}.dlg")).unwrap()).unwrap();
    println!("starts {:?}", conversation.starts);
    for (i, line) in conversation.lines.iter().enumerate() {
        let Some(line) = line else { continue };
        let text = talks.iter_mut().find_map(|t| t.string(line.text)).unwrap_or_default();
        println!(
            "{i} {} {}: {text:?} -> {:?}{}{}",
            if line.player { "PC " } else { "NPC" },
            line.speaker,
            line.children,
            if line.ambient { " ambient" } else { "" },
            match line.visibility {
                1 => " once",
                2 => " once-a-game",
                _ => "",
            }
        );
        if !line.condition.is_empty() {
            println!("    if {:?}", line.condition);
        }
        if !line.action.is_empty() {
            println!("    do {:?}", line.action);
        }
    }
}
