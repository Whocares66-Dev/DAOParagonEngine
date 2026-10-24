# Playthrough: the main story, chapter by chapter (an outline, 2026-10-24)

The question: can Dragon Age: Origins' main story be played through in Paragon, and where does it stop? The area sweep (AREAS.md) showed each area loads; this is the campaign-level outline, "the rough outline first, then the details". Nothing was fixed. Branch playthrough, from master a5739c2, later fast-forwarded to 9be98a4 and 88d12a7 for the controls.

The short answer: not end to end yet. The first third of the prologue plays by conversation from the mage origin's Harrowing to Flemeth's hut and back to the camp, the Joining included, but the state after the Joining strands the hero, Duncan and Alistair at the area's origin, so Ostagar's meeting, tower and battle are not reached by play. Past the prologue nothing could be reached in order: the world map offers Lothering, the camp and Flemeth's hut only, and the main-quest pins stay closed (#112). Everything after that was therefore tested from saves of the original game (a long-played profile, each save loaded in place), which loads every chapter's area with its party and conversations, and from there two chapter ends were driven further: the Landsmeet (stalls: a script error stops the big fight) and the Battle of Denerim's first legs (plays). The final fight and the end were only reached as areas and cutscenes (travel), not by playing the fight.

## How it was taken

- One Paragon at a time (port 15816) on the worktree's build with the remote control and the game's own interface (PARAGON_GUI=hud, the default set), the add-ins' local dump as the area sweep used, PARAGON_DOCUMENTS a scratch copy of the few saves read (the profile itself untouched), PARAGON_SAVES a scratch folder. Helpers in the ignored `scratch/pt/` (a small Python driver over the remote's JSON-RPC: advance a conversation, walk, fight, load, travel) kept every step the same way.
- Conversations: `paragon/talk` opens one, `paragon/dialogue` and `paragon/choose` go through it; a cutscene line is skipped with `paragon/cutscene` skip. The driver chose the first reply (the last of a menu where an exit was wanted), so the story took the default, least informed path.
- Movement: the old build's left click, W held through `paragon/input`, and `paragon/command` move for long routes (the party's walk grid pathing). With 88d12a7's controls a right click on a person talked to them (tested once, in Lothering) and the ground click was not tested apart from the failures below. Fights: the hero was given attack or Arcane Bolt commands, the party's AI did the rest; the debug `paragon/immortal` was set on the party from the Wilds on, so a death does not stop a trial.
- Skips used, each named where it matters: `paragon/travel` to an area (arrives at the origin when no waypoint is named, as the engine does; warned each time), `paragon/give` of three darkspawn blood vials, `paragon/setposition`, `paragon/tutorials` consume, `paragon/pin` to read the map's pins. No plot was written to bypass a blocker.
- Saves of the original game found by their descriptions (a profile from the Eluvian test runs: about 520 saves in four characters, 316 of one): the Dalish origin's first area, the walk to Ostagar, the Fade of the mage origin (an auto save), Brecilian forest and the Dalish camp, Orzammar (pass, commons, the assembly, the Anvil, the Dead Trenches), the Urn (village, temple, mountain top), Redcliffe (the night and the castle, both after the story's events), Denerim (market, fort, the Landsmeet chamber), the Battle of Denerim (gates, markets, alienage, palace district, fort floors), the post-coronation and the post-campaign. Its saves are not milestones of a clean run: the party and plots are those of a full game, so quest chains that begin earlier could not be started from them (Redcliffe's siege, the Circle, Zathrian's quest gave nothing to talk about: a conversation opened and ended with no line).
- Paragon's own saves (`paragon:<name>`): two older ones from the world map work (Lothering before its exit, with Alistair, Morrigan and Leliana), and `wilds_start`, `camp_joined` were made here.
- Add-in areas (Return to Ostagar, Warden's Keep, Stone Prisoner and the others) are outside the main story and were not taken, but one load of Return to Ostagar's save showed its `kcc100ar_ostagar.arl` is not found (the sweep's list has none of the `kcc` areas either).

## The chapters

| chapter | result | how far | at the stop |
|---|---|---|---|
| Character creation | reached (by switch) | PARAGON_NEW_GAME and `paragon/chargen` made the hero for all six origins; each origin's first area loaded with its opening cutscene or conversation (see "Origins") | the chargen screens themselves were not played (the GUI is Paragon's stand-in) |
| Mage origin: Tower, the Harrowing | reached, plays | intro cutscene, Greagoir's and Irving's conversation (replies listed), the Harrowing cutscene, transition to the Fade | none |
| Mage origin: the Fade | partly played | Mouse's and Sloth's conversations through all their branches; walk across the area; a spirit-wolf ambush killed the level-1 hero | the demon fight itself not played; the death screen (Load Last Save, Load Game, Quit) appears and works; no auto save was offered. Not blocked: a mage needs its spells used (no spell was chosen by the driver beyond Arcane Bolt) |
| Other origins | first area reached | dwarf noble: bdn120 palace with a conversation open; dwarf commoner: bdc210 home with a conversation; human noble: bhn100 Cousland with a conversation; city elf: bec110 with a conversation; Dalish: bed100 clearing, free | nothing played beyond the first minute |
| Ostagar: the camp | reached, plays | arrival conversation with Cailan and Duncan (every line), Alistair, Duncan's task, the camp's party of Alistair, Daveth and Jory, the gate to the Wilds | none until the Joining |
| Ostagar: the Korcari Wilds | reached, plays | fights (wolves, genlock and hurlock groups, archers), the Wardens' cache, Morrigan's conversation, her walk to the hut | the hero stays in combat mode for minutes after the visible enemies are dead (Blocker 5); the cache does nothing until Morrigan is talked to |
| Flemeth's hut (first visit) | reached, plays | Flemeth's conversation to the end, then back to the camp with the treaties | none |
| Ostagar: the Joining | reached, plays | Duncan's talk with the three blood vials (given by `paragon/give`: the vials' pickup was not played), the Joining cutscene, Duncan's and Alistair's post-Joining lines | BLOCKED after it: Blocker 1 |
| Ostagar: the meeting, the tower (pre410-440), the battle, Flemeth's rescue | not reached | pre410 loads empty (no party, no events from a bare travel); pre100 night and pre211 load | Blocker 1 and the missing plots; the rest was not tried |
| Lothering | reached from a Paragon save | the old save loads in place; Bodahn's conversation opens by right click; a bandit fight begins at once | the exits to the chantry and the Danes' refuge did not open while the fight went on (Blocker 5); the main way out is the world map |
| The world map | reached, travels to the camp | opens with event 1005 on #module; a click on the camp's pin (Lothering to the camp) travels and loads the camp, party-camp conversation begins | the main pins (tower, Redcliffe, castle, Orzammar, Dalish camp, Denerim, docks) are at status 3 and a click on one raises "Now that the game is over, you may continue ... downloadable content" (Blocker 2, #112) |
| The camp (Redcliffe road) | reached | cam100 loads from the map and from a save | party-camp conversation opens on its own |
| Circle Tower | loads only | cir100 docks, cir200 tower, cir300 fade loaded by travel, empty of events | the chain needs its plots; no save of its start |
| Redcliffe and the Urn | loads | arl100, arl200 (save of after the siege), arl101 night; Urn village, temple, mountain top from saves, party present | the siege night and Connor's chain not started; Redcliffe conversations in the saves are done |
| Brecilian forest and the Dalish camp | loads | the camp (many Dalish, werewolves), the forest's two halves, the lair of the undead, from saves | Zathrian: a conversation with no line left |
| Orzammar and the Deep Roads | loads | pass, commons, the Assembly chamber, Anvil of the Void, Dead Trenches from saves; party with Oghren | the Assembly's and the paragon-trial chains not started |
| Denerim (the build-up) | loads | market, the fort, the Landsmeet chamber from saves | Denerim's event scripts are the sweep's #5 |
| The Landsmeet | reached, plays, STALLS | doors used; the opening cutscene; the full conversation (about 330 lines, nobles' arguments, Loghain's replies) to its end | after the conversation the big fight does not start: Blocker 3 |
| Battle of Denerim | reached, plays in part | cli410 gates (the messenger's reply moves the story on): cli800 palace district with the Riordan's death cutscene, the ogres and genlocks fight begins; cli200, cli210 floors load from saves | combat does not end; the hero's attack commands did not advance (Blocker 5); fort floors not played |
| The Archdemon | reached as an area and a cutscene | cli220 roof loads, the intro cutscene (70 actors, 36 figures) plays, the archdemon creature stands at its place | the fight not tried; the sweep's script argument-count error on cli220cr_archdemon stays |
| The end | reached as areas | epi100 coronation cutscene plays; epi200 funeral cutscene and Anora's speech play (long); epi300 and cam900 (post-campaign) load from saves | the ending slides and credits were not seen |

## The blockers, ranked by how much of the story each stops

1. After the Joining the hero, Duncan and Alistair stand at the Ostagar area's origin (about (-8, -3) in the game's coordinates), in the void, and the camera with them (screenshot `scratch/pt/shots/ctrl.png`: Duncan and Alistair hanging in a blank sky). Seen twice (the live game, and a Paragon save made right after, `camp_joined`, which loads in the same state). The post-Joining cutscene and its lines warn each time "line cut: no stage pre100st_joining_ritual_2 in the area" and "... no stage pre100st_post_joining in the area", and the line cuts log "stage Vec3(0.0, 0.0, 0.0)": the cutscene's actors are put on a stage that is not found, at the origin, and are not put back. Talking to Duncan then opens and ends at once; the meeting trigger (pre100tr_meeting_area) cannot be reached by a hero who has to walk in from the origin (the walk grid does reach the camp from there, by a long way round and through ground at z -60, but it is not the game's way). This stops everything after it in the prologue: the meeting, the tower mission, the battle, Duncan's death, Flemeth's rescue, the whole of the road to the world map. Where to look: cutscene.rs's stage lookup for `pre100st_joining_ritual_2` and `pre100st_post_joining` (their `.stg` resources are in the install: `pre100st_meeting`, `pre100st_strategy_meeting` are in the camp's rims; the joining stages may be in another file) and where an actor goes when a cutscene ends.
2. The world map does not unlock the main quests (#112): in a Paragon game the pins of the Circle tower, Redcliffe village and castle, Orzammar, the Dalish camp, Denerim and the docks stay at status 3 (the pins are `wml_wow_tower`, `wml_wow_redcliffe`, `wml_wow_red_castle`, `wml_wow_orzammar`, `wml_wow_dalish`, `wml_wow_denerim`, `wml_wow_docks`); only Lothering, the camp and Flemeth's hut are 2. A click on a status 3 pin raises the post-campaign popup ("Now that the game is over, you may continue to experience further adventures through downloadable content ...", popup row 4): so the pin's click script reads a game-over state, or status 3 is not what the script sets for a pin not yet open. Without the unlocks no area after Lothering can be played in order. Tested: `paragon/pin` of a status gave nothing to click (the popup shows over the map until closed; closing the popup with a click on OK at the window's middle did not return the map in the one try). Reading to do: the scripts that set the pins (the plot flags of Lothering's end, `cam000`, `mnp000pt_main`), and the status values.
3. The Landsmeet's big fight never starts: after the conversation ends (to its `LANDSMEET_BIG_FIGHT` flag), `den600pt_bigfight` logs "den600pt_bigfight at 0x8cde: a string wanted, Int(0) found" on `DEN_BIGFIGHT_LOGHAIN_JOINS`, then `QuickMove failed - mp_den220cr_alfstanna_0 is not a valid waypoint`; Loghain's boss object (`den600cr_loghain_boss`, team 407) stays active with no command, the guards stand, the game returns to free mode (gameMode 0) with the hall as it was. The chapter's end (Loghain's duel or the fight, the gate to the final battle) is not reached. The VM error is the first thing to read (the string argument it wanted, in the script at that offset); the waypoint name `mp_den220cr_alfstanna_0` is not in the area. The driver's first-reply policy took the arguments' bad path (LANDSMEET_LOST, PC does not challenge): the duel route was not tried, so the stall may be that route's alone.
4. Combat mode does not end, and nothing else is possible in it: in the Wilds and Lothering and the palace district, the status stays at gameMode 1 (combat) for minutes after the visible enemies are dead or out of reach; some creatures keep `combat_state` 1 with `ai_level` 2 and no command (in the Wilds five stealth genlock rogues, in the palace district the crossbow genlocks). In Lothering, with combat on, `paragon/use` of the area transitions `lot100ip_to_danes_refuge` and `lot100ip_to_chantry` ran the use script (the hero walked to the door) and no transition followed; the same call with no combat (the camp's `pre100ip_to_wilds`) worked. Whether the game blocks area transitions in combat is not read (inferred); that the combat never ends when the visible enemies die is likely a fault in the combat-state bookkeeping (enemies that never perceive the party). The hero's own attack command, sent by the remote, did not move the hero in the palace district's fight (the party fought without it).
5. Not the engine's blockers but costs to play: the tutorial popups. A queue of four ("Combat Basics - Mage", "Friendly Fire", "Controlling Party Members" and the like) sets the status paused and the game stops until the head is consumed; the remote's `paragon/tutorials` consume clears it. With the interface up, the box's own close button (the cross at its corner) was not clicked, so whether a player can dismiss them is not shown here.

Ranking by chapters stopped: 1 stops the prologue's second half and with it everything; 2 stops every main quest after Lothering (the whole middle); 3 stops the Landsmeet and so the final battle's approach; 4 slows or blocks every fight and every exit used in combat.

## The smaller faults seen on the way

- The Joining's line cuts and the camp's other stage warnings (above); also `no stage 3p_1_perth` style warnings from the sweep (#11 there) are the same kind.
- A bare `paragon/travel` to an area arrives at the origin with the warning "no waypoint"; for a placed area that is the void (the Joining's strand is the same state).
- The first `paragon/talk` that opened a conversation in the Fade left the game paused for the first line (status `paused: true`); an unpause let it play. The remote's own pause, or the game's (a conversation pauses on opening?) not told.
- A tutorial's text uses placeholders with the HUD's strings (the `<LeftClickDefault/>` and `<PauseKey/>` markers are not resolved in the `paragon/tutorials` answer; the box on screen was readable).
- The hero's name in the quickbar's name line shows "null" after a load of the Paragon save `camp_joined` (the bar above the map's "null" is #170; this is the same word on the hero's name line).
- Shale (an add-in's party member) draws no body: "the template's appearance has no row of apr_base" (appearance 10100), logged on every load of an area where she is in the party.
- Weapons and shields without their prop on the body (`w_gax_dsgaa_0`, `w_axe_dsaxa_0`, `w_shd_*`: "the body has no prop10/prop11"), as the sweep's #9.
- Bevy's "Entity despawned: the entity ... is invalid" error on a despawn command, 33 times in one session of loads (as the sweep's #16 for one area).
- The visual effects table has no row 105411 ("visual effect 105411"), seen in the Battle of Denerim.
- The first status of a game started with PARAGON_NEW_GAME and no area logs three "no resource .arl" warnings for the empty area name.
- The Wilds' blood vials: the pickup was not played, so whether the darkspawn corpses give the vials is untested (`pre200im_darkspawn_blood` was given instead).
- A winit panic took the game down once ("Invalid monitor handle", the machine's display went away): the machine, not the game, but the run died without a trace in the remote.
- The remote's own: `paragon/input` with press and release in two calls did not click (a tap in one call did); the right click's old no-effect was the known one, 88d12a7's right click works on a person; after `paragon/setposition` the follow camera stays where it was.
- The interface's start logs "Character ID collision: Tried to register ID 6 twice" and a "Failed to parse URL gfxfontlib.swf" from Ruffle at each movie open, harmless in play.

## Origins (what each first area showed)

| origin | first area | seen |
|---|---|---|
| mage | bhm500 tower, then bhm600 fade | intro cutscene, Greagoir, Harrowing, Fade; Mouse, Sloth conversations |
| dwarf noble | bdn120 royal palace | a conversation open on arrival |
| dwarf commoner | bdc210 players home | a conversation open on arrival |
| human noble | bhn100 castle Cousland | a conversation open on arrival |
| city elf | bec110 players house | a conversation open on arrival |
| Dalish elf | bed100 forest clearing (a save of its second area, bed110 ruins, also loads with Tamlen as party) | free on arrival |

## What to do first

Update (2026-10-24, #238): blocker 1 was not where the Joining's actors go but the loot click. A right click on a dead creature with a lootable body bag did nothing in Paragon, so the Wilds' blood vials could not be looted; the sweep's `paragon/give` hid that, and giving them after Morrigan's escort sent the party to the day camp, which has no Joining stages (the escort takes it to pre100ar_kings_camp_night only with the blood held). Fixed: the corpse's click uses its bag. A replay must loot the vials (or give them before the escort). Played: the escort lands in the night camp, the Joining plays on its stages, the meeting with Cailan, Loghain and Duncan follows.


1. Blocker 1: where the Joining's actors go (it stops the prologue and so everything).
2. Blocker 2: the pin unlocks (#112), so the road is open.
3. Blocker 3: the Landsmeet's VM error, then the duel route.
4. Blocker 4: the combat's end, then the transitions in combat.
5. With 1 and 2 done, take a new playthrough from the Ostagar camp with the same driver: the Wilds to Flemeth works already, so the next stops are the tower, the battle and the road after.

## Leg 2 (from the meeting, 2026-10-24)

Branch playthrough2 at b848255. One Paragon (port 15816) on the worktree's build with the remote control, the add-ins' local dump, PARAGON_SAVES a scratch folder (`scratch/pt2/saves`; the new saves there: `tower1_combat`, `lothering_after_fight`, `camp_arch1`, `redcliffe_chantry`, `dalish_camp`, `ambush_fight`). Start: `after_meeting` (the night camp after the meeting). Screenshots in `scratch/pt2/shots/` (s0 to s42). Played through `paragon/input` (the right button walks, talks, attacks, loots; the left selects and presses the HUD; W; the wheel and the camera by `paragon/camera`), conversations by `paragon/dialogue` and `paragon/choose` (the first reply each time, the last only where noted). The hero of the start save is a low-level mage already marked immortal (`immortal: 1` in its state, from the save), so no death stopped a trial. The keys 1 and 2 cast only in the order key, then left click on the target.

The short answer: the story now plays from the meeting to the world map and into three of the quest chains' first areas, with the controls, but not without help at three places (the tower gate, the party that never forms again, and every fight being a lone mage's). The prologue ends where it should: Flemeth's hut, Morrigan joins by the plots, Lothering, the camp, the map with the main pins open.

### The chapters, continued

| chapter | result | how far | at the stop |
|---|---|---|---|
| The night camp after the meeting | reached, plays | Cailan's charge cutscene (`pre100cs_cailan_charge`, 174 s, with its movie and voice lines) fires on walking out past (569,460); the bridge attack, the ballistas and the soldiers' barks run; the dying guard arrives (`PRE_BEACON_GUARD_ARRIVES`, `GUARD_SPOKE`), his conversation plays with its line cuts, the guard joins the party | the way to the tower: Blocker A |
| The tower gate and the road to the tower | BLOCKED, passed by `setposition` | `pre100ip_tower_gate_closed` used (a click did not pick it): `PRE_GA_PC_OPENING_TOWER` is set, the closed gate goes inactive and `pre100ip_tower_gate` active | the opened gate still blocks the walk: ground clicks beyond it are accepted and the command ends at once, the followers' move orders stay "Moving" behind it. Passed by putting the hero at (614,301,5); the ramp to the tower's door then walks by clicks |
| Ostagar tower level 1 (pre410) | reached, enters with the party | `use` of `pre100ip_to_tower` (a click on the door did nothing: "no walkable ground under the cursor"): the area loads with the hero, Alistair and the two soldiers at the stairs | the first room's genlock and hurlock groups: Blocker B (the followers fell, the hero alone cannot win, and "Cannot do this while in combat" stops the stairs `pre410ip_to_tower2`). Left by `travel` to level 4 |
| Tower level 4, the beacon | reached, plays | `pre440cs_ogre` plays on arrival, the ogre fights the party (the soldiers hit it, it dies: `PRE_BEACON_TOWER_OGRE_DEAD`), `use` of `pre440p_beacon` lights it and `pre440cs_betrayal` plays (162 s, the movie `betrayal.bik` and its voice lines) | none after it; the cutscene's own flags (`AFTER_BEACON_CUTSCENE`, `AFTER_RESCUE_CUTSCENE`) are true |
| The battle and its loss | not played as an area | the betrayal cutscene is the loss; no battle area is entered, the game goes from the cutscene straight to Flemeth's hut interior | not checked against the exe |
| Flemeth's hut, the rescue | reached, plays | Morrigan's waking conversation, Flemeth's conversation (a full run to its end, 48 lines), the exit; outside, Flemeth, Alistair and Morrigan's conversations (about 150 lines: the army, the treaties, the paths), Morrigan's joining ending sets `PRE_GENERIC_PRELUDE_DONE`, `WIDE_OPEN_WORLD_START` and the open plots of Orzammar, the Dalish, the Circle and Eamon | Morrigan is not in the party afterwards (Blocker C); the stage `pre200st_flemeth` is not in the interior (15 warnings) |
| The world map, first opening | reached | `use` of `pre210ip_exit` opens it; its pins then: Lothering, the camp and Flemeth's hut 2, every main pin 3 | none |
| Lothering | reached from the map, plays | the Loghain cutscene on arrival (`mnp100cs_loghain_event_1`, 115 s), the bandit leader's conversation, the fight (the leader surrenders and then fights on), the party-camp conversation (Alistair, Morrigan: about 40 lines) | the fight takes 15 minutes: the lone mage's staff does 1 damage a hit (Blocker B); combat did end by itself here (game mode 0 once the last bandit fell), unlike leg 1 |
| Lothering's exit | reached, with a skip of the walk | the exit is the world map trigger `wmt_wow_lothering_north` at the road's north end (252,420), 290 m from the arrival; walking it by clicks and keys did not finish (probes stop at the chantry yard, 10 minutes for 60 m), so the hero was put at (252,410) (`MAIN_LOTHERING_PC_CROSSED_LOTHERING` was set by it) and walked the last 9 m; `use` of the trigger asks "Gather your party and venture forth?" and Yes loads the camp | the chantry and the Danes' refuge doors were not tried |
| The camp (dream, `cam104ar_camp_arch1`) | reached, plays | `mnp100cs_archdemon_event_1` and `arch_wakeup`, Alistair's conversation (35 lines) | the party picker is empty (Blocker C) |
| The world map, the main pins | reached | with Lothering left through its trigger, the pins of the docks, the Dalish camp, Denerim, Redcliffe village and Orzammar become 2; Redcliffe castle, the tower, Ostagar, the Korcari wilds and Blight 2 stay 3. So leg 1's Blocker 2 (#112) is not a fault of the pins: they wait for Lothering's exit | every map leg to a main pin that was walked (4 of 4: Redcliffe twice, the Dalish, Orzammar) gave a random encounter (Blocker B) |
| Redcliffe village and the chantry | reached, chain starts | the map's leg gave `ran270` then `ran300` (ambushes, solo, 10 to 15 minutes each); then `arl100ar_redcliffe_village`; a right click on Tomas takes the hero to Teagan in the chantry (`arl110ar_chantry`), whose conversation sets `ARL_SIEGE_PREP_PC_BROUGHT_TO_TEAGAN` and `COD_CHA_EAMON_SICK` | the siege night and the castle (pin 3) not tried |
| The Dalish camp | reached, chain starts | `ran230` (bandits, solo, 15 minutes), then `ntb100ar_dalish_camp`: Zathrian's conversation opens at once and plays to its end (75 lines), `NTB_MAIN` flags 2 and 3 set (the Witherfang quest) | the forest not tried |
| Orzammar | loads only | `travel` (no waypoint): the area loads at the origin, nothing around; the map's leg to it (the arch icon) ended in `ran300` and was not fought | the chain not started |
| Denerim | loads only | `travel`, same | not started |
| The Circle (docks) | loads only | `travel`, same | not started; the tower pin stays 3 |
| The Return to Ostagar offer (the orange tree pin of the map) | reached | `kco000ar_offer` loads, Elric's conversation opens with its four action replies (empty line text) | an add-in's, outside the main story |

### The blockers, ranked by how much story each stops

A. The opened tower gate still blocks the walk (stops the tower, the beacon, the betrayal, Flemeth: the whole prologue's second half). After `PRE_GA_PC_OPENING_TOWER` the closed gate (id 2023) is inactive and the open gate (2024) active, both drawn, but the way stays shut: a ground click beyond it picks a point 15 m ahead and the command ends with no move; the guard and Alistair stand behind it at (604,300) with a queued move. Where to look: how the walk grid takes a placeable's footprint (walkgrid.rs, the `PathBlocker`/`Covers` notes at lines 134 and 172) when the placeable's state or activity changes, and the placeables `pre100ip_tower_gate_closed` and `pre100ip_tower_gate` (appearances 220 and 219). Also: a click on these two, on the transition doors and on the world map trigger is not picked (the log says "no walkable ground under the cursor"); only `paragon/use` reaches them. Objects of the `ip` kind with no mesh may have no pick shape.

B. Combat is a lone mage's grind and the party never fights. (1) From the tower's first room on, Alistair and the two soldiers fell at the first ambush (portraits with skulls, an effect 14001 on them, `ai_level` 1, no command) and did not rise until the next area; the hero alone with a staff did 1 damage a hit (`total damage dealt` rises by 1.0 a hit) against 13 enemies, and "Cannot do this while in combat" stops the stairs. (2) After the prologue the party is only the hero (Blocker C), so each map leg became a solo fight: 4 of 4 legs to main pins raised a random encounter, each took 8 to 15 minutes by the controls (the loop: key 1 or 2, left click on the enemy). (3) Combat ended by itself each time the last enemy fell (leg 1's combat that never ends did not recur in these fights), but after the forest ambush the party's selection was lost: the name line reads "null", the quickbar is blank and `paragon/party` says `controlled` 2130706432 with an empty selection, so use orders and the camera did nothing until the hero's portrait was clicked. Not settled whether Escape (sent to close windows) caused it. Where to look: the followers' deaths in the first room (traps? the archers: `genip_tripwire_wide` at (-5,19)), the staff's damage, the random encounter's chance (the original's table of chances by distance), the selection after a fight.

C. The party cannot be formed after the prologue. Morrigan's recruit plots are set (`GEN_MORRIGAN_RECRUITED`, `GEN_MORRIGAN_IN_PARTY`) and her conversation says farewell to Flemeth, but `paragon/party` lists only the hero and Alistair, and after the Lothering camp visit only the hero; the party picker (game mode 12, from the camp's exit) shows the hero and three empty circles with no roster, and Accept leaves the hero alone. This is what turned every later fight into a solo one. Where to look: the picker's roster source, the `follower_state` of Alistair (1) and Morrigan (none), how the plots `GEN_*_IN_PARTY` reach the roster.

D. Walking a long road by the controls is slow and brittle: Lothering's 290 m exit was not finished (a probe click on Alistair opens his conversation; the follow camera sits inside walls in tight places; the remote's `pitch` is measured from straight down: 85 is the flat view, 30 looks nearly down). Not a story blocker; the skip was one `setposition`.

### The smaller faults seen

- `line cut: no stage pre200st_flemeth in the area` 15 times in Flemeth's hut interior (the stage is in the exterior's file).
- The hut interior is drawn black from the follow camera (the camera sits outside the walls: only the door shows), the HUD reads "null" and the quickbar is empty after the interior's load (screenshots s22, s23).
- Hair in close-ups (Alistair, the hero, the conversation camera) is faceted shards (s21, s24).
- A bare `paragon/travel` arrives at the origin ("no waypoint"): Redcliffe village, Orzammar, Denerim and the Circle docks load empty there. The map's travel names a waypoint (`wmw_red_west` for Redcliffe); the others' names are in no note, and the tool should take them from the map's pin table.
- A right click meant to attack hit a body bag lying in front of the enemy three times: it loots, the corpse and inventory windows open and pause the game (mode 3) until closed.
- `Entity despawned` errors on despawn commands, 4 in this leg, at area changes.
- 7 terrain textures `ter_dirtrock_*` missing in every outdoor area; two `ost*d_*_ll.mmh` missing in tower level 1; 7 `*_ep1_*` scripts with no readable copy at the start; the offer area's ambience event missing.
- The tutorial popups (Combat Basics, Sustained Abilities, Injuries, Inventory, Area Map, Party Camp, World Map) keep coming and pause the game; `paragon/tutorials` consume clears them.
- `paragon/talk` opens a conversation that ends at once when its lines are spent (Duncan after the meeting, Alistair at the gate) and the dying guard only barks; `paragon/use` while the selection is lost answers an object id and does nothing.

### What to do next

1. Blocker A (the gate), then the tower floors 1 to 3 with a working party: this leg went from the first room to level 4 by `travel`.
2. Blocker C (the party picker and the roster), then B's followers falling.
3. Replay from `camp_arch1` for Orzammar, Denerim and the Circle through the map with a party; Redcliffe's siege and the Landsmeet (leg 1's Blocker 3) are the next chains.

## Leg 3 (the main quests, 2026-10-24)

Branch playthrough3 at master 1a5e80f, one Paragon (port 15816) on the worktree's build with the remote control, the add-ins' local dump, PARAGON_SAVES a scratch folder (`scratch/pt3/saves`: the two start saves, and new `night_start`, `night_stall`, `circle_l1_fight`, `fade_weisshaupt_fight`, `forest_werewolf_fight`, `lady_after`). The hero is the earlier legs' low-level mage, solo (the party never forms: leg 2's Blocker C; here only Wynne joined, in the Circle). Conversations by `paragon/talk`, `dialogue`, `choose` (the first reply each time, so the story took its default branches); doors and map triggers by `paragon/use` (the hero walks to them), long walks by `paragon/command` move; the party picker's Accept by a left click through `paragon/input`. A scout's pass: nothing was fixed, and no plot was written except where a row says so.

The short answer: every quest starts and its first conversations play, but none is finished. Redcliffe stalls in the siege night (nothing advances the siege script), the Circle and the forest stop at the first fight a lone mage cannot win, and Orzammar plays its conversations but its chain was only started. A bare `travel` to an area with no waypoint leaves the hero at the origin (the void), so every area not entered by play needed a `setposition` or a `talk` that walks the hero.

### Redcliffe (from `redcliffe_chantry`)

| step | result | notes |
|---|---|---|
| Teagan in the chantry | reached, plays | his menu has no "ready" line; "I'll see what I can do" ends it; the chantry door (5005) leads to the village |
| Murdock and the repairs | reached, plays | his conversation sends the hero to Owen |
| Owen (the blacksmith) | reached, plays | the door `arl100ip_door_owen` speaks locked: "Break the locks" opens it, `arl120ar_blacksmith` loads, Owen agrees to repair for the promise to find Valena (`arl100pt_siege_prep` flag 15 stays false afterwards) |
| Perth, Dwyn, Berwick, Lloyd | reached, play | Perth's menu loops until "Carry on" is chosen; Berwick's lines warn "no stage stage_arl150_berwick" and put the hero at the stage's origin (1.6, 0.4) for a moment |
| The castle door in the daytime | reached out of order | `arl100ip_door_castle` works before the night: it loads `arl200ar_redcliffe_castle` with the gate shut (the lever lies beyond the gate wall) and every creature inactive; the way back works. In the game the castle is closed until after the siege (inferred from Owen's "no one can get into the castle right now") |
| "Ready, wait for sundown" (Murdock) | reached | `arl100cs_sunset` plays, `arl101ar_redcliffe_night` loads, combat begins at once at the windmill |
| The siege night | BLOCKED | the first wave dies to the lone hero and the militia; then 4 undead stand on the castle road (341,380) with commands flipping 13 and 1, the hero and Perth stop at (327,348,33) behind the burning windmill barricades, the militia stand in the village. The siege script only polls (`SIEGE_OVER`, `START_SECOND_WAVE`, `START_WINDMILL_FLANK_ATTACK`, `MID_BATTLE_CONVERSATION`, `PLAYER_RETURNS_FROM_SIEGE` all 0); talks to Murdock, Perth, Tomas and militia_1 open and end with no line; no WARN or ERROR is logged. Setting `START_SECOND_WAVE` by `paragon/plot` spawned 15 undead that then stand still; setting flags 0, 30 and 31 changed nothing |
| The castle and Connor (`travel` to `arl220ar_castle_main_floor`) | partly | the area loads; Connor, Isolde, Teagan and Valena's conversations play (about 80 lines, the demon's offers, the "attack" branch) and end in a cutscene whose lines warn "no stage 2p_200_connor_fight"; the fight and Connor's fate were not reached |
| The choice that leads to the Circle (Eamon, the castle's Fade) | not reached | |

### The Circle Tower (docks by `travel`, then by play)

| step | result | notes |
|---|---|---|
| The docks, Carroll the boatman | reached, plays | hero put at (107,227) by `setposition`; Carroll refuses, then with the Grey Warden reply and Greagoir's name he offers the crossing; `cir100cs_into_the_tower` plays and the tower loads |
| Tower level 1: arrival, Greagoir | reached, plays | `circle_enter`, Greagoir's conversation (the Right of Annulment, his pledge) to its end |
| Wynne and the barrier | reached, plays | her conversation ends in the party picker (game mode 12; it lists Wynne only, no roster; a left click on Accept at (797,766) closed it) and Wynne joins; the stairs `cir200ip_to_level_2` first walk to the barrier door, where Wynne's conversation removes it |
| Level 1's hall: abominations, rage demon | BLOCKED | the hero alone (a staff, 1 damage a hit) fights about 12 abominations and a rage demon for 15 minutes, 2 demons left; Wynne fell at once (skull portrait) and stays at (-31,13); the walk to the stairs is accepted but no transition while in combat; setting the demons' health to 0 with `paragon/property` (7, kind 3) did not kill them. Save `circle_l1_fight` |
| Levels 2, 3, 4 (by `travel`) | load | level 2: Owain's conversation opens on arrival and plays (blood mages, the Litany); level 3: the sacrificial tranquil mages; level 4: Cullen, the desire demon and templar, the Sloth demon placed; the barriers between were not played |
| The Fade (`cir300ar_fade`, `cir360ar_sloth_demon`) | reached, plays | Niall and an apprentice in the Fade; the Sloth demon's conversation (talk to `cir300cr_sloth_demon`) ends by moving the hero into `cir350ar_fade_weisshaupt`, alone (the party is left behind, as the game does) |
| A Fade realm (Weisshaupt) | BLOCKED by a fight | Duncan's conversation ends in a fight against two wardens and Duncan; the hero is down (red screen) and nothing dies in minutes. Save `fade_weisshaupt_fight`. The other realms were not visited |
| Uldred (the tower's top) | not reached | |

### The Brecilian Forest (from `dalish_camp`)

| step | result | notes |
|---|---|---|
| The camp | reached | loads in place from the save; the exit `wmt_wow_dalish_to_forest` at (320,272) loads `ntb200ar_brecilian_forestnw` at once, no map prompt |
| Deygan, the wounded hunter | reached, plays | the first reply "take the hunter back" runs Mithra's lines; the hero stays at the forest's start afterwards |
| Swiftrunner's ambush | reached, BLOCKED by the fight | the conversation (the werewolves speak) ends in a fight against 8 werewolves, minutes, mode 1 throughout; the lone hero does not win. Save `forest_werewolf_fight` |
| The lair of the werewolves, the Lady (`travel`) | reached, plays | about 40 lines (the curse, Zathrian, Swiftrunner, "bring him here"), then combat mode 1 after the default branch; the way back was not tried. Save `lady_after` |
| The ironbark, the grand oak, the undead lair, Witherfang | not tried | |
| Back to Zathrian | not tried | |

### Orzammar (by `travel`)

| step | result | notes |
|---|---|---|
| The pass `orz100` | loads | many conversations present (Faryn, Ahren, the warden hunter) |
| The commons `orz200` | loads | `orz200cs_guardsmen_fight` plays on arrival (a skip returns the game to mode 0 at once); the hero is at the origin; about 25 conversing people |
| The Assembly `orz340` | reached, plays | Vartag's conversation (the treaty, Bhelen, the promissory notes for Lady Dace and Lord Helmi) to its end |
| The Proving `orz260` | loads | Piotin's `talk` opened and ended with no line; no contest entered |
| Slums `orz400` | loads | the Carta door, Rogek and others present; the dust town chain not started |
| The Deep Roads (`orz570`, `orz550`) | not played | the one `travel` to `orz570` did not leave the slums within 45 s and was not retried |

### The blockers, ranked by how much story each stops

1. The Redcliffe siege night does not advance (it stops Redcliffe, Connor, Eamon and the story's way to the Circle). The windmill wave dies, the script's polled flags are never set, the militia and Perth stand idle, 4 undead loop on the castle road. Where to look: who sets `ARL_SIEGE_START_SECOND_WAVE`, `PLAYER_RETURNS_FROM_SIEGE`, `MID_BATTLE_CONVERSATION` (the plot assists on `arl100cr_militia_1`, `arl101ip_fire_target`, the commands 13 and 1 of `arl101cr_undead`), the walk grid at (327,348,33) against the burning windmill barricades, and the conversations that open with no line for creatures on `arl100cr_village_defender`. Save `night_stall`.
2. A lone mage cannot win any scripted fight (leg 2's Blocker B, met four times here): the Circle's first hall, a Fade realm, the forest's werewolves, the Lady's end. The staff does 1 damage a hit and the party does not form (Wynne, the only follower of the leg, falls at once). Stairs refuse in combat, so these fights also shut the quests' ways on. With the party picker's stage (master d2b57f3) and a real party this may move; untested here.
3. A bare `travel` and the stage-less cutscenes put the hero and actors at the origin: Redcliffe's castle, the Circle's levels and Orzammar's areas arrive in the void and need a `setposition`; lines for `2p_200_connor_fight` and `stage_arl150_berwick` warn "no stage" and place actors there.
4. The party picker after Wynne's join lists only her, no roster (leg 2's Blocker C).

### The smaller faults seen

- `paragon/load` while the launch's default area (the mage's tower) is in its opening conversation leaves that conversation running over the loaded area (Jowan's lines over the chantry); a launch on another area first avoids it.
- `paragon/choose` with a reply number above the menu's length does nothing; it also waits for the line to be spoken, so a repeated `dialogue` shows the same line meanwhile.
- A `paragon/talk` for a second creature while a conversation is open answers an owner and queues it; the lines play after the first ends (Redcliffe's castle: Connor, Isolde and Valena in one run).
- `paragon/talk` walks the hero to the creature even in another room, ending at the stage's origin after Berwick's lines.
- `paragon/use` of the village's castle door: the first call was dropped on the way (the hero stopped near the windmill, command none), the second went through.
- Terrain textures (`ter_rock01_*`) and `lak50*_ll.mmh` models missing in the Circle and the lair; the `*_ep1_*` scripts with no readable copy at every load of Redcliffe.
- The tutorial queue stayed empty this leg.

### What to do next

1. The Redcliffe siege (Blocker 1): read `arl100pt_siege` and `arl101cr_undead` against the plots' assists, then replay from `night_start`.
2. Take the party picker's stage and replay the Circle's first hall, the Fade realms and the forest's ambush with a real party; if they still stall, the combat itself (damage, the down state) is the next reading.
3. Walk the Orzammar chain by the map (gates, Dace and Helmi, the Proving, the Deep Roads) from a save with a party.
