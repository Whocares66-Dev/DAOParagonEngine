"""Paragon's remote control as MCP tools (issue #16): a stdio MCP server, no dependencies, that
starts and stops a Paragon built with `--features remote` and forwards each tool to its Bevy
Remote Protocol methods (`paragon/*`, crates/paragon/src/remote.rs) over HTTP on 127.0.0.1.

    .mcp.json: "paragon": {"command": "python", "args": ["tools/paragon_mcp.py"]}

The executable is target/debug/paragon.exe beside this folder unless PARAGON_EXE says otherwise;
it is built with `tools/build.ps1 build -p paragon --features remote`.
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
SHOTS = os.path.join(ROOT, "scratch", "shots")

state = {"process": None, "id": 0}


def rpc(method, params=None, timeout=10.0):
    state["id"] += 1
    body = json.dumps({"jsonrpc": "2.0", "id": state["id"], "method": method, "params": params}).encode()
    request = urllib.request.Request(
        f"http://127.0.0.1:{PORT}", data=body, headers={"Content-Type": "application/json"}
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


def launch(args):
    if state["process"] and state["process"].poll() is None:
        return {"launched": False, "why": "Paragon already runs", "pid": state["process"].pid}
    if not has_remote(EXE):
        return {
            "launched": False,
            "why": f"{EXE} has no remote control (built without the feature, e.g. by tools/check.ps1): "
            'build it with .\\tools\\build.ps1 build -p paragon --features remote (or "gui,remote")',
        }
    # Another session's game may answer on the port: refuse rather than start a second game there,
    # whose quit would then reach the other one.
    try:
        status = rpc("paragon/status", timeout=1.5)
        return {"launched": False, "why": f"a Paragon not started here already answers on {PORT}", "status": status}
    except Exception:
        pass
    env = dict(os.environ)
    env["PARAGON_REMOTE"] = str(PORT)
    for key, value in (args.get("env") or {}).items():
        env[key] = str(value)
    if args.get("path"):
        env["PARAGON_PATH"] = args["path"]
    log = open(os.path.join(ROOT, "scratch", "paragon_remote.log"), "w", encoding="utf-8")
    # Above normal, so the window never inherits the builds' BelowNormal (tools/env.ps1) and lags
    # behind rustc (the user, 2026-10-19).
    flags = getattr(subprocess, "ABOVE_NORMAL_PRIORITY_CLASS", 0)
    state["process"] = subprocess.Popen(
        [EXE, args.get("area", "bhm100ar_tower_level_1")],
        cwd=ROOT,
        env=env,
        stdout=log,
        stderr=subprocess.STDOUT,
        creationflags=flags,
    )
    deadline = time.time() + float(args.get("waitSeconds", 120))
    while time.time() < deadline:
        if state["process"].poll() is not None:
            return {"launched": False, "why": "Paragon exited; see scratch/paragon_remote.log"}
        try:
            return {"launched": True, "pid": state["process"].pid, "status": rpc("paragon/status", timeout=2.0)}
        except Exception:
            time.sleep(1.0)
    # This launch's own window, which nothing could drive, is not left running.
    stop(state["process"])
    return {"launched": False, "why": "no answer from the remote control in time; the window was closed"}


def stop(p):
    """This launcher's own Paragon ended: asked through the remote first, then terminated."""
    try:
        rpc("paragon/quit", timeout=2.0)
        p.wait(10)
        return
    except Exception:
        pass
    p.terminate()
    try:
        p.wait(10)
    except subprocess.TimeoutExpired:
        p.kill()


def quit_(_args):
    p = state["process"]
    if not p or p.poll() is not None:
        return {"quit": False, "why": "Paragon is not running"}
    stop(p)
    return {"quit": True}


def screenshot(args):
    os.makedirs(SHOTS, exist_ok=True)
    path = args.get("path") or os.path.join(SHOTS, f"remote_{int(time.time() * 1000)}.png")
    if os.path.exists(path):
        os.remove(path)
    rpc("paragon/screenshot", {"path": path})
    deadline = time.time() + 15
    while time.time() < deadline:
        if os.path.exists(path) and os.path.getsize(path) > 0:
            time.sleep(0.3)
            return {"path": path, "image": path}
        time.sleep(0.2)
    raise RuntimeError("the screenshot was not written in time")


def forward(method):
    return lambda args: rpc(method, args or None)


TOOLS = {
    "paragon_launch": (
        launch,
        "Start Paragon (built with --features remote) on an area, with its remote control on. "
        "area: an area or level (default bhm100ar_tower_level_1); path: vanilla|enhanced; env: more "
        "PARAGON_* switches; waitSeconds.",
        {"area": "string", "path": "string", "env": "object", "waitSeconds": "number"},
    ),
    "paragon_quit": (quit_, "Close the Paragon this server started.", {}),
    "paragon_status": (forward("paragon/status"), "Seconds run, paused, the area, whether a conversation plays.", {}),
    "paragon_screenshot": (
        screenshot,
        "The window's next frame as a PNG (the image is returned). path: where to save it.",
        {"path": "string"},
    ),
    "paragon_camera": (
        forward("paragon/camera"),
        "Read the camera; with position and target ([x, y, z], the game's coordinates, z up) place it.",
        {"position": "array", "target": "array"},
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
        "e.g. 200254 Arcane Bolt) and target (a tag) or to [x, y] (a ground target), as CommandUseAbility. "
        "clear: empty its queue first.",
        {
            "tag": "string",
            "kind": "string",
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
    "paragon_dialogue": (forward("paragon/dialogue"), "The conversation playing: speaker, line, replies.", {}),
    "paragon_choose": (
        forward("paragon/choose"),
        "Choose reply (from 1) in the conversation; without one, go on past a line that offers none.",
        {"reply": "number"},
    ),
    "paragon_use": (
        forward("paragon/use"),
        "Use a placeable (tag, or id for one of several sharing a tag) as the hero: EVENT_TYPE_USE to its script.",
        {"tag": "string", "id": "number"},
    ),
    "paragon_object": (
        forward("paragon/object"),
        "An object in full by tag or id (the hero with neither): state, locals, properties, abilities.",
        {"tag": "string", "id": "number"},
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
    quit_({})


if __name__ == "__main__":
    main()
