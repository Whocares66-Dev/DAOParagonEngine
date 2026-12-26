<#
.SYNOPSIS
    Package Windows x64 release binaries into dist\DAOParagon-<version>-windows-x64.zip (+ .sha256).

.DESCRIPTION
    Builds `paragon.exe` and `paragon-launcher.exe` in release mode with scrubbed source paths
    (`--remap-path-prefix`), verifies that no local user paths leak into the binaries, and packs a
    self-contained zip archive with licenses, VERSION.txt, and README.txt (dev/RELEASING.md).

        .\tools\package_windows.ps1
        .\tools\package_windows.ps1 -NoBuild
        .\tools\package_windows.ps1 -Version 0.1.0 -OutDir dist

.PARAMETER OutDir
    Output directory (default: <repo>\dist).

.PARAMETER Version
    Override version label in the zip filename (defaults to Cargo.toml [workspace.package] version).

.PARAMETER NoBuild
    Reuse existing target\release\{paragon,paragon-launcher}.exe binaries.
#>
[CmdletBinding()]
param(
    [string] $OutDir = '',
    [string] $Version = '',
    [switch] $NoBuild
)

$ErrorActionPreference = 'Stop'

$repo = Split-Path -Parent $PSScriptRoot
if (-not $OutDir) { $OutDir = Join-Path $repo 'dist' }

$cargoToml = Get-Content (Join-Path $repo 'Cargo.toml') -Raw
if ($cargoToml -notmatch '(?m)^version\s*=\s*"([^"]+)"') {
    throw 'Cannot read workspace version from Cargo.toml'
}
$crateVersion = $Matches[1]
if (-not $Version) { $Version = $crateVersion }

$gitHash = (git -C $repo rev-parse --short HEAD 2>$null).Trim()
if (-not $gitHash) { $gitHash = $Version }
$dirty = git -C $repo status --porcelain --untracked-files=no
if ($dirty) { $gitHash = "$gitHash-dirty" }

if (-not $NoBuild) {
    Write-Host 'Building Windows release binaries (paragon + paragon-launcher) with scrubbed paths...' -ForegroundColor Cyan
    $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
    $remap = "--remap-path-prefix=$cargoHome=/cargo --remap-path-prefix=$repo=/paragon"
    if ($env:USERPROFILE) {
        $remap = "$remap --remap-path-prefix=$($env:USERPROFILE)=/build"
    }

    $prevIncremental = $env:CARGO_INCREMENTAL
    $prevRustflags = $env:RUSTFLAGS
    $prevNoSccache = $env:PARAGON_NO_SCCACHE
    try {
        # sccache cannot start rustc once its command line passes Windows' length limit (os error 206).
        $env:PARAGON_NO_SCCACHE = '1'
        $env:CARGO_INCREMENTAL = '0'
        $env:RUSTFLAGS = if ($prevRustflags) { "$prevRustflags $remap" } else { $remap }
        & pwsh -NoProfile -File (Join-Path $PSScriptRoot 'build.ps1') build --release -p paragon
        if ($LASTEXITCODE -ne 0) { throw 'cargo build --release -p paragon failed' }
        & pwsh -NoProfile -File (Join-Path $PSScriptRoot 'build.ps1') build --release -p paragon-launcher
        if ($LASTEXITCODE -ne 0) { throw 'cargo build --release -p paragon-launcher failed' }
    }
    finally {
        if ($null -eq $prevIncremental) { Remove-Item Env:CARGO_INCREMENTAL -ErrorAction SilentlyContinue }
        else { $env:CARGO_INCREMENTAL = $prevIncremental }
        if ($null -eq $prevRustflags) { Remove-Item Env:RUSTFLAGS -ErrorAction SilentlyContinue }
        else { $env:RUSTFLAGS = $prevRustflags }
        $env:PARAGON_NO_SCCACHE = $prevNoSccache
    }

    Write-Host 'Building bundled WASM mods with scrubbed paths...' -ForegroundColor Cyan
    & pwsh -NoProfile -File (Join-Path $PSScriptRoot 'build_wasm_mod.ps1') -All
    if ($LASTEXITCODE -ne 0) { throw 'build_wasm_mod.ps1 -All failed' }
}

