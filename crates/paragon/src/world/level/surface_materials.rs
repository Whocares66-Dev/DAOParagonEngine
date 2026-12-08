//! The materials of a level's surfaces, a shader family each: static, terrain, vista, distortion, sky, clouds,
//! water, lava, and the stand-ins.

use crate::render::frame_space::{linearize_unclamped_if_hdr, vanilla_gamma_enabled};
use crate::render::material::{
    static_mesh::{DaoStatic, DaoStaticParams, STATIC_INSTANCES, StaticInstance},
    vector,
    water::water_sun_uniforms,
};
use crate::render::render_path::{PathMaterials, Vanilla};
use crate::world::level::bevy_space;
use crate::world::level::lights::{ObjectLighting, draw_lamp};
use crate::world::level::loader::Loader;
use crate::world::level::material_object::{MaterialObject, StaticKey};
use bevy::prelude::*;
use paragon_assets::LightmapPart;
use paragon_core::rendering::material_instance::StaticVariant;

/// An area's sun as a material's uniforms: the direction the light travels, in Bevy's space and normalised, and its
/// colour.
pub(super) fn sun_uniforms(sun: Option<(Vec3, Vec3)>) -> Option<(Vec4, Vec4)> {
    sun.map(|(direction, colour)| {
        (
            bevy_space(direction).normalize_or_zero().extend(1.0),
            colour.extend(1.0),
        )
    })
}

/// The area fog, already in the frame's working space, as material uniforms: its colour with the squared intensity in w, and (1 - cap, 1, 0, 0).
pub(super) fn fog_uniforms(fog: Option<(Vec3, f32, f32)>) -> Option<(Vec4, Vec4)> {
    fog.map(|(colour, intensity, cap)| {
        (
            colour.extend(intensity * intensity),
            Vec4::new(1.0 - cap, 1.0, 0.0, 0.0),
        )
    })
}

