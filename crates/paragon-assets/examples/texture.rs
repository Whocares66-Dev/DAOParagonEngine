//! Prints a texture's size and each channel's mean and share above a half, as decoded:
//! `cargo run --example texture -- uh_har_0d.dds`.
use paragon_assets::{Index, Picture};
fn main() {
    let name = std::env::args().nth(1).expect("a texture's name");
    let game = std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins");
    let index = Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).unwrap();
    let bytes = index.read(&name).unwrap();
    println!(
        "{} bytes; header bits {} masks r {:#x} a {:#x}",
        bytes.len(),
        u32::from_le_bytes(bytes[88..92].try_into().unwrap()),
        u32::from_le_bytes(bytes[92..96].try_into().unwrap()),
        u32::from_le_bytes(bytes[104..108].try_into().unwrap())
    );
    match Picture::decode(&bytes, false) {
        Ok(p) => {
            let n = (p.width * p.height) as f32;
            for (c, label) in ["r", "g", "b", "a"].iter().enumerate() {
                let values = p.rgba.iter().skip(c).step_by(4);
                let mean = values.clone().map(|&v| f32::from(v)).sum::<f32>() / n / 255.0;
                let over = values.filter(|&&v| v > 127).count() as f32 / n;
                println!(
                    "{}x{} {label}: mean {mean:.3}, over a half {over:.3}",
                    p.width, p.height
                );
            }
        }
        Err(e) => println!("not decoded: {e}"),
    }
}
