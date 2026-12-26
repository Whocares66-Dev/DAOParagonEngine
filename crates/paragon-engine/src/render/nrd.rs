//! Optional NRD integration for the Windows Vulkan backend. Keep all external
//! images in GENERAL across the native dispatch and return ownership to wgpu.
use super::gtao::GtaoUniform;
use ash::vk::Handle;
use bevy::prelude::*;
use libloading::os::windows::Library;
use wgpu_hal::api::Vulkan;
type Create = unsafe extern "C" fn(u64, u64, u64, u32, u32, u32, u32, u32) -> usize;
type Dispatch = unsafe extern "C" fn(usize, u64, *const u64, *const f32, *const f32, *const f32, u32) -> i32;
type Destroy = unsafe extern "C" fn(usize);

struct Filter {
    key: (wgpu::Extent3d, u32, bool),
    context: usize,
    dispatch: Dispatch,
    destroy: Destroy,
    _library: Library,
    images: [wgpu::Texture; 8],
    views: [wgpu::TextureView; 8],
    pipelines: [wgpu::ComputePipeline; 3],
}
impl Drop for Filter {
    fn drop(&mut self) {
        // The bridge waits for idle before destroying its borrowed Vulkan resources.
        unsafe { (self.destroy)(self.context) }
    }
}
#[derive(Default)]
pub(crate) struct Denoisers {
    filters: [Option<Filter>; 2],
    failed: bool,
}
impl Filter {
    fn create(device: &wgpu::Device, size: wgpu::Extent3d, choice: u32, water: bool, mv: bool) -> Option<Self> {
        let mode = 1 + (choice - 1) / 3;
        let quality = (choice - 1) % 3;
        let path = std::env::current_exe().ok()?.parent()?.join("ParagonNRD.dll");
        // Resolve dependencies in the executable directory and system directory only.
        let library = unsafe { Library::load_with_flags(path, 0x100 | 0x800) }.ok()?;
        let create = unsafe { *library.get::<Create>(b"dao_create").ok()? };
        let dispatch = unsafe { *library.get::<Dispatch>(b"dao_dispatch").ok()? };
        let destroy = unsafe { *library.get::<Destroy>(b"dao_destroy").ok()? };
        let context = unsafe {
            let dev = device.as_hal::<Vulkan>()?;
            create(
                dev.shared_instance().raw_instance().handle().as_raw(),
                dev.raw_physical_device().as_raw(),
                dev.raw_device().handle().as_raw(),
                dev.queue_family_index(),
                size.width,
                size.height,
                mode,
                quality,
            )
        };
        if context == 0 {
            return None;
        }
        let images = std::array::from_fn(|i| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some("NRD signal"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: if i == 0 {
                    wgpu::TextureFormat::R32Float
                } else {
                    wgpu::TextureFormat::Rgba16Float
                },
                usage: wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::STORAGE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            })
        });
        let views = std::array::from_fn(|i| images[i].create_view(&Default::default()));
        let source = include_str!("../../../../native/nrd/signals.wgsl")
            .replace("WATER_PASS", &water.to_string())
            .replace("REBLUR_MODE", &(mode == 1).to_string())
            .replace("HAS_MOTION", &mv.to_string());
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("NRD inputs and resolve"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let pipelines = ["prepare", "vectors", "resolve"].map(|name| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(name),
                layout: None,
                module: &module,
                entry_point: Some(name),
                compilation_options: Default::default(),
                cache: None,
            })
        });
        Some(Self {
            key: (size, choice, mv),
            context,
            dispatch,
            destroy,
            _library: library,
            images,
            views,
            pipelines,
        })
    }
}
impl Denoisers {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn run(
        &mut self,
        device: &wgpu::Device,
        ctx: &mut bevy::render::renderer::RenderContext,
        choice: u32,
        water: bool,
        raw: &wgpu::Texture,
        direct: &wgpu::TextureView,
        depth: &wgpu::TextureView,
        motion: Option<&wgpu::TextureView>,
        uniform: &wgpu::Buffer,
        u: &GtaoUniform,
    ) -> bool {
        if choice == 0 || choice > 6 || self.failed || !raw.usage().contains(wgpu::TextureUsages::COPY_DST) {
            return false;
        }
        let size = raw.size();
        let mv = motion.is_some() && !water;
        let slot = &mut self.filters[usize::from(water)];
        if slot.as_ref().map(|f| f.key) != Some((size, choice, mv)) {
            *slot = None;
            *slot = Filter::create(device, size, choice, water, mv);
        }
        let Some(f) = slot else {
            warn!("NRD unavailable, keeping engine filtering");
            self.failed = true;
            return false;
        };
        let source = raw.create_view(&Default::default());
        let v = &f.views;
        let pass = |enc: &mut wgpu::CommandEncoder, index: usize, resources: &[(u32, &wgpu::TextureView)]| {
            let pipe = &f.pipelines[index];
            let mut entries: Vec<_> = resources
                .iter()
                .map(|&(binding, view)| wgpu::BindGroupEntry {
                    binding,
                    resource: wgpu::BindingResource::TextureView(view),
                })
                .collect();
            if index != 1 {
                entries.push(wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform.as_entire_binding(),
                });
            }
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("NRD"),
                layout: &pipe.get_bind_group_layout(0),
                entries: &entries,
            });
            let mut compute = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("NRD"),
                ..Default::default()
            });
            compute.set_pipeline(pipe);
            compute.set_bind_group(0, &group, &[]);
            compute.dispatch_workgroups(size.width.div_ceil(8), size.height.div_ceil(8), 1);
        };
        let encoder = ctx.command_encoder();
        pass(
            encoder,
            0,
            &[
                (1, &source),
                (2, depth),
                (3, &v[0]),
                (4, &v[1]),
                (5, &v[3]),
                (6, &v[4]),
                (14, direct),
            ],
        );
        pass(
            encoder,
            1,
            &[(7, motion.unwrap_or(&source)), (8, &v[2]), (12, &v[5]), (13, &v[6])],
        );
        let mut handles = [0u64; 7];
        for (i, h) in handles.iter_mut().enumerate() {
            let Some(tex) = (unsafe { f.images[i].as_hal::<Vulkan>() }) else {
                return false;
            };
            *h = unsafe { tex.raw_handle() }.as_raw();
        }
        encoder.transition_resources(
            std::iter::empty(),
            f.images[..7].iter().map(|texture| wgpu::TextureTransition {
                texture,
                selector: None,
                state: wgpu::TextureUses::STORAGE_READ_WRITE,
            }),
        );
        let lens = u.lens_proj;
        let proj = Mat4::from_cols(
            Vec4::X * (2. / lens.x),
            Vec4::Y * (2. / lens.y),
            Vec4::new(0., 0., lens.z, -1.),
            Vec4::Z * lens.w,
        );
        let view = (u.world_from_gtao * Mat4::from_scale(Vec3::new(1., 1., -1.))).inverse();
        // Half-resolution lighting samples the lower-right depth texel.
        // Full-resolution reflections share the camera jitter only.
        let mut jitter = [u.jitter_uv.x * size.width as f32, u.jitter_uv.y * size.height as f32];
        if water {
            if size.width == 2 * u.params.z.recip().round() as u32 {
                jitter[0] -= 0.5;
            }
            if size.height == 2 * u.params.w.recip().round() as u32 {
                jitter[1] -= 0.5;
            }
        }
        let reset = u.history.z < 0.5;
        // NRI wraps only this command buffer and restores the states above.
        let mut native = device.create_command_encoder(&Default::default());
        let ok = unsafe {
            native.as_hal_mut::<Vulkan, _, _>(|cmd| {
                cmd.is_some_and(|cmd| {
                    (f.dispatch)(
                        f.context,
                        cmd.raw_handle().as_raw(),
                        handles.as_ptr(),
                        proj.to_cols_array().as_ptr(),
                        view.to_cols_array().as_ptr(),
                        jitter.as_ptr(),
                        u32::from(reset) + 2 * u32::from(mv),
                    ) != 0
                })
            })
        };
        if !ok {
            self.failed = true;
            warn!("NRD dispatch failed, keeping engine filtering");
            return false;
        }
        ctx.add_command_buffer(native.finish());
        let encoder = ctx.command_encoder();
        pass(
            encoder,
            2,
            &[
                (1, &source),
                (2, depth),
                (9, &v[5]),
                (10, &v[6]),
                (11, &v[7]),
                (14, direct),
            ],
        );
        encoder.copy_texture_to_texture(f.images[7].as_image_copy(), raw.as_image_copy(), size);
        if water {
            bevy::log::info_once!("NRD: reflection dispatch choice={choice}");
        } else {
            bevy::log::info_once!("NRD: lighting dispatch choice={choice} motion={mv}");
        }
        true
    }
}
