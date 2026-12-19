use super::*;
use std::mem::{align_of, offset_of};

#[test]
fn gpu_layout_matches_wgsl() {
    assert_eq!(align_of::<ClothUniforms>(), 16);
    assert_eq!(offset_of!(ClothUniforms, acceleration), 16);
    assert_eq!(offset_of!(ClothUniforms, integration), 32);
    assert_eq!(offset_of!(ClothParticle, prev_pos), 16);
    assert_eq!(offset_of!(ClothParticle, held_pos), 32);
    assert_eq!(offset_of!(ClothConstraint, a), 0);
    assert_eq!(offset_of!(ClothConstraint, b), 4);
    assert_eq!(offset_of!(ClothConstraint, rest_len), 8);
    assert_eq!(offset_of!(ClothConstraint, stiffness), 12);
    assert_eq!(offset_of!(ClothNormalAccum, adjacency), 16);
    assert_eq!(offset_of!(ClothTriangle, vertices), 0);
    assert_eq!(ClothUniforms::min_size().get(), size_of::<ClothUniforms>() as u64);
    assert_eq!(ClothParticle::min_size().get(), size_of::<ClothParticle>() as u64);
    assert_eq!(ClothConstraint::min_size().get(), size_of::<ClothConstraint>() as u64);
    assert_eq!(ClothTriangle::min_size().get(), size_of::<ClothTriangle>() as u64);
    assert_eq!(ClothNormalAccum::min_size().get(), size_of::<ClothNormalAccum>() as u64);
}

#[test]
fn shader_bindings_match_the_host_layout() {
    use naga::{AddressSpace, StorageAccess, TypeInner};

    let source = include_str!("../../shaders/dao_cloth_compute.wgsl");
    wgsl_parse::parse_str(source).expect("portable cloth WGSL parses");
    let module = naga::front::wgsl::parse_str(source).unwrap();
    naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::empty())
        .validate(&module)
        .unwrap();
    assert_eq!(
        module
            .entry_points
            .iter()
            .map(|entry| entry.name.as_str())
            .collect::<Vec<_>>(),
        ENTRY_POINTS
    );
    for entry in &module.entry_points {
        assert_eq!(entry.stage, naga::ShaderStage::Compute);
        assert_eq!(entry.workgroup_size, [WORKGROUP_SIZE, 1, 1]);
    }

    let mut types = naga::proc::Layouter::default();
    types.update(module.to_ctx()).unwrap();
    let layout = compute_layout();
    assert_eq!(module.global_variables.len(), layout.entries.len());
    for (_, global) in module.global_variables.iter() {
        let binding = global.binding.unwrap();
        assert_eq!(binding.group, 0);
        let host = &layout.entries[binding.binding as usize];
        assert_eq!(host.binding, binding.binding);
        let BindingType::Buffer {
            ty,
            has_dynamic_offset,
            min_binding_size,
        } = host.ty
        else {
            panic!("expected a buffer binding");
        };
        let (expected_type, size) = match global.space {
            AddressSpace::Uniform => (BufferBindingType::Uniform, types[global.ty].size),
            AddressSpace::Storage { access } => {
                let TypeInner::Array {
                    size: naga::ArraySize::Dynamic,
                    stride,
                    ..
                } = module.types[global.ty].inner
                else {
                    panic!("expected a runtime storage array");
                };
                (
                    BufferBindingType::Storage {
                        read_only: !access.contains(StorageAccess::STORE),
                    },
                    stride,
                )
            }
            _ => panic!("unexpected shader buffer address space"),
        };
        assert_eq!(ty, expected_type);
        assert!(!has_dynamic_offset);
        assert_eq!(min_binding_size.unwrap().get(), u64::from(size));
    }
    assert_eq!(DispatchUniforms::min_size().get(), 128);
    assert_eq!(
        naga::proc::Alignment::SIXTEEN,
        types[module
            .global_variables
            .iter()
            .find(|(_, global)| global.name.as_deref() == Some("uniforms"))
            .unwrap()
            .1
            .ty]
            .alignment
    );
}

