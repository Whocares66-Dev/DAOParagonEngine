<#
.SYNOPSIS
What is run before a merge: rustfmt (rewriting, or -Check to fail instead),
clippy with every warning an error, and the tests. The shim's tests read this
machine's install and skip where there is none (PARAGON_GAME names another).

.EXAMPLE
.\tools\check.ps1
.\tools\check.ps1 -Check   # fail on formatting instead of rewriting
.\tools\check.ps1 -Lint    # fail on tools/chain/lint.py's flags (otherwise they are printed as warnings)
#>
param([switch] $Check, [switch] $Lint)
$ErrorActionPreference = 'Stop'

function Invoke-Step([string] $Name, [string[]] $CargoArgs) {
    Write-Host "== $Name" -ForegroundColor Cyan
    # Cargo through build.ps1, as every build goes (a child process: its `exit` is the step's result).
    & pwsh -NoProfile -File (Join-Path $PSScriptRoot 'build.ps1') @CargoArgs
    if ($LASTEXITCODE -ne 0) { throw "$Name failed" }
}

Push-Location (Split-Path $PSScriptRoot -Parent)
try {
    if ($Check) { Invoke-Step 'format' @('fmt', '--all', '--check') }
    else { Invoke-Step 'format' @('fmt', '--all') }
    # The shortcuts tools/chain/lint.py catches, on what this branch adds since master: printed as warnings, or with -Lint
    # a failure (warn-only until the hack backlog, scratch audit hacks.md, is down).
    Write-Host '== lint' -ForegroundColor Cyan
    $lintPatch = Join-Path ([IO.Path]::GetTempPath()) "paragon-lint-$PID.patch"
    & git diff --output=$lintPatch master...HEAD -- crates native
    & python tools/chain/lint.py $lintPatch
    $lintExit = $LASTEXITCODE
    Remove-Item $lintPatch -ErrorAction SilentlyContinue
    if ($lintExit -ne 0) {
        if ($Lint) { throw 'lint failed' }
        Write-Host 'lint: flags above are warnings (-Lint makes them fail)' -ForegroundColor Yellow
    }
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
