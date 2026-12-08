//! Prints a clip's non-rotation channels beside the model's rest translation of each node:
//! `cargo run --example clip -- mov.walkf.ani hm_arm_hvya_0`.
use paragon_assets::{Clip, Index, Model};
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let game = std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins");
    let index = Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).unwrap();
    let clip = Clip::parse(&index.read(&args[1]).unwrap()).unwrap();
    let model = Model::parse(&index.read(&format!("{}.mmh", args[2])).unwrap()).unwrap();
    let nodes = model.nodes();
    for c in clip.channels.iter().filter(|c| !c.is_rotation) {
        let rest = nodes
            .iter()
            .find(|n| n.name.eq_ignore_ascii_case(&c.node))
            .map(|n| (n.translation, n.parent.map(|p| nodes[p].name.clone())));
        let first = c.keys.first().map(|k| k.1);
        let last = c.keys.last().map(|k| k.1);
        println!(
            "{} {}: {} keys, first {:?} last {:?}; model rest {:?}",
            c.node,
            c.what,
            c.keys.len(),
            first,
            last,
            rest
        );
    }
    let r = clip.channels.iter().find(|c| c.is_rotation && c.node == "pelvis");
    if let (Some(r), Some(n)) = (r, nodes.iter().find(|n| n.name.eq_ignore_ascii_case("pelvis"))) {
        println!("pelvis rotation first {:?}; model rest {:?}", r.keys[0].1, n.rotation);
    }
}
