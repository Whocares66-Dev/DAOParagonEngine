//! Counts, over every room of the install, the placed models by how they take a lightmap (DAOLib dev/MATERIALS.md, "The
//! atlas against the variant"): an atlas list, else an EnvModelInstanceID (the texture variant), else none; the variant's
//! mesh nodes whose material has a RequiresID `mml_tLightmap` and how many of their `lm` + id + MMHID + `.dds` files the
//! install has: `cargo run --example lightmap_variant`. Prints the totals and the areas (rooms' level prefixes) showing it.
use daolib_sys::{Index, Mao, Model, Room};
use std::collections::{BTreeMap, HashMap};

fn main() {
    let game = std::env::var("PARAGON_GAME").map_or_else(
        |_| std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"),
        std::path::PathBuf::from,
    );
    let index = Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).unwrap();
    let mut meshes_of: HashMap<String, Vec<(String, String)>> = HashMap::new();
    let mut requests: HashMap<String, bool> = HashMap::new();
    let (mut rooms, mut placed_total, mut atlased, mut variant, mut variant_with_atlas_less_and_id) = (0, 0, 0, 0, 0);
    let (mut nodes, mut found, mut absent) = (0, 0, 0);
    let mut by_level: BTreeMap<String, usize> = BTreeMap::new();
    let mut files_of: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut shown = 0;
    for name in index.names().filter(|n| n.ends_with(".rml")) {
        let Ok(bytes) = index.read(&name) else { continue };
        let Ok(room) = Room::parse(&bytes) else { continue };
        rooms += 1;
        for placed in room.models() {
            placed_total += 1;
            if !placed.parts.is_empty() {
                atlased += 1;
                continue;
            }
            if placed.instance_id.is_empty() {
                continue;
            }
            variant_with_atlas_less_and_id += 1;
            let meshes = meshes_of.entry(placed.file.clone()).or_insert_with(|| {
                index
                    .read(&format!("{}.mmh", placed.file))
                    .ok()
                    .and_then(|b| Model::parse(&b).ok())
                    .map(|m| {
                        m.nodes()
                            .into_iter()
                            .filter_map(|n| n.mesh.map(|m| (m.part, m.material)))
                            .collect()
                    })
                    .unwrap_or_default()
            });
            let mut takes = false;
            for (part, material) in meshes.iter() {
                let key = material.to_ascii_lowercase();
                let key = key.strip_suffix(".mao").unwrap_or(&key).to_owned();
                let asks = *requests.entry(key.clone()).or_insert_with(|| {
                    index
                        .read(&format!("{key}.mao"))
                        .ok()
                        .and_then(|b| Mao::parse(&b).ok())
                        .is_some_and(|m| {
                            m.textures()
                                .iter()
                                .any(|t| t.requires_id && t.slot.eq_ignore_ascii_case("mml_tLightmap"))
                        })
                });
                if !asks {
                    continue;
                }
                takes = true;
                nodes += 1;
                let file = format!("lm{}{part}.dds", placed.instance_id).to_ascii_lowercase();
                let level = name.split('_').next().unwrap_or(&name).to_owned();
                if index.has(&file) {
                    files_of.entry(level).or_default().0 += 1;
                    found += 1;
                } else {
                    absent += 1;
                    files_of.entry(level).or_default().1 += 1;
                    if shown < 5 {
                        shown += 1;
                        println!("{name}: {} -> {file} is in no archive", placed.file);
                    }
                }
            }
            if takes {
                variant += 1;
                let level = name.split('_').next().unwrap_or(&name).to_owned();
                *by_level.entry(level).or_default() += 1;
            }
        }
    }
    println!(
        "{rooms} rooms, {placed_total} placed models: {atlased} atlased, {variant_with_atlas_less_and_id} with no atlas and an id, \
         {variant} of those with a mesh whose material requests a lightmap ({nodes} nodes: {found} files found, {absent} in no archive)"
    );
    println!("{} levels: {by_level:?}", by_level.len());
    println!("nodes by level (files found, in no archive): {files_of:?}");
}
