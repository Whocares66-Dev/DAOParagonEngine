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
    Copy-DlssLibraries (Get-Location).Path
    $CargoArgs = Add-DlssFeature $CargoArgs
    & cargo @CargoArgs
    exit $LASTEXITCODE
}
finally {
    Pop-Location
}
