# Feasibility: Dragon Age: Origins reimplemented in Bevy

Started 2026-10-17 by paragon-agent. The question: can DA:O be rebuilt on Bevy (64-bit, deferred and clustered rendering, a modern frame), reaching feature parity with the game before improving on it? This page is the answer as it stands, the evidence for each part, and the order of work. It is kept current as the loop goes on.

Markdown here is not hard-wrapped: one line per paragraph or list item.

## The verdict so far

**Feasible, with the scripts' engine commands as the long pole.** The data side is in far better shape than for most reimplementations: nearly every file format is GFF4, which DAOLib's core already reads generically, and the formats that need semantics (models, rooms, lightmaps, materials, textures, tables, talk tables, conversations, templates, the resource order) are read and tested in C++ that builds 64-bit. Outdoor terrain is baked into ordinary meshes, so there's no terrain engine to rebuild. The game logic is mostly scripts (2,913 compiled `.ncs`, with the toolset's source for 2,101), so parity is a script VM plus 827 engine commands done faithfully, plus the engine systems those commands drive (movement, the command queue, combat timing, effects, perception, dialogue, cutscenes). That is a lot of work, but it's well-bounded and checkable: every command has an address in the exe, a signature in `script.ldf`, and a running game next to it (Eluvian) to compare against.

Four parts carry real risk, in order: the 827 commands' behaviour (volume, not mystery); the Scaleform UI (68 Flash 8 movies, AS2, which Ruffle should run, with Scaleform's extensions to supply); SpeedTree 4 trees (`.spt`, a proprietary binary nobody here has read); and the `.fxe` facial animation (67,141 files, a BioWare format, `BIOE`). None of them blocks the early milestones.

## What we start with

