//! Prints a conversation's lines with their text, conditions and actions, and what follows each:
//! `cargo run -p paragon-data --example dialog -- bhm100_child_m_1`.
use paragon_assets::Index;
use paragon_data::talk_tables::Talks;
use paragon_formats::conversation::{Conversation, Kind};
use std::sync::Arc;

fn main() {
    let name = std::env::args().nth(1).expect("a conversation's name");
    let game = paragon_assets::game_install();
    let index = Arc::new(Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).unwrap());
    let (talks, _) = Talks::new(index.clone());
    let conversation = Conversation::parse(&index.read(&format!("{name}.dlg")).unwrap()).unwrap();
    println!("starts {:?}", conversation.starts);
    for (i, line) in conversation.lines.iter().enumerate() {
        let Some(line) = line else { continue };
        let text = line
            .text
            .as_ref()
            .and_then(|t| talks.string(t.strref))
            .unwrap_or_default();
        println!(
            "{i} {} {}: {text:?} -> {:?}{}{}",
            if line.kind == Kind::Player { "PC " } else { "NPC" },
            line.speaker.as_deref().unwrap_or_default(),
            line.children,
            if line.ambient.unwrap_or(0) != 0 { " ambient" } else { "" },
            match line.visibility {
                Some(1) => " once",
                Some(2) => " once-a-game",
                _ => "",
            }
        );
        if let Some(condition) = &line.condition {
            println!("    if {condition:?}");
        }
        if let Some(action) = &line.action {
            println!("    do {action:?}");
        }
        if line.cut.is_some()
            || line.skip.unwrap_or(0) != 0
            || line.stage_name.as_deref().is_some_and(|s| !s.is_empty())
        {
            println!(
                "    cut {:?} skip {:?} novo {:?} stage {:?} here {:?} fast {:?}",
                line.cut,
                line.skip,
                line.no_vo_in_game,
                line.stage_name,
                line.stage_at_current_location,
                line.fast_path
            );
        }
    }
}
