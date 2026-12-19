//! Non-blocking native OS folder picker dialog for selecting the Dragon Age: Origins install directory.

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, TryRecvError};

/// Handle to an in-flight native folder picker running on a background thread.
pub struct FolderPickerHandle {
    rx: Mutex<Receiver<Option<PathBuf>>>,
}

impl FolderPickerHandle {
    /// Polls the background picker without blocking the UI thread.
    ///
    /// Returns `None` while the dialog is still open, `Some(Some(path))` when the user selected a folder,
    /// or `Some(None)` if the user cancelled or the picker failed.
    pub fn try_take(&self) -> Option<Option<PathBuf>> {
        let Ok(guard) = self.rx.lock() else {
            return Some(None);
        };
        match guard.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(None),
        }
    }
}

/// Opens a native OS folder selection dialog on a background thread.
pub fn spawn_folder_picker(initial_dir: Option<PathBuf>) -> FolderPickerHandle {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let picked = pick_folder_blocking(initial_dir.as_deref());
        let _ = tx.send(picked);
    });
    FolderPickerHandle { rx: Mutex::new(rx) }
}

#[cfg(target_os = "macos")]
fn pick_folder_blocking(initial_dir: Option<&std::path::Path>) -> Option<PathBuf> {
    let mut cmd = std::process::Command::new("osascript");
    if let Some(dir) = initial_dir.filter(|p| p.is_dir()) {
        cmd.args([
            "-e",
            "on run argv",
            "-e",
            "POSIX path of (choose folder with prompt \"Select your Dragon Age: Origins install folder\" default location (POSIX file (item 1 of argv)))",
            "-e",
            "end run",
            "--",
        ])
        .arg(dir);
    } else {
        cmd.args([
            "-e",
            "POSIX path of (choose folder with prompt \"Select your Dragon Age: Origins install folder\")",
        ]);
    }
    let output = cmd.output().ok()?;
    if !output.status.success() {
        return None;
    }
    parse_picked_path(&String::from_utf8_lossy(&output.stdout))
}

#[cfg(any(windows, test))]
const WINDOWS_PICKER_SCRIPT: &str = "\
[Console]::OutputEncoding=[Text.Encoding]::UTF8; \
Add-Type -AssemblyName System.Windows.Forms; \
$d = New-Object System.Windows.Forms.FolderBrowserDialog; \
$d.Description = 'Select your Dragon Age: Origins install folder'; \
if ($env:PARAGON_PICKER_DIR -and (Test-Path -LiteralPath $env:PARAGON_PICKER_DIR)) { \
    $d.SelectedPath = $env:PARAGON_PICKER_DIR \
}; \
if ($d.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) { \
    [Console]::Out.WriteLine($d.SelectedPath) \
}";

#[cfg(windows)]
fn pick_folder_blocking(initial_dir: Option<&std::path::Path>) -> Option<PathBuf> {
    use std::os::windows::process::CommandExt;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut cmd = std::process::Command::new("powershell.exe");
    cmd.creation_flags(CREATE_NO_WINDOW).args([
        "-NoProfile",
        "-NonInteractive",
        "-STA",
        "-Command",
        WINDOWS_PICKER_SCRIPT,
    ]);
    if let Some(dir) = initial_dir.filter(|p| p.is_dir()) {
        cmd.env("PARAGON_PICKER_DIR", dir);
    }
    let output = cmd.output().ok()?;
    if !output.status.success() {
        return None;
    }
    parse_picked_path(&String::from_utf8_lossy(&output.stdout))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn pick_folder_blocking(initial_dir: Option<&std::path::Path>) -> Option<PathBuf> {
    let mut zenity = std::process::Command::new("zenity");
    zenity.args([
        "--file-selection",
        "--directory",
        "--title=Select your Dragon Age: Origins install folder",
    ]);
    if let Some(dir) = initial_dir.filter(|p| p.is_dir()) {
        zenity.arg(format!("--filename={}/", dir.display()));
    }
    if let Ok(output) = zenity.output()
        && output.status.success()
    {
        return parse_picked_path(&String::from_utf8_lossy(&output.stdout));
    }

    let mut kdialog = std::process::Command::new("kdialog");
    kdialog.arg("--getexistingdirectory");
    if let Some(dir) = initial_dir.filter(|p| p.is_dir()) {
        kdialog.arg(dir);
    } else {
        kdialog.arg(".");
    }
    kdialog.args(["--title", "Select your Dragon Age: Origins install folder"]);
    let output = kdialog.output().ok()?;
    if !output.status.success() {
        return None;
    }
    parse_picked_path(&String::from_utf8_lossy(&output.stdout))
}

fn parse_picked_path(stdout: &str) -> Option<PathBuf> {
    let trimmed = stdout.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return None;
    }
    #[cfg(not(windows))]
    let normalized = if trimmed.len() > 1 {
        trimmed.trim_end_matches('/')
    } else {
        trimmed
    };
    #[cfg(windows)]
    let normalized = trimmed;
    (!normalized.is_empty()).then(|| PathBuf::from(normalized))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_picker_script_uses_utf8_and_powershell_5_compatible_dialog_properties() {
        assert!(WINDOWS_PICKER_SCRIPT.starts_with("[Console]::OutputEncoding=[Text.Encoding]::UTF8;"));
        assert!(!WINDOWS_PICKER_SCRIPT.contains("UseDescriptionForTitle"));
        assert_eq!(
            parse_picked_path("  C:\\Games\\Dragon Age — Édition\\日本語\r\n"),
            Some(PathBuf::from("C:\\Games\\Dragon Age — Édition\\日本語"))
        );
        assert_eq!(
            parse_picked_path("\u{feff}C:\\Games\\DAO\r\n"),
            Some(PathBuf::from("C:\\Games\\DAO"))
        );
    }
}
