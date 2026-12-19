//! The game's profile (`Settings\Profile.dap`, `paragon_formats::profile`, DAOLib #310): the account in use and its
//! achievements (DAOLib dev/SAVES.md, "Achievements and the profile"). Read only: nothing here writes the file.

pub use paragon_formats::profile::{Account, Achievement, Profile};

/// The active account of the player's profile, `Settings\Profile.dap` of [`crate::profile_folder`] (`PARAGON_DOCUMENTS`,
/// else the Documents folder's): the one `lastUsed` names, else the first (0x00480440). `None` where there is no file,
/// it cannot be read, or it holds no account: the engine then answers false to every achievement
/// (`GetHasAchievementByID` 0x00651CF0). Only read; Paragon never writes it.
pub fn read_player() -> Option<Account> {
    let path = crate::profile_folder()?.join("Settings").join("Profile.dap");
    let bytes = std::fs::read(path).ok()?;
    paragon_formats::profile::read(&bytes).ok()?.current().cloned()
}
