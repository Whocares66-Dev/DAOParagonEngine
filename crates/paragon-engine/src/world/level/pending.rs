//! World-level non-blocking queue for background texture decodes, face bakes, reflection cubes,
//! and animation clip builds spawned on [`crate::world::pool`].
//!
//! Instead of blocking the main thread in `Loader::drop` or `Drawing::drop`, spawned tasks are
//! parked here and polled non-blockingly each `Update` frame while the
//! loading screen (or gameplay) keeps animating at full frame rate.

use crate::world::level::pictures::{Pending, PictureStats, put_pictures};
use crate::world::pool::{Poll, Waiting};
use bevy::prelude::*;
use std::collections::HashSet;
use std::time::{Duration, Instant};

/// Per-frame limits for draining completed background assets during live gameplay so streaming
/// textures and clips never cause a single-frame upload hitch or `wgpu` staging-memory spike.
const POLL_BUDGET: Duration = Duration::from_millis(5);
const POLL_MAX_IMAGES_PER_FRAME: usize = 48;
const POLL_MAX_IMAGE_BYTES_PER_FRAME: usize = 16 * 1024 * 1024;
const POLL_MAX_CLIPS_PER_FRAME: usize = 96;

/// Higher per-frame limits while an opaque loading screen covers the 3D scene (`LoadScreen::loading_in_progress`),
/// keeping the 30 Hz loading spinner smooth while bounding simultaneous `wgpu::Queue::write_texture` staging buffers
/// (`#657`, `#658`).
const LOAD_POLL_BUDGET: Duration = Duration::from_millis(16);
const LOAD_POLL_MAX_IMAGES_PER_FRAME: usize = 256;
const LOAD_POLL_MAX_IMAGE_BYTES_PER_FRAME: usize = 32 * 1024 * 1024;
const LOAD_POLL_MAX_CLIPS_PER_FRAME: usize = 512;

#[derive(Clone, Copy, Debug)]
pub(crate) struct PollLimits {
    pub(crate) budget: Duration,
    pub(crate) max_images: usize,
    pub(crate) max_image_bytes: usize,
    pub(crate) max_clips: usize,
}

impl PollLimits {
    const GAMEPLAY: Self = Self {
        budget: POLL_BUDGET,
        max_images: POLL_MAX_IMAGES_PER_FRAME,
        max_image_bytes: POLL_MAX_IMAGE_BYTES_PER_FRAME,
        max_clips: POLL_MAX_CLIPS_PER_FRAME,
    };

    fn for_load(delta: Duration) -> Self {
        Self {
            budget: (delta / 4).clamp(LOAD_POLL_BUDGET, Duration::from_millis(40)),
            max_images: LOAD_POLL_MAX_IMAGES_PER_FRAME,
            max_image_bytes: LOAD_POLL_MAX_IMAGE_BYTES_PER_FRAME,
            max_clips: LOAD_POLL_MAX_CLIPS_PER_FRAME,
        }
    }
}

/// Frames to yield on a loading screen after `despawn_level` (`advance_generation`) before inserting
/// incoming textures into `Assets<Image>`. Background threads keep decoding on the CPU at full speed
/// while Bevy's render world processes `AssetEvent::Removed` and `wgpu` retires outgoing GPU memory
/// so outgoing and incoming areas do not overlap in VRAM (`#657`).
const TEARDOWN_COOLDOWN_FRAMES: u8 = 2;

/// In-flight background asset builds owned by the world across frames.
#[derive(Resource, Default)]
pub(crate) struct PendingAssets {
    pictures: Vec<Pending>,
    clips: Vec<(Handle<AnimationClip>, Waiting<AnimationClip>)>,
    teardown_cooldown: u8,
}

impl PendingAssets {
    /// Enqueue background texture/bake/cube tasks.
    pub(super) fn push_pictures(&mut self, items: impl IntoIterator<Item = Pending>) {
        self.pictures.extend(items);
    }

    /// Enqueue background animation clip builds.
    pub(super) fn push_clips(
        &mut self,
        items: impl IntoIterator<Item = (Handle<AnimationClip>, Waiting<AnimationClip>)>,
    ) {
        self.clips.extend(items);
    }

    /// Drop all pending handles when the level is torn down and arm a brief loading-screen cooldown
    /// so outgoing GPU textures can be freed before incoming uploads start.
    pub(crate) fn advance_generation(&mut self) {
        self.pictures.clear();
        self.clips.clear();
        self.teardown_cooldown = TEARDOWN_COOLDOWN_FRAMES;
    }

    /// Consumes one teardown cooldown frame during a loading screen, returning `true` while uploads
    /// should still yield so the render world can finish retiring outgoing area textures.
    fn take_teardown_cooldown(&mut self, loading_in_progress: bool) -> bool {
        if !loading_in_progress {
            self.teardown_cooldown = 0;
            return false;
        }
        if self.teardown_cooldown > 0 {
            self.teardown_cooldown -= 1;
            true
        } else {
            false
        }
    }

