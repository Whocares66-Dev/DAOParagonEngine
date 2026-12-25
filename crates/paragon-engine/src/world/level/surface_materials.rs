//! The materials of a level's surfaces, a shader family each: static, terrain, vista, distortion, sky, clouds,
//! water, lava, and the stand-ins.

pub(crate) mod environment;
mod static_surface;
mod terrain;
mod water;

use crate::render::material::{DefaultTextures, character::DaoCharacter, static_mesh::DaoStatic};
use crate::render::render_path::{AreaLook, PathMaterials, Vanilla};
use crate::render::state::Sampler;
use crate::world::level::figure_materials::{build_character_material, build_character_params, build_eye_material};
use crate::world::level::lights::ObjectLighting;
use crate::world::level::loader::Loader;
use crate::world::level::material_object::{MaterialObject, resolve_material_object};
use crate::world::level::pictures::slot_is_color_texture;
use bevy::prelude::*;
use paragon_assets::LightmapPart;
use paragon_core::rendering::material_instance::{NormalLayout, pbr_height, pbr_normals, pbr_texture_pair};
use std::sync::Arc;

/// An area's sun as a material's uniforms: the direction the light travels, in Bevy's space and normalised, and its
/// colour.
pub(super) fn sun_uniforms(sun: Option<(Vec3, Vec3)>) -> Option<(Vec4, Vec4)> {
    sun.map(|(direction, colour)| {
        (
            crate::coords::to_bevy(direction).normalize_or_zero().extend(1.0),
            colour.extend(1.0),
        )
    })
}

/// Reads groups of four floats, replacing invalid or non-finite tokens (e.g. `-1.#QNAN0` in shipped
/// terrain `.mao` arrays) with `0.0` in-place so subsequent elements keep their slot indices.
fn parameter_vectors<const N: usize>(object: &MaterialObject, name: &str) -> [Vec4; N] {
    let mut numbers = object
        .parameters
        .get(name)
        .into_iter()
        .flat_map(|value| value.split_whitespace())
        .map(|n| n.parse::<f32>().ok().filter(|v| v.is_finite()).unwrap_or(0.0));
    std::array::from_fn(|_| Vec4::from_array(std::array::from_fn(|_| numbers.next().unwrap_or(0.0))))
}

/// Borrowed asset stores and area lighting inputs for [`build_standalone_surface_material`].
pub(crate) struct StandaloneSurfaceAssets<'a> {
    pub(crate) statics: Option<&'a mut Assets<DaoStatic>>,
    pub(crate) characters: Option<&'a mut Assets<DaoCharacter>>,
    pub(crate) standard: Option<&'a mut Assets<StandardMaterial>>,
    pub(crate) defaults: Option<&'a DefaultTextures>,
    pub(crate) area_look: &'a AreaLook,
    pub(crate) area_ambient: Vec3,
}

/// Builds a lit level [`Vanilla`] material for a standalone non-VFX mesh (e.g. an `EffectMeshMode::All` effect mesh)
/// using the exact same [`MaterialObject`], [`DaoStatic`], [`DaoCharacter`], and [`StandardMaterial`] assembly as
/// [`Loader::build_materials`].
///
/// `load_texture` receives `(name, srgb, sampler)` where `dao_*` materials pass `srgb = false` (authored `Unorm`
/// bytes decoded once in shader space) and Bevy's `StandardMaterial` fallback passes [`slot_is_color_texture`].
/// Returns `(material, supports_shadow_group)`, or `None` when the object does not draw or the required Bevy asset
/// store is unavailable.
pub(crate) fn build_standalone_surface_material(
    install: &paragon_assets::Index,
    definitions: &paragon_assets::Materials,
    object_name: &str,
    assets: &mut StandaloneSurfaceAssets<'_>,
    load_texture: impl FnMut(&str, bool, Sampler) -> Option<Handle<Image>>,
) -> Option<(Vanilla, bool)> {
    let object = resolve_material_object(install, definitions, object_name)?;
    build_standalone_for_object(&object, definitions.detail(), assets, load_texture)
}

