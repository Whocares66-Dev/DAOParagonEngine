//! Prints the clip an animation row plays in a named blend tree, and the clip's length and events:
//! `cargo run --example anim -- ow.anb 100 101 177 178`.
use paragon_assets::{Clip, Index, clip_events};
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let game = std::env::var("PARAGON_GAME")
        .unwrap_or_else(|_| r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins".into());
    let index = Index::build(
        std::path::Path::new(&game),
        None,
        Some(&std::env::temp_dir().join("paragon-index")),
    )
    .unwrap();
    for row in args[2..].iter().filter_map(|r| r.parse::<i32>().ok()) {
        let Some(file) = index.anim_clip_in_tree(&args[1], row) else {
            println!("{row}: none in {}", args[1]);
            continue;
        };
        let length = index
            .read(&file)
            .ok()
            .and_then(|b| Clip::parse(&b).ok())
            .map_or(0.0, |c| c.length);
        let stem = file.strip_suffix(".ani").unwrap_or(&file).to_owned();
        let events = index
            .read(&format!("{stem}.evt"))
            .ok()
            .and_then(|b| clip_events(&b).ok())
            .unwrap_or_default();
        let events: Vec<String> = events
            .iter()
            .map(|e| {
                format!(
                    "{}@{:.2}{}",
                    e.id,
                    e.time,
                    if e.text.is_empty() {
                        String::new()
                    } else {
                        format!(" '{}'", e.text)
                    }
                )
            })
            .collect();
        println!("{row}: {file} {length:.3} s, events {events:?}");
    }
}
