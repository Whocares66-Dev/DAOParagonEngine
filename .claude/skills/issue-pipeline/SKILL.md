---
name: issue-pipeline
description: The issue kind, the repository's open GitHub issues investigated, then fixed, closed or brought to the user, through the one driver. Use when running drive.py over issues or briefing an agent on one.
driver:
  agents: single
  model: opus
  effort: high
  # The game's files, and the exe in Ghidra by its read tools alone: issues were left to the keeper without them (#226's
  # data; #472's vtable slots, #478's indirect calls).
  mcp: [ghilana, ghidra-dao/get_code, ghidra-dao/disassemble_at, ghidra-dao/xrefs, ghidra-dao/get_data_at,
        ghidra-dao/search_functions_by_name, ghidra-dao/search_bytes, ghidra-dao/search_strings,
        ghidra-dao/get_function_signature, ghidra-dao/get_functions, ghidra-dao/classes, ghidra-dao/struct]
  turns: 150  # a whole issue's fix: two of the first run's took more than porting's 80
  batch: 4
  gather: "python tools/chain/kinds/issue.py gather {payload}"
  record: "python tools/chain/kinds/issue.py record {payload} {result}"
  ref: "(#{payload})"
---

The principles every job keeps, and the driver that runs any kind, are the pipeline skill's (`.claude/skills/pipeline/SKILL.md`). This is the issue kind: one item is one issue of https://github.com/Whocares66-Dev/DAOParagonEngine, its payload the issue's number.

`python tools/chain/drive.py add issue 497 501 504` queues issues; `drive.py run` takes them through the stages below. The gather prints the issue (body, comments, labels), the files it names, and the commits whose changes mention its key terms. The record posts the outcome on the issue: a fixed issue gets the diagnosis, the commit on master and the checks it passed, and is closed once the train has pushed it; a closed one gets its reason and is closed; a kept one gets its reason and stays open; one for the user gets the question and stays open, listed by `drive.py list` for the keeper to bring to the user.

## Stage: investigate

You are given one GitHub issue of Paragon, the Rust and Bevy reimplementation of Dragon Age: Origins, and a worktree of master as it stands. Find out what the issue is now.

- Read the issue whole, then the code it is about as it stands today, and where that code ports an exe function, the function's decompile (`python tools/chain/packet.py <addr>` prints it with the Rust that cites it). The exe's code is the spec, not the issue's account of it.
- Look for a later commit that fixed it already (`git log`, the gathered hits).
- Read the game's own files where the issue turns on data (a template, a table, a conversation, a model): ghilana's tools (`mcp__ghilana__*`) read the install, read-only. The exe beyond the stored decompiles (a vtable's slots, an indirect call's targets, a global's data, a function no packet holds): Ghidra's read tools (`mcp__ghidra-dao__*`), the GOG exe's database; it is never written. A shipped script's disassembly, each command call named: `C:/project/build-porters/debug/examples/disasm.exe <script> [hex offset] [lines]` (the name without .ncs).
- Answer `close` when it is fixed already, superseded, or no longer applies: say which commit, or why, in the summary. "Paragon gets the same result by another route" is not a reason to close: the exe's model is ported (CLAUDE.md), so such an issue goes on to the fix. A difference no player or shipped file can meet is a reason, shown by a census of the shipped files.
- Answer `user` only when the project's rules do not settle it (a product choice they leave open, anything that costs money), with the question in `question`, standing alone. What they settle is not asked: a vanilla bug is kept for parity (CLAUDE.md: feature parity first, then improvement, unless the improvement is obvious and free), so an issue about one that Paragon already copies is `close` when no shipped script or file meets it, and otherwise stays open for after parity, answered `keep` with the reason (a comment; the issue stays open and is not brought to the user). What only the keeper can do is `keep` too, saying exactly what the keeper must do: a fix in a sibling repository (DAOLib, the address library, the shaders: by the repositories' rule it goes to that repository's keeper as a request), a check in the running game, a file this session cannot reach. The user is asked only what neither the rules nor the keeper can settle.
- Else answer `next`, with the diagnosis in the summary: the cause, from the code; and in `files` the repository's files the fix will touch, by their paths from its root (the fixes are batched by them, so two issues that touch one file are not fixed side by side).

Change nothing in this stage.

## Stage: fix

Fix the issue as you diagnosed it.

- The whole fix: the cause, from the exe's code where the behaviour is the game's, ported whole, values in the exe's units, each number a reader would wonder about named with its source. No change shaped to pass a check.
- In core unless it needs Bevy: a rule the fix writes or changes that needs no Bevy type goes in crates/core (moved there with the fix if it sits in the app), and the app keeps only the Bevy glue. Never add game logic to the app.
- A regression test at the level that would have caught it, asserting what the game does, not what the code happens to do.
- Write everything (code, tests, the ledger's rows where an exe function's state changes) before anything builds: you do not build or run tests; the driver checks the batch once you are done and sends you its whole report.
- Answer `fixed` with the commit's subject in `commit`: one line of at most 120 characters in the project's voice saying what changed, not who did it; the driver adds the issue's number. The summary is the diagnosis and the fix, as the commit's body and the issue's comment will say it: the cause, the change, the tests; nothing of how you worked (what you could not run, what needed approval), which the batch's check makes untrue.
- If the issue's symptom is one seen in play (a picture, a motion, a sound, a feel, a frame time, a fight's outcome), the fix is not verified by its tests alone: end the summary with a line beginning `To verify in play:` saying what to look at and where. The issue is then left open after the fix lands, for the keeper's play check to verify and close. The same holds for `close` on an earlier fix of such a symptom: say what to look at, and answer `keep` until it has been seen.
- If the fix turns out to need the user after all, answer `user` with the question; if it turns out not to be needed, `close` with why. Either leaves the worktree as it was.
