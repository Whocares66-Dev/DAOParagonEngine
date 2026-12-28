use bevy::math::{Mat4, Quat, Vec2, Vec3, Vec4};
use paragon_assets::{Index, Mesh, Model, Picture, Room, Usage};
use std::collections::BTreeMap;
pub struct Tri {
    pub p: [Vec3; 3],
    pub uv: [Vec2; 3],
    pub n: Vec3,
    pub small: bool,
}
pub struct Page {
    pub src: Picture,
    pub tris: Vec<Tri>,
}
pub fn fetch(im: &Picture, uv: Vec2) -> Vec4 {
    let size = Vec2::new(im.width as f32, im.height as f32);
    let p = (uv * size - Vec2::splat(0.5)).clamp(Vec2::ZERO, size - Vec2::ONE);
    let s = p.floor().as_uvec2();
    let get = |x: u32, y: u32| {
        let offset = 4 * (y.min(im.height - 1) * im.width + x.min(im.width - 1)) as usize;
        let c = &im.rgba[offset..offset + 4];
        Vec4::new(c[0] as f32, c[1] as f32, c[2] as f32, c[3] as f32)
    };
    get(s.x, s.y)
        .lerp(get(s.x + 1, s.y), p.x.fract())
        .lerp(get(s.x, s.y + 1).lerp(get(s.x + 1, s.y + 1), p.x.fract()), p.y.fract())
}
pub fn charts(index: &Index, room: &Room) -> BTreeMap<String, Page> {
    let mut pages = BTreeMap::<String, Page>::new();
    for obj in room.models() {
        if obj.parts.is_empty() {
            continue;
        }
        let Ok(m) = index.read(&format!("{}.mmh", obj.file)).and_then(|b| Model::parse(&b)) else {
            continue;
        };
        let base = Mat4::from_scale_rotation_translation(
            Vec3::splat(obj.scale),
            Quat::from_array(obj.turn),
            Vec3::from_array(obj.at),
        );
        let mut transforms = Vec::new();
        for (i, node) in m.nodes().iter().enumerate() {
            let xform = node.parent.and_then(|j| transforms.get(j)).copied().unwrap_or(base)
                * Mat4::from_scale_rotation_translation(
                    Vec3::splat(node.scale),
                    Quat::from_array(node.rotation),
                    Vec3::from_array(node.translation),
                );
            transforms.push(xform);
            let Some(part) = &node.mesh else { continue };
            if m.mesh_default_hidden(i) || !part.bones_used.is_empty() {
                continue;
            }
            let Some(map) = obj.parts.iter().find(|p| p.part == part.part) else {
                continue;
            };
            let Some(file) = m.mesh_file_for(i) else { continue };
            let path = format!("{}.msh", file.trim_end_matches(".msh"));
            let Ok(mesh) = index.read(&path).and_then(|b| Mesh::parse(&b)) else {
                continue;
            };
            let Some(c) = (0..mesh.chunk_count()).find(|&c| mesh.chunk_name(c).eq_ignore_ascii_case(&part.chunk))
            else {
                continue;
            };
            let (Some(pos), Some(tex), Ok(ix)) = (
                mesh.floats(c, Usage::Position, 0),
                mesh.floats(c, Usage::TexCoord, 1),
                mesh.indices(c),
            ) else {
                continue;
            };
            let normals = mesh.floats(c, Usage::Normal, 0);
            let name = map.atlas.to_lowercase();
            if !name.ends_with(".dds") || name.contains(['/', '\\', ':']) {
                continue;
            }
            if !pages.contains_key(&name) {
                let Ok(src) = index.read(&name).and_then(|b| Picture::decode(&b, false)) else {
                    continue;
                };
                if src.width == 0 || src.height == 0 || src.width > 2048 || src.height > 2048 {
                    continue;
                }
                pages.insert(name.clone(), Page { src, tris: vec![] });
            }
            let page = pages.get_mut(&name).unwrap();
            let [x, y, s, t] = map.offset_scale;
            let side = (s.abs() * page.src.width as f32).min(t.abs() * page.src.height as f32);
            for tri in ix.chunks_exact(3) {
                let ids = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
                if ids.iter().any(|&j| j >= pos.len() || j >= tex.len()) {
                    continue;
                }
                let p = ids.map(|j| xform.transform_point3(Vec3::from_slice(&pos[j])));
                let uv = ids.map(|j| Vec2::new(x + tex[j][0] * s, y + tex[j][1] * t));
                if !p.iter().all(|v| v.is_finite()) || !uv.iter().all(|v| v.is_finite()) {
                    continue;
                }
                let Some(mut n) = (p[1] - p[0]).cross(p[2] - p[0]).try_normalize() else {
                    continue;
                };
                if let Some(nn) = normals.as_ref().and_then(|v| v.get(ids[0])) {
                    if n.dot(xform.transform_vector3(Vec3::from_slice(nn))) < 0. {
                        n = -n;
                    }
                }
                page.tris.push(Tri {
                    p,
                    uv,
                    n,
                    small: (4.0..=64.5).contains(&side),
                });
            }
        }
    }
    pages
}

pub fn receivers(page: &Page, small_only: bool) -> Vec<(usize, [f32; 8])> {
    let w = 2 * page.src.width as usize;
    let h = 2 * page.src.height as usize;
    let mut owners = vec![0u32; w * h];
    let mut jobs: Vec<(usize, [f32; 8])> = vec![];
    for t in &page.tris {
        let [a, b, c] = t.uv.map(|v| v * Vec2::new(w as f32, h as f32) - Vec2::splat(0.5));
        let d = (b - a).perp_dot(c - a);
        if d.abs() < 1e-6 {
            continue;
        }
        let lo = a.min(b).min(c).ceil().as_uvec2();
        let hi = a.max(b).max(c).floor().as_uvec2();
        for y in lo.y..=hi.y.min(h as u32 - 1) {
            for x in lo.x..=hi.x.min(w as u32 - 1) {
                let v = Vec2::new(x as f32, y as f32) - a;
                let s = v.perp_dot(c - a) / d;
                let r = (b - a).perp_dot(v) / d;
                if s.min(r) < -0.00001 || s + r > 1.00001 {
                    continue;
                }
                let id = x as usize + y as usize * w;
                if owners[id] != 0 || (small_only && !t.small) {
                    owners[id] = u32::MAX;
                    continue;
                }
                let p = t.p[0] * (1. - s - r) + t.p[1] * s + t.p[2] * r;
                jobs.push((id, [p.x, p.y, p.z, 0., t.n.x, t.n.y, t.n.z, 0.]));
                owners[id] = 1;
            }
        }
    }
    jobs.retain(|(id, _)| owners[*id] == 1);
    jobs
}
