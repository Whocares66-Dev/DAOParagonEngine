//! Paragon's own profile: the achievements and their counts the player has (the original's `Settings\Profile.dap`,
//! which Paragon reads and never writes).
//!
//! The engine writes the profile at its start, its end, a login and a logout, and at the last step of every save (the
//! loading mode's state 0xB, `GameModeLoading::Worker` 0x006C6520 → `OnlineFeatures::LoadOrCreateProfile` 0x0048A030,
//! which also carries the achievement records' New flag, count and date and, in a blob, the awards the online service
//! holds). Paragon does the same at the same points (a save's last step, and the end), but into a file of its own
//! beside its saves (`Profile.json`, [`profile_file`]): the player's original profile is never written, and the blob's
//! encoding (the online SDK's offline awards, DAOLib dev/SAVES.md "Achievements and the profile") is not Paragon's to
//! produce. A start reads the original first (`scripting::seed_achievements`) and then this file, which has everything
//! the original gave and what play added since, so it replaces what the original gave. The New flag and the date are
//! not kept: only the community achievements panel reads them (`GUIAchievementInfo::Init` 0x00622A00, the online
//! services the ledger leaves out), nor is the account name (`default`).

use bevy::prelude::*;
use paragon_core::gui::Interface;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The achievements the player has, as the script world's sets hold them (core's `Interface`), sorted so the file is
/// the same for the same state.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnProfile {
    /// The names unlocked (the Achievements table's `AchievementID`; `UnlockAchievement`, `HasAchievement`).
    #[serde(default)]
    pub names: Vec<String>,
    /// The rows of the Achievements table unlocked by id (`UnlockAchievementByID`, `GetHasAchievementByID`).
    #[serde(default)]
    pub ids: Vec<i32>,
    /// Each achievement's count by row (`IncrementAchievementCountByID`, `GetAchievementCountByID`).
    #[serde(default)]
    pub counts: Vec<(i32, i32)>,
}

impl OwnProfile {
    /// What the script world holds now.
    pub fn of(ui: &Interface) -> Self {
        let (names, ids, counts) = ui.achievements_sorted();
        Self { names, ids, counts }
    }

    /// Gives the script world what the profile holds: the sets are the profile's, not added to it, so an achievement
    /// the original's profile gave and this one does not have is not kept (this file was written from a world that
    /// began with them).
    pub fn apply(&self, ui: &mut Interface) {
        ui.set_achievements(&self.names, &self.ids, &self.counts);
    }

    /// The profile in `path`; none where there is no file or it cannot be read (the original's seeds the world then).
    pub fn read(path: &Path) -> Option<Self> {
        let bytes = std::fs::read(path).ok()?;
        match serde_json::from_slice(&bytes) {
            Ok(p) => Some(p),
            Err(e) => {
                warn!("profile: {}: {e}", path.display());
                None
            }
        }
    }

    /// Writes the profile to `path` through a file beside it, so a failed write leaves the old one whole.
    pub fn write(&self, path: &Path) -> Result<(), String> {
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        let temp = path.with_extension("json.tmp");
        std::fs::write(&temp, text).map_err(|e| format!("{}: {e}", temp.display()))?;
        std::fs::rename(&temp, path).map_err(|e| format!("{}: {e}", path.display()))
    }
}

/// Paragon's profile file, beside its saves: PARAGON_SAVES itself when that is set, else `%LOCALAPPDATA%\Paragon` (the
/// folder the saves' own is in).
pub fn profile_file() -> PathBuf {
    profile_file_from(std::env::var_os("PARAGON_SAVES").as_deref().map(Path::new))
}

pub(crate) fn profile_file_in(world: &World) -> PathBuf {
    profile_file_from(crate::settings::Settings::in_world(world).saves_dir.as_deref())
}

pub(crate) fn profile_file_from(saves_dir: Option<&Path>) -> PathBuf {
    saves_dir
        .map_or_else(
            || {
                std::env::var_os("LOCALAPPDATA")
                    .map_or_else(std::env::temp_dir, PathBuf::from)
                    .join("Paragon")
            },
            Path::to_path_buf,
        )
        .join("Profile.json")
}

/// The profile written from the rules' interface: a save's last step and the end, as the engine's.
pub fn write(interface: &paragon_core::gui::Interface) {
    write_to(interface, &profile_file());
}

pub(super) fn write_to(interface: &paragon_core::gui::Interface, path: &Path) {
    if let Err(e) = OwnProfile::of(interface).write(path) {
        warn!("profile: {e}");
    }
}

