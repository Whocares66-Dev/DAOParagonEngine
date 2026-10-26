"""Paragon's cursor pick against the original game's, for every interactive placeable of an area (the sweep of #285).

Both games are loaded in the same save (a Paragon built with `--features remote` and PARAGON_REMOTE=<port>,
PARAGON_SIZE=1280,800; a DAOrigins with Eluvian, its window 1280x800). The game's own cursor pick works in explore mode
only (not in photo cam), so both play the explore camera. For each interactive placeable Eluvian lists, the hero is put
3 m from it at three azimuths in both (the party's other members put in Paragon where the game has them), both cameras
are turned to face it, and at its centre's pixel and four pixels around it each game is asked what it picks: Paragon by
`paragon/pick` along the game's own ray through that pixel (its eye and facing from Eluvian's `camera`, so both cast from
one eye whatever the cameras' drift; the pick's flag B is Paragon's own camera's), the game by Eluvian's `pointer` and
`cursor`. One CSV row per point: `yes` where they agree, `edge` where Paragon's pick within 4 pixels (about 3 cm) is the
game's, `no` otherwise, with how far the two cameras' eyes are apart (m).

    python tools/pick_sweep.py --paragon-port 15820 --eluvian-port 8931 --out scratch/pick.csv [--tag-prefix arl200]

With `--creatures tag,tag` the sweep aims at those creatures instead: along a column of heights above their feet, so the
top of the game's selection volume shows against Paragon's. Stdlib only. A pick is compared as an object's tag, "ground" or "nothing".
"""

import argparse
import csv
import json
import math
import time
import urllib.error
import urllib.request

# The hero's azimuth from the placeable, in the game's degrees from +x, and its distance in metres.
AZIMUTHS = {"az0": 0, "az120": 120, "az240": 240}
DISTANCE = 3.0
# Screen offsets from the placeable's centre pixel: "a couple of points on it".
# A pick that differs but is Paragon's within a few pixels (about 3 cm at 6 m) is a shape's edge, not a different shape.
EDGE = [(dx, dy) for dx in (-4, 0, 4) for dy in (-4, 0, 4) if dx or dy]
POINTS = {"centre": (0, 0), "left": (-40, 0), "right": (40, 0), "up": (0, -40), "down": (0, 60)}
# A creature is aimed at along a column of heights above its feet (metres), so the top of its selection volume shows.
HEIGHTS = [0.5, 1.0, 1.3, 1.45, 1.55, 1.6, 1.65, 1.7, 1.8, 1.9, 2.0, 2.2, 2.4, 2.6, 2.8, 3.0]

def post(url, body, timeout=20):
    data = json.dumps(body).encode()
    request = urllib.request.Request(url, data=data, headers={"Content-Type": "application/json"})
    with urllib.request.urlopen(request, timeout=timeout) as answer:
        return json.loads(answer.read())


def ray_through(view, pixel):
    """The game's camera's ray through a pixel, in the game's axes: its eye, and the direction from its facing (degrees,
    0 along -y), pitch (negative looking down) and projection."""
    e, f, p = view["position"], math.radians(view["facingDegrees"]), math.radians(view["pitchDegrees"])
    ahead = [-math.sin(f) * math.cos(p), -math.cos(f) * math.cos(p), math.sin(p)]
    right = [ahead[1], -ahead[0], 0.0]
    n = math.hypot(right[0], right[1])
    right = [right[0] / n, right[1] / n, 0.0]
    up = [right[1] * ahead[2] - right[2] * ahead[1], right[2] * ahead[0] - right[0] * ahead[2], right[0] * ahead[1] - right[1] * ahead[0]]
    proj = view["projection"]
    tan = math.tan(math.radians(proj["fovDegrees"]) / 2)
    nx, ny = pixel[0] / proj["width"] * 2 - 1, pixel[1] / proj["height"] * 2 - 1
    d = [ahead[i] + right[i] * tan * proj["aspect"] * nx - up[i] * tan * ny for i in range(3)]
    return {"origin": [e["x"], e["y"], e["z"]], "direction": d}


class Paragon:
    def __init__(self, port):
        self.port, self.n = port, 0

    def call(self, method, params=None):
        self.n += 1
        reply = post(
            f"http://127.0.0.1:{self.port}", {"jsonrpc": "2.0", "id": self.n, "method": method, "params": params}
        )
        if "error" in reply:
            raise RuntimeError(reply["error"].get("message", str(reply["error"])))
        return reply.get("result")

    def pick(self, pixel, view=None):
        """What Paragon picks at a pixel: through the game's own ray when `view` (Eluvian's `camera`) is given, so both
        cast from one eye whatever the cameras' drift, else from Paragon's camera."""
        r = self.call("paragon/pick", {"cursor": list(pixel)} if view is None else ray_through(view, pixel))
        return r["tag"] if r["kind"] == "object" else r["kind"]


