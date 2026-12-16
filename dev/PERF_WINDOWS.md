# Windows performance, 15 December 2026

Keep Vulkan on Windows. At Ostagar Night the GPU had headroom at 1080p. Rendering four times as many pixels consumed that headroom while the CPU still set roughly the same pace. After reducing character lighting work, 1080p reached 90.4 FPS while 4K reached 82.1 FPS at 99% GPU utilization. In the Wilds fight 4K performance depends strongly on MSAA. See the resolution sweep below before comparing older results.

## Gameplay after the optimizations

On the RTX 3090 at 3840×2160 with Vulkan, 8× MSAA and VSync off, exploration averaged over 60 FPS. The Wilds fight averaged 55.9 FPS. These runs used the retained changes with GPU profiling off, before rebasing onto the newer master. The earlier experiments below use different builds and, in some cases, different effective sample counts.

| Scene | Average FPS | 1% low FPS | Frames over 16.67 ms |
| --- | ---: | ---: | ---: |
| Ostagar Night | 69.7 | 64.1 | 0.0% |
| Denerim market | 63.6 | 57.0 | 5.7% |
| Wilds combat | 55.9 | 44.4 | 79.7% |

Pool two ten-second runs per scene, reversing the scene order for the second pass. The 1% low is 1,000 divided by the mean duration in milliseconds of the slowest 1% of frames. Median utilization of the game's graphics queue ranged from 99.5% to 100% across the six runs.

## Native MSAA and resolution scaling

The launcher and the game's menu already offered 8×. The fixed 4× cap in `render/render_path.rs` affected every platform. Earlier comparisons used the same underlying DragonAge.ini with `AntialiasingLevel=8`, so both sides of those tests actually rendered at 4×. The overlay file used in benchmarks overrides VSync separately. Specify the sample count explicitly to reproduce older measurements.

The game now selects the highest supported count up to the requested level for the HDR scene, authored blend target, distortion mask and depth prepass. The two automatic resolves also require resolve support. Check the enabled device features before using adapter-specific counts. The same selection runs on a committed display change. An unsupported request warns once. The saved preference survives fallback. On Windows Vulkan the RTX 3090 rendered Ostagar Night at 8× on startup and changed to 4×, off and 8× in one session. A separate offscreen test changed one camera's sample count while preserving the other camera's mask. Hardware coverage here is Windows only. The optional Vulkan validation layer reported ten existing `VUID-StandaloneSpirv-None-10684` layout errors on both the baseline and the 8× run.

For the resolution sweep, repeat the Wilds fight below with a fixed camera placed after the jumps using `paragon/camera` at [1118.763916, 801.020752, 14.122486], looking along [0.078695, 0.993081, −0.087157] with a vertical FOV of 60°. Check that camera position, orientation and FOV are unchanged at the end. Use a release build with `remote` and no trace feature. Neither GPU diagnostics nor validation was enabled during timing. Each row pools two ten-second samples, with the second pass reversing the order. Report the median utilisation of the game's own graphics engine per run from the Windows GPU Engine counters. The 3090 reported this queue as `Graphics_1`. A filter that matches only `3D` misses it. NVML provides the independent card-wide reading and power. Busy percentages for distinct engines can overlap.

| Resolution | MSAA | FPS | Mean ms | p95 ms | Game graphics busy | Board power |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 1920×1080 | 8× | 90.39 | 11.06 | 13.40 | 65.9–68.2% | 293–300 W |
| 2560×1440 | 8× | 90.08 | 11.10 | 13.99 | 93.7–94.2% | 349–351 W |
| 3840×2160 | 8× | 45.81 | 21.83 | 25.84 | 99.9% | 356–358 W |
| 3840×2160 | 4× | 63.16 | 15.83 | 19.45 | 99.9% | 353–361 W |
| 3840×2160 | Off | 87.01 | 11.49 | 15.45 | 95.6–97.7% | 360–362 W |

At 8× the first step in resolution consumed available GPU capacity with little change in throughput. At 4K the game's graphics queue saturated. Going from 8× to 4× at that resolution recovered 6.00 ms/frame. Turning MSAA off recovered another 4.34 ms/frame while keeping the existing SMAA pass. No automatic quality reduction was added. The 4K slow frames with 4× still exceeded 16.67 ms.

