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

paragon_compare (#84) puts a Paragon and the game, Eluvian running in it with DAOPhotoCam, at one camera and answers
the two pictures side by side and differenced; it alone needs Pillow (the game's pictures are JPEG).
"""

import base64
from enum import Enum
import json
import math
import os
import socket
import subprocess
import sys
import time
import urllib.error
import urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def default_exe(root, platform=None):
    plat = sys.platform if platform is None else platform
    binary = "paragon.exe" if plat.startswith(("win", "cygwin", "msys")) else "paragon"
    return os.path.join(root, "target", "debug", binary)


def build_hint(platform=None):
    plat = sys.platform if platform is None else platform
    if plat.startswith(("win", "cygwin", "msys")):
        return r'.\tools\build.ps1 build -p paragon --features remote (or "gui,remote")'
    return 'cargo build -p paragon --features remote (or "gui,remote")'


EXE = os.environ.get("PARAGON_EXE") or default_exe(ROOT)
PORT = int(os.environ.get("PARAGON_REMOTE_PORT", "15702"))

# The games this server started, by name: {"process", "port", "exe", "root"}; "last" the name
# a tool without `instance` goes to.
state = {"games": {}, "last": None, "id": 0}


def game(args, active=True):
    """The game a tool's `instance` names (the last launched where it names none)."""
    name = (args or {}).get("instance") or state["last"]
    if name not in state["games"]:
        raise RuntimeError(f"no Paragon {name!r} started here; launched: {sorted(state['games'])}")
    g = state["games"][name]
    if active and g["process"].poll() is not None:
        raise RuntimeError(f"Paragon {name!r} is not running")
    return g


def _rpc_once(method, params, timeout, port):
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


def rpc(method, params=None, timeout=10.0, port=PORT):
    """Wait for creation's rendered pictures without ever submitting the choices a second time."""
    # Older engines silently substitute numeric defaults for named choices.
    if method == "paragon/chargen":
        raise ValueError("use paragon/chargen_create with named character choices")
    if method != "paragon/chargen_create":
        return _rpc_once(method, params, timeout, port)

    # The engine gives the render 40 seconds. Leave time to retrieve its result on a busy frame.
    # On Python 3.9 socket.timeout is still distinct from TimeoutError.
    timeouts = (TimeoutError, socket.timeout)
    remaining = 60.0
    deadline = time.monotonic() + remaining
    if timeout is None:
        timeout = remaining
    ticket = params.get("result") if isinstance(params, dict) and len(params) == 1 else None
    while True:
        try:
            reply = _rpc_once(method, params, min(timeout, remaining), port)
        except (*timeouts, urllib.error.URLError) as exc:
            # Loading the origin can hold a result request past its HTTP timeout. Only reads are safe to repeat.
            if ticket is None or not isinstance(getattr(exc, "reason", exc), timeouts):
                raise
        else:
            if not isinstance(reply, dict) or "creating" not in reply:
                return reply
            pending = reply["creating"]
            if type(pending) is not int or not 0 <= pending < 2**64:
                raise RuntimeError(f"paragon/chargen_create returned an invalid creation ID: {pending!r}")
            if ticket is not None and pending != ticket:
                raise RuntimeError(f"paragon/chargen_create changed creation ID from {ticket} to {pending}")
            ticket = pending
        params = {"result": ticket}
        time.sleep(0.2)
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            raise RuntimeError(f"paragon/chargen_create timed out waiting for creation {ticket}")


def has_remote(exe):
    """Whether the exe was built with the remote control: its method or plugin names are in the binary.
    Release LTO builds can inline short literals like `paragon/status` (14 bytes) into immediate loads, while
    `ParagonRemotePlugin` (compiled only under `cfg(feature = "remote")`) stays in `.rdata`. tools/check.ps1 ends
    with a plain `cargo build`, which leaves an exe without it, and a launch then waits for an answer that never
    comes."""
    try:
        with open(exe, "rb") as f:
            data = f.read()
        return b"paragon/status" in data or b"ParagonRemotePlugin" in data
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


def parse_port(value, label):
    if isinstance(value, bool):
        raise ValueError(f"invalid {label}: {value!r}")
    if isinstance(value, int):
        port = value
    elif isinstance(value, float) and value.is_integer():
        port = int(value)
    elif isinstance(value, str) and value.strip().isdigit():
        port = int(value.strip())
    else:
        raise ValueError(f"invalid {label}: {value!r}")
    if not 1 <= port <= 65535:
        raise ValueError(f"invalid {label}: {port} (must be 1..65535)")
    return port


def resolve_port(args):
    extra_env = args.get("env") or {}
    arg_port = parse_port(args["port"], "port") if args.get("port") is not None else None
    env_port = (
        parse_port(extra_env["PARAGON_REMOTE"], "env.PARAGON_REMOTE") if "PARAGON_REMOTE" in extra_env else None
    )
    if arg_port is not None and env_port is not None and arg_port != env_port:
        raise ValueError(f"conflicting ports: port={arg_port} and env.PARAGON_REMOTE={env_port}")
    if arg_port is not None:
        return arg_port
    if env_port is not None:
        return env_port
    return PORT


def launch(args):
    name = args.get("instance") or "main"
    running = state["games"].get(name)
    if running and running["process"].poll() is None:
        return {"launched": False, "why": f"Paragon {name!r} already runs", "pid": running["process"].pid}
    exe = args.get("exe") or (default_exe(args["worktree"]) if args.get("worktree") else EXE)
    root = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(exe))))
    try:
        port = resolve_port(args)
    except ValueError as e:
        return {"launched": False, "why": str(e)}
    if any(g["port"] == port and g["process"].poll() is None for g in state["games"].values()):
        return {"launched": False, "why": f"another Paragon started here uses port {port}"}
    if not os.path.isfile(exe):
        return {"launched": False, "why": f"{exe} does not exist: build it with {build_hint()}"}
    if not has_remote(exe):
        return {
            "launched": False,
            "why": f"{exe} has no remote control (built without the remote feature): build it with {build_hint()}",
        }
    # Another session's game may answer on the port: refuse rather than start a second game there,
    # whose quit would then reach the other one.
    try:
        status = rpc("paragon/status", timeout=1.5, port=port)
        return {"launched": False, "why": f"a Paragon not started here already answers on {port}", "status": status}
    except Exception:
        pass
    env = dict(os.environ)
    for key, value in (args.get("env") or {}).items():
        env[key] = str(value)
    env["PARAGON_REMOTE"] = str(port)
    scratch_defaults(env, root, name)
    log_name = "paragon_remote.log" if name == "main" else f"paragon_remote_{name}.log"
    os.makedirs(os.path.join(root, "scratch"), exist_ok=True)
    log_path = os.path.join(root, "scratch", log_name)
    # The log as JSON lines too (#86), whole, for paragon_log.
    env.setdefault("PARAGON_LOG_JSON", os.path.splitext(log_path)[0] + ".jsonl")
    # Above normal, so the window never inherits the builds' BelowNormal (tools/env.ps1) and lags
    # behind rustc (the user, 2026-10-19).
    flags = getattr(subprocess, "ABOVE_NORMAL_PRIORITY_CLASS", 0)
    # A new game or a loaded save chooses its own area (the origin's start, the save's area): no level named then.
    starts_itself = "PARAGON_NEW_GAME" in env or "PARAGON_LOAD" in env
    # "menu" names none either: the game starts at its start menu, as a player's does.
    area = args.get("area") or (None if starts_itself else "bhm100ar_tower_level_1")
    if area == "menu":
        area = None
    with open(log_path, "w", encoding="utf-8") as log:
        process = subprocess.Popen(
            [exe] + ([area] if area else []),
            cwd=root,
            env=env,
            stdout=log,
            stderr=subprocess.STDOUT,
            creationflags=flags,
        )
    # Invalidate stale stopped entries that previously held this port so old instance names cannot target it.
    for other, og in list(state["games"].items()):
        if other != name and og["port"] == port and og["process"].poll() is not None:
            del state["games"][other]
            if state["last"] == other:
                state["last"] = None
    previous_last = state["last"]
    g = {"process": process, "port": port, "exe": exe, "root": root}
    state["games"][name] = g
    state["last"] = name
    deadline = time.time() + float(args.get("waitSeconds", 120))
    while time.time() < deadline:
        if process.poll() is not None:
            if state["games"].get(name) is g:
                del state["games"][name]
            state["last"] = previous_last if previous_last in state["games"] else None
            return {"launched": False, "why": f"Paragon exited; see {log_path}"}
        try:
            status = rpc("paragon/status", timeout=2.0, port=port)
            notify_tools_changed()
            return {"launched": True, "instance": name, "pid": process.pid, "port": port, "log": log_path,
                    "logJson": env["PARAGON_LOG_JSON"], "status": status}
        except Exception:
            time.sleep(1.0)
    # This launch's own window, which nothing could drive, is not left running.
    stop(g)
    if state["games"].get(name) is g:
        del state["games"][name]
    state["last"] = previous_last if previous_last in state["games"] else None
    return {"launched": False, "why": "no answer from the remote control in time; the window was closed"}


