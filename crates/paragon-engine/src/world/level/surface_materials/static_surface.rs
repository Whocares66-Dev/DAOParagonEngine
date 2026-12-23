use super::{HeightMap, PbrMaps, PbrSlots, sun_uniforms};
use crate::render::frame_space::{sanitize_authored_rgb, sanitize_authored_scalar};
use crate::render::material::{
    DefaultTextures,
    static_mesh::{DaoStatic, DaoStaticParams, STATIC_INSTANCES, StaticInstance, authored_height},
    vector,
};
use crate::render::render_path::AreaLook;
use crate::world::level::lights::{ObjectLighting, draw_lamp};
use crate::world::level::loader::Loader;
use crate::world::level::material_object::{MaterialObject, StaticKey};
use bevy::prelude::*;
use paragon_assets::LightmapPart;
use paragon_core::rendering::material_instance::{StaticShader, StaticVariant, pbr_stem};

/// Effective sun share for a static material (`LightManagerDefault::SetSunOf` 0x00462470): normalized to `1.0` when
/// the area has no outdoor sun so indoor materials never split their `StaticKey` cache.
fn effective_sun_scale(look: &AreaLook, sun_scale: f32) -> f32 {
    if look.outdoor_sun().is_some() {
        sun_scale.max(0.0)
    } else {
        1.0
    }
}

/// Outdoor sun uniforms scaled by `sun_scale` in authored DX9 gamma space (`SetSunOf` 0x00462470 scales RGB in gamma space).
fn scaled_sun_uniforms(look: &AreaLook, sun_scale: f32) -> Option<(Vec4, Vec4)> {
    let (direction, colour) = sun_uniforms(look.outdoor_sun())?;
    let scale = sanitize_authored_scalar(sun_scale.max(0.0));
    Some((
        direction,
        sanitize_authored_rgb(colour.truncate() * scale).extend(colour.w),
    ))
}

/// Ambient term for a static/prop draw (`g_vLightParams[4]`): `detail_ambient` always, plus `area_ambient` only for an
/// object flagged `0x10000` (`ObjectLighting::owner_prop` / `MaterialObject::is_prop`: `Prop.mat`), whatever the mesh's
/// own shader; 0 on every other Static1 draw of the unmodified game (elgara-agent's tower and Redcliffe captures: a
/// level's meshes carry no such flag), their lightmap and the lamps being all their light. Eluvian's frame_capture of
/// Redcliffe's castle gate (`plc_portcullis_01`, `prop.mat`): `g_vLightParams[4] = (0.16, 0.2, 0.16)`, the level's
/// commonest ambient.
pub(super) fn static_ambient(detail: i32, owner_prop: bool, area_ambient: Vec3) -> Vec3 {
    let detail_base = crate::render::lights::detail_ambient(detail);
    detail_base + if owner_prop { area_ambient } else { Vec3::ZERO }
}

