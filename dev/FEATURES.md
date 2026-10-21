# The features still to build

The large pieces between Paragon and the game, as of 2026-10-19, in the order they block the mage origin (#22). Each has its issue; the issue holds the investigation, this the map. Each is built to the reading of the engine (dev/BASELINE.md, #27), not to the picture alone. "Who" is the session or subagent on it; the readings are DAOLib's (`dev/` on its master unless a branch is named).

## What the player sees and hears

| Feature | Issue | Where it stands | Reading | Who |
|---|---|---|---|---|
| Visual effects: particles, crust effects (the wisps), spells' conjure, cast, projectile and impact, fires, auras | #28 | played and drawn (a524ece): crusts (the wisps), conjure, projectiles held, flying and landing, impacts, lights, ribbons, spawn volumes, distortion; not yet mesh particles, the alternate decal, soft particles, sounds | EFFECTS.md (its runtime section is lib-agent-2's reading) and the core reader on gh-181-vfx (#181) | paragon-agent
| Cutscenes: script cutscenes, conversations' line cuts, stage cameras, letterbox | #29 | script cutscenes and line cuts played (cutscene.rs: cameras, tracks, clips, subtitles, skip markers, the stage); the .stg since 2026-10-19 (26860dc, 8bd3198, a6b5b3d): its places, its cameras found by the henchman's place, a place or the tag as JumpToCamera does, raised for their LookingAt; the conversations that showed walls frame their speakers; not yet LookingAtType 2's re-pitch, an actor's own height, effects, movies | CUTSCENES.md; curves on gh-184-cutscene-curves (#184); ConversationLine's stage fields (#179) | paragon-agent |
| Sound: voice, music, ambience, effects and interface sounds (FMOD Ex banks); lip-sync after | #30 | voice, music and area ambience (3bbf7d8, 9a5ade1); footsteps by the ground, foley, swings, hits and spells' sounds (727331d, abcdc49); not yet heard in play: the interface's clicks and sound-set barks; not yet placeables' sounds, stealth's -12 dB, lip-sync (the .fxe asked of lib-agent, DAOLib dev/PARAGON_FACES.md) | PARAGON_AUDIO.md: the banks surveyed, the exe's VO path; core's readers and the triggers asked | paragon-agent; lib-agent-2 reading the triggers, lib-agent the readers (#191, #192) |
| Animation: draw and sheathe, clip events, combat clips for every creature, the overlay tree, faces | #33 | looked at beside the game (a contact sheet of the same action from both): the hero's run played at its rate (it slid in its pause), its stop clip on the foot the run cycle's event names, the draw and sheathing clips of the weapon style (ow, ws, tw, dw, staff, bow, cbow) with their weapon events and delays, the weapon style's ready pause, swings and casts, the engine's idle twitch, the engine's blend times (0.4 s, movement 0.25 s); not yet the start and turn clips, the .tbi curves, the walk-to-run blend, the overlay tree (look-at, flinch), faces | lib-agent-2's animfade, animmove, animlayer, animidle and sheathe readings | paragon-agent |
| Trees and grass (SpeedTree) | #31 | baked by the game's DLL once and drawn (66df9be, 27588d7): placed by the rooms, LOD and billboards; the wind being ported (core reads the .wnd since DAOLib 50b6031) | TREES.md, room tree nodes (#182, merged), Wind.h (#196) | paragon-agent (a subagent on the wind) |
| Frame effects: da_bloom, da_fade, depth of field | #32 | da_bloom, da_fade and the grade in (9ebe3c8); not yet da_dof, minlod, the back buffer's alpha | FRAME_EFFECTS.md | paragon-agent |
| The rest of the renderer: water (#25), shadows, decals, the remaining shader families, the probes' reflections, faces | #25, #26, #78, #81 | terrain, sky, static, character, grade, water (Water0, WaterFlowing0; #79 fixed), the face (face0.psh, 6197250) ported; figures' sun shadows (#81, ce05de2, their fit and filter stand-ins); not yet decals and the remaining families | elgara-agent's listings and captures | paragon-agent |

## The rules

| Feature | Issue | Where it stands | Reading | Who |
|---|---|---|---|---|
| Every script function as its handler does it | #11, #27 | all 676 answered; 665 read; every group checked (#35 to #60) | dev/script_commands/ (lib-agent-2, in batches) | paragon-agent-2, checking each batch |
| Combat: hit and damage, resistances, effects, threat, the AI, abilities beyond the first, death and loot | #21 | casting with cooldowns, some attacks | COMBAT.md, the handlers as read | paragon-agent-2 |
| Perception and stealth: sight through doors and rooms, detection | #21 | the scripts' hooks merged (49b0bb4); the geometry not yet | COMBAT.md; rooms' numbers and connections (DAOLib #186), the level's and placeables' collision (#189) | paragon-agent-2 |
| The party: followers following, control switching, selection, tactics | #34 | following, group moves, the party attack, control, tactics objects (b7b00f1) | PARTY.md | paragon-agent-2 (from Ostagar) |
| Doors, triggers, transitions, travel | #18 | the origin's played; Ostagar being played on | | paragon-agent-2 |

## Deferred by the user ("UI we can deal with later"), the interface now begun

| Feature | Issue | Where it stands |
|---|---|---|
| The interface (Scaleform movies): inventory and equipping, character sheet, level-up, quickbar, journal, codex, map, world map, main menu, options, the loading screens | #19, #73 | the game's movies on Ruffle (our fork for inline images, b402955): the HUD, quickbar, inventory, character record and level-up (c14bdca, 8dc9bf4); the loading screens being ported; not yet the journal, codex, map, world map, stores, tactics, options, the save and load screens |
| Character creation's screens | #17 | made from PARAGON_NEW_GAME as the game makes it |
| Saving and loading, the original game's saves imported | #20 | the original's saves load (af56373), Paragon's own are written and loaded (b7af59b), areas keep their state across transitions in one save tree (50da3cb, 0697c48); commands (the one under way resumes from its saved sub-actions: a wait and an animation keep their elapsed time, an empty list ends it, the rest begins again; DAOLib SAVES.md :92), tactics, the event queue's script events and the clocks (the world timer with its 7,200,000 ms day, the time played) restored as a saved game's load does, and carried through Paragon's own saves; not yet the original's format written, add-in content |

## After the origin

Stores, crafting, gifts and approval, codex unlocks, traps and locks, random encounters, camp, the other origins' own systems, the DLC. Mostly script-handler fidelity and interface.

## Then improvement

The enhanced path (its own lighting and grade, enhanced-lighting), and what the baseline shows can be done better, each departure written down with the original's reason.
