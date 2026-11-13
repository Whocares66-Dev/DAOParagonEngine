"""watchdog.py <running 0|1>: whether the keeper's loop (keeper.sh) restarts the port run, from port.py run's log.

Prints `restart: <why>` or `wait: <why>`, or nothing. It reads only the log after the last RESTART mark keeper.sh writes
when it starts a run, so an old run's ending is never read as a new one's. A run that is not running is restarted when
its log ends in a fault (a STOPPED that is not a limit, a FAILED batch, a traceback), but only if a record was written
since the last restart: one that finished nothing is left for the keeper. A STOPPED on a usage limit or the budget is
restarted once the log has been quiet for LIMIT_WAIT. A run whose list is done ends with none of these, and is left.

Paths: the log is $PORT_LOG, else port-run.log beside the gate queue (port.GATE_QUEUE); the restart marker is the log's
name plus .restart; the records are port.RECORDS."""
import glob
import os
import sys
import time

import port

MARK = "=== RESTART"  # keeper.sh's line in the log before it starts a run
STOPPED = "STOPPED: "  # port.py cmd_run's own words (test_watchdog checks they are still there)
FAILED = "FAILED: "
LIMIT_WORDS = ("a usage limit was hit", "the budget of $")
LIMIT_WAIT = 1800  # seconds the log is quiet after a limit before a restart
LOG = os.environ.get("PORT_LOG") or os.path.join(os.path.dirname(port.GATE_QUEUE), "port-run.log")


def after_mark(lines):
    """The lines after the last RESTART mark (all of them where there is none)."""
    last = max((i for i, l in enumerate(lines) if l.startswith(MARK)), default=-1)
    return lines[last + 1:]


def decide(lines, running, log_time, marker_time, newest_record, now):
    """('restart', why), ('wait', why) or None. `lines` the log after the mark; times in seconds, None for none."""
    if running:
        return None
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


def main():
    running = sys.argv[1:2] == ["1"]
    lines = open(LOG, encoding="utf-8", errors="replace").read().splitlines() if os.path.exists(LOG) else []
    marker = LOG + ".restart"
    records = [os.path.getmtime(p) for p in glob.glob(os.path.join(port.RECORDS, "0x*", "record.json"))]
    out = decide(after_mark(lines), running, os.path.getmtime(LOG) if os.path.exists(LOG) else time.time(),
                 os.path.getmtime(marker) if os.path.exists(marker) else None, max(records, default=None), time.time())
    if out:
        print("%s: %s" % out)


if __name__ == "__main__":
    main()
