//! The game's profile (`Settings\Profile.dap`, core's `profile::Read`, DAOLib #310): the account in use and its
//! achievements (DAOLib dev/SAVES.md, "Achievements and the profile"). Read only: nothing here writes the file.

use crate::{Error, Result};
use std::path::PathBuf;

/// One `ACHV` record of the account in use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProfileAchievement {
    /// The `ID` column of the Achievements table (268).
    pub id: i32,
    pub is_new: bool,
    pub online: bool,
    pub count: i32,
}

/// The account in use of a profile: the one `lastUsed` names, else the first (0x00480440).
#[derive(Clone, Debug, Default)]
pub struct Profile {
    /// Whether the file had an account at all.
    pub has_account: bool,
    /// The names the account's local achievement data holds with a count over 0 (the Achievements table's
    /// `AchievementID`).
    pub unlocked: Vec<String>,
    pub achievements: Vec<ProfileAchievement>,
}

impl Profile {
    /// The profile in `bytes` (a GFF4 `PSAV` file).
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let parsed = paragon_formats::profile::read(bytes).map_err(|e| Error(e.to_string()))?;
        let Some(account) = parsed.current() else {
            return Ok(Self::default());
        };
        Ok(Self {
            has_account: true,
            unlocked: account.unlocked.clone(),
            achievements: account
                .achievements
                .iter()
                .map(|a| ProfileAchievement {
                    id: a.index,
                    is_new: a.is_new,
                    online: a.online,
                    count: a.count,
                })
                .collect(),
        })
    }

    /// The player's profile, `Settings\Profile.dap` of the profile folder ([`crate::profile_folder`]:
    /// PARAGON_DOCUMENTS, else the Documents folder's). None where there is no file or it can't be read: the engine
    /// then answers false to every achievement (`GetHasAchievementByID` 0x00651CF0). Only read; Paragon never writes
    /// it.
    pub fn read_player() -> Option<Self> {
        let bytes = player_profile_paths().into_iter().find_map(|p| std::fs::read(p).ok())?;
        Self::parse(&bytes).ok()
    }
}

fn player_profile_paths() -> Vec<PathBuf> {
    crate::profile_folder()
        .map(|r| r.join("Settings").join("Profile.dap"))
        .into_iter()
        .collect()
}
