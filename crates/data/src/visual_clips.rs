//! The lengths of a visual effect's clips: what core asks of the game's files to fit an effect's duration to its
//! visual (`paragon_core::world::game::Data::visual_clip_seconds`), answered from the row's files with nothing drawn.
//!
//! A row of the visual effects table names a blend tree; the tree names a clip for each of the four phases a visual
//! goes through (cast, impact, duration, cessation), or none; a clip's file says how long it lasts. The exe asks the
//! same of the visual's own object (`CCObject::AnimationLength` 0x00694E50, `AnimBase::GetNodeLengthById`
//! 0x00A5F7A0), whose tree and clips are these files.

use paragon_core::rendering::visual_effect::phases::{ClipLengths, PLAYED};

/// The lengths in seconds of the clips of a visual effects row, by phase, 0 for a phase its tree has no clip for or
/// whose clip cannot be read, and all 0 for a row that names no tree; none where the table has no such row. Kept once
/// read, by row: the install does not change while Paragon runs.
pub fn seconds(install: &paragon_assets::Index, row: i32) -> Option<ClipLengths> {
    use std::sync::{Mutex, OnceLock};
    static KEPT: OnceLock<Mutex<std::collections::HashMap<i32, Option<ClipLengths>>>> = OnceLock::new();
    let kept = KEPT.get_or_init(Default::default);
    if let Some(found) = kept.lock().ok().and_then(|k| k.get(&row).copied()) {
        return found;
    }
    let read = read(install, row);
    if let Ok(mut k) = kept.lock() {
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
}
