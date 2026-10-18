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

# NVIDIA's DLSS (ray reconstruction, the physical lighting's denoiser; the user, 2026-10-17: "use
# dlss"), when its SDK is on this machine: dlss_wgpu's build.rs wants the SDK (v310.9.1, cloned
# from github.com/NVIDIA/DLSS under its licence, never into this repository), Vulkan's headers
# (VULKAN_SDK\Include; Khronos's Vulkan-Headers will do) and libclang. C:\SDKs unless set already.
# $ParagonDlss says whether the scripts build Paragon's `dlss` feature.
if (-not $env:DLSS_SDK -and (Test-Path 'C:\SDKs\DLSS-310.9.1\include')) { $env:DLSS_SDK = 'C:\SDKs\DLSS-310.9.1' }
if (-not $env:VULKAN_SDK -and (Test-Path 'C:\SDKs\Vulkan-Headers\include\vulkan')) { $env:VULKAN_SDK = 'C:\SDKs\Vulkan-Headers' }
if (-not $env:LIBCLANG_PATH -and (Test-Path 'C:\Program Files\LLVM\bin\libclang.dll')) { $env:LIBCLANG_PATH = 'C:\Program Files\LLVM\bin' }
$ParagonDlss = [bool]($env:DLSS_SDK -and $env:VULKAN_SDK)

# The DLLs DLSS loads from beside the executable: super resolution and ray reconstruction.
function Copy-DlssLibraries([string] $Root) {
    if (-not $ParagonDlss) { return }
    $from = Join-Path $env:DLSS_SDK 'lib\Windows_x86_64\rel'
    foreach ($profile in 'debug', 'release') {
        $to = Join-Path $Root "target\$profile"
        New-Item -ItemType Directory -Force $to | Out-Null
        foreach ($dll in 'nvngx_dlss.dll', 'nvngx_dlssd.dll') {
            if (-not (Test-Path (Join-Path $to $dll))) { Copy-Item (Join-Path $from $dll) $to }
        }
    }
}

# Cargo's arguments with Paragon's `dlss` feature after a subcommand that builds, where DLSS is here.
function Add-DlssFeature([string[]] $CargoArgs) {
    if (-not $ParagonDlss -or $CargoArgs.Count -eq 0) { return $CargoArgs }
    if ($CargoArgs[0] -notin 'build', 'run', 'test', 'clippy', 'check') { return $CargoArgs }
    $rest = if ($CargoArgs.Count -gt 1) { $CargoArgs[1..($CargoArgs.Count - 1)] } else { @() }
    return @($CargoArgs[0], '--features', 'paragon/dlss') + $rest
}
