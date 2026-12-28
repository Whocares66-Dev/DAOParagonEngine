//! Project the sparse Vulkan cache onto original UV charts. This exports linear
//! float RGBA (alpha 1 observed, 0.5 dilated, 0 unknown), never game overrides.
mod charts;
use bevy::math::{Mat4, Quat, Vec3};
use paragon_assets::{Index, Room};
use std::{io::Write, path::Path};
fn sample(cells: &[u32], p: Vec3, n: Vec3) -> Option<[f32; 4]> {
    let a = n.abs();
    let f = if a.z > a.x.max(a.y) {
        2
    } else if a.y > a.x {
        1
    } else {
        0
    };
    let chart = f as u32 * 2 + if n[f] > 0. { 2 } else { 1 };
    let [x, y, z] = (p * 8.).floor().as_ivec3().as_uvec3().to_array();
    let mut h =
        x.wrapping_mul(73856093) ^ y.wrapping_mul(19349663) ^ z.wrapping_mul(83492791) ^ chart.wrapping_mul(2654435761);
    h = (h ^ (h >> 16)).wrapping_mul(2246822519);
    let key = (h ^ (h >> 13)) | 1;
    let i = ((key >> 1) % 1048576) as usize * 8;
    if cells[i] != key || cells[i + 1] < 2 {
        return None;
    }
    let rgb = |j: usize| cells[i + j] as f32 / (65536. * cells[i + 1] as f32);
    Some([rgb(2), rgb(3), rgb(4), 1.])
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    let index = Index::build(&paragon_assets::game_install(), None, None).unwrap();
    let room = Room::parse(&index.read(&args[1]).unwrap()).unwrap();
    let (at, turn) = room.transform();
    let model = Mat4::from_rotation_x(-std::f32::consts::FRAC_PI_2)
        * Mat4::from_rotation_translation(Quat::from_array(turn), Vec3::from_array(at));
    let cells = if args.len() > 3 {
        let buf = std::fs::read(&args[2]).unwrap();
        assert_eq!(buf.len(), 1 << 25);
        buf.chunks_exact(4)
            .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    let pages = charts::charts(&index, &room);
    println!(
        "{} charts, {} triangles",
        pages.len(),
        pages.values().map(|p| p.tris.len()).sum::<usize>()
    );
    for (name, page) in pages {
        let w = page.src.width as usize * 2;
        let h = page.src.height as usize * 2;
        let jobs = charts::receivers(&page, false);
        println!("{name} {w}x{h} unique {}", jobs.len());
        if cells.is_empty() {
            continue;
        }
        let mut pixels = vec![[0_f32; 4]; w * h];
        let mut normals = vec![Vec3::ZERO; w * h];
        let mut points = vec![Vec3::ZERO; w * h];
        for (i, data) in &jobs {
            let p = model.transform_point3(Vec3::from_slice(data));
            let n = model.transform_vector3(Vec3::from_slice(&data[4..]));
            points[*i] = p;
            normals[*i] = n;
            if let Some(rgb) = sample(&cells, p, n) {
                pixels[*i] = rgb;
            }
        }
        let observed = pixels.iter().filter(|p| p[3] > 0.).count();
        if observed == 0 {
            continue;
        }
        // Only bridge one texel within the same tangent plane, never cross
        // differently oriented packed charts or extend data into empty space.
        let mut filled = 0;
        for (i, _) in &jobs {
            if pixels[*i][3] > 0. {
                continue;
            }
            for j in [i.wrapping_sub(1), i + 1, i.wrapping_sub(w), i + w] {
                if j >= pixels.len() || (*i % w).abs_diff(j % w) > 1 || pixels[j][3] != 1. {
                    continue;
                }
                if points[*i].distance(points[j]) < 0.18 && normals[*i].dot(normals[j]) > 0.96 {
                    pixels[*i] = pixels[j];
                    pixels[*i][3] = 0.5;
                    filled += 1;
                    break;
                }
            }
        }
        println!("observed {observed}, dilated {filled}");
        let dir = Path::new(&args[3]);
        std::fs::create_dir_all(dir).unwrap();
        let mut file =
            std::io::BufWriter::new(std::fs::File::create_new(dir.join(format!("{name}-{w}x{h}.rgba32f"))).unwrap());
        for value in pixels.into_iter().flatten() {
            file.write_all(&value.to_le_bytes()).unwrap();
        }
        file.flush().unwrap();
    }
}
