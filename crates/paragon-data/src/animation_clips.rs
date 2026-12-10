//! The game's animation clips (`.ani`): a clip by its file's name, parsed on demand and held in a bounded LRU cache
//! shared by everything that plays it or asks its length.

use paragon_assets::Clip;
use paragon_assets::cache::{LruCache, ram_budget};
use std::sync::{Arc, Mutex, OnceLock};

/// Decoded clip cache bounds: scales with system RAM (`ram / 256`, clamped to `16 MiB – 256 MiB`).
const MIN_CLIP_CACHE_BYTES: usize = 16 * 1024 * 1024;
const DEFAULT_CLIP_CACHE_BYTES: usize = 32 * 1024 * 1024;
const MAX_CLIP_CACHE_BYTES: usize = 256 * 1024 * 1024;

fn clip_bytes(clip: &Clip) -> usize {
    std::mem::size_of::<Clip>()
        + clip.channels.capacity() * std::mem::size_of::<paragon_assets::ClipChannel>()
        + clip
            .channels
            .iter()
            .map(|ch| {
                ch.node.capacity() + ch.what.capacity() + ch.keys.capacity() * std::mem::size_of::<(f32, [f32; 4])>()
            })
            .sum::<usize>()
}

/// A clip of the install read and parsed into a bounded LRU cache by its name without case: the creatures of an area
/// share most of their clips (a walk, a pause, the swings), and the parse is a call into the core for every key
/// (issue #93). The install does not change while Paragon runs, so the clip does not either.
pub fn read_clip(install: &paragon_assets::Index, name: &str) -> paragon_assets::Result<Arc<Clip>> {
    static CLIPS: OnceLock<Mutex<LruCache<String, paragon_assets::Result<Arc<Clip>>>>> = OnceLock::new();
    let key = name.to_ascii_lowercase();
    let clips = CLIPS.get_or_init(|| {
        let budget = ram_budget(
            256,
            MIN_CLIP_CACHE_BYTES,
            DEFAULT_CLIP_CACHE_BYTES,
            MAX_CLIP_CACHE_BYTES,
        );
        Mutex::new(LruCache::with_budget(usize::MAX, budget))
    });
    if let Some(found) = clips.lock().ok().and_then(|mut c| c.get(&key).cloned()) {
        return found;
    }
    let made = install.read(name).and_then(|b| Clip::parse(&b)).map(Arc::new);
    if let Ok(mut c) = clips.lock() {
        let bytes = key.capacity() + made.as_ref().map_or(64, |clip| clip_bytes(clip));
        c.insert(key, made.clone(), bytes);
    }
    made
}

#[cfg(test)]
mod tests {
    use super::read_clip;
    use paragon_core::animation::clip_set::Sampling;

    /// The install's override clips are read as such (AnimationIsOverride 4012): the humanoid body overlay `mh_o.arms`,
    /// the overlay flinch `mh_o.rct_odmg_v1` and the sword's combat-enter overlay `mh_c.sw_o_ent`; the eyelids' clip is
    /// additive (DAOLib dev/ANIMATION.md, the mh_o.* table).
    #[test]
    fn the_overlay_clips_are_override_by_their_flag() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        for name in ["mh_o.arms.ani", "mh_o.rct_odmg_v1.ani", "mh_c.sw_o_ent.ani"] {
            let clip = read_clip(&install, name).expect("clip");
            assert_eq!(
                Sampling::of(clip.additive, clip.is_override),
                Sampling::Override,
                "{name}"
            );
        }
        let eyelids = read_clip(&install, "mh_o.eyelids.ani").expect("clip");
        assert_eq!(Sampling::of(eyelids.additive, eyelids.is_override), Sampling::Additive);
    }
}
