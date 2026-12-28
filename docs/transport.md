# Independent light transport in Paragon

## Reproduce

Build the Windows release with Vulkan ray queries and vertex return support. The launcher uses a separate area viewer profile. Leave native files and player saves untouched. Use the external lighting study window or run the scripts below. Run from the repository root, with Python, NumPy and Pillow available for reporting. Use a fresh destination after changing a shader or asset.

```powershell
$env:PARAGON_GAME = 'D:\Games\Dragon Age Ultimate Edition'
& ./tools/lighting-study-ui.ps1
& ./tools/lighting-study.ps1 -Mode Reference -Scene hall -Seconds 45 -OutputFolder D:\Study\reference
& ./tools/lighting-study.ps1 -Mode Calibrated -Scene royal -View Coverage
& ./tools/lighting-study.ps1 -Mode Calibrated -Scene royal -Omit Lamps,Sun,Windows
& ./tools/transport/run.ps1 -Root D:\Study\suite -Stage Checks
# Inspect the coloured-light, material and bounce tests before proceeding.
& ./tools/transport/run.ps1 -Root D:\Study\suite -Stage Base
& ./tools/transport/run.ps1 -Root D:\Study\suite -Stage Fit
& ./tools/transport/run.ps1 -Root D:\Study\suite -Stage Modes
& ./tools/transport/run.ps1 -Root D:\Study\suite -Stage Motion
& ./tools/transport/run.ps1 -Root D:\Study\suite -Stage Environment
python tools/transport/validate.py D:\Study\suite --complete
python tools/transport/report.py D:\Study\suite D:\Study\report
& ./tools/transport/boards.ps1 -Root D:\Study\suite -Out D:\Study\report
```

The report uses relative links. Keep the Frames folder with Compare.html. Click an image to zoom both cameras and drag to inspect the same point. The named detail presets include the Palace carving, Hall fabric, shelves, fire, trees and shadow edges. Motion plays the recorded frames at a reduced rate. There is no frame interpolation.

## Where the original transport was lost

Source paths below refer to crates/paragon-engine/src/render unless noted. This audit concerns the renderer in this fork.

- **Primary lighting.** In shaders/dao_static.wesl and dao_terrain.wesl, mode 7 sets the live replacement fraction to zero. The receiver already contains diffuse bake, alpha-masked direct light, ambient, probes and specular. Characters retain a separate rig. In dao_ray_lighting.wesl, material_light computes a signed correction multiplied by this shaded colour and fades it from 14 to 28 units. That cannot light a black texel. dao_gtao.wesl additionally subtracts a broad, depth-aware fit from the same indirect estimate after filtering. A uniform bounced wall goes to zero even with a perfect denoiser. These are reconstruction limits, independent of sample count.
- **Actual ray work.** The previous path_light already traces hardware triangles, uses barycentrics, evaluates visible secondary lights and multiplies throughput. It is genuine truncated transport. The final composition is a local correction. The legacy fallback path_colour samples scene colour at projected hits that lack a material. The legacy mirror path also favours a matching lit screen pixel. New opaque reconstruction removes both dependencies from its secondary paths. Unknown hits receive neutral 0.24 diffuse. This fallback and the original colour compression of practical lights still limit fidelity.
- **Visibility.** ray_scene.rs gathers inherited-visible opaque architecture and terrain. The TLAS now distinguishes rigid mask 1 from deformed mask 2. ray_dynamic.rs updates skinned vertices and selected tree geometry. Distance limits, missing buffers, invisible rooms and blend classification exclude geometry. A skinned mesh beyond 60 units can disappear from rays. The dynamic stream uses coverage textures and barycentric alpha checks. Blended glass, particles and the sky do not become closed dielectric volumes. The coverage diagnostic fires a separate short camera-aligned query at the depth surface. Its palette indicates hit type, not perfect spatial agreement.
- **Hit materials.** ray_materials.rs indexes by mesh and surface. It requires indexed geometry, UV0 and resident textures. Rigid tiles use 32 square samples, terrain 64, and the stream has a memory budget. Secondary albedo, metal suppression and selected emission survive. Full primary normal, specular, cloth, skin and layered details do not. Deformed albedo is vertex-interpolated. Secondary normals come from triangle edges. Existing albedo may include painted recesses or highlights, which cannot be uniquely removed from RGB.
- **Emission and shadows.** practical_lights.rs collects lamp nodes and a limited set of flame and lava effects. mask_lights.rs distributes patches. Hit emission, reconstructed patch direct light and authored sources can describe the same source. The prototype lacks multiple importance sampling and perfect source deduplication. Omit Emission and Patches independently. The reference avoids multiplying in the original AO and shadow masks on supported receivers. An emitter sphere has finite visibility samples, but its units and attenuation are estimated. The sun uses the area's directional data, including night when provided. No additional moon is invented.
- **Colour.** The legacy path mixes some authored terms before its power transfer. The reconstruction uses decoded linear base colour, linear direct light, throughput, emission and reflection, with directional and local visibility evaluated in world space. Tone mapping and the game's region-specific grade follow. Fog is reconstructed in linear space using original colour and density for supported pixels. This differs from legacy authored-space fog. There is no evidence that simply inverting gamma restores missing transport.
- **Denoising.** native/nrd/signals.wgsl separates the indirect RGB and packed visibility. The new ray stage supplies only diffuse indirect to this path with neutral visibility. Direct shadows and glossy transport are evaluated later. Raw turns off NRD and both bilateral passes. Denoised includes the full filtering chain. Their difference does not isolate NRD alone. The reference averages full lighting before display using per-pixel FP32 values. The sample count resets on depth and camera changes. Animated lighting without a depth change can trail. There is no guaranteed convergence on moving content.