class Eluvian:
    def __init__(self, port):
        self.base = f"http://127.0.0.1:{port}/api/tool/"

    def call(self, tool, **args):
        # The game answers 400 for a moment while it streams a room in after a move: ask again.
        for attempt in range(4):
            try:
                return post(self.base + tool, args)
            except urllib.error.HTTPError:
                if attempt == 3:
                    raise
                time.sleep(3.0)

    def pick(self, pixel):
        self.call("pointer", pixel=list(pixel), seconds=30)
        time.sleep(0.4)  # the game picks 15 times a second
        r = self.call("cursor")
        obj = r.get("object")
        if obj:
            return obj.get("tag") or str(obj.get("id"))
        return "ground" if r.get("ground") else "nothing"


def sync_party(game, paragon, hero):
    """Every party member put in Paragon where the game has it, so a body in the way is in the same place in both."""
    for c in game.call("creatures", near=hero["id"], radius=20)["creatures"]:
        if c.get("side") == "party":
            p = c["position"]
            paragon.call("paragon/setposition", {"tag": c["tag"], "to": [p["x"], p["y"], p["z"]]})


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--paragon-port", type=int, required=True)
    ap.add_argument("--eluvian-port", type=int, required=True)
    ap.add_argument("--out", default="scratch/pick.csv")
    ap.add_argument("--tag-prefix", default="", help="only placeables whose tag begins with this")
    ap.add_argument("--creatures", default="", help="tags (comma separated) of creatures to aim at instead of placeables")
    ap.add_argument("--limit", type=int, default=0, help="at most this many placeables")
    args = ap.parse_args()
    paragon, game = Paragon(args.paragon_port), Eluvian(args.eluvian_port)
    tags = [t for t in args.creatures.split(",") if t]
    if tags:
        listed = game.call("creatures", radius=400)["creatures"]
        objects = [p for p in listed if p["tag"] in tags and not p["dead"]]
    else:
        listed = game.call("placeables", interactive=True)["placeables"]
        objects = [p for p in listed if p["tag"].startswith(args.tag_prefix)]
    if args.limit:
        objects = objects[: args.limit]
    hero = game.call("camera")["following"]
    rows = []
    for o in objects:
        pos = o["position"]
        centre = [pos["x"], pos["y"], pos["z"] + 1.0]
        for pose_name, azimuth in AZIMUTHS.items():
            a = math.radians(azimuth)
            at = [pos["x"] + DISTANCE * math.cos(a), pos["y"] + DISTANCE * math.sin(a), pos["z"]]
            game.call("script", command="SetPosition", args={"oObject": hero["id"], "vPosition": at, "bSafePosition": 0})
            paragon.call("paragon/setposition", {"tag": hero["tag"], "to": at})
            game.call("camera", action="face", point=centre, tilt=True)
            time.sleep(1.0)
            view = game.call("camera")
            sync_party(game, paragon, hero)
            paragon.call("paragon/camera", {"yaw": 90 - view["facingDegrees"], "pitch": 90 + view["pitchDegrees"], "zoom": 1})
            time.sleep(2.0)
            view = game.call("camera")
            mine_eye = paragon.call("paragon/camera", {})["position"]
            e = view["position"]
            apart = math.dist(mine_eye, [e["x"], e["y"], e["z"]])
            where = game.call("screen", point=centre)["point"]
            if not where.get("inView"):
                rows.append([o["tag"], pose_name, "offscreen", "", "", "", f"{apart:.2f}"])
                continue
            points = {}
            if tags:
                for h in HEIGHTS:
                    q = game.call("screen", point=[pos["x"], pos["y"], pos["z"] + h])["point"]
                    if q.get("inView"):
                        points[f"h{h}"] = (round(q["x"]) - round(where["x"]), round(q["y"]) - round(where["y"]))
            for point_name, (dx, dy) in (points or POINTS).items():
                pixel = (round(where["x"]) + dx, round(where["y"]) + dy)
                mine, theirs = paragon.pick(pixel, view), game.pick(pixel)
                verdict = "yes" if mine == theirs else "no"
                if verdict == "no" and any(
                    paragon.pick((pixel[0] + dx, pixel[1] + dy), view) == theirs for dx, dy in EDGE
                ):
                    verdict = "edge"
                rows.append([o["tag"], pose_name, point_name, mine, theirs, verdict, f"{apart:.2f}"])
    game.call("pointer", release=True)
    with open(args.out, "w", newline="", encoding="utf-8") as f:
        w = csv.writer(f)
        w.writerow(["tag", "pose", "point", "paragon", "game", "match", "eyes_apart_m"])
        w.writerows(rows)
    seen = [r for r in rows if r[5]]
    matches, edges = sum(r[5] == "yes" for r in seen), sum(r[5] == "edge" for r in seen)
    print(
        f"{len(objects)} objects, {len(seen)} points, {matches} match, {edges} at an edge, "
        f"{len(seen) - matches - edges} differ -> {args.out}"
    )


if __name__ == "__main__":
    main()
