//! Cached rigid geometry and a world-space stream of animated triangles.
use super::enhancements::GraphicsEnhancements;
use super::material::{static_mesh::DaoStatic, terrain::DaoTerrain};
use super::ray_dynamic::{self, Dynamic, Poses};
use super::shadow::{UnderSkyDome, is_opaque_architecture};
use bevy::mesh::skinning::SkinnedMesh;
use bevy::prelude::*;
use bevy::render::GpuResourceAppExt;
use bevy::render::{
    Extract, ExtractSchedule, Render, RenderApp, RenderSystems,
    mesh::{
        RenderMesh, RenderMeshBufferInfo,
        allocator::{MeshAllocator, MeshAllocatorSettings},
    },
    render_asset::{ExtractedAssets, RenderAssets},
    renderer::{RenderDevice, RenderQueue},
};
use std::collections::HashMap;
use wgpu::{AccelerationStructureFlags, AccelerationStructureUpdateMode, Blas, Tlas};

#[path = "ray_materials.rs"]
mod materials;
use materials::Surface;
type Instance = (AssetId<Mesh>, [f32; 12], Option<Surface>);

#[derive(Default, Resource)]
struct Instances(Vec<Instance>);

#[derive(Default, Resource)]
pub(crate) struct RayScene {
    meshes: HashMap<AssetId<Mesh>, Blas>,
    built: Vec<Instance>,
    animated: bool,
    pub(super) hits: materials::Cache,
    pub(super) tlas: Option<Tlas>,
}

#[derive(Resource)]
pub(crate) struct RayTracingSupported;
#[derive(Resource)]
pub(crate) struct PathTracingSupported;

pub(super) fn fetch_flags(device: &RenderDevice) -> AccelerationStructureFlags {
    if device
        .features()
        .contains(wgpu::Features::EXPERIMENTAL_RAY_HIT_VERTEX_RETURN)
    {
        AccelerationStructureFlags::ALLOW_RAY_HIT_VERTEX_RETURN
    } else {
        AccelerationStructureFlags::empty()
    }
}

pub(super) fn install(app: &mut App) {
    if std::env::var("PARAGON_RT").as_deref() != Ok("1") {
        return;
    }
    let Some(render) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    // Bevy's Functionality profile enables adapter-supported features and limits.
    // Never force the experimental feature on devices that don't expose it.
    let device = render.world().resource::<RenderDevice>();
    let limits = device.limits();
    if !device.features().contains(wgpu::Features::EXPERIMENTAL_RAY_QUERY)
        || limits.max_acceleration_structures_per_shader_stage == 0
        || limits.max_tlas_instance_count == 0
        || limits.max_blas_geometry_count == 0
    {
        warn!("PARAGON_RT: hardware ray queries unavailable, using GTAO");
        return;
    }
    let path = !fetch_flags(device).is_empty();
    render
        .world_mut()
        .resource_mut::<MeshAllocatorSettings>()
        .extra_buffer_usages |= wgpu::BufferUsages::BLAS_INPUT | wgpu::BufferUsages::STORAGE;
    render
        .init_resource::<Instances>()
        .init_gpu_resource::<RayScene>()
        .init_gpu_resource::<Dynamic>()
        .init_resource::<Poses>()
        .add_systems(ExtractSchedule, ray_dynamic::extract)
        .add_systems(
            Render,
            ray_dynamic::prepare
                .in_set(RenderSystems::PrepareResources)
                .before(prepare_scene),
        )
        .add_systems(ExtractSchedule, extract_instances)
        .add_systems(Render, prepare_scene.in_set(RenderSystems::PrepareResources));
    app.insert_resource(RayTracingSupported);
    if path {
        app.insert_resource(PathTracingSupported);
    }
    info!("PARAGON_RT: native ray queries enabled, hit vertex return={path}");
}