/// Uniform block for a [`DaoStatic`] draw from a resolved [`MaterialObject`], shared by [`Loader::static_material`]
/// and standalone surface-material callers (`EffectMeshMode::All`).
pub(super) fn build_static_params(
    object: &MaterialObject,
    shader: StaticShader,
    ambient: Vec3,
    look: &AreaLook,
    sun_scale: f32,
) -> DaoStaticParams {
    let mut params = DaoStaticParams {
        ambient: sanitize_authored_rgb(ambient).extend(1.0),
        ..default()
    };
    let parameter = |name: &str| object.parameters.get(name).map(String::as_str);
    if let Some(tint) = parameter("mml_vtintcolor").and_then(vector) {
        // Kept authored sRGB to match `render::glow` and `dao_common.wesl::tint_divide`.
        params.tint = tint;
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
    params.variant.x = shader.variant as u8 as f32;
    params.variant.z = shader.model as u8 as f32;
    params.alpha_test = crate::render::state::AlphaTest::uniform(object.draw.alpha_test);
    // mml_fReliefAspect, static.mat's default 1.
    params.variant.y = parameter("mml_freliefaspect")
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(1.0);
    // dao_static uses sun_direction.w to replace baked outdoor sun visibility.
    // With only figure lighting, the shadow map darkens the baked surface instead.
    if let Some((direction, colour)) = scaled_sun_uniforms(look, sun_scale) {
        (params.sun_direction, params.sun_color) = (direction, colour);
    }
    // The level's fog, whatever it is now: a script or a cutscene changes the scene's row, not the material.
    params.fog_scene = crate::render::material::scene_fog::FogScene::Level.uniform();
    params
}

/// Assembles a [`DaoStatic`] from a resolved [`MaterialObject`] and its prepared uniforms, loading its five surface
/// texture slots through `load_texture` with pass defaults and `defaults` fallbacks. The maps of `pbr`, where the
/// player has them, take the stock ones' bindings, and so does the height map `height`.
pub(super) fn build_static_material(
    object: &MaterialObject,
    mut params: DaoStaticParams,
    mut lightmap: Handle<Image>,
    reflection: Handle<Image>,
    defaults: &DefaultTextures,
    pbr: Option<PbrMaps>,
    height: Option<HeightMap>,
    mut load_texture: impl FnMut(&MaterialObject, &str, &str) -> Option<Handle<Image>>,
) -> DaoStatic {
    let mut texture = |slot: &str, fallback: &Handle<Image>| {
        object
            .texture(slot)
            .and_then(|name| load_texture(object, slot, name))
            .unwrap_or_else(|| object.default_texture(slot, defaults).unwrap_or(fallback).clone())
    };
    let mut decal = texture("mml_tdiffuse", &defaults.missing);
    let mut normal_map = texture("mml_tnormalmap", &defaults.flat_normal);
    let mut specular_mask = texture("mml_tspecularmask", &defaults.specular_mask);
    let mut emissive_mask = texture("mml_temissivemask", &defaults.black);
    // static.mat's default for smpReliefMap is Default_Gray50.
    let mut relief_map = texture("mml_treliefmap", &defaults.gray50);
    if let Some(height) = height {
        relief_map = height.image;
        params.variant.y = authored_height(height.ranges[0]);
    }
    let mut pbr_mask = defaults.black.clone();
    if let Some(maps) = pbr {
        let variant = object.static_shader().map(|shader| shader.variant);
        params.variant.w = if maps.uses_native_diffuse { 2.0 } else { 1.0 };
        if maps.uses_native_diffuse || !variant.is_some_and(StaticVariant::writes_decal_alpha) {
            decal = maps.base;
        } else {
            // The stock diffuse stays bound for its coverage. These variants have no parallax, so the relief slot
            // carries the replacement color.
            relief_map = maps.base;
        }
        if let Some((normal, layout)) = maps.normal {
            normal_map = normal;
            params.misc.w = f32::from(layout as u8);
        }
        let native_highlight = std::mem::replace(&mut specular_mask, maps.orm);
        if let Some(mask) = maps.mask {
            params.misc.z = 1.0;
            pbr_mask = mask;
            // Props have no lightmap and scenery does not emit, so each has a free slot for the stock highlight.
            if variant.is_some_and(StaticVariant::is_prop) {
                lightmap = native_highlight;
            } else {
                emissive_mask = native_highlight;
            }
        }
    }
    DaoStatic {
        origin: None,
        params,
        instances: STATIC_INSTANCES,
        decal,
        lightmap,
        normal_map,
        specular_mask,
        emissive_mask,
        reflection,
        relief_map,
        pbr_mask,
        state: object.draw,
        order: object.orders.base,
        orders: object.orders,
    }
}

impl Loader<'_> {
    /// The lightmap of a room model's mesh node (core's `choose_lightmap`). `told`: the node was told the model's
    /// texture variant ([`variant_told`]); one not told keeps the empty variant its instantiation bound (0x0057D23E).
    pub(in crate::world::level) fn room_lightmap(
        &mut self,
        placed: &paragon_assets::Placed,
        mesh: &paragon_assets::MeshRef,
        told: bool,
    ) -> Option<LightmapPart> {
        use paragon_core::rendering::material_instance::node::{
            DEFAULT_LIGHTMAP_OFFSET_SCALE, Lightmap, choose_lightmap,
        };

        let lower = mesh.material.to_ascii_lowercase();
        let key = lower.strip_suffix(".mao").unwrap_or(&lower);
        let object = self.object(key);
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

    /// The authored maps for a static material's diffuse atlas. Placeables and their lightmapped scenery copies can
    /// share one atlas.
    fn static_pbr(&mut self, key: &str, object: &MaterialObject, shader: StaticShader) -> Option<PbrMaps> {
        if !shader.supports_pbr() || (object.is_cut_out() && !shader.variant.writes_decal_alpha()) {
            return None;
        }
        let diffuse = object.texture("mml_tdiffuse")?.to_ascii_lowercase();
        let stem = pbr_stem(key, &diffuse);
        let mut maps = self.pbr_maps(stem, object, PbrSlots::MESH, Some(&diffuse))?;
        if shader.supports_pbr_mask(maps.uses_native_diffuse) {
            maps.mask = self.pbr_mask(stem, object, "mml_tdiffuse");
        }
        Some(maps)
    }

    /// The authored height map for a static material's diffuse atlas. It needs none of the other authored maps.
    fn static_height(&mut self, key: &str, object: &MaterialObject, shader: StaticShader) -> Option<HeightMap> {
        if !shader.supports_height() || object.is_cut_out() {
            return None;
        }
        let diffuse = object.texture("mml_tdiffuse")?.to_ascii_lowercase();
        self.pbr_height(pbr_stem(key, &diffuse), object, PbrSlots::MESH, UVec2::ONE)
    }

    pub(super) fn static_material(
        &mut self,
        key: &str,
        object: &MaterialObject,
        shader: StaticShader,
        part: Option<&LightmapPart>,
        lighting: &ObjectLighting,
        previous_instance: Option<u32>,
    ) -> (Handle<DaoStatic>, u32) {
        let _phase = paragon_assets::profile::phase("static_material");
        let (atlas, place) = match part {
            Some(part) => (part.atlas.to_ascii_lowercase(), part.offset_scale),
            None => (String::new(), [0.0, 0.0, 1.0, 1.0]),
        };
        let ambient = static_ambient(self.definitions.detail(), lighting.owner_prop, lighting.ambient);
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
        let tag = if let Some(tag) = previous_instance {
            tag
        } else if let Some(first) = self.first_scene_light {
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
        let sun_scale = effective_sun_scale(&self.look, lighting.sun_scale);
        let cache_key = StaticKey {
            object: key.to_owned(),
            atlas,
            ambient: ambient.to_array().map(f32::to_bits),
            cube: lighting
                .probe
                .map_or_default(|i| self.probes[i].cube.to_ascii_lowercase()),
            sun_scale: sun_scale.to_bits(),
        };
        if let Some(found) = self.cache.statics.get(&cache_key) {
            return (found.clone(), tag);
        }
        let defaults = self.defaults;
        // A lightmap file in no archive binds default_missing (TextureManager::Load 0x00845D80 retries and caches it
        // under the missing name); an empty one is a node with no lightmap, the material's default (black). The atlas
        // is the object's mml_tLightmap, under its pass's smpLightmap (CLAMP in DAMshOpqe1S.sta and its kin).
        let lightmap = if cache_key.atlas.is_empty() {
            None
        } else {
            self.object_image(object, "mml_tlightmap", &cache_key.atlas)
        }
        .unwrap_or_else(|| defaults.black.clone());
        let reflection = self.probe_cube(lighting);
        let params = build_static_params(object, shader, ambient, &self.look, sun_scale);
        let pbr = self.static_pbr(key, object, shader);
        let height = self.static_height(key, object, shader);
        let material = build_static_material(
            object,
            params,
            lightmap,
            reflection,
            defaults,
            pbr,
            height,
            |object, slot, name| self.object_image(object, slot, name),
        );
        let handle = self.statics.add(material);
        self.cache.statics.insert(cache_key, handle.clone());
        (handle, tag)
    }
}

#[cfg(test)]
mod tests {
    use super::{effective_sun_scale, scaled_sun_uniforms};
    use crate::render::material::DefaultTextures;
    use crate::render::render_path::AreaLook;
    use crate::world::level::drawing::DrawAssets;
    use crate::world::level::lights::ObjectLighting;
    use crate::world::level::material_object::resolve_material_object_tests::loader_world;
    use crate::world::level::{Install, MaterialDefinitions};
    use bevy::ecs::system::RunSystemOnce;
    use bevy::prelude::*;
    use paragon_core::rendering::lights::manager::SHADED_SUN;
    use std::sync::Arc;

    #[test]
    fn scaled_sun_uniforms_apply_sun_share_in_authored_gamma_space() {
        let authored = Vec3::new(0.8, 0.5, 0.3);
        let look = AreaLook {
            sky: Some(default()),
            sun: Some((Vec3::NEG_Z, authored)),
            ..default()
        };
        let (dir_full, col_full) = scaled_sun_uniforms(&look, 1.0).expect("outdoor sun");
        let (dir_shaded, col_shaded) = scaled_sun_uniforms(&look, SHADED_SUN).expect("shaded sun");
        assert_eq!(dir_full, dir_shaded);
        assert!(col_full.truncate().abs_diff_eq(authored, 1e-6));
        let expected_shaded = authored * SHADED_SUN;
        assert!(
            col_shaded.truncate().abs_diff_eq(expected_shaded, 1e-6),
            "got {col_shaded:?}, expected {expected_shaded:?}"
        );

        // Without an outdoor sun, `effective_sun_scale` normalizes to `1.0` so cache keys stay unified.
        let indoor = AreaLook::default();
        assert_eq!(effective_sun_scale(&indoor, SHADED_SUN), 1.0);
        assert!(scaled_sun_uniforms(&indoor, SHADED_SUN).is_none());
    }

    #[test]
    fn static_material_separates_cached_handles_by_sun_scale() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let Some(game) = crate::test_support::game() else {
            return;
        };
        let definitions = Arc::new(paragon_assets::Materials::open(&game).expect("materials.erf"));
        definitions.set_detail(3);
        let mut world = loader_world(install, definitions);
        world.insert_resource(crate::world::level::pictures::PictureStats::new(Some(0), true));
        world
            .run_system_once(
                |install: Res<Install>,
                 definitions: Res<MaterialDefinitions>,
                 defaults: Res<DefaultTextures>,
                 mut assets: DrawAssets| {
                    let authored = Vec3::new(0.7, 0.6, 0.5);
                    let look = AreaLook {
                        sky: Some(default()),
                        sun: Some((Vec3::NEG_Z, authored)),
                        ..default()
                    };
                    let mut loader = assets.scene_loader(&install.0, &definitions.0, &defaults, look);
                    let object = loader.object("anvil_01").expect("anvil_01");
                    let shader = object.static_shader().expect("static shader");
                    let sunlit = ObjectLighting {
                        owner_prop: true,
                        sun_scale: 1.0,
                        ..default()
                    };
                    let shaded = ObjectLighting {
                        owner_prop: true,
                        sun_scale: SHADED_SUN,
                        ..default()
                    };
                    let (h_sunlit, _) = loader.static_material("anvil_01", &object, shader, None, &sunlit, None);
                    let (h_shaded, _) = loader.static_material("anvil_01", &object, shader, None, &shaded, None);
                    let (h_shaded_again, _) = loader.static_material("anvil_01", &object, shader, None, &shaded, None);
                    assert_ne!(
                        h_sunlit.id(),
                        h_shaded.id(),
                        "sunlit and roof-shaded props must not collide"
                    );
                    assert_eq!(
                        h_shaded.id(),
                        h_shaded_again.id(),
                        "same sun_scale reuses cached handle"
                    );
                    let m_sunlit = loader.statics.get(&h_sunlit).unwrap();
                    let m_shaded = loader.statics.get(&h_shaded).unwrap();
                    assert!(m_sunlit.params.sun_color.truncate().abs_diff_eq(authored, 1e-6));
                    assert!(
                        m_shaded
                            .params
                            .sun_color
                            .truncate()
                            .abs_diff_eq(authored * SHADED_SUN, 1e-6)
                    );
                },
            )
            .unwrap();
    }
}