def notify_tools_changed():
    """Notifies the MCP client that mod-registered tools may have been added or removed."""
    sys.stdout.write(json.dumps({"jsonrpc": "2.0", "method": "notifications/tools/list_changed"}) + "\n")
    sys.stdout.flush()


def active_mod_tools():
    """Queries live mod-registered tools from the active Paragon instance, if any is running."""
    name = state.get("last")
    if not name or name not in state["games"]:
        return []
    g = state["games"][name]
    if g["process"].poll() is not None:
        return []
    try:
        reply = rpc("paragon/mod_tools", {}, timeout=2.0, port=g["port"])
    except Exception:
        return []
    out = []
    for item in (reply or {}).get("tools", []):
        tool_name = item.get("name")
        if not tool_name or tool_name in TOOLS:
            continue
        raw_schema = item.get("inputSchema")
        if isinstance(raw_schema, dict):
            props = dict(raw_schema.get("properties") or {})
            props.setdefault("instance", {"type": "string"})
            input_schema = {**raw_schema, "type": "object", "properties": props}
        else:
            input_schema = {"type": "object", "properties": {"instance": {"type": "string"}}}
        entry = {
            "name": tool_name,
            "description": item.get("description", ""),
            "inputSchema": input_schema,
        }
        if item.get("readOnly"):
            entry["annotations"] = {"readOnlyHint": True}
        out.append(entry)
    return out


