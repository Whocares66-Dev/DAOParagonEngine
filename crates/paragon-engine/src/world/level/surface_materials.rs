//! The materials of a level's surfaces, a shader family each: static, terrain, vista, distortion, sky, clouds,
//! water, lava, and the stand-ins.

mod environment;
mod static_surface;
mod terrain;
mod water;

use crate::render::render_path::{PathMaterials, Vanilla};
use crate::world::level::bevy_space;
use crate::world::level::lights::ObjectLighting;
use crate::world::level::loader::Loader;
use crate::world::level::material_object::MaterialObject;
use bevy::prelude::*;
use paragon_assets::LightmapPart;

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

impl Loader<'_> {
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
                return PathMaterials {
                    vanilla: Vanilla::Standard(self.nothing_material(key)),
                    instance: None,
                };
            }
            Some(object) if let Some(shader) = object.static_shader() => {
                let (handle, slot) = self.static_material(key, object, shader, part, lighting, previous_instance);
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
                Vanilla::Terrain(self.terrain_material(key, object, part, lighting))
            }
            Some(object) if object.pixel_shader == "sky.psh" => Vanilla::Sky(self.sky_material(key, object)),
            Some(object) if matches!(object.pixel_shader.as_str(), "water0.psh" | "water0nospec.psh") => {
                Vanilla::Water(self.water_material(key, object, lighting))
            }
            Some(object) if object.pixel_shader == "waterflowing0.psh" => {
                Vanilla::FlowingWater(self.flowing_water_material(key, object, lighting))
            }
            Some(object) if object.pixel_shader == "lava0.psh" => Vanilla::Lava(self.lava_material(key, object)),
            Some(object) if object.pixel_shader == "clouds.psh" => Vanilla::Clouds(self.clouds_material(key, object)),
            Some(object)
                if object.pixel_shader == "distortiongeom.psh" && object.vertex_shader == "distortiongeom.vsh" =>
            {
                Vanilla::Distortion(self.distortion_material(key, object))
            }
            Some(object) if object.pixel_shader == "vista3.psh" => {
                Vanilla::Vista(self.vista_material(key, object, part))
            }
            // FadeClouds (Clouds.mat's other semantic, which tilts the layer in its vertex shader)
            // is not ported: not drawn.
            Some(object) if object.definition == "clouds.mat" => Vanilla::Standard(self.nothing_material(key)),
            _ => Vanilla::Standard(self.standard_material(key, object.as_deref())),
        };
        PathMaterials { vanilla, instance }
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
