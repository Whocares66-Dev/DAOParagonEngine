//! Paragon's own saved game (issue #20): the script world written out as the same model a loaded save
//! is read into (`paragon_assets::save::Save`), as JSON in a folder of Paragon's own (never the game's
//! profile), and read back by the loader that reads the original's saves. One model, so a save of
//! either kind opens the same way, and an area left can come back from it.
//!
//! The game's own format is not written (DAOLib's core has the GFF4 Editor, which changes a file
//! it has; building a save from nothing is the writer asked of lib-agent in dev/PARAGON_SAVES.md).
//! What is kept: the creatures', placeables' and triggers' commands (the one under way and the queue), the party's
//! tactics, the event queue's events and the clocks (the world timer, the time played). What is not kept yet: the
//! journal and plot actions (copied from the save loaded, if there was one), a command's sub-actions, the items'
//! properties, an effect's engine data beyond what the script world holds. An area's sound objects and audio regions
//! are the audio host's (`AudioNow`). A store is kept as the engine keeps it (#154): its money, marks, buy lists and
//! stock, not its variables nor its items' trade state.

#![cfg_attr(not(feature = "remote"), allow(dead_code))]

use bevy::prelude::*;
use paragon_assets::save::Save;
use std::path::{Path, PathBuf};

pub(crate) mod area_record;
pub(crate) mod audio_state;
pub(crate) mod game_record;
pub(crate) mod object_records;
pub(crate) mod save_slots;

/// The folder Paragon keeps its saves in: PARAGON_SAVES, else `%LOCALAPPDATA%\Paragon\saves`.
pub fn saves_dir() -> PathBuf {
    paragon_assets::save::own_saves_dir()
}

/// A save's file by its name (`paragon:<name>` on a load names one here): the name's letters, digits, `-` and
/// `_`, as `<name>.json`.
pub fn save_file(name: &str) -> PathBuf {
    let clean: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    saves_dir().join(format!("{clean}.json"))
}

/// Writes a save as JSON.
pub fn write(save: &Save, path: &Path) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let json = serde_json::to_vec(save).map_err(|e| e.to_string())?;
    // Read back before it is let near the file, flushed, then renamed over: a failed or interrupted write leaves the
    // old.
    serde_json::from_slice::<Save>(&json).map_err(|e| format!("the written save does not read back: {e}"))?;
    let tmp = path.with_extension("json.tmp");
    {
        use std::io::Write;
        let mut f = std::fs::File::create(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
        f.write_all(&json)
            .and_then(|()| f.sync_all())
            .map_err(|e| format!("{}: {e}", tmp.display()))?;
    }
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("{}: {e}", path.display())
    })
}

/// Reads a save written by [`write`].
pub fn read(path: &Path) -> Result<Save, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use crate::save::savegame;
    use crate::save::test_support::audio_area;

    use paragon_assets::save::{SavedArea, SavedTrigger};

    /// An area of a save of Paragon's from before stores were kept wrote their count: it reads as none.
    #[test]
    fn an_old_save_s_store_count_reads_as_none() {
        let mut json = serde_json::to_value(SavedArea::default()).expect("json");
        json.as_object_mut().unwrap().insert("stores".into(), 3.into());
        let a: SavedArea = serde_json::from_value(json).expect("old");
        assert!(a.stores.is_empty());
    }

    /// A Paragon save from before the follower state was kept wrote a bool: true reads as ACTIVE.
    #[test]
    fn an_old_save_s_party_member_bool_reads_as_active() {
        let mut json = serde_json::to_value(paragon_assets::save::SavedCreature::default()).expect("json");
        let fields = json.as_object_mut().unwrap();
        fields.remove("follower_state");
        fields.insert("party_member".into(), true.into());
        let c: paragon_assets::save::SavedCreature = serde_json::from_value(json.clone()).expect("old");
        assert_eq!(c.follower_state, 1);
        let fields = json.as_object_mut().unwrap();
        fields.remove("party_member");
        fields.insert("follower_state".into(), 7.into());
        let c: paragon_assets::save::SavedCreature = serde_json::from_value(json).expect("new");
        assert!(c.in_party());
    }

    /// A save of Paragon's from before the sound objects and regions were kept has none of the fields, and leaves the
    /// area's own: it reads, and the area shown keeps its `.are`'s sounds.
    #[test]
    fn an_old_save_without_the_audio_fields_reads_and_leaves_the_areas_sounds() {
        let mut json = serde_json::to_value(SavedArea::default()).expect("json");
        let area = json.as_object_mut().unwrap();
        area.remove("sound_objects");
        area.insert(
            "triggers".into(),
            serde_json::json!([serde_json::to_value(SavedTrigger::default()).unwrap()]),
        );
        let t = area["triggers"][0].as_object_mut().unwrap();
        for k in ["reverb", "sounds", "music"] {
            t.remove(k);
        }
        let old: SavedArea = serde_json::from_value(json).expect("an old save reads");
        assert!(old.sound_objects.is_empty() && old.triggers[0].music.is_none());
        let mut area = audio_area();
        savegame::area_overlay::overlay_area(&mut area, &old, 1);
        assert_eq!(area.sounds.len(), 1);
        assert!(area.sounds[0].active);
    }
}
