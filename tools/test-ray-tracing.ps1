# GPU smoke test for the Windows release build. The game installation is only a data source.
[CmdletBinding()]
param(
    [string]$Game = $env:PARAGON_GAME,
    [ValidateSet('off', 'native', 'quality', 'performance')][string]$Upscaling = 'quality',
    [ValidateSet('Low','Medium','High')][string]$RayQuality = 'Medium',
    [ValidateSet('Off','Low','Medium','High')][string]$GiQuality = 'Off',
    [ValidateSet('Off','REBLUR Low','REBLUR Medium','REBLUR High','RELAX Low','RELAX Medium','RELAX High')][string]$Denoiser = 'Off',
    [switch]$PathTracing,
    [switch]$DisableBakedLighting,
    [ValidateSet('Lake','Falls')][string]$Water,
    [ValidateSet('Road','Step','Bridge','Torch','Gate','Bank','Stand','Run')][string]$Alienage,
    [switch]$NoReflections,
    [switch]$CheckFlicker,
    [switch]$Store,
    [switch]$Indoor
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$exe = Join-Path $root 'target\release\paragon.exe'
if (-not (Test-Path -LiteralPath $exe)) { throw 'Build the release executable first.' }
if (-not $Game -or -not (Test-Path -LiteralPath (Join-Path $Game 'bin_ship\DAOrigins.exe'))) {
    throw 'Supply -Game with the path to the DAO installation.'
}
$dir = Join-Path $root ("scratch\rt-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path (Join-Path $dir 'Settings') -Force | Out-Null
# Exercise the menu preferences with original AO off. Path mode must repair a conflicting saved pair.
@"
[Graphics]
EnhancedAo = Off
RayTracedAo = $(-not $PathTracing.IsPresent)
RayTracedAoQuality = $RayQuality
RayTracedGi = $GiQuality
RayDenoiser = $Denoiser
PathTracedIndirect = $($PathTracing.IsPresent)
DisableBakedLighting = $($DisableBakedLighting.IsPresent)
"@ | Set-Content -Encoding ascii -LiteralPath (Join-Path $dir 'Settings\paragon.ini')
$log = Join-Path $dir 'render.jsonl'
$png = Join-Path $dir 'frame.png'
$start = [System.Diagnostics.ProcessStartInfo]::new()
$start.FileName = $exe
$start.WorkingDirectory = $root
$start.UseShellExecute = $false
$start.WindowStyle = [System.Diagnostics.ProcessWindowStyle]::Hidden
$start.Arguments = if ($Store) { 'den202d' } elseif ($Indoor) { 'lak303d' } else { 'ost100d' }
$vars = @{
    PARAGON_GAME = (Resolve-Path -LiteralPath $Game).Path
    PARAGON_SAVES = $dir
    PARAGON_OPTIONS = Join-Path $dir 'Settings\DragonAge.ini'
    PARAGON_SOUND = 'off'
    PARAGON_VOICE = 'off'
    PARAGON_NO_MODS = '1'
    PARAGON_SIZE = '1280,720'
    PARAGON_FOLLOW = '1'
    PARAGON_SCREENSHOT = $png
    PARAGON_SCREENSHOT_DELAY = '12'
    PARAGON_LOG_JSON = $log
    PARAGON_RT = '1'
    PARAGON_UPSCALING = $Upscaling
    PARAGON_FPS = '1'
    RUST_LOG = 'warn,paragon_engine::render=info,bevy_render::renderer=info,bevy_diagnostic=info'
}
if ($Alienage) {
    if ($Water -or $Store -or $Indoor) { throw 'Select a single test area.' }
    $start.Arguments = 'den200d'
    $vars.Remove('PARAGON_FOLLOW')
    $vars.PARAGON_CAMERA = switch ($Alienage) {
        'Stand'  { '31,2.4,-105,30.17,1.65,-108.2' }
        'Bank'   { '99,2.4,-107,95,0.4,-110' }
        'Gate'   { '100,1.6,-104,99,1,-116' }
        'Road'   { '21,2.6,-47.5,39,-0.6,-51.5' }
        'Step'   { '23,2.6,-48,41,-0.6,-52' }
        'Bridge' { '20,4,-47,20,0,-40' }
        'Torch'  { '28,2.25,-52,30.3,2.3,-54.7' }
    }
    if ($Alienage -in @('Gate','Bank','Stand')) {
        $vars.PARAGON_START = if ($Alienage -eq 'Stand') { '33,107' } else { '99.6,108' }
        $vars.PARAGON_FACING = '0'
    }
    if ($Alienage -eq 'Torch') { $vars.PARAGON_SCREENSHOT_FRAMES = '18' }
    if ($Alienage -eq 'Run') {
        $vars.Remove('PARAGON_CAMERA')
        $vars.PARAGON_FOLLOW = '1'
        $vars.PARAGON_START = '66,58'
        $vars.PARAGON_FACING = '90'
        $vars.PARAGON_MOVE = 'player,48,58'
        $vars.PARAGON_SCREENSHOT_DELAY = '6.5'
        $vars.PARAGON_SCREENSHOT_FRAMES = '24'
    }
}
if ($CheckFlicker) {
    if ($Alienage -ne 'Road') { throw 'Use -CheckFlicker with -Alienage Road for a fixed camera.' }
    $vars.PARAGON_SIZE = '3840,2160'
    $vars.PARAGON_START = '99.6,108'
    $vars.PARAGON_SCREENSHOT_DELAY = '6.5'
    $vars.PARAGON_SCREENSHOT_FRAMES = '12'
}
if ($Water) {
    if ($Store -or $Indoor) { throw 'Select a single test area.' }
    $start.Arguments = 'lak100d'
    $vars.Remove('PARAGON_FOLLOW')
    $vars.PARAGON_CAMERA = if ($Water -eq 'Lake') { '292,3,-235,287,1.4,-275' } else { '298,3.9,-309,295,2,-327' }
}
if ($NoReflections) { $vars.PARAGON_RT_REFLECTIONS = '0' }
if ($Store) {
    # Load Alarith's Store without the origin campaign intro or any player save.
    $vars.Remove('PARAGON_FOLLOW')
    $vars.PARAGON_CAMERA = '3.35,1.90,3.25,2.3,1.39,10.45'
    $vars.PARAGON_AREA_ID = '42'
}
foreach ($key in @($start.EnvironmentVariables.Keys)) {
    if ($key -like 'PARAGON_*') { $start.EnvironmentVariables.Remove($key) }
}
foreach ($entry in $vars.GetEnumerator()) { $start.EnvironmentVariables[$entry.Key] = [string]$entry.Value }
Write-Host "Capture directory $dir"
$process = [System.Diagnostics.Process]::Start($start)
try {
    if (-not $process.WaitForExit(180000)) {
        $process.Kill()
        throw 'Timed out waiting for the screenshot.'
    }
    if ($process.ExitCode -ne 0) { throw "Game exited with code $($process.ExitCode). See $log" }
} finally { $process.Dispose() }
if (-not (Test-Path -LiteralPath $png)) { throw 'No screenshot captured.' }
if ($Alienage -eq 'Run' -and !(Test-Path -LiteralPath (Join-Path $dir 'frame-23.png'))) {
    throw "Incomplete moving-camera capture in $dir"
}
$text = Get-Content -Raw -LiteralPath $log
$paths = @{ Off = 0; Low = 1; Medium = 2; High = 4 }[$GiQuality]
if ($PathTracing -and $paths -eq 0) { $paths = 1 }
$checks = @('PARAGON_RT: built [1-9]\d* rigid',
    "tracing ambient occlusion and light visibility, path tracing=$($PathTracing.IsPresent), GI paths=$paths")
# The stationary flicker capture deliberately keeps the player outside the view.
if (!$CheckFlicker) { $checks += 'PARAGON_RT: [1-9]\d* skinned' }
if ($DisableBakedLighting -and $PathTracing) {
    $checks += 'PARAGON_RT: baked lighting disabled=true'
} elseif ($text -match 'PARAGON_RT: baked lighting disabled=true') {
    throw "Unexpected baked lighting override in $log"
}
if ($Store) {
    # Seven room lamps in den202d_0_ll. The three character fills belong to the figure pass.
    $checks += 'scene point lights=7\b'
} elseif (-not $Indoor) { $checks += ', [1-9]\d* foliage meshes, [1-9]\d* cutout atlases' }
if (($Water -or $Alienage -in @('Bridge','Gate','Bank')) -and -not $NoReflections) { $checks += 'PARAGON_RT: tracing water reflections' }
if ($NoReflections -and $text -match 'PARAGON_RT: tracing water reflections') { throw 'Unexpected reflection pass.' }
if ($Upscaling -ne 'off') { $checks += 'created FSR 3\.1 .* context' }
if ($Denoiser -ne 'Off') {
    $index = [array]::IndexOf(@('Off','REBLUR Low','REBLUR Medium','REBLUR High','RELAX Low','RELAX Medium','RELAX High'), $Denoiser)
    $checks += "NRD: lighting dispatch choice=$index"
    if (($Water -or $Alienage -in @('Bridge','Gate','Bank')) -and -not $NoReflections) {
        $checks += "NRD: reflection dispatch choice=$index"
    }
} elseif ($text -match 'NRD: .* dispatch choice') { throw 'Unexpected NRD dispatch.' }
foreach ($pattern in $checks) {
    if ($text -notmatch $pattern) { throw "Missing render event matching $pattern. See $log" }
}
if ($text -match '"level":"ERROR"|dispatch failed|skipping dispatch') { throw "Rendering error in $log" }
if ($CheckFlicker) {
    & python (Join-Path $PSScriptRoot 'check_flicker.py') $dir
    if ($LASTEXITCODE -ne 0) { throw "Flicker check failed in $dir" }
}
Write-Host "Passed. Inspect $png"
