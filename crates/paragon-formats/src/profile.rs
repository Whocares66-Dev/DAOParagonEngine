//! The game's profile (`Settings\Profile.dap`) read: the build that wrote it, the profile last used, and each
//! account's achievements. Read only: nothing here writes a profile or grants an achievement.
//!
//! Sources: DAOLib's reading (`dao::core::profile`, `src/dao/core/Profile.h` and `Profile.cpp`).

use crate::bytes::ReadError;
use crate::gff4;

/// Field labels of the file's `PSAV` type (`Saveprofile*`).
pub const BUILD: u32 = 26000;
pub const FIRST_BUILD: u32 = 26001;
pub const LAST_USED: u32 = 26002;
pub const ACCOUNTS: u32 = 26003;
pub const ACCOUNT_NAME: u32 = 26004;
pub const LOCAL_DATA: u32 = 26005;
pub const ACHIEVEMENTS: u32 = 26006;
pub const ACHIEVEMENT_INDEX: u32 = 26007;
pub const ACHIEVEMENT_NEW: u32 = 26008;
pub const ACHIEVEMENT_ONLINE: u32 = 26009;
pub const ACHIEVEMENT_COUNT: u32 = 26010;
pub const ACHIEVEMENT_DATE: u32 = 26011;

const PROFILE_TYPE: &str = "PSAV";
/// The local achievement data's first record sits at this offset; what is before it is a header not read here.
const RECORDS_AT: usize = 0x80;

/// One achievement's record in the file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Achievement {
    /// The `ID` column of the game's `Achievements` table.
    pub index: i32,
    pub is_new: bool,
    pub online: bool,
    pub count: i32,
    /// As the file has it, `day/month/year`.
    pub date: String,
}

/// One profile of the file's list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Account {
    pub name: String,
    pub achievements: Vec<Achievement>,
    /// The names the account's local achievement data holds with a count over 0.
    pub unlocked: Vec<String>,
}

/// A `Profile.dap` file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Profile {
    pub build: i32,
    pub first_build: i32,
    pub last_used: String,
    pub accounts: Vec<Account>,
}

impl Profile {
    /// Returns the account named by `last_used` (matched exactly), else the first, else `None`.
    pub fn current(&self) -> Option<&Account> {
        self.accounts
            .iter()
            .find(|a| a.name == self.last_used)
            .or_else(|| self.accounts.first())
    }
}

/// A flag the file may hold as a byte or as a 32-bit signed integer.
fn flag(s: &gff4::Struct<'_>, label: u32) -> bool {
    if let Some(byte) = s.u8(label) {
        return byte != 0;
    }
    s.i32(label).unwrap_or(0) != 0
}

fn is_text_byte(b: u8) -> bool {
    b > 0x20 && b < 0x7F && b != b';' && b != b'@'
}

/// Reads the text up to `stop` from `at`, moving `at` past the stop; `false` if a non-text byte or the end comes first.
fn field(blob: &[u8], at: &mut usize, stop: u8, out: &mut String) -> bool {
    out.clear();
    while *at < blob.len() && is_text_byte(blob[*at]) {
        out.push(blob[*at] as char);
        *at += 1;
    }
    if out.is_empty() || *at >= blob.len() || blob[*at] != stop {
        return false;
    }
    *at += 1;
    true
}

/// Whether `text` is all ASCII digits, and then whether some are not `'0'`; `None` for non-numeric text.
fn count_over_zero(text: &str) -> Option<bool> {
    if !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(text.bytes().any(|b| b != b'0'))
}

/// The blob's records are `"NAME;group;n@"` in text from `RECORDS_AT`, then a lone NUL and other bytes. Reading stops
/// at the first incomplete record or non-numeric `n`.
fn unlocked(blob: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    let mut at = RECORDS_AT;
    let mut name = String::new();
    let mut group = String::new();
    let mut count = String::new();
    while at < blob.len()
        && field(blob, &mut at, b';', &mut name)
        && field(blob, &mut at, b';', &mut group)
        && field(blob, &mut at, b'@', &mut count)
    {
        let Some(over) = count_over_zero(&count) else {
            break;
        };
        if over {
            out.push(std::mem::take(&mut name));
        }
    }
    out
}

fn read_achievement(s: &gff4::Struct<'_>) -> Achievement {
    Achievement {
        index: s.i32(ACHIEVEMENT_INDEX).unwrap_or(0),
        is_new: flag(s, ACHIEVEMENT_NEW),
        online: flag(s, ACHIEVEMENT_ONLINE),
        count: s.i32(ACHIEVEMENT_COUNT).unwrap_or(0),
        date: s.string(ACHIEVEMENT_DATE).unwrap_or_default(),
    }
}

