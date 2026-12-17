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
        assert_eq!(seconds(&install, SHIMMER_ROW), Some(clips), "kept once read");
        assert_eq!(seconds(&install, -5), None);
    }

    /// Minimal GFF V4.0 `"G2DA"` `V0.2` table with a single integer `ID` column and the given row IDs.
    fn vfx_gda_with_rows(row_ids: &[i32]) -> Vec<u8> {
        let fields_at = 28u32 + 3 * 16;
        let data_at = fields_at + 5 * 12;
        let mut out = Vec::new();
        out.extend_from_slice(b"GFF V4.0PC  G2DAV0.2");
        out.extend_from_slice(&3u32.to_le_bytes());
        out.extend_from_slice(&data_at.to_le_bytes());
        let put_template = |out: &mut Vec<u8>, label: &[u8; 4], count: u32, at: u32, size: u32| {
            out.extend_from_slice(label);
            out.extend_from_slice(&count.to_le_bytes());
            out.extend_from_slice(&at.to_le_bytes());
            out.extend_from_slice(&size.to_le_bytes());
        };
        put_template(&mut out, b"gtop", 2, fields_at, 8);
        put_template(&mut out, b"colm", 2, fields_at + 24, 8);
        put_template(&mut out, b"rows", 1, fields_at + 48, 4);
        let field = |out: &mut Vec<u8>, label: u32, kind: u16, flags: u16, offset: u32| {
            out.extend_from_slice(&label.to_le_bytes());
            out.extend_from_slice(&(u32::from(kind) | (u32::from(flags) << 16)).to_le_bytes());
            out.extend_from_slice(&offset.to_le_bytes());
        };
        let list_of: u16 = paragon_formats::gff4::LIST | paragon_formats::gff4::STRUCT;
        field(&mut out, 10002, 1, list_of, 0); // COLUMN_LIST
        field(&mut out, 10003, 2, list_of, 4); // ROW_LIST
        field(&mut out, 10001, 4, 0, 0); // COLUMN_HASH (U32)
        field(&mut out, 10999, 0, 0, 4); // COLUMN_TYPE (U8)
        field(&mut out, 10005, 5, 0, 0); // FIRST_CELL (S32)
        // Data: top struct, column list (1 col "ID"), row list.
        let columns_at = 8u32;
        let rows_at = columns_at + 4 + 8;
        out.extend_from_slice(&columns_at.to_le_bytes());
        out.extend_from_slice(&(if row_ids.is_empty() { u32::MAX } else { rows_at }).to_le_bytes());
        out.extend_from_slice(&1u32.to_le_bytes());
        out.extend_from_slice(&paragon_formats::gda::hash("ID").to_le_bytes());
        out.extend_from_slice(&[1, 0xFF, 0xFF, 0xFF]); // type 1 = int
        if !row_ids.is_empty() {
            out.extend_from_slice(&(row_ids.len() as u32).to_le_bytes());
            for &id in row_ids {
                out.extend_from_slice(&id.to_le_bytes());
            }
        }
        out
    }

    /// Minimal GFF V4.0 `"G2DA"` `V0.2` table for `m2da_base.gda` mapping worksheet ID 8 to `"vfx_base"`.
    fn m2da_base_gda() -> Vec<u8> {
        let fields_at = 28u32 + 3 * 16;
        let data_at = fields_at + 6 * 12;
        let mut out = Vec::new();
        out.extend_from_slice(b"GFF V4.0PC  G2DAV0.2");
        out.extend_from_slice(&3u32.to_le_bytes());
        out.extend_from_slice(&data_at.to_le_bytes());
        let put_template = |out: &mut Vec<u8>, label: &[u8; 4], count: u32, at: u32, size: u32| {
            out.extend_from_slice(label);
            out.extend_from_slice(&count.to_le_bytes());
            out.extend_from_slice(&at.to_le_bytes());
            out.extend_from_slice(&size.to_le_bytes());
        };
        put_template(&mut out, b"gtop", 2, fields_at, 8);
        put_template(&mut out, b"colm", 2, fields_at + 24, 8);
        put_template(&mut out, b"rows", 2, fields_at + 48, 8);
        let field = |out: &mut Vec<u8>, label: u32, kind: u16, flags: u16, offset: u32| {
            out.extend_from_slice(&label.to_le_bytes());
            out.extend_from_slice(&(u32::from(kind) | (u32::from(flags) << 16)).to_le_bytes());
            out.extend_from_slice(&offset.to_le_bytes());
        };
        let list_of: u16 = paragon_formats::gff4::LIST | paragon_formats::gff4::STRUCT;
        field(&mut out, 10002, 1, list_of, 0); // COLUMN_LIST
        field(&mut out, 10003, 2, list_of, 4); // ROW_LIST
        field(&mut out, 10001, 4, 0, 0); // COLUMN_HASH (U32)
        field(&mut out, 10999, 0, 0, 4); // COLUMN_TYPE (U8)
        field(&mut out, 10005, 5, 0, 0); // FIRST_CELL: ID (S32)
        field(&mut out, 10006, 14, 0, 4); // Worksheet (String)
        // Data: top struct, column list (2 cols), row list (1 row), string pool.
        let columns_at = 8u32;
        let rows_at = columns_at + 4 + 2 * 8;
        let strings_at = rows_at + 4 + 8;
        out.extend_from_slice(&columns_at.to_le_bytes());
        out.extend_from_slice(&rows_at.to_le_bytes());
        out.extend_from_slice(&2u32.to_le_bytes());
        out.extend_from_slice(&paragon_formats::gda::hash("ID").to_le_bytes());
        out.extend_from_slice(&[1, 0xFF, 0xFF, 0xFF]); // int
        out.extend_from_slice(&paragon_formats::gda::hash("Worksheet").to_le_bytes());
        out.extend_from_slice(&[0, 0xFF, 0xFF, 0xFF]); // string
        out.extend_from_slice(&1u32.to_le_bytes());
        out.extend_from_slice(&8i32.to_le_bytes());
        out.extend_from_slice(&strings_at.to_le_bytes());
        let units: Vec<u16> = "vfx_base".encode_utf16().chain([0]).collect();
        out.extend_from_slice(&(units.len() as u32).to_le_bytes());
        for u in units {
            out.extend_from_slice(&u.to_le_bytes());
        }
        while !out.len().is_multiple_of(4) {
            out.push(0xFF);
        }
        out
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
        index_a.add_virtual_file("base", "m2da_base.gda", m2da_base_gda());
        index_b.add_virtual_file("base", "m2da_base.gda", m2da_base_gda());

        // Missing row cached as None on index_a must clear when vfx_base.gda overlay is added.
        assert_eq!(seconds(&index_a, 42), None);
        index_a.add_virtual_file("mod_a", "vfx_base.gda", vfx_gda_with_rows(&[42]));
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
            std::fs::write(path, vfx_gda_with_rows(&[42])).unwrap();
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