## Architectures

All comparisons use the same exact camera definitions in tools/lighting-study.ps1. Original means Paragon with RT, PT and NRD disabled. The numbered experimental modes are opt-in. No normal-menu preset was changed.

| Mode | Computation | Important limitation |
|---|---|---|
| A | The previous Local Visibility renderer (7) | Shaded primary colour and signed residuals. |
| B | Independent progressive reference (8). Opaque primary material buffer, three diffuse segments, explicit lamp and sky samples, an eligible rough specular path, no NRD. | Raster primary visibility. A finite, biased reference with a running mean up to 2,048 frames, not an unbiased ground truth. |
| C | Reconstructed direct, indirect and specular with area calibration (9). | A single RGB gain vector scales transport. No per-lamp inverse solve. |
| D | Sparse world-space irradiance lightmap (10). Static first-hit verification and hashed 12.5 cm surface cells replace the original diffuse bake. | Indirect only. Live direct lighting and reflections remain traced. Current path samples fill holes. |
| E | First directional moment and coarse 2 m probe cells (11). | Surface-derived irradiance can leak across nearby walls. Skin and cloth use the probe branch, other profiles rely on coverage fallback. |
| F | Physical transport modulated by sampled artistic colour (12). | Four offset lightmap samples on supported rigid receivers approximate a broad guide. Terrain uses the original map directly. Some baked shadows may survive. |
| G | C with a second fitted environment term and authored fog transfer. The area viewer launches it with -Mode Environment. | Screen-guided inverse fit, restricted to nine known areas. This is an extra calibration experiment on C. |

The guide is not the original lit framebuffer. For calibration, fit.py uses 16 by 10 regional patches, robust log ratios, an approximate transfer and a bounded mix of chromatic and common gain. It rejects near-black and near-white samples and holds the Hall actor view out. It cannot distinguish a misplaced luminaire from excess reflectance. Changing every lamp's position, reach and hue from one camera is underdetermined. Keep positions from light nodes and add multiple independent views and isolated emitter groups before solving spatial parameters. The current calibration acts on the combined transport rather than changing the underlying source records.

## Cache and UV projection

The GPU deposits linear indirect sums, counts and a first moment into 1,048,576 eight-word cells. A dominant-axis chart separates opposing faces. Occupied hash collisions fall back to live transport. Bright samples can accumulate longer. This is a brightness heuristic, not a variance estimator. D and E still trace new samples every frame. The cache is a coverage and reconstruction prototype, not a completed performance optimization. Static verification excludes moving receivers from most deposits. The path queries use rigid geometry in cache modes, including glossy path queries. Moving casters can still affect primary visibility and lamp shadow rays. Animated lights and some secondary visibility can still affect samples.

At frame 32 a one-time GPU readback saves the initial atlas if no file exists. The viewer reuses it on subsequent visits and refines in memory. The cache key includes area, mode and executable timestamp. Use a separate AtlasFolder after changing game data. Live updates do not overwrite disk files. The export utility reads the exact hash layout and transforms original room UVs into world positions. It rejects shared texels, fills only adjacent, nearly coplanar gaps and reports measured coverage. No DDS files are installed. Output files are little-endian linear RGBA32F. Alpha 1 denotes measured cells, 0.5 neighbour fills and 0 unknown. Never interpret unknown pixels as black lighting.

