//! Secondary diffuse material cache. TLAS custom data is a word address,
//! zero for unavailable data and one for the deformed vertex stream.
use super::{DaoStatic, DaoTerrain, Instance, MeshAllocator, RenderAssets, RenderMesh, RenderMeshBufferInfo};
use bevy::prelude::*;
use bevy::render::{render_resource::TextureViewId, texture::GpuImage};
use std::collections::HashMap;
use wgpu::util::DeviceExt;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub(super) struct Surface {
    maps: [AssetId<Image>; 4],
    kind: u32,
    palette: [u32; 16],
}

impl Surface {
    pub(super) fn rigid(m: &DaoStatic) -> Self {
        let mut maps = [m.decal.id(); 4];
        let prop = matches!(m.params.variant.x as u32, 4..=6);
        if prop {
            maps[1] = m.emissive_mask.id();
        }
        let orm = m.params.variant.w > 0.5 && m.params.misc.z > 0.5;
        if orm {
            maps[2] = m.pbr_mask.id();
        }
        Self {
            maps,
            kind: u32::from(prop) * 2 + u32::from(orm) * 4,
            palette: [0; 16],
        }
    }
    pub(super) fn terrain(m: &DaoTerrain) -> Self {
        let p = &m.params;
        let mut palette = [0; 16];
        for (dst, src) in
            palette
                .chunks_exact_mut(4)
                .zip([p.palette_dimensions, p.palette_parameters, p.uv_scale[0], p.uv_scale[1]])
        {
            dst.copy_from_slice(&src.to_array().map(f32::to_bits));
        }
        Self {
            maps: [m.palette.id(), m.mask_v.id(), m.mask_a.id(), m.mask_a2.id()],
            kind: 1,
            palette,
        }
    }
}

#[derive(Default)]
pub(crate) struct Cache {
    pub(crate) buffer: Option<wgpu::Buffer>,
    pipeline: Option<wgpu::ComputePipeline>,
    addresses: HashMap<(AssetId<Mesh>, Surface), u32>,
    views: HashMap<AssetId<Image>, Option<TextureViewId>>,
}

impl Cache {
    pub(super) fn offset(&self, mesh: AssetId<Mesh>, surface: Option<Surface>) -> u32 {
        surface
            .and_then(|s| self.addresses.get(&(mesh, s)).copied())
            .unwrap_or(0)
    }

    pub(super) fn changed(&self, images: &RenderAssets<GpuImage>) -> bool {
        self.views
            .iter()
            .any(|(&id, &old)| images.get(id).map(|im| im.texture_view.id()) != old)
    }

    pub(super) fn prepare(
        &mut self,
        gpu: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        active: &[Instance],
        meshes: &RenderAssets<RenderMesh>,
        images: &RenderAssets<GpuImage>,
        allocator: &MeshAllocator,
        fetch: bool,
    ) {
        self.views.clear();
        self.addresses.clear();
        let limit = (gpu.limits().max_storage_buffer_binding_size as u64 / 4).min(1 << 24) as u32;
        let mut cursor = 2u32;
        let mut jobs = Vec::new();
        let mut bytes = Vec::new();
        let alignment = gpu.limits().min_storage_buffer_offset_alignment as usize;
        let mut tiles = HashMap::new();
        let mut skipped = 0;
        for &(id, _, surface) in active.iter().filter(|_| fetch) {
            let Some(surface) = surface else { continue };
            if self.addresses.contains_key(&(id, surface)) {
                continue;
            }
            let maps = surface.maps.map(|key| {
                let image = images.get(key);
                self.views.insert(key, image.map(|im| im.texture_view.id()));
                image
            });
            let [Some(base), Some(a), Some(b), Some(c)] = maps else {
                continue;
            };
            let Some(mesh) = meshes.get(id) else { continue };
            let RenderMeshBufferInfo::Indexed { count, index_format } = mesh.buffer_info else {
                continue;
            };
            let Some(uv) = super::ray_dynamic::attribute(mesh, Mesh::ATTRIBUTE_UV_0) else {
                continue;
            };
            let (Some(v), Some(i)) = (allocator.mesh_vertex_slice(&id), allocator.mesh_index_slice(&id)) else {
                continue;
            };
            let size = if surface.kind == 1 { 64u32 } else { 32 };
            let new_tile = !tiles.contains_key(&surface);
            let words = 2 + count + if new_tile { 2 * size * size } else { 0 };
            if words > limit - cursor
                || v.buffer.size() > gpu.limits().max_storage_buffer_binding_size as u64
                || i.buffer.size() > gpu.limits().max_storage_buffer_binding_size as u64
            {
                skipped += 1;
                continue;
            }
            let tile = *tiles.entry(surface).or_insert(cursor + 2 + count);
            let stride = (mesh.layout.0.layout().array_stride / 4) as u32;
            let params = [
                v.range.start * stride,
                stride,
                i.range.start,
                count,
                uv,
                u32::from(index_format == wgpu::IndexFormat::Uint16),
                cursor,
                tile,
                size,
                surface.kind,
                u32::from(new_tile),
                0,
            ];
            let offset = bytes.len().next_multiple_of(alignment);
            bytes.resize(offset, 0u8);
            bytes.extend(params.into_iter().chain(surface.palette).flat_map(u32::to_le_bytes));
            self.addresses.insert((id, surface), cursor);
            cursor += words;
            jobs.push((
                v.buffer,
                i.buffer,
                [base, a, b, c],
                offset,
                count.max(if new_tile { size * size } else { 0 }),
            ));
        }
        let buffer = gpu.create_buffer(&wgpu::BufferDescriptor {
            label: Some("DAO hit surfaces"),
            size: cursor as u64 * 4,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        if fetch {
            info!(
                "PARAGON_RT: {} textured mesh bindings, {} diffuse tiles, {} KiB, {} over budget",
                jobs.len(),
                tiles.len(),
                cursor / 256,
                skipped
            );
        }
        self.buffer = Some(buffer);
        if jobs.is_empty() {
            return;
        }
        let pipeline = self.pipeline.get_or_insert_with(|| {
            let module = gpu.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("DAO hit materials"),
                source: wgpu::ShaderSource::Wgsl(include_str!("shaders/dao_hit_materials.wgsl").into()),
            });
            gpu.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("DAO hit materials"),
                layout: None,
                module: &module,
                entry_point: Some("prepare"),
                compilation_options: default(),
                cache: None,
            })
        });
        let layout = pipeline.get_bind_group_layout(0);
        let params = gpu.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("DAO surface jobs"),
            contents: &bytes,
            usage: wgpu::BufferUsages::STORAGE,
        });
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("DAO cache material UVs and reflectance"),
            ..default()
        });
        pass.set_pipeline(pipeline);
        for (v, i, images, offset, n) in jobs {
            let mut entries = vec![
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: v.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: i.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &params,
                        offset: offset as u64,
                        size: wgpu::BufferSize::new(112),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: self.buffer.as_ref().unwrap().as_entire_binding(),
                },
            ];
            for (k, image) in images.iter().enumerate() {
                entries.push(wgpu::BindGroupEntry {
                    binding: 4 + k as u32,
                    resource: wgpu::BindingResource::TextureView(&image.texture_view),
                });
            }
            let group = gpu.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("DAO material inputs"),
                layout: &layout,
                entries: &entries,
            });
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(n.div_ceil(64), 1, 1);
        }
    }
}
