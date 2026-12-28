# Paragon Vulkan lighting study

## Running the study

Build the release paragon executable with ray query support. On Windows run tools/lighting-study-ui.ps1 and choose the game folder. The viewer starts one area per process. Exit the viewer before changing the test. All controls are external to the normal options menu. No game data is rebaked. These experiments leave the normal launch settings alone.

```powershell
$env:PARAGON_GAME = 'D:\Games\Dragon Age Ultimate Edition'
& ./tools/lighting-study.ps1 -Scene royal -Mode Material -View Final
& ./tools/lighting-study.ps1 -Scene hero -Mode Material -View Roughness
& ./tools/lighting-study.ps1 -Scene royal -Mode Material -Omit Volume,Patches
& ./tools/lighting-study.ps1 -Scene hall -Mode Original -OutputFolder D:\Captures\base
# Whole run requires Python with numpy and Pillow. Use a fresh destination per build.
& ./tools/lighting-study/artstudy.ps1 -Destination D:\Captures\suite
```

The suite resumes from per-shot done markers. Remove an incomplete run from the destination before restarting. The HTML report uses relative PNG paths. Keep Frames alongside it. Drag the divider, press Space to alternate or click either caption to open a full frame. All left images are **Paragon with RT, PT and NRD off**. This is a matched renderer reference, not a retail executable capture.

## What the renderer can recover

This is an investigation of Paragon's data loaders and Vulkan shaders. It establishes what the project can intercept. It cannot prove the original offline artist settings from the final render.

| Input | Evidence under crates/paragon-engine/src | Decision |
|---|---|---|
| Baked light | render/shaders/dao_static.wesl, lm_raw, lm_srgb and lightmap_kept. dao_terrain.wesl uses lightmap_raw. | RGB is available before material modulation. Alpha gates several live shadow factors and specular has a floor. Removing RGB leaves that gating. The texture has no separately labelled direct, bounce, artist paint or AO fields. |
| Authored lights | render/practical_lights.rs, collect_ray_lights and pack_lights. Area data also supplies sun, sky and figure lighting. | Query lamp positions, tint and reach first. Deduplicate figure and environment copies. Keep character-only static fill local. Ray visibility can be recomputed. The original energy units and emitter shapes are not recovered. |
| Dynamic and emissive lights | practical_lights.rs, flame_source and add_flame. render/mask_lights.rs and shaders/dao_hit_materials.wgsl. | Use fire and lava proxies and sampled texture patches for missing sources. Signed emitter size distinguishes patches. A luminous surface, a sampled patch and a game effect are separate paths, with some risk of overlap. Magic with a light node can illuminate. An arbitrary glowing particle need not have a corresponding light. |
| Ambient and actors | dao_static.wesl, ambient_authored and dynamic_diffuse. dao_character.wesl, ambient_authored, emissive_authored and face/cloth profiles. | Separate authored ambient from sampled RGB. Retain the figure rig, including deliberately nonphysical fill. Skinned geometry can occlude rays. Visibility bias and filtered depth can miss close self-shadowing. |
| Materials | dao_common.wesl, native_profile and hybrid_profile, dao_ray_lighting.wesl, receiver_material and finish_lobe. render/ray_materials.rs. | Keep the original base textures and normal maps. Use native specular strength and exponent or available roughness and metal masks. The packed receiver stores a quantized normal and profile. It cannot identify a substance unambiguously. Secondary texture tiles give approximate albedo and emission, with reduced detail. |
| Fog and shafts | dao_gtao.wesl, window_mist and composite, dao_ray_lighting.wesl, air_light. | Preserve authored fog. Undo the fog mix for the diffuse correction and restore it. Reduce extra shaft intensity to 12% and analytic local scatter to 8.5% of Hybrid in the new modes. Apply bounded extinction on the opaque resolve. Neither is an inversion of the original atmosphere. |
| Colour | render/frame_space.rs, dao_common.wesl, render/grade.rs and dao_display_gamma.wesl. | Preserve legacy authored mixes and the regional LUT. Decode authored terms to linear HDR for transport. Keep the final display transfer separate. Do not apply a second exposure, saturation lift or per-image correction. The historical combinations in authored space and the use of already shaded colour as a reflectance proxy limit physical accuracy. |

