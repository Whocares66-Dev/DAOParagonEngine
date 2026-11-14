"""Paragon's remote control as MCP tools (issue #16): a stdio MCP server, no dependencies, that
starts and stops a Paragon built with `--features remote` and forwards each tool to its Bevy
Remote Protocol methods (`paragon/*`, crates/paragon/src/remote.rs) over HTTP on 127.0.0.1.

    .mcp.json: "paragon": {"command": "python", "args": ["tools/paragon_mcp.py"]}

The executable is target/debug/paragon.exe beside this folder unless PARAGON_EXE says otherwise;
it is built with `tools/build.ps1 build -p paragon --features remote`. A launch may name another
(`exe`, or a worktree's `worktree`) and another `port`, and gives the game a name (`instance`,
"main" by default): several run at once, each tool takes `instance` (the one launched last when
it is left out), and each is quit through its own remote (#85). Each keeps its saves and options
under its root's scratch/instances/<name> unless PARAGON_SAVES or PARAGON_OPTIONS says otherwise.
"""

import base64
import json
import os
import subprocess
import sys
import time
import urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
EXE = os.environ.get("PARAGON_EXE", os.path.join(ROOT, "target", "debug", "paragon.exe"))
PORT = int(os.environ.get("PARAGON_REMOTE_PORT", "15702"))

# The games this server started, by name: {"process", "port", "exe", "root"}; "last" the name
# a tool without `instance` goes to.
state = {"games": {}, "last": None, "id": 0}


def game(args):
    """The game a tool's `instance` names (the last launched where it names none)."""
    name = (args or {}).get("instance") or state["last"]
    if name not in state["games"]:
        raise RuntimeError(f"no Paragon {name!r} started here; launched: {sorted(state['games'])}")
    return state["games"][name]


def rpc(method, params=None, timeout=10.0, port=PORT):
    state["id"] += 1
    body = json.dumps({"jsonrpc": "2.0", "id": state["id"], "method": method, "params": params}).encode()
    request = urllib.request.Request(
        f"http://127.0.0.1:{port}", data=body, headers={"Content-Type": "application/json"}
    )
    with urllib.request.urlopen(request, timeout=timeout) as answer:
        reply = json.loads(answer.read())
    if "error" in reply:
        raise RuntimeError(reply["error"].get("message", str(reply["error"])))
    return reply.get("result")


def has_remote(exe):
    """Whether the exe was built with the remote control: its method names are in the binary. tools/check.ps1 ends
    with a plain `cargo build`, which leaves an exe without it, and a launch then waits for an answer that never
    comes."""
    try:
        with open(exe, "rb") as f:
            return b"paragon/status" in f.read()
    except OSError:
        return False


def scratch_defaults(env, root, name):
    """A test run's saves and options go to a folder of its own under `scratch` unless the caller names others: the
    defaults, %LOCALAPPDATA%\\Paragon's, are the player's."""
    folder = os.path.join(root, "scratch", "instances", name)
    env.setdefault("PARAGON_SAVES", os.path.join(folder, "saves"))
    env.setdefault("PARAGON_OPTIONS", os.path.join(folder, "options.ini"))
    os.makedirs(env["PARAGON_SAVES"], exist_ok=True)
    os.makedirs(os.path.dirname(env["PARAGON_OPTIONS"]) or ".", exist_ok=True)


