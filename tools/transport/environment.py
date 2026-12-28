"""Fit broad scene light and residual diffuse environment in three basis renders.

This is an approximate inverse display transform for calibration only. No
reference pixels are read when playing or compositing a test.
"""
import json
import sys
from pathlib import Path
import numpy as np
from PIL import Image

root = Path(sys.argv[1])
coarse = json.loads((root / "gains.json").read_text())

def blocks(name):
    with Image.open(root / name / "frame.png") as im:
        a = np.asarray(im.crop((0, 50, 1920, 970)).convert("RGB"), np.float32)
    # Exclude HUD, average each 120 x 92 pixel zone in approximately linear light.
    return ((a / 255)**2.2).reshape(10, 92, 16, 120, 3).mean((1, 3)).reshape(-1, 3)

def solve(scene):
    ref = blocks(scene+"-Original")
    dark, direct, sky = (blocks("basis/"+scene+"-"+k) for k in ("min", "base", "fill"))
    # Ignore saturated regions and unsupported pixels that did not respond.
    gain = np.array(coarse[scene])
    x = np.maximum(direct-dark, 0.)
    y = np.maximum(sky-dark, 0.)
    valid = ((x+y).mean(1)>.0007) & (np.maximum(ref, direct).max(1)<.74)
    if valid.sum()<8:
        raise ValueError("Insufficient responding patches in "+scene)
    # Constrained robust fit. Prefer a plausible source scale when the two
    # basis responses are correlated. Keep independent spectral channels.
    mix, ambient = np.meshgrid(np.geomspace(.10, 1.9, 42), np.r_[0., np.geomspace(.004, 3., 50)])
    mix, ambient = mix.reshape(-1,1), ambient.reshape(-1,1)
    scale, fill = [], []
    for c in range(3):
        prediction = dark[valid,c] + mix*x[valid,c] + ambient*y[valid,c]
        error = np.abs(np.log((prediction+.003)/(ref[valid,c]+.003)))
        loss = np.minimum(error, 1.65).mean(1) + .042*np.log(mix[:,0])**2 + .035*ambient[:,0]
        i = np.argmin(loss)
        scale.append(.06+(gain[c]-.06)*mix[i,0])
        fill.append(.20*ambient[i,0])
    def smooth(rgb):
        return (.76*np.array(rgb)+.24*np.mean(rgb)).round(5)
    return dict(gain=np.clip(smooth(scale), .06, 8.).tolist(), fill=smooth(fill).tolist(), patches=int(valid.sum()))

fits = {k:solve(k) for k in coarse if k!="hero"}
fits["hero"] = fits["hall"]
(root/"environment.json").write_text(json.dumps(fits,indent=2))
print(fits)
