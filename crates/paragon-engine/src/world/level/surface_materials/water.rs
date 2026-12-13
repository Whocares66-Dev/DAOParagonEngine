use super::parameter_vectors;
use crate::render::material::water::water_sun_uniforms;
use crate::world::level::lights::ObjectLighting;
use crate::world::level::loader::Loader;
use crate::world::level::material_object::MaterialObject;
use bevy::prelude::*;

impl Loader<'_> {
    /// A water plane (Water0.psh and Water0NoSpec.psh, `shaders/dao_water.wesl`): the object's
    /// water parameters, the area's sun, fog and sky, the nearest probe's cube. No ambient light,
    /// here or for flowing water: their shaders' constant tables stop at g_vLightParams[3] (Water0.vsh
    /// c16-c18, Water0.psh and WaterFlowing0.psh c0-c3, only c2 and c3 read), and the game's draws set
    /// no more (frame captures at Redcliffe's lake and waterfall, 2026-10-23, #25); the colour at the
    /// same camera matches the game's to the level over the lake.
    pub(super) fn water_material(
        &mut self,
        key: &str,
        object: &MaterialObject,
        lighting: &ObjectLighting,
    ) -> Handle<crate::render::material::water::DaoWater> {
        let cache_key = format!("{key}/{:?}", lighting.probe);
        if let Some(found) = self.cache.waters.get(&cache_key) {
            return found.clone();
        }
        let [sky0, sky1, sky2, sky3, _] = self.look.water_sky.params;
        let mut params = crate::render::material::water::DaoWaterParams {
            sky: [sky0, sky1, sky2, sky3],
            vsh: parameter_vectors(object, "mat_vvshwaterparams"),
            psh: parameter_vectors(object, "mat_vpshwaterparams"),
            vertex_colour: Vec4::new(0.0, 0.0, 0.0, 1.0),
            variant: Vec4::new(f32::from(object.pixel_shader == "water0.psh"), 0.0, 0.0, 0.0),
            // mml_vWaterFogParams, the area's (area_look): none where the level has no fog.
            water_fog: Vec4::new(0.0, 1.0, 0.0, 0.0),
            ..default()
        };
        if let Some(sun) = self.look.sun {
            (params.sun_direction, params.sun_color) = water_sun_uniforms(sun);
        }
        if self.look.fog.is_some() {
            params.fog_scene = crate::render::material::scene_fog::FogScene::Level.uniform();
            params.water_fog = self.look.water_fog;
        }
        let normal_map = object
            .texture("mat_tnormalmap")
            .and_then(|name| self.object_image(object, "mat_tnormalmap", name))
            .unwrap_or_else(|| self.defaults.flat_normal.clone());
        let reflection = self.probe_cube(lighting);
        let order = object.orders.base;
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
    pub(super) fn flowing_water_material(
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
        if self.look.fog.is_some() {
            params.fog_scene = crate::render::material::scene_fog::FogScene::Level.uniform();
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
        let order = object.orders.base;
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
    pub(super) fn lava_material(
        &mut self,
        key: &str,
        object: &MaterialObject,
    ) -> Handle<crate::render::material::water::DaoLava> {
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
            // Kept authored sRGB: `dao_lava.wesl` runs Lava0's authored contrast/power math before
            // decoding once into working linear HDR.
            tint,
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
}
