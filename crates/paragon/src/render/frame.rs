//! The game's frame effects before its grade, for the vanilla path (#32): da_dof, da_fade and da_bloom as
//! the engine runs them at the frame's end (lib-agent-2's reading, DAOLib dev/FRAME_EFFECTS.md),
//! in their layers' order: da_dof (5, dof.rs, only where a cutscene switches it on), da_fade and da_bloom (10: the tie
//! as the game's frame draws it, #206), da_blurdesaturate (15), then the grade (da_hsvmatrix, 20; grade.rs). Each reads the frame as the one before left it, as the game's
//! copy to BackBufferCopy after every effect gives it.
//!
//! - da_bloom: the frame's light mask into a half-size target, blurred along x into a second and
//!   along y back, then added to the frame by its alpha times GlowIntensity.
//! - da_fade: a radial blur, greyed toward the edges by fadesaturatemask.dds, then an edge ripple
//!   by fadeeffectmask.dds over the application's time.
//!
//! Each effect's values are its .arl's (the level's layout), clamped to their ranges in the
//! effect's .ffx.xml as 0x0045DDE0 does: only da_fade's BlurStrength's (-20 to 20) is known.
//! Not yet: the effects' minlod against the detail setting (every effect runs).

use crate::render::grade::GameGrade;
use bevy::asset::embedded_asset;
use bevy::core_pipeline::FullscreenShader;
use bevy::core_pipeline::fullscreen_material::fullscreen_material_system;
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::core_pipeline::tonemapping::tonemapping;
use bevy::prelude::*;
use bevy::render::extract_component::{
    ComponentUniforms, DynamicUniformIndex, ExtractComponent, ExtractComponentPlugin, UniformComponentPlugin,
};
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::binding_types::{sampler, texture_2d, uniform_buffer};
use bevy::render::render_resource::{
    BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, CachedRenderPipelineId, ColorTargetState,
    ColorWrites, Extent3d, FilterMode, FragmentState, Operations, PipelineCache, RenderPassColorAttachment,
    RenderPassDescriptor, RenderPipelineDescriptor, Sampler, SamplerBindingType, SamplerDescriptor, ShaderStages,
    ShaderType, TextureDescriptor, TextureDimension, TextureFormat, TextureSampleType, TextureUsages, TextureView,
};
use bevy::render::renderer::{RenderContext, RenderDevice, ViewQuery};
use bevy::render::texture::{CachedTexture, GpuImage, TextureCache};
use bevy::render::view::{ViewDepthStencilTexture, ViewTarget};
use bevy::render::{Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::Shader;
use std::collections::HashMap;

pub struct FramePlugin;

impl Plugin for FramePlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "shaders/dao_frame.wesl");
        embedded_asset!(app, "shaders/dao_dof.wesl");
        app.add_plugins((
            ExtractComponentPlugin::<GameFrameEffects>::default(),
            UniformComponentPlugin::<GameFrameEffects>::default(),
            ExtractResourcePlugin::<FadeMasks>::default(),
        ))
        .add_systems(Startup, load_masks)
        .add_systems(Update, (keep_time, keep_near));
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .add_systems(RenderStartup, (init_pipelines, crate::render::dof::init_pipelines))
            .add_systems(
                Render,
                (
                    (prepare_pipelines, crate::render::dof::prepare_pipelines).in_set(RenderSystems::Prepare),
                    (prepare_targets, crate::render::dof::prepare_targets).in_set(RenderSystems::PrepareResources),
                ),
            )
            .add_systems(
                Core3d,
                frame_effects
                    .in_set(Core3dSystems::PostProcess)
                    .before(tonemapping)
                    .before(fullscreen_material_system::<GameGrade>),
            );
    }
}

/// The area's frame effects, on the vanilla camera: da_bloom's Brightness, Contrast and
/// GlowIntensity (w 1 where it runs), its HBlurWidth and VBlurWidth, and da_fade's BlurStrength and
/// the application's time (z 1 where it runs).
#[derive(Component, ExtractComponent, Clone, Copy, ShaderType, Debug, Default, PartialEq)]
#[extract_app(RenderApp)]
pub struct GameFrameEffects {
    pub bloom: Vec4,
    pub blur: Vec4,
    pub fade: Vec4,
    /// da_blurdesaturate, behind a full-screen screen (the book frame): x how far it has faded in, 0 to 1.
    pub book: Vec4,
    /// HSLMatrixFade's colour matrix (HSLMatrix.vsh's rows, offset in w) at saturation 0.5, brightness 1, contrast 1, hue 1.
    pub book_rows: [Vec4; 3],
    /// da_dof (dof.rs): FocusDistance, FocalRadius, NearFade and FarFade; WeightBlur, ArtifactBlur, MaxBlur and
    /// RenderBlurRadius; and x 1 where it runs, y the camera's near plane, z the focal plane the distance is clamped to.
    pub dof_a: Vec4,
    pub dof_b: Vec4,
    pub dof_c: Vec4,
    /// Debug (PARAGON_FRAME_STAGE): x 0 the effects as the game runs them, 1 without da_bloom, 2 the LightMask after
    /// the mask pass shown in place of the frame, 3 the LightMask after the second blur, 4 the bloom's added term, 5 none of
    /// the effects (with PARAGON_NO_GRADE, the scene as drawn).
    pub debug: Vec4,
}