```powershell
cargo run --release -p paragon-engine --example project_transport -- orz000d_0.rml
$cache = Get-ChildItem 'D:\Study\suite\cache\orz000d-1310-Directional-*.bin' | Select-Object -First 1
cargo run --release -p paragon-engine --example project_transport -- orz000d_0.rml $cache.FullName D:\Study\UV
```

## Material and atmospheric boundaries

Normal maps, existing height relief and masked roughness survive where the forward shader exposes them. Five roughness levels per family, dielectric Fresnel, metal tint and a rough reflection direction affect the BRDF. Legacy highlight intensity alone does not establish metalness. Special cloth and face profiles approximate sheen and diffuse wrap. There is no random-walk subsurface model. Dynamic cutout hits can receive a tinted back-light sample. This is not full leaf or stained-glass transmission. Native water and transparent composition remain exceptions. The water reflection can query off-camera material data. The experiment does not replace refraction. Rebuilding stained glass needs a reliable pane identifier, transmission texture and geometry thickness. Blanketing all alpha draws with absorption would also tint particles and decals.

Air light integrates local source chords with an occlusion query and samples directional visibility along the view. This is limited single scattering. The window source list supplies apertures. The additional scatter can be omitted separately from the original fog. There is no measured coloured volumetric extinction. Sky, trees, unsupported shader permutations, special effects, alpha blending, native post effects and the viewer HUD can retain original lighting. Do not interpret a lit VFX sprite as proof that it illuminated its surroundings.

## What the captures establish

The ten fixed shots include nine areas and a second Hall camera for the character. They share the area viewer camera definitions, 1920 by 1080 resolution, native scaling and the same area grade per location. The source is Paragon with tracing off. No retail executable was used. Measurements exclude the top 50 and bottom 110 rows to avoid the viewer HUD. The PNG files in Frames are the original viewer captures. Comparison boards crop the same rows and add captions. No offline relighting was applied.

| Variant | Median instrumented GPU span, ms | Median changed pixels, % | Median dedicated memory, MiB |
|---|---:|---:|---:|
| Paragon, tracing off | 1.25 | 0 | 729 |
| A | 24.74 | 14.44 | 1201 |
| B | 38.99 | 84.42 | 906 |
| C | 39.74 | 82.35 | 1202 |
| D | 38.28 | 83.62 | 1204 |
| E | 38.69 | 83.94 | 1211 |
| F | 39.90 | 81.09 | 1202 |
| G | 44.31 | 70.26 | 1202 |

A changed pixel has a mean absolute RGB channel difference above 8 out of 255. Large differences can be regressions. Span covers timed passes, including the separate lighting resolve recorded under water_reflection. It is not total frame time or a prediction of playable FPS. Each scene uses up to three recent full-scale GPU intervals and a single process memory sample. B has no NRD allocation. The medians mix different scenes. Differences under a few ms should be retested with longer runs. The cache variants still dispatch fresh paths, so they establish reuse but do not yet deliver a meaningful speedup.

### Controlled tests

- In the Palace, the magenta diagnostic raised average displayed red and blue from about 56 and 63 to 165 and 166. Sweeping the source changed mean absolute RGB by 17.11. Forced metal versus matte differed by 22.62. The regular metallic view is black here. That is a reason to audit the inferred material palette in other rooms, not evidence that the regular scene has verified metal surfaces.
- The mean channel values of isolated first, second and third diffuse segments were 36.47, 12.08 and 1.29 after grading. These are display values, not energy ratios. Raw versus filtered differed by 15.25. Disabling lamps moved the final image by 33.57, shadows by 4.33, glossy light by 3.66 and indirect by 2.75. Omitting patch sources, local scattering or emission moved the average by less than 0.25 each. Those features need local inspection. They do not explain a broad room-wide improvement.
- Disabling fog alone changed the Palace by 15.07. The linear fog experiment produces a red veil in the rear of the room, especially around dark surfaces. The game mixes the fog in authored space. Mode G keeps the lighting computation linear and applies the authored transfer only at the fog blend.
- On the fixed Hall view, the 4 and 22 second reference runs reached logged frame milestones 64 and 512 before capture. On the floor, mean absolute RGB change between the first and third captured frames fell from 0.1151 to 0.0196. A progressively stable estimate can still be biased. The Hall reference has 81.45% of pixels below luma 10, versus 27.99% in the original. Additional samples alone cannot recover the missing environmental light.
- In the moving character sequences, the wall stayed fixed at the four-pixel measurement resolution. The torso shifted roughly 250 to 280 pixels in the first three sequences. In the first three camera tests the wall shifted about 52 to 56 pixels. The G camera test has much larger template estimates (248 pixels for the wall) and is unsuitable for a direct match. Motion.csv uses template matching on small, downsampled regions. It can lose the subject during occlusion. The motion starts on elapsed time, with separate viewer runs and different render speeds. Use these as movement checks, not frame-synchronised error scores. Animated fire and idle poses are not locked across launches.

