//! The camera's clearance test (#336) over a level's static physics: a 0.25 m sphere (a capsule of no length, as core
//! takes a sphere) at heights above a point, under the camera's mask 0x1024 and each of its bits apart, to find what a
//! tactical camera place touches: `cargo run --example sphere_probe -- <level> <x> <y>`.
use daolib_sys::{Collision, Grid, Index};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let level = &args[1];
    let (x, y): (f32, f32) = (args[2].parse().unwrap(), args[3].parse().unwrap());
    let game = std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins");
    let index = Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).unwrap();
    let bytes = match index.read(&format!("{level}.opf")) {
        Ok(opf) => opf,
        Err(_) => {
            let arl = index.read(&format!("{level}.arl")).expect("the level's .opf or .arl");
            Grid::parse(&arl).expect("the .arl").collision
        }
    };
    let mut collision = Collision::new();
    let shapes = collision.add_level(&bytes).expect("added");
    println!("{level}: {shapes} shapes, {} triangles", collision.triangle_count());
    let ground = collision
        .cast([x, y, 500.0], [x, y, -500.0], 0x20)
        .map(|h| h.point[2])
        .unwrap_or(0.0);
    println!("ground at {ground:.2}");
    for step in 0..16 {
        let z = ground + 1.0 + step as f32 * 2.0;
        let at = [x, y, z];
        let meets: Vec<String> = [0x1024u32, 0x4, 0x20, 0x1000]
            .iter()
            .map(|&m| format!("{m:#x}:{}", u8::from(collision.overlaps_capsule(at, 0.25, 0.0, 0.0, m))))
            .collect();
        println!("z {z:6.2}  {}", meets.join("  "));
    }
    // A 60 m square about the point, every 2 m, 18 m above the ground under each place: how many places touch.
    let (mut places, mut touching) = (0, 0);
    for i in -15..=15 {
        for j in -15..=15 {
            let (px, py) = (x + i as f32 * 2.0, y + j as f32 * 2.0);
            let Some(floor) = collision.cast([px, py, 500.0], [px, py, -500.0], 0x20) else {
                continue;
            };
            places += 1;
            if collision.overlaps_capsule([px, py, floor.point[2] + 18.0], 0.25, 0.0, 0.0, 0x1024) {
                touching += 1;
                println!("touching at ({px:.1}, {py:.1}, {:.1})", floor.point[2] + 18.0);
            }
        }
    }
    println!("{touching} of {places} places 18 m up touch");
}
