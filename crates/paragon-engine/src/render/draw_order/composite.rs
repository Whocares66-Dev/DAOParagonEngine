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
use std::sync::atomic::{AtomicUsize, Ordering};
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
    groups: [BindGroup; 2],
}

struct Attachments {
    // Bevy's own multisampled texture only supports RENDER_ATTACHMENT. Use two sampleable
    // MSAA slots (or ViewTarget's pair at 1x). Fullscreen transfers swap them, while regional transfers
    // borrow the spare slot for the original samples inside their rectangles.
    multisampled: Option<[TextureView; 2]>,
    active: AtomicUsize,
    colour: TextureView,
    encode: Transfer,
    regional: Option<Transfer>,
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
        self.attachment_with_resolve(view, target, true)
    }

    fn attachment_with_resolve<'a>(
        &'a self,
        view: Entity,
        target: &'a ViewTarget,
        resolve: bool,
    ) -> RenderPassColorAttachment<'a> {
        let mut attachment = target.get_color_attachment();
        if let Some(buffers) = self.0.get(&view).and_then(|p| p.attachments.as_ref())
            && let Some(samples) = buffers.multisampled.as_ref()
        {
            attachment.view = &samples[buffers.active.load(Ordering::Relaxed)];
            if !resolve {
                attachment.resolve_target = None;
            }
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

pub(super) fn uses_authored_target(pipeline: &RenderPipelineDescriptor) -> bool {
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
    mut pipelines: Local<
        HashMap<(TextureFormat, u32, &'static str), (CachedRenderPipelineId, BindGroupLayoutDescriptor)>,
    >,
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
        let has_rings = has_gui(&gui, key);
        let needed = has_rings || groups.iter().any(|(authored, _)| *authored);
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
        let multisampled = (samples > 1).then(|| [texture(format), texture(format)]);
        let colour = texture(AUTHORED_FORMAT);
        let scene_views: [&TextureView; 2] = match multisampled.as_ref() {
            Some([a, b]) => [a, b],
            None => [target.main_texture_view(), target.main_texture_other_view()],
        };
        let mut transfer = |label: &'static str| {
            let decode = label == "decode";
            let (pipeline, layout) = pipelines.entry((format, samples, label)).or_insert_with(|| {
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
                let targets = match label {
                    "decode" => vec![Some(format.into())],
                    "encode_region" => vec![Some(AUTHORED_FORMAT.into()), Some(format.into())],
                    _ => vec![Some(AUTHORED_FORMAT.into())],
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
            let groups = std::array::from_fn(|i| {
                if decode {
                    device.create_bind_group(
                        "DAO VFX decode",
                        &layout,
                        &BindGroupEntries::sequential((&colour, scene_views[i])),
                    )
                } else {
                    device.create_bind_group("DAO VFX encode", &layout, &BindGroupEntries::single(scene_views[i]))
                }
            });
            Transfer {
                pipeline: *pipeline,
                groups,
            }
        };
        let encode = transfer("encode");
        // Without MSAA the extra attachment and load cost more than a full transfer.
        let regional = (samples > 1).then(|| transfer("encode_region"));
        let decode = transfer("decode");
        plan.attachments = Some(Attachments {
            multisampled,
            active: AtomicUsize::new(0),
            colour,
            encode,
            regional,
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

// World-baked emitters opt out of frustum culling. If a corner is behind the eye,
// reject boxes wholly beyond a clip plane. For ambiguous crossings keep the full transfer.
fn transfer_rect(clip_from_box: Mat4, viewport: URect) -> Option<URect> {
    let mut lo = Vec2::INFINITY;
    let mut hi = Vec2::NEG_INFINITY;
    for x in [-1., 1.] {
        for y in [-1., 1.] {
            for z in [-1., 1.] {
                let p = clip_from_box * Vec4::new(x, y, z, 1.);
                if !p.is_finite() {
                    return None;
                }
                if p.w <= 0. {
                    let x = clip_from_box.row(0);
                    let y = clip_from_box.row(1);
                    let w = clip_from_box.row(3);
                    // Maximum signed distance of the local unit box from each plane.
                    return [w, w + x, w - x, w + y, w - y]
                        .into_iter()
                        .any(|plane| plane.w + plane.xyz().abs().element_sum() < 0.)
                        .then_some(URect::default());
                }
                let uv = p.xy() / p.w * Vec2::new(0.5, -0.5) + Vec2::splat(0.5);
                lo = lo.min(uv);
                hi = hi.max(uv);
            }
        }
    }
    // Round outwards and leave a pixel for rasterization and matrix rounding.
    let size = viewport.size().as_vec2();
    Some(URect {
        min: viewport.min + ((lo * size).floor() - Vec2::ONE).clamp(Vec2::ZERO, size).as_uvec2(),
        max: viewport.min + ((hi * size).ceil() + Vec2::ONE).clamp(Vec2::ZERO, size).as_uvec2(),
    })
}

fn area(rect: URect) -> u32 {
    rect.width() * rect.height()
}

// Scene order need not match screen order. A bounded lookback also finds overlap
// between non-adjacent draws without a quadratic search through large particle groups.
fn add_region(rects: &mut Vec<URect>, mut rect: URect) {
    if rect.is_empty() {
        return;
    }
    for i in (0..rects.len()).rev().take(32) {
        let union = rect.union(rects[i]);
        if area(union) <= area(rect) + area(rects[i]) {
            rects.swap_remove(i);
            rect = union;
        }
    }
    rects.push(rect);
}

impl Scene<'_> {
    fn transfer_rects(&self, batch: &Batch) -> Option<Vec<URect>> {
        let key = &self.view.retained_view_entity;
        match batch {
            Batch::Gui => {
                let phase = self.world.resource::<ViewBinnedRenderPhases<GuiOpaque3d>>().get(key)?;
                // mark_ring requests individual draws. Never omit a draw if the phase layout changes.
                if !phase.batchable_meshes.is_empty()
                    || !phase.multidrawable_meshes.is_empty()
                    || !phase.non_mesh_items.is_empty()
                {
                    return None;
                }
                self.project_bounds(
                    phase
                        .unbatchable_meshes
                        .values()
                        .flat_map(|bin| bin.entities.keys().copied()),
                )
            }
            Batch::Transparent { range, .. } => {
                let phase = self
                    .world
                    .resource::<ViewSortedRenderPhases<Transparent3d>>()
                    .get(key)?;
                self.project_bounds(phase.items.get_range(range.clone())?.values().map(|item| item.entity.1))
            }
            _ => None,
        }
    }

    fn project_bounds(
        &self,
        entities: impl Iterator<Item = bevy::render::sync_world::MainEntity>,
    ) -> Option<Vec<URect>> {
        let texture = self.target.main_texture();
        let size = UVec2::new(texture.width(), texture.height());
        let viewport = self
            .viewport
            .as_ref()
            .map_or(URect::from_corners(UVec2::ZERO, size), |v| {
                URect::from_corners(v.physical_position, v.physical_position + v.physical_size)
            });
        let clip = self
            .view
            .clip_from_world
            .unwrap_or_else(|| self.view.clip_from_view * self.view.world_from_view.to_matrix().inverse());
        let boxes = &self.world.resource::<super::StageEntities>().transfer_boxes;
        let mut rects = Vec::new();
        for entity in entities {
            add_region(&mut rects, transfer_rect(clip * *boxes.get(&entity)?, viewport)?);
        }
        let pixels: u64 = rects.iter().map(|&r| u64::from(area(r))).sum();
        (pixels < u64::from(size.x * size.y)).then_some(rects)
    }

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

    fn draw(&self, ctx: &mut RenderContext, batch: &Batch, resolve: bool) {
        let authored = matches!(batch, Batch::Gui | Batch::Transparent { authored: true, .. });
        let views = self.world.resource::<Views>();
        let timer = self.world.get_resource::<crate::render::pre_render::GpuPassTimer>();
        let scene = || views.attachment_with_resolve(self.entity, self.target, resolve);
        let depth = || Some(self.depth.get_attachment(StoreOp::Store));
        if !authored {
            let pass_label = match batch {
                Batch::World => "dao_world",
                Batch::Figures => "dao_figures_alphamask",
                Batch::Opaque => "dao_opaque",
                Batch::Transparent { .. } => "dao_trans_linear",
                Batch::Gui => "dao_gui",
            };
            let slot = timer.and_then(|t| t.allocate(pass_label));
            let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
                label: Some("DAO linear geometry"),
                color_attachments: &[Some(scene())],
                depth_stencil_attachment: depth(),
                timestamp_writes: slot.and_then(|s| timer.map(|t| t.writes(s))),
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
        let (encoder, rects) = if let Some(regional) = &buffers.regional
            && let Some(rects) = self.transfer_rects(batch)
        {
            // Even with no visible rectangles the final pass must resolve earlier draws.
            if rects.is_empty() && !resolve {
                return;
            }
            (regional, Some(rects))
        } else {
            (&buffers.encode, None)
        };
        let (Some(encode), Some(decode)) = (
            cache.get_render_pipeline(encoder.pipeline),
            cache.get_render_pipeline(buffers.decode.pipeline),
        ) else {
            return;
        };
        let (enc_label, draw_label, dec_label) = match batch {
            Batch::Gui => ("vfx_gui_encode", "vfx_gui_draw", "vfx_gui_decode"),
            _ => ("vfx_trans_encode", "vfx_trans_draw", "vfx_trans_decode"),
        };
        let attachment = |view, load| {
            Some(RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load,
                    store: StoreOp::Store,
                },
            })
        };
        let idx = buffers.active.load(Ordering::Relaxed);
        let next = 1 - idx;
        // Overlap is harmless: both transfers overwrite with identical samples, and all
        // effects still blend exactly once in their original order between the transfers.
        let transfer = |pass: &mut TrackedRenderPass| {
            if let Some(rects) = &rects {
                for r in rects {
                    pass.set_scissor_rect(r.min.x, r.min.y, r.width(), r.height());
                    pass.draw(0..3, 0..1);
                }
            } else {
                pass.draw(0..3, 0..1);
            }
        };
        {
            let clear = LoadOp::Clear(default());
            let spare = buffers
                .multisampled
                .as_ref()
                .and_then(|views| attachment(&views[next], clear));
            let targets = [attachment(&buffers.colour, clear), spare];
            let slot = timer.and_then(|t| t.allocate(enc_label));
            let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
                label: Some("DAO encode scene"),
                color_attachments: &targets[..if rects.is_some() { 2 } else { 1 }],
                timestamp_writes: slot.and_then(|s| timer.map(|t| t.writes(s))),
                ..default()
            });
            pass.set_render_pipeline(encode);
            pass.set_bind_group(0, &encoder.groups[idx], &[]);
            transfer(&mut pass);
        }
        {
            let slot = timer.and_then(|t| t.allocate(draw_label));
            let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
                label: Some("DAO authored geometry"),
                color_attachments: &[attachment(&buffers.colour, LoadOp::Load)],
                depth_stencil_attachment: depth(),
                timestamp_writes: slot.and_then(|s| timer.map(|t| t.writes(s))),
                ..default()
            });
            if let Err(err) = self.submit(&mut pass, batch) {
                error!("DAO {batch:?}: {err:?}");
            }
        }
        // Only the full-frame path swaps slots. For regions, load the scene and restore
        // just the converted regions using the linear samples saved during encode.
        let decode_attachment = if rects.is_some() {
            let mut current = scene();
            current.ops.load = LoadOp::Load;
            current
        } else if let Some(samples) = buffers.multisampled.as_ref() {
            buffers.active.store(next, Ordering::Relaxed);
            RenderPassColorAttachment {
                view: &samples[next],
                depth_slice: None,
                resolve_target: resolve.then(|| &**self.target.main_texture_view()),
                ops: Operations {
                    load: LoadOp::Clear(default()),
                    store: StoreOp::Store,
                },
            }
        } else {
            let post = self.target.post_process_write();
            buffers.active.store(next, Ordering::Relaxed);
            RenderPassColorAttachment {
                view: post.destination,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Clear(default()),
                    store: StoreOp::Store,
                },
            }
        };
        let slot = timer.and_then(|t| t.allocate(dec_label));
        let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
            label: Some("DAO decode changed samples"),
            color_attachments: &[Some(decode_attachment)],
            timestamp_writes: slot.and_then(|s| timer.map(|t| t.writes(s))),
            ..default()
        });
        pass.set_render_pipeline(decode);
        let original = if rects.is_some() { next } else { idx };
        pass.set_bind_group(0, &buffers.decode.groups[original], &[]);
        transfer(&mut pass);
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
    let batches = opaque_batches(gui);
    for (i, batch) in batches.iter().enumerate() {
        let is_last = i + 1 == batches.len();
        scene.draw(&mut ctx, batch, is_last);
    }
}