def launch(args):
    name = args.get("instance") or "main"
    running = state["games"].get(name)
    if running and running["process"].poll() is None:
        return {"launched": False, "why": f"Paragon {name!r} already runs", "pid": running["process"].pid}
    exe = args.get("exe") or (
        os.path.join(args["worktree"], "target", "debug", "paragon.exe") if args.get("worktree") else EXE
    )
    root = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(exe))))
    port = int(args.get("port") or PORT)
    if any(g["port"] == port and g["process"].poll() is None for g in state["games"].values()):
        return {"launched": False, "why": f"another Paragon started here uses port {port}"}
    if not has_remote(exe):
        return {
            "launched": False,
            "why": f"{exe} has no remote control (built without the feature, e.g. by tools/check.ps1): "
            'build it with .\\tools\\build.ps1 build -p paragon --features remote (or "gui,remote")',
        }
    # Another session's game may answer on the port: refuse rather than start a second game there,
    # whose quit would then reach the other one.
    try:
        status = rpc("paragon/status", timeout=1.5, port=port)
        return {"launched": False, "why": f"a Paragon not started here already answers on {port}", "status": status}
    except Exception:
        pass
    env = dict(os.environ)
    env["PARAGON_REMOTE"] = str(port)
    for key, value in (args.get("env") or {}).items():
        env[key] = str(value)
    scratch_defaults(env, root, name)
    log_name = "paragon_remote.log" if name == "main" else f"paragon_remote_{name}.log"
    os.makedirs(os.path.join(root, "scratch"), exist_ok=True)
    log_path = os.path.join(root, "scratch", log_name)
    # The log as JSON lines too (#86), whole, for paragon_log.
    env.setdefault("PARAGON_LOG_JSON", os.path.splitext(log_path)[0] + ".jsonl")
    log = open(log_path, "w", encoding="utf-8")
    # Above normal, so the window never inherits the builds' BelowNormal (tools/env.ps1) and lags
    # behind rustc (the user, 2026-10-19).
    flags = getattr(subprocess, "ABOVE_NORMAL_PRIORITY_CLASS", 0)
    process = subprocess.Popen(
        [exe, args.get("area", "bhm100ar_tower_level_1")],
        cwd=root,
        env=env,
        stdout=log,
        stderr=subprocess.STDOUT,
        creationflags=flags,
    )
    g = {"process": process, "port": port, "exe": exe, "root": root}
    state["games"][name] = g
    state["last"] = name
    deadline = time.time() + float(args.get("waitSeconds", 120))
    while time.time() < deadline:
        if process.poll() is not None:
            return {"launched": False, "why": f"Paragon exited; see {log_path}"}
        try:
            status = rpc("paragon/status", timeout=2.0, port=port)
            return {"launched": True, "instance": name, "pid": process.pid, "port": port, "log": log_path,
                    "logJson": env["PARAGON_LOG_JSON"], "status": status}
        except Exception:
            time.sleep(1.0)
    # This launch's own window, which nothing could drive, is not left running.
    stop(g)
    return {"launched": False, "why": "no answer from the remote control in time; the window was closed"}


def stop(g):
    """A Paragon this server started ended: asked through its own remote first, then terminated."""
    p = g["process"]
    try:
        rpc("paragon/quit", timeout=2.0, port=g["port"])
        p.wait(10)
        return
    except Exception:
        pass
    p.terminate()
    try:
        p.wait(10)
    except subprocess.TimeoutExpired:
        p.kill()


def quit_(args):
    g = game(args)
    if g["process"].poll() is not None:
        return {"quit": False, "why": "Paragon is not running"}
    stop(g)
    return {"quit": True}


def quit_all():
    for g in state["games"].values():
        if g["process"].poll() is None:
            stop(g)


def instances(_args):
    return {
        "last": state["last"],
        "instances": {
            n: {"pid": g["process"].pid, "port": g["port"], "exe": g["exe"], "running": g["process"].poll() is None}
            for n, g in state["games"].items()
        },
    }


def screenshot(args):
    g = game(args)
    shots = os.path.join(g["root"], "scratch", "shots")
    os.makedirs(shots, exist_ok=True)
    path = args.get("path") or os.path.join(shots, f"remote_{int(time.time() * 1000)}.png")
    if os.path.exists(path):
        os.remove(path)
    rpc("paragon/screenshot", {"path": path}, port=g["port"])
    deadline = time.time() + 15
    while time.time() < deadline:
        if os.path.exists(path) and os.path.getsize(path) > 0:
            time.sleep(0.3)
            return {"path": path, "image": path}
        time.sleep(0.2)
    raise RuntimeError("the screenshot was not written in time")


def forward(method):
    def call(args):
        g = game(args)
        params = {k: v for k, v in (args or {}).items() if k != "instance"}
        return rpc(method, params or None, port=g["port"])

    return call


