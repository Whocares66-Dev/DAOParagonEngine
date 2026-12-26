# Experimental ray tracing on Windows

Follow the [Windows build instructions](../dev/BUILD.md). Hardware ray queries require a compatible adapter and driver. Diffuse GI also needs ray hit vertex return. Set `VULKAN_SDK` to a complete Vulkan SDK before building if you want AMD FSR 3.1.4 as well.

Launch from PowerShell in the repository root. The switch requests hardware ray queries for this session. Without it, Paragon uses the regular graphics path.

```powershell
./tools/build.ps1 build --locked --release -p paragon
$env:PARAGON_RT = '1'
.\target\release\paragon.exe
```

Paragon uses the usual installation and save folders. Set `PARAGON_GAME` to your installation directory if auto-detection fails. Choose upscaling in the menu or set `PARAGON_UPSCALING=quality` for a session override.

## Graphics settings

Under **Options → Paragon**, choose the following settings.

| Setting | Effect |
|---|---|
| Ambient occlusion | Original screen-space AO. Choose Off, Low, Medium or High when ray tracing is unchecked. |
| Ray traced ambient occlusion (checkbox) | Available on compatible GPUs when launched with `PARAGON_RT=1`. Checked by default. Uncheck to return to the original AO setting and turn off path tracing. |
| Ray traced ambient occlusion (slider) | Directly under Ambient occlusion. Low, Medium and High trace 2, 4 or 8 ambient rays per working pixel. Only the active slider can move. Both quality settings are saved independently. |
| Ray traced global illumination | Off by default. Low, Medium and High trace 1, 2 or 4 diffuse paths per working pixel. Higher settings reduce sampling noise. Requires ray traced AO and hardware hit vertex return. Turning AO off suspends GI and remembers its quality. Setting GI to Off disables path tracing. |
| Path-traced indirect lighting | Adds a second bounce to GI. Checking this enables ray traced AO and raises GI to Low if it was Off. Unchecking leaves one-bounce GI active. Off by default. |
| Disable baked lighting | Experimental, unchecked by default. With path tracing active, replaces the normal diffuse lighting on level meshes, terrain, vegetation, distant vistas and characters with traced sun, sky and point lighting. In this mode, diffuse paths account for occlusion directly. The separate AO ray count applies again when baked lighting returns. Opaque player and NPC surfaces keep the intensity of the original figure lamps and ambient rim fill alongside traced lighting. The fill uses the material colour. Blended and cutout passes keep their transparency or coverage alpha. Leave this unchecked for the full original character lighting alongside ray traced AO and GI. The checkbox remembers your preference. Turning path tracing off restores normal lighting immediately. |
| Ray tracing denoiser | Off keeps the engine filter. Choose REBLUR or RELAX at Low, Medium or High for traced lighting, occlusion and water reflection hits. Requires ray traced AO. Start with REBLUR Medium. |
| Upscaling | Off, 1x native AA, 1.5x Quality or 2x Performance. FSR 3.1 includes temporal upscaling and sharpening. Frame generation is outside this integration. |

## Optional denoising

