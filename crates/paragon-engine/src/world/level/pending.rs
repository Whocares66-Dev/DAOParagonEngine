//! World-level non-blocking queue for background texture decodes, face bakes, reflection cubes,
//! and animation clip builds spawned on [`crate::world::pool`].
//!
//! Instead of blocking the main thread in `Loader::drop` or `Drawing::drop`, spawned tasks are
//! parked here with a generation tag and polled non-blockingly each `Update` frame while the
//! loading screen (or gameplay) keeps animating at full frame rate.

use crate::world::level::pictures::{Pending, PictureStats, put_pictures};
use crate::world::pool::{Poll, Waiting};
use bevy::prelude::*;
use std::time::{Duration, Instant};

/// Per-frame wall-clock budget for draining completed background assets into Bevy asset stores so a
/// cold level load's burst of 1,000+ decoded textures/clips spreads smoothly across frames while
/// `load_town` animates at 60 FPS instead of causing a single-frame GPU upload hitch.
const POLL_BUDGET: Duration = Duration::from_millis(5);
const POLL_MAX_IMAGES_PER_FRAME: usize = 48;
const POLL_MAX_CLIPS_PER_FRAME: usize = 96;

/// In-flight background asset builds owned by the world across frames.
#[derive(Resource, Default)]
pub(crate) struct PendingAssets {
    generation: u64,
    pictures: Vec<(u64, Pending)>,
    clips: Vec<(u64, Handle<AnimationClip>, Waiting<AnimationClip>)>,
}

impl PendingAssets {
    /// Enqueue background texture/bake/cube tasks under the current generation.
    pub(super) fn push_pictures(&mut self, items: impl IntoIterator<Item = Pending>) {
        let generation = self.generation;
        self.pictures.extend(items.into_iter().map(|item| (generation, item)));
    }

    /// Enqueue background animation clip builds under the current generation.
    pub(super) fn push_clips(
        &mut self,
        items: impl IntoIterator<Item = (Handle<AnimationClip>, Waiting<AnimationClip>)>,
    ) {
        let generation = self.generation;
        self.clips
            .extend(items.into_iter().map(|(handle, waiting)| (generation, handle, waiting)));
    }

    /// Advance the generation and discard stale in-flight tasks from torn-down levels.
    pub(crate) fn advance_generation(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.pictures.clear();
        self.clips.clear();
    }

    /// True when no textures, bakes, cubes, or animation clips are still pending.
    pub(crate) fn is_empty(&self) -> bool {
        self.pictures.is_empty() && self.clips.is_empty()
    }

    #[cfg(test)]
    pub(crate) fn push_test_pending(&mut self) {
        self.push_pictures([Pending {
            handles: Vec::new(),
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
    ) {
        let started = Instant::now();
        let current_gen = self.generation;
        let mut drained_images = 0usize;
        let mut i = 0;
        while i < self.pictures.len() {
            if self.pictures[i].0 != current_gen {
                self.pictures.swap_remove(i);
                continue;
            }
            if drained_images >= POLL_MAX_IMAGES_PER_FRAME || (drained_images > 0 && started.elapsed() >= POLL_BUDGET) {
                break;
            }
            if let Some(made) = self.pictures[i].1.task.try_take() {
                let (_, pending) = self.pictures.swap_remove(i);
                put_pictures(images, picture_stats, &pending.handles, pending.cache_key, made);
                drained_images += 1;
            } else {
                i += 1;
            }
        }

        let mut drained_clips = 0usize;
        let mut j = 0;
        while j < self.clips.len() {
            if self.clips[j].0 != current_gen {
                self.clips.swap_remove(j);
                continue;
            }
            if drained_clips >= POLL_MAX_CLIPS_PER_FRAME
                || ((drained_images > 0 || drained_clips > 0) && started.elapsed() >= POLL_BUDGET)
            {
                break;
            }
            match self.clips[j].2.try_take() {
                Poll::Ready(clip) => {
                    let (_, handle, _) = self.clips.swap_remove(j);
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
    pending.poll(images, picture_stats, clips);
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
            pending.poll(&mut images, &mut stats, &mut clips);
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
        pending.advance_generation();
        assert!(pending.is_empty());
        pending.poll(&mut images, &mut stats, &mut clips);
        assert!(images.get(&stale_handle).is_none());
    }
}
