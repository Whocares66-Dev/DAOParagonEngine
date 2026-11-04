# Coverage: the engine by subsystem, and Paragon's decision for each

Written by `python tools/coverage.py` from DAOAddressLibrary's data/subsystems.csv and data/addresses.csv, DAOLib's notes at its origin/master, and this repository's dev/coverage.csv (the decisions, kept by hand). See dev/BASELINE.md. Functions leave out the pieces of exception handling. Leads are placed only through the call graph, about 9 in 10 right. Read means the function's GOG address is cited in a DAOLib note, or the function is named in a reconciled final of the systematic reading (#351; the Reconciled column counts those, whether or not a note also cites them); ported, cited in Paragon's code. Each function's state is in dev/exe_ledger.csv. The script functions are counted on their own by `cargo run -p paragon-script --example coverage`.

Decisions: needed (not begun), partial, done, checked (against the game), replaced (by Paragon's or core's own means, the reason given), not needed (the reason given), deferred, undecided, to sort.

## The engine's own

| Subsystem | Functions | Leads | Named | Read | Reconciled | Ported | Decision | Where | Why |
|---|---:|---:|---:|---:|---:|---:|---|---|---|
| Rendering | 3855 | 127 | 3854 | 3183 | 3019 | 317 | partial | render_path.rs, material.rs, shaders/, frame.rs, grade.rs; #25 #26 #32 | Bevy draws; the game's shader families are ported one by one for the vanilla path, Direct3D 9's plumbing is not needed |
| Game | 2331 | 165 | 2331 | 2120 | 1569 | 844 | partial | crates/script; #21 | the rules the scripts and the AI lean on: combat, effects, items, the party |
| GUI | 2083 | 40 | 2083 | 1803 | 1548 | 254 | deferred | #19 | the user: UI later; the game's GUI is Scaleform movies driven by these |
| Messaging | 1946 | 0 | 1946 | 191 | 148 | 14 | partial | crates/script (events, commands); #12 #13 | the engine's messages between its client and server halves are what the scripts' events and commands stand on; Paragon has one world, so only what the messages do is needed |
| Scripting | 1078 | 0 | 1078 | 837 | 77 | 305 | partial | crates/script; #11 #27 | the machine answers all 676 functions; the handlers are being read and checked group by group |
| Data | 960 | 0 | 960 | 70 | 35 | 3 | partial | DAOLib core | the game's formats, read by DAOLib's core, which Paragon links |
| Core | 818 | 0 | 818 | 390 | 269 | 64 | replaced | Rust and Bevy | threads, memory, strings and containers of the engine's own |
| unknown | 758 | 0 | 758 | 607 | 510 | 66 | to sort |  | placed by nothing without guessing (addr-lib-agent) |
| Physics | 742 | 5 | 742 | 159 | 67 | 27 | partial | ground.rs; native/physx_queries.cpp; #306; #21 (perception) | DAOLib reads the assets; CPU PhysX 5.9.1 supplies queries, BVHs and the default SDK capsule controller; DAO displacement wrapper and optional Rust comparison controller remain |
| World | 713 | 71 | 713 | 373 | 195 | 146 | partial | level.rs, area.rs, transition.rs; #18 | areas, rooms, objects and their transitions |
| Animation | 584 | 37 | 584 | 317 | 244 | 98 | partial | anim.rs, level.rs; #33 | clips by blend tree; draw and sheathe, clip events, faces and the overlay tree not yet |
| Resources | 573 | 46 | 573 | 181 | 115 | 19 | replaced | DAOLib core's index | the archives and the override order, read by core |
| GameModes | 560 | 18 | 560 | 431 | 343 | 136 | partial | scripting.rs, dialogue.rs | explore, combat, conversation and cutscene modes as the scripts set them |
| AI | 411 | 24 | 411 | 318 | 150 | 151 | partial | crates/script; #21 | the AI is mostly scripts; what the engine adds is to read |
| Conversation | 387 | 31 | 387 | 386 | 368 | 137 | partial | dialogue.rs; #15 #29 | conversations played from the .dlg; line cuts and stage cameras not yet |
| App | 350 | 42 | 350 | 170 | 98 | 37 | replaced | Bevy's App | the application's loop, window and options |
| Online | 309 | 47 | 309 | 99 | 88 | 4 | not needed |  | EA's online services (DLC store, accounts, telemetry); Paragon reads the player's installed content |
| Audio | 244 | 19 | 244 | 237 | 126 | 11 | partial | audio/; #30; DAOLib #191 #192 | the banks (.fsb) and projects (.fev) read by core, played in Rust: music, ambience, creature and effect sounds, voice, ducking, occlusion |
| Input | 195 | 24 | 195 | 159 | 85 | 63 | partial | camera.rs, walk.rs, interact.rs | clicks, the explore camera's keys and wheel |
| Network | 167 | 36 | 167 | 3 | 2 | 0 | undecided |  | not read: multiplayer remnants or the client/server link |
| Save | 130 | 11 | 130 | 78 | 60 | 22 | partial | save/; #20 | vanilla's saves loaded (savegame.rs); Paragon's own saved and loaded (saving.rs, JSON) until a .das round trip loses nothing |
| Camera | 91 | 14 | 91 | 56 | 4 | 36 | done | camera.rs | the explore camera as lib-agent-2 read it, matched in framing against the game |
| Tools | 35 | 0 | 35 | 2 | 1 | 2 | undecided |  | not read: debug and developer functions |
| Video | 34 | 0 | 34 | 8 | 3 | 0 | partial | ui/video.rs, native/video.cpp; #94 | the game's Bink movies decoded by FFmpeg (Bink only) and played: the start-up movies, the script command PlayMovie and a cut's movie track |
| Compiler | 1 | 0 | 0 | 0 | 0 | 0 | **undecided** |  |  |

## Libraries the game's data depends on

| Subsystem | Functions | Leads | Named | Read | Reconciled | Ported | Decision | Where | Why |
|---|---:|---:|---:|---:|---:|---:|---|---|---|
| ThirdParty:Scaleform | 4650 | 0 | 217 | 69 | 53 | 2 | needed | #19 | the whole interface is Flash (AS2) movies: Ruffle with shims for the GFx extensions they call, or a native UI with the movies as reference |
| ThirdParty:Fesl | 1210 | 0 | 1 | 5 | 0 | 0 | not needed |  | EA's online service library, its servers gone; only the local DLC entitlement matters, and Paragon reads installed content |
| ThirdParty:PhysX | 1110 | 0 | 335 | 20 | 18 | 1 | partial | native/physx.cmake; native/physx_queries.cpp; #306 | the 2.8 runtime is replaced with pinned 64-bit CPU PhysX 5.9.1 queries, BVHs and SDK character controller; DAOLib retains asset decoding; gameplay dynamics are not simulated yet |
| ThirdParty:FaceFX | 605 | 0 | 34 | 15 | 9 | 0 | needed | #33 | lip-sync and faces from the game's .fxa/.fxe: a parser and Paragon's own curve evaluation, no open runtime |
| ThirdParty:libjpeg | 293 | 0 | 0 | 0 | 0 | 0 | replaced | DAOLib core and Rust crates | JPEG images in the game's data |
| ThirdParty:DirtySDK | 267 | 0 | 0 | 0 | 0 | 0 | not needed |  | EA's networking library, for the online services |
| ThirdParty:expat | 257 | 0 | 257 | 0 | 0 | 0 | **undecided** |  |  |
| ThirdParty:TinyXML | 104 | 0 | 22 | 22 | 22 | 0 | replaced | DAOLib core | the game's XML files (materials, effects, physics) |
| ThirdParty:zlib | 50 | 0 | 10 | 10 | 10 | 0 | replaced | DAOLib core and Rust crates | compressed data in the game's formats |
| ThirdParty:SpeedTree | 2 | 0 | 0 | 0 | 0 | 0 | needed | #31 | trees and grass: the player's x86 speedtreert.dll called once per .spt by a baker, the meshes cached |

## Nothing to decide

8100 functions: Compiler:AtexitDtors 858, Compiler:DynamicInit 711, Compiler:EHFunclets 1134, Linker:ImportThunk 221, ThirdParty:AMDMultiGPU 5, ThirdParty:ATL 6, ThirdParty:CRT 947, ThirdParty:LogitechLCD 173, ThirdParty:NVAPI 8, ThirdParty:STL 4037.