def mods_tool(args):
    args = dict(args or {})
    g = game(args)
    args.pop("instance", None)
    result = rpc("paragon/mods", args, port=g["port"])
    if args.get("reload"):
        notify_tools_changed()
    return result


def call_mod_tool(name, args):
    args = dict(args or {})
    g = game(args)
    args.pop("instance", None)
    return rpc("paragon/mod_tool", {"name": name, "arguments": args}, port=g["port"])


def stop(g):
    """A Paragon this server started ended: asked through its own remote first, then terminated."""
    p = g["process"]
    if p.poll() is not None:
        return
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
    g = game(args, active=False)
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
    raw_path = args.get("path")
    if raw_path:
        path = os.path.abspath(raw_path)
        os.makedirs(os.path.dirname(path) or ".", exist_ok=True)
    else:
        os.makedirs(shots, exist_ok=True)
        path = os.path.abspath(os.path.join(shots, f"remote_{int(time.time() * 1000)}.png"))
    parent = os.path.dirname(path)
    stem, ext = os.path.splitext(os.path.basename(path))
    tmp = os.path.join(parent, f".{stem}.{os.getpid()}.{time.time_ns()}.tmp{ext or '.png'}")
    try:
        rpc("paragon/screenshot", {"path": tmp}, port=g["port"])
        deadline = time.time() + 15
        while time.time() < deadline:
            if os.path.exists(tmp) and os.path.getsize(tmp) > 0:
                time.sleep(0.3)
                os.replace(tmp, path)
                return {"path": path, "image": path}
            time.sleep(0.2)
        raise RuntimeError("the screenshot was not written in time")
    finally:
        if os.path.exists(tmp):
            try:
                os.remove(tmp)
            except OSError:
                pass


