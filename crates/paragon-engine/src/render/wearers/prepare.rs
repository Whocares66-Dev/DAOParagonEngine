//! The wearers' pipelines, targets and bind groups.

use super::phase::WearerPhase;
use bevy::core_pipeline::FullscreenShader;
use bevy::core_pipeline::prepass::ViewPrepassTextures;
use bevy::prelude::*;
use bevy::render::render_phase::ViewBinnedRenderPhases;
use bevy::render::render_resource::binding_types::{
    texture_2d, texture_2d_multisampled, texture_depth_2d, texture_depth_2d_multisampled,
};
use bevy::render::render_resource::{
    BindGroup, BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, BlendComponent, BlendFactor,
    BlendOperation, BlendState, CachedRenderPipelineId, ColorTargetState, ColorWrites, CompareFunction, Extent3d,
    FragmentState, PipelineCache, RenderPipelineDescriptor, ShaderStages, TextureDescriptor, TextureDimension,
    TextureFormat, TextureSampleType, TextureUsages, TextureView, TextureViewDescriptor, TextureViewId,
};
use bevy::render::renderer::RenderDevice;
use bevy::render::view::ExtractedView;
use bevy::shader::{Shader, ShaderDefVal};
use std::collections::HashMap;

/// A wearer's number as n / 255: a blend constant can be written to a normalised format, not to an integer one.
const NUMBER_FORMAT: TextureFormat = TextureFormat::R8Unorm;
const BEHIND_FORMAT: TextureFormat = TextureFormat::R32Float;
/// Consecutive frames without a wearer before a view's targets are released.
const IDLE_FRAMES_TO_RELEASE: u32 = 120;

/// The pipeline that writes a wearer's number, by the prepass pipeline that writes its depth: the same vertex stage, so
/// that the two agree on the depth to the bit.
#[derive(Resource, Default)]
pub(super) struct NumberPipelines {
    by_prepass: HashMap<CachedRenderPipelineId, Option<CachedRenderPipelineId>>,
    /// The pass that keeps one sample a pixel, by the view's samples.
    keep: HashMap<u32, CachedRenderPipelineId>,
}

impl NumberPipelines {
    /// Asks for the pipeline that goes with `prepass`.
    pub(super) fn want(&mut self, prepass: CachedRenderPipelineId) {
        self.by_prepass.entry(prepass).or_default();
    }

    pub(super) fn get(&self, prepass: CachedRenderPipelineId) -> Option<CachedRenderPipelineId> {
        self.by_prepass.get(&prepass).copied().flatten()
    }

    /// Makes the pipelines asked for whose prepass pipeline is there to be read; true once all are compiled.
    fn advance(&mut self, cache: &PipelineCache, shader: &Handle<Shader>) -> bool {
        let mut ready = true;
        for (&prepass, number) in &mut self.by_prepass {
            if number.is_none()
                && let Some(source) = crate::render::compiled_render_pipeline_descriptor(cache, prepass)
            {
                let descriptor = number_pipeline(source, shader.clone());
                *number = Some(cache.queue_render_pipeline(descriptor));
            }
            ready &= number.is_some_and(|id| cache.get_render_pipeline(id).is_some());
        }
        ready
    }
}

/// `prepass` with its fragment stage replaced by the number's, drawn only where its own depth is the nearest.
pub(super) fn number_pipeline(prepass: &RenderPipelineDescriptor, shader: Handle<Shader>) -> RenderPipelineDescriptor {
    let mut descriptor = prepass.clone();
    let constant = BlendComponent {
        src_factor: BlendFactor::Constant,
        dst_factor: BlendFactor::Zero,
        operation: BlendOperation::Add,
    };
    descriptor.label = Some("dao_wearer_number".into());
    descriptor.fragment = Some(FragmentState {
        shader,
        entry_point: Some("number".into()),
        targets: vec![Some(ColorTargetState {
            format: NUMBER_FORMAT,
            blend: Some(BlendState {
                color: constant,
                alpha: constant,
            }),
            write_mask: ColorWrites::RED,
        })],
        ..default()
    });
    descriptor.multisample.alpha_to_coverage_enabled = false;
    if let Some(depth) = &mut descriptor.depth_stencil {
        depth.depth_write_enabled = Some(false);
        depth.depth_compare = Some(CompareFunction::Equal);
    }
    descriptor
}

/// What the effects read, bound where a view has no wearers: a texel each, by whose size the shader knows them.
#[derive(Resource)]
pub(crate) struct NoWearers {
    pub(super) group: BindGroup,
    shader: Handle<Shader>,
}

pub(super) fn init_resources(
    mut commands: Commands,
    device: Res<RenderDevice>,
    cache: Res<PipelineCache>,
    assets: Res<AssetServer>,
) {
    let texel = |format| {
        target(
            &device,
            "dao_no_wearers",
            Extent3d::default(),
            1,
            format,
            TextureUsages::TEXTURE_BINDING,
        )
    };
    commands.insert_resource(NoWearers {
        group: effect_group(&device, &cache, &texel(BEHIND_FORMAT), &texel(NUMBER_FORMAT)),
        shader: assets.load("embedded://paragon_engine/render/shaders/dao_wearer_number.wesl"),
    });
}

/// The layout of the effects' group ([`super::WEARERS_GROUP`]).
pub(super) fn effect_layout() -> BindGroupLayoutDescriptor {
    let kept = || texture_2d(TextureSampleType::Float { filterable: false });
    BindGroupLayoutDescriptor::new(
        "dao_wearers_effect_layout",
        &BindGroupLayoutEntries::sequential(ShaderStages::FRAGMENT, (kept(), kept())),
    )
}

