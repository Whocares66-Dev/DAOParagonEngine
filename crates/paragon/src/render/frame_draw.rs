//! Draws the frame effects frame.rs plans (#358): the game's back buffer is the camera's main texture, drawn on with the
//! states' own blends; `BackBufferCopy` and the other named targets are real textures, shared by name and kept from frame
//! to frame as the game's are (0x00458E50). A copy is a texture copy (FBICopyBackbufferToTarget 0x0045D7B0, StretchRect).
//!
//! [`SEMANTICS`] is what has a ported shader: a material's semantic, by the file's names, with its entry point in
//! shaders/dao_frame.wesl or dao_dof.wesl, the textures and floats it reads, and its .sta's blend. Each float goes into the
//! pass's uniform in the row's order. What is not here is not drawn, and frame.rs says so: FadeToSepia's SepiaFade and
//! MotionBlur (da_sepiafade, da_motionblur: no shader ported, nothing found running them).
//!
//! Each row is the technique of the player's usual detail: the first block whose test holds (SelectTechnique 0x005073C0).
//! Not ported: HBlurBloom's and VBlurBloom's five taps at detail 1, and at detail 0 (where a shader model 3 test fails) the
//! SM2 techniques of those, HSLMatrix, HSLMatrixFade, CreateDownsampledCoC and ComposeOnScreenDoF: every detail draws the
//! rows here (noted on #358).

