//! The materials of a figure's parts: the character shader's, the eye's, the tinted bakes and the hair's passes.

use crate::convert;
use crate::render::material::{static_mesh::PointLight as ObjectLight, vector};
use crate::world::level::bevy_space;
use crate::world::level::lights::ObjectLighting;
use crate::world::level::loader::Loader;
use crate::world::level::material_object::MaterialObject;
use crate::world::level::model_tree::{MorphNodeParameters, MorphValue};
use crate::world::level::pictures::{Bake, REUSED_BAKES};
use bevy::prelude::*;
use std::sync::Arc;

impl Loader<'_> {
    /// The game's character shader for a figure's part (material.rs's DaoCharacter): its textures
    /// as stored, the figure's lights (`lighting`'s lamps are its fills), its probe and ambient,
    /// the area's sun and fog, the object's parameters over Character.mat's defaults.
    pub(super) fn character_material(
        &mut self,
        object: &MaterialObject,
        lighting: &ObjectLighting,
    ) -> Handle<crate::render::material::character::DaoCharacter> {
        let _phase = daolib_sys::profile::phase("character_material");
        let defaults = self.defaults;
        let mut texture = |slot: &str, fallback: &Handle<Image>| {
            object
                .texture(slot)
                .and_then(|name| self.object_image(object, slot, name))
                .unwrap_or_else(|| object.default_texture(slot, defaults).unwrap_or(fallback).clone())
        };
        let decal = texture("mml_tdiffuse", &defaults.missing);
        let tint_mask = texture("mml_ttintmask", &defaults.black);
        let normal_map = texture("mml_tnormalmap", &defaults.flat_normal);
        let specular_mask = texture("mml_tspecularmask", &defaults.specular_mask);
        let emissive = if paragon_core::rendering::material_instance::character_emissive(&object.pixel_shader) {
            texture("mml_temissivemask", &defaults.black)
        } else {
            defaults.black.clone()
        };
        let mut params = self.character_params(object, lighting);
        // Cloth.mat (Cloth1.psh) and Weapon.mat (Weapon1.psh): the heraldry map (smpHeraldry, Default_Black) in the noise
        // slot, which only hair reads besides. Weapon.mat's (SM3 Weapon1.psh pass) is `mml_tHeraldryMap` Default = "Default_Black",
        // as Cloth.mat's is (materials.erf); the default is applied as `MaterialObject::ApplyParamDefaults` 0x005028C0 gives.
        let mut noise = self.defaults.black.clone();
        if (params.variant.x == f32::from(paragon_core::rendering::material_instance::CLOTH_VARIANT)
            || object.pixel_shader == "weapon1.psh")
            && let Some(name) = object.texture("mml_theraldrymap")
            && let Some(map) = self.object_image(object, "mml_theraldrymap", name)
        {
            noise = map;
        }
        // Cloth.mat's tint array as the object gives it, else the definition's default (the opacities 0, the colours 1).
        if params.variant.x == f32::from(paragon_core::rendering::material_instance::CLOTH_VARIANT) {
            let given = object.parameters.get("mml_vtintmaskcolours").and_then(|v| {
                let values: Vec<f32> = v.split_whitespace().filter_map(|n| n.parse().ok()).collect();
                (values.len() >= 40).then(|| std::array::from_fn(|i| Vec4::from_slice(&values[i * 4..])))
            });
            if let Some(tint) = given {
                params.tint_mask = tint;
            }
        }
        let reflection = self.probe_cube(lighting);
        let face = crate::render::material::character::FaceMaps::none(self.defaults);
        let gore = self.gore_map();
        self.characters.add(crate::render::material::character::DaoCharacter {
            params,
            decal,
            tint_mask,
            normal_map,
            specular_mask,
            noise,
            reflection,
            emissive,
            emotions_mask0: face.mask0,
            emotions_mask1: face.mask1,
            emotions_normal: face.normal,
            age_normal: face.age_normal,
            brow_stubble: face.brow_stubble,
            brow_stubble_normal: face.brow_stubble_normal,
            gore,
            remote_decal: self.defaults.white.clone(),
            state: object.draw,
            order: self.order(object),
            after_opaque: false,
        })
    }

    /// Eye.mat's two semantics (`shaders/dao_character.wesl`'s `eye` and `eyelash`): the eyeball (Default: Eye0.psh,
    /// Character.sta, opaque) with its diffuse, tint mask, normal map and cornea normal map as stored, the tint's
    /// colours (a morph's `tint`, else the object's mml_vTintMaskColours) and mml_vEyeSpecularParameters; the lashes
    /// (Eyelash: Eyelash0.psh, EyelashPnch.sta, blended, tested and not culled) with their diffuse alone. Both are lit
    /// by the figure's probe (and the eyeball by its lights); neither fogs nor takes mml_vTintColor (their listings
    /// name neither). A morph's `textures` (parameter name, texture) come before the object's.
    pub(super) fn eye_material(
        &mut self,
        object: &MaterialObject,
        textures: &[(String, String)],
        tint: Option<[Vec4; 10]>,
        lighting: &ObjectLighting,
    ) -> Handle<crate::render::material::character::DaoCharacter> {
        let lashes = object.pixel_shader == "eyelash0.psh";
        let mut params = self.character_params(object, lighting);
        let variant = if lashes {
            paragon_core::rendering::material_instance::EYELASH_VARIANT
        } else {
            paragon_core::rendering::material_instance::EYE_VARIANT
        };
        params.variant = Vec4::new(f32::from(variant), 0.0, f32::from(u8::from(lashes)), 0.0);
        if let Some(eye) = object
            .parameters
            .get("mml_veyespecularparameters")
            .and_then(|v| vector(v))
        {
            params.eye = eye;
        }
        let given = object.parameters.get("mml_vtintmaskcolours").and_then(|v| {
            let values: Vec<f32> = v.split_whitespace().filter_map(|n| n.parse().ok()).collect();
            (values.len() >= 40).then(|| std::array::from_fn(|i| Vec4::from_slice(&values[i * 4..])))
        });
        if let Some(tint) = tint.or(given) {
            params.tint_mask = tint;
        }
        let defaults = self.defaults;
        let mut texture = |slot: &str, fallback: &Handle<Image>| {
            textures
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(slot))
                .map(|(_, t)| t.as_str())
                .or_else(|| object.texture(slot))
                .and_then(|name| self.object_image(object, slot, name))
                .unwrap_or_else(|| object.default_texture(slot, defaults).unwrap_or(fallback).clone())
        };
        let decal = texture("mml_tdiffuse", &defaults.missing);
        let (tint_mask, normal_map, cornea) = if lashes {
            (
                defaults.black.clone(),
                defaults.flat_normal.clone(),
                defaults.flat_normal.clone(),
            )
        } else {
            (
                texture("mml_ttintmask", &defaults.black),
                texture("mml_tnormalmap", &defaults.flat_normal),
                texture("mml_tcorneanormalmap", &defaults.flat_normal),
            )
        };
        let face = crate::render::material::character::FaceMaps::none(defaults);
        let gore = self.gore_map();
        self.characters.add(crate::render::material::character::DaoCharacter {
            params,
            decal,
            tint_mask,
            normal_map,
            specular_mask: cornea,
            noise: defaults.black.clone(),
            reflection: defaults.black_cube.clone(),
            emissive: defaults.black.clone(),
            emotions_mask0: face.mask0,
            emotions_mask1: face.mask1,
            emotions_normal: face.normal,
            age_normal: face.age_normal,
            brow_stubble: face.brow_stubble,
            brow_stubble_normal: face.brow_stubble_normal,
            gore,
            remote_decal: self.defaults.white.clone(),
            state: object.draw,
            order: self.order(object),
            after_opaque: false,
        })
    }

    /// A figure part's uniform block: its lights, probe and ambient, the area's sun and fog, the
    /// object's parameters over Character.mat's defaults.
    fn character_params(
        &self,
        object: &MaterialObject,
        lighting: &ObjectLighting,
    ) -> crate::render::material::character::DaoCharacterParams {
        // g_vLightParams[4] is 0 in the unmodified game's figure draws (elgara-agent's capture on the
        // character-creation stage, 2026-10-19): a figure's ambient comes only from its probe, not
        // from the area's flat ambient colour.
        let mut params = crate::render::material::character::DaoCharacterParams::default();
        let lights: Vec<ObjectLight> = lighting
            .lamps
            .iter()
            .map(|&i| {
                let lamp = &self.lamps[i];
                ObjectLight {
                    position: bevy_space(lamp.at),
                    reach: lamp.radius,
                    colour: lamp.colour,
                }
            })
            .collect();
        params.set_lights(&lights);
        let parameter = |name: &str| object.parameters.get(name).map(String::as_str);
        if let Some(tint) = parameter("mml_vtintcolor").and_then(vector) {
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
        params.variant.x =
            f32::from(paragon_core::rendering::material_instance::character_variant(&object.pixel_shader).unwrap_or(0));
        params.variant.w = f32::from(u8::from(
            paragon_core::rendering::material_instance::character_emissive(&object.pixel_shader),
        ));
        params.variant.z = if object.writes_decal_alpha() { 1.0 } else { 0.0 };
        params.alpha_test = crate::render::state::AlphaTest::uniform(object.draw.alpha_test);
        params.family.x = f32::from(u8::from(paragon_core::rendering::material_instance::character_ch2(
            &object.pixel_shader,
        )));
        params.family.z = f32::from(u8::from(object.pixel_shader == "weapon1.psh"));
        if let Some((direction, colour)) = self.look.sun_char {
            params.sun_direction = bevy_space(direction).normalize_or_zero().extend(1.0);
            params.sun_color = colour.extend(1.0);
        }
        if let Some((colour, intensity, cap)) = self.look.fog {
            params.fog_colour = colour.extend(intensity * intensity);
            params.fog = Vec4::new(1.0 - cap, 1.0, 0.0, 0.0);
        }
        if let Some(probe) = lighting.probe.map(|i| &self.probes[i]) {
            for (row, v) in params.irradiance.iter_mut().zip(probe.irradiance.as_chunks::<4>().0) {
                *row = Vec4::from_array(*v);
            }
        }
        params
    }

    /// A material tinted as its family colours it, baked (convert.rs): HairAlpha.mat's hair cards
    /// from their packed texture, Face.mat's surfaces from their diffuse, age, tint mask and stubble
    /// textures, the mesh node's `own` parameters (a morph's, `apply_material_params`) in place of the .mao's: its
    /// textures (parameter name, texture), and its vectors and floats (`MaterialObject::with_own`). None for
    /// another family, or a texture that doesn't read.
    pub(super) fn tinted_material(
        &mut self,
        name: &str,
        look: &convert::FaceLook,
        own: &MorphNodeParameters,
        lighting: &ObjectLighting,
    ) -> Option<Handle<crate::render::material::character::DaoCharacter>> {
        let _phase = daolib_sys::profile::phase("tinted_material");
        let lower = name.to_ascii_lowercase();
        let key = lower.strip_suffix(".mao").unwrap_or(&lower).to_owned();
        let object = self.object(&key)?;
        let object = if own.is_empty() {
            object
        } else {
            Arc::new(object.with_own(own))
        };
        let textures: Vec<(String, String)> = own
            .iter()
            .filter_map(|((_, name), value)| match value {
                MorphValue::Texture(texture) => Some((name.clone(), texture.clone())),
                _ => None,
            })
            .collect();
        let textures = textures.as_slice();
        // The files its family bakes: a morph's own textures over the object's. A texture the install has none of
        // takes the figure to its untinted material, as one that did not read did.
        let file_of = |slot: &str| -> Option<String> {
            let own = textures
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(slot))
                .map(|(_, t)| t.as_str());
            own.or_else(|| object.texture(slot)).map(|t| {
                if t.to_ascii_lowercase().ends_with(".dds") {
                    t.to_owned()
                } else {
                    format!("{t}.dds")
                }
            })
        };
        let wanted = |slot: &str| file_of(slot).filter(|f| self.install.has(f));
        let kind = match object.definition.as_str() {
            "hairalpha.mat" => Bake::Hair(wanted("mml_tpackedtexture")?),
            "eye.mat" if object.pixel_shader == "eye0.psh" => {
                // The eyeball by Eye0.psh's own port, its textures as stored; nothing is baked.
                wanted("mml_tdiffuse")?;
                wanted("mml_ttintmask")?;
                return Some(self.eye_material(&object, textures, Some(look.tint), lighting));
            }
            "face.mat" => Bake::Face {
                diffuse: wanted("mml_tdiffuse")?,
                mask: wanted("mml_ttintmask")?,
                age: wanted("mml_tagediffusemap"),
                stubble: wanted("mml_tbrowstubble"),
                emotions: [wanted("mml_temotionsmask0"), wanted("mml_temotionsmask1")],
                tattoo: wanted("mml_ttattoomask"),
            },
            _ => return None,
        };
        // Baked once for the figures alike (issue #93), on the pool, as stored for the character shader (the shader works
        // in the game's gamma space).
        let key = format!("{kind:?} {look:?}");
        let stored = match self.cache.bakes.get(&key) {
            Some(made) => {
                if daolib_sys::profile::enabled() {
                    REUSED_BAKES.lock().unwrap().push(made.id());
                }
                made.clone()
            }
            None => {
                let made = self.bake(kind, look);
                self.cache.bakes.insert(key, made.clone());
                made
            }
        };
        let normal_map = textures
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case("mml_tnormalmap"))
            .map(|(_, t)| t.as_str())
            .or_else(|| object.texture("mml_tnormalmap"))
            .and_then(|t| self.object_image(&object, "mml_tnormalmap", t))
            .unwrap_or_else(|| self.defaults.flat_normal.clone());
        let mut params = self.character_params(&object, lighting);
        // Face.mat's skin is drawn by Face0.psh's lighting (variant 4), and a lower head's by Face2.psh's, which is
        // Face0's with the vertex's normal (`family.x` 1: shaders/dao_character.wesl); the rest as a figure.
        params.variant.x = if object.definition == "face.mat" { 4.0 } else { 2.0 };
        if object.pixel_shader == "face2.psh" {
            params.family.x = 1.0;
        }
        if let Some(scatter) = object.parameters.get("g_vscatterdata").and_then(|v| vector(v)) {
            params.scatter = scatter;
        }
        if let Some(rim) = object.parameters.get("g_frimpower").and_then(|v| v.trim().parse().ok()) {
            params.face.x = rim;
        }
        if let Some(base) = object
            .parameters
            .get("g_fbasemultiplier")
            .and_then(|v| v.trim().parse().ok())
        {
            params.face.y = base;
        }
        params.variant.y = 0.0;
        let mut decal = stored;
        let mut noise = self.defaults.black.clone();
        let mut tint_mask = self.defaults.black.clone();
        let mut maps = crate::render::material::character::FaceMaps::none(self.defaults);
        if object.definition == "face.mat" {
            // Face0.psh's two emotion masks and the emotions' normal map, which the face animation's weights
            // (mml_fEmotionsMapWeight) bring up as it plays; the age normal map, and the brow and stubble texture
            // and its normal map, which the age and facial hair weights blend into the normal (face0.psh.asm lines
            // 103-109 and 115-116); Face.mat's defaults black and flat.
            let own = |slot: &str| {
                textures
                    .iter()
                    .find(|(n, _)| n.eq_ignore_ascii_case(slot))
                    .map(|(_, t)| t.clone())
                    .or_else(|| object.texture(slot).map(str::to_owned))
            };
            for (slot, map) in [
                ("mml_temotionsmask0", &mut maps.mask0),
                ("mml_temotionsmask1", &mut maps.mask1),
                ("mml_temotionsnormal", &mut maps.normal),
                ("mml_tagenormalmap", &mut maps.age_normal),
                ("mml_tbrowstubble", &mut maps.brow_stubble),
                ("mml_tbrowstubblenormal", &mut maps.brow_stubble_normal),
            ] {
                if let Some(image) = own(slot).and_then(|t| self.object_image(&object, slot, &t)) {
                    *map = image;
                }
            }
            params.facial_hair = look.facial_hair_weights;
            params.age_normal = [look.age[3], look.age[4], look.age[5]];
            if let Some(exponents) = object.parameters.get("g_vspecularexponents") {
                let values: Vec<f32> = exponents.split_whitespace().filter_map(|v| v.parse().ok()).collect();
                if values.len() >= 12 {
                    params.specular_exponents = std::array::from_fn(|i| Vec4::from_slice(&values[i * 4..]));
                }
            }
            // Face0.psh's smpBeckmann in the noise slot, and the tint mask (its red sets the roughness).
            let beckmann = object.texture("mml_tbeckmann").unwrap_or("beckmann");
            if let Some(beckmann) = self.object_image(&object, "mml_tbeckmann", beckmann) {
                noise = beckmann;
            }
            if let Some(mask) = textures
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case("mml_ttintmask"))
                .map(|(_, t)| t.as_str())
                .or_else(|| object.texture("mml_ttintmask"))
                .and_then(|t| self.object_image(&object, "mml_ttintmask", t))
            {
                tint_mask = mask;
            }
        }
        // A hair card is drawn by Hair0.psh's own port (variant 3): its packed texture as stored,
        // its tint noise, the tint and the hair parameters.
        if object.definition == "hairalpha.mat" {
            params.variant.x = f32::from(paragon_core::rendering::material_instance::HAIR_VARIANT);
            // Passes 1 and 2, the cards' solid cores (the shader cuts the rest); the edges are `hair_edges`' draw.
            params.variant.y = 0.0;
            if object.pixel_shader == "hair2.psh" {
                // HairAlpha.mat's LOD2 and LOD3: Hair2.psh in one pass by Character.sta, opaque and untested.
                params.variant.x = f32::from(paragon_core::rendering::material_instance::HAIR2_VARIANT);
            }
            params.tint_mask = look.tint;
            if let Some(hair) = object.parameters.get("mml_vhairparameters").and_then(|v| vector(v)) {
                params.hair = hair;
            }
            let own = |slot: &str| {
                textures
                    .iter()
                    .find(|(n, _)| n.eq_ignore_ascii_case(slot))
                    .map(|(_, t)| t.clone())
                    .or_else(|| object.texture(slot).map(str::to_owned))
            };
            // A slot the .mao leaves empty takes HairAlpha.mat's Default_Missing, flat grey (an L3 hair names
            // neither; DAOLib dev/CHARACTERS.md, 9dfe1ce); the engine falls back to the material's default for a texture the
            // .mao lacks (`MaterialObject::ApplyParamDefaults` 0x005028C0: `HasTextureParameter` 0x00502955, then
            // `SetTextureParameterByName` 0x0050297C with the declared default's name; run by `ApplyMaterialDefaults` 0x00502BB0).
            decal = own("mml_tpackedtexture")
                .and_then(|t| self.object_image(&object, "mml_tpackedtexture", &t))
                .unwrap_or_else(|| self.defaults.missing.clone());
            noise = own("mml_ttintnoise")
                .and_then(|t| self.object_image(&object, "mml_ttintnoise", &t))
                .unwrap_or_else(|| self.defaults.missing.clone());
        }
        let gore = self.gore_map();
        let character = self.characters.add(crate::render::material::character::DaoCharacter {
            params,
            decal,
            tint_mask,
            normal_map,
            specular_mask: self.defaults.specular_mask.clone(),
            noise,
            reflection: self.defaults.black_cube.clone(),
            emissive: self.defaults.black.clone(),
            emotions_mask0: maps.mask0,
            emotions_mask1: maps.mask1,
            emotions_normal: maps.normal,
            age_normal: maps.age_normal,
            brow_stubble: maps.brow_stubble,
            brow_stubble_normal: maps.brow_stubble_normal,
            gore,
            remote_decal: self.defaults.white.clone(),
            state: object.draw,
            order: self.order(&object),
            after_opaque: false,
        });
        Some(character)
    }

    /// For a hair card's material (Hair0.psh, drawn first as HairAlpha.mat's pass 1, the depth of its solid core), the
    /// materials of its passes 2 to 4, each the same shader and values under its own state (HairAlphaPass2.sta: colour
    /// where the depth is equal, no write; Pass3: the back faces blended, no write; Pass4: the front faces blended, depth
    /// written), drawn in that order: pass 2 after the opaque phase (`after_opaque`), and the sort key one metre a pass.
    /// A child entity draws each (the caller).
    pub(super) fn hair_passes(
        &mut self,
        core: &Handle<crate::render::material::character::DaoCharacter>,
        later: &[crate::render::state::Draw],
    ) -> Vec<Handle<crate::render::material::character::DaoCharacter>> {
        let Some(first) = self.characters.get(core).cloned() else {
            return Vec::new();
        };
        if first.params.variant.x != f32::from(paragon_core::rendering::material_instance::HAIR_VARIANT) {
            return Vec::new();
        }
        later
            .iter()
            .enumerate()
            .map(|(at, state)| {
                let mut pass = first.clone();
                pass.state = *state;
                pass.params.alpha_test = crate::render::state::AlphaTest::uniform(state.alpha_test);
                pass.order = first.order + (at + 1) as f32;
                pass.after_opaque = at == 0;
                self.characters.add(pass)
            })
            .collect()
    }
}