    /// True when no textures, bakes, cubes, or animation clips are still pending.
    pub(crate) fn is_empty(&self) -> bool {
        self.remaining() == 0
    }

    pub(crate) fn remaining(&self) -> usize {
        self.pictures.len() + self.clips.len()
    }

    /// The pictures still to come that fill any of `wanted`'s images (a portrait's figure's textures).
    pub(crate) fn pictures_for(&self, wanted: &HashSet<AssetId<Image>>) -> usize {
        if wanted.is_empty() {
            return 0;
        }
        self.pictures
            .iter()
            .filter(|pending| pending.handles.iter().any(|handle| wanted.contains(&handle.id())))
            .count()
    }

    #[cfg(test)]
    pub(crate) fn push_test_pending(&mut self) {
        self.push_test_pending_for(Vec::new());
    }

    /// A picture still to come for `handles`.
    #[cfg(test)]
    pub(crate) fn push_test_pending_for(&mut self, handles: Vec<Handle<Image>>) {
        self.push_pictures([Pending {
            handles,
            cache_key: None,
            task: crate::world::level::pictures::Work::Done(Ok(Vec::new())),
        }]);
    }

    /// Drain completed background tasks into Bevy's asset stores without blocking, bounded by a
    /// per-frame time/item budget (always guaranteeing at least one ready item drains per frame).
    /// Returns total image bytes inserted into `Assets<Image>` this frame.
    pub(crate) fn poll(
        &mut self,
        images: &mut Assets<Image>,
        picture_stats: &mut PictureStats,
        clips: &mut Assets<AnimationClip>,
        limits: PollLimits,
    ) -> usize {
        let started = Instant::now();
        let mut drained_images = 0usize;
        let mut drained_image_bytes = 0usize;
        let mut i = 0;
        while i < self.pictures.len() {
            if drained_images >= limits.max_images
                || (drained_images > 0
                    && (drained_image_bytes >= limits.max_image_bytes || started.elapsed() >= limits.budget))
            {
                break;
            }
            if let Some(made) = self.pictures[i].task.try_take() {
                let pending = self.pictures.swap_remove(i);
                let bytes = put_pictures(images, picture_stats, &pending.handles, pending.cache_key, made);
                drained_image_bytes = drained_image_bytes.saturating_add(bytes);
                drained_images += 1;
            } else {
                i += 1;
            }
        }

        let mut drained_clips = 0usize;
        let mut j = 0;
        while j < self.clips.len() {
            if drained_clips >= limits.max_clips
                || ((drained_images > 0 || drained_clips > 0) && started.elapsed() >= limits.budget)
            {
                break;
            }
            match self.clips[j].1.try_take() {
                Poll::Ready(clip) => {
                    let (handle, _) = self.clips.swap_remove(j);
                    let _ = clips.insert(handle.id(), clip);
                    drained_clips += 1;
                }
                Poll::Disconnected => {
                    let _ = self.clips.swap_remove(j);
                    warn!("a clip was not made");
                }
                Poll::Pending => {
                    j += 1;
                }
            }
        }
        drained_image_bytes
    }
}

/// Trigger a live VRAM-pressure check after every `64 MiB` of newly drained texture data so
/// heavy load screens cannot outpace eviction while idle/light frames do zero driver queries.
const VRAM_PRESSURE_CHECK_BYTES: usize = 64 * 1024 * 1024;

