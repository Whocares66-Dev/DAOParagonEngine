---
name: port-pipeline
description: The principles every agent job follows (porting, auditing, migration, refactoring) and the port pipeline itself. Use when porting or auditing exe functions, when running or briefing agents on any change, or when landing work.
---

# The principles

They hold for every job agents do here: porting, auditing, migration, refactoring, a fork's fix. They are the user's (2026-11-14) and are not traded away for one job's convenience. The tools build them in, so no brief repeats them; a brief carries only what is particular to its work.

1. **The expensive things are agent sessions, builds and test runs.** Spend them rarely and get the most from each. Running tests takes seconds; compiling and linking is the cost.
2. **Batch first.** The unit of checking is the batch, never the commit. Work waits to join a batch; a batch is one queue line with all its commits, gated by one train.
3. **Go wide.** Parallel work on disjoint files; nothing waits on itself.
4. **Nothing twice unless necessary.** A run stays only if it checks something no other run does.
5. **Nothing while writing.** The writer writes the whole item (code, tests, every stage, all of a review's fixes) before anything builds.
6. **Three points of checking, and no others.** (a) The writer's end, once: fmt, the lint, clippy `--keep-going` over the workspace with the train's features; all findings fixed in one pass, then rerun until it compiles clean, at most three runs in all (the compiler reports names, then types, then borrows, and cargo cannot check a crate until those under it compile). (b) The batch's end, once, in its own warm folder: the same plus every test; all findings to their authors' resumed sessions, fixed in one pass, one rerun. (c) The train: the whole check on everything queued together. An area job or a fork's change is one item and one batch: (a) and (b) are one run.
7. **Cheapest first; nothing compiled that does not type-check.** fmt and the lint (no build), then clippy without `-D warnings` (the type-check, no code generation), then the test build only if that compiled.
8. **Warnings are errors.** Any warning (clippy, rustc, the lint) fails a check as an error does and is fixed in the same pass. A right warning is fixed in the code. A wrong one is the keeper's to suppress (14): an `#[expect(lint, reason = "...")]` on the item where it is wrong in one place, `[workspace.lints]` with why where it is wrong for the whole project, the lint itself where the lint flags falsely.
9. **Whole feedback.** Every check that can run runs (`--keep-going`, `--no-fail-fast`), and every finding comes back in one list, uncut; the fixer fixes the whole list in one pass before anything runs again.
10. **Catch errors where they are made**, by the session that wrote the code, while it still holds it.
11. **Don't redo expensive work.** A fix resumes the session that wrote the code; incremental builds and sccache wherever a folder is kept; a warm folder is reused or copied, never made cold; a re-review reads only the diff since the last. Cheap checks just run whole again: no machinery to save seconds.
12. **One driver for every kind of job**, with its settings per kind: porting and auditing take two independent readings and a judge, one exe function at a time; migration and refactoring take one strong model and a whole area at a time.
13. **No machinery that does not earn its keep.** A change to the tools says what it buys, measured, and what it removes.
14. **Only the keeper changes what counts as an error, so no worker can loosen a rule to pass.** No worker (a porter, a fork, a refactor agent, a keeper's helper) changes the lint (`tools/chain/lint.py`), `[workspace.lints]` or clippy's configuration, the gate's checks, or adds an `#[allow]` or `#[expect]`. A worker that finds a rule or a warning wrong says so in its hand-back; the keeper (paragon-agent) decides, with the overseer's advice where it helps, and makes the change itself.

# The port pipeline

The exe's decompiled functions are the only spec. Each is ported, or compared with the Rust that stands for it and made to behave the same. One script does it, `tools/chain/port.py` (`--help` says where it keeps state, records and slots).

1. **Identify.** `python tools/chain/port.py list [--subsystem Game,AI]` prints the functions with no record yet, most called first.
2. **Assign.** `python tools/chain/port.py run <addr>...` gives each batch of five functions to two independent agents, Opus at medium effort by default. Each gets the function's whole decompile and disassembly and the Rust that cites it (`python tools/chain/packet.py <addr>` prints it). Two running batches never work in the same Rust file: a file's next batch waits for the one before and begins where it ended, so a run over few files has few batches at work.
3. **Port, contract, tests.** Each agent ports the function, writes its contract (what its callers rely on, each item with its exe instruction) and turns each item into a test, in one session, type-checking only. The script runs the lint and the batch's new tests once and sends each failure back to its function.
4. **Compare.** A stronger agent (Fable by default) compares each function when both agents have done it, settles differences from the exe's code, and redoes the function itself where neither outcome stands.
5. **Train.** `python tools/chain/port.py train` queues the finished batches. `bash tools/chain/gate.sh train` builds the workspace, runs every test and pushes. `tools/chain/smoke.ps1` starts the game, on demand.

A run that stops (a usage limit, the budget, a dead process) goes on from its saved state with the same command.

## What a keeper does

- Starts runs, by subsystem, in the order a player meets things, and keeps `tools/chain/keeper.sh` running beside them: it queues finished batches, starts the gate, and restarts a run that stopped on a fault, and nothing else restarts a run.
- When a train fails with no batch's file in its errors, suspects the train's incremental cache first: clears the gate worktree's `target/debug/incremental` and gates once more.
- Reads the records of functions that ended `cannot` or `failed`, and of functions that matter to play, against the function's code. Agreement between agents is not proof: two can agree and be wrong, and the stronger agent can rule wrongly.
- When an agent cheats, stalls, errors or is refused a tool it needed (`permission_denials` in a call's log), fixes the script at that point, from the record that shows it. The brief stays short, and a change to the tools says what it buys, measured, and what it removes.
- Faults seen in play against vanilla are still root-caused from the functions' code and fixed whole by a keeper or its fork. They are not split into list work.
