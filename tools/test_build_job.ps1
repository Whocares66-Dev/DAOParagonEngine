# By hand: .\tools\test_build_job.ps1  -- checks tools/env.ps1's job object (a killed build pwsh takes its children along,
# and a build sharing sccache with it still finishes). Scratch target dirs under %TEMP%; DAOLIB_DIR as the build uses.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$env:DAOLIB_DIR = if ($env:DAOLIB_DIR) { $env:DAOLIB_DIR } else { 'C:\project\DAOLib-paragon' }
$names = 'cargo', 'rustc', 'cl', 'link'

function Start-Build($dir, $pkg, $noSccache) {
    $pre = if ($noSccache) { '$env:PARAGON_NO_SCCACHE=1; ' } else { '' }
    $cmd = "$pre. '$root/tools/env.ps1'; Set-Location '$root'; & cargo check -p $pkg --target-dir '$dir'; exit `$LASTEXITCODE"
    $enc = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($cmd))
    Start-Process pwsh -ArgumentList '-NoProfile', '-EncodedCommand', $enc -PassThru -WindowStyle Hidden
}
function Descendants($pid_) {
    $all = Get-CimInstance Win32_Process
    $out = @(); $queue = @($pid_)
    while ($queue) {
        $kids = $all | Where-Object { $queue -contains $_.ParentProcessId -and $_.ProcessId -ne $pid_ }
        $queue = @($kids | ForEach-Object ProcessId); $out += $kids
    }
    $out
}
function Wait-Children($proc, $min = 2) {
    for ($i = 0; $i -lt 120; $i++) {
        $k = Descendants $proc.Id | Where-Object { $names -contains ($_.Name -replace '\.exe$', '') }
        if (@($k).Count -ge $min) { return $k }
        Start-Sleep -Milliseconds 500
    }
    throw 'the build started no cargo/rustc'
}
$fail = $false

# (a) kill one build's pwsh by PID only; its compilers must die. Without sccache, whose server (outside the job on purpose)
# is rustc's parent otherwise; a cold build of the whole app is long enough to catch.
$a = Start-Build (Join-Path $env:TEMP 'job-test-a') paragon $true
$kids = Wait-Children $a
$ids = $kids.ProcessId
Stop-Process -Id $a.Id -Force
Start-Sleep -Seconds 5
$alive = @($ids | Where-Object { Get-Process -Id $_ -ErrorAction SilentlyContinue })
if ($alive.Count) { Write-Host "(a) FAIL: still alive: $($alive -join ',')"; $fail = $true; $alive | ForEach-Object { Stop-Process -Id $_ -Force -ErrorAction SilentlyContinue } }
else { Write-Host "(a) PASS: $($ids.Count) children ($(($kids.Name | Sort-Object -Unique) -join ',')) died with their pwsh" }

# (b) two builds sharing sccache; kill one, the other must finish with success.
$b1 = Start-Build (Join-Path $env:TEMP 'job-test-b1') paragon-core $false
$b2 = Start-Build (Join-Path $env:TEMP 'job-test-b2') paragon-core $false
Wait-Children $b1 1 | Out-Null
Start-Sleep -Seconds 3
Stop-Process -Id $b1.Id -Force
$b2.WaitForExit()
if ($b2.ExitCode -eq 0) { Write-Host '(b) PASS: the surviving build exited 0' } else { Write-Host "(b) FAIL: surviving build exit $($b2.ExitCode)"; $fail = $true }
exit [int]$fail
