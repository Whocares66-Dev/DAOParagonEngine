use super::sun_uniforms;
use crate::render::frame_space::srgb_to_linear_rgb;
use crate::render::material::{
    static_mesh::{DaoStatic, DaoStaticParams, STATIC_INSTANCES, StaticInstance},
    vector,
};
use crate::world::level::lights::{ObjectLighting, draw_lamp};
use crate::world::level::loader::Loader;
use crate::world::level::material_object::{MaterialObject, StaticKey};
use bevy::prelude::*;
use paragon_assets::LightmapPart;
use paragon_core::rendering::material_instance::StaticShader;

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
        // g_vLightParams[4] is the area's ambient only for an object flagged 0x10000 (`ObjectLighting::owner_prop`:
        // some mesh of its model uses prop.mat), whatever the mesh's own shader; 0 on every other Static1 draw of the
        // unmodified game (elgara-agent's tower and Redcliffe captures: a level's meshes carry no such flag), their
        // lightmap and the lamps being all their light. Eluvian's frame_capture of Redcliffe's castle gate
        // (plc_portcullis_01, prop.mat): g_vLightParams[4] = (0.16, 0.2, 0.16), the level's commonest ambient.
        let detail_base = crate::render::lights::detail_ambient(self.definitions.detail());
        let ambient = detail_base
            + if lighting.owner_prop {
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
        let cache_key = StaticKey {
            object: key.to_owned(),
            atlas,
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
        let lightmap = if cache_key.atlas.is_empty() {
            None
        } else {
            self.object_image(object, "mml_tlightmap", &cache_key.atlas)
        }
        .unwrap_or_else(|| self.defaults.black.clone());

        let mut params = DaoStaticParams {
            ambient: srgb_to_linear_rgb(ambient).extend(1.0),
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
        if let Some((direction, colour)) = sun_uniforms(self.look.outdoor_sun()) {
            (params.sun_direction, params.sun_color) = (direction, colour);
        }
        // The level's fog, whatever it is now: a script or a cutscene changes the scene's row, not the material.
        params.fog_scene = crate::render::material::scene_fog::FogScene::Level.uniform();
        let reflection = self.probe_cube(lighting);
        let handle = self.statics.add(DaoStatic {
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
            state: object.draw,
            order: object.orders.base,
            orders: object.orders,
        });
        self.cache.statics.insert(cache_key, handle.clone());
        (handle, tag)
    }
}