The previous composition could add diffuse energy, mist, local air light and extra highlights to an already illuminated frame while multiplying shadowing into it. These operations can lift blacks, reduce contrast and tint a surface twice. The experiment changes the accounting before the display transform. A visual improvement from removing a pass does not establish a gamma bug.

## Mode definitions

The launcher sets PARAGON_STUDY, PARAGON_VIEW, PARAGON_OMIT and PARAGON_FIT for the child process. In gtao.rs the study uniform and forward shader control word carry the same settings. Mode zero alone does not switch off RT. The launcher also disables the tracing features for Original.

| ID | Mode | What changes |
|---|---|---|
| 0 | Original | Authored raster reference. |
| 1 | Hybrid | Existing enhancement with partial live diffuse replacement, additive filtered indirect light, occlusion, reflections and scattering. |
| 2 | Selective | Trade up to 80% of nearby replaceable diffuse for traced direct light. Skip the indirect contribution. Uses the common RT infrastructure so timing includes shared overhead. |
| 3 | Guided | Rebuild supported nearby receivers with a strong chromatic lightmap and ambient guide, live direct lighting and multiplicative path illumination. |
| 4 | Residual | Keep the primary colour. Apply the signed lamp and sun difference and the local variation of filtered indirect irradiance. |
| 5 | Full | Test a much weaker guide, reconstructed direct light, finite emitters and three diffuse segments. This is the full reconstruction **experiment**. It still uses raster primary visibility, a small artistic anchor, legacy special materials and distance transitions. It is not a ground-truth offline path tracer. |
| 6 | Material | Residual with material-dependent highlight and rough reflection response, four flame samples, face protection and more chromatic bounce. Fitted reruns this mode with an area coefficient. |

| 7 | Relief | Material with a stronger signed lamp response, higher local indirect response and depth-aware visibility differences. |

The replacement fades between 14 and 28 world units. Residual uses the visible source minus a proxy for the same unoccluded authored radial footprint, normalized by their sum plus 0.42. The proxy excludes inferred mesh patches. The indirect reference is an eight-tap depth-aware spatial fit to the denoised signal. Subtracting after NRD preserves negative differences. This is a camera-dependent approximation. It can suppress desirable broad bounce or produce halos and cannot isolate baked occlusion.

