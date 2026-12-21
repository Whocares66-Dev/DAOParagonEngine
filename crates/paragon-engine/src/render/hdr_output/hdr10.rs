//! HDR10 output for a driver that offers no scRGB surface. The cameras, the interface and screenshots
//! keep the linear scRGB frame they have on every other HDR display. It is drawn into a texture here and
//! encoded for the swapchain once the whole frame is done.
use super::{HDR_FORMAT, HDR10_FORMAT};
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::renderer::{RenderDevice, RenderGraph, RenderGraphSystems, RenderQueue};
use bevy::render::view::ExtractedWindow;
use bevy::window::PrimaryWindow;

#[derive(Resource, Default)]
pub(super) struct Hdr10 {
    frame: Option<wgpu::Texture>,
    pipeline: Option<wgpu::RenderPipeline>,
}

impl Hdr10 {
    /// The texture the cameras draw in place of this swapchain image. None for an image they draw themselves.
    pub(super) fn frame_for(&mut self, device: &wgpu::Device, image: &wgpu::Texture) -> Option<&wgpu::Texture> {
        if image.format() != HDR10_FORMAT {
            self.frame = None;
            return None;
        }
        if self.frame.as_ref().is_none_or(|frame| frame.size() != image.size()) {
            self.frame = Some(device.create_texture(&wgpu::TextureDescriptor {
                label: Some("HDR10 linear frame"),
                size: image.size(),
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: HDR_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            }));
        }
        self.frame.as_ref()
    }

    /// What the cameras drew for this swapchain image: the linear frame, or the image itself.
    pub(super) fn drawn<'a>(&'a self, image: &'a wgpu::Texture) -> &'a wgpu::Texture {
        match &self.frame {
            Some(frame) if image.format() == HDR10_FORMAT => frame,
            _ => image,
        }
    }

    fn encode(&mut self, device: &wgpu::Device, encoder: &mut wgpu::CommandEncoder, image: &wgpu::Texture) {
        let Some(frame) = self.frame.as_ref().filter(|_| image.format() == HDR10_FORMAT) else {
            return;
        };
        let pipeline = self.pipeline.get_or_insert_with(|| create_pipeline(device));
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("HDR10 encode"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&frame.create_view(&default())),
            }],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("HDR10 encode"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &image.create_view(&default()),
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..default()
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &bindings, &[]);
        pass.draw(0..3, 0..1);
    }
}

fn create_pipeline(device: &wgpu::Device) -> wgpu::RenderPipeline {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("HDR10 encode"),
        source: wgpu::ShaderSource::Wgsl(include_str!("hdr10.wgsl").into()),
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("HDR10 encode"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vertex"),
            compilation_options: default(),
            buffers: &[],
        },
        primitive: default(),
        depth_stencil: None,
        multisample: default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fragment"),
            compilation_options: default(),
            targets: &[Some(HDR10_FORMAT.into())],
        }),
        multiview_mask: None,
        cache: None,
    })
}

pub(super) fn register(app: &mut App) {
    app.sub_app_mut(RenderApp)
        .init_resource::<Hdr10>()
        // Every camera's commands are submitted before Finish, and the image is presented after it.
        .add_systems(RenderGraph, encode.in_set(RenderGraphSystems::Finish));
}

