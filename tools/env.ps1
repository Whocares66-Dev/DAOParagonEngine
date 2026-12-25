# Dot-sourced by build.ps1: what a cargo call needs on Windows. Visual Studio's x64 developer environment (cl, and the
# CMake and Ninja crates/paragon-native/build.rs runs to build native/), cargo on PATH, vcpkg's root, the build's
# priority and job count, sccache, and a job object that ends the compilers with this shell. dev/BUILD.md lists the
# variables that change any of it.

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

# A build of only the crates with no native part needs none of this (build.ps1 says which, in $ParagonNoNative).
if (-not $ParagonNoNative) { Import-VcVars }
$cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
if (-not ($env:Path -split ';' -contains $cargoBin)) { $env:Path = "$cargoBin;$env:Path" }
# vcvarsall points VCPKG_ROOT at Visual Studio's own vcpkg. A standalone C:\vcpkg wins where it exists, so the native
# tree is always configured with the same one: a configure with the other reinstalls and loses the packages (#43).
# PARAGON_VCPKG_ROOT names another.
if ($env:PARAGON_VCPKG_ROOT) { $env:VCPKG_ROOT = $env:PARAGON_VCPKG_ROOT }
elseif (Test-Path 'C:\vcpkg\vcpkg.exe') { $env:VCPKG_ROOT = 'C:\vcpkg' }
elseif (-not $env:VCPKG_ROOT) { $env:VCPKG_ROOT = 'C:\vcpkg' }

# The Vulkan SDK installer can leave the headers and loader on disk without
# exporting VULKAN_SDK. Resolve it before Cargo computes native build keys.
if (-not $ParagonNoNative -and -not $env:VULKAN_SDK) {
    $sdk = Get-ChildItem -LiteralPath 'C:\VulkanSDK' -Directory -ErrorAction SilentlyContinue |
        Where-Object { $_.Name -as [version] -and
            (Test-Path (Join-Path $_.FullName 'Include\vulkan\vulkan.h')) -and
            (Test-Path (Join-Path $_.FullName 'Lib\vulkan-1.lib')) } |
        Sort-Object { [version]$_.Name } -Descending | Select-Object -First 1
    if ($sdk) { $env:VULKAN_SDK = $sdk.FullName }
}

# Builds run at BelowNormal priority, which cargo, rustc, CMake and cl inherit: the desktop and a running game stay
# responsive, and a build still has the cores when nothing else wants them (Idle would starve it while a game runs).
# PARAGON_BUILD_PRIORITY names another class.
$priority = if ($env:PARAGON_BUILD_PRIORITY) { $env:PARAGON_BUILD_PRIORITY } else { 'BelowNormal' }
try { (Get-Process -Id $PID).PriorityClass = $priority } catch { Write-Warning "build priority $priority not set: $_" }

# Sixteen compile jobs a build by default (override via CARGO_BUILD_JOBS / CMAKE_BUILD_PARALLEL_LEVEL).
if (-not $env:CARGO_BUILD_JOBS) { $env:CARGO_BUILD_JOBS = '16' }
if (-not $env:CMAKE_BUILD_PARALLEL_LEVEL) { $env:CMAKE_BUILD_PARALLEL_LEVEL = '16' }

