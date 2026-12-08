//! Prints a level's rooms and where they place their models: `cargo run --example rooms -- den000d`.
use paragon_assets::{Index, Room};
fn main() {
    let level = std::env::args().nth(1).unwrap_or_else(|| "den000d".into());
    let game = std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins");
    let index = Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).unwrap();
    for name in index
        .names()
        .filter(|n| n.starts_with(&level) && n.ends_with(".rml"))
        .take(12)
    {
        let room = Room::parse(&index.read(&name).unwrap()).unwrap();
        let (at, turn) = room.transform();
        let models = room.models();
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for m in &models {
            for i in 0..3 {
                lo[i] = lo[i].min(m.at[i]);
                hi[i] = hi[i].max(m.at[i]);
            }
        }
        println!(
            "{name}: at {at:?} turn {turn:?}, {} models, placed within {lo:?}..{hi:?}",
            models.len()
        );
        for m in models.iter().take(3) {
            println!(
                "    {} at {:?} scale {} parts {:?}",
                m.file,
                m.at,
                m.scale,
                m.parts.iter().map(|p| (&p.part, &p.atlas)).collect::<Vec<_>>()
            );
        }
    }
}
