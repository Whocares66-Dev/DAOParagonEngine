//! The game's vignette (#25): da_vignette.dds blended over the frame's two
//! top corners after the grade, as the engine's GUI pass draws it before the interface's movies.
//!
//! Read in the exe (GOG 1.05):
//! - `IGraphicsInternal::vfunction2` (0x00529C70) makes it when the renderer starts with the GUI:
//!   the material object `VignetteGUI` (VignetteGUI.mao: MixGUI.mat's LinearTextureInterpolation
//!   semantic, `InputTexture` da_vignette.dds) and 0x005297B0's mesh, two quads in clip space at
//!   the frame's left and right quarters (`paragon_core::rendering::vignette::build_vignette_mesh`).
//! - `IGraphicsInternal::vfunction23` (0x00528BB0), the frame's end: after the frame effects and
//!   the grade, and only while the GUI system's byte +0x7C is set, it draws it (0x005277E0), then
//!   the movies. The byte is 1 from `GUISystem`'s constructor (0x00524240) and is set only by
//!   0x00523900 (slot 16 of the IGUISystem table at +8), which hands the same flag to the object at
//!   +0x120; who calls it was not found.
//! - Seen in frame captures of the game (Redcliffe by day, 2026-10-23, no photo cam): MixGUI.psh
//!   over da_vignette.dds, 4 triangles and 8 vertices, SRCALPHA / INVSRCALPHA, right after the
//!   grade's HSLMatrix draw and before the first Scaleform draw; still drawn with the HUD hidden
//!   by `ToggleMainInterfaceMessage`.
//!
//! Drawn on every vanilla frame, as the exe does (read, #169 settled): the byte +0x7C is cleared only by
//! `GUISystem::SetGuiVisible` 0x00523900 (slot 11 of the system's table, so no direct caller), and the one call of that
//! slot is `EclipseGame::CreateGUISystem` 0x004063B0, `(**(vtable + 0x2C))(0)` when the game object's byte +0x250 is
//! set. That byte is set in one place, `EclipseGame::ProcessCommandLineOption` 0x00404B10, by the `capturemovie` option
//! (with the capture's folder, the renderer's flag and the console's), a developer's recording start, not a player's.
//! Paragon has no such start, so the interface is always visible and the vignette is drawn.

