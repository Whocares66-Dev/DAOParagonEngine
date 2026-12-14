//! Attachment transitions inside DAO's forward draw sequence. Keep the original depth
//! and per-sample colour through world -> rings -> figures and every transparent run.
use super::opaque::{CharacterOpaque3d, GuiOpaque3d};
use crate::render::material::effects::{AUTHORED_FORMAT, VFX_AUTHORED};
use bevy::camera::{MainPassResolutionOverride, Viewport};
use bevy::core_pipeline::FullscreenShader;
use bevy::core_pipeline::core_3d::{
    AlphaMask3d, Opaque3d, Transparent3d, main_opaque_pass_3d, main_transparent_pass_3d,
};
use bevy::core_pipeline::schedule::camera_driver;
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::core_pipeline::skybox::{SkyboxBindGroup, SkyboxPipelineId};
use bevy::ecs::schedule::ScheduleCleanupPolicy;
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::camera::ExtractedCamera;
use bevy::render::render_phase::{TrackedRenderPass, ViewBinnedRenderPhases, ViewSortedRenderPhases};
use bevy::render::render_resource::binding_types::{texture_2d, texture_2d_multisampled};
use bevy::render::render_resource::*;
use bevy::render::renderer::RenderGraph;
use bevy::render::renderer::{RenderContext, RenderDevice, ViewQuery};
use bevy::render::texture::TextureCache;
use bevy::render::view::{ExtractedView, ViewDepthStencilTexture, ViewTarget, ViewUniformOffset};
use bevy::shader::ShaderDefVal;
use std::{collections::HashMap, ops::Range};

pub(super) struct CompositePlugin;

impl Plugin for CompositePlugin {
    fn build(&self, app: &mut App) {
        let render = app.sub_app_mut(RenderApp);
        render
            .init_resource::<Views>()
            .add_systems(RenderGraph, prepare.before(camera_driver));
    }

    fn finish(&self, app: &mut App) {
        // Retain Bevy's system sets as ordering points for transmission, distortion and SSR.
        app.sub_app_mut(RenderApp)
            .world_mut()
            .schedule_scope(Core3d, |world, schedule| {
                let policy = ScheduleCleanupPolicy::RemoveSystemsOnly;
                schedule
                    .remove_systems_in_set(main_opaque_pass_3d, world, policy)
                    .unwrap();
                schedule
                    .remove_systems_in_set(main_transparent_pass_3d, world, policy)
                    .unwrap();
                schedule.add_systems(
                    (
                        opaque.before(main_opaque_pass_3d),
                        transparent.after(main_transparent_pass_3d),
                    )
                        .chain()
                        .in_set(Core3dSystems::MainPass),
                );
            });
    }
}

struct Transfer {
    pipeline: CachedRenderPipelineId,
    group: BindGroup,
}

struct Attachments {
    // Bevy's own multisampled texture only supports RENDER_ATTACHMENT. Use a sampleable
    // surface for these views, resolving to the original main texture at each boundary.
    multisampled: Option<TextureView>,
    colour: TextureView,
    reference: TextureView,
    encode: Transfer,
    decode: Transfer,
}

#[derive(Default)]
struct Plan {
    runs: Vec<(bool, Range<usize>)>,
    attachments: Option<Attachments>,
}

#[derive(Resource, Default)]
pub(crate) struct Views(HashMap<Entity, Plan>);

impl Views {
    pub(in crate::render) fn attachment<'a>(
        &'a self,
        view: Entity,
        target: &'a ViewTarget,
    ) -> RenderPassColorAttachment<'a> {
        let mut attachment = target.get_color_attachment();
        if let Some(samples) = self
            .0
            .get(&view)
            .and_then(|p| p.attachments.as_ref())
            .and_then(|a| a.multisampled.as_ref())
        {
            attachment.view = samples;
        }
        attachment
    }
}

fn runs(flags: impl Iterator<Item = bool>) -> Vec<(bool, Range<usize>)> {
    let mut groups: Vec<(bool, Range<usize>)> = Vec::new();
    for (index, authored) in flags.enumerate() {
        if let Some((last, range)) = groups.last_mut()
            && authored == *last
        {
            range.end += 1;
        } else {
            groups.push((authored, index..index + 1));
        }
    }
    groups
}

