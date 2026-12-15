//! Shared GPU batching primitives for the render world:
//! - [`PreRenderEncoder`]: coalesces pre-render compute passes and texture/buffer copies (`cloth`, `vfx`,
//!   `paperdoll`, front-end GUI) into a single [`CommandEncoder`] pushed to Bevy's [`PendingCommandBuffers`]
//!   instead of issuing standalone `queue.submit` calls in `RenderSystems::Queue` / `PrepareResources`.
//! - [`CachedBindGroup`]: small fixed-slot cache eliminating per-frame `device.create_bind_group` churn
//!   in post-processing and occlusion passes while supporting ping-pong [`ViewTarget`] textures.

use crate::render::frame::GameFrameEffects;
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::prelude::*;
use bevy::render::render_resource::{
    BindGroup, BindGroupLayoutDescriptor, Buffer, BufferDescriptor, BufferUsages, ColorTargetState, CommandEncoder,
    CommandEncoderDescriptor, FragmentState, LoadOp, MapMode, Operations, RenderPassColorAttachment,
    RenderPassDescriptor, RenderPipeline, RenderPipelineDescriptor, StoreOp, TextureView, VertexState, WgpuFeatures,
};
use bevy::render::renderer::{PendingCommandBuffers, RenderContext, RenderDevice, RenderQueue, ViewQuery};
use bevy::render::{GpuResourceAppExt, Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::{Shader, ShaderDefVal};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use wgpu::{QuerySet, QuerySetDescriptor, QueryType, RenderPassTimestampWrites};

/// Camera origin and size in normalized coordinates of a full-target post-process texture.
pub(super) fn viewport_uv(viewport: UVec4, target: bevy::render::render_resource::Extent3d) -> Vec4 {
    let width = target.width.max(1) as f32;
    let height = target.height.max(1) as f32;
    viewport.as_vec4() / Vec4::new(width, height, width, height)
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
    draw_fullscreen_timed(encoder, label, destination, load, pipeline, group, offsets, None);
}

/// Record a fullscreen triangle with optional hardware pass-boundary GPU timestamps.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_fullscreen_timed(
    encoder: &mut CommandEncoder,
    label: &str,
    destination: &TextureView,
    load: AttachmentLoad,
    pipeline: &RenderPipeline,
    group: &BindGroup,
    offsets: &[u32],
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
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, group, offsets);
    pass.draw(0..3, 0..1);
}

const MAX_PASS_TIMESTAMPS: u32 = 128;

enum TimerReadback {
    Idle,
    Submitted {
        count: u32,
        spans: Vec<(&'static str, u32, u32)>,
    },
    Mapping {
        count: u32,
        spans: Vec<(&'static str, u32, u32)>,
        ready: Arc<AtomicBool>,
    },
}

struct GpuPassTimerInner {
    state: TimerReadback,
    next_idx: u32,
    spans: Vec<(&'static str, u32, u32)>,
    frames: u32,
    accum: BTreeMap<&'static str, (f64, u32)>,
    last_log: Instant,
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
    /// Reserves a `(begin, end)` timestamp query pair for a render pass, returning `None` while
    /// the previous frame's readback is in flight or the query set is full.
    pub(crate) fn allocate(&self, label: &'static str) -> Option<(u32, u32)> {
        let mut inner = self.inner.lock().expect("gpu pass timer lock");
        if !matches!(inner.state, TimerReadback::Idle) || inner.next_idx + 2 > MAX_PASS_TIMESTAMPS {
            return None;
        }
        let begin = inner.next_idx;
        let end = begin + 1;
        inner.next_idx += 2;
        inner.spans.push((label, begin, end));
        Some((begin, end))
    }

    /// Builds a `RenderPassTimestampWrites` referencing a slot reserved by [`Self::allocate`].
    pub(crate) fn writes(&self, slot: (u32, u32)) -> RenderPassTimestampWrites<'_> {
        RenderPassTimestampWrites {
            query_set: &self.query_set,
            beginning_of_pass_write_index: Some(slot.0),
            end_of_pass_write_index: Some(slot.1),
        }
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
            next_idx: 0,
            spans: Vec::new(),
            frames: 0,
            accum: BTreeMap::new(),
            last_log: Instant::now(),
        }),
    });
}

