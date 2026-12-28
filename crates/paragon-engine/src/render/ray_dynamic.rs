//! Pose and wind inputs are extracted after transform propagation. The draw's
//! actual GPU mesh supplies topology, weights, UVs and wind deformation.
use super::enhancements::GraphicsEnhancements;
use super::material::DaoCharacter;
use super::material::tree::{ATTRIBUTE_TREE_CENTRE, ATTRIBUTE_TREE_LEAF, ATTRIBUTE_TREE_WIND, DaoTree, TREE_INSTANCES};
use super::render_path::PathCamera;
use super::shadow::UnderSkyDome;
use bevy::{
    mesh::{
        MeshTag, MeshVertexAttribute,
        skinning::{SkinnedMesh, SkinnedMeshInverseBindposes},
    },
    prelude::*,
    render::{
        Extract,
        mesh::{RenderMesh, RenderMeshBufferInfo, allocator::MeshAllocator},
        render_asset::RenderAssets,
        renderer::{RenderDevice, RenderQueue},
        storage::GpuShaderBuffer,
        texture::GpuImage,
    },
};
use wgpu::{BindGroupEntry, BindingResource, BufferUsages, util::DeviceExt};

// Vertex in dao_ray_deform.wgsl has 16-byte alignment and 32-byte array stride.
const STRIDE: u64 = 32;
const MAX_TRIANGLES: u32 = 600_000;

struct Tree {
    wind: AssetId<Image>,
    diffuse: Option<AssetId<Image>>,
    part: f32,
    tag: u32,
}
struct Draw {
    mesh: AssetId<Mesh>,
    albedo: Option<AssetId<Image>>,
    model: Mat4,
    distance: f32,
    bones: Vec<Mat4>,
    tree: Option<Tree>,
}
#[derive(Resource, Default)]
pub(super) struct Poses {
    draws: Vec<Draw>,
    eye: Vec2,
}

pub(super) fn extract(
    mut poses: ResMut<Poses>,
    settings: Extract<Option<Res<GraphicsEnhancements>>>,
    cameras: Extract<Query<&GlobalTransform, With<PathCamera>>>,
    transforms: Extract<Query<&GlobalTransform>>,
    parents: Extract<Query<&InheritedVisibility>>,
    binds: Extract<Res<Assets<SkinnedMeshInverseBindposes>>>,
    characters: Extract<Res<Assets<DaoCharacter>>>,
    materials: Extract<Res<Assets<DaoTree>>>,
    instances: Extract<
        Query<
            (
                &Mesh3d,
                &GlobalTransform,
                &InheritedVisibility,
                Option<&SkinnedMesh>,
                Option<&MeshMaterial3d<DaoTree>>,
                Option<&MeshTag>,
                Option<&super::trees::TreeLod>,
                Has<super::shadow::EnhancedShadowCaster>,
                Option<&ChildOf>,
                Option<&MeshMaterial3d<DaoCharacter>>,
            ),
            (
                Without<UnderSkyDome>,
                Or<(With<SkinnedMesh>, With<MeshMaterial3d<DaoTree>>)>,
            ),
        >,
    >,
) {
    poses.draws.clear();
    if settings.as_ref().is_none_or(|s| !s.ray_ao) {
        return;
    }
    let Some(view) = cameras.iter().next() else { return };
    let game = |v: Vec3| Vec3::new(v.x, -v.z, v.y);
    let right = game(*view.right());
    let up = game(*view.up());
    let yaw = (-right.x).atan2(right.y);
    poses.eye = Vec2::new(yaw, (up.x * yaw.cos() + up.y * yaw.sin()).atan2(up.z));
    for (mesh, transform, visible, skin, material, tag, lod, woody, parent, character) in &instances {
        let caster = lod.filter(|_| woody && skin.is_none());
        // Tree parts are hidden individually by the raster LOD system. Still
        // honour the level root so unloaded/hidden rooms cannot cast shadows.
        if !visible.get()
            && (caster.is_none() || !parent.is_some_and(|p| parents.get(p.parent()).is_ok_and(|v| v.get())))
        {
            continue;
        }
        let model = transform.to_matrix();
        if !model.is_finite() {
            continue;
        }
        let mut draw = Draw {
            mesh: mesh.0.id(),
            albedo: character.and_then(|m| characters.get(&m.0)).map(|m| m.decal.id()),
            model,
            distance: transform.translation().distance_squared(view.translation()),
            bones: Vec::new(),
            tree: None,
        };
        if let Some(skin) = skin {
            let Some(bind) = binds.get(&skin.inverse_bindposes) else {
                continue;
            };
            if bind.len() != skin.joints.len() || bind.is_empty() {
                continue;
            }
            for (&joint, inv) in skin.joints.iter().zip(bind.iter()) {
                let Ok(global) = transforms.get(joint) else { break };
                let matrix = global.to_matrix() * *inv;
                if !matrix.is_finite() {
                    break;
                }
                draw.bones.push(matrix);
            }
            if draw.bones.len() != bind.len() {
                continue;
            }
            draw.distance = draw.bones[0].w_axis.truncate().distance_squared(view.translation());
            if draw.distance > 60.0 * 60.0 {
                continue;
            }
        } else if let Some(tree) = material.and_then(|h| materials.get(&h.0)) {
            let variant = tree.params.variant;
            // Distant billboard impostors have no stable 3D silhouette.
            if variant.x == 3.0 || variant.w <= 0.0 {
                continue;
            }
            let ray_tag = if let Some(lod) = caster {
                if draw.distance > 160.0 * 160.0 {
                    continue;
                }
                let Some((mesh, tag)) = lod.ray_part() else { continue };
                draw.mesh = mesh;
                tag
            } else {
                if draw.distance > 48.0 * 48.0 {
                    continue;
                }
                tag.map_or(0, |t| t.value)
            };
            draw.albedo = Some(tree.diffuse.id());
            draw.tree = Some(Tree {
                wind: tree.wind.id(),
                diffuse: (variant.y > 0.).then_some(tree.diffuse.id()),
                part: variant.x,
                tag: ray_tag,
            });
        } else {
            continue;
        }
        poses.draws.push(draw);
    }
    poses.draws.sort_unstable_by(|a, b| a.distance.total_cmp(&b.distance));
}

