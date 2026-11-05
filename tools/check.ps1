<#
.SYNOPSIS
What is run before a merge: rustfmt (rewriting, or -Check to fail instead),
clippy with every warning an error, and the tests. The shim's tests read this
machine's install and skip where there is none (PARAGON_GAME names another).

.EXAMPLE
.\tools\check.ps1
.\tools\check.ps1 -Check   # fail on formatting instead of rewriting
#>
param([switch] $Check)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'env.ps1')

function Invoke-Step([string] $Name, [string[]] $CargoArgs) {
    Write-Host "== $Name" -ForegroundColor Cyan
    # --target-dir after the subcommand (env.ps1 says why); cargo fmt has no target.
    if ($TargetDirArgs.Count -and $CargoArgs[0] -ne 'fmt') { & cargo $CargoArgs[0] @TargetDirArgs @($CargoArgs | Select-Object -Skip 1) }
    else { & cargo @CargoArgs }
    if ($LASTEXITCODE -ne 0) { throw "$Name failed" }
}

Push-Location (Split-Path $PSScriptRoot -Parent)
try {
    if ($Check) { Invoke-Step 'format' @('fmt', '--all', '--check') }
    else { Invoke-Step 'format' @('fmt', '--all') }
    Invoke-Step 'clippy' @('clippy', '--workspace', '--all-targets', '--', '-D', 'warnings')
    Invoke-Step 'tests' @('test', '--workspace')
    # clippy only checks and the tests build their own binaries: build the app too, so what is run
    # after a check is what was checked.
    Invoke-Step 'build' @('build', '--workspace')
    Write-Host '== all passed' -ForegroundColor Green
}
finally {
    Pop-Location
}
