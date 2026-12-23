//! The materials of a figure's parts: the character shader's, the eye's, the tinted bakes and the hair's passes.

use crate::convert;
use crate::render::lights::figure_light_colour;
use crate::render::material::{
    DefaultTextures,
    character::{CharacterLightData, DaoCharacter, DaoCharacterParams, FaceMaps},
    vector,
};
use crate::render::render_path::AreaLook;
use crate::world::level::lights::{FigureLightRole, LevelLamp, ObjectLighting};
use crate::world::level::loader::Loader;
use crate::world::level::material_object::MaterialObject;
use crate::world::level::model_tree::{MorphNodeParameters, MorphValue};
use crate::world::level::pictures::FaceBake;
use crate::world::level::surface_materials::{PbrMaps, PbrSlots, sun_uniforms};
use bevy::prelude::*;
use paragon_core::rendering::material_instance::{CLOTH_VARIANT, character_supports_pbr, character_variant, pbr_stem};
use std::borrow::Cow;

struct CharacterTextures {
    decal: Handle<Image>,
    tint_mask: Handle<Image>,
    normal_map: Handle<Image>,
    specular_mask: Handle<Image>,
    noise: Handle<Image>,
    reflection: Handle<Image>,
    emissive: Handle<Image>,
}

fn vector_array<const N: usize>(text: &str) -> Option<[Vec4; N]> {
    let mut values = text.split_whitespace().filter_map(|n| n.parse::<f32>().ok());
    let mut vectors = [Vec4::ZERO; N];
    for vector in &mut vectors {
        *vector = Vec4::new(values.next()?, values.next()?, values.next()?, values.next()?);
    }
    Some(vectors)
}

pub(super) fn set_character_lamps(params: &mut DaoCharacterParams, lamps: &[LevelLamp], lighting: &ObjectLighting) {
    let points: Vec<_> = lighting
        .lamps
        .iter()
        .enumerate()
        .map(|(slot, &i)| {
            let lamp = &lamps[i];
            let role = lighting
                .figure_roles
                .get(slot)
                .copied()
                .unwrap_or(if lamp.is_static && slot < 3 {
                    FigureLightRole::BaseAuthored
                } else {
                    FigureLightRole::LinearExtra
                });
            CharacterLightData {
                pos_reach: crate::coords::to_bevy(lamp.at).extend(lamp.radius),
                color: figure_light_colour(lamp.colour, 1.0, role),
            }
        })
        .collect();
    params.set_character_lights(&points);
}

/// Uniform block for a [`DaoCharacter`] draw from a resolved [`MaterialObject`], shared by [`Loader::character_params`]
/// and standalone surface-material callers (`EffectMeshMode::All`).
pub(super) fn build_character_params(object: &MaterialObject, detail: i32, look: &AreaLook) -> DaoCharacterParams {
    // g_vLightParams[4] is 0 in the unmodified game's figure draws (elgara-agent's capture on the
    // character-creation stage, 2026-10-19): a figure's ambient comes only from its probe, not
    // from the area's flat ambient colour.
    let mut params = DaoCharacterParams::default();
    let detail_base = crate::render::lights::detail_ambient(detail);
    params.ambient = crate::render::frame_space::sanitize_authored_rgb(detail_base).extend(1.0);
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
    if let Some((direction, colour)) = sun_uniforms(look.sun_char) {
        (params.sun_direction, params.sun_color) = (direction, colour);
    }
    // Level figures always sample the level's fog row so dynamic `SetAtmosphere` and cutscene `SetFogOverride`
    // reach characters even in areas that loaded without fog; portraits/paperdolls override this to `FogScene::None`
    // (`ui/portrait/rig.rs::light`), and the party picker rewrites `Level` to `PickerStage`.
    params.fog_scene = crate::render::material::scene_fog::FogScene::Level.uniform();
    params
}

