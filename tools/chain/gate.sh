#!/bin/bash
# gate.sh check <worktree> <build dir>   a porter's checks on its worktree (what the gate will enforce), each PASS or FAIL
# gate.sh push <name> <commit>...        a batch queued for the gate (a line of GATE_QUEUE)
# gate.sh train                          the runner: gates everything queued as one train, bisecting a failure
# gate.sh once <commit>...               one gate over these commits, now
#
# The checks, cheapest first: fmt, the DAOLib pin's rules and the lint (tools/chain/lint.py: guess words), which
# need no build and always run; then clippy (the type-check and its lints, no
# code generated: a porter's over core, the train's over the whole workspace); then the tests, built and run only when
# clippy compiled. Any warning of ours fails like an error, but only a compile error stops a later step. The PII guard
# is one of the cheap checks, so every check point runs it (the game's start, smoke.ps1, is on demand). The train cherry-picks each commit onto a fresh origin/master; a conflict where
# both sides only added is kept (resolve_appends.py), any other skips the commit (SKIPPED: rebase it and push again).
#
# Config: GATE_WORKTREE (a worktree of this repository the gate owns), GATE_QUEUE (the queue file). DAOLib is the one
# native/daolib.rev pins (crates/daolib-sys/build.rs makes its worktree): a DAOLIB_DIR override is refused here, in the
# gate and in a porter's check alike, so what is checked is what is built.
CHAIN=${GATE_CHAIN:-$(cd "$(dirname "$0")" && pwd)}
GATE_WORKTREE=${GATE_WORKTREE:-C:/project/DAOParagonEngine-vfx}
GATE_QUEUE=${GATE_QUEUE:-C:/project/scratch-tools/gate_queue.txt}  # port.py's default too: the queue the runner reads
[ -n "$DAOLIB_DIR" ] && echo "DAOLIB_DIR=$DAOLIB_DIR ignored: the checks build the DAOLib native/daolib.rev pins"
unset DAOLIB_DIR
DAOLIB_REPO=${DAOLIB_REPO:-C:/project/DAOLib-paragon}
pin_pushed() {  # the pin is on DAOLib's pushed master, so nobody pins a commit only their machine has
    local pin; pin=$(tr -d '[:space:]' < native/daolib.rev)
    git -C "$DAOLIB_REPO" fetch -q origin "+refs/remotes/origin/master:refs/remotes/daolib-pushed/master" 2>/dev/null
    git -C "$DAOLIB_REPO" merge-base --is-ancestor "$pin" refs/remotes/daolib-pushed/master
}
fetch() { git -c credential.helper= -c 'credential.helper=!gh auth git-credential' fetch -q origin; }
# Every cargo call goes through tools/build.ps1: the one place that sets a build's environment, priority and job limit.
# The train builds incrementally in its kept worktree and build folder (GATE_TRAIN, set by gate_one): it compiled every
# workspace crate from nothing each train, 12 minutes at the median, where an incremental build after a change takes
# seconds to a minute (#503). A corrupt incremental cache (a killed build) fails loudly, a link error or a compiler panic:
# when a train fails with no batch's file in its errors, the cache is the suspect: clear the gate worktree's
# target/debug/incremental and gate once more. A porter's `gate.sh check` stays non-incremental, through sccache.
build() {
    if [ -n "$GATE_TRAIN" ]; then pwsh -NoProfile -File tools/build.ps1 "$@"
    else CARGO_INCREMENTAL=0 pwsh -NoProfile -File tools/build.ps1 "$@"; fi
}
fail=0
# Each step's seconds since the last, so a slow step shows in every report (a slot's check took 5.4 min against the train's
# 3.6 for the same work, and nothing said where; the overseer, 2026-11-14).
step_at=$SECONDS
say() {
    local s=$((SECONDS - step_at)); step_at=$SECONDS
    if [ "$2" = 0 ]; then echo "PASS $1 (${s} s)"; else echo "FAIL $1 (${s} s)"; fail=1; fi
}
# What failed, from a build's or a test run's log on stdin: each error with where it is, each failed test and where it
# panicked, and for a test binary that died, how (its exit code, the thread whose stack overflowed). The blame reads the
# tests and files named here, so a warning's place is left out: the app's standing warnings named files of batches that
# had failed nothing (train 225707 listed seven such files beside the two that failed). A line is kept to 300
# characters: at 160 a long test's panic line lost the file it ends with (train 041128).
failures() {
    sed 's/\x1b\[[0-9;]*m//g' | awk '
        match($0, /\(exit code: [^)]*\)/) {print "the test binary died " substr($0, RSTART, RLENGTH); next}
        /has overflowed its stack/ {print; next}
        /^error/ {e = 1; print; next} /^warning/ {e = 0; next} /^ +-->/ {if (e) print; next} /panicked|FAILED/' | cut -c1-300
}
# The warnings in a clippy log that are ours: a warning whose place is in the repository (a dependency's are capped, and a
# cargo note has no place). Each is printed with its place; the count is the answer.
own_warnings() {  # <log>
    sed 's/\x1b\[[0-9;]*m//g' "$1" | awk '
        /^warning/ {w = $0; next}
        /^ +--> / {if (w != "" && $2 ~ /^(crates|tools|native)[\\\/]/) {print w; print; n++}; w = ""; next}
        /^[^ ]/ {w = ""}
        END {print n + 0}'
}
# The cheapest check that can stop a build: clippy, the type-check and its lints with no code generated. Run with
# --keep-going and without -D warnings, so its exit says only whether the code compiles: a crate that fails does not
# hide another's errors, and a lint does not stop the tests. Every compile error is printed and the answer is 1, so no
# test is built over code that does not compile (the tests' build, its code generation and linking, is the dear part).
# Every warning of ours is printed too and fails the gate (-D warnings' effect), but the answer is 0: the tests still run.
clippy_step() {  # <label> <log> <cargo clippy args>...
    local label=$1 log=$2; shift 2
    build clippy --keep-going "$@" > "$log" 2>&1
    if [ $? != 0 ]; then
        say "$label: does not compile (no tests built)" 1
        failures < "$log"; echo "(the whole output: $(cd "$(dirname "$log")" && pwd)/$(basename "$log"))"
        return 1
    fi
    local found; found=$(own_warnings "$log")
    local n; n=$(echo "$found" | tail -1)
    say "$label: compiles, $n warnings" "$n"
    [ "$n" = 0 ] || { echo "$found" | sed '$d'; echo "(the whole output: $(cd "$(dirname "$log")" && pwd)/$(basename "$log"))"; }
    return 0
}
# The train's build: the whole workspace with the interface (Ruffle) and the remote control, the full game (the build
# without Ruffle is the porters', their check's app step). Clippy first; the tests are built and run only when the
# workspace compiles, and its warnings do not stop them. A failing step's whole log is kept, the newest ten: the next
# gate writes over it, and a test binary that dies leaves no failed test to name (trains 013754 and 015925).
workspace_step() {  # <log dir>
    local dir=$1 failed=""
    # Core's docs with a link that names nothing an error, as tools/check.ps1 has it (about 20 s).
    RUSTDOCFLAGS="-D rustdoc::broken_intra_doc_links" build doc -p paragon-core --no-deps --document-private-items \
        > "$dir/doc.log" 2>&1
    local doc=$?; say "core doc links" $doc
    [ $doc = 0 ] || { grep -A3 '^error' "$dir/doc.log"; failed="$dir/doc.log"; }
    if clippy_step "workspace clippy" "$dir/clippy.log" --workspace --all-targets --features paragon/remote; then
        build test --workspace --features paragon/remote > "$dir/tests.log" 2>&1
        local rc=$?; say "workspace tests" $rc
        [ $rc = 0 ] || { failures < "$dir/tests.log"; failed="$dir/tests.log"; }
    else
        failed="$dir/clippy.log"
    fi
    [ -n "$failed" ] || return 0
    local kept; kept="$dir/failed-$(date +%m%d-%H%M%S).log"
    cp "$failed" "$kept" && echo "(kept: $(cd "$dir" && pwd)/$(basename "$kept"))"
    ls -t "$dir"/failed-*.log 2>/dev/null | tail -n +11 | xargs -r rm -f
}