TOOLS = {
    "paragon_launch": (
        launch,
        "Start Paragon (built with --features remote) on an area, with its remote control on. "
        "area: an area or level (default bhm100ar_tower_level_1); env: more "
        "PARAGON_* switches; waitSeconds; exe, or worktree (its target/debug/paragon.exe), for another "
        "build; port (default 15702; refused if anything answers there); instance, its name (default "
        "main), which the other tools take to choose among several.",
        {
            "area": "string",
            "env": "object",
            "waitSeconds": "number",
            "exe": "string",
            "worktree": "string",
            "port": "number",
        },
    ),
    "paragon_quit": (quit_, "Close a Paragon this server started (instance, or the last launched).", {}),
    "paragon_instances": (instances, "The Paragons this server started: name, pid, port, exe, running.", {}),
    "paragon_status": (forward("paragon/status"), "Seconds run, paused, the area, whether a conversation plays.", {}),
    "paragon_screenshot": (
        screenshot,
        "The window's next frame as a PNG (the image is returned). path: where to save it.",
        {"path": "string"},
    ),
    "paragon_log": (
        forward("paragon/log"),
        "The log's lines, each whole, as JSON (time, level, target, message, fields), from the PARAGON_LOG_JSON file a "
        "launch here writes: since (a line number, 0 the first; the answer's next goes on), level (error, warn, info, "
        "debug, trace: it and the more severe), target (a prefix, paragon::world), contains (in the message, without "
        "case), limit (default 200).",
        {"since": "number", "level": "string", "target": "string", "contains": "string", "limit": "number"},
    ),
    "paragon_camera": (
        forward("paragon/camera"),
        "Read the camera; with position and target ([x, y, z], the game's coordinates, z up) place it.",
        {"position": "array", "target": "array"},
    ),
    "paragon_input": (
        forward("paragon/input"),
        "The player's hands, through the window's own input (what the camera, walk, quickbar and interface read): "
        "cursor [x, y] (window pixels from the top left); key or keys (KeyCode names: KeyW, Space, Digit1, F5, "
        "ArrowUp, ShiftLeft) held for seconds (0 or absent: a tap), or action press|release to hold or let go; "
        "button Left|Right|Middle the same way; motion [dx, dy] of the mouse spread over frames; wheel notches "
        "(positive in toward the close view).",
        {
            "cursor": "array",
            "key": "string",
            "keys": "array",
            "seconds": "number",
            "action": "string",
            "button": "string",
            "motion": "array",
            "frames": "number",
            "wheel": "number",
        },
    ),
    "paragon_creatures": (
        forward("paragon/creatures"),
        "The area's creatures: id, tag, place (game coordinates), facing, the command under way and how "
        "many wait, AMBIENT_SYSTEM_STATE, conversation. near [x, y] and radius filter.",
        {"near": "array", "radius": "number"},
    ),
    "paragon_command": (
        forward("paragon/command"),
        "Give a creature (tag) a command: kind move|jump with to [x, y]; turn with facing (degrees); play "
        "with animation (a row of the animation tables) and loops; wait with seconds; attack with target "
        "(the tag of the creature to swing at once, as CommandAttack); ability with ability (an abi_base ID, "
        "e.g. 200254 Arcane Bolt) and target (a tag) or to [x, y] (a ground target): a selected creature's is the "
        "player's order (the quickbar's, at the back of the queue), any other's a script's CommandUseAbility. "
        "clear: empty its queue first. A move of the creature the player controls is the player's order (run as the "
        "party's run/walk toggle says, on by default); another creature's is a script's walk; run and player "
        "(booleans) say otherwise.",
        {
            "tag": "string",
            "kind": "string",
            "run": "boolean",
            "player": "boolean",
            "to": "array",
            "facing": "number",
            "animation": "number",
            "loops": "number",
            "seconds": "number",
            "target": "string",
            "ability": "number",
            "clear": "boolean",
        },
    ),
    "paragon_event": (
        forward("paragon/event"),
        "Send an object (tag) an event of a type (script.ldf's or events_h's EVENT_TYPE_*), with ints.",
        {"tag": "string", "type": "number", "ints": "array"},
    ),
    "paragon_talk": (
        forward("paragon/talk"),
        "Open a creature's (tag) conversation, its own or file; with line, at that line, its conditions not asked.",
        {"tag": "string", "file": "string", "line": "number"},
    ),
    "paragon_cutscene": (
        forward("paragon/cutscene"),
        "The cutscene playing (name, seconds, run time, whether a line's); name loads one as LoadCutscene does, "
        "skip true skips it as Space does, actors true lists each actor's place and the camera's actor.",
        {"name": "string", "skip": "boolean", "actors": "boolean"},
    ),
    "paragon_movie": (
        forward("paragon/movie"),
        "The Bink movie playing (name, seconds, length, queued); name plays one as PlayMovie does, skip true skips it as "
        "Space does.",
        {"name": "string", "skip": "boolean"},
    ),
    "paragon_dialogue": (forward("paragon/dialogue"), "The conversation playing: speaker, line, replies.", {}),
    "paragon_choose": (
        forward("paragon/choose"),
        "Choose reply (from 1) in the conversation; without one, go on past a line that offers none.",
        {"reply": "number"},
    ),
    "paragon_equip": (
        forward("paragon/equip"),
        "Equip an item a creature (tag) carries, by its tag or resource (item), in an inventory slot (default 0, the "
        "main hand), as the inventory screen does.",
        {"tag": "string", "item": "string", "slot": "number"},
    ),
    "paragon_use": (
        forward("paragon/use"),
        "Use a placeable (tag, or id for one of several sharing a tag) as the hero: EVENT_TYPE_USE to its script.",
        {"tag": "string", "id": "number"},
    ),
    "paragon_store": (
        forward("paragon/store"),
        "A store by tag (store_camp_bodahn): its money, marks, buy lists and stock; markup and markdown set, an item "
        "id sold to it (sell) or bought from it (buy), count of each, as the store screen trades.",
        {"tag": "string", "markup": "number", "markdown": "number", "sell": "number", "buy": "number", "count": "number"},
    ),
    "paragon_gift": (
        forward("paragon/gift"),
        "Give an item (item: an id from the party's backpack) to a follower (tag or id), as the gift screen does: "
        "EVENT_TYPE_GIFT_ITEM to the follower; the scripts change the approval and destroy the item.",
        {"tag": "string", "id": "number", "item": "number"},
    ),
    "paragon_object": (
        forward("paragon/object"),
        "An object in full by tag or id (the hero with neither): state, locals, properties, abilities.",
        {"tag": "string", "id": "number"},
    ),
    "paragon_snapshot": (
        forward("paragon/snapshot"),
        "One frame's state in Eluvian's snapshot schema (eluvian/snapshot 1), for its snapshot_diff against the "
        "game's: area, mode, paused, gameTime (the world clock a save keeps, seconds), every creature of the area "
        "keyed tag|template#k, the party and the one controlled. plots [name] adds their flags, vars [{object, name, "
        "type}] locals, file a path to write it to as well.",
        {"plots": "array", "vars": "array", "file": "string"},
    ),
    "paragon_chargen": (
        forward("paragon/chargen"),
        "Make the hero as character creation does: race (1 dwarf, 2 elf, 3 human), gender (1, 2), class (1 "
        "warrior, 2 mage, 3 rogue), background (1 Dalish, 2 commoner, 3 city, 4 Circle, 5 noble), name, "
        "soundSet, attributes [[property, points]], abilities [id]. The origin's area loads after.",
        {
            "race": "number",
            "gender": "number",
            "class": "number",
            "background": "number",
            "name": "string",
            "soundSet": "string",
            "attributes": "array",
            "abilities": "array",
        },
    ),
    "paragon_pause": (forward("paragon/pause"), "Pause (paused true) or go on (false).", {"paused": "boolean"}),
    "paragon_trace": (
        forward("paragon/trace"),
        "The scripts' events delivered and commands begun and ended since line `after`.",
        {"after": "number"},
    ),
}


