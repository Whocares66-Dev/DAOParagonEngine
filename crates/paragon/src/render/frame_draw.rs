//! Draws the frame effects frame.rs plans (#358): the game's back buffer is the camera's main texture, drawn on with
//! the states' own blends; `BackBufferCopy` and the other named targets are real textures, shared by name and kept from
//! frame to frame as the game's are (0x00458E50). A copy is a texture copy (FBICopyBackbufferToTarget 0x0045D7B0,
//! StretchRect).
//!
//! [`SEMANTICS`] is what has a ported shader: a material's semantic, by the file's names, with its entry point in
//! shaders/dao_frame.wesl or dao_dof.wesl, the textures and floats it reads, and its .sta's blend. Each float goes into
//! the pass's uniform in the row's order. What is not here is not drawn, and frame.rs says so: FadeToSepia's SepiaFade
//! and MotionBlur (da_sepiafade, da_motionblur: no shader ported, nothing found running them).
//!
//! Each row is the technique of the player's usual detail: the first block whose test holds (SelectTechnique
//! 0x005073C0). Not ported: HBlurBloom's and VBlurBloom's five taps at detail 1, and at detail 0 (where a shader model
//! 3 test fails) the SM2 techniques of those, HSLMatrix, HSLMatrixFade, CreateDownsampledCoC and ComposeOnScreenDoF:
//! every detail draws the rows here (noted on #358).

use crate::render::frame::{ColourCurves, FramePlan};
use crate::render::frame_space::{srgb_to_linear_rgb, vanilla_gamma_enabled};
use crate::render::state::hdr_frame_shader_def;
use bevy::asset::{AssetEventSystems, embedded_asset};
use bevy::core_pipeline::FullscreenShader;
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::core_pipeline::tonemapping::tonemapping;
use bevy::ecs::schedule::ScheduleConfigs;
use bevy::ecs::system::BoxedSystem;
use bevy::prelude::*;
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::render_resource::binding_types::{
    sampler, texture_2d, texture_depth_2d, texture_depth_2d_multisampled, texture_storage_2d, uniform_buffer,
};
use bevy::render::render_resource::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntries, BlendComponent, BlendFactor, BlendOperation, BlendState,
    CachedComputePipelineId, CachedRenderPipelineId, ColorTargetState, ColorWrites, ComputePipelineDescriptor,
    DynamicUniformBuffer, Extent3d, FilterMode, FragmentState, PipelineCache, RenderPipelineDescriptor, Sampler,
    SamplerBindingType, SamplerDescriptor, ShaderStages, StorageTextureAccess, TextureDescriptor, TextureDimension,
    TextureFormat, TextureSampleType, TextureUsages, TextureView, TextureViewDescriptor,
};
use bevy::render::renderer::{RenderDevice, RenderQueue};
use bevy::render::view::{Msaa, ViewTarget};
use bevy::render::{Extract, ExtractSchedule, Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::{Shader, ShaderDefVal};
use paragon_core::rendering::frame_effects::{PlannedStep, PlannedValue};
use std::collections::HashMap;
use std::sync::Arc;

#[path = "frame/semantics.rs"]
mod semantics;
pub(crate) use semantics::SEMANTICS;
use semantics::SLOTS;

/// A semantic's texture: a parameter a filter assigns, or what its material holds itself.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Input {
    None,
    Parameter(&'static str),
    /// fadesaturatemask.dds, GaussianBlur.mat's RadialBlur.
    SaturateMask,
    /// fadeeffectmask.dds, its FadeDistortion.
    EffectMask,
    /// `ColorCurveTexture` (usage 0x32, 0x004560D0).
    Curve,
}

/// A value a semantic reads, a float or a vector.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Param {
    F(&'static str),
    V(&'static str),
}

impl Param {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::F(n) | Self::V(n) => n,
        }
    }
}

/// A pass's blend, its .sta's (DS_SRCBLEND, DS_DESTBLEND; alpha as colour unless separate).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Blend {
    /// PPQuadStateNoBlend and the like.
    None,
    /// BloomBlend.sta: SRCALPHA, ONE.
    Add,
    /// ComposeDoF.sta: SRCALPHA, INVSRCALPHA.
    Mix,
    /// PPQuadState.sta: SRCALPHA, INVSRCALPHA, its alpha ONE, INVSRCALPHA.
    Fade,
}