# Eluvian's REST port in the game (its README: POST /api/tool/<name>); an instance of its own answers on another.
ELUVIAN_PORT = int(os.environ.get("ELUVIAN_PORT", "8930"))
# How long a save's load may take: from the main menu one took 14 s in the game (DAOEluvianMCP's bridge, load_save).
LOAD_SECONDS = 180.0
# How long a picture or the interface key may take to show: a frame or a few, the movies stepping after the key.
SETTLE_SECONDS = 10.0


def eluvian(name, arguments=None, port=ELUVIAN_PORT, timeout=30.0):
    """One of the game's tools through Eluvian's REST API: its answer, or its refusal raised."""
    body = json.dumps(arguments or {}).encode()
    request = urllib.request.Request(
        f"http://127.0.0.1:{port}/api/tool/{name}", data=body, headers={"Content-Type": "application/json"}
    )
    try:
        with urllib.request.urlopen(request, timeout=timeout) as answer:
            reply = json.loads(answer.read() or b"null")
    except urllib.error.HTTPError as e:
        try:
            message = json.loads(e.read()).get("error")
        except (ValueError, AttributeError):
            message = None
        raise RuntimeError(f"the game's {name}: {message or f'HTTP {e.code}'}") from None
    except urllib.error.URLError as e:
        raise RuntimeError(f"no Eluvian answers on {port}: {e.reason}") from None
    # A picture's answer comes as {data, content}: the data is what was asked for.
    if isinstance(reply, dict) and set(reply) == {"data", "content"}:
        reply = reply["data"]
    return reply


def eluvian_load(save, port):
    """The game loads a save as Eluvian's bridge asks it (`saves` load, then the `eluvian.game.loaded` event)."""
    asked = eluvian("saves", {"action": "load", **save}, port=port)
    if not (isinstance(asked, dict) and asked.get("asked")):
        raise RuntimeError(f"the game did not take the load: {asked}")
    deadline = time.time() + LOAD_SECONDS
    while time.time() < deadline:
        event = eluvian(
            "wait_for",
            {"topic": "eluvian.game.loaded", "since": asked.get("cursor", 0), "timeoutMs": 5000},
            port=port,
        )
        if isinstance(event, dict) and event.get("found"):
            return
    raise RuntimeError("the game took the load but did not end it in time (a Force Load dialog?)")


def paragon_load(g, save):
    """Ask Paragon to load `save` and poll `paragon/status` until that request finishes."""
    queued = rpc("paragon/load", save, timeout=LOAD_SECONDS, port=g["port"])
    request_id = queued.get("requestId") if isinstance(queued, dict) else None
    if request_id is None:
        raise RuntimeError(f"paragon/load did not return a requestId: {queued!r}")
    deadline = time.time() + LOAD_SECONDS
    while time.time() < deadline:
        status = rpc("paragon/status", port=g["port"])
        load = status.get("load") if isinstance(status, dict) else None
        if isinstance(load, dict) and load.get("requestId") == request_id:
            state = load.get("status")
            if state == "loaded" and not status.get("loading"):
                return
            if state == "failed":
                error = load.get("error") or "unknown error"
                raise RuntimeError(f"paragon/load failed for {save!r}: {error}")
            if state == "interrupted":
                raise RuntimeError(f"paragon/load was interrupted for {save!r}")
        time.sleep(0.2)
    raise RuntimeError(f"paragon/load did not finish in time for {save!r}")


def wait_for(test, what):
    deadline = time.time() + SETTLE_SECONDS
    while time.time() < deadline:
        if test():
            return
        time.sleep(0.2)
    raise RuntimeError(f"{what} did not happen in time")


def paragon_interface_hidden(g, hidden):
    """Puts Paragon's main interface down or up with the interface key (HideMainInterface, V by default): what it was."""
    was = rpc("paragon/status", port=g["port"]).get("interfaceHidden")
    if was is None or was == hidden:
        return was
    rpc("paragon/input", {"key": "KeyV"}, port=g["port"])
    wait_for(lambda: rpc("paragon/status", port=g["port"]).get("interfaceHidden") == hidden, "the interface key")
    return was


