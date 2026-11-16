---
name: nn-reread-pipeline
description: The not-needed re-read kind, every ledger row decided `not-needed` read again against its stored decompile, thirty to a reader, verdicts to a CSV, nothing else changed; through the one driver. Use when running drive.py over not-needed rows or applying their verdicts.
driver:
  agents: single
  # Read-only work, judged from code the store already holds: the overseer's sample readers were the default model
  # (Sonnet) at about 100k tokens and three minutes for thirty functions, and their verdicts held where re-read. One
  # session in twenty is read again by a second reader to count how often two disagree (nn_reread.py plan).
  model: sonnet
  effort: medium
  read_only: true  # no slot, no check, no train: the items are read in drive-read, --slots at once
  turns: 200  # thirty functions, each a decompile and a search or two
  tools: ["Bash(python tools/chain/kinds/nn_reread.py fn:*)"]
  gather: "python tools/chain/kinds/nn_reread.py gather {payload}"
  record: "python tools/chain/kinds/nn_reread.py record {payload} {result}"
  schema:
    type: object
    additionalProperties: false
    required: [verdict, summary, rows]
    properties:
      verdict: {type: string, enum: [keep]}
      summary: {type: string}
      rows:
        type: array
        items:
          type: object
          additionalProperties: false
          required: [gog, verdict, does, where, why]
          properties:
            gog: {type: string}
            verdict: {type: string, enum: [plumbing, left-out, present, missing, scope, unsure]}
            does: {type: string}
            where: {type: string}
            why: {type: string}
  answer: |
    Answer with `verdict` `keep` (the group is read; nothing changes), a `summary` (the count of each verdict, and one line
    for each `missing`, each `present` that differs and each `unsure`), and `rows`: one object for every function of the
    group, in the order given, with its `gog` as given, its `verdict`, `does`, `where` and `why`.
---

The principles every job keeps, and the driver that runs any kind, are the pipeline skill's (`.claude/skills/pipeline/SKILL.md`). This is the not-needed re-read: one item is a group of about thirty ledger rows decided `not-needed`, read by one agent against the exe's stored code. Nothing is written but a CSV.

**Why.** The rows were decided in the 2026-11-05 triage, many by class or by name, and nothing has read them since: `port.py`'s `decided()` skips every not-needed row, so no audit reaches them. The overseer's sample (120 rows, 2026-11-15) found none missing, but 11 that Paragon has under a wrong label and has never compared (constructors that hold defaults or read a table, small getters a save or the picture depends on), and about 42 reasons gone stale.

**Running it.**
1. `python tools/chain/kinds/nn_reread.py plan --strata S1` cuts the overseer's grouping (its `overseer_nn_strata.json`, read here once) into groups of 30 kept beside the queue (`nn_reread_groups.json`), and prints the group ids, the first group's second reader and every twentieth after it (`S1-001.b`).
2. `python tools/chain/drive.py add nn-reread <the ids>` queues them; `python tools/chain/drive.py run --slots 8` reads them, eight at once, in the shared clean checkout. Verdicts go to `C:\project\scratch-tools\nn_reread.csv` (`gog, name, stratum, verdict, does, where, why, reader, session`).
3. The order is the overseer's: S1 (the working constructors), its CSV to the overseer before the rest; then S6a, S7, S8, S4; then the rest; online and network last or not at all.
4. `python tools/chain/kinds/nn_reread.py apply` writes the first reader's verdicts into `dev/ledger_notes.csv` in one commit, not queued: a `present` row loses its note (so the audits list it), a `scope` row's note gains `scope:` at its head, `plumbing` and `left-out` keep theirs. It prints the `missing` and `unsure` rows for the overseer and the keeper to read before anything is ported.

## Stage: read

You are given a group of the exe's functions that Paragon's ledger marks `not-needed`: engine plumbing Paragon has no use for (C++ object lifetime, class registration, Direct3D 9, threads, memory pools, online services, the toolset). Paragon is the Rust and Bevy reimplementation of Dragon Age: Origins, ported from the decompiled exe. Decide for each function whether `not-needed` is right. Change nothing: no edits, no builds, no commits.

For each function, in the order given:

1. **Read its code.** `python tools/chain/kinds/nn_reread.py fn <gog>` prints the stored decompile, its callers and callees at the top (a second number prints more lines). A callee is read the same way, by its address. The whole record, with the disassembly, is `0x<ADDRESS, 8 hex digits upper case>.json` in the facts folder you are given. Judge from the code, not from the name or the stated reason.
2. **Say what it does.** Then decide whether any of it is behaviour the game depends on: something a player would see or hear, a value a shipped script gets back, something a save holds, a rule of play, a default that later code reads, a table or file read and how its cells are read, an order of events. A constructor that only zeroes fields, sets vtables and calls other constructors is plumbing. One that reads a data table, or leaves a default that is not obvious (a speed of 2.5, a flag set, a limit of 400), is behaviour. A destructor that only frees is plumbing; one that sends a message, writes a file or changes another object is behaviour.
3. **Where there is behaviour, look for it in Paragon.** Your working folder is a clean checkout of master. Search (`git grep -n -i`, Grep) by the address (the code cites addresses as `0x00A3BBB0`), by the class and function names, by the table, column, string or constant the exe uses, and by its callers' names: where a caller is ported, read what Paragon does at that point. The rules are in `crates/core`, the app in `crates/paragon`, the bindings to DAOLib's readers in `crates/daolib-sys`.
4. **Give one verdict:**
   - `plumbing`: nothing the game depends on. The label is right.
   - `left-out`: it has behaviour, but of a thing Paragon does without on purpose and the game's content does not need (online services, the toolset's authoring path, Direct3D 9 device handling, a debug console). The label is right; say which thing in `why`.
   - `scope`: it has behaviour no shipped content reaches today (no game pad, a file kind no shipped file uses, a path only a mod would take); the label holds only while that scope does. Say what would bring it in.
   - `present`: it has behaviour the game depends on, and Paragon has it. `where`: the file and line. `why`: what you compared, and anything that differs. The label is wrong in kind: the row should be cited and audited.
   - `missing`: it has behaviour the game depends on, and you could not find it in Paragon. `why`: exactly what (the decompile's lines or addresses), what you searched for, and how a player, a script or a save would meet the difference.
   - `unsure`: `why` says what you could not settle and what would settle it.

Be strict both ways. Do not call a function `missing` because a name is absent: Paragon is idiomatic Rust, not a translation, so look for the behaviour. Do not call one `plumbing` because the reason says so: say what the code does. `does` is one line, plain, what the code does; it may become the ledger's note where the old reason was a template.