fn build_standalone_for_object(
    object: &MaterialObject,
    detail: i32,
    assets: &mut StandaloneSurfaceAssets<'_>,
    mut load_texture: impl FnMut(&str, bool, Sampler) -> Option<Handle<Image>>,
) -> Option<(Vanilla, bool)> {
    if !object.drawn {
        return None;
    }
    let mut load_dao_texture =
        |object: &MaterialObject, slot: &str, name: &str| load_texture(name, false, object.sampler(slot));
    let supports_shadow = object.supports_shadow_group();

    if let Some(shader) = object.static_shader()
        && let (Some(statics), Some(defaults)) = (assets.statics.as_deref_mut(), assets.defaults)
    {
        let ambient = static_surface::static_ambient(detail, object.is_prop(), assets.area_ambient);
        let params = static_surface::build_static_params(object, shader, ambient, assets.area_look, 1.0);
        let material = static_surface::build_static_material(
            object,
            params,
            defaults.black.clone(),
            defaults.black_cube.clone(),
            defaults,
            None,
            None,
            &mut load_dao_texture,
        );
        return Some((Vanilla::Static(statics.add(material)), supports_shadow));
    }

    if paragon_core::rendering::material_instance::character_variant(&object.pixel_shader).is_some()
        && let (Some(characters), Some(defaults)) = (assets.characters.as_deref_mut(), assets.defaults)
    {
        let params = build_character_params(object, detail, assets.area_look);
        let material = build_character_material(
            object,
            params,
            defaults.black_cube.clone(),
            defaults.gore.clone(),
            defaults,
            None,
            &mut load_dao_texture,
        );
        return Some((Vanilla::Character(characters.add(material)), supports_shadow));
    }

    if matches!(object.pixel_shader.as_str(), "eye0.psh" | "eyelash0.psh")
        && let (Some(characters), Some(defaults)) = (assets.characters.as_deref_mut(), assets.defaults)
    {
        let params = build_character_params(object, detail, assets.area_look);
        let material = build_eye_material(
            object,
            params,
            |_| None,
            None,
            defaults.gore.clone(),
            defaults,
            &mut load_dao_texture,
        );
        return Some((Vanilla::Character(characters.add(material)), supports_shadow));
    }

    let standard = assets.standard.as_deref_mut()?;
    let mut load_standard_texture = |object: &MaterialObject, slot: &str, name: &str| {
        load_texture(name, slot_is_color_texture(slot), object.sampler(slot))
    };
    let material = build_standard_material(Some(object), &mut load_standard_texture);
    Some((Vanilla::Standard(standard.add(material)), supports_shadow))
}

#[cfg(test)]
pub(crate) fn build_standalone_surface_material_for_test(
    pixel_shader: &str,
    categories: u64,
    parameters: bevy::platform::collections::HashMap<String, String>,
    detail: i32,
    assets: &mut StandaloneSurfaceAssets<'_>,
) -> Option<(Vanilla, bool)> {
    let object = MaterialObject::test_fixture(
        pixel_shader,
        categories,
        bevy::platform::collections::HashMap::new(),
        parameters,
        bevy::platform::collections::HashMap::new(),
    );
    build_standalone_for_object(&object, detail, assets, |_, _, _| None)
}

fn build_standard_material(
    object: Option<&MaterialObject>,
    mut load_texture: impl FnMut(&MaterialObject, &str, &str) -> Option<Handle<Image>>,
) -> StandardMaterial {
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
                material.base_color_texture = load_texture(object, slot, diffuse);
            }
        }
        None => material.base_color = Color::linear_rgb(1.0, 0.0, 1.0),
    }
    material
}

/// The authored metallic-roughness maps found for a material, bound over its stock diffuse, specular and normal.
pub(super) struct PbrMaps {
    pub base: Handle<Image>,
    pub orm: Handle<Image>,
    pub normal: Option<(Handle<Image>, NormalLayout)>,
    pub mask: Option<Handle<Image>>,
    pub uses_native_diffuse: bool,
}

/// The material parameters that hold a surface's stock color and normal maps, whose samplers the authored maps take.
#[derive(Clone, Copy)]
pub(super) struct PbrSlots {
    pub diffuse: &'static str,
    pub normal: &'static str,
}

impl PbrSlots {
    /// Static.mat's, Prop.mat's and Character.mat's.
    pub(super) const MESH: Self = Self {
        diffuse: "mml_tdiffuse",
        normal: "mml_tnormalmap",
    };
    /// Terrain.mat's: the palettes.
    pub(super) const TERRAIN: Self = Self {
        diffuse: "palette",
        normal: "normal",
    };
}