fn has_gui(gui: &ViewBinnedRenderPhases<GuiOpaque3d>, key: &bevy::render::view::RetainedViewEntity) -> bool {
    gui.get(key).is_some_and(|phase| !phase.is_empty())
}

fn transparent(world: &World, view: ViewQuery<MainView>, mut ctx: RenderContext) {
    let entity = view.entity();
    let scene = scene(world, entity, view.into_inner());
    let runs = &world.resource::<Views>().0[&entity].runs;
    for (i, (authored, range)) in runs.iter().enumerate() {
        let is_last = i + 1 == runs.len();
        scene.draw(
            &mut ctx,
            &Batch::Transparent {
                authored: *authored,
                range: range.clone(),
            },
            is_last,
        );
    }
}

#[test]
fn transfer_scissors_cover_edges_in_an_offset_viewport() {
    let viewport = URect::new(20, 30, 220, 130);
    let flat =
        Mat4::from_scale_rotation_translation(Vec3::new(0.25, 0.5, 0.), Quat::IDENTITY, Vec3::new(-0.75, 0.5, 0.));
    assert_eq!(transfer_rect(flat, viewport), Some(URect::new(20, 30, 71, 81)));
    assert_eq!(transfer_rect(Mat4::IDENTITY, viewport), Some(viewport));
    for offset in [Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y] {
        let clipped = Mat4::from_translation(offset * 3.);
        assert!(transfer_rect(clipped, viewport).unwrap().is_empty());
    }
}