### UV and cache findings

The Hall room has 53,929 triangles across four original pages. Doubling each dimension yielded 6,785,638 uniquely rasterised texels. The Hall directional cache contained 80,806 entries with two or more observations, including probes. The exporter initially inverted the dominant-axis sign relative to the shader. After correcting the key, the four pages had 76,158, 58,685, 146,340 and 594 directly matched texels. That is 281,777 measured texels (4.15%) and another 47,329 neighbour fills. The second Hall camera and Palace cache diagnostic logged reuse. The 18 files occupy 576 MiB in total.

These pages can be reused where coverage is unique. Receiver-centred GPU dispatch for every chart, chart-aware filtering, progressive variance estimates, static emitter separation and invalidation on content edits are still required for complete regenerated lighting. Coarse nearest-cell probes on the second Hall camera light the actor but create conspicuous square changes on the pillar and floor. Reject D/E as shipping defaults pending continuous interpolation with normal, sidedness and visibility checks. Sparse atlas data should never be shipped as complete black-filled lightmaps.

### Environment calibration

Mode G measures three additional basis renders per area. It isolates a low-gain reference, the previous transport gain and a neutral diffuse environment response. A bounded fit estimates positive RGB multipliers for traced illumination and a separate low-frequency environment colour. It uses the same grade in every shot, rejects saturated or unresponsive zones and smooths spectral variation across channels. The held-out character inherits the Hall calibration. Four short visibility rays attenuate the fitted term near contacts. Skin and cloth profiles receive a view-facing approximation of the original character fill. This does not recover a unique artist rig. Omit Ambient to remove that term alone, or Calibration to remove the gains, fitted fill and authored fog transfer. Omit Fog to inspect air scattering separately.

The suite writes gains.json and environment.json under its run folder. The interactive launcher reads the shipped study copies beside these scripts. To adopt a new calibration, review the captures and copy the two JSON files into tools/transport. A separate destination is necessary when rerunning against changed shaders or content because the suite resumes completed shots.

## Visual review of G against Paragon with tracing disabled

Median instrumented GPU cost increased from 24.74 ms in A to 44.31 ms in G. Hall mean luma rose from 9.71 in B to 33.71 in G (original 32.71). In the Chantry it went from 98.37 in C to 59.68 in G (original 57.51). The Hall character frame averages 51.42 versus 44.47 in the original, yet the face remains too dark. These numbers demonstrate why an average cannot select a winner. All gains apply during rendering. The reported A through F images came from the first release build, with G and the calibration basis rendered after adding optional environment and fog controls.

| View | Observations |
|---|---|
| Orzammar Royal Palace | Authored fog transfer restores depth around the blue source. The green carving remains visible. The far corridor and part of the carpet are too dark. |
| Hall of Heroes | The floor and carved column recover definition. The wall lights now make strong pools, with excess red near their centres. |
| Hall character | Face and clothing are visible again compared with B and C. The figure is still cooler and darker than in Paragon. The original warm rim and character rig have not been recovered. |
| Chantry | The rear beams and wall reappear compared with C. A distinct lit area crosses the red carpet. The upper-left window is overbright and the original shafts are less distinct. |
| Circle Tower | The violet colour survives. The stairs and back wall have weaker contrast. |
| Lake Calenhad | Planks show a different response to the fire. The hillside and building still read too bright for the blue night sky. |
| Brecilian Forest | The yellow-green distance survives. The rocks and centre bank lose some of their sunlit contrast. |
| Castle Cousland | Wood and masonry separate well in the foreground. The roof and bright doorway clip. |
| Denerim Market | The stalls sit too low in contrast against the sky. Bright holes around some cloth and hanging geometry warrant a cutout and backface audit. |
| Dalish Camp | More ground information is visible but the shadows are too uniform. This camera faces the fence and water. Use the lake for a visible fire. |

Treat G as a study preset. The area fit cannot infer a missing window, distinguish a torch from a coincident emissive card, or supply the missing skinned character rig. A practical next experiment is to capture linear per-source-group responses from several viewpoints in the Hall, constrain the warm face and rim lights independently, then validate against an unseen angle. Keep the caster and material coverage diagnostics alongside that test. Limit the area fit to the residual left after fitting those sources.