/// Which shader file, and so which bindings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Family {
    Frame,
    Dof,
}

pub(crate) struct Semantic {
    pub material: &'static str,
    pub name: &'static str,
    pub entry: &'static str,
    pub family: Family,
    pub inputs: [Input; 2],
    pub values: &'static [Param],
    pub blend: Blend,
    /// What the vertex shader works out of the values.
    pub vertex: Option<fn(&mut [f32; SLOTS])>,
}

#[path = "frame/uniforms.rs"]
mod uniforms;
use uniforms::PassValues;

/// da_fade's masks (their alphas): fadesaturatemask.dds, how much of the colour the radial blur keeps, and
/// fadeeffectmask.dds, where the ripple is not.
#[derive(Resource, ExtractResource, Clone, Default)]
#[extract_app(RenderApp)]
pub struct FadeMasks {
    saturate: Handle<Image>,
    effect: Handle<Image>,
}

fn load_masks(mut commands: Commands, install: Res<crate::world::level::Install>, mut images: ResMut<Assets<Image>>) {
    let mut load = |name: &str| {
        let file = format!("{name}.dds");
        crate::render::stored_texture(&file, install.0.read_shipped(&file), &mut images).unwrap_or_default()
    };
    commands.insert_resource(FadeMasks {
        saturate: load("fadesaturatemask"),
        effect: load("fadeeffectmask"),
    });
}

pub struct FrameDrawPlugin;

impl Plugin for FrameDrawPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "shaders/dao_frame.wesl");
        embedded_asset!(app, "shaders/dao_dof.wesl");
        embedded_asset!(app, "shaders/dao_frame_compute.wgsl");
        embedded_asset!(app, "shaders/dao_frame_compute_hdr.wgsl");
        app.add_plugins(ExtractResourcePlugin::<FadeMasks>::default())
            .add_systems(Startup, load_masks);
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .init_resource::<FramePlan>()
            .init_resource::<FrameTargets>()
            .add_systems(RenderStartup, init_pipelines)
            .add_systems(ExtractSchedule, extract_plan)
            .add_systems(
                Render,
                (
                    prepare_pipelines.in_set(RenderSystems::Prepare),
                    prepare_frame.in_set(RenderSystems::PrepareResources),
                ),
            )
            .add_systems(Core3d, frame_effect_systems());
        app.add_systems(PostUpdate, specialize_tree_shader.before(AssetEventSystems));
    }
}

/// SpeedTree specializes its vertex layout separately from the DAO material state.
fn specialize_tree_shader(assets: Res<AssetServer>, mut shaders: ResMut<Assets<Shader>>) {
    let Some(tree) = assets.get_handle::<Shader>("embedded://paragon/render/shaders/dao_tree.wesl") else {
        return;
    };
    let frame_def = hdr_frame_shader_def(!vanilla_gamma_enabled());
    if shaders
        .get(&tree)
        .is_some_and(|shader| !shader.shader_defs.contains(&frame_def))
        && let Some(mut shader) = shaders.get_mut(&tree)
    {
        shader.shader_defs.push(frame_def);
    }
}

fn frame_effect_systems() -> ScheduleConfigs<BoxedSystem> {
    frame_effects.before(tonemapping).in_set(Core3dSystems::PostProcess)
}

fn extract_plan(
    mut plan: ResMut<FramePlan>,
    effects: Extract<Option<Res<paragon_core::rendering::frame_effects::FrameEffects>>>,
    curves: Extract<Option<Res<ColourCurves>>>,
) {
    *plan = match (effects.as_ref(), curves.as_ref()) {
        (Some(effects), Some(curves)) => FramePlan::of(effects, curves),
        _ => FramePlan::default(),
    };
    if !vanilla_gamma_enabled() {
        linearize_bloom_brightness(&mut plan);
    }
}

fn linearize_bloom_brightness(plan: &mut FramePlan) {
    for step in &mut plan.steps {
        if let PlannedStep::Draw(draw) = step
            && SEMANTICS[draw.semantic].entry == "bloom_mask"
            && let Some(PlannedValue::Literal(brightness)) = draw.values.first_mut()
        {
            // fBrightness is a signed sRGB luma offset. Decode its magnitude as a linear threshold.
            *brightness = srgb_to_linear_rgb(Vec3::splat(brightness.abs()))
                .x
                .copysign(*brightness);
        }
    }
}

