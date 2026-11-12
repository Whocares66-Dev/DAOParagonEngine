---
name: port-pipeline
description: Parity with vanilla: read the exe, compare with Paragon, port the differences, gate, confirm. Use when running sweeps, starting porters, or gating their work.
---

# The port pipeline

The user: "take the vanilla code, decompile it, figure out what the fuck it does, and make sure the Paragon is doing the same goddamn thing." Two tools do it: `tools/chain/chain.py` (the exe and the work queue) and `tools/chain/gate.sh` (checks and push). A run's state lives in a runs folder outside the repository (`C:\project\scratch` here).

## 1. Sweep: read and compare

```
python tools/chain/chain.py sweep <runs>/<name> --subsystem <S>[,<S>...]
python tools/chain/chain.py run <runs>/<name> --workers 1 --budget <$> --model sonnet --big-model sonnet --retry-failed
```

- A sweep starts at the latest master, so push pending ledger rows first. Functions with a `not-needed` or `replaced` ledger row are never read, and readings are cached by address, so nothing is read twice.
- Readings are Sonnet's, two blind readings where the driver's rule asks for them (big, indirect, or an equivalent verdict), one for small straight-line functions. Opus only reads a third time where two Sonnet readings disagree.
- The run stops itself on a usage limit; run it again to resume.
- Many `not-needed` verdicts (over 5%) mean the ledger called plumbing `ported`: give those functions `not-needed` rows.

## 2. Queue and port

`chain.py open <run>` counts the differences by state: open, claimed, ported (its instruction cited since the sweep), left, confirmed. Missing functions and failed readings are listed apart: port or rule out the first, rerun the second.

A porter is a Sonnet subagent. Start one with its tag and build dir (at most 3 at a time, each with its own warm build dir), and this brief:

> 1. **Take your work:** `python tools/chain/chain.py take <run> <count> <tag> [--subsystem S]`. It writes take-<tag>.txt and the port files in the run, grouped by the Rust file they are in, and no one else is given those functions. Do all of them.
> 2. **Read the code:** open your port files (<run>/port/<addr>.md, listed in take-<tag>.txt); they hold the code, its callers, the disassembly, the call sites, the tests and what to cite: don't search unless the file says the location is stale. The reading is the run's spec\<addr>.md and %LOCALAPPDATA%\paragon-chain\exe\<addr>.json. Every other function is already decompiled: %LOCALAPPDATA%\paragon-chainacts\<addr>.json has its decompile and disassembly (callees, vtable targets, the CRT). Read a callee there; Ghidra isn't needed. If your port cites a function that has no exe\ reading, run `chain.py read <addr>... --tag <tag>` (up to 5 a call, two Sonnet readings each, no sweep or budget to set up); past that, or if it cannot be read, `chain.py release <tag> --fn <addr> --reason "..."`; deleting the citation is not an exit, the gate records dropped citations. Never state unread behaviour as fact, and never leave a difference because a callee "is unread": it's in facts\.
> 3. **Port it:** make Paragon do what the exe does, in plain idiomatic Rust and Bevy, in crates/core where you can and in the app where the difference is. Port the meaning into Paragon's own structure, never the exe's shape over it:
>    - **Find what exists first.** Read the module that already does this, and extend its model. Don't add a second copy of state or a parallel path: two porters did that today, with two queues for one manager.
>    - **paragon-core is plain Rust without Bevy:** rules, state and the requests the app acts on.
>    - **In the app, state is components and resources.** Behaviour is systems, placed in the frame's sets in crates/paragon/src/frame.rs (InputDispatchSet, ClipEventSet, WorldPassSet, ModeUpdateSet), which follow the exe's frame order. Systems talk through Bevy messages. Never a global, a static, or a per-frame poll of something a message would carry.
>    - **C++ mechanisms aren't ported, only what they do.**
>      - A virtual call (a vtable slot in the reading) means "this kind of object does X". Port X for each kind: an enum and `match`, a trait if the set is open, or a component that a system queries. Never a table of slots or function pointers. The slot is cited as evidence of which method runs, nothing more.
>      - The message bus, observers and registries become Bevy messages, change detection and queries. Where their timing is observable, keep the order and effect, and say in the code how.
>    - **Name a port for the exe function:** the function that ports `ItemLocation::FindLocationFor` is `find_location_for`, in snake case, with its address in the doc. An older Paragon function that becomes a port is renamed to it, callers and all.
>    - **Name every number:** no magic numbers. A value gets a `const` named for what it is, and its doc gives the source: the exe address holding it, the switch it's a case of, `script command <id>`, `GFF field <n>` or `TLK <n>`. The lint checks the source. Never fold a named constant back into a bare number to get past the lint: report the flag instead.
>
>    Cite the difference's exe instruction on the line you change. Where Paragon calls a ported function, cite the exe's CALL to it (`chain.py calls <callee>`). If no player, shipped script or save can meet a difference, don't port it: give it a `left` row in dev/ledger_notes.csv, keyed by the difference's instruction, with the fact that shows it.
> 4. **Test it:** one test per rule, named for the exe function, in the `#[cfg(test)] mod tests` of the source file you change (the Rust convention; the port file names the file), through the function's public interface, not private helpers. A rule whose effect crosses subsystems (a script command seen through combat or effects) also gets an integration test, in the existing crates/core/tests/ file for that feature. No new files there.
> 5. **Check it:** `bash tools/chain/gate.sh check <worktree> <build dir>`. If a check fails and you can't fix it honestly, stop and say why. Never change code just to make a check pass.
>
> Work in your own worktree from a fetched origin/master. Commit there, but never push. The check also compiles the app (all targets, without Ruffle, remote on) in your build dir; its tests run at the gate. Report `READY <hash>` or `BLOCKED <reason>`, what you ported, what you left and why, and the check results.

A porter's mistake becomes a check, in lint.py, check_readings.py or gate.sh, each with a test, never a new line in the brief. Use Opus only after Sonnet has failed at the same work.

## 3. Gate

`bash tools/chain/gate.sh push <name> <commit>...` queues a batch (GATE_QUEUE names the file). `bash tools/chain/gate.sh train` is the one runner: everything queued goes as one train onto a fresh origin/master, in the gate's own worktree, with master's own tools:
- the porter's checks again, so READY can't differ from the gate;
- one build of the workspace with the interface and the remote control, its tests run;
- the PII guard;
- the push.

A train that fails is bisected: its first half is gated, then the rest, down to the one failing batch, which is taken off the queue. Send that batch back to its author with the error. A commit printed `SKIPPED` conflicts: send it back to be rebased, and keep its worktree. On PUSHED, remove the picked commits' worktrees and run `chain.py release <tag>`.

## 4. Confirm

`chain.py confirm <run>` compares the ported differences' functions again at master: one cheap comparison each, since the exe readings are cached. A difference that's gone is confirmed; one still there goes back to open, listed in reopened.txt. Only confirmed differences count as done. This is the check for a right citation on the wrong condition.

## Balance

Reading mustn't run ahead of porting. Each tick, run `chain.py open` over the sweeps:
- no new sweep starts while the open differences exceed twice the last day's confirmed plus left;
- sweep workers drop to 1 when they exceed three times that.

A porter that meets a person-only node (a failed reading no two agree on) reports it and releases the function (`chain.py release <tag> --fn <addr> --reason <why>`); only the keepers run `chain.py settle`, for a branch the disassembly cannot decide.