checks() {  # <base> <log dir>: the checks over the working tree against base
    local base=$1 log=$2
    mkdir -p "$log"
    # What is mechanical is fixed, not reported: fmt. (Clippy's --fix pass over core went: a whole extra pass each check,
    # now that every warning comes back as a finding to its writer.)
    # Only the files the patch changes: master is formatted, and `cargo fmt --all` took 23 to 27 s a check (2026-11-14).
    local rs; rs=$({ git diff --name-only --diff-filter=d "$base" -- 'crates/*.rs'; git ls-files --others --exclude-standard -- 'crates/*.rs'; } | sort -u)
    # Through xargs: a patch over about a thousand files passes the command line's length on Windows (2026-12-06).
    [ -z "$rs" ] || printf '%s\n' $rs | xargs rustfmt --edition 2024
    git add -A
    git diff --cached "$base" > "$log/patch.diff"
    echo "patch: $(grep -c '^diff --git' "$log/patch.diff") files, against $base"
    if [ -z "$rs" ]; then say "fmt" 0; else printf '%s\n' $rs | xargs rustfmt --edition 2024 --check > "$log/fmt.log" 2>&1; say "fmt" $?; fi
    pin_pushed; say "DAOLib pin $(tr -d '[:space:]' < native/daolib.rev | cut -c1-8) on DAOLib's pushed master" $?
    # A pin bump is the keeper's own commit, alone, in the urgent lane (two batches' bumps conflicted on 2026-11-12).
    ! grep -q '^diff --git a/native/daolib.rev' "$log/patch.diff" || [ "$GATE_URGENT" = 1 ]
    say "no DAOLib pin change outside an urgent line" $?
    # Principle 14: only the keeper's `rules-` lines (GATE_RULES, set by the train for such lines alone) change what
    # counts as an error. Anyone else meets this at their own check.
    # Its reasons printed after its FAIL line, where a train's blame reads the errors' files.
    local rules=0
    [ "$GATE_RULES" = 1 ] || { python "$CHAIN/rules.py" "$base" "$log/patch.diff" > "$log/rules.log" 2>&1; rules=$?; }
    say "no change to what counts as an error outside a rules- line" $rules; [ $rules = 0 ] || cat "$log/rules.log"
    # Nothing personal goes out: the commits' messages and every added line, by the PII guard. Seconds, no build, so it
    # runs at every check point (a batch's own check as well as the train), where its author can still fix it.
    { git log --format=%B "$base"..HEAD; grep -aE '^\+' "$log/patch.diff"; } > "$log/outgoing.txt"
    python "$HOME/.claude/hooks/pii_guard.py" --check "$log/outgoing.txt" > "$log/pii.log" 2>&1
    local pii=$?; say "PII guard" $pii; [ $pii = 0 ] || cat "$log/pii.log"
    if [ "$MECHANICAL" = 1 ]; then  # a rename: verified by the compiler; the lint would read old code as new
        echo "(mechanical commit: lint not run)"
    else
    python "$CHAIN/lint.py" "$log/patch.diff" > "$log/lint.log" 2>&1
    local flagged; flagged=$(grep -Eo '^[0-9]+ flagged' "$log/lint.log" | grep -Eo '^[0-9]+')
    [ "$flagged" = 0 ] && say "lint" 0 || { say "lint ($(tail -1 "$log/lint.log"))" 1; grep -v 'flagged$' "$log/lint.log"; }
    fi
    # A failure above does not stop the build below: whoever fixes the patch sees clippy's and the tests' findings in the
    # same report, and fixes everything in one round instead of one round per kind of check.
    if [ -z "$(builds_needed "$base")" ]; then echo "(no build: the change is comments, dev/, Markdown or tools/chain only)"; return; fi
    # The train builds the workspace itself (gate_one's workspace_step); a batch's check runs that same step in its warm
    # folder, every warning and every test (principle 6b). It ran core's clippy and tests and only `cargo check` of the
    # app, which counted no warning and ran no app test: #214's unused variable passed its batch and failed its train.
    [ -n "$GATE_TRAIN" ] && return
    # The writer's end (`gate.sh cheap`, principle 6a): the same checks to clippy, no tests built or run.
    if [ -n "$GATE_CHEAP" ]; then
        clippy_step "workspace clippy" "$log/clippy.log" --workspace --all-targets --features paragon/remote
        return
    fi
    workspace_step "$log"
}

