//! Experimental static chart baker. Run with cargo run --release -p paragon-engine
//! --example bake_charts -- orz000d_0.rml <empty-output-folder>
//! Use only with a separate test profile. Reads game assets but writes only new DDS files.
use bevy::math::{Mat4, Quat, Vec2, Vec3, Vec4};
use paragon_assets::{Index, Mesh, Model, Picture, Room, Usage};
use std::{collections::BTreeMap, io::Write, path::Path};
use wgpu::{util::DeviceExt, *};

struct Tri {
    p: [Vec3; 3],
    uv: [Vec2; 3],
    n: Vec3,
    small: bool,
}
struct Page {
    src: Picture,
    tris: Vec<Tri>,
}
fn fetch(im: &Picture, uv: Vec2) -> Vec4 {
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
fn charts(index: &Index, room: &Room) -> BTreeMap<String, Page> {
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

fn receivers(page: &Page) -> Vec<(usize, [f32; 8])> {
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
                if owners[id] != 0 || !t.small {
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

// Cosine-weighted short paths. The first hit reuses the original diffuse bake,
// so it must not be illuminated a second time. Return only a bounded correction.
const SHADER: &str = r#"
enable wgpu_ray_query;
struct Receiver { p:vec4<f32>, n:vec4<f32> }
@group(0) @binding(0) var scene:acceleration_structure;
@group(0) @binding(1) var<storage,read> jobs:array<Receiver>;
@group(0) @binding(2) var<storage,read> colors:array<vec4<f32>>;
@group(0) @binding(3) var<storage,read_write> result:array<vec4<f32>>;
@compute @workgroup_size(64)
fn bake(@builtin(global_invocation_id) tid:vec3<u32>){
    let i=tid.x;
    if i>=arrayLength(&jobs){return;}
    let n=jobs[i].n.xyz;
    let p=jobs[i].p.xyz+n*0.009;
    let t=normalize(cross(n,select(vec3<f32>(0.,0.,1.),vec3<f32>(1.,0.,0.),abs(n.z)>0.95)));
    let b=cross(n,t);
    var rgb=vec3<f32>(0.);
    var occ=0.;
    for(var k=0u;k<64u;k++){
        let a=f32(k)*2.39996323;
        let r=(f32(k)+0.5)/64.;
        let dir=sqrt(r)*(cos(a)*t+sin(a)*b)+sqrt(1.-r)*n;
        var q:ray_query;
        rayQueryInitialize(&q,scene,RayDesc(0u,255u,0.002,2.,p,dir));
        while rayQueryProceed(&q){}
        let hit=rayQueryGetCommittedIntersection(&q);
        if hit.kind!=0u{
            let w=1.-smoothstep(0.05,1.85,hit.t);
            occ+=w;
            rgb+=colors[hit.primitive_index].rgb*w;
        }
    }
    result[i]=vec4<f32>(rgb,occ)/64.;
}
"#;

fn save(page: &Page, jobs: &[(usize, [f32; 8])], values: &[u8], path: &Path) {
    let w = page.src.width * 2;
    let h = page.src.height * 2;
    let mut pixels = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let uv = Vec2::new((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
            let rgba = fetch(&page.src, uv);
            pixels.extend(rgba.to_array().map(|v| v.round() as u8));
        }
    }
    let mut changed = 0;
    let mut contact = 0.;
    for ((id, _), data) in jobs.iter().zip(values.chunks_exact(16)) {
        let [r, g, b, occ] = std::array::from_fn(|i| f32::from_le_bytes(data[i * 4..i * 4 + 4].try_into().unwrap()));
        let bounced = Vec3::new(r, g, b);
        let at = id * 4;
        let src = &mut pixels[at..at + 3];
        let old = Vec3::new(src[0] as f32, src[1] as f32, src[2] as f32);
        // Respect the baked floor and avoid compounding deep authored shadows.
        let strength = (old.max_element() / 48.).clamp(0., 1.);
        let correction = (bounced * 0.34 - Vec3::splat(0.14 * occ)).clamp(Vec3::splat(-0.11), Vec3::splat(0.08));
        let next = (old * (Vec3::ONE + correction * strength))
            .to_array()
            .map(|v| v.round() as u8);
        changed += usize::from(src != next);
        contact += occ;
        src.copy_from_slice(&next);
    }
    let mut header = [0u32; 32];
    header[0] = u32::from_le_bytes(*b"DDS ");
    header[1] = 124;
    header[2] = 0x100f;
    header[3] = h;
    header[4] = w;
    header[5] = 4 * w;
    header[19..28].copy_from_slice(&[32, 0x41, 0, 32, 255, 65280, 16711680, 0xff000000, 0x1000]);
    let mut file = std::fs::File::create_new(path).unwrap();
    for x in header {
        file.write_all(&x.to_le_bytes()).unwrap();
    }
    file.write_all(&pixels).unwrap();
    println!(
        "{} {}x{} receivers={} changed={} mean hit weight={:.3}",
        path.display(),
        w,
        h,
        jobs.len(),
        changed,
        contact / jobs.len() as f32
    );
}

fn main() {
    let mut args = std::env::args().skip(1);
    let name = args.next().expect("room.rml");
    let folder = args.next().expect("empty output folder");
    let out = Path::new(&folder);
    std::fs::create_dir_all(out).unwrap();
    assert!(out.read_dir().unwrap().next().is_none(), "choose a fresh output folder");
    let index = Index::build(&paragon_assets::game_install(), None, None).unwrap();
    let room = Room::parse(&index.read(&name).unwrap()).unwrap();
    let pages = charts(&index, &room);
    let mut pos = Vec::new();
    let mut col = Vec::new();
    for page in pages.values() {
        for tri in &page.tris {
            for v in tri.p {
                pos.extend(v.to_array());
            }
            let color = fetch(&page.src, tri.uv.iter().copied().sum::<Vec2>() / 3.) / 255.;
            col.extend(color.to_array());
        }
    }
    println!("{} triangles in {} pages", col.len() / 4, pages.len());
    assert!(!pos.is_empty(), "no matching static charts");
    let mut desc = InstanceDescriptor::new_without_display_handle();
    desc.backends = Backends::VULKAN;
    let inst = Instance::new(desc);
    let adapter = bevy::tasks::block_on(inst.request_adapter(&Default::default())).unwrap();
    println!("{}", adapter.get_info().name);
    let (dev, queue) = bevy::tasks::block_on(adapter.request_device(&DeviceDescriptor {
        required_features: Features::EXPERIMENTAL_RAY_QUERY,
        required_limits: adapter.limits(),
        experimental_features: unsafe { ExperimentalFeatures::enabled() },
        ..Default::default()
    }))
    .unwrap();
    let alloc = |usage, data: &[f32]| {
        let bytes: Vec<_> = data.iter().flat_map(|x| x.to_le_bytes()).collect();
        dev.create_buffer_init(&util::BufferInitDescriptor {
            label: None,
            usage,
            contents: &bytes,
        })
    };
    let vertices = alloc(BufferUsages::BLAS_INPUT, &pos);
    let colors = alloc(BufferUsages::STORAGE, &col);
    let size = BlasTriangleGeometrySizeDescriptor {
        vertex_format: VertexFormat::Float32x3,
        vertex_count: (pos.len() / 3) as u32,
        index_format: None,
        index_count: None,
        flags: AccelerationStructureGeometryFlags::OPAQUE,
    };
    let flags = AccelerationStructureFlags::PREFER_FAST_TRACE;
    let update_mode = AccelerationStructureUpdateMode::Build;
    let blas = dev.create_blas(
        &CreateBlasDescriptor {
            label: None,
            flags,
            update_mode,
        },
        BlasGeometrySizeDescriptors::Triangles {
            descriptors: vec![size.clone()],
        },
    );
    let mut enc = dev.create_command_encoder(&Default::default());
    let geom = BlasTriangleGeometry {
        size: &size,
        vertex_buffer: &vertices,
        first_vertex: 0,
        vertex_stride: 12,
        index_buffer: None,
        first_index: None,
        transform_buffer: None,
        transform_buffer_offset: None,
    };
    enc.build_acceleration_structures(
        &[BlasBuildEntry {
            blas: &blas,
            geometry: BlasGeometries::TriangleGeometries(vec![geom]),
        }],
        &[],
    );
    let mut tlas = dev.create_tlas(&CreateTlasDescriptor {
        label: None,
        flags,
        update_mode,
        max_instances: 1,
    });
    tlas[0] = Some(TlasInstance::new(
        &blas,
        [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0.],
        0,
        255,
    ));
    enc.build_acceleration_structures(&[], [&tlas]);
    queue.submit([enc.finish()]);
    let shader = dev.create_shader_module(ShaderModuleDescriptor {
        label: None,
        source: ShaderSource::Wgsl(SHADER.into()),
    });
    let pipeline = dev.create_compute_pipeline(&ComputePipelineDescriptor {
        label: None,
        layout: None,
        module: &shader,
        entry_point: Some("bake"),
        compilation_options: Default::default(),
        cache: None,
    });
    for (name, page) in pages {
        if !page.tris.iter().any(|t| t.small) {
            continue;
        }
        let jobs = receivers(&page);
        if jobs.is_empty() {
            continue;
        }
        let mut results = Vec::new();
        for chunk in jobs.chunks(131072) {
            let input = alloc(
                BufferUsages::STORAGE,
                &chunk.iter().flat_map(|v| v.1).collect::<Vec<_>>(),
            );
            let bytes = chunk.len() as u64 * 16;
            let buf = |usage| {
                dev.create_buffer(&BufferDescriptor {
                    label: None,
                    size: bytes,
                    usage,
                    mapped_at_creation: false,
                })
            };
            let output = buf(BufferUsages::STORAGE | BufferUsages::COPY_SRC);
            let staging = buf(BufferUsages::COPY_DST | BufferUsages::MAP_READ);
            let group = dev.create_bind_group(&BindGroupDescriptor {
                label: None,
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[
                    BindGroupEntry {
                        binding: 0,
                        resource: BindingResource::AccelerationStructure(&tlas),
                    },
                    BindGroupEntry {
                        binding: 1,
                        resource: input.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 2,
                        resource: colors.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 3,
                        resource: output.as_entire_binding(),
                    },
                ],
            });
            let mut enc = dev.create_command_encoder(&Default::default());
            {
                let mut pass = enc.begin_compute_pass(&Default::default());
                pass.set_pipeline(&pipeline);
                pass.set_bind_group(0, &group, &[]);
                pass.dispatch_workgroups((chunk.len() as u32).div_ceil(64), 1, 1);
            }
            enc.copy_buffer_to_buffer(&output, 0, &staging, 0, bytes);
            queue.submit([enc.finish()]);
            staging.slice(..).map_async(MapMode::Read, |r| r.unwrap());
            dev.poll(PollType::wait_indefinitely()).unwrap();
            results.extend_from_slice(&staging.slice(..).get_mapped_range().unwrap());
        }
        save(&page, &jobs, &results, &out.join(name));
    }
}
