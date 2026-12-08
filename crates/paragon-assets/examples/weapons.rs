//! Prints the weapons a creature template is drawn with: `cargo run --example weapons -- bhm100cr_door_templar_1`.
use paragon_assets::{Index, Resolved};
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
    for name in &args[1..] {
        let utc = index.read(&format!("{name}.utc")).unwrap();
        let r = Resolved::resolve(&index, &utc).unwrap();
        for w in &r.weapons {
            println!("{name}: {} sheathed {} drawn {}", w.model, w.sheathed, w.drawn);
        }
    }
}