# sccache and incremental compilation together (#503). sccache shares every dependency's compile across all the target
# directories, so a dependency is compiled once per machine; cargo compiles the workspace's own crates incrementally
# (the dev profile's default), and sccache passes those through uncached. sccache refuses every compile while
# CARGO_INCREMENTAL=1 is set, so with sccache on that variable is dropped: the profile's default is the same.
# CARGO_INCREMENTAL=0 turns incremental off. PARAGON_NO_SCCACHE=1 turns sccache off.
if (-not $env:PARAGON_NO_SCCACHE -and -not $env:RUSTC_WRAPPER -and (Get-Command sccache -ErrorAction SilentlyContinue)) {
    $env:RUSTC_WRAPPER = 'sccache'
    if (-not $env:SCCACHE_DIR) { $env:SCCACHE_DIR = 'C:\project\sccache' }
    if (-not $env:SCCACHE_CACHE_SIZE) { $env:SCCACHE_CACHE_SIZE = '120G' }
}
if ($env:RUSTC_WRAPPER -eq 'sccache' -and $env:CARGO_INCREMENTAL -eq '1') { Remove-Item Env:CARGO_INCREMENTAL }
# sccache hashes every CARGO_* variable rustc inherits, so a CARGO_TARGET_DIR makes every crate a miss in any other
# target directory. With sccache on, the directory goes to cargo as --target-dir instead: build.ps1 passes it after the
# subcommand and hides the variable from that one cargo. The session keeps the variable, for its next build (#502).
$TargetDirArgs = @()
if ($env:RUSTC_WRAPPER -eq 'sccache' -and $env:CARGO_TARGET_DIR) { $TargetDirArgs = @('--target-dir', $env:CARGO_TARGET_DIR) }

# Children die with this shell: it joins a Job Object with KILL_ON_JOB_CLOSE, which everything it starts inherits, so
# killing a build's pwsh takes its cargo, rustc and cl along (tools/test_build_job.ps1 checks it; a dead bash above a
# living pwsh is not covered). PARAGON_NO_JOB=1 skips it, for your own terminal. The daemons builds share are started
# first, so they stay outside the job and outlive this build: the sccache server, and mspdbsrv (the PDB server cl uses
# for native/'s /Zi objects; cl starts one itself if none runs, and that one would be in the job).
if (-not $env:PARAGON_NO_JOB -and -not $global:ParagonBuildJob) {
    if ($env:RUSTC_WRAPPER -eq 'sccache') { & sccache --start-server *> $null }   # errors harmlessly if already running
    if (-not $ParagonNoNative -and -not (Get-Process mspdbsrv -ErrorAction SilentlyContinue)) {
        Start-Process mspdbsrv.exe -ArgumentList '-start', '-spawn', '-shutdowntime', '-1' -WindowStyle Hidden
    }
    try {
        Add-Type -Namespace Paragon -Name Job -MemberDefinition @'
[StructLayout(LayoutKind.Sequential)] public struct BASIC { public long PerProcessUserTimeLimit, PerJobUserTimeLimit; public uint LimitFlags; public UIntPtr MinWs, MaxWs; public uint ActiveProcessLimit; public UIntPtr Affinity; public uint Priority, Scheduling; }
[StructLayout(LayoutKind.Sequential)] public struct IOC { public ulong a, b, c, d, e, f; }
[StructLayout(LayoutKind.Sequential)] public struct EXT { public BASIC Basic; public IOC Io; public UIntPtr ProcessMem, JobMem, PeakProcessMem, PeakJobMem; }
[DllImport("kernel32.dll")] public static extern IntPtr CreateJobObjectW(IntPtr attrs, string name);
[DllImport("kernel32.dll")] public static extern bool SetInformationJobObject(IntPtr job, int cls, ref EXT info, int size);
[DllImport("kernel32.dll")] public static extern bool AssignProcessToJobObject(IntPtr job, IntPtr process);
public static IntPtr KillOnClose() {
    IntPtr job = CreateJobObjectW(IntPtr.Zero, null);
    EXT e = new EXT(); e.Basic.LimitFlags = 0x2000;   // JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
    if (job == IntPtr.Zero || !SetInformationJobObject(job, 9, ref e, System.Runtime.InteropServices.Marshal.SizeOf(typeof(EXT)))) return IntPtr.Zero;
    return AssignProcessToJobObject(job, System.Diagnostics.Process.GetCurrentProcess().Handle) ? job : IntPtr.Zero;
}
'@
        # Global, so the handle lives as long as the shell (it is never closed on purpose).
        $global:ParagonBuildJob = [Paragon.Job]::KillOnClose()
        if ($global:ParagonBuildJob -eq [IntPtr]::Zero) { $global:ParagonBuildJob = $null; Write-Warning 'build job object not set' }
    } catch { Write-Warning "build job object not set: $_" }
}
