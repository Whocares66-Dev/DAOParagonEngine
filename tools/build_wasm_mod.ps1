<#
.SYNOPSIS
    Build one or all Paragon WASM mod crates to `wasm32-wasip2` with scrubbed local paths
    and copy each resulting `.wasm` next to its `modinfo.json`.

.EXAMPLE
    .\tools\build_wasm_mod.ps1 -All
    .\tools\build_wasm_mod.ps1 mods\photocam
#>
[CmdletBinding()]
param(
    [Parameter(Position = 0)]
    [string] $ModDir = '',
    [Parameter(Position = 1)]
    [string] $OutputPath = '',
    [switch] $All
)

$ErrorActionPreference = 'Stop'

$repo = Split-Path -Parent $PSScriptRoot
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
$remap = "--remap-path-prefix=$cargoHome=/cargo --remap-path-prefix=$repo=/paragon"
if ($env:USERPROFILE) {
    $remap = "$remap --remap-path-prefix=$($env:USERPROFILE)=/build"
}

function Assert-WasmTarget {
    if (Get-Command rustup -ErrorAction SilentlyContinue) {
        $installed = & rustup target list --installed
        if ($LASTEXITCODE -eq 0 -and -not ($installed -contains 'wasm32-wasip2')) {
            throw "Missing Rust target 'wasm32-wasip2'. Install it with: rustup target add wasm32-wasip2"
        }
    }
}

function Build-OneMod([string] $Dir, [string] $OutFile) {
    $manifest = Join-Path $Dir 'Cargo.toml'
    if (-not (Test-Path $manifest)) {
        throw "Missing Cargo.toml in $Dir"
    }

    $prevIncremental = $env:CARGO_INCREMENTAL
    $prevRustflags = $env:RUSTFLAGS
    try {
        $env:CARGO_INCREMENTAL = '0'
        $env:RUSTFLAGS = if ($prevRustflags) { "$prevRustflags $remap" } else { $remap }
        & cargo build --manifest-path $manifest --target wasm32-wasip2 --release
        if ($LASTEXITCODE -ne 0) { throw "cargo build failed for $manifest" }
    }
    finally {
        if ($null -eq $prevIncremental) { Remove-Item Env:CARGO_INCREMENTAL -ErrorAction SilentlyContinue }
        else { $env:CARGO_INCREMENTAL = $prevIncremental }
        if ($null -eq $prevRustflags) { Remove-Item Env:RUSTFLAGS -ErrorAction SilentlyContinue }
        else { $env:RUSTFLAGS = $prevRustflags }
    }

    $toml = Get-Content $manifest -Raw
    if ($toml -notmatch '(?m)^name\s*=\s*"([^"]+)"') {
        throw "Cannot read package name from $manifest"
    }
    $pkgName = $Matches[1]
    $wasmSrc = Join-Path $Dir "target\wasm32-wasip2\release\$pkgName.wasm"
    if (-not (Test-Path $wasmSrc)) {
        throw "Expected compiled component at $wasmSrc"
    }
    $wasmOut = if ($OutFile) { $OutFile } else { Join-Path $Dir "$pkgName.wasm" }
    Copy-Item $wasmSrc $wasmOut
    $bytes = (Get-Item $wasmOut).Length
    Write-Host "Built $wasmOut ($bytes bytes)" -ForegroundColor Green
}

Assert-WasmTarget

if ($All -or -not $ModDir) {
    $modsRoot = Join-Path $repo 'mods'
    $built = 0
    if (Test-Path $modsRoot) {
        foreach ($dir in Get-ChildItem -Path $modsRoot -Directory) {
            if ((Test-Path (Join-Path $dir.FullName 'Cargo.toml')) -and (Test-Path (Join-Path $dir.FullName 'modinfo.json'))) {
                Build-OneMod $dir.FullName ''
                $built++
            }
        }
    }
    if ($built -eq 0) {
        throw "No WASM mod crates found under $modsRoot"
    }
}
else {
    Build-OneMod $ModDir $OutputPath
}
