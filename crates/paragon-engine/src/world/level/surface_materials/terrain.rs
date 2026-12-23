use super::{PbrSlots, parameter_vectors, sun_uniforms};
use crate::render::frame_space::sanitize_authored_rgb;
use crate::render::material::vector;
use crate::world::level::lights::ObjectLighting;
use crate::world::level::loader::Loader;
use crate::world::level::material_object::MaterialObject;
use bevy::prelude::*;
use paragon_assets::LightmapPart;
use paragon_core::rendering::material_instance::TerrainModel;

impl Loader<'_> {
    /// A terrain tile's ground (Terrain1, `shaders/dao_terrain.wesl`): the level's palette and
    /// normal palette, the tile's masks and lightmap, the palette's layout and the layers' tiling
    /// from the object, the area's sun and fog. The player's authored maps of the palette, where Terrain1 draws it,
    /// take the stock ones' bindings. The game's own height palette (mml_tReliefMapPalette, mml_mReliefScale) is not
    /// read: Terrain1.psh does not either, and most levels' are blank.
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
        let mut palette = texture("palette", &defaults.missing);
        let mut normal_palette = texture("normal", &defaults.flat_normal);
        let mask_v = texture("maskv", &defaults.black);
        let mask_a = texture("maska", &defaults.black);
        let mask_a2 = texture("maska2", &defaults.black);
        let model = TerrainModel::of(&object.pixel_shader).unwrap_or(TerrainModel::Terrain1);
        let mut kind = Vec4::new(model as u32 as f32, 0.0, 0.0, 0.0);
        let (mut orm, mut height) = (defaults.white.clone(), defaults.gray50.clone());
        let [palette_dimensions] = parameter_vectors(object, "mml_vpalette_dimensions");
        let [palette_parameters] = parameter_vectors(object, "mml_vpalette_parameters");
        let mut height_ranges = [Vec4::ZERO; 4];
        if model == TerrainModel::Terrain1
            && let Some(name) = object.texture("palette").map(str::to_ascii_lowercase)
        {
            let stem = name.strip_suffix(".dds").unwrap_or(&name);
            let cells = palette_dimensions.zw().as_uvec2().max(UVec2::ONE);
            if let Some(map) = self.pbr_height(stem, object, PbrSlots::TERRAIN, cells) {
                height = map.image;
                kind.y = 1.0;
                // The layers are numbered down the columns (cell_of in dao_terrain.wesl).
                for layer in 0..8 {
                    let cell = (layer % cells.y) * cells.x + layer / cells.y;
                    let range = map.ranges.get(cell as usize).copied().unwrap_or_default();
                    let row = &mut height_ranges[layer as usize / 2];
                    *row = if layer % 2 == 0 {
                        range.extend(row.z).extend(row.w)
                    } else {
                        row.xy().extend(range.x).extend(range.y)
                    };
                }
            }
            if let Some(maps) = self.pbr_maps(stem, object, PbrSlots::TERRAIN, Some(&name)) {
                (palette, orm) = (maps.base, maps.orm);
                kind.z = 1.0;
                if let Some((normal, layout)) = maps.normal {
                    normal_palette = normal;
                    kind.w = f32::from(layout as u8);
                }
            }
        }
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
        let detail_base = crate::render::lights::detail_ambient(self.definitions.detail());
        let mut params = crate::render::material::terrain::DaoTerrainParams {
            lightmap_offset_scale: Vec4::from_array(place),
            // Terrain1.vsh's COLOR is g_vLightParams[4] (`detail_ambient` at Low detail) + mml_vTintAddValue.
            ambient: sanitize_authored_rgb(tint_add.truncate() + detail_base).extend(1.0),
            // Terrain2.vsh's v1 is c4 + mml_vTintAddValue, added after the lightmap (c4 is 0, below).
            // Keep `mml_vSpecularColor` in sanitized authored space (blended and applied before
            // `srgb_to_linear_extended` in `dao_terrain.wesl`, matching DX9 Terrain1.psh).
            specular: parameter_vectors(object, "mml_vspecularcolor")
                .map(crate::render::frame_space::sanitize_authored_rgba),
            model: kind,
            height_ranges,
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
            orm,
            height,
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
            self.image_or_none(&atlas, false, object.sampler("mml_tlightmap"))
        }
        .unwrap_or(missing);
        let parameter = |name: &str| object.parameters.get(name).map(String::as_str);
        let tint_add = parameter("mml_vtintaddvalue").and_then(vector).unwrap_or(Vec4::ZERO);
        let detail_base = crate::render::lights::detail_ambient(self.definitions.detail());
        let mut params = crate::render::material::terrain::DaoVistaParams {
            // Vista3.vsh's COLOR is g_vLightParams[4] (`detail_ambient` at Low detail) + mml_vTintAddValue.
            ambient: sanitize_authored_rgb(tint_add.truncate() + detail_base).extend(1.0),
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

#[cfg(test)]
mod tests {
    use crate::render::material::DefaultTextures;
    use crate::world::level::drawing::DrawAssets;
    use crate::world::level::lights::ObjectLighting;
    use crate::world::level::material_object::{MaterialObject, resolve_material_object_tests::loader_world};
    use crate::world::level::{Install, MaterialDefinitions};
    use bevy::ecs::system::RunSystemOnce;
    use bevy::prelude::*;
    use std::sync::Arc;

    /// Each authored map of a palette works alone, only Terrain1 takes them, and ground without them stays the game's.
    #[test]
    fn a_palette_takes_the_authored_maps_beside_it() {
        let Some(game) = crate::test_support::game() else {
            return;
        };
        let cache = std::env::temp_dir().join("paragon-index");
        let install = Arc::new(paragon_assets::Index::build(&game, None, Some(&cache)).unwrap());
        for map in [
            "tall__pal_pbr_height",
            "rough__pal",
            "rough__pal_pbr_native_orm",
            "rough__pal_pbr_normalgl",
        ] {
            install.add_virtual_file("test", &format!("{map}.dds"), crate::test_support::one_texel_dds());
        }
        let definitions = Arc::new(paragon_assets::Materials::open(&game).unwrap());
        let mut world = loader_world(install, definitions);
        world.insert_resource(crate::world::level::pictures::PictureStats::new(Some(0), true));
        world
            .run_system_once(
                |install: Res<Install>,
                 definitions: Res<MaterialDefinitions>,
                 defaults: Res<DefaultTextures>,
                 mut assets: DrawAssets| {
                    let mut loader = assets.scene_loader(&install.0, &definitions.0, &defaults, default());
                    for (level, shader, model) in [
                        ("tall", "terrain1.psh", [0.0, 1.0, 0.0, 0.0]),
                        ("rough", "terrain1.psh", [0.0, 0.0, 1.0, 1.0]),
                        ("plain", "terrain1.psh", [0.0; 4]),
                        ("tall", "terrain3.psh", [1.0, 0.0, 0.0, 0.0]),
                        ("rough", "sm2_terrain3.psh", [2.0, 0.0, 0.0, 0.0]),
                    ] {
                        let textures = [("palette".to_owned(), format!("{level}__pal.dds"))].into();
                        let object = MaterialObject::test_fixture(shader, 0, textures, default(), default());
                        let key = format!("{level}-{shader}");
                        let made = loader.terrain_material(&key, &object, None, &ObjectLighting::default());
                        let made = loader.terrains.get(&made).unwrap();
                        assert_eq!(made.params.model.to_array(), model, "{key}");
                        assert_eq!(made.height == defaults.gray50, model[1] == 0.0, "{key}");
                        assert_eq!(made.orm == defaults.white, model[2] == 0.0, "{key}");
                    }
                },
            )
            .unwrap();
    }
}
