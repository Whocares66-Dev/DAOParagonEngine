"""watchdog.py <running 0|1>: whether the keeper's loop (keeper.sh) restarts the port run, from port.py run's log.

Prints `restart: <why>` or `wait: <why>`, or nothing. It reads only the log after the last RESTART mark keeper.sh writes
when it starts a run, so an old run's ending is never read as a new one's. A run that is not running is restarted when
its log ends in a fault (a STOPPED that is not a limit, a FAILED batch, a traceback), but only if a record was written
since the last restart: one that finished nothing is left for the keeper. A STOPPED on a usage limit or the budget is
restarted once the log has been quiet for LIMIT_WAIT. A run whose list is done ends with none of these, and is left.
While the run is running, a pair whose state and functions' records have not been written for STALL is reported (a
`wait:` line naming the pair and its batch), never restarted.

Paths: the log is $PORT_LOG, else port-run.log beside the gate queue (port.GATE_QUEUE); the restart marker is the log's
name plus .restart; the records are port.RECORDS."""
import glob
import json
import os
import sys
import time

import port

MARK = "=== RESTART"  # keeper.sh's line in the log before it starts a run
STOPPED = "STOPPED: "  # port.py cmd_run's own words (test_watchdog checks they are still there)
FAILED = "FAILED: "
LIMIT_WORDS = ("a usage limit was hit", "the budget of $")
LIMIT_WAIT = 1800  # seconds the log is quiet after a limit before a restart
STALL = 2400  # seconds a running pair may go without a write before it is reported
LOG = os.environ.get("PORT_LOG") or os.path.join(os.path.dirname(port.GATE_QUEUE), "port-run.log")


def after_mark(lines):
    """The lines after the last RESTART mark (all of them where there is none)."""
    last = max((i for i, l in enumerate(lines) if l.startswith(MARK)), default=-1)
    return lines[last + 1:]


def decide(lines, running, log_time, marker_time, newest_record, now, pairs=()):
    """('restart', why), ('wait', why) or None. `lines` the log after the mark; times in seconds, None for none;
    `pairs` the running pairs as (pair, batch, last write)."""
    if running:
        stalled = ["%s (%s, %d min)" % (p, b, (now - t) // 60) for p, b, t in pairs if now - t > STALL]
        return ("wait", "no write for over %d min: %s" % (STALL // 60, ", ".join(stalled))) if stalled else None
    tail = "\n".join(lines[-15:])
    if STOPPED in tail and any(w in tail for w in LIMIT_WORDS):
        if now - log_time > LIMIT_WAIT:
            return "restart", "the run stopped on a limit %d minutes ago" % ((now - log_time) // 60)
        return None
    if STOPPED in tail or FAILED in tail or "Traceback" in tail:
        if marker_time is None or (newest_record is not None and newest_record > marker_time):
            return "restart", "the run is not running and its log ends in a fault"
        return "wait", "the last restart finished nothing: waiting for the keeper"
    return None


def pair_writes():
    """(pair, batch, last write) for each saved pair: its state file and every file of its functions' records."""
    out = []
    for p in glob.glob(os.path.join(port.RECORDS, "pair-*.json")):
        try:
            st = json.load(open(p, encoding="utf-8"))
        except (OSError, ValueError):
            continue
        times = [os.path.getmtime(p)]
        for a in st.get("functions") or []:
            for root, _, files in os.walk(os.path.join(port.RECORDS, a)):
                for f in files:
                    try:
                        times.append(os.path.getmtime(os.path.join(root, f)))
                    except OSError:  # written or moved while walked
                        pass
        out.append((os.path.basename(p)[:-5], st.get("batch", "?"), max(times)))
    return out


def main():
    running = sys.argv[1:2] == ["1"]
    lines = open(LOG, encoding="utf-8", errors="replace").read().splitlines() if os.path.exists(LOG) else []
    marker = LOG + ".restart"
    records = [os.path.getmtime(p) for p in glob.glob(os.path.join(port.RECORDS, "0x*", "record.json"))]
    out = decide(after_mark(lines), running, os.path.getmtime(LOG) if os.path.exists(LOG) else time.time(),
                 os.path.getmtime(marker) if os.path.exists(marker) else None, max(records, default=None), time.time(),
                 pair_writes() if running else ())
    if out:
        print("%s: %s" % out)


if __name__ == "__main__":
    main()
