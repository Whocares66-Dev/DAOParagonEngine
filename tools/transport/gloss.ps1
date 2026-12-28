param([Parameter(Mandatory)][string]$Root,[string]$Game=$env:PARAGON_GAME)
$ErrorActionPreference='Stop'
$Root=[IO.Path]::GetFullPath($Root)
function Save-GlossCapture($scene,$tag,$extra=@{},$seconds=5){
    $dir=Join-Path $Root "$scene-$tag"
    if(Test-Path "$dir/done"){return}
    $options=@{Game=$Game;Scene=$scene;Mode='Environment';Seconds=$seconds;OutputFolder=$dir;Frames=3}
    foreach($k in $extra.Keys){$options[$k]=$extra[$k]}
    for($trial=0;$trial -lt 2;$trial++){
        try{& "$PSScriptRoot/../lighting-study.ps1" @options}
        catch{if($trial -or $_.Exception.Message -notlike 'Transport did not start*'){throw}}
        $log=Get-Content "$dir/frame.err" -Raw
        $before=($log -split 'Saving a floating point screenshot',2)[0]
        if($options.Mode -eq 'Original' -or ($before -match 'Transport frame=8 ' -and $before -match 'Transport figure fill and raw gloss')){break}
        if($trial){throw "Renderer failed to warm up for $scene $tag"}
        Rename-Item -LiteralPath $dir -NewName ('warmup-'+[guid]::NewGuid().ToString('N'))
        $options.Seconds+=9
    }
    if($options.Mode -eq 'Environment' -and $log -notmatch 'NRD: lighting dispatch choice=6'){throw "Missing diffuse denoiser for $tag"}
    Set-Content "$dir/done" "$scene $($options.Mode) Final $($options.Seconds) $($options.Frames) still"
    "$scene $tag"
}
Save-GlossCapture hall G @{} 10
Save-GlossCapture hall Unfiltered @{RawGloss=$true}
Save-GlossCapture hall FilteredGloss @{View='Gloss'}
Save-GlossCapture hero G @{}
Save-GlossCapture hero Warm @{FigureFill=@(.12,.06,.035)}
Save-GlossCapture hero Key @{FigureFill=@(.28,.14,.065)}
Save-GlossCapture royal G @{}
Save-GlossCapture hall Matte @{View='ForceMatte'}
Save-GlossCapture royal Metal @{View='ForceMetal'}
Save-GlossCapture hall Reference @{Mode='Reference'}
Save-GlossCapture hall Atlas @{Mode='Atlas';AtlasFolder="$Root/cache"}
Save-GlossCapture hall Directional @{Mode='Directional';AtlasFolder="$Root/cache"}
Save-GlossCapture hall RawPan @{RawGloss=$true;Motion='camera';Frames=12}
Save-GlossCapture hall Pan @{Motion='camera';Frames=12}
foreach($scene in 'chantry','library2','lake','wood','castle','bazaar','campfire'){
    Save-GlossCapture $scene G
}
