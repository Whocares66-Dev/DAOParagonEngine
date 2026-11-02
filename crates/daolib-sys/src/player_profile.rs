//! The game's profile (`Settings\Profile.dap`, core's `profile::Read`, DAOLib #310): the account in use and its
//! achievements (DAOLib dev/SAVES.md, "Achievements and the profile"). Read only: nothing here writes the file.

use crate::{Result, ffi, last_error};
use std::ffi::CStr;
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
        let raw = unsafe { ffi::dl_profile_parse(bytes.as_ptr(), bytes.len()) };
        if raw.is_null() {
            return Err(last_error());
        }
        let mut out = Profile {
            has_account: unsafe { ffi::dl_profile_has_account(raw) } != 0,
            ..Default::default()
        };
        for i in 0..unsafe { ffi::dl_profile_unlocked_count(raw) } {
            let name = unsafe { CStr::from_ptr(ffi::dl_profile_unlocked(raw, i)) };
            out.unlocked.push(name.to_string_lossy().into_owned());
        }
        for i in 0..unsafe { ffi::dl_profile_achievement_count(raw) } {
            let (mut id, mut is_new, mut online, mut count) = (0, 0, 0, 0);
            if unsafe { ffi::dl_profile_achievement(raw, i, &mut id, &mut is_new, &mut online, &mut count) } != 0 {
                out.achievements.push(ProfileAchievement {
                    id,
                    is_new: is_new != 0,
                    online: online != 0,
                    count,
                });
            }
        }
        unsafe { ffi::dl_profile_free(raw) };
        Ok(out)
    }

    /// The player's profile, `Settings\Profile.dap` of the `Dragon Age` documents, found as DragonAge.ini is:
    /// PARAGON_DOCUMENTS, else the user profile's Documents and its OneDrive's. None where there is no file or it
    /// can't be read: the engine then answers false to every achievement (`GetHasAchievementByID` 0x00651CF0). Only
    /// read; Paragon never writes it.
    ///
    /// PARAGON_DOCUMENTS, when set, is the only place looked in: a folder without a profile means none.
    pub fn read_player() -> Option<Self> {
        let bytes = player_profile_paths().into_iter().find_map(|p| std::fs::read(p).ok())?;
        Self::parse(&bytes).ok()
    }
}

fn player_profile_paths() -> Vec<PathBuf> {
    let roots: Vec<PathBuf> = if let Some(set) = std::env::var_os("PARAGON_DOCUMENTS") {
        vec![set.into()]
    } else if let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
        [home.join("Documents"), home.join("OneDrive").join("Documents")]
            .into_iter()
            .map(|b| b.join("BioWare").join("Dragon Age"))
            .collect()
    } else {
        Vec::new()
    };
    roots
        .into_iter()
        .map(|r| r.join("Settings").join("Profile.dap"))
        .collect()
}
