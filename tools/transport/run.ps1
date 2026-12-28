param([Parameter(Mandatory)][string]$Root,[string]$Game=$env:PARAGON_GAME,
    [ValidateSet('Checks','Base','Fit','Modes','Motion','Environment','All')][string]$Stage='All')
$ErrorActionPreference='Stop'
$Root=[IO.Path]::GetFullPath($Root)
$scenes='royal','hall','hero','chantry','library2','lake','wood','castle','bazaar','campfire'
function Save-TransportShot($key,$mode,$label,$pass='Final',$delay=4,$count=3,$motion='still',$exclude=@(),$gains=@(),$fill=@()){
    $target=Join-Path $Root "$key-$label"
    if(Test-Path "$target/done"){return}
    $p=@{Game=$Game;Scene=($key -replace '^basis/','');Mode=$mode;View=$pass;OutputFolder=$target;Seconds=$delay;Frames=$count;Motion=$motion;AtlasFolder="$Root/cache"}
    if($exclude.Count){$p.Omit=$exclude}
    if($fill.Count){$p.Fill=$fill}
    if($gains.Count){$p.Gains=$gains}
    for($trial=0;$trial -lt 2;$trial++){
        try { & "$PSScriptRoot/../lighting-study.ps1" @p }
        catch {
            if($trial -or $_.Exception.Message -notlike 'Transport did not start*'){throw}
            Rename-Item -LiteralPath $target -NewName ("cold-"+[guid]::NewGuid().ToString('N'))
            $delay+=9
            $p.Seconds=$delay
            continue
        }
        $log=Get-Content "$target/frame.err" -Raw
        $before=($log -split 'Saving a floating point screenshot',2)[0]
        if($mode -eq 'Original' -or ($mode -eq 'Relief' -and $before -match 'resolving material') -or $before -match 'Transport frame=8 '){break}
        Rename-Item -LiteralPath $target -NewName ("discarded-"+[guid]::NewGuid().ToString('N'))
        if($trial -eq 1){throw "Capture preceded shader readiness for $key $mode"}
        $delay+=6
        $p.Seconds=$delay
    }
    if($mode -in 'Calibrated','Directional','Frequency','Atlas','Environment' -and $pass -ne 'Raw' -and $log -notmatch 'NRD: lighting dispatch choice=6'){throw "No NRD for $target"}
    if($mode -eq 'Reference' -and $log -match 'NRD: lighting dispatch'){throw "Unexpected NRD for $target"}
    if($mode -eq 'Environment' -and $log -notmatch 'Transport area fill and authored fog'){throw "Rebuild for $mode"}
    Set-Content "$target/done" "$key $mode $pass $delay $count $motion"
    "$key $label $pass"
}
if($Stage -in 'Checks','All'){
    foreach($pass in 'Final','Magenta','Sweep','ForceMatte','ForceMetal','Coverage','Direct','Bounce1','Bounce2','Bounce3','Raw','Denoised','Visibility','Normals','Roughness','Metallic','Baked','Emission','Volume','Gloss','Indirect','Radiance'){
        $n=if($pass -eq 'Sweep'){12}else{3}
        Save-TransportShot royal Calibrated "check$pass" $pass 4 $n still @() @(1,1,1)
    }
    foreach($mask in 'Lamps','Shadows','Indirect','Specular','Emission','Patches','Volume','Fog'){
        Save-TransportShot royal Calibrated "minus$mask" Final 4 3 still @($mask) @(1,1,1)
    }
    Save-TransportShot hall Reference Long Final 22
    Save-TransportShot hall Reference Short Final 4
}
if($Stage -in 'Base','All'){
    foreach($key in $scenes){
        Save-TransportShot $key Original Original
        Save-TransportShot $key Relief A
        Save-TransportShot $key Reference B Final 9
    }
}
if($Stage -in 'Fit','All'){
    python "$PSScriptRoot/fit.py" $Root
    if($LASTEXITCODE){throw 'Fit failed'}
}
if($Stage -in 'Modes','All'){
    $fits=Get-Content "$Root/gains.json" -Raw|ConvertFrom-Json
    foreach($key in $scenes){
        $gain=$fits.$key
        Save-TransportShot $key Calibrated C Final 5 3 still @() $gain
        Save-TransportShot $key Atlas D Final 6 3 still @() $gain
        Save-TransportShot $key Directional E Final 6 3 still @() $gain
        Save-TransportShot $key Frequency F Final 5 3 still @() $gain
    }
    Save-TransportShot royal Directional Rebuilt Rebuilt 5 3 still @() $fits.royal
    Save-TransportShot royal Calibrated Correction Correction 4 3 still @() $fits.royal
}
if($Stage -in 'Motion','All'){
    $fits=Get-Content "$Root/gains.json" -Raw|ConvertFrom-Json
    foreach($kind in 'camera','actor'){
        foreach($mode in 'Original','Calibrated','Directional'){
            Save-TransportShot hero $mode "$kind$mode" Final 4 20 $kind @() $fits.hero
        }
    }
}
if($Stage -in 'Environment','All'){
    $fits=Get-Content "$Root/gains.json" -Raw|ConvertFrom-Json
    foreach($key in $scenes){
        if($key -eq 'hero'){continue}
        Save-TransportShot "basis/$key" Environment min Final 4 3 still @() @(.06,.06,.06) @(0,0,0)
        Save-TransportShot "basis/$key" Environment base Final 4 3 still @() $fits.$key @(0,0,0)
        Save-TransportShot "basis/$key" Environment fill Final 4 3 still @() @(.06,.06,.06) @(.2,.2,.2)
    }
    python "$PSScriptRoot/environment.py" $Root
    if($LASTEXITCODE){throw 'Environment fit failed'}
    $lighting=Get-Content "$Root/environment.json" -Raw | ConvertFrom-Json
    foreach($key in $scenes){
        $fit=$lighting.$key
        Save-TransportShot $key Environment G Final 5 3 still @() $fit.gain $fit.fill
    }
    foreach($kind in 'camera','actor'){
        Save-TransportShot hero Environment "$kind-G" Final 4 20 $kind @() $lighting.hero.gain $lighting.hero.fill
    }
}
