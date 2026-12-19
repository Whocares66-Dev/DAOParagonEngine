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
/// textures and clips never cause a single-frame upload hitch.
const POLL_BUDGET: Duration = Duration::from_millis(5);
const POLL_MAX_IMAGES_PER_FRAME: usize = 48;
const POLL_MAX_CLIPS_PER_FRAME: usize = 96;

/// Higher per-frame limits while an opaque loading screen covers the 3D scene (`LoadScreen::loading_in_progress`),
/// keeping the 30 Hz loading spinner smooth while draining ready assets without artificial frame throttling.
const LOAD_POLL_BUDGET: Duration = Duration::from_millis(16);
const LOAD_POLL_MAX_IMAGES_PER_FRAME: usize = 256;
const LOAD_POLL_MAX_CLIPS_PER_FRAME: usize = 512;

#[derive(Clone, Copy, Debug)]
pub(crate) struct PollLimits {
    pub(crate) budget: Duration,
    pub(crate) max_images: usize,
    pub(crate) max_clips: usize,
}

impl PollLimits {
    const GAMEPLAY: Self = Self {
        budget: POLL_BUDGET,
        max_images: POLL_MAX_IMAGES_PER_FRAME,
        max_clips: POLL_MAX_CLIPS_PER_FRAME,
    };

    fn for_load(delta: Duration) -> Self {
        Self {
            budget: (delta / 4).clamp(LOAD_POLL_BUDGET, Duration::from_millis(40)),
            max_images: LOAD_POLL_MAX_IMAGES_PER_FRAME,
            max_clips: LOAD_POLL_MAX_CLIPS_PER_FRAME,
        }
    }
}

/// In-flight background asset builds owned by the world across frames.
#[derive(Resource, Default)]
pub(crate) struct PendingAssets {
    pictures: Vec<Pending>,
    clips: Vec<(Handle<AnimationClip>, Waiting<AnimationClip>)>,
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

    /// Drop all pending handles when the level is torn down.
    pub(crate) fn advance_generation(&mut self) {
        self.pictures.clear();
        self.clips.clear();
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
    pub(crate) fn poll(
        &mut self,
        images: &mut Assets<Image>,
        picture_stats: &mut PictureStats,
        clips: &mut Assets<AnimationClip>,
        limits: PollLimits,
    ) {
        let started = Instant::now();
        let mut drained_images = 0usize;
        let mut i = 0;
        while i < self.pictures.len() {
            if drained_images >= limits.max_images || (drained_images > 0 && started.elapsed() >= limits.budget) {
                break;
            }
            if let Some(made) = self.pictures[i].task.try_take() {
                let pending = self.pictures.swap_remove(i);
                put_pictures(images, picture_stats, &pending.handles, pending.cache_key, made);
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
    }
}

/// Non-blockingly drains completed pool textures and animation clips into Bevy assets every frame,
/// including while an [`crate::world::transition::ActiveLoad`] or loading screen is active.
pub(crate) fn poll_pending_assets(
    mut pending: ResMut<PendingAssets>,
    time: Res<Time<Real>>,
    screen: Option<Res<crate::ui::loadscreen::LoadScreen>>,
    mut images: Option<ResMut<Assets<Image>>>,
    mut picture_stats: Option<ResMut<PictureStats>>,
    mut clips: Option<ResMut<Assets<AnimationClip>>>,
) {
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
    let limits = if screen.is_some_and(|s| s.loading_in_progress()) {
        PollLimits::for_load(time.delta())
    } else {
        PollLimits::GAMEPLAY
    };
    pending.poll(images, picture_stats, clips, limits);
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
}