impl GameFrameEffects {
    /// The effects a level's layout runs, none where it runs neither.
    /// The book frame's matrix: saturation 0.5, brightness and contrast 1, hue 1 degree (lib-agent-2's reading of the
    /// effect's values, set by GUIBookback).
    pub fn book_matrix() -> [Vec4; 3] {
        crate::render::grade::matrix(&daolib_sys::AreaGrade {
            curve: String::new(),
            brightness: 1.0,
            contrast: 1.0,
            hue: 1.0,
            saturation: 0.5,
        })
    }

    pub fn of_layout(layout: &daolib_sys::LevelLayout) -> Option<Self> {
        let mut out = Self {
            book_rows: Self::book_matrix(),
            ..Self::default()
        };
        if let Some(bloom) = layout.effect("da_bloom") {
            let value = |name: &str| bloom.parameter(name).unwrap_or(0.0);
            out.bloom = Vec4::new(value("Brightness"), value("Contrast"), value("GlowIntensity"), 1.0);
            out.blur = Vec4::new(value("HBlurWidth"), value("VBlurWidth"), 0.0, 0.0);
        }
        if let Some(fade) = layout.effect("da_fade") {
            let strength = fade.parameter("BlurStrength").unwrap_or(0.0).clamp(-20.0, 20.0);
            out.fade = Vec4::new(strength, 0.0, 1.0, 0.0);
        }
        (out.bloom.w > 0.0 || out.fade.z > 0.0).then_some(out)
    }
}

/// da_fade's two masks (their alphas): fadesaturatemask.dds, how much of the colour the radial
/// blur keeps, and fadeeffectmask.dds, where the ripple is not.
#[derive(Resource, ExtractResource, Clone, Default)]
#[extract_app(RenderApp)]
pub struct FadeMasks {
    saturate: Handle<Image>,
    effect: Handle<Image>,
}

fn load_masks(mut commands: Commands, install: Res<crate::world::level::Install>, mut images: ResMut<Assets<Image>>) {
    let mut load = |name: &str| match install
        .0
        .read(&format!("{name}.dds"))
        .and_then(|b| daolib_sys::Picture::decode(&b, false))
    {
        Ok(picture) => images.add(crate::convert::with_mips(&picture, TextureFormat::Rgba8Unorm, |_| {})),
        Err(e) => {
            warn!("{name}.dds: {e}");
            Handle::default()
        }
    };
    commands.insert_resource(FadeMasks {
        saturate: load("fadesaturatemask"),
        effect: load("fadeeffectmask"),
    });
}

/// The application's time for FadeDistortion (g_fApplicationTime: inferred, the application's
/// clock in seconds), wrapped as Bevy wraps it.
fn keep_time(time: Res<Time>, mut cameras: Query<(&mut GameFrameEffects, Option<&mut GameGrade>)>) {
    static STAGE: std::sync::OnceLock<(f32, bool)> = std::sync::OnceLock::new();
    let (stage, no_grade) = *STAGE.get_or_init(|| {
        (
            std::env::var("PARAGON_FRAME_STAGE")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0.0),
            std::env::var_os("PARAGON_NO_GRADE").is_some(),
        )
    });
    for (mut effects, grade) in &mut cameras {
        effects.fade.y = time.elapsed_secs_wrapped();
        effects.debug.x = stage;
        if let (true, Some(mut grade)) = (no_grade, grade) {
            *grade = GameGrade::default();
        }
    }
}

/// The camera's near plane, which turns the depth buffer's depth into a distance (dof.rs).
fn keep_near(mut cameras: Query<(&mut GameFrameEffects, &Projection)>) {
    for (mut effects, projection) in &mut cameras {
        if let Projection::Perspective(p) = projection
            && effects.dof_c.y != p.near
        {
            effects.dof_c.y = p.near;
        }
    }
}