struct FrameLayouts {
    frame: BindGroupLayoutDescriptor,
    dof: BindGroupLayoutDescriptor,
    dof_msaa: BindGroupLayoutDescriptor,
}

impl FrameLayouts {
    fn get(&self, family: Family, multisampled_depth: bool) -> &BindGroupLayoutDescriptor {
        match (family, multisampled_depth) {
            (Family::Frame, _) => &self.frame,
            (Family::Dof, false) => &self.dof,
            (Family::Dof, true) => &self.dof_msaa,
        }
    }
}

struct FrameCompute {
    layouts: FrameLayouts,
    shader: Handle<Shader>,
}

type PipelineKey = (usize, TextureFormat, bool);

#[derive(Resource)]
pub(crate) struct FramePipelines {
    layouts: FrameLayouts,
    compute: HashMap<TextureFormat, FrameCompute>,
    compute_ids: HashMap<PipelineKey, CachedComputePipelineId>,
    point: Sampler,
    linear: Sampler,
    /// A texture a pass doesn't read.
    blank: TextureView,
    frame_shader: Handle<Shader>,
    dof_shader: Handle<Shader>,
    vertex: bevy::render::render_resource::VertexState,
    ids: HashMap<PipelineKey, CachedRenderPipelineId>,
    shoulder_layout: BindGroupLayoutDescriptor,
    shoulder: Option<CachedRenderPipelineId>,
    values: DynamicUniformBuffer<PassValues>,
    /// Each draw's offset into `values`, by its place in the plan's steps.
    offsets: Vec<u32>,
    dispatch: std::sync::Mutex<dispatch::DispatchCache>,
}

fn init_pipelines(
    mut commands: Commands,
    device: Res<RenderDevice>,
    assets: Res<AssetServer>,
    fullscreen: Res<FullscreenShader>,
) {
    let colour = || texture_2d(TextureSampleType::Float { filterable: true });
    let frame_layout = BindGroupLayoutDescriptor::new(
        "dao_frame_layout",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (
                colour(),
                colour(),
                sampler(SamplerBindingType::Filtering),
                sampler(SamplerBindingType::Filtering),
                uniform_buffer::<PassValues>(true),
            ),
        ),
    );
    let dof_layout = |depth| {
        BindGroupLayoutDescriptor::new(
            "dao_dof_layout",
            &BindGroupLayoutEntries::sequential(
                ShaderStages::FRAGMENT,
                (
                    colour(),
                    colour(),
                    depth,
                    sampler(SamplerBindingType::Filtering),
                    uniform_buffer::<PassValues>(true),
                ),
            ),
        )
    };
    let compute = [
        (
            TextureFormat::Rgba8Unorm,
            "embedded://paragon/render/shaders/dao_frame_compute.wgsl",
        ),
        (
            TextureFormat::Rgba16Float,
            "embedded://paragon/render/shaders/dao_frame_compute_hdr.wgsl",
        ),
    ]
    .into_iter()
    .map(|(format, path)| {
        let entries = BindGroupLayoutEntries::sequential(
            ShaderStages::COMPUTE,
            (
                colour(),
                colour(),
                sampler(SamplerBindingType::Filtering),
                sampler(SamplerBindingType::Filtering),
                uniform_buffer::<PassValues>(true),
                texture_storage_2d(format, StorageTextureAccess::WriteOnly),
            ),
        );
        let dof_layout = |depth| {
            let mut dof_entries = entries.to_vec();
            dof_entries.extend_from_slice(&BindGroupLayoutEntries::with_indices(
                ShaderStages::COMPUTE,
                ((6, depth),),
            ));
            BindGroupLayoutDescriptor::new("dao_dof_compute_layout", &dof_entries)
        };
        let layouts = FrameLayouts {
            frame: BindGroupLayoutDescriptor::new("dao_frame_compute_layout", &entries),
            dof: dof_layout(texture_depth_2d()),
            dof_msaa: dof_layout(texture_depth_2d_multisampled()),
        };
        (
            format,
            FrameCompute {
                layouts,
                shader: assets.load(path),
            },
        )
    })
    .collect();
    // Clamped at the edges, point and linear as the effects' states say.
    let point = device.create_sampler(&SamplerDescriptor {
        mag_filter: FilterMode::Nearest,
        min_filter: FilterMode::Nearest,
        ..default()
    });
    let linear = device.create_sampler(&SamplerDescriptor {
        mag_filter: FilterMode::Linear,
        min_filter: FilterMode::Linear,
        ..default()
    });
    let blank = device
        .create_texture(&TextureDescriptor {
            label: Some("dao_frame_blank"),
            size: Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&TextureViewDescriptor::default());
    let shoulder_layout = BindGroupLayoutDescriptor::new(
        "dao_frame_shoulder_layout",
        &BindGroupLayoutEntries::single(
            ShaderStages::FRAGMENT,
            texture_2d(TextureSampleType::Float { filterable: false }),
        ),
    );
    commands.insert_resource(FramePipelines {
        layouts: FrameLayouts {
            frame: frame_layout,
            dof: dof_layout(texture_depth_2d()),
            dof_msaa: dof_layout(texture_depth_2d_multisampled()),
        },
        compute,
        compute_ids: HashMap::new(),
        point,
        linear,
        blank,
        frame_shader: assets.load("embedded://paragon/render/shaders/dao_frame.wesl"),
        dof_shader: assets.load("embedded://paragon/render/shaders/dao_dof.wesl"),
        vertex: fullscreen.to_vertex_state(),
        ids: HashMap::new(),
        shoulder_layout,
        shoulder: None,
        values: DynamicUniformBuffer::default(),
        offsets: Vec::new(),
        dispatch: default(),
    });
}

