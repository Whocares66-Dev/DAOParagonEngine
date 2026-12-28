param([Parameter(Mandatory)][string]$Root, [Parameter(Mandatory)][string]$Out,
      [string[]]$Keys=@('hall','hero','chantry','campfire','library2','lake','royal','wood','castle','bazaar'))
$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.Drawing
$names=[ordered]@{hall='Hall of Heroes';hero='Hall of Heroes - Character';inn='Redcliffe Inn';chantry='Chantry';wood='Brecilian Forest';castle='Castle Cousland';bazaar='Denerim Market';smith='Redcliffe Blacksmith';library='Circle Tower';lake='Lake Calenhad Docks';royal='Orzammar Royal Palace';harbour='Redcliffe Village';harbournight='Redcliffe at Night';campfire='Dalish Camp';vault='Redcliffe Castle Dungeon';pier='Redcliffe Waterfront';moon='Redcliffe Waterfront at Night';library2='Circle Tower';lake2='Lake Calenhad Docks';view='Redcliffe Village';nightview='Redcliffe at Night'}

New-Item -ItemType Directory -Path "$out/PNG","$out/JPG" -Force|Out-Null
function Make-Brush($hex){[Drawing.SolidBrush]::new([Drawing.ColorTranslator]::FromHtml($hex))}
$gold=Make-Brush '#E8BC76';$light=Make-Brush '#FFF3D9';$smoke=Make-Brush '#D4D2CA';$dark=Make-Brush '#16191C'
function Put-Text($txt,$font,$size,$brush,$x,$y,$style=0){
 $type=[Drawing.Font]::new($font,[single]$size,[Drawing.FontStyle]$style,[Drawing.GraphicsUnit]::Pixel)
 $g.DrawString($txt,$type,$brush,[single]$x,[single]$y)
 $type.Dispose()
}
$jpg=[Drawing.Imaging.ImageCodecInfo]::GetImageEncoders()|Where-Object MimeType -eq 'image/jpeg'
$ep=[Drawing.Imaging.EncoderParameters]::new(1)
$ep.Param[0]=[Drawing.Imaging.EncoderParameter]::new([Drawing.Imaging.Encoder]::Quality,[long]94)
foreach($k in $keys){
 $title=$names[$k]
 $dest=$title.Replace(' ','-')
 $sheet=[Drawing.Bitmap]::new(3840,1230)
 $g=[Drawing.Graphics]::FromImage($sheet)
 $g.TextRenderingHint=[Drawing.Text.TextRenderingHint]::AntiAliasGridFit
 $g.Clear([Drawing.ColorTranslator]::FromHtml('#101215'))
 $g.FillRectangle($dark,0,0,3840,156)
 Put-Text 'DRAGON AGE   /   ORIGINS' 'Segoe UI' 39 $gold 50 52 1
 $f=[Drawing.Font]::new('Georgia',72,[Drawing.FontStyle]::Regular,[Drawing.GraphicsUnit]::Pixel)
 $w=$g.MeasureString($title,$f).Width
 $f.Dispose()
 Put-Text $title 'Georgia' 72 $light (1920-$w/2) 32
 Put-Text 'PARAGON   /   VULKAN' 'Segoe UI' 39 $gold 3350 52 1
 foreach($i in 0,1){
  $tag=@("Original","G")[$i]; $src="$Root/$k-$tag"
  $log=Get-Content "$src/frame.err" -Raw -ErrorAction Stop
  $ini=Get-Content "$src/Settings/paragon.ini" -Raw
  if(($log -cmatch ' ERROR |panicked') -or ($ini -notmatch 'DisableBakedLighting = False') -or (($log -match 'GI paths=4') -ne [bool]$i) -or (($log -match 'NRD: lighting dispatch choice=6') -ne [bool]$i) -or (($ini -match 'PathTracedIndirect = True') -ne [bool]$i)){throw "Check $src"}
  if(!(Test-Path "$src/done")){throw "Incomplete capture $src"}
  if($i -and $log -notmatch 'Transport area fill and authored fog'){throw "Missing fitted environment $src"}
  $im=[Drawing.Image]::FromFile("$src/frame.png")
  if($im.Width -ne 1920 -or $im.Height -ne 1080){throw "Size $src"}
  $x=1920*$i
  $g.DrawImage($im,[Drawing.Rectangle]::new($x,156,1920,920),0,50,1920,920,[Drawing.GraphicsUnit]::Pixel)
  $im.Dispose()
 }
 $g.FillRectangle($gold,1918,156,4,920)
 $g.FillRectangle($gold,0,152,3840,4)
 $g.FillRectangle($smoke,62,1124,9,60)
 $g.FillRectangle($gold,1982,1124,9,60)
 Put-Text 'BEFORE' 'Segoe UI' 57 $light 100 1110 1
 Put-Text 'Paragon  /  RT off  /  Path tracing off' 'Segoe UI' 44 $smoke 420 1124
 Put-Text 'AFTER' 'Segoe UI' 57 $gold 2020 1110 1
 Put-Text 'Fitted environment  /  RT + path tracing' 'Segoe UI' 44 $light 2310 1124
 $g.Dispose()
 $sheet.Save("$out/PNG/$dest.png",[Drawing.Imaging.ImageFormat]::Png)
 $sheet.Save("$out/JPG/$dest.jpg",$jpg,$ep)
 $sheet.Dispose()
 $title
}
$ep.Dispose()
foreach($brush in $gold,$light,$smoke,$dark){$brush.Dispose()}

