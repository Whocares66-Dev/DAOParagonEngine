//! A line's face at some times, and the head model's actor: `cargo run --example face -- 36658_m humanmale hm_uhm_basa_0 [t...]`
//! prints the actor's bones, the animation's length, the head's MMHFacialAnimationBlueprintName (6248) and, at each
//! time, the bones that move.
use paragon_assets::{FaceActor, FaceSet, Index};
use paragon_formats::gff4;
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
    let set = FaceSet::parse(&index.read(&format!("{}.fxe", args[1])).unwrap()).unwrap();
    let actor = FaceActor::parse(&index.read(&format!("{}.fxa", args[2])).unwrap()).unwrap();
    println!("bones: {:?}", actor.bone_names());
    for a in 0..set.anim_count() {
        println!(
            "anim {} starts {} ends {}",
            set.anim_name(a),
            set.anim_start(a),
            set.anim_end(a)
        );
    }
    let head_bytes = index.read(&format!("{}.mmh", args[3])).unwrap();
    let head = gff4::File::parse(&head_bytes).unwrap();
    println!("blueprint: {:?}", head.root().and_then(|r| r.string(6248)));
    for t in args[4..].iter().map(|t| t.parse::<f32>().unwrap()) {
        let face = actor.evaluate(&set, 0, t).unwrap();
        println!("t={t} emotions {:?}", face.emotions);
        for (name, b) in actor.bone_names().iter().zip(&face.bones) {
            let moved =
                b.rotation_delta[..3].iter().any(|v| v.abs() > 1e-4) || b.position_delta.iter().any(|v| v.abs() > 1e-6);
            if moved {
                println!("  {name}: rot {:?} move {:?}", b.rotation_delta, b.position_delta);
            }
        }
    }
}
