//! Dragon Age: Origins install directory validation and sibling `paragon` process launching.

use std::path::{Path, PathBuf};

use crate::i18n::Catalog;

/// Details discovered inside a valid Dragon Age: Origins install directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallDetails {
    /// Whether `bin_ship/DAOrigins.exe` exists (required for encrypted DLC key reading & native tools).
    pub has_exe: bool,
    /// Whether `Addins/dao_prc_ep_1` exists (Dragon Age: Origins — Awakening expansion).
    pub has_awakening: bool,
    /// Number of additional add-in directories under `Addins/` besides `dao_prc_ep_1`.
    pub other_addins: usize,
}

/// Live validation result for a candidate Dragon Age: Origins install folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallStatus {
    /// No install folder configured yet.
    Unset,
    /// Configured path does not exist or is not a directory.
    MissingDir,
    /// Directory exists, but does not contain `packages/core`.
    InvalidDir,
    /// Valid Dragon Age: Origins installation.
    Valid(InstallDetails),
}

impl InstallStatus {
    /// Returns `true` when the configured folder is a valid Dragon Age: Origins installation.
    pub fn is_valid(&self) -> bool {
        matches!(self, Self::Valid(_))
    }

    /// Human-readable status badge text in English.
    pub fn summary(&self) -> String {
        self.summary_in(&Catalog::english())
    }

    /// Human-readable status badge text localized via `catalog`.
    pub fn summary_in(&self, catalog: &Catalog) -> String {
        match self {
            Self::Unset => catalog
                .tr("Select your Dragon Age: Origins install folder in Configure")
                .to_owned(),
            Self::MissingDir => catalog
                .tr("Install folder not found — select your Dragon Age: Origins folder in Configure")
                .to_owned(),
            Self::InvalidDir => catalog
                .tr("Missing packages/core — select a valid Dragon Age: Origins install folder")
                .to_owned(),
            Self::Valid(details) => format_valid_summary(details, catalog),
        }
    }
}

fn format_valid_summary(details: &InstallDetails, catalog: &Catalog) -> String {
    let addin_text = |count: usize| -> String {
        let num = count.to_string();
        if count == 1 {
            catalog.trf("{0} add-in", &[&num])
        } else {
            catalog.trf("{0} add-ins", &[&num])
        }
    };
    if details.has_awakening && details.other_addins > 0 {
        let addins = addin_text(details.other_addins);
        return if details.has_exe {
            catalog.trf("Install Ready (Awakening + {0})", &[&addins])
        } else {
            catalog.trf("Install Ready (Awakening + {0}, no DAOrigins.exe)", &[&addins])
        };
    }
    let mut parts: Vec<String> = Vec::new();
    if details.has_awakening {
        parts.push(catalog.tr("Awakening").to_owned());
    }
    if details.other_addins > 0 {
        parts.push(addin_text(details.other_addins));
    }
    if !details.has_exe {
        parts.push(catalog.tr("no DAOrigins.exe").to_owned());
    }
    if parts.is_empty() {
        catalog.tr("Install Ready").to_owned()
    } else {
        let joined = parts.join(", ");
        catalog.trf("Install Ready ({0})", &[&joined])
    }
}

/// Validates a candidate Dragon Age: Origins installation folder (case-insensitively).
pub fn validate_install(dir: &Path) -> InstallStatus {
    if dir.as_os_str().is_empty() {
        return InstallStatus::Unset;
    }
    if !dir.is_dir() {
        return InstallStatus::MissingDir;
    }
    if !paragon_assets::is_install(dir) {
        return InstallStatus::InvalidDir;
    }

    let has_exe = find_path_ci(dir, &["bin_ship", "DAOrigins.exe"]).is_some_and(|p| p.is_file());
    let mut has_awakening = false;
    let mut other_addins = 0usize;

    if let Some(addins_dir) = find_child_ci(dir, "Addins").filter(|p| p.is_dir())
        && let Ok(entries) = std::fs::read_dir(addins_dir)
    {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let name = entry.file_name();
            if name.to_string_lossy().eq_ignore_ascii_case("dao_prc_ep_1") {
                has_awakening = true;
            } else {
                other_addins += 1;
            }
        }
    }

    InstallStatus::Valid(InstallDetails {
        has_exe,
        has_awakening,
        other_addins,
    })
}

/// Validated executable + game directory ready to launch once the launcher window closes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchPlan {
    pub binary: PathBuf,
    pub game_dir: PathBuf,
}

/// Resolves the `paragon` game executable next to `current_exe`, inside a sibling macOS `DAOParagon.app` bundle
/// (when launched from `DAOParagonLauncher.app`), or falling back to `"paragon"` on `PATH`.
pub fn resolve_paragon_binary(current_exe: Option<&Path>) -> PathBuf {
    #[cfg(target_os = "macos")]
    let installed_app = Some(Path::new("/Applications/DAOParagon.app/Contents/MacOS/paragon"));
    #[cfg(not(target_os = "macos"))]
    let installed_app: Option<&Path> = None;
    resolve_paragon_binary_with_fallback(current_exe, installed_app)
}