fn effect_group(device: &RenderDevice, cache: &PipelineCache, behind: &TextureView, number: &TextureView) -> BindGroup {
    device.create_bind_group(
        "dao_wearers_effect_group",
        &cache.get_bind_group_layout(&effect_layout()),
        &BindGroupEntries::sequential((behind, number)),
    )
}

fn keep_layout(samples: u32) -> BindGroupLayoutDescriptor {
    let float = TextureSampleType::Float { filterable: false };
    let (depth, number) = if samples > 1 {
        (texture_depth_2d_multisampled(), texture_2d_multisampled(float))
    } else {
        (texture_depth_2d(), texture_2d(float))
    };
    BindGroupLayoutDescriptor::new(
        "dao_wearers_keep_layout",
        &BindGroupLayoutEntries::sequential(ShaderStages::FRAGMENT, (depth, number)),
    )
}

fn target(
    device: &RenderDevice,
    label: &'static str,
    size: Extent3d,
    sample_count: u32,
    format: TextureFormat,
    usage: TextureUsages,
) -> TextureView {
    device
        .create_texture(&TextureDescriptor {
            label: Some(label),
            size,
            mip_level_count: 1,
            sample_count,
            dimension: TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        })
        .create_view(&TextureViewDescriptor::default())
}

/// A view's targets, kept while its size and samples hold.
pub(super) struct PreparedWearers {
    size: Extent3d,
    samples: u32,
    /// The numbers as drawn, with the view's samples.
    pub(super) drawn: TextureView,
    /// One sample a pixel: the depth without the wearers, and the number.
    pub(super) behind: TextureView,
    pub(super) number: TextureView,
    pub(super) keep: CachedRenderPipelineId,
    /// The kept pass's group, by the depth it reads.
    pub(super) keep_group: Option<(TextureViewId, BindGroup)>,
    effect_group: BindGroup,
    idle: u32,
}

/// A render camera's slot. `ready` is this frame's word: the numbers are drawn and the effects may read them.
#[derive(Component, Default)]
pub(crate) struct ViewWearers {
    pub(super) targets: Option<PreparedWearers>,
    pub(super) ready: bool,
}

impl ViewWearers {
    pub(super) fn group(&self) -> Option<&BindGroup> {
        self.targets
            .as_ref()
            .filter(|_| self.ready)
            .map(|targets| &targets.effect_group)
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn prepare_wearers(
    mut views: Query<(&mut ViewWearers, Option<&ExtractedView>, Option<&ViewPrepassTextures>)>,
    phases: Res<ViewBinnedRenderPhases<WearerPhase<true>>>,
    mut pipelines: ResMut<NumberPipelines>,
    stand_in: Option<Res<NoWearers>>,
    cache: Res<PipelineCache>,
    device: Res<RenderDevice>,
    fullscreen: Res<FullscreenShader>,
) {
    let Some(stand_in) = stand_in else { return };
    let mut compiled = None;
    for (mut slot, view, prepass) in &mut views {
        let worn = view.is_some_and(|view| {
            phases
                .get(&view.retained_view_entity)
                .is_some_and(|phase| !phase.is_empty())
        });
        let source =
            prepass.and_then(|textures| Some((textures, textures.depth.as_ref()?, textures.depth_only_view()?)));
        let (true, Some((textures, depth, depth_view))) = (worn, source) else {
            if slot.ready || slot.targets.is_some() {
                slot.ready = false;
                if let Some(targets) = &mut slot.targets {
                    targets.idle += 1;
                    if targets.idle == IDLE_FRAMES_TO_RELEASE {
                        slot.targets = None;
                    }
                }
            }
            continue;
        };
        let samples = depth.texture.texture.sample_count();
        let size = textures.size;
        let keep = *pipelines.keep.entry(samples).or_insert_with(|| {
            cache.queue_render_pipeline(RenderPipelineDescriptor {
                label: Some("dao_wearers_keep".into()),
                layout: vec![keep_layout(samples)],
                vertex: fullscreen.to_vertex_state(),
                fragment: Some(FragmentState {
                    shader: stand_in.shader.clone(),
                    entry_point: Some("keep".into()),
                    shader_defs: vec![ShaderDefVal::Bool("MULTISAMPLED".into(), samples > 1)],
                    targets: vec![Some(BEHIND_FORMAT.into()), Some(NUMBER_FORMAT.into())],
                    ..default()
                }),
                ..default()
            })
        });
        if slot
            .targets
            .as_ref()
            .is_none_or(|targets| targets.size != size || targets.samples != samples)
        {
            let usage = TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING;
            let make = |label, samples, format| target(&device, label, size, samples, format, usage);
            let behind = make("dao_behind_wearers", 1, BEHIND_FORMAT);
            let number = make("dao_wearer_numbers", 1, NUMBER_FORMAT);
            slot.targets = Some(PreparedWearers {
                size,
                samples,
                drawn: make("dao_wearer_numbers_drawn", samples, NUMBER_FORMAT),
                effect_group: effect_group(&device, &cache, &behind, &number),
                behind,
                number,
                keep,
                keep_group: None,
                idle: 0,
            });
        }
        let compiled = *compiled.get_or_insert_with(|| pipelines.advance(&cache, &stand_in.shader));
        slot.ready = compiled && cache.get_render_pipeline(keep).is_some();
        let targets = slot.targets.as_mut().expect("made above");
        targets.idle = 0;
        if targets.keep_group.as_ref().is_none_or(|(id, _)| *id != depth_view.id()) {
            let group = device.create_bind_group(
                "dao_wearers_keep_group",
                &cache.get_bind_group_layout(&keep_layout(samples)),
                &BindGroupEntries::sequential((depth_view, &targets.drawn)),
            );
            targets.keep_group = Some((depth_view.id(), group));
        }
    }
}
