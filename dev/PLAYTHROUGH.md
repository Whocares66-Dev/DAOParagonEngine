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

## Leg 4 (the late game, 2026-10-24)

Branch playthrough4 at master e91bbb0 plus 4fecdb2 cherry-picked (the Landsmeet's SAVEBP fix, #239). One Paragon (port 15816) on the worktree's build with the remote control, the add-ins' local dump, PARAGON_SAVES a scratch folder (`scratch/pt4/saves`, nothing saved), the profile read only (loaded in place, no write). A scout's pass over the story's late stretch, breadth over depth, nothing fixed. Start points: saves of the original game from the long-played profile, named here by slot (`Slot_N` of its 316-save character, whose descriptions name the beat). The party and plots of a save are those of a full game, so quest chains were entered at the beat the save sits at, not from their start. No plot was written; `paragon/immortal` was set once (the second Howe try). Helpers in the ignored `scratch/pt4/` (`h.py`: status, load, `drive` that answers conversations with the first reply and skips cutscene lines, `sweep.py`: load a list of saves and print area, mode, party, warnings). Screenshots there too.

The short answer: from the Urn to the credits request every chapter loads and most beats play, and the end of the story was reached by play (the Archdemon on the roof dies, the coronation, the epilogue's narration, `EPI_JUMP_TO_CREDITS`). The stops are one crash (Howe's dungeon fight), three scripted starts that never begin (Fort Drakon's second guard, the gates' defence, the Urn's take-option), the credits that are requested and not shown, and combat mode that does not end (leg 1's Blocker 4 again). The Landsmeet's big fight now starts (#239 fixed), and the party loses it in about 160 s with nobody steering.

### The Urn of Sacred Ashes

| step | result | notes |
|---|---|---|
| The road to Haven (`Slot_490`) | loads | a random encounter area (`ran510ar_hw_army_dwarves`) with the full party (Alistair, Leliana, Wynne, the dog) |
| Haven (`Slot_491`, `urn100ar_cultists_village`) | loads, plays | the guard's conversation runs with the Genitivi and Urn replies ("Perhaps Revered Father Eirik will know"), Leliana's interjection, back to the menu and out; a clean load |
| The chantry (`urn110`) | reached by `use` of `urn100ip_to_chantry` | the walk from (334,135) to (202,296) took about 2.5 minutes, the area loaded; Genitivi (`urn110cr_genitivi`) talks: "the champion who succeeded in the quest for the Sacred Urn", the expedition, the reward menu (the save is of after the quest, so Genitivi's earlier meeting in Denerim, `den270`, was not played) |
| The mountain top (`Slot_492`, `urn220`) | loads | the dragon `urn220cr_dragon` stands at (217,212,-24), active; Kolgrim's conversation present; its three transitions listed (`to_ruined_temple`, `to_wyrmlings_lair`, `to_gauntlet`) |
| The wyrmlings' lair (`Slot_497`, `urn210`) and the temple (`Slot_500`, `urn200`) | load | the temple's puzzle objects are present (`urn200ip_*`: traps, blades, wraith chamber, doors). The temple's load logs 114 Ruffle errors "Tried to instantiate a non-registered character" with 114 warnings "Unable to attach ''" (a GUI movie clip attached with an empty name) |
| The Gauntlet (`urn230ar_the_gauntlet`, by `use` of `urn220ip_to_gauntlet`, 114 s) | loads, plays in part | the guardian spirits (Brona, Ealisay, Vasilia, Havard, Cathaire, Jowan, Bryce, Shianni and the others) stand inactive in a row; Brona's riddle conversation plays (the Dreams answer gives her story); the altar's conversation (remove equipment / leave) plays |
| The Urn (`urn230ip_sacred_urn`) | SOFT STOP | `use` of the Urn walked the hero from the first door to the altar (153,-4) through every door, bridge and trial NPC with no trial played; the Urn's conversation shows "You stand before the Urn of Sacred Ashes" with the single reply "Leave the Urn alone". Its dialogue (`urn230ip_urn.dlg`: line 0 leads to line 34 with nine children) holds the party's interjections and the other replies under plot-flag conditions of the Gauntlet (plots `7FD7A773...`, `25BC6F5E...`), which the skip never set |
| Back to Redcliffe and Eamon (`Slot_9`, `arl200`) | reached, plays | `use` of `arl200ip_door_main_floor` loads `arl220` in 54 s; Eamon (`arl230cr_eamon`) stands at (31,-25): "I understand you've acquired all the allies you could?", "Let's go to Denerim now" ends in the transition to Denerim |

### Denerim and the Landsmeet

| step | result | notes |
|---|---|---|
| Eamon's estate, the arrival (`den211`) | reached, plays | `den210cs_denerim_intro` and the long scene with Loghain, Howe, Cauthrien and Eamon (about 3 minutes, every line voiced) end in free mode; the hero is alone in the party afterwards. The original's own saves at this place (`Slot_53`, `54`, `66`, `71`) list the hero alone too, so this is the game's behaviour and not a loss |
| The market, the back alley, the Arl's estate outside (`Slot_5`, `12`, `24`) | load | `den200` market (27 people with conversations), `den920` the crows' alley, `den500`; one "mmh not read" and one missing ambience event each |
| Howe's estate and dungeon (`Slot_27`, `28`, `30`, `34`, `38`) | load | `den510`, `den511` with the party and the dog; Anora's talk (`den510cr_anora`, `Slot_38`) opens and ends with no line (spent) |
| Arl Howe's fight (`Slot_30`, talk to `den511cr_howe`) | BLOCKED: a crash | the conversation plays (replies include "I'm here for Anora"), the fight begins and the game panics about 50 s in, twice, at the same moment. The log: "den511cr_howe_mage_1 changes shape: appearance 15 to 14" (skeleton `cn_wispa_0`), then bevy_ecs "Entity despawned ... in command insert<paragon::scripting::Casting>" and the panic (paragon-agent's #250). Log kept in `scratch/pt4/crash_howe.log`. The next means: `Slot_34` (Howe dead) loads |
| Fort Drakon (`Slot_39`, `41`, `50`, `52`; `den400`) | loads; the first guards play, the fight does not end | from `Slot_39` (hero, Leliana, the dog; Alistair in a cell) talk to `den400cr_front_guard_1`: "What's your business in Fort Drakon?" with three replies (Attack, Let Leliana bluff, Let the dog bluff); "Attack" gives "we're under attack!", the first guard dies and then game mode 1 stays for 195 s with the second guard (`front_guard_2`, team 102, combat_state 0) 2 m from the hero, no command, no attack, and the party's `queued` 1 with no command: the fight neither goes on nor ends (a hero attack command ends at once, talking to the guard opens nothing). `Slot_41` to `52` load with Alistair and the party back |
| The alienage (`Slot_56`, `63`; `den300`) | loads | 31 people with conversations; the party of Morrigan, Sten, Wynne and a bear; the warehouse not entered |
| The palace, the Landsmeet called (`Slot_66`, `70`) | loads | Eamon's estate (`Slot_66`): Riordan, Anora and Erlina talk spent; `Slot_70` is at the chamber's doors (`den600`) with the party |
| The Landsmeet (`den600ip_chamber_doors`, then drive) | plays; the fight now starts | the chamber's whole conversation (Loghain and the nobles, the arls' votes, Anora speaking against the hero in this save's plots) about 260 s; Loghain's "I charge Eamon, Alistair, and this Warden with treason" and Eamon's "To arms!" lead to game mode 1: leg 1's #239 error does not recur (no WARN; `den600cr_loghain_boss` and the royal guards fight). The party (level 15, four) is overrun after about 160 s (mode 2: the death screen with Load Last Save, Load Game, Quit), nothing steering. The duel branch was not reached (the first replies and Anora's turn took the lost route; the duel needs the win plots) |
| After the Landsmeet won (`Slot_71`) | loads | `den211` with the hero alone, spent talks |

### The final battle

| step | result | notes |
|---|---|---|
| Redcliffe on the eve (`Slot_72`, `cli100`; `Slot_79`, `cli310`) | loads | Sten, Wynne, Oghren with the hero; Riordan's talk (`cli300cr_riordan`) opens and ends with no line |
| The gates (`Slot_80`, `cli400ar_city_gates`) | loads, then the hero dies | loads in mode 1 with the hero and a wolf only in the party list (the others stand elsewhere in the area); with no enemy in view the hero's health runs from 151 to 0 in about 40 s: effect 310031 (kind 7) is on the hero from the save, then the death screen (mode 2). A damage-over-time effect that never ends is the guess, not read |
| The gates' defence (`Slot_90`, `cli410ar_city_gates_defend`) | loads, does not start | party of Sten, Leliana, Shale, the dog; 12 soldiers, `cli410cr_officer`; the officer's talk opens nothing; no fight in 30 s of waiting; the trigger that starts it was not found |
| The markets, the alienage, the palace district (`Slot_87`, `89`, `97`, `100`, `101`) | load | `cli700`, `cli600`, `cli800`, `cli900` with Alistair, Morrigan, Wynne and animals as party members (wolves, a bear, a giant spider); leg 1 played the palace district's fight, it was not repeated |
| Fort Drakon's floors (`Slot_102`, `106`; `cli200`, `cli210`) | load, walk | `Slot_106` (second floor): `use` of `cli210ip_to_roof` walks the hero 100 m and stops at the closed door `genip_door_tev_lrg` (322045, (63,-140)) in front of two dead genlock acolytes; `use` of the door opens it (`placeable_state` 2); a later `use` of the roof stairs ends at them with no transition, and the next one loads the roof (the double call of leg 3's castle door) |
| The roof and the Archdemon (`cli220ar_fort_roof_1`) | plays, WON | the intro cutscene (`cli220cs_archdemon_intro`, skipped by the driver); then game mode 1 with the Archdemon at (70,-30,76) standing still with no command for two minutes (health 3965, the party 25 m away; its script logged "script function takes N arguments, given M" on its first event, `cli220cr_archdemon`, and `rules_core` twice the same). A hero attack command (`paragon/command` attack) starts the fight: the Archdemon's health falls steadily, the party's AI joining, the hero's own health between 128 and 177 throughout; it dies in about 5 minutes and the cutscene `cli220cs_archdemonslain_e_f` follows |

### The epilogue

| step | result | notes |
|---|---|---|
| The slain cutscene to the coronation | plays | straight into `epi100ar_coronation` (movie `coronation_king_only.bik`) and `epi300ar_post_coronation` |
| Alistair's speech and the boon | plays | about 130 s: the speech, the boon menu (four replies), the Amaranthine grant, "What are your plans?" (four replies); `CP3_CREDITS` and `CP7_CREDITS` set; the epilogue's music tracks (`epi_end_speech`, `main`) play |
| Outside and the slides | plays | `use` of `genip_door_fer_dbl` (323596) walks the hero 60 m to the door, a guard says "I'll take you there now", then the epilogue narration runs (about 22 lines, "In the months that followed his coronation" to "This tale ended when ... sank her blade", each paragraph by the profile's plots) as a conversation with no speaker; whether the slides' pictures are drawn behind the lines was not looked at (the driver passed them) |
| The credits | REQUESTED, NOT SHOWN | after the last narration the log has "SetPlot EPI_JUMP_TO_CREDITS 0 -> 1" and "gui: start menu, credits first", then the game is in free mode in the post-coronation hall, no credits on screen, no area change |

### The blockers, ranked by how much of the late story each stops

1. Arl Howe's dungeon fight crashes the game (#250): the Casting insert aimed at a creature the shapeshift despawned. Deterministic, twice. It stops the Arl's estate and so Anora's rescue in an in-order play. Where to look: the Casting insert command in `scripting` (a handled insert), and the shapeshift's despawn and respawn of the creature entity (`paragon::level` "changes shape").
2. Combat mode does not end and scripted fights do not start: Fort Drakon's gate (the second guard neither hostile nor friendly, mode 1 for 195 s, the party idle with a queued command), the Archdemon that waits until attacked, the gates' defence that never starts, the officer's talk at cli410 that opens nothing. The same family as leg 1's Blocker 4: the enemies are not made hostile, or not perceived, by the scripts that should do it (the encounter scripts' team changes; `cli220cr_archdemon`'s argument-count error). With the hero's attack command the Archdemon fight plays and is won, so the fight itself works.
3. The Urn's take-option and the Gauntlet's trials: the doors do not hold the hero, no trial is played, the Urn offers "Leave" only. Where to look: the doors' and the spirits' scripts of `urn230` (`urn230ip_guantlet_door`, `riddle_door`, the plot flags the dialogue tests), and `paragon/use` walking through closed doors.
4. The credits are requested and not shown after the epilogue (the start menu's "credits first" only logs). The story ends in a free hall.
5. The Landsmeet's fight, now started, is lost by the party alone in 160 s (level 15, four members, no steering). Either the AI lacks something the fight needs (Loghain's boss and the royal guards are heavy) or it is the same weak party AI as leg 3's; the duel branch is untested.

### The smaller faults seen

- `Slot_80`'s hero dies with no enemy near (effect 310031, kind 7, from the save) 40 s after load.
- 114 Ruffle errors "Tried to instantiate a non-registered character" and warnings "Unable to attach ''" on the load of the ruined temple (`Slot_500`): a HUD or minimap clip with no name.
- `paragon/use` of a far transition (100 m) ends at the object with no transition about half of the time; the second call goes through (Fort Drakon's roof stairs, as leg 3's castle door).
- A conversation with a creature whose lines are spent opens and ends at once (Anora, Riordan twice, the gates' officer); `paragon/talk` answers an owner each time, so a scout cannot tell a spent talk from a broken one except by the status.
- `paragon/choose` is dropped when sent while the line still plays; a driver must send it again once the replies show.
- The same missing terrain textures (`ter_dirtrock_*`, `ter_rock*`), lightmap models (`*_ll.mmh`) and `prp_banneryellow_*.mao` in Denerim's areas; the same `*_ep1_*` scripts with no readable copy at start-up.
- Ruffle's "Failed to parse URL gfxfontlib.swf" and "Character ID collision" at every HUD open, as before.

### What to do next

1. Take #250's fix, then replay Howe's fight, Anora's rescue and the Fort Drakon chain (`Slot_30` to `Slot_53`).
2. Read why Fort Drakon's second guard and the gates' defence never turn hostile or start (the encounter scripts of `den400` and `cli410`), and `cli220cr_archdemon`'s argument-count error (the fight works once attacked).
3. Take the Urn's Gauntlet with its trial plots set by play (the doors that hold, the riddle, the trials), then the take-option.
4. Show the credits after `EPI_JUMP_TO_CREDITS`.
5. Replay the Landsmeet with the winning replies for the duel, and with a steered party for the big fight.

## Leg 5 (the main quests by the real controls, 2026-10-25)

The user, 2026-10-24: get the big items down first. From here each main quest is played with mouse clicks and keys (`paragon/input`), not the remote's shortcuts; a shortcut is named where one was needed to get past a filed blocker. paragon-agent-2's in-order run had reached Redcliffe castle (before Connor); these runs go ahead of it from saves.

### The Circle Tower (from a Paragon save at the Lothering camp; master 571fec2)

| Stretch | Played | Shortcut |
|---|---|---|
| Camp exit, party picker, world map to the docks | yes, all by clicks | none |
| The random encounter on the way (wolves) | won only by the immortal hero; the companions died in the first minute; combat never ended, so the exit refused | travel (#240, #270) |
| The docks, Carroll | yes | none |
| Tower level 1: Greagoir, Wynne, the barrier, the hall fight | yes, with Morrigan dropped by a shortcut: no picker is offered at the docks and Morrigan makes Wynne hostile | follower state (#271); travel after the fight (#240) |
| Level 2: Owain; the stairs up | Owain yes; the stairs not reached: the blood mages (team 22) were not fought, so their barriers stood, as in vanilla (#268) | travel |
| Level 3 to 4, the Sloth demon | yes; Sloth carries the hero into the Fade | travel past a stuck combat (#240) |
| The Weisshaupt dream | Duncan's conversation and fight; nothing follows | travel (#272) |
| The Fade hub | Niall's conversation; the island portals stay shut | none: stops here (#269) |
| The Harrowing chamber, Uldred | reached by travel; the fight cannot be won (he heals at about 3 HP, likely held by the skipped Fade) | travel |
| The ending choice | not reached | |

Blockers, most story first: #240 (combat never ends: every exit after a fight refuses), #270 (the party dies in every fight), #269 (the Fade's portals), #272 (the dream does not move on), #268 (the level 2 stairs: not a fault, the blood mages unfought), #271 (no picker at the docks). #240, #270, #268 are paragon-agent-2's; #269, #272, #271 paragon-agent's (fixes in the script crate reviewed by paragon-agent-2). Saves to resume: the Circle run's Paragon saves (circle_docks, circle_tower_wynne, circle_l2_arrive … circle_uldred_start), kept in the run's scratch.

### The Dalish and the Brecilian Forest (from Lyna's vanilla saves, Slot_301 on; master 94e1159)

The profile's earliest Brecilian save is already in the lower ruins (Slot_301), so the forest's first stretches (arrival, Deygan, Swiftrunner's ambush, the ironbark, the grand oak) were not played.

| Stretch | Played | Shortcut |
|---|---|---|
| The lower ruins (ntb330): the arcane horror, the skeleton rooms | yes, with the party immortal; without it the hero died in 25 s and the horror stayed whole | immortal (#270) |
| Ruins to the werewolves' lair | yes, by a click on the transition | none |
| The lair's entrance fights, the Gatekeeper, the Lady | yes; her conversation opens the shortcut | `use` on a closed door the click cannot pick (#273) |
| The top level, Zathrian (the peaceful path) | yes, by clicks; his conversation (about 60 lines) carries the party back to the lair | none |
| Zathrian's fight and sacrifice, Swiftrunner's reward | yes | immortal |
| The world map, the West Brecilian, the Dalish camp | yes, by clicks | none |
| Lanaya swears the alliance | yes: NTB_MAIN_ELVES_CURED, NTB_MAIN_ELVES_PROMISED_ALLIANCE, RAN_ACTIONS_ARMY_ELVES set | none |

Blockers: #270 (the party loses every fight; the horror's teleports leave melee chasing), #240 (combat stays on with no companion dead: once a living werewolf_core 54 m away stayed perceived for over 400 s), #273 (a closed door into an unseen room is not drawn and so not picked). The quest plays to its end with those shortcuts.

### Orzammar (from Lyna's vanilla saves, Slot_317 on; master 03cbd7d)

The earliest Orzammar save is at the gate (Slot_317); the pass gate door loads not interactive there (#274), so the run began at the Hall of Heroes (Slot_318). The party was immortal throughout.

| Stretch | Played | Shortcut |
|---|---|---|
| The Hall of Heroes, the Commons (the guardsmen's fight), the Diamond Quarter | yes | none |
| Harrowmont's estate: Dulin, then Harrowmont | yes | none |
| The Proving, all five rounds and the champion | yes | immortal re-set in the area (it is lost on loads, #270) |
| The Commons: the fanatics' fight | yes | none |
| Dust Town: the ambush, Nadezda, Rogek, Zerlinda, the house's thugs (the token) | yes | `use` on the house door (#281) |
| The Carta's hideout, Jarvia | yes; killed and looted | `use` on her locked door (#281); `setposition` out past her tripwires (#281) |
| Back to Harrowmont; Oghren joins; the party picker | yes, by clicks | none |
| The Deep Roads map, Caridin's Cross (its ambush) | yes | `use` on the exit triggers |
| Ortan Thaig: its fights, Branka's journal | yes | none |
| The Dead Trenches: the entrance fight, Kardol, the spiders, the blade hall, Hespith, the Legion altar's key and its door | yes (2026-10-25, master e5499e2); the door opened by a click high on the leaf (#281, fixed since) | none |
| The Deep Roads map to the Anvil; Branka | yes; her conversation to its end | none |
| Caridin's maze, trap 1 (the gas valves, the golems), trap 2 | yes (2026-10-25, master 352449a); the maze's stop was vanilla's gate | `use` on two valves and the trap doors the click missed (since fixed on master, to recheck) |
| Trap 3, the spirit apparatus | the run did not solve the puzzle (a spirit's kill lights its anvil, to be used before the apparatus turns; #286 read it); not a Paragon fault, to replay | `plot` flag 14 |
| Caridin, Branka's golems, the crown | yes (destroy the Anvil; Branka dead) | `talk` to Caridin once |
| Back to Orzammar: the assembly, Bhelen's coronation | yes: ORZ_MAIN___PLOT_04_COMPLETED_KING_IS_BHELEN, RAN_ACTIONS_ARMY_DWARVES | none |

Blockers: #270 (the party falls unless immortal; the flag lost on loads), #281 (doors the click cannot use low on the leaf; Jarvia's tripwires cut her room off; her entrance door will not open from inside), #274 (the pass gate not interactive from the save), #240 (two stalls, each a perceived hostile standing idle, 9 m and 47 m off; walking at it ends both). Saves to resume: the run's Paragon saves, oq_trenches_in the latest, kept in its scratch.

### The Urn of Sacred Ashes (from paragon-agent-2's real run's save after Redcliffe; master 6855be8)

Lyna's vanilla saves are all after the quest, so the run began from real_redcliffe_done (Connor dead, Eamon not woken, the quest given): a level 7 mage with Alistair and Morrigan, party immortal.

| Stretch | Played | Shortcut |
|---|---|---|
| Redcliffe castle: Isolde and Teagan give the quest; the courtyard door clicked mid-leaf | yes | none |
| Denerim: Genitivi's house, Weylon | yes | none |
| Lake Calenhad: Zevran's ambush on the way (he joins), the Spoiled Princess, the cultists' ambush | yes | none |
| Back to Weylon: his fight, Genitivi's research | yes | none |
| The road to Haven (a bandit ambush), Haven's guard, the chantry's sermon, Eirik's fight | yes | none |
| Genitivi behind the bricked doorway | stops here | `talk` to him through the wall (#284) |
| The ruined temple: the key chain, Kolgrim, the wyrmlings, the mountain top | yes (2026-10-25, master fac4722) | keys and chests opened with `use` where a click missed |
| The High Dragon | not fought: its trigger did not fire on the walk past (the quest does not need the fight); the arrival flyover plays | |
| The Gauntlet: the Guardian, the eight riddles, Jowan, the fire wall, the Urn ("take a pinch of the Ashes") | yes; its doors hold until their conversations (#248 retested) | none |
| The Gauntlet's bridge | the run did not solve the puzzle (12 floor switches; members held on them in turn make the sections solid, URN_ActivateSection, read on #290); to replay | `setposition` of the party across |
| Back to Redcliffe: the ashes used on Eamon | yes: Eamon wakes and talks | none |

Blockers, both closed: #284 (Genitivi's doorway: passes on e1799e6, a use from the nave opens it and the hero walks in), #290 (the Gauntlet bridge: the puzzle played by its rule, all four sections solid). Open: Haven's village, a long route from the arrival to the chantry stops short (paragon-agent-2). Left clicks on a follower take control of it, as in vanilla, which explains earlier "stuck" reports. Saves: the run's urn2_haven_arrive, urn2_gauntlet_riddles (at the bridge), urn2_redcliffe_with_ashes, urn2_eamon_cured.

### Denerim and the Landsmeet (from Lyna's vanilla saves, Slot_30 on; master 89a89b3, 2026-10-25)

| Stretch | Played | Shortcut |
|---|---|---|
| Howe's dungeon, his conversation and fight; the estate captain | yes; Leg 4's crash (#250) did not recur | `immortal`; `use` on the dungeon exit and one transition where clicks did nothing |
| Freeing Anora | yes | `talk` to Anora |
| Fort Drakon: the front guards' bluff, the captain, the reception and hall doors, the sergeant, the post guards | in part (to the central hall; Alistair's cell and the escape not walked) | `use` on a key door the right click missed |
| The Landsmeet: the chamber's conversation with the winning replies, the vote (lost, as the save's plots have it), the brawl, the duel (Alistair), Loghain killed, Alistair crowned | yes | `immortal`; party attacks ordered by `command`; Loghain's duel health set (the hero's attack ends after one blow, paragon-agent-2) |
| The night before: Redcliffe village, the castle fight, the messenger, Riordan's and Eamon's council | yes | `travel` from Denerim to Redcliffe (the HUD's map shows Denerim's maps, not the world map) |
| The Battle of Denerim | not reached in this run | |

Blockers: no way from Denerim to the world map by clicks after the Landsmeet (interface, to read); the party picker's Accept by the remote's input (#293); in combat, an attack order ending after one blow and the party's AI choosing targets away from the boss (paragon-agent-2). No click-walk stalled after #291. Saves: the run's ls_landsmeet_won, ls_riordan_council_done.

### The Battle of Denerim (from the Landsmeet run's ls_riordan_council_done; master fd55a2d, 2026-10-27)

| Stretch | Played | Shortcut |
|---|---|---|
| The night before: Riordan's talk with the hero and Alistair, Morrigan's offer (accepted), Alistair talked round, the ritual's cutscene | yes | `use` on the stairs up, `command` moves as the route-walker |
| The march: Denerim's City Gates, the fight there, Riordan's plan, the party picker (Alistair, Morrigan, Wynne; Accept by a click) | yes | `immortal`; `talk` to Riordan after the fight |
| The city map to the Elven Alienage, the elder's warning | yes (the pin by a click) | `use` of the gates' map exit |
| The alienage's fight, its general | yes on 58e4da0 (#296: the bashed gate now goes, its collision with it); the alienage's own exit stopped the hero short, the city map's pin by N worked | `immortal`, attack orders re-issued |
| The market district, its general and ogres | yes | as above |
| The City Gates' defence (the reserve: Sten, Oghren, Leliana, the dog) | yes on 8a856f0 (#297: a line's PLAYER is the leader, so the officer's talk no longer wakes the hero); the reserve is stationary by the area's script and was sent at the darkspawn; the messenger's report | `talk` to the officer and the messenger; reserve attacks by `command` |
| The palace district: Riordan's death, ~65 darkspawn | yes | `immortal`, attack orders; a long route refused where one existed, and an emissary inside a wall nobody could reach (#298) |
| Fort Drakon: the exterior, the main floor | yes | `setposition` of a hero sunk below the floor among body bags (#298) |
| Fort Drakon's second floor | yes on d1e2b20 (#299: the party's orders drop on leaving an area); the route round the locked door stalls at the other door's use (#300) | `setposition` past the locked door; the main floor's shapechanger attacked by `command` |
| The roof: the archdemon's intro, the fight (3965 health, about 22 minutes), the final blow (cli220cs_archdemonslain_e_f, Morrigan's ritual) | yes | `immortal`; the party's attacks re-ordered every 10 s |
| The epilogue: King Alistair's coronation, his boon (chancellor), the guard at the door, the slides | yes; the slides print `<FirstName/>` and the end shows a headless hero on char_stage (#301) | `talk` to the guard |

**The main story now plays from the night before the battle to the epilogue's last slide.** Blockers left on this leg: #300 (a door's use with both its spots barred), #298 (moves that put creatures in walls or under the floor), #301 (the end screen's text and stage). Saves: fb_market_won, fb_gates_defended, fb_palace, fb_fort_exterior_won, fb_fort_main_cleared, fb_fort_second2, fb_roof, fb_post_coronation.

## Leg 6 (Leg 2's blockers A to C rechecked on master 2224089, 2026-11-04)

Branch port-crust. One Paragon (port 15831) on that worktree's build with the remote control, PARAGON_ADDINS set, PARAGON_SAVES a scratch folder (`scratch/crust_pt/saves`). Leg 2's own `after_meeting` is gone with its worktree; the same save survives as Paragon's `real_ostagar_after_meeting.json` of the gate fix's worktree (written 2026-10-24 13:32, loads at the night camp with the hero and Alistair; the hero is a level-6 mage, not immortal this time), and the camp as `real_camp_arrive.json`. The hero walked by `paragon/command` move (long walks) and the real input (the right button, the left button on the party picker and Accept); conversations by `paragon/dialogue` and `paragon/choose`. Screenshots in `scratch/crust_pt` (s0 to s9). The numbering of the legs above this one runs 3 to 5; this one is 6 because the later legs were written in between.

| blocker | today | seen |
|---|---|---|
| A, the opened tower gate blocks the walk | does not block | from the load, a move to (569,450) fires the charge cutscene (174 s) and the dying guard's conversation (two steps; `pre100cr_soldier_dying` joins: the party is the hero, Alistair and two soldiers, s2); the closed gate (3174) is inactive and the open one (3175) active; a move order to (640,300) takes the hero through it (605,299) and the followers follow (s3), a real right click 10 m on moved him again. No `setposition` needed |
| C, the party cannot be formed | does not block | from `camp_arrive` (Lothering's camp, hero alone, Morrigan at the fire): the HUD's party button opens the picker with Morrigan, Alistair and the hero on the stage and the roster in the three circles (s5); a left click on each fills a circle (s6, s7), Accept leaves `paragon/party` with the hero, Alistair and Morrigan (follow 1, ai level 3) and opens the world map (s8) |
| B, the party never fights, the followers fall | the followers fight; the party is still wiped at the ramp to the tower | past the gate the party wins the first fight by itself (hero idle: mode 1 to 0 in 40 s, Alistair at 135 of 135, s2 to s3). At the second, on the ramp at (668,250), a hurlock alpha with a greataxe (level 3, 135 health) and the soldiers' company: the followers attack (command 1) and Alistair lands about 10 damage every 2.5 s (the stats script: his total 1811 to 1893 in 25 s); in two runs, one with the hero idle (Alistair 135 to 0 in 12 s, the hero 118 to 0 in the next 6 s) and one with the hero casting Arcane Bolt (8 a hit), the whole party was dead in 70 s and the death screen came up (s4). The "Cannot do this while in combat" of the tower's stairs was not reached |

### What is left of B

Not settled whether the ramp's fight is lost in the original too at these levels (a level-6 mage and a level-4 warrior against an alpha and a company, the original's soldiers fighting beside them: in Paragon the two Ostagar soldiers who should be at the ramp, `pre100cr_soldier_1` at (672,230) and (668,233), were dead (command 32) when the party arrived, and the `pre420ip_ballista` uses go on every 5 s with no darkspawn to hit). Two things to read before it is called a fault: how the soldiers at the ramp die (their own fight with the hurlocks, scripted in `pre100`, or the party's order of arrival), and Alistair's 10 damage a hit against the alpha's armour. Compare in vanilla by Eluvian's warp to `pre100ar_kings_camp_night` and the same walk, with an eluvian-only plugins folder; not done this leg (no second game was started).

### The ramp's soldiers (2026-11-04, a second pass)

The ten Ostagar creatures that lie dead at the ramp when the party arrives (`pre100cr_soldier_1` three times, `_soldier_3`, two `_soldier_elf_male`, the knight, the female officer and two more: ids 3415, 3620, 3634, 3639, 3652, 3659, 3666, 3671, 3763, 3899) are alive from the load on and die all in one frame, 252 s into a run, as the dying guard's conversation begins: `PRE_BEACON_DUNCAN_LEAVES_FOR_BATTLE` is 1 and `pre100pt_light_beacon` sets `PRE_BEACON_BATTLE_START` 0 to 1, then a death effect (type 7, from a script: event 27 APPLY_EFFECT, creator OBJECT_INVALID) is applied to each, the same ten in every run. So the engine does not kill them: the game's own script does, once, at the battle's start, which reads as the designers' way of laying the soldiers the darkspawn have cut down along the ramp (the dead are placed alive and killed at that moment). Paragon runs the same compiled script, so the soldiers are not meant to be alive or protected when the party gets there. The ballista soldiers' `use pre420ip_ballista` every 5 s is the script's own loop for `pre100cr_soldier_ballista`, which stands on the bridge, not at the ramp. Not compared with vanilla: no vanilla save reaches the night camp (Lyna's are all past it), and a warp there skips the plots that give this state.

### What woke the ramp group, and the party then (2026-11-04)

From the log of the staged run (load of `past_gate`, the hero walking to (668,253)): about 8 s after the load, with `PRE_BEACON_BATTLE_START` already 1, the plot `pre100pt_camp_attack` sets `PRE_CAMP_ATTACK_3_ALPHA` from 0 to 1 and a script at once orders `Object hurlock_alpha_greataxe is moving to mp_hurlock_alpha_greataxe`: a script event of the camp-attack plot (a wave, its movement marker), not a trigger walked through nor perception (the hero was still 30 m from the ramp). The group then came at the party on the ramp. The party then: the hero a level-6 mage with 168 health (133 base), Alistair 115 of 115, `pre100cr_soldier_dying` 115 of 150 and `pre100cr_soldier_join` 150 of 150, so four creatures and no one dead; their attribute and talent points were not spent (no level-up screen was used in any run of this leg; the save is from 2026-10-24's build, before the follower fixes paragon-agent-2 names, so Alistair's health there is the old 115).

### The way on, with the immortal skip (2026-11-04, build 6811431 and later)

The party was made immortal (`paragon/immortal` on the hero, Alistair and the two soldiers) from the ramp on, so the fights were played to their end without a wipe; no `setposition` was used past the ramp. Fights were left to the followers, the hero only walking toward an enemy that kept combat on for 40 s (`chain.py`, scratch). The tower's levels were taken by `paragon/use` of each stair in turn: "Cannot do this while in combat" held only while fighting went on.

| chapter | result | notes |
|---|---|---|
| Night camp, gate and the charge | played | A passes (above) |
| Ramp (the group of the alpha) | skipped by the immortal party | the fight itself is paragon-agent-2's comparison |
| Tower level 1 (pre410) | played | the party fights through five groups; from the stairs, 100 s of combat; then `use pre410ip_to_tower2` works |
| Level 2 (pre420) | played, a combat/AI note for paragon-agent-2 | Alistair's conversation on arrival. After the first fight the combat mode stayed 1 for 500 s with four genlock archers 45 m away (`genlock_sbow_*`, at (-1,41) and (-11,31)): they perceive the party and are perceived at 45 to 50 m, hold `AI_LAST_TACTIC` -4 and alternate commands 13 and 14 without moving, and "Cannot do this while in combat" stops the stairs; once the hero walked toward them they fought and died |
| Level 3 (pre430) | played | five fights, the same 40 s pattern for far groups |
| Level 4 (pre440) | played; BLOCKER FIXED (ebcb530) | the ogre (`pre440cr_ogre`) fights the party and dies of a deathblow (a sync death, 12.5 s); its DEATH event runs its script, which makes the beacon `pre440p_beacon` and the stair interactive. Before the fix the ogre's corpse was destroyed within seconds, so its DEATH never ran and the beacon stayed "not interactive" for good: the corpse list kept the ids of the earlier areas' corpses, which counted toward the limit of 20 and cut every later corpse to delay 0. Not fully settled: in one run after the fix the ogre again vanished with no DEATH (2 of 4 runs showed it vanished, with and without the fix applied at that moment; the destroy was not traced); in another run, with logging of every creature destroyed, it stayed and the beacon opened. The cause of the second path is open (a candidate: `destroy_at` set by the decay step for a corpse the limit cut, with the creature not yet counted dead) |
| The beacon and the betrayal | played | `use pre440p_beacon`: `pre440cs_betrayal` (162 s) plays, then the hero wakes in Flemeth's hut |
| Flemeth's hut, interior | played | Morrigan's conversation (about 12 lines, reply 1 each), the stage warnings of Leg 2 not rechecked |
| Flemeth's hut, exterior | played | Flemeth's, Alistair's and Morrigan's conversations (about 150 lines); on their end the party is the hero, Alistair and Morrigan (C holds) |
| World map from the hut | played | `use pre210ip_exit` opens it; the pins Lothering and the camp are 2; a click on a pin or the popup's Yes does nothing when the press and release are one input (`paragon/input` button tap with no length) or the cursor has just moved: held 0.3 s, three seconds after the cursor moved, it works (a harness or timing matter of the interface, not checked further). The tutorial "World Map" stays on screen at the right and re-queues after `paragon/tutorials consume` |
| Lothering | played, the arrival by `paragon/travel` with no waypoint (the party landed at the origin and walked back; the map's own click would have given a waypoint) | the Loghain cutscene and the bandit leader's conversation, two fights (the immortal party, 60 s and 100 s), the party-camp conversation; the 290 m walk to the exit by `paragon/command` move: 90 s, no stop (Leg 2's D does not recur by command); a third fight at the exit |
| Lothering's exit and the camp | played | the trigger's "Gather your party and venture forth?" and Yes load `cam104ar_camp_arch1`: `mnp100cs_archdemon_event_1`, then Alistair's conversation (about 35 lines); explore mode with the party of three |
| The camp's party picker | played (C above) | picker from the HUD, two clicks, Accept; the map opens |
| Skips used | the immortal party from the ramp; `paragon/travel` into Lothering (the map click's timing, above) | no `setposition` |

### What to do next

1. The ogre's second vanishing (above), then B at the ramp: whether a level-6 mage and Alistair win against the alpha in vanilla (a vanilla new game played to the night camp, or a save of one); the soldiers' fate is settled above, so only the fight's numbers are open (Alistair's 10 damage every 2.5 s against 135 health and the alpha's armour).
2. The tower's first room (Leg 2's B(1)), which this leg did not reach.
3. The world map's pins from a camp with the party (the map opened at once after Accept; no travel was tried).

## Leg 7 (from the Lothering camp to Redcliffe's siege night, master 241a8b5, 2026-11-04)

Branch port-leg7. One Paragon (port 15850, instance leg7) on a copy of that worktree's build with the remote control, PARAGON_ADDINS set, PARAGON_SAVES a scratch folder (`scratch/leg7/saves`; new saves `camp_party`, `red_arrive`, `red_chantry_done`, `red_before_siege`, `siege_start`). Start: Leg 6's `camp_arrive` (cam104, hero alone, a level-5 mage: the character record shows level 5 with the XP bar nearly full, Level Up greyed). The party by the picker (real left clicks), the world map by clicks, conversations by `paragon/dialogue` and `paragon/choose` (reply 1 each time, except Owen's door and Murdock's "ready" line, chosen), walks to people by `paragon/talk` (it walks the hero), doors by `paragon/use`. No companion was levelled: nobody had a level-up pending (Alistair 164 health, Morrigan 115, the hero 111).

| chapter | result | how far | at the stop |
|---|---|---|---|
| The camp, the picker, the map | plays | the HUD's party button, a click on Morrigan and on Alistair, Accept (the clicks need a pause between them: three in a row left the Accept unclicked), the map opens; the pin at (917,606) is Lothering, not Redcliffe (Redcliffe village is the icon at (726,694)) | none |
| The road to Redcliffe: `ran300` ambush | the unaided party is wiped in 20 s (13 leghold traps around the arrival point, hurlock alphas and a mage); with the party immortal (skip) it wins in 100 s and combat ends | the exit `wmt_rand_encounter_exit`: the first `paragon/use` ordered nothing, the second walked and left | combat balance, for paragon-agent-2 (Leg 6's B again) |
| Redcliffe village: Alistair's confession | plays on arrival (`arl100cr_alistair_origin`, about 40 lines) | none | none |
| Tomas, Teagan in the chantry | plays | `talk` to Tomas, which moves to `arl110ar_chantry`; Teagan's conversation to its end | none |
| Murdock, Owen, Perth | plays | Owen's door speaks, "Break the locks" needs a second `use` of the door to enter `arl120ar_blacksmith`; Perth's menu loops until "Carry on"; Murdock's "I am ready to make my stand. Let's wait for sundown" appears only after Owen and Perth | none |
| The siege night | plays much further than Leg 3, not finished | the sunset cutscene, `arl101ar_redcliffe_night`; the first wave; the mid-battle conversation (`arl100cr_militia_1`, fires when the party is at the windmill); `START_WINDMILL_FLANK_ATTACK`, `START_SECOND_WAVE`, `WINDMILL_PATH_UNDEFENDED` set by the script | the siege does not end: Blocker 1 |
| The castle, Connor, the Circle | not reached | | |

### The blockers, ranked

1. The siege night never reaches `ARL_SIEGE_SIEGE_OVER`. Not settled whether it is a fault or the party's weakness. Seen: with the party left at the windmill the knights, Perth, Murdock, Tomas, the drunks and all militia die in about two minutes (all their `*_DIED_IN_SIEGE` flags set) while the immortal party idles 80 m away; the undead that killed them then stand idle (combat state 0, no command, perception does not reach) until the hero walks to them, and nothing else advances. With the party sent into the village (a `command` move, skip) the first wave dies and the militia live, but the second wave of about nine undead (204 health each, one 400) is replaced as fast as it is killed: the count flips 9, 10, 9, 10 every 10 to 20 s for ten minutes (54 `arl101cr_undead` made in one session), the immortal party at 1 health fighting on. Vanilla's own record of the siege (Lyna's save 111, Eluvian `plot arl100pt_siege`): `SIEGE_OVER`, `PLAYER_RETURNS_FROM_SIEGE`, `START_SECOND_WAVE`, `START_WINDMILL_FLANK_ATTACK` set, `FIRE_TRAP_STARTED` and `INITIATE_LIGHTING_OF_FIRE_TRAP` not set, Murdock, Tomas, Lloyd, militia 2 to 5 dead, Perth and knights 1 and 2 alive. So the vanilla siege ends with losses and without the fire trap; Paragon's does not end. To read: what sets flag 0 (`arl100pt_siege`'s only SetPartyPlotFlag is the wrapper, so it is another script's WR_SetPlot), what makes a wave spawn (`arl101cr_undead` runs `cli000cr_army_ds` for its AI; the plot script's flank and second-wave handlers activate them), and whether the respawn is a script loop or Paragon re-activating. The disassembly of `arl100pt_siege` is at `scratch/leg7/siege.dis` (6661 lines); not read through. The undead's idleness may be vanilla's own (perception range), unchecked. Combat faults in it (a level-5 party against 204-health undead, the militia falling quickly) are paragon-agent-2's.
2. The random encounter between the camp and Redcliffe wipes the unaided party (Leg 2's B and Leg 6's ramp fight): paragon-agent-2's.

### The World Map tutorial

Asked: does the "World Map" panel re-queue after `paragon/tutorials` consume, and is that the interface's or the harness's? Not reproduced. The save already had `tut_worldmap` flag 0 set, so opening the map adds nothing (SetPlotFlag's tail runs only when the value changes, tutorials.rs). To make it appear the plot was set false then true by `paragon/plot`: one entry, "World Map", `allowPausing` false, shown bottom right with a close cross. A real left click on the cross (1889,903) removed it and it did not return; the harness's `consume head` on an empty list is harmless; opening the world map again (event 1005) did not queue it again. So both ways of dismissing work and nothing re-queues them here. If it re-queues in a run, the likely cause is the flag being set false and true again by something (a save load that restores the plot and a script that sets it), which would add a page each time by the game's rule; vanilla's ConsumeTutorial (0x00693630) is the same removal. Not compared with a running vanilla (Eluvian was on a save past the siege only, and was quit at eluvian-agent's request).

### Skips used

`paragon/immortal` on the three (from the ran300 fight on), `paragon/talk` and `paragon/use` for walks and doors, `command` moves in the siege, `paragon/plot` only for the tutorial test. No plot was written to pass a blocker.

### What to do next

1. Blocker 1: read what sets the siege's end, then play it with a party that can win (levelled; the hero is level 5).
2. The castle and Connor, then the Circle, were not reached.

## Leg 7, the siege's end (port-siege, master 44baa09, 2026-11-04)

Blocker 1 of Leg 7 ("the siege never reaches ARL_SIEGE_SIEGE_OVER") is not a fault in Paragon: the siege is finite and ends by itself, in about 25 minutes of play with this party. Replayed from `siege_start` (hero, Alistair and Morrigan immortal, a named skip; the hero sent at idle undead by a `command` move): the night ended, the area changed to `arl100ar_redcliffe_village`, and `ARL_SIEGE_SIEGE_OVER` (0), `PLAYER_RETURNS_FROM_SIEGE` (31), `START_SECOND_WAVE` (23), `START_WINDMILL_FLANK_ATTACK` (29) and `VILLAGE_TEAM_DEATH` (21) were set, `FIRE_TRAP_STARTED` (27) and `INITIATE_LIGHTING_OF_FIRE_TRAP` (24) clear: vanilla's record. The earlier "replaced as fast as killed, 54 made" was the second wave part way through: the waves are the army system (`cli_armies` rows 101 to 104, `cli000ar_army_deployment`, `cli000cr_army_ds`), each with a fixed total.

How it ends (read from the compiled scripts, `arl101ar_redcliffe_night`, `cli000cr_army_ds`, `cli000ar_army_deployment`, `arl100pt_siege`; the disassembly tool is `crates/daolib-sys/examples/disasm`, ids of the commands as in DAOLib dev/script_commands; the scripts' own reading is not written in DAOLib's dev/ yet, and no exe function was read, nothing was ported):
- `cli_armies` (M2DA 216) rows: 101 windmill, 12 at once, 26 in all (AREA_COUNTER_1 buffer, 2 total, 3 deaths); 102 (2 at once, 20, counters 4 to 6), 103 (6, 6, counters 7 to 9) and 104 the village, 9 at once, 36 in all (counters 10 to 12).
- The siege's tick (event 50009 to the area, handled by `cli000ar_army_deployment`) creates a creature from the army's table; the death of a soldier (`cli000cr_army_ds`, event 4) counts the army's death counter up, and while its total counter is under the army's TotalMax it counts that up and makes a replacement; at TotalMax no more are made ("ALL DARKSPAWN CREATED"). When the death counter equals TotalMax it sends event 50010 (army id) to the area; `arl101ar_redcliffe_night` sets the army's team-death plot flag of the siege (101: 14, 102: 17, 103: 19, 104: 21).
- `arl100pt_siege`, on flag 21 (VILLAGE_TEAM_DEATH) true, calls the function that delays event 50014 by 5 s to the area; the area script sets `PLAYER_RETURNS_FROM_SIEGE` and does the area transition to `arl100ar_redcliffe_village` by `arl100wp_after_battle`. Flag 0 is set after the transition (the village's scripts), not in the siege script.

Observed in Paragon (counters read through `paragon/object` on the area: ints AREA_COUNTER_n): the first wave (army 101) 26 spawned, 26 dead after about 4 minutes, the mid-battle conversation at the 26th death; the second wave (army 104) 9 at once, total rising by one per death to 36, then the buffer draining 9 to 0 and the transition. All counts and every step above behave as the scripts say, so no VM, event, team or local-variable fault was found. Time is the cost: the party kills about one undead (204 health) every 15 to 30 s; 62 are needed. In the earlier Leg 7 run the second wave stood at 28 of 36 at ten minutes.

Open, not a blocker: the undead stand idle until the hero comes near (combat state 0, no command), which makes the kill rate depend on the player walking to them; whether vanilla's perception reaches them from where they stand is not compared (no vanilla game before sundown was run; Lyna's Slot_111 is a post-game save and says only how the siege ended). Combat balance (a level-5 party against 204-health undead) is paragon-agent-2's. To shorten a replay: `paragon/command` moves of the hero at the undead (siege.py), and a levelled party.

## Leg 8 (the story after the siege: not played, no start state, 2026-11-04)

Branch port-leg8. The brief was to start from Lyna's vanilla save just after the siege. There is none, so nothing past the siege was played, and no code was changed. What was done instead: the profile's saves were listed, Slot_111 loaded in Eluvian (instance leg8, a plugins folder holding only eluvian, a seeded profile of its own, quit after), and the castle's plots read there, so the next leg knows what vanilla's own outcome looks like.

### Why there is no start state

Lyna's saves (the player's profile, `Characters\Lyna\Saves`) are a late-game run numbered by its story order (GH3261 on): Slots 301 to 500 run from the Dalish ruins to the road to Denerim, Slots 1 to 110 from Denerim to the archdemon, and none of them lies between the Redcliffe siege and the castle (Redcliffe was done before Slot_301 and was not saved). The Redcliffe saves that do exist: Slot_111 `DAYNIGHT Redcliffe village by day` (level 16, 145 386 s played, i.e. after the whole game), Slots 71 to 79 (the final battle's Redcliffe, after the Landsmeet), Slot_9 (`Redcliffe castle before Eamon`, after the Urn), Slot_469 (`Redcliffe castle before the Juggernaut trip`, after Ostagar). The other characters (Lyna1 and Lyna2 are Awakening and another run, Lyna3, Leliana, HurlockVanguard) hold nothing earlier. So Slot_111, which Leg 7 cites for the siege's record, is a post-game save: its plots hold the finished story, not a state to play on from. The only other way to a post-siege state is the siege itself (Leg 7's Blocker 1, another helper's, untouched here) or writing the plot (the brief forbids it to pass a blocker). Eluvian's `plot` is read-only, so a vanilla save cannot be made at the siege's end without playing a vanilla game from before it, which no save allows.

### What vanilla's record shows (Slot_111, Eluvian plot, read only)

The route and the outcomes Lyna took, as the plots hold them (useful as the checklist for the leg once the siege ends):

- `arl100pt_siege`: SIEGE_OVER, OUTCOME_NORMAL, PLAYER_RETURNS_FROM_SIEGE, START_SECOND_WAVE and START_WINDMILL_FLANK_ATTACK set; FIRE_TRAP_STARTED, INITIATE_LIGHTING_OF_FIRE_TRAP and WINDMILL_PATH_UNDEFENDED not. Dead: Murdock, Tomas, Lloyd, knight 3, militia 2 to 5, thug 1, drunks 2 and 3; alive: Perth, knights 1 and 2, Dwyn, Berwick. (Leg 7's list, rechecked.)
- `arl100pt_after_siege`: all three flags clear (Tomas in the tavern, Murdock in the chantry, talked to Perth): they are set only on the paths where those people live, so after this siege the village talk is Perth's alone.
- `arl100pt_enter_castle`: the way in was the gate with Perth (PERTH_AT_GATES, PC_OPENED_GATES, PERTH_INIATES_AT_GATE, PERTH_ENTERED, PERTH_ENTERS_HALL_WITH_PC), not the windmill passage; Teagan went with Isolde (TEAGAN_AGREED_TO_FOLLOW_ISOLDE, TEAGAN_WENT_WITH_ISOLDE; ISOLDE_TALKS_AT_MILL); the courtyard was cleared; the hall's Connor fight and Jowan's zombies were done (CONNOR_HALL_DEFEATED, JOWAN_ZOMBIES_DEAD); Jowan was found a blood mage and brought to the hall, then died (JOWAN_IN_HALL, JOWAN_BROUGHT_TO_HALL, JOWAN_DEAD, with PC_KILLS_JOWAN clear: the Circle's ritual took him, see below).
- `arl200pt_remove_demon`: the demon was dealt with by the Circle: LEARNED_THAT_SACRIFICE_IS_NEEDED, PLAN_TO_ENTER_FADE_HEARD, CIRCLE_SUGGESTED, CIRCLE_IS_AN_OPTION, PC_CURRENT_PLAN_TO_SEEK_CIRCLE_HELP, PC_LEFT_REDCLIFFE, BRING_MAGES_TO_REDCLIFFE, CIRCLE_MAGES_PRESENT, CIRCLE_DOES_RITUAL, CONNOR_FREED, JOWAN_AWAITS_SENTENCE, START_FUNERAL_CUTSCENE, JUMP_FOR_FINAL_CONVERSATION. So the order in vanilla for this path: castle in, the demon met, the player leaves Redcliffe for the Circle Tower (the world map), brings the mages back, the ritual frees Connor. That is the order the next leg should take; Eamon stays asleep until the Urn (Slot_9 is the save at the Urn's end).

### Blockers, ranked

1. No start state for the castle (above): the leg waits for Leg 7's Blocker 1 (the siege never ends), or for a way to make a vanilla save at the siege's end. Nothing in Paragon was found at fault in this leg: no Paragon was started, and the build was stopped unfinished, so nothing on master was exercised.

### Skips used

None (nothing was played). No plot was written, in Paragon or in Eluvian.

### What to do next

1. Siege (Leg 7's Blocker 1) first; then play the castle from the siege's own end on Paragon's side, in the order above (the gate with Perth rather than the windmill, the hall, the demon, the Circle by the world map, the mages back, the ritual).
2. A vanilla comparison needs a vanilla game played to the siege (a new game with Eluvian's `warp` to the village and the plots it leaves unset would not do: the plots are the state). If the user can save a vanilla game at the siege's end, that gives the start the brief assumed.
3. Slots 71 to 79 (the final battle's Redcliffe) and Slot_9 are usable as arrival tests of the castle's areas in Paragon, not for the story of this leg.

## Leg 9 (the late game rechecked, master 9bed177, 2026-11-04)

Branch port-late, one Paragon (port 15890) on its build with the remote control, the add-ins' local dump, PARAGON_SAVES and PARAGON_DOCUMENTS scratch folders (copies of Lyna's Slot_30, 34, 39, 41, 52, 53, 70, 80, 90, 110, 492; nothing written to the profile). Leg 4's five late-game blockers, each from the vanilla save it was found on, on the vanilla path (the enhanced path's portrait renders made the game run at a twentieth of real time in the debug build, so it was not used). Driver and helpers in the ignored scratch. Nothing was fixed (no code changed): four of the five do not recur, one is a new finding.

| blocker (leg 4) | today | seen |
|---|---|---|
| 1. Arl Howe's dungeon crash (#250) | no crash; the fight does not end | `Slot_30`, talk to `den511cr_howe`, "I know your game" is not needed: the first replies lead to mode 1. 13 minutes of the fight, no panic (b51639c's `try_insert` holds). The trigger (`den511cr_howe_mage_1`'s shapeshift, appearance 15 to 14) was not exercised: the mage never joined the fight (11 m from the hero, attack orders to it did not start). New: Howe and two high guards stand at melee range of Alistair and Wynne and their attack commands end at once with status -1, about every 2 s; Howe casts ability 3035 for 1 to 8 damage; nobody dies in 13 minutes. The hero keeps command kind 32 from the load and takes no orders; the controlled creature is Alistair, idle. Opened as #406 |
| 2a. Fort Drakon's second front guard never turns hostile | does not recur | `Slot_39`, talk to `den400cr_front_guard_1`, "Attack": both guards turn hostile (team 102, combat_state 1, two threats), the plot `DEN_CAPTURED_FRONT_GUARDS_ATTACKED` is set and the plot script runs. With Leliana and the dog immortal both guards die in about 70 s and mode returns to 0. Without it the pair kills Leliana and the dog in about 24 s (mode 2, the death screen): the hero is in a cell by the save's design, so the fight is Leliana alone with the dog; a balance question for paragon-agent-2, not read |
| 2b. The gates' defence never starts (cli410) | does not recur | `Slot_90`, `paragon/talk` to `cli410cr_officer` ("Beware! A large group of darkspawn..."): 5 s after his last line mode 1, 11 shield hurlocks, 2 swordsmen, an ogre boss and the knights listed, the fight runs (100 s watched). #297's fix (a line's PLAYER is the leader) holds on this save. `Slot_80` (the hero dying of effect 310031 with no enemy) was not rerun |
| 3. The Urn's Gauntlet: no trials, the Urn offers Leave | not a fault; a save artefact | Lyna's Slot_492 is after the quest and its Gauntlet is saved done: the doors `guantlet_door`, `riddle_door`, `dplg_door_2` read `placeable_state` 4, 2, 4 (Open_2, Open, Open_2) at the arrival, `use` of the Urn walks from x -56 to the altar and the Urn offers only Leave because the quest's plots are set. There is no vanilla save before the Gauntlet. paragon-agent-2's fresh-run saves: `real_gauntlet_bridge_done` (`use` of the Urn stops at the Guardian, x 160: "Armed and armored you have tried to approach Andraste...", four replies) and `real_gauntlet_jowan` (the doppelgangers' fight starts as the hero walks east; `gen00fl_morrigan_dplg` stays in the creature list through four shape changes, so #325 did not recur, but appearance 14, the form that lost it, did not come up) |
| 4. The credits not shown after the epilogue | shown on the game's own path | `Slot_110` (`epi300ar_post_coronation`), talk to `epi300cr_guard_2`, 11 slides, then `EPI_JUMP_TO_CREDITS`: started with no level and `PARAGON_GUI=startmenu2,credits,chargen,hud`, then `paragon/load`: ShowStartMenu, "scene Credits shown", the credits roll on screen (picture checked). With `PARAGON_LOAD` alone (the HUD set) the same lines log and only char_stage with the headless armour is drawn; with `PARAGON_LOAD` and the menu's movies, `credits::pregame` never runs (its `front_end == 2` is not met: the menu is the front end already) and the menu draws over the area. A test-launch artefact, as #301's comments said; not clicked through the start menu's own Load Game button |
| 5. The Landsmeet fight lost alone | not lost today | `Slot_70`, `use` of the chamber's doors, the first reply each time (about 330 s, the vote lost): "To arms!", mode 1, nobody steering and no order given; the party (level 15: hero, Alistair, Wynne, Leliana) won the brawl in about 240 s, then Alfstanna's "Do you accept the terms?" with five replies and Loghain's "It is you or me" lead to the duel (mode 1; not played here, leg 5 did) |

### Skips used

None: no `immortal` except in 2a (Leliana and the dog, to see the fight end), no `setposition`, no plot written. Attack orders by `paragon/command` in 1 only.

### What to do next

1. #406: read why the guards' attacks end -1 at 1.4 to 3 m (attack.rs `aim_wait_failure`: the sight test or the 67.5 degree cone) and why Slot_30's hero and Alistair take no orders; then replay the mage's shapeshift (give the mage a target in range) to exercise #250's path.
2. Fort Drakon's front gate from a fresh play for the balance (Leliana and the dog against two guards in 24 s).
3. A vanilla save just before the Gauntlet would make the Urn's take-option checkable from the original's state; the fresh run's saves do it meanwhile.
4. Click the start menu's Load Game into the epilogue (rather than `paragon/load` in a menu-started session) to close the credits path for good.

## Paired section 1 (Lyna Slot_301, the Lower Ruins, the arcane horror; master f6ac769, 2026-11-04)

The method: the same save and the same inputs in the game (Eluvian, an instance of its own, the eluvian plugin only) and in Paragon (a scratch profile, the add-ins), the state and the pictures compared. The stretch: Slot_301 (the hall after the skeleton fight), a move to (-196, 142, -10) down the stairs, the horror's encounter begins, the hero ordered to attack it, the default tactics, until the party is dead. The next saves (Slot_302, 303) were not reached: the party loses this fight in both games (the game: 86 s; Paragon: 132 s), so the stretch ends in the wipe, which is itself the first finding (the encounter is meant to be won with tactics or by avoiding the horror's paralysis; the old note "the party dies in every fight" holds for this one in the game too).

| Difference | Kind | Where |
|---|---|---|
| Creatures carry no blood: the game's hero and party are spattered after the fights (gore level in the save, `mml_fGoreThreshold`), Paragon's are clean; the gore is saved, read and scripted but never drawn | visual, large | #408 (cause and plan) |
| Minimap shows the sleeping ground skeletons as red dots before a fight; the game's shows none | visual/mechanical | #409 |
| The party wipe takes 132 s in Paragon, 86 s in the game; the order of deaths and the party's `Wait`s differ; the horror's cast order and cadence match | mechanical | #410 (paragon-agent-2's; needs a replay with the order timing matched) |
| A cast on a target that dies during the cast flies 257 m for 13 s (aim falls back to the point, the origin); the in-flight code cites 0x007E7120 for that fallback, not compared with the game | mechanical, small | noted in #410 |

No code was changed: the one chosen difference (gore) is large (a 3D map binding, a uniform in each character family, a driver system), so its cause and plan are on #408. The scene's lighting and materials otherwise agree by eye with the game from the same spot (the walls, the torches, the astrolabe, the statues, the HUD).

Tools: the game's `eluvian.events.jsonl` (all events, with the damage and command lists) beats `game_events`' 500-event window; `paragon/snapshot` and the trace carry the same facts on Paragon's side; the comparison scripts are in the run's scratch.

## Paired section 2 (Redcliffe, the vanilla save ladder; master 4b2597f, 2026-11-05)

The method as in section 1, but only Paragon's side was played (every DAOrigins slot of the machine was taken by other sessions, so no Eluvian instance was started; the vanilla side is the ladder's saves, their facts in `scratch/ladder/ladder.md` and the inputs log; the ladder's own screenshots are black). Saves copied to a scratch profile (`PARAGON_DOCUMENTS`), `PARAGON_ADDINS` the local add-ins, the remote control on 15890. The party was made immortal (`paragon/immortal`, a named skip) for the fights; every other step is by the hero's orders and the game's own doors, conversations and scripts. No code was changed.

| Stretch | Paragon followed? |
|---|---|
| Slot_14 to Slot_15 (siege's end, Teagan at the mill, the windmill) | Yes. Slot_14 loads the saved village (54 creatures, plots as ladder.md). The Teagan talk (Isolde and Alistair join) offers the ladder's replies in order and ends with MEET_AT_MILL TALKED_TO_TEAGAN, PC_HAS_RING, TEAGAN_AGREED_TO_FOLLOW_ISOLDE, TEAGAN_WENT_WITH_ISOLDE, ISOLDE_TALKS_AT_MILL; the windmill door gives arl190ar_windmill at (1.8, -11.5, 0.2), XP 18190, as Slot_15. |
| Slot_15 to Slot_16 (dungeon, main floor, courtyard) | Yes, by the ladder's route. Dungeon: the three hostile corpses, Jowan's conversation (whole tree, ladder's replies, "stay in your cell"), the cell block's door to the main floor (the cell block reaches the south half of the dungeon only through the main floor), the main floor cleared by attack orders (about 36 hostiles in 6 minutes, the hero levels to 7 on the way), the cellar door out of combat to the dungeon's south half, a walk to (3, 6), the courtyard door: arrival at arl200ar_redcliffe_castle at (77.5, 32.3, 47.9) exactly as Slot_16, level 7 (hp 109), JOWAN_ZOMBIES_DEAD set. XP 20038 against 20050 (Valena's storage room was not visited and four hostiles behind the main floor's shut south door were left, so a few kills differ). |
| Slot_16 to Slot_18 (courtyard, the gate lever) | Yes. The courtyard's revenant, shambling corpses and skeleton archers cleared (~2.5 min), the hero standing at (117.3, 23.2, 48.3) (Slot_17's position), the lever used: Perth's conversation, COURTYARD_CLEARED, PC_OPENED_GATES, PERTH_INIATES_AT_GATE set. |
| Slot_18 to Slot_19 (the hall, Connor, the Circle choice) | Yes. "Yes, let's go to the hall together" puts the party in arl220ar_castle_main_floor; Connor's and Isolde's talk, the fight (guards, possessed Teagan), Isolde's and Jowan's talk with the ladder's replies, ending "I will take that chance" and Teagan keeping Jowan: hero at (30.5, -17.0, 0.1) exactly as Slot_19, PLAN_TO_ENTER_FADE_HEARD, LEARNED_THAT_SACRIFICE_IS_NEEDED, PC_CURRENT_PLAN_TO_SEEK_CIRCLE_HELP, CIRCLE_SUGGESTED, CAN_ASK_IRVING_FOR_ASSISTANCE, CONNOR_HALL_DEFEATED, JOWAN_IN_HALL set, party Alistair, Morrigan, Leliana; XP 20518 against 20488. |

Differences and notes (none a fault found; the first was the open question of the first pass):
- The cellar door's use in combat (the first pass: no transition for 3 minutes) is the game's own refusal, not a Paragon fault: `placeable_core` goes to `Placeable_DoAreaTransition`, then `UT_PCJumpOrAreaTransition` (`utility_h.nss`:1636, DAOLib dev/LOAD_EVENTS.md "The placeable path"), which refuses in combat with a floaty message; Paragon runs those scripts and logged `floaty: Cannot do this while in combat`; the same door out of combat transitions at once. The command's own exe gate (CCModule::ForScript_DoAreaTransition 0x00600A40) only checks that the area exists. Not compared with vanilla's floaty on screen.
- A far walk target across a shut door goes nowhere (the walk grid's answer 6, the original's INVALID_PATH), so the cell block's way is the main floor, as the ladder's route.
- `paragon/dialogue` returns the lines raw (`<desc>`, `<emp>`); the conversation UI replaces them as the engine's ReplaceDesignerTags does (dialogue.rs:203), so the markup is not drawn: no issue.
- For paragon-agent-2 (AI and combat, not compared with vanilla): followers stayed in their own fights while a hero ordered to run through the castle went on alone; at 1 health (all immortal) a pack of 13 around the party did not die in 3 minutes (probably the immortal skip's artefact); the game mode stays `combat` after the hall's conversation because four hostiles shut behind the main floor's south door (11..15, -25) still perceive the party (their state in vanilla's Slot_19 was not read).
- Four hostiles on the main floor that stand behind the shut door at (12.5, -19.5) cannot be attacked by an order (no path), as expected.
- The conversation's reply list shows while the NPC line plays and `choose` is refused until it ends; vanilla's order not compared (no issue).

Tools (scratch/pair2): `rc.py` (compact snapshot with plots), `cr.py` (creatures near the hero), `conv.py` (drive a conversation by reply numbers or text fragments), `clear.py` (attack the nearest living hostile by `#id`, as a player would). Commands by `#<id>` work for any object in `paragon/command`.

## Paired section 3 (the Circle Tower, the vanilla save ladder Slot_21 to Slot_25; master 3020813, 2026-11-05)

The method as in section 2, with one vanilla look: Paragon was played from Slot_21 by the ladder's inputs (a scratch profile holding the ladder's saves and the player's AddIns.xml, `PARAGON_DOCUMENTS`, `PARAGON_ADDINS`, the remote control on 15890), and at the end Eluvian (the ladder instance, the eluvian plugin alone) loaded Slot_25 for a snapshot to diff against Paragon's level 4. The ladder's own screenshots (LADDER21 to LADDER25) are not black and were matched by camera (`facing 0` along -y, 90 along -x). The party was made immortal (a named skip, so no injuries were taken, which is why Alistair and Leliana lack vanilla's injury effects 500001 at Slot_25: injuries are abilities 500001 to 500099, applied on a fall).

| Stretch | Paragon followed? |
|---|---|
| Slot_21 to Slot_22 (Wynne) | Yes. The walk west starts cir200_door_closes and Wynne's intro, the skip, her talk with the ladder's replies in order (investigate, reinforcements, "We waste time", "I will help you", set off, Morrigan's "I've made my decision", "Let us be off"), the party picker opens itself (Wynne already in, Alistair and Leliana chosen, Morrigan out, Accept), the barrier talk, WYNNE_BARRIER_REMOVED and WYNNE_HEARD_STORY; the hero at (-9.5, 25.1) with Wynne, Alistair, Leliana in the picker's order, as Slot_22. |
| Slot_22 to Slot_23 (first floor to the second) | Yes. The first floor cleared by attack orders (XP 21458 against 21505), the stair door `cir200ip_to_level_2` used, arrival at (-3.1, 8.1, 0.0) exactly as Slot_23, the camera of LADDER23 matches the picture (arches, gates, floor, minimap). |
| Slot_23 to Slot_24 (second floor to the third) | Yes, by the way the ladder says. Owain's talk on the way (all five replies as the ladder's), the walk east and the blood mages come to the party in combat, the barriers `cir210ip_blood_mage_barrier` (25, 0) and (26, 0) go inactive on their death, the third mage's talk ("Tell me why I should spare your life", "You'll die for your crimes"), BLOOD_MAGES_1_ATTACK, BLOOD_MAGE_1_HEARD_PC, BLOOD_MAGE_1_KILLED, SHAMBLING_CORPSES_ATTACK, the party's way round through the open door (-21.9, 20.6) to the west, then the stair: arrival (-5.9, 23.4, 0.0) as Slot_24, XP 22253 against 22138. |
| Slot_24 to Slot_25 (third floor to the fourth) | Yes. The Great Hall cleared, the stair, arrival (6.2, -24.2, 0.0) as Slot_25, XP 23478 against 23251. Against Eluvian's snapshot of Slot_25: every creature of level 4 present in both (none only in one), the same active, group, dead, combat state and maximum health for each, cir000pt_main's flags identical (the 18 set), the party's maximum health the same (Leliana 125 after her level), positions equal to 0.6 m but the formation (1.8 m) and Niall's body (below). |

Differences:
- Niall's body (`cir230cr_nialls_body`, placed dead, CREATURE_SPAWN_DEAD 1, ARE (-1.6, -3.4, 0.0), the game's save has it there) slid to (-1.2, -1.2) and rose to z 1.5, onto the table beside it, in Paragon: its die clip (row 250) has a gob track and the root motion of an effect's pose was stepped by the movement controller (creature/root_motion.rs). Cause from the exe: a dead creature never gets a capsule (0x006B1ED0), the death turns the controller off (DisableControllerCollision 0x006A0DF0, +0x420, which makes ApplyRootMotion 0x006A3150 a plain SetPosition), and UpdateController (0x006B6880) places nothing for a creature with no capsule. Fixed: a dead creature's root motion is a plain placement at the ground's z, and one placed dead is not moved by its clip. INFERRED (#169): a corpse killed in a fight is plain from its clip's first frame (the animation event's time not read), and +0x7B0 unset for a corpse.
- The remote control's `paragon/command` `use` carried action 0, so a door or stair "used" by it ran placeable_core's use and nothing came of it (no floaty, no transition), unlike a click or `paragon/use`, which carry the action the placeable's state offers. The command now takes it as a click does (`interact::placeable_action_of`); `action` still overrides. Found as a stair that "did nothing" on the first floor; not a game fault.
- A scratch `PARAGON_DOCUMENTS` without `Settings\AddIns.xml` disables every add-in (core's AddInCopy: no slot, Unused::Disabled), so the hero's premium items (Helm of the Deep, Lion's Paw, War Mage amulet, Band of Fire, the belt) restore without a template and the hero is drawn bare-chested and headless; with the player's AddIns.xml in the scratch profile the hero wears the vestments and helm as in LADDER21 to LADDER25. Needed in every scratch profile of a save of this ladder from Slot_16 on (section 2's hero was likely drawn so).
- The fights: the party's cleaning of the first floor was slow in the walk (the route west and round, about 100 s of runs; vanilla's `travel` took 8 s to the same point at the same speed? not compared, the ladder's timing is of calls), and a follower fought the Revenant (872 health) alone at the far west end while the others stood in the hall, as AI is paragon-agent-2's, reported not fixed. The party is also drawn without vanilla's purple rim glow: the sparkles about each member are there in both, the glow is stronger in LADDER23 to LADDER25 (not read; no cause found; the effect lists of Eluvian's snapshot and Paragon's are equal apart from the injuries).
- XP: Paragon 21458, 22253, 23478 at the three arrivals against the ladder's 21505, 22138, 23251: the kills differ by order (first floor: a few abominations left in the north; third floor: more kills before the stair), not compared kill by kill.

Not a Paragon fault: a hero's stair or door `use` in a fight (a follower still fighting a far creature) is refused by UT_PCJumpOrAreaTransition as section 2 found.

## Paired section 4 (the Raw Fade, the vanilla save ladder Slot_27 to Slot_28; master b1dc404, 2026-11-05)

The method as in section 3, Paragon's side only (the machine's two DAOrigins slots were in use, so no Eluvian instance; the vanilla side is the ladder's saves, `scratch/ladder/ladder.md`, its "The Fade's rule" and inputs, and LADDER27's picture, which matches Paragon's frame of Slot_27 by eye: the hero's green cast, the pillars, the minimap, the quickbar; LADDER28 is black). A scratch profile holding the ladder's saves and the player's AddIns.xml, `PARAGON_LOAD=Ladder/Slot_27`, the remote control on 15890, the hero immortal (a named skip).

| Stretch | Paragon followed? |
|---|---|
| Niall's first talk | Yes, by the ladder's replies: the same lines and menus, NIALL_EXPLAINS_PORTALS. Walking toward the portal starts it by itself (gen00tr_talk), as the ladder says. |
| Portal 1_a to the apprentice's island, the rage demon, the apprentice | Yes: the jump to cir300wp_portal_1_a (121.3, 57.2), the rage demon attacks, the demon dead the apprentice's talk (one continue) sets FOUND, SAVED, GRANTS_FORM, RELEASED, RAW_FADE_MOUSE_FOUND, GIVE_MOUSE and RAW_FADE_MOUSE_FORM_ACQUIRED; the hero's abilities hold 100081. |
| The mouse form | Yes: ability 100081 ordered on the hero turns appearance 15 into 37 (the rat, c_rata_0), the stealth tutorial, a two-slot quickbar (the form's), the walk 3 m/s; the second order turns it off. The mouse hole 2_a in mouse form puts the hero at (79.4, 126.8) on the third island as the ladder's loop; in the normal form the hole does nothing. |
| Portals 3_a, 4_a, the pedestal | The jumps reach (27.3, 144.4) and the start island (the ladder's loop; 4_a not completed by use in the run, see below, the hero was put there by `paragon/setposition`). The pedestal: Niall's second talk starts on the way (the ladder's two replies), the second use opens the Fade map (gameMode 3, paused), GUI.HideFullScreenGUI closes it; FADE_PEDISTAL_USED set. At the end the plots equal Slot_28's list (cir300pt_fade NIALL_EXPLAINS_PORTALS, cir300pt_mage_apprentic the four, cir300pt_raw_fade QUEST_ACTIVE, MOUSE_FORM_ACQUIRED, MOUSE_FOUND, SPIRIT_FORM_NEEDED, cir300pt_shapeshifting GIVE_MOUSE), the skill, the area cir300ar_fade. |

Differences:
- The Fade portals (`cir000ip_raw_fade_jump`, `cir000ip_fade_jump`) often did not move the hero (about half the uses; never from `paragon/command jump`; the ladder's loop could not be walked through by use alone). The script paralyses the hero for 2 s (effects 8 and 4, a 32) and 2 s later (events 50008 and 50007, delivered together) jumps the party with CommandJumpToLocation. The jump ran and landed (a probe logged the landing at the waypoint and the safe spot each time), and the same frame the root motion of the hero's use clip (a plain RootMotion, 2.27 s, from the place the clip began at, `time 2.10 of 2.27`) wrote the old place back. The 32's start (a paralysis has no clip, so `start_motion`, which ends the previous pose's root motion, is never called) did not end the replaced clip's root motion. Fixed: a pose beginning ends the replaced clip's root motion (`effects::end_replaced_motion`; a test). INFERRED (#169): that the replaced clip's root motion is over in the exe (sub-action 51's start and the animation controller's part not read; ExecuteEffectEnd 0x00747250 and EndShared 0x00746900 are read in DAOLib ANIMATION.md).
- The shade bosses and other inactive creatures far from the hero run their PlayAnimation (rows 800, 802, 642, 644, 853) at every frame and complete each at once (a clip their trees lack ends in 0.05 s, as #213 has it for the arcane horror's taunt), so the script trace fills 1000 lines in 4 s; no fault found against vanilla (not compared), noted because it hides every other trace line (the remote's `paragon/trace` keeps 1000).
- The tutorial popup ("Stealth", from the first mouse form) stays drawn over the Fade map's full-screen GUI; the original's ShowTutorials setting was off in the ladder's instance, not compared.
- The hero died to the rage demon in one run when ordered only to attack (134 health, one fight with no healing, no party): the fight itself is paragon-agent-2's, not compared.

Tools (scratch/pair4): `rc.py`, `conv.py`, `cr.py` as section 3; `watch.py` (the trace lines of chosen objects, as the 1000-line window is flooded), `jt.py` (a portal use timed), `fight.py`, `objs.py` (objects of an id range by tag).

## Paired section 5 (Ostagar, the vanilla save ladder Slot_3 to Slot_5; master 99b15be, 2026-11-05)

The method as in section 3: Paragon played from the ladder's saves by the ladder's inputs (a scratch profile holding the ladder's saves and the player's AddIns.xml, `PARAGON_DOCUMENTS`, `PARAGON_ADDINS`, the remote control on 15891), and the vanilla side taken from an Eluvian instance of its own (the eluvian plugin alone) that loaded Slot_3, 4 and 5 for `snapshot` files and `game`-source screenshots (the ladder's LADDER03 to LADDER05 shots are black; `window` pictures of that instance were black too, `source: game` works). Each snapshot was diffed against Paragon's (`scratch/pair5/sd.py`: positions over 1 m, dead, active, group, health, the pre100pt plots).

| Stretch | Paragon followed? |
|---|---|
| Load of Slot_3, Slot_4, Slot_5 | Yes. Slot_3: 97 creatures, one dead, the same plots, the hero at (581.8, 335.1, -0.5); Slot_4: 102 creatures, the party Alistair, Daveth, Jory, the same plots; Slot_5: the same. Only patrol positions differ by the time that passed. The camera of the ladder table gives the picture of the game's by eye (hero's gear, HUD, minimap frame). |
| Slot_3 to Slot_4 (Alistair, the kennel, Duncan, the gate) | Yes, by the ladder's replies, every line and menu the same: Alistair "Sorry, what?", "We haven't met", "Let's get on with it", "Let's go"; the kennel master with the muzzle and the flower request; Duncan's Joining preparation (the party of Alistair, Daveth, Jory, the two tasks); the Wilds gate soldier's line sets PRE_CACHE_WILDS_GATE_OPEN and the area transition follows by itself. Arrival (939.7, 1023.7, 0.4) as Slot_4, plots equal, the camera (939.78, 1026.61, 2.42) as the game's. |
| Slot_4 to Slot_5 (the Wilds, Morrigan, Flemeth, the blood, the flower, the Joining) | Yes, with named skips (below). Wardens' cache: the Morrigan cutscene, her conversation and Flemeth's talk with the ladder's replies, the same lines; PRE_CACHE_PC_HAS_DOCUMENTS, JUMP_TO_FLEMETH, PLAYER_OPENED_CACHE; Duncan then knows the treaties are in and the blood is not (his own reply menu). Three darkspawn vials from bodies (`pre200im_darkspawn_blood`) set PC_ACQUIRED, then PC_HAS_DARKSPAWN_BLOOD at the third; the flower placeable gives `pre200im_flower` and the kennel talk sets PC_HAS_FLOWER; the second exit from the Wilds goes to `pre100ar_kings_camp_night`; Duncan's Joining talk (all replies of the ladder), the ritual cutscene (Daveth's face and hands as the game's), and "It's over. I'm fine". Against Slot_5: the same area, party (the hero alone), the hero at (670.3, 461.6, 8.6) exactly, every creature in both and none in one, every pre100pt flag equal (the 11 plots read). |

Differences, worst first:
- The test camera: after `paragon/camera` placed it, the camera did not follow the hero again, and a fight far from it dealt no blows (every swing was logged "swings" and none "strikes", enemies stayed at full health for 14 minutes, then the whole party died in seconds when the camera came near). That is by design in the exe (`scene_away`: a creature out of the show distance of the camera does not advance its animation, so its blows wait; core `Scene::away`), not a fault; it cost the first hour of this run. A `paragon/load` of the same save puts the follow camera back. Section 2's "a pack of 13 did not die at 1 health" may have been the same cause (not re-checked).
- Made ammunition is not drawn for a creature loaded from a save: Daveth's longbow has no quiver (vanilla draws it); the item is there (slot 2, item 3797, baseItem 27). Cause by reading: `saved_look` is built from the saved equipment before the creature's object and its made ammunition exist (level.rs `creature_looks` before `world.0.add_as`). #423.
- The minimap lacks the game's view cone and its revealed part and framing differ (Slot_4 and Slot_5). #424.
- Two gold interaction markers hang on the camp's walls at Slot_5 where the game draws none: floaty.rs's own list says the icons' line of sight (`World::IsRayClear`) is not ported, so a plot icon of an NPC behind a wall shows; already listed on #169, no new issue.
- XP at Slot_5: 7358 and level 3 against the game's 7987 and level 4, because the Wilds were crossed by named skips (below) and not every darkspawn was killed; so the hero's level-4 spells (the vanilla quickbar's five spell icons) are missing in Paragon's picture. Not a fault.
- `paragon/dialogue` shows `<FirstName/>` raw in the replies (the conversation UI replaces it): as section 2.

Named skips: the party immortal (`paragon/immortal`) for the Wilds' fights after a first run without it ended in a wipe against the t17 pack (the ladder's own run died there once too); `paragon/setposition` of the party to the cache's platform (the walk to it is long); `paragon/loot` Take All for the three vials (the remote does not walk the hero to the body) and for the panel's opening a body was used by the order first; the ritual cutscene skipped after its first seconds. Ids of an area shift by 3 on each re-entry (the same shift the ladder's log shows after its reload of Slot_4: its 0xf0f is the Wardens' cache): an id kept from before a transition addresses another object.

For paragon-agent-2 (combat and AI, reported not fixed): with game mode `combat` lingering after a fight because a hurlock emissary 48 m away (a caster given no path) still perceived the party, the three followers stood packed within half a metre of the hero ("wait" commands) and the hero's `use` walk was "blocked: Settling / Repath" in a loop for minutes until the emissary was ordered attacked (in_way.rs: in combat the list goes straight to the reaction); in vanilla the followers keep their formation slots. The first fights of the Wilds (the t17 hurlock and genlock-archer pack on the ridge at about (927, 870)) wiped a level-2 mage, Alistair, Daveth and Jory in under two minutes without immortal; not compared with vanilla's fight (the ladder says its own hero died in the Wilds once).

Tools (scratch/pair5): `sd.py` (a vanilla snapshot file against Paragon's), `sweep.py` and `fightl.py` (walk waypoints and attack the nearest hostile by orders), `goto.py` (a use-walk), `conv.py`, `rc.py`, `cam.py` as sections 3 and 4.

## Paired section 6 (Lothering, the vanilla save ladder Slot_6 to Slot_8; master 7559c2a, 2026-11-05)

As section 5: Paragon played from the ladder's saves by the ladder's replies (a scratch `PARAGON_DOCUMENTS` holding Ladder's Slot_6 to 8 and the player's AddIns.xml, `PARAGON_ADDINS`, the remote control on 15840); the vanilla side was an Eluvian instance of its own (the eluvian plugin alone, ShowTutorials=0) that loaded Slot_6, 7 and 8 for `snapshot` files (twelve lot, arl, genpt and mnp plots) and `game`-source pictures. The vanilla stretches were not replayed: the ladder's `inputs.log` is that play, and its saves are its states.

| Stretch | Paragon followed? |
|---|---|
| Load of Slot_6, 7, 8 | Yes. Slot_6: no creature or position differs from the game's (the hut, the hero alone, the same plots); Slot_8: none differs but two dead soldiers (below); Slot_7: only the ids' `#k` order of refugee extras and three wandering civilians differ. Pictures: the hut and the tavern are the game's to the eye (HUD, gear, lighting); Paragon's minimap lacks the game's cone (#424's follow-up work). |
| Slot_6 to Slot_7 (Flemeth's talk, the world map, the mabari, the gate bandits) | Yes, with skips. The hut door, Alistair and Flemeth's talk with the ladder's replies, every line and menu equal ("I'm not, thanks to Morrigan's mother" to "I think we should just get underway"), Morrigan and Alistair join; the hut's exit opens the world map (the tutorial box of the World Map shows, as the game does with tutorials on); a click on Lothering's pin travels to `ran405ar_highway_dog`, its cutscene, the darkspawn pack, the mabari talk ("Those darkspawn didn't hurt you, boy", "I've always wanted a dog like this"), the dog's name box (Barkspawn), the way out to Lothering, the gate bandits (all three menus, then "You picked the wrong target", "Now you die"), the second fight. Arrival (252.5, 131.8) against the game's (250.4, 134.3) after the fights; plots equal but BANDITS_PC_HAS_BRIBE_2 (set by the game after the ladder looted the bodies: loot is a skip). |
| Slot_7 to Slot_8 (the Chantry, Dane's Refuge, Leliana) | Yes. Alistair and Morrigan's talk on the way and the dwarf merchant's argument at the Chantry gate, the Chantry (one picture), the way to Dane's Refuge, the Loghain soldiers' talk and fight, Leliana's talk (all seven replies), the party picker (the dog taken out, Leliana put in by her model, Accept). End: the hero at (20.7, 16.5) against the game's (20.8, 16.6), the party Alistair, Morrigan, Leliana, every plot equal. |

Skips: the party immortal (`paragon/immortal`) for every fight after a first run without it killed the hero in 90 s at the highway (the hero's attack order is a mage's staff; the ladder used abilities 10001 and 200254); the ladder's level-ups (`auto` for Alistair, Morrigan, Leliana) not made (Paragon's remote has no auto level-up: Alistair stood with 6 attribute and 2 talent points); the bodies not looted (the ladder's `loot` of four bodies); the highway's cutscene skipped after 23 s; `paragon/load` of Slot_7 and Slot_8 for the pictures and the state against the game's.

Differences, worst first:
- The game mode stayed `combat` for more than three minutes after the gate fight with no hostile alive within 80 m (the hero at 1 health did not recover, Alistair dead): not root-caused (a remote-driven fight, immortal set; combat's end is combat_h.nss's DISAPPEAR with no hostile left, core `combat/perception.rs`); for paragon-agent-2 to try by hand.
- The party's `Immortal` flag set by `paragon/immortal` is lost for the followers (Alistair, Morrigan, the dog) when an area transition happens, and kept for the hero: Alistair died at the gate after the highway. A debug switch, but it may say the followers are rebuilt at a transition and the creature's own properties are not carried; for paragon-agent-2.
- Dead hostile creatures: the game's snapshot after loading Slot_8 has no `lot120cr_soldier` or `lot120cr_soldier2_cut_2` (the two Loghain soldiers killed there) and none of the dead gate bandits in Slot_7 (the ladder had looted them); Paragon lists both soldiers as dead creatures after loading the same Slot_8 and the bandits after loading Slot_7. Not read: whether the game destroys a dead creature when its body bag is made or the save omits them. Not seen in a picture; for paragon-agent-2 with the save format.
- The window's size: PARAGON_SIZE 1920,1200 made a 1858 by 1177 client area; pictures taken at 1920 by 1200 in the game are close but not the same pixel for pixel.
- A tooltip of the world map ("Lothering") stayed over the highway's cutscene after the pin was clicked with the remote's pointer; likely only the test pointer left over the pin, not seen with a real mouse.
- Not compared with a game picture: the world map (no vanilla picture taken), the highway cutscene, the picker, the Chantry and the dog's name box (the pictures were checked only against the engine's behaviour).

Tools (scratch/pair6): `vsnap.py` (the vanilla snapshot over HTTP to a file, plots chosen), `sd.py` (a snapshot file against Paragon's), `run1.py` and `wm.py` (the hut to the highway), `goto.py`, `conv.py`, `fightl.py`, `ex.py` (objects by tag part), `clk.py` and `ss.py` (a click and a picture through `paragon/input` and `paragon/screenshot`), `launch.ps1`.