def compose(vanilla, paragon, size=None):
    """The two pictures at one size, the game's on the left: (side by side, difference, mean difference per channel in
    0..255). Both must be of one aspect, or the same vertical field of view shows different views."""
    from PIL import Image, ImageChops, ImageStat

    a, b = vanilla.convert("RGB"), paragon.convert("RGB")
    # A pixel's rounding apart, either way, is one aspect.
    if abs(a.width * b.height - b.width * a.height) > max(a.width, a.height, b.width, b.height):
        raise RuntimeError(
            f"the pictures differ in aspect, the game's {a.width}x{a.height} and Paragon's {b.width}x{b.height}: "
            "size Paragon's window as the game's (PARAGON_SIZE)"
        )
    size = tuple(size) if size else a.size
    a, b = a.resize(size, Image.LANCZOS), b.resize(size, Image.LANCZOS)
    pair = Image.new("RGB", (size[0] * 2, size[1]))
    pair.paste(a, (0, 0))
    pair.paste(b, (size[0], 0))
    difference = ImageChops.difference(a, b)
    return pair, difference, ImageStat.Stat(difference).mean


def reported_fov(reply, field, tool):
    fov = reply.get(field) if isinstance(reply, dict) else None
    if type(fov) not in (int, float) or not 0 < fov < 180:
        raise RuntimeError(f"{tool} did not report a valid vertical FOV in {field}: {fov!r}")
    return fov


