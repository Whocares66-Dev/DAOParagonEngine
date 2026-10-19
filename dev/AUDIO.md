# Sound: the plan (#30)

Paragon played no sound until feat-audio: no voice, music, ambience, effects or interface sounds. This is Paragon's side of it; what the game's files are, what the exe was seen to do, and what core is asked to read are in DAOLib's `dev/PARAGON_AUDIO.md` (a reader of a game format goes there, not here).

## What the game has

FMOD Ex 4.x: event projects (`.fev`, FEV1) over sample banks (`.fsb`, FSB4), 9,052 banks in the GOG install, all plain. Voice is MPEG layer III (24 kHz mono), 54 hours of it per language in the campaign alone; effects and ambience mostly IMA ADPCM; music MPEG-1 layer III in streamed banks. The game plays events by path (`project/group/event`), never samples: a line's voice is the event `<vobank>/VO/<strref>_m` (`_f` for a female hero where it exists), an area's sound object an event path, a footstep a table's event by surface. FMOD's interactive music is not used; the music is the engine's own theme machine over `music.fev`'s events.

## Where it stands (feat-audio)

- `crates/paragon/src/audio.rs`: `SoundPlugin`. Bevy's audio (bevy_audio 0.20 over rodio 0.22 and cpal, already in Bevy's defaults) with Bevy's `mp3` feature added (rodio's MP3 is symphonia, MPL-2.0). `Pcm`, a `Decodable` asset of samples made in code or decoded. `VoiceSource`, the trait a line's voice comes from: `InstallVoices` (the banks), `Tone` (PARAGON_VOICE=tone: 1.5 s for every line, for trying the plumbing), `Silent` (PARAGON_VOICE=off). `Speak` and `Hush` messages play and stop a voice in a slot (the conversation, or a bark's entity); a bark's voice stops with its entity.
- `crates/paragon/src/fsb.rs`: the **stopgap**. FSB4's sample table read by name and a sample's bytes handed over as stored; MPEG only. To be deleted when core reads the banks.
- `dialogue.rs`: a line's voice from its conversation's voice bank (the shim's new `dl_conversation_voice_bank`, core's `ConversationFile::VoiceBank`), the female variant first for a female hero, none for a NoVOIngame or player line. A bark lasts its voice's length but at least 2 s, 7 s without (lib-agent-2's reading); its voice plays only within the 35 m its text shows in. A conversation's line with no reply, or only an empty "continue", goes on by itself when its voice ends: inferred from play, asked of lib-agent-2 (PARAGON_AUDIO.md question 3).
- A line's time is its sample's length from the bank's header, not the sound playing: a machine without an audio device times lines the same.
- Not yet: cutscenes' speak-line actions (`cutscene.rs`), 3-D placement, the FEV's volumes, categories and `#duck`/`#music` properties, everything that is not voice.

## Playback: Bevy's audio first, a mixer when the categories need one

Bevy's audio is enough for voice: a sink per sound, volume and speed, a simple spatial sink. It lacks what FMOD gives the game beyond that: categories (buses) with volumes the options set and ducking moves, filters (occlusion's lowpass, `FMOD Lowpass Simple` envelopes), reverb (`master_reverb` presets and the reverb triggers), FMOD's rolloff (min and max distance, inverse; rodio's spatial sink is inverse-square with no range), cones, priorities and voice limits, streaming from disk.

So: keep the API Paragon's own (`Speak`/`Hush`, slots, categories to come) and the backend behind it. When ambience and music arrive (they need categories, ducking and fades), move the backend to kira (MIT or Apache-2.0: mixer tracks with volume and filter and reverb effects, tweened volumes, spatial emitters with distance attenuation; to be checked against Bevy 0.20 then) or a small mixer of Paragon's own on cpal if kira's model fights FMOD's. FMOD itself is not an option: its licence is not GPL-compatible, and the game's DLLs are the player's, not Paragon's to ship.