fn blend_of(blend: Blend) -> Option<BlendState> {
    let component = |src_factor, dst_factor| BlendComponent {
        src_factor,
        dst_factor,
        operation: BlendOperation::Add,
    };
    let source_alpha = component(BlendFactor::SrcAlpha, BlendFactor::OneMinusSrcAlpha);
    match blend {
        Blend::None => None,
        Blend::Add => {
            let add = component(BlendFactor::SrcAlpha, BlendFactor::One);
            Some(BlendState { color: add, alpha: add })
        }
        Blend::Mix => Some(BlendState {
            color: source_alpha,
            alpha: source_alpha,
        }),
        Blend::Fade => Some(BlendState {
            color: source_alpha,
            alpha: component(BlendFactor::One, BlendFactor::OneMinusSrcAlpha),
        }),
    }
}

fn prepare_shoulder(pipelines: &mut FramePipelines, cache: &PipelineCache) {
    pipelines.shoulder.get_or_insert_with(|| {
        cache.queue_render_pipeline(RenderPipelineDescriptor {
            label: Some("dao_highlight_shoulder".into()),
            layout: vec![pipelines.shoulder_layout.clone()],
            vertex: pipelines.vertex.clone(),
            fragment: Some(FragmentState {
                shader: pipelines.frame_shader.clone(),
                shader_defs: vec![ShaderDefVal::Bool("DAO_HDR_FRAME".into(), true)],
                entry_point: Some("highlight_shoulder".into()),
                targets: vec![Some(ColorTargetState {
                    format: TextureFormat::Rgba16Float,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                })],
                ..default()
            }),
            ..default()
        })
    });
}

