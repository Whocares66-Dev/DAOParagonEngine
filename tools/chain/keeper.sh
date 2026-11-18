#!/bin/bash
# keeper.sh: the keeper's loop over a port run, every minute (TICK), until killed.
# keeper.sh restart "<why>": the same restart by hand, when a tool fix must take effect now (logged and marked alike).
# keeper.sh slots: the slot build folders a restart clears, listed (a dry check; nothing is deleted).
# - Queues the run's finished batches (port.py train) and starts the gate runner (master's gate.sh train) when no train
#   holds the queue's lock and nothing was queued since the last tick (a quiet tick: what is queued together gates
#   together).
# - Asks watchdog.py whether the run should be restarted, and if so restarts it: the run is stopped, and once no build
#   is left running in the slots, the repository is moved to master (a failure logged), a RESTART mark written to the run's log and its
#   marker touched, and `port.py run --pairs $PORT_PAIRS` started on the run list. The run is restarted by nothing else.
# - Reports in its log, once each, what the watchdog says to wait on: a restart that finished nothing, a running pair
#   with no write for 40 minutes.
# - Every 30 minutes, appends to the rate log the functions finished and landed in the last hour.
# Paths: the queue, the records and the slots are port.py's (GATE_QUEUE, PORT_RECORDS, PARAGON_REPO); this machine's
# own files sit beside the queue unless set: PORT_LOG (the run's log), PORT_RUN_LIST (its addresses), KEEPER_LOG.
CHAIN=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$CHAIN/../.." && pwd)
paths=$(cd "$CHAIN" && python -c "import os, port, watchdog; print(port.GATE_QUEUE); print(port.SLOTS); print(watchdog.LOG)") || exit 1
unix() { cygpath -u "$(echo "$paths" | sed -n "$1p" | tr -d '\r')"; }  # python prints Windows paths; bash globs these
GATE_QUEUE=$(unix 1)
SLOTS=$(unix 2)
PORT_LOG=$(unix 3)
LOGS=$(dirname "$GATE_QUEUE")
PORT_RUN_LIST=${PORT_RUN_LIST:-$LOGS/run-list.txt}
# Pairs at work: 9 since one reading made an audit pair one agent (the CPU at 77% with six; the overseer, 2026-11-14).
PORT_PAIRS=${PORT_PAIRS:-9}
KEEPER_LOG=${KEEPER_LOG:-$LOGS/keeper.log}
export GATE_QUEUE PORT_LOG
say() { echo "$(date +%H:%M) $*" >> "$KEEPER_LOG"; }
fetch() { git -C "$REPO" -c credential.helper= -c 'credential.helper=!gh auth git-credential' fetch -q origin; }
count() { powershell -NoProfile -c "($1).Count" | tr -d '\r'; }
running() { [ "$(count "Get-CimInstance Win32_Process -Filter \"Name='python.exe'\" | ? { \$_.CommandLine -match 'port.py run' }")" != 0 ]; }
building() { [ "$(count "Get-CimInstance Win32_Process | ? { \$_.Name -match '^(cargo|rustc|clippy-driver)\.exe\$' -and \$_.CommandLine -match 'port-slot-' }")" != 0 ]; }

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
    local waited=0  # the run starts again only once no killed build is left writing in a slot
    while building; do
        if [ $waited -ge 120 ]; then
            say "builds still running in the slots after 2 min: run not started"
            echo "keeper: builds still running in the slots after 2 min; the run was not restarted" >&2
            return 1
        fi
        sleep 2; waited=$((waited + 2))
    done
    # No slot's incremental cache is cleared here: that made every slot build cold after each restart, while cargo()
    # already clears the one slot whose link fails by itself and builds again (principle 11).
    if ! (fetch && git -C "$REPO" merge -q --ff-only origin/master) >> "$KEEPER_LOG" 2>&1; then
        say "the repository did not move to master: the run starts on $(git -C "$REPO" log -1 --format=%h)"
    fi
    touch "$PORT_LOG.restart"
    echo "=== RESTART $(date +%H:%M) ===" >> "$PORT_LOG"
    # The run reads its pair count from this file between batches (port.py PAIRS_FILE): written, a change needs no restart.
    echo "$PORT_PAIRS" > "$LOGS/port-pairs.txt"
    (cd "$REPO" && python tools/chain/port.py run --pairs "$PORT_PAIRS" $(cat "$PORT_RUN_LIST") >> "$PORT_LOG" 2>&1 &)
    say "restarted on $(git -C "$REPO" log -1 --format=%h)"
}

rate() {
    local finished landed
    finished=$(cd "$CHAIN" && python -c "import glob, os, time, port; print(sum(time.time() - os.path.getmtime(p) < 3600 for p in glob.glob(os.path.join(port.RECORDS, '0x*', 'record.json'))))")
    fetch
    landed=$(git -C "$REPO" log --since="1 hour ago" --format=%s origin/master | grep -cE " 0x00[0-9A-Fa-f]{6}: ")
    echo "$(date +%H:%M) finished/h=$finished landed/h=$landed" >> "$LOGS/rate.log"
}

case "$1" in
    restart) restart "${2:-by hand}"; exit ;;
    slots) ls -d "${SLOTS}"t*; exit ;;
    "") ;;
    *) echo "usage: keeper.sh [restart \"<why>\" | slots]" >&2; exit 2 ;;
esac

n=0
last_wait=""
queued=""  # the queue's length at the last tick
held=0  # ticks in a row with work queued and no train started
TICK=60  # seconds: a batch waited a median 6 minutes for its train on a 5-minute tick (the overseer, 2026-11-14)
HELD=15  # ticks, 15 minutes of waiting: a busy queue still gates
while :; do
    (cd "$REPO" && python tools/chain/port.py train) >> "$KEEPER_LOG" 2>&1
    # A train starts only after a quiet tick, one in which nothing was queued: what comes in close together gates as one
    # train and one build (three tools commits queued minutes apart ran as three trains, 2026-11-14).
    # A queue that never goes quiet (the issue run queued a batch every few minutes, and no train ran for 30 minutes,
    # 2026-11-14) gates anyway once work has waited HELD ticks.
    now=$(wc -l < "$GATE_QUEUE" 2>/dev/null || echo 0)
    # Work waits while a queued line's text is not in gate.sh's record of the batches gated (#538: by text, not count).
    waiting=$(awk 'function k(s) {sub(/[ \t\r]+$/, "", s); return s} FILENAME == ARGV[1] {d[k($0)]; next} !(k($0) in d)' "$GATE_QUEUE.done-text" "$GATE_QUEUE" 2>/dev/null | wc -l)
    if [ "$waiting" -gt 0 ]; then held=$((held + 1)); else held=0; fi
    if [ "$now" = "$queued" ] || [ "$held" -ge "$HELD" ]; then start_gate; held=0; fi
    queued=$now
    if running; then r=1; else r=0; fi
    out=$(cd "$CHAIN" && python watchdog.py "$r")
    case "$out" in
        restart:*) restart "${out#restart: }"; last_wait="" ;;
        wait:*) [ "$out" != "$last_wait" ] && say "${out#wait: }"; last_wait=$out ;;
        *) last_wait="" ;;
    esac
    n=$((n + 1))
    [ $((n % (1800 / TICK))) -eq 0 ] && rate
    sleep $TICK
done