/// The passes, by the shader's entry point.
const PASSES: [&str; 10] = [
    "bloom_mask",
    "bloom_hblur",
    "bloom_vblur",
    "book_hblur",
    "book_vblur",
    "bloom_comp",
    "fade_radial",
    "fade_distort",
    "book_comp",
    "debug_show",
];

/// The half-size targets' format: the game's A8R8G8B8, holding gamma values as stored.
const HALF: TextureFormat = TextureFormat::Rgba8Unorm;

#[derive(Resource)]
struct FramePipelines {
    layout: BindGroupLayoutDescriptor,
    point: Sampler,
    linear: Sampler,
    shader: Handle<Shader>,
    vertex: bevy::render::render_resource::VertexState,
    ids: HashMap<(&'static str, TextureFormat), CachedRenderPipelineId>,
}

fn init_pipelines(
    mut commands: Commands,
    device: Res<RenderDevice>,
    assets: Res<AssetServer>,
    fullscreen: Res<FullscreenShader>,
) {
    let layout = BindGroupLayoutDescriptor::new(
        "dao_frame_layout",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (
                texture_2d(TextureSampleType::Float { filterable: true }),
                texture_2d(TextureSampleType::Float { filterable: true }),
                sampler(SamplerBindingType::Filtering),
                sampler(SamplerBindingType::Filtering),
                uniform_buffer::<GameFrameEffects>(true),
            ),
        ),
    );
    // Clamped at the edges, point and linear as the effects' states say.
    let point = device.create_sampler(&SamplerDescriptor::default());
    let linear = device.create_sampler(&SamplerDescriptor {
        mag_filter: FilterMode::Linear,
        min_filter: FilterMode::Linear,
        ..default()
    });
    commands.insert_resource(FramePipelines {
        layout,
        point,
        linear,
        shader: assets.load("embedded://paragon/render/shaders/dao_frame.wesl"),
        vertex: fullscreen.to_vertex_state(),
        ids: HashMap::new(),
    });
}

/// Each pass's pipeline for the formats it writes: the half-size targets', or the frame's.
fn prepare_pipelines(
    mut pipelines: ResMut<FramePipelines>,
    cache: Res<PipelineCache>,
    views: Query<&ViewTarget, With<GameFrameEffects>>,
) {
    for view in &views {
        let frame = view.main_texture_format();
        for (i, pass) in PASSES.into_iter().enumerate() {
            let format = if i < 5 { HALF } else { frame };
            if pipelines.ids.contains_key(&(pass, format)) {
                continue;
            }
            let descriptor = RenderPipelineDescriptor {
                label: Some(format!("dao_frame_{pass}").into()),
                layout: vec![pipelines.layout.clone()],
                vertex: pipelines.vertex.clone(),
                fragment: Some(FragmentState {
                    shader: pipelines.shader.clone(),
                    entry_point: Some(pass.into()),
                    targets: vec![Some(ColorTargetState {
                        format,
                        blend: None,
                        write_mask: ColorWrites::ALL,
                    })],
                    ..default()
                }),
                ..default()
            };
            let id = cache.queue_render_pipeline(descriptor);
            pipelines.ids.insert((pass, format), id);
        }
    }
}

/// da_bloom's LightMask and Downsampled16: half the frame's size.
#[derive(Component)]
struct HalfTargets {
    light_mask: CachedTexture,
    downsampled: CachedTexture,
}

