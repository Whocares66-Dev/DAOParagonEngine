//! Shared GPU batching primitives for the render world:
//! - [`PreRenderEncoder`]: coalesces pre-render compute passes and texture/buffer copies (`cloth`, `vfx`,
//!   `paperdoll`, front-end GUI) into a single [`CommandEncoder`] pushed to Bevy's [`PendingCommandBuffers`]
//!   instead of issuing standalone `queue.submit` calls in `RenderSystems::Queue` / `PrepareResources`.
//! - [`CachedBindGroup`]: small fixed-slot cache eliminating per-frame `device.create_bind_group` churn
//!   in post-processing and occlusion passes while supporting ping-pong [`ViewTarget`] textures.

use crate::render::frame::GameFrameEffects;
use bevy::camera::MainPassResolutionOverride;
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::prelude::*;
use bevy::render::render_resource::{
    BindGroup, BindGroupLayoutDescriptor, BlendComponent, BlendFactor, BlendOperation, BlendState, Buffer,
    BufferDescriptor, BufferUsages, ColorTargetState, ColorWrites, CommandEncoder, CommandEncoderDescriptor, Extent3d,
    FragmentState, LoadOp, MapMode, Operations, RenderPassColorAttachment, RenderPassDescriptor, RenderPipeline,
    RenderPipelineDescriptor, StoreOp, Texture, TextureAspect, TextureDescriptor, TextureDimension, TextureFormat,
    TextureId, TextureUsages, TextureView, TextureViewDescriptor, VertexState, WgpuFeatures,
};
use bevy::render::renderer::{PendingCommandBuffers, RenderContext, RenderDevice, RenderQueue, ViewQuery};
use bevy::render::view::ViewDepthStencilTexture;
use bevy::render::{GpuResourceAppExt, Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::{Shader, ShaderDefVal};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use wgpu::{QuerySet, QuerySetDescriptor, QueryType, RenderPassTimestampWrites};

/// Additive RGB blend state that preserves destination alpha.
pub(super) const ADDITIVE_RGB_BLEND: BlendState = BlendState {
    color: BlendComponent {
        src_factor: BlendFactor::One,
        dst_factor: BlendFactor::One,
        operation: BlendOperation::Add,
    },
    alpha: BlendComponent {
        src_factor: BlendFactor::Zero,
        dst_factor: BlendFactor::One,
        operation: BlendOperation::Add,
    },
};

/// Color target state for additive RGB compositing onto an HDR render target without modifying alpha.
pub(super) fn additive_rgb_target(format: TextureFormat) -> ColorTargetState {
    ColorTargetState {
        format,
        blend: Some(ADDITIVE_RGB_BLEND),
        write_mask: ColorWrites::COLOR,
    }
}

/// Camera viewport rectangle adjusted for temporal super-resolution's [`MainPassResolutionOverride`].
pub(super) fn effective_viewport(viewport: UVec4, resolution_override: Option<&MainPassResolutionOverride>) -> UVec4 {
    resolution_override.map_or(viewport, |r| UVec4::new(viewport.x, viewport.y, r.0.x, r.0.y))
}

/// Camera origin and size in normalized coordinates of a full-target post-process texture.
pub(super) fn viewport_uv(viewport: UVec4, target: Extent3d) -> Vec4 {
    let width = target.width.max(1) as f32;
    let height = target.height.max(1) as f32;
    viewport.as_vec4() / Vec4::new(width, height, width, height)
}

/// `(lens_x, lens_y, proj_c22, proj_c32)` extracted from `clip_from_view` for screen-space depth
/// unprojection in post-processing shaders.
pub(super) fn lens_proj(clip_from_view: Mat4) -> Vec4 {
    let m00 = clip_from_view.x_axis.x.abs().max(1e-5);
    let m11 = clip_from_view.y_axis.y.abs().max(1e-5);
    Vec4::new(2.0 / m00, 2.0 / m11, clip_from_view.z_axis.z, clip_from_view.w_axis.z)
}

/// Single-sample 2D scratch render target used by post-processing passes.
pub(super) struct ScratchTarget {
    pub(super) _texture: Texture,
    pub(super) view: TextureView,
}

impl ScratchTarget {
    pub(super) fn new(device: &RenderDevice, size: Extent3d, format: TextureFormat, label: &'static str) -> Self {
        let texture = device.create_texture(&TextureDescriptor {
            label: Some(label),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&TextureViewDescriptor::default());
        Self {
            _texture: texture,
            view,
        }
    }
}

/// Cached `DepthOnly` [`TextureView`] keyed by [`TextureId`] so post-process passes do not
/// recreate a depth view every frame.
#[derive(Default)]
pub(super) struct CachedDepthView(Option<(TextureId, TextureView)>);

impl CachedDepthView {
    /// Returns a depth-only view for `depth` if it has `TEXTURE_BINDING` usage, recreating only
    /// when the underlying texture identity changes.
    pub(super) fn get_or_create(
        &mut self,
        depth: &ViewDepthStencilTexture,
        label: &'static str,
    ) -> Option<&TextureView> {
        let texture = depth.texture();
        if !texture.usage().contains(TextureUsages::TEXTURE_BINDING) {
            return None;
        }
        let id = texture.id();
        if !self.0.as_ref().is_some_and(|(cached_id, _)| *cached_id == id) {
            let created = texture.create_view(&TextureViewDescriptor {
                label: Some(label),
                aspect: TextureAspect::DepthOnly,
                ..default()
            });
            self.0 = Some((id, created));
        }
        self.0.as_ref().map(|(_, view)| view)
    }

    pub(super) fn clear(&mut self) {
        self.0 = None;
    }
}

pub(super) fn fullscreen_pipeline(
    label: Cow<'static, str>,
    layout: &BindGroupLayoutDescriptor,
    vertex: &VertexState,
    shader: &Handle<Shader>,
    entry: &'static str,
    shader_defs: Vec<ShaderDefVal>,
    target: ColorTargetState,
) -> RenderPipelineDescriptor {
    RenderPipelineDescriptor {
        label: Some(label),
        layout: vec![layout.clone()],
        vertex: vertex.clone(),
        fragment: Some(FragmentState {
            shader: shader.clone(),
            shader_defs,
            entry_point: Some(entry.into()),
            targets: vec![Some(target)],
            ..default()
        }),
        ..default()
    }
}

pub(super) enum AttachmentLoad {
    Clear,
    Load,
}

/// Record a fullscreen triangle with one stored color attachment and no depth or resolve target.
pub(super) fn draw_fullscreen(
    encoder: &mut CommandEncoder,
    label: &str,
    destination: &TextureView,
    load: AttachmentLoad,
    pipeline: &RenderPipeline,
    group: &BindGroup,
    offsets: &[u32],
) {
    draw_fullscreen_scissored_timed(encoder, label, destination, load, pipeline, group, offsets, None, None);
}

/// Record a fullscreen triangle with an optional scissor rectangle and GPU pass timestamps.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_fullscreen_scissored_timed(
    encoder: &mut CommandEncoder,
    label: &str,
    destination: &TextureView,
    load: AttachmentLoad,
    pipeline: &RenderPipeline,
    group: &BindGroup,
    offsets: &[u32],
    scissor: Option<[u32; 4]>,
    timestamp_writes: Option<RenderPassTimestampWrites<'_>>,
) {
    let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(RenderPassColorAttachment {
            view: destination,
            depth_slice: None,
            resolve_target: None,
            ops: Operations {
                load: match load {
                    AttachmentLoad::Clear => LoadOp::Clear(default()),
                    AttachmentLoad::Load => LoadOp::Load,
                },
                store: StoreOp::Store,
            },
        })],
        timestamp_writes,
        ..default()
    });
    if let Some([x, y, w, h]) = scissor {
        pass.set_scissor_rect(x, y, w, h);
    }
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, group, offsets);
    pass.draw(0..3, 0..1);
}

