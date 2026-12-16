# Windows performance, 15 December 2026

Keep Vulkan on Windows. At Ostagar Night, increasing pixel count fourfold barely changed average throughput. It did increase GPU utilization and the slowest frame times. Reusing placeable model information saves about 0.63 ms of CPU work per frame here. The largest measured 4K setting trade-off is in inventory.

## Cost of placeable room lookups

The template check alone saved **0.63–0.64 ms per 183 lookups**. The isolated release probe used the 183 template names returned by `paragon/area_objects` at Ostagar Night, including repeated instances of 40 unique names. It alternated the original `placeable_model(...).is_some()` with the new warm lookup, reversing order each time. Both reported models for all 183. Each of two runs discarded 10 warm-up pairs and retained 100 pairs of 10 sweeps. Median time per sweep fell from 0.640 to 0.0077 ms and from 0.645 to 0.0077 ms. This measures model presence alone, excluding ECS, room casts and the door shortcut. The debug load profiler also went from 9,516 index calls in 52 frames to 5 in 53 frames across all resources. The early debug baseline was still loading, so use the separate settled release trace below as the reference for reads per frame.

For the whole game, each entry pools two 10-second release runs with VSync off, the same Night save, camera, settings and recorder. Both binaries include the corrected GPU timer with GPU timing disabled. The later build also includes the tree and load fixes, so the total frame difference cannot be attributed entirely to the lookup. Excluded one resized launch and two with all or part of the sample paced at 60 Hz. The check rejected a run if a block of 60 consecutive frames averaged within 0.15 FPS of 60.

| Resolution | Before → after FPS | Gain | Mean ms | p95 ms | p99 ms |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1080p | 75.57 → 79.86 | 5.68% | 13.23 → 12.52 | 14.64 → 13.75 | 15.23 → 14.29 |
| 4K | 74.69 → 79.61 | 6.58% | 13.39 → 12.56 | 16.21 → 15.43 | 17.05 → 16.13 |

At 4K, 28 of 1,499 baseline frames exceeded 16.67 ms, compared with 3 of 1,595 after. All accepted runs rendered the full scene and all four portraits. Repeats used 6 s of settling after the load, with counts of images, clips and placeables checked outside the sampling window. No inference about other levels or GPU vendors follows from this one save.

The Vulkan loader listed NVIDIA's Optimus and present layers plus OBS and RTSS. The Khronos validation layer was installed but inactive. With `DISABLE_VULKAN_OBS_CAPTURE=1` and `DISABLE_RTSS_LAYER=1` set for the measured process only, the loader confirmed the two hooks were absent. The new build reached 80.6 FPS at 1080p and 80.9 at 4K in single controls. That is within 1.3 FPS of the corresponding pooled results, too small a sample to establish a hook penalty. No system settings changed.

## Steady state before the changes

Release, fresh process per row, fixed camera, about 10 seconds each. These baseline runs preceded the room lookup, tree culling and load changes. All times are milliseconds per engine frame. GPU is median whole-device utilization sampled at 0.5 s intervals via NVML. Only this supporting counter depends on NVIDIA.

| Vulkan view | Resolution | FPS | Mean | p95 | p99 | GPU |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Ostagar Night | 1080p | 75.6 | 13.23 | 14.65 | 15.15 | 42% |
| Ostagar Night | 4K | 75.2 | 13.30 | 16.16 | 16.85 | 91% |
| Ostagar Night repeat | 4K | 74.6 | 13.40 | 16.16 | 16.83 | 92% |
| Korcari Wilds | 1080p | 102.6 | 9.75 | 11.23 | 11.84 | 47% |
| Korcari Wilds | 4K | 60.0 | 16.67 | 17.60 | 17.92 | 63% |
| Korcari Wilds repeat | 4K | 99.5 | 10.06 | 12.24 | 12.77 | 99% |
| Ostagar Day | 4K | 84.5 | 11.84 | 13.81 | 14.32 | 99% |
| Day inventory | 4K | 51.6 | 19.39 | 20.86 | 21.26 | 99% |
| Day inventory, GUI high | 4K | 59.8 | 16.72 | 17.88 | 18.73 | 99% |

Ostagar Night used `Darrian1/Slot_28`, Wilds `Darrian1/Slot_25`, Day `Duran/Slot_28`. For inventory open I after warm-up, allow 3 seconds and verify paused GUI mode. The Wilds 4K first run and an AO-off Night run both landed almost exactly at 60 with GPU headroom despite VSync being off. Check window focus, background throttling and present pacing on repeats. The Wilds AO-off run reached 99.1 FPS. These samples cannot establish an AO speedup.

