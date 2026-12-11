//! The party pool of saved games, with each member's stats: `cargo run --example party_stats -- Hero/Slot_1 [more]`.
//! A save with no argument list gives every save of the profile (one line each).

use paragon_assets::save::{characters_dir, find_save};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let verbose = !args.is_empty();
    let mut paths = Vec::new();
    if args.is_empty() {
        if let Some(root) = characters_dir() {
            for c in std::fs::read_dir(root).into_iter().flatten().flatten() {
                for s in std::fs::read_dir(c.path().join("Saves"))
                    .into_iter()
                    .flatten()
                    .flatten()
                {
                    if let Some(f) = paragon_assets::save::slot_file(&s.path()) {
                        paths.push((
                            format!(
                                "{}/{}",
                                c.file_name().to_string_lossy(),
                                s.file_name().to_string_lossy()
                            ),
                            f,
                        ));
                    }
                }
            }
        }
    } else {
        for a in &args {
            paths.push((a.clone(), find_save(a).expect("no such save")));
        }
    }
    for (name, path) in paths {
        let Ok(save) = paragon_data::savegame::open(&path) else {
            continue;
        };
        let mut line = String::new();
        let all: Vec<_> = save
            .hero
            .iter()
            .chain(save.party.iter().flat_map(|p| p.pool.iter()))
            .collect();
        for m in all {
            if verbose {
                println!(
                    "{name} {} state {} auto {} stats {:?}",
                    m.template.as_deref().unwrap_or(""),
                    m.follower_state.unwrap_or(0),
                    m.auto_level_up.unwrap_or(0),
                    m.stats
                        .iter()
                        .map(|s| (s.property, s.base, s.modifier, s.current))
                        .collect::<Vec<_>>()
                );
                println!(
                    "   talents {:?}\n   skills {:?}\n   spells {:?} classranks {:?}",
                    m.talents, m.skills, m.spells, m.class_ranks
                );
            } else {
                line += &format!(
                    " {}:{}",
                    m.template.as_deref().unwrap_or(""),
                    m.follower_state.unwrap_or(0)
                );
            }
        }
        if !verbose {
            println!("{name}:{line}");
        }
    }
}
