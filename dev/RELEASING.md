# Releasing

A release is an annotated git tag `v<version>` on `master` and a GitHub release carrying the platform packages a player installs:

- **macOS:** `dist/DAOParagon-<version>-macos-<arch>.dmg` (+ `.sha256`), containing `DAOParagon.app`, `DAOParagonLauncher.app`, and an `Applications` symlink (`tools/package_macos.sh --release`).
- **Windows:** `dist/DAOParagon-<version>-windows-x64.zip` (+ `.sha256`), containing `paragon.exe`, `paragon-launcher.exe`, `README.txt`, `VERSION.txt`, and license notices (`tools/package_windows.ps1`).
- **Linux:** `dist/DAOParagon-<version>-linux-x64.tar.gz` (+ `.sha256`), containing `paragon`, `paragon-launcher`, `mods/`, `README.txt`, `VERSION.txt`, and license notices (`tools/package_linux.sh`).

The process mirrors DAOLib's and DAOElgaraShaders' (`tools/release.sh` on macOS, `tools/release.ps1` on Windows), extended with `--draft` / `--upload-only` so a single tagged release can carry artifacts built on several platforms.

## The version

`[workspace.package] version = "x.y.z"` in root `Cargo.toml` is the single source of truth; every crate in the workspace inherits `version.workspace = true`, and the app bundles, launcher About dialog, and release archives all read it from there.

The version is set on a work branch alongside `CHANGELOG.md` before merging to `master`; the release scripts do not bump it automatically.

- **patch:** bug fixes, parity fixes, and performance improvements with existing options and save formats unchanged.
- **minor:** player-facing features, new options, or major subsystem milestones.
- **major:** stable `1.0.0` milestone or breaking changes to saved settings/mod APIs.

Versions below `1.0.0` (`0.x.y`) are automatically marked `--prerelease` on GitHub.

## What release archives hold (and must never hold)

- **macOS (`.dmg`):**
  - `DAOParagon.app` (`paragon` binary, stripped, statically linked against CPU PhysX 5.9.1 and Bink-only FFmpeg 7.1.2, verified via `otool -L` to link only Apple system frameworks/libraries; built-in WASM mods freshly compiled with scrubbed paths into `Contents/Resources/mods/`)
  - `DAOParagonLauncher.app` (`paragon-launcher` binary, stripped, zero non-system dylibs)
  - `LICENSE`, `THIRD-PARTY-NOTICES.md`, `PhysX-Apache-2.0.txt`, `FFmpeg-LGPL-2.1.txt`, and `SDL3-Zlib.txt` inside each bundle's `Contents/Resources/Licenses/`
- **Windows (`.zip`):**
  - `paragon.exe` and `paragon-launcher.exe` (release profile, statically linked PhysX, FFmpeg, and FSR 3.1; no external runtime DLLs)
  - `mods/` (built-in WASM mods freshly compiled with scrubbed paths alongside `paragon.exe`)
  - `README.txt`, `VERSION.txt`, `LICENSE`, `THIRD-PARTY-NOTICES.md`, and the PhysX, FFmpeg and FidelityFX license notices (packaging stops if one is missing)