#[derive(Resource)]
pub(crate) struct Dynamic {
    skin: wgpu::ComputePipeline,
    foliage: wgpu::ComputePipeline,
    pub(super) stream: wgpu::Buffer,
    pub(super) textures: Vec<bevy::render::render_resource::TextureView>,
    pub(super) blas: Option<wgpu::Blas>,
    count: u32,
    reported: (bool, bool, bool),
}

fn stream(gpu: &wgpu::Device, size: u64) -> wgpu::Buffer {
    gpu.create_buffer(&wgpu::BufferDescriptor {
        label: Some("ray pose vertices"),
        size,
        usage: BufferUsages::BLAS_INPUT | BufferUsages::STORAGE,
        mapped_at_creation: false,
    })
}

impl FromWorld for Dynamic {
    fn from_world(world: &mut World) -> Self {
        let gpu = world.resource::<RenderDevice>().wgpu_device();
        let module = gpu.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("dao ray deformation"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/dao_ray_deform.wgsl").into()),
        });
        let pipeline = |entry| {
            gpu.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: None,
                module: &module,
                entry_point: Some(entry),
                compilation_options: default(),
                cache: None,
            })
        };
        Self {
            skin: pipeline("skin"),
            foliage: pipeline("foliage"),
            stream: stream(gpu, STRIDE),
            textures: Vec::new(),
            blas: None,
            count: 0,
            reported: default(),
        }
    }
}

pub(super) fn attribute(mesh: &RenderMesh, attr: MeshVertexAttribute) -> Option<u32> {
    let layout = &mesh.layout.0;
    let i = layout.attribute_ids().iter().position(|id| *id == attr.id)?;
    let a = layout.layout().attributes[i];
    (a.format == attr.format && a.offset % 4 == 0).then_some((a.offset / 4) as u32)
}

