---
name: pipeline
description: The principles every agent job follows (porting, auditing, issues, migration, refactoring) and the one driver that runs a work queue of any kind through its stages. Use when running or briefing agents on any change, when adding a kind of job, or when landing work.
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

# The driver

One driver runs every kind of job, `tools/chain/drive.py` (`--help` says where it keeps the queue, the records and the slots). The port kind still runs through `tools/chain/port.py` until the driver has proved itself on issues; then port.py's generic parts fold in.

- **The queue is any list of objects.** `python tools/chain/drive.py add <kind> <payload>...` appends one item per payload, `{id, kind, payload}`, one JSON object a line; an item already queued is not added twice. `drive.py list` prints each item and its state. A queue may mix kinds.
- **A kind is a skill**, `.claude/skills/<kind>-pipeline/SKILL.md`. Its frontmatter's `driver:` block holds what differs by kind: `agents` (`single`; `pair_judge` is port.py's for now), `model`, `effort`, `batch` (items per batch at most), `gather` and `record` (commands, `{payload}` and `{result}` filled in) and `ref` (what a commit's subject ends with). Its body holds the kind's know-how and one `## Stage: <name>` section per agent stage, in order.
- **`drive.py run [--slots N]`** gathers every queued item, batches them and runs each batch in a slot: a worktree beside the repository with its own build folder, copied warm from `C:\project\build-porters` when new and kept. For a kind of more than one stage it runs in two phases: first every item's first stage, as many at once as there are slots (an investigation edits nothing), each `next` naming in `files` what its fix will touch; then the fixes, batched by those files, each resuming its item's session. Items that name the same files go in one batch; two batches at work never share a file, and an item that names none stands alone.
- **The stages, the same for every kind:**
  1. **Gather:** the kind's gather command prints the item's input; a first line `files: a b c` names the files it is about.
  2. **The agent stages,** in one session per item, in the order the skill lists them. The first message carries these principles, the stage's section and the gathered input; each later stage only its section. Each stage ends with a verdict: `next`, or the item's end: `close` (with the reason), `keep` (left open, nothing to do now, with the reason), `user` (with the question for the user) or `fixed` (with the commit's subject). A batch's items are written one after another in its slot, so each sees the last one's commit.
  3. **The batch's check:** `gate.sh check` over the slot, once for the whole batch (the writer's end and the batch's end are one run: the items' commits are already one tree). Its whole report goes to every item whose files it names (to all of them when it names none), each in its own resumed session, fixed in one pass, folded into the item's commit; then the check again, at most three runs in all.
  4. **Queue:** one `gate.sh push <kind>-<batch> <commits>` line per batch that passed; a batch that did not is left, its items `failed` with the last report's path.
  5. **Record:** the kind's record command, for an item ended `close`, `keep` or `user` at once, and for a fixed item once its commit is on origin/master (the train pushed it). A train that fails or skips the batch marks its items `failed`.
- **State** is the item's record, `record.json` in its folder, written as each step ends: a stopped run goes on with the same command, from the step where it stopped, in the same session.
- **No checks of its own:** the driver checks through gate.sh and nothing else.
