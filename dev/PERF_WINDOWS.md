# Windows performance, 15 December 2026

Keep Vulkan on Windows. At Ostagar Night the GPU had headroom at 1080p. Rendering four times as many pixels consumed that headroom while the CPU still set roughly the same pace. After reducing character lighting work, 1080p reached 90.4 FPS while 4K reached 82.1 FPS at 99% GPU utilization. The biggest measured 4K quality trade-off is still in inventory.

## Animated character lighting

Compared the same release build configuration with the placeable lookup fix in both versions. Only the lighting change was under test. The HUD change below was measured separately. VSync, CPU and GPU tracing and the temporary lighting counters were off for timing. Each Ostagar entry pools two accepted 10 s samples per version at the same save and camera. The Wilds is a single pair. One 1080p control ended at zero render size and one switched to 60 Hz partway through. Both were replaced under the same screening rule as the placeable comparison.

| Scene | FPS before → after | Gain | Mean ms | p95 ms | p99 ms | GPU busy before → after |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Ostagar Night 1080p | 83.05 → 90.41 | 8.86% | 12.04 → 11.06 | 13.71 → 12.11 | 14.44 → 12.54 | 45–47% → 49–50% |
| Ostagar Night 4K | 79.28 → 82.08 | 3.54% | 12.61 → 12.18 | 15.71 → 14.30 | 16.49 → 14.67 | 96–97% → 99% |
| Korcari Wilds 1080p | 115.55 → 119.52 | 3.44% | 8.65 → 8.37 | 10.33 → 10.04 | 10.88 → 10.36 | 52% → 54% |

The two accepted 1080p controls varied from 80.65 to 85.45 FPS. The modified runs reached 90.67 and 90.15. At 4K, 10 of 1,588 control frames exceeded 16.67 ms and none of 1,644 modified frames did. A separate 4K inventory check reached 52.2 FPS. The character, equipment and portraits were present in the comparison captures. The inventory remains GPU limited.

A separate instrumented Ostagar run counted 158,464 changing probe samples in approximately 944 frames, with no changes to the remaining uniforms or reflection cube over the counter interval. The old path emitted a material modification for each change, causing Bevy to prepare the assets again and triggering full lighting table rebuilds. The same twelve irradiance vectors now live in the existing character storage slot with point-light indices and face data. This moves 192 bytes per material from the uniform into the slot, growing each slot from 96 to 288 bytes. The mutable values are uploaded through the existing dirty ranges, with 5 full rebuilds in 944 frames. The shader keeps the same matrix arithmetic. The prepass layout follows the main material. No new bindings, render passes or quality settings were added.

## HUD marker work and order

The Night save contained 1,670 objects including 850 items. The HUD now iterates the existing ordered object table directly, skips unrelated types before fetching their positions and models, and avoids evaluating creature plate visibility when the creature is neither targeted, hovered nor highlighted by Tab. The same loop still clears stale plates and handles action bars and plot icons in object ID order.

A temporary release test alternated old and new marker passes on the same synthetic ECS fixture with 120 creatures, 183 placeables, 850 items and 510 waypoints plus the test host. Median times per pass across 100 pairs of 10 iterations after 10 warm-up pairs were 0.239 → 0.090 ms with Tab up and 0.253 → 0.154 ms held. Stats, arrows and plot maps matched. This is an isolated cost estimate with a test host. Do not add it to the frame gains above.

## Main-thread attribution and scheduling

Release CPU traces with both changes above, over 794 frames in Ostagar Night at 4K and 944 in the Wilds at 1080p. Times include profiler overhead. The schedule spans include waits for workers, so a 4.08 ms `PostUpdate` self time on the main thread does not imply 4.08 ms of serial computation.

| Work per frame | Ostagar ms | Wilds ms | Thread in these samples |
| --- | ---: | ---: | --- |
| World loop, excluding nested spans | 0.700 | 0.494 | Main |
| World loop, including nested spans | 1.880 | 1.478 | Main |
| UI movie ticks | 0.280 | 0.254 | Main |
| UI token delivery | 0.241 | 0.254 | Main |
| Portrait movie rendering, averaged over all frames | 0.258 | 0.272 | Main |
| Marker update | 0.230 | 0.091 | Workers |
| Placeable AI update | 0.122 | 0.060 | Workers |
| Figure lighting | 0.195 | 0.040 | Workers |