## Decoding and streaming

- MPEG layer III (all voice, music, some effects): symphonia, through rodio's decoder (as now) or directly once samples are decoded ahead of play.
- IMA ADPCM (most effects and ambience): FMOD's Xbox-IMA layout, 36-byte blocks of 64 samples a channel; asked of core with the bank reader (60 lines of C++), or a Rust decoder in Paragon if core gives raw bytes only.
- Voice lines are small (a few tens of kB); read on demand, as now. Music tracks are samples of a 310 MB bank, a few MB each: read the track's range, decode in the background (Bevy's async task pool), or stream with a `Decodable` over the file range. No bank is ever read whole.

## 3-D

FMOD's listener is between the player and the camera, 0.17 of the way to the camera (`sound_settings.gda` row 17; how the exe sets it is asked). Emitters at their object's place (the game's Z-up files, already under Paragon's turned root, so Bevy's `GlobalTransform`), the event's min and max distance and rolloff, the area sound object's `MaxDistanceMult` and cones, ×1.8 rolloff for sounds started in cutscenes (row 14). VO's own placement (3-D at the speaker, or 2-D) is asked (question 2).

## The order

1. Voice in conversations and barks (done here, with the stopgap); then the cutscenes' speak-line actions, so the line cuts' voice plays and PlayUntilVoCompletes (5018) can end a cut on it.
2. Lip-sync: the `.fxe` faces (`<strref>_m.fxe` in `modulefacialanimations.erf`, a core reader) on the voice's clock (#33).
3. Core's bank reader in, the stopgap out; core's project reader: VO through its events, `#duck`/`#music`.
4. Music (the area's MusicPreset theme, exploring and combat, the scripts' PlayMusic and SetMusicIntensity) and area ambience (the `.are` SoundList), on a mixer with categories and ducking.
5. Footsteps by surface, animation events, weapons and spells' sounds, the interface's, sound sets.
6. Reverb triggers, occlusion, the options' volumes.

## Where it stands (branch sound, 2026-10-19)

Music and area ambience play from the game's own projects and banks; the log names each sound started (`sound: <kind> <event> [<wave file>] (<bank>#<index>, <seconds>)`). Core reads the files (DAOLib `Fev.h`, `Fsb.h`, through the shim: `dl_fev_*`, `dl_fsb_*`, the area's `MusicPreset`, `SoundList` and the audio regions); the stopgap `fsb.rs` is gone and the conversations' voice reads through core's bank too.

- `soundbank.rs`: the install's projects and banks by bare name (campaign folder, core, then the English voice folders: Awakening's `core_ep1` is not mounted for the base campaign and its `music.fev` must not be taken); an event turned into `Part`s for the parameters' values (a layer's instance plays where the value falls in its range of the parameter; volumes multiply: event, definition, layer envelope 0x204, and the envelope over distance 0xC); MPEG decoded by rodio's decoder, IMA ADPCM by core.
- `mixer.rs`: the voices. Library: Bevy's own audio (bevy_audio over rodio and cpal) with a source of Paragon's own that reads two atomic gains the engine writes each frame (fades, FMOD-style distance rolloff or the project's envelope over distance, pan), smoothed over 15 ms; rodio's spatial sink (inverse square, no range) and a mixer crate were not needed for music, ambience and effects, and the gain is the one place buses, ducking and reverb will go. A voice's clock is the frame's, so a machine without an audio device runs the same.
- `music.rs`: the theme machine of DAOLib dev/AUDIO.md (area theme, track by game mode, `music_state` from music regions and `SetMusicIntensity`, stingers, start on a marker 0.4 s on within 15 s, `#music:` orders of a voice line through `gamesound.rs`).
- `ambience.rs`: the `.are` SoundList and the sounds regions' sounds, played while the listener is within the event's farthest distance times `MaxDistanceMult`, with the object's Volume, Pitch and fades as the engine applies them.
- `gamesound.rs`: the plugin, the scripts' PlaySound, StopSound and SetMusicIntensity, and `#music:`.
- PARAGON_SOUND=off plays none of this.

Reading of the projects that is Paragon's, asked of lib-agent in DAOLib `dev/PARAGON_AUDIO.md`: an instance's two loop words, the template's spawn times, the envelopes' flags.

Not done: categories' volumes and ducking, reverb, occlusion, cones, the scripts' sound objects (StartObject, by tag), the music region states by tag, the stealth and pause ducking.

## Creatures, effects and the interface (branch sound2, 2026-10-19)

`creature_sound.rs` is the creature's animation-event sound player (`0x006B6290`; DAOLib dev/AUDIO.md "Q8", lib-agent-2's reading). A clip's sound events (its `.evt`: ids 1, 3 to 7, 9, 10, 14, 17 to 20, 28) are put into the Bevy clip when it is made (`add_events`, level.rs), so they fire as the clip plays at any rate or loop; each reaches one system as a `ClipSound` message and becomes an FMOD event path through the `sound_*` tables, played by `play_event` (the event's parts, `(distance)` and `walk/run` set, unattenuated for a 2-D event or the controlled creature).