The optional Windows Vulkan denoiser uses [NVIDIA NRD](https://github.com/NVIDIA-RTX/NRD). Run `tools/build-nrd.ps1` from PowerShell with Git, CMake and Visual Studio C++ tools to build the pinned SDK and install ParagonNRD.dll, NRD.dll and NRI.dll beside the release executable. If unavailable, the engine retains its usual filter. The two denoising contexts use additional GPU memory, especially at native 4K.

Low, Medium and High accumulate up to 8, 16 and 30 frames. Medium and High enable firefly suppression. RELAX uses 3, 4 or 5 spatial iterations. Lighting uses motion vectors when available and falls back to camera reprojection. Water uses camera reprojection. The renderer reconstructs normals from depth and estimates hit distances for AO and mixed baked lighting. Moving surfaces can still leave trails. Add `-Denoiser "REBLUR Medium"` or `-Denoiser "RELAX High"` to the capture command below to check NRD dispatches.

The final depth-aware filter uses both neighbours to estimate normals on flat surfaces and one side at depth edges. When the camera is stationary, the two-bounce pass accounts for the depth change expected from projection jitter on sloped ground. This keeps a small depth shift from discarding a valid lighting sample. Camera motion switches back to a shorter reprojected history. With NRD enabled, it rejects that history for camera displacement of two lighting pixels or more. Only indirect light, ambient occlusion and traced reflections accumulate in NRD. To check for drifting shadows, run `tools/test-ray-tracing.ps1 -Alienage Run -PathTracing -DisableBakedLighting -Denoiser "REBLUR Medium"` and compare the 24 frames against the same run with `-Denoiser Off`. Look at shadow edges relative to the cobblestones as the camera advances.

## Lighting and geometry

Ray-traced trees and bushes use a stable 3D mesh within 160 metres, independent of camera billboard changes. Grass keeps the shorter 48 metre range. Dense forests can still reach the dynamic geometry budget.

Still water, NoSpec surfaces and flowing water use animated waves, depth-dependent absorption and angle-dependent reflections. With ray traced AO enabled, the renderer also traces reflections against the world, animated characters and foliage. Reflections use the resolved scene colour at visible hits and approximate diffuse lighting for hidden geometry. Misses retain the water shader’s screen-space or environment reflection. Set `PARAGON_RT_REFLECTIONS=0` before launching to compare with hardware reflections disabled. `PARAGON_SSR=0` disables the shared water capture including hardware reflections.

For a lighting comparison, enable **Ray traced ambient occlusion**, **Path-traced indirect lighting** and **Disable baked lighting** in Options → Paragon. Toggle the last checkbox to compare. In this mode the renderer uses the surface colour before lighting and omits the usual baked illumination, probe fills and material highlights on supported surfaces. Small room fires and candles without a nearby lamp supply approximate warm point lights for direct visibility and diffuse bounces. They vary with particle age and the animation clock, including a low-amplitude flicker when particle updates are culled. The renderer uses their placed position, scale and fire tint. Rooms lit entirely by lightmaps can still be very dark. The sky, fog, water, effects and interface still use their own rendering paths. This is a diffuse lighting preview, with rasterized primary visibility and approximate off-screen reflectance.

In the default mode the ray pass supplements shadow maps with short-range sun shadows and visibility rays to local lights. A spatial hierarchy includes steady and flickering room lamps, dynamic level lights and standalone character effects. Each hit checks the lights whose authored radius covers it. Character-only static fills stay in the figure renderer. Existing lightmaps and probes remain in the rasterized scene. It includes rigid architecture, terrain, skinned meshes and wind-deformed SpeedTree geometry. Rays sample leaf and frond alpha at triangle hits. Characters use bone transforms without extra cloth or facial morph deformation. The dynamic budget prioritizes nearby meshes, up to 600,000 triangles, four foliage alpha atlases, 60 m for skinned meshes, 48 m for grass and 160 m for trees and bushes. Distant billboard impostors are excluded.

With baked lighting enabled, the ray pass uses the stronger of contact shadowing and ambient occlusion at each sample to avoid darkening the same blocker twice.

Path tracing is experimental. The camera view remains rasterized. Secondary hits use visible frame colors to estimate diffuse reflectance, with neutral reflectance off screen. Each bounce tests visibility to the sun and local lights. Additional bounced colour from baked lighting and emissive materials is estimated at depth-matched visible hits only. With baked lighting, GI fades from 20 to 40 metres from the camera. Traced lighting uses depth-aware spatial filtering and a short history reprojected from the previous camera. Camera cuts and depth mismatches discard old samples. Thin silhouettes and moving shadows can still show noise, particularly on Low. Use Medium as a starting point and reduce GI quality before AO quality if the two-bounce mode is too expensive. For automated tests, `PARAGON_PATH_TRACING=1` enables this setting and `PARAGON_UPSCALING=quality` selects FSR Quality. Environment overrides take priority over the menu.

## Reproducing the test scenes

Set `PARAGON_GAME` to the installation folder for these tests.

For the stationary shimmer regression, run `tools/test-ray-tracing.ps1 -Alienage Road -CheckFlicker -RayQuality High -GiQuality High -PathTracing -DisableBakedLighting -Denoiser "REBLUR Medium"`. This requires Python with Pillow. The test compares 12 consecutive 4K frames at FSR Quality. It flags runs where more than 0.04% of the sampled pixels in either the play area or the distant street change brightness by at least 12 out of 255 per frame on average. This threshold is specific to this view and settings. The report also shows the share of central road pixels with a brightness range of at least 4/255 across the burst. This second metric catches slower shifts and is diagnostic only. Use `-Upscaling native` to repeat at native AA.

To check the Elven Alienage, run `tools/test-ray-tracing.ps1 -Alienage Road -GiQuality High -PathTracing -DisableBakedLighting` with `PARAGON_GAME` set. Repeat with `Step` for the view two metres forward, `Bridge` for shallow water, `Gate` for shallow-angle reflections and a front-facing character, `Bank` for the pool edge against the dark stone wall, or `Torch` for an 18-frame sequence.

To capture the same view in Redcliffe, run `tools/test-ray-tracing.ps1 -Water Lake` or `-Water Falls` with `PARAGON_GAME` set. Add `-NoReflections` for a comparison with the same water material.

To check for shadow flicker, use a fixed camera with `PARAGON_SCREENSHOT` and set `PARAGON_SCREENSHOT_FRAMES=18` to save consecutive frames (maximum 32). The first uses the requested filename, followed by `-01`, `-02` and so on. Repeat with `PARAGON_RT_HISTORY=0` to isolate the temporal filter. Compare the same surfaces after the scene has finished loading.

Run `tools\test-ray-tracing.ps1 -PathTracing` for an isolated outdoor capture and render-log checks on compatible hardware. Use `-GiQuality Medium` to test GI, `-Indoor` for the interior test or `-Store -GiQuality Medium -PathTracing -Upscaling off` to verify the seven room lights in Alarith’s Store with original AO disabled. Add `-DisableBakedLighting` to exercise the lighting override. Each run writes a new profile, screenshot and log under `scratch`.
