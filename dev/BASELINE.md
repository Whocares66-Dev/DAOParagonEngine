# The baseline: what the vanilla game does, read whole

The user (2026-10-18): "I'm just concerned that trying to match only the visible aspects of the game will leave a lot of gaps. The goal as we mentioned is to understand the vanilla game and then improve upon it where possible. We're not slavishly bound to the vanilla game, but as with chesterton's fence, we need to understand why something exists before changing it."

So far parity has been worked from the outside in: a side-by-side shows a gap, the gap is read in the exe, Paragon is fixed. That finds what is seen in the places looked at, and misses the rest: a rule that only shows in a later area, a timer, a fallback, an edge the scripts lean on. The baseline turns it around: the engine read whole, subsystem by subsystem, each function named and its behaviour written down with why it is there; Paragon then measured against the reading, not against the screen alone.

## Where things stand (2026-10-18)

- The exe (GOG 1.05) has 60,371 functions and 44,026 data items in the address library. 1,741 functions are named, about 3%: 600 script command handlers, 150 script backend, 148 GUI, the rest scattered. Since, addr-lib-agent has sorted the whole exe into subsystems (data/subsystems.csv) and named the libraries' boundaries (FaceFX, Scaleform, FMOD, PhysX); dev/COVERAGE.md counts them.
- The script functions, the first bounded set, measured by `cargo run -p paragon-script --example coverage`: of the 676 declared in script.ldf, 669 have a handler in the exe (DAOLib's dev/script_commands.csv, by address) and every one of those is named in the address library, but DAOLib's notes describe only 186, while Paragon's machine answers all 676. The gap is the reading, not the names. Most of the machine was written from what the scripts expect, not from the handlers: answering is not the same as being faithful. Later the same day lib-agent-2 read every live handler (dev/script_commands/, 651 sections): the count is 665 of 676 read, and paragon-agent-2 has checked paragon-script against every group, an issue per group (#35 to #60).

## The unit of work: a subsystem

For each subsystem of the engine, four things, each kept by its own repository's keeper:

1. **Named** (addr-lib-agent, the address library): every function of it, with its ID, its name and a sentence.
2. **Read** (lib-agent and lib-agent-2, a DAOLib `dev/` note): what it does, the data it reads (tables, columns, GFF fields) and why it is there: what in the game depends on it. The notes name the functions and script functions they cover, so coverage can be counted.
3. **Implemented** (Paragon): where it is in Paragon, and what is not yet.
4. **Checked** (Paragon, with Eluvian): compared with the running game, and each departure written down with the reason the original had and the reason for changing it.

## The order

0. **Triage, the whole exe.** Every function put in a bucket. Third-party code (the C runtime and STL, D3D9 and D3DX, Scaleform GFx, FMOD, SpeedTreeRT, zlib and the rest) gets its library's names and is not read. The engine's own are put in a subsystem by their RTTI and vtables, the strings they use and the call graph from the roots already named. The result is a table of subsystems with their sizes, so the rest can be planned and counted.
1. **The bounded sets, each listed whole from its own authority:**
   - the script functions (script.ldf, 676);
   - the events (EVENT_TYPE_*) and the engine's messages and their handlers;
   - the 2DA tables and the columns the exe reads, and the GFF fields it reads per format;
   - the game modes and their transitions;
   - the render passes and frame effects;
   - the GUI's movies and their callbacks;
   - the options and ini keys, and the console commands.
2. **The rest, by subsystem**, in the order the mage origin needs them: movement and pathing, combat and the AI, animation and effects, conversation and cutscenes, the party, saves, then what the later origins and the campaign add.

The script functions come first, because the machine already answers them all: each handler is read against Paragon's answer, and each wrong one is a bug found without having to be seen.

## The coverage table

`dev/COVERAGE.md` holds one row per subsystem of addr-lib-agent's sort (DAOAddressLibrary data/subsystems.csv): its functions, those placed only by the call graph, named, read (cited by address in a DAOLib note), and Paragon's decision for it with where and why (`dev/coverage.csv`, kept by hand). `python tools/coverage.py` writes it; the script functions are counted on their own by `cargo run -p paragon-script --example coverage`. The libraries the game's data depends on (Scaleform, FaceFX, PhysX, SpeedTree and the codecs) have decisions too; the C runtime and its kin are counted apart. A subsystem is done when all four columns are full and its departures are written down.

## What it costs, and what is not done

Reading 60,000 functions one by one is not the plan. Most are third-party code or small helpers, named in bulk by the triage. The reading is spent on the engine's own subsystems, and within them on behaviour: a function's purpose and its effect on the game, not a line-by-line decompilation.