impl Loader<'_> {
    /// The lightmap of a room model's mesh node (core's `choose_lightmap`). `told`: the node was told the model's
    /// texture variant ([`variant_told`]); one not told keeps the empty variant its instantiation bound (0x0057D23E).
    pub(super) fn room_lightmap(
        &mut self,
        placed: &paragon_assets::Placed,
        mesh: &paragon_assets::MeshRef,
        told: bool,
    ) -> Option<LightmapPart> {
        use paragon_core::rendering::material_instance::node::{
            DEFAULT_LIGHTMAP_OFFSET_SCALE, Lightmap, choose_lightmap,
        };

        let lower = mesh.material.to_ascii_lowercase();
        let key = lower.strip_suffix(".mao").unwrap_or(&lower).to_owned();
        let object = self.object(&key);
        let requests = object.as_ref().map_or(&[][..], |o| o.texture_requests.as_slice());
        let instance_id = if told { placed.instance_id.as_str() } else { "" };
        let records = placed.parts.iter().map(|p| p.part.as_str());
        match choose_lightmap(records, instance_id, &mesh.part, requests)? {
            Lightmap::Record(i) => placed.parts.get(i).cloned(),
            Lightmap::Variant(atlas) => Some(LightmapPart {
                part: mesh.part.clone(),
                atlas,
                offset_scale: DEFAULT_LIGHTMAP_OFFSET_SCALE,
            }),
        }
    }

    /// A mesh node's material.
    pub(super) fn materials(
        &mut self,
        name: &str,
        part: Option<&LightmapPart>,
        lighting: &ObjectLighting,
    ) -> PathMaterials {
        let _phase = paragon_assets::profile::phase("materials");
        let lower = name.to_ascii_lowercase();
        let key = lower.strip_suffix(".mao").unwrap_or(&lower).to_owned();
        let object = self.object(&key);
        let mut instance = None;
        let vanilla = match &object {
            // Not spawned at the mesh sites (`Loader::is_drawn`); a character part is given this stand-in.
            Some(object) if !object.drawn => {
                return PathMaterials {
                    vanilla: Vanilla::Standard(self.nothing_material()),
                    instance: None,
                };
            }
            Some(object) if object.static_variant().is_some() => {
                let (handle, slot) = self.static_material(&key, object, part, lighting);
                instance = Some(slot);
                Vanilla::Static(handle)
            }
            Some(object)
                if paragon_core::rendering::material_instance::character_variant(&object.pixel_shader).is_some() =>
            {
                Vanilla::Character(self.character_material(object, lighting))
            }
            Some(object) if matches!(object.pixel_shader.as_str(), "eye0.psh" | "eyelash0.psh") => {
                Vanilla::Character(self.eye_material(object, &[], None, lighting))
            }
            Some(object)
                if paragon_core::rendering::material_instance::TerrainModel::of(&object.pixel_shader).is_some() =>
            {
                Vanilla::Terrain(self.terrain_material(&key, object, part, lighting))
            }
            Some(object) if object.pixel_shader == "sky.psh" => Vanilla::Sky(self.sky_material(&key, object)),
            Some(object) if matches!(object.pixel_shader.as_str(), "water0.psh" | "water0nospec.psh") => {
                Vanilla::Water(self.water_material(&key, object, lighting))
            }
            Some(object) if object.pixel_shader == "waterflowing0.psh" => {
                Vanilla::FlowingWater(self.flowing_water_material(&key, object, lighting))
            }
            Some(object) if object.pixel_shader == "lava0.psh" => Vanilla::Lava(self.lava_material(&key, object)),
            Some(object) if object.pixel_shader == "clouds.psh" => Vanilla::Clouds(self.clouds_material(&key, object)),
            Some(object)
                if object.pixel_shader == "distortiongeom.psh" && object.vertex_shader == "distortiongeom.vsh" =>
            {
                Vanilla::Distortion(self.distortion_material(&key, object))
            }
            Some(object) if object.pixel_shader == "vista3.psh" => {
                Vanilla::Vista(self.vista_material(&key, object, part))
            }
            // FadeClouds (Clouds.mat's other semantic, which tilts the layer in its vertex shader)
            // is not ported: not drawn.
            Some(object) if object.definition == "clouds.mat" => Vanilla::Standard(self.nothing_material()),
            _ => Vanilla::Standard(self.standard_material(&key, object.as_deref())),
        };
        PathMaterials { vanilla, instance }
    }

    fn static_material(
        &mut self,
        key: &str,
        object: &MaterialObject,
        part: Option<&LightmapPart>,
        lighting: &ObjectLighting,
    ) -> (Handle<DaoStatic>, u32) {
        let _phase = paragon_assets::profile::phase("static_material");
        let (atlas, place) = match part {
            Some(part) => (part.atlas.to_ascii_lowercase(), part.offset_scale),
            None => (String::new(), [0.0, 0.0, 1.0, 1.0]),
        };
        // g_vLightParams[4] is the area's ambient only for an object flagged 0x10000 (`ObjectLighting::owner_prop`:
        // some mesh of its model uses prop.mat), whatever the mesh's own shader; 0 on every other Static1 draw of the
        // unmodified game (elgara-agent's tower and Redcliffe captures: a level's meshes carry no such flag), their
        // lightmap and the lamps being all their light. Eluvian's frame_capture of Redcliffe's castle gate
        // (plc_portcullis_01, prop.mat): g_vLightParams[4] = (0.16, 0.2, 0.16), the level's commonest ambient.
        let ambient = if lighting.owner_prop {
            lighting.ambient
        } else {
            Vec3::ZERO
        };
        // What the part has of its own (`StaticInstance`): its lightmap's place, its lamps (the shader works in Bevy's
        // space: the game's (x, y, z) is (x, z, -y)) and its probe's irradiance.
        let mut row = StaticInstance {
            lightmap_offset_scale: Vec4::from_array(place),
            ..default()
        };
        if let Some(probe) = lighting.probe.map(|i| &self.probes[i]) {
            for (rows, v) in row.irradiance.iter_mut().zip(probe.irradiance.as_chunks::<4>().0) {
                *rows = Vec4::from_array(*v);
            }
        }
        let tag = if let Some(first) = self.first_scene_light {
            self.instances.add_indexed(
                row,
                lighting.lamps.iter().map(|&i| {
                    first
                        .checked_add(u32::try_from(i).expect("scene light index fits u32"))
                        .expect("scene light index fits u32")
                }),
            )
        } else {
            let lights: Vec<_> = lighting.lamps.iter().map(|&i| draw_lamp(&self.lamps[i])).collect();
            self.instances.add(row, &lights, self.scene_lights)
        };
        let cache_key = StaticKey {
            object: key.to_owned(),
            atlas: atlas.clone(),
            ambient: ambient.to_array().map(f32::to_bits),
            cube: lighting
                .probe
                .map_or_default(|i| self.probes[i].cube.to_ascii_lowercase()),
        };
        if let Some(found) = self.cache.statics.get(&cache_key) {
            return (found.clone(), tag);
        }
        let defaults = self.defaults;
        let mut texture = |slot: &str, fallback: &Handle<Image>| {
            object
                .texture(slot)
                .and_then(|name| self.object_image(object, slot, name))
                .unwrap_or_else(|| object.default_texture(slot, defaults).unwrap_or(fallback).clone())
        };
        let decal = texture("mml_tdiffuse", &defaults.missing);
        let normal_map = texture("mml_tnormalmap", &defaults.flat_normal);
        let specular_mask = texture("mml_tspecularmask", &defaults.specular_mask);
        let emissive_mask = texture("mml_temissivemask", &defaults.black);
        // static.mat's default for smpReliefMap is Default_Gray50.
        let relief_map = texture("mml_treliefmap", &defaults.gray50);
        // A lightmap file in no archive binds default_missing (TextureManager::Load 0x00845D80 retries and caches it
        // under the missing name); an empty one is a node with no lightmap, the material's default (black). The atlas
        // is the object's mml_tLightmap, under its pass's smpLightmap (CLAMP in DAMshOpqe1S.sta and its kin).
        let lightmap = if atlas.is_empty() {
            None
        } else {
            self.object_image(object, "mml_tlightmap", &atlas)
        }
        .unwrap_or_else(|| self.defaults.black.clone());

        let variant = object.static_variant().unwrap_or(StaticVariant::Opaque);
        let mut params = DaoStaticParams {
            ambient: linearize_unclamped_if_hdr(ambient).extend(1.0),
            ..default()
        };
        let parameter = |name: &str| object.parameters.get(name).map(String::as_str);
        if let Some(tint) = parameter("mml_vtintcolor").and_then(vector) {
            params.tint = linearize_unclamped_if_hdr(tint.truncate()).extend(tint.w);
        }
        if let Some(falloff) = parameter("mml_vfalloffparams").and_then(vector) {
            params.falloff = falloff;
        }
        if let Some(opacity) = parameter("mml_fopacitymultiplier").and_then(|v| v.trim().parse().ok()) {
            params.misc.x = opacity;
        }
        if let Some(reflection) = parameter("mml_fspecularreflectionmult").and_then(|v| v.trim().parse().ok()) {
            params.misc.y = reflection;
        }
        params.variant.x = variant as u8 as f32;
        params.variant.z = object.static_shader().map_or(0, |s| s.model as u8) as f32;
        params.alpha_test = crate::render::state::AlphaTest::uniform(object.draw.alpha_test);
        // mml_fReliefAspect, static.mat's default 1.
        params.variant.y = parameter("mml_freliefaspect")
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(1.0);
        if let Some((direction, colour)) = sun_uniforms(self.look.sun) {
            (params.sun_direction, params.sun_color) = (direction, colour);
        }
        if let Some((colour, fog)) = fog_uniforms(self.look.fog) {
            (params.fog_colour, params.fog) = (colour, fog);
        }
        let reflection = self.probe_cube(lighting);
        let handle = self.statics.add(DaoStatic {
            params,
            instances: STATIC_INSTANCES,
            decal,
            lightmap,
            normal_map,
            specular_mask,
            emissive_mask,
            reflection,
            relief_map,
            state: object.draw,
        });
        self.cache.statics.insert(cache_key, handle.clone());
        (handle, tag)
    }

    /// A terrain tile's ground (Terrain1, `shaders/dao_terrain.wesl`): the level's palette and
    /// normal palette, the tile's masks and lightmap, the palette's layout and the layers' tiling
    /// from the object, the area's sun and fog.
    fn terrain_material(
        &mut self,
        key: &str,
        object: &MaterialObject,
        part: Option<&LightmapPart>,
        lighting: &ObjectLighting,
    ) -> Handle<crate::render::material::terrain::DaoTerrain> {
        let (atlas, place) = match part {
            Some(part) => (part.atlas.to_ascii_lowercase(), part.offset_scale),
            None => (String::new(), [0.0, 0.0, 1.0, 1.0]),
        };
        let cache_key = format!("{key}|{atlas}|{place:?}|{:?}", lighting.probe);
        if let Some(found) = self.cache.terrains.get(&cache_key) {
            return found.clone();
        }
        let defaults = self.defaults;
        // Each under its pass's sampler (DATerrain.sta: the normal palette, the three masks and the lightmap CLAMP).
        let mut texture = |slot: &str, fallback: &Handle<Image>| {
            object
                .texture(slot)
                .and_then(|name| self.object_image(object, slot, name))
                .unwrap_or_else(|| object.default_texture(slot, defaults).unwrap_or(fallback).clone())
        };
        // Terrain.mat's smpPalette is Default_Missing; its three masks name no default (inferred: black).
        let palette = texture("palette", &defaults.missing);
        let normal_palette = texture("normal", &defaults.flat_normal);
        let mask_v = texture("maskv", &defaults.black);
        let mask_a = texture("maska", &defaults.black);
        let mask_a2 = texture("maska2", &defaults.black);
        // A lightmap file in no archive binds default_missing (TextureManager::Load 0x00845D80); the atlas is the
        // object's mml_tLightmap.
        let lightmap = if atlas.is_empty() {
            None
        } else {
            self.object_image(object, "mml_tlightmap", &atlas)
        }
        // Terrain.mat's HighLod smpLightmap default is Default_White.
        .unwrap_or_else(|| self.defaults.white.clone());
        let parameter = |name: &str| object.parameters.get(name).map(String::as_str);
        let numbers = |name: &str| -> Vec<f32> {
            parameter(name).map_or_default(|v| v.split_whitespace().filter_map(|n| n.parse().ok()).collect())
        };
        let four = |v: &[f32], from: usize| {
            Vec4::new(
                v.get(from).copied().unwrap_or(0.0),
                v.get(from + 1).copied().unwrap_or(0.0),
                v.get(from + 2).copied().unwrap_or(0.0),
                v.get(from + 3).copied().unwrap_or(0.0),
            )
        };
        let scales = numbers("mml_muvscalevalues");
        let tint_add = four(&numbers("mml_vtintaddvalue"), 0);
        let mut params = crate::render::material::terrain::DaoTerrainParams {
            lightmap_offset_scale: Vec4::from_array(place),
            // No ambient light: the ambient (g_vLightParams[4], Terrain1.vsh's c4 added to mml_vTintAddValue) is chosen
            // only for an object whose owner's flags hold 0x10000 (ChooseLightsOf 0x004654E0 passes it to
            // ChooseForLevel 0x00464310, which chooses the ambient group only then), and every terrain draw of the
            // unmodified game has it 0 (the Fade's, frame_capture 2026-10-23, #206: the room layouts' (0.24, 0.29,
            // 0.18) on its props alone).
            ambient: linearize_unclamped_if_hdr(tint_add.truncate()).extend(1.0),
            // Terrain2.vsh's v1 is c4 + mml_vTintAddValue, added after the lightmap (c4 is 0, below).
            specular: {
                let colours = numbers("mml_vspecularcolor");
                std::array::from_fn(|i| {
                    let colour = four(&colours, i * 4);
                    linearize_unclamped_if_hdr(colour.truncate()).extend(colour.w)
                })
            },
            model: Vec4::new(
                paragon_core::rendering::material_instance::TerrainModel::of(&object.pixel_shader)
                    .map_or(0.0, |m| m as u32 as f32),
                0.0,
                0.0,
                0.0,
            ),
            palette_dimensions: four(&numbers("mml_vpalette_dimensions"), 0),
            palette_parameters: four(&numbers("mml_vpalette_parameters"), 0),
            uv_scale: [four(&scales, 0), four(&scales, 4)],
            ..default()
        };
        if let Some((direction, colour)) = sun_uniforms(self.look.sun) {
            (params.sun_direction, params.sun_color) = (direction, colour);
        }
        if let Some((colour, fog)) = fog_uniforms(self.look.fog) {
            (params.fog_colour, params.fog) = (colour, fog);
        }
        let reflection = self.probe_cube(lighting);
        let handle = self.terrains.add(crate::render::material::terrain::DaoTerrain {
            params,
            palette,
            lightmap,
            mask_v,
            mask_a,
            mask_a2,
            normal_palette,
            reflection,
            state: object.draw,
        });
        self.cache.terrains.insert(cache_key, handle.clone());
        handle
    }

    /// The distant scenery (Vista3.psh, `shaders/dao_vista.wesl`): the object's diffuse picture and the part's
    /// lightmap, the area's sun and fog, Vista3.vsh's ambient from the object's tint.
    fn vista_material(
        &mut self,
        key: &str,
        object: &MaterialObject,
        part: Option<&LightmapPart>,
    ) -> Handle<crate::render::material::terrain::DaoVista> {
        let atlas = part.map_or(String::new(), |part| part.atlas.to_ascii_lowercase());
        let cache_key = format!("{key}|{atlas}");
        if let Some(found) = self.cache.vistas.get(&cache_key) {
            return found.clone();
        }
        let missing = self.defaults.missing.clone();
        // Vista.mat's sampler for it is smpLowLodDiffuse, the parameter mml_tDiffuse (Default_Missing), as its
        // mml_tLightmap's default is.
        let diffuse = ["mml_tdiffuse", "lowlodmap"]
            .into_iter()
            .find_map(|slot| Some((slot, object.texture(slot)?)))
            .and_then(|(slot, name)| self.object_image(object, slot, name))
            .unwrap_or_else(|| missing.clone());
        // Vista3.vsh passes the UV unchanged to both maps and reads no mml_vLightmapOffsetAndScale: the lightmap is the
        // object's own whole texture (mml_tLightmap, `lm<level>_v_0`, as lgt603d_v_0.mao names it, read 2026-10-23);
        // the part's atlas only where an object names none. Either is the parameter mml_tLightmap, under its sampler.
        let lightmap = if let Some(name) = object.texture("mml_tlightmap") {
            self.object_image(object, "mml_tlightmap", name)
        } else if atlas.is_empty() {
            None
        } else {
            self.image_or_none(&atlas, !vanilla_gamma_enabled(), object.sampler("mml_tlightmap"))
        }
        .unwrap_or(missing);
        let parameter = |name: &str| object.parameters.get(name).map(String::as_str);
        let tint_add = parameter("mml_vtintaddvalue").and_then(vector).unwrap_or(Vec4::ZERO);
        let mut params = crate::render::material::terrain::DaoVistaParams {
            // g_vLightParams[4] is 0 as on every Static1 and Terrain1 draw: the ambient group is chosen only for an
            // object whose owner's flags hold 0x10000 (`ChooseLightsOf` 0x004654E0, the test at 0x00465533), which
            // `CreateMaterialInstance` sets for the prop category alone, and a vista's category sets 0x800 (Vista.mat:
            // RenderClass "Opaque, Vista"); not captured for a vista.
            ambient: linearize_unclamped_if_hdr(tint_add.truncate()).extend(1.0),
            opacity: Vec4::new(
                parameter("mml_fopacitymultiplier")
                    .and_then(|v| v.trim().parse().ok())
                    .unwrap_or(1.0),
                0.0,
                0.0,
                0.0,
            ),
            ..default()
        };
        if let Some((direction, colour)) = sun_uniforms(self.look.sun) {
            (params.sun_direction, params.sun_color) = (direction, colour);
        }
        if let Some((colour, fog)) = fog_uniforms(self.look.fog) {
            (params.fog_colour, params.fog) = (colour, fog);
        }
        let handle = self.vistas.add(crate::render::material::terrain::DaoVista {
            params,
            diffuse,
            lightmap,
            state: object.draw,
        });
        self.cache.vistas.insert(cache_key, handle.clone());
        handle
    }

    /// A distortion surface (DADistortionMask.mat's Default semantic: DistortionGeom.vsh with DistortionGeom.psh,
    /// `shaders/dao_distortion.wesl` with `geometry` set): the surface draws the frame behind it offset by its normal
    /// map. Its parameters over DistortionParams' defaults (magnitude 5, invert 1, fade 50, fade multiplier 0).
    pub(super) fn distortion_material(
        &mut self,
        key: &str,
        object: &MaterialObject,
    ) -> Handle<crate::render::material::distortion::DaoDistortion> {
        if let Some(found) = self.cache.distortions.get(key) {
            return found.clone();
        }
        let number = |name: &str, default: f32| {
            object
                .parameters
                .get(name)
                .and_then(|v| v.trim().trim_end_matches(['f', 'F']).parse::<f32>().ok())
                .unwrap_or(default)
        };
        let missing = self.defaults.missing.clone();
        let normal = object
            .texture("mml_tdistortion")
            .and_then(|name| self.object_image(object, "mml_tdistortion", name))
            .unwrap_or(missing);
        let modifiers = object
            .texture("mml_tdistortionmodifiers")
            .and_then(|name| self.object_image(object, "mml_tdistortionmodifiers", name))
            .unwrap_or_else(|| self.defaults.white.clone());
        let handle = self
            .distortions
            .add(crate::render::material::distortion::DaoDistortion {
                params: crate::render::material::distortion::DaoDistortionParams {
                    params: Vec4::new(
                        number("mml_fdistortion_magnitude", 5.0),
                        number("mml_fdistortion_invert", 1.0),
                        number("mml_fdistortion_fade_distance", 50.0).max(1e-3),
                        number("mml_fdistortion_fade_multiplier", 0.0),
                    ),
                    contact_sheet: Vec4::ZERO,
                },
                distortion: normal,
                modifiers,
                geometry: true,
            });
        self.cache.distortions.insert(key.to_owned(), handle.clone());
        handle
    }

    /// A sky dome's sky (Sky.psh, `shaders/dao_sky.wesl`): the area's sky constants and the
    /// object's celestial disc.
    fn sky_material(&mut self, key: &str, object: &MaterialObject) -> Handle<crate::render::material::sky::DaoSky> {
        if let Some(found) = self.cache.skies.get(key) {
            return found.clone();
        }
        // Sky.sta: smpCelestialBody is TEXADD_BORDER, border colour 0 (transparent black), so nothing of the disc lies
        // past its picture (main.rs asks the device for wgpu's border addressing).
        let disc = object
            .texture("celestialbody")
            .and_then(|name| self.object_image(object, "celestialbody", name))
            // Sky.mat's CelestialBody default is DefaultMoon (defaultmoon.dds, textures.erf).
            .or_else(|| self.object_image(object, "celestialbody", "defaultmoon"))
            .unwrap_or_else(|| self.defaults.black.clone());
        let params = self.look.sky.unwrap_or_default();
        let handle = self.skies.add(crate::render::material::sky::DaoSky {
            params,
            disc,
            state: object.draw,
        });
        self.cache.skies.insert(key.to_owned(), handle.clone());
        handle
    }

    /// A sky dome's clouds (Clouds.psh, `shaders/dao_clouds.wesl`): the area's clouds and sky, the
    /// object's three textures and opacity.
    fn clouds_material(
        &mut self,
        key: &str,
        object: &MaterialObject,
    ) -> Handle<crate::render::material::sky::DaoClouds> {
        if let Some(found) = self.cache.clouds.get(key) {
            return found.clone();
        }
        let texture = |slot: &str, this: &mut Self| {
            object
                .texture(slot)
                .and_then(|name| this.object_image(object, slot, name))
                .unwrap_or_else(|| this.defaults.black.clone())
        };
        let texture_a = texture("skytexturea", self);
        let texture_b = texture("skytextureb", self);
        let perlin = texture("perlinnoise", self);
        let opacity = object
            .parameters
            .get("mml_fopacitymultiplier")
            .and_then(|v| v.split_whitespace().next()?.parse().ok())
            .unwrap_or(1.0);
        let mut params = self.look.clouds.unwrap_or_default();
        params.opacity.x = opacity;
        let order = self.order(object);
        let state = object.draw;
        let handle = self.clouds.add(crate::render::material::sky::DaoClouds {
            params,
            texture_a,
            texture_b,
            perlin,
            order,
            state,
        });
        self.cache.clouds.insert(key.to_owned(), handle.clone());
        handle
    }

    /// A water plane (Water0.psh and Water0NoSpec.psh, `shaders/dao_water.wesl`): the object's
    /// water parameters, the area's sun, fog and sky, the nearest probe's cube. No ambient light,
    /// here or for flowing water: their shaders' constant tables stop at g_vLightParams[3] (Water0.vsh
    /// c16-c18, Water0.psh and WaterFlowing0.psh c0-c3, only c2 and c3 read), and the game's draws set
    /// no more (frame captures at Redcliffe's lake and waterfall, 2026-10-23, #25); the colour at the
    /// same camera matches the game's to the level over the lake.
    fn water_material(
        &mut self,
        key: &str,
        object: &MaterialObject,
        lighting: &ObjectLighting,
    ) -> Handle<crate::render::material::water::DaoWater> {
        let cache_key = format!("{key}/{:?}", lighting.probe);
        if let Some(found) = self.cache.waters.get(&cache_key) {
            return found.clone();
        }
        let array = |name: &str, count: usize| -> Vec<Vec4> {
            let numbers: Vec<f32> = object
                .parameters
                .get(name)
                .map_or_default(|v| v.split_whitespace().filter_map(|s| s.parse().ok()).collect());
            (0..count)
                .map(|i| {
                    let at = |j: usize| numbers.get(i * 4 + j).copied().unwrap_or(0.0);
                    Vec4::new(at(0), at(1), at(2), at(3))
                })
                .collect()
        };
        let vsh = array("mat_vvshwaterparams", 3);
        let psh = array("mat_vpshwaterparams", 2);
        let sky = self.look.water_sky.params;
        let mut params = crate::render::material::water::DaoWaterParams {
            sky: [sky[0], sky[1], sky[2], sky[3]],
            vsh: [vsh[0], vsh[1], vsh[2]],
            psh: [psh[0], psh[1]],
            vertex_colour: Vec4::new(0.0, 0.0, 0.0, 1.0),
            variant: Vec4::new(f32::from(object.pixel_shader == "water0.psh"), 0.0, 0.0, 0.0),
            // mml_vWaterFogParams, the area's (area_look): none where the level has no fog.
            water_fog: Vec4::new(0.0, 1.0, 0.0, 0.0),
            ..default()
        };
        if let Some(sun) = self.look.sun {
            (params.sun_direction, params.sun_color) = water_sun_uniforms(sun);
        }
        if let Some((colour, _, _)) = self.look.fog {
            params.fog_colour = colour.extend(1.0);
            params.water_fog = self.look.water_fog;
        }
        let normal_map = object
            .texture("mat_tnormalmap")
            .and_then(|name| self.object_image(object, "mat_tnormalmap", name))
            .unwrap_or_else(|| self.defaults.flat_normal.clone());
        let reflection = self.probe_cube(lighting);
        let order = self.order(object);
        let state = object.draw;
        let handle = self.waters.add(crate::render::material::water::DaoWater {
            params,
            normal_map,
            reflection,
            order,
            state,
        });
        self.cache.waters.insert(cache_key, handle.clone());
        handle
    }

    /// Flowing water (WaterFlowing0.psh, `shaders/dao_flowing_water.wesl`): the object's water
    /// parameters (mat_*, and the mml_* the object carries), the area's sun and fog, the nearest
    /// probe's cube.
    fn flowing_water_material(
        &mut self,
        key: &str,
        object: &MaterialObject,
        lighting: &ObjectLighting,
    ) -> Handle<crate::render::material::water::DaoFlowingWater> {
        let cache_key = format!("{key}/{:?}", lighting.probe);
        if let Some(found) = self.cache.flows.get(&cache_key) {
            return found.clone();
        }
        let vsh = Self::vectors(object, "mat_vvshwaterparams", 3);
        let psh = Self::vectors(object, "mat_vpshwaterparams", 2);
        let diffuse = Self::vectors(object, "mml_vvshwaterdiffuseparams", 2);
        let mask = Self::vectors(object, "mml_vvshwateralphamaskparams", 1);
        let mut params = crate::render::material::water::DaoFlowingWaterParams {
            vsh: [vsh[0], vsh[1], vsh[2]],
            psh: [psh[0], psh[1]],
            diffuse: [diffuse[0], diffuse[1]],
            mask: mask[0],
            vertex_colour: Vec4::new(0.0, 0.0, 0.0, 1.0),
            water_fog: Vec4::new(0.0, 1.0, 0.0, 0.0),
            ..default()
        };
        if let Some(sun) = self.look.sun {
            (params.sun_direction, params.sun_color) = water_sun_uniforms(sun);
        }
        if let Some((colour, _, _)) = self.look.fog {
            params.fog_colour = colour.extend(1.0);
            params.water_fog = self.look.water_fog;
        }
        let normal_map = object
            .texture("mat_tnormalmap")
            .and_then(|name| self.object_image(object, "mat_tnormalmap", name))
            .unwrap_or_else(|| self.defaults.flat_normal.clone());
        let decal = object
            .texture("mml_tdecal")
            .and_then(|name| self.object_image(object, "mml_tdecal", name))
            .unwrap_or_else(|| self.defaults.missing.clone());
        // Water.mat's mml_tWaterMask default is Default_White.
        let water_mask = object
            .texture("mml_twatermask")
            .and_then(|name| self.object_image(object, "mml_twatermask", name))
            .unwrap_or_else(|| self.defaults.white.clone());
        let reflection = self.probe_cube(lighting);
        let order = self.order(object);
        let handle = self.flows.add(crate::render::material::water::DaoFlowingWater {
            params,
            normal_map,
            reflection,
            decal,
            water_mask,
            order,
            state: object.draw,
        });
        self.cache.flows.insert(cache_key, handle.clone());
        handle
    }

    /// Lava (Lava0.psh, `shaders/dao_lava.wesl`): the object's mml_* parameters and its two textures.
    fn lava_material(&mut self, key: &str, object: &MaterialObject) -> Handle<crate::render::material::water::DaoLava> {
        if let Some(found) = self.cache.lavas.get(key) {
            return found.clone();
        }
        let number = |name: &str, or: f32| -> f32 {
            object
                .parameters
                .get(name)
                .and_then(|v| v.split_whitespace().next()?.parse().ok())
                .unwrap_or(or)
        };
        let tint = Self::vectors(object, "mml_vlavatint", 1)[0];
        let params = crate::render::material::water::DaoLavaParams {
            tint: linearize_unclamped_if_hdr(tint.truncate()).extend(tint.w),
            lava: Vec4::new(
                number("mml_flavabrightness", 1.0),
                number("mml_flavacontrast", 1.0),
                0.0,
                0.0,
            ),
            scroll: Self::vectors(object, "mml_vuvscrollspeed", 1)[0],
            mask_scroll: Self::vectors(object, "mml_vmaskuvscrollspeed", 1)[0],
            vertex_colour: Vec4::new(0.0, 0.0, 0.0, 1.0),
        };
        let decal = object
            .texture("mml_tdiffuse")
            .and_then(|name| self.object_image(object, "mml_tdiffuse", name))
            .unwrap_or_else(|| self.defaults.missing.clone());
        let noise = object
            .texture("mml_tnoise")
            .and_then(|name| self.object_image(object, "mml_tnoise", name))
            .unwrap_or_else(|| self.defaults.missing.clone());
        let handle = self.lavas.add(crate::render::material::water::DaoLava {
            params,
            decal,
            noise,
            state: object.draw,
        });
        self.cache.lavas.insert(key.to_owned(), handle.clone());
        handle
    }

    /// A material that draws nothing, for a family left out (the clouds).
    fn nothing_material(&mut self) -> Handle<StandardMaterial> {
        if let Some(found) = self.cache.standard.get("|nothing") {
            return found.clone();
        }
        let handle = self.standard.add(StandardMaterial {
            base_color: Color::NONE,
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            ..default()
        });
        self.cache.standard.insert("|nothing".to_owned(), handle.clone());
        handle
    }

    /// A stand-in for a family not yet ported: Bevy's StandardMaterial with the diffuse texture,
    /// alpha tested where the definition's name says so. A terrain tile's ground (Terrain.mat,
    /// painted from a palette by masks in the game's shader, not ported yet) has no diffuse: its
    /// picture from far off (LowLodMap) stands in, its colours right and its detail blurred.
    fn standard_material(&mut self, key: &str, object: Option<&MaterialObject>) -> Handle<StandardMaterial> {
        if let Some(found) = self.cache.standard.get(key) {
            return found.clone();
        }
        // The vanilla camera holds the game's gamma values (frame_space.rs), which Bevy's lighting would
        // write as linear ones: unlit, over the texture as stored, it shows the picture as it is.
        let mut material = StandardMaterial {
            unlit: true,
            double_sided: true,
            cull_mode: None,
            ..default()
        };
        match object {
            Some(object) => {
                if object.is_cut_out() {
                    material.alpha_mode = AlphaMode::Mask(0.5);
                }
                let diffuse = ["mml_tdiffuse", "lowlodmap"]
                    .into_iter()
                    .find_map(|slot| Some((slot, object.texture(slot)?)));
                if let Some((slot, diffuse)) = diffuse {
                    material.base_color_texture = self.object_image(object, slot, diffuse);
                }
            }
            None => material.base_color = Color::linear_rgb(1.0, 0.0, 1.0),
        }
        let handle = self.standard.add(material);
        self.cache.standard.insert(key.to_owned(), handle.clone());
        handle
    }
}
