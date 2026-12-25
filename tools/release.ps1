<#
.SYNOPSIS
    Cut a release on Windows: verify checks, build/package dist\DAOParagon-<version>-windows-x64.zip,
    tag v<version>, push master + tag atomically, and create (or upload to) a GitHub release.

.DESCRIPTION
    Mirrors DAOLib's and DAOElgaraShaders' tools\release.ps1 (dev/RELEASING.md):

        .\tools\release.ps1 -DryRun -Draft   say what it would do, change nothing
        .\tools\release.ps1 -Draft           cut tag v<version> + draft GitHub release with Windows zip
        .\tools\release.ps1 -UploadOnly      build Windows zip at existing tag v<version> and upload to it
        .\tools\release.ps1                  cut and publish release v<version> immediately

    The version is [workspace.package] version in Cargo.toml, and the release notes are that
    version's section of CHANGELOG.md. Nothing is tagged or pushed until tests and packaging succeed.

.PARAMETER Draft
    Create the GitHub release as a draft (recommended when attaching a second platform's artifact).

.PARAMETER UploadOnly
    Build and upload dist\DAOParagon-<version>-windows-x64.zip (+ .sha256) to an already-existing
    v<version> GitHub release.

.PARAMETER DryRun
    Validate everything and print steps. Builds, tags, and pushes nothing.

.PARAMETER SkipTests
    Skip `cargo test --workspace` (use only if tests already passed on HEAD).

.PARAMETER Force
    Skip clean-tree and origin/master ancestry checks.
#>
[CmdletBinding()]
param(
    [switch] $Draft,
    [switch] $UploadOnly,
    [switch] $DryRun,
    [switch] $SkipTests,
    [switch] $Force
)

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot

# --- resolve GitHub owner/repo from origin ----------------------------------

$remote = (git -C $repo remote get-url origin).Trim()
if ($remote -notmatch '[:/]([^:/]+/[^/]+?)(\.git)?$') {
    throw "Cannot read owner/repo from origin remote: $remote"
}
$github = $Matches[1]

# --- version & changelog ----------------------------------------------------

$cargoToml = Get-Content (Join-Path $repo 'Cargo.toml') -Raw
if ($cargoToml -notmatch '(?m)^version\s*=\s*"((\d+)\.\d+\.\d+)"') {
    throw 'Cannot read semver workspace version from Cargo.toml'
}
$version = $Matches[1]
[int] $major = $Matches[2]
$tag = "v$version"
$prerelease = $major -eq 0

$changelogPath = Join-Path $repo 'CHANGELOG.md'
if (-not (Test-Path $changelogPath)) { throw 'CHANGELOG.md is missing.' }
$notesMatch = [regex]::Match(
    (Get-Content $changelogPath -Raw),
    "(?ms)^## $([regex]::Escape($version))\s*\r?\n(?<notes>.*?)(?=^## |\z)"
)
if (-not $notesMatch.Success -or -not $notesMatch.Groups['notes'].Value.Trim()) {
    throw "CHANGELOG.md needs a non-empty '## $version' section before release."
}
$notes = $notesMatch.Groups['notes'].Value.Trim()

# --- branch, cleanliness, ancestry, and tag checks --------------------------

$branch = (git -C $repo rev-parse --abbrev-ref HEAD).Trim()
if (-not $UploadOnly -and $branch -ne 'master') {
    throw "On branch '$branch'. A release is cut from master."
}

if (-not $Force) {
    $dirty = git -C $repo status --porcelain --untracked-files=no
    if ($dirty) { throw "The working tree has tracked changes:`n$($dirty -join "`n")" }

    git -C $repo fetch --quiet --tags origin
    if ($LASTEXITCODE -ne 0) { throw 'Could not fetch origin; cannot verify master before release.' }
    if (-not $UploadOnly) {
        $upstream = (git -C $repo rev-parse origin/master).Trim()
        git -C $repo merge-base --is-ancestor $upstream HEAD
        if ($LASTEXITCODE -ne 0) {
            throw 'origin/master is not an ancestor of master. Fetch and merge first (or pass -Force).'
        }
    }
}

$localTag = (git -C $repo tag --list $tag).Trim()
git -C $repo ls-remote --exit-code --tags origin "refs/tags/$tag" *> $null
$remoteTagStatus = $LASTEXITCODE

if ($UploadOnly) {
    if ($remoteTagStatus -ne 0) { throw "-UploadOnly requires tag $tag to exist on origin." }
    if ($localTag) {
        $tagCommit = (git -C $repo rev-parse "${tag}^{commit}").Trim()
        $headCommit = (git -C $repo rev-parse HEAD).Trim()
        if ($tagCommit -ne $headCommit) {
            throw "HEAD ($headCommit) does not match tag $tag ($tagCommit). Check out $tag first."
        }
    }
}
else {
    if ($localTag) { throw "Tag $tag already exists locally." }
    if ($remoteTagStatus -eq 0) { throw "Tag $tag already exists on origin." }
    if ($remoteTagStatus -ne 2) { throw "Could not check whether tag $tag exists on origin." }
}

$ghProblem = $null
if (-not (Get-Command gh -ErrorAction SilentlyContinue)) {
    $ghProblem = 'The GitHub CLI (gh) is not installed: https://cli.github.com'
}
else {
    gh auth status *> $null
    if ($LASTEXITCODE -ne 0) { $ghProblem = 'gh is not logged in. Run: gh auth login' }
}
if ($ghProblem) {
    if (-not $DryRun) { throw $ghProblem }
    Write-Warning $ghProblem
}

$zipPath = Join-Path $repo "dist\DAOParagon-$version-windows-x64.zip"
$shaPath = "$zipPath.sha256"
$notesFile = Join-Path $repo "target\release-notes-$version.md"

Write-Host "release $github  $version  (tag $tag, windows-x64)" -ForegroundColor Cyan
if ($prerelease) { Write-Host '  marked prerelease (0.x)' }
if ($Draft) { Write-Host '  draft: published by hand' }
if ($UploadOnly) { Write-Host "  upload-only: attaching Windows artifacts to existing release $tag" }

if ($DryRun) {
    Write-Host "`n-DryRun: stopping here. Would execute:" -ForegroundColor Yellow
    Write-Host '  - python tools/check_ports.py'
    Write-Host '  - .\tools\build_wasm_mod.ps1 -All'
    if (-not $SkipTests) { Write-Host '  - .\tools\build.ps1 test --workspace (+ bundled WASM mod crate tests)' }
    Write-Host "  - .\tools\package_windows.ps1 -Version $version -> $zipPath (+ .sha256)"
    if ($UploadOnly) {
        Write-Host "  - gh release upload $tag --repo $github --clobber $zipPath $shaPath"
    }
    else {
        Write-Host "  - git tag -a $tag -m `"DAOParagon $version`""
        Write-Host "  - git push --atomic origin HEAD $tag"
        Write-Host "  - gh release create $tag --repo $github (notes from CHANGELOG.md ## $version, attaching zip + SHA-256)"
    }
    exit 0
}

# --- prove checks, tests, and package succeed before tagging/pushing --------

& python (Join-Path $PSScriptRoot 'check_ports.py')
if ($LASTEXITCODE -ne 0) { throw 'check_ports.py failed' }

& pwsh -NoProfile -File (Join-Path $PSScriptRoot 'build_wasm_mod.ps1') -All
if ($LASTEXITCODE -ne 0) { throw 'build_wasm_mod.ps1 -All failed' }

if (-not $SkipTests) {
    # Without sccache, as package_windows.ps1 builds.
    $prevNoSccache = $env:PARAGON_NO_SCCACHE
    $env:PARAGON_NO_SCCACHE = '1'
    & pwsh -NoProfile -File (Join-Path $PSScriptRoot 'build.ps1') test --workspace
    $testExit = $LASTEXITCODE
    $env:PARAGON_NO_SCCACHE = $prevNoSccache
    if ($testExit -ne 0) { throw 'cargo test --workspace failed' }
    foreach ($modManifest in Get-ChildItem -Path (Join-Path $repo 'mods') -Filter 'Cargo.toml' -Recurse -Depth 1 -File -ErrorAction SilentlyContinue) {
        & cargo test --manifest-path $modManifest.FullName
        if ($LASTEXITCODE -ne 0) { throw "cargo test failed for $($modManifest.FullName)" }
    }
}

& pwsh -NoProfile -File (Join-Path $PSScriptRoot 'package_windows.ps1') -Version $version
if ($LASTEXITCODE -ne 0) { throw 'package_windows.ps1 failed' }
if (-not (Test-Path $zipPath) -or -not (Test-Path $shaPath)) {
    throw "Packaging did not write $zipPath and $shaPath."
}

# --- tag / push / GitHub release --------------------------------------------

if ($UploadOnly) {
    gh release upload $tag --repo $github --clobber $zipPath $shaPath
    if ($LASTEXITCODE -ne 0) { throw "gh release upload failed for $tag." }
    Write-Host "Uploaded Windows release artifacts to ${tag}: https://github.com/$github/releases/tag/$tag" -ForegroundColor Green
    exit 0
}

New-Item -ItemType Directory -Force (Split-Path -Parent $notesFile) | Out-Null
[IO.File]::WriteAllText($notesFile, "$notes`n", [Text.UTF8Encoding]::new($false))

git -C $repo tag -a $tag -m "DAOParagon $version"
if ($LASTEXITCODE -ne 0) { throw "Could not create tag $tag." }

git -C $repo push --quiet --atomic origin HEAD $tag
if ($LASTEXITCODE -ne 0) { throw "Could not push master and tag $tag; tag exists locally and nothing was published." }

$ghArgs = @('release', 'create', $tag, '--repo', $github, '--title', "DAOParagon $version",
    '--notes-file', $notesFile, '--verify-tag')
if ($prerelease) { $ghArgs += '--prerelease' }
if ($Draft) { $ghArgs += '--draft' }
$ghArgs += @($zipPath, $shaPath)

gh @ghArgs
if ($LASTEXITCODE -ne 0) {
    throw "Tag and push succeeded, but gh release create failed. Run it alone with --notes-file $notesFile $zipPath $shaPath (dev/RELEASING.md)."
}

Write-Host "Released DAOParagon $version -> https://github.com/$github/releases/tag/$tag" -ForegroundColor Green
