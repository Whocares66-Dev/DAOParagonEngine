//! Shared GPU batching primitives for the render world:
//! - [`PreRenderEncoder`]: coalesces pre-render compute passes and texture/buffer copies (`cloth`, `vfx`,
//!   `paperdoll`, front-end GUI) into a single [`CommandEncoder`] pushed to Bevy's [`PendingCommandBuffers`]
//!   instead of issuing standalone `queue.submit` calls in `RenderSystems::Queue` / `PrepareResources`.
//! - [`CachedBindGroup`]: small fixed-slot cache eliminating per-frame `device.create_bind_group` churn
//!   in post-processing and occlusion passes while supporting ping-pong [`ViewTarget`] textures.

use bevy::prelude::*;
use bevy::render::render_resource::{BindGroup, CommandEncoder, CommandEncoderDescriptor};
use bevy::render::renderer::{PendingCommandBuffers, RenderDevice};
use bevy::render::{GpuResourceAppExt, Render, RenderApp, RenderSystems};

/// Camera origin and size in normalized coordinates of a full-target post-process texture.
pub(super) fn viewport_uv(viewport: UVec4, target: bevy::render::render_resource::Extent3d) -> Vec4 {
    let width = target.width.max(1) as f32;
    let height = target.height.max(1) as f32;
    viewport.as_vec4() / Vec4::new(width, height, width, height)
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
    render_app.init_gpu_resource::<PreRenderEncoder>().add_systems(
        Render,
        flush_pre_render_encoder.in_set(RenderSystems::PrepareResourcesFlush),
    );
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