- **Footsteps (14):** `sound_movement_footsteps[surface][apr_base Sound_Footstep_Type]`, or the scuff's `ScuffingSound` for `|Scuff`; the surface is the low nibble of the walk grid's `AreaGridSoundData` byte under the creature (`WalkGrid::sound_byte`; -1 cells read as 0). One step per foot per 560 ms of wall-clock time. `walk/run` ramps over a second by speed (inferred; the engine's by its movement state). The vegetation (high nibble) rustles about every metre moved.
- **Foley (17)** by the armour material and the event's string (260 ms apart); **bodyfall (18)** size and armour events; **swish (19), load (9), fire (10), draw (3, 4), sheathe (5, 6)** from `sound_weapon_actions[weapon material]`; **Playsound (20, 28)**: the string is the path.
- **Hits (1, and 7 with `|PlayHit`):** the attacker's record (`creature.attack.hands`, result 0, 3 and 8 silent) against the target: a creature's armour label column of `sound_weapon_hits`, a placeable's `placeable_types` row. A two-handed swing has no event 1, so no hit sound, as in the exe.
- **Materials** (`materials`): apr_base Sound_*; the weapon from the equipped item's bitm_base InvSoundType (main hand, off hand), the armour from the chest item's `materialtypes` Sound_MatType over the apr default, clamped to the rows the tables have (else Flesh 16).
- **Spells (vfx.rs `effect_sounds`):** a `vfx_base` row's SoundImpact, SoundDuration and SoundCessation play as the effect enters that phase; the duration is a kept instance that follows the effect and stops at the next phase or its end.
- **Interface:** the movies' `PlayGUISound <row> <column>` fscommand plays `sound_gui[row][column]`, else row 0's (empty), 2-D (`InterfaceSounds`, gamesound.rs; gui feature).
- **Sound sets:** the scripts' PlaySoundSet (barks): the template's `SoundSet`, `ss_types` Probability, `sst_<set>` Count and `sse_<set>` StrID, the voice `<set>/VO/<strref>_m` as a bark, none beyond 35 m or with 5 barking. The engine's shuffle bag is a random pick; the hero's chosen set is not read.

Inferred, not read: the walk/run switch, the weapon emitter at the creature's body (the engine's is the wield slot), `|PlayHit` taking the attack record's target, the 560 ms gap from wall-clock time. FMOD's 3-D by the event's mode (0x10 3-D, 0x04000000 the event's own curve; other laws from the nearest distance without a cut). Not done: the stealth -12 dB, the model-state gate of 0x007C4A80, the spider's per-step instance, decapitation, the footstep/foley sound stopping with its clip, the placeables' PlaceableSound (27), occlusion.
