//! Experimental static chart baker. Run with cargo run --release -p paragon-engine
//! --example bake_charts -- orz000d_0.rml <empty-output-folder>
//! Use only with a separate test profile. Reads game assets but writes only new DDS files.
mod charts;
use bevy::math::{Vec2, Vec3};
use charts::{Page, charts, fetch, receivers};
use paragon_assets::{Index, Room};
use std::{io::Write, path::Path};
use wgpu::{util::DeviceExt, *};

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
        let jobs = receivers(&page, true);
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
