//! Prints a head morph's tint files and its mesh nodes' material parameters, and a tint file's ten
//! vectors beside them: `cargo run --example morph -- gen00fl_alistair.mor t3_har_dbl`.
use paragon_assets::{Index, Morph};
use paragon_formats::gff4;
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let game = std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins");
    let index = Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).unwrap();
    let morph = Morph::parse(&index.read(&args[1]).unwrap()).unwrap();
    println!("parts {:?}\ntints {:?}", morph.parts, morph.tints);
    for (bone, at) in &morph.bones {
        println!("bone {bone}: {at:.5?}");
    }
    for (node, p) in &morph.parameters {
        println!("{node}:");
        for (name, texture) in &p.textures {
            println!("  {name} = {texture}");
        }
        for (name, values) in &p.vectors {
            println!("  {name} ({}):", values.len());
            for v in values {
                println!("    {v:.3?}");
            }
        }
        for (name, value) in &p.floats {
            println!("  {name} = {value:.3}");
        }
    }
    for tint in args.iter().skip(2) {
        let bytes = index.read(&format!("{tint}.tnt")).unwrap();
        let file = gff4::File::parse(&bytes).unwrap();
        let root = file.root();
        println!("{tint}.tnt:");
        for label in 14000..14010 {
            let floats = root.and_then(|r| r.floats(label));
            println!("  {label}: {:.3?}", floats.as_deref().unwrap_or_default());
        }
    }
}
