# Coverage: the engine by subsystem, and Paragon's decision for each

Written by `python tools/coverage.py` from DAOAddressLibrary's data/subsystems.csv and data/addresses.csv, DAOLib's notes at its FETCH_HEAD, and this repository's dev/coverage.csv (the decisions, kept by hand). See dev/BASELINE.md. Functions leave out the pieces of exception handling. Leads are placed only through the call graph, about 9 in 10 right. Read means the function's GOG address is cited in a DAOLib note; ported, cited in Paragon's code. Each function's state is in dev/exe_ledger.csv. The script functions are counted on their own by `cargo run -p paragon-script --example coverage`.

Decisions: needed (not begun), partial, done, checked (against the game), replaced (by Paragon's or core's own means, the reason given), not needed (the reason given), deferred, undecided, to sort.

## The engine's own

| Subsystem | Functions | Leads | Named | Read | Ported | Decision | Where | Why |
|---|---:|---:|---:|---:|---:|---|---|---|
| unknown | 9829 | 0 | 127 | 1660 | 565 | to sort |  | placed by nothing without guessing (addr-lib-agent) |
| Rendering | 2685 | 607 | 115 | 285 | 105 | partial | render_path.rs, material.rs, shaders/, frame.rs, grade.rs; #25 #26 #32 | Bevy draws; the game's shader families are ported one by one for the vanilla path, Direct3D 9's plumbing is not needed |
| Messaging | 1742 | 0 | 8 | 21 | 1 | partial | crates/script (events, commands); #12 #13 | the engine's messages between its client and server halves are what the scripts' events and commands stand on; Paragon has one world, so only what the messages do is needed |
| GUI | 1690 | 320 | 315 | 325 | 98 | deferred | #19 | the user: UI later; the game's GUI is Scaleform movies driven by these |
| Game | 1592 | 457 | 485 | 870 | 537 | partial | crates/script; #21 | the rules the scripts and the AI lean on: combat, effects, items, the party |
| Scripting | 968 | 0 | 781 | 749 | 272 | partial | crates/script; #11 #27 | the machine answers all 676 functions; the handlers are being read and checked group by group |
| Data | 774 | 0 | 5 | 8 | 0 | partial | DAOLib core | the game's formats, read by DAOLib's core, which Paragon links |
| Physics | 666 | 121 | 420 | 78 | 20 | partial | ground.rs; native/physx_queries.cpp; #306; #21 (perception) | DAOLib reads the assets; CPU PhysX 5.9.1 supplies queries, BVHs and the default SDK capsule controller; DAO displacement wrapper and optional Rust comparison controller remain |
| GameModes | 505 | 134 | 134 | 182 | 136 | partial | scripting.rs, dialogue.rs | explore, combat, conversation and cutscene modes as the scripts set them |
| World | 419 | 117 | 93 | 134 | 85 | partial | level.rs, area.rs, transition.rs; #18 | areas, rooms, objects and their transitions |
| Animation | 333 | 69 | 72 | 73 | 16 | partial | anim.rs, level.rs; #33 | clips by blend tree; draw and sheathe, clip events, faces and the overlay tree not yet |
| Resources | 315 | 96 | 50 | 44 | 9 | replaced | DAOLib core's index | the archives and the override order, read by core |
| Online | 245 | 93 | 10 | 4 | 0 | not needed |  | EA's online services (DLC store, accounts, telemetry); Paragon reads the player's installed content |
| Audio | 222 | 26 | 113 | 104 | 4 | needed | #30; DAOLib #191 #192 | no sound yet; the banks (.fsb) and projects (.fev) read by core, played in Rust (kira or rodio), no 32-bit FMOD |
| Conversation | 206 | 68 | 22 | 56 | 28 | partial | dialogue.rs; #15 #29 | conversations played from the .dlg; line cuts and stage cameras not yet |
| Core | 181 | 0 | 39 | 32 | 20 | replaced | Rust and Bevy | threads, memory, strings and containers of the engine's own |
| AI | 177 | 58 | 85 | 108 | 78 | partial | crates/script; #21 | the AI is mostly scripts; what the engine adds is to read |
| App | 169 | 56 | 42 | 28 | 17 | replaced | Bevy's App | the application's loop, window and options |
| Network | 152 | 39 | 0 | 1 | 0 | undecided |  | not read: multiplayer remnants or the client/server link |
| Input | 130 | 38 | 93 | 77 | 42 | partial | camera.rs, walk.rs, interact.rs | clicks, the explore camera's keys and wheel |
| Camera | 95 | 27 | 61 | 64 | 30 | done | camera.rs | the explore camera as lib-agent-2 read it, matched in framing against the game |
| Save | 52 | 13 | 22 | 11 | 16 | needed | #20 | no saving yet |
| Tools | 37 | 9 | 0 | 1 | 0 | undecided |  | not read: debug and developer functions |
| Video | 31 | 6 | 0 | 3 | 0 | needed |  | the game's movies (Bink): FFmpeg's decoder, through a binding or converted ahead |

## Libraries the game's data depends on

| Subsystem | Functions | Leads | Named | Read | Ported | Decision | Where | Why |
|---|---:|---:|---:|---:|---:|---|---|---|
| ThirdParty:Scaleform | 4672 | 0 | 163 | 21 | 2 | needed | #19 | the whole interface is Flash (AS2) movies: Ruffle with shims for the GFx extensions they call, or a native UI with the movies as reference |
| ThirdParty:Fesl | 1216 | 0 | 0 | 5 | 1 | not needed |  | EA's online service library, its servers gone; only the local DLC entitlement matters, and Paragon reads installed content |
| ThirdParty:PhysX | 1115 | 0 | 317 | 6 | 1 | partial | native/physx.cmake; native/physx_queries.cpp; #306 | the 2.8 runtime is replaced with pinned 64-bit CPU PhysX 5.9.1 queries, BVHs and SDK character controller; DAOLib retains asset decoding; gameplay dynamics are not simulated yet |
| ThirdParty:FaceFX | 596 | 0 | 21 | 6 | 0 | needed | #33 | lip-sync and faces from the game's .fxa/.fxe: a parser and Paragon's own curve evaluation, no open runtime |
| ThirdParty:libjpeg | 294 | 0 | 0 | 0 | 0 | replaced | DAOLib core and Rust crates | JPEG images in the game's data |
| ThirdParty:DirtySDK | 269 | 0 | 0 | 0 | 0 | not needed |  | EA's networking library, for the online services |
| ThirdParty:TinyXML | 103 | 0 | 0 | 0 | 0 | replaced | DAOLib core | the game's XML files (materials, effects, physics) |
| ThirdParty:zlib | 50 | 0 | 0 | 0 | 0 | replaced | DAOLib core and Rust crates | compressed data in the game's formats |
| ThirdParty:SpeedTree | 2 | 0 | 0 | 0 | 0 | needed | #31 | trees and grass: the player's x86 speedtreert.dll called once per .spt by a baker, the meshes cached |

## Nothing to decide

11462 functions: Compiler:AtexitDtors 948, Compiler:DynamicInit 711, Compiler:EHFunclets 7736, Linker:ImportThunk 221, ThirdParty:AMDMultiGPU 5, ThirdParty:ATL 3, ThirdParty:CRT 949, ThirdParty:LogitechLCD 173, ThirdParty:NVAPI 8, ThirdParty:STL 708.
