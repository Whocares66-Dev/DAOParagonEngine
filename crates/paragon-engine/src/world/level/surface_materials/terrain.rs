use super::{parameter_vectors, sun_uniforms};
use crate::render::frame_space::srgb_to_linear_rgb;
use crate::render::material::vector;
use crate::world::level::lights::ObjectLighting;
use crate::world::level::loader::Loader;
use crate::world::level::material_object::MaterialObject;
use bevy::prelude::*;
use paragon_assets::LightmapPart;

impl Loader<'_> {
    /// A terrain tile's ground (Terrain1, `shaders/dao_terrain.wesl`): the level's palette and
    /// normal palette, the tile's masks and lightmap, the palette's layout and the layers' tiling
    /// from the object, the area's sun and fog.
    pub(super) fn terrain_material(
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
        // Keep distinct handles even on LowLod. A detail change can rebind each to Terrain2.vsh.
        let lamp = lighting
            .lamps
            .first()
            .copied()
            .map(|index| (self.first_scene_light, index));
        let cache_key = format!("{key}|{atlas}|{place:?}|{:?}|{lamp:?}", lighting.probe);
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
        let [tint_add] = parameter_vectors(object, "mml_vtintaddvalue");
        let [palette_dimensions] = parameter_vectors(object, "mml_vpalette_dimensions");
        let [palette_parameters] = parameter_vectors(object, "mml_vpalette_parameters");
        let mut params = crate::render::material::terrain::DaoTerrainParams {
            lightmap_offset_scale: Vec4::from_array(place),
            // No ambient light: the ambient (g_vLightParams[4], Terrain1.vsh's c4 added to mml_vTintAddValue) is chosen
            // only for an object whose owner's flags hold 0x10000 (ChooseLightsOf 0x004654E0 passes it to
            // ChooseForLevel 0x00464310, which chooses the ambient group only then), and every terrain draw of the
            // unmodified game has it 0 (the Fade's, frame_capture 2026-10-23, #206: the room layouts' (0.24, 0.29,
            // 0.18) on its props alone).
            ambient: srgb_to_linear_rgb(tint_add.truncate()).extend(1.0),
            // Terrain2.vsh's v1 is c4 + mml_vTintAddValue, added after the lightmap (c4 is 0, below).
            // Keep `mml_vSpecularColor` in sanitized authored space (blended and applied before
            // `srgb_to_linear_extended` in `dao_terrain.wesl`, matching DX9 Terrain1.psh).
            specular: parameter_vectors(object, "mml_vspecularcolor")
                .map(crate::render::frame_space::sanitize_authored_rgba),
            model: Vec4::new(
                paragon_core::rendering::material_instance::TerrainModel::of(&object.pixel_shader)
                    .map_or(0.0, |m| m as u32 as f32),
                0.0,
                0.0,
                0.0,
            ),
            palette_dimensions,
            palette_parameters,
            uv_scale: parameter_vectors(object, "mml_muvscalevalues"),
            ..default()
        };
        if let Some((direction, colour)) = sun_uniforms(self.look.sun) {
            (params.sun_direction, params.sun_color) = (direction, colour);
        }
        if let Some((first, index)) = lamp {
            // Share the room's row, including its live flicker updates.
            let row = match first {
                Some(first) => first + u32::try_from(index).expect("scene light index fits u32"),
                None => self
                    .scene_lights
                    .append(std::iter::once(super::super::lights::draw_lamp(&self.lamps[index]))),
            };
            params.static_lamp = row + 1;
        }
        // The level's fog, whatever it is now: a script or a cutscene changes the scene's row, not the material.
        params.fog_scene = crate::render::material::scene_fog::FogScene::Level.uniform();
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
    pub(super) fn vista_material(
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
            self.image_or_none(&atlas, true, object.sampler("mml_tlightmap"))
        }
        .unwrap_or(missing);
        let parameter = |name: &str| object.parameters.get(name).map(String::as_str);
        let tint_add = parameter("mml_vtintaddvalue").and_then(vector).unwrap_or(Vec4::ZERO);
        let mut params = crate::render::material::terrain::DaoVistaParams {
            // g_vLightParams[4] is 0 as on every Static1 and Terrain1 draw: the ambient group is chosen only for an
            // object whose owner's flags hold 0x10000 (`ChooseLightsOf` 0x004654E0, the test at 0x00465533), which
            // `CreateMaterialInstance` sets for the prop category alone, and a vista's category sets 0x800 (Vista.mat:
            // RenderClass "Opaque, Vista"); not captured for a vista.
            ambient: srgb_to_linear_rgb(tint_add.truncate()).extend(1.0),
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
        // The level's fog, whatever it is now: a script or a cutscene changes the scene's row, not the material.
        params.fog_scene = crate::render::material::scene_fog::FogScene::Level.uniform();
        let handle = self.vistas.add(crate::render::material::terrain::DaoVista {
            params,
            diffuse,
            lightmap,
            state: object.draw,
        });
        self.cache.vistas.insert(cache_key, handle.clone());
        handle
    }
}
