# tools/chain: audits driven by a script, not by an agent's judgement of when it is done

The user (2026-11-06): "write some kind of deterministic script, which invokes LLM agents, so that the script forcibly pursues paths instead of cutting short and lazily returning like agents are wont to do". Two tools:

## chain.py: walk the exe's call graph, one function per agent

- The script owns the decisions an agent would cut short. It takes each function's direct callees and its indirect call sites from Ghidra itself (ghidra-dao's eval_python, read only), and it fetches the decompile and the disassembly into the prompt.
- One agent per function (`claude -p`, Sonnet by default: the reading is the mechanical part) returns a fixed JSON answer, `schema.json`:
  - branches, fields, every callee's disposition, and the indirect calls resolved;
  - where Paragon does the work (file:line in a snapshot of a commit);
  - a verdict, and the differences with exe addresses.
- The answer is checked mechanically. An answer is sent back, with the list of what is missing, if any of these fail:
  - every Ghidra callee is accounted for, and every indirect site is resolved to targets;
  - every Paragon file and line exists in the snapshot;
  - a "different" verdict lists its differences, each citing an exe address;
  - an inferred item says what was tried;
  - the summary does not admit the function went unread.

  After `--retries` (3) the node is marked failed, with the reasons, never passed.
- The callees marked "descend" and the indirect targets are queued, within `--scope` (subsystems from dev/exe_ledger.csv) if given, until nothing is left. State is in `<run>/state.json`, so a stopped run (a usage limit, a closed session) resumes where it was.

```
python tools/chain/chain.py new    <run> <addr> [<addr>...] [--scope AI,Game] [--paragon origin/master]
python tools/chain/chain.py run    <run> [--workers 3] [--model sonnet] [--limit N] [--retries 3]
python tools/chain/chain.py status <run>
python tools/chain/chain.py report <run>      # <run>/report.md: every difference ranked, missing functions, inferences, failures, coverage
```

Needs the ghidra-dao server (127.0.0.1:8090) up and the `claude` CLI. Each agent gets only read-only Ghidra tools (`ghidra-only.mcp.json`; disassemble_at is left out because it can clear code) plus Read, Grep and Glob on the snapshot and DAOLib's dev/. A run lives outside the repository (scratch), and its snapshot is `git archive` of crates/, native/ and the ledger at one commit. Paths come from the repository's place beside its siblings, or from PARAGON_REPO, DAOLIB_DIR and ADDRLIB_DIR.

## lint.py: the shortcuts, caught mechanically in a patch

```
python tools/chain/lint.py <patch> [--tree <worktree>] [--all]     # exit 1 when anything is flagged
```

It flags these on the added Rust lines:
- **GUESS:** guess words, such as INFERRED, TODO, assume, approximate, for now, placeholder, stand-in, fitted, tuned and workaround.
- **NUMBER:** literal numbers with no exe address on the line or in the comment just above. Test modules are skipped when `--tree` points at the patched tree.
- **TABLE:** constants named after table rows or columns that are given a value; the game reads those from data.

It can't prove a port right. It catches the shortcuts we keep making; a patch is clean of them before it is handed over.