const MAX_PASS_TIMESTAMPS: u32 = 128;

enum TimerReadback {
    Idle,
    Submitted,
    Mapping(Arc<OnceLock<bool>>),
}

struct GpuPassTimerInner {
    state: TimerReadback,
    labels: Vec<&'static str>,
    stats: PassTimings,
    last_log: Instant,
}

/// Accumulate GPU timestamp intervals in doubles to keep sub-millisecond profiling data.
#[derive(Default)]
struct PassTimings {
    frames: u32,
    span_ms: f64,
    passes: BTreeMap<&'static str, (f64, u32)>,
}

impl PassTimings {
    fn record(&mut self, labels: &[&'static str], bytes: &[u8], period_ns: f64) {
        let ms_per_tick = period_ns / 1_000_000.0;
        let mut intervals: Vec<_> = labels
            .iter()
            .zip(bytes.as_chunks::<16>().0)
            .map(|(&label, pair)| {
                let begin = u64::from_le_bytes(*pair.first_chunk().unwrap());
                let end = u64::from_le_bytes(*pair.last_chunk().unwrap());
                (begin, end, label)
            })
            .collect();
        // Encoding order need not be GPU start order. On Metal the vertex and fragment stages can overlap.
        // Attribute overlap once, to the earlier pass. Only the elapsed span includes gaps between passes.
        intervals.sort_by_key(|p| p.0);
        let Some(&(first, _, _)) = intervals.first() else {
            return;
        };
        let mut last = first;
        for (begin, end, label) in intervals {
            let entry = self.passes.entry(label).or_default();
            entry.0 += end.saturating_sub(last.max(begin)) as f64 * ms_per_tick;
            entry.1 += 1;
            last = last.max(end);
        }
        self.span_ms += (last - first) as f64 * ms_per_tick;
        self.frames += 1;
    }

    fn summary(&self) -> String {
        let frames = f64::from(self.frames);
        let mut rows: Vec<_> = self
            .passes
            .iter()
            .map(|(label, &(ms, calls))| (label, ms, calls))
            .collect();
        rows.sort_by(|a, b| b.1.total_cmp(&a.1));
        let sum = self.passes.values().map(|(ms, _)| ms).sum::<f64>() / frames;
        let span = self.span_ms / frames;
        let mut line = format!(
            "PARAGON_GPU passes ({} frames, sum={sum:.2}ms, span={span:.2}ms)",
            self.frames
        );
        for (label, ms, calls) in rows {
            use std::fmt::Write;
            write!(
                line,
                " {label}={:.2}ms ({:.1}x)",
                ms / frames,
                f64::from(calls) / frames
            )
            .unwrap();
        }
        line
    }
}

/// Pass-boundary hardware GPU timer using `RenderPassDescriptor::timestamp_writes`
/// (`WgpuFeatures::TIMESTAMP_QUERY`, supported on Apple Silicon Metal via `AtStageBoundary` where
/// Bevy's encoder-level `RenderDiagnosticsPlugin` cannot record GPU timestamps).
///
/// Only created when `PARAGON_GPU` is set in the environment.
#[derive(Resource)]
pub(crate) struct GpuPassTimer {
    query_set: QuerySet,
    resolve_buf: Buffer,
    read_buf: Buffer,
    timestamp_period_ns: f64,
    inner: Mutex<GpuPassTimerInner>,
}

impl GpuPassTimer {
    /// Reserves a `(begin, end)` timestamp query pair and returns `RenderPassTimestampWrites`
    /// for a render pass, or `None` while the previous frame's readback is in flight or the query
    /// set is full.
    pub(crate) fn pass_writes(&self, label: &'static str) -> Option<RenderPassTimestampWrites<'_>> {
        let mut inner = self.inner.lock().expect("gpu pass timer lock");
        let begin = inner.query_count();
        if !matches!(inner.state, TimerReadback::Idle) || begin + 2 > MAX_PASS_TIMESTAMPS {
            return None;
        }
        inner.labels.push(label);
        Some(RenderPassTimestampWrites {
            query_set: &self.query_set,
            beginning_of_pass_write_index: Some(begin),
            end_of_pass_write_index: Some(begin + 1),
        })
    }
}

fn init_gpu_pass_timer(mut commands: Commands, device: Res<RenderDevice>, queue: Res<RenderQueue>) {
    if std::env::var_os("PARAGON_GPU").is_none() || !device.features().contains(WgpuFeatures::TIMESTAMP_QUERY) {
        return;
    }
    let wgpu = device.wgpu_device();
    let query_set = wgpu.create_query_set(&QuerySetDescriptor {
        label: Some("paragon_pass_timestamps"),
        ty: QueryType::Timestamp,
        count: MAX_PASS_TIMESTAMPS,
    });
    let byte_len = u64::from(MAX_PASS_TIMESTAMPS) * 8;
    let resolve_buf = device.create_buffer(&BufferDescriptor {
        label: Some("paragon_pass_timestamps_resolve"),
        size: byte_len,
        usage: BufferUsages::QUERY_RESOLVE | BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let read_buf = device.create_buffer(&BufferDescriptor {
        label: Some("paragon_pass_timestamps_read"),
        size: byte_len,
        usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let timestamp_period_ns = f64::from(queue.get_timestamp_period());
    commands.insert_resource(GpuPassTimer {
        query_set,
        resolve_buf,
        read_buf,
        timestamp_period_ns,
        inner: Mutex::new(GpuPassTimerInner {
            state: TimerReadback::Idle,
            labels: Vec::new(),
            stats: PassTimings::default(),
            last_log: Instant::now(),
        }),
    });
}

impl GpuPassTimerInner {
    // Every allocation reserves consecutive begin/end queries. Keep the labels until readback finishes.
    fn query_count(&self) -> u32 {
        self.labels.len() as u32 * 2
    }
}

fn poll_gpu_pass_timer(timer: Option<Res<GpuPassTimer>>, device: Res<RenderDevice>) {
    let Some(timer) = timer else {
        return;
    };
    let mut inner = timer.inner.lock().expect("gpu pass timer lock");
    match &inner.state {
        TimerReadback::Idle => {}
        TimerReadback::Submitted => {
            let ready = Arc::new(OnceLock::new());
            let flag = Arc::clone(&ready);
            let slice = timer.read_buf.slice(..u64::from(inner.query_count()) * 8);
            slice.map_async(MapMode::Read, move |res| {
                let _ = flag.set(res.is_ok());
            });
            let _ = device.wgpu_device().poll(wgpu::PollType::Poll);
            inner.state = TimerReadback::Mapping(ready);
        }
        TimerReadback::Mapping(ready) => {
            let _ = device.wgpu_device().poll(wgpu::PollType::Poll);
            let Some(&mapped) = ready.get() else { return };
            if mapped {
                let slice = timer.read_buf.slice(..u64::from(inner.query_count()) * 8);
                if let Ok(view) = slice.get_mapped_range() {
                    let GpuPassTimerInner { stats, labels, .. } = &mut *inner;
                    stats.record(labels, &view, timer.timestamp_period_ns);
                }
                timer.read_buf.unmap();
            }
            inner.labels.clear();
            inner.state = TimerReadback::Idle;
            if inner.last_log.elapsed() >= Duration::from_secs(1) && inner.stats.frames > 0 {
                info!("{}", inner.stats.summary());
                inner.stats = PassTimings::default();
                inner.last_log = Instant::now();
            }
        }
    }
}

fn resolve_gpu_pass_timer(
    _view: ViewQuery<(), With<GameFrameEffects>>,
    timer: Option<Res<GpuPassTimer>>,
    mut ctx: RenderContext,
) {
    let Some(timer) = timer else {
        return;
    };
    let mut inner = timer.inner.lock().expect("gpu pass timer lock");
    if !matches!(inner.state, TimerReadback::Idle) || inner.labels.is_empty() {
        return;
    }
    let count = inner.query_count();
    let encoder = ctx.command_encoder();
    encoder.resolve_query_set(&timer.query_set, 0..count, &timer.resolve_buf, 0);
    encoder.copy_buffer_to_buffer(&timer.resolve_buf, 0, &timer.read_buf, 0, u64::from(count) * 8);
    inner.state = TimerReadback::Submitted;
}

/// Per-frame shared command encoder for pre-render GPU compute dispatches and texture/buffer copies.
///
/// Systems in `RenderSystems::Queue` and `RenderSystems::PrepareResources` record into [`Self::encoder`];
/// [`flush_pre_render_encoder`] hands the finished encoder to Bevy's [`PendingCommandBuffers`] during
/// `RenderSystems::PrepareResourcesFlush` so all pre-render GPU work executes in Bevy's single frame
/// `queue.submit` ahead of the 3D render graph.
#[derive(Resource, Default)]
pub(crate) struct PreRenderEncoder(Option<CommandEncoder>);

impl PreRenderEncoder {
    /// Returns the shared pre-render command encoder for this frame, creating it on first use.
    pub(crate) fn encoder(&mut self, device: &RenderDevice) -> &mut CommandEncoder {
        self.0.get_or_insert_with(|| {
            device.create_command_encoder(&CommandEncoderDescriptor {
                label: Some("paragon pre-render work"),
            })
        })
    }
}

fn flush_pre_render_encoder(mut pre_render: ResMut<PreRenderEncoder>, mut pending: ResMut<PendingCommandBuffers>) {
    if let Some(encoder) = pre_render.0.take() {
        pending.push_encoder(encoder, "paragon pre-render work");
    }
}

pub(super) fn register(app: &mut App) {
    let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    render_app
        .init_gpu_resource::<PreRenderEncoder>()
        .add_systems(RenderStartup, init_gpu_pass_timer)
        .add_systems(
            Render,
            (
                poll_gpu_pass_timer.in_set(RenderSystems::Prepare),
                flush_pre_render_encoder.in_set(RenderSystems::PrepareResourcesFlush),
            ),
        )
        .add_systems(Core3d, resolve_gpu_pass_timer.after(Core3dSystems::PostProcess));
}

/// Fixed-capacity cache of [`BindGroup`]s keyed by resource identity (e.g. `(TextureViewId, BufferId)`).
///
/// Two slots by default so post-processing passes alternating across Bevy's two ping-pong `ViewTarget`
/// textures stay 100% resident with zero per-frame allocations. Call [`Self::clear`] when a pass releases
/// its scratch/depth targets so cached bind groups do not pin stale views.
pub(crate) struct CachedBindGroup<K, const N: usize = 2> {
    slots: [Option<(K, BindGroup)>; N],
    next: usize,
}

impl<K, const N: usize> Default for CachedBindGroup<K, N> {
    fn default() -> Self {
        Self {
            slots: std::array::from_fn(|_| None),
            next: 0,
        }
    }
}

impl<K: PartialEq, const N: usize> CachedBindGroup<K, N> {
    pub(crate) fn get(&self, key: &K) -> Option<&BindGroup> {
        self.slots
            .iter()
            .find_map(|slot| slot.as_ref().filter(|(k, _)| k == key).map(|(_, group)| group))
    }

    pub(crate) fn get_or_create(&mut self, key: K, create: impl FnOnce() -> BindGroup) -> &BindGroup {
        if let Some(index) = self
            .slots
            .iter()
            .position(|slot| slot.as_ref().is_some_and(|(k, _)| *k == key))
        {
            if self.next == index {
                self.next = (index + 1) % N;
            }
            return &self.slots[index].as_ref().unwrap().1;
        }
        let slot = self.next % N;
        self.next = (slot + 1) % N;
        let group = create();
        self.slots[slot] = Some((key, group));
        &self.slots[slot].as_ref().unwrap().1
    }

    pub(crate) fn clear(&mut self) {
        for slot in &mut self.slots {
            *slot = None;
        }
        self.next = 0;
    }
}

#[test]
fn fullscreen_descriptors_preserve_color_and_msaa_state() {
    let hdr = TextureFormat::Rgba16Float;
    let composite = additive_rgb_target(hdr);
    let fade = ColorTargetState {
        format: hdr,
        blend: Some(BlendState::ALPHA_BLENDING),
        write_mask: ColorWrites::ALL,
    };
    for (entry, flag, target) in [
        ("gtao_trace", "GTAO_MSAA", hdr.into()),
        ("sun_shafts_march", "SUN_SHAFTS_MSAA", TextureFormat::R16Float.into()),
        ("sun_shafts_composite", "SUN_SHAFTS_MSAA", composite.clone()),
        ("sun_glare_visibility", "SUN_GLARE_MSAA", TextureFormat::R16Float.into()),
        ("sun_glare_composite", "SUN_GLARE_MSAA", composite),
        ("color_fade", "DAO_DOF_MSAA", fade),
    ] {
        for msaa in [false, true] {
            let defs = vec![ShaderDefVal::Bool(flag.into(), msaa)];
            let descriptor = fullscreen_pipeline(
                "pass".into(),
                &default(),
                &default(),
                &default(),
                entry,
                defs.clone(),
                target.clone(),
            );
            let fragment = descriptor.fragment.unwrap();
            assert_eq!(fragment.entry_point.as_deref(), Some(entry));
            assert_eq!(fragment.shader_defs, defs);
            assert_eq!(fragment.targets, [Some(target.clone())]);
        }
    }
    for format in [hdr, TextureFormat::R16Float] {
        assert_eq!(
            ColorTargetState::from(format),
            ColorTargetState {
                format,
                blend: None,
                write_mask: ColorWrites::ALL
            }
        );
    }
}

#[test]
fn gpu_pass_sum_counts_overlap_once_and_excludes_gaps() {
    let mut stats = PassTimings::default();
    let ticks = [15_u64, 25, 10, 20, 30, 34];
    let bytes: Vec<_> = ticks.into_iter().flat_map(u64::to_le_bytes).collect();
    stats.record(&["a", "b", "a"], &bytes, 1_000_000.0);
    stats.record(&["b"], &bytes[..16], 1_000_000.0);
    assert_eq!(stats.passes["a"], (9.0, 2));
    assert_eq!(stats.passes["b"], (20.0, 2));
    assert_eq!(
        stats.summary(),
        "PARAGON_GPU passes (2 frames, sum=14.50ms, span=17.00ms) b=10.00ms (1.0x) a=4.50ms (1.0x)"
    );
}

#[test]
fn cached_bind_group_keeps_just_hit_slot_on_subsequent_miss_and_supports_lookup() {
    let Some(gpu) = crate::render::test_gpu::resources() else {
        return;
    };
    let device = gpu.0;
    let layout = device.create_bind_group_layout("empty", &[]);
    let mut cache: CachedBindGroup<u32, 2> = CachedBindGroup::default();
    let mut created = 0usize;
    let fetch = |cache: &mut CachedBindGroup<u32, 2>, created: &mut usize, key: u32| {
        cache
            .get_or_create(key, || {
                *created += 1;
                device.create_bind_group("cached", &layout, &[])
            })
            .id()
    };

    let id_a = fetch(&mut cache, &mut created, 1);
    let id_b = fetch(&mut cache, &mut created, 2);
    assert_eq!(created, 2);
    assert_eq!(cache.get(&1).map(BindGroup::id), Some(id_a));
    assert_eq!(cache.get(&2).map(BindGroup::id), Some(id_b));

    // Hitting slot 0 (`1`) then missing with `3` evicts slot 1 (`2`), keeping both `1` and `3` resident.
    assert_eq!(fetch(&mut cache, &mut created, 1), id_a);
    let id_c = fetch(&mut cache, &mut created, 3);
    assert_eq!(created, 3);
    assert_eq!(cache.get(&1).map(BindGroup::id), Some(id_a));
    assert_eq!(cache.get(&3).map(BindGroup::id), Some(id_c));
    assert!(cache.get(&2).is_none());

    cache.clear();
    assert!(cache.get(&1).is_none());
    assert!(cache.get(&3).is_none());
}