fn attributes(mesh: &RenderMesh, tree: Option<&Tree>) -> Option<[u32; 8]> {
    let get = |a| attribute(mesh, a);
    let pos = get(Mesh::ATTRIBUTE_POSITION)?;
    if let Some(tree) = tree {
        Some([
            pos,
            get(ATTRIBUTE_TREE_WIND)?,
            get(ATTRIBUTE_TREE_LEAF)?,
            get(Mesh::ATTRIBUTE_UV_0)?,
            if tree.part == 4. { 0 } else { get(Mesh::ATTRIBUTE_UV_1)? },
            get(Mesh::ATTRIBUTE_TANGENT)?,
            if tree.part == 4. {
                get(ATTRIBUTE_TREE_CENTRE)?
            } else {
                0
            },
            0,
        ])
    } else {
        Some([
            pos,
            get(Mesh::ATTRIBUTE_JOINT_INDEX)?,
            get(Mesh::ATTRIBUTE_JOINT_WEIGHT)?,
            get(Mesh::ATTRIBUTE_UV_0).unwrap_or(0),
            0,
            0,
            0,
            0,
        ])
    }
}

pub(super) fn prepare(
    mut dynamic: ResMut<Dynamic>,
    poses: Res<Poses>,
    time: Res<Time>,
    meshes: Res<RenderAssets<RenderMesh>>,
    allocator: Res<MeshAllocator>,
    images: Res<RenderAssets<GpuImage>>,
    fallback: Res<bevy::render::texture::FallbackImage>,
    buffers: Res<RenderAssets<GpuShaderBuffer>>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
) {
    let state = &mut *dynamic;
    state.textures.clear();
    let gpu = device.wgpu_device();
    let limits = device.limits();
    let max_storage = limits.max_storage_buffer_binding_size as u64;
    let budget = MAX_TRIANGLES
        .min(limits.max_blas_primitive_count)
        .min((max_storage / (3 * STRIDE)) as u32);
    let alignment = limits.min_storage_buffer_offset_alignment as usize;
    let mut bytes = Vec::<u8>::new();
    let mut jobs = Vec::new();
    let mut ids = Vec::new();
    let mut count = 0;
    let mut skins = 0;
    let mut trees = 0;
    for draw in &poses.draws {
        let Some(mesh) = meshes.get(draw.mesh) else { continue };
        let RenderMeshBufferInfo::Indexed { count: n, index_format } = mesh.buffer_info else {
            continue;
        };
        if n == 0
            || n % 3 != 0
            || n > budget * 3 - count
            || mesh.primitive_topology() != wgpu::PrimitiveTopology::TriangleList
        {
            continue;
        }
        let Some(mut attrs) = attributes(mesh, draw.tree.as_ref()) else {
            continue;
        };
        let (Some(v), Some(i)) = (
            allocator.mesh_vertex_slice(&draw.mesh),
            allocator.mesh_index_slice(&draw.mesh),
        ) else {
            continue;
        };
        if v.buffer.size() > max_storage || i.buffer.size() > max_storage {
            continue;
        }
        let mut atlas = 0;
        let mut tag = 0;
        let mut part = 0.;
        let mut wind = None;
        if let Some(tree) = &draw.tree {
            let (Some(table), Some(rows)) = (images.get(tree.wind), buffers.get(TREE_INSTANCES.id())) else {
                continue;
            };
            wind = Some((&table.texture_view, &rows.buffer));
            tag = tree.tag;
            part = tree.part;
            if let Some(id) = tree.diffuse {
                let Some(image) = images.get(id) else { continue };
                let index = ids.iter().position(|a| *a == id).unwrap_or(ids.len());
                if index >= 4 {
                    continue;
                }
                if index == ids.len() {
                    ids.push(id);
                    state.textures.push(image.texture_view.clone());
                }
                atlas = index as u32 + 1;
            }
            trees += 1;
        } else {
            skins += 1;
        }
        let diffuse = draw.albedo.and_then(|id| images.get(id));
        attrs[7] = u32::from(diffuse.is_some() && attrs[3] != 0);
        let stride = (mesh.layout.0.layout().array_stride / 4) as u32;
        let offset = bytes.len().next_multiple_of(alignment);
        bytes.resize(offset, 0);
        let words = [
            v.range.start * stride,
            stride,
            i.range.start,
            n,
            count,
            u32::from(index_format == wgpu::IndexFormat::Uint16),
            tag,
            atlas,
        ];
        bytes.extend(words.into_iter().chain(attrs).flat_map(u32::to_le_bytes));
        let frame = [time.elapsed_secs_wrapped(), poses.eye.x, poses.eye.y, part];
        bytes.extend(
            frame
                .into_iter()
                .chain(draw.model.to_cols_array())
                .flat_map(f32::to_le_bytes),
        );
        // A runtime-sized joint array requires space for at least one element.
        if draw.bones.is_empty() {
            bytes.extend([0; 64]);
        }
        for bone in &draw.bones {
            bytes.extend(bone.to_cols_array().into_iter().flat_map(f32::to_le_bytes));
        }
        jobs.push((
            v.buffer,
            i.buffer,
            &diffuse.unwrap_or(&fallback.d2).texture_view,
            wind,
            offset,
            bytes.len() - offset,
            n,
        ));
        count += n;
    }
    if count == 0 {
        state.blas = None;
        state.count = 0;
        if state.stream.size() > STRIDE {
            state.stream = stream(gpu, STRIDE);
        }
        return;
    }
    let needed = STRIDE * u64::from(count);
    if state.stream.size() < needed {
        state.stream = stream(gpu, needed.next_power_of_two().min(max_storage));
    }
    let params = gpu.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("ray draw parameters"),
        contents: &bytes,
        usage: BufferUsages::STORAGE,
    });
    let mut encoder = gpu.create_command_encoder(&default());
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("ray deformation"),
            ..default()
        });
        let skin_layout = state.skin.get_bind_group_layout(0);
        let tree_layout = state.foliage.get_bind_group_layout(0);
        for (vertices, indices, diffuse, wind, offset, len, n) in jobs {
            let mut entries = vec![
                BindGroupEntry {
                    binding: 0,
                    resource: vertices.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: indices.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &params,
                        offset: offset as u64,
                        size: wgpu::BufferSize::new(len as u64),
                    }),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: state.stream.as_entire_binding(),
                },
            ];
            entries.push(BindGroupEntry {
                binding: 6,
                resource: BindingResource::TextureView(diffuse),
            });
            let (pipe, layout) = if let Some((texture, rows)) = wind {
                entries.push(BindGroupEntry {
                    binding: 4,
                    resource: BindingResource::TextureView(texture),
                });
                entries.push(BindGroupEntry {
                    binding: 5,
                    resource: rows.as_entire_binding(),
                });
                (&state.foliage, &tree_layout)
            } else {
                (&state.skin, &skin_layout)
            };
            let group = gpu.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("ray mesh"),
                layout,
                entries: &entries,
            });
            pass.set_pipeline(pipe);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(n.div_ceil(64), 1, 1);
        }
    }
    let size = wgpu::BlasTriangleGeometrySizeDescriptor {
        vertex_format: wgpu::VertexFormat::Float32x3,
        vertex_count: count,
        index_format: None,
        index_count: None,
        flags: wgpu::AccelerationStructureGeometryFlags::empty(),
    };
    if count != state.count {
        state.blas = Some(gpu.create_blas(
            &wgpu::CreateBlasDescriptor {
                label: Some("animated casters"),
                flags: wgpu::AccelerationStructureFlags::PREFER_FAST_BUILD | super::ray_scene::fetch_flags(&device),
                update_mode: wgpu::AccelerationStructureUpdateMode::Build,
            },
            wgpu::BlasGeometrySizeDescriptors::Triangles {
                descriptors: vec![size.clone()],
            },
        ));
        state.count = count;
    }
    let geometry = wgpu::BlasTriangleGeometry {
        size: &size,
        vertex_buffer: &state.stream,
        first_vertex: 0,
        vertex_stride: STRIDE,
        index_buffer: None,
        first_index: None,
        transform_buffer: None,
        transform_buffer_offset: None,
    };
    let build = wgpu::BlasBuildEntry {
        blas: state.blas.as_ref().unwrap(),
        geometry: wgpu::BlasGeometries::TriangleGeometries(vec![geometry]),
    };
    encoder.build_acceleration_structures(&[build], &[]);
    queue.submit([encoder.finish()]);
    let flags = (skins > 0, trees > 0, !ids.is_empty());
    if flags != state.reported {
        info!(
            "PARAGON_RT: {} skinned meshes, {} foliage meshes, {} cutout atlases, {} dynamic triangles",
            skins,
            trees,
            ids.len(),
            count / 3
        );
        state.reported = flags;
    }
}
