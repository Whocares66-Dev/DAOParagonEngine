"""Paragon's cursor pick against the original game's, for every interactive placeable of an area (the sweep of #285).

Both games are loaded in the same save (a Paragon built with `--features remote` and PARAGON_REMOTE=<port>,
PARAGON_SIZE=1280,800; a DAOrigins with Eluvian, its window 1280x800). The game's own cursor pick works in explore mode
only (not in photo cam), so both play the explore camera. For each interactive placeable Eluvian lists, the hero is put
3 m from it at three azimuths in both games, both cameras are turned to face it, and at its centre's pixel and four pixels
around it each game is asked what it picks: Paragon by `paragon/pick`, the game by Eluvian's `pointer` and `cursor`. One
CSV row per point, with how far the two cameras' eyes are apart (m), since the pick is only comparable from one eye.

    python tools/pick_sweep.py --paragon-port 15820 --eluvian-port 8931 --out scratch/pick.csv [--tag-prefix arl200]

Stdlib only. A pick is compared as an object's tag, "ground" or "nothing".
"""

import argparse
import csv
import json
import math
import time
import urllib.request

# The hero's azimuth from the placeable, in the game's degrees from +x, and its distance in metres.
AZIMUTHS = {"az0": 0, "az120": 120, "az240": 240}
DISTANCE = 3.0
# Screen offsets from the placeable's centre pixel: "a couple of points on it".
POINTS = {"centre": (0, 0), "left": (-40, 0), "right": (40, 0), "up": (0, -40), "down": (0, 60)}

def post(url, body, timeout=20):
    data = json.dumps(body).encode()
    request = urllib.request.Request(url, data=data, headers={"Content-Type": "application/json"})
    with urllib.request.urlopen(request, timeout=timeout) as answer:
        return json.loads(answer.read())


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

    def pick(self, pixel):
        r = self.call("paragon/pick", {"cursor": list(pixel)})
        return r["tag"] if r["kind"] == "object" else r["kind"]


class Eluvian:
    def __init__(self, port):
        self.base = f"http://127.0.0.1:{port}/api/tool/"

    def call(self, tool, **args):
        return post(self.base + tool, args)

    def pick(self, pixel):
        self.call("pointer", pixel=list(pixel), seconds=30)
        time.sleep(0.4)  # the game picks 15 times a second
        r = self.call("cursor")
        obj = r.get("object")
        if obj:
            return obj.get("tag") or str(obj.get("id"))
        return "ground" if r.get("ground") else "nothing"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--paragon-port", type=int, required=True)
    ap.add_argument("--eluvian-port", type=int, required=True)
    ap.add_argument("--out", default="scratch/pick.csv")
    ap.add_argument("--tag-prefix", default="", help="only placeables whose tag begins with this")
    ap.add_argument("--limit", type=int, default=0, help="at most this many placeables")
    args = ap.parse_args()
    paragon, game = Paragon(args.paragon_port), Eluvian(args.eluvian_port)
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
            paragon.call("paragon/camera", {"yaw": 90 - view["facingDegrees"], "pitch": 90 + view["pitchDegrees"], "zoom": 1})
            time.sleep(2.0)
            mine_eye = paragon.call("paragon/camera", {})["position"]
            e = view["position"]
            apart = math.dist(mine_eye, [e["x"], e["y"], e["z"]])
            where = game.call("screen", point=centre)["point"]
            if not where.get("inView"):
                rows.append([o["tag"], pose_name, "offscreen", "", "", "", f"{apart:.2f}"])
                continue
            for point_name, (dx, dy) in POINTS.items():
                pixel = (round(where["x"]) + dx, round(where["y"]) + dy)
                mine, theirs = paragon.pick(pixel), game.pick(pixel)
                rows.append([o["tag"], pose_name, point_name, mine, theirs, "yes" if mine == theirs else "no", f"{apart:.2f}"])
    game.call("pointer", release=True)
    with open(args.out, "w", newline="", encoding="utf-8") as f:
        w = csv.writer(f)
        w.writerow(["tag", "pose", "point", "paragon", "game", "match", "eyes_apart_m"])
        w.writerows(rows)
    seen = [r for r in rows if r[5]]
    matches = sum(r[5] == "yes" for r in seen)
    print(f"{len(objects)} objects, {len(seen)} points, {matches} match, {len(seen) - matches} differ -> {args.out}")


if __name__ == "__main__":
    main()
