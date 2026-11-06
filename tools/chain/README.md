# tools/chain: audits driven by a script, not by an agent's judgement of when it is done

The user (2026-11-06): "write some kind of deterministic script, which invokes LLM agents, so that the script forcibly pursues paths instead of cutting short and lazily returning like agents are wont to do". There is no reviewer agent ("Two turkeys don't make an eagle"): every check is the script's own. Wherever an agent could pick a free-text or enum answer to stop, the script decides instead (dev/chain_review.md, 2026-11-06, is the review this design answers). This folder is the tool's one home.

## chain.py: walk the exe's call graph, one function per agent

What the script decides, from Ghidra (ghidra-dao's eval_python, read only) and the snapshot:
- **What exists:** each function's direct callees (thunks followed), callers, conditional jumps and switches, and indirect sites (computed calls, and computed jumps that leave the function), with the decompile and disassembly. A cut is said in the prompt.
- **What is audited:** a callee is *library* when its name is plumbing (LIBRARY), *trivial* when it has at most 12 instructions, no conditional branch, no indirect call and no call outside LIBRARY (its whole listing goes in the prompt), and audited otherwise. The agent is not asked.
- **What an indirect call reaches:** the agent names each vtable (address) and the slot's offset; the script checks the offset against the instruction, reads the slot and confirms a function is there. A stored pointer must be a function's entry. A site nobody can resolve is listed in the report with the vtable it looked for.
- **Where Paragon may do it:** the script greps the snapshot for the address (both forms) and the name and lists the hits. Citations must be code lines in .rs, .cpp or .h. DAOLib's `src/dao/core` (at DAOLIB_DIR's HEAD) is in the snapshot under `daolib/`.
- **What an inference waits for:** an inference that names a function puts that function in the queue and the node `pending`; once it is done the node is asked again with its audit attached. Naming data attaches what is stored there. "Did not read / not descend / not dump" is rejected.
- **Scope:** descend everywhere except the stop-list's subsystems (`--stop`, default Rendering, Online, Network, Video, Tools, Compiler; dev/exe_ledger.csv). `unknown` and no row are followed. The report lists every stopped node with the parent that needed it.
- **Which model:** a function over `--opus-over` (150) instructions goes to `--big-model` (opus), others to `--model` (sonnet).

What the agent answers (`schema.json`), and what is sent back (with its previous answer, up to `--retries` times, then failed):
- every listed branch by address (the operator under which it is taken, the operands, the effect); every field by class and real offset; every audited and trivial callee with when it is reached; every indirect site;
- the verdict: `equivalent` (every observable the same), `different` (a condition, value, order or timing that would be seen), `missing`, `not-needed`, `daolib` (a hand-off to DAOLib core: core's file:line or what it lacks) or `shader` (a draw call: the shader family and pass, judged against elgara-agent's decompiled listing, not here);
- each difference names its observable and the instruction in this function; "no fix needed" is not a difference. "Not needed, no caller" is refused when Ghidra lists callers. The prompt carries the function's ledger row and note; the report flags a verdict the ledger disagrees with.

