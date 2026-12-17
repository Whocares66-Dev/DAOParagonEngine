"""Drive a local Paragon release built with cargo build --release -p paragon --features remote.

    python3 tools/playthrough_kit.py --launch campaigns
    python3 tools/playthrough_kit.py area-objects --params '{"kind":"triggers"}'
    python3 tools/playthrough_kit.py checkpoint "First camp" --note "Before travel"

Attach by default. A context manager owns and stops its own launch. Use a fresh
hero name (e.g. AgyWarden) at creation. Checkpoints write new manual slots
in the original profile. Automated combat retries use separate Paragon saves.
"""
import argparse
from collections import Counter
from datetime import datetime, timezone
import json
import logging
import math
import os
from pathlib import Path
import re
import time
from typing import Optional, Sequence
import uuid

if __package__:
    from . import paragon_mcp as bridge
else:
    import paragon_mcp as bridge

Gender = bridge.Gender
Race = bridge.Race
Class = bridge.Class
Background = bridge.Background
ROOT = Path(bridge.ROOT)
OUTPUT = ROOT / "scratch" / "playthrough"
STATE = ("status", "snapshot", "area_objects", "journal", "watchdog", "perf", "party")
LOG = logging.getLogger("playthrough")
ENCOUNTER_RADIUS = 25.0
# script.ldf's COMMAND_TYPE_WAIT: a party member's AI waits when it perceives no enemy (paragon-core `commands::WAIT`).
COMMAND_WAIT = 13

# Keyword arguments match BRP verbatim, including camelCase arguments like targetId.
METHODS = """
status campaign area_objects journal watchdog quit travel spawn select record screenshot camera
creatures pick command event run script talk dialogue choose pause cutscene movie trace stamps log
chargen_create chargen_options object snapshot use setposition immortal sight effect plot pin tutorials loot property party
follower tactics load save give gift store equip use_item quickbar levelup input mods memory perf gui
""".split()


class PlaythroughError(RuntimeError):
    """A game refusal, lost session or stalled action."""


def _write(path, data):
    tmp = path.with_suffix(f".{uuid.uuid4().hex}.tmp")
    tmp.write_text(json.dumps(data, ensure_ascii=False, indent=2, allow_nan=False) + "\n", encoding="utf-8")
    tmp.replace(path)


def _wrapper(method):
    def invoke(self, **params):
        return self.rpc(method, **params)
    invoke.__name__ = method
    invoke.__doc__ = f"Call paragon/{method} with the given RPC parameters."
    return invoke


def _reply(replies, strategy, visits):
    def score(pair):
        index, line = pair
        text = line.casefold()
        penalty = 20 * visits[index]
        if strategy == "explore":
            return 4 * ("?" in text) - 3 * ("leave" in text) - penalty
        if strategy == "kind":
            return (sum(word in text for word in ("help", "thank", "sorry", "please", "spare", "protect"))
                    - 5 * sum(word in text for word in ("kill", "attack", "threat", "die", "intimidate"))
                    - penalty)
        return 3 * any(word in text for word in ("agree", "deal", "accept", "let's", "persuade")) - penalty
    return max(enumerate(replies, 1), key=score)[0]