fn assemble_character(
    object: &MaterialObject,
    params: DaoCharacterParams,
    textures: CharacterTextures,
    face: FaceMaps,
    gore: Handle<Image>,
    defaults: &DefaultTextures,
) -> DaoCharacter {
    DaoCharacter {
        origin: None,
        params,
        decal: textures.decal,
        tint_mask: textures.tint_mask,
        normal_map: textures.normal_map,
        specular_mask: textures.specular_mask,
        noise: textures.noise,
        reflection: textures.reflection,
        emissive: textures.emissive,
        emotions_mask0: face.mask0,
        emotions_mask1: face.mask1,
        emotions_normal: face.normal,
        age_normal: face.age_normal,
        brow_stubble: face.brow_stubble,
        brow_stubble_normal: face.brow_stubble_normal,
        gore,
        remote_decal: defaults.white.clone(),
        state: object.draw,
        order: object.orders.base,
        orders: object.orders,
        after_opaque: false,
    }
}

/// Assembles a [`DaoCharacter`] for a Character / Cloth / Weapon shader from a resolved [`MaterialObject`], shared by
/// [`Loader::character_material`] and standalone surface-material callers (`EffectMeshMode::All`). The maps of `pbr`,
/// where the player has them, take the stock ones' bindings, and the face's unused slots keep what the shader still
/// needs of the stock maps.
pub(super) fn build_character_material(
    object: &MaterialObject,
    mut params: DaoCharacterParams,
    reflection: Handle<Image>,
    gore: Handle<Image>,
    defaults: &DefaultTextures,
    pbr: Option<PbrMaps>,
    mut load_texture: impl FnMut(&MaterialObject, &str, &str) -> Option<Handle<Image>>,
) -> DaoCharacter {
    let mut texture = |slot: &str, fallback: &Handle<Image>| {
        object
            .texture(slot)
            .and_then(|name| load_texture(object, slot, name))
            .unwrap_or_else(|| object.default_texture(slot, defaults).unwrap_or(fallback).clone())
    };
    let mut decal = texture("mml_tdiffuse", &defaults.missing);
    let tint_mask = texture("mml_ttintmask", &defaults.black);
    let mut normal_map = texture("mml_tnormalmap", &defaults.flat_normal);
    let mut specular_mask = texture("mml_tspecularmask", &defaults.specular_mask);
    let emissive = if paragon_core::rendering::material_instance::character_emissive(&object.pixel_shader) {
        texture("mml_temissivemask", &defaults.black)
    } else {
        defaults.black.clone()
    };
    // Cloth.mat (Cloth1.psh) and Weapon.mat (Weapon1.psh): the heraldry map (smpHeraldry, Default_Black) in the
    // noise slot, which only hair reads besides. Weapon.mat's (SM3 Weapon1.psh pass) is `mml_tHeraldryMap` Default
    // = "Default_Black", as Cloth.mat's is (materials.erf); the default is applied as
    // `MaterialObject::ApplyParamDefaults` 0x005028C0 gives.
    let cloth = params.variant.x == f32::from(paragon_core::rendering::material_instance::CLOTH_VARIANT);
    let noise = (cloth || object.pixel_shader == "weapon1.psh")
        .then(|| object.texture("mml_theraldrymap"))
        .flatten()
        .and_then(|name| load_texture(object, "mml_theraldrymap", name))
        .unwrap_or_else(|| defaults.black.clone());
    // Cloth.mat's tint array as the object gives it, else the definition's default.
    if cloth
        && let Some(tint) = object
            .parameters
            .get("mml_vtintmaskcolours")
            .and_then(|v| vector_array(v))
    {
        params.tint_mask = tint;
    }
    let mut face_maps = FaceMaps::none(defaults);
    if let Some(maps) = pbr {
        let variant = character_variant(&object.pixel_shader);
        params.family.w = if maps.mask.is_some() { 2.0 } else { 1.0 };
        let native_highlight = std::mem::replace(&mut specular_mask, maps.orm);
        let native_normal = match maps.normal {
            Some((normal, layout)) => {
                params.misc.w = f32::from(layout as u8);
                std::mem::replace(&mut normal_map, normal)
            }
            None => normal_map.clone(),
        };
        let native_alpha = object.writes_decal_alpha();
        let native_diffuse = if native_alpha {
            // The stock diffuse and its mips stay bound for coverage, which the prepass and shadows read too.
            face_maps.mask1 = maps.base;
            None
        } else {
            Some(std::mem::replace(&mut decal, maps.base))
        };
        let native_floor = variant == Some(1) && maps.mask.is_some();
        if matches!(variant, Some(0 | 5 | CLOTH_VARIANT)) || native_floor {
            // The tint and the authored reflectance floor use the stock diffuse and highlight.
            face_maps.mask0 = native_highlight;
            if let Some(diffuse) = native_diffuse {
                face_maps.mask1 = diffuse;
            }
            if variant == Some(0) {
                face_maps.normal = native_normal;
            }
        }
        if let Some(mask) = maps.mask {
            face_maps.age_normal = mask;
        }
    }
    assemble_character(
        object,
        params,
        CharacterTextures {
            decal,
            tint_mask,
            normal_map,
            specular_mask,
            noise,
            reflection,
            emissive,
        },
        face_maps,
        gore,
        defaults,
    )
}

