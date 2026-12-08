# Dot-sourced by build.ps1 and check.ps1: Visual Studio's x64 developer
# environment (cl, and the CMake and Ninja crates/paragon-assets/build.rs runs to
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

# A build of only the crates with no native part needs none of this (build.ps1 says which, in $ParagonNoNative).
if (-not $ParagonNoNative) { Import-VcVars }
$cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
if (-not ($env:Path -split ';' -contains $cargoBin)) { $env:Path = "$cargoBin;$env:Path" }
# vcvarsall points VCPKG_ROOT at Visual Studio's own vcpkg, but the native tree is configured with a
# standalone one, and a configure with the other reinstalls and loses the packages (#43): the
# standalone C:\vcpkg wins where it exists. PARAGON_VCPKG_ROOT names another.
if ($env:PARAGON_VCPKG_ROOT) { $env:VCPKG_ROOT = $env:PARAGON_VCPKG_ROOT }
elseif (Test-Path 'C:\vcpkg\vcpkg.exe') { $env:VCPKG_ROOT = 'C:\vcpkg' }
elseif (-not $env:VCPKG_ROOT) { $env:VCPKG_ROOT = 'C:\vcpkg' }

# Builds run at low priority (the user, 2026-10-18: rustc was overwhelming the cores): this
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

# Faster builds: sccache and incremental compilation together (#503). sccache caches every dependency's compile across all
# the target directories (one per helper: C:\project\core-target-<name> or build-<name>), so a dependency is compiled once
# per machine; cargo compiles only the workspace's own crates incrementally (the dev profile's default; a dependency never
# is), so an edit rebuilds only what it changed: one edit in paragon-core, then `build -p paragon`, took 223 to 340 s
# without and 30 to 48 s with, on a warm target directory. sccache passes the incremental compiles through uncached, but
# refuses every compile while CARGO_INCREMENTAL=1 is set ("incremental compilation is prohibited", sccache 0.19), so with
# sccache on that variable is dropped: the profile's default is the same. CARGO_INCREMENTAL=0 turns incremental off (the
# gate's builds). PARAGON_NO_SCCACHE=1 turns sccache off.
if (-not $env:PARAGON_NO_SCCACHE -and -not $env:RUSTC_WRAPPER -and (Get-Command sccache -ErrorAction SilentlyContinue)) {
    $env:RUSTC_WRAPPER = 'sccache'
    if (-not $env:SCCACHE_DIR) { $env:SCCACHE_DIR = 'C:\project\sccache' }
    if (-not $env:SCCACHE_CACHE_SIZE) { $env:SCCACHE_CACHE_SIZE = '120G' }
}
if ($env:RUSTC_WRAPPER -eq 'sccache' -and $env:CARGO_INCREMENTAL -eq '1') { Remove-Item Env:CARGO_INCREMENTAL }
# sccache hashes every CARGO_* variable rustc inherits, so a CARGO_TARGET_DIR (each helper has its own) makes every crate a
# miss in another helper's directory: with sccache on, the directory goes to cargo as --target-dir instead, which
# build.ps1 passes after the subcommand while it hides the variable from that one cargo. The session keeps the variable:
# removing it here sent a session's second build to the worktree's own target directory, cold (#502).
$TargetDirArgs = @()
if ($env:RUSTC_WRAPPER -eq 'sccache' -and $env:CARGO_TARGET_DIR) { $TargetDirArgs = @('--target-dir', $env:CARGO_TARGET_DIR) }

# Children die with this shell. Killing a build's pwsh (TaskStop, taskkill without /T, an agent ending) used to leave its
# cargo, rustc, cl and link running. This process joins a Job Object with KILL_ON_JOB_CLOSE: everything it starts inherits
# the job, and when this process dies its handle closes and the job's processes are killed. (A dead bash above a living pwsh
# is not covered.) PARAGON_NO_JOB=1 skips it, for your own terminal. Shared daemons are started first, so they stay outside
# the job and survive one build's death for the builds still using them: the sccache server, and mspdbsrv (the PDB server
# link.exe uses, the shim's /Zi objects included; link starts one itself if none runs, and that one would be in the job).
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