### 4K combat GPU passes

Repeated the fixed-camera fight with `PARAGON_GPU=1` at 8×, 4× and off, then in reverse order. Each cell shows the two runs in ms. For Paragon passes, discard the first partial interval and weight the next nine one-second reports by the number of sampled frames. For Bevy diagnostics, take the median of the final eight one-second readings of the rolling average. The HUD timings use temporary Bevy GPU timestamps around the kept movie buffers and the final composite in `interface_over_frame`. These sampled intervals cover part of the frame and may overlap. Use the uninstrumented runs above for FPS.

| GPU work | 8× | 4× | Off |
| --- | ---: | ---: | ---: |
| Selection ring color conversions | 2.09 / 2.10 | 0.71 / 0.71 | 0.21 / 0.21 |
| Transparent effect color conversions | 2.26 / 2.28 | 0.88 / 0.87 | 0.29 / 0.29 |
| World geometry | 1.44 / 1.49 | 1.37 / 1.33 | 1.25 / 1.37 |
| Characters and alpha masks | 0.89 / 0.89 | 0.84 / 0.87 | 0.58 / 0.52 |
| Ambient occlusion | 1.13 / 1.10 | 1.10 / 1.10 | 1.09 / 1.08 |
| Early depth downsampling for occlusion culling | 1.78 / 1.79 | 0.52 / 0.52 | 0.07 / 0.07 |
| Gameplay HUD offscreen redraw | 4.06 / 3.89 | 2.59 / 3.37 | 3.96 / 2.85 |
| HUD composite | 0.55 / 0.54 | 0.56 / 0.56 | 0.56 / 0.56 |

The selection rings draw between the world and characters. The rings and transparent effects each need their own blend in the original game's color space. The four full-screen conversions in `dao_vfx_composite.wesl` process about 265 million samples per frame at 4K 8×. Together they took 4.35–4.38 ms. The ring draw itself took 0.02–0.31 ms.

Ruffle uses a separate quality setting. Two more profiled 8× runs with only `PARAGON_GUI_QUALITY=high` changed from the default High16x16 measured 2.18 and 2.32 ms for offscreen redraw. Pooled frame time fell from 22.12 to 20.33 ms (45.20 to 49.19 FPS). The dynamic fight changes which movies redraw. The lower setting can make text coarser. The default remains unchanged.

### Occlusion depth pyramid in Denerim

Bevy fork `01e663c5e` reduces the four overlapping 2×2 depth gathers together. Adjacent virtual texels have source origins at most one pixel apart on each axis. Nine loads per MSAA sample cover the same texels as the previous sixteen. The minimum still includes every sample, so a single uncovered sample can keep an object visible. The depth prepass, culling decisions and pass order are unchanged.

Used the RTX 3090 on Windows Vulkan with VSync off, 8× MSAA, the depth prepass and occlusion culling enabled. Load `Hero/Slot_70` in `den200ar_market`, move the party to the square around [60, 55], then set the camera at [52, 55, 1.9] looking at [55, 69, 0.1] with a 60° vertical FOV. Check that the camera stays fixed during unpaused exploration. A temporary launcher loaded either shader into the same release executable at startup, isolating the shader from the fork's separate empty work-item fix. Pool ten-second runs with GPU diagnostics off. Run original, optimized, optimized, original at 4K. The 1080p check used one pair, optimized first.

| Resolution | Original FPS | Optimized FPS | Mean ms before → after | p95 ms before → after | Game graphics busy |
| --- | ---: | ---: | ---: | ---: | ---: |
| 3840×2160 | 57.33 | 63.09 | 17.44 → 15.85 | 18.55 → 16.71 | 99.6–99.9% |
| 1920×1080 | 79.47 | 80.22 | 12.58 → 12.47 | 14.09 → 14.09 | 50–52% |