#[test]
fn compute_systems_are_installed_by_default_and_absent_when_disabled() {
    use bevy::app::SubApp;
    use bevy::ecs::schedule::Schedules;

    for (setting, enabled) in [
        (None, true),
        (Some("1"), true),
        (Some("0"), false),
        (Some("false"), false),
    ] {
        let mut app = App::new();
        app.insert_sub_app(RenderApp, SubApp::new());
        install(&mut app, setting.map(OsStr::new));
        assert_eq!(app.world().contains_resource::<ClothComputeFrames>(), enabled);
        let render = app.sub_app(RenderApp).world();
        assert_eq!(render.contains_resource::<ClothComputeFrames>(), enabled);
        let schedules = render.get_resource::<Schedules>();
        assert_eq!(schedules.is_some_and(|s| s.contains(RenderStartup)), enabled);
        assert_eq!(schedules.is_some_and(|s| s.contains(ExtractSchedule)), enabled);
        assert_eq!(schedules.is_some_and(|s| s.contains(Render)), enabled);
    }
}

fn fixture() -> (Sheet, Solver) {
    let (rest, indices) = {
        let rest: Vec<Vec3> = (0..4)
            .flat_map(|row| (0..4).map(move |col| Vec3::new(0.0, col as f32 * 0.4 - 0.6, -(row as f32) * 0.4)))
            .collect();
        let indices: Vec<u32> = (0..3)
            .flat_map(|row| {
                (0..3).flat_map(move |col| {
                    let a = row * 4 + col;
                    [a, a + 1, a + 4, a + 1, a + 5, a + 4]
                })
            })
            .collect();
        (rest, indices)
    };
    (
        Sheet::new(&rest, &indices, &super::super::tests::top_row(&rest)),
        Solver {
            stretch: 1.0,
            bend: 0.1,
            damping: 0.001,
            iterations: 5,
            gravity: true,
            bending: true,
            damped: true,
            external: Vec3::ZERO,
        },
    )
}

struct Frame {
    topology: Topology,
    uniforms: ClothUniforms,
    steps: u32,
    iterations: u32,
}

impl Frame {
    fn new(sheet: &Sheet, solver: &Solver, wind: Vec3, steps: u32) -> Self {
        Self {
            topology: Topology::from_sheet(sheet, solver),
            uniforms: ClothUniforms::new(sheet.places.len() as u32, solver, wind),
            steps,
            iterations: solver.iterations,
        }
    }
}

#[test]
fn coloring_has_zero_vertex_conflicts_and_preserves_every_edge() {
    let (sheet, solver) = fixture();
    let frame = Frame::new(&sheet, &solver, Vec3::ZERO, 1);
    assert_eq!(frame.topology.constraints.len(), sheet.stretch.len() + sheet.bend.len());
    for &(offset, count) in &frame.topology.batches {
        let mut used = HashSet::new();
        for c in &frame.topology.constraints[offset as usize..(offset + count) as usize] {
            assert!(used.insert(c.a));
            assert!(used.insert(c.b));
        }
    }
    let mut actual: Vec<_> = frame
        .topology
        .constraints
        .iter()
        .map(|c| (c.a, c.b, c.rest_len.to_bits(), c.stiffness.to_bits()))
        .collect();
    let mut expected: Vec<_> = sheet
        .stretch
        .iter()
        .map(|&(a, b, l)| (a as u32, b as u32, l.to_bits(), solver.stretch.to_bits()))
        .chain(
            sheet
                .bend
                .iter()
                .map(|&(a, b, l)| (a as u32, b as u32, l.to_bits(), solver.bend.to_bits())),
        )
        .collect();
    actual.sort_unstable();
    expected.sort_unstable();
    assert_eq!(actual, expected);
    let repeat = Frame::new(&sheet, &solver, Vec3::ZERO, 1);
    assert_eq!(frame.topology.batches, repeat.topology.batches);
    assert_eq!(
        frame
            .topology
            .constraints
            .iter()
            .map(|c| (c.a, c.b))
            .collect::<Vec<_>>(),
        repeat
            .topology
            .constraints
            .iter()
            .map(|c| (c.a, c.b))
            .collect::<Vec<_>>()
    );
}