/// A surface's authored height map.
#[derive(Clone)]
pub(super) struct HeightMap {
    pub image: Handle<Image>,
    /// The lowest and highest height of each of its cells, row by row, from 0 to 1. The shaders look for the surface
    /// between them, so a map that uses little of the range has the whole walk to itself.
    pub ranges: Arc<[Vec2]>,
}

/// [`HeightMap::ranges`] of a file divided into `cells`, columns by rows. The whole range where the file is of a format
/// [`paragon_formats::dds`] does not read.
fn height_ranges(file: &[u8], cells: UVec2) -> Arc<[Vec2]> {
    /// The side of the picture measured: the walk reads about this size, and it takes a few milliseconds.
    const SIDE: u32 = 1024;
    /// What a smaller picture's average hides of the full one's extremes.
    const MARGIN: f32 = 2.0 / 255.0;
    match paragon_formats::dds::red_ranges(file, SIDE, cells.x, cells.y) {
        Some(ranges) => ranges
            .into_iter()
            .map(|[low, high]| {
                let (low, high) = (f32::from(low) / 255.0, f32::from(high) / 255.0);
                vec2((low - MARGIN).max(0.0), (high + MARGIN).min(1.0))
            })
            .collect(),
        None => vec![vec2(0.0, 1.0); cells.element_product() as usize].into(),
    }
}

