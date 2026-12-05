//! Prints a conversation's lines with their text, conditions and actions, and what follows each:
//! `cargo run --example dialog -- bhm100_child_m_1`.
use daolib_sys::{Conversation, Index, Strings};
fn main() {
    let name = std::env::args().nth(1).expect("a conversation's name");
    let game = std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins");
    let index = Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).unwrap();
    let strings = Strings::build(&index, false).unwrap();
    let conversation = Conversation::parse(&index.read(&format!("{name}.dlg")).unwrap()).unwrap();
    println!("starts {:?}", conversation.starts);
    for (i, line) in conversation.lines.iter().enumerate() {
        let Some(line) = line else { continue };
        let text = strings.lookup(line.text).unwrap_or_default();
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