The 4K gain was 10.0% across 1,169 original and 1,284 optimized frames. The single 1080p pair shows little change. In separate 4K runs with `PARAGON_GPU=1`, the median of the final eight rolling averages for `early_downsample_depth` fell from 1.81 to 1.07 ms. This timer covers just the early pass.

A standalone Vulkan test compared GPU readbacks of every mip from both shaders. All 84 cases matched byte for byte across MSAA off, 2×, 4× and 8×. Inputs included odd and power-of-two dimensions, random depths, holes in the last sample, border minima and varying which sample held the minimum. A separate float32 check verified the gather-origin bound for every axis length from 1 through 16,384.

### Selection ring transfers

The ring texture has translucent pixels. Keep the original source-alpha blend in gamma 2.2 space between the world and the characters (DAOLib `dev/EFFECTS.md`, Reticle.sta). With MSAA, project the queued ring bounds and restrict the two color transfers to those rectangles. Encode saves the original linear samples in the spare scene slot, then decode updates the current slot in place. The geometry still draws once, including where rings overlap. Missing bounds, a box crossing the eye plane or more work than a full screen use the existing full transfer.

The fixed-camera Wilds fight on the RTX 3090 at 4K with VSync off gave these sampled `vfx_gui_encode` plus `vfx_gui_decode` timings. Compare the first capture above with a ten-second follow-up at each setting. They cover the conversion passes only.

| MSAA | Full frame | Ring rectangles |
| --- | ---: | ---: |
| 8× | 2.09 ms | 0.73 ms |
| 4× | 0.71 ms | 0.28 ms |
| Off | 0.21 ms | 0.23 ms |

Leave the full-frame path in place with MSAA off. For throughput, a temporary release launcher alternated the two paths every 0.55 s in two live 8× fights, reversing the starting path. Both had the same extraction code. Skip the first five and last two intervals in each block. With GPU diagnostics off the rectangles won 18 of 20 adjacent pairs, saving 1.38 ms on average. Pooled throughput rose from 44.93 to 47.92 FPS (+6.7%). The p95 frame time fell from 26.14 to 25.41 ms. These short runs include changing combat and HUD work.

Compared paused full-frame, cropped and full-frame screenshots in sequence. Among pixels identical in both reference captures, the 8× gameplay view matched exactly. The 8× overhead view and the 4× gameplay view differed by at most one 8-bit level. Captures preceded the fix for unnecessary one-pixel work at the edge of the viewport for fully offscreen boxes.

### Transparent effect transfers

Use the same MSAA transfer shader and spare HDR slot for each contiguous run of effects that blends in gamma space. Keep the emitter node for sorting and use the cloud's actual bounds to limit conversions. Some emitters skip frustum culling. In the Wilds several sparkles entirely behind the camera triggered full transfers until the projection rejected boxes wholly outside a clip plane. Keep the full transfer when the projection is uncertain. Merge neighboring rectangles only when their bounding rectangle covers no more pixels. The blend order never changes.

The comparison switches only transparent effects. Both paths use the ring optimization and extract the same bounds. Repeat the paired 0.55 s method above at 4K 8× with VSync off, no profiling and the same release executable. For exploration use the initial cameras in `Darrian1/Slot_25` and `Darrian1/Slot_28` without jumping. For combat use the fixed camera above. These are measurements of the transfer change and exclude any incremental extraction cost.

| Scene | Faster pairs | FPS full → regional | Mean saving per pair | p95 ms full → regional |
| --- | ---: | ---: | ---: | ---: |
| Wilds exploration | 20/20 | 65.23 → 75.92 | 2.16 ms | 17.29 → 15.19 |
| Ostagar Night | 20/20 | 55.46 → 58.43 | 0.91 ms | 19.93 → 19.03 |
| Wilds combat | 11/20 | 45.95 → 46.56 | 0.19 ms | 25.98 → 26.04 |

The strongest savings are where small effects previously needed a full transfer. Separate GPU captures measured 0.28 ms for the two transparent transfers in Wilds exploration and 1.98 ms in combat. The dense fight does not establish a consistent gain. Two paused full-frame references around each regional capture differed from each other as effects continued animating. In Wilds exploration the pixels common to the two references differed by at most two 8-bit levels at 8×. Visual checks of 4× and 8× combat found no obvious clipping, but animated pixels prevent an exact comparison.