/// Assembles a [`DaoCharacter`] for `Eye.mat` (`Eye0.psh` / `Eyelash0.psh`), shared by [`Loader::eye_material`] and
/// standalone surface-material callers (`EffectMeshMode::All`).
pub(super) fn build_eye_material<'a>(
    object: &MaterialObject,
    mut params: DaoCharacterParams,
    own_texture: impl Fn(&str) -> Option<&'a str>,
    tint: Option<[Vec4; 10]>,
    gore: Handle<Image>,
    defaults: &DefaultTextures,
    mut load_texture: impl FnMut(&MaterialObject, &str, &str) -> Option<Handle<Image>>,
) -> DaoCharacter {
    let lashes = object.pixel_shader == "eyelash0.psh";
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
    if let Some(tint) = tint.or_else(|| {
        object
            .parameters
            .get("mml_vtintmaskcolours")
            .and_then(|v| vector_array(v))
    }) {
        params.tint_mask = tint;
    }
    let mut texture = |slot: &str, fallback: &Handle<Image>| {
        own_texture(slot)
            .or_else(|| object.texture(slot))
            .and_then(|name| load_texture(object, slot, name))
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
    assemble_character(
        object,
        params,
        CharacterTextures {
            decal,
            tint_mask,
            normal_map,
            specular_mask: cornea,
            noise: defaults.black.clone(),
            reflection: defaults.black_cube.clone(),
            emissive: defaults.black.clone(),
        },
        FaceMaps::none(defaults),
        gore,
        defaults,
    )
}

impl Loader<'_> {
    /// The authored maps for a figure's part. Cloth can also keep its stock diffuse.
    fn character_pbr(&mut self, key: &str, object: &MaterialObject) -> Option<PbrMaps> {
        if !character_supports_pbr(&object.pixel_shader) {
            return None;
        }
        let diffuse = object.texture("mml_tdiffuse")?.to_ascii_lowercase();
        let cloth = character_variant(&object.pixel_shader) == Some(CLOTH_VARIANT);
        let stem = pbr_stem(key, &diffuse);
        let mut maps = self.pbr_maps(stem, object, PbrSlots::MESH, cloth.then_some(diffuse.as_str()))?;
        maps.mask = self.pbr_mask(stem, object, "mml_ttintmask");
        Some(maps)
    }

    /// The game's character shader for a figure's part (material.rs's DaoCharacter): its textures
    /// as stored, the figure's lights (`lighting`'s lamps are its fills), its probe and ambient,
    /// the area's sun and fog, the object's parameters over Character.mat's defaults.
    pub(super) fn character_material(
        &mut self,
        key: &str,
        object: &MaterialObject,
        lighting: &ObjectLighting,
    ) -> Handle<DaoCharacter> {
        let _phase = paragon_assets::profile::phase("character_material");
        let pbr = self.character_pbr(key, object);
        let material = self.lit_character(object, lighting, pbr);
        self.characters.add(material)
    }

    /// Whether the install has PBR maps for the held item `item` itself.
    pub(super) fn has_item_maps(&self, item: &str) -> bool {
        self.install.has(&format!("{item}_pbr_base.dds")) && self.install.has(&format!("{item}_pbr_orm.dds"))
    }

    /// The material of the mesh material `name` with the PBR maps of the held item `item`, in place of those of its
    /// diffuse texture, which other items may share. Every weapon and shield of the game has one texture, so the
    /// item's name says which maps are meant. The maps hold the item's final colours: no material tier dyes them.
    pub(super) fn item_material(
        &mut self,
        name: &str,
        item: &str,
        lighting: &ObjectLighting,
    ) -> Option<Handle<DaoCharacter>> {
        let lower = name.to_ascii_lowercase();
        let object = self.object(lower.strip_suffix(".mao").unwrap_or(&lower))?;
        if !character_supports_pbr(&object.pixel_shader) {
            return None;
        }
        let mut maps = self.pbr_maps(item, &object, PbrSlots::MESH, None)?;
        maps.mask = self.pbr_mask(item, &object, "mml_ttintmask");
        let mut material = self.lit_character(&object, lighting, Some(maps));
        material.tint_mask = self.defaults.black_zero.clone();
        Some(self.characters.add(material))
    }

    fn lit_character(
        &mut self,
        object: &MaterialObject,
        lighting: &ObjectLighting,
        pbr: Option<PbrMaps>,
    ) -> DaoCharacter {
        let params = self.character_params(object, lighting);
        let reflection = self.probe_cube(lighting);
        let gore = self.gore_map();
        let defaults = self.defaults;
        build_character_material(object, params, reflection, gore, defaults, pbr, |object, slot, name| {
            self.object_image(object, slot, name)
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
    ) -> Handle<DaoCharacter> {
        self.eye_material_with(
            object,
            |slot| {
                textures
                    .iter()
                    .find(|(name, _)| name.eq_ignore_ascii_case(slot))
                    .map(|(_, texture)| texture.as_str())
            },
            tint,
            lighting,
        )
    }

    fn eye_material_with<'a>(
        &mut self,
        object: &MaterialObject,
        own_texture: impl Fn(&str) -> Option<&'a str>,
        tint: Option<[Vec4; 10]>,
        lighting: &ObjectLighting,
    ) -> Handle<DaoCharacter> {
        let params = self.character_params(object, lighting);
        let gore = self.gore_map();
        let defaults = self.defaults;
        let material = build_eye_material(
            object,
            params,
            own_texture,
            tint,
            gore,
            defaults,
            |object, slot, name| self.object_image(object, slot, name),
        );
        self.characters.add(material)
    }

    fn add_character(
        &mut self,
        object: &MaterialObject,
        params: DaoCharacterParams,
        textures: CharacterTextures,
        face: FaceMaps,
    ) -> Handle<DaoCharacter> {
        let gore = self.gore_map();
        let material = assemble_character(object, params, textures, face, gore, self.defaults);
        self.characters.add(material)
    }

    /// A figure part's uniform block: its lights, probe and ambient, the area's sun and fog, the
    /// object's parameters over Character.mat's defaults.
    fn character_params(&self, object: &MaterialObject, lighting: &ObjectLighting) -> DaoCharacterParams {
        let mut params = build_character_params(object, self.definitions.detail(), &self.look);
        set_character_lamps(&mut params, &self.lamps, lighting);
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
    ) -> Option<Handle<DaoCharacter>> {
        let _phase = paragon_assets::profile::phase("tinted_material");
        let lower = name.to_ascii_lowercase();
        let key = lower.strip_suffix(".mao").unwrap_or(&lower);
        let object = self.object(key)?;
        let own_texture = |slot: &str| {
            own.iter().find_map(|((_, name), value)| match value {
                MorphValue::Texture(texture) if name.eq_ignore_ascii_case(slot) => Some(texture.as_str()),
                _ => None,
            })
        };
        let texture_name = |slot: &str| own_texture(slot).or_else(|| object.texture(slot));
        // A texture the install lacks takes the figure to its untinted material.
        let file_of = |slot: &str| {
            let name = texture_name(slot)?;
            let file = if name
                .as_bytes()
                .last_chunk::<4>()
                .is_some_and(|ext| ext.eq_ignore_ascii_case(b".dds"))
            {
                Cow::Borrowed(name)
            } else {
                Cow::Owned(format!("{name}.dds"))
            };
            self.install.has(&file).then_some(file)
        };
        let wanted = |slot: &str| file_of(slot).map(Cow::into_owned);
        let with_parameters = || {
            own.values()
                .any(|value| !matches!(value, MorphValue::Texture(_)))
                .then(|| object.with_own(own))
        };
        let stored = match object.definition.as_str() {
            "hairalpha.mat" => None,
            "eye.mat" if object.pixel_shader == "eye0.psh" => {
                // The eyeball by Eye0.psh's own port, its textures as stored; nothing is baked.
                file_of("mml_tdiffuse")?;
                file_of("mml_ttintmask")?;
                let parameters = with_parameters();
                let object = parameters.as_ref().unwrap_or(&object);
                return Some(self.eye_material_with(object, own_texture, Some(look.tint), lighting));
            }
            "face.mat" => {
                let mut kind = FaceBake {
                    diffuse: wanted("mml_tdiffuse")?,
                    mask: wanted("mml_ttintmask")?,
                    age: wanted("mml_tagediffusemap"),
                    stubble: wanted("mml_tbrowstubble"),
                    emotions: [wanted("mml_temotionsmask0"), wanted("mml_temotionsmask1")],
                    tattoo: wanted("mml_ttattoomask"),
                };
                kind.skip_unused_layers(look);
                // Baked once for the figures alike (issue #93), on the pool, as stored for the character shader
                // (the shader works in the game's gamma space).
                let key = format!("{kind:?} {look:?}");
                let made = if let Some(made) = self.cache.bakes.get(&key) {
                    if paragon_assets::profile::enabled() && self.picture_stats.record_reused_bakes {
                        self.picture_stats.reused_bakes.push(made.id());
                    }
                    made.clone()
                } else {
                    let made = self.bake(key.clone(), kind, look);
                    self.cache.bakes.insert(key, made.clone());
                    made
                };
                Some(made)
            }
            _ => return None,
        };
        let parameters = with_parameters();
        let object = parameters.as_ref().unwrap_or(&object);
        let normal_map = texture_name("mml_tnormalmap")
            .and_then(|t| self.object_image(object, "mml_tnormalmap", t))
            .unwrap_or_else(|| self.defaults.flat_normal.clone());
        let mut params = self.character_params(object, lighting);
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
        let mut decal = stored.unwrap_or_else(|| self.defaults.missing.clone());
        let mut noise = self.defaults.black.clone();
        let mut tint_mask = self.defaults.black.clone();
        let mut maps = FaceMaps::none(self.defaults);
        if object.definition == "face.mat" {
            // Face0.psh's two emotion masks and the emotions' normal map, which the face animation's weights
            // (mml_fEmotionsMapWeight) bring up as it plays; the age normal map, and the brow and stubble texture
            // and its normal map, which the age and facial hair weights blend into the normal (face0.psh.asm lines
            // 103-109 and 115-116); Face.mat's defaults black and flat.
            for (slot, map) in [
                ("mml_temotionsmask0", &mut maps.mask0),
                ("mml_temotionsmask1", &mut maps.mask1),
                ("mml_temotionsnormal", &mut maps.normal),
                ("mml_tagenormalmap", &mut maps.age_normal),
                ("mml_tbrowstubble", &mut maps.brow_stubble),
                ("mml_tbrowstubblenormal", &mut maps.brow_stubble_normal),
            ] {
                if let Some(image) = texture_name(slot).and_then(|t| self.object_image(object, slot, t)) {
                    *map = image;
                }
            }
            params.facial_hair = look.facial_hair_weights;
            params.age_normal = [look.age[3], look.age[4], look.age[5]];
            // Face0.psh / Face2.psh multiply face specular by `lerp(1, mml_vTintMaskColours[9], tintMask.a)`.
            params.tint_mask = look.tint;
            if let Some(exponents) = object
                .parameters
                .get("g_vspecularexponents")
                .and_then(|v| vector_array(v))
            {
                params.specular_exponents = exponents;
            }
            // Face0.psh's smpBeckmann in the noise slot, and the tint mask (its red sets the roughness).
            let beckmann = object.texture("mml_tbeckmann").unwrap_or("beckmann");
            if let Some(beckmann) = self.object_image(object, "mml_tbeckmann", beckmann) {
                noise = beckmann;
            }
            if let Some(mask) =
                texture_name("mml_ttintmask").and_then(|t| self.object_image(object, "mml_ttintmask", t))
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
            // A slot the .mao leaves empty takes HairAlpha.mat's Default_Missing as linear neutral 0.5 (no sRGB
            // decoding on DX9; an L3 hair names neither; `MaterialObject::ApplyParamDefaults` 0x005028C0).
            decal = texture_name("mml_tpackedtexture")
                .and_then(|t| self.object_image(object, "mml_tpackedtexture", t))
                .unwrap_or_else(|| self.defaults.gray50.clone());
            noise = texture_name("mml_ttintnoise")
                .and_then(|t| self.object_image(object, "mml_ttintnoise", t))
                .unwrap_or_else(|| self.defaults.gray50.clone());
        }
        Some(self.add_character(
            object,
            params,
            CharacterTextures {
                decal,
                tint_mask,
                normal_map,
                specular_mask: self.defaults.specular_mask.clone(),
                noise,
                reflection: self.defaults.black_cube.clone(),
                emissive: self.defaults.black.clone(),
            },
            maps,
        ))
    }

    /// For a hair card's material (Hair0.psh, drawn first as HairAlpha.mat's pass 1, the depth of its solid core), the
    /// materials of its passes 2 to 4, each the same shader and values under its own state (HairAlphaPass2.sta: colour
    /// where the depth is equal, no write; Pass3: the back faces blended, no write; Pass4: the front faces blended,
    /// depth written), drawn in that order: pass 2 after the opaque phase (`after_opaque`), and the sort key one metre
    /// a pass. A child entity draws each (the caller).
    pub(super) fn hair_passes(
        &mut self,
        core: &Handle<DaoCharacter>,
        later: &[crate::render::state::Draw],
    ) -> Vec<Handle<DaoCharacter>> {
        if later.is_empty()
            || self.characters.get(core).is_none_or(|first| {
                first.params.variant.x != f32::from(paragon_core::rendering::material_instance::HAIR_VARIANT)
            })
        {
            return Vec::new();
        }
        later
            .iter()
            .enumerate()
            .map(|(at, state)| {
                let mut pass = self.characters.get(core).expect("hair core material").clone();
                pass.state = *state;
                pass.params.alpha_test = crate::render::state::AlphaTest::uniform(state.alpha_test);
                pass.order += (at + 1) as f32;
                pass.after_opaque = at == 0;
                self.characters.add(pass)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::material::DefaultTextures;
    use crate::world::level::drawing::DrawAssets;
    use crate::world::level::lights::LevelProbe;
    use crate::world::level::material_object::resolve_material_object_tests::loader_world;
    use crate::world::level::{Install, MaterialDefinitions};
    use bevy::ecs::system::RunSystemOnce;
    use bevy::render::render_resource::{TextureFormat, TextureViewDimension};
    use std::sync::Arc;

    #[test]
    fn oghren_heavy_dwarven_armour_binds_the_authored_material_and_probe() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let definitions = Arc::new(paragon_assets::Materials::open(&crate::test_support::game().unwrap()).unwrap());
        definitions.set_detail(3);
        let mut world = loader_world(install, definitions);
        world.insert_resource(crate::world::level::pictures::PictureStats::new(Some(0), true));
        world
            .run_system_once(
                |install: Res<Install>,
                 definitions: Res<MaterialDefinitions>,
                 defaults: Res<DefaultTextures>,
                 mut assets: DrawAssets| {
                    let mut loader = assets.scene_loader(&install.0, &definitions.0, &defaults, default());
                    let model = paragon_assets::Model::parse(&install.0.read("dm_arm_hvyd_0.mmh").unwrap()).unwrap();
                    let mesh = model
                        .nodes()
                        .into_iter()
                        .filter_map(|node| node.mesh)
                        .find(|mesh| mesh.material.eq_ignore_ascii_case("pm_arm_hvyd"))
                        .expect("heavy dwarven chest");
                    let object = loader.object(&mesh.material).unwrap();
                    assert_eq!(object.pixel_shader, "ch1armtnt.psh");
                    assert_eq!(
                        object
                            .texture("mml_tspecularmask")
                            .unwrap()
                            .to_ascii_lowercase()
                            .trim_end_matches(".dds"),
                        "pm_arm_hvyd_0s"
                    );
                    let mask =
                        paragon_formats::dds::decode(&install.0.read("pm_arm_hvyd_0s.dds").unwrap(), 512).unwrap();
                    let shoulder = (437 * mask.width as usize + 264) * 4;
                    assert_eq!(mask.rgba[shoulder + 3], 43);
                    let probe = "brc100d_probe_7e";
                    let cube = paragon_assets::Cube::decode(&install.0.read(&format!("{probe}.dds")).unwrap()).unwrap();
                    let image = convert::cube_image(&cube, false);
                    assert_eq!(image.texture_descriptor.format, TextureFormat::Rgba8Unorm);
                    assert_eq!(image.texture_descriptor.size.depth_or_array_layers, 6);
                    assert_eq!(image.texture_descriptor.mip_level_count, 9);
                    assert_eq!(
                        image.texture_view_descriptor.unwrap().dimension,
                        Some(TextureViewDimension::Cube)
                    );
                    let pixels = image.data.unwrap();
                    assert!(pixels.as_chunks::<4>().0.iter().any(|p| p[0] != 0));
                    assert!(pixels.iter().eq(cube.faces.iter().flatten().flatten()));
                    loader.probes.push(LevelProbe {
                        at: Vec3::ZERO,
                        irradiance: [0.; 48],
                        cube: probe.to_owned(),
                        room: None,
                    });
                    for index in [None, Some(0)] {
                        let lighting = ObjectLighting {
                            probe: index,
                            ..default()
                        };
                        let handle = loader.character_material(&mesh.material, &object, &lighting);
                        let material = loader.characters.get(&handle).unwrap();
                        assert_eq!(material.params.variant.x, 0.);
                        assert_eq!(material.params.misc.y, 1.);
                        assert_eq!(material.params.falloff, Vec4::new(0.6, 11., 1.5, 1.5));
                        assert_eq!(material.reflection == defaults.black_cube, index.is_none());
                    }
                },
            )
            .unwrap();
    }

    /// An item's own maps are drawn in their final colours, and an item without them has no material of its own.
    #[test]
    fn a_held_item_with_its_own_maps_is_not_dyed() {
        let Some(game) = crate::test_support::game() else {
            return;
        };
        let cache = std::env::temp_dir().join("paragon-index");
        let install = Arc::new(paragon_assets::Index::build(&game, None, Some(&cache)).unwrap());
        // One RGBA texel under a DDS header: its size, flags, height and width, then the pixel format.
        let mut texel = b"DDS ".to_vec();
        texel.resize(128, 0);
        for (at, value) in [
            (4, 124_u32),
            (8, 0x1007),
            (12, 1),
            (16, 1),
            (76, 32),
            (80, 0x41),
            (88, 32),
            (92, 0xff),
            (96, 0xff00),
            (100, 0x00ff_0000),
            (104, 0xff00_0000),
            (108, 0x1000),
        ] {
            texel[at..at + 4].copy_from_slice(&value.to_le_bytes());
        }
        texel.extend([40, 80, 120, 255]);
        for map in ["base", "orm"] {
            install.add_virtual_file("test", &format!("gen_im_wep_mel_lsw_rev_pbr_{map}.dds"), texel.clone());
        }
        let definitions = Arc::new(paragon_assets::Materials::open(&game).unwrap());
        let mut world = loader_world(install, definitions);
        world.insert_resource(crate::world::level::pictures::PictureStats::new(Some(0), true));
        let undyed = world.resource_mut::<Assets<Image>>().add(Image::default());
        world.resource_mut::<DefaultTextures>().black_zero = undyed.clone();
        world
            .run_system_once(
                move |install: Res<Install>,
                      definitions: Res<MaterialDefinitions>,
                      defaults: Res<DefaultTextures>,
                      mut assets: DrawAssets| {
                    let mut loader = assets.scene_loader(&install.0, &definitions.0, &defaults, default());
                    let lighting = ObjectLighting::default();
                    let name = "W_LSW_LS05a_0.mao";
                    let object = loader.object("w_lsw_ls05a_0").unwrap();
                    let shared = loader.character_material("w_lsw_ls05a_0", &object, &lighting);
                    let shared = loader.characters.get(&shared).unwrap();
                    assert_eq!(shared.params.family.w, 0.0);
                    assert_ne!(shared.tint_mask, undyed);

                    assert!(loader.has_item_maps("gen_im_wep_mel_lsw_rev"));
                    let own = loader.item_material(name, "gen_im_wep_mel_lsw_rev", &lighting).unwrap();
                    let own = loader.characters.get(&own).unwrap();
                    assert_eq!(own.params.family.w, 1.0);
                    assert_eq!(own.tint_mask, undyed);

                    assert!(!loader.has_item_maps("gen_im_wep_mel_lsw_hro"));
                    assert!(
                        loader
                            .item_material(name, "gen_im_wep_mel_lsw_hro", &lighting)
                            .is_none()
                    );
                },
            )
            .unwrap();
    }
}