fn uses_authored_target(pipeline: &RenderPipelineDescriptor) -> bool {
    pipeline
        .fragment
        .as_ref()
        .is_some_and(|fragment| fragment.shader_defs.contains(&VFX_AUTHORED.into()))
}

fn prepare(
    mut views: ResMut<Views>,
    targets: Query<(Entity, &ExtractedView, &ViewTarget)>,
    gui: Res<ViewBinnedRenderPhases<GuiOpaque3d>>,
    sorted: Res<ViewSortedRenderPhases<Transparent3d>>,
    mut textures: ResMut<TextureCache>,
    cache: Res<PipelineCache>,
    device: Res<RenderDevice>,
    assets: Res<AssetServer>,
    fullscreen: Res<FullscreenShader>,
    mut pipelines: Local<HashMap<(TextureFormat, u32, bool), (CachedRenderPipelineId, BindGroupLayoutDescriptor)>>,
) {
    views.0.clear();
    for (entity, view, target) in &targets {
        let key = &view.retained_view_entity;
        // Classify the pipeline actually queued for this draw. A retained transparent item
        // can outlive its main-world material during teardown. RenderGraph runs after Bevy
        // processes newly queued pipelines and before the first camera draws.
        let groups = runs(
            sorted
                .get(key)
                .into_iter()
                .flat_map(|phase| phase.items.values())
                .map(|item| {
                    cache.get_render_pipeline(item.pipeline).is_some()
                        && uses_authored_target(cache.get_render_pipeline_descriptor(item.pipeline))
                }),
        );
        let needed = has_gui(&gui, key) || groups.iter().any(|(authored, _)| *authored);
        let plan = views.0.entry(entity).or_default();
        plan.runs = groups;
        if !needed {
            continue;
        }
        let format = target.main_texture_format();
        let samples = target.sampled_main_texture().map_or(1, |t| t.sample_count());
        let mut texture = |format| {
            textures
                .get(
                    &device,
                    TextureDescriptor {
                        label: Some("DAO VFX"),
                        size: target.main_texture().size(),
                        mip_level_count: 1,
                        sample_count: samples,
                        dimension: TextureDimension::D2,
                        format,
                        usage: TextureUsages::TEXTURE_BINDING | TextureUsages::RENDER_ATTACHMENT,
                        view_formats: &[],
                    },
                )
                .default_view
        };
        let multisampled = (samples > 1).then(|| texture(format));
        let colour = texture(AUTHORED_FORMAT);
        let reference = texture(AUTHORED_FORMAT);
        let mut transfer = |decode: bool, source: &TextureView| {
            let (pipeline, layout) = pipelines.entry((format, samples, decode)).or_insert_with(|| {
                let label = if decode { "decode" } else { "encode" };
                let binding = || {
                    let ty = TextureSampleType::Float { filterable: false };
                    if samples > 1 {
                        texture_2d_multisampled(ty)
                    } else {
                        texture_2d(ty)
                    }
                };
                let layout = if decode {
                    BindGroupLayoutDescriptor::new(
                        label,
                        &BindGroupLayoutEntries::sequential(ShaderStages::FRAGMENT, (binding(), binding())),
                    )
                } else {
                    BindGroupLayoutDescriptor::new(
                        label,
                        &BindGroupLayoutEntries::single(ShaderStages::FRAGMENT, binding()),
                    )
                };
                let targets = if decode {
                    vec![Some(format.into())]
                } else {
                    vec![Some(AUTHORED_FORMAT.into()); 2]
                };
                let id = cache.queue_render_pipeline(RenderPipelineDescriptor {
                    label: Some(label.into()),
                    layout: vec![layout.clone()],
                    vertex: fullscreen.to_vertex_state(),
                    fragment: Some(FragmentState {
                        shader: assets.load("embedded://paragon_engine/render/shaders/dao_vfx_composite.wesl"),
                        entry_point: Some(label.into()),
                        targets,
                        shader_defs: vec![ShaderDefVal::Bool("VFX_MSAA".into(), samples > 1)],
                        ..default()
                    }),
                    multisample: MultisampleState {
                        count: samples,
                        ..default()
                    },
                    ..default()
                });
                (id, layout)
            });
            let layout = cache.get_bind_group_layout(layout);
            let group = if decode {
                device.create_bind_group(
                    "DAO VFX decode",
                    &layout,
                    &BindGroupEntries::sequential((source, &reference)),
                )
            } else {
                device.create_bind_group("DAO VFX encode", &layout, &BindGroupEntries::single(source))
            };
            Transfer {
                pipeline: *pipeline,
                group,
            }
        };
        let encode = transfer(
            false,
            multisampled.as_ref().unwrap_or_else(|| target.main_texture_view()),
        );
        let decode = transfer(true, &colour);
        plan.attachments = Some(Attachments {
            multisampled,
            colour,
            reference,
            encode,
            decode,
        });
    }
}

