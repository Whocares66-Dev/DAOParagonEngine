#!/bin/bash
# keeper.sh: the keeper's loop over a port run, every 5 minutes, until killed.
# - Queues the run's finished batches (port.py train) and starts the gate runner (master's gate.sh train) when no train
#   holds the queue's lock.
# - Asks watchdog.py whether the run should be restarted, and if so restarts it: the run is stopped, every slot's
#   incremental cache cleared (a build killed mid-way leaves half-written objects), the repository moved to master (a
#   failure logged), a RESTART mark written to the run's log and its marker touched, and `port.py run --pairs 6` started
#   on the run list. The run is restarted by nothing else.
# - Every 30 minutes, appends to the rate log the functions finished and landed in the last hour.
# Paths: the queue, the records and the slots are port.py's (GATE_QUEUE, PORT_RECORDS, PARAGON_REPO); this machine's
# own files sit beside the queue unless set: PORT_LOG (the run's log), PORT_RUN_LIST (its addresses), KEEPER_LOG.
CHAIN=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$CHAIN/../.." && pwd)
paths=$(cd "$CHAIN" && python -c "import os, port, watchdog; print(port.GATE_QUEUE); print(port.SLOTS); print(watchdog.LOG)") || exit 1
GATE_QUEUE=$(echo "$paths" | sed -n 1p | tr -d '\r')
SLOTS=$(echo "$paths" | sed -n 2p | tr -d '\r')
PORT_LOG=$(echo "$paths" | sed -n 3p | tr -d '\r')
LOGS=$(dirname "$GATE_QUEUE")
PORT_RUN_LIST=${PORT_RUN_LIST:-$LOGS/run-list.txt}
KEEPER_LOG=${KEEPER_LOG:-$LOGS/keeper.log}
export GATE_QUEUE PORT_LOG
say() { echo "$(date +%H:%M) $*" >> "$KEEPER_LOG"; }
fetch() { git -C "$REPO" -c credential.helper= -c 'credential.helper=!gh auth git-credential' fetch -q origin; }
running() { powershell -NoProfile -c "(Get-CimInstance Win32_Process -Filter \"Name='python.exe'\" | ? { \$_.CommandLine -match 'port.py run' }).Count" | tr -d '\r' | grep -qv '^0*$'; }

start_gate() {  # the runner is master's own gate.sh, taken fresh, as gate.sh takes it for each gate
    [ -d "$GATE_QUEUE.lock" ] && return
    local d; d="$(cygpath -u "$TEMP" 2>/dev/null || echo "$TEMP")/gate-train-chain"
    fetch || return
    rm -rf "$d" && mkdir -p "$d" && git -C "$REPO" archive origin/master tools/chain | tar -x -C "$d" || return
    (bash "$d/tools/chain/gate.sh" train >> "$LOGS/gate_runner.log" 2>&1 &)
}

restart() {  # <why>
    say "restart: $1"
    powershell -NoProfile -c "Get-CimInstance Win32_Process -Filter \"Name='python.exe'\" | ? { \$_.CommandLine -match 'port.py run' } | % { taskkill /T /F /PID \$_.ProcessId }" > /dev/null 2>&1
    sleep 5
    for t in "${SLOTS}"t*; do rm -rf "$t/debug/incremental"; done
    if ! (fetch && git -C "$REPO" merge -q --ff-only origin/master) >> "$KEEPER_LOG" 2>&1; then
        say "the repository did not move to master: the run starts on $(git -C "$REPO" log -1 --format=%h)"
    fi
    touch "$PORT_LOG.restart"
    echo "=== RESTART $(date +%H:%M) ===" >> "$PORT_LOG"
    (cd "$REPO" && python tools/chain/port.py run --pairs 6 $(cat "$PORT_RUN_LIST") >> "$PORT_LOG" 2>&1 &)
    say "restarted on $(git -C "$REPO" log -1 --format=%h)"
}

rate() {
    local finished landed
    finished=$(cd "$CHAIN" && python -c "import glob, os, time, port; print(sum(time.time() - os.path.getmtime(p) < 3600 for p in glob.glob(os.path.join(port.RECORDS, '0x*', 'record.json'))))")
    fetch
    landed=$(git -C "$REPO" log --since="1 hour ago" --format=%s origin/master | grep -cE " 0x00[0-9A-Fa-f]{6}: ")
    echo "$(date +%H:%M) finished/h=$finished landed/h=$landed" >> "$LOGS/rate.log"
}

n=0
while :; do
    (cd "$REPO" && python tools/chain/port.py train) >> "$KEEPER_LOG" 2>&1
    start_gate
    if running; then r=1; else r=0; fi
    out=$(cd "$CHAIN" && python watchdog.py "$r")
    case "$out" in
        restart:*) restart "${out#restart: }" ;;
        wait:*) tail -1 "$KEEPER_LOG" 2>/dev/null | grep -qF "${out#wait: }" || say "${out#wait: }" ;;
    esac
    n=$((n + 1))
    [ $((n % 6)) -eq 0 ] && rate
    sleep 300
done
