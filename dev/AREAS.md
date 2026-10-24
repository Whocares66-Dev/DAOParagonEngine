# Areas: every campaign area loaded once (an outline sweep, 2026-10-23)

The user's direction: "get the rough outline first before filling in the details". Each of the single-player campaign's 237 areas (every `.are` the campaign source has, by ghilana's `resources`, test and cutscene areas included; no add-in's or other campaign's) was loaded once in Paragon on its own, `paragon <area>` with the remote control, and looked at. This is Paragon's own state, not a comparison with the game. Branch areas-sweep, from master e4305e2.

## How it was taken

- One process per area: `paragon.exe <area>` with PARAGON_PROFILE=1, PARAGON_GUI=off (Paragon's stand-in HUD and conversation text, not the game's movies), PARAGON_REMOTE, the add-ins' local dump, saves to a scratch folder; at AboveNormal, never more than one of the sweep's at a time and none while two Paragons ran on the machine.
- A direct entry is a new game: nearly every area's module start plays `game_intro` (213 of 237) and then opens character creation (GEN_START_CHARGEN). The sweep skipped the movie and the cutscene through the remote (`paragon/movie`, `paragon/cutscene` with skip), so the hero in every picture is the level's stand-in hero (no head, no character made yet) and character creation stands open behind PARAGON_GUI=off. An area's own entry cut was skipped the same way; a conversation that stayed open (42 areas) holds its camera, so both pictures show the conversation.
- Two pictures per area once the slow frames stopped: an overview from above the box of the area's creatures (from the south, looking at its middle), and a close one 5 m behind and 3 m above the player object. The overview of an interior shows the rooms from outside with the void about them black; far views wash into the area's fog. The pictures are in the worktree's ignored `scratch/areas/shots/` (`<area>.png`, `<area>_close.png`), the logs in `scratch/areas/logs/`, contact sheets in `scratch/areas/sheets/`, the sweep's scripts beside them (`sweep.py`, `analyze.py`, `mktable.py`, `sheet.py`).
- Times are rough: the machine was shared with other sessions' builds and games. "ready" is the load screen's "the area is ready after"; "first frame" is PARAGON_PROFILE's "first frame begins ... after the index began". Median ready 2.7 s (1.2 to 9.7), median first frame 3.6 s (at most 9.1).
- "warnings" counts WARN and ERROR lines. Every area has one, Bevy's Tonemapping::None with DebandDither, so 1 is clean.

## Counts

- 237 areas; all 237 built their level and drew their first frame; 234 ran to their pictures and quit on request.
- 2 crashed (exit 1): bdc110ar_berahts_shop, orz240ar_gangsters_shop. 1 stalled: den510ar_arl_estate (frames of 2 to 4 s, the remote timed out, no picture; it quit on request). All three right after character creation opened.
- No panic in any area.
- 811 warning lines in all, 237 of them the Tonemapping one.

## Failures by cause, most areas first

Each is a line to file as an issue (none filed by the sweep).

1. Character creation opened over a direct area entry crashes or stalls the renderer: 3 of the 213 areas that opened it (bdc110ar_berahts_shop and orz240ar_gangsters_shop crash, den510ar_arl_estate stalls). wgpu validation in the main opaque pass, MultiDrawIndirectCount: "The BindGroupLayout with 'mesh_layout' label of current set BindGroup with 'model_only_mesh_bind_group' label at index 2 is not compatible with the corresponding BindGroupLayout with 'skinned_mesh_layout' label of RenderPipeline with 'opaque_mesh_pipeline' label". A skinned mesh (the chargen paperdoll's, by the timing) drawn in a batch whose bind group was made for an unskinned one. Intermittent: the same path ran in 210 other areas without it.
2. Vista.mat (Vista3.psh) drawn with the stand-in StandardMaterial: 47 areas (173 material objects), the distant scenery of most exteriors (Redcliffe, Denerim, Orzammar, the random encounters).
3. FaceFX actors not read ("not a FaceFX actor"): Human.fxa in 33 areas, werewolf.fxa 11, qunarimale.fxa 7, succubus.fxa 6, sylvan.fxa 4; 54 areas in all. human.fxa is in the install (core data/face.erf, 48,586 bytes), so it is a reader gap (DAOLib core's FaceFX reader, or the name's case), not missing data: those creatures' lip-sync and face animation are lost.
4. Terrain textures absent from the install, drawn as default_missing: ter_dirtrock_{d,n,s,h}.dds in 43 areas (most exteriors with terrain: Denerim, Lothering, Ostagar, the camp, Highever), ter_rock01_* in 2 (cir210ar_tower_level_2, den511ar_arl_dungeon). ghilana finds no ter_dirt* in any source, so the game cannot have them either: find which material names them (a terrain palette's unused layer, probably) and what the game draws for a missing texture there; likely no visible gap if the layer's weight is zero.
5. Denerim's area scripts lose their events: `denar_core` hands events to `zz_denar_core.nsc`, which is not in the install; Paragon's HandleEvent fails "no script zz_denar_core.nsc" and the whole event script aborts (events 8, 38, 39, 40 and more), in 41 Denerim areas. Read what the exe's HandleEvent does with a missing script (most likely a silent return, the caller going on) and match it; until then each Denerim area's enter and other events stop at that call.
6. Level `_ll` models absent: 31 areas name `<level>_<n>_ll.mmh` models no source has (orz, lak, hrt, brc, ost and den501d levels), while 2,581 other `_ll.mmh` exist. Probably stale references the game skips too; check one in the game and then quiet the warning.
7. An empty model name (".mmh") asked for in 26 areas (Denerim's exteriors and alleys, the alienages, Redcliffe's castle and village, the cli* areas): something placed with no model, read as a model named "". Find the placeable or prop and skip it as the game does.
8. Ambience events missing from the banks: generic_ambience/ext_air_tones_wind/amb_ext_airtone*_lp in 17 random-encounter areas (ran*), generic_ambience_day/exterior_day/b/amb_ext_bdayair_lp in 2 (bec200ar_estate_ext, den500ar_arl_exterior): an event name the loaded sound banks do not have, or a bank not loaded.
9. Weapons without their prop ("w_shd_lrda_0: the body has no prop3" and the like: shields w_shd_*, w_axe_dsaxa, w_gax_dsgaa, w_lsw_ls*): 14 areas. A weapon or shield whose attachment prop the body lacks: carried items not hung where they belong.
10. Cloth.mat (Cloth1.psh) on level meshes drawn with the stand-in: 13 areas.
11. A line cut's stage not in the area ("line cut: no stage 3p_1_perth in the area"; otto, kylon, ser_landry, den410st_anora, pre211st_morrigan): 6 areas. The line falls back to the default camera.
12. The hero's surroundings drawn black (the hero alone in the dark): bdn100ar_nobles_quarter and orz300ar_nobles_quarter (the same level), den410ar_eamon_estate_2, den100ar_brothel, arl210ar_castle_dungeon, arl220ar_castle_main_floor: 6 areas. The player object stands where no room is shown (the room visibility hiding the rooms about it, or a start outside the level); look at the start position and rooms.rs's seen state.
13. Overviews washed out to the fog colour (pale blue or white): arl210ar_castle_dungeon, arl220ar_castle_main_floor, arl230ar_castle_upstairs, cli310ar_redcliffe_castle_2, bhn200ar_castle_after_siege, zz_hnoble_night_cutscene, the Brecilian forest's two areas (dense mist close up too in ntb210ar_brecilian_forestne). Only from far off, where the game's camera never is, so likely its fog; compare one with the game before filing.
14. DistortionGeom.psh on level meshes drawn with the stand-in: 4 areas. Lava0Volume.psh with the stand-in: 1 area.
15. Material objects absent from the install, drawn as default_miss01: prp_banneryellow_01.mao in 3 areas (cli210ar_fort_second_floor, den211ar_arl_eamon_estate_1, den410ar_eamon_estate_2), fvi_brickwall2.mao in arl190ar_windmill (fvi_brickwall.mao exists). The game's own gap; checked against the game before anything is done.
16. Single cases: the hero drawn flat red in ran130ar_plains_undead; a soldier's face black inside his helmet in den911ar_narrow_1; cli220cr_archdemon's script calls a function with the wrong number of arguments (cli220ar_fort_roof_1, a VM gap); a despawn of an entity already gone (bhn200ar_castle_after_siege, after its night-falls cut); BeginConversation of a creature with no dialog (bdc120ar_berahts_hideout, den240ar_goldanas_house); "autosave refused, a save is under way" in orz550ar_dead_trenches and game_intro_dead_trenches; arl101ar_redcliffe_night's first run lost its picture ("sending on a closed channel"), the second took it.
17. Not failures: the test areas without collision (zz_test_area, zz_head_morphs_test, zz_orz560ar_shale_taig, the last a black frame), cli420ar_city_gates_cutscn without a walk grid (a cutscene level), random-encounter close pictures looking past the terrain's edge into a grey void (the camera outside the map), and the headless stand-in hero everywhere (no character made: the sweep skipped character creation).

## The table

| area | loads | ready s (rough) | first frame s (rough) | warnings | level meshes | what looks wrong / warned | screenshot |
|---|---|---|---|---|---|---|---|
| arl100ar_redcliffe_village | yes | 4.7 | 7.13 | 1 | 748 |  | shots/arl100ar_redcliffe_village.png |
| arl101ar_redcliffe_night | yes | 3.5 | 5.23 | 3 | 807 | line cut stage missing; conversation at entry | shots/arl101ar_redcliffe_night.png |
| arl110ar_chantry | yes | 2.5 | 4.04 | 1 | 498 | conversation at entry | shots/arl110ar_chantry.png |
| arl120ar_blacksmith | yes | 2.0 | 2.7 | 1 | 121 | conversation at entry | shots/arl120ar_blacksmith.png |
| arl130ar_dwyns_home | yes | 2.1 | 2.72 | 1 | 138 | conversation at entry | shots/arl130ar_dwyns_home.png |
| arl140ar_kaitlyn_home | yes | 1.8 | 2.69 | 1 | 207 |  | shots/arl140ar_kaitlyn_home.png |
| arl141ar_kaitlyn_upstairs | yes | 1.5 | 2.13 | 1 | 105 |  | shots/arl141ar_kaitlyn_upstairs.png |
| arl150ar_tavern | yes | 2.2 | 3.58 | 2 | 332 | not read: terrain textures absent | shots/arl150ar_tavern.png |
| arl160ar_wilhelms_cottage | yes | 1.7 | 2.62 | 1 | 281 |  | shots/arl160ar_wilhelms_cottage.png |
| arl170ar_general_store | yes | 1.7 | 2.38 | 1 | 267 |  | shots/arl170ar_general_store.png |
| arl180ar_generic_cottage | yes | 1.6 | 2.29 | 2 | 176 | not read: terrain textures absent | shots/arl180ar_generic_cottage.png |
| arl190ar_windmill | yes | 1.7 | 2.32 | 2 | 245 | not read: fvi_brickwall2.mao | shots/arl190ar_windmill.png |
| arl200ar_redcliffe_castle | yes | 3.2 | 4.83 | 3 | 324 | not read: empty model name; weapon without prop | shots/arl200ar_redcliffe_castle.png |
| arl210ar_castle_dungeon | yes | 2.1 | 2.6 | 1 | 560 | overview pale blue; hero's surroundings black | shots/arl210ar_castle_dungeon.png |
| arl220ar_castle_main_floor | yes | 4.9 | 6.09 | 2 | 2351 | overview washed out pale blue; hero's surroundings black; FaceFX unread: werewolf | shots/arl220ar_castle_main_floor.png |
| arl230ar_castle_upstairs | yes | 2.6 | 4.32 | 3 | 1111 | overview washed out pale blue; not read: terrain textures absent; FaceFX unread: succubus | shots/arl230ar_castle_upstairs.png |
| arl300ar_fade | yes | 3.1 | 5.01 | 2 | 417 | FaceFX unread: succubus | shots/arl300ar_fade.png |
| bdc100ar_commons | yes | 3.3 | 4.52 | 1 | 1507 | stand-in: Vista | shots/bdc100ar_commons.png |
| bdc110ar_berahts_shop | crash | 2.1 | 3.51 | 50 | 144 | CRASH: wgpu validation (skinned pipeline, model-only bind group) as character creation opens | none |
| bdc120ar_berahts_hideout | yes | 3.3 | 4.58 | 3 | 2132 | not read: _ll models absent; BeginConversation without dialog | shots/bdc120ar_berahts_hideout.png |
| bdc130ar_tapsters_tavern | yes | 2.3 | 4.41 | 1 | 274 |  | shots/bdc130ar_tapsters_tavern.png |
| bdc140ar_proving | yes | 2.9 | 4.46 | 2 | 1389 | not read: _ll models absent | shots/bdc140ar_proving.png |
| bdc200ar_slums | yes | 3.9 | 4.07 | 2 | 1096 | stand-in: Vista; conversation at entry | shots/bdc200ar_slums.png |
| bdc210ar_players_home | yes | 1.8 | 3.02 | 1 | 108 | conversation at entry | shots/bdc210ar_players_home.png |
| bdn100ar_nobles_quarter | yes | 3.8 | 5.51 | 1 | 1296 | hero's surroundings black; stand-in: Vista | shots/bdn100ar_nobles_quarter.png |
| bdn110ar_proving | yes | 3.4 | 4.4 | 2 | 1389 | not read: _ll models absent | shots/bdn110ar_proving.png |
| bdn120ar_royal_palace | yes | 4.3 | 5.37 | 2 | 2032 | stand-in: DistortionGeom; not read: _ll models absent; conversation at entry | shots/bdn120ar_royal_palace.png |
| bdn200ar_ruined_taig | yes | 3.4 | 6.47 | 2 | 1120 | not read: _ll models absent | shots/bdn200ar_ruined_taig.png |
| bdn210ar_thaig_chamber | yes | 1.5 | 2.52 | 1 | 127 |  | shots/bdn210ar_thaig_chamber.png |
| bdn300ar_orzammar_prison | yes | 2.0 | 3.02 | 1 | 212 |  | shots/bdn300ar_orzammar_prison.png |
| bdn400ar_deep_road_outskirt | yes | 2.7 | 4.28 | 2 | 947 | not read: _ll models absent | shots/bdn400ar_deep_road_outskirt.png |
| bec100ar_elven_alienage | yes | 5.1 | 6.07 | 2 | 1893 | not read: empty model name | shots/bec100ar_elven_alienage.png |
| bec110ar_players_house | yes | 1.7 | 3.12 | 2 | 149 | not read: terrain textures absent; conversation at entry | shots/bec110ar_players_house.png |
| bec120ar_alariths_store | yes | 1.6 | 2.36 | 1 | 330 |  | shots/bec120ar_alariths_store.png |
| bec200ar_estate_ext | yes | 2.9 | 3.19 | 3 | 769 | not read: empty model name; ambience event missing | shots/bec200ar_estate_ext.png |
| bec210ar_estate_int | yes | 4.5 | 6.26 | 2 | 3447 | not read: terrain textures absent | shots/bec210ar_estate_int.png |
| bed100ar_forest_clearing | yes | 3.4 | 4.25 | 1 | 89 | stand-in: Vista; conversation at entry | shots/bed100ar_forest_clearing.png |
| bed110ar_elven_ruins | yes | 2.5 | 5.29 | 1 | 1467 |  | shots/bed110ar_elven_ruins.png |
| bed200ar_dalish_camp | yes | 3.7 | 4.99 | 1 | 211 | stand-in: Vista; conversation at entry | shots/bed200ar_dalish_camp.png |
| bhm100ar_tower_level_1 | yes | 3.2 | 4.66 | 1 | 1404 | conversation at entry | shots/bhm100ar_tower_level_1.png |
| bhm200ar_tower_level_2 | yes | 3.7 | 4.45 | 2 | 1325 | not read: _ll models absent | shots/bhm200ar_tower_level_2.png |
| bhm250ar_spider_cave | yes | 2.0 | 2.51 | 1 | 470 |  | shots/bhm250ar_spider_cave.png |
| bhm500ar_tower_harrowing | yes | 1.7 | 3.4 | 1 | 211 | conversation at entry | shots/bhm500ar_tower_harrowing.png |
| bhm600ar_fade_harrowing | yes | 3.4 | 4.21 | 1 | 185 |  | shots/bhm600ar_fade_harrowing.png |
| bhm700ar_tower_basement | yes | 3.1 | 3.66 | 1 | 2213 |  | shots/bhm700ar_tower_basement.png |
| bhn100ar_castle_cousland | yes | 2.8 | 5.94 | 2 | 4046 | not read: terrain textures absent, _ll models absent; conversation at entry | shots/bhn100ar_castle_cousland.png |
| bhn200ar_castle_after_siege | yes | 4.7 | 7.5 | 13 | 4314 | overview washed out; despawn of a missing entity; not read: terrain textures absent, _ll models absent | shots/bhn200ar_castle_after_siege.png |
| brecilian_forestnw_cutscene | yes | 2.9 | 3.13 | 1 | 206 | overview washed out (fog) | shots/brecilian_forestnw_cutscene.png |
| cam100ar_camp_plains | yes | 4.6 | 3.81 | 3 | 138 | not read: terrain textures absent; FaceFX unread: werewolf | shots/cam100ar_camp_plains.png |
| cam104ar_camp_arch1 | yes | 2.6 | 3.33 | 2 | 138 | not read: terrain textures absent | shots/cam104ar_camp_arch1.png |
| cam110ar_camp_arch3 | yes | 2.6 | 3.2 | 2 | 138 | not read: terrain textures absent | shots/cam110ar_camp_arch3.png |
| cam900ar_endgame | yes | 2.1 | 3.08 | 1 | 181 | stand-in: Vista | shots/cam900ar_endgame.png |
| charge_betrayal_ostagar | yes | 3.4 | 4.51 | 2 | 1402 | stand-in: Cloth, Vista; not read: terrain textures absent | shots/charge_betrayal_ostagar.png |
| cir100ar_docks | yes | 2.7 | 4.31 | 1 | 242 |  | shots/cir100ar_docks.png |
| cir110ar_inn | yes | 2.1 | 2.83 | 1 | 229 |  | shots/cir110ar_inn.png |
| cir200ar_tower_level_1 | yes | 3.1 | 5.22 | 2 | 1381 | not read: _ll models absent; conversation at entry | shots/cir200ar_tower_level_1.png |
| cir210ar_tower_level_2 | yes | 2.6 | 3.68 | 3 | 1380 | not read: terrain textures absent, _ll models absent; weapon without prop; conversation at entry | shots/cir210ar_tower_level_2.png |
| cir220ar_tower_level_3 | yes | 2.4 | 3.54 | 3 | 1358 | not read: _ll models absent; FaceFX unread: succubus | shots/cir220ar_tower_level_3.png |
| cir230ar_tower_level_4 | yes | 2.3 | 3.65 | 3 | 1659 | not read: _ll models absent; FaceFX unread: succubus | shots/cir230ar_tower_level_4.png |
| cir240ar_tower_harrowing | yes | 2.6 | 3.27 | 1 | 296 | conversation at entry | shots/cir240ar_tower_harrowing.png |
| cir300ar_fade | yes | 4.1 | 4.95 | 2 | 278 | FaceFX unread: succubus | shots/cir300ar_fade.png |
| cir310ar_fade_burning_tower | yes | 3.2 | 4.55 | 2 | 1626 | not read: _ll models absent | shots/cir310ar_fade_burning_tower.png |
| cir320ar_fade_darkspawn_inv | yes | 3.3 | 5.36 | 3 | 2267 | not read: _ll models absent; FaceFX unread: Human | shots/cir320ar_fade_darkspawn_inv.png |
| cir330ar_fade_mage_asunder | yes | 4.3 | 6.79 | 2 | 2708 | not read: _ll models absent | shots/cir330ar_fade_mage_asunder.png |
| cir340ar_fade_templar_night | yes | 3.0 | 4.37 | 3 | 1217 | not read: _ll models absent; FaceFX unread: succubus | shots/cir340ar_fade_templar_night.png |
| cir350ar_fade_weisshaupt | yes | 2.2 | 3.47 | 1 | 381 | stand-in: Vista | shots/cir350ar_fade_weisshaupt.png |
| cir360ar_sloth_demon | yes | 1.7 | 2.75 | 1 | 120 |  | shots/cir360ar_sloth_demon.png |
| cir361ar_alistair | yes | 2.2 | 2.2 | 1 | 87 |  | shots/cir361ar_alistair.png |
| cir362ar_dog | yes | 1.5 | 2.16 | 1 | 87 |  | shots/cir362ar_dog.png |
| cir363ar_leliana | yes | 1.8 | 2.33 | 1 | 87 |  | shots/cir363ar_leliana.png |
| cir365ar_morrigan | yes | 2.2 | 2.98 | 1 | 87 |  | shots/cir365ar_morrigan.png |
| cir366ar_oghren | yes | 2.2 | 3.23 | 1 | 87 |  | shots/cir366ar_oghren.png |
| cir368ar_sten | yes | 2.3 | 3.2 | 2 | 87 | FaceFX unread: qunarimale | shots/cir368ar_sten.png |
| cir369ar_wynne | yes | 2.1 | 3.33 | 1 | 87 |  | shots/cir369ar_wynne.png |
| cir370ar_zevran | yes | 2.4 | 3.31 | 1 | 87 |  | shots/cir370ar_zevran.png |
| cli100ar_redcliffe_village | yes | 3.8 | 4.53 | 2 | 748 | FaceFX unread: Human | shots/cli100ar_redcliffe_village.png |
| cli150ar_redcliffe_castle | yes | 1.9 | 3.54 | 3 | 324 | not read: empty model name; FaceFX unread: Human | shots/cli150ar_redcliffe_castle.png |
| cli200ar_fort_main_floor | yes | 3.3 | 5.78 | 4 | 2703 | FaceFX unread: Human; weapon without prop | shots/cli200ar_fort_main_floor.png |
| cli210ar_fort_second_floor | yes | 3.6 | 4.96 | 2 | 2905 | not read: _ll models absent, prp_banneryellow_01.mao | shots/cli210ar_fort_second_floor.png |
| cli220ar_fort_roof_1 | yes | 3.5 | 3.82 | 4 | 807 | script VM: a function given the wrong number of arguments (cli220cr_archdemon); not read: empty model name; FaceFX unread: werewolf | shots/cli220ar_fort_roof_1.png |
| cli300ar_redcliffe_castle | yes | 2.9 | 4.22 | 1 | 2351 | conversation at entry | shots/cli300ar_redcliffe_castle.png |
| cli310ar_redcliffe_castle_2 | yes | 2.6 | 3.53 | 2 | 1111 | overview washed out pale blue; not read: terrain textures absent | shots/cli310ar_redcliffe_castle_2.png |
| cli400ar_city_gates | yes | 4.3 | 6.52 | 2 | 898 | stand-in: Vista; FaceFX unread: Human | shots/cli400ar_city_gates.png |
| cli410ar_city_gates_defend | yes | 3.9 | 4.14 | 1 | 898 | stand-in: Vista | shots/cli410ar_city_gates_defend.png |
| cli420ar_city_gates_cutscn | yes | 4.2 | 5.27 | 3 | 1115 | level has no walk grid (a cutscene level); no collision; conversation at entry | shots/cli420ar_city_gates_cutscn.png |
| cli600ar_elven_alienage | yes | 4.2 | 4.37 | 3 | 1781 | not read: empty model name; FaceFX unread: Human | shots/cli600ar_elven_alienage.png |
| cli700ar_markets | yes | 3.5 | 3.57 | 2 | 1415 | not read: empty model name | shots/cli700ar_markets.png |
| cli800ar_palace_district | yes | 3.2 | 4.07 | 2 | 967 | stand-in: Vista; FaceFX unread: Human | shots/cli800ar_palace_district.png |
| cli900ar_fort_exterior | yes | 2.0 | 3.67 | 3 | 397 | not read: empty model name; FaceFX unread: Human | shots/cli900ar_fort_exterior.png |
| cutscene_palace_district | yes | 2.8 | 3.11 | 1 | 967 | stand-in: Vista | shots/cutscene_palace_district.png |
| default_start_area | yes | 1.5 | 2.44 | 1 | 273 |  | shots/default_start_area.png |
| den100ar_brothel | yes | 2.3 | 4.09 | 7 | 1121 | hero's surroundings black; stand-in: Cloth; not read: terrain textures absent; zz_denar_core missing: area events abort | shots/den100ar_brothel.png |
| den200ar_market | yes | 3.7 | 5.84 | 7 | 1529 | not read: empty model name; zz_denar_core missing: area events abort | shots/den200ar_market.png |
| den211ar_arl_eamon_estate_1 | yes | 2.5 | 3.11 | 7 | 2203 | not read: terrain textures absent, prp_banneryellow_01.mao; zz_denar_core missing: area events abort; conversation at entry | shots/den211ar_arl_eamon_estate_1.png |
| den220ar_noble_tavern | yes | 2.6 | 3.97 | 6 | 942 | zz_denar_core missing: area events abort | shots/den220ar_noble_tavern.png |
| den230ar_wonders_of_thedas | yes | 1.4 | 2.25 | 7 | 497 | not read: terrain textures absent; zz_denar_core missing: area events abort | shots/den230ar_wonders_of_thedas.png |
| den240ar_goldanas_house | yes | 1.5 | 2.47 | 8 | 226 | not read: terrain textures absent; zz_denar_core missing: area events abort; BeginConversation without dialog | shots/den240ar_goldanas_house.png |
| den250ar_leliana_plot | yes | 2.0 | 3.06 | 7 | 390 | not read: terrain textures absent; zz_denar_core missing: area events abort | shots/den250ar_leliana_plot.png |
| den260ar_warden_cache | yes | 1.5 | 2.13 | 6 | 523 | stand-in: Cloth; zz_denar_core missing: area events abort | shots/den260ar_warden_cache.png |
| den270ar_genitivis_home | yes | 1.3 | 2.16 | 2 | 384 | not read: terrain textures absent | shots/den270ar_genitivis_home.png |
| den280ar_smithy | yes | 1.6 | 2.35 | 6 | 292 | zz_denar_core missing: area events abort | shots/den280ar_smithy.png |
| den300ar_elven_alienage | yes | 3.9 | 5.2 | 7 | 1893 | not read: empty model name; zz_denar_core missing: area events abort | shots/den300ar_elven_alienage.png |
| den310ar_cityelf_pc_house | yes | 1.3 | 1.97 | 7 | 149 | not read: terrain textures absent; zz_denar_core missing: area events abort | shots/den310ar_cityelf_pc_house.png |
| den320ar_alariths_store | yes | 1.7 | 2.63 | 6 | 330 | zz_denar_core missing: area events abort | shots/den320ar_alariths_store.png |
| den330ar_valendrians_home | yes | 1.6 | 2.58 | 6 | 267 | zz_denar_core missing: area events abort | shots/den330ar_valendrians_home.png |
| den340ar_hospice | yes | 2.1 | 3.78 | 6 | 514 | zz_denar_core missing: area events abort | shots/den340ar_hospice.png |
| den350ar_slaver_apartments | yes | 2.2 | 3.52 | 6 | 603 | zz_denar_core missing: area events abort | shots/den350ar_slaver_apartments.png |
| den360ar_slaver_compound | yes | 2.5 | 4.54 | 6 | 852 | zz_denar_core missing: area events abort; conversation at entry | shots/den360ar_slaver_compound.png |
| den400ar_fort | yes | 2.6 | 4.42 | 6 | 2713 | zz_denar_core missing: area events abort; conversation at entry | shots/den400ar_fort.png |
| den410ar_eamon_estate_2 | yes | 2.7 | 3.33 | 9 | 2203 | hero's surroundings black; not read: terrain textures absent, prp_banneryellow_01.mao; zz_denar_core missing: area events abort; line cut stage missing; conversation at entry | shots/den410ar_eamon_estate_2.png |
| den500ar_arl_exterior | yes | 3.1 | 4.23 | 8 | 769 | not read: empty model name; zz_denar_core missing: area events abort; ambience event missing | shots/den500ar_arl_exterior.png |
| den510ar_arl_estate | stall | 3.8 | 9.08 | 7 | 3447 | STALL: frames of 2-4 s once character creation opens; remote timed out, no screenshot; not read: terrain textures absent; zz_denar_core missing: area events abort | none |
| den511ar_arl_dungeon | yes | 2.7 | 4.75 | 7 | 1816 | not read: terrain textures absent; zz_denar_core missing: area events abort | shots/den511ar_arl_dungeon.png |
| den600ar_landsmeet_chamber | yes | 2.4 | 4.05 | 7 | 781 | stand-in: Cloth; not read: terrain textures absent; zz_denar_core missing: area events abort; conversation at entry | shots/den600ar_landsmeet_chamber.png |
| den911ar_narrow_1 | yes | 3.0 | 3.26 | 7 | 439 | a soldier's face black inside his helmet; not read: terrain textures absent, empty model name; zz_denar_core missing: area events abort; conversation at entry | shots/den911ar_narrow_1.png |
| den912ar_narrow_2 | yes | 2.2 | 3.03 | 7 | 439 | not read: terrain textures absent, empty model name; zz_denar_core missing: area events abort | shots/den912ar_narrow_2.png |
| den920ar_crows | yes | 2.5 | 3.21 | 7 | 373 | not read: empty model name; zz_denar_core missing: area events abort | shots/den920ar_crows.png |
| den921ar_wide_1 | yes | 2.9 | 3.35 | 7 | 373 | not read: empty model name; zz_denar_core missing: area events abort | shots/den921ar_wide_1.png |
| den922ar_wide_2 | yes | 3.0 | 3.48 | 8 | 373 | not read: empty model name; zz_denar_core missing: area events abort; weapon without prop | shots/den922ar_wide_2.png |
| den950ar_alley_justice_1 | yes | 2.9 | 3.41 | 7 | 439 | not read: terrain textures absent, empty model name; zz_denar_core missing: area events abort | shots/den950ar_alley_justice_1.png |
| den951ar_alley_justice_2 | yes | 2.3 | 2.6 | 7 | 373 | not read: empty model name; zz_denar_core missing: area events abort | shots/den951ar_alley_justice_2.png |
| den952ar_alley_justice_3 | yes | 3.3 | 3.64 | 7 | 439 | not read: terrain textures absent, empty model name; zz_denar_core missing: area events abort | shots/den952ar_alley_justice_3.png |
| den960ar_orphanage | yes | 3.0 | 4.38 | 38 | 2403 | stand-in: Cloth; zz_denar_core missing: area events abort; weapon without prop; line cut stage missing; conversation at entry | shots/den960ar_orphanage.png |
| den961ar_blood_mage | yes | 2.2 | 4.2 | 7 | 3140 | not read: terrain textures absent; zz_denar_core missing: area events abort | shots/den961ar_blood_mage.png |
| den962ar_falcon_attack | yes | 2.1 | 2.65 | 9 | 373 | not read: empty model name; zz_denar_core missing: area events abort; line cut stage missing; conversation at entry | shots/den962ar_falcon_attack.png |
| den963ar_landry_attack | yes | 1.8 | 2.27 | 10 | 439 | not read: terrain textures absent, empty model name; zz_denar_core missing: area events abort; line cut stage missing; conversation at entry | shots/den963ar_landry_attack.png |
| den964ar_end_assassin | yes | 1.6 | 2.35 | 7 | 373 | not read: empty model name; zz_denar_core missing: area events abort | shots/den964ar_end_assassin.png |
| den965ar_qunari_assassin | yes | 2.0 | 2.11 | 1 | 57 |  | shots/den965ar_qunari_assassin.png |
| den970ar_franderel_estate | yes | 2.1 | 3.18 | 7 | 3718 | not read: terrain textures absent; zz_denar_core missing: area events abort | shots/den970ar_franderel_estate.png |
| den971ar_franderel_estate_2 | yes | 2.2 | 3.79 | 7 | 3718 | not read: terrain textures absent; zz_denar_core missing: area events abort | shots/den971ar_franderel_estate_2.png |
| den972ar_gaz_home | yes | 1.5 | 2.48 | 8 | 226 | not read: terrain textures absent; zz_denar_core missing: area events abort; weapon without prop | shots/den972ar_gaz_home.png |
| den973ar_fite_home | yes | 1.6 | 2.49 | 2 | 226 | not read: terrain textures absent | shots/den973ar_fite_home.png |
| den974ar_rogue_k | yes | 2.7 | 3.53 | 7 | 3140 | not read: terrain textures absent; zz_denar_core missing: area events abort | shots/den974ar_rogue_k.png |
| den975ar_rogue_d | yes | 1.4 | 2.51 | 6 | 79 | zz_denar_core missing: area events abort | shots/den975ar_rogue_d.png |
| den976ar_rogue_random_enc | yes | 2.7 | 3.32 | 2 | 373 | not read: empty model name | shots/den976ar_rogue_random_enc.png |
| elven_alienage_game_intro | yes | 3.4 | 3.03 | 2 | 1893 | not read: empty model name | shots/elven_alienage_game_intro.png |
| epi100ar_coronation | yes | 3.0 | 3.3 | 5 | 781 | stand-in: Cloth; not read: terrain textures absent; FaceFX unread: qunarimale; conversation at entry | shots/epi100ar_coronation.png |
| epi200ar_players_funeral | yes | 5.3 | 7.46 | 2 | 748 | FaceFX unread: qunarimale; conversation at entry | shots/epi200ar_players_funeral.png |
| epi300ar_post_coronation | yes | 3.7 | 5.4 | 3 | 781 | stand-in: Cloth; not read: terrain textures absent; FaceFX unread: qunarimale; conversation at entry | shots/epi300ar_post_coronation.png |
| game_intro_dead_trenches | yes | 3.0 | 3.46 | 4 | 2541 | not read: _ll models absent; FaceFX unread: Human | shots/game_intro_dead_trenches.png |
| game_intro_wilds | yes | 2.7 | 3.44 | 2 | 594 | stand-in: Vista; not read: terrain textures absent | shots/game_intro_wilds.png |
| lot100ar_lothering | yes | 5.8 | 8.65 | 4 | 1193 | not read: terrain textures absent; FaceFX unread: Human, qunarimale; conversation at entry | shots/lot100ar_lothering.png |
| lot110ar_chantry | yes | 2.4 | 3.58 | 1 | 810 |  | shots/lot110ar_chantry.png |
| lot120ar_danes_refuge | yes | 3.3 | 3.75 | 1 | 407 | conversation at entry | shots/lot120ar_danes_refuge.png |
| ntb100ar_dalish_camp | yes | 3.6 | 5.27 | 2 | 330 | FaceFX unread: werewolf; conversation at entry | shots/ntb100ar_dalish_camp.png |
| ntb200ar_brecilian_forestnw | yes | 4.4 | 5.9 | 5 | 206 | overview washed out (fog); FaceFX unread: Human, sylvan, werewolf; weapon without prop | shots/ntb200ar_brecilian_forestnw.png |
| ntb210ar_brecilian_forestne | yes | 3.7 | 5.28 | 6 | 325 | dense white fog close up; stand-in: Vista; FaceFX unread: Human, sylvan, werewolf; weapon without prop | shots/ntb210ar_brecilian_forestne.png |
| ntb310ar_top_level | yes | 2.4 | 3.42 | 3 | 2179 | not read: _ll models absent; FaceFX unread: werewolf | shots/ntb310ar_top_level.png |
| ntb330ar_lair_of_the_undead | yes | 2.7 | 3.73 | 3 | 4751 | not read: _ll models absent; weapon without prop | shots/ntb330ar_lair_of_the_undead.png |
| ntb340ar_lair_of_werewolves | yes | 2.8 | 4.03 | 4 | 2569 | FaceFX unread: sylvan, werewolf; weapon without prop | shots/ntb340ar_lair_of_werewolves.png |
| orz100ar_mountain_pass | yes | 3.8 | 4.76 | 1 | 362 |  | shots/orz100ar_mountain_pass.png |
| orz110ar_hall_of_heroes | yes | 2.0 | 3.22 | 1 | 188 | stand-in: Lava0Volume | shots/orz110ar_hall_of_heroes.png |
| orz200ar_commons | yes | 4.0 | 5.06 | 1 | 1507 | stand-in: Vista | shots/orz200ar_commons.png |
| orz210ar_tapsters | yes | 2.7 | 4.0 | 1 | 274 |  | shots/orz210ar_tapsters.png |
| orz220ar_shop | yes | 6.6 | 3.19 | 1 | 142 |  | shots/orz220ar_shop.png |
| orz230ar_gangsters_hideout | yes | 5.2 | 7.96 | 2 | 2132 | not read: _ll models absent | shots/orz230ar_gangsters_hideout.png |
| orz240ar_gangsters_shop | crash | 1.7 | 2.62 | 50 | 144 | CRASH: wgpu validation (skinned pipeline, model-only bind group) as character creation opens | none |
| orz250ar_chantry | yes | 1.9 | 4.0 | 1 | 61 |  | shots/orz250ar_chantry.png |
| orz260ar_proving | yes | 4.0 | 7.91 | 2 | 1389 | not read: _ll models absent | shots/orz260ar_proving.png |
| orz300ar_nobles_quarter | yes | 4.4 | 5.89 | 1 | 1296 | hero's surroundings black; stand-in: Vista | shots/orz300ar_nobles_quarter.png |
| orz310ar_shaperate | yes | 2.1 | 3.21 | 1 | 978 |  | shots/orz310ar_shaperate.png |
| orz320ar_royal_palace | yes | 3.6 | 6.05 | 3 | 2032 | stand-in: DistortionGeom; not read: _ll models absent; weapon without prop | shots/orz320ar_royal_palace.png |
| orz330ar_harrowmonts_estate | yes | 2.0 | 3.12 | 1 | 675 | stand-in: DistortionGeom | shots/orz330ar_harrowmonts_estate.png |
| orz340ar_assembly | yes | 2.9 | 4.2 | 1 | 285 | stand-in: DistortionGeom | shots/orz340ar_assembly.png |
| orz400ar_slums | yes | 2.9 | 4.44 | 2 | 1096 | stand-in: Vista | shots/orz400ar_slums.png |
| orz410ar_players_home | yes | 1.5 | 2.49 | 1 | 108 |  | shots/orz410ar_players_home.png |
| orz420ar_shop | yes | 1.5 | 2.09 | 1 | 93 |  | shots/orz420ar_shop.png |
| orz510ar_caridins_cross | yes | 3.2 | 5.25 | 3 | 2007 | FaceFX unread: Human; weapon without prop | shots/orz510ar_caridins_cross.png |
| orz520ar_aeducan_thaig | yes | 3.3 | 5.61 | 3 | 1120 | not read: _ll models absent; FaceFX unread: Human | shots/orz520ar_aeducan_thaig.png |
| orz530ar_ortan_thaig | yes | 3.2 | 6.61 | 4 | 1171 | not read: _ll models absent; FaceFX unread: Human; weapon without prop | shots/orz530ar_ortan_thaig.png |
| orz540ar_anvil_of_the_void | yes | 3.7 | 5.75 | 2 | 1061 | FaceFX unread: Human | shots/orz540ar_anvil_of_the_void.png |
| orz550ar_dead_trenches | yes | 5.5 | 8.78 | 9 | 2541 | not read: _ll models absent; FaceFX unread: Human; weapon without prop | shots/orz550ar_dead_trenches.png |
| pre100ar_kings_camp | yes | 5.2 | 7.73 | 2 | 1565 | stand-in: Cloth, Vista; not read: terrain textures absent; conversation at entry | shots/pre100ar_kings_camp.png |
| pre100ar_kings_camp_night | yes | 6.1 | 8.98 | 3 | 1609 | stand-in: Cloth, Vista; not read: terrain textures absent; FaceFX unread: Human | shots/pre100ar_kings_camp_night.png |
| pre200ar_korcari_wilds | yes | 3.6 | 5.03 | 3 | 594 | stand-in: Vista; not read: terrain textures absent; FaceFX unread: Human | shots/pre200ar_korcari_wilds.png |
| pre210ar_flemeths_hut_ext | yes | 2.8 | 3.39 | 1 | 136 | stand-in: Vista | shots/pre210ar_flemeths_hut_ext.png |
| pre211ar_flemeths_hut_int | yes | 1.9 | 2.69 | 2 | 167 | stand-in: Cloth; line cut stage missing; conversation at entry | shots/pre211ar_flemeths_hut_int.png |
| pre410ar_tower_level_1 | yes | 1.5 | 2.96 | 3 | 756 | stand-in: Cloth; not read: _ll models absent; FaceFX unread: Human | shots/pre410ar_tower_level_1.png |
| pre420ar_tower_level_2 | yes | 1.8 | 2.6 | 2 | 910 | stand-in: Cloth; FaceFX unread: Human | shots/pre420ar_tower_level_2.png |
| pre430ar_tower_level_3 | yes | 3.3 | 2.97 | 2 | 767 | stand-in: Cloth; FaceFX unread: Human | shots/pre430ar_tower_level_3.png |
| pre440ar_tower_level_4 | yes | 2.5 | 3.77 | 2 | 420 | FaceFX unread: Human | shots/pre440ar_tower_level_4.png |
| ran100ar_highway_mages | yes | 2.7 | 6.53 | 3 | 328 | FaceFX unread: Human; ambience event missing | shots/ran100ar_highway_mages.png |
| ran105ar_highway_refugees | yes | 3.4 | 5.1 | 3 | 175 | stand-in: Vista; FaceFX unread: Human; ambience event missing | shots/ran105ar_highway_refugees.png |
| ran110ar_plains_darkspawn_1 | yes | 2.0 | 3.7 | 2 | 204 | stand-in: Vista; FaceFX unread: Human | shots/ran110ar_plains_darkspawn_1.png |
| ran120ar_mages_pages | yes | 2.1 | 3.01 | 2 | 328 | ambience event missing | shots/ran120ar_mages_pages.png |
| ran130ar_plains_undead | yes | 3.3 | 3.27 | 2 | 204 | hero drawn flat red; stand-in: Vista; FaceFX unread: Human | shots/ran130ar_plains_undead.png |
| ran140ar_taorans_camp | yes | 1.7 | 2.4 | 2 | 181 | stand-in: Vista; ambience event missing | shots/ran140ar_taorans_camp.png |
| ran152ar_plains_demons_1 | yes | 2.3 | 2.87 | 1 | 204 | stand-in: Vista | shots/ran152ar_plains_demons_1.png |
| ran154ar_plains_demons_2 | yes | 2.3 | 2.73 | 1 | 328 |  | shots/ran154ar_plains_demons_2.png |
| ran160ar_false_witnesses | yes | 2.3 | 3.64 | 1 | 57 |  | shots/ran160ar_false_witnesses.png |
| ran170ar_seen_me | yes | 2.8 | 3.56 | 1 | 55 | stand-in: Vista | shots/ran170ar_seen_me.png |
| ran180ar_trickster | yes | 3.0 | 3.0 | 2 | 175 | stand-in: Vista; ambience event missing | shots/ran180ar_trickster.png |
| ran190ar_forest_sylvans | yes | 2.1 | 3.15 | 2 | 66 | FaceFX unread: sylvan | shots/ran190ar_forest_sylvans.png |
| ran200ar_forest_were | yes | 3.0 | 1.75 | 2 | 57 | FaceFX unread: werewolf | shots/ran200ar_forest_were.png |
| ran210ar_forest_spiders | yes | 2.7 | 2.41 | 1 | 89 | stand-in: Vista | shots/ran210ar_forest_spiders.png |
| ran220ar_forest_e_v_w | yes | 3.0 | 3.04 | 2 | 57 | FaceFX unread: werewolf | shots/ran220ar_forest_e_v_w.png |
| ran230ar_forest_bandits | yes | 2.8 | 5.49 | 1 | 133 | stand-in: Vista | shots/ran230ar_forest_bandits.png |
| ran240ar_forest_ds_2 | yes | 2.7 | 3.06 | 1 | 55 | stand-in: Vista | shots/ran240ar_forest_ds_2.png |
| ran250ar_forest_jowan | yes | 2.3 | 5.33 | 1 | 66 |  | shots/ran250ar_forest_jowan.png |
| ran260ar_forest_civil_war_1 | yes | 3.0 | 4.55 | 1 | 55 | stand-in: Vista; conversation at entry | shots/ran260ar_forest_civil_war_1.png |
| ran270ar_forest_ambush | yes | 3.1 | 7.94 | 1 | 89 | stand-in: Vista; conversation at entry | shots/ran270ar_forest_ambush.png |
| ran280ar_forest_orz_rebels | yes | 3.1 | 3.59 | 1 | 57 |  | shots/ran280ar_forest_orz_rebels.png |
| ran290ar_forest_ntb_steal | yes | 3.9 | 6.8 | 1 | 57 | conversation at entry | shots/ran290ar_forest_ntb_steal.png |
| ran300ar_plains_darkspawn_3 | yes | 2.4 | 3.57 | 3 | 181 | stand-in: Vista; FaceFX unread: Human; ambience event missing | shots/ran300ar_plains_darkspawn_3.png |
| ran310ar_plains_beasts | yes | 2.7 | 2.57 | 2 | 181 | stand-in: Vista; ambience event missing | shots/ran310ar_plains_beasts.png |
| ran320ar_plains_wolves | yes | 2.3 | 2.74 | 2 | 181 | stand-in: Vista; ambience event missing | shots/ran320ar_plains_wolves.png |
| ran401ar_highway_zevran1 | yes | 3.2 | 4.17 | 2 | 211 | stand-in: Vista; ambience event missing | shots/ran401ar_highway_zevran1.png |
| ran405ar_highway_dog | yes | 3.4 | 3.35 | 3 | 175 | stand-in: Vista; FaceFX unread: Human; ambience event missing | shots/ran405ar_highway_dog.png |
| ran409ar_leliana_assasins | yes | 2.7 | 3.58 | 1 | 133 | stand-in: Vista | shots/ran409ar_leliana_assasins.png |
| ran500ar_hw_army_redcliffe | yes | 3.4 | 3.6 | 3 | 328 | FaceFX unread: Human; ambience event missing | shots/ran500ar_hw_army_redcliffe.png |
| ran510ar_hw_army_dwarves | yes | 3.6 | 3.85 | 3 | 204 | stand-in: Vista; FaceFX unread: Human; ambience event missing | shots/ran510ar_hw_army_dwarves.png |
| ran520ar_hw_army_elves | yes | 2.2 | 2.81 | 3 | 181 | stand-in: Vista; FaceFX unread: Human; ambience event missing | shots/ran520ar_hw_army_elves.png |
| ran530ar_hw_army_werewolves | yes | 2.6 | 2.8 | 4 | 181 | stand-in: Vista; FaceFX unread: Human, werewolf; ambience event missing | shots/ran530ar_hw_army_werewolves.png |
| ran600ar_hw_battle | yes | 3.6 | 4.08 | 2 | 175 | stand-in: Vista; ambience event missing | shots/ran600ar_hw_battle.png |
| ran700ar_merchant | yes | 2.2 | 2.59 | 2 | 181 | stand-in: Vista; ambience event missing | shots/ran700ar_merchant.png |
| ran800ar_hw_cir_templars | yes | 2.6 | 5.33 | 2 | 181 | stand-in: Vista; ambience event missing; conversation at entry | shots/ran800ar_hw_cir_templars.png |
| ran900ar_sp_lotr | yes | 2.9 | 3.2 | 1 | 89 | stand-in: Vista | shots/ran900ar_sp_lotr.png |
| ran920ar_sp_supermetal | yes | 2.4 | 2.67 | 1 | 306 | pieces floating over grey; stand-in: Vista; conversation at entry | shots/ran920ar_sp_supermetal.png |
| ran950ar_sp_axeinstump | yes | 1.5 | 2.2 | 1 | 66 | conversation at entry | shots/ran950ar_sp_axeinstump.png |
| urn100ar_cultists_village | yes | 2.2 | 3.25 | 1 | 708 |  | shots/urn100ar_cultists_village.png |
| urn110ar_chantry | yes | 1.6 | 2.45 | 1 | 824 | conversation at entry | shots/urn110ar_chantry.png |
| urn120ar_village_house | yes | 1.2 | 1.78 | 2 | 132 | not read: terrain textures absent | shots/urn120ar_village_house.png |
| urn130ar_village_shop | yes | 1.6 | 2.57 | 1 | 373 |  | shots/urn130ar_village_shop.png |
| urn200ar_ruined_temple | yes | 4.1 | 6.27 | 2 | 4774 | not read: _ll models absent | shots/urn200ar_ruined_temple.png |
| urn210ar_wyrmlings_lair | yes | 3.7 | 6.07 | 1 | 2876 |  | shots/urn210ar_wyrmlings_lair.png |
| urn220ar_mountain_top | yes | 2.6 | 4.24 | 1 | 176 |  | shots/urn220ar_mountain_top.png |
| urn230ar_the_gauntlet | yes | 3.5 | 5.74 | 2 | 1156 | FaceFX unread: qunarimale | shots/urn230ar_the_gauntlet.png |
| zz_banter_test_area | yes | 2.5 | 3.71 | 2 | 1959 | FaceFX unread: qunarimale | shots/zz_banter_test_area.png |
| zz_cutscene_roof_top | yes | 3.2 | 2.71 | 2 | 807 | not read: empty model name | shots/zz_cutscene_roof_top.png |
| zz_den200_market_cutscene | yes | 3.4 | 3.66 | 7 | 1529 | not read: empty model name; zz_denar_core missing: area events abort | shots/zz_den200_market_cutscene.png |
| zz_head_morphs_test | yes | 4.1 | 5.84 | 3 | 1431 | not read: terrain textures absent, fci_castcorr_door01.mmh | shots/zz_head_morphs_test.png |
| zz_hnoble_night_cutscene | yes | 2.6 | 4.09 | 2 | 4314 | overview washed out; not read: terrain textures absent, _ll models absent | shots/zz_hnoble_night_cutscene.png |
| zz_orz560ar_shale_taig | yes | 1.2 | 2.18 | 3 | 478 | black frame (test area, no collision); not read: af_tev_wall_24.mmh; no collision | shots/zz_orz560ar_shale_taig.png |
| zz_orz570ar_deeproad_outskt | yes | 1.6 | 2.71 | 2 | 947 | not read: _ll models absent | shots/zz_orz570ar_deeproad_outskt.png |
| zz_redcliffe_day_cutscene | yes | 2.1 | 2.74 | 1 | 748 |  | shots/zz_redcliffe_day_cutscene.png |
| zz_redcliffe_night_cutscene | yes | 1.9 | 3.35 | 11 | 749 |  | shots/zz_redcliffe_night_cutscene.png |
| zz_test_area | yes | 9.7 | 8.17 | 2 | 154 |  | shots/zz_test_area.png |
