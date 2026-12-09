use super::abi::GpuFrame;
use super::mesh::STRIDE;
use super::render_world::WORKGROUP_SIZE;
use super::*;
use bevy::asset::{RenderAssetUsages, io::embedded::EmbeddedAssetRegistry};

pub(super) fn empty_mesh() -> Mesh {
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
}

#[test]
fn the_shader_asset_is_registered_headlessly() {
    let mut app = App::new();
    app.init_resource::<EmbeddedAssetRegistry>()
        .add_plugins(VfxComputePlugin);
    let asset = app
        .world()
        .resource::<EmbeddedAssetRegistry>()
        .remove_asset(shader_path().path())
        .unwrap();
    assert_eq!(asset.value(), include_bytes!("../../../shaders/dao_vfx_compute.wgsl"));
    assert!(!app.world().contains_resource::<GpuVfx>());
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
        assert_eq!(app.world().contains_resource::<GpuVfx>(), enabled);
        let render = app.sub_app(RenderApp).world();
        assert_eq!(render.contains_resource::<RenderVfx>(), enabled);
        let schedules = render.get_resource::<Schedules>();
        assert_eq!(schedules.is_some_and(|s| s.contains(RenderStartup)), enabled);
        assert_eq!(schedules.is_some_and(|s| s.contains(ExtractSchedule)), enabled);
        assert_eq!(schedules.is_some_and(|s| s.contains(Render)), enabled);
    }
}

#[test]
fn shader_inputs_match_host_abi() {
    use naga::{AddressSpace, StorageAccess, TypeInner};

    let source = include_str!("../../../shaders/dao_vfx_compute.wgsl");
    wgsl_parse::parse_str(source).unwrap();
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
    let span = |name| match module
        .types
        .iter()
        .find(|(_, ty)| ty.name.as_deref() == Some(name))
        .unwrap()
        .1
        .inner
    {
        naga::TypeInner::Struct { span, .. } => u64::from(span),
        _ => panic!("expected shader structure {name}"),
    };
    assert_eq!(span("Particle"), GpuParticle::min_size().get());
    assert_eq!(span("ParticleInput"), GpuInput::min_size().get());
    assert_eq!(span("Frame"), GpuFrame::min_size().get());
    assert_eq!(span("FrameBatch"), abi::BATCH_MIN_BYTES);
    let layout = compute_layout();
    let read_only = AddressSpace::Storage {
        access: StorageAccess::LOAD,
    };
    let read_write = AddressSpace::Storage {
        access: StorageAccess::LOAD | StorageAccess::STORE,
    };
    let expected = [
        (read_only, span("FrameBatch"), false),
        (read_only, span("ParticleInput"), true),
        (read_only, size_of::<UVec2>() as u64, true),
        (read_write, span("Particle"), true),
        (read_write, size_of::<f32>() as u64, true),
    ];
    assert_eq!(module.global_variables.len(), expected.len());
    assert_eq!(layout.entries.len(), expected.len());
    for (_, global) in module.global_variables.iter() {
        let binding = global.binding.unwrap();
        assert_eq!(binding.group, 0);
        let index = binding.binding as usize;
        let (address_space, bytes, is_array) = expected[index];
        assert_eq!(global.space, address_space);
        if is_array {
            assert!(matches!(module.types[global.ty].inner,
                TypeInner::Array { size: naga::ArraySize::Dynamic, stride, .. } if u64::from(stride) == bytes
            ));
        } else {
            assert!(matches!(module.types[global.ty].inner, TypeInner::Struct { .. }));
        }
        let ty = BufferBindingType::Storage {
            read_only: address_space == read_only,
        };
        let host = &layout.entries[index];
        assert_eq!(host.binding, binding.binding);
        assert_eq!(
            host.ty,
            BindingType::Buffer {
                ty,
                has_dynamic_offset: false,
                min_binding_size: BufferSize::new(bytes),
            }
        );
    }
    let words = module
        .constants
        .iter()
        .find(|(_, c)| c.name.as_deref() == Some("VERTEX_WORDS"))
        .unwrap()
        .1;
    let naga::Expression::Literal(naga::Literal::U32(count)) = module.global_expressions[words.init] else {
        panic!("expected a literal vertex stride");
    };
    assert_eq!(u64::from(count) * size_of::<f32>() as u64, STRIDE);
}