class ParagonClient:
    """One local BRP connection. start/stop own only processes launched here."""

    def __init__(self, port=None, *, exe=None, out_dir=OUTPUT, timeout=30):
        self.port = bridge.parse_port(port if port is not None else os.getenv("PARAGON_PORT", bridge.PORT), "port")
        self.exe = Path(exe or os.getenv("PARAGON_EXE") or
                        ROOT / "target" / "release" / ("paragon.exe" if os.name == "nt" else "paragon"))
        self.out = Path(out_dir).resolve()
        self.timeout = timeout
        self._owned = None

    def start(self, *, area="menu", env=None, timeout=120):
        if self._owned:
            raise PlaythroughError("client already started")
        self.out.mkdir(parents=True, exist_ok=True)
        options = dict(env or {})
        options["PARAGON_PORT"] = str(self.port)
        log = os.getenv("PARAGON_LOG_JSON") or str(self.out / f"engine-{time.time_ns()}.jsonl")
        options.setdefault("PARAGON_LOG_JSON", log)
        instance = f"playthrough_{self.port}"
        result = bridge.launch(dict(instance=instance, port=self.port, exe=str(self.exe.resolve()),
                                    area=area, env=options, waitSeconds=timeout))
        if not result["launched"]:
            raise PlaythroughError(result["why"])
        self._owned = bridge.game({"instance": instance})
        return result["status"]

    def stop(self):
        if self._owned:
            bridge.stop(self._owned)
            self._owned = None

    def __enter__(self):
        self.start()
        return self

    def __exit__(self, *_):
        self.stop()

    def rpc(self, method, /, **params):
        if self._owned and self._owned["process"].poll() is not None:
            self._event("engine_exit", method=method, code=self._owned["process"].returncode)
            raise PlaythroughError(f"engine exited before {method}")
        try:
            return bridge.rpc(f"paragon/{method}", params, timeout=self.timeout, port=self.port)
        except (OSError, json.JSONDecodeError) as exc:
            self._event("rpc_failure", method=method, error=type(exc).__name__)
            raise PlaythroughError(f"{method} failed ({exc})") from exc
        except RuntimeError as exc:
            raise PlaythroughError(f"{method} failed ({exc})") from exc

    def chargen_options(self, *, race: Optional[Race] = None, class_: Optional[Class] = None,
                        background: Optional[Background] = None, gender: Optional[Gender] = None):
        """Read the next choices. Include race and gender to list presets and sound sets."""
        choices = {"race": race, "class": class_, "background": background, "gender": gender}
        params = bridge.chargen_params({k: v for k, v in choices.items() if v is not None}, partial=True)
        return self.rpc("chargen_options", **params)

    def chargen(self, *, race: Race, class_: Class, background: Background, gender: Gender,
                preset: Optional[int] = None, soundSet: Optional[str] = None, name: Optional[str] = None,
                attributes: Optional[Sequence[Sequence[int]]] = None, abilities: Optional[Sequence[int]] = None,
                timeout=30):
        """Make the hero at the open creation screen, asking again while its movie has not begun."""
        choices = {"race": race, "class": class_, "background": background, "gender": gender}
        options = dict(preset=preset, soundSet=soundSet, name=name, attributes=attributes, abilities=abilities)
        choices.update({k: v for k, v in options.items() if v is not None})
        params = bridge.chargen_params(choices)
        deadline = time.monotonic() + timeout
        while True:
            try:
                return self.rpc("chargen_create", **params)
            except PlaythroughError as exc:
                if "has not begun" not in str(exc) or time.monotonic() >= deadline:
                    raise
            time.sleep(0.2)

    chargen_create = chargen

    def pin(self, pin=None, *, travel=False, **params):
        """Travel dispatches the active primary pin's click while the map is open."""
        if pin is not None:
            params["pin"] = pin
        return self.rpc("pin", travel=travel, **params)

    def _event(self, event, **fields):
        self.out.mkdir(parents=True, exist_ok=True)
        record = dict(time=datetime.now(timezone.utc).isoformat(), event=event, **fields)
        with (self.out / "events.jsonl").open("a", encoding="utf-8") as dest:
            print(json.dumps(record, ensure_ascii=False), file=dest)
        LOG.info("%s %s", event, fields)

    @staticmethod
    def _loading(status):
        # An autosave enters loading mode and pauses the world without loading an area.
        return (status.get("loading") or status.get("mode") == "loading"
                or (status.get("load") or {}).get("status") in ("queued", "in_progress"))

    def wait_settle(self, timeout=180, *, skip=False, request_id=None):
        """Require consecutive ready polls. Return at interactive dialogue or creation."""
        deadline = time.monotonic() + timeout
        media = None
        ready = None
        next_skip = 0
        status = None
        while time.monotonic() < deadline:
            status = self.status()
            load = status.get("load") or {}
            if request_id is not None and load.get("requestId") != request_id:
                raise PlaythroughError(f"load {request_id} superseded by {load}")
            if load.get("status") in ("failed", "interrupted"):
                raise PlaythroughError(f"load did not complete {load}")
            mode = status.get("mode")
            if self._loading(status):
                ready = media = None
            elif status["conversation"] and not (status.get("cutscene") or {}).get("holdingReplies"):
                return status
            else:
                movie = self.movie()
                cut = status.get("cutscene") or {}
                kind, clip = ("movie", movie) if movie.get("name") else ("cutscene", cut)
                if clip or mode in ("movie", "cutscene"):
                    ready = None
                    if clip:
                        key = (kind, clip.get("name"))
                        if key != media:
                            line = self.dialogue() if clip.get("line") else None
                            self._event("playback", kind=kind, clip=clip, dialogue=line)
                            media, next_skip = key, 0
                        elif (skip and time.monotonic() >= next_skip and clip.get("seconds", 0) > 0
                              and (clip.get("holdingReplies") or not (clip.get("line") or clip.get("ended")))):
                            # Space advances one marker. A held line can have several before replies open.
                            getattr(self, kind)(skip=True)
                            next_skip = time.monotonic() + 1
                else:
                    media = None
                    if ready is None:
                        ready = time.monotonic()
                    elif time.monotonic() - ready >= 0.5:
                        return status
            time.sleep(0.2)
        self._event("settle_timeout", status=status, media=media)
        raise PlaythroughError(f"settle timeout after {timeout}s, last status {status}")

    def _warnings(self, previous):
        """Resume across CLI invocations, resetting when the engine recreates its log."""
        try:
            first = self.log(limit=1)["lines"]
        except PlaythroughError as exc:
            if "PARAGON_LOG_JSON names no file" in str(exc):
                return [], {"available": False}
            raise
        epoch = first[0]["time"] if first else None
        cursor = previous.get("next", 0) if previous.get("epoch") == epoch else 0
        lines = []
        while True:
            page = self.log(level="warn", since=cursor, limit=1000)
            lines.extend(page["lines"])
            if len(page["lines"]) < 1000:
                return lines, {"available": True, "epoch": epoch, "next": page["next"]}
            if page["next"] <= cursor:
                raise PlaythroughError("log pagination stalled")
            cursor = page["next"]

    def _png(self, path):
        self.screenshot(path=str(path))
        deadline = time.monotonic() + self.timeout
        while time.monotonic() < deadline:
            if path.is_file() and path.stat().st_size >= 20:
                with path.open("rb") as image:
                    header = image.read(8)
                    image.seek(-12, 2)
                    if header == b"\x89PNG\r\n\x1a\n" and image.read() == b"\0\0\0\0IEND\xaeB`\x82":
                        return
            time.sleep(0.1)
        raise PlaythroughError(f"incomplete screenshot {path.name}")

    def checkpoint(self, name, note="", out_dir=None):
        """Publish a new profile slot and snapshot. Keep the save receipt even if capture fails."""
        if not name.strip():
            raise ValueError("a checkpoint needs a name")
        root = Path(out_dir or self.out).resolve()
        index = root / "checkpoints.json"
        entries = json.loads(index.read_text(encoding="utf-8")) if index.exists() else []
        previous = entries[-1].get("log", {}) if entries else {}
        status = self.wait_settle()
        if status.get("mode") not in ("explore", "combat") or not status.get("area"):
            raise PlaythroughError("checkpoint requires a playable area")
        if status["mode"] == "combat":
            # Combat mode persists through the final death animation. A save
            # during that interval loads straight into the defeat screen.
            actors = self.area_objects(kind="creatures")["creatures"]
            if not any(c["is_party_member"] and c["active"] and c["alive"] for c in actors):
                raise PlaythroughError("cannot checkpoint a defeated party")
        slug = re.sub(r"[^a-zA-Z0-9_-]+", "-", name).strip("-")[:64] or "checkpoint"
        folder = root / f"{len(entries)+1:04d}-{slug}-{uuid.uuid4().hex[:8]}"
        folder.mkdir(parents=True)
        save = self.save(name=name, format="original")
        receipt = {key: save[key] for key in ("character", "slot", "load", "bytes", "unwritten", "duplicateIds")}
        _write(folder / "save.json", receipt)
        path = Path(save["path"])
        if (not re.fullmatch(r"Slot_\d+", receipt["slot"]) or path.suffix.lower() != ".das"
                or not receipt["bytes"] or path.stat().st_size != receipt["bytes"]
                or not Path(str(path) + ".met").is_file()):
            raise PlaythroughError(f"invalid manual slot {receipt}")
        self._png(folder / "screen.png")
        state = {key: getattr(self, key)() for key in STATE}
        _write(folder / "state.json", state)
        warnings, log = self._warnings(previous)
        _write(folder / "warnings.json", warnings)
        entry = dict(name=name, note=note, folder=folder.name, save=receipt, area=status["area"],
                     time=datetime.now(timezone.utc).isoformat(), log=log, warnings=len(warnings),
                     issues=state["watchdog"]["issues"])
        entries.append(entry)
        _write(index, entries)
        return entry

    def run_dialogue(self, strategy="kind", max_steps=120):
        """Use English reply heuristics and vary choices on revisited branches."""
        if strategy not in ("kind", "pragmatic", "explore"):
            raise ValueError("unknown dialogue strategy")
        visits = {}
        transcript = []
        last = None
        changed = time.monotonic()
        accepted = False
        while (status := self.status())["conversation"]:
            if (status.get("cutscene") or {}).get("holdingReplies"):
                self.wait_settle(skip=True)
                changed = time.monotonic()
                continue
            line = self.dialogue()
            now = time.monotonic()
            if line != last:
                last, changed, accepted = line, now, False
                if line:
                    self._event("dialogue_line", **line)
            if now - changed > 25:
                self._event("dialogue_stall", line=line)
                raise PlaythroughError(f"dialogue stalled at {line}")
            if not line or accepted:
                time.sleep(0.2)
                continue
            key = (line.get("file"), line.get("lineId"), line["speaker"], line["line"], tuple(line["replies"]))
            count = visits.setdefault(key, Counter())
            if len(transcript) >= max_steps or sum(count.values()) >= max(3, len(line["replies"]) + 1):
                self._event("dialogue_loop", line=line, steps=len(transcript))
                raise PlaythroughError(f"dialogue loop or step limit at {line}")
            replies = line["replies"]
            pick = _reply(replies, strategy, count) if replies else None
            try:
                self.choose(**({"reply": pick} if pick else {}))
            except PlaythroughError as exc:
                if not any(text in str(exc) for text in ("still playing", "lockout", "automatically", "no conversation")):
                    raise
                time.sleep(0.25)
                continue
            accepted = True
            count[pick] += 1
            row = dict(line, reply=pick, chosen=replies[pick-1] if pick else None)
            transcript.append(row)
            self._event("dialogue_choice", **row)
            time.sleep(0.2)
        return transcript

    def _check_pause(self, status, *, destination=None):
        """Acknowledge tutorial popups. Return True when training already issued the move."""
        if not status.get("paused"):
            return False
        tutorials = self.tutorials()
        if destination is not None and status.get("mode") == "explore":
            if tutorials["trainingMode"] == 1:
                self._event("training_zoom")
                self.input(wheel=8)
                time.sleep(0.5)
                tutorials = self.tutorials()
                if not tutorials["worldPaused"]:
                    return False
            if tutorials["trainingMode"] == 2:
                # Issuing Orders needs the player's click event before it will accept Space.
                self._event("training_move", destination=destination)
                self.party(order=destination)
                time.sleep(0.5)
                tutorials = self.tutorials()
                if tutorials["trainingMode"] == 2 and tutorials["worldPaused"]:
                    self.input(key="Space")
                    time.sleep(0.5)
                    tutorials = self.tutorials()
                if not tutorials["worldPaused"]:
                    return True
        if tutorials["paused"] and not tutorials["trainingMode"]:
            self._event("tutorial", entries=tutorials["entries"])
            if not self.tutorials(consume="all")["worldPaused"]:
                return False
        self._event("action_paused", status=status, tutorials=tutorials)
        raise PlaythroughError("game paused, see events.jsonl")

    def walk_to(self, x, y, timeout=25.0):
        status = self.status()
        if self._loading(status):
            status = self.wait_settle()
            if status.get("conversation"):
                return status
        area = self.area_objects(kind="creatures")
        hero = area["hero"]
        if self.party()["controlled"] != hero["id"]:
            self.party(control=hero["id"])
        if not self._check_pause(status, destination=[x, y]):
            self.command(tag=f"#{hero['id']}", kind="move", to=[x, y], player=True, clear=True)
        start = progress = time.monotonic()
        last_position = hero["position"][:2]
        while time.monotonic() - start < timeout:
            time.sleep(0.5)
            status = self.status()
            if status.get("loading"):
                return self.wait_settle()
            if self._loading(status):
                status = self.wait_settle()
            if status.get("conversation") or status.get("cutscene"):
                return self.wait_settle()
            self._check_pause(status)
            current = self.area_objects(kind="creatures")
            if current["area"] != area["area"]:
                return self.wait_settle()
            hero = current["hero"]
            distance = math.dist(hero["position"][:2], (x, y))
            if distance <= 0.8:
                return hero
            # A route around an obstacle can lead away from the goal for several seconds.
            # Keep the overall timeout for paths that loop without reaching it.
            if math.dist(hero["position"][:2], last_position) > 0.15:
                last_position, progress = hero["position"][:2], time.monotonic()
            elif time.monotonic() - progress >= 5:
                break
        try:
            grid = self.stamps(at=hero["position"][:2])
        except PlaythroughError as exc:
            grid = {"unavailable": str(exc)}
        self._event("walk_stall", target=[x, y], hero=hero, party=self.party(), watchdog=self.watchdog(), grid=grid)
        raise PlaythroughError(f"walk stalled before {(x, y)} at {hero['position']}")

    def setup_party_tactics(self):
        """Use presets offered by each character's own scripts. Preserve edited tactics."""
        result = []
        for member in self.journal()["party"]:
            current = self.tactics(id=member["id"])
            presets = [p for p in current.get("presets", []) if p > 0]
            settings = {"enabled": True}
            if presets and not current["dirty"] and current.get("preset") not in presets:
                settings["preset"] = presets[0]
            result.append(self.tactics(id=member["id"], **settings))
        return result

    def _level_up_training(self, creature):
        # The first level-up lesson waits for the screen to open. Spending the
        # last point directly would remove the button while leaving play paused.
        if self.tutorials()["trainingMode"] != 4:
            return
        if self.status()["mode"] != "explore":
            raise PlaythroughError("level-up training requires exploration mode")
        self.gui(action="send", text=f"GoToLevelUp {creature} 0")
        if self.wait_settle()["mode"] != "chargen" or self.tutorials()["trainingMode"]:
            raise PlaythroughError("level-up screen did not complete training")
        # Leave the unedited screen before committing picks through levelup.
        self.input(key="Escape")
        if self.wait_settle()["mode"] != "explore":
            raise PlaythroughError("level-up screen did not close")
        self._event("training_level_up", creature=creature)

    def level_up_party(self):
        """Spend one legal pick at a time. Return any points the screen cannot spend."""
        results = []
        for member in self.journal()["party"]:
            if not member["can_level_up"]:
                continue
            self._level_up_training(member["id"])
            who = f"#{member['id']}"
            # Primary, secondary and survival attributes for warrior, mage and rogue.
            order = {1: (1, 1, 6, 2), 2: (4, 4, 3, 6), 3: (2, 2, 5, 6)}.get(member["class"], (6, 1, 2))
            spent = []
            while True:
                options = self.levelup(tag=who, options=True)
                points = options["points"]
                stats = self.object(id=member["id"])
                known = set(stats["abilities"])
                choices = []
                if points["attribute"] >= 1:
                    attr = min(dict.fromkeys(order), key=lambda a: stats["totals"][str(a)][0] / order.count(a))
                    choices.append({"attributes": [[attr, 1]]})
                if points["specialization"] >= 1:
                    choices.extend({"specializations": [i]} for i in options["specializations"] if i not in known)
                for ability in sorted(options["abilities"], key=lambda e: (e["prereq"] in known, e["depth"]), reverse=True):
                    if points["skill" if ability["kind"] == 3 else "talent"] >= 1 and ability["id"] not in known:
                        choices.append({"abilities": [ability["id"]]})
                if not choices:
                    break
                report = self.levelup(tag=who, **choices[0])
                if sum(report["before"].values()) <= sum(report["after"].values()):
                    raise PlaythroughError(f"no points spent for {who} {report}")
                spent.append(choices[0])
            results.append(dict(id=member["id"], spent=spent, left=points))
        return results

    def equip_best_gear(self):
        """Prefer intact, higher-value gear of the same base type. Fill empty armour slots."""
        changes = []
        for member in self.journal()["party"]:
            who = member["id"]
            stats = self.object(id=who)
            for slot in (0, 1, *range(3, 13)):
                old = stats["equipped"].get(str(slot))
                if (old and old.get("fixed", True)) or (not old and slot < 3):
                    continue
                candidates = [i for i in stats["inventory"] if i.get("slots", 0) & (1 << slot)
                              and not i["damaged"] and not i["fixed"]
                              and (not old or (old["base"] == i["base"] and
                                   (old["damaged"] or i["value"] > old["value"])))]
                for item in sorted(candidates, key=lambda i: i["value"], reverse=True):
                    result = self.equip(tag=f"#{who}", item=item["id"], slot=slot)
                    if result["equipped"]:
                        changes.append(result)
                        stats = self.object(id=who)
                        break
        return changes

    def fight_nearby(self, allow_immortal_fallback=True, max_seconds=90.0):
        """Run at most two attempts. Restore only immortality flags changed by the retry."""
        backup = None
        protected = []
        try:
            initial = self.area_objects(kind="creatures")
            if not self._enemies(initial):
                return {"retried": False, "loot": self._loot()}
            if allow_immortal_fallback:
                backup = self.save(name="Playthrough combat retry")["load"]
            for attempt in range(2):
                if attempt:
                    request = self.load(save=backup)
                    self.wait_settle(request_id=request["requestId"])
                    for actor in self.area_objects(kind="creatures")["creatures"]:
                        if actor["is_party_member"] and not actor["immortal"]:
                            tag = f"#{actor['id']}"
                            self.immortal(tag=tag, value=True)
                            protected.append(tag)
                if self._fight(max_seconds):
                    return {"retried": bool(attempt), "loot": self._loot()}
                report = {}
                for method in STATE:
                    try:
                        report[method] = getattr(self, method)()
                    except PlaythroughError as exc:
                        report[method] = {"unavailable": str(exc)}
                self._event("combat_wipe", attempt=attempt+1, backup=backup, state=report)
                if not backup:
                    break
            raise PlaythroughError("party wiped, see events.jsonl")
        finally:
            for tag in protected:
                self.immortal(tag=tag, value=False)

    @staticmethod
    def _enemies(area):
        pos = area["hero"]["position"]
        return sorted((c for c in area["creatures"] if c["active"] and c["hostile_to_hero"] and c["alive"]
                       and math.dist(pos, c["position"]) <= ENCOUNTER_RADIUS),
                      key=lambda c: math.dist(pos, c["position"]))

    def _fight(self, seconds):
        deadline = time.monotonic() + seconds
        self.setup_party_tactics()
        next_spell = 0
        reported = set()
        while time.monotonic() < deadline:
            status = self.status()
            if not status["loading"] and self._loading(status):
                status = self.wait_settle()
            if status["mode"] == "dead":
                return False
            if status["loading"] or status["conversation"] or status.get("cutscene"):
                raise PlaythroughError(f"combat interrupted ({status})")
            self._check_pause(status)
            area = self.area_objects(kind="creatures")
            allies = [c for c in area["creatures"] if c["is_party_member"] and c["alive"] and c["active"]]
            if not allies:
                return False
            enemies = self._enemies(area)
            if not enemies:
                return True
            diagnostic = self.watchdog()
            idle = {issue["id"] for issue in diagnostic["issues"] if issue["kind"] == "idle_in_combat"}
            if idle - reported:
                self._event("combat_idle", members=sorted(idle), watchdog=diagnostic)
            reported = idle
            for actor in allies:
                # A member waiting for want of a perceived enemy is as idle as one with no command: a player
                # orders the attack. Hostiles that perceive no one stand still, and so would the whole fight.
                if actor["current_command"] not in (None, COMMAND_WAIT) or actor["queued_commands"]:
                    continue
                if not (actor["is_controlled"] or actor["id"] in idle or actor["id"] == area["hero"]["id"]):
                    continue
                tag = f"#{actor['id']}"
                order = dict(kind="attack", tag=tag, targetId=enemies[0]["id"])
                if time.monotonic() >= next_spell and actor["is_controlled"]:
                    slots = self.quickbar(tag=tag).get("slots", [])
                    ability = next((s["ability"] for s in slots if s.get("usable") and s.get("hostile")
                                    and not s["item_tag"] and s["ability"] > 0), None)
                    if ability:
                        order.update(kind="ability", ability=ability)
                    next_spell = time.monotonic() + 4
                self.command(**order)
            time.sleep(0.5)
        self._event("combat_timeout", watchdog=self.watchdog(), area=self.area_objects(), party=self.party())
        raise PlaythroughError("combat timed out")

    def _loot(self):
        result = []
        # Distant quest corpses can already have bags when the area loads.
        area = self.area_objects(radius=ENCOUNTER_RADIUS)
        for actor in area["creatures"]:
            # A script can retire a combat actor in favour of a living recruit.
            # The hidden actor still owns its equipment and a linked bag.
            if actor["active"] and actor["dead"] and actor["lootable"] and not actor["is_party_member"]:
                result.append(self.loot(container=actor["id"]))
        for obj in area["placeables"]:
            # Corpse decay clears the hidden body_bag flag when it exposes the
            # dropped placeable. Only take accessible drops, never other containers.
            exposed = obj.get("template") == "gen_ip_bodybag" and not obj["body_bag"]
            if exposed and obj["active"] and obj["usable"] and obj["has_items"]:
                result.append(self.loot(container=obj["id"]))
        if any(row["failed"] for row in result):
            self._event("loot_incomplete", results=result)
        return result