The original Ostagar character material preparation and full lighting sync fell below the top 500 spans by self time (cutoff 0.0031 ms/frame). The incremental flush cost 0.086 ms/frame and writing the buffers cost 0.160 ms/frame. The latter includes the larger slot upload. The marker pass already runs off the main thread. It still needs ordered writes to the movie batch, and a broad read of the rules world can limit overlap with writers. Moving its remaining work into a separate snapshot and merge would add complexity for a fraction of a millisecond.

`PARAGON_ORDER_CHECK=1` reported the same 214 unordered pairs in Update in the control and traced builds. No schedule edges were removed. The world loop applies commands before advancing to the next creature. `ClientPass` already schedules independent ECS systems concurrently. UI callbacks can add observers and re-enter the shared tree. Keep those calls ordered.

## Where to avoid, delay or spread work

- **Avoid unnecessary bakes and reads.** The first three Ostagar profile reports recorded 264 face bakes and 14.32 s of cumulative worker time. Jobs overlap. This is not the delay seen by the player. Skip optional sources with zero diffuse contribution before the bake cache lookup and file reads. The second emotion mask still drives brow versus beard selection. Animated expression and normal maps are separate.
- **Delay selectively.** The 36 UI movie conversions used 0.87 s of aggregate worker time in the first report. They already run on a bounded background queue. The movies have a first-use wait, and conversion of inventory and the HUD finished before exploration in this capture. Deferring them until the player opens a menu risks moving work onto input. Leave required textures, clips and portraits behind the readiness check.
- **Spread work across frames.** The existing asset queue caps completed images and clips per frame. With `PARAGON_SLICE_PROFILE=1` at Night, the median level-1 AI pass reached 28 of 184 entries and used 180 of 192 µs. A median creature step was 3 µs. Changing this budget changes how often actors run.
- **Batch and cache.** Reuse the existing shared character slots and coalesced upload ranges, the install's template lookup and the existing texture cache. Avoid adding another cache lifetime or GPU binding.
- **Parallelize independent calculations.** Both per-figure light selection and per-effect particle simulation already run on workers. Preserve the ordered application of results. Check thread attribution and the wait at the end of the phase before adding another dispatch.

An isolated optimized comparison of the face bake loop used 512×512 diffuse, tint, age and tattoo inputs with 256×256 stubble and emotion masks. Medians from 24 alternating pairs after four warm-ups were 37.70 → 18.92 ms with all optional weights off, 38.64 → 21.26 ms for uniform age only, 38.87 → 30.66 ms for brow only and 38.56 → 38.82 ms with every layer active. All 2,048 combinations of six weight switches and five optional map presences gave identical RGBA bytes on generated 32×32 test inputs. This excludes file reads, decoding, mipmaps and GPU upload. A whole-load speedup has not been measured.

The asset profiler distinguishes explicitly marked pool jobs from other work. The previous “main thread” label included unmarked Bevy workers. For example, the audio occlusion system was on a worker in 794 of 794 Night frames. Use the CPU span report for actual thread attribution.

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
3. **Character material changes.** The initial Night CPU trace attributed 0.73 ms/frame to preparing character materials and 0.49 ms to `sync_character_lights`. Both fell below 0.13 ms paused. See the lighting measurements above for the follow-up.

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
- For CPU attribution build with `--features 'remote,trace'` and set `PARAGON_TRACE_SPANS=1` and `PARAGON_PROFILE=1`. Send `{"reset":true,"top":0}` to `paragon/perf` after warm-up, then `{"top":500,"load_profile":true}`. Divide `selfMs` by elapsed frames. Spans measure wall time including waits and can overlap across threads. `trace_spans.rs` shares labels and locks a shared table on span exit. Each row reports `mainCount` and `mainSelfMs` for the thread that installed the layer. Divide by the sampled frame count for main-thread cost per frame. A worker can hold up the main thread while it waits. Do not interpret the thread of execution as proof of a scheduling dependency. Use these runs to rank leads and compare changes in untraced runs.