fn encode(
    mut hdr10: ResMut<Hdr10>,
    windows: Query<&ExtractedWindow, With<PrimaryWindow>>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
) {
    if hdr10.frame.is_none() {
        return;
    }
    let Ok(window) = windows.single() else { return };
    let Some(image) = &window.swap_chain_texture else {
        return;
    };
    let mut encoder = device.create_command_encoder(&default());
    hdr10.encode(device.wgpu_device(), &mut encoder, &image.texture);
    queue.submit([encoder.finish()]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::test_gpu;

    /// (scRGB pixel, PQ code). 1.25 is 100 nits, 2.5375 is 203 (BT.2408's reference white), 12.5 is 1,000.
    const PIXELS: [([f32; 3], [f32; 3]); 7] = [
        ([0.0; 3], [0.0; 3]),
        ([1.25; 3], [0.5081; 3]),
        ([2.5375; 3], [0.5807; 3]),
        ([12.5; 3], [0.7518; 3]),
        ([200.0; 3], [1.0; 3]),
        ([1.25, 0.0, 0.0], [0.4621, 0.2713, 0.1767]),
        ([-1.0; 3], [0.0; 3]),
    ];

    /// Code values of BT.2100 PQ from its definition, for scRGB pixels of a known luminance.
    #[test]
    fn frame_is_encoded_to_bt2020_pq() {
        let Some(gpu) = test_gpu::resources() else { return };
        let (render_device, queue) = (&gpu.0, &gpu.1);
        let device = render_device.wgpu_device();
        let texture = |usage| wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: PIXELS.len() as u32,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: HDR10_FORMAT,
            usage,
            view_formats: &[],
        };
        let image = device.create_texture(&texture(
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        ));
        let mut hdr10 = Hdr10::default();
        let frame = hdr10
            .frame_for(device, &image)
            .expect("an HDR10 image needs a frame")
            .clone();
        assert_eq!(frame.format(), HDR_FORMAT);
        // The cameras' frame takes no upload. Encode a texture of the same format that does.
        let source = device.create_texture(&wgpu::TextureDescriptor {
            format: HDR_FORMAT,
            usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
            ..texture(wgpu::TextureUsages::empty())
        });
        let texels: Vec<u8> = PIXELS
            .iter()
            .flat_map(|(rgb, _)| [rgb[0], rgb[1], rgb[2], 1.0])
            .flat_map(|value| half::f16::from_f32(value).to_le_bytes())
            .collect();
        queue.write_texture(
            source.as_image_copy(),
            &texels,
            wgpu::TexelCopyBufferLayout {
                bytes_per_row: Some(texels.len() as u32),
                ..default()
            },
            source.size(),
        );
        hdr10.frame = Some(source);
        let row = RenderDevice::align_copy_bytes_per_row(PIXELS.len() * 4) as u32;
        let copied = render_device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(row),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let mut encoder = render_device.create_command_encoder(&default());
        hdr10.encode(device, &mut encoder, &image);
        encoder.copy_texture_to_buffer(
            image.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &copied,
                layout: wgpu::TexelCopyBufferLayout {
                    bytes_per_row: Some(row),
                    ..default()
                },
            },
            image.size(),
        );
        queue.submit([encoder.finish()]);
        let bytes = test_gpu::buffer_bytes(render_device, queue, &copied, 0, u64::from(row));
        for ((scrgb, expected), texel) in PIXELS.iter().zip(bytes.as_chunks::<4>().0) {
            let packed = u32::from_le_bytes(*texel);
            let shown = [0, 10, 20].map(|shift| ((packed >> shift) & 1023) as f32 / 1023.0);
            for (shown, expected) in shown.iter().zip(expected) {
                assert!((shown - expected).abs() < 0.002, "{scrgb:?}: {shown} for {expected}");
            }
        }
    }

    #[test]
    fn only_an_hdr10_image_is_drawn_through_a_frame() {
        let Some(gpu) = test_gpu::resources() else { return };
        let device = gpu.0.wgpu_device();
        let image = |format, width| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d {
                    width,
                    height: 2,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
        };
        let mut hdr10 = Hdr10::default();
        let small = image(HDR10_FORMAT, 2);
        let first = hdr10.frame_for(device, &small).cloned();
        assert_eq!(hdr10.frame_for(device, &small), first.as_ref(), "kept between frames");
        assert_eq!(Some(hdr10.drawn(&small)), first.as_ref());
        let resized = image(HDR10_FORMAT, 4);
        assert_eq!(hdr10.frame_for(device, &resized).unwrap().size(), resized.size());
        let scrgb = image(HDR_FORMAT, 4);
        assert_eq!(hdr10.drawn(&scrgb), &scrgb);
        assert_eq!(hdr10.frame_for(device, &scrgb), None);
        assert!(hdr10.frame.is_none());
    }

    #[test]
    fn shader_translates_for_vulkan() {
        crate::render::shader_validation::validate_and_lower_with_caps(
            "hdr10.wgsl",
            include_str!("hdr10.wgsl"),
            naga::valid::Capabilities::empty(),
            default(),
        );
    }
}
