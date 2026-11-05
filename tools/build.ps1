<#
.SYNOPSIS
Runs cargo inside Visual Studio's x64 environment (tools/env.ps1), which the
native part of the build needs. Arguments go to cargo as they are.

.EXAMPLE
.\tools\build.ps1                            # cargo build
.\tools\build.ps1 run -p paragon -- lak303d  # a level
.\tools\build.ps1 test -p daolib-sys
#>
# $args, not a param block: cargo's own flags (-p, --release) pass through untouched.
$CargoArgs = if ($args.Count) { $args } else { @('build') }
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'env.ps1')

Push-Location (Split-Path $PSScriptRoot -Parent)
try {
    # --target-dir after the subcommand (env.ps1 says why); cargo fmt has no target.
    if ($TargetDirArgs.Count -and $CargoArgs[0] -ne 'fmt') { & cargo $CargoArgs[0] @TargetDirArgs @($CargoArgs | Select-Object -Skip 1) }
    else { & cargo @CargoArgs }
    exit $LASTEXITCODE
}
finally {
    Pop-Location
}
