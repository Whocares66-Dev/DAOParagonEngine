# Driving a local playthrough

Build once from the repository root with `cargo build --release -p paragon --features remote`. The client uses Python 3.9+ and the standard library. It expects the same installed game and profile as Paragon.

```sh
python3 tools/playthrough_kit.py --launch campaigns
```

This launches a temporary menu session, lists the campaigns the engine can open and quits. For a sequence of actions keep the session open. For example, run the following in a Python shell at the repository root.

```python
from tools.playthrough_kit import Background, Class, Gender, ParagonClient, Race

game = ParagonClient(port=15702, out_dir="scratch/noble")
game.start()
game.wait_settle(skip=True)
game.campaign(module="single player")
game.wait_settle(skip=True)
options = game.chargen_options(race=Race.HUMAN, gender=Gender.MALE)
game.chargen(race=Race.HUMAN, class_=Class.WARRIOR, background=Background.NOBLE,
             gender=Gender.MALE, name="AgyNoble", soundSet=next(iter(options["soundSets"]), None))
state = game.wait_settle(skip=True)
if state["conversation"]:
    game.run_dialogue(strategy="kind")
state = game.wait_settle(skip=True)
if state["mode"] == "explore":
    mark = game.checkpoint("Cousland Castle", "After the opening")
```

## Choose a hero

`game.chargen()` requires the default `gui` feature and an open creation screen. Call `campaign` and `wait_settle` first. Supply all four choices. Python uses `class_` because `class` is a reserved word. MCP and CLI JSON use `class` and the uppercase enum values.

The selected game checks combinations against its installed campaign and mods. The named choices cover the shipped IDs. Mods can change their availability and combinations through the game tables. A new ID needs a corresponding name in the tool and remote. The kit and MCP bridge never cache options across queries or sessions. Use the same MCP `instance` or kit port for discovery and creation. Query again after changing campaigns, mods or instances.

Use `game.chargen_options()` or MCP `paragon_chargen_options` to inspect choices without changing the game. Start with no arguments, then pass the race, class and background in order, repeating earlier selections on every call. The response gives the `next` field and its `choices`, with `next` set to `complete` after the background. Choose a gender (`MALE` or `FEMALE`) independently at any step. The response always includes `genders`. With both race and gender, it also lists the available `presets` and `soundSets`.

```sh
python3 tools/playthrough_kit.py chargen-options --params '{"race":"ELF","class":"MAGE","gender":"FEMALE"}'
```

For example, the query above lists the backgrounds available to an elf mage. If a mod adds `DALISH` to the returned `choices`, you can select `Background.DALISH` in Python or `"background":"DALISH"` in JSON.

For `game.chargen()` or MCP `paragon_chargen`, choose an optional voice by passing one resource name from `soundSets` as `soundSet`. You can also supply a `name` and a zero-based head `preset` from `presets`. The first head is the default. Omit both `attributes` and `abilities` for Quick Play. For advanced creation, supply attribute pairs `[[property, points], ...]`, ability IDs `[id, ...]`, or both.

The kit retries while the movie is still starting. Once the engine accepts the choices, creation continues on its own. The kit and MCP bridge wait up to 60 seconds for the hero and the `messages` sent. Raw BRP clients use `paragon/chargen_options` for discovery and `paragon/chargen_create` for creation. Older games reject the new method. Never send named choices to the legacy numeric method, which can silently substitute defaults. Clients that receive `{"creating": 7}` should poll `paragon/chargen_create` with only `{"result": 7}`, substituting the returned ID, until they receive the hero or an error. Do not resend accepted choices. Reopening the appearance editor while pictures are being exported cancels the pending request.

Call `game.stop()` when finished. For unattended scripts use `with ParagonClient() as game:` to launch and stop even on exceptions. Start each standalone campaign from the menu. Use `game.campaign(list=True)` to check availability of Awakening (`dao_prc_ep_1`), Witch Hunt (`dao_prc_str`) and other modules. In-game DLC quests use the current campaign and its journal.

## Inspect a running session

Commands without `--launch` attach to the engine at `--port` or `PARAGON_PORT` (default 15702). The engine's own listener variable is `PARAGON_REMOTE`. The launcher sets both and enables `PARAGON_LOG_JSON`. Keep one writer per output directory.

```sh
python3 tools/playthrough_kit.py status
python3 tools/playthrough_kit.py area-objects --params '{"kind":"creatures","radius":25}'
python3 tools/playthrough_kit.py journal
python3 tools/playthrough_kit.py watchdog
python3 tools/playthrough_kit.py --out-dir scratch/noble checkpoint "Camp" --note "Before travel"
```

Every registered `paragon/*` method accepts its usual keyword arguments, or JSON via `--params`. For travel, open the world map, inspect `game.pin()`, then use `game.pin(tag, travel=True)` for an active destination. Check `travel_state` while following a journey. Calling `pin` with a tag alone activates it through the debug setter.

## Checkpoints and recovery

- Choose a fresh character name for each run. A checkpoint creates the next free original-format `Characters/<hero>/Saves/Slot_N` in the game profile. For isolated tests create a temporary profile with a `Characters` subdirectory and pass its absolute path as `PARAGON_DOCUMENTS` in `game.start(env=...)`.
- Each `checkpoints.json` entry links a folder with `save.json`, `screen.png`, `state.json` and `warnings.json`. The save receipt is written first so a failed screenshot leaves a recovery point. Inspect `unwritten`, `duplicateIds` and `issues` before relying on a checkpoint. Reload with `request = game.load(save=mark["save"]["load"])` followed by `game.wait_settle(request_id=request["requestId"])`.
- The watchdog samples one frame. Recheck transient findings after movement or loading. Its log summary covers the most recent 256 KiB. Checkpoint warnings cover the interval since the previous checkpoint. Treat raw logs, screenshots and state files as local data.
- Dialogue choices use English keywords. Review the transcript in `events.jsonl` for story decisions. The same file records stalls and combat wipes. Combat can reload a separate Paragon save and retry once with temporary immortality. Pass `allow_immortal_fallback=False` to disable that behavior.
- Walking and fighting acknowledge ordinary tutorial popups. During the opening camera and movement training, `walk_to(x, y)` zooms in, issues the destination through the party click handler and presses Space when prompted. Other pauses stop the action and record the tutorial state.
- `setup_party_tactics()` enables AI and uses the presets offered by the companion scripts, preserving edits. `level_up_party()` reports any points left after legal choices run out. `equip_best_gear()` uses condition, slot, base type and value as heuristics. These helpers change live state.