fn instance_transform(matrix: Mat4) -> Option<[f32; 12]> {
    if !matrix.is_finite() || matrix.determinant().abs() < 1e-12 {
        return None;
    }
    let rows = matrix.transpose();
    Some(
        [rows.x_axis.to_array(), rows.y_axis.to_array(), rows.z_axis.to_array()]
            .as_flattened()
            .try_into()
            .unwrap(),
    )
}

fn extract_instances(
    mut instances: ResMut<Instances>,
    settings: Extract<Option<Res<GraphicsEnhancements>>>,
    materials: Extract<Res<Assets<DaoStatic>>>,
    ground: Extract<Res<Assets<DaoTerrain>>>,
    meshes: Extract<
        Query<
            (
                &Mesh3d,
                &GlobalTransform,
                &InheritedVisibility,
                Option<&MeshMaterial3d<DaoStatic>>,
                Option<&MeshMaterial3d<DaoTerrain>>,
            ),
            (
                Without<SkinnedMesh>,
                Without<UnderSkyDome>,
                Or<(With<MeshMaterial3d<DaoStatic>>, With<MeshMaterial3d<DaoTerrain>>)>,
            ),
        >,
    >,
) {
    instances.0.clear();
    if settings.as_ref().is_none_or(|s| !s.ray_ao) {
        return;
    }
    for (mesh, transform, visible, material, terrain) in &meshes {
        if !visible.get() {
            continue;
        }
        if terrain.is_none()
            && !material
                .and_then(|m| materials.get(&m.0))
                .is_some_and(|m| is_opaque_architecture(m) && matches!(m.effective_alpha_mode(), AlphaMode::Opaque))
        {
            continue;
        }
        if let Some(rows) = instance_transform(transform.to_matrix()) {
            let surface = terrain
                .and_then(|m| ground.get(&m.0))
                .map(Surface::terrain)
                .or_else(|| material.and_then(|m| materials.get(&m.0)).map(Surface::rigid));
            instances.0.push((mesh.0.id(), rows, surface));
        }
    }
}

