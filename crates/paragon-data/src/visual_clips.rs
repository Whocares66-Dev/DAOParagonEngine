//! The lengths of a visual effect's clips: what core asks of the game's files to fit an effect's duration to its
//! visual (`paragon_core::world::game::Data::visual_clip_seconds`), answered from the row's files with nothing drawn.
//!
//! A row of the visual effects table names a blend tree; the tree names a clip for each of the four phases a visual
//! goes through (cast, impact, duration, cessation), or none; a clip's file says how long it lasts. The exe asks the
//! same of the visual's own object (`CCObject::AnimationLength` 0x00694E50, `AnimBase::GetNodeLengthById`
//! 0x00A5F7A0), whose tree and clips are these files.

use paragon_core::rendering::visual_effect::phases::{ClipLengths, PLAYED};
use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Default)]
struct VisualClipCache(Mutex<HashMap<i32, Option<ClipLengths>>>);

/// The lengths in seconds of the clips of a visual effects row, by phase, 0 for a phase its tree has no clip for or
/// whose clip cannot be read, and all 0 for a row that names no tree; none where the table has no such row. Kept on
/// `install` so reloading or changing overlays invalidates cached results and distinct indexes never share entries.
pub fn seconds(install: &paragon_assets::Index, row: i32) -> Option<ClipLengths> {
    let kept = install.kept(VisualClipCache::default);
    if let Some(found) = kept.0.lock().ok().and_then(|k| k.get(&row).copied()) {
        return found;
    }
    let read = read(install, row);
    if let Ok(mut k) = kept.0.lock() {
        k.insert(row, read);
    }
    read
}

fn read(install: &paragon_assets::Index, row: i32) -> Option<ClipLengths> {
    let effect = install.effect_row(i64::from(row)).ok()?;
    let tree = effect.tree.trim().to_ascii_lowercase();
    if tree.is_empty() {
        return Some(ClipLengths::default());
    }
    let tree = format!("{tree}.anb");
    Some(ClipLengths::new(PLAYED.map(|phase| {
        install
            .anim_clip_in_tree(&tree, phase.animation().unwrap_or_default())
            .and_then(|file| crate::animation_clips::read_clip(install, &file).ok())
            .map_or(0.0, |clip| clip.length)
    })))
}

#[cfg(test)]
mod tests {
    use super::seconds;
    use crate::test_support::gda_rows;
    use paragon_core::rendering::visual_effect::phases::Phase;

    /// vfx_base's row of the interactive marker's shimmer (`EffectsManager::ApplyInteractiveMarker` 0x007A01B5 names
    /// it): a visual that lasts, so it has a duration clip.
    const SHIMMER_ROW: i32 = 1147;

    /// The install answers the clips of a row that lasts: its duration clip has a length, each length is the
    /// file's (not negative), and a row the table lacks has no answer.
    #[test]
    fn a_rows_clips_are_read_from_the_install_with_nothing_drawn() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let clips = seconds(&install, SHIMMER_ROW).expect("the shimmer's row");
        assert!(clips.of(Phase::Duration) > 0.0, "{clips:?}");
        assert!(
            paragon_core::rendering::visual_effect::phases::PLAYED
                .iter()
                .all(|&p| clips.of(p) >= 0.0),
            "{clips:?}"
        );
        assert!(!clips.impact_only());
        assert_eq!(seconds(&install, -5), None);
    }

    #[test]
    fn visual_clip_cache_is_scoped_to_index_and_invalidated_on_overlay_change() {
        let dir = std::env::temp_dir().join(format!("paragon_vfx_clip_cache_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let game_a = dir.join("game_a");
        let game_b = dir.join("game_b");
        std::fs::create_dir_all(game_a.join("packages/core/data")).unwrap();
        std::fs::create_dir_all(game_b.join("packages/core/data")).unwrap();

        let index_a = paragon_assets::Index::build(&game_a, None, None).unwrap();
        let index_b = paragon_assets::Index::build(&game_b, None, None).unwrap();
        index_a.add_virtual_file("base", "m2da_base.gda", gda_rows("Worksheet", &[(8, "vfx_base")]));
        index_b.add_virtual_file("base", "m2da_base.gda", gda_rows("Worksheet", &[(8, "vfx_base")]));

        // Missing row cached as None on index_a must clear when vfx_base.gda overlay is added.
        assert_eq!(seconds(&index_a, 42), None);
        index_a.add_virtual_file("mod_a", "vfx_base.gda", gda_rows("Label", &[(42, "No tree")]));
        assert_eq!(seconds(&index_a, 42), Some(super::ClipLengths::default()));

        // index_b remains isolated from index_a's cached row.
        assert_eq!(seconds(&index_b, 42), None);

        // Removing the overlay invalidates the cached hit back to None.
        assert!(index_a.remove_virtual_file("mod_a", "vfx_base.gda"));
        assert_eq!(seconds(&index_a, 42), None);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn audit_save_script_and_game_see_the_same_non_env_tables() {
        // GdaStore::LoadEnvironmentTables 0x004E0EA0 excludes ENV: before
        // GdaStore::FindTableByName 0x004E0590 falls back to standalone GDAs.
        use paragon_core::world::game::Data;
        let root = std::env::temp_dir().join(format!("named-gda-{}", std::process::id()));
        for path in [
            "packages/core/data/standalone.gda",
            "packages/core/env/testlevel/envonly.gda",
        ] {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, gda_rows("Label", &[(42, "row")])).unwrap();
        }
        let index = paragon_assets::Index::build(&root, None, None).unwrap();
        let tables = paragon_assets::GdaTables::of(&index);
        let store = tables.store(&index);
        let data = crate::install_data::InstallData::new(&index, None);
        assert_eq!(
            (
                store.find_table_by_name("standalone").is_some(),
                data.m2da_rows(-1, "standalone"),
                data.m2da_rows(-1, "envonly"),
            ),
            (true, Some(1), None)
        );
    }
}