### Effect overlap and opaque shading

In the same 4K 8× setup with VSync off, sample the rectangles submitted for the authored color transfers. At Ostagar Night the transfers covered 40% of the screen counting repeated work. The exact union was 30%. Search the last 32 regions for merges that never increase the pixel count. Replaying 40 samples reduced mean coverage to 35% and the average number of regions from 27.6 to 7.7. The cap bounds CPU cost for large clouds. Only the overwrite passes change order. Each effect still draws once in scene order.

In two unpaused Ostagar Night runs, alternate the original and trial code in 0.55 s blocks, reversing which runs first. Use intervals A+6 through B−2 as above. The trial won all 20 pairs, saving 0.14 ms on average. Pooled FPS rose from 67.93 to 68.57 and p95 fell from 15.62 to 15.50 ms. The trial also bounded boxes crossing the eye plane, which did not occur in the sampled Ostagar intervals. In two Wilds fights the combination won 11/20 pairs (58.67 → 59.06 FPS). Kept the merge only. Ambiguous crossings still get full transfers.

For the opaque breakdown, temporarily insert GPU timestamps between material families inside the existing passes. Include alpha masks. These numbers overlap the outer pass timers and depend on pipeline overlap. Use the fixed-camera market and Wilds views above and the initial Ostagar Night camera. Combat shows the range across three fights.

| GPU ms/frame | Static meshes | Terrain | Trees | Characters |
| --- | ---: | ---: | ---: | ---: |
| Denerim market | 1.58 | 0.79 | 0.03 | 0.18 |
| Ostagar Night | 0.42 | 0.20 | 0.85 | 0.82 |
| Wilds combat | 0.99–1.01 | 0.34–0.42 | 0.21–0.24 | 0.43–0.54 |

Tried skipping unused lightmap reads on props and shadow work for back-facing point lights. With the same release binary and only the static shader changed, the Denerim opaque pass measured 2.849, 2.813, 2.818 and 2.794 ms in original, trial, trial, original order. The direction reversed. Left the shader unchanged.

## Live HUD and combat

Reproduced an unpaused fight with four party members and five hurlocks in the Korcari Wilds. Load `Darrian1/Slot_25`, wait for exploration plus six seconds, and move the test pointer to the window centre with `paragon/gui`. Send `paragon/command` with `kind=jump`, `clear=true` in this order. Let combat run two seconds, take a snapshot and camera reading, allow another half second and sample ten seconds using the method under Reproduction. Require combat mode at both ends, hostile targets and changed health. The starting positions are repeatable. Attacks, deaths, camera motion and frame cost vary between fights.

| Tag | Game X | Game Y |
| --- | ---: | ---: |
| `player` | 1119 | 804 |
| `gen00fl_alistair` | 1120 | 803 |
| `pre100cr_daveth` | 1119 | 802 |
| `pre100cr_jory` | 1118 | 803 |

At 1080p the first combat trace spent 2.45 ms/frame in the movie driver, including 0.58 ms in hit testing, 0.53 ms ticking movies, 0.26 ms rendering floaties, 0.24 ms delivering tokens and 0.21 ms rendering portraits. The minimap averaged 0.06 ms. Mouse position matters because hit testing is skipped outside the window. The world loop took 2.22 ms including nested work. At 4K a separate GPU capture reached 99% utilisation. The median sampled GPU span was 6.66 ms with 5.37 ms of timed passes. It excludes parts of the frame.

The first trial combined inline execution of four short schedules with a single ActionScript call to poll both observer queues. Release builds had trace support compiled in, the CPU and GPU profilers off and info-level system spans filtered out. Two ten-second samples per build and scene, in opposite orders, gave the following results against the build before native 8× MSAA and inline scheduling.

| Scene | FPS control → trial | p95 ms | p99 ms |
| --- | ---: | ---: | ---: |
| Ostagar Night 1080p | 91.27 → 93.37 | 12.12 → 12.13 | 12.42 → 12.62 |
| Wilds combat 1080p | 89.00 → 88.02 | 13.46 → 13.69 | 14.60 → 15.29 |
| Wilds combat 4K | 64.54 → 63.82 | 19.42 → 19.33 | 21.84 → 21.65 |