def schema(fields):
    # Every tool takes the game it goes to.
    fields = {"instance": "string", **fields}
    return {"type": "object", "properties": {k: {"type": v} for k, v in fields.items()}}


def call(name, args):
    handler = TOOLS[name][0]
    result = handler(args or {})
    content = [{"type": "text", "text": json.dumps(result, indent=1)}]
    if isinstance(result, dict) and result.get("image"):
        with open(result["image"], "rb") as f:
            content.append({"type": "image", "data": base64.b64encode(f.read()).decode(), "mimeType": "image/png"})
    return {"content": content}


def handle(message):
    method, mid = message.get("method"), message.get("id")
    if method == "initialize":
        result = {
            "protocolVersion": message.get("params", {}).get("protocolVersion", "2024-11-05"),
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "paragon", "version": "0.1.0"},
            "instructions": "Drives a running Paragon (the Bevy Dragon Age: Origins): paragon_launch first, "
            "paragon_quit after. Positions are the game's (z up), as Eluvian's are.",
        }
    elif method == "tools/list":
        result = {
            "tools": [
                {"name": n, "description": d, "inputSchema": schema(f)} for n, (_, d, f) in TOOLS.items()
            ]
        }
    elif method == "tools/call":
        params = message.get("params", {})
        try:
            result = call(params.get("name"), params.get("arguments"))
        except Exception as e:  # the tool's failure, told as the tool's answer
            result = {"content": [{"type": "text", "text": f"{type(e).__name__}: {e}"}], "isError": True}
    elif method == "ping":
        result = {}
    elif mid is None:
        return None  # a notification
    else:
        return {"jsonrpc": "2.0", "id": mid, "error": {"code": -32601, "message": f"no method {method}"}}
    return {"jsonrpc": "2.0", "id": mid, "result": result}


def main():
    for raw in sys.stdin:
        raw = raw.strip()
        if not raw:
            continue
        reply = handle(json.loads(raw))
        if reply is not None:
            sys.stdout.write(json.dumps(reply) + "\n")
            sys.stdout.flush()
    quit_all()


if __name__ == "__main__":
    main()
