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
if (-not $env:VCPKG_ROOT) { $env:VCPKG_ROOT = 'C:\vcpkg' }

# Builds run at low priority (the user, 2026-10-18: "Cores are being overwhelmed by rustc"): this
# process's class is set to Idle, Task Manager's "Low", which cargo, rustc, CMake and cl inherit, so
# the desktop, the running game and other sessions stay responsive. PARAGON_BUILD_PRIORITY names
# another class (BelowNormal, Normal).
$priority = if ($env:PARAGON_BUILD_PRIORITY) { $env:PARAGON_BUILD_PRIORITY } else { 'Idle' }
try { (Get-Process -Id $PID).PriorityClass = $priority } catch { Write-Warning "build priority $priority not set: $_" }

# Builds run at low priority (the user, 2026-10-18: "Cores are being overwhelmed by rustc"): this
# process's class is set to Idle, Task Manager's "Low", which cargo, rustc, CMake and cl inherit, so
# the desktop, the running game and other sessions stay responsive. PARAGON_BUILD_PRIORITY names
# another class (BelowNormal, Normal).
$priority = if ($env:PARAGON_BUILD_PRIORITY) { $env:PARAGON_BUILD_PRIORITY } else { 'Idle' }
try { (Get-Process -Id $PID).PriorityClass = $priority } catch { Write-Warning "build priority $priority not set: $_" }