/// The named targets use the view's color format. DoF pipelines also specialize for its depth texture.
fn prepare_pipelines(
    mut pipelines: ResMut<FramePipelines>,
    cache: Res<PipelineCache>,
    views: Query<(&ViewTarget, &Msaa), With<crate::render::frame::GameFrameEffects>>,
) {
    for (view, msaa) in &views {
        let format = view.main_texture_format();
        if format == TextureFormat::Rgba16Float {
            prepare_shoulder(&mut pipelines, &cache);
        }
        for (at, semantic) in SEMANTICS.iter().enumerate() {
            let multisampled_depth = semantic.family == Family::Dof && msaa.samples() > 1;
            let key = (at, format, multisampled_depth);
            if semantic.workgroup_size().is_some()
                && !pipelines.compute_ids.contains_key(&key)
                && let Some(compute) = pipelines.compute.get(&format)
            {
                let entry = match (semantic.entry, multisampled_depth) {
                    ("dof_downsample", false) => "dof_downsample_single",
                    (entry, _) => entry,
                };
                let id = cache.queue_compute_pipeline(ComputePipelineDescriptor {
                    label: Some(format!("dao_compute_{entry}_{format:?}").into()),
                    layout: vec![compute.layouts.get(semantic.family, multisampled_depth).clone()],
                    shader: compute.shader.clone(),
                    entry_point: Some(entry.into()),
                    ..default()
                });
                pipelines.compute_ids.insert(key, id);
            }
            if pipelines.ids.contains_key(&key) {
                continue;
            }
            let layout = pipelines.layouts.get(semantic.family, multisampled_depth).clone();
            let shader = match semantic.family {
                Family::Frame => pipelines.frame_shader.clone(),
                Family::Dof => pipelines.dof_shader.clone(),
            };
            let shader_defs = vec![
                ShaderDefVal::Bool("DAO_HDR_FRAME".into(), format == TextureFormat::Rgba16Float),
                ShaderDefVal::Bool("DAO_DOF_MSAA".into(), multisampled_depth),
            ];
            let descriptor = RenderPipelineDescriptor {
                label: Some(format!("dao_frame_{}", semantic.entry).into()),
                layout: vec![layout],
                vertex: pipelines.vertex.clone(),
                fragment: Some(FragmentState {
                    shader,
                    shader_defs,
                    entry_point: Some(semantic.entry.into()),
                    targets: vec![Some(ColorTargetState {
                        format,
                        blend: blend_of(semantic.blend),
                        write_mask: ColorWrites::ALL,
                    })],
                    ..default()
                }),
                ..default()
            };
            let id = cache.queue_render_pipeline(descriptor);
            pipelines.ids.insert(key, id);
        }
    }
}

#[path = "frame/targets.rs"]
mod targets;
pub(crate) struct FrameTarget {
    /// Whether the target stays registered after its effect stops.
    shared: bool,
    size: (u32, u32),
    format: TextureFormat,
    texture: bevy::render::render_resource::Texture,
    view: TextureView,
}

/// The named targets, kept from frame to frame: a frame with no copy reads the one before's, as the game's would.
#[derive(Resource, Default)]
pub(crate) struct FrameTargets(
    HashMap<Arc<str>, FrameTarget>,
    // Keep planned sizes separate from retained shared textures: an absent target resolves to zero, and the
    // first declaration supplies uniform dimensions even if a later declaration replaces its texture.
    HashMap<Arc<str>, (u32, u32)>,
);

/// The targets this frame's effects name, and each draw's values.
fn prepare_frame(
    plan: Res<FramePlan>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    mut targets: ResMut<FrameTargets>,
    pipelines: Option<ResMut<FramePipelines>>,
    views: Query<&ViewTarget, With<crate::render::frame::GameFrameEffects>>,
) {
    let (Some(mut pipelines), Some(view)) = (pipelines, views.iter().next()) else {
        return;
    };
    targets.prepare(&plan.targets, view, &device);
    pipelines.prepare_values(&plan, &targets, view.main_texture().size(), &device, &queue);
}