use crate::render::frame::{ColourCurves, FramePlan};
use crate::render::grade::{AreaGrade, matrix};
use bevy::asset::embedded_asset;
use bevy::core_pipeline::FullscreenShader;
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::core_pipeline::tonemapping::tonemapping;
use bevy::prelude::*;
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::binding_types::{
    sampler, texture_2d, texture_depth_2d_multisampled, uniform_buffer,
};
use bevy::render::render_resource::{
    BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, BlendComponent, BlendFactor, BlendOperation,
    BlendState, CachedRenderPipelineId, ColorTargetState, ColorWrites, DynamicUniformBuffer, Extent3d, FilterMode,
    FragmentState, LoadOp, Operations, PipelineCache, RenderPassColorAttachment, RenderPassDescriptor,
    RenderPipelineDescriptor, Sampler, SamplerBindingType, SamplerDescriptor, ShaderStages, ShaderType, StoreOp,
    TextureAspect, TextureDescriptor, TextureDimension, TextureFormat, TextureSampleType, TextureUsages, TextureView,
    TextureViewDescriptor,
};
use bevy::render::renderer::{RenderContext, RenderDevice, RenderQueue, ViewQuery};
use bevy::render::texture::GpuImage;
use bevy::render::view::{ViewDepthStencilTexture, ViewTarget};
use bevy::render::{Extract, ExtractSchedule, Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::Shader;
use paragon_core::rendering::frame_effects::effect_file::parse_size;
use paragon_core::rendering::frame_effects::effect_file::{Surface, Texture};
use paragon_core::rendering::frame_effects::{PlannedStep, PlannedValue};
use std::collections::HashMap;
use std::sync::Arc;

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
            Param::F(n) | Param::V(n) => n,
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

use Input::{Curve, EffectMask, Parameter, SaturateMask};
use Param::{F, V};

const fn row(
    material: &'static str,
    name: &'static str,
    entry: &'static str,
    inputs: [Input; 2],
    values: &'static [Param],
) -> Semantic {
    Semantic {
        material,
        name,
        entry,
        family: Family::Frame,
        inputs,
        values,
        blend: Blend::None,
        vertex: None,
    }
}

/// The semantics with a shader: dev/FRAME_EFFECTS.md's tables, each checked against its `.mat.xml` and `.sta.xml`.
pub(crate) const SEMANTICS: &[Semantic] = &[
    row(
        "DABloom",
        "GenerateAppliedLightMask",
        "bloom_mask",
        [Parameter("Decal0"), Input::None],
        &[F("fBrightness"), F("fContrast")],
    ),
    row(
        "GaussianBlur",
        "HBlurBloom",
        "bloom_hblur",
        [Parameter("Decal0"), Input::None],
        &[F("fBlurWidth"), F("fWindowWidth")],
    ),
    row(
        "GaussianBlur",
        "VBlurBloom",
        "bloom_vblur",
        [Parameter("Decal0"), Input::None],
        &[F("fBlurWidth"), F("fWindowHeight")],
    ),
    Semantic {
        blend: Blend::Add,
        ..row(
            "DABloom",
            "FinalComp",
            "bloom_comp",
            [Parameter("LightMaskDecal"), Input::None],
            &[F("fGlowIntensity")],
        )
    },
    row(
        "GaussianBlur",
        "RadialBlur",
        "fade_radial",
        [Parameter("Decal0"), SaturateMask],
        &[F("fBlurSize"), F("fWindowWidth"), F("fWindowHeight")],
    ),
    row(
        "GaussianBlur",
        "FadeDistortion",
        "fade_distort",
        [Parameter("Decal0"), EffectMask],
        &[F("ApplicationTime")],
    ),
    row(
        "GaussianBlur",
        "HBlur",
        "book_hblur",
        [Parameter("Decal0"), Input::None],
        &[F("fBlurWidth"), F("fWindowWidth")],
    ),
    row(
        "GaussianBlur",
        "VBlur",
        "book_vblur",
        [Parameter("Decal0"), Input::None],
        &[F("fBlurWidth"), F("fWindowHeight")],
    ),
    Semantic {
        vertex: Some(hsl_matrix),
        ..row(
            "HSLMatrix",
            "HSLMatrixFade",
            "book_comp",
            [Parameter("Input"), Parameter("Original")],
            &[
                F("fHue"),
                F("fSaturation"),
                F("fBrightness"),
                F("fContrast"),
                F("fDeltaT"),
                F("fTimeToFade"),
                F("fFadeDirection"),
                F("fStartFadeOut"),
            ],
        )
    },
    Semantic {
        vertex: Some(hsl_matrix),
        ..row(
            "HSLMatrix",
            "HSLMatrix",
            "grade",
            [Parameter("Input"), Curve],
            &[F("fHue"), F("fSaturation"), F("fBrightness"), F("fContrast")],
        )
    },
    Semantic {
        blend: Blend::Fade,
        ..row(
            "Fade",
            "LinearFade",
            "color_fade",
            [Input::None, Input::None],
            &[F("fDeltaT"), F("fTimeToFade"), V("vStartColour"), V("vEndColour")],
        )
    },
    Semantic {
        family: Family::Dof,
        ..row(
            "dof",
            "CreateDownsampledCoC",
            "dof_downsample",
            [Parameter("smpCurrentScene"), Input::None],
            &[
                F("fNearFade"),
                F("fFocusDistance"),
                F("fFocalRadius"),
                F("fFocalPlane"),
                F("CameraNear"),
            ],
        )
    },
    Semantic {
        family: Family::Dof,
        ..row(
            "GaussianBlur",
            "HBlurCoC",
            "dof_hblur",
            [Parameter("DownsampledCoC"), Input::None],
            &[F("fBlurWidth"), F("fWindowWidth")],
        )
    },
    Semantic {
        family: Family::Dof,
        ..row(
            "GaussianBlur",
            "VBlurCoC",
            "dof_vblur",
            [Parameter("HorizontalBlur"), Parameter("DownsampledCoC")],
            &[F("fBlurWidth"), F("fWindowHeight")],
        )
    },
    Semantic {
        family: Family::Dof,
        ..row(
            "GaussianBlur",
            "SmallBlur",
            "dof_small",
            [Parameter("Decal0"), Input::None],
            &[F("fBlurWidth"), F("fWindowWidth"), F("fWindowHeight")],
        )
    },
    Semantic {
        family: Family::Dof,
        blend: Blend::Mix,
        ..row(
            "dof",
            "ComposeOnScreenDoF",
            "dof_compose",
            [Parameter("BlurredCoC"), Input::None],
            &[
                F("fFarFade"),
                F("fFocusDistance"),
                F("fFocalRadius"),
                F("fFocalPlane"),
                F("fMaxBlur"),
                F("Debug_RenderBlurRadius"),
                F("CameraNear"),
            ],
        )
    },
];

/// A pass's floats, in the row's order.
const SLOTS: usize = 24;

/// HSLMatrix.vsh's rows from fHue, fSaturation, fBrightness and fContrast: slots 8 to 19.
fn hsl_matrix(values: &mut [f32; SLOTS]) {
    let rows = matrix(&AreaGrade {
        curve: String::new(),
        hue: values[0],
        saturation: values[1],
        brightness: values[2],
        contrast: values[3],
    });
    for (i, row) in rows.iter().enumerate() {
        values[8 + i * 4..12 + i * 4].copy_from_slice(&row.to_array());
    }
}

/// A pass's uniform: its floats, as the shaders' `pass.v` holds them.
#[derive(Clone, Copy, Default, ShaderType)]
struct PassValues {
    v: [Vec4; SLOTS / 4],
}

/// da_fade's masks (their alphas): fadesaturatemask.dds, how much of the colour the radial blur keeps, and
/// fadeeffectmask.dds, where the ripple is not.
#[derive(Resource, ExtractResource, Clone, Default)]
#[extract_app(RenderApp)]
pub struct FadeMasks {
    saturate: Handle<Image>,
    effect: Handle<Image>,
}

fn load_masks(mut commands: Commands, install: Res<crate::world::level::Install>, mut images: ResMut<Assets<Image>>) {
    let mut load = |name: &str| match install
        .0
        .read_shipped(&format!("{name}.dds"))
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

pub struct FrameDrawPlugin;

impl Plugin for FrameDrawPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "shaders/dao_frame.wesl");
        embedded_asset!(app, "shaders/dao_dof.wesl");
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
            .add_systems(
                Core3d,
                frame_effects.in_set(Core3dSystems::PostProcess).before(tonemapping),
            );
    }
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
}