use crate::render::frame::GameFrameEffects;
use crate::render::pre_render::CachedBindGroup;
use bevy::asset::embedded_asset;
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::core_pipeline::tonemapping::tonemapping;
use bevy::mesh::VertexBufferLayout;
use bevy::prelude::*;
use bevy::render::camera::ExtractedCamera;
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::binding_types::{sampler, texture_2d};
use bevy::render::render_resource::{
    BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, BlendComponent, BlendFactor, BlendOperation,
    BlendState, Buffer, BufferInitDescriptor, BufferUsages, CachedRenderPipelineId, ColorTargetState, ColorWrites,
    FilterMode, FragmentState, IndexFormat, LoadOp, MipmapFilterMode, Operations, PipelineCache,
    RenderPassColorAttachment, RenderPassDescriptor, RenderPipelineDescriptor, Sampler, SamplerBindingType,
    SamplerDescriptor, ShaderStages, StoreOp, TextureFormat, TextureSampleType, TextureViewId, VertexFormat,
    VertexState, VertexStepMode,
};
use bevy::render::renderer::{RenderContext, RenderDevice, ViewQuery};
use bevy::render::texture::GpuImage;
use bevy::render::view::ViewTarget;
use bevy::render::{Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::Shader;
use paragon_core::rendering::vignette::{INDEX_COUNT, build_vignette_mesh};
use std::collections::HashMap;

pub(crate) fn register(app: &mut App) {
    if app
        .world()
        .contains_resource::<bevy::asset::io::embedded::EmbeddedAssetRegistry>()
    {
        embedded_asset!(app, "shaders/dao_vignette.wesl");
    }
    app.add_plugins(ExtractResourcePlugin::<VignetteTexture>::default())
        .add_systems(Startup, load_texture);
    let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    render_app
        .add_systems(RenderStartup, init_pipeline)
        .add_systems(Render, prepare_pipelines.in_set(RenderSystems::Prepare))
        .add_systems(
            Core3d,
            vignette
                .in_set(Core3dSystems::PostProcess)
                .after(crate::render::frame_draw::frame_effects)
                .before(tonemapping),
        );
}

/// da_vignette.dds (its colour near black, its alpha the darkening).
#[derive(Resource, ExtractResource, Clone, Default)]
#[extract_app(RenderApp)]
struct VignetteTexture(Handle<Image>);

fn load_texture(
    mut commands: Commands,
    install: Option<Res<crate::world::level::Install>>,
    images: Option<ResMut<Assets<Image>>>,
) {
    let (Some(install), Some(mut images)) = (install, images) else {
        return;
    };
    let file = "da_vignette.dds";
    let handle = crate::render::stored_texture(file, install.0.read(file), &mut images).unwrap_or_default();
    if let Some(mut image) = images.get_mut(&handle) {
        // The HDR blend operates on linear RGB. The sRGB texture view decodes RGB and keeps alpha as stored.
        image.texture_descriptor.format = TextureFormat::Rgba8UnormSrgb;
    }
    commands.insert_resource(VignetteTexture(handle));
}

#[derive(Resource)]
struct VignettePipeline {
    layout: BindGroupLayoutDescriptor,
    /// MixGUILin.sta: linear, clamped.
    linear: Sampler,
    /// 0x005297B0's mesh: its vertices (0x005299CD) and its 16-bit indices (0x00529A62). Made once: wgpu loses no
    /// buffer, where the exe makes them again after a lost device.
    vertices: Buffer,
    indices: Buffer,
    shader: Handle<Shader>,
    ids: HashMap<TextureFormat, CachedRenderPipelineId>,
}

fn init_pipeline(mut commands: Commands, device: Res<RenderDevice>, assets: Res<AssetServer>) {
    let layout = BindGroupLayoutDescriptor::new(
        "dao_vignette_layout",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (
                texture_2d(TextureSampleType::Float { filterable: true }),
                sampler(SamplerBindingType::Filtering),
            ),
        ),
    );
    let linear = device.create_sampler(&SamplerDescriptor {
        mag_filter: FilterMode::Linear,
        min_filter: FilterMode::Linear,
        mipmap_filter: MipmapFilterMode::Linear,
        ..default()
    });
    let mesh = build_vignette_mesh();
    let vertices = device.create_buffer_with_data(&BufferInitDescriptor {
        label: Some("dao_vignette_vertices"),
        contents: &mesh.vertex_bytes(),
        usage: BufferUsages::VERTEX,
    });
    let indices = device.create_buffer_with_data(&BufferInitDescriptor {
        label: Some("dao_vignette_indices"),
        contents: &mesh.index_bytes(),
        usage: BufferUsages::INDEX,
    });
    commands.insert_resource(VignettePipeline {
        layout,
        linear,
        vertices,
        indices,
        shader: assets.load("embedded://paragon_engine/render/shaders/dao_vignette.wesl"),
        ids: HashMap::new(),
    });
}

const MIX: BlendComponent = BlendComponent {
    src_factor: BlendFactor::SrcAlpha,
    dst_factor: BlendFactor::OneMinusSrcAlpha,
    operation: BlendOperation::Add,
};

fn prepare_pipelines(
    mut pipeline: ResMut<VignettePipeline>,
    cache: Res<PipelineCache>,
    views: Query<&ViewTarget, With<GameFrameEffects>>,
) {
    for view in &views {
        let format = view.main_texture_format();
        if pipeline.ids.contains_key(&format) {
            continue;
        }
        let descriptor = RenderPipelineDescriptor {
            label: Some("dao_vignette".into()),
            layout: vec![pipeline.layout.clone()],
            vertex: VertexState {
                shader: pipeline.shader.clone(),
                entry_point: Some("vertex".into()),
                // The mesh's declaration (0x00529835): a position of four floats at offset 0, then a texture
                // coordinate of two at 0x10.
                buffers: vec![VertexBufferLayout::from_vertex_formats(
                    VertexStepMode::Vertex,
                    [VertexFormat::Float32x4, VertexFormat::Float32x2],
                )],
                ..default()
            },
            fragment: Some(FragmentState {
                shader: pipeline.shader.clone(),
                entry_point: Some("fragment".into()),
                targets: vec![Some(ColorTargetState {
                    format,
                    // MixGUILin.sta: SRCALPHA, INVSRCALPHA, for the alpha too (no separate alpha blend).
                    blend: Some(BlendState { color: MIX, alpha: MIX }),
                    write_mask: ColorWrites::ALL,
                })],
                ..default()
            }),
            ..default()
        };
        let id = cache.queue_render_pipeline(descriptor);
        pipeline.ids.insert(format, id);
    }
}

