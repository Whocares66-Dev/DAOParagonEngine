# Coverage: the engine by subsystem, and Paragon's decision for each

Written by `python tools/coverage.py` from DAOAddressLibrary's data/subsystems.csv and data/addresses.csv, DAOLib's notes at its origin/master, and this repository's dev/coverage.csv (the decisions, kept by hand). See dev/BASELINE.md. Functions leave out the pieces of exception handling. Leads are placed only through the call graph, about 9 in 10 right. Read means the function's GOG address is cited in a DAOLib note. The script functions are counted on their own by `cargo run -p paragon-script --example coverage`.

Decisions: needed (not begun), partial, done, checked (against the game), replaced (by Paragon's or core's own means, the reason given), not needed (the reason given), deferred, undecided, to sort.

## The engine's own

| Subsystem | Functions | Leads | Named | Read | Decision | Where | Why |
|---|---:|---:|---:|---:|---|---|---|
| unknown | 10718 | 0 | 8 | 538 | to sort |  | placed by nothing without guessing (addr-lib-agent) |
| Rendering | 2639 | 597 | 47 | 25 | partial | render_path.rs, material.rs, shaders/, frame.rs, grade.rs; #25 #26 #32 | Bevy draws; the game's shader families are ported one by one for the vanilla path, Direct3D 9's plumbing is not needed |
| Messaging | 1744 | 0 | 8 | 5 | partial | crates/script (events, commands); #12 #13 | the engine's messages between its client and server halves are what the scripts' events and commands stand on; Paragon has one world, so only what the messages do is needed |
| GUI | 1565 | 299 | 172 | 46 | deferred | #19 | the user: UI later; the game's GUI is Scaleform movies driven by these |
| Game | 1315 | 383 | 194 | 279 | partial | crates/script; #21 | the rules the scripts and the AI lean on: combat, effects, items, the party |
| Scripting | 969 | 0 | 778 | 330 | partial | crates/script; #11 #27 | the machine answers all 676 functions; the handlers are being read and checked group by group |
| Data | 774 | 0 | 3 | 1 | partial | DAOLib core | the game's formats, read by DAOLib's core, which Paragon links |
| Physics | 628 | 111 | 0 | 13 | needed | #21 (perception); DAOLib #189 | the eye-to-eye ray, the room under a creature and collision: the game's PhysX assets read by core, queried by Paragon's own code (Rapier if more than rays is needed) |
| GameModes | 443 | 111 | 84 | 46 | partial | scripting.rs, dialogue.rs | explore, combat, conversation and cutscene modes as the scripts set them |
| World | 335 | 83 | 34 | 19 | partial | level.rs, area.rs, transition.rs; #18 | areas, rooms, objects and their transitions |
| Animation | 317 | 70 | 21 | 5 | partial | anim.rs, level.rs; #33 | clips by blend tree; draw and sheathe, clip events, faces and the overlay tree not yet |
| Resources | 308 | 96 | 43 | 12 | replaced | DAOLib core's index | the archives and the override order, read by core |
| Online | 242 | 91 | 9 | 1 | not needed |  | EA's online services (DLC store, accounts, telemetry); Paragon reads the player's installed content |
| Audio | 206 | 26 | 0 | 1 | needed | #30; DAOLib #191 #192 | no sound yet; the banks (.fsb) and projects (.fev) read by core, played in Rust (kira or rodio), no 32-bit FMOD |
| Conversation | 195 | 62 | 14 | 16 | partial | dialogue.rs; #15 #29 | conversations played from the .dlg; line cuts and stage cameras not yet |
| Core | 170 | 0 | 28 | 5 | replaced | Rust and Bevy | threads, memory, strings and containers of the engine's own |
| App | 155 | 52 | 24 | 12 | replaced | Bevy's App | the application's loop, window and options |
| Network | 152 | 39 | 0 | 1 | undecided |  | not read: multiplayer remnants or the client/server link |
| AI | 119 | 33 | 47 | 10 | partial | crates/script; #21 | the AI is mostly scripts; what the engine adds is to read |
| Input | 89 | 35 | 29 | 3 | partial | camera.rs, walk.rs, interact.rs | clicks, the explore camera's keys and wheel |
| Camera | 86 | 41 | 19 | 23 | done | camera.rs | the explore camera as lib-agent-2 read it, matched in framing against the game |
| Tools | 37 | 9 | 0 | 0 | undecided |  | not read: debug and developer functions |
| Save | 36 | 4 | 15 | 3 | needed | #20 | no saving yet |
| Video | 31 | 6 | 0 | 0 | needed |  | the game's movies (Bink): FFmpeg's decoder, through a binding or converted ahead |

## Libraries the game's data depends on

| Subsystem | Functions | Leads | Named | Read | Decision | Where | Why |
|---|---:|---:|---:|---:|---|---|---|
| ThirdParty:Scaleform | 4681 | 0 | 146 | 4 | needed | #19 | the whole interface is Flash (AS2) movies: Ruffle with shims for the GFx extensions they call, or a native UI with the movies as reference |
| ThirdParty:Fesl | 1218 | 0 | 0 | 2 | not needed |  | EA's online service library, its servers gone; only the local DLC entitlement matters, and Paragon reads installed content |
| ThirdParty:PhysX | 1153 | 0 | 0 | 2 | replaced | DAOLib core (to read the assets); #21 | the game's physics assets read and queried by Paragon's own means |
| ThirdParty:FaceFX | 596 | 0 | 0 | 0 | needed | #33 | lip-sync and faces from the game's .fxa/.fxe: a parser and Paragon's own curve evaluation, no open runtime |
| ThirdParty:libjpeg | 297 | 0 | 0 | 0 | replaced | DAOLib core and Rust crates | JPEG images in the game's data |
| ThirdParty:DirtySDK | 269 | 0 | 0 | 0 | not needed |  | EA's networking library, for the online services |
| ThirdParty:TinyXML | 103 | 0 | 0 | 0 | replaced | DAOLib core | the game's XML files (materials, effects, physics) |
| ThirdParty:zlib | 50 | 0 | 0 | 0 | replaced | DAOLib core and Rust crates | compressed data in the game's formats |
| ThirdParty:SpeedTree | 2 | 0 | 0 | 0 | needed | #31 | trees and grass: the player's x86 speedtreert.dll called once per .spt by a baker, the meshes cached |

## Nothing to decide

12700 functions: Compiler:AtexitDtors 952, Compiler:DynamicInit 711, Compiler:EHFunclets 8978, Linker:ImportThunk 221, ThirdParty:AMDMultiGPU 5, ThirdParty:ATL 3, ThirdParty:CRT 949, ThirdParty:LogitechLCD 175, ThirdParty:NVAPI 8, ThirdParty:STL 698.
