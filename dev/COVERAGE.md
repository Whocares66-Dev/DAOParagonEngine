# Coverage: the engine by subsystem, and Paragon's decision for each

Written by `python tools/coverage.py` from DAOAddressLibrary's data/subsystems.csv and data/addresses.csv, DAOLib's notes at its origin/master, and this repository's dev/coverage.csv (the decisions, kept by hand). See dev/BASELINE.md. Functions leave out the pieces of exception handling. Leads are placed only through the call graph, about 9 in 10 right. Read means the function's GOG address is cited in a DAOLib note, or the function is named in a reconciled final of the systematic reading (#351; the Reconciled column counts those, whether or not a note also cites them); ported, cited in Paragon's code. Each function's state is in dev/exe_ledger.csv. The script functions are counted on their own by `cargo run -p paragon-script --example coverage`.

Decisions: needed (not begun), partial, done, checked (against the game), replaced (by Paragon's or core's own means, the reason given), not needed (the reason given), deferred, undecided, to sort.

## The engine's own

| Subsystem | Functions | Leads | Named | Read | Reconciled | Ported | Decision | Where | Why |
|---|---:|---:|---:|---:|---:|---:|---|---|---|
| Rendering | 3792 | 621 | 913 | 1419 | 1078 | 156 | partial | render_path.rs, material.rs, shaders/, frame.rs, grade.rs; #25 #26 #32 | Bevy draws; the game's shader families are ported one by one for the vanilla path, Direct3D 9's plumbing is not needed |
| unknown | 2564 | 0 | 342 | 935 | 676 | 73 | to sort |  | placed by nothing without guessing (addr-lib-agent) |
| Game | 2381 | 335 | 1528 | 1861 | 1146 | 717 | partial | crates/script; #21 | the rules the scripts and the AI lean on: combat, effects, items, the party |
| GUI | 2100 | 64 | 2057 | 1794 | 1531 | 145 | deferred | #19 | the user: UI later; the game's GUI is Scaleform movies driven by these |
| Messaging | 1935 | 0 | 1929 | 187 | 142 | 2 | partial | crates/script (events, commands); #12 #13 | the engine's messages between its client and server halves are what the scripts' events and commands stand on; Paragon has one world, so only what the messages do is needed |
| Scripting | 1054 | 0 | 1051 | 809 | 48 | 282 | partial | crates/script; #11 #27 | the machine answers all 676 functions; the handlers are being read and checked group by group |
| Data | 951 | 0 | 887 | 49 | 19 | 1 | partial | DAOLib core | the game's formats, read by DAOLib's core, which Paragon links |
| Physics | 733 | 11 | 722 | 138 | 45 | 24 | partial | ground.rs; native/physx_queries.cpp; #306; #21 (perception) | DAOLib reads the assets; CPU PhysX 5.9.1 supplies queries, BVHs and the default SDK capsule controller; DAO displacement wrapper and optional Rust comparison controller remain |
| World | 703 | 99 | 629 | 340 | 166 | 138 | partial | level.rs, area.rs, transition.rs; #18 | areas, rooms, objects and their transitions |
| Animation | 571 | 68 | 366 | 192 | 39 | 52 | partial | anim.rs, level.rs; #33 | clips by blend tree; draw and sheathe, clip events, faces and the overlay tree not yet |
| GameModes | 567 | 25 | 553 | 426 | 336 | 129 | partial | scripting.rs, dialogue.rs | explore, combat, conversation and cutscene modes as the scripts set them |
| Core | 527 | 0 | 516 | 197 | 109 | 56 | replaced | Rust and Bevy | threads, memory, strings and containers of the engine's own |
| Resources | 460 | 61 | 415 | 79 | 21 | 14 | replaced | DAOLib core's index | the archives and the override order, read by core |
| Conversation | 399 | 71 | 315 | 365 | 298 | 84 | partial | dialogue.rs; #15 #29 | conversations played from the .dlg; line cuts and stage cameras not yet |
| AI | 363 | 63 | 297 | 227 | 41 | 121 | partial | crates/script; #21 | the AI is mostly scripts; what the engine adds is to read |
| App | 327 | 54 | 258 | 130 | 79 | 28 | replaced | Bevy's App | the application's loop, window and options |
| Online | 268 | 47 | 238 | 49 | 41 | 2 | not needed |  | EA's online services (DLC store, accounts, telemetry); Paragon reads the player's installed content |
| Audio | 247 | 26 | 197 | 240 | 127 | 6 | needed | #30; DAOLib #191 #192 | no sound yet; the banks (.fsb) and projects (.fev) read by core, played in Rust (kira or rodio), no 32-bit FMOD |
| Input | 208 | 42 | 115 | 104 | 6 | 56 | partial | camera.rs, walk.rs, interact.rs | clicks, the explore camera's keys and wheel |
| Network | 168 | 37 | 164 | 1 | 0 | 0 | undecided |  | not read: multiplayer remnants or the client/server link |
| Camera | 150 | 31 | 86 | 101 | 23 | 36 | done | camera.rs | the explore camera as lib-agent-2 read it, matched in framing against the game |
| Save | 134 | 14 | 130 | 77 | 60 | 20 | needed | #20 | no saving yet |
| Tools | 36 | 1 | 35 | 2 | 1 | 0 | undecided |  | not read: debug and developer functions |
| Video | 34 | 2 | 31 | 6 | 0 | 0 | needed |  | the game's movies (Bink): FFmpeg's decoder, through a binding or converted ahead |

## Libraries the game's data depends on

| Subsystem | Functions | Leads | Named | Read | Reconciled | Ported | Decision | Where | Why |
|---|---:|---:|---:|---:|---:|---:|---|---|---|
| ThirdParty:Scaleform | 4680 | 0 | 168 | 29 | 4 | 2 | needed | #19 | the whole interface is Flash (AS2) movies: Ruffle with shims for the GFx extensions they call, or a native UI with the movies as reference |
| ThirdParty:Fesl | 1216 | 0 | 0 | 5 | 0 | 1 | not needed |  | EA's online service library, its servers gone; only the local DLC entitlement matters, and Paragon reads installed content |
| ThirdParty:PhysX | 1123 | 0 | 318 | 7 | 1 | 1 | partial | native/physx.cmake; native/physx_queries.cpp; #306 | the 2.8 runtime is replaced with pinned 64-bit CPU PhysX 5.9.1 queries, BVHs and SDK character controller; DAOLib retains asset decoding; gameplay dynamics are not simulated yet |
| ThirdParty:FaceFX | 600 | 0 | 25 | 6 | 0 | 0 | needed | #33 | lip-sync and faces from the game's .fxa/.fxe: a parser and Paragon's own curve evaluation, no open runtime |
| ThirdParty:libjpeg | 294 | 0 | 0 | 0 | 0 | 0 | replaced | DAOLib core and Rust crates | JPEG images in the game's data |
| ThirdParty:DirtySDK | 269 | 0 | 0 | 0 | 0 | 0 | not needed |  | EA's networking library, for the online services |
| ThirdParty:expat | 265 | 0 | 257 | 0 | 0 | 0 | **undecided** |  |  |
| ThirdParty:TinyXML | 103 | 0 | 0 | 0 | 0 | 0 | replaced | DAOLib core | the game's XML files (materials, effects, physics) |
| ThirdParty:zlib | 50 | 0 | 0 | 0 | 0 | 0 | replaced | DAOLib core and Rust crates | compressed data in the game's formats |
| ThirdParty:SpeedTree | 2 | 0 | 0 | 0 | 0 | 0 | needed | #31 | trees and grass: the player's x86 speedtreert.dll called once per .spt by a baker, the meshes cached |

## Nothing to decide

8211 functions: Compiler:AtexitDtors 875, Compiler:DynamicInit 711, Compiler:EHFunclets 2417, Linker:ImportThunk 221, ThirdParty:AMDMultiGPU 5, ThirdParty:ATL 5, ThirdParty:CRT 949, ThirdParty:LogitechLCD 173, ThirdParty:NVAPI 8, ThirdParty:STL 2847.