fn vignette(
    view: ViewQuery<(&ViewTarget, &ExtractedCamera), With<GameFrameEffects>>,
    pipeline: Res<VignettePipeline>,
    cache: Res<PipelineCache>,
    images: Res<RenderAssets<GpuImage>>,
    texture: Option<Res<VignetteTexture>>,
    mut bind_group: Local<CachedBindGroup<TextureViewId, 1>>,
    mut ctx: RenderContext,
) {
    let (target, camera) = view.into_inner();
    let (Some(render), Some(image)) = (
        pipeline
            .ids
            .get(&target.main_texture_format())
            .and_then(|id| cache.get_render_pipeline(*id)),
        texture.and_then(|t| images.get(&t.0)),
    ) else {
        bind_group.clear();
        return;
    };
    let device = ctx.render_device();
    let group = bind_group.get_or_create(image.texture_view.id(), || {
        let layout = cache.get_bind_group_layout(&pipeline.layout);
        device.create_bind_group(
            "dao_vignette_group",
            &layout,
            &BindGroupEntries::sequential((&image.texture_view, &pipeline.linear)),
        )
    });
    let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some("dao_vignette_pass"),
        color_attachments: &[Some(RenderPassColorAttachment {
            view: target.main_texture_view(),
            depth_slice: None,
            resolve_target: None,
            // Over the frame as it is (Operations' default would clear it).
            ops: Operations {
                load: LoadOp::Load,
                store: StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    if let Some(viewport) = camera.viewport.as_ref() {
        pass.set_camera_viewport(viewport);
    }
    pass.set_render_pipeline(render);
    pass.set_bind_group(0, group, &[]);
    pass.set_vertex_buffer(0, pipeline.vertices.slice(..));
    pass.set_index_buffer(pipeline.indices.slice(..), IndexFormat::Uint16);
    // The two quads, two triangles each.
    pass.draw_indexed(0..INDEX_COUNT as u32, 0, 0..1);
}

#[cfg(test)]
#[test]
#[ignore = "requires a graphics adapter for offscreen readback"]
fn vignette_quads_use_camera_viewport() {
    use bevy::camera::{RenderTarget, Viewport};
    use bevy::render::{
        RenderPlugin,
        extract_component::ExtractComponentPlugin,
        gpu_readback::{Readback, ReadbackComplete},
        pipelined_rendering::PipelinedRenderingPlugin,
        render_resource::TextureUsages,
        view::{Msaa, Tonemapping},
    };
    use bevy::window::ExitCondition;

    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: None,
                exit_condition: ExitCondition::DontExit,
                ..default()
            })
            .set(RenderPlugin {
                synchronous_pipeline_compilation: true,
                ..default()
            })
            .disable::<bevy::winit::WinitPlugin>()
            .disable::<PipelinedRenderingPlugin>()
            .disable::<bevy::audio::AudioPlugin>()
            .disable::<bevy::gilrs::GilrsPlugin>(),
    )
    .add_plugins(ExtractComponentPlugin::<GameFrameEffects>::default());
    register(&mut app);
    app.finish();
    app.cleanup();
    let mut images = app.world_mut().resource_mut::<Assets<Image>>();
    let white = images.add(Image::default());
    let mut target = Image::new_target_texture(2560, 1080, TextureFormat::Rgba8UnormSrgb, None);
    target.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    let target = images.add(target);
    app.insert_resource(VignetteTexture(white));
    app.world_mut().spawn((
        Camera3d::default(),
        GameFrameEffects,
        Msaa::Off,
        Tonemapping::None,
        bevy::render::view::DebandDither::Disabled,
        Camera {
            viewport: Some(Viewport {
                physical_position: UVec2::new(320, 0),
                physical_size: UVec2::new(1920, 1080),
                ..default()
            }),
            clear_color: ClearColorConfig::Custom(Color::BLACK),
            ..default()
        },
        RenderTarget::Image(target.clone().into()),
    ));
    for _ in 0..10 {
        app.update();
    }
    let (tx, rx) = std::sync::mpsc::channel();
    app.world_mut()
        .spawn(Readback::texture(target))
        .observe(move |event: On<ReadbackComplete>| {
            let row = &event.data[540 * 2560 * 4..541 * 2560 * 4];
            let edges = (1..2560)
                .filter(|&x| (row[4 * x] > 128) != (row[4 * (x - 1)] > 128))
                .collect::<Vec<_>>();
            tx.send(edges).unwrap();
        });
    for _ in 0..60 {
        app.update();
        if let Ok(edges) = rx.try_recv() {
            assert_eq!(edges, [320, 800, 1760, 2240]);
            return;
        }
    }
    panic!("no vignette readback");
}
