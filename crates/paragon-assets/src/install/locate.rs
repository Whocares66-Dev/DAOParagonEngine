//! Where Dragon Age: Origins is installed: the one place its folder is looked for when nothing names it. The game,
//! the launcher, the tools, the tests and the examples all ask here.

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::paths::find_ci;
#[cfg(windows)]
use crate::registry;

/// GOG Galaxy registry key for Dragon Age: Origins - Ultimate Edition (32-bit view).
#[cfg(windows)]
const GOG_GAME_KEY: &str = r"SOFTWARE\WOW6432Node\GOG.com\Games\1949616134";
/// Steam Ultimate Edition uninstall registry key (app 47810).
#[cfg(windows)]
const STEAM_UE_KEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Steam App 47810";
/// Steam Standard Edition uninstall registry key (app 17450).
#[cfg(windows)]
const STEAM_STD_KEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Steam App 17450";
/// EA App / Origin uninstall registry key for Dragon Age: Origins.
#[cfg(windows)]
const EA_UNINSTALL_KEY: &str =
    r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\{AEC81925-9C76-4707-84A9-40696C613ED3}";
/// Steam client installation key (32-bit view), used to locate `steamapps/libraryfolders.vdf`.
#[cfg(windows)]
const STEAM_CLIENT_KEY: &str = r"SOFTWARE\WOW6432Node\Valve\Steam";

const STEAM_GAME_DIRS: [&str; 2] = ["Dragon Age Ultimate Edition", "Dragon Age Origins"];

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

/// Where an install is when nothing records another place: GOG Galaxy's default folder on Windows, and elsewhere the
/// folder `tools/unpack_dao.sh` unpacks into.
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

/// Parses `"path"` entries from a Steam `libraryfolders.vdf` file, unescaping VDF `\\` and `\"` sequences.
fn parse_steam_library_paths(vdf: &str) -> Vec<PathBuf> {
    let mut libs = Vec::new();
    for line in vdf.lines() {
        let tokens = parse_vdf_quoted_tokens(line);
        if tokens.len() >= 2 && tokens[0].eq_ignore_ascii_case("path") && !tokens[1].is_empty() {
            libs.push(PathBuf::from(&tokens[1]));
        }
    }
    libs
}

fn parse_vdf_quoted_tokens(line: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut chars = line.chars();
    while let Some(ch) = chars.next() {
        if ch != '"' {
            continue;
        }
        let mut out = String::new();
        while let Some(c) = chars.next() {
            if c == '\\' {
                if let Some(escaped) = chars.next() {
                    out.push(escaped);
                }
            } else if c == '"' {
                break;
            } else {
                out.push(c);
            }
        }
        tokens.push(out);
    }
    tokens
}

fn steam_install_candidates(steam_roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut libraries: Vec<PathBuf> = Vec::new();
    for root in steam_roots {
        libraries.push(root.clone());
        let vdf_path = find_ci(&find_ci(root, "steamapps"), "libraryfolders.vdf");
        if let Ok(contents) = std::fs::read_to_string(vdf_path) {
            libraries.extend(parse_steam_library_paths(&contents));
        }
    }
    let mut out = Vec::new();
    for lib in libraries {
        let common = find_ci(&find_ci(&lib, "steamapps"), "common");
        for game_dir in STEAM_GAME_DIRS {
            out.push(common.join(game_dir));
        }
    }
    out
}

fn dedup_paths(paths: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for path in paths {
        let normalized = path.to_string_lossy().trim_end_matches(['/', '\\']).replace('\\', "/");
        if normalized.is_empty() {
            continue;
        }
        let key = if cfg!(windows) {
            normalized.to_ascii_lowercase()
        } else {
            normalized
        };
        if seen.insert(key) {
            out.push(path);
        }
    }
    out
}