fn prepare_targets(
    mut commands: Commands,
    mut textures: ResMut<TextureCache>,
    device: Res<RenderDevice>,
    views: Query<(Entity, &ViewTarget), With<GameFrameEffects>>,
) {
    for (entity, view) in &views {
        let size = view.main_texture().size();
        let descriptor = |label| TextureDescriptor {
            label: Some(label),
            size: Extent3d {
                width: (size.width / 2).max(1),
                height: (size.height / 2).max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: HALF,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        };
        commands.entity(entity).insert(HalfTargets {
            light_mask: textures.get(&device, descriptor("dao_light_mask")),
            downsampled: textures.get(&device, descriptor("dao_downsampled16")),
        });
    }
}

fn frame_effects(
    view: ViewQuery<(
        &ViewTarget,
        &GameFrameEffects,
        &DynamicUniformIndex<GameFrameEffects>,
        &HalfTargets,
        &crate::render::dof::DofTargets,
        &ViewDepthStencilTexture,
    )>,
    pipelines: Res<FramePipelines>,
    dof_pipelines: Res<crate::render::dof::DofPipelines>,
    cache: Res<PipelineCache>,
    uniforms: Res<ComponentUniforms<GameFrameEffects>>,
    images: Res<RenderAssets<GpuImage>>,
    masks: Option<Res<FadeMasks>>,
    mut ctx: RenderContext,
) {
    let (target, effects, index, half, dof_targets, depth) = view.into_inner();
    let Some(binding) = uniforms.uniforms().binding() else {
        return;
    };
    let frame = target.main_texture_format();
    let pipeline = |pass: &'static str, format| {
        pipelines
            .ids
            .get(&(pass, format))
            .and_then(|id| cache.get_render_pipeline(*id))
    };
    let mask = |handle: Option<&Handle<Image>>| handle.and_then(|h| images.get(h)).map(|g| g.texture_view.clone());
    let layout = cache.get_bind_group_layout(&pipelines.layout);
    // One pass: its pipeline over `source` and `extra`, into `into`.
    let run = |ctx: &mut RenderContext, pipeline, source: &TextureView, extra: &TextureView, into: &TextureView| {
        let group = ctx.render_device().create_bind_group(
            "dao_frame_group",
            &layout,
            &BindGroupEntries::sequential((source, extra, &pipelines.point, &pipelines.linear, binding.clone())),
        );
        let mut pass = ctx.command_encoder().begin_render_pass(&RenderPassDescriptor {
            label: Some("dao_frame_pass"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: into,
                depth_slice: None,
                resolve_target: None,
                ops: Operations::default(),
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &group, &[index.index()]);
        pass.draw(0..3, 0..1);
    };

    // da_dof, layer 5: ahead of the bloom and the fade, which read what it blended (its alpha with it).
    let dof = effects.dof_c.x > 0.0;
    if dof && let Some(depth) = crate::render::dof::depth_view(depth) {
        crate::render::dof::run(
            &mut ctx,
            &dof_pipelines,
            &cache,
            target,
            dof_targets,
            &depth,
            &binding,
            index.index(),
        );
    }

    let stage = effects.debug.x as i32;
    // da_fade, then da_bloom: the two share layer 10, and the game's frame draws RadialBlur and FadeDistortion before
    // the bloom's passes (frame_capture in the Fade, 2026-10-23, #206), against the .arl's order (da_bloom first).
    if effects.fade.z > 0.0
        && stage != 5
        && let (Some(r), Some(d), Some(saturate), Some(ripple)) = (
            pipeline("fade_radial", frame),
            pipeline("fade_distort", frame),
            mask(masks.as_deref().map(|m| &m.saturate)),
            mask(masks.as_deref().map(|m| &m.effect)),
        )
    {
        let write = target.post_process_write();
        run(&mut ctx, r, write.source, &saturate, write.destination);
        let write = target.post_process_write();
        run(&mut ctx, d, write.source, &ripple, write.destination);
    }
    if effects.bloom.w > 0.0
        && stage != 1
        && stage != 5
        && let (Some(m), Some(h), Some(v), Some(c)) = (
            pipeline("bloom_mask", HALF),
            pipeline("bloom_hblur", HALF),
            pipeline("bloom_vblur", HALF),
            pipeline("bloom_comp", frame),
        )
    {
        let (light, down) = (&half.light_mask.default_view, &half.downsampled.default_view);
        let main = target.main_texture_view().clone();
        run(&mut ctx, m, &main, &main, light);
        if stage == 2
            && let Some(show) = pipeline("debug_show", frame)
        {
            let write = target.post_process_write();
            run(&mut ctx, show, write.source, light, write.destination);
            return;
        }
        run(&mut ctx, h, light, light, down);
        run(&mut ctx, v, down, down, light);
        if stage == 3
            && let Some(show) = pipeline("debug_show", frame)
        {
            let write = target.post_process_write();
            run(&mut ctx, show, write.source, light, write.destination);
            return;
        }
        let write = target.post_process_write();
        run(&mut ctx, c, write.source, light, write.destination);
    }
    // da_blurdesaturate: the frame blurred along x into a half-size target and along y back, then the frame lerped toward its
    // desaturated blur by how far the effect has faded in.
    if effects.book.x > 0.0
        && let (Some(h), Some(v), Some(c)) = (
            pipeline("book_hblur", HALF),
            pipeline("book_vblur", HALF),
            pipeline("book_comp", frame),
        )
    {
        let (light, down) = (&half.light_mask.default_view, &half.downsampled.default_view);
        let main = target.main_texture_view().clone();
        run(&mut ctx, h, &main, &main, down);
        run(&mut ctx, v, down, down, light);
        let write = target.post_process_write();
        run(&mut ctx, c, write.source, light, write.destination);
    }
}
