# The behaviour and scripting engine: the plan

Begun 2026-10-17, when the user moved the work from the renderer's details to behaviour ("How about tackling another big issue, the behavior and scripting engine?"). This is the outline; each workstream below is broken into GitHub issues as it is reached, and this file says which. The tracking issue is #7. `dev/FEASIBILITY.md` stays the log.

## What is to be built

Dragon Age: Origins' behaviour is script far more than engine. The AI (`ai_main_h_2`), the rules (`rules_core`, `combat_h`), the ambient life (`sys_ambient_h`), the plots, the conversations' conditions and actions, the abilities: all are scripts, compiled to `.ncs` and shipped (2,913 of them; `rules_core.ncs` is 252 KB). The engine runs them and does the rest: it keeps the objects, raises the events that wake the scripts, carries out the commands they queue (move, attack, play an animation, wait), and answers 672 script functions (`script.ldf`, each with its command number). So parity is two things: a virtual machine that runs the shipped scripts as the game's does, and the engine side the scripts call into and are called from.

## How

- **Run the game's compiled scripts, not a rewrite of them.** The shipped `.ncs` is the authority, as the files are for everything else here. The toolset's source of all 2,101 core and campaign scripts (extracted by DAOLib, `dev/TOOLSET.md`, BioWare's and never committed) is the reference for reading them and the oracle for debugging, not what Paragon runs.
- **The bytecode is NWN's, extended.** `NCS V1.0`, the same header and opcodes (`RSADD`, `CONST`, `CPDOWNSP`, `MOVSP`, `JSR`, `RETN`, `SAVEBP`, ...), with Dragon Age's additions (its engine types, dynamic arrays) to be read in the exe's VM.
- **Where each piece lives.** Reading a format is DAOLib core's (the user's rule): the `.ncs` decoder and disassembler, `script.ldf`'s declarations, plots (`.plo`), conversations (`Conversation.h` exists), templates. Running them is Paragon's: the VM, the object world, the events, the command queue, the script functions, in Rust over Bevy's ECS.
- **The engine's half is read, not guessed.** DAOLib has the map: every script command's implementation (`dev/script_commands.csv`, 692 of 827 implemented in the client), the engine functions behind them (`script_backends.csv`), the object fields they touch (`script_fields.csv`), the message handlers (314) and the game modes. What raises each event and how a command runs is read there on request, a family at a time (lib-agent, lib-agent-2, addr-lib-agent for names).
- **Checked against the game.** Eluvian runs the game beside Paragon: a script's effects, an event trace, a creature's commands, compared in play. A milestone is done when it matches.
- **Stopgaps give way.** Paragon's Rust stand-ins for script behaviour (`ambient.rs`'s batches, the walk on clicks) are retired as the scripts take over.

## Workstreams

