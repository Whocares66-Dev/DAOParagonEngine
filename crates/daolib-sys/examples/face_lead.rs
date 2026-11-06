//! How long a line's face begins before its voice: `cargo run --example face_lead -- 36400 36700` scans the strrefs in that
//! range for `<strref>_m.fxe` and prints each animation's earliest key (the face's start, negative) and the median over
//! them. The face player starts the voice once the face's own time is past 0 (FxActorInstance::Tick 0x00A0BAF0).
use daolib_sys::{FaceSet, Index};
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
    let (from, to): (u32, u32) = (args[1].parse().unwrap(), args[2].parse().unwrap());
    let mut starts = Vec::new();
    for n in from..to {
        let Ok(bytes) = index.read(&format!("{n}_m.fxe")) else {
            continue;
        };
        let Ok(set) = FaceSet::parse(&bytes) else { continue };
        if set.anim_count() > 0 {
            starts.push(set.anim_start(0));
        }
    }
    starts.sort_by(|a, b| a.total_cmp(b));
    println!("{} faces", starts.len());
    if !starts.is_empty() {
        let q = |f: f32| starts[((starts.len() - 1) as f32 * f) as usize];
        println!(
            "start min {} q10 {} median {} q90 {} max {}",
            starts[0],
            q(0.1),
            q(0.5),
            q(0.9),
            starts[starts.len() - 1]
        );
    }
}