for _method in METHODS:
    if _method not in ParagonClient.__dict__:
        setattr(ParagonClient, _method, _wrapper(_method))


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--port", type=int)
    parser.add_argument("--launch", action="store_true", help="start at the menu and quit after the command")
    parser.add_argument("--out-dir", type=Path, default=OUTPUT)
    parser.add_argument("--params", type=json.loads, default={}, help="RPC or gameplay keyword arguments as JSON")
    parser.add_argument("--note", default="")
    parser.add_argument("action", help="any paragon/* method, campaigns, checkpoint or a gameplay helper")
    parser.add_argument("name", nargs="?", help="checkpoint name, campaign module or pin tag")
    args = parser.parse_args()
    client = ParagonClient(args.port, out_dir=args.out_dir)
    method = args.action.removeprefix("paragon/").replace("-", "_")
    params = args.params
    if not isinstance(params, dict):
        parser.error("--params requires a JSON object")
    if method == "chargen":
        method = "chargen_create"
    if method in ("chargen_create", "chargen_options"):
        if "class_" in params:
            parser.error('use "class" in JSON')
        if "class" in params:
            params["class_"] = params.pop("class")
    if method == "campaigns":
        method, params = "campaign", {"list": True}
    if method == "checkpoint":
        if not args.name:
            parser.error("checkpoint needs a name")
        params.update(name=args.name, note=args.note)
    elif args.name:
        if method not in ("campaign", "pin"):
            parser.error("use --params for this method")
        params["module" if method == "campaign" else "pin"] = args.name
    helpers = ("checkpoint", "wait_settle", "walk_to", "fight_nearby", "run_dialogue",
               "level_up_party", "setup_party_tactics", "equip_best_gear")
    if method not in METHODS and method not in helpers:
        parser.error(f"unknown method {method}")
    try:
        if args.launch:
            client.start()
            client.wait_settle(skip=True)
        print(json.dumps(getattr(client, method)(**params), ensure_ascii=False, indent=2))
    except (RuntimeError, OSError, TypeError, ValueError) as exc:
        parser.exit(1, f"{exc}\n")
    finally:
        client.stop()


if __name__ == "__main__":
    main()
