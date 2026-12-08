//! Prints the pass a material definition draws a semantic with: its shaders and render state:
//! `cargo run --example pass -- Eye.mat Eyelash`.
use paragon_assets::Materials;
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let game = std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins");
    let materials = Materials::open(&game).unwrap();
    for pair in args[1..].chunks(2) {
        match materials.pass(&pair[0], pair.get(1).map_or("", String::as_str)) {
            Ok(p) => println!(
                "{} {:?}: vs {} ps {} state {} class {}",
                pair[0],
                pair.get(1),
                p.vertex_shader,
                p.pixel_shader,
                p.state,
                p.render_class
            ),
            Err(e) => println!("{} {:?}: {e}", pair[0], pair.get(1)),
        }
        if let Ok(p) = materials.pass(&pair[0], pair.get(1).map_or("", String::as_str)) {
            for parameter in p.parameters.iter().filter(|p| !p.internal) {
                println!("    {} ({}) = {:?}", parameter.name, parameter.kind, parameter.default);
            }
        }
    }
}
