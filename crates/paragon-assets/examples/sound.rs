//! Prints what an area says of its sound: `cargo run --example sound -- <area>`.
use paragon_assets::{Area, Index};
use std::path::PathBuf;
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let game = PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins");
    let index = Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).unwrap();
    let area = Area::parse(&index.read(&format!("{}.are", args[0])).unwrap()).unwrap();
    println!(
        "music {:?} reverb {:?} sounds {}",
        area.music_preset,
        area.reverb_preset,
        area.sounds.len()
    );
    for s in area.sounds.iter().take(60) {
        println!(
            "  {} tag={:?} at {:?} vol {} pitch {} fade {}/{} mult {} cone {}/{}/{} pri {} occ {} active {}",
            s.event,
            s.tag,
            s.at,
            s.volume,
            s.pitch,
            s.fade_in_ms,
            s.fade_out_ms,
            s.max_distance_mult,
            s.cone_inside,
            s.cone_outside,
            s.cone_volume,
            s.priority,
            s.occludable,
            s.active
        );
    }
    for (i, t) in area.triggers.iter().enumerate() {
        println!(
            "trigger {i} kind {} tag {:?} reverb {:?} sounds {} music {:?} at {:?}",
            t.kind,
            t.object.tag,
            t.reverb,
            t.sounds.len(),
            t.music,
            t.object.at
        );
    }
}