/// Scalar execution of exactly the shader's integration, ordered color dispatches,
/// pinned inverse masses, and adjacency gathering. No calls to Sheet::step/relax.
fn mirror(frame: &mut Frame) {
    let Frame {
        topology,
        uniforms,
        steps,
        iterations,
    } = frame;
    for _ in 0..*steps {
        for p in &mut topology.particles {
            if p.held_pos.w > 0.5 {
                p.pos = p.held_pos.truncate().extend(0.0);
                p.prev_pos = p.pos;
            } else {
                let now = p.pos;
                let dt = uniforms.integration.x;
                p.pos += (p.pos - p.prev_pos) * uniforms.integration.y + uniforms.acceleration * dt * dt;
                p.prev_pos = now;
            }
        }
        for _ in 0..*iterations {
            for &(offset, count) in &topology.batches {
                for c in &topology.constraints[offset as usize..(offset + count) as usize] {
                    let (a, b) = (c.a as usize, c.b as usize);
                    let delta = topology.particles[b].pos - topology.particles[a].pos;
                    let distance = delta.length();
                    if distance < 1e-6 {
                        continue;
                    }
                    let wa = u32::from(topology.particles[a].held_pos.w <= 0.5) as f32;
                    let wb = u32::from(topology.particles[b].held_pos.w <= 0.5) as f32;
                    if wa + wb == 0.0 {
                        continue;
                    }
                    let correction = delta * ((distance - c.rest_len) / distance * c.stiffness);
                    topology.particles[a].pos += correction * wa / (wa + wb);
                    topology.particles[b].pos -= correction * wb / (wa + wb);
                }
            }
        }
    }
    for n in &mut topology.normals {
        let mut sum = Vec3::ZERO;
        for j in n.adjacency.x..n.adjacency.x + n.adjacency.y {
            let t = topology.triangles[topology.adjacency[j as usize].x as usize].vertices;
            let a = topology.particles[t.x as usize].pos.truncate();
            sum += (topology.particles[t.y as usize].pos.truncate() - a)
                .cross(topology.particles[t.z as usize].pos.truncate() - a);
        }
        n.normal = sum.normalize_or(Vec3::Z).extend(0.0);
    }
}

#[test]
fn colored_mirror_converges_with_cpu_and_preserves_pins_and_normals() {
    let (mut cpu, solver) = fixture();
    let wind = Vec3::new(0.3, 0.0, 0.0);
    let mut frame = Frame::new(&cpu, &solver, wind, 600);
    mirror(&mut frame);
    for _ in 0..600 {
        cpu.step(super::super::MAX_TIMESTEP, &solver, wind);
    }
    // Coloring changes Gauss-Seidel order: compare convergence, not bit identity.
    for (i, p) in frame.topology.particles.iter().enumerate() {
        if p.held_pos.w > 0.5 {
            assert_eq!(p.pos.truncate(), p.held_pos.truncate());
            assert_eq!(p.prev_pos.truncate(), p.held_pos.truncate());
            assert_eq!(p.pos.truncate(), cpu.places[i]);
        }
        assert!(p.pos.truncate().distance(cpu.places[i]) < 0.01);
    }
    for c in frame
        .topology
        .constraints
        .iter()
        .filter(|c| c.stiffness == solver.stretch)
    {
        let length = frame.topology.particles[c.a as usize]
            .pos
            .distance(frame.topology.particles[c.b as usize].pos);
        assert!((length - c.rest_len).abs() < 0.01);
    }
    let positions: Vec<_> = frame.topology.particles.iter().map(|p| p.pos.truncate()).collect();
    let normals = Sheet::new(&positions, &cpu.indices, &[]).normals();
    for ((gpu, gathered), cpu) in frame.topology.normals.iter().zip(normals).zip(cpu.normals()) {
        assert!((gpu.normal.length() - 1.0).abs() < 1e-5);
        assert!(gpu.normal.truncate().distance(gathered) < 1e-5);
        assert!(gpu.normal.truncate().dot(cpu) > 0.98);
    }
}