fn read_account(s: &gff4::Struct<'_>) -> Account {
    let blob = s.list_bytes(LOCAL_DATA, gff4::Type::U8).unwrap_or_default();
    Account {
        name: s.string(ACCOUNT_NAME).unwrap_or_default(),
        unlocked: unlocked(blob),
        achievements: s.structs(ACHIEVEMENTS).iter().map(read_achievement).collect(),
    }
}

/// Reads the profile in `bytes`. Returns an error if they are not a GFF4 file of type `"PSAV"` or have no root struct.
/// A field the file lacks is left empty or 0.
pub fn read(bytes: &[u8]) -> Result<Profile, ReadError> {
    let file = gff4::File::parse(bytes)?;
    let not_profile = || ReadError {
        at: 0,
        what: "a GFF4 that is no profile file",
    };
    if file.file_type() != PROFILE_TYPE {
        return Err(not_profile());
    }
    let root = file.root().ok_or_else(not_profile)?;
    Ok(Profile {
        build: root.i32(BUILD).unwrap_or(0),
        first_build: root.i32(FIRST_BUILD).unwrap_or(0),
        last_used: root.string(LAST_USED).unwrap_or_default(),
        accounts: root.structs(ACCOUNTS).iter().map(read_account).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gff4::LIST;
    use crate::gff4::test_file::{Gff4, S32, STRING, STRUCT_REFS, U8};

    fn make_profile(file_type: [u8; 4], last_used: &str) -> Vec<u8> {
        let mut b = Gff4::new(file_type, *b"V1.0");
        let root_t = b.template(
            *b"PSAV",
            &[
                (BUILD, S32, 0),
                (FIRST_BUILD, S32, 0),
                (LAST_USED, STRING, 0),
                (ACCOUNTS, 1, STRUCT_REFS),
            ],
        );
        let acct_t = b.template(
            *b"ACCT",
            &[
                (ACCOUNT_NAME, STRING, 0),
                (LOCAL_DATA, U8, LIST),
                (ACHIEVEMENTS, 2, STRUCT_REFS),
            ],
        );
        let ach_t = b.template(
            *b"ACHV",
            &[
                (ACHIEVEMENT_INDEX, S32, 0),
                (ACHIEVEMENT_NEW, U8, 0),
                (ACHIEVEMENT_ONLINE, S32, 0),
                (ACHIEVEMENT_COUNT, S32, 0),
                (ACHIEVEMENT_DATE, STRING, 0),
            ],
        );

        let root = b.add_unset(root_t);
        b.i32(root, BUILD, 105);
        b.i32(root, FIRST_BUILD, 100);
        b.string(root, LAST_USED, last_used);

        let a1 = b.add_unset(acct_t);
        b.string(a1, ACCOUNT_NAME, "default");
        let mut blob = vec![0u8; RECORDS_AT];
        blob.extend_from_slice(b"ACH_ONE;base;1@ACH_ZERO;base;0@ACH_MANY;base;002@\0junk");
        b.list(a1, LOCAL_DATA, blob.len() as u32, &blob);

        let ach = b.add_unset(ach_t);
        b.i32(ach, ACHIEVEMENT_INDEX, 7);
        b.u8(ach, ACHIEVEMENT_NEW, 1);
        b.i32(ach, ACHIEVEMENT_ONLINE, 1);
        b.i32(ach, ACHIEVEMENT_COUNT, 3);
        b.string(ach, ACHIEVEMENT_DATE, "01/02/2026");
        b.structs(a1, ACHIEVEMENTS, &[ach]);

        let a2 = b.add_unset(acct_t);
        b.string(a2, ACCOUNT_NAME, "warden");

        b.structs(root, ACCOUNTS, &[a1, a2]);
        b.bytes()
    }

    #[test]
    fn reads_profile_accounts_achievements_and_local_unlocked() {
        let p = read(&make_profile(*b"PSAV", "warden")).expect("profile");
        assert_eq!(p.build, 105);
        assert_eq!(p.first_build, 100);
        assert_eq!(p.last_used, "warden");
        assert_eq!(p.accounts.len(), 2);
        assert_eq!(p.current().map(|a| a.name.as_str()), Some("warden"));

        let first = &p.accounts[0];
        assert_eq!(first.unlocked, vec!["ACH_ONE", "ACH_MANY"]);
        assert_eq!(first.achievements.len(), 1);
        assert_eq!(
            first.achievements[0],
            Achievement {
                index: 7,
                is_new: true,
                online: true,
                count: 3,
                date: "01/02/2026".to_owned(),
            }
        );

        // Fallback to first account when last_used does not match
        let fallback = read(&make_profile(*b"PSAV", "missing")).expect("fallback");
        assert_eq!(fallback.current().map(|a| a.name.as_str()), Some("default"));
    }

    #[test]
    fn refuses_non_profile_gff4() {
        assert!(read(&make_profile(*b"WND ", "default")).is_err());
        assert!(read(b"not a gff").is_err());
    }
}
