//! Prints the heights of a level's surfaces under a point (every triangle of every placed model
//! whose footprint holds it), for checking the walk grid's heights against the geometry:
//! `cargo run --example floor -- lak303d 14.5 8.0`.
use daolib_sys::{Index, Mesh, Model, Room, Usage};

fn quat(q: [f32; 4]) -> [f32; 4] {
    let n = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt().max(1e-9);
    [q[0] / n, q[1] / n, q[2] / n, q[3] / n]
}

fn turn(q: [f32; 4], p: [f32; 3]) -> [f32; 3] {
    let (x, y, z, w) = (q[0], q[1], q[2], q[3]);
    let t = [
        2.0 * (y * p[2] - z * p[1]),
        2.0 * (z * p[0] - x * p[2]),
        2.0 * (x * p[1] - y * p[0]),
    ];
    [
        p[0] + w * t[0] + (y * t[2] - z * t[1]),
        p[1] + w * t[1] + (z * t[0] - x * t[2]),
        p[2] + w * t[2] + (x * t[1] - y * t[0]),
    ]
}

/// A transform as a turn, a place and a scale, applied scale, turn, then place.
#[derive(Clone, Copy)]
struct Trs {
    q: [f32; 4],
    t: [f32; 3],
    s: f32,
}

impl Trs {
    fn apply(&self, p: [f32; 3]) -> [f32; 3] {
        let r = turn(self.q, [p[0] * self.s, p[1] * self.s, p[2] * self.s]);
        [r[0] + self.t[0], r[1] + self.t[1], r[2] + self.t[2]]
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let level = &args[1];
    let (px, py): (f32, f32) = (args[2].parse().unwrap(), args[3].parse().unwrap());
    let game = std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins");
    let index = Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).unwrap();
    let mut heights: Vec<(f32, String)> = Vec::new();
    for name in index
        .names()
        .filter(|n| n.starts_with(level.as_str()) && n.ends_with(".rml"))
    {
        let room = Room::parse(&index.read(&name).unwrap()).unwrap();
        let (at, rq) = room.transform();
        let room_t = Trs {
            q: quat(rq),
            t: at,
            s: 1.0,
        };
        for placed in room.models() {
            let Ok(model) = index
                .read(&format!("{}.mmh", placed.file))
                .and_then(|b| Model::parse(&b))
            else {
                continue;
            };
            let mut file = model.mesh_file();
            if !file.ends_with(".msh") {
                file.push_str(".msh");
            }
            let Ok(mesh) = index.read(&file).and_then(|b| Mesh::parse(&b)) else {
                continue;
            };
            let placed_t = Trs {
                q: quat(placed.turn),
                t: placed.at,
                s: placed.scale,
            };
            // Each node's chain of transforms, parents first.
            let nodes = model.nodes();
            let mut chains: Vec<Vec<Trs>> = Vec::with_capacity(nodes.len());
            for node in &nodes {
                let mut chain = node.parent.map(|p| chains[p].clone()).unwrap_or_default();
                chain.push(Trs {
                    q: quat(node.rotation),
                    t: node.translation,
                    s: node.scale,
                });
                chains.push(chain);
            }
            for (node, chain) in nodes.iter().zip(&chains) {
                let Some(m) = &node.mesh else { continue };
                let Some(c) = (0..mesh.chunk_count()).find(|&c| mesh.chunk_name(c).eq_ignore_ascii_case(&m.chunk))
                else {
                    continue;
                };
                let (Some(pos), Ok(idx)) = (mesh.floats(c, Usage::Position, 0), mesh.indices(c)) else {
                    continue;
                };
                let world: Vec<[f32; 3]> = pos
                    .iter()
                    .map(|p| {
                        let mut v = [p[0], p[1], p[2]];
                        for t in chain.iter().rev() {
                            v = t.apply(v);
                        }
                        room_t.apply(placed_t.apply(v))
                    })
                    .collect();
                for tri in idx.as_chunks::<3>().0 {
                    let (a, b, cc) = (world[tri[0] as usize], world[tri[1] as usize], world[tri[2] as usize]);
                    let d = (b[1] - cc[1]) * (a[0] - cc[0]) + (cc[0] - b[0]) * (a[1] - cc[1]);
                    if d.abs() < 1e-9 {
                        continue;
                    }
                    let l1 = ((b[1] - cc[1]) * (px - cc[0]) + (cc[0] - b[0]) * (py - cc[1])) / d;
                    let l2 = ((cc[1] - a[1]) * (px - cc[0]) + (a[0] - cc[0]) * (py - cc[1])) / d;
                    let l3 = 1.0 - l1 - l2;
                    if l1 >= 0.0 && l2 >= 0.0 && l3 >= 0.0 {
                        heights.push((
                            l1 * a[2] + l2 * b[2] + l3 * cc[2],
                            format!("{} {}", placed.file, m.chunk),
                        ));
                    }
                }
            }
        }
    }
    heights.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (z, what) in heights {
        println!("{z:8.3}  {what}");
    }
}