fn resolve_paragon_binary_with_fallback(current_exe: Option<&Path>, installed_app: Option<&Path>) -> PathBuf {
    let binary_name = if cfg!(windows) { "paragon.exe" } else { "paragon" };
    if let Some(dir) = current_exe.and_then(Path::parent) {
        let sibling = dir.join(binary_name);
        if sibling.is_file() {
            return sibling;
        }
        // Separate macOS app bundles: `<parent>/DAOParagonLauncher.app/Contents/MacOS/paragon-launcher`
        // resolves `<parent>/DAOParagon.app/Contents/MacOS/paragon`.
        if let Some(apps_dir) = dir.parent().and_then(Path::parent).and_then(Path::parent) {
            let bundle_bin = apps_dir
                .join("DAOParagon.app")
                .join("Contents")
                .join("MacOS")
                .join(binary_name);
            if bundle_bin.is_file() {
                return bundle_bin;
            }
        }
    }
    if let Some(installed) = installed_app
        && installed.is_file()
    {
        return installed.to_path_buf();
    }
    PathBuf::from(binary_name)
}

/// Resolves and verifies that the `paragon` executable can be located before closing the launcher window.
pub fn prepare_launch(game_dir: &Path) -> Result<LaunchPlan, String> {
    prepare_launch_in(game_dir, &Catalog::english())
}

/// Like [`prepare_launch`], localizing error text via `catalog`.
pub fn prepare_launch_in(game_dir: &Path, catalog: &Catalog) -> Result<LaunchPlan, String> {
    let current_exe = std::env::current_exe().ok();
    let binary = resolve_paragon_binary(current_exe.as_deref());
    let found = if binary.components().count() > 1 {
        binary.is_file()
    } else {
        std::env::var_os("PATH")
            .is_some_and(|paths| std::env::split_paths(&paths).any(|dir| dir.join(&binary).is_file()))
    };
    if !found {
        let display = binary.display().to_string();
        return Err(catalog.trf("Could not find {0} next to the launcher or on PATH", &[&display]));
    }
    Ok(LaunchPlan {
        binary,
        game_dir: game_dir.to_path_buf(),
    })
}

/// Returns `true` when `binary` resides inside a macOS `.app` bundle (`<App>.app/Contents/MacOS/<exe>`).
#[cfg(any(target_os = "macos", test))]
fn is_macos_app_bundle_binary(binary: &Path) -> bool {
    let Some(macos_dir) = binary.parent() else {
        return false;
    };
    let Some(contents_dir) = macos_dir.parent() else {
        return false;
    };
    let Some(app_dir) = contents_dir.parent() else {
        return false;
    };
    macos_dir.file_name().is_some_and(|n| n == "MacOS")
        && contents_dir.file_name().is_some_and(|n| n == "Contents")
        && app_dir.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
}

/// Launches `paragon` after the launcher window has closed, passing `PARAGON_GAME` when `game_dir` is non-empty
/// and inheriting `PARAGON_OPTIONS`.
///
/// When launching a macOS `.app` bundle (`DAOParagon.app/Contents/MacOS/paragon`), spawns a fresh child process
/// so LaunchServices gives `DAOParagon.app` its own Dock icon, bundle identity, and menu bar title instead of
/// keeping `DAOParagonLauncher.app`'s Dock tile via in-place `exec()`.
///
/// On other Unix setups (e.g., raw binaries on Linux or from a terminal), `exec` replaces the launcher process
/// in-place so the game inherits foreground focus and stdout/stderr.
pub fn exec_paragon(plan: &LaunchPlan) -> Result<(), String> {
    let mut command = std::process::Command::new(&plan.binary);
    if !plan.game_dir.as_os_str().is_empty() {
        command.env("PARAGON_GAME", &plan.game_dir);
    }
    #[cfg(target_os = "macos")]
    if is_macos_app_bundle_binary(&plan.binary) {
        return command
            .spawn()
            .map(|_child| ())
            .map_err(|err| format!("Could not launch {}: {err}", plan.binary.display()));
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let err = command.exec();
        Err(format!("Could not launch {}: {err}", plan.binary.display()))
    }
    #[cfg(not(unix))]
    {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
            command.creation_flags(CREATE_NEW_PROCESS_GROUP);
        }
        command
            .spawn()
            .map(|_child| ())
            .map_err(|err| format!("Could not launch {}: {err}", plan.binary.display()))
    }
}

fn find_path_ci(root: &Path, segments: &[&str]) -> Option<PathBuf> {
    let mut current = root.to_path_buf();
    for segment in segments {
        current = find_child_ci(&current, segment)?;
    }
    Some(current)
}