## Where to spend effort

1. **Reuse resolved placeable model presence.** At night `world/rooms/placeables.rs::placeable_ai_updates` took 0.95 ms per frame in the CPU trace. The area had 183 placeables from 40 templates. Across 601 frames the load profiler counted 109,992 `Index::read` calls (0.348 s self, 0.58 ms/frame). Paused, the read row dropped out of the report. In the Wilds the figures were 81 placeables, 25 templates, 69,417 reads over 857 frames and 0.47 ms/frame in the system. The index counts cover all resources and can include memory reads. They match roughly one call per placeable per running frame. The times overlap. The change in `movement/ground/rooms.rs` shares one model-presence lookup per template through the install's existing `Index::kept` mechanism. Both room probes retain the current appearance, position and body bag floor adjustment. It covers runtime objects and respects overlay invalidation. Doors use their adjacent rooms directly. This avoids another object field or an independent cache lifetime. The previous 0.95 ms includes other work and is an upper bound on the potential saving in that trace.
2. **Test the existing UI quality setting first.** `PARAGON_GUI_QUALITY=high` instead of the default High16x16 saved 2.67 ms per frame in the 4K inventory sample. Check fine text and diagonal edges before making this a user option. The paper doll keeps the inventory movie redrawing in `ui/gui/movies.rs`. Its render span alone averaged 2.54 ms per frame in the traced run. Splitting the compositor or caching animated content looks expensive to maintain. No default quality changes here.
3. **Measure character material churn before adding bookkeeping.** Night CPU traces attributed 0.73 ms/frame to preparing character materials and 0.49 ms to `sync_character_lights`. Both fell below 0.13 ms paused. Count full syncs versus dirty updates and look for unchanged writes before adding more invalidation logic.

## Correctness checks

- **Tree roots.** The small gray rectangle and triangle under the tree in the Wilds were visible at both resolutions and on both backends. The depth prepass included back faces of the roots while the color pass culled them, exposing the clear color. `render/material/tree.rs` now culls the same faces in both passes and keeps fronds and leaves two-sided. Verified on Vulkan at the original camera and two close views. For the first close view use game coordinates `[1068.82,746.013,5.319]`, target `[1071.4,750.72,3.6]`, vertical FOV 24°.
- **Slow loading.** On the unoptimized build at about 5 FPS, the old load screen closed after 40.1 s. A sample after it closed contained only 838 images and 143 animation clips versus 1,637 and 1,508 in release. Terrain and characters appeared as the queue drained, with the same save and camera. The first portrait timed out after 300 frames and was rebuilt when resizing. No FPS measurements from this build are used for release comparisons.
- The asset pump now lets a slow frame spend up to a quarter of its duration, bounded to 5–40 ms while loading, with the existing image and clip limits. Gameplay retains the 5 ms budget. The load screen and portrait use the same pipeline count and track progress before timing out. The follow-up debug capture showed the complete world when the screen closed, with all four portraits generated on the first attempt. Distinguish timeout warnings from actual readiness in captures.

## Rendering and profiler findings

At 4K Night, median of the last eight Vulkan pass reports gave 4.48 ms of covered work in a 5.71 ms span. Opaque geometry was 2.37 ms, GTAO trace 0.57 ms and the VFX decode and encode together 0.87 ms for 0.08 ms of drawing. Empty runs already skip the conversions in `render/draw_order/composite.rs`. Check for queued draws that contribute no pixels before changing this path. Keep authored color-space behavior. A render graph rewrite for a fraction of a millisecond is hard to justify. Separate Bevy readings included early prepass 0.78 ms, SMAA 0.53 ms, early depth downsample 0.49 ms and bloom 0.39 ms.

With CPU and GPU tracing together, Night ran at 63 FPS and Wilds 1080p at 60. The GPU timer poll alone took 0.54 and 1.0 ms/frame respectively in those traces. Sampling and synchronization affect the program being measured. Keep one shared timestamp implementation and use device-specific counters only as corroboration. This run tested one NVIDIA card. AMD and Apple hardware remain unverified.

### DX12 experiment, removed