/// The end of the game: the profile is written (`OnlineFeatures::Shutdown` 0x004031F0 → 0x0048A030).
pub(super) fn write_at_exit(
    mut exits: MessageReader<AppExit>,
    interface: Option<Res<paragon_core::gui::Interface>>,
    settings: Option<Res<crate::settings::Settings>>,
) {
    if exits.read().next().is_some()
        && let Some(interface) = interface
    {
        let path = profile_file_from(settings.as_ref().and_then(|s| s.saves_dir.as_deref()));
        write_to(&interface, &path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("paragon-profile-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    /// What the player earned comes back on the next start (0x0048A030 writes, 0x00481D30 reads), and what the file
    /// does not hold replaces what the original's profile gave rather than joining it.
    #[test]
    fn achievements_earned_are_back_after_a_restart() {
        let dir = temp("round");
        let path = dir.join("Profile.json");
        let mut ui = Interface::default();
        ui.achievement_names.insert("ACH_BEGIN".into());
        ui.achievement_names.insert("ACH_FIRST_BLOOD".into());
        ui.achievements.insert(3);
        ui.achievement_counts.insert(3, 12);
        OwnProfile::of(&ui).write(&path).expect("written");
        let read = OwnProfile::read(&path).expect("read");
        let mut later = Interface::default();
        later.achievement_names.insert("FROM_THE_ORIGINAL".into());
        read.apply(&mut later);
        assert_eq!(later.achievement_names, ui.achievement_names);
        assert_eq!(later.achievements, ui.achievements);
        assert_eq!(later.achievement_counts, ui.achievement_counts);
        // A second write replaces the first and leaves no staging file.
        ui.achievements.insert(9);
        OwnProfile::of(&ui).write(&path).expect("rewritten");
        assert_eq!(OwnProfile::read(&path).unwrap().ids, vec![3, 9]);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The profile holds the whole state (0x0048A663 SaveProfile on the root): every name, every id and every count,
    /// and the same state makes the same file whatever order it was earned in.
    #[test]
    fn the_profile_holds_the_whole_state_in_one_order() {
        let dir = temp("whole");
        let (first, second) = (dir.join("a.json"), dir.join("b.json"));
        let mut ui = Interface::default();
        ui.achievement_names.insert("ACH_B".into());
        ui.achievement_names.insert("ACH_A".into());
        ui.achievements.insert(7);
        ui.achievements.insert(2);
        ui.achievement_counts.insert(7, 4);
        ui.achievement_counts.insert(2, 1);
        let mut other = Interface::default();
        other.achievement_names.insert("ACH_A".into());
        other.achievement_names.insert("ACH_B".into());
        other.achievements.insert(2);
        other.achievements.insert(7);
        other.achievement_counts.insert(2, 1);
        other.achievement_counts.insert(7, 4);
        OwnProfile::of(&ui).write(&first).expect("written");
        OwnProfile::of(&other).write(&second).expect("written");
        assert_eq!(std::fs::read(&first).unwrap(), std::fs::read(&second).unwrap());
        let read = OwnProfile::read(&first).expect("read");
        assert_eq!(read.names, ["ACH_A", "ACH_B"]);
        assert_eq!(read.ids, [2, 7]);
        assert_eq!(read.counts, [(2, 1), (7, 4)]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// No profile yet: one is made holding the state (0x0048A0F2 the open fails, 0x0048A4A4 CREATE_ALWAYS), folders and
    /// all.
    #[test]
    fn a_missing_profile_is_created() {
        let dir = temp("create");
        let path = dir.join("deeper").join("Profile.json");
        assert!(OwnProfile::read(&path).is_none());
        let mut ui = Interface::default();
        ui.achievement_names.insert("ACH_A".into());
        ui.achievements.insert(5);
        OwnProfile::of(&ui).write(&path).expect("created");
        assert_eq!(OwnProfile::read(&path), Some(OwnProfile::of(&ui)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A profile there is replaced by the state, not joined with it (0x0048A551: the root rewritten, the whole file
    /// written at 0x0048A709): what the state no longer has is gone from the file.
    #[test]
    fn an_existing_profile_is_replaced_not_merged() {
        let dir = temp("replace");
        let path = dir.join("Profile.json");
        let mut ui = Interface::default();
        ui.achievement_names.insert("ACH_OLD".into());
        ui.achievements.insert(1);
        ui.achievement_counts.insert(1, 3);
        OwnProfile::of(&ui).write(&path).expect("written");
        let mut now = Interface::default();
        now.achievement_names.insert("ACH_NEW".into());
        now.achievements.insert(2);
        OwnProfile::of(&now).write(&path).expect("rewritten");
        let read = OwnProfile::read(&path).expect("read");
        assert_eq!(read.names, ["ACH_NEW"]);
        assert_eq!(read.ids, [2]);
        assert!(read.counts.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A missing or unreadable file is no profile (the original's seeds the world), and never an error that stops a
    /// start; a file with fewer keys (an older Paragon's) reads with the rest empty.
    #[test]
    fn a_missing_or_damaged_profile_is_none_and_a_short_one_reads() {
        let dir = temp("damaged");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Profile.json");
        assert!(OwnProfile::read(&path).is_none());
        std::fs::write(&path, "{ not json").unwrap();
        assert!(OwnProfile::read(&path).is_none());
        std::fs::write(&path, r#"{"names":["ACH_A"]}"#).unwrap();
        let p = OwnProfile::read(&path).expect("reads");
        assert_eq!((p.names, p.ids, p.counts), (vec!["ACH_A".to_owned()], vec![], vec![]));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
