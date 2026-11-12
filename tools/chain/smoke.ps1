# smoke.ps1 <log dir>: the gate's last step, the game started once (the overseer's review, 2026-11-11, after master had
# not started for four days, bf81490e: the gate type-checked and tested, and nothing ever ran the game).
#
# Builds the game (the interface and the remote control on, as played), proves the exe is this build's, starts a new
# game (PARAGON_NEW_GAME: a human mage of the Circle, the mage origin's opening, with its creatures, scripts, HUD and
# controls) and lets it run until the screenshot. Fails on a failed build, a stale exe, a panic, a non-zero exit, no
# screenshot, or a hang (killed with its process tree after the timeout).
#
# What it does not prove: schedules entered only in conversation, combat, saving or a transition are never built here.
param([Parameter(Mandatory)][string]$Log)
# Run from the worktree under test (the gate runs a copy of tools/chain elsewhere). Cargo goes through that worktree's
# tools/build.ps1, as every build does.
# The run's three values: the game's own screenshot delay (seconds the game runs before it saves a frame and quits;
# Bevy compiles pipelines in the background, CLAUDE.md says 8 by default, a new game's opening needs longer), the window
# (width,height: the size the game is played at, PARAGON_SIZE) and the timeout (seconds before a game that has not quit
# is a hang and is killed).
$ScreenshotDelaySeconds = 20
$WindowSize = '1280,720'
$TimeoutSeconds = 300
$ErrorActionPreference = 'Continue'
New-Item -ItemType Directory -Force $Log | Out-Null
$start = Get-Date
# Where the build goes, read before the build: build.ps1 turns a CARGO_TARGET_DIR into an argument and unsets it.
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path (Get-Location) 'target' }
& ./tools/build.ps1 build -p paragon --features remote *> "$Log\smoke-build.log"
if ($LASTEXITCODE) { "smoke: the build failed (smoke-build.log)"; exit 1 }
$exe = Join-Path $target 'debug\paragon.exe'
# Cargo relinked it if the game compiled, so it must be newer than this step's start; if nothing compiled, it is fresh.
$compiled = Select-String -Path "$Log\smoke-build.log" -Pattern 'Compiling paragon v' -Quiet
if (-not (Test-Path $exe) -or ($compiled -and (Get-Item $exe).LastWriteTime -lt $start)) {
    "smoke: $exe is not this build's (a failed link leaves the old one)"; exit 1
}
$png = Join-Path $Log 'smoke.png'
Remove-Item -Force $png -ErrorAction SilentlyContinue
$saves = Join-Path $Log 'smoke-saves'
New-Item -ItemType Directory -Force $saves | Out-Null
# The game's own switches (CLAUDE.md): the new game, the frame saved after the delay, then the game quits.
$env:PARAGON_NEW_GAME = '3,1,2,4,Smoke'
$env:PARAGON_SCREENSHOT = $png
$env:PARAGON_SCREENSHOT_DELAY = "$ScreenshotDelaySeconds"
$env:PARAGON_SAVES = $saves
$env:PARAGON_SIZE = $WindowSize
$p = Start-Process -FilePath $exe -PassThru -NoNewWindow -RedirectStandardOutput "$Log\smoke-out.log" -RedirectStandardError "$Log\smoke-err.log"
try { $p.PriorityClass = 'AboveNormal' } catch {}
if (-not $p.WaitForExit($TimeoutSeconds * 1000)) {
    taskkill /PID $p.Id /T /F | Out-Null
    Start-Sleep -Seconds 2
    $gone = -not (Get-Process -Id $p.Id -ErrorAction SilentlyContinue)
    "smoke: no exit after $TimeoutSeconds s (a hang); killed: $gone"; exit 1
}
$panic = Select-String -Path "$Log\smoke-out.log", "$Log\smoke-err.log" -Pattern 'panicked at' | Select-Object -First 3
if ($panic) { "smoke: the game panicked:"; $panic | ForEach-Object { $_.Line.Substring(0, [Math]::Min(300, $_.Line.Length)) }; exit 1 }
if ($p.ExitCode -ne 0) { "smoke: the game exited with $($p.ExitCode)"; exit 1 }
# A script that aborts is no panic, exit or hang, but it stalls the game: the Harrowing's area script failing on a wrong
# pop stopped every new mage game before its intro (the overseer's review). Scripting logs each abort as
# "script <name> on event <n> of <object>: ... at 0x...".
$abort = Select-String -Path "$Log\smoke-out.log", "$Log\smoke-err.log" -Pattern 'paragon::scripting: script \S+ on event' | Select-Object -First 3
if ($abort) { "smoke: a script aborted:"; $abort | ForEach-Object { $_.Line.Substring(0, [Math]::Min(300, $_.Line.Length)) }; exit 1 }
if (-not (Test-Path $png)) { "smoke: no screenshot ($png)"; exit 1 }
"smoke: the game started and ran a new game for $env:PARAGON_SCREENSHOT_DELAY s ($png)"
exit 0