#[test]
fn empty_and_degenerate_normals_are_safe() {
    let mut sheet = Sheet::new(&[Vec3::ZERO; 3], &[0, 1, 2], &[]);
    let (_, solver) = fixture();
    let mut frame = Frame::new(&sheet, &solver, Vec3::ZERO, 1);
    mirror(&mut frame);
    sheet.step(super::super::MAX_TIMESTEP, &solver, Vec3::ZERO);
    assert!(frame.topology.normals.iter().all(|n| n.normal == Vec4::Z));
    assert_eq!(
        Frame::new(&Sheet::new(&[], &[], &[]), &solver, Vec3::ZERO, 0)
            .topology
            .particles
            .len(),
        0
    );
    let repeated_vertex = Sheet::new(&[Vec3::ZERO, Vec3::X], &[0, 0, 1], &[]);
    let topology = Topology::from_sheet(&repeated_vertex, &solver);
    assert_eq!(topology.constraints.len(), 1);
    assert_eq!(topology.batches, [(0, 1)]);
}

#[test]
fn a_sheet_upload_uses_this_frames_wind_and_anchor_transform() {
    let (sheet, solver) = fixture();
    let state = ClothState::new(
        &sheet,
        &solver,
        &sheet.places,
        &Mesh::new(
            bevy::mesh::PrimitiveTopology::TriangleList,
            bevy::asset::RenderAssetUsages::default(),
        ),
    );
    let mesh = AssetId::default();
    let mut out = ClothComputeFrames::default();
    state.push_update(
        &mut out,
        Entity::PLACEHOLDER,
        mesh,
        &solver,
        Affine3A::IDENTITY,
        Vec3::X,
        0,
    );
    let world_from_node = Affine3A::from_rotation_translation(Quat::from_rotation_z(0.4), Vec3::splat(2.0));
    state.push_update(
        &mut out,
        Entity::PLACEHOLDER,
        mesh,
        &solver,
        world_from_node,
        Vec3::Y,
        2,
    );
    let paused = &out.frames[0].1;
    let moving = &out.frames[1].1;
    assert!(paused.anchors.is_empty());
    assert!(Arc::ptr_eq(&moving.initial, &paused.initial));
    assert_eq!(
        paused.uniforms.acceleration,
        Vec3::new(1.0, 0.0, super::super::SCENE_GRAVITY_Z).extend(0.0)
    );
    assert_eq!(
        moving.uniforms.acceleration,
        Vec3::new(0.0, 1.0, super::super::SCENE_GRAVITY_Z).extend(0.0)
    );
    assert_eq!(moving.steps, 2);
    let moving_anchors = &out.anchors[moving.anchors.clone()];
    assert_eq!(moving_anchors.len(), state.initial.anchor_count);
    for (&anchor, local) in moving_anchors.iter().zip(sheet.held.iter().flatten()) {
        assert_eq!(anchor, world_from_node.transform_point3(*local).extend(0.0));
        assert!(
            moving
                .local_from_game
                .transform_point3(anchor.truncate())
                .abs_diff_eq(*local, 1e-6)
        );
    }
}

#[test]
fn verlet_mirror_matches_cpu_for_flags_wind_and_multiple_substeps() {
    for gravity in [false, true] {
        for damped in [false, true] {
            let rest = [Vec3::ZERO, Vec3::X, Vec3::Y];
            let mut cpu = Sheet::new(&rest, &[], &[0]);
            cpu.before[0] = Vec3::splat(100.0);
            cpu.before[1] -= Vec3::new(0.02, 0.01, 0.03);
            let solver = Solver {
                gravity,
                damped,
                damping: 0.3,
                iterations: 0,
                bending: false,
                stretch: 1.0,
                bend: 1.0,
                external: Vec3::splat(100.0),
            };
            let wind = Vec3::new(1.0, -2.0, 0.5);
            let mut frame = Frame::new(&cpu, &solver, wind, 3);
            mirror(&mut frame);
            for _ in 0..3 {
                cpu.step(super::super::MAX_TIMESTEP, &solver, wind);
            }
            for (i, p) in frame.topology.particles.iter().enumerate() {
                assert!(p.pos.truncate().distance(cpu.places[i]) < 1e-6);
                assert!(p.prev_pos.truncate().distance(cpu.before[i]) < 1e-6);
                assert_eq!(frame.topology.normals[i].normal, Vec4::Z);
            }
        }
    }
}