$targetRoot = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $repo 'target' }
$gameBin = Join-Path $targetRoot 'release\paragon.exe'
$launcherBin = Join-Path $targetRoot 'release\paragon-launcher.exe'

foreach ($bin in @($gameBin, $launcherBin)) {
    if (-not (Test-Path $bin)) {
        throw "Missing release binary: $bin (run without -NoBuild)"
    }
}

# Collect bundled mod .wasm binaries so they are verified and PII-audited before zipping.
$modsSrc = Join-Path $repo 'mods'
$bundledWasmBins = @()
if (Test-Path $modsSrc) {
    foreach ($modDir in Get-ChildItem -Path $modsSrc -Directory) {
        if (-not (Test-Path (Join-Path $modDir.FullName 'modinfo.json'))) { continue }
        $wasms = @(Get-ChildItem -Path $modDir.FullName -Filter '*.wasm' -File)
        if ((Test-Path (Join-Path $modDir.FullName 'Cargo.toml')) -and $wasms.Count -eq 0) {
            throw "Missing compiled .wasm for mod '$($modDir.Name)' (run without -NoBuild or run .\tools\build_wasm_mod.ps1 -All)"
        }
        foreach ($w in $wasms) { $bundledWasmBins += $w.FullName }
    }
}

# Hardline PII & local-path audit on release executables and bundled WASM mods before zipping.
$forbidden = @()
if ($env:USERPROFILE -and $env:USERPROFILE.Length -ge 4) { $forbidden += $env:USERPROFILE }
if ($env:USERNAME -and $env:USERNAME.Length -ge 4) { $forbidden += $env:USERNAME }
$utf8 = [Text.Encoding]::UTF8
$utf16 = [Text.Encoding]::Unicode
foreach ($bin in (@($gameBin, $launcherBin) + $bundledWasmBins)) {
    $raw = [IO.File]::ReadAllBytes($bin)
    $ascii = [Text.Encoding]::Latin1.GetString($raw)
    foreach ($needle in $forbidden) {
        if ($ascii.IndexOf($needle, [StringComparison]::OrdinalIgnoreCase) -ge 0) {
            throw "PII CHECK FAILED [$bin]: found local path/user token in binary"
        }
        $wide = $utf16.GetString($raw)
        if ($wide.IndexOf($needle, [StringComparison]::OrdinalIgnoreCase) -ge 0) {
            throw "PII CHECK FAILED [$bin]: found UTF-16 local path/user token in binary"
        }
    }
}

New-Item -ItemType Directory -Force $OutDir | Out-Null
$stage = Join-Path ([IO.Path]::GetTempPath()) "paragon-win-stage-$PID"
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force $stage | Out-Null
$licensesDir = Join-Path $stage 'Licenses'
New-Item -ItemType Directory -Force $licensesDir | Out-Null