impl Loader<'_> {
    /// The authored maps of `stem`, or none where the base color and ORM pair is incomplete. All are bound as stored:
    /// the shader decodes the base color as it does the stock diffuse.
    pub(super) fn pbr_maps(
        &mut self,
        stem: &str,
        object: &MaterialObject,
        slots: PbrSlots,
        native_diffuse: Option<&str>,
    ) -> Option<PbrMaps> {
        let textures = pbr_texture_pair(stem, native_diffuse, |name| self.install.has(name));
        if !self.install.has(&textures.base) || !self.install.has(&textures.orm) {
            return None;
        }
        let sampler = object.sampler(slots.diffuse);
        let base = self.image_or_none(&textures.base, false, sampler)?;
        let orm = self.image_or_none(&textures.orm, false, sampler)?;
        let normal = self.pbr_normal(stem, object, slots);
        Some(PbrMaps {
            base,
            orm,
            normal,
            mask: None,
            uses_native_diffuse: textures.uses_native_diffuse,
        })
    }

    /// The normal map of `stem` and its layout. Copies in other layouts are named in the log, once a level.
    fn pbr_normal(
        &mut self,
        stem: &str,
        object: &MaterialObject,
        slots: PbrSlots,
    ) -> Option<(Handle<Image>, NormalLayout)> {
        let found: Vec<_> = pbr_normals(stem, object.texture(slots.normal))
            .into_iter()
            .map(|names| {
                names
                    .into_iter()
                    .filter(|(name, _)| self.install.has(name))
                    .collect::<Vec<_>>()
            })
            .find(|names| !names.is_empty())?;
        let (name, layout) = &found[0];
        let loaded = self.cache.images.len();
        let image = self.image_or_none(name, false, object.sampler(slots.normal))?;
        if self.cache.images.len() > loaded {
            for (unused, _) in &found[1..] {
                warn!("{unused} is not used: {name} is there too");
            }
        }
        Some((image, *layout))
    }

    pub(super) fn pbr_mask(&mut self, stem: &str, object: &MaterialObject, sampler: &str) -> Option<Handle<Image>> {
        let name = format!("{stem}_pbr_mask.dds");
        if !self.install.has(&name) {
            return None;
        }
        self.image_or_none(&name, false, object.sampler(sampler))
    }

    /// The authored height map of `stem`, which gives a surface parallax. It needs none of the other maps. `cells` is
    /// how many pictures it holds, columns by rows.
    pub(super) fn pbr_height(
        &mut self,
        stem: &str,
        object: &MaterialObject,
        slots: PbrSlots,
        cells: UVec2,
    ) -> Option<HeightMap> {
        let name = pbr_height(stem);
        if !self.install.has(&name) {
            return None;
        }
        let image = self.image_or_none(&name, false, object.sampler(slots.diffuse))?;
        let ranges = if let Some(ranges) = self.cache.height_ranges.get(&name) {
            ranges.clone()
        } else {
            let ranges = height_ranges(&self.install.read(&name).ok()?, cells);
            self.cache.height_ranges.insert(name, ranges.clone());
            ranges
        };
        Some(HeightMap { image, ranges })
    }

    /// A mesh node's material.
    pub(super) fn build_materials(
        &mut self,
        name: &str,
        part: Option<&LightmapPart>,
        lighting: &ObjectLighting,
        previous_instance: Option<u32>,
    ) -> PathMaterials {
        let _phase = paragon_assets::profile::phase("materials");
        let lower = name.to_ascii_lowercase();
        let key = lower.strip_suffix(".mao").unwrap_or(&lower);
        let object = self.object(key);
        let mut instance = None;
        let vanilla = match &object {
            // Keep a binding for a dormant mesh so that a later technique can draw it.
            Some(object) if !object.drawn => {
                return PathMaterials::new(Vanilla::Standard(self.nothing_material(key)), None);
            }
            Some(object) if let Some(shader) = object.static_shader() => {
                let (handle, slot) = self.static_material(key, object, shader, part, lighting, previous_instance);
                instance = Some(slot);
                Vanilla::Static(handle)
            }
            Some(object)
                if paragon_core::rendering::material_instance::character_variant(&object.pixel_shader).is_some() =>
            {
                Vanilla::Character(self.character_material(key, object, lighting))
            }
            Some(object) if matches!(object.pixel_shader.as_str(), "eye0.psh" | "eyelash0.psh") => {
                Vanilla::Character(self.eye_material(object, &[], None, lighting))
            }
            Some(object)
                if paragon_core::rendering::material_instance::TerrainModel::of(&object.pixel_shader).is_some() =>
            {
                Vanilla::Terrain(self.terrain_material(key, object, part, lighting))
            }
            Some(object) if matches!(object.pixel_shader.as_str(), "sky.psh" | "fadesky.psh") => {
                Vanilla::Sky(self.sky_material(key, object))
            }
            Some(object) if matches!(object.pixel_shader.as_str(), "water0.psh" | "water0nospec.psh") => {
                Vanilla::Water(self.water_material(key, object, lighting))
            }
            Some(object) if object.pixel_shader == "waterflowing0.psh" => {
                Vanilla::FlowingWater(self.flowing_water_material(key, object, lighting))
            }
            Some(object) if object.pixel_shader == "lava0.psh" => Vanilla::Lava(self.lava_material(key, object)),
            Some(object) if matches!(object.pixel_shader.as_str(), "clouds.psh" | "fadeclouds.psh") => {
                Vanilla::Clouds(self.clouds_material(key, object))
            }
            Some(object)
                if object.pixel_shader == "distortiongeom.psh" && object.vertex_shader == "distortiongeom.vsh" =>
            {
                Vanilla::Distortion(self.distortion_material(key, object))
            }
            Some(object) if object.pixel_shader == "vista3.psh" => {
                Vanilla::Vista(self.vista_material(key, object, part))
            }
            _ => Vanilla::Standard(self.standard_material(key, object.as_deref())),
        };
        PathMaterials::new(vanilla, instance)
    }

    /// A material that draws nothing, for a family left out (the clouds).
    fn nothing_material(&mut self, key: &str) -> Handle<StandardMaterial> {
        if let Some(found) = self.cache.standard.get(key) {
            return found.clone();
        }
        let handle = self.standard.add(StandardMaterial {
            base_color: Color::NONE,
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            ..default()
        });
        self.cache.standard.insert(key.to_owned(), handle.clone());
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
        let material = build_standard_material(object, |object, slot, diffuse| {
            self.standard_object_image(object, slot, diffuse)
        });
        let handle = self.standard.add(material);
        self.cache.standard.insert(key.to_owned(), handle.clone());
        handle
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::material::character::FaceMaps;
    use bevy::platform::collections::HashMap;

    fn defaults() -> DefaultTextures {
        DefaultTextures {
            black: Handle::default(),
            black_zero: Handle::default(),
            gray50: Handle::default(),
            white: Handle::default(),
            flat_normal: Handle::default(),
            specular_mask: Handle::default(),
            black_cube: Handle::default(),
            missing: Handle::default(),
            gore: Handle::default(),
        }
    }

    #[test]
    fn standalone_surface_ambient_and_cloth_tint_match_level_rules() {
        let mut statics = Assets::<DaoStatic>::default();
        let mut characters = Assets::<DaoCharacter>::default();
        let mut standard = Assets::<StandardMaterial>::default();
        let defaults = defaults();
        let look = AreaLook::default();
        let area_ambient = Vec3::new(0.2, 0.25, 0.3);
        let detail = 3;
        let detail_base = crate::render::lights::detail_ambient(detail);

        let mut surface_assets = StandaloneSurfaceAssets {
            statics: Some(&mut statics),
            characters: Some(&mut characters),
            standard: Some(&mut standard),
            defaults: Some(&defaults),
            area_look: &look,
            area_ambient,
        };

        // Non-prop Static.mat uses detail_ambient alone (no flat area ambient).
        let (Vanilla::Static(static_h), static_shadow) =
            build_standalone_surface_material_for_test("static1.psh", 0, HashMap::new(), detail, &mut surface_assets)
                .expect("static1.psh builds DaoStatic")
        else {
            panic!("expected Vanilla::Static");
        };
        assert!(static_shadow);
        let static_mat = surface_assets.statics.as_deref().unwrap().get(&static_h).unwrap();
        assert!(
            static_mat.params.ambient.truncate().abs_diff_eq(detail_base, 1e-6),
            "non-prop Static must not add area_ambient"
        );

        // Prop.mat (render class "prop") adds area_ambient just like `static_surface.rs`.
        let prop_categories = paragon_core::rendering::material_instance::parse_material_categories("prop");
        let (Vanilla::Static(prop_h), _) = build_standalone_surface_material_for_test(
            "static1.psh",
            prop_categories,
            HashMap::new(),
            detail,
            &mut surface_assets,
        )
        .expect("prop Static builds DaoStatic") else {
            panic!("expected Vanilla::Static");
        };
        let prop_mat = surface_assets.statics.as_deref().unwrap().get(&prop_h).unwrap();
        assert!(
            prop_mat
                .params
                .ambient
                .truncate()
                .abs_diff_eq(detail_base + area_ambient, 1e-6),
            "prop Static must add area_ambient"
        );

        // Character / Cloth / Weapon uses detail_ambient alone (no flat area ambient) and preserves mml_vtintmaskcolours.
        let tint_text = (0..40)
            .map(|i| format!("{:.2}", (i + 1) as f32 * 0.01))
            .collect::<Vec<_>>()
            .join(" ");
        let mut cloth_params = HashMap::new();
        cloth_params.insert("mml_vtintmaskcolours".into(), tint_text);
        let (Vanilla::Character(cloth_h), _) =
            build_standalone_surface_material_for_test("cloth1.psh", 0, cloth_params, detail, &mut surface_assets)
                .expect("cloth1.psh builds DaoCharacter")
        else {
            panic!("expected Vanilla::Character");
        };
        let cloth_mat = surface_assets.characters.as_deref().unwrap().get(&cloth_h).unwrap();
        assert!(
            cloth_mat.params.ambient.truncate().abs_diff_eq(detail_base, 1e-6),
            "character/cloth/weapon must not add area_ambient"
        );
        assert!((cloth_mat.params.tint_mask[0].x - 0.01).abs() < 1e-6);
        assert!((cloth_mat.params.tint_mask[9].w - 0.40).abs() < 1e-6);
    }

    #[test]
    fn standalone_surface_forwards_pass_samplers_and_color_slot_flags() {
        let mut statics = Assets::<DaoStatic>::default();
        let mut characters = Assets::<DaoCharacter>::default();
        let mut standard = Assets::<StandardMaterial>::default();
        let defaults = defaults();
        let look = AreaLook::default();

        let mut states = [None; paragon_assets::SAMPLER_STATE_COUNT];
        for (at, value) in [(0, 2), (1, 2), (3, 6), (4, 6), (5, 5)] {
            states[at] = Some(value);
        }
        let clamp_point = Sampler::of(&states);
        assert_ne!(clamp_point, Sampler::LINEAR_WRAP);

        let mut textures = HashMap::new();
        textures.insert("mml_tdiffuse".into(), "rock_0d.dds".into());
        textures.insert("mml_tnormalmap".into(), "rock_0n.dds".into());
        let mut samplers = HashMap::new();
        samplers.insert("mml_tdiffuse".into(), clamp_point);
        let object = MaterialObject::test_fixture("static1.psh", 0, textures.clone(), HashMap::new(), samplers.clone());

        let mut surface_assets = StandaloneSurfaceAssets {
            statics: Some(&mut statics),
            characters: Some(&mut characters),
            standard: Some(&mut standard),
            defaults: Some(&defaults),
            area_look: &look,
            area_ambient: Vec3::ZERO,
        };
        let mut requested = Vec::new();
        let built = build_standalone_for_object(&object, 3, &mut surface_assets, |name, srgb, sampler| {
            requested.push((name.to_owned(), srgb, sampler));
            None
        });
        assert!(matches!(built, Some((Vanilla::Static(_), true))));
        assert_eq!(
            requested,
            vec![
                ("rock_0d.dds".into(), false, clamp_point),
                ("rock_0n.dds".into(), false, Sampler::LINEAR_WRAP),
            ]
        );

        // StandardMaterial fallback still requests hardware *Srgb on color slots.
        let fallback_object = MaterialObject::test_fixture("unported.psh", 0, textures, HashMap::new(), samplers);
        let mut fallback_requested = Vec::new();
        let built_fallback =
            build_standalone_for_object(&fallback_object, 3, &mut surface_assets, |name, srgb, sampler| {
                fallback_requested.push((name.to_owned(), srgb, sampler));
                None
            });
        assert!(matches!(built_fallback, Some((Vanilla::Standard(_), true))));
        assert_eq!(fallback_requested, vec![("rock_0d.dds".into(), true, clamp_point)]);

        let mut undrawn = object.clone();
        undrawn.drawn = false;
        assert!(build_standalone_for_object(&undrawn, 3, &mut surface_assets, |_, _, _| None).is_none());
    }

    fn handles<const N: usize>(images: &mut Assets<Image>) -> [Handle<Image>; N] {
        std::array::from_fn(|_| images.add(Image::default()))
    }

    fn textured_object(pixel_shader: &str) -> MaterialObject {
        let textures = [
            ("mml_tdiffuse", "d"),
            ("mml_tnormalmap", "n"),
            ("mml_tspecularmask", "s"),
        ];
        MaterialObject::test_fixture(
            pixel_shader,
            0,
            textures
                .into_iter()
                .map(|(slot, name)| (slot.into(), name.into()))
                .collect(),
            HashMap::new(),
            HashMap::new(),
        )
    }

    #[test]
    fn static_pbr_maps_keep_native_coverage_and_highlight() {
        let mut images = Assets::<Image>::default();
        let [stock_d, stock_n, stock_s, base, orm, mask, lightmap] = handles(&mut images);
        let defaults = defaults();
        let look = AreaLook::default();
        let build = |pixel_shader: &str, mask: Option<Handle<Image>>, uses_native_diffuse: bool| {
            let object = textured_object(pixel_shader);
            let params =
                static_surface::build_static_params(&object, object.static_shader().unwrap(), Vec3::ZERO, &look, 1.0);
            let pbr = PbrMaps {
                base: base.clone(),
                orm: orm.clone(),
                normal: None,
                mask,
                uses_native_diffuse,
            };
            static_surface::build_static_material(
                &object,
                params,
                lightmap.clone(),
                Handle::default(),
                &defaults,
                Some(pbr),
                None,
                |_, _, name| match name {
                    "d" => Some(stock_d.clone()),
                    "n" => Some(stock_n.clone()),
                    "s" => Some(stock_s.clone()),
                    _ => None,
                },
            )
        };

        let scenery = build("static1.psh", Some(mask.clone()), false);
        assert_eq!((scenery.params.variant.w, scenery.params.misc.z), (1.0, 1.0));
        assert_eq!(scenery.params.misc.w, 0.0);
        assert_eq!((&scenery.decal, &scenery.specular_mask), (&base, &orm));
        assert_eq!((&scenery.normal_map, &scenery.pbr_mask), (&stock_n, &mask));
        assert_eq!((&scenery.emissive_mask, &scenery.lightmap), (&stock_s, &lightmap));

        let prop = build("prop1.psh", Some(mask), false);
        assert_eq!((&prop.lightmap, &prop.emissive_mask), (&stock_s, &defaults.black));

        // The stock alpha still cuts the surface out, so the replacement color moves to the relief slot.
        let punch = build("static1_punch.psh", None, false);
        assert_eq!((&punch.decal, &punch.relief_map), (&stock_d, &base));
        assert_eq!((punch.params.misc.z, &punch.lightmap), (0.0, &lightmap));

        let native = build("static1_punch.psh", None, true);
        assert_eq!((native.params.variant.w, &native.decal), (2.0, &base));
    }

    /// A height map alone gives a surface parallax, and the surface keeps its game shader.
    #[test]
    fn a_height_map_turns_on_parallax_without_other_maps() {
        use crate::render::material::static_mesh::authored_height;
        use paragon_core::rendering::material_instance::StaticVariant;
        let mut images = Assets::<Image>::default();
        let [height] = handles(&mut images);
        let defaults = defaults();
        let range = vec2(0.4, 0.6);
        let map = HeightMap {
            image: height.clone(),
            ranges: [range].into(),
        };
        let build = |pixel_shader: &str, height: Option<HeightMap>| {
            let object = textured_object(pixel_shader);
            let shader = object.static_shader().unwrap();
            let params = static_surface::build_static_params(&object, shader, Vec3::ZERO, &AreaLook::default(), 1.0);
            let none = Handle::default();
            static_surface::build_static_material(
                &object,
                params,
                none.clone(),
                none,
                &defaults,
                None,
                height,
                |_, _, _| None,
            )
        };
        for (shader, variant) in [
            ("static1.psh", StaticVariant::Opaque),
            ("prop1.psh", StaticVariant::Prop),
            ("static1_relief.psh", StaticVariant::Relief),
        ] {
            let with = build(shader, Some(map.clone()));
            assert_eq!(with.relief_map, height, "{shader}");
            assert_eq!(
                with.params.variant.to_array(),
                [f32::from(variant as u8), authored_height(range), 0.0, 0.0],
                "{shader}"
            );
            let without = build(shader, None);
            assert_eq!(
                (without.relief_map, without.params.variant.y),
                (defaults.gray50.clone(), 1.0),
                "{shader}"
            );
        }
    }

    #[test]
    fn character_pbr_maps_keep_the_stock_maps_their_shader_reads() {
        let mut images = Assets::<Image>::default();
        let [stock_d, stock_n, stock_s, base, orm, normal, mask] = handles(&mut images);
        let defaults = defaults();
        let build = |pixel_shader: &str, mask: Option<Handle<Image>>| {
            let object = textured_object(pixel_shader);
            let params = build_character_params(&object, 3, &AreaLook::default());
            let pbr = PbrMaps {
                base: base.clone(),
                orm: orm.clone(),
                normal: Some((normal.clone(), NormalLayout::OpenGl)),
                mask,
                uses_native_diffuse: false,
            };
            build_character_material(
                &object,
                params,
                Handle::default(),
                Handle::default(),
                &defaults,
                Some(pbr),
                |_, _, name| match name {
                    "d" => Some(stock_d.clone()),
                    "n" => Some(stock_n.clone()),
                    "s" => Some(stock_s.clone()),
                    _ => None,
                },
            )
        };

        let armour = build("ch1armtnt.psh", Some(mask.clone()));
        assert_eq!((armour.params.family.w, armour.params.misc.w), (2.0, 1.0));
        assert_eq!(
            (&armour.decal, &armour.specular_mask, &armour.normal_map),
            (&base, &orm, &normal)
        );
        assert_eq!((&armour.emotions_mask0, &armour.emotions_mask1), (&stock_s, &stock_d));
        assert_eq!((&armour.emotions_normal, &armour.age_normal), (&stock_n, &mask));

        // An untinted part needs the stock maps only for a mask's reflectance floor.
        let plain = build("ch1notnt.psh", None);
        assert_eq!(plain.params.family.w, 1.0);
        assert_eq!(plain.emotions_mask1, FaceMaps::none(&defaults).mask1);
        let floored = build("ch1notnt.psh", Some(mask));
        assert_eq!((&floored.emotions_mask0, &floored.emotions_mask1), (&stock_s, &stock_d));

        let alpha = build("ch1alpharmtnt.psh", None);
        assert_eq!((&alpha.decal, &alpha.emotions_mask1), (&stock_d, &base));
    }
}