- **Linux (`.tar.gz`):**
  - `paragon` and `paragon-launcher` (stripped, statically linked PhysX, FFmpeg and SDL; they need the player's glibc to be at least that of the system they were built on)
  - `mods/`, `README.txt`, `VERSION.txt` and `Licenses/`, as on Windows
- **Zero PII or local machine paths:**
  - Release builds (native binaries and bundled WASM mods) compile with `CARGO_INCREMENTAL=0` and `--remap-path-prefix` scrubbing `CARGO_HOME`, the repo path, and the builder's home directory.
  - `tools/package_macos.sh` runs `tools/check_pii.sh --artifact` on both `.app` bundles (including bundled `.wasm` mods) and the final `.dmg`.
  - `tools/package_linux.sh` runs the same check on the staged directory before packing it.
  - `tools/package_windows.ps1` scans staged executables and bundled `.wasm` mods for the builder's username/home path and aborts if any match is found.
  - Never include `.pdb` files with unscrubbed paths, developer scratch files, `paragon.ini`, saves, or any copyrighted game files.

## macOS codesigning & Gatekeeper

By default, `tools/package_macos.sh` ad-hoc signs both app bundles (`codesign --force --deep --sign -`). When another user downloads an ad-hoc-signed `.dmg` from GitHub, macOS attaches `com.apple.quarantine` and Gatekeeper blocks first launch until the user allows it via **System Settings → Privacy & Security → Open Anyway** or runs:

```bash
xattr -dr com.apple.quarantine /Applications/DAOParagon.app /Applications/DAOParagonLauncher.app
```

To produce Apple-signed, notarized builds that open without any Gatekeeper warning (requires an Apple Developer Program account and a `Developer ID Application` certificate in the keychain):

```bash
export MACOS_SIGN_IDENTITY="Developer ID Application: <Name> (<TEAMID>)"
export MACOS_NOTARY_PROFILE="<keychain-profile-from-notarytool-store-credentials>"
./tools/package_macos.sh --release
```

When `MACOS_SIGN_IDENTITY` is set, `package_macos.sh` signs with `--options runtime --timestamp`. When `MACOS_NOTARY_PROFILE` is also set, it submits the `.dmg` to Apple via `xcrun notarytool submit --wait` and staples the notarization ticket with `xcrun stapler staple`.

## Steps to cut a release

1. **Prepare on a work branch:**
   - Set `version = "x.y.z"` in root `Cargo.toml` (if changing version).
   - Add a non-empty `## x.y.z` section at the top of `CHANGELOG.md`. That section becomes the GitHub release notes word for word, so avoid relative repository links.
   - Run full checks (`cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `python3 tools/check_ports.py`, `cargo test --workspace`, `./tools/check_pii.sh --history`).
   - Verify the release build in play on macOS, Windows and Linux (launcher + game startup, save load, graphics options, clean quit).
   - Merge to `master`.
2. **Publishing waits for the user's explicit go-ahead:** preparing a release is not permission to tag or publish it.
3. **Dry-run first** on the machine cutting the tag:
   - macOS: `./tools/release.sh --dry-run --draft`
   - Windows: `.\tools\release.ps1 -DryRun -Draft`
4. **Cut the draft release on the first platform** (example: macOS first):
   ```bash
   ./tools/release.sh --draft
   ```
   This verifies clean `master`, PII history, `check_ports.py`, tests, builds `dist/DAOParagon-x.y.z-macos-arm64.dmg` (+ `.sha256`), creates annotated tag `vx.y.z`, pushes `master` and `vx.y.z` atomically, and creates a **draft** GitHub release with `CHANGELOG.md`'s `x.y.z` notes and the macOS archive attached.
5. **Upload the second platform's archive** (example: Windows second):
   ```powershell
   git fetch --tags origin
   git checkout vx.y.z
   .\tools\release.ps1 -UploadOnly
   ```
   This builds and tests at the exact tagged commit, creates `dist\DAOParagon-x.y.z-windows-x64.zip` (+ `.sha256`), and uploads both files to the existing `vx.y.z` draft release via `gh release upload --clobber`.
6. **Upload the Linux archive.** Build it on Ubuntu 22.04 x86-64, so that it runs on any distribution with glibc 2.35 or newer. A container will do, on any machine:
   ```bash
   docker run -it --name paragon-linux --platform linux/amd64 ubuntu:22.04
   ```
   In it, install `git` and [BUILD.md's Linux prerequisites](BUILD.md#linux-setup), then:
   ```bash
   git clone --branch vx.y.z https://github.com/Whocares66-Dev/DAOParagonEngine /paragon
   /paragon/tools/package_linux.sh
   ```
   Then, outside it:
   ```bash
   docker cp paragon-linux:/paragon/dist/. dist/
   gh release upload vx.y.z dist/DAOParagon-x.y.z-linux-x64.tar.gz dist/DAOParagon-x.y.z-linux-x64.tar.gz.sha256
   ```
7. **Verify and publish:**
   - Check the draft release on GitHub: tag `vx.y.z`, prerelease badge (`0.x`), notes, every platform's archive, and `.sha256` checksums.
   - Publish via the GitHub UI or `gh release edit vx.y.z --draft=false`.
   - Never move a published tag; any fix goes out as the next patch version.

If `gh release create` fails after the atomic push, run it alone against the existing tag with `--notes-file target/release-notes-x.y.z.md` and the artifact(s) in `dist/`.