try {
    Copy-Item $gameBin (Join-Path $stage 'paragon.exe')
    Copy-Item $launcherBin (Join-Path $stage 'paragon-launcher.exe')

    # Bundle built-in mods (`mods/*` containing `modinfo.json`) alongside paragon.exe so they need
    # no Documents setup; players turn them on under Downloadable Content -> Paragon Mods (user mods in
    # Documents\BioWare\Dragon Age\Paragon\Mods\ override).
    $modsSrc = Join-Path $repo 'mods'
    if (Test-Path $modsSrc) {
        foreach ($modDir in Get-ChildItem -Path $modsSrc -Directory) {
            $manifestPath = Join-Path $modDir.FullName 'modinfo.json'
            if (-not (Test-Path $manifestPath)) { continue }
            $dstMod = Join-Path (Join-Path $stage 'mods') $modDir.Name
            New-Item -ItemType Directory -Force $dstMod | Out-Null
            Copy-Item $manifestPath (Join-Path $dstMod 'modinfo.json')
            foreach ($wasm in Get-ChildItem -Path $modDir.FullName -Filter '*.wasm' -File) {
                Copy-Item $wasm.FullName (Join-Path $dstMod $wasm.Name)
            }
            $meta = Get-Content $manifestPath -Raw | ConvertFrom-Json
            if ($meta.image) {
                $imgSrc = Join-Path $modDir.FullName $meta.image
                if (Test-Path $imgSrc) {
                    $imgDst = Join-Path $dstMod $meta.image
                    New-Item -ItemType Directory -Force (Split-Path -Parent $imgDst) | Out-Null
                    Copy-Item $imgSrc $imgDst
                }
            }
            $overrideSrc = Join-Path $modDir.FullName 'override'
            if (Test-Path $overrideSrc) {
                Copy-Item -Recurse $overrideSrc (Join-Path $dstMod 'override')
            }
            $translationsSrc = Join-Path $modDir.FullName 'translations'
            if (Test-Path $translationsSrc) {
                Copy-Item -Recurse $translationsSrc (Join-Path $dstMod 'translations')
            }
        }
    }

    # Paragon's licence and those of the libraries it links statically. vcpkg builds FFmpeg on Windows, so its notice
    # comes from licenses\, not from ..\native-build as on macOS and Linux.
    $nativeBuild = Join-Path (Split-Path -Parent $repo) 'native-build'
    $fidelityFx = Get-ChildItem -Path (Join-Path $nativeBuild 'fsr3-*\licenses\FidelityFX-MIT.txt') -File -ErrorAction SilentlyContinue |
        Select-Object -First 1
    if (-not $fidelityFx) { throw "FidelityFX-MIT.txt not found under $nativeBuild (is the Vulkan SDK installed?)" }
    Copy-Item (Join-Path $repo 'LICENSE'), (Join-Path $repo 'THIRD-PARTY-NOTICES.md'), $fidelityFx.FullName $licensesDir
    Copy-Item (Join-Path $repo 'licenses\PhysX-Apache-2.0.txt'), (Join-Path $repo 'licenses\SDL3-Zlib.txt') $licensesDir
    Copy-Item (Join-Path $repo 'licenses\LGPL-2.1.txt') (Join-Path $licensesDir 'FFmpeg-LGPL-2.1.txt')

    [IO.File]::WriteAllText(
        (Join-Path $stage 'VERSION.txt'),
        "DAOParagon $Version ($gitHash)`n",
        [Text.UTF8Encoding]::new($false)
    )

    $readme = @"
DAOParagonEngine $Version (Windows x64)
======================================

Requirements:
  - A legally owned copy of Dragon Age: Origins (GOG, Steam, or EA App)
  - 64-bit Windows 10/11 with a Vulkan-capable GPU

Running:
  - Launch paragon.exe directly. Paragon auto-detects standard GOG, Steam, and
    EA App installs and shares Documents\BioWare\Dragon Age\ saves and mods.
  - Launch paragon-launcher.exe whenever you want to pick a custom install path
    or adjust display/graphics/audio settings before starting the game.

Notes:
  - Unsigned open-source binaries may trigger Windows SmartScreen on first run
    ("More info" -> "Run anyway").
  - License and third-party attributions are in the Licenses\ folder.
  - Source and issue tracker: https://github.com/Whocares66-Dev/daoparagonengine
"@
    [IO.File]::WriteAllText((Join-Path $stage 'README.txt'), "$readme`n", [Text.UTF8Encoding]::new($false))

    $zipName = "DAOParagon-$Version-windows-x64.zip"
    $zipPath = Join-Path $OutDir $zipName
    $shaPath = "$zipPath.sha256"
    if (Test-Path $zipPath) { Remove-Item -Force $zipPath }
    if (Test-Path $shaPath) { Remove-Item -Force $shaPath }

    Write-Host "Creating archive: $zipPath..." -ForegroundColor Cyan
    Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $zipPath -CompressionLevel Optimal

    $hash = (Get-FileHash -Path $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()
    [IO.File]::WriteAllText($shaPath, "$hash  $zipName`n", [Text.UTF8Encoding]::new($false))

    $sizeMb = [Math]::Round((Get-Item $zipPath).Length / 1MB, 1)
    Write-Host "Built archive: $zipPath (${sizeMb} MB)" -ForegroundColor Green
    Write-Host "SHA-256: $hash  $zipName"
}
finally {
    if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
}
