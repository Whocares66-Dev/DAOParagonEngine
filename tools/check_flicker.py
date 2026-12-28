"""Measure stationary 4K Alienage Road captures from test-ray-tracing.ps1 (Pillow)."""

import sys
from pathlib import Path

from PIL import Image, ImageChops


def measure(folder: Path) -> tuple[float, float, float]:
    previous = low = high = None
    changed = total = 0
    distant_changed = distant_total = 0
    for i in range(12):
        name = f"frame-{i:02}.png" if i else "frame.png"
        with Image.open(folder / name) as image:
            if image.size != (3840, 2160):
                raise ValueError(f"Expected 4K capture, got {image.size}")
            # Exclude HUD, minimap and frame counter.
            current = image.crop((180, 255, 3660, 1920)).convert("L")
        # Small changes accumulated across frames can look like boiling
        # even if each pair is below the per-frame threshold.
        road = current.crop((1170, 875, 1970, 1595))
        low = road if low is None else ImageChops.darker(low, road)
        high = road if high is None else ImageChops.lighter(high, road)
        if previous is not None:
            difference = ImageChops.difference(previous, current)
            histogram = difference.histogram()
            changed += sum(histogram[12:])
            total += sum(histogram)
            # Buildings and far road, relative to the cropped play area.
            distant = difference.crop((1480, 95, 2090, 765)).histogram()
            distant_changed += sum(distant[12:])
            distant_total += sum(distant)
        previous = current
    spread = ImageChops.difference(high, low).histogram()
    return (100 * changed / total, 100 * distant_changed / distant_total,
            100 * sum(spread[4:]) / sum(spread))


if __name__ == "__main__":
    rate, distant_rate, road_rate = measure(Path(sys.argv[1]))
    print(f"Pixels changing by at least 12/255 per frame: {rate:.4f}%")
    print(f"Distant buildings and road: {distant_rate:.4f}%")
    print(f"Central road brightness range of at least 4/255 over 12 frames: {road_rate:.4f}%")
    # FSR Quality, High GI, baked lighting disabled. Allow headroom above
    # the engine filter's ~0.005%, below the unstable NRD result (~0.09%).
    if max(rate, distant_rate) > 0.04:
        raise SystemExit("Excessive brightness changes in stationary capture")