/// Non-blockingly drains completed pool textures and animation clips into Bevy assets every frame,
/// including while an [`crate::world::transition::ActiveLoad`] or loading screen is active.
#[allow(clippy::too_many_arguments)]
pub(crate) fn poll_pending_assets(
    mut pending: ResMut<PendingAssets>,
    time: Res<Time<Real>>,
    screen: Option<Res<crate::ui::loadscreen::LoadScreen>>,
    mut images: Option<ResMut<Assets<Image>>>,
    mut picture_stats: Option<ResMut<PictureStats>>,
    mut clips: Option<ResMut<Assets<AnimationClip>>>,
    render_device: Option<Res<bevy::render::renderer::RenderDevice>>,
    render_adapter: Option<Res<bevy::render::renderer::RenderAdapter>>,
    mut bytes_since_pressure_check: Local<usize>,
) {
    let loading = screen.is_some_and(|s| s.loading_in_progress());
    if pending.take_teardown_cooldown(loading) {
        return;
    }
    if pending.is_empty() {
        return;
    }
    let (Some(images), Some(picture_stats), Some(clips)) = (
        images.as_deref_mut(),
        picture_stats.as_deref_mut(),
        clips.as_deref_mut(),
    ) else {
        return;
    };
    // Behind an active loading cover, drain ready textures and clips aggressively so large areas do not
    // artificially trickle 48 images per frame across dozens of VSync intervals while still keeping `load_town`
    // responsive; during live gameplay, keep the tight 5 ms / 48-image cap to prevent streaming hitches.
    let limits = if loading {
        PollLimits::for_load(time.delta())
    } else {
        PollLimits::GAMEPLAY
    };
    let drained_bytes = pending.poll(images, picture_stats, clips, limits);
    if picture_stats.cache_usage().0 == 0 {
        *bytes_since_pressure_check = 0;
    } else if drained_bytes > 0 {
        *bytes_since_pressure_check = bytes_since_pressure_check.saturating_add(drained_bytes);
        if *bytes_since_pressure_check >= VRAM_PRESSURE_CHECK_BYTES {
            *bytes_since_pressure_check = 0;
            picture_stats.evict_under_pressure(render_device.as_deref(), render_adapter.as_deref());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::level::pictures::Work;

    #[test]
    fn poll_drains_ready_assets_non_blockingly_and_discards_stale_generations() {
        let mut images = Assets::<Image>::default();
        let mut stats = PictureStats::default();
        let mut clips = Assets::<AnimationClip>::default();
        let mut pending = PendingAssets::default();

        let img_handle = images.reserve_handle();
        let clip_handle = clips.reserve_handle();

        pending.push_pictures([Pending {
            handles: vec![img_handle.clone()],
            cache_key: None,
            task: Work::Done(Ok(vec![Image::default()])),
        }]);
        let waiting_clip = crate::world::pool::spawn(AnimationClip::default);
        pending.push_clips([(clip_handle.clone(), waiting_clip)]);

        // Poll until the trivial pool clip finishes (usually within <1 ms).
        for _ in 0..200 {
            pending.poll(&mut images, &mut stats, &mut clips, PollLimits::GAMEPLAY);
            if pending.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(pending.is_empty());
        assert!(images.get(&img_handle).is_some());
        assert!(clips.get(&clip_handle).is_some());

        // Advance generation while work is queued -> stale work is discarded cleanly.
        let stale_handle = images.reserve_handle();
        pending.push_pictures([Pending {
            handles: vec![stale_handle.clone()],
            cache_key: None,
            task: Work::Done(Ok(vec![Image::default()])),
        }]);
        let stale_clip = clips.reserve_handle();
        pending.push_clips([(stale_clip.clone(), crate::world::pool::spawn(AnimationClip::default))]);
        pending.advance_generation();
        assert!(pending.is_empty());
        pending.poll(&mut images, &mut stats, &mut clips, PollLimits::GAMEPLAY);
        assert!(images.get(&stale_handle).is_none());
        assert!(clips.get(&stale_clip).is_none());
    }

    #[test]
    fn poll_caps_image_upload_bytes_per_frame_while_guaranteeing_progress() {
        use bevy::asset::RenderAssetUsages;
        use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

        let make_image = |side: u32| {
            Image::new(
                Extent3d {
                    width: side,
                    height: side,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                vec![0u8; (side * side * 4) as usize],
                TextureFormat::Rgba8Unorm,
                RenderAssetUsages::RENDER_WORLD,
            )
        };

        let mut images = Assets::<Image>::default();
        let mut stats = PictureStats::default();
        let mut clips = Assets::<AnimationClip>::default();
        let mut pending = PendingAssets::default();

        // Three 512x512 RGBA8 images (1 MiB each) under a 1.5 MiB per-frame cap:
        // frame 1 drains 2 (2 MiB >= 1.5 MiB cap), deferring the 3rd to frame 2.
        let handles: Vec<_> = (0..3)
            .map(|_| {
                let handle = images.reserve_handle();
                pending.push_pictures([Pending {
                    handles: vec![handle.clone()],
                    cache_key: None,
                    task: Work::Done(Ok(vec![make_image(512)])),
                }]);
                handle
            })
            .collect();

        let limits = PollLimits {
            budget: Duration::from_secs(5),
            max_images: 100,
            max_image_bytes: 1536 * 1024,
            max_clips: 100,
        };
        pending.poll(&mut images, &mut stats, &mut clips, limits);
        assert_eq!(
            pending.remaining(),
            1,
            "byte cap must defer remaining images to next frame"
        );

        pending.poll(&mut images, &mut stats, &mut clips, limits);
        assert!(pending.is_empty());
        assert!(handles.iter().all(|h| images.get(h).is_some()));

        // A single image larger than `max_image_bytes` must still drain (never livelock).
        let huge = images.reserve_handle();
        pending.push_pictures([Pending {
            handles: vec![huge.clone()],
            cache_key: None,
            task: Work::Done(Ok(vec![make_image(1024)])),
        }]);
        pending.poll(&mut images, &mut stats, &mut clips, limits);
        assert!(pending.is_empty());
        assert!(images.get(&huge).is_some());
    }

    #[test]
    fn advance_generation_arms_loading_screen_teardown_cooldown_only() {
        let mut pending = PendingAssets::default();
        assert!(!pending.take_teardown_cooldown(true));

        pending.advance_generation();
        assert!(pending.take_teardown_cooldown(true));
        assert!(pending.take_teardown_cooldown(true));
        assert!(!pending.take_teardown_cooldown(true));

        // Outside a loading screen, cooldown clears immediately without delaying streaming.
        pending.advance_generation();
        assert!(!pending.take_teardown_cooldown(false));
        assert!(!pending.take_teardown_cooldown(true));
    }
}