The [differential rendering approach](https://www.graphicon.ru/oldgr/library/siggraph/98/papers/debevec/debevec.pdf#page=1) motivates preserving unexplained appearance. Here the baseline is estimated from the game, so the difference is only as reliable as the source reconstruction. As in [inverse rendering](https://onlinelibrary.wiley.com/doi/10.1111/cgf.70592), albedo and incident energy are ambiguous. To test calibration without learning textures or changing the grade, artfit.py compares log means of RGB in 16 by 10 broad tiles. It estimates a response slope from two renders at 1.0 and 0.55, downweights outliers and solves for one regularized scale per area limited to 0.55 through 1.45. The renderer reruns with that scale. The Hall close-up uses the wide view fit. Minimizing this error rewards similarity, so it cannot by itself demonstrate better lighting.

## Reading diagnostics

The Palace has all nine debug passes and a second set of nine omissions. Black can also mean an unsupported surface. These are display captures after downstream composition. They are not floating point measurements. Some transparent passes and particles remain.

| Pass | Meaning | Omission and scope |
|---|---|---|
| Direct | Visible estimated local and sun lighting | Direct suppresses the new direct correction and attenuates replaceable live light. |
| Indirect | Filtered diffuse before subtraction | Indirect bypasses this correction. |
| Baked | Sampled primary lightmap RGB | Baked removes the supported RGB contribution. It leaves mask alpha and painted texture detail. |
| Emission | Primary emissive materials | Emission suppresses supported surface and hit terms. Patches independently removes inferred mesh lights. |
| Visibility | Filtered visibility, white is open | Shadows bypasses direct occlusion in the material resolve. Secondary visibility and authored shadowing can remain. |
| Roughness and Metallic | Decoded opaque profiles | Specular removes the additional reflection response, leaving native probes. |
| Volume | Extra scatter amplified sixfold for inspection | Volume removes extra air and shaft light, leaving authored fog. |
| Ambient | Authored primary ambient | Ambient removes this term where exposed, leaving native figure lighting paths that are separate. |

## Limits of the prototypes

Stone and wood follow their maps rather than a universal wet surface. Conductors use a stronger Fresnel response. Skin has wrapped diffuse and a protected residual. Cloth has grazing sheen. These are approximations, not subsurface random walks. The material mode samples a deterministic cone for eligible rough reflections. This is limited specular transport. Water uses a depth-tested reflection with a native fallback. Blended glass keeps native alpha and probes. [Rough dielectric transport](https://www.pbr-book.org/4ed/Reflection_Models/Rough_Dielectric_BSDF) needs reliable interface and transmission data. Guessing absorption from every translucent decal could colour whole rooms. Foliage traversal tests coverage at the hit, including moving cards. Neither true leaf transmission nor coloured glass transport is implemented. Finite flame samples approximate widening penumbrae. They do not make every lamp an area light.

[ReSTIR DI](https://research.nvidia.com/index.php/publication/2020-07_spatiotemporal-reservoir-resampling-real-time-ray-tracing-dynamic-direct) would target many candidate lights. [ReSTIR GI](https://research.nvidia.com/publication/2021-06_restir-gi-path-resampling-real-time-path-tracing) would reuse path samples. [Radiance caching](https://research.nvidia.com/publication/2021-06_real-time-neural-radiance-caching-path-tracing/) could reduce secondary cost. None was added. Stable surface IDs, moving-object validation and a dependable reference are needed to evaluate reuse without confusing history errors with baked double counting. Existing NRD and history checks remain. A stationary suite cannot validate camera cuts, moving foliage, disocclusions or animated shadow trails.

## Capture protocol and metrics

Test hardware was a GeForce RTX 4070 with 12,282 MiB dedicated memory, driver 621.01. The viewer uses the same area ID, camera coordinates, original grade, aspect ratio, 1920 by 1080 native output, no mods and baked lighting enabled for every final pair. The launch script sets RT High, GI High, four paths and RELAX High on traced runs. Selective skips the indirect estimator. Original has no ray dispatch. The application captures three successive frames after a four-second delay. The comparison uses the first frame. Time-based flames, poses and particles can differ across launches. The PNG export clips HDR. The area LUT, lens effects and display mapping still apply to the debug views.

GPU span is elapsed time across the instrumented Vulkan groups. Ray + resolve sums ray_lighting, water_reflection and gtao_composite when traced. The water_reflection group includes work on opaque materials. These numbers are not end-to-end frame times or isolated NRD costs. Use the last three available groups with full-rate ray dispatch, dropping the initial group for Original. Memory is one process sample about 2.8 seconds after launch, Windows dedicated GPU bytes and working set in MiB. Neither is a peak. A second release build ran during part of the suite. Treat small timing differences cautiously.

Measurements.csv uses rows 50 through 969 to exclude the viewer HUD. Luma uses 0.2126 R + 0.7152 G + 0.0722 B on saved 8-bit values, with RMS contrast defined as standard deviation divided by mean. Black and clip count pixels below 10 and at least 254 respectively. Gradient measures adjacent horizontal luma differences. Chroma is mean channel range. Temporal MAE compares the first and third frame, including animation. RGB MAE compares to Original. Changed pixels have a mean absolute RGB change greater than eight code values. Tile error uses the same log RGB tiles as fitting. No one of these measures visual quality.

The shadow difference option in the Palace and Market compares direct lighting with and without visibility testing using the browser difference blend. The left caption then opens the shadowed direct pass. The standalone visibility and roughness views can clip almost entirely to white. Use the difference and omission tests for evidence of shadow location. The Palace metallic pass shows no clear conductor mask. The legacy resolver uses specular intensity for reflectance and explicitly sets metallic to zero unless a suitable mask is present. It would be incorrect to claim that these tests establish physically correct metal or glass.

## Results from the RTX 4070 study

Medians across the ten cameras follow. Shifts are paired against the corresponding Original camera before taking the median. The first seven modes and the area fits used the first release build. The extra Relief mode and direct shadow comparisons used the follow-up build with visibility residuals. The original seven modes retain their formulas. Memory and timings can vary with build and warmup.

| Mode | GPU span ms | Ray + resolve ms | VRAM MiB | RAM MiB | Luma shift | Contrast shift | Pixels changed % | Tile error |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Original | 1.225 | 0.0 | 604.8 | 895.05 | 0.0 | 0.0 | 0.0 | 0.0 |
| Hybrid | 25.17 | 19.385 | 1071.5 | 975.8 | 9.6 | -0.093 | 55.315 | 0.192 |
| Selective | 9.69 | 4.965 | 1079.95 | 959.4 | -1.415 | -0.017 | 15.445 | 0.064 |
| Guided | 27.05 | 20.19 | 1073.5 | 961.85 | -0.075 | -0.118 | 35.91 | 0.153 |
| Residual | 25.37 | 19.655 | 1072.5 | 976.05 | -0.115 | -0.003 | 3.56 | 0.028 |
| Full | 29.34 | 23.55 | 1071.5 | 952.15 | 12.725 | -0.239 | 65.495 | 0.317 |
| Material | 25.89 | 20.135 | 1071.5 | 956.85 | 1.055 | -0.022 | 8.42 | 0.061 |
| Fitted | 26.345 | 20.16 | 1073.5 | 958.6 | 0.89 | -0.024 | 6.795 | 0.05 |
| Relief | 28.65 | 21.355 | 1201.45 | 979.5 | 0.875 | -0.009 | 14.46 | 0.065 |

**Recommendation** Use Relief as the next experimental starting point, leaving normal gameplay unchanged. The material-only version is more conservative at Castle Cousland. The residual method best preserves broad lighting but does very little in some shots. Selective has substantially lower cost. Guided and Full both lose important contrast. Full shifts the Palace towards purple, which is a poor match for the original. There is no consistent generational improvement across the suite yet.

- **Orzammar Royal Palace.** The sampled bake has a warm floor while the traced direct estimate has strong cyan pools. The old Hybrid spreads that tint into the right-hand trim. Mean luma goes from 43.13 to 56.00 in Hybrid and 45.63 in Relief. The new resolve keeps green trim distinct. The old additive version makes the wall glow more broadly.
- **Hall of Heroes.** Relief changes only 3.35% of pixels above the threshold in the wide shot. In the held-out view, mean luma changes from 44.54 to 44.42 and the figure remains readable against the orange lights. Contact and fabric changes are modest. The test does not establish a general improvement in skin transport.
- **Chantry and Circle Tower.** The shafts remain legible. The source fit reduces Tower changes from 9.25% to 1.49%, too conservative for this goal. Relief reaches 21.88%. Look at the stair edges, shelves and bright floor.
- **Denerim Market and Castle Cousland.** Inspect the shadows between stalls and across the carved timber. The Castle floor and carpet lose light. Its mean drops from 64.27 to 57.32. The stronger ratio can remove too much fill and warrants a per-material limit.
- **Lake Calenhad, Dalish Camp and Brecilian Forest.** The dock planks and ground around the fire get darker. The camp and forest remain much closer to the original. The fixed dock angle faces inland, so this is a weak water-reflection test. Wind, moving effects and camera movement need separate temporal tests.

### What actually moves the Palace image

Mean absolute RGB change from Material when omitting each contribution, in 8-bit code levels. The tests use the same camera. Dynamic pixels contribute to small differences.

| Direct | Baked RGB | Extra specular | Shadows | Ambient | Emission | Volume | Patches | Indirect |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|
|15.491|11.587|4.193|0.882|0.264|0.108|0.040|0.036|0.016|

Direct here includes removal of replaceable live diffuse. The independent direct-only shadow bypass changes mean RGB by 11.76 levels in the Palace and 55.75 in the Market. Visibility is significant even though the saved visibility output clips. The very small indirect change measures the surviving correction, not total incident light. Much of the smooth traced signal cancels against its own local fit. Next, fit a separate reference from the authored lamps in surface space and validate it from a second view. Use that to retain broad new bounce without adding the original illumination twice. Capture floating-point intermediates before bloom and grading, then test moving figures and camera cuts. NRD reported motion=false on these stationary shots.
