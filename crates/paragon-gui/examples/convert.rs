//! Converts a movie of the install to a plain SWF: `convert <name.gfx> <out.swf>`.
use paragon_assets::atlas::Atlases;
use paragon_gui::gfx;
use std::path::PathBuf;

fn main() {
    let mut args = std::env::args().skip(1);
    let (name, out) = (args.next().expect("movie name"), args.next().expect("output"));
    let game = std::env::var("PARAGON_GAME").map_or_else(
        |_| r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins".into(),
        PathBuf::from,
    );
    let cache = std::env::temp_dir().join("paragon-index");
    let index = std::sync::Arc::new(paragon_assets::Index::build(&game, None, Some(&cache)).expect("install"));
    let mut atlases = Atlases::new(index.clone());
    println!("{} pictures in atlases", atlases.len());
    let bytes = index.read(&name).expect("movie");
    let (swf, report) = gfx::to_swf(&bytes, &mut |n| atlases.image(n)).expect("convert");
    println!("{report:#?}");
    // A third argument: with the engine bridge's script at its head.
    let swf = if args.next().is_some() {
        paragon_gui::bridge::inject(&swf, &[]).expect("bridge")
    } else {
        swf
    };
    std::fs::write(out, swf).expect("write");
}
