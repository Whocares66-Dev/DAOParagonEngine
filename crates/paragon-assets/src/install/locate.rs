//! Where Dragon Age: Origins is installed: the one place its folder is looked for when nothing names it. The game,
//! the launcher, the tools, the tests and the examples all ask here.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::paths::find_ci;
#[cfg(windows)]
use crate::registry;

/// The key GOG's installer writes, named by GOG's product id of Dragon Age: Origins - Ultimate Edition. The
/// installer is 32-bit, so the key is in the registry's 32-bit view, named here in full.
#[cfg(windows)]
const GOG_GAME_KEY: &str = r"SOFTWARE\WOW6432Node\GOG.com\Games\1949616134";

/// Whether `dir` is an install of the game: it holds `packages/core`, whatever the case of the two names.
pub fn is_install(dir: &Path) -> bool {
    find_ci(&find_ci(dir, "packages"), "core").is_dir()
}

/// The install found on this machine, none where there is none: the first folder the machine records
/// ([`recorded_installs`]) that is an install ([`is_install`]).
pub fn detect_install() -> Option<PathBuf> {
    recorded_installs().into_iter().find(|dir| is_install(dir))
}

/// The install to use where nothing names one: the one found ([`detect_install`]), else the folder an install is
/// expected in ([`expected_install`]), so that what is then reported missing is a path the player can recognise.
pub fn default_install() -> PathBuf {
    detect_install().unwrap_or_else(expected_install)
}

/// The install `PARAGON_GAME` names, else [`default_install`]: what the tools, the tests and the examples open.
pub fn game_install() -> PathBuf {
    named_or(std::env::var_os("PARAGON_GAME"), default_install)
}

/// `named` as a folder where it names one (an empty value names none), else `default`'s.
fn named_or(named: Option<OsString>, default: impl FnOnce() -> PathBuf) -> PathBuf {
    named
        .filter(|name| !name.is_empty())
        .map_or_else(default, PathBuf::from)
}

/// Where an install is when nothing records another place: GOG Galaxy's own folder on Windows, and elsewhere the
/// folder `tools/unpack_dao.sh` unpacks GOG's installer into.
fn expected_install() -> PathBuf {
    #[cfg(windows)]
    {
        PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins")
    }
    #[cfg(not(windows))]
    {
        PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
            .join("Games")
            .join("Dragon Age Origins")
    }
}

/// The folders this machine records the game in, the most likely first, whether or not anything is still there. On
/// Windows: the folder GOG's installer records, the folder the game's own installer records (a Steam or a disc
/// install), then [`expected_install`]. Elsewhere there are no such records, and it is [`expected_install`] alone.
fn recorded_installs() -> Vec<PathBuf> {
    #[cfg(windows)]
    let recorded = [(GOG_GAME_KEY, "path"), (registry::BIOWARE_KEY, "Path")]
        .into_iter()
        .filter_map(|(key, value)| registry::local_machine_string(key, value))
        .map(PathBuf::from);
    #[cfg(not(windows))]
    let recorded = std::iter::empty();
    recorded.chain([expected_install()]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of the system's temporary folder, removed when dropped.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("paragon-locate-{label}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("a temporary folder");
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A folder is an install when it holds `packages/core`, in any case; a folder without it, a file and a missing
    /// folder are not.
    #[test]
    fn an_install_is_a_folder_holding_packages_core() {
        let empty = TempDir::new("empty");
        assert!(!is_install(&empty.0), "an empty folder");
        assert!(!is_install(&empty.0.join("missing")), "a missing folder");

        let packages_only = TempDir::new("packages-only");
        std::fs::create_dir_all(packages_only.0.join("packages")).unwrap();
        assert!(!is_install(&packages_only.0), "packages without core");

        let core_is_a_file = TempDir::new("core-file");
        std::fs::create_dir_all(core_is_a_file.0.join("packages")).unwrap();
        std::fs::write(core_is_a_file.0.join("packages").join("core"), b"").unwrap();
        assert!(!is_install(&core_is_a_file.0), "core a file, not a folder");

        let install = TempDir::new("install");
        std::fs::create_dir_all(install.0.join("Packages").join("Core")).unwrap();
        assert!(is_install(&install.0), "Packages/Core in another case");
    }

    /// PARAGON_GAME's folder is taken when it names one; unset or empty, the default is.
    #[test]
    fn a_named_folder_is_taken_before_the_default() {
        let default = || PathBuf::from("default");
        assert_eq!(named_or(Some("named".into()), default), PathBuf::from("named"));
        assert_eq!(named_or(Some(OsString::new()), default), PathBuf::from("default"));
        assert_eq!(named_or(None, default), PathBuf::from("default"));
    }

    /// The folders recorded end with the expected one, so the default is a real path even where nothing is recorded,
    /// and what is detected is always an install.
    #[test]
    fn the_expected_folder_is_the_last_looked_in_and_only_an_install_is_detected() {
        assert_eq!(recorded_installs().last(), Some(&expected_install()));
        assert!(detect_install().is_none_or(|dir| is_install(&dir)));
    }
}
