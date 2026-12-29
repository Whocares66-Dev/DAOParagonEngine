# Standalone area viewer. No changes to player saves or global graphics settings.
[CmdletBinding()]
param(
    [ValidateSet('Original','Hybrid','Selective','Guided','Residual','Full','Material','Relief','Reference','Calibrated','Atlas','Directional','Frequency','Environment')]
    [string]$Mode='Material',
    [ValidateSet('Final','Direct','Indirect','Baked','Emission','Visibility','Roughness','Metallic','Volume','Ambient','Raw','Denoised','Normals','Coverage','Rebuilt','Bounce1','Bounce2','Bounce3','Gloss','Magenta','Sweep','ForceMetal','ForceMatte','Radiance','Correction')]
    [string]$View='Final',
    [ValidateSet('Direct','Indirect','Baked','Emission','Shadows','Specular','Patches','Volume','Ambient','Lamps','Sun','Windows','Sky','Calibration','Cache','Fog')]
    [string[]]$Omit=@(),
    [string]$Scene='hall',
    [ValidateSet('camera','actor','still')][string]$Motion='still',
    [ValidateRange(1,32)][int]$Frames=3,
    [string]$AtlasFolder,
    [double[]]$Gains,
    [double[]]$Fill,
    [switch]$NoFilter,
    [switch]$RawGloss,
    [ValidateCount(3,3)][double[]]$FigureFill,
    [ValidateRange(0.25,2.0)][double]$Fit=1,
    [string]$Game=$env:PARAGON_GAME,
    [string]$Exe=(Join-Path $PSScriptRoot '../target/release/paragon.exe'),
    [string]$OutputFolder,
    [ValidateRange(2,60)][int]$Seconds=5
)
$ErrorActionPreference='Stop'
$scenes=@(
    @('orz000d:1310','hall','0,2,11,0,1,-6'),
    @('orz000d:1310','hero','1.4,1.7,10.6,0,1.45,12.6'),
    @('hrt001d:1010','chantry','-15,1.65,3,-5,1,3'),
    @('brc000d:1100','campfire','223,2.2,-295,236,1,-302'),
    @('lak503d:300','library2','1.75,2.15,0.2,0,1.75,-5'),
    @('lak300d:298','lake','134,1.8,-184,130,1,-192'),
    @('orz303d:28','royal','-58,1.6,-6.6,-61,1.35,-15'),
    @('brc100d:1110','wood','131,21.4,-131,135,20.5,-145'),
    @('hrt201d:66','castle','-46,2.1,2.4,-38,1.7,-2'),
    @('den400d:610','bazaar','66,1.3,-54,61,1.1,-64')
)
$choice=$scenes | Where-Object {$_[1] -eq $Scene} | ForEach-Object { [pscustomobject]@{Area=$_[0];Camera=$_[2]} }
if (!$choice) {throw "Unknown scene. Choose hall, hero, chantry, campfire, library2, lake, royal, wood, castle or bazaar."}
$patchGain=$null
$useEnvironment=$Mode -eq 'Environment'
if($useEnvironment){
    $Mode='Calibrated'
    if(!$Fill){
        $fitFile="$PSScriptRoot/transport/environment.json"
        $calibration=(Get-Content -Raw $fitFile|ConvertFrom-Json).$Scene
        if(!$calibration){throw "No environmental fit for $Scene"}
        if (!$FigureFill -and $calibration.PSObject.Properties['figure']) { $FigureFill=$calibration.figure }
        if ($calibration.PSObject.Properties['patchGain']) { $patchGain=$calibration.patchGain }
        $Fill=$calibration.fill
        if(!$Gains){$Gains=$calibration.gain}
    }
    if($Fill.Count -ne 3){throw 'Expected RGB fill'}
}
$modes=@('Original','Hybrid','Selective','Guided','Residual','Full','Material','Relief','Reference','Calibrated','Atlas','Directional','Frequency')
$views=@('Final','Direct','Indirect','Baked','Emission','Visibility','Roughness','Metallic','Volume','Ambient','Raw','Denoised','Normals','Coverage','Rebuilt','Bounce1','Bounce2','Bounce3','Gloss','Magenta','Sweep','ForceMetal','ForceMatte','Radiance','Correction')
$flags=@('Direct','Indirect','Baked','Emission','Shadows','Specular','Patches','Volume','Ambient','Lamps','Sun','Windows','Sky','Calibration','Cache','Fog')
$mask=0
foreach($item in $Omit){$mask=$mask -bor (1 -shl $flags.IndexOf(($flags | Where-Object {$_ -eq $item})))}
$rt=$Mode -ne 'Original'
if (!$rt -and ($View -ne 'Final' -or $mask)) {throw 'Use a tracing mode to access the debug passes.'}
if($modes.IndexOf(($modes|Where-Object {$_ -eq $Mode})) -lt 8 -and ($views.IndexOf(($views|Where-Object {$_ -eq $View})) -gt 9 -or $mask -gt 511)){throw 'Choose a reconstruction mode for these diagnostics.'}
if($Mode -eq 'Reference' -and $View -eq 'Denoised'){throw 'Use Calibrated with Calibration omitted to test the NRD branch.'}
$exePath=(Resolve-Path -LiteralPath $Exe).Path
$capture=[bool]$OutputFolder
if (!$capture) {$OutputFolder=Join-Path $env:LOCALAPPDATA "ParagonLightingStudy/$Scene-$(if($useEnvironment){'Environment'}else{$Mode})"}
$dir=[IO.Path]::GetFullPath($OutputFolder)
if($capture -and (Test-Path "$dir/frame.png")){throw "Capture already exists in $dir"}
New-Item -ItemType Directory -Force -Path "$dir/Settings" | Out-Null
@"
[Graphics]
EnhancedAo = Off
RayTracedAo = $rt
RayTracedAoQuality = High
RayTracedGi = $(if($rt){'High'}else{'Off'})
RayDenoiser = $(if($rt -and !$NoFilter -and $Mode -ne 'Reference' -and $View -ne 'Raw'){'RELAX High'}else{'Off'})
PathTracedIndirect = $rt
DisableBakedLighting = False
"@ | Set-Content -LiteralPath "$dir/Settings/paragon.ini" -Encoding ascii
$area,$id=$choice.Area.Split(':')
$info=[Diagnostics.ProcessStartInfo]::new($exePath,$area)
$info.UseShellExecute=$false
$info.WorkingDirectory=(Split-Path $PSScriptRoot -Parent)
$envs=$info.EnvironmentVariables
foreach($name in @($envs.Keys | Where-Object {$_ -like 'PARAGON_*'})) {$envs.Remove($name)}
if($Game){$envs['PARAGON_GAME']=$Game}
$envs['PARAGON_SAVES']=$dir
$envs['PARAGON_OPTIONS']="$dir/Settings/DragonAge.ini"
$envs['PARAGON_DOCUMENTS']="$dir/Documents"
$envs['PARAGON_NO_MODS']='1'
$envs['PARAGON_GUI']='off'
$envs['PARAGON_SOUND']='off'
$envs['PARAGON_VOICE']='off'
$envs['PARAGON_SIZE']='1920,1080'
$envs['PARAGON_UPSCALING']='native'
$envs['PARAGON_FPS_LIMIT']='0'
$envs['PARAGON_AREA_ID']=$id
$envs['PARAGON_CAMERA']=$choice.Camera
$envs['PARAGON_RT']=[string][int]$rt
$envs['PARAGON_STUDY']=[string]$modes.IndexOf(($modes | Where-Object {$_ -eq $Mode}))
$envs['PARAGON_VIEW']=[string]$views.IndexOf(($views | Where-Object {$_ -eq $View}))
$envs['PARAGON_OMIT']=[string]$mask
$envs['PARAGON_FIT']=$Fit.ToString([Globalization.CultureInfo]::InvariantCulture)
if($useEnvironment){
    $envs['PARAGON_AUTHORED_FOG']='1'
    if ($null -ne $patchGain) {
        $envs['PARAGON_PATCH_GAIN']=$patchGain.ToString([Globalization.CultureInfo]::InvariantCulture)
    }
    $names='R','G','B'
    for($i=0;$i -lt 3;$i++){
        $envs['PARAGON_FILL_'+$names[$i]]=$Fill[$i].ToString([Globalization.CultureInfo]::InvariantCulture)
    }
}
if($RawGloss){$envs['PARAGON_GLOSS_RAW']='1'}
if($FigureFill){
    if(!$useEnvironment){throw 'FigureFill requires Environment mode'}
    $channels='R','G','B'
    for($i=0;$i -lt 3;$i++){
        $envs['PARAGON_FIGURE_'+$channels[$i]]=$FigureFill[$i].ToString([Globalization.CultureInfo]::InvariantCulture)
    }
}
if($Motion -ne 'still'){$envs['PARAGON_MOTION']=$Motion}
if([int]$envs['PARAGON_STUDY'] -ge 9){
    $file="$PSScriptRoot/transport/gains.json"
    if(!$Gains -and (Test-Path $file)){$Gains=(Get-Content -Raw $file|ConvertFrom-Json).$Scene}
    if($Gains){
        if($Gains.Count -ne 3){throw 'Expected three gains'}
        $channels='RED','GREEN','BLUE'
        for($i=0;$i -lt 3;$i++){$envs['PARAGON_'+$channels[$i]]=$Gains[$i].ToString([Globalization.CultureInfo]::InvariantCulture)}
    }
}
if($Mode -in 'Atlas','Directional' -and $View -notin 'Magenta','Sweep' -and !$mask){
    if(!$AtlasFolder){$AtlasFolder=Join-Path $env:LOCALAPPDATA 'ParagonLightingStudy/Atlas'}
    $null=New-Item -ItemType Directory -Force -Path $AtlasFolder
    $revision=(Get-Item -LiteralPath $exePath).LastWriteTimeUtc.Ticks
    $envs['PARAGON_ATLAS']=[IO.Path]::GetFullPath("$AtlasFolder/$area-$id-$Mode-$revision.bin")
}
$envs['PARAGON_GPU']='1'
$envs['PARAGON_FPS']='1'
$envs['RUST_LOG']='warn,paragon_engine=info'
if ($capture) {
    $envs['PARAGON_SCREENSHOT']="$dir/frame.png"
    $envs['PARAGON_SCREENSHOT_DELAY']=[string]$Seconds
    $envs['PARAGON_SCREENSHOT_FRAMES']=[string]$Frames
    try {
        $cat=[Diagnostics.PerformanceCounterCategory]::new('GPU Process Memory')
        $null=$cat.GetInstanceNames()
    } catch { $cat=$null }
    $info.WindowStyle='Hidden'
    $info.CreateNoWindow=$true
    $info.RedirectStandardError=$true
    $info.RedirectStandardOutput=$true
}
$proc=[Diagnostics.Process]::Start($info)
if (!$capture) {return}
$stderr=$proc.StandardError.ReadToEndAsync()
$stdout=$proc.StandardOutput.ReadToEndAsync()
Start-Sleep -Milliseconds ([Math]::Max(1000,[Math]::Min(4500,$Seconds*1000-1200)))
try {
    $ram=(Get-Process -Id $proc.Id).WorkingSet64
    $mem=foreach($inst in $cat.GetInstanceNames()){
        if($inst -like "pid_$($proc.Id)_*"){
            $counter=[Diagnostics.PerformanceCounter]::new('GPU Process Memory','Dedicated Usage',$inst)
            $counter.RawValue
            $counter.Dispose()
        }
    }
    "$ram,$(($mem|Measure-Object -Sum).Sum)"|Set-Content "$dir/mem.csv" -Encoding ascii
} catch { Write-Warning "GPU memory unavailable for $Scene" }
if (!$proc.WaitForExit(120000)) { $proc.Kill(); throw "Timed out in $Scene" }
$stderr.Result|Set-Content "$dir/frame.err" -Encoding utf8
$stdout.Result|Set-Content "$dir/frame.out" -Encoding utf8
if ($proc.ExitCode -ne 0 -or !(Test-Path "$dir/frame.png") -or $stderr.Result -cmatch ' ERROR |panicked') {throw "Check $dir/frame.err"}
if ($rt -and ($stderr.Result -notmatch 'path tracing=true' -or $stderr.Result -notmatch "Lighting study mode=$($envs['PARAGON_STUDY']) view=$($envs['PARAGON_VIEW']) ")){throw "Tracing unavailable in $dir"}
if (!$rt -and $stderr.Result -match 'ray_lighting=|NRD: lighting dispatch') {throw 'Baseline incorrectly traced'}

if([int]$envs['PARAGON_STUDY'] -ge 8 -and $stderr.Result -notmatch 'Transport frame='){throw "Transport did not start in $dir"}
