<#
.SYNOPSIS
Runs cargo inside Visual Studio's x64 environment (tools/env.ps1), which the
native part of the build needs. Arguments go to cargo as they are.

.EXAMPLE
.\tools\build.ps1                            # cargo build
.\tools\build.ps1 run -p paragon -- lak303d  # a level
.\tools\build.ps1 test -p paragon-assets
#>
# $args, not a param block: cargo's own flags (-p, --release) pass through untouched.
$CargoArgs = if ($args.Count) { $args } else { @('build') }
# A test run reports every failing test of every binary: cargo's default stops at the first test binary with a failure,
# so a failure in core hid every result of the app's binary. Every scripted test run (check.ps1, the gate, the agents)
# comes through here.
if ($CargoArgs[0] -eq 'test' -and '--no-fail-fast' -notin $CargoArgs) {
    $CargoArgs = @('test', '--no-fail-fast') + @($CargoArgs | Select-Object -Skip 1)
}
$ErrorActionPreference = 'Stop'
# A build of only the crates with no native part (paragon-core is plain Rust with no build script), or a format, needs no
# Visual Studio environment: env.ps1 skips it, and the call still gets the priority, the job limit and the job object.
$NoNativeCrates = @('paragon-core', 'paragon-launcher')
$packages = @(for ($i = 0; $i -lt $CargoArgs.Count - 1; $i++) { if ($CargoArgs[$i] -in '-p', '--package') { $CargoArgs[$i + 1] } })
$ParagonNoNative = $CargoArgs[0] -eq 'fmt' -or ($packages.Count -gt 0 -and '--workspace' -notin $CargoArgs -and
    -not ($packages | Where-Object { $_ -notin $NoNativeCrates }))
. (Join-Path $PSScriptRoot 'env.ps1')

Push-Location (Split-Path $PSScriptRoot -Parent)
$targetDir = $env:CARGO_TARGET_DIR
try {
    # --target-dir after the subcommand, and CARGO_TARGET_DIR hidden from this cargo only (env.ps1 says why); cargo fmt
    # has no target.
    if ($TargetDirArgs.Count -and $CargoArgs[0] -ne 'fmt') {
        Remove-Item Env:CARGO_TARGET_DIR
        & cargo $CargoArgs[0] @TargetDirArgs @($CargoArgs | Select-Object -Skip 1)
    }
    else { & cargo @CargoArgs }
    exit $LASTEXITCODE
}
finally {
    if ($targetDir) { $env:CARGO_TARGET_DIR = $targetDir }
    Pop-Location
}
