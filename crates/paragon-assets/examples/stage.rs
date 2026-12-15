//! Prints a stage (.stg): its places and cameras, for looking at what a cutscene cuts to:
//! `cargo run --example stage -- meet_duncan`.
use paragon_assets::Index;
use paragon_formats::stage::Stage;
fn main() {
    let name = std::env::args().nth(1).expect("a stage's name");
    let game = paragon_assets::game_install();
    let index = Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).unwrap();
    let name = name.strip_suffix(".stg").unwrap_or(&name);
    let stage = Stage::parse(&index.read(&format!("{name}.stg")).unwrap()).unwrap();
    for p in &stage.places {
        println!(
            "place {:?} at {:?} turn {:?} default camera {:?}",
            p.tag, p.position, p.orientation, p.default_camera
        );
    }
    for c in &stage.cameras {
        println!(
            "camera {:?} at {:?} turn {:?} fov {} from {:?} at {:?} + {:?} type {}",
            c.tag,
            c.position,
            c.orientation,
            c.fov,
            c.looking_from,
            c.looking_at_primary,
            c.looking_at_secondary,
            c.looking_at_type
        );
    }
}
