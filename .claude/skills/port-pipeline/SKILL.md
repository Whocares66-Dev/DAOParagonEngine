---
name: port-pipeline
description: The port kind, porting and auditing the exe's functions: two agents and a judge for a function not yet ported, one agent for an audit (the judge only where it changes code). Use when porting or auditing exe functions or running port.py. The principles and the driver are the pipeline skill's.
---

The principles every job keeps, and the driver that runs any kind, are the pipeline skill's (`.claude/skills/pipeline/SKILL.md`). This is the port kind.

# The port pipeline

The exe's decompiled functions are the only spec. Each is ported, or compared with the Rust that stands for it and made to behave the same. One script does it, `tools/chain/port.py` (`--help` says where it keeps state, records and slots).

1. **Identify.** `python tools/chain/port.py list [--subsystem Game,AI]` prints the functions with no record yet, most called first. A function the ledger has settled not to port (`dev/ledger_notes.csv`: not-needed or replaced) is neither listed nor run.
2. **Assign.** `python tools/chain/port.py run <addr>...` gives each batch of five functions to agents, Opus at medium effort by default: a function not yet ported to two independent agents; one the ledger has as ported or cited (an audit) to one agent alone. Each gets the function's whole decompile and disassembly and the Rust that cites it (`python tools/chain/packet.py <addr>` prints it). Two running batches never work in the same Rust file: a file's next batch waits until the one before has landed or been dropped by its train, and begins on master as it then is (no batch carries another's unlanded commits), so a run over few files has few batches at work.
3. **Port, contract, tests.** Each agent ports the function, writes its contract (what its callers rely on, each item with its exe instruction) and turns each item into a test, in one session, building nothing. The batch's one check (principle 6(b)) runs the lint, the rules guard, clippy and core's tests and sends each failure back to its function. This kind's setting under 6(b): the app's tests are the train's, not the batch's (measured 2026-11-14: about 2 to 3 minutes on every check, against one batch in 58 whose app test failed first at the train).
4. **Compare.** A stronger agent (Fable by default) compares each unported function when both agents have done it, settles differences from the exe's code, and redoes the function itself where neither outcome stands. An audit's one reading goes to it only where it changed code (not only tests), failed or could not; it reviews that change against the function's code.
5. **Train.** Before its one check, a batch is brought onto master as it then stands, its commits picked one by one: a pure append is kept whole, any other conflict goes to the session that wrote the commit, and one left unresolved fails its function. `python tools/chain/port.py train` queues the finished batches, and settles those the trains have finished with: a batch taken off as a train's failing batch, or a commit a train skipped, puts its function back on the list (its record set aside), so dropped work is audited again and never counted as done. `bash tools/chain/gate.sh train` builds the workspace, runs every test and pushes. `tools/chain/smoke.ps1` starts the game, on demand.

A run that stops (a usage limit, the budget, a dead process) goes on from its saved state with the same command.

## What a keeper does

- Starts runs, by subsystem, in the order a player meets things, and keeps `tools/chain/keeper.sh` running beside them: it queues finished batches, starts the gate, and restarts a run that stopped on a fault, and nothing else restarts a run.
- When a train fails with no batch's file in its errors, suspects the train's incremental cache first: clears the gate worktree's `target/debug/incremental` and gates once more.
- Reads the records of functions that ended `cannot` or `failed`, and of functions that matter to play, against the function's code. Agreement between agents is not proof: two can agree and be wrong, and the stronger agent can rule wrongly.
- When an agent cheats, stalls, errors or is refused a tool it needed (`permission_denials` in a call's log), fixes the script at that point, from the record that shows it. The brief stays short, and a change to the tools says what it buys, measured, and what it removes.
- Faults seen in play against vanilla are still root-caused from the functions' code and fixed whole by a keeper or its fork. They are not split into list work.