fn prepare_scene(
    mut scene: ResMut<RayScene>,
    dynamic: Res<Dynamic>,
    instances: Res<Instances>,
    meshes: Res<RenderAssets<RenderMesh>>,
    changes: Res<ExtractedAssets<RenderMesh>>,
    images: Res<RenderAssets<bevy::render::texture::GpuImage>>,
    allocator: Res<MeshAllocator>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
) {
    let scene = &mut *scene;
    let animated = dynamic.blas.as_ref();
    if instances.0.is_empty() && animated.is_none() {
        *scene = RayScene::default();
        return;
    }
    let before = scene.meshes.len();
    scene
        .meshes
        .retain(|id, _| !changes.modified.contains(id) && meshes.get(*id).is_some());
    let invalidated = before != scene.meshes.len();
    let limits = device.limits();
    let gpu = device.wgpu_device();
    let mut pending = Vec::new();
    let mut active = Vec::with_capacity(instances.0.len());
    for &(id, transform, surface) in &instances.0 {
        if let std::collections::hash_map::Entry::Vacant(slot) = scene.meshes.entry(id) {
            let Some(mesh) = meshes.get(id) else { continue };
            let RenderMeshBufferInfo::Indexed { count, index_format } = mesh.buffer_info else {
                continue;
            };
            let layout = mesh.layout.0.layout();
            if mesh.primitive_topology() != wgpu::PrimitiveTopology::TriangleList
                || mesh.has_morph_targets()
                || mesh.vertex_count < 3
                || count == 0
                || count % 3 != 0
                || count / 3 > limits.max_blas_primitive_count
                || mesh.layout.0.attribute_ids().first() != Some(&Mesh::ATTRIBUTE_POSITION.id)
                || layout.attributes[0].format != wgpu::VertexFormat::Float32x3
                || layout.attributes[0].offset != 0
            {
                continue;
            }
            let (Some(vertices), Some(indices)) = (allocator.mesh_vertex_slice(&id), allocator.mesh_index_slice(&id))
            else {
                continue;
            };
            let size = wgpu::BlasTriangleGeometrySizeDescriptor {
                vertex_format: wgpu::VertexFormat::Float32x3,
                vertex_count: mesh.vertex_count,
                index_format: Some(index_format),
                index_count: Some(count),
                flags: wgpu::AccelerationStructureGeometryFlags::OPAQUE,
            };
            slot.insert(gpu.create_blas(
                &wgpu::CreateBlasDescriptor {
                    label: Some("dao rigid mesh"),
                    flags: AccelerationStructureFlags::PREFER_FAST_TRACE | fetch_flags(&device),
                    update_mode: AccelerationStructureUpdateMode::Build,
                },
                wgpu::BlasGeometrySizeDescriptors::Triangles {
                    descriptors: vec![size.clone()],
                },
            ));
            pending.push((id, vertices, indices, layout.array_stride, size));
        }
        active.push((id, transform, surface));
    }
    let total = active.len() + usize::from(animated.is_some());
    if total == 0 || total > limits.max_tlas_instance_count as usize {
        *scene = RayScene::default();
        return;
    }
    let dirty = invalidated || scene.hits.changed(&images);
    if animated.is_none() && !scene.animated && !dirty && !invalidated && pending.is_empty() && active == scene.built {
        return;
    }
    let mut encoder = gpu.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("dao ray scene"),
    });
    let builds = pending
        .iter()
        .map(|(id, vertices, indices, stride, size)| wgpu::BlasBuildEntry {
            blas: &scene.meshes[id],
            geometry: wgpu::BlasGeometries::TriangleGeometries(vec![wgpu::BlasTriangleGeometry {
                size,
                vertex_buffer: vertices.buffer,
                first_vertex: vertices.range.start,
                vertex_stride: *stride,
                index_buffer: Some(indices.buffer),
                first_index: Some(indices.range.start),
                transform_buffer: None,
                transform_buffer_offset: None,
            }]),
        })
        .collect::<Vec<_>>();
    if !builds.is_empty() {
        encoder.build_acceleration_structures(&builds, &[]);
    }
    let mut tlas = gpu.create_tlas(&wgpu::CreateTlasDescriptor {
        label: Some("dao world"),
        max_instances: total as u32,
        flags: AccelerationStructureFlags::PREFER_FAST_TRACE | fetch_flags(&device),
        update_mode: AccelerationStructureUpdateMode::Build,
    });
    let fetch = !fetch_flags(&device).is_empty();
    if dirty
        || scene.hits.buffer.is_none()
        || active.len() != scene.built.len()
        || active.iter().zip(&scene.built).any(|(a, b)| a.0 != b.0 || a.2 != b.2)
    {
        scene
            .hits
            .prepare(gpu, &mut encoder, &active, &meshes, &images, &allocator, fetch);
    }
    for (slot, (id, transform, surface)) in active.iter().enumerate() {
        let offset = scene.hits.offset(*id, *surface);
        tlas[slot] = Some(wgpu::TlasInstance::new(&scene.meshes[id], *transform, offset, 1));
    }
    if let Some(blas) = animated {
        tlas[active.len()] = Some(wgpu::TlasInstance::new(
            blas,
            instance_transform(Mat4::IDENTITY).unwrap(),
            1,
            2,
        ));
    }
    scene.animated = animated.is_some();
    encoder.build_acceleration_structures(&[], [&tlas]);
    queue.submit([encoder.finish()]);
    if scene.tlas.is_none() {
        info!("PARAGON_RT: built {} rigid mesh instances", active.len());
    }
    scene.tlas = Some(tlas);
    scene.built = active;
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tlas_uses_affine_rows_and_rejects_collapsed_meshes() {
        let matrix =
            Mat4::from_scale_rotation_translation(Vec3::new(2., 3., 4.), Quat::IDENTITY, Vec3::new(5., 6., 7.));
        assert_eq!(
            instance_transform(matrix),
            Some([2., 0., 0., 5., 0., 3., 0., 6., 0., 0., 4., 7.])
        );
        assert!(instance_transform(Mat4::ZERO).is_none());
        assert!(instance_transform(Mat4::NAN).is_none());
    }
}