#[derive(Resource)]
pub(crate) struct FramePipelines {
    frame_layout: BindGroupLayoutDescriptor,
    dof_layout: BindGroupLayoutDescriptor,
    point: Sampler,
    linear: Sampler,
    /// A texture a pass doesn't read.
    blank: TextureView,
    frame_shader: Handle<Shader>,
    dof_shader: Handle<Shader>,
    vertex: bevy::render::render_resource::VertexState,
    ids: HashMap<(usize, TextureFormat), CachedRenderPipelineId>,
    values: DynamicUniformBuffer<PassValues>,
    /// Each draw's offset into `values`, by its place in the plan's steps.
    offsets: Vec<u32>,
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
    let dof_layout = BindGroupLayoutDescriptor::new(
        "dao_dof_layout",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (
                colour(),
                colour(),
                texture_depth_2d_multisampled(),
                sampler(SamplerBindingType::Filtering),
                uniform_buffer::<PassValues>(true),
            ),
        ),
    );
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
    commands.insert_resource(FramePipelines {
        frame_layout,
        dof_layout,
        point,
        linear,
        blank,
        frame_shader: assets.load("embedded://paragon/render/shaders/dao_frame.wesl"),
        dof_shader: assets.load("embedded://paragon/render/shaders/dao_dof.wesl"),
        vertex: fullscreen.to_vertex_state(),
        ids: HashMap::new(),
        values: DynamicUniformBuffer::default(),
        offsets: Vec::new(),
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

/// Each semantic's pipeline for the frame's format, which the targets share: the game's A8R8G8B8, gamma values as stored.
fn prepare_pipelines(
    mut pipelines: ResMut<FramePipelines>,
    cache: Res<PipelineCache>,
    views: Query<&ViewTarget, With<crate::render::frame::GameFrameEffects>>,
) {
    for view in &views {
        let format = view.main_texture_format();
        for (at, semantic) in SEMANTICS.iter().enumerate() {
            if pipelines.ids.contains_key(&(at, format)) {
                continue;
            }
            let (layout, shader) = match semantic.family {
                Family::Frame => (pipelines.frame_layout.clone(), pipelines.frame_shader.clone()),
                Family::Dof => (pipelines.dof_layout.clone(), pipelines.dof_shader.clone()),
            };
            let descriptor = RenderPipelineDescriptor {
                label: Some(format!("dao_frame_{}", semantic.entry).into()),
                layout: vec![layout],
                vertex: pipelines.vertex.clone(),
                fragment: Some(FragmentState {
                    shader,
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
            pipelines.ids.insert((at, format), id);
        }
    }
}

pub(crate) struct FrameTarget {
    /// A shared target's (`TargetSize::shared`).
    shared: bool,
    size: (u32, u32),
    format: TextureFormat,
    texture: bevy::render::render_resource::Texture,
    view: TextureView,
}

/// The named targets, kept from frame to frame: a frame with no copy reads the one before's, as the game's would.
#[derive(Resource, Default)]
pub(crate) struct FrameTargets(HashMap<Arc<str>, FrameTarget>);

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
    let main = view.main_texture().size();
    let format = view.main_texture_format();
    // INFERRED (#169): sized by the window now; the game bakes a `.width` at parse, and whether a resize parses again is unread.
    let sized = |t: &paragon_core::rendering::frame_effects::effect_file::TargetSize| {
        (
            parse_size(&t.width, main.width, main.height).max(1),
            parse_size(&t.height, main.width, main.height).max(1),
        )
    };
    // An unshared target lives as long as its instance (FBRenderTargetResource::Create 0x00461C00), which the plan names
    // while it does; a shared one stays registered (RegisterSharedTarget 0x00458E50).
    targets
        .0
        .retain(|name, target| target.shared || plan.targets.iter().any(|t| t.name == *name));
    for wanted in &plan.targets {
        let size = sized(wanted);
        if targets
            .0
            .get(&wanted.name)
            .is_some_and(|t| t.size == size && t.format == format)
        {
            continue;
        }
        let texture = device.create_texture(&TextureDescriptor {
            label: Some("dao_frame_target"),
            size: Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let target_view = texture.create_view(&TextureViewDescriptor::default());
        targets.0.insert(
            wanted.name.clone(),
            FrameTarget {
                shared: wanted.shared,
                size,
                format,
                texture,
                view: target_view,
            },
        );
    }
    let size_of = |name: &Arc<str>| plan.targets.iter().find(|t| t.name == *name).map_or((0, 0), sized);
    let pipelines = &mut *pipelines;
    pipelines.values.clear();
    pipelines.offsets.clear();
    for step in &plan.steps {
        let PlannedStep::Draw(draw) = step else {
            pipelines.offsets.push(0);
            continue;
        };
        let mut floats = [0.0; SLOTS];
        for (slot, value) in floats.iter_mut().zip(&draw.values) {
            *slot = match value {
                PlannedValue::Literal(v) => *v,
                PlannedValue::Width => main.width as f32,
                PlannedValue::Height => main.height as f32,
                PlannedValue::TargetWidth(name) => size_of(name).0 as f32,
                PlannedValue::TargetHeight(name) => size_of(name).1 as f32,
            };
        }
        if let Some(vertex) = SEMANTICS[draw.semantic].vertex {
            vertex(&mut floats);
        }
        let v = std::array::from_fn(|i| Vec4::from_slice(&floats[i * 4..i * 4 + 4]));
        let offset = pipelines.values.push(&PassValues { v });
        pipelines.offsets.push(offset);
    }
    pipelines.values.write_buffer(&device, &queue);
}

/// The depth buffer's depth as a view the effect reads, where it was made to be read (main.rs gives the camera
/// TEXTURE_BINDING) and holds the samples the shader declares (the vanilla camera's four).
fn depth_view(depth: &ViewDepthStencilTexture) -> Option<TextureView> {
    let texture = depth.texture();
    (texture.sample_count() > 1 && texture.usage().contains(TextureUsages::TEXTURE_BINDING)).then(|| {
        texture.create_view(&TextureViewDescriptor {
            label: Some("dao_dof_depth"),
            aspect: TextureAspect::DepthOnly,
            ..default()
        })
    })
}

/// The plan's steps in order, at the frame's end (`trigger endframe`, before the vignette and the interface).
pub(crate) fn frame_effects(
    view: ViewQuery<(&ViewTarget, &ViewDepthStencilTexture), With<crate::render::frame::GameFrameEffects>>,
    plan: Res<FramePlan>,
    targets: Res<FrameTargets>,
    pipelines: Res<FramePipelines>,
    cache: Res<PipelineCache>,
    images: Res<RenderAssets<GpuImage>>,
    masks: Option<Res<FadeMasks>>,
    mut ctx: RenderContext,
) {
    let (target, depth) = view.into_inner();
    let Some(binding) = pipelines.values.binding() else {
        return;
    };
    let format = target.main_texture_format();
    let depth = depth_view(depth);
    let frame_layout = cache.get_bind_group_layout(&pipelines.frame_layout);
    let dof_layout = cache.get_bind_group_layout(&pipelines.dof_layout);
    let image = |handle: Option<&Handle<Image>>| handle.and_then(|h| images.get(h)).map(|g| g.texture_view.clone());
    for (at, step) in plan.steps.iter().enumerate() {
        match step {
            PlannedStep::Copy { source, destination } => {
                let (Surface::BackBuffer, Surface::Target(name)) = (source, destination) else {
                    continue;
                };
                let Some(into) = targets.0.get(name) else { continue };
                let size = target.main_texture().size();
                if (size.width, size.height) == into.size {
                    ctx.command_encoder().copy_texture_to_texture(
                        target.main_texture().as_image_copy(),
                        into.texture.as_image_copy(),
                        size,
                    );
                }
            }
            PlannedStep::Draw(draw) => {
                let semantic = &SEMANTICS[draw.semantic];
                let Some(pipeline) = pipelines
                    .ids
                    .get(&(draw.semantic, format))
                    .and_then(|id| cache.get_render_pipeline(*id))
                else {
                    continue;
                };
                let view_of = |texture: &Texture| -> Option<TextureView> {
                    match texture {
                        Texture::None => Some(pipelines.blank.clone()),
                        Texture::Target(name) => targets.0.get(name).map(|t| t.view.clone()),
                        Texture::SaturateMask => image(masks.as_deref().map(|m| &m.saturate)),
                        Texture::EffectMask => image(masks.as_deref().map(|m| &m.effect)),
                        Texture::Curve => image(Some(&plan.curve)),
                    }
                };
                let (Some(first), Some(second)) = (view_of(&draw.inputs[0]), view_of(&draw.inputs[1])) else {
                    continue;
                };
                let into = match &draw.into {
                    Surface::BackBuffer => target.main_texture_view().clone(),
                    Surface::Target(name) => match targets.0.get(name) {
                        Some(t) => t.view.clone(),
                        None => continue,
                    },
                };
                let group = match semantic.family {
                    Family::Frame => ctx.render_device().create_bind_group(
                        "dao_frame_group",
                        &frame_layout,
                        &BindGroupEntries::sequential((
                            &first,
                            &second,
                            &pipelines.point,
                            &pipelines.linear,
                            binding.clone(),
                        )),
                    ),
                    Family::Dof => {
                        let Some(depth) = depth.as_ref() else { continue };
                        ctx.render_device().create_bind_group(
                            "dao_dof_group",
                            &dof_layout,
                            &BindGroupEntries::sequential((&first, &second, depth, &pipelines.point, binding.clone())),
                        )
                    }
                };
                let mut pass = ctx.command_encoder().begin_render_pass(&RenderPassDescriptor {
                    label: Some("dao_frame_pass"),
                    color_attachments: &[Some(RenderPassColorAttachment {
                        view: &into,
                        depth_slice: None,
                        resolve_target: None,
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
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &group, &[pipelines.offsets[at]]);
                pass.draw(0..3, 0..1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// HSLMatrix.vsh's rows go where the shaders read them, after the values they came from.
    #[test]
    fn the_matrix_slots() {
        let mut values = [0.0; SLOTS];
        values[..4].copy_from_slice(&[0.0, 1.0, 1.0, 1.0]);
        values[4] = 0.5;
        hsl_matrix(&mut values);
        assert_eq!(values[4], 0.5);
        assert!((values[8] - 1.0).abs() < 1e-5);
        assert!((values[13] - 1.0).abs() < 1e-5);
        assert!((values[18] - 1.0).abs() < 1e-5);
    }

    /// IlluminationMaskMult.psh scales the whole texel it samples, alpha with it (`texld r0` then `mul r0, r0, r1.x` into
    /// oC0): the bloom mask keeps the back buffer's alpha, which the blurs' centre test and FinalComp's SRCALPHA blend
    /// read, and puts no alpha of its own in place of it.
    #[test]
    fn the_bloom_mask_scales_the_frame_alpha_with_its_colour() {
        let shader = include_str!("shaders/dao_frame.wesl");
        let start = shader.find("fn bloom_mask(").expect("the bloom mask's entry");
        let end = start + shader[start..].find("\n}").expect("its body's end");
        let body = &shader[start..end];
        assert!(
            body.contains("let c = textureSample(source, point_sampler, in.uv);"),
            "the mask samples the whole texel, alpha included: {body}"
        );
        assert!(
            body.contains("return saturate(c * (dot(c.rgb, LUMA) + value(0u)) * (1.0 + value(1u)));"),
            "the texel is scaled whole and clamped as the 8-bit target clamps: {body}"
        );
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
