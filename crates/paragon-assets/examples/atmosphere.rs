//! Prints a level's frame effects, atmosphere and clouds (its .arl's AtmoData and CloudData, as core reads them) and
//! its sky dome: `cargo run --example atmosphere -- oth000d`.
use paragon_assets::{Index, LevelLayout};
fn main() {
    let level = std::env::args().nth(1).expect("a level's name");
    let game = paragon_assets::game_install();
    let index = Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).unwrap();
    let layout = LevelLayout::parse(&index.read(&format!("{level}.arl")).unwrap()).unwrap();
    println!("sky dome {:?}", layout.sky_dome);
    for (name, values) in &layout.atmosphere {
        println!("{name:32} {values:?}");
    }
    for effect in &layout.effects {
        println!("effect {} {:?}", effect.name, effect.parameters);
    }
}