#[test]
fn box_crossing_the_eye_plane_or_missing_projection_needs_full_transfer() {
    use bevy::camera::CameraProjection;
    let viewport = URect::new(0, 0, 3840, 2160);
    let projection = PerspectiveProjection {
        fov: 1.,
        aspect_ratio: 16. / 9.,
        ..default()
    }
    .get_clip_from_view();
    assert_eq!(transfer_rect(projection, viewport), None);
    for offset in [Vec3::Z * 10., Vec3::X * 10., Vec3::NEG_Y * 10.] {
        let outside = projection * Mat4::from_translation(offset);
        assert!(transfer_rect(outside, viewport).unwrap().is_empty());
    }
    assert_eq!(transfer_rect(Mat4::NAN, viewport), None);
    let visible = projection * Mat4::from_translation(Vec3::NEG_Z * 10.);
    let rect = transfer_rect(visible, viewport).unwrap();
    assert!(rect.contains(UVec2::new(1920, 1080)));
    assert!(rect.width() < 500 && rect.height() < 500);
}

#[test]
fn adjacent_clouds_merge_without_increasing_transfer_area() {
    let mut regions = Vec::new();
    add_region(&mut regions, URect::new(0, 0, 10, 10));
    add_region(&mut regions, URect::new(4, 0, 12, 10));
    add_region(&mut regions, URect::new(7, 3, 8, 7));
    add_region(&mut regions, URect::default());
    add_region(&mut regions, URect::new(90, 90, 100, 100));
    assert_eq!(regions, [URect::new(0, 0, 12, 10), URect::new(90, 90, 100, 100)]);
}

#[test]
fn unrelated_draws_do_not_prevent_merging_overlapping_transfers() {
    let mut rects = Vec::new();
    let large = URect::new(10, 10, 80, 80);
    let other = URect::new(90, 90, 100, 100);
    add_region(&mut rects, large);
    add_region(&mut rects, other);
    add_region(&mut rects, URect::new(15, 15, 30, 30));
    assert_eq!(rects.len(), 2);
    assert!(rects.contains(&large) && rects.contains(&other));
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