/// Candidate game install folders across GOG, Steam (including `libraryfolders.vdf`), and EA App / Origin,
/// in priority order and deduplicated.
fn recorded_installs() -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    #[cfg(windows)]
    {
        for (key, value) in [
            (GOG_GAME_KEY, "path"),
            (STEAM_UE_KEY, "InstallLocation"),
            (STEAM_STD_KEY, "InstallLocation"),
            (registry::BIOWARE_KEY, "Path"),
            (EA_UNINSTALL_KEY, "InstallLocation"),
        ] {
            if let Some(dir) = registry::local_machine_string(key, value) {
                candidates.push(PathBuf::from(dir));
            }
        }
        let mut steam_roots = Vec::new();
        if let Some(dir) = registry::local_machine_string(STEAM_CLIENT_KEY, "InstallPath") {
            steam_roots.push(PathBuf::from(dir));
        }
        steam_roots.push(PathBuf::from(r"C:\Program Files (x86)\Steam"));
        candidates.extend(steam_install_candidates(&steam_roots));
        candidates.push(PathBuf::from(r"C:\GOG Games\Dragon Age Origins"));
        candidates.push(PathBuf::from(r"C:\Program Files\EA Games\Dragon Age"));
        candidates.push(PathBuf::from(r"C:\Program Files (x86)\Origin Games\Dragon Age"));
    }
    #[cfg(target_os = "macos")]
    {
        let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
        if !home.as_os_str().is_empty() {
            let steam_roots = [home.join("Library/Application Support/Steam")];
            candidates.extend(steam_install_candidates(&steam_roots));
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
        if !home.as_os_str().is_empty() {
            // The distribution's package, then Flatpak's and Snap's.
            let steam_roots = [
                ".local/share/Steam",
                ".steam/steam",
                ".var/app/com.valvesoftware.Steam/.local/share/Steam",
                "snap/steam/common/.local/share/Steam",
            ]
            .map(|root| home.join(root));
            candidates.extend(steam_install_candidates(&steam_roots));
            // Heroic Games Launcher's default folder for a GOG game, under the name GOG gives this one.
            candidates.push(home.join("Games/Heroic/Dragon Age Origins"));
        }
    }
    candidates.push(expected_install());
    dedup_paths(candidates)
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

    /// `libraryfolders.vdf` unescapes Windows paths and extracts every Steam library root.
    #[test]
    fn parses_steam_library_folders_vdf() {
        let vdf = r#"
"libraryfolders"
{
	"0"
	{
		"path"		"C:\\Program Files (x86)\\Steam"
		"label"		""
	}
	"1"
	{
		"path"		"E:\\SteamLibrary"
		"apps"
		{
			"47810"		"24000000000"
		}
	}
}
"#;
        assert_eq!(
            parse_steam_library_paths(vdf),
            vec![
                PathBuf::from(r"C:\Program Files (x86)\Steam"),
                PathBuf::from(r"E:\SteamLibrary"),
            ]
        );
    }

    /// Deduplication collapses identical paths (including trailing-slash variants) while preserving priority order.
    #[test]
    fn dedup_preserves_order_and_collapses_trailing_slashes() {
        let deduped = dedup_paths([
            PathBuf::from(r"C:\Games\DAO\"),
            PathBuf::from(r"C:\Games\DAO"),
            PathBuf::from(r"E:\SteamLibrary\DAO"),
        ]);
        assert_eq!(
            deduped,
            vec![PathBuf::from(r"C:\Games\DAO\"), PathBuf::from(r"E:\SteamLibrary\DAO")]
        );
    }

    /// Recorded candidates always include the expected fallback folder and only ever detect a valid install.
    #[test]
    fn expected_folder_is_searched_and_only_valid_installs_are_detected() {
        let expected = expected_install();
        assert!(
            recorded_installs()
                .iter()
                .any(|dir| dedup_paths([dir.clone(), expected.clone()]).len() == 1),
            "expected fallback folder must be present among recorded install candidates"
        );
        assert!(detect_install().is_none_or(|dir| is_install(&dir)));
    }
}