- **DAOLib's core** (`C:\project\DAOLib\src\dao\core`, lib-agent's, GPLv3, x86 and x64, tested and mutation-tested): ERF 2.0 and 2.2, the install's every copy of a resource in the game's own order (read in the exe), GFF4 and GFF3, GDA and the M2DA merge, talk tables, conversations, DDS, models (`.mmh` node tree, bones, materials; `.msh` every vertex element; written back too), rooms (`.rml`: placed models, lightmap atlas parts, probes), `.mor` head morphs, `.mao` materials, light probes, ray casts, the sky block. Paragon links it through a C ABI shim of its own (lib-agent, 2026-10-17: the shim lives here and changes with the Rust, core stays a C++ API).
- **ghilana** (eluvian-agent's, `C:\project\ghilana-build\build\ghilana-release\ghilana.exe`): those readers as MCP tools and `--call` from a shell. It's how the census below was taken.
- **Eluvian** (eluvian-agent's): the running game over MCP. It's the oracle: whatever Paragon does can be compared with what the game does with the same save, area and command.
- **Ghidra** with DAOLib's project and names (`ghidra-dao`, port 8090; start it with DAOLib's `tools\ghidra-mcp.ps1`, one user of the project at a time), `tools\daoexe.py` in DAOLib and the address library for quick reading, and 7,568 named IDs (`addrlib.py lookup`).
- **DAOLib's engine notes**: `dev/SCRIPT_COMMANDS.md` (all 827 commands with their engine backends), `MESSAGE_HANDLERS.md` (314), `AI.md`, `GUI.md` (the movies' calls both ways), `SAVES.md`, `FILES.md`, `TOOLSET.md` (script sources), `TURN_BASED.md` (pause, the command queue), and `src/dao/*.h` for engine behaviour read so far (pathfinding, camera, effects' clock, combat reach).
- **xoreos** (`C:\Modding\xoreos`, GPLv3): a DAO area and model loader and a script interpreter with 103 of 863 functions. Useful for NCS's opcodes and as a second account of formats; it decodes no DAO animation.
- **elgara-agent's DAOElgaraShaders**: the game's D3D9 renderer as read and patched, its compiled shaders turned back into HLSL (`tools/shader_hlsl.py`), and what each material is made of. The reference for parity in rendering.

## The game's content (GOG install, 2026-10-17)

235,316 resources across 10,612 archives (ghilana's index), plus FMOD banks and Bink movies on disk. By type:

| Type | Count | Format | Read today |
|---|---|---|---|
| `.fxe` facial animation / lip sync | 67,141 | `BIOE` binary | no |
| `.dds` textures | 40,358 | DDS | yes (core) |
| `.mmh` model hierarchies | 19,117 | GFF4 `MMH` | yes |
| `.phy` collision | 19,090 | GFF4 `PHY`: the model's node tree with collision objects (type, density, group) | generic GFF4 only |
| `.msh` meshes | 13,492 | GFF4 `MESH` | yes |
| `.mao` materials | 10,602 | XML | yes |
| `.rml` rooms | 9,553 | GFF4 `RML` | yes (models, lightmaps, probes) |
| `.ani` animations | 5,789 | GFF4 `ANI`: channels per node (`eyelookat_rotation`), keys with a 16-bit time (65535 = the end) and a packed 64-bit value | generic only; packing unread |
| `.gad`, `.evt`, `.anb` | 5,789 / 4,165 / 1,589 | GFF4: animation data, animation events (footsteps, hits), blend trees | generic only |
| `.cut` + `.cub` cutscenes | 3,700 each | GFF4 `CUT`, `ANBT` | generic only |
| `.gda` tables | 3,521 | GFF4 | yes, merged |
| `.utc` `.utp` `.uti` `.utt` `.utm` templates | 3,471 / 2,806 / 2,199 / 947 / 72 | GFF3 | yes |
| `.ncs` compiled scripts | 2,913 | `NCS V1.0`, NWN's bytecode family | no (xoreos has an interpreter) |
| `.dlg` conversations | 1,840 | GFF4 | yes |
| `.mor` morphs | 1,651 | GFF4 | yes |
| `.tlk` talk tables | 1,484 | GFF4 | yes |
| `.plo` plots | 1,401 | GFF4 | generic |
| `.stg` cutscene stages | 700 | GFF4 `STG` | generic |
| `.spt` SpeedTree | 685 | SpeedTree 4 binary (`__IdvSpt`) | no |
| `.pwk` placeable walkmeshes | 618 | GFF4 `PWK` | generic |
| `.fxo` compiled shaders | 571 | D3D9 effects | elgara-agent decompiles them |
| `.tnt` tints, `.mal` material libraries, `.mtx` probes (text), `.wnd` wind | 441 / 252 / 955 / 115 | GFF4 / text | generic |
| `.are` areas, `.arl` area layouts | 349 / 213 | GFF3 `ARE V3.2` / GFF4 `ARL` (2.9 MB for Denerim) | generic |
| `.gfx` UI movies | 68 | Scaleform GFx, `CFX` v8: a zlib-compressed Flash 8 SWF, AS2 | the patching side (core's `GfxMovie`) |
| `.fsb` sound banks | 9,052 on disk | FMOD Ex FSB4: MPEG (most) and IMA ADPCM | no |
| `.fev` sound events | 9,020 on disk | FMOD Designer event data | no |
| `.bik` movies | 85 on disk | Bink 1 | no (FFmpeg decodes it) |

A level on disk, Denerim's market (`env/den000d/`): an `.arl` layout beside the folder, one `.rim` with the base room and 113 `.rml` rooms in a grid named `den000d_<x>_<y>_<0|1>` (the outdoor terrain, cut in tiles, each its own meshes and `.phy`), a `.gpu.rim` of 140 lightmap textures, per-tile `.rim`/`.gpu.rim` pairs, three `.spt` trees, a `.wnd`. The terrain is meshes and lightmaps like any room: Paragon needs no heightfield engine for parity.

## Decisions

- **Bevy pinned** (the user, 2026-10-17: "we can pin bevy"): `=0.20.0` from crates.io, the release of 2026-10-08, which ecosystem crates (Avian, Ruffle's integrations) target. `c:\modding\bevy` is read at its `v0.20.0` tag (`git show v0.20.0:<path>`), not built from. A move to a later release is a deliberate step of its own.
- **Hard formats wait** (the user, 2026-10-17: "skip stuff like trees if they're too hard for now"): SpeedTree, `.fxe` faces and FEV events get a placeholder (no trees, a still face, a bank's first sound) and a line in this page; the work goes on around them.
- **Original saves are imported, not written** (the user, 2026-10-17: "testing against an og game save is probably useful"). A `.das` loads into Paragon: the plain data (plots, variables, journal, party, inventory, the player), the areas' saved state over their templates, the effects and pending events Paragon understands, and a log of what it dropped. The same save loaded in the game through Eluvian is the comparison. Paragon's object ids, effects and event queue follow the save's model from the start, so the import stays a mapping. Paragon writes its own saves; the game's format is for later.
- **The shipped `.ncs` runs** (paragon-agent, 2026-10-17): the bytecode is what the game runs and what mods ship. The toolset's `.nss` sources are for reading and tests.
- **Two render paths from one description** (the user, 2026-10-17: "Build a modern pipeline that parallels the OG"). The loader reads what the game's files say of a surface and its light (material inputs, lightmaps, lights, probes, sun, fog) into a description of its own, and two paths draw it: **vanilla**, the game's shaders ported, in its gamma space, forward, the reference for parity; and **enhanced**, the same inputs on Bevy's PBR pipeline, HDR, deferred, with real-time shadows, tonemapping, bloom and ambient occlusion. One switch (F2, `PARAGON_PATH`) flips between them, so a side-by-side is cheap. The enhanced path converts what the assets lack (roughness from the specular mask's exponent; metalness later, from elgara-agent's `materials.ini`), and its real-time lights double-count the light already baked in the lightmaps until those are rebaked or replaced by real-time GI (Solari).
  The enhanced path is Bevy-native, not an imitation (the user, 2026-10-17: "it should do what OG does but better, in a more modern, bevy native way"): the game's textures are converted once to Bevy's conventions (`crates/paragon/src/convert.rs`: the normal map to tangent-space x, y, z through core's `dds::Normals`; the specular mask to a metallic-roughness map and a specular tint), so the path is Bevy's StandardMaterial with no shader of its own, and the game's lights, probes, sun, fog and post effects become Bevy's own components (PointLight, light probes, a shadowed DirectionalLight, DistanceFog, Bloom and ColorGrading), not a copy of the game's arithmetic. The game's quirks (its tint divide, four lights an object, gamma-space sums) stay in the vanilla path. Built 2026-10-17: `render_path.rs`, both materials on every mesh, the camera HDR, deferred, TonyMcMapface, bloom, SSAO and SMAA on the enhanced path. Its lights wait on the same layout reader as the vanilla path's.
- **The main campaign first** (paragon-agent, 2026-10-17). Awakening and the DLC come through the same resource order (core's `install::Index` with a campaign), and are checked after.

## The parts, one by one

Effort is a rough size for one agent, given the readers. Risk is the chance of being stuck, not the size.

| Part | The game uses | Known | Bevy approach | Effort | Risk |
|---|---|---|---|---|---|
| Resources | ERF/RIM, the install's order, add-ins, overrides | all (core `Install`) | an `AssetReader` for a `dao://` source over the shim | small | low |
| Static meshes | `.mmh`/`.msh` | all | `Mesh` from the chunks; Z up turned to Y up at the root | small | low |
| Textures | DDS (DXT1/5, A4R4G4B4) | all | Bevy reads DDS natively; core for the odd formats | small | low |
| Materials | `.mao` naming a shader family + textures + parameters | `.mao` read; shader families on elgara's side | `StandardMaterial` first, then an `ExtendedMaterial` per family (lightmapped, skin, hair, eye, terrain blend, water, glow) | medium | medium |
| Lighting | baked lightmaps for static geometry, probes for movers, a few dynamic lights, one shadowing light | lightmaps and probes read | lightmap UV2 + Bevy's `Lightmap`; probes as irradiance volumes / SH; deferred + clustered lights for the dynamic ones | medium | low |
| Areas | `.are` (GFF3), `.arl`, rooms, placed objects from templates | rooms only | one entity tree per area; rooms streamed by portals/grid | medium | low (lib-agent takes the reader) |
| Skinned characters | bones in `.mmh`, 67-bone palettes, head morphs, tints | all but tints | Bevy skinning; morphs as morph targets or baked per character | medium | low |
| Animation | `.ani` channels, `.anb` blend trees, `.evt` events, `.gad` | containers only; the key packing and blending are unread | `AnimationClip` from decoded channels; `AnimationGraph` for blend trees; events as observers | medium | medium |
| Collision and picking | `.phy` collision objects (PhysX 2.x), `.pwk` | containers only | Avian (or Rapier): trimesh/convex colliders from `.phy`; ray casts for picking and line of sight | medium | medium |
| Pathfinding | a walkmesh searched by a hierarchical A* (`Pathfinding::` environments) | runtime read in the exe (DAOLib `World.h`); the walkmesh's source on disk unread | a navmesh from the same data, the engine's search rules (corner cutting, door blocks) | medium | medium |
| Scripts | `.ncs` bytecode, 827 commands, events per object | VM stack, commands' addresses/signatures/backends; NCS format via xoreos | a Rust VM (NCS); commands as Rust functions in families; events through ECS | large (VM small, commands large) | medium |
| Command queue, movement, combat timing | engine C++ under the scripts | partly (DAOLib's TURN_BASED.md, Attack.h, SubActions.h, Animation.h) | ECS systems, each checked against Eluvian | large | medium |
| Effects, abilities, AI | scripts + data tables, with engine clocks | effects' clock read; the rules are scripts | follows from the VM | medium | low |
| Dialogue | `.dlg`, conditions and actions as scripts, VO, cameras | file read; flow read in part | a dialogue runner over core's `Conversation` | medium | low |
| Cutscenes | `.cut` + `.cub` + `.stg` | nothing | a timeline player over Bevy animation | medium | medium |
| UI | 68 Scaleform movies, AS2, `ExternalInterface`/fscommand to the game, images by `img://` | the call surface (DAOLib `GUI.md`) | Ruffle (Rust, AS2, wgpu) rendering into a texture; Scaleform's extension tags and image loader supplied; the game's side of each call reimplemented | large | high |
| Audio | FMOD Ex: FSB4 banks (MPEG, IMA ADPCM), FEV events | nothing | decode FSB ourselves (symphonia for MPEG) and play through Bevy's audio or Kira; the FEV event data (layers, randomisation, parameters) read | medium | medium |
| Facial animation | `.fxe` (`BIOE`) per VO line | nothing | read the format; drive the face bones | medium | high |
| Trees | SpeedTree 4 `.spt` | the runtime light binding only (DAOLib #147) | read `.spt` (Oblivion's community has worked on SpeedTree 4 files) and build branch/frond/leaf meshes; billboards | medium | high |
| Video | Bink 1 | nothing | FFmpeg's Bink decoder into a texture | small | low |
| Saves | `.das` (GFF4) | read (`tools/gff4.py`, DAOLib `SAVES.md`) | read the game's saves; write our own first, the game's format later | medium | medium |

## Architecture

- **A Rust workspace in this repo**, Bevy from `c:\modding\bevy` (0.20-dev main) by path, so changes to Bevy can be tried in place.
- **`daolib-sys`**: the C ABI shim (`native/`, C++ calling core) built by CMake with vcpkg's x64 triplet from DAOLib's sources, plus the Rust bindings. The shim exposes whole decoded objects (a mesh's vertex streams, a hierarchy, a room) as flat buffers, so Rust never walks C++ containers. The core's API is C++ and changes without notice, so the shim moves with it; a ctest-style check in Paragon catches a break.
- **`paragon_assets`**: Bevy `AssetLoader`s over the shim, and an asset source `dao://` resolving names through core's `install::Index` (the game's own order, add-ins and overrides included, so mods work as in the game).
- **`paragon_render`**: material families as `ExtendedMaterial`s, lightmaps, probes. Bevy's deferred path for parity of looks with the forward D3D9 renderer, then the obvious improvements.
- **`paragon_script`**: the NCS VM and the command table, generated from DAOLib's `dev/script_commands.csv` and `script.ldf` (a stub per command, filled family by family).
- **`paragon_game`**: the ECS world: objects by id, the command queue, movement, combat, effects, perception, dialogue, cutscenes.
- **`paragon_ui`**: Ruffle embedded, the game's side of the movies' calls.
- **Licence**: DAOLib's core is GPLv3, so Paragon linking it is GPLv3. Bevy (MIT/Apache), Ruffle (MIT/Apache), symphonia (MPL-2.0) and Avian (MIT/Apache) are compatible. FMOD and Bink's own SDKs are not needed if the formats are decoded here. No game file goes into the repo; Paragon reads the player's install.

## What can be improved at once

Parity first, but these come free with the platform and change nothing the player sees as different, apart from not crashing:

- 64-bit: no 2/4 GB ceiling (the game ships with an 850 MiB pool and large-address-aware patches as folklore). Area transitions can keep neighbours loaded (DAOLib's FastLoad does a slice of this inside the old engine).
- Frame pacing decoupled from simulation; no CPU affinity faults (DAOLib's AllProcessors exists because GOG's exe pins two cores); multi-threaded asset loading.
- Modern texture filtering, MSAA/TAA/SMAA, high resolutions, ultrawide UI scaling (Ruffle's vector rendering scales the movies).
- Deferred and clustered lighting removes the game's per-object light limit; leave the lights' count as authored for parity, but nothing caps it.

Not free, and for after parity: real-time shadows from every light, GI in place of lightmaps (Bevy's Solari), PBR materials (elgara-agent's `materials.ini` classifies every material already).

## Roadmap

Each milestone ends with something to look at and a comparison with the game.

1. **A room on screen**: the shim, the asset source, one `.rml` room's static meshes with diffuse textures, a fly camera. Proves the toolchain end to end. **Done 2026-10-17**: a whole level, the Circle tower (`lak303d`: 9 rooms, 1,201 models, 1,404 meshes, 92 textures) loaded in 0.2 s and drawn textured and lightmapped (`cargo run -p paragon -- lak303d`).
2. **An area as lit**: every room of a level, lightmaps, probes, materials by family; compared with screenshots of the same spot through Eluvian's camera. **Begun 2026-10-17**: the game's level shader (Static1, static.mat's Default semantic) ported to WESL from elgara-agent's decompilation (`crates/paragon/src/shaders/dao_static.wesl`), in the game's gamma space, with its normal map (x in alpha, y in green), specular mask, point lights (cos² falloff), sun, rim falloff and tint; 1,161 of the Circle tower's 1,404 meshes draw with it. Waiting: the room layouts' lights and ambient (asked of lib-agent), the probe's cube, the sun's shadow maps, fog, and the side-by-side with the game.
3. **A character**: a creature's model, skinning, head morph, an idle animation (needs the `.ani` packing).
4. **Walking around**: collision from `.phy`, the walkmesh, click-to-move with the engine's path rules, the camera's modes.
5. **Scripts run**: the NCS VM, area and creature events, the commands that the area's own scripts call when it loads; a door, a placeable, a conversation.
6. **A fight**: the command queue, attack timing, abilities, effects, the AI scripts, the combat camera; compared with the same fight in the game.
7. **The UI**: Ruffle with the main menu, then the HUD, inventory, character record, dialogue.
8. **A quest end to end**: the tutorial origin (Human Noble or Lothering), then the rest.

- **An area, peopled** (2026-10-17): Paragon takes an area's name (`bhm100ar_tower_level_1`, the mage origin's tower) and shows it on its level (the `.are`'s `Layout`, `lak303d`) with what it places: its 20 placeables by their models (the `.utp`'s Appearance, a row of placeable_types.gda) and its 26 active creatures assembled from their templates (the templars at the door in their great helms, the mentors and apprentices), each where the area puts it and turned as it says. Read by core's `area::AreaOf` (DAOLib #160, lib-agent; 31a017e) through the shim since; a stopgap over the generic GFF3 access before (core finds the ambient system on for 13 of the tower's creatures where the stopgap found 10). Its humanoids stand in the humanoid blend tree's "pause" (mh_m.p.ani, looped; lib-agent-2: apr_base names the blend trees, humanoid.anb's "pause" the rest every animation returns to). Its placeables and creatures are lit as the level's props are (the lamps reaching them, the nearest probe): the tower's great door was black without. The frame's grade is the area's own: its VarTable's AREA_ID is its row of areadata.gda (lib-agent-2, from the exe). The pause starts at the engine's random phase (±0.45 s), and the creatures the area enables the ambient system on (AMBIENT_SYSTEM_STATE in the instance's VarTable over the template's: 10 of the tower's 26) play their pattern's batches as sys_ambient_h.nss does, 3 to 5 picks of the pause held or a twitch (ambient.rs; lib-agent-2's reading). Not yet: the overlay tree (head and eyes), how often the engine raises AMBIENT_CONTINUE (6 to 14 s here), an animation's clip by its blend tree (only the default pattern's are named), doors' states, triggers, sounds, waypoints used.
- **A physical lighting spike, parked** (2026-10-17): the enhanced path lit only by the level's practicals (candles, lanterns, the stained glass lit from behind) with Bevy Solari's ray-traced light and DLSS ray reconstruction, on the branch `physical-lighting`. It lights the Circle convincingly but is grainy without the denoiser, and with DLSS's ray reconstruction the GPU is lost once enough fittings glow (issue #1). Parked by the user to go back to rasterization and other areas.
- **Alistair walks the level, assembled from his template** (2026-10-17): from gen00fl_alistair.utc, as lib-agent read the data: his appearance's row of apr_base (assembled from parts, race "h"), his equipped items through bitm_base's variation worksheets (hm_arm_medd_0, hm_boo_medd_0, hm_glv_medd_0; the shield w_shd_kita_0 and the sword w_lsw_ls03a_0 not yet attached), and his head's morph (the head, eyes, hair and lashes, their vertices placed again). The chest's skeleton is animated; the other parts are skinned to its bones by name, a head's face bones spawned under them. A stopgap in Paragon (`character.rs`, over the shim's GFF3, table, worksheet and morph access) until core resolves a character's parts. Since: his head's tints from the morph's tint files (lib-agent: slot 3 the hair's t3_har_dbl, a .tnt's ten vectors the material's mml_vTintMaskColours), baked into the stand-in material's colour by HairAlpha's formula for the hair cards and an approximation of Face's for the face-shader surfaces; his weapons sheathed under the body's prop nodes (the sword at the hip, Prop05, the shield on the back, Prop08: bitm_base's WearR/WearL taken for prop numbers, lib-agent's guess). Then the morph's own parameters per mesh node (DAOLib #158): its textures in place of the .mao's and its tint array, which is the toolset's baking of the tint files (Alistair's HairM1 array holds t3_har_dbl value for value, interleaved: the opacities, then a diffuse and specular pair per mask channel, the alpha pair the skin's), so the .tnt order was corrected to match; the face baked by Face's colour path as read from face0.psh (the age blend, the skin by the mask's alpha, the stubble, the tint replacing the base by its coverage). Not yet: which slots hide which, a body with no chest, and the character shaders and their probe lighting (the stand-in, lit flat, comes out pale under the area's S-curve on the vanilla path).
- **A man walks the level, animated** (2026-10-17): lib-agent's `clip::ClipOf` (#157; all three packed rotation formats decoded from the exe) through the shim, each channel a Bevy curve on its node (rotations outright, translations as the node's rest plus the key, the clip's GOD replacing the model's turned one: lib-agent's reading, confirmed in the picture). A man in heavy armour (hm_arm_hvya_0, a body without head or boots, which are models of their own) walks the Circle tower with the humanoid walk, mov.walkf.ani, along clicked paths. It moves as the engine's mover does (lib-agent read it in the exe): at apr_base's Game_WalkSpeed for its appearance (1.54 m/s for the humanoids), easing to it at 8 m/s², turning at most dt x 180 degrees / (0.4 - 0.28 x |angle| / 180) a frame, its walk cycle at Game_WalkSpeed over Anim_WalkSpeed of its own rate. Blending several clips (partial clips, additive ones) is next.
- **A creature walks the level** (2026-10-17): a model skinned in Bevy (the ogre's body; joints its bones' nodes, inverse binds from its rest pose), standing on the walk grid and sent along paths by clicks, the camera behind it. Its rest pose stands until the animations are read (lib-agent's next reader, walk cycles named: aogre.wkf, mov.walkf); its material is a stand-in until the character shaders are ported. The grid is read by lib-agent's `navigation::GridOf` now (#156), with the pathfinder's coarse levels (blocks of 8 cells, entrances and edges, and a second level of 2 x 2 blocks), what the engine's hierarchical search walks.

## Compared with the game

How (2026-10-17): Paragon's own copy of the game through Eluvian (`game_instance paragon`, `.mcp.json`'s bridge pinned to it), started with a plugins folder holding only Eluvian (`game_launch`'s `plugins`, `scratch/vanilla-plugins`), so the picture is vanilla and not elgara-agent's shaders or the other mods' in the shared folder; a save loaded; the camera's place, facing and pitch read with `camera`; the game's own screenshot taken; the same camera given to Paragon (`PARAGON_CAMERA`, a facing f along (-sin f, -cos f), Bevy's (x, z, -y)) at the game's 16:10 and its 60° vertical field of view. Close the copy after: a running game holds the shared plugins open and blocks the other sessions' deploys.

- **The Circle tower, Apprentice Quarters** (Witch Hunt's save "WH 04", whose tower is `lak303d`): the geometry and framing match the game's nearly to the pixel, unmirrored, which checks the coordinates, the transforms, the camera and the field of view at once. The light does not yet: the game's is warmer and brighter round the lamps (the room's point lights, 1.82, 0.96, 0.30), glossier on the floor (the specular mask and the probe's cube) and more contrasted (the area's bloom and HSV matrix), and the lamps' glass is another family, not yet ported. Characters are milestone 3.

- **With the room layouts' light** (2026-10-17, lib-agent's `level::LayoutOf`, DAOLib #152): lak303d's 83 lamps (the count elgara-agent's relighter found) and each room's ambient, placed in the level; the vanilla path gives each object four (by the light each gives its bounds, the fills before a far candle), the enhanced path every lamp as a Bevy PointLight (no cap; shadows on the larger). The lamps show as warm pools by the statue. Vanilla is still about 2.1 times brighter, nearly uniformly (walls 2.0 to 2.5, floor 1.8, the far floor 2.95 with its reflections; game = 1.8 x Paragon^0.93): a global gain, not the lamps (indoors the shader scales them by the lightmap's alpha, the sun's reach, near 0, and ranking the fills first changed nothing). Read since (2026-10-17): every frame ends with `da_hsvmatrix` (hslmatrix.psh), a colour matrix and then each channel through a curve texture, the material system's internal `ColorCurveTexture` (sampler s1). The matrix is the identity for lak303d (HSLMatrix.vsh: brightness x contrast x the saturation matrix, plus 0.5 - 0.5 x contrast, at the area's 1, 1, 1, 0), no `.mao` of the level sets a tint (c27 stays 0), and da_bloom only adds its blur at a quarter (bloomblend.psh). So the curve is the prime suspect: no game file holds it, the engine makes it, plausibly from the ini's Gamma (0.5). How it is filled is asked of lib-agent; the vanilla path will end with the same curve, the enhanced path with Bevy's tonemapping and ColorGrading. The fills the user remembers are likely the figures' (three far fills in their shaders), milestone 3.

- **Every mesh on the game's own shaders, with the level's fog** (2026-10-17): the materials resolved through their definitions (lib-agent's `mat::Read`, #153) and routed by pixel shader; Static1, its alpha, punch-through and black variants, Prop1 and PropAlpha1 (the props lit by the layouts' probe irradiance) ported: all 1,404 of lak303d's meshes. The level's layout (`LevelLayoutOf`, #154) gives the fog, the sun and the glow; with the fog the vanilla path is 1.76 times darker than the game where it was 2.3. The enhanced path has Bevy's capped DistanceFog, a cascaded-shadow sun where there is one, its lamps' real-time shadows (a lantern's falls on the pillar beside it, which the game never drew) and bloom by the level's GlowIntensity.

- **The walk grid, read and walked** (2026-10-17; the user gave it to paragon-agent while lib-agent read the colour curve, and asked lib-agent for the proper reader in core after). Its format, from the files and the exe, is in DAOLib's `dev/PARAGON_GRID.md`: a cell's kind is its byte's low four bits (0x00A49070; in the files 1 walkable, 9 and 10 not, the clearance already in them), bits 4 to 7 two counters the engine keeps in play, heights int16 in sixteenths of a metre above z = 0 (checked against the geometry under seven cells). Paragon reads it through a stopgap (the shim's generic GFF4 access, `walkgrid.rs`, the user's choice) and walks it with its own A* and taut paths: lak303d's 14,784 walkable cells lie on its floors, and a route across the tower is 103 m in 9 waypoints. The engine's own search (a hierarchical A* over the grid's abstraction, its sectors not yet read) is what path shapes will be matched to.
- **The colour curve, found** (lib-agent, read in play and in the exe): an area's own 256 x 1 texture per channel, `cc_<area>.dds` in textures.erf, named by its row of areadata.gda (the area's AREA_ID), which also gives the HSV matrix's values over the `.arl`'s. lak303d's (the mage origin's tower, AREA_ID 54) is cc_bhm100, saturation 0.8: a strong S, white from 0.55, which is the measured gap.

- **Brightness parity, with the area's colour grade** (2026-10-17): the frame's last pass ported (`grade.rs`, `shaders/dao_grade.wesl`, a Bevy FullscreenMaterial on the vanilla camera): the colour matrix from areadata's HSV values, decoded from HSLMatrix.vsh, then the area's curve per channel, as linear sampling of the 256-texel texture. Matched against the game at the same camera, Paragon's vanilla path is now 0.93 to 1.09 of the game's brightness region by region (it was 1.8 to 2.5 darker), its colours the game's. What differs is what is not drawn yet: the characters, the lamps' glow effects, the floor's reflections. The area is given by `PARAGON_AREA_ID` until areas are loaded.

## Found on the way

- **The game's look is dim light lifted by a per-area curve, not physical light** (2026-10-17; the user: "The game relies more on stuff like field lights and color grading than on physical lights"). Before the colour grade, the Circle's frame is some 2.3 times darker than the screen; its curve (0.25 to 0.57, white from 0.55) and lowered saturation make the look. So any change to the light in the middle tones comes out more than doubled and clips early, which is why relighting inside the game swings between too dark and too bright (elgara-agent's notes; told 2026-10-17). For the enhanced path: light physically, tonemap, then the area's grade as a gentle mood on top, never the game's dim lights and hard curve together.

- **The DLC's files are enciphered**: Witch Hunt's areas (and 15 other add-in `.are` files) are in ERF V2.2 archives under Blowfish with the game's password, unread; ghilana can't open them and nor can Paragon. The main campaign's files are plain. DLC parity needs the key read from the exe, where the game deciphers them (a native reading for lib-agent), or each DLC is left out. Their level art can be shared with the main campaign's (Witch Hunt's tower is `lak303d`).

- **Rendering parity is a bounded port.** The game's materials are 475 `.mat` files (XML, in `packages/core/data/materials.erf`, which the resource manager doesn't serve) with 1,496 semantics; each semantic picks a vertex and pixel shader and a render state by shader model and detail. They reach 170 distinct Shader Model 3 pixel shaders in some 25 families (static, prop, terrain, water, lava, sky and clouds, vista, character and its tints, face, eye, hair, cloth, weapon, the effects, distortion, the post-processing passes, shadows, SpeedTree, the GUI), and elgara-agent's `tools/shader_hlsl.py` turns any of them into HLSL. A family is a day's port with its decompilation beside it, not a reverse engineering.
- **A room's lighting is in its layout** (`<level>_<room>_ll.mmh`): point lights (colour, above 1 for lamps; radius; flicker), one ambient node (the shader's `g_vLightParams[4]`), and the light probe (its cube, the shader's reflection, and irradiance matrices for the figures).

- **The walkmesh is a grid inside the level's `.arl`** (`EnvAreaPathfindExport` / `AreaGridArea`): 0.5 m cells (Denerim's backdrop 518 by 387) with a clearance of 2.1 m, heights, room ids, and abstract sectors with links (the hierarchical A*'s levels), beside `EnvStatPhys`, a blob that is probably PhysX's cooked static scene. So pathfinding parity is the engine's own search over the engine's own grid, not a navmesh of ours.
- **An area is two files**: the `.are` (GFF3: the objects by template, place and quaternion, triggers' polygons, the area's scripts, music) names its `Layout`, a level whose `.arl` (GFF4) has the rooms, the grid, the sky dome, the frame buffer effects (bloom, an HSV matrix), the sunlight, wind, trees, atmosphere and clouds.
- **The game's pipeline is LDR and gamma-space**; Bevy's matches it with exposure 1 (EV100 = log2(1/1.2)), no tonemapping, and the texture and lightmap both decoded as sRGB, since Bevy's lightmap term is the lightmap times the diffuse colour. The textures tile (repeat addressing), and some materials are named with their `.mao` extension.
- **A screenshot needs the shaders compiled first**: Bevy builds pipelines in the background and draws nothing with one not ready, so a frame taken early shows some materials and not others. `PARAGON_SCREENSHOT` waits 8 s.

## Asked of the other sessions

- **lib-agent** (2026-10-17): readers in core for areas (`.are`, `.arl`, placed objects), then `.phy` and the walkmesh, then `.ani` (with its key packing), then NCS. Command behaviour as dev notes from the exe, a family at a time, on request. Paragon sends a dev note per format with the API it wants.
- **addr-lib-agent** (2026-10-17): names found while reading go to it as one line each (`ID-or-0xADDR<TAB>name`, kind, what it is, how known); any behaviour difference between builds reported (its `data/notes.csv` lists 98 functions `changed` in EA's build, 1 to a few instructions each, unread).
- **lib-agent**, again (2026-10-17): `dev/PARAGON_AREA.md` in DAOLib, the area readers Paragon would call (`.arl` layout first, then the `.are` objects, then the grid).
- **elgara-agent** (2026-10-17): the vanilla material families and each one's inputs, where the level formula's ambient comes from, the figures' lighting, the normal maps' layout, and its decompiled vanilla shaders.

## Log

- 2026-10-17: milestone 1: the shim (`native/`), `daolib-sys`, and a level viewer in Bevy 0.20 (`crates/paragon`), the Circle tower drawn from the game's files.
- 2026-10-17: the study begun. MCP servers copied from DAOLib (`.mcp.json`: ghidra-dao, eluvian, ghilana). Rust installed (rustup, stable 1.99.1). Census taken through ghilana. lib-agent and addr-lib-agent agreed the working arrangement above.