fn poll_gpu_pass_timer(timer: Option<Res<GpuPassTimer>>, device: Res<RenderDevice>) {
    let Some(timer) = timer else {
        return;
    };
    let mut inner = timer.inner.lock().expect("gpu pass timer lock");
    match std::mem::replace(&mut inner.state, TimerReadback::Idle) {
        TimerReadback::Idle => {}
        TimerReadback::Submitted { count, spans } => {
            let ready = Arc::new(AtomicBool::new(false));
            let flag = Arc::clone(&ready);
            let slice = timer.read_buf.slice(..u64::from(count) * 8);
            slice.map_async(MapMode::Read, move |res| {
                if res.is_ok() {
                    flag.store(true, Ordering::Release);
                }
            });
            let _ = device.wgpu_device().poll(wgpu::PollType::Poll);
            inner.state = TimerReadback::Mapping { count, spans, ready };
        }
        TimerReadback::Mapping { count, spans, ready } => {
            let _ = device.wgpu_device().poll(wgpu::PollType::Poll);
            if !ready.load(Ordering::Acquire) {
                inner.state = TimerReadback::Mapping { count, spans, ready };
                return;
            }
            if let Ok(view) = timer.read_buf.slice(..u64::from(count) * 8).get_mapped_range() {
                let ticks: Vec<u64> = view.as_chunks::<8>().0.iter().map(|&b| u64::from_le_bytes(b)).collect();
                let mut prev_end: Option<u64> = None;
                let mut first_begin: Option<u64> = None;
                let mut last_end: u64 = 0;
                for (label, begin, end) in spans {
                    if let (Some(&t0), Some(&t1)) = (ticks.get(begin as usize), ticks.get(end as usize)) {
                        first_begin = Some(first_begin.map_or(t0, |fb| fb.min(t0)));
                        last_end = last_end.max(t1);
                        // On Apple Silicon TBDR, `begin` is vertex-stage start and `end` is fragment-stage end,
                        // so `t1 - t0` overlaps across passes. Measuring `t1 - max(prev_end, t0)` gives true
                        // non-overlapping GPU completion time per pass whose sum matches total GPU wall time.
                        let start = prev_end.map_or(t0, |pe| pe.max(t0));
                        let ms = (t1.saturating_sub(start) as f64) * timer.timestamp_period_ns / 1_000_000.0;
                        prev_end = Some(prev_end.map_or(t1, |pe| pe.max(t1)));
                        let entry = inner.accum.entry(label).or_insert((0.0, 0));
                        entry.0 += ms;
                        entry.1 += 1;
                    }
                }
                if let Some(fb) = first_begin {
                    let span_ms = (last_end.saturating_sub(fb) as f64) * timer.timestamp_period_ns / 1_000_000.0;
                    let entry = inner.accum.entry("_total_span").or_insert((0.0, 0));
                    entry.0 += span_ms;
                    entry.1 += 1;
                }
            }
            timer.read_buf.unmap();
            inner.frames += 1;
            inner.next_idx = 0;
            if inner.last_log.elapsed() >= Duration::from_secs(1) && inner.frames > 0 {
                let frames = f64::from(inner.frames);
                let mut rows: Vec<(&'static str, f64, f64)> = inner
                    .accum
                    .iter()
                    .map(|(&label, &(ms, calls))| (label, ms / frames, f64::from(calls) / frames))
                    .collect();
                rows.sort_by(|a, b| b.1.total_cmp(&a.1));
                let total: f64 = rows.iter().map(|r| r.1).sum();
                let summary: Vec<String> = rows
                    .iter()
                    .map(|(l, ms, calls)| format!("{l}={ms:.2}ms ({calls:.1}x)"))
                    .collect();
                info!(
                    "PARAGON_GPU metal passes ({} frames, sum={total:.2}ms): {}",
                    inner.frames,
                    summary.join(", ")
                );
                inner.accum.clear();
                inner.frames = 0;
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
    if !matches!(inner.state, TimerReadback::Idle) || inner.next_idx == 0 {
        return;
    }
    let count = inner.next_idx;
    let spans = std::mem::take(&mut inner.spans);
    let encoder = ctx.command_encoder();
    encoder.resolve_query_set(&timer.query_set, 0..count, &timer.resolve_buf, 0);
    encoder.copy_buffer_to_buffer(&timer.resolve_buf, 0, &timer.read_buf, 0, u64::from(count) * 8);
    inner.state = TimerReadback::Submitted { count, spans };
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
    pub(crate) fn get_or_create(&mut self, key: K, create: impl FnOnce() -> BindGroup) -> &BindGroup {
        if let Some(index) = self
            .slots
            .iter()
            .position(|slot| slot.as_ref().is_some_and(|(k, _)| *k == key))
        {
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
    use bevy::render::render_resource::{
        BlendComponent, BlendFactor, BlendOperation, BlendState, ColorWrites, TextureFormat,
    };
    let additive = BlendState {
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
    let hdr = TextureFormat::Rgba16Float;
    let composite = ColorTargetState {
        format: hdr,
        blend: Some(additive),
        write_mask: ColorWrites::COLOR,
    };
    let fade = ColorTargetState {
        format: hdr,
        blend: Some(BlendState::ALPHA_BLENDING),
        write_mask: ColorWrites::ALL,
    };
    for (entry, flag, target) in [
        ("gtao_trace", "GTAO_MSAA", hdr.into()),
        ("sun_shafts_march", "SUN_SHAFTS_MSAA", TextureFormat::R16Float.into()),
        ("sun_shafts_composite", "SUN_SHAFTS_MSAA", composite),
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
