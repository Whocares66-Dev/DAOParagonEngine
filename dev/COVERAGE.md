# Coverage: the engine by subsystem, and Paragon's decision for each

Written by `python tools/coverage.py` from DAOAddressLibrary's data/subsystems.csv and data/addresses.csv, DAOLib's notes at its origin/master, and this repository's dev/coverage.csv (the decisions, kept by hand). See dev/BASELINE.md. Functions leave out the pieces of exception handling. Leads are placed only through the call graph, about 9 in 10 right. Read means the function's GOG address is cited in a DAOLib note, or the function is named in a reconciled final of the systematic reading (#351; the Reconciled column counts those, whether or not a note also cites them); cited, the address is cited in Paragon's code (a partial port or a passing mention counts); ported, cited and compared whole with the decompile by the port pipeline (dev/port_audits.csv). Each function's state is in dev/exe_ledger.csv. The script functions are counted on their own by `cargo run -p paragon-data --example coverage`.

Decisions: needed (not begun), partial, done, checked (against the game), replaced (by Paragon's or core's own means, the reason given), not needed (the reason given), deferred, undecided, to sort.

## The engine's own

| Subsystem | Functions | Leads | Named | Read | Reconciled | Cited | Ported | Decision | Where | Why |
|---|---:|---:|---:|---:|---:|---:|---:|---|---|---|
| Rendering | 3788 | 42 | 3788 | 3151 | 2990 | 713 | 353 | partial | render_path.rs, material.rs, shaders/, frame.rs, grade.rs; #25 #26 #32 | Bevy draws; the game's shader families are ported one by one for the vanilla path, Direct3D 9's plumbing is not needed |
| Game | 2314 | 91 | 2314 | 2113 | 1565 | 1631 | 1277 | partial | crates/core; #21 | the rules the scripts and the AI lean on: combat, effects, items, the party |
| GUI | 2079 | 17 | 2079 | 1796 | 1541 | 592 | 458 | deferred | #19 | the user: UI later; the game's GUI is Scaleform movies driven by these |
| Messaging | 1940 | 0 | 1940 | 193 | 151 | 43 | 12 | partial | crates/core (events, commands); #12 #13 | the engine's messages between its client and server halves are what the scripts' events and commands stand on; Paragon has one world, so only what the messages do is needed |
| Scripting | 1096 | 0 | 1096 | 856 | 102 | 824 | 728 | partial | crates/core; #11 #27 | the machine answers all 676 functions; the handlers are being read and checked group by group |
| Core | 1004 | 0 | 1004 | 536 | 398 | 222 | 106 | replaced | Rust and Bevy | threads, memory, strings and containers of the engine's own |
| Data | 968 | 0 | 968 | 77 | 42 | 38 | 7 | partial | DAOLib core | the game's formats, read by DAOLib's core, which Paragon links |
| Resources | 926 | 15 | 926 | 386 | 284 | 181 | 24 | replaced | DAOLib core's index | the archives and the override order, read by core |
| Physics | 740 | 2 | 740 | 168 | 67 | 82 | 27 | partial | ground.rs; native/physx_queries.cpp; #306; #21 (perception) | DAOLib reads the assets; CPU PhysX 5.9.1 supplies queries, BVHs and the default SDK capsule controller; DAO displacement wrapper and optional Rust comparison controller remain |
| World | 708 | 38 | 708 | 386 | 205 | 332 | 206 | partial | level.rs, area.rs, transition.rs; #18 | areas, rooms, objects and their transitions |
| Animation | 600 | 19 | 600 | 341 | 255 | 284 | 144 | partial | anim.rs, level.rs; #33 | clips by blend tree; draw and sheathe, clip events, faces and the overlay tree not yet |
| GameModes | 549 | 7 | 549 | 426 | 333 | 274 | 211 | partial | scripting.rs, dialogue.rs | explore, combat, conversation and cutscene modes as the scripts set them |
| AI | 438 | 9 | 438 | 353 | 176 | 282 | 224 | partial | crates/core; #21 | the AI is mostly scripts; what the engine adds is to read |
| Online | 420 | 17 | 420 | 206 | 195 | 35 | 9 | not needed |  | EA's online services (DLC store, accounts, telemetry); Paragon reads the player's installed content |
| Conversation | 391 | 20 | 391 | 390 | 374 | 291 | 212 | partial | dialogue.rs; #15 #29 | conversations played from the .dlg; line cuts and stage cameras not yet |
| Audio | 387 | 20 | 387 | 331 | 165 | 178 | 77 | partial | audio/; #30; DAOLib #191 #192 | the banks (.fsb) and projects (.fev) read by core, played in Rust: music, ambience, creature and effect sounds, voice, ducking, occlusion |
| App | 335 | 23 | 335 | 166 | 91 | 120 | 52 | replaced | Bevy's App | the application's loop, window and options |
| Network | 205 | 2 | 205 | 40 | 39 | 0 | 0 | undecided |  | not read: multiplayer remnants or the client/server link |
| Input | 199 | 19 | 199 | 161 | 87 | 121 | 65 | partial | camera.rs, walk.rs, interact.rs | clicks, the explore camera's keys and wheel |
| Camera | 137 | 5 | 137 | 95 | 16 | 121 | 92 | done | camera.rs | the explore camera as lib-agent-2 read it, matched in framing against the game |
| Save | 134 | 1 | 134 | 82 | 64 | 63 | 40 | partial | save/; #20 | vanilla's saves loaded (savegame.rs); Paragon's own saved and loaded (saving.rs, JSON) until a .das round trip loses nothing |
| unknown | 49 | 0 | 41 | 31 | 27 | 7 | 3 | to sort |  | placed by nothing without guessing (addr-lib-agent) |
| Tools | 35 | 0 | 35 | 2 | 1 | 4 | 2 | undecided |  | not read: debug and developer functions |
| Video | 34 | 0 | 34 | 10 | 3 | 11 | 4 | partial | ui/video.rs, native/video.cpp; #94 | the game's Bink movies decoded by FFmpeg (Bink only) and played: the start-up movies, the script command PlayMovie and a cut's movie track |
| Compiler | 2 | 0 | 1 | 1 | 1 | 0 | 0 | **undecided** |  |  |

## Libraries the game's data depends on

| Subsystem | Functions | Leads | Named | Read | Reconciled | Cited | Ported | Decision | Where | Why |
|---|---:|---:|---:|---:|---:|---:|---:|---|---|---|
| ThirdParty:Scaleform | 4650 | 0 | 229 | 81 | 53 | 17 | 0 | needed | #19 | the whole interface is Flash (AS2) movies: Ruffle with shims for the GFx extensions they call, or a native UI with the movies as reference |
| ThirdParty:Fesl | 1210 | 0 | 7 | 6 | 0 | 0 | 0 | not needed |  | EA's online service library, its servers gone; only the local DLC entitlement matters, and Paragon reads installed content |
| ThirdParty:PhysX | 1108 | 0 | 333 | 18 | 16 | 0 | 0 | partial | native/physx.cmake; native/physx_queries.cpp; #306 | the 2.8 runtime is replaced with pinned 64-bit CPU PhysX 5.9.1 queries, BVHs and SDK character controller; DAOLib retains asset decoding; gameplay dynamics are not simulated yet |
| ThirdParty:FaceFX | 605 | 0 | 34 | 15 | 9 | 4 | 0 | needed | #33 | lip-sync and faces from the game's .fxa/.fxe: a parser and Paragon's own curve evaluation, no open runtime |
| ThirdParty:libjpeg | 293 | 0 | 0 | 0 | 0 | 0 | 0 | replaced | DAOLib core and Rust crates | JPEG images in the game's data |
| ThirdParty:DirtySDK | 267 | 0 | 230 | 0 | 0 | 0 | 0 | not needed |  | EA's networking library, for the online services |
| ThirdParty:expat | 257 | 0 | 257 | 0 | 0 | 1 | 0 | **undecided** |  |  |
| ThirdParty:TinyXML | 104 | 0 | 22 | 22 | 22 | 9 | 0 | replaced | DAOLib core | the game's XML files (materials, effects, physics) |
| ThirdParty:zlib | 50 | 0 | 10 | 10 | 10 | 0 | 0 | replaced | DAOLib core and Rust crates | compressed data in the game's formats |
| ThirdParty:SpeedTree | 2 | 0 | 0 | 0 | 0 | 0 | 0 | replaced | paragon-formats::speedtree; #31 | trees, grass, and wind: generated natively in pure Rust from .spt/.wnd files in memory (no speedtreert.dll or pre-bake step) |

## Nothing to decide

6973 functions: Compiler:AtexitDtors 841, Compiler:DynamicInit 711, Compiler:EHFunclets 129, Linker:ImportThunk 221, ThirdParty:AMDMultiGPU 5, ThirdParty:ATL 6, ThirdParty:CRT 949, ThirdParty:LogitechLCD 173, ThirdParty:NVAPI 8, ThirdParty:STL 3930.