builds_needed() {  # <base>: the changed files that can alter a build, one a line; none: no cargo build is needed
    # A comment, the ledger, a note or the gate's own tools build to the same binaries, so no build is spent on them.
    # A .rs file counts as comments only when every line it adds or removes is blank or a // comment.
    local f
    for f in $(git diff --name-only "$1"); do
        case "$f" in
        dev/*|*.md|tools/chain/*) ;;
        *.rs) git diff -U0 "$1" -- "$f" | grep -E '^[-+]' | grep -vE '^(\+\+\+|---) ' \
                | grep -qvE '^[-+][[:space:]]*(//.*)?$' && echo "$f" ;;
        *) echo "$f" ;;
        esac
    done
}

gate_one() {  # <commit>...: one gate over these commits
    cd "$GATE_WORKTREE" || exit 1
    mkdir -p scratch
    fetch
    # The base is a hash, read once: a porter's fetch moves the shared origin/master while a gate runs.
    B=$(git rev-parse origin/master)
    git checkout -q -f -B integrate "$B"
    for c in "$@"; do
        # diff3: every conflict carries its base, so a resolution can tell an append from an edit.
        if ! git -c merge.conflictStyle=diff3 cherry-pick "$c" > scratch/pick.log 2>&1; then
            unmerged=$(git diff --name-only --diff-filter=U)
            # A pick that never began (no CHERRY_PICK_HEAD: a commit git cannot resolve, a dirty tree) is a failure, not an
            # empty pick: it was read as already on master, and its batch blamed for the commit that was then missing.
            if ! git rev-parse -q --verify CHERRY_PICK_HEAD >/dev/null; then
                echo "SKIPPED $c (the pick failed: $(tail -1 scratch/pick.log | cut -c1-120))"
                continue
            fi
            # A pick that changes nothing is a commit already on master, landed in another form (fmt folded in, a ledger
            # merge, a resolved append: its patch id differs, so judge the result, not the id).
            if [ -z "$unmerged" ] && git diff --cached --quiet; then
                git cherry-pick --skip >/dev/null 2>&1 || git cherry-pick --abort
                echo "already on master: $c"
                continue
            fi
            if python "$CHAIN/resolve_appends.py" $unmerged; then  # both sides only added (an empty base)
                echo "resolved pure appends in $c: $(echo $unmerged | tr '\n' ' ')"
            else
                echo "SKIPPED $c (conflict: $(echo $unmerged | tr '\n' ' '))"
                git cherry-pick --abort
                continue
            fi
            GIT_EDITOR=true git -c core.autocrlf=true cherry-pick --continue >/dev/null 2>&1 || { echo "SKIPPED $c (continue failed)"; git cherry-pick --abort; continue; }
        fi
        if git diff --quiet HEAD~1 HEAD; then  # picked, but empty in effect: on master already
            git reset -q --hard HEAD~1
            echo "already on master: $c"
            continue
        fi
        echo "picked $c"
    done
    # Nothing to gate: no commit picked, or the picks together change nothing against master (they cancel out).
    if [ "$(git rev-list --count "$B"..HEAD)" = "0" ] || git diff --quiet "$B" HEAD; then echo "NOTHING TO GATE"; return; fi
    echo "ledger rows added: $(git diff "$B" -- dev/ledger_notes.csv | grep -c '^+0x.*,left,') left, $(git diff "$B" -- dev/ledger_notes.csv | grep -c '^+0x.*,not-needed,') not-needed"
    # A change to the checks themselves is always shown (the overseer's review): the train is judged by master's tools, and
    # what it changes in them applies from the next train on.
    changed_checks=$(git diff --name-only "$B" -- tools/chain | tr '\n' ' ')
    [ -n "$changed_checks" ] && echo "NOTICE: this train changes the checks: $changed_checks"
    fail=0
    export GATE_TRAIN=1  # incremental in the kept worktree (see build); sccache keeps the dependencies' compiles
    checks "$B" scratch/gate
    git reset -q
    # A failing check stops the push, not the rest of the gate: the workspace's clippy and tests still run, so the report
    # names everything that fails (the logs are in scratch/gate).
    [ $fail = 0 ] || echo "(the porter's checks fail: the rest runs for the report; nothing is pushed)"
    python tools/port_audits.py > /dev/null 2>&1  # the run's results travel with every push (dev/port_audits.csv)
    if [ -n "$(git status --short | grep -v '^??')" ]; then  # fmt and the notes merge folded into the last commit
        git add -u
        git -c core.autocrlf=true commit -q --amend --no-edit
    fi
    if [ -n "$(git diff --name-only "$B" -- tools/chain)" ]; then  # the gate's tools: their own tests
        # The kinds' own tests too: discover does not enter kinds/ (no package there), so test_issue.py never ran here.
        { python -m unittest discover tools/chain && python -m unittest discover tools/chain/kinds; } > scratch/gate/tools-tests.log 2>&1
        say "tools tests" $?
        grep -q '^FAILED\|^ERROR' scratch/gate/tools-tests.log && cat scratch/gate/tools-tests.log
    fi
    if [ -z "$(builds_needed "$B")" ]; then
        echo "(no build: the change is comments, dev/, Markdown or tools/chain only)"
    else
    workspace_step scratch/gate
    fi
    if [ $fail != 0 ]; then echo "NOT PUSHED"; return; fi
    fetch
    git rebase -q origin/master
    for i in 1 2 3 4 5 6 7 8; do
        if git -c credential.helper= -c 'credential.helper=!gh auth git-credential' push -q origin HEAD:master > scratch/gate/push.log 2>&1; then
            echo "PUSHED"
            git log origin/master --oneline -6 | cut -c1-70
            return
        fi
        sleep 45
    done
    echo "PUSH FAILED"
    tail -5 scratch/gate/push.log | cut -c1-200
}

case "$1" in
check|cheap)
    # cheap: the writer's end (principle 6a), every check of `check` but the tests, for a writer to fix before its batch.
    [ "$1" = cheap ] && export GATE_CHEAP=1
    [ -d "$2" ] && [ -n "$3" ] || { echo "usage: gate.sh check|cheap <worktree> <build dir>"; exit 2; }
    # The rebase below can rewrite this very file, and bash reads a script as it runs it: the check runs from a copy
    # (a carried batch's first check died with "gate.sh: No such file or directory"). The tools stay the worktree's.
    if [ -z "$GATE_CHAIN" ]; then
        copy="$TEMP/gate-check-$$.sh"; cp "$0" "$copy" || exit 2
        GATE_CHAIN="$CHAIN" bash "$copy" "$@"; rc=$?; rm -f "$copy"; exit $rc
    fi
    cd "$2" || exit 2
    export CARGO_TARGET_DIR="$3"
    # Checked on today's master: a READY means ready on the master the gate will pick it onto, and a conflict is met
    # here, by the porter who knows the change, not at the gate (batches left on an old base conflicted for hours).
    fetch
    B=$(git rev-parse origin/master)  # a hash, read once (see gate_one)
    # A conflict where both sides only added (two batches' tests, ledger rows) is kept both, as the gate keeps it
    # (resolve_appends.py); any other stops the check for the porter.
    if ! git -c merge.conflictStyle=diff3 rebase -q --autostash "$B" > "$TEMP/gate-check-rebase.log" 2>&1; then
        while [ -d "$(git rev-parse --git-path rebase-merge)" ]; do
            unmerged=$(git diff --name-only --diff-filter=U)
            if [ -n "$unmerged" ] && python "$CHAIN/resolve_appends.py" $unmerged > /dev/null 2>&1; then
                git add $unmerged
                GIT_EDITOR=true git rebase --continue > "$TEMP/gate-check-rebase.log" 2>&1 && break
            else
                echo "FAIL rebase onto origin/master: conflicts in $(echo $unmerged | tr '\n' ' ')"
                git rebase --abort; exit 1
            fi
        done
    fi
    # One build dir, one worktree at a time: the workspace's crates have the same artifact names in every worktree,
    # so cargo can take the last worktree's paragon_core as fresh (paragon-agent-2 saw it twice). When the dir last
    # built another worktree, the workspace's own crates are cleaned; the dependencies stay.
    mark="$3/.gate-check-worktree"
    if [ -f "$mark" ] && [ "$(cat "$mark")" != "$(pwd)" ]; then
        for m in crates/*/Cargo.toml; do
            build clean -q -p "$(sed -n 's/^name *= *"\(.*\)"/\1/p' "$m" | head -1)" 2>/dev/null
        done
        echo "(the build dir last built $(cat "$mark"): the workspace's crates cleaned)"
    fi
    mkdir -p "$3" && pwd > "$mark"
    checks "$B" "$TEMP/gate-check-$(basename "$3")"
    git reset -q
    [ $fail = 0 ] && result="ALL PASS" || result="SOME FAILED"
    echo "$result"
    exit $fail ;;
once)
    # One gate over these commits, now, with no queue: for a runner that keeps its own queue.
    shift
    [ $# -gt 0 ] || { echo "usage: gate.sh once <commit>..."; exit 2; }
    gate_one "$@" ;;
push)
    shift
    [ $# -gt 1 ] || { echo "usage: gate.sh push <name> <commit>..."; exit 2; }
    echo "$*" >> "$GATE_QUEUE"
    echo "queued: $1" ;;
train)
    # The one runner (one at a time, by a lock): everything queued gates as one train, one build for the lot. A train
    # that pushes takes all its lines off the queue. One that fails is bisected: the first half of its lines is gated; if that
    # pushes, the rest goes as the next train; if it fails, its first half is tried, and so on down to one line, taken
    # off the queue as the failing batch. Each gate runs master's own tools, taken fresh from origin/master (so the gate
    # is never an older copy). GATE_ONCE overrides the gate (a test's fake).
    # train_pick.py reads the commits' files in the gate's worktree: where that was not exported it found none, so no
    # tool-only line went alone and no batch was blamed (every train to 174134).
    export GATE_QUEUE GATE_WORKTREE
    # The train is the critical path: its builds run Normal, above the agents' and slots' BelowNormal ones and below the
    # games' AboveNormal (env.ps1). Under an audit run's six pairs its tests took 8 minutes for 2 (2026-11-14).
    export PARAGON_BUILD_PRIORITY=${PARAGON_BUILD_PRIORITY:-Normal}
    mkdir "$GATE_QUEUE.lock" 2>/dev/null || { echo "a train is already running"; exit 0; }
    trap 'rmdir "$GATE_QUEUE.lock"' EXIT
    logs=$(dirname "$GATE_QUEUE")
    fresh_once() {  # <log> <commit>...: one gate by master's own gate.sh
        local log=$1; shift
        if [ -n "$GATE_ONCE" ]; then sh "$GATE_ONCE" "$@" > "$log" 2>&1; return; fi
        local d; d="$(cygpath -u "$TEMP" 2>/dev/null || echo "$TEMP")/gate-chain"
        git -C "$GATE_WORKTREE" -c credential.helper= -c 'credential.helper=!gh auth git-credential' fetch -q origin
        rm -rf "$d" && mkdir -p "$d" && git -C "$GATE_WORKTREE" archive origin/master tools/chain | tar -x -C "$d"
        timeout 3600 bash "$d/tools/chain/gate.sh" once "$@" > "$log" 2>&1
    }
    # Nothing rewrites the queue (the overseer: a line appended while the runner rewrote it was lost): it is the record
    # of every batch queued, in order. A batch is gated when its line's text is in $GATE_QUEUE.done-text; the pending
    # lines are the rest. The record is by text, not position: a line taken out and another appended once reused the
    # gated one's number and was never gated, silently (#538).
    done_file="$GATE_QUEUE.done"  # the old record by position (the count from the top, .done-lines): read once below
    done_text="$GATE_QUEUE.done-text"
    if [ ! -f "$done_text" ]; then  # seeded once from the old record, so nothing gated before is gated again
        touch "$GATE_QUEUE" "$done_file-lines"
        awk -v g="$(cat "$done_file" 2>/dev/null || echo 0)" -v dl="$(tr '\n' ' ' < "$done_file-lines")" \
            'BEGIN {n = split(dl, a, " "); for (i = 1; i <= n; i++) d[a[i]]} NR <= g || (NR in d)' "$GATE_QUEUE" \
            > "$done_text.tmp" && mv "$done_text.tmp" "$done_text"
    fi
    # A line is compared with its trailing blanks cut: a queue line written with a trailing space comes back from
    # train_pick.py without it, and a record kept with it never matched, so the train ran one batch again and again.
    pending() { touch "$GATE_QUEUE" "$done_text"; awk 'function k(s) {sub(/[ \t\r]+$/, "", s); return s}
        FILENAME == ARGV[1] {d[k($0)]; next} !(k($0) in d) {print FNR, $0}' "$done_text" "$GATE_QUEUE"; }
    mark() {  # <file of tried rows "N text">: their texts gated (only the runner writes the record)
        cut -d' ' -f2- "$1" >> "$done_text"
    }
    # DAOLib's pushed master, when it has moved from the pin, is a bump committed onto master and gated first (urgent).
    git -C "$GATE_WORKTREE" -c credential.helper= -c 'credential.helper=!gh auth git-credential' fetch -q origin 2>/dev/null
    pin=$(git -C "$GATE_WORKTREE" show origin/master:native/daolib.rev 2>/dev/null | tr -d '[:space:]')
    git -C "$DAOLIB_REPO" fetch -q origin "+refs/remotes/origin/master:refs/remotes/daolib-pushed/master" 2>/dev/null
    new=$(git -C "$DAOLIB_REPO" rev-parse -q --verify refs/remotes/daolib-pushed/master)
    if [ -n "$pin" ] && [ -n "$new" ] && [ "$new" != "$pin" ] && ! pending | grep -q " urgent-daolib-"; then
        idx="$logs/bump.index"; rm -f "$idx"
        blob=$(echo "$new" | git -C "$GATE_WORKTREE" hash-object -w --stdin)
        GIT_INDEX_FILE="$idx" git -C "$GATE_WORKTREE" read-tree origin/master
        GIT_INDEX_FILE="$idx" git -C "$GATE_WORKTREE" update-index --cacheinfo "100644,$blob,native/daolib.rev"
        bump=$({ echo "DAOLib ${pin:0:8} to ${new:0:8}"; echo; git -C "$DAOLIB_REPO" log --oneline "$pin..$new"; } |
            git -C "$GATE_WORKTREE" commit-tree "$(GIT_INDEX_FILE="$idx" git -C "$GATE_WORKTREE" write-tree)" -p origin/master)
        echo "urgent-daolib-${new:0:8} $bump" >> "$GATE_QUEUE"
    fi
    ls -dt C:/project/native-build/core-* 2>/dev/null | tail -n +4 | xargs -r rm -rf  # the newest three cores kept
    while [ -n "$(pending)" ]; do
        pending > "$logs/train.txt"
        python "$CHAIN/train_pick.py" lane "$logs/train.txt" > "$logs/try.txt"
        blamed=""
        : > "$logs/suspect.txt"  # the lines of the last failed train not gated since: the failure is among them
        while :; do
            k=$(wc -l < "$logs/try.txt")
            names=$(cut -d' ' -f2 "$logs/try.txt" | tr '\n' ' ')
            log="$logs/train-$(date +%H%M%S).log"
            case "$names" in urgent-*) export GATE_URGENT=1 ;; *) unset GATE_URGENT ;; esac
            case "$names" in rules-*) export GATE_RULES=1 ;; *) unset GATE_RULES ;; esac  # lane sends rules- lines alone
            fresh_once "$log" $(cut -d' ' -f3- "$logs/try.txt" | tr '\n' ' ')
            res=$(grep -a -E -o 'NOT PUSHED|PUSH FAILED|NOTHING TO GATE|PUSHED' "$log" | tail -1)
            echo "train [$names]: ${res:-no result} $(grep -a -o 'SKIPPED [0-9a-f]*' "$log" | tr '\n' ' ')($log)"
            # No result at all is the gate itself failing (a script or machine fault), not a batch: stop, drop nothing.
            [ -n "$res" ] || { echo "the gate gave no result: train stopped, queue kept"; exit 1; }
            if [ "$res" = PUSHED ] || [ "$res" = "NOTHING TO GATE" ] || [ "$k" = 1 ]; then
                mark "$logs/try.txt"
                if [ "$k" = 1 ] && [ "$res" != PUSHED ]; then echo "  failing batch: $names(taken off the queue)"; break; fi
                # A half that passes leaves the failure in the other: that is gated next, by itself. Mixed with what
                # was queued meanwhile, one failing line left alone by its train's first half took four more trains
                # to find (015925 to 021839).
                grep -v -x -F -f "$logs/try.txt" "$logs/suspect.txt" > "$logs/rest.txt"; mv "$logs/rest.txt" "$logs/try.txt"
                : > "$logs/suspect.txt"
                [ -s "$logs/try.txt" ] && continue
                break
            fi
            cp "$logs/try.txt" "$logs/suspect.txt"
            # The batches whose files the errors name are dropped and the rest gated once; else the first half is tried.
            if [ -z "$blamed" ] && python "$CHAIN/train_pick.py" blame "$log" "$logs/try.txt" > "$logs/blamed.txt" && [ -s "$logs/blamed.txt" ]; then
                blamed=1
                echo "  failing batch: $(cut -d' ' -f2 "$logs/blamed.txt" | tr '\n' ' ')(its files are in the errors; taken off the queue)"
                mark "$logs/blamed.txt"
                grep -v -x -F -f "$logs/blamed.txt" "$logs/try.txt" > "$logs/rest.txt"; mv "$logs/rest.txt" "$logs/try.txt"
                : > "$logs/suspect.txt"
                [ -s "$logs/try.txt" ] || break  # every line of the train was named: nothing is left of it to gate
                continue
            fi
            blamed=1
            head -n $(( (k + 1) / 2 )) "$logs/try.txt" > "$logs/half.txt"; mv "$logs/half.txt" "$logs/try.txt"
        done
    done
    echo "queue empty" ;;
*)
    echo "usage: gate.sh check <worktree> <build dir> | gate.sh push <commit>..."; exit 2 ;;
esac