1. **Bytecode.** The `.ncs` format read in core: header, instructions, their operands and types, DA:O's extended opcodes and types; a disassembler; every shipped script decoded as the test. Then the VM's semantics read from the exe (`CVirtualMachine`'s execute loop): stack layout, `SAVEBP` globals, `STORE_STATE` (the saved frame a delayed action resumes), arrays, structs, the instruction limit.
2. **The virtual machine** (Paragon). A stack machine over the game's types: int, float, string, object, vector, the engine types (effect, event, location, command, itemproperty and DA:O's others), arrays. Engine calls through a table of script functions by command number, typed by `script.ldf`. Saved states for actions. An instruction budget and errors that name the script and offset. Tests over the shipped scripts and small compiled cases.
3. **Script functions.** The 672 declared functions, ported in families, ordered by how often the shipped scripts call them (counted from the disassembly): debug and printing; maths and strings; local variables; object queries (by tag, nearest, area, module); events (make, signal, delay, the current event's fields); commands (add, clear, the command constructors); effects; creature properties and stats (the properties tables); items and inventory; areas, the module and transitions; plots and the journal; conversations; party and followers; perception and groups; combat; sounds, music and effects; the interface (stubbed until there is one).
4. **The world's objects** (Paragon). Every game object with its id (`OBJECT_SELF`, `OBJECT_INVALID`), type, tag, template, local variables (its VarTable over its template's), effects, properties, group and team, active state, and its script. The module and its areas as objects. Built from what is already loaded (`area.rs`, `character.rs`) and the template readers in core.
5. **Events.** The engine's event types (`script.ldf`'s, under 1000) and the scripts' own (`events_h.nss`, 75 from 1000 up); who raises each and when (spawn, the area loaded, the module started, perception, a command completed, damage, death, use, enter and exit, conversation); the queue, delayed events, and their delivery to an object's script, which handles some and passes the rest to `rules_core`.
6. **Commands.** Each object's command queue and current command, as the scripts see them (add, clear, get, the command types and results); carrying each type out (move along the grid, play an animation, wait, face, attack, use an ability or an object, start a conversation, jump); `EVENT_TYPE_COMMAND_COMPLETE` with its result.
7. **Plots and conversations.** Plot files and their flags (`.plo`), the plot scripts they call, the journal; conversations (`.dlg`): lines, speakers, conditions and actions as scripts, the plot flags they test and set; the conversation's camera and animation later.
8. **Rules and combat.** Mostly script once 1 to 6 run; the engine's share read: the properties (attributes, derived values), effects' application and expiry, attack timing with its animation events, projectiles, damage and death, regeneration.
9. **Perception and AI.** Perception (sight, its radius, hostility by group) and its events; then the AI is the scripts' (`AI_DetermineCombatRound`) and needs nothing of its own.
10. **Time and saves.** The game's clock, pause, the game modes (explore, combat, dialogue, cutscene); then the save game's state (DAOLib `dev/SAVES.md`) read in and written out.

## Milestones

Each is a slice through several workstreams that can be seen to work and compared with the game.

- **S1, a script runs.** Core decodes and disassembles every shipped `.ncs`; Paragon's VM runs one with a handful of functions (printing, maths, strings, locals) and its output matches the source's intent.
- **S2, the tower comes alive by script.** The area's creatures get `EVENT_TYPE_SPAWN`, their scripts and `rules_core` run, and the ambient system starts them as the game's does (`Ambient_SpawnStart`, `AMBIENT_SYSTEM_STATE`, the batches by `CommandPlayAnimation`). `ambient.rs`'s Rust batches are retired. Compared with the game's commands in Eluvian.
- **S3, the module and its areas.** The module starts, the area's load events run, placeables answer use (a door opens by its script), triggers fire on entry, a transition moves the party.
- **S4, talking.** A conversation by click: its lines, conditions and actions run, plot flags set and tested, the journal updated (text first, the interface later).
- **S5, a fight.** Perception, hostility, `rules_core`'s combat round, attacks with their animations, damage, death and the body.
- **S6, the rest of play.** Abilities and effects, the party and followers, the game modes, saves.

## The goal (2026-10-18)

The user: "Make it a goal to be able to play through the mage origin." From character creation (made as the game makes a character, then other origins and classes tested the same way), through the Harrowing in the Fade, the tower and the rest of the origin, played through the remote control (#16) and checked against the game. Tracking issue #22: character creation #17 (with lib-agent), doors, triggers and transitions #18, combat #21 (paragon-agent-2), the interface #19, saving #20.

## Now

- Workstream 1, #8: asked of lib-agent (DAOLib `dev/PARAGON_NCS.md`): the `.ncs` reader and disassembler in core, with DA:O's extensions read in the exe.
- Workstream 2, #9: in Paragon meanwhile, the VM's types, stack and control flow.
- Workstream 3, #11: the first families in `paragon-script` (printing, conversions, strings, locals, objects); the census of which functions the shipped scripts call most, from the disassembly when it comes.
- Workstream 4, #10: the world's objects begun in `paragon-script` (`World`); Paragon to build it from the module and the area.
- Workstream 5, #12: events begun in `paragon-script`: the queue, the dispatcher, the event functions.
- Workstream 6, #13: commands begun in `paragon-script`: each object's queue, `start_next` and `complete` for the host, `COMMAND_COMPLETE`, the queue's functions and the first constructors; locations.
- Paragon's side (`scripting.rs`): the script world built from the area, its events dispatched each frame, PlayAnimation and Wait carried out on the creatures; the ambient stand-in gives its batches as commands until the scripts run.
