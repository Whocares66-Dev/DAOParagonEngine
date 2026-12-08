//! Prints a model's mesh nodes, their chunks' vertex data ranges and materials: `cargo run --example model -- <model>`.
use paragon_assets::{Index, Mao, Mesh, Model, Usage};
fn main() {
    let name = std::env::args().nth(1).unwrap();
    let game = std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins");
    let index = Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).unwrap();
    let model = Model::parse(&index.read(&format!("{name}.mmh")).unwrap()).unwrap();
    let mut file = model.mesh_file();
    if !file.ends_with(".msh") {
        file.push_str(".msh");
    }
    let mesh = Mesh::parse(&index.read(&file).unwrap()).unwrap();
    for node in model.nodes() {
        let Some(m) = node.mesh else { continue };
        let Some(c) = (0..mesh.chunk_count()).find(|&c| mesh.chunk_name(c).eq_ignore_ascii_case(&m.chunk)) else {
            println!("{}: no chunk {}", node.name, m.chunk);
            continue;
        };
        print!(
            "{} chunk {} ({} verts) material {}:",
            node.name,
            m.chunk,
            mesh.vertex_count(c),
            m.material
        );
        for (u, i) in [
            (Usage::Position, 0),
            (Usage::Normal, 0),
            (Usage::TexCoord, 0),
            (Usage::TexCoord, 1),
            (Usage::BlendIndices, 0),
            (Usage::BlendWeight, 0),
            (Usage::Color, 0),
        ] {
            match mesh.floats(c, u, i) {
                Some(v) => {
                    let lo: Vec<f32> = (0..4)
                        .map(|k| v.iter().map(|x| x[k]).fold(f32::MAX, f32::min))
                        .collect();
                    let hi: Vec<f32> = (0..4)
                        .map(|k| v.iter().map(|x| x[k]).fold(f32::MIN, f32::max))
                        .collect();
                    print!(" {u:?}{i} fmt {:?} {lo:.2?}..{hi:.2?};", mesh.format(c, u, i));
                }
                None => print!(" {u:?}{i} none;"),
            }
        }
        println!();
        let mao_name = m.material.trim_end_matches(".mao").to_string();
        match index.read(&format!("{mao_name}.mao")).map(|b| Mao::parse(&b)) {
            Ok(Ok(mao)) => println!(
                "    {} {:?} {:?}",
                mao.material(),
                mao.semantic(),
                mao.textures()
                    .iter()
                    .map(|t| format!("{}={}", t.slot, t.resource))
                    .collect::<Vec<_>>()
            ),
            other => println!("    mao: {:?}", other.err()),
        }
    }
}