#[path = "frame/dispatch.rs"]
mod dispatch;
pub(crate) use dispatch::frame_effects;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compute_shader_variants_match_the_dispatch_and_storage_formats() {
        let shaders = [
            (
                include_str!("shaders/dao_frame_compute.wgsl"),
                naga::StorageFormat::Rgba8Unorm,
            ),
            (
                include_str!("shaders/dao_frame_compute_hdr.wgsl"),
                naga::StorageFormat::Rgba16Float,
            ),
        ];
        for (shader, format) in shaders {
            let module = naga::front::wgsl::parse_str(shader).expect("Naga parses frame compute WGSL");
            let (_, output) = module
                .global_variables
                .iter()
                .find(|(_, var)| var.binding == Some(naga::ResourceBinding { group: 0, binding: 5 }))
                .expect("frame compute output binding");
            assert_eq!(
                module.types[output.ty].inner,
                naga::TypeInner::Image {
                    dim: naga::ImageDimension::D2,
                    arrayed: false,
                    class: naga::ImageClass::Storage {
                        format,
                        access: naga::StorageAccess::STORE
                    },
                }
            );
            for (semantic, (width, height)) in SEMANTICS
                .iter()
                .filter_map(|semantic| semantic.workgroup_size().map(|group| (semantic, group)))
            {
                assert!(
                    module.entry_points.iter().any(|entry| {
                        entry.name == semantic.entry
                            && entry.stage == naga::ShaderStage::Compute
                            && entry.workgroup_size == [width, height, 1]
                    }),
                    "missing or mismatched compute entry {}",
                    semantic.entry
                );
            }
            assert!(
                module
                    .entry_points
                    .iter()
                    .any(|entry| entry.name == "dof_downsample_single"
                        && entry.stage == naga::ShaderStage::Compute
                        && entry.workgroup_size == [8, 8, 1])
            );
        }
    }

    #[test]
    fn only_unblended_offscreen_stages_have_compute_equivalents() {
        let expected = [
            ("bloom_mask", (8, 8)),
            ("bloom_hblur", (64, 1)),
            ("bloom_vblur", (1, 64)),
            ("book_hblur", (64, 1)),
            ("book_vblur", (1, 64)),
            ("dof_downsample", (8, 8)),
            ("dof_hblur", (64, 1)),
            ("dof_vblur", (1, 64)),
            ("dof_small", (8, 8)),
        ];
        for semantic in SEMANTICS {
            let workgroup = expected
                .iter()
                .find(|(entry, _)| *entry == semantic.entry)
                .map(|(_, group)| *group);
            assert_eq!(semantic.workgroup_size(), workgroup, "{}", semantic.entry);
        }
        for (entry, _) in expected {
            let original = SEMANTICS.iter().find(|s| s.entry == entry).expect("semantic");
            for blend in [Blend::Add, Blend::Mix, Blend::Fade] {
                let blended = Semantic { blend, ..*original };
                assert_eq!(blended.workgroup_size(), None);
            }
        }
    }

    /// HSLMatrix.vsh's rows go where the shaders read them, after the values they came from.
    #[test]
    fn the_matrix_slots() {
        let mut values = [0.0; SLOTS];
        values[..4].copy_from_slice(&[0.0, 1.0, 1.0, 1.0]);
        values[4] = 0.5;
        semantics::hsl_matrix(&mut values);
        assert_eq!(values[4], 0.5);
        assert!((values[8] - 1.0).abs() < 1e-5);
        assert!((values[13] - 1.0).abs() < 1e-5);
        assert!((values[18] - 1.0).abs() < 1e-5);
    }

    /// IlluminationMaskMult.psh scales the whole texel it samples, alpha with it (`texld r0` then `mul r0, r0, r1.x`
    /// into oC0): the bloom mask keeps the back buffer's alpha, which the blurs' centre test and FinalComp's SRCALPHA
    /// blend read, and puts no alpha of its own in place of it.
    #[test]
    fn the_bloom_mask_scales_the_frame_alpha_with_its_colour() {
        let body = crate::render::shader_fn_body(include_str!("shaders/dao_frame.wesl"), "bloom_mask");
        assert!(
            body.contains("let c = textureSample(source, point_sampler, in.uv);"),
            "the mask samples the whole texel, alpha included: {body}"
        );
        assert!(
            body.contains("let mask = c * (dot(mask_rgb, LUMA) + value(0u)) * (1.0 + value(1u));"),
            "the whole texel is scaled by the mask: {body}"
        );
        assert!(
            body.contains("return saturate(mask);"),
            "vanilla mode clamps the whole texel: {body}"
        );
    }

    #[test]
    fn hdr_bloom_mask_math_matches_in_raster_and_compute() {
        let body = crate::render::shader_fn_body;
        let raster = include_str!("shaders/dao_frame.wesl");
        let compute = include_str!("shaders/dao_frame_compute_hdr.wgsl");
        assert_eq!(body(raster, "hdr_bloom_mask"), body(compute, "hdr_bloom_mask"));
        for shader in [raster, compute] {
            assert!(body(shader, "bloom_mask").contains("hdr_bloom_mask(c, value(0u), value(1u))"));
        }
        let comp = body(raster, "bloom_comp");
        assert!(comp.contains("mask.a * mask.a * value(0u)"));
        assert!(comp.contains("mask.a * value(0u)"));
    }

    #[test]
    fn hdr_bloom_decodes_only_the_authored_brightness_offset() {
        use paragon_core::rendering::frame_effects::PlannedDraw;
        use paragon_core::rendering::frame_effects::effect_file::{Surface, Texture};

        let semantic = SEMANTICS.iter().position(|s| s.entry == "bloom_mask").unwrap();
        let mut plan = FramePlan {
            steps: vec![PlannedStep::Draw(PlannedDraw {
                semantic,
                into: Surface::BackBuffer,
                inputs: [Texture::None, Texture::None],
                values: vec![PlannedValue::Literal(-0.5), PlannedValue::Literal(1.0)],
            })],
            ..default()
        };
        linearize_bloom_brightness(&mut plan);
        let PlannedStep::Draw(draw) = &plan.steps[0] else {
            panic!("expected bloom mask");
        };
        let PlannedValue::Literal(offset) = draw.values[0] else {
            panic!("expected a brightness offset");
        };
        assert!((offset + 0.214_041_14).abs() < 1e-6);
        assert_eq!(draw.values[1], PlannedValue::Literal(1.0));

        // The neutral-colour case of the shader: dark stone stays out of the mask and fire keeps headroom.
        let mask = |rgb: f32, alpha: f32| {
            let weight = (rgb + offset).max(0.0) * 2.0;
            let rgb = rgb * weight;
            (rgb / (1.0 + 0.25 * rgb), (alpha * weight).clamp(0.0, 1.0))
        };
        assert_eq!(mask(0.015, 1.0), (0.0, 0.0));
        let (highlight, alpha) = mask(2.0, 1.0);
        assert!(highlight > 1.0 && highlight < 4.0);
        assert_eq!(alpha, 1.0);
        let (_, edge_alpha) = mask(0.5, 0.5);
        assert!(edge_alpha * edge_alpha < edge_alpha * 0.3);
    }

    #[test]
    fn frame_effects_run_before_bevy_dithering_and_ui() {
        use bevy::ecs::schedule::IntoSystemSet;

        let mut schedule = Schedule::new(Core3d);
        schedule.add_systems((
            frame_effect_systems(),
            tonemapping.in_set(Core3dSystems::PostProcess),
            bevy::ui_render::ui_pass.after(Core3dSystems::PostProcess),
        ));
        schedule.initialize(&mut World::new()).expect("valid Core3d schedule");
        let index = |set| {
            let systems = schedule.graph().systems_in_set(set).unwrap();
            schedule
                .systems()
                .unwrap()
                .position(|(key, _)| systems.contains(&key))
                .unwrap()
        };
        let scene = index(frame_effects.into_system_set().intern());
        let tone = index(tonemapping.into_system_set().intern());
        let ui = index(bevy::ui_render::ui_pass.into_system_set().intern());
        let postprocess = schedule
            .graph()
            .systems_in_set(Core3dSystems::PostProcess.intern())
            .unwrap();
        assert_eq!(postprocess.len(), 2);
        assert!(scene < tone && tone < ui);
    }

    #[test]
    fn grade_uses_the_area_white_and_keeps_the_vanilla_matrix_path() {
        let source = include_str!("shaders/dao_frame.wesl");
        let grade = crate::render::shader_fn_body(source, "grade");
        assert!(grade.contains("shoulder(hsl(linear_to_srgb_extended(lift_shadows(input.rgb))), values.v[5].xyz)"));
        assert!(grade.contains("srgb_to_linear_extended(curve_srgb)"));
        assert!(grade.contains("let m = hsl(input.rgb);"));
        assert!(grade.contains("return vec4<f32>(saturate(curve_srgb), input.a);"));
        assert_eq!(grade.matches("textureSampleLevel(extra").count(), 3);
    }

    #[test]
    fn shoulder_preserves_below_knee_and_reaches_white_smoothly() {
        const KNEE: f32 = 0.76;
        const RANGE: f32 = 1.5;
        let source = include_str!("shaders/dao_frame.wesl");
        let shoulder = crate::render::shader_fn_body(source, "shoulder");
        assert!(shoulder.contains("const KNEE: f32 = 0.76"));
        assert!(shoulder.contains("const RANGE: f32 = 1.5"));
        assert!(shoulder.contains("select(rolled * white, colour, normalized <= vec3<f32>(KNEE))"));
        assert!(shoulder.contains("remaining * remaining / (1.0 + shape * t)"));

        let roll = |input: f32, white: f32| {
            if input <= white * KNEE {
                return input.max(0.0);
            }
            let t = ((input / white - KNEE) / (RANGE - KNEE)).clamp(0.0, 1.0);
            let shape = (RANGE - KNEE) / (1.0 - KNEE) - 2.0;
            white * (1.0 - (1.0 - KNEE) * (1.0 - t).powi(2) / (1.0 + shape * t))
        };
        for white in [0.40, 0.52, 0.54, 1.0] {
            for ratio in [0.0, 0.08, 0.2, 0.5, KNEE] {
                let input = ratio * white;
                assert_eq!(roll(input, white), input);
            }
            let knee = white * KNEE;
            let limit = white * RANGE;
            let delta = white * 0.001;
            assert!(((roll(knee + delta, white) - knee) / delta - 1.0).abs() < 0.01);
            assert!(roll(white, white) < roll(1.25 * white, white));
            assert!(roll(1.25 * white, white) < white);
            assert!((white - roll(limit - delta, white)) / delta < 0.01);
            assert_eq!(roll(limit, white), white);
            assert_eq!(roll(4.0 * white, white), white);
        }
    }

    #[test]
    fn linked_frame_shader_validates_for_vulkan_and_metal() {
        use bevy::shader::{ShaderCache, ShaderCacheSource};
        use naga::back::{msl, spv};
        use naga::valid::{Capabilities, ValidationFlags, Validator};

        let mut cache = ShaderCache::new((), |_, source, _| match source {
            ShaderCacheSource::Wgsl(wgsl) => Ok(wgsl),
            _ => panic!("expected WGSL"),
        });
        let mut shaders = Assets::<Shader>::default();
        let mut register = |source, path| {
            let shader = Shader::from_wesl(source, path);
            let handle = shaders.add(shader.clone());
            cache.set_shader(handle.id(), shader);
            handle
        };
        let _fullscreen = register(
            "struct FullscreenVertexOutput {
                @builtin(position) position: vec4<f32>,
                @location(0) uv: vec2<f32>,
            }",
            "embedded://bevy_core_pipeline/fullscreen_vertex_shader.wesl",
        );
        let _common = register(
            include_str!("shaders/dao_common.wesl"),
            "embedded://paragon/render/shaders/dao_common.wesl",
        );
        let frame = register(
            include_str!("shaders/dao_frame.wesl"),
            "embedded://paragon/render/shaders/dao_frame.wesl",
        );
        for hdr in [false, true] {
            let wgsl = cache
                .get(0, frame.id(), &[ShaderDefVal::Bool("DAO_HDR_FRAME".into(), hdr)])
                .unwrap();
            let module =
                naga::front::wgsl::parse_str(&wgsl).unwrap_or_else(|err| panic!("{}", err.emit_to_string(&wgsl)));
            let info = Validator::new(ValidationFlags::all(), Capabilities::empty())
                .validate(&module)
                .unwrap();
            let shoulder = module
                .entry_points
                .iter()
                .position(|entry| entry.name == "highlight_shoulder");
            assert_eq!(shoulder.is_some(), hdr);
            if let Some(shoulder) = shoulder {
                for (handle, global) in module.global_variables.iter() {
                    assert_eq!(
                        !info.get_entry_point(shoulder)[handle].is_empty(),
                        global.binding == Some(naga::ResourceBinding { group: 0, binding: 0 })
                    );
                }
            }
            spv::write_vec(&module, &info, &spv::Options::default(), None).expect("Vulkan SPIR-V");
            let (_, translation) = msl::write_string(
                &module,
                &info,
                &msl::Options::default(),
                &msl::PipelineOptions::default(),
            )
            .expect("Metal MSL");
            assert!(translation.entry_point_names.into_iter().all(|entry| entry.is_ok()));
        }
    }

    /// Every row's values fit its uniform, and none but the matrix's reach its slots.
    #[test]
    fn the_rows_fit() {
        for semantic in SEMANTICS {
            let count: usize = semantic
                .values
                .iter()
                .map(|p| if matches!(p, Param::V(_)) { 4 } else { 1 })
                .sum();
            assert!(
                count <= if semantic.vertex.is_some() { 8 } else { SLOTS },
                "{}",
                semantic.name
            );
        }
    }
}
