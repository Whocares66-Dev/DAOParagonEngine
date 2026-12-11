//! The game's animation clips (`.ani`): a clip by its file's name, parsed on demand and held in a bounded LRU cache
//! shared by everything that plays it or asks its length.

use paragon_assets::Clip;
use paragon_assets::cache::{LruCache, ram_budget};
use std::sync::{Arc, Mutex};

/// Decoded clip cache bounds: scales with system RAM (`ram / 256`, clamped to `16 MiB – 256 MiB`).
const MIN_CLIP_CACHE_BYTES: usize = 16 * 1024 * 1024;
const DEFAULT_CLIP_CACHE_BYTES: usize = 32 * 1024 * 1024;
const MAX_CLIP_CACHE_BYTES: usize = 256 * 1024 * 1024;

struct ClipCache(Mutex<LruCache<String, paragon_assets::Result<Arc<Clip>>>>);

impl Default for ClipCache {
    fn default() -> Self {
        let budget = ram_budget(
            256,
            MIN_CLIP_CACHE_BYTES,
            DEFAULT_CLIP_CACHE_BYTES,
            MAX_CLIP_CACHE_BYTES,
        );
        Self(Mutex::new(LruCache::with_budget(usize::MAX, budget)))
    }
}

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

/// A clip of the install read and parsed into an index-scoped bounded LRU cache by its name without case: the
/// creatures of an area share most of their clips (a walk, a pause, the swings), and the parse is a call into the
/// core for every key (issue #93). Kept on `install` so reloading or changing overlays invalidates cached clips and
/// errors, and distinct indexes never share entries.
pub fn read_clip(install: &paragon_assets::Index, name: &str) -> paragon_assets::Result<Arc<Clip>> {
    let key = name.to_ascii_lowercase();
    let clips = install.kept(ClipCache::default);
    if let Some(found) = clips.0.lock().ok().and_then(|mut c| c.get(&key).cloned()) {
        return found;
    }
    let made = install.read(name).and_then(|b| Clip::parse(&b)).map(Arc::new);
    if let Ok(mut c) = clips.0.lock() {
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

    /// Minimal GFF V4.0 `"ANI "` clip with a single length field (label 4009).
    fn ani_with_length(seconds: f32) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"GFF V4.0PC  ANI V0.1");
        out.extend_from_slice(&1u32.to_le_bytes()); // 1 template
        out.extend_from_slice(&(28u32 + 16 + 12).to_le_bytes()); // data offset = 56
        // Template 0: label "ANIM", 1 field at offset 44, struct size 4.
        out.extend_from_slice(b"ANIM");
        out.extend_from_slice(&1u32.to_le_bytes());
        out.extend_from_slice(&(28u32 + 16).to_le_bytes());
        out.extend_from_slice(&4u32.to_le_bytes());
        // Field 0: label 4009 (LENGTH), type F32 (8), flags 0, offset 0.
        out.extend_from_slice(&4009u32.to_le_bytes());
        out.extend_from_slice(&8u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        // Data: f32 length.
        out.extend_from_slice(&seconds.to_le_bytes());
        out
    }

    #[test]
    fn clip_cache_is_scoped_to_index_and_invalidated_on_overlay_reload() {
        let dir = std::env::temp_dir().join(format!("paragon_clip_cache_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let game_a = dir.join("game_a");
        let game_b = dir.join("game_b");
        let mod_override = dir.join("mod_override");
        std::fs::create_dir_all(game_a.join("packages/core/data")).unwrap();
        std::fs::create_dir_all(game_b.join("packages/core/data")).unwrap();
        std::fs::create_dir_all(&mod_override).unwrap();

        let index_a = paragon_assets::Index::build(&game_a, None, None).unwrap();
        let index_b = paragon_assets::Index::build(&game_b, None, None).unwrap();

        // Cache miss on index_a must not persist after mounting a mod overlay.
        assert!(read_clip(&index_a, "hero_test.ani").is_err());

        std::fs::write(mod_override.join("hero_test.ani"), ani_with_length(1.25)).unwrap();
        index_a.add_override_folder("mod_a", &mod_override);
        assert_eq!(read_clip(&index_a, "hero_test.ani").unwrap().length, 1.25);

        // A distinct Index must not see index_a's cached clip.
        assert!(read_clip(&index_b, "hero_test.ani").is_err());

        // Overwriting the clip on disk and reloading overlays must invalidate the cached value.
        std::fs::write(mod_override.join("hero_test.ani"), ani_with_length(3.5)).unwrap();
        index_a.reload_override_folders();
        assert_eq!(read_clip(&index_a, "hero_test.ani").unwrap().length, 3.5);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
