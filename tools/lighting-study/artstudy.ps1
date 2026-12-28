param([Parameter(Mandatory)][string]$Destination,[string]$Game=$env:PARAGON_GAME)
$env:PARAGON_STUDY_DIR=[IO.Path]::GetFullPath($Destination)
$ErrorActionPreference='Stop'
$env:PARAGON_GAME=$Game
$scenes='royal','hall','chantry','bazaar','hero','library2','lake','campfire','wood','castle'
$modes='Original','Hybrid','Selective','Guided','Residual','Full','Material','Relief'
function Invoke-StudyCapture($scene,$mode,$view,$label,$fit=1,$omitList=@()){
 $folder="${env:PARAGON_STUDY_DIR}/$scene-$label"
 if(Test-Path "$folder/done"){return}
 if(Test-Path "$folder/frame.png"){throw "Existing incomplete $folder"}
 $arg=@{Mode=$mode;View=$view;Scene=$scene;OutputFolder=$folder;Seconds=4;Fit=$fit}
 if($omitList.Count -gt 0){$arg['Omit']=$omitList}
 & "$PSScriptRoot/../lighting-study.ps1" @arg
 if (!(Test-Path "$folder/mem.csv") -or (Get-Content "$folder/mem.csv") -match ',0$'){Write-Warning "memory $folder"}
 Set-Content "$folder/done" "$scene $mode $view $fit"
 "$scene $label $fit"
}
foreach($scene in $scenes){
 foreach($mode in $modes){Invoke-StudyCapture $scene $mode Final $mode}
}
foreach($v in 'Baked','Direct','Indirect','Visibility','Roughness','Metallic','Emission','Ambient','Volume'){
 Invoke-StudyCapture royal Material $v $v
}
Invoke-StudyCapture chantry Material Volume Volume
Invoke-StudyCapture hall Material Emission Emission
Invoke-StudyCapture hero Material Roughness Roughness
Invoke-StudyCapture hero Material Ambient Ambient
Invoke-StudyCapture bazaar Material Visibility Visibility
Invoke-StudyCapture library2 Material Baked Baked
foreach($scene in $scenes){Invoke-StudyCapture $scene Material Final Probe 0.55}
python "$PSScriptRoot/artfit.py"
if($LASTEXITCODE){throw "Fitting failed"}
$fits=Get-Content ${env:PARAGON_STUDY_DIR}/fits.json -Raw|ConvertFrom-Json
foreach($scene in $scenes){
 Invoke-StudyCapture $scene Material Final Fitted $fits.$scene
}
foreach($c in 'Direct','Indirect','Baked','Emission','Shadows','Specular','Patches','Volume','Ambient'){
 Invoke-StudyCapture royal Material Final "no$c" 1 @($c)
}


Invoke-StudyCapture royal Material Direct Open 1 @('Shadows')
Invoke-StudyCapture bazaar Material Direct Direct
Invoke-StudyCapture bazaar Material Direct Open 1 @('Shadows')
python "$PSScriptRoot/artreport.py"
if($LASTEXITCODE){throw "Report failed"}