The original override produced corrupt geometry. Paragon cleared the indirect validation flag that Bevy preserves on DX12. Restoring it recovered most geometry. Disabling counted multi-draw as well restored the scene in these captures. The pinned wgpu-hal DX12 counted path prepares zero draw constants where the ordinary indirect path can supply base vertex and first instance. The hero portrait was still blank at night and three portraits were wrong in the Wilds. Resizing also failed twice on the original path. These are measurements of an experimental fallback with incomplete rendering parity.

At night we alternated Vulkan, DX12, DX12, Vulkan. At 4K the two DX12 runs reached 46.9 and 44.6 FPS (21.30 and 22.42 ms mean, 22.32 and 23.59 ms p95) at 65–66% GPU utilization. At 1080p it reached 44.8 FPS. Time from launch until exploration was ready was 27–35 seconds at 4K versus 6–9 seconds on Vulkan. Wilds ran at 63.4 FPS at 4K on DX12.

In separate profiled runs DX12 covered 4.83 ms in a 5.99 ms span. The small delta in those GPU passes cannot explain the frame gap. Bevy reported higher uniform allocation and bin unpacking times. The largest difference was between the main schedule's Last and next First marks, roughly 9 ms on DX12 versus 0.9 ms on Vulkan. That interval includes extraction, waits and frame pacing. It points to work or synchronization outside gameplay updates. This comparison cannot isolate driver cost from the indirect draw fallback. Windows now selects Vulkan directly.

## Reproduction and measurement limits

Base `ba6100fd1` on Windows 10 build 19045, i9-10850K (10 cores), 128 GiB, GeForce RTX 3090, driver 591.74. GOG install, unmodified campaign saves, isolated `PARAGON_DOCUMENTS`, `PARAGON_OPTIONS` and `PARAGON_SAVES`. Windowed SDR, `UseVSync=0`, `PARAGON_NO_MODS=1`, sound and Ruffle on. Default enhancements logged as LOD 2×, AO Medium, AF 16×, relief on, Natural bloom, real-time shadows and SMAA on, Subtle sharpening and shafts. The Mac audit uses different saves and hardware. Compare the same view within this run.

```powershell
.\tools\build.ps1 build --locked --release -p paragon --features remote
$env:PARAGON_NO_MODS = '1'
$env:PARAGON_REMOTE = '15891'
$env:PARAGON_FPS = '1'
$env:PARAGON_SIZE = '3840,2160'
$env:PARAGON_LOAD = 'Darrian1/Slot_28'
.\target\release\paragon.exe
```

The save names refer to local test profiles. Set the three profile paths first and keep `spt_bake.exe` beside the binary. Use `1920,1080` for the lower resolution. Verify `AdapterInfo` in the log and both `renderSize` and `windowPhysicalSize` in `paragon/perf`. A larger window may still render at a smaller selected resolution.

- Wait for `paragon/status` to report exploration with `loading=false`, then allow 8 s for settling. Record `paragon/memory`, camera and status outside the sample. Take the difference in `diagnostics.frame_count.value` between two `paragon/perf` requests about 10 s apart. Exclude loads and take screenshots afterwards. Check images as well as error logs, especially when comparing backends.
- For frame distributions a temporary launcher recorded `(FrameCount, Time<Real>::delta())` in a preallocated vector in `Last` and wrote it on exit. Use frames in (start, end], nearest-rank percentiles, and frames divided by summed deltas for throughput. These are engine frame intervals. They include scheduling and backpressure and do not measure display latency. The average of instantaneous FPS is biased toward fast frames.
- Run GPU measurements separately with `PARAGON_GPU=1`. The shared pass timer uses the device's timestamp period. The old log labeled every backend "metal" and added the span as a pass. One 4K Vulkan sample reported 9.99 ms for 4.39 ms of timed work within 5.60 ms. The corrected `sum` counts overlapping intervals once, attributing overlap to the earlier start. `span` includes gaps between first start and last end. Both cover only the instrumented geometry, authored blends and GTAO on sampled frames. Bevy's `render/*/elapsed_gpu` diagnostics can be nested. Never add them all together or add them to the custom span.
- For CPU attribution build with `--features 'remote,trace'` and set `PARAGON_TRACE_SPANS=1` and `PARAGON_PROFILE=1`. Send `{"reset":true,"top":0}` to `paragon/perf` after warm-up, then `{"top":500,"load_profile":true}`. Divide `selfMs` by elapsed frames. Spans measure wall time including waits and can overlap across threads. `trace_spans.rs` also clones labels and locks a shared table on span exit. Use these runs to rank leads and compare changes in untraced runs.