**Readings: `--readings auto`** (opt-in; `new --purpose port` defaults to two readings, the user's rule of 2026-10-31, and `1` and `2` force one or two on `new` or `run`). The first reading runs; then the script decides whether a second, blind one is taken. It is when any of these holds:
- the function has more instructions than `--opus-over` (150);
- it has an indirect call site;
- the first reading's verdict is `equivalent` or `not-needed` (the verdicts a lazy reader reaches);
- it lies under a play-critical root given to `new` as `--critical <addr>,...` (stored in the state; under means the node's ancestry through `via` reaches that root, or it is one).

Never for a function the script judges small and straight-line (at most 40 instructions, no conditional branch or switch, no indirect site). Each node records why it was double-read (`double_read` in state.json), and the report's second paragraph gives the double-read share, the reasons and the cost per function of each kind. Two readings are diffed by branch (operator and operands), field (offset and access), indirect targets and verdict; each reader is sent the other's disagreements once, and a node whose readings still differ fails. `--purpose triage` takes one reading.

Using it bends the user's two-readings rule of 2026-10-31, so it needs the user's go-ahead; it exists on cost grounds: about $2 a function with two readings, about $0.55 with one, about $1.1 with auto, as the parity plan records.

Facts are cached by address and answers by (address, Paragon commit, DAOLib commit), outside any run (`$CHAIN_CACHE`, else `%LOCALAPPDATA%\paragon-chain`), so a function shared by chains is read once per commit. State is in `<run>/state.json`: a stopped run resumes, its `running` nodes asked again.

```
python tools/chain/chain.py new    <run> <addr> [<addr>...] [--purpose port|triage] [--readings auto|1|2] [--critical <addr>,...] [--stop Rendering,...] [--paragon origin/master]
python tools/chain/chain.py run    <run> [--workers 3] [--limit N] [--retries 3] [--readings auto|1|2] [--model sonnet] [--big-model opus] [--opus-over 150] [--max-turns 80] [--retry-failed]
python tools/chain/chain.py status <run>
python tools/chain/chain.py report <run>     # report.md: differences by id, missing, hand-offs (DAOLib, shaders), ledger disagreements, inferences, unresolved sites, stopped, pending, failed
python tools/chain/chain.py spec   <run> [--root-order]   # spec/<addr>.md per function, the porter's brief; --root-order adds spec/order-<root>.md (a stub, written once) to each
python tools/chain/chain.py fields <run>     # fields.md: every field by (object, offset), its names, readers and writers; disagreeing names flagged
python tools/chain/chain.py ledger <run>     # audited.csv: gog, id, name, audited-<verdict>, run, commit, DAOLib commit, readings, differences
python tools/chain/chain.py verify <run> <patch> [--note <file>] [--tree <worktree>] [--no-tests]
python tools/chain/chain.py diffaudit <run> <audit.md>   # <run>/diffaudit-<name>.md: the run's differences against a hand audit's table, no agent calls
python tools/chain/chain.py rerun  <run> --paragon <commit> [--out <run2>] [run's options]
```

- **verify:** each difference (`<addr>#<n>`) is ported when its instruction's address is on an added line, or left when the porter's note has a line `<id>: why`. Only the function's address is WEAK and fails. For each function the patch ports, every branch must be cited by address in test code (the patch's, and with `--tree` the tree's): the spec's branch table is the test list. `verify` exits 1 and names the branches when a port's tests do not cite every one (checked in `cmd_verify`: `untested` fails the run unless `--no-tests`).
- **diffaudit:** compares a run's differences with a hand audit's table (`scratch-tools/audit/*.md`), mechanically and with no agent call. The audit's rows are those of a table with a "differs" column (or "same?" column, the rows marked no); the addresses a row cites in its vanilla column (else anywhere in the row) are matched by function against the address ranges Ghidra gives each function the run read. Output `<run>/diffaudit-<audit's name>.md`: in both (an audit row with the run's differences in the function), in the audit and not the run, in the run and not the audit. Each one-sided item is a flag: the audit row says whether the run read the function and found nothing, or has no finished function there; the run item is a function with differences or a `missing` verdict that no audit row cites.
- **spec:** each spec carries the function's decompile and disassembly from the facts (after its branch table, fields, callees and differences), so the porter works from the code as the second reading, not from the summary alone.
- **rerun:** the same functions at another commit (answers cached for that commit are reused), then the report diffs it with the first run: by function the verdict before and after, by instruction the differences that stayed, are new or are gone. Any that stayed or is new is the port's failure.
- **audited.csv for tools/coverage.py:** coverage.py does not read it yet. The hook is a reader of `<run>/audited.csv` files (gog in lower case, the ledger's form) that lets `audited-equivalent` mark a function ported-and-audited and `audited-different` keep it open, with the run and commit as the evidence.

Needs the ghidra-dao server (127.0.0.1:8090) up and the `claude` CLI. Each agent gets only read-only Ghidra tools (`ghidra-only.mcp.json`; disassemble_at is left out because it can clear code) plus Read, Grep and Glob on the snapshot and DAOLib's dev/. A run lives outside the repository (scratch). Paths come from the repository's place beside its siblings, or PARAGON_REPO, DAOLIB_DIR, ADDRLIB_DIR and ELGARA_DIR.

## lint.py: the shortcuts, caught mechanically in a patch

```
python tools/chain/lint.py <patch> [--tree <worktree>] [--all] [--no-ghidra]     # exit 1 when anything is flagged
```

On the added Rust lines:
- **GUESS:** guess words (INFERRED, TODO, assume, approximate, for now, placeholder, stand-in, fitted, tuned, workaround, ...). No exemption: a comment describing the exe says what it does ("the exe requires the slot set", not "assumes"); an inference is read, not reworded away.
- **NUMBER:** a literal number other than 0, 1 and -1 with no exe address on the line or in the comment just above (a multi-line const counts once, from above its first line). Asserts outside tests are checked.
- **NUMBER-NOT-IN-FUNCTION:** a number with an address above that the exe does not hold there: not an immediate or a constant the cited function reads, not the value stored at a cited data address (Ghidra, cached by address).
- **TABLE:** a const named for a table's row or column (ROW, COLUMN, GDA, 2DA, ADD_BEHAVIOUR as a word) given a value: the game reads those from data.

`tools/check.ps1` runs it on `git diff master...HEAD`. It can't prove a port right; it catches the shortcuts we keep making.
