param([string]$Game=$env:PARAGON_GAME,[switch]$Check)
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
[Windows.Forms.Application]::EnableVisualStyles()
$form=[Windows.Forms.Form]::new()
$form.Text='Paragon | Vulkan lighting study'
$form.ClientSize=[Drawing.Size]::new(580,540)
$form.Font=[Drawing.Font]::new('Segoe UI',10)
$form.StartPosition='CenterScreen'
$form.FormBorderStyle='FixedDialog'
$form.MaximizeBox=$false
function New-Field($kind,$text,$x,$y,$width,$height=30) {
    $field=New-Object "System.Windows.Forms.$kind"
    $field.SetBounds($x,$y,$width,$height)
    $field.Text=$text
    $form.Controls.Add($field)
    return $field
}
function New-Choice($title,$top,$list,$default=0){
    $null=New-Field Label $title 20 ($top+3) 115
    $field=New-Field ComboBox '' 140 $top 415
    $field.DropDownStyle='DropDownList'
    $field.Items.AddRange($list)
    $field.SelectedIndex=$default
    return $field
}
$null=New-Field Label 'Game folder' 20 23 115
$path=New-Field TextBox $Game 140 20 326
$pick=New-Field Button 'Browse' 474 17 81
$pick.Add_Click({
    $chooser=[Windows.Forms.FolderBrowserDialog]::new()
    if($chooser.ShowDialog() -eq 'OK'){$path.Text=$chooser.SelectedPath}
    $chooser.Dispose()
})
$keys='hall','hero','chantry','campfire','library2','lake','royal','wood','castle','bazaar'
$names='Original','Hybrid','Selective','Guided','Residual','Full','Material','Relief','Reference','Calibrated','Atlas','Directional','Frequency','Environment'
$scene=New-Choice 'Location' 64 @('Hall of Heroes','Hall of Heroes - Character','Chantry','Dalish Camp','Circle Tower','Lake Calenhad Docks','Orzammar Royal Palace','Brecilian Forest','Castle Cousland','Denerim Market')
$mode=New-Choice 'Renderer' 108 @('Original Paragon - RT and PT off','Enhanced Hybrid','Selective direct replacement','Lightmap-guided PT','Residual PT','Full artist-guided PT - experimental','Material-aware reconstruction','A - Local visibility','B - Independent progressive reference','C - Calibrated reconstruction','D - Sparse irradiance lightmap','E - Directional atlas and probes','F - Frequency separation','G - Fitted environment and authored fog') 13
$view=New-Choice 'Pass' 152 @('Final','Direct','Indirect','Baked','Emission','Visibility','Roughness','Metallic','Volume','Ambient','Raw','Denoised','Normals','Coverage','Rebuilt','Bounce1','Bounce2','Bounce3','Gloss','Magenta','Sweep','ForceMetal','ForceMatte','Radiance','Correction')
$null=New-Field Label 'Source scale' 20 200 115
$scale=New-Field NumericUpDown '' 140 196 95
$scale.DecimalPlaces=2
$scale.Minimum=0.25
$scale.Maximum=2
$scale.Increment=0.05
$scale.Value=1
$null=New-Field Label 'Legacy modes only' 250 200 305
$null=New-Field Label 'Tick contributions to omit from this test' 20 242 535
$exclude=New-Field CheckedListBox '' 20 273 535 145
$exclude.MultiColumn=$true
$exclude.ColumnWidth=170
$exclude.CheckOnClick=$true
$exclude.Items.AddRange(@('Direct','Indirect','Baked','Emission','Shadows','Specular','Patches','Volume','Ambient','Lamps','Sun','Windows','Sky','Calibration','Cache','Fog'))
function Update-Controls {
    $view.Enabled=$exclude.Enabled=($mode.SelectedIndex -gt 0)
    $scale.Enabled=($mode.SelectedIndex -ge 2 -and $mode.SelectedIndex -lt 8)
}
$mode.Add_SelectedIndexChanged({Update-Controls})
$null=New-Field Label '1920 x 1080   /   Native   /   B accumulates with a fixed camera. Close each viewer before launching the next test.' 20 412 535 56
$run=New-Field Button 'Launch viewer' 20 469 535 44
$run.Add_Click({
    try {
        if(!(Test-Path -LiteralPath $path.Text -PathType Container)){throw 'Choose the Dragon Age installation folder.'}
        $argsForViewer=@{Game=$path.Text;Scene=$keys[$scene.SelectedIndex];Mode=$names[$mode.SelectedIndex]}
        if($view.Enabled){$argsForViewer.View=$view.Text;$argsForViewer.Omit=@($exclude.CheckedItems)}
        if($scale.Enabled){$argsForViewer.Fit=$scale.Value}
        & "$PSScriptRoot/lighting-study.ps1" @argsForViewer
    } catch {[Windows.Forms.MessageBox]::Show($_.Exception.Message)}
})
Update-Controls
if(!$Check){$null=$form.ShowDialog()}
$form.Dispose()
