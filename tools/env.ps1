# Dot-sourced by build.ps1 and check.ps1: Visual Studio's x64 developer
# environment (cl, and the CMake and Ninja crates/daolib-sys/build.rs runs to
# build DAOLib's core and the shim), cargo on PATH, and vcpkg's root.

function Import-VcVars {
    if ($env:VSCMD_ARG_TGT_ARCH -eq 'x64') { return }
    $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
    $vs = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    if (-not $vs) { throw 'No Visual Studio with the C++ x64 tools found.' }
    $vcvars = Join-Path $vs 'VC\Auxiliary\Build\vcvarsall.bat'
    # `set` after vcvarsall dumps the whole environment; replay it into this session. vcvarsall
    # looks for vswhere on PATH first and says so on stderr when it isn't: harmless.
    cmd /c "`"$vcvars`" amd64 >nul 2>nul && set" | ForEach-Object {
        if ($_ -match '^([^=]+)=(.*)$') { Set-Item -Path "env:$($Matches[1])" -Value $Matches[2] }
    }
}

Import-VcVars
$cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
if (-not ($env:Path -split ';' -contains $cargoBin)) { $env:Path = "$cargoBin;$env:Path" }
# vcvarsall points VCPKG_ROOT at Visual Studio's own vcpkg, but the native tree is configured with a
# standalone one, and a configure with the other reinstalls and loses the packages (#43): the
# standalone C:\vcpkg wins where it exists. PARAGON_VCPKG_ROOT names another.
if ($env:PARAGON_VCPKG_ROOT) { $env:VCPKG_ROOT = $env:PARAGON_VCPKG_ROOT }
elseif (Test-Path 'C:\vcpkg\vcpkg.exe') { $env:VCPKG_ROOT = 'C:\vcpkg' }
elseif (-not $env:VCPKG_ROOT) { $env:VCPKG_ROOT = 'C:\vcpkg' }

# Builds run at low priority (the user, 2026-10-18: "Cores are being overwhelmed by rustc"): this
# process's class is set to BelowNormal, which cargo, rustc, CMake and cl inherit, so the desktop,
# the running game and other sessions (all Normal) stay responsive, while a build still runs at
# full speed when nothing else wants the cores (Idle, Task Manager's "Low", would starve it while
# the game runs; the user chose BelowNormal). PARAGON_BUILD_PRIORITY names another class.
$priority = if ($env:PARAGON_BUILD_PRIORITY) { $env:PARAGON_BUILD_PRIORITY } else { 'BelowNormal' }
try { (Get-Process -Id $PID).PriorityClass = $priority } catch { Write-Warning "build priority $priority not set: $_" }

# Four compile jobs a build (the user, 2026-11-01): cargo and Ninja default to one per logical core each, and agents build at
# once; priority doesn't keep the machine usable when the compilers share every physical core with what's in the foreground.
if (-not $env:CARGO_BUILD_JOBS) { $env:CARGO_BUILD_JOBS = '4' }
if (-not $env:CMAKE_BUILD_PARALLEL_LEVEL) { $env:CMAKE_BUILD_PARALLEL_LEVEL = '4' }

# Faster builds. Scripted builds (gates, helpers) run without incremental compilation, which sccache cannot cache and which
# fills the target directory; sccache caches every dependency's compile across all the target directories (one per helper:
# C:\project\core-target-<name> or build-<name>), so a dependency is compiled once per machine. PARAGON_NO_SCCACHE=1 turns it off.
if (-not $env:CARGO_INCREMENTAL) { $env:CARGO_INCREMENTAL = '0' }
if (-not $env:PARAGON_NO_SCCACHE -and -not $env:RUSTC_WRAPPER -and (Get-Command sccache -ErrorAction SilentlyContinue)) {
    $env:RUSTC_WRAPPER = 'sccache'
    if (-not $env:SCCACHE_DIR) { $env:SCCACHE_DIR = 'C:\project\sccache' }
    if (-not $env:SCCACHE_CACHE_SIZE) { $env:SCCACHE_CACHE_SIZE = '60G' }
}
# sccache hashes every CARGO_* variable rustc inherits, so a CARGO_TARGET_DIR (each helper has its own) makes every crate a
# miss in another helper's directory: with sccache on, the directory goes to cargo as --target-dir instead, and
# build.ps1 and check.ps1 pass $TargetDirArgs after the subcommand.
$TargetDirArgs = @()
if ($env:RUSTC_WRAPPER -eq 'sccache' -and $env:CARGO_TARGET_DIR) {
    $TargetDirArgs = @('--target-dir', $env:CARGO_TARGET_DIR)
    Remove-Item Env:CARGO_TARGET_DIR
}