fn find_child_ci(dir: &Path, target: &str) -> Option<PathBuf> {
    let direct = dir.join(target);
    if direct.exists() {
        return Some(direct);
    }
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy().eq_ignore_ascii_case(target) {
            return Some(entry.path());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            static SEQ: AtomicU64 = AtomicU64::new(0);
            let seq = SEQ.fetch_add(1, Ordering::Relaxed);
            let dir =
                std::env::temp_dir().join(format!("paragon-launcher-install-{label}-{}-{seq}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("create temp dir");
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn validator_classifies_unset_missing_invalid_base_and_gog_ue_installs() {
        // Unset
        assert_eq!(validate_install(Path::new("")), InstallStatus::Unset);
        assert!(!InstallStatus::Unset.is_valid());

        // Missing directory
        let missing = std::env::temp_dir().join("paragon-launcher-definitely-nonexistent-dir-999999");
        assert_eq!(validate_install(&missing), InstallStatus::MissingDir);

        // Existing directory without packages/core
        let invalid = TempDir::new("invalid");
        assert_eq!(validate_install(&invalid.0), InstallStatus::InvalidDir);

        // Valid base directory (case-insensitive Packages/Core, no DAOrigins.exe)
        let base = TempDir::new("base");
        std::fs::create_dir_all(base.0.join("Packages").join("Core")).unwrap();
        let base_status = validate_install(&base.0);
        assert_eq!(
            base_status,
            InstallStatus::Valid(InstallDetails {
                has_exe: false,
                has_awakening: false,
                other_addins: 0,
            })
        );
        assert!(base_status.is_valid());
        assert_eq!(base_status.summary(), "Install Ready (no DAOrigins.exe)");

        // Valid GOG Ultimate Edition directory with DAOrigins.exe, Awakening, and 3 add-ins
        let gog = TempDir::new("gog-ue");
        std::fs::create_dir_all(gog.0.join("packages").join("core")).unwrap();
        std::fs::create_dir_all(gog.0.join("bin_ship")).unwrap();
        std::fs::write(gog.0.join("bin_ship").join("daorigins.exe"), b"MZ").unwrap();
        std::fs::create_dir_all(gog.0.join("Addins").join("DAO_PRC_EP_1")).unwrap();
        std::fs::create_dir_all(gog.0.join("Addins").join("dao_prc_cp_1")).unwrap();
        std::fs::create_dir_all(gog.0.join("Addins").join("dao_prc_cp_2")).unwrap();
        std::fs::create_dir_all(gog.0.join("Addins").join("dao_prc_nrx_1")).unwrap();

        let gog_status = validate_install(&gog.0);
        assert_eq!(
            gog_status,
            InstallStatus::Valid(InstallDetails {
                has_exe: true,
                has_awakening: true,
                other_addins: 3,
            })
        );
        assert_eq!(gog_status.summary(), "Install Ready (Awakening + 3 add-ins)");
    }

    #[test]
    fn resolve_paragon_binary_prefers_sibling_and_falls_back_to_path() {
        let dir = TempDir::new("binary");
        let fake_launcher = dir.0.join("paragon-launcher");
        let binary_name = if cfg!(windows) { "paragon.exe" } else { "paragon" };

        // Without sibling or installed app present -> falls back to bare binary name on PATH.
        assert_eq!(
            resolve_paragon_binary_with_fallback(Some(&fake_launcher), None),
            PathBuf::from(binary_name)
        );

        // With sibling present -> resolves sibling path directly.
        let sibling = dir.0.join(binary_name);
        std::fs::write(&sibling, b"bin").unwrap();
        assert_eq!(
            resolve_paragon_binary_with_fallback(Some(&fake_launcher), None),
            sibling
        );
    }

    #[test]
    fn resolve_paragon_binary_finds_sibling_macos_app_bundle() {
        let root = TempDir::new("macos-bundles");
        let binary_name = if cfg!(windows) { "paragon.exe" } else { "paragon" };
        let launcher_bin = root
            .0
            .join("DAOParagonLauncher.app")
            .join("Contents")
            .join("MacOS")
            .join("paragon-launcher");
        let game_bin = root
            .0
            .join("DAOParagon.app")
            .join("Contents")
            .join("MacOS")
            .join(binary_name);
        std::fs::create_dir_all(launcher_bin.parent().unwrap()).unwrap();
        std::fs::create_dir_all(game_bin.parent().unwrap()).unwrap();
        std::fs::write(&launcher_bin, b"launcher").unwrap();
        std::fs::write(&game_bin, b"game").unwrap();

        assert_eq!(resolve_paragon_binary(Some(&launcher_bin)), game_bin);
        assert!(is_macos_app_bundle_binary(&game_bin));
        assert!(!is_macos_app_bundle_binary(Path::new("/usr/local/bin/paragon")));
    }
}