struct Scene<'a> {
    world: &'a World,
    entity: Entity,
    target: &'a ViewTarget,
    depth: &'a ViewDepthStencilTexture,
    viewport: Option<Viewport>,
    view: &'a ExtractedView,
}

#[derive(Debug, PartialEq, Eq)]
enum Batch {
    World,
    Gui,
    Figures,
    Opaque,
    Transparent { authored: bool, range: Range<usize> },
}

fn opaque_batches(gui: bool) -> &'static [Batch] {
    if gui {
        &[Batch::World, Batch::Gui, Batch::Figures]
    } else {
        &[Batch::Opaque]
    }
}

impl Scene<'_> {
    fn submit<'w>(
        &'w self,
        pass: &mut TrackedRenderPass<'w>,
        batch: &Batch,
    ) -> Result<(), bevy::render::render_phase::DrawError> {
        if let Some(viewport) = &self.viewport {
            pass.set_camera_viewport(viewport);
        }
        let world = self.world;
        let key = &self.view.retained_view_entity;
        let entity = self.entity;
        if matches!(batch, Batch::World | Batch::Opaque) {
            world.resource::<ViewBinnedRenderPhases<Opaque3d>>()[key].render(pass, world, entity)?;
        }
        match batch {
            Batch::World => Ok(()),
            Batch::Gui => world.resource::<ViewBinnedRenderPhases<GuiOpaque3d>>()[key].render(pass, world, entity),
            Batch::Transparent { range, .. } => world.resource::<ViewSortedRenderPhases<Transparent3d>>()[key]
                .render_range(pass, world, entity, range.clone()),
            Batch::Figures | Batch::Opaque => {
                if let Some(phase) = world.resource::<ViewBinnedRenderPhases<CharacterOpaque3d>>().get(key) {
                    phase.render(pass, world, entity)?;
                }
                world.resource::<ViewBinnedRenderPhases<AlphaMask3d>>()[key].render(pass, world, entity)?;
                if let (Some(id), Some(SkyboxBindGroup(group)), Some(offset)) = (
                    world.get::<SkyboxPipelineId>(entity),
                    world.get::<SkyboxBindGroup>(entity),
                    world.get::<ViewUniformOffset>(entity),
                ) && let Some(pipeline) = world.resource::<PipelineCache>().get_render_pipeline(id.0)
                {
                    pass.set_render_pipeline(pipeline);
                    pass.set_bind_group(0, &group.0, &[offset.offset, group.1]);
                    pass.draw(0..3, 0..1);
                }
                Ok(())
            }
        }
    }

    fn draw(&self, ctx: &mut RenderContext, batch: &Batch) {
        let authored = matches!(batch, Batch::Gui | Batch::Transparent { authored: true, .. });
        let views = self.world.resource::<Views>();
        let scene = || views.attachment(self.entity, self.target);
        let depth = || Some(self.depth.get_attachment(StoreOp::Store));
        if !authored {
            let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
                label: Some("DAO linear geometry"),
                color_attachments: &[Some(scene())],
                depth_stencil_attachment: depth(),
                ..default()
            });
            if let Err(err) = self.submit(&mut pass, batch) {
                error!("DAO {batch:?}: {err:?}");
            }
            return;
        }

        let buffers = views.0[&self.entity]
            .attachments
            .as_ref()
            .expect("prepared authored draw");
        let cache = self.world.resource::<PipelineCache>();
        let (Some(encode), Some(decode)) = (
            cache.get_render_pipeline(buffers.encode.pipeline),
            cache.get_render_pipeline(buffers.decode.pipeline),
        ) else {
            return;
        };
        let attachment = |view| {
            Some(RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Load,
                    store: StoreOp::Store,
                },
            })
        };
        {
            let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
                label: Some("DAO encode scene"),
                color_attachments: &[attachment(&buffers.colour), attachment(&buffers.reference)],
                ..default()
            });
            pass.set_render_pipeline(encode);
            pass.set_bind_group(0, &buffers.encode.group, &[]);
            pass.draw(0..3, 0..1);
        }
        {
            let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
                label: Some("DAO authored geometry"),
                color_attachments: &[attachment(&buffers.colour)],
                depth_stencil_attachment: depth(),
                ..default()
            });
            if let Err(err) = self.submit(&mut pass, batch) {
                error!("DAO {batch:?}: {err:?}");
            }
        }
        let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
            label: Some("DAO decode changed samples"),
            color_attachments: &[Some(scene())],
            ..default()
        });
        pass.set_render_pipeline(decode);
        pass.set_bind_group(0, &buffers.decode.group, &[]);
        pass.draw(0..3, 0..1);
    }
}