Combat differences reversed between pairs at both resolutions. The 4K control runs alone varied from 60.02 to 69.05 FPS with the GPU at 99%. The combined trial provides no evidence of a combat gain. In separate traces the same Ostagar view took 0.228 ms/frame to pump tokens in both builds. Dropped the bridge change. The order check reported the same 214 unordered Update pairs in all four traces.

### Actual HUD redraws in combat

The `gui render` CPU span ends after Ruffle builds its commands and can include a fingerprint hit. In the pinned fork, `render/wgpu/src/backend.rs::submit_frame` can skip submission if the movie keeps its previous texture and the commands and bitmaps are unchanged. In `interface_over_frame`, a kept layer with no command buffer only needs compositing. A replay uses the existing scene picture. Neither path submits the 3D world again.

For a 4K 8× Wilds capture, count render requests at `Movie::draw` and actual buffers after fingerprinting. Measure GPU time around each submitted kept buffer. Discard the initial partial second. These nine complete one-second reports covered 446 frames. The times are the median of eight readings of the rolling average **per redraw**. The last column comes from a second fight at the same scene MSAA with only `PARAGON_GUI_QUALITY=high` changed.

| Movie | Requests | Redraws | Reused frames | Default ms | High ms |
| --- | ---: | ---: | ---: | ---: | ---: |
| Floating text | 383 | 361 | 85 | 2.46 | 1.31 |
| Portraits | 281 | 281 | 165 | 2.29 | 1.24 |
| Minimap | 287 | 49 | 397 | 2.83 | 1.70 |
| Quickbar | 274 | 2 | 444 | 2.41 | 1.30 |
| Navigation bar | 273 | 273 | 173 | 0.13 | 0.12 |

The default run measured 4.00 ms/frame for offscreen movie draws and 0.54 ms to combine the HUD with the game image. The quickbar in another 8× run redrew on all 395 sampled frames. Its two redraws here give a weak cost estimate on their own. The other run also measured 2.41 ms per quickbar redraw. No movie replayed over the scene in either sample. Counts can straddle a frame boundary between the main and render threads.

The initial Wilds exploration camera measured 1.00 ms for redraws and 0.54 ms for combining the HUD in another capture. Across 680 sampled frames only portraits and navigation submitted new buffers, 272 each. Floating text, minimap and quickbar each made 273 requests and submitted none.

Each of these movies has an interface-sized target. A 3840×2160 RGBA8 picture is 31.6 MiB even when its visible art is small. Ruffle draws through multisampled intermediate targets, resolves and copies to the retained picture. UI sampling is independent of scene MSAA. The measurements isolate movie command buffers including those operations. They do not separately time the resolve, copy or individual vector draws. The lower sampling level can reduce text quality and is only a comparison.

### Smaller HUD render targets at the same sample count

