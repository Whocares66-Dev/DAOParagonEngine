# DAOParagonEngine -- project context

Dragon Age: Origins reimplemented on Bevy: 64-bit, a modern renderer, reading the game's own files from the player's install. Feature parity first, then improvement, unless an improvement is obvious and free. `dev/FEASIBILITY.md` covers the technical architecture and format coverage.

Markdown here is not hard-wrapped: one line per paragraph or list item.

## Sibling repositories

Read any sibling repository for reference; write in none except new notes under its `dev/`.

- `C:\project\DAOLib`: reference documentation under `dev/` (script commands, message handlers, AI, saves, files, GUI). Paragon is independent of DAOLib: all game file formats are read and written in pure Rust in `crates/paragon-formats` and `crates/paragon-assets`, with zero C++ DAOLib or DirectXTex build dependencies.
- `C:\project\DAOAddressLibrary`: function IDs and addresses per build (`tools/addrlib.py lookup`). Record newly identified exe names as one line: `ID-or-0xADDR<TAB>name`, kind, summary, evidence.
- `C:\project\DAOElgaraShaders`: vanilla D3D9 renderer reference and HLSL shader decompiler (`tools/shader_hlsl.py`) for rendering parity.
- `C:\project\DAOEluvianMCP`: Eluvian (the running game over MCP, used as the parity oracle) and ghilana (game files over MCP).
- `c:\modding\bevy`: upstream Bevy checkout; read it at the tag Paragon is on (`git show v0.20.0:<path>`). Paragon builds its own fork of that tag (`Cargo.toml`'s `[patch.crates-io]` names the fork, the revision and what it changes), so a difference from the checkout is looked up there.

## Building and running

`dev/BUILD.md` is the one place for prerequisites, build and run commands, where the install is looked for, the `PARAGON_*` switches and how the build is kept fast. Read it before building, and correct it in the same change whenever a build step or a switch changes. What the repository itself answers is not repeated here: the crates are `Cargo.toml`'s members, and what each is for is its `description` and its `lib.rs` header.

- On Windows every cargo call goes through `tools/build.ps1` (the Visual Studio environment, build priority, job limit and `sccache`); `python3 tools/check.py` is the cross-platform workspace check and fails on any warning.
- Reuse or copy a warm target directory (`CARGO_TARGET_DIR`) rather than starting a cold one, and delete it when the work is done.

## Issues

The repository is https://github.com/Whocares66-Dev/DAOParagonEngine. Open an issue when hitting a crash, rendering defect, or blocker. Every issue body uses these four headings in order:

```
# Problem
# Analysis
# Solution
# References
```

Problem states what happens and where (error, machine, switches). Analysis records the investigation and findings. Solution states the fix or plan (`Open` until resolved). References list files, commits, upstream code, and docs. Never commit screenshot images to a branch; attach them via GitHub issue/comment uploads. Labels: `⭐ feature`, `🏎️ perf`, `🐛 bug`, `🔨 improve`, `🧪 experiment`.

## Rules

- **Pipeline discipline**: follow `.claude/skills/pipeline/SKILL.md` (batch first, go wide, nothing twice, nothing built while writing, three points of checking, cheapest first, warnings are errors, whole feedback, nothing expensive redone).
- **Toolchain and lints**: Rust toolchain is pinned in `rust-toolchain.toml`, Bevy in `Cargo.toml`. `tools/check.py` fails on any warning; rustfmt uses 120 columns.
- **Exe and game files are the authority**: verify behaviour against DAOLib's `dev/` readings and the running game via Eluvian. Parity is judged side by side with vanilla.
- **Read before port**: do not port gameplay behaviour until the underlying exe function is decompiled (`ghidra-dao` MCP server, `DAOrigins.exe`), looked up via `DAOAddressLibrary/tools/addrlib.py lookup`, and cited by GOG address in code. Ports must be idiomatic Rust and Bevy rather than line-by-line C++ translations. Where Bevy or an idiomatic design replaces an exe function, record it in `dev/ledger_notes.csv` (`replaced` or `not-needed`), which `tools/coverage.py` propagates into `dev/exe_ledger.csv`.
- **Ghidra fixes and inferences**: keep Ghidra database corrections as data in `DAOAddressLibrary` (`data/addresses.csv`, `data/ghidra_fixes.csv`; never check in `game/ghidra`). Mark unread assumptions as `inferred` in code and track them in `dev/inferences.csv` / issue #169. Verify ported behaviour against the running game with Eluvian (`snapshot` / `snapshot_diff`).
- **Consult sibling projects first**: before implementing a feature or requesting a reading, check `DAOLib`'s `dev/` docs, `DAOTurnBased` (`dev/DESIGN.md`, `dev/UI.md`, `src/core`, `src/game`), `DAOEluvianMCP`, and `DAOAddressLibrary`, and cite sources in commits or notes.
- **One port per exe function**: every exe function has exactly one Rust port, the function whose doc opens with `` `Name` (0xADDR) ``; every caller of that behaviour calls it, and no other function opens its doc that way or copies part of it. A piece the port delegates (a Bevy system, a helper) opens with `Part of`; a piece needs its port to exist, and one piece is never written twice. `tools/check_ports.py` runs under `tools/check.py` and `tools/chain/gate.sh` and rejects every duplicate or ownerless piece without exceptions.
- **Decompiled functions are the spec**: port function by function with the decompiled code in front of you. Document any unported detail in the function's doc comment. No hardcoded table copies, no unexplained magic numbers, no partial workarounds.
- **Game logic lives in core (#392)**: `crates/paragon-core` and the extracted pure/headless crates (`paragon-math`, `paragon-types`, `paragon-anim`, `paragon-audio`, `paragon-camera`, `paragon-input`, `paragon-pathfinding`, `paragon-physics`, `paragon-rendering`, `paragon-video`) hold every rule that needs no renderer, window, audio device, or file I/O (using `bevy_ecs` and `bevy_state`). `crates/paragon-engine` holds only the Bevy runtime integration (rendering, audio playback, input, UI hosting, asset wiring), and `crates/paragon` is the game's thin binary (`crates/paragon-launcher` is the settings window that starts it). Move rules to core when modifying them; do not add game logic to `paragon-engine`.
- **Coordinate convention**: the game is Z-up and Bevy is Y-up; loaded geometry is spawned under a root rotated -90° about X so transforms match the game's files.
- **No game files in the repository**: Paragon reads the player's install directly.
- **Licence**: GPL-3.0-or-later.
- **Shaders**: port shader families from `DAOElgaraShaders` (`tools/shader_hlsl.py`) into `crates/paragon-engine/src/render/shaders/`, citing the decompiled listing at the shader head. The forward camera renders in linear HDR (`render/render_path.rs`), applying the game's frame effects and per-area colour grading (`render/frame.rs`, `render/grade.rs`) with optional modern enhancements (`render/enhancements.rs`).
- **Detailed stats**: any time an `Effects` block, ability spec, stat breakdown, or tooltip formatter is added or modified under `crates/paragon-core/src/gui/detailed_stats/`, consult `dev/DETAILED_STATS.md` and check against it for style and terminology violations.