type MainView<'a> = (
    &'a ExtractedCamera,
    &'a ExtractedView,
    &'a ViewTarget,
    &'a ViewDepthStencilTexture,
    Option<&'a MainPassResolutionOverride>,
);

fn scene<'a>(
    world: &'a World,
    entity: Entity,
    (camera, extracted, target, depth, resolution): MainView<'a>,
) -> Scene<'a> {
    Scene {
        world,
        entity,
        target,
        depth,
        view: extracted,
        viewport: Viewport::from_viewport_and_override(camera.viewport.as_ref(), resolution),
    }
}

fn opaque(world: &World, view: ViewQuery<MainView>, mut ctx: RenderContext) {
    let entity = view.entity();
    let data = view.into_inner();
    let key = &data.1.retained_view_entity;
    let scene = scene(world, entity, data);
    if !world.resource::<ViewBinnedRenderPhases<Opaque3d>>().contains_key(key)
        || !world
            .resource::<ViewBinnedRenderPhases<AlphaMask3d>>()
            .contains_key(key)
    {
        return;
    }
    let gui = has_gui(world.resource(), key);
    for batch in opaque_batches(gui) {
        scene.draw(&mut ctx, batch);
    }
}

fn has_gui(gui: &ViewBinnedRenderPhases<GuiOpaque3d>, key: &bevy::render::view::RetainedViewEntity) -> bool {
    gui.get(key).is_some_and(|phase| !phase.is_empty())
}

fn transparent(world: &World, view: ViewQuery<MainView>, mut ctx: RenderContext) {
    let entity = view.entity();
    let scene = scene(world, entity, view.into_inner());
    for (authored, range) in &world.resource::<Views>().0[&entity].runs {
        scene.draw(
            &mut ctx,
            &Batch::Transparent {
                authored: *authored,
                range: range.clone(),
            },
        );
    }
}

#[test]
fn gui_is_between_world_and_figures_and_empty_views_need_no_transfer() {
    assert_eq!(opaque_batches(true), [Batch::World, Batch::Gui, Batch::Figures]);
    assert_eq!(opaque_batches(false), [Batch::Opaque]);
}

#[test]
fn transparent_runs_never_move_a_draw_across_a_domain_boundary() {
    assert_eq!(
        runs([false, true, true, false, true].into_iter()),
        [(false, 0..1), (true, 1..3), (false, 3..4), (true, 4..5)]
    );
    assert!(runs(std::iter::empty()).is_empty());
}

#[test]
fn retained_draws_follow_their_pipeline_even_without_a_material_instance() {
    let pipeline = |shader_defs| RenderPipelineDescriptor {
        fragment: Some(FragmentState {
            targets: vec![Some(TextureFormat::Rgba16Float.into())],
            shader_defs,
            ..default()
        }),
        ..default()
    };
    let hdr = pipeline(vec![]);
    let effect = pipeline(vec![VFX_AUTHORED.into()]);
    let disabled = pipeline(vec![ShaderDefVal::Bool(VFX_AUTHORED.into(), false)]);
    assert!(!uses_authored_target(&disabled));
    assert_eq!(
        runs([&hdr, &effect, &hdr].into_iter().map(uses_authored_target)),
        [(false, 0..1), (true, 1..2), (false, 2..3)]
    );
}