[Ruffle b2cc24fea](https://github.com/Whocares66-Dev/ruffle/commit/b2cc24feab70364f7aaf17a52d78ea0b61266ee6) caches each tessellated mesh's local bounds. On a changed, transparent kept frame, it bounds the transformed meshes, snapped bitmaps and rectangles that can write color. It renders into a smaller pooled intermediate when the content fits. The final copy clears the full picture and places the region at native pixel scale. Large layers, nested surfaces, 3D and backdrop draws retain the full path. No movie timing, sample count, layer order or input mapping changed.

In the Wilds at 8× with VSync and profiling off, switch the intermediate between full size and bounded in the same process every 0.55 seconds for 20 blocks. Reverse the starting order in a second run at 4K. From each block with boundary frame numbers A and B, use intervals A+6 through B−2. Pool frame intervals by path for FPS and p95. Keep the combat camera fixed and verify the fight advances. The 1080p check used one run.

| View | Full → bounded FPS | Mean ms | p95 ms | Faster paired blocks |
| --- | ---: | ---: | ---: | ---: |
| 4K combat | 49.61 → 53.63 | 20.16 → 18.65 | 24.15 → 21.34 | 19/20 |
| 4K exploration | 75.87 → 80.97 | 13.18 → 12.35 | 15.08 → 13.13 | 20/20 |
| 1080p combat | 82.74 → 82.26 | 12.09 → 12.16 | 14.60 → 14.82 | 5/10 |

A separate 4K fight with GPU timestamps measured 0.66 ms per portrait redraw, 0.36 ms for the quickbar, 1.96 ms for floating text and 2.84 ms for the minimap. Text sometimes spanned too much of the screen to crop. The minimap used a nested blend. The mix of active movies changes between fights, so use the alternating runs for the overall gain.

The instrumented build offered six intermediate sizes. The first Ruffle revision kept the three seen in the combat samples, at 3840×270, 1920×1080 and 3840×1080 for 4K. The pool shares them across movies and may retain additional GPU memory. At 8× the three RGBA8 color buffers with resolves total about 249 MiB before stencil and allocation overhead. A separate Vulkan readback test on the three-size path matched full-frame masked rectangles and pixel-snapped bitmaps exactly at 4K with 8×, 4× and no MSAA, including clearing disused pixels. Live paused captures still have moving pixels. The comparison switch, readback harness and per-movie probes were temporary.

### Portrait target sizing

At 4K the portrait art spanned at most 528×976 in three ten-second Wilds fights. In Denerim and Ostagar it spanned up to 366×976. [Ruffle 78913389d](https://github.com/Whocares66-Dev/ruffle/commit/78913389d4f5dcbb6f303465bc156ad4c898fcc5) narrows the panel target from 1920×1080 to 640×1080 at 4K. This removes 47.5 MiB from one 8× RGBA8 allocation with resolve, before stencil. Larger artwork can use a full-width target. The full stage, sample count and retained picture stay the same. A Vulkan test of the final pool compared ten masked layouts and subsequent clears at 8×, 4× and off. Every readback matched the full-frame path.

In a broader trial, portrait redraws fell from 0.66 to 0.28 ms. The only other redrawn movie in the Denerim sample was the navigation bar, which kept its strip. Using the alternating blocks above, Denerim improved in 17/20 pairs, from 62.94 to 63.44 FPS. The trial also allowed some nested blends and shortened the full-width band for floating text. The minimap still took 2.90 ms per redraw, and two fights pooled at 58.13 → 58.16 FPS with p95 rising from 19.72 to 20.75 ms. Dropped both extra changes. The gameplay numbers describe the trial. The final narrower panel was checked separately for pixel accuracy.

### Isolating worker dispatch

The retained change runs First, PreUpdate, StateTransition and Last with Bevy's single-threaded executor in the main app. Update, PostUpdate, ClientPass and the render app keep their existing executors. No system edges, deferred command barriers or update frequencies changed. This trades potential overlap of tiny systems for lower dispatch overhead. Recheck if large jobs move into these stages.

After dropping the HUD experiment, a temporary release launcher without the trace feature alternated the four executors every 32 frames during the same run. Use VSync off, 1080p, 8× MSAA and the normal gameplay camera. In each complete pair of blocks take 25 intervals from each, offsets 4 through 28, to leave out switch and initialisation frames. Compare the mean frame times of adjacent blocks. One exploration run and two fights gave these results.

| Scene | Faster blocks | FPS default → inline | Mean ms | p95 ms | p99 ms |
| --- | ---: | ---: | ---: | ---: | ---: |
| Ostagar Night | 13/13 | 89.56 → 91.46 | 11.17 → 10.93 | 12.27 → 12.22 | 12.49 → 12.43 |
| Wilds combat | 17/24 | 80.60 → 82.73 | 12.41 → 12.09 | 14.51 → 14.69 | 15.45 → 16.23 |

The mean saving was 0.23 ms/frame in exploration and 0.32 ms/frame in combat. The slowest combat frames regressed in this sample. The blocks alternate over a changing scene, so only the exploration result is consistent across all pairs. These results apply to the tested CPU and do not establish a gain at 4K.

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
