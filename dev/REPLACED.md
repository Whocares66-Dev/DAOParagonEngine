# What the replaced functions hand their ported callers

The ledger marks thousands of exe functions `replaced`: Bevy, or our own code, stands in. The check here is at the boundary where a ported function consumes the stand-in's output (the shape of #452, where Bevy's shadow map fed the ported shadow test). One section per group; each point has the exe address of the consumer or the producer, what stands in, and whether they agree. The rendering groups are in this file; Renderer::ShadowMaps is #452's.

Method: for each group the stored decompiles (callers, callees) gave the ported callers of the replaced functions; the functions that decide the boundary (the return value, what is written for the caller to read, the state set) were read, the rest of the group is plumbing the callers do not see. "Same" below means the stand-in was compared with the exe's listing on that point, and the code that consumes it cites the address. Anything not compared is said so.

## Renderer, Renderer::FrameBufferEffect, ::FrameBufferEffects, ::FrameBufferFilter, ::FrameBufferStage, ::FrameBufferEventGroup

Stand-in: core's `ffx::Read` parses the .ffx.xml; `render/frame.rs` (`Program`, `Instance`, `FrameEffects`) holds the programs, instances and the area's list; `render/frame_draw.rs` draws the planned steps.

| What the ported side expects | Stand-in | |
| --- | --- | --- |
| `CCArea::ApplyAreaDataGrade` 0x0067AFD0 loads the area's file, finds `da_hsvmatrix` in it (`FrameBufferEffects::Find` 0x00456CA0, first name equal without regard to case), and sets Brightness, Contrast, Hue and Saturation through `SetFloatParameter` 0x0067A1D0, each only when the row has the value (`CRules::GetFloat` true) and only on a float resource (type 3) | `apply_grade` (frame.rs) over the area's list: the same four names, the list's own `da_hsvmatrix`, none when the list has none. The shim's `dl_area_grade_of` gives a missing column its neutral value (1, 1, 0, 1) where the exe leaves the file's own default | same for a row that has the four columns; a table without them is a case I did not look for in the install |
| `FB_SETEFFECTRESOURCE` 0x00651880 / `FB_SETEFFECTENABLED` 0x006519B0: `Find` in the area's list, the resource by name, the value stored only on a type 3 resource (`FBFloat32Resource::SetValue` 0x0045ED90, no clamp, a ramp stopped); an effect not found is ignored | `script_set_resource`, `script_set_enabled`, `find_area` (case-blind), cited at the CALLs | same |
| `FrameBufferEffect::SetEnabled` 0x0045FA10: the byte stored; on a rising edge the Start event (time to 0); on the falling edge the Stop event and the requirements' release (`UpdateDependencies` 0x0045F870) | `set_enabled`: the byte and the Start edge | different in the Stop event and the release; nothing a player sees (effects and their textures are never destroyed while the area lives; ledger note on 0x0045F770) |
| `Renderer::SelectDepthPath` 0x00459230: `da_depth` found (loaded on demand), switched on only when `g_multisampleRequest` is 0, the option byte at `g_ClientOptions + 0x510` is 0 and the device flag +0x14 is 0; otherwise `SetDepthPassColorWrite` 0x0045C190 sets the colour write mask (0xF) in DepthPass.sta, ColorDepthPass.sta and ColorDepthPassTwoSided.sta and the effect is off. `ProvideBufferParameter` 0x004F8A10 case 0x15 hands the flag to the shaders as boolean 5 | `render/dof.rs` (the distance pre-pass drawn by Bevy's depth prepass, Paragon's own depth for the effects) and `render_path.rs` `game_msaa()` (VideoOptions.AntialiasingLevel to Bevy's Msaa) | different under antialiasing: the exe takes the colour-depth pass, Paragon's distance is the pre-pass case, the same as level 0 (known, #419, written in dof.rs). Not fixed: it needs the colour-depth pass ported as a second draw of the scene |
| `Renderer::SetMultisampleRequest` 0x00458E90 stores the level `CClientOptions::ApplyVideoSelections` 0x005DEE10 passes, the device is made with it | `game_msaa()`: 0 and 1 off, 2 and 3 two samples, 4 to 7 four, above eight | same for the counts Bevy has (2, 4, 8); a level of 3 or 5 to 7 rounds down |
| `Renderer::CreateAffinityDirective` 0x0046E770 (kind 0, "always") is what `ObjectNodeEmitterMesh::InitializeDrawBatch` 0x00583420 adds to a mesh emitter's submission group: the emitter's material is drawn in every pass that takes the class | `render/vfx/materials.rs` (a mesh emitter's look, laid out as 0x00583420 lays the material) | same |
| `FBRenderTargetResource::Create` 0x00461C00, `FrameBufferEffects::Startup` 0x00458B10, `ScreenFade::CreateEffects` 0x0064C630, `SetAreaColorCurve` 0x00458990: targets created through `TextureManager::CreateRenderTarget`, the default curve, the blur | `frame.rs` (start, the curve, the blur's three states), cited at each address | same (not re-read here; the file's own citations were followed to the listings) |
| `LoadFBEffectFromGFF` 0x00457DF0 sets the layout's values with `SetValue` (no clamp); the file's own `value` attribute is clamped | `set_from_layout`, `float_default` | same |

## Renderer::LightManagerDefault

Stand-in: `render/figure_light.rs` `light_figures`, once per frame, over `LevelLights`.

| What the ported side expects | Stand-in | |
| --- | --- | --- |
| `ChooseForLevel` 0x00464310 / `ChooseForMoving` 0x00464560 ask `LightSubsetOf` 0x004622C0 for the walk-grid subset under the figure: the flag at +0x115 must be set, the grid present and the renderable's +0x28 not -1, else none; the sun of the figure is set from it (`SetSunOf`) | the grid cell under the figure (`Grid::light_subset`) and `sun_subsets`, the share eased toward its target (`SunShare`) | same where the figure stands on the grid |
| `atOnce` (state +0x214 against the manager's +0xC8) is raised by `MarkLayoutChanged` 0x00461F60, which only the cutscene player calls (0x007E1759, 0x007E429C); the lights then change at once, not by their fades | `choose_for(.., false, step)`: never forced | different, and only in a cutscene's first frames after a layout change (lights ease where the game snaps). Not fixed: it needs the cutscene's layout stamp, which Paragon's cutscene player does not keep; written at the call in figure_light.rs |
| `NextFrame` 0x00461F80 once a frame | `light_figures` runs once a frame | same |

## Graphics::ISceneInstance

Stand-in: Bevy's world (the level root, entities), core's physics, render-layer cameras for off-screen scenes (`ui/portrait.rs`), `render/sky.rs` and `render/material.rs` `sky_params` for the atmosphere.

| What the ported side expects | Stand-in | |
| --- | --- | --- |
| `ProvideBufferParameter` 0x004F8A10 cases 0x2C, 0x2D, 0x2E hand the shaders the scene's sky (9 float4), cloud (3) and fog (2) vectors, sized in 16-byte units (0x00539FE0 sizes them), refilled by `UpdateSky` 0x00538FA0 from `AtmosphereSky::Recompute` 0x0055BFA0 each frame, with the fog override (flag 0x00C31882) and the sky hold on top | `sky_params`, `clouds_params` (material.rs) and `render_path.rs` `FogOverride`/`fog_now`: the Recompute ported, the values taken from the level's atmosphere rows, checked against captures of the Fade's draws | same (the defaults and the override were followed to 0x00538FFC) |
| `PortraitRenderer::Setup` 0x007F3E20: a 0x92 by 0x92 target (146) through `CreateRenderTarget` format 1, clear colour four zeros, the lights `portrait_lightrig` / `portrait_lightprobe` added to the scene, the scene's camera set, no multisampling | `ui/portrait.rs`: `SIZE` 146, `Color::NONE` clear, `Msaa::Off`, the rig's lights | same |
| `SetPhysicsSimulationEnabled`/`UpdatePhysics`/`IsActive` (0x00537DB0, 0x005387F0, 0x00537F40) read by `UpdateFrame` 0x0052A470 and `EndFrame` 0x00528BB0 | not stepped: a query-only scene (the ledger says PhysX 5) | same where nothing in the install simulates dynamics the player can see (not re-read) |
| `GetManager` 0x00537F00 for `ShadowMaps::Update` and `DrawVisible` | not in this file's scope (#452) | |

## Graphics::MaterialObjectInstance, Graphics::MaterialObjectManager

Stand-in: `render/material.rs` (each Bevy material holds its parameters; `pass_values` is `ApplyParamDefaults`' table), `render/state.rs` (`Draw` is the pass's render state), `render/material_fade.rs`, core's `mao::Read`.

| What the ported side expects | Stand-in | |
| --- | --- | --- |
| `MaterialObjectInstance::Render` 0x004F5840 (ported, state.rs): per pass `PreparePassBlock`, `ApplyPassParameters` 0x004F3340, then the draw; an instance whose fade override is on and whose opacity float is exactly 0 is not drawn (0x004F58FD); a pass that fails to draw switches the instance to the fallback material object once | the exact-0 skip is `world/level.rs` (cited at 0x004F58FD) and `state.rs`; the pass sequence is Bevy's pipeline per material | same for the skip; the failed-pass fallback does not arise (a pipeline that cannot be made is a Bevy error, not a draw result) |
| `ApplyPassParameters` 0x004F3340 / `ProvideParameter` 0x004F3050: for each parameter the pass asks for, the instance's own value by kind and name wins (textures, floats, vector4, vector4 arrays, matrices), else `MaterialObject::ProvideParameter` gives the definition's default | an override is written on the family material (tint, fade, textures); everything else is `pass_values` from the .mao | same |
| `GetVector4Parameter` 0x004F4150 / `GetVector4ArrayParameter` 0x004F41D0 return null when the instance has no override. `ApplyFacialHairColor` 0x006A0FA0 then sets `g_vFacialHairColour`; `CopyNeckTintToBody` 0x006B7400 makes the array from the definition's and fills the tint-mask colours; either way the instance ends holding the tint | the creature appearance code writes the tint on the character material (`world/level.rs`, `core/animation/character.rs`, convert `ApplyTattooTintParameters`) | same (the end state is the same; the get-then-set order does not show) |
| `MaterialObjectManager::GetObject` 0x004F78E0: find by name, else load, register; a name that cannot be loaded gives the default material object ("Default_Miss01.mao", `GetDefaultMaterialName` 0x004F6F30), once, not recursing | `world/level.rs` and core `material_instance.rs`: an invalid object replaced by the default | same |
| `CreateInstance` 0x004F79E0 / `Get` 0x004F77C0 used by emitters, weapon trails, speed-tree materials, GUI masks | one Bevy material per use (`vfx/materials.rs`, `trees.rs`) | same by construction (not compared one by one) |
| `GetCategories` 0x004F2510 read by `EclipseUmbraScene::AddObject` 0x00467FF0 and `ObjectNodeMesh::CreateMaterialInstance` 0x0055A050 (the draw categories, the class mask) | core `sub::CategoryMask` over the definition's classes, `daolib_sys::Materials::draw_group` | not compared here (the umbra scene is occlusion culling; Bevy culls) |

## Graphics::MaterialObjectManager (see above) and TexManager::TextureManager

Stand-in: Bevy's asset server (one `Image` per path) with the picture read by core's `dds::` (`render/material.rs`, convert); render targets are Bevy `Image`s (`render/`, `ui/`).

| What the ported side expects | Stand-in | |
| --- | --- | --- |
| `GameModeLoading::Leave` 0x006C5A00 calls `FlushPendingLoads` 0x00844F60: when the loading mode ends every picture queued has been loaded | the area load's own threads finish the pictures before the area is built (`world/level.rs`, the picture work is joined where the drawing would have read it); `ui/loadscreen.rs` also waits for pipelines | same: nothing is queued after the load |
| `CreateRenderTarget` 0x00847330 (name, width, height, format, clear, flags) for `PortraitRenderer`, the GUI mask, `GuiMovie`, the effects' targets | Bevy render-target `Image`s in `ui/portrait.rs`, `ui/map.rs`, `frame.rs` | same where compared (portrait: size, format A8R8G8B8 as `Rgba8Unorm`, no multisampling) |
| `TextureManager::Get` 0x008472C0 is the singleton; `FindNameByTexture` 0x008453F0 for `Morph::NodeInfo::ApplyMaterialParams` 0x005696E0 | the appearance code holds the handles | same (not compared past the call) |

## GraphicsStructures::SpeedTreeInstance

Stand-in: `render/trees.rs` (a tree is an entity with its parts; `tree_levels`, `lod_distances`, `lod_size`).

| What the ported side expects | Stand-in | |
| --- | --- | --- |
| `GetKindLod` 0x0052CE80: level and alpha (the stored byte over 255) per kind (1 branches, 2 fronds, 4 and 8 leaves, a slot for the leaf kinds); `DrawInstance` 0x00530C20 and `DrawLeafInstance` 0x0052DE10 draw what it gives, a level past the last is the last, below 0 is not drawn | `part()` in trees.rs, cited at 0x00530C20 and 0x0052DE10 | same |
| `SetVisible` 0x0052CF40 flag 2, set and cleared by `UpdateGroupLods` 0x00536010 (geometry only where the level is 0.001 or more) and `SpeedTreeForest::Cull` 0x00536200 (the trees the cutoff keeps out) | `tree_levels`, `tree_cut_fade` (dims them as `DrawFadedInstances` 0x00534CF0 does) | same |
| `SetPosition`/`SetOrientation`/`SetScale`/`SetTint`/`SetDrawDistance` called by `BuildTreeForests` 0x005CBDE0 in that order, `SetScale` before the physics actor is made (0x005CBFB2 before 0x005CC005) | `trees::spawn` places each tree, `TreeActors` after | same |
| `UpdateYawVector` 0x0052E490: (sin, cos, -sin, 0) of the yaw wrapped to [0, 2 pi) | `trees.rs` places each tree by the heading of 0x005CBF21 | not compared past the call |

## GraphicsStructures::Object

Stand-in: the entity hierarchy, `Name`, transform propagation (`creature/figure.rs`, `world/level.rs`), `AnimationPlayer`, `render/vfx/` for emitters and lights.

| What the ported side expects | Stand-in | |
| --- | --- | --- |
| `FindExportValueByTarget` 0x00547C10 (kinds 0 to 3): `ObjectNodePointLight::SetColor` 0x0053CE10 skips the store when a clip's channel is bound to the colour, `SetRadius` 0x0053D0E0 writes through the bound row | `render/vfx/lights.rs` (cited at both addresses) | same |
| `AddRenderableNode`/`AddEmitterNode`/`AddLightNode` 0x0054D790, 0x0054D7F0, 0x0054D7C0 called by the blueprints' `Instantiate`: the node is on the object | the effect's nodes are entities under the owner's (`render/vfx/start.rs`) | not compared past the call |
| `FindRootNodeByName` 0x005426E0 for `SetFacialAnimationPlayer`, `ResolveTargetNode` 0x00560370 and `SyncAlign::UpdateRecord` 0x007C17C0 | `Name` lookup under the figure | same |
| `AppendEntryNames` 0x0054B600 for `CutscenePlayer::BindObjectToActor` 0x007E30B0 | the cutscene binds by node name | not compared here |

## VfxManager

Stand-in: `render/vfx/start.rs`, `playing.rs`, `remote.rs`; an effect is an entity (`VisualEffect`) under its owner.

| What the ported side expects | Stand-in | |
| --- | --- | --- |
| `Update` 0x0079EE20(dt, forceWhilePaused): every active effect advances; while the game is paused (`ClientAIMaster::UpdateObjectsPaused` 0x0064A100 calls it with dt 0 and force off) only those whose row sets PauseAnimate; `SyncEffectToOwner` when the owner has a model and is not asleep | `advance_effects` with `object_delta`: the game's step is 0 while paused, a PauseAnimate row takes the real clock clamped to 0.1 s | same by the earlier reading of the effect's own Update (cited 0x007EA9CA, 0x005502D0); not re-derived here |
| `Find` 0x0079D780 by effect id, used by `StartHeldEffect`, `PlacePooledVfx`, `StopVfxByKey`, `EndEffect`, `UpdateAim`, `ApplyRemoteMaterial` | a component query by id | same |
| `DuplicateAttachedEffects` 0x0079EF50 / `CollectEffectsOfObject` 0x0079E4C0, both from `GUI::CopyEquipmentToPaperCreature` 0x007B8950: the effects of the equipment whose table row says ShowInPaperDoll (plus row 10 for appearance 0x1C) are started again on the paperdoll figure, their emitters pre-run 2 s and their lights flagged | `core/effects/paperdoll.rs` chooses them, `playing.rs` `presimulate` is the 2 s | same. The ledger note said the copy site was unverified; it is this one |
| `Place` 0x0079EDC0 from the creature, area, projectile and party-picker callers | `spawn_effect` and its anchors | same (compared in the earlier ports; not re-read) |

## Not compared

Functions in these groups whose consumers I did not read, so no claim: `Renderer::CreateRenderer` / `CreateOverlayRenderer` (the window and the overlay, Bevy's App), `FrameBufferFilter::GetTextureParameter`/`SetTextureParameter`/`FindSemantic` (called by `BindTargetToFilter` and the ShadowMaps blur filters: #452 and `frame_draw.rs`'s `SEMANTICS`), `SpeedTreeInstance` flag accessors beyond `SetVisible`, `ISceneInstance::SetCamera`/`EnableSpeedTreeWorld`, `TextureManager::ReloadTextures` (the texture-quality option and the resource reload, `SetTextureQuality` 0x00459060).
