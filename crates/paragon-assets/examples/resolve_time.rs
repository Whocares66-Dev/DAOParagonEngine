//! Times a creature template's read: `cargo run --release --example resolve_time -- bhm600cr_valor gen00fl_alistair`.
//! Prints the first resolve (tables and worksheets cold) and the mean of 200 more, in milliseconds.
use paragon_assets::{Index, Resolved};
use std::time::Instant;
fn main() {
    let game = std::env::var("PARAGON_GAME")
        .unwrap_or_else(|_| r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins".into());
    let index = Index::build(
        std::path::Path::new(&game),
        None,
        Some(&std::env::temp_dir().join("paragon-index")),
    )
    .unwrap();
    for name in std::env::args().skip(1) {
        let utc = index.read(&format!("{name}.utc")).unwrap();
        let t = Instant::now();
        Resolved::resolve(&index, &utc).unwrap();
        let first = t.elapsed().as_secs_f64() * 1e3;
        let t = Instant::now();
        for _ in 0..200 {
            Resolved::resolve(&index, &utc).unwrap();
        }
        let warm = t.elapsed().as_secs_f64() * 1e3 / 200.0;
        println!("{name}: first {first:.2} ms, warm mean {warm:.3} ms");
    }
}
