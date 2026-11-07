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

Everything is cached outside any run (`$CHAIN_CACHE`, else `%LOCALAPPDATA%\paragon-chain`), so nothing read is paid for twice:
- `facts/<addr>.json`: the decompile, disassembly and call graph, fetched from Ghidra once per address. `prefetch` fills it in the background for the ledger's engine subsystems, rules first, yielding to the server's other users; specs point here instead of copying the code.
- `exe/<addr>.json`: the exe half of a reading (summary, branches, fields, callees, indirect calls, inferences), stored by address alone once its readings are reconciled. The exe never changes, so it is never read again.
- `cmp/<addr>.json`: the comparison half (Paragon's lines, verdict, hand-offs, differences), with the content hashes of the files it rests on: those it cites and those that cite the function. When one of them changes, a smaller one-reading call is given the settled exe half and the Paragon lines, reads no exe, and answers the comparison again.
- `migrate [--run R]` moves older answers (per-commit caches, a run's settled nodes) into the halves; `usage` summarises each call's turns, tokens and cost. State is in `<run>/state.json`: a stopped run resumes, its `running` nodes asked again.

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
- **spec:** each spec points at the function's code in `facts\<addr>.json` (decompile and disassembly, stored once; after its branch table, fields, callees and differences), so the porter works from the code as the second reading, not from the summary alone.
- **contracts:** each difference's observable is a contract of the game (mechanics, visuals, scripts, saves, data: its API). The spec lists them; `verify` fails a ported difference no integration test under `crates/<crate>/tests/` (the public API only) cites by its instruction, so a later refactor that breaks a contract is caught.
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

## rules.py: scope by name, and how two readings are reconciled (no agent, no Ghidra)

Two kinds of rule, never a tolerance: a canonicalisation that loses no meaning, or a settlement where the script reads the instruction itself (mnemonic, operand order, signedness, the immediate). Everything else is a disagreement and fails the node. The lists are at the top of `rules.py`.

**Scope by name, before an agent sees the function** (`work` and `reconcile`):
- `DAOLIB_PREFIXES` (Gff4::, LocString::, ECString::, Resource, ERF, GFF, TalkTable::, TwoDA::): done at once with verdict `daolib` and no agent; nothing it calls is queued.
- `STOP_NAMES` (Online*, telemetry, Multithreading::): stopped like a stop-list subsystem, the report says why.
- `MATHS_NAME` (Quaternion, Matrix, Vector): stopped as library, the note naming the glam stand-in (`GLAM_TYPE`, `GLAM_FN`). A maths routine that reads an absolute address (game data, a table, a tuning constant) in a non-flow instruction, or calls outside the library and maths, is audited.
- Constructors and destructors (`::~`, `X::X`) in `PLUMBING_SUBSYSTEMS` (ledger subsystem): done at once, `not-needed`, with the note.

**Canonicalisation:** constants as integers in any base (`const:344` is `const:0x158`); an access is a set (`read-write` is read and write); a field path is its last field (`+0x14cobject+0x30` is `+0x30`); `x != 0` is nonzero and a zero constant beside `zero`/`nonzero` is dropped; a reader naming more of what a value is computed from does not contradict the other (operand containment).

**Settlement by the instruction, only where both readings cite the same branch address** (a site one cites and the other does not fails as "cite the site"; no nearest-instruction matching):
- *Operator:* the jump's mnemonic and the CMP or TEST feeding it (within 8 instructions, no call or jump between, no float compare) give the operators it can be read as, with signedness and operand order (`CMP a, b`: `a op b`). Both readers inside the set: one test. One inside: the other is overridden. Neither, or one reading the inverse of the other: fail. Float conditions (FCOMP, FNSTSW, UCOMISS, SAHF) and a flag setter that is not a plain CMP or TEST are never settled. Limit, said plainly: the effect text is prose and is not compared, so an overridden reader's effect is listed under "Settled" in reconcile.md to be read, and only an inverted operator fails by polarity.
- *Literal operands:* each branch answer carries `literals`, the operands of the CMP or TEST feeding the jump as the instruction writes them (`[ESI+0x50]`, `[0x00C38B00]`, `dword ptr [EBP+0x8]`, `EDX`, `0x4c`). `check` matches each against that instruction (size words, spaces, hex padding and the order of terms in brackets do not matter); a literal not at the site, or none given, goes back to the reader. Where both readings carry literals that agree, their interpretations (`operands`) are read, not compared: they are listed under "Settled by rule" as `interpretation`. Different literals fail. Readings without literals (made before this) are compared by operands as before: constants differing only in the immediate are settled to the nonzero immediate of the CMP or TEST (neither reader having it fails), and a call's result against a constant is a disagreement.
- *Field access:* what only one reader saw (or saw as a different access set) is accepted when the disassembly shows that access at that offset: (1) in this function, a memory operand off a register other than ESP and EBP (an absolute address for a global), read or written by the instruction's form (MOV/SET/FST/POP to it write; ADD/INC/SHL and the like read and write; CMP/TEST/sources read; LEA is neither); (2) along a path the body shows, a displacement added to what a register holds after `LEA reg, [base + a]` (+0x190 then +4 is +0x194; tracked straight-line, forgotten at a call, another write to the register and a jump target); (3) in the body of a trivial callee Ghidra gave whole, the callee noted. Anything else fails as not found, saying so.
- *Verdict* (settled by rule, listed as such in the report): daolib with equivalent is daolib only when the equivalent reader cites the shim (a file under native/ or crates/daolib-sys, or a line with a `dl_` call), else it fails. Not-needed with equivalent goes by Ghidra's caller count: no callers and the not-needed reason is no caller gives not-needed (the equivalent side's code is noted as Paragon carrying code vanilla never runs); callers and the equivalent reader citing code gives equivalent; neither fails. Any pair including `different`, and missing against anything else, fails.

**`reconcile <run>`:** re-runs this on every done or failed node's two saved readings from the facts cache, no agent and no Ghidra. Failed nodes that now agree become done (their audited callees are queued), done nodes that now disagree fail, failed nodes the scope rules cover are scoped out. Writes `reconcile.md` (failures by class, what each rule dissolved, the settlements) and keeps `state.json.pre-reconcile`. Indirect-target disagreements are not re-checked offline (the targets of a failed node are not stored).

**Failures block:** a failed node is a BLOCKER in the report and gets a `spec/<addr>.md` saying so; every node above it (by `via`, to the roots) is listed under "Blocked paths" and its spec begins **BLOCKED**. `run --third` takes a third blind reading on `--big-model` of each failed node, given only the residual factual disagreements (not the answers), and reconciles it mechanically with each of the first two: when it agrees completely with one of them every disputed point stands on two of three readings and the node is done with that pair's answer; otherwise the node is `person-only` (report section). The report states that effects are prose: two readings that agree on a branch's site and operator but mean different effects pass the mechanical check.