def compare(args):
    """paragon_compare: the save loaded in both if given, both cameras posed (the game's coordinates, z up), both
    pictures without the interface, and the pair and their difference."""
    from PIL import Image

    g = game(args)
    port = int(args.get("eluvianPort") or ELUVIAN_PORT)
    eye, target = args.get("eye"), args.get("target")
    if eye is None or target is None:
        raise RuntimeError("paragon_compare wants eye and target, [x, y, z] in the game's coordinates")
    save = args.get("save")
    if save:
        eluvian_load(save, port)
        paragon_load(g, save)

    folder = os.path.join(g["root"], "scratch", "compare", str(int(time.time() * 1000)))
    os.makedirs(folder, exist_ok=True)

    # The game: photo cam's free view, which pauses it and hides the interface from the game's own screenshot.
    was_on = eluvian("photocam_state", port=port).get("on")
    eluvian("photocam_toggle", {"on": True}, port=port)
    try:
        pose = {"eye": eye, "lookAt": target}
        if args.get("fov") is not None:
            pose["fovDegrees"] = args["fov"]
        posed = eluvian("photocam_pose", pose, port=port)
        fov = reported_fov(posed, "fovDegrees", "photocam_pose")
        shot = eluvian("screenshot", {"source": "game", "image": False}, port=port, timeout=60.0)
        vanilla_path = shot["file"]
    finally:
        if not was_on:
            eluvian("photocam_toggle", {"on": False}, port=port)

    # Paragon: interface down, paused as the game is, the camera placed.
    was_hidden = paragon_interface_hidden(g, True)
    was_paused = rpc("paragon/status", port=g["port"]).get("paused")
    rpc("paragon/pause", {"paused": True}, port=g["port"])
    try:
        placed = rpc("paragon/camera", {"position": eye, "target": target, "fov": fov}, port=g["port"])
        paragon_fov = reported_fov(placed, "fov", "paragon/camera")
        # Paragon stores the angle in f32 radians and converts it back to degrees for the reply.
        if not math.isclose(paragon_fov, fov, rel_tol=2e-7):
            raise RuntimeError(f"paragon/camera reported a vertical FOV of {paragon_fov}°, PhotoCam used {fov}°")
        paragon_path = screenshot({"instance": args.get("instance"), "path": os.path.join(folder, "paragon.png")})[
            "path"
        ]
    finally:
        rpc("paragon/pause", {"paused": bool(was_paused)}, port=g["port"])
        if was_hidden is False:
            paragon_interface_hidden(g, False)

    size = (args["width"], args["height"]) if args.get("width") and args.get("height") else None
    with Image.open(vanilla_path) as a, Image.open(paragon_path) as b:
        pair, difference, mean = compose(a, b, size)
    pair_path, difference_path = os.path.join(folder, "pair.png"), os.path.join(folder, "difference.png")
    pair.save(pair_path)
    difference.save(difference_path)
    return {
        "vanilla": vanilla_path,
        "paragon": paragon_path,
        "pair": pair_path,
        "difference": difference_path,
        "meanDifference": [round(m, 2) for m in mean],
        "size": [pair.size[0] // 2, pair.size[1]],
        "paragonCamera": placed,
        "images": [pair_path, difference_path],
    }


class Gender(str, Enum):
    MALE = "MALE"
    FEMALE = "FEMALE"


class Race(str, Enum):
    DWARF = "DWARF"
    ELF = "ELF"
    HUMAN = "HUMAN"


class Class(str, Enum):
    WARRIOR = "WARRIOR"
    MAGE = "MAGE"
    ROGUE = "ROGUE"


class Background(str, Enum):
    DALISH = "DALISH"
    COMMONER = "COMMONER"
    CITY = "CITY"
    CIRCLE = "CIRCLE"
    NOBLE = "NOBLE"


IDENTITY = {"race": Race, "class": Class, "background": Background, "gender": Gender}
IDENTITY_FIELDS = {
    "instance": {"type": "string"},
    **{key: {"type": "string", "enum": [item.value for item in enum]} for key, enum in IDENTITY.items()},
}
# The selected game decides which combinations its campaign and mods allow.
CHARGEN_OPTIONS_SCHEMA = {
    "type": "object",
    "properties": IDENTITY_FIELDS,
    "additionalProperties": False,
    "dependentRequired": {"class": ["race"], "background": ["class"]},
}
CHARGEN_SCHEMA = {
    "type": "object",
    "required": list(IDENTITY),
    "additionalProperties": False,
    "properties": {
        **IDENTITY_FIELDS,
        "preset": {"type": "integer", "minimum": 0, "maximum": 2**32 - 1},
        "name": {"type": "string"},
        "soundSet": {"type": "string"},
        "attributes": {
            "type": "array",
            "items": {"type": "array", "minItems": 2, "maxItems": 2, "items": {"type": "integer"}},
        },
        "abilities": {"type": "array", "items": {"type": "integer"}},
    },
}


def chargen_params(params, *, partial=False):
    """Check enum values and selection order. The engine checks compatibility."""
    schema = CHARGEN_OPTIONS_SCHEMA if partial else CHARGEN_SCHEMA
    extra = params.keys() - schema["properties"].keys()
    if extra:
        raise ValueError(f"unknown chargen options: {', '.join(sorted(extra))}")
    missing = set(schema.get("required", ())) - params.keys()
    if missing:
        raise ValueError(f"missing chargen choices: {', '.join(sorted(missing))}")
    for key, required in schema.get("dependentRequired", {}).items():
        if key in params and not set(required).issubset(params):
            raise ValueError(f"{key} requires {', '.join(required)}")
    choices = {key: enum(params[key]).value for key, enum in IDENTITY.items() if key in params}
    preset = params.get("preset", 0)
    if type(preset) is not int or not 0 <= preset < 2**32:
        raise ValueError("preset must be an integer from 0 to 4294967295")
    return {**params, **choices}


def command_params(params):
    if "targetId" in params:
        target = params["targetId"]
        if type(target) is not int or not 0 <= target < 2**32:
            raise ValueError("targetId must be an unsigned 32-bit integer")
    return params


def forward(method, prepare=None):
    def call(args):
        g = game(args)
        params = {k: v for k, v in (args or {}).items() if k != "instance"}
        if prepare:
            params = prepare(params)
        return rpc(method, params or None, port=g["port"])

    return call


TOOLS = {
    "paragon_launch": (
        launch,
        "Start Paragon (built with --features remote) on an area, with its remote control on. "
        "area: an area or level (default bhm100ar_tower_level_1, none with PARAGON_NEW_GAME or PARAGON_LOAD in env; menu: the start menu); env: more "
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
    "paragon_tactics": (forward("paragon/tactics"), "Read tactics, load an offered preset or set party AI.",
                        {"tag": "string", "id": "number", "preset": "number", "enabled": "boolean"}),
    "paragon_levelup": (forward("paragon/levelup"), "Read points and learnable options or spend them.",
                        {"tag": "string", "options": "boolean", "attributes": "array",
                         "abilities": "array", "specializations": "array"}),
    "paragon_campaign": (forward("paragon/campaign"), "List openable campaigns or start a module from the menu.",
                         {"list": "boolean", "module": "string"}),
    "paragon_area_objects": (forward("paragon/area_objects"),
                             "Hero and area objects. Filter by creatures, placeables, triggers, waypoints, stores or all.",
                             {"kind": "string", "near": "array", "radius": "number"}),
    "paragon_journal": (forward("paragon/journal"), "Active and completed quests, flags and party advancement.", {}),
    "paragon_watchdog": (forward("paragon/watchdog"), "Frame invariants and recent log warnings and errors.", {}),
    "paragon_pin": (forward("paragon/pin"), "List pins, set status or request travel to an active pin.",
                    {"pin": "string", "status": "number", "travel": "boolean"}),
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
        "Read the camera; with position and target ([x, y, z], the game's coordinates, z up) place it; fov, the "
        "vertical field of view in degrees.",
        {"position": "array", "target": "array", "fov": "number"},
    ),
    "paragon_compare": (
        compare,
        "Paragon and the game (Eluvian with DAOPhotoCam in it) at one camera: save ({character, kind, number}) "
        "loaded in both first if given; eye and target ([x, y, z], the game's coordinates, z up) posed in both. "
        "Both use the vertical FOV PhotoCam applies from fov (degrees), or its current FOV if omitted. "
        "Both pictures without the interface, the game's paused by photo cam and Paragon's "
        "paused; answered side by side (the game's left) and differenced, at width and height (default the game's "
        "frame), with the mean difference per channel. The windows must be of one aspect (PARAGON_SIZE). eluvianPort: "
        "the game's Eluvian (default ELUVIAN_PORT or 8930). Needs Pillow.",
        {
            "save": "object",
            "eye": "array",
            "target": "array",
            "fov": "number",
            "width": "number",
            "height": "number",
            "eluvianPort": "number",
        },
    ),
    "paragon_input": (
        forward("paragon/input"),
        "The player's hands, through the window's own input (what the camera, walk, quickbar and interface read): "
        "cursor [x, y] (window pixels from the top left); key or keys (KeyCode names: KeyW, Space, Digit1, F5, "
        "ArrowUp, ShiftLeft) held for seconds (0 or absent: a tap), or action press|release to hold or let go; "
        "button Left|Right|Middle the same way; pad or pads (a controller's buttons by GamepadButton name: South, East, "
        "DPadUp, LeftTrigger2, Start) the same way; stick and look [x, y], its left and right stick from -1 to 1, the same "
        "way; motion [dx, dy] of the mouse spread over frames; wheel notches "
        "(positive in toward the close view).",
        {
            "cursor": "array",
            "key": "string",
            "keys": "array",
            "seconds": "number",
            "action": "string",
            "button": "string",
            "pad": "string",
            "pads": "array",
            "stick": "array",
            "look": "array",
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
        forward("paragon/command", command_params),
        "Give a creature (tag) a command: kind move|jump with to [x, y]; turn with facing (degrees); play "
        "with animation (a row of the animation tables) and loops; wait with seconds; attack with target "
        "(the tag of the creature to swing at once, as CommandAttack) and optionally result (CommandAttack's forced "
        "result, COMBAT_RESULT_*: 1 hit, 3 miss; the swing then plays that result's clip, the scripts roll nothing and "
        "no impact follows; 4 queues no deathblow); deathblow with target (CommandDeathBlow in front and static, as "
        "the combat scripts queue the killing move: the target dies when the command starts) and optionally death "
        "(its type; 0 lets the engine choose); ability with ability (an abi_base ID, "
        "e.g. 200254 Arcane Bolt) and target (a tag) or to [x, y] (a ground target): a selected creature's is the "
        "player's order (the quickbar's, at the back of the queue), any other's a script's CommandUseAbility. "
        "Talk, use and interact also take a target. A tag finds the nearest matching target in the actor's "
        "area, including inactive objects. Use looks for a placeable and deathblow for a creature. Talk, attack "
        "and interact accept either. Ability also searches areas of effect and includes the caster. "
        "An explicit targetId takes precedence over the target tag for all directed commands. "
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
            "target": {"type": "string", "minLength": 1},
            "targetId": {"type": "integer", "minimum": 0, "maximum": 2**32 - 1},
            "result": "number",
            "death": "number",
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
        "Equip an item on a creature (tag) as the inventory screen does. For item, use the numeric id from "
        "paragon_object's inventory. Slot defaults to 0 (main hand). Use 255 to let the game choose.",
        {
            "type": "object",
            "required": ["tag", "item"],
            "additionalProperties": False,
            "properties": {
                "instance": {"type": "string"},
                "tag": {"type": "string"},
                "item": {"type": "integer", "minimum": 0, "maximum": 2**32 - 1},
                "slot": {"type": "integer", "enum": [*range(32), 255]},
            },
        },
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
        "An object in full by tag or id (the hero with neither): records (its fields by record, as allegiance.group), "
        "state, locals, properties, abilities.",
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
    "paragon_chargen_options": (
        forward("paragon/chargen_options", lambda params: chargen_params(params, partial=True)),
        "Read the selected instance's current hero choices, including mods, without creating a hero. "
        "Start empty, then supply race, class and background in order, keeping earlier choices. "
        "Returns next, choices and genders. Include gender at any step. "
        "With race and gender also returns head presets and soundSets.",
        CHARGEN_OPTIONS_SCHEMA,
    ),
    "paragon_chargen": (
        forward("paragon/chargen_create", chargen_params),
        "Create a hero in the open creation screen (requires GUI and paragon_campaign). "
        "Choose race, class, background and gender via paragon_chargen_options. Optionally supply a zero-based "
        "head preset, name and a soundSet from the returned soundSets. Supply attributes [[property, points]] "
        "or abilities [id] for advanced creation, or omit both for Quick Play. Waits for the hero and returns "
        "the messages sent.",
        CHARGEN_SCHEMA,
    ),
    "paragon_pause": (forward("paragon/pause"), "Pause (paused true) or go on (false).", {"paused": "boolean"}),
    "paragon_trace": (
        forward("paragon/trace"),
        "The scripts' events delivered and commands begun and ended since line `after`.",
        {"after": "number"},
    ),
    "paragon_mods": (
        mods_tool,
        "Inspect loaded Paragon WASM/asset mods, registered systems, options, Scaleform hooks, and mod MCP tools. "
        "Pass `reload: true` to cleanly unload and reload all mods from disk.",
        {"reload": "boolean"},
    ),
}


def schema(fields):
    if isinstance(fields.get("properties"), dict):
        return fields  # A full input schema, including instance.
    # Every tool takes the game it goes to.
    fields = {"instance": "string", **fields}
    return {"type": "object", "properties": {k: v if isinstance(v, dict) else {"type": v} for k, v in fields.items()}}


def call(name, args):
    if name in TOOLS:
        handler = TOOLS[name][0]
        result = handler(args or {})
    else:
        result = call_mod_tool(name, args or {})
    content = [{"type": "text", "text": json.dumps(result, indent=1)}]
    images = []
    if isinstance(result, dict):
        images = result.get("images") or ([result["image"]] if result.get("image") else [])
    for image in images:
        with open(image, "rb") as f:
            content.append({"type": "image", "data": base64.b64encode(f.read()).decode(), "mimeType": "image/png"})
    return {"content": content}


def handle(message):
    method, mid = message.get("method"), message.get("id")
    if method == "initialize":
        result = {
            "protocolVersion": message.get("params", {}).get("protocolVersion", "2024-11-05"),
            "capabilities": {"tools": {"listChanged": True}},
            "serverInfo": {"name": "paragon", "version": "0.1.0"},
            "instructions": "Drives a running Paragon (the Bevy Dragon Age: Origins): paragon_launch first, "
            "paragon_quit after. Positions are the game's (z up), as Eluvian's are.",
        }
    elif method == "tools/list":
        tools_list = [
            {"name": n, "description": d, "inputSchema": schema(f)} for n, (_, d, f) in TOOLS.items()
        ]
        tools_list.extend(active_mod_tools())
        result = {"tools": tools_list}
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
