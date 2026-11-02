//! Counts, over every room of the install, the meshes whose lightmap part is found differently by an exact name and by a
//! name without case (the engine compares exactly, 0x00548943): `cargo run --example lightmap_case`. Prints the totals and
//! the first few meshes that differ.
use daolib_sys::{Index, Model, Room};
use std::collections::HashMap;

fn main() {
    let game = std::env::var("PARAGON_GAME").map_or_else(
        |_| std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"),
        std::path::PathBuf::from,
    );
    let index = Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).unwrap();
    let mut meshes_of: HashMap<String, Vec<String>> = HashMap::new();
    let (mut rooms, mut placed_with_parts, mut meshes, mut differ, mut exact_only) = (0, 0, 0, 0, 0);
    let mut shown = 0;
    for name in index.names().filter(|n| n.ends_with(".rml")) {
        let Ok(bytes) = index.read(&name) else { continue };
        let Ok(room) = Room::parse(&bytes) else { continue };
        rooms += 1;
        for placed in room.models() {
            if placed.parts.is_empty() {
                continue;
            }
            placed_with_parts += 1;
            let parts = meshes_of.entry(placed.file.clone()).or_insert_with(|| {
                index
                    .read(&format!("{}.mmh", placed.file))
                    .ok()
                    .and_then(|b| Model::parse(&b).ok())
                    .map(|m| m.nodes().into_iter().filter_map(|n| n.mesh.map(|m| m.part)).collect())
                    .unwrap_or_default()
            });
            for mesh in parts.iter() {
                meshes += 1;
                let ci = placed.parts.iter().find(|p| p.part.eq_ignore_ascii_case(mesh));
                let exact = placed.parts.iter().find(|p| p.part == *mesh);
                if ci.map(|p| &p.part) != exact.map(|p| &p.part) {
                    differ += 1;
                    if exact.is_none() {
                        exact_only += 1;
                    }
                    if shown < 10 {
                        shown += 1;
                        println!(
                            "{name}: {} mesh part {mesh:?} found as {:?}, exactly {:?}",
                            placed.file,
                            ci.map(|p| &p.part),
                            exact.map(|p| &p.part)
                        );
                    }
                }
            }
        }
    }
    println!(
        "{rooms} rooms, {placed_with_parts} placed models with parts, {meshes} meshes looked up, {differ} found differently ({exact_only} found only without case)"
    );
}
