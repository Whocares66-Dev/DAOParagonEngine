//! Sprite and distortion material variants, including trails and user colour overrides.

use super::{
    VfxAssets, VfxMaterial,
    mao::{LoadedMao, load_mao_pass, load_mao_pass_at},
    set_variation_tint,
};
use crate::render::frame_space::sanitize_authored_rgba;
use crate::render::material::{
    distortion::{DaoDistortion, DaoDistortionParams, DistortionKind},
    effects::{DaoVfx, DaoVfxParams, SoftFade},
    scene_fog::FogScene,
};
use crate::render::vfx::asset::EffectLibrary;
use bevy::prelude::*;
use paragon_assets::Emitter;

/// A weapon trail's resolved Pass 0 sprite material and optional Pass 1 volume distortion material.
pub(crate) struct TrailMaterials {
    pub(crate) sprite: Handle<DaoVfx>,
    pub(crate) distortion: Option<Handle<DaoDistortion>>,
}

fn distortion_params(loaded: &LoadedMao, contact_sheet: Vec4) -> DaoDistortionParams {
    DaoDistortionParams {
        params: Vec4::new(
            loaded.float("mml_fdistortion_magnitude", 5.0),
            loaded.float("mml_fdistortion_invert", 1.0),
            loaded.float("mml_fdistortion_fade_distance", 50.0).max(1e-3),
            loaded.float("mml_fdistortion_fade_multiplier", 0.0),
        ),
        contact_sheet,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SpriteFamily {
    /// `vfx0.psh`, `vfx0_atm.psh`, `vfx0_dba.psh`, `sm2_vfx0_dba.psh`, `vfx0_alt.psh`, `vfx0_volumetexture.psh`:
    /// fogged colour * user_colour, alpha * user_colour.a.
    Blend,
    /// `vfx0_addv.psh`, `vfx0_addv_alt.psh`, `vfx0_vt_addv.psh`:
    /// unfogged additive with `min(a, max(r, g, b))` and HDR radiance gain.
    Addv,
    /// `sm2_vfx0.psh`: unfogged colour * user_colour (graphics detail 0).
    Unfogged,
}

impl SpriteFamily {
    const fn shader_code(self) -> f32 {
        match self {
            Self::Blend => 0.0,
            Self::Addv => 1.0,
            Self::Unfogged => 2.0,
        }
    }
}

/// Decoded sprite shader capabilities for a resolved `VFX.mat` pass pixel shader.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct SpriteShader {
    pub(super) family: SpriteFamily,
    pub(super) volume: bool,
    pub(super) depth_bias_alpha: bool,
}

/// Classifies a `VFX.mat` sprite pixel shader (already lowercased, with or without `sm2_` normalization).
pub(super) fn sprite_shader(pixel: &str) -> Option<SpriteShader> {
    let normalized = paragon_core::rendering::material_instance::family_shader(pixel);
    match normalized {
        "vfx0.psh" | "vfx0_atm.psh" | "vfx0_alt.psh" => Some(SpriteShader {
            family: SpriteFamily::Blend,
            volume: false,
            depth_bias_alpha: false,
        }),
        "vfx0_dba.psh" => Some(SpriteShader {
            family: SpriteFamily::Blend,
            volume: false,
            depth_bias_alpha: true,
        }),
        "sm2_vfx0.psh" => Some(SpriteShader {
            family: SpriteFamily::Unfogged,
            volume: false,
            depth_bias_alpha: false,
        }),
        "vfx0_addv.psh" | "vfx0_addv_alt.psh" => Some(SpriteShader {
            family: SpriteFamily::Addv,
            volume: false,
            depth_bias_alpha: false,
        }),
        "vfx0_volumetexture.psh" => Some(SpriteShader {
            family: SpriteFamily::Blend,
            volume: true,
            depth_bias_alpha: false,
        }),
        "vfx0_vt_addv.psh" => Some(SpriteShader {
            family: SpriteFamily::Addv,
            volume: true,
            depth_bias_alpha: false,
        }),
        _ => None,
    }
}

impl EffectLibrary {
    /// An emitter's material: its material object (`<MMHMaterialObject>.mao`; the library, a
    /// `.mal`, only lists its objects' names), its definition's pass for its semantic, and the
    /// family that draws it, by the pass's shaders. None for a family not drawn yet.
    #[expect(clippy::too_many_arguments, reason = "emitter material lookup parameters")]
    pub(crate) fn material(
        &mut self,
        install: &paragon_assets::Index,
        definitions: &paragon_assets::Materials,
        assets: &mut VfxAssets,
        emitter: &Emitter,
        mesh_emitter: bool,
        crust: bool,
        contact_sheet: Option<[f32; 4]>,
        tint: Option<Vec4>,
    ) -> Option<VfxMaterial> {
        if mesh_emitter {
            return self.mesh_particle(install, definitions, assets, emitter);
        }
        // Facing 2 (`WORLD_AXES`) lies flat in the horizontal ground plane (ground mist, water ripples,
        // spell rings). Character/weapon crusts (`crust`) and mesh-attached emitters (`attachment.is_some()`,
        // e.g. Flaming/Frost/Telekinetic Weapons and Health Poultice / Regeneration spawn-volume crusts) spawn
        // directly inside/around weapon or body meshes, where a 35 cm depth fade against those erases them.
        // Authored `_DBA` materials still use their own bias.
        let soft_fade = if emitter.orientation_behavior == 2 {
            SoftFade::Never
        } else if crust || emitter.attachment.is_some() {
            SoftFade::Worn
        } else {
            SoftFade::Scene
        };
        self.material_object(
            install,
            definitions,
            assets,
            &emitter.material,
            contact_sheet.map(|[columns, rows, frames, _]| Vec3::new(columns, rows, frames)),
            tint,
            emitter.use_variation_tint,
            soft_fade,
        )
    }

    /// An emitter's material with its `mml_vUserColorMultiplier` set to `value` (`SetParameter` 0x004F3F40 from
    /// `ObjectNodeEmitter::SetUserParameters` 0x005413E0, [`paragon_core::physics::object_node::set_user_parameters`]),
    /// in place of its own. A sprite family's is a copy of `material` made once per value (kept with the library's
    /// materials, so the area's fog reaches it); the distortion's draws no such parameter, and a mesh emitter's
    /// particles are not drawn with the node's instance (their batch overrides the material by its name, 0x0058346E),
    /// so both are as they were.
    pub(crate) fn with_user_colour(
        &mut self,
        assets: &mut VfxAssets,
        material: &VfxMaterial,
        value: Vec4,
    ) -> VfxMaterial {
        let VfxMaterial::Sprite {
            sprite: base,
            distortion,
        } = material
        else {
            return material.clone();
        };
        let key = format!("{:?}/user {:?}", base.id(), value.to_array().map(f32::to_bits));
        if let Some(Some(found)) = self.materials.get(&key) {
            return found.clone();
        }
        let Some(mut made) = assets.materials.get(base).cloned() else {
            return material.clone();
        };
        made.params.user_colour = sanitize_authored_rgba(value);
        let made = VfxMaterial::Sprite {
            sprite: assets.materials.add(made),
            distortion: distortion.clone(),
        };
        self.materials.insert(key, Some(made.clone()));
        made
    }

    /// A weapon trail's materials (trails.rs): Pass 0 of the sprite families (`Weapontrail.mat`'s Pass 0: `VFX0.vsh`
    /// and `VFX0.psh` under `DAEmtNorm2SC.sta`), plus Pass 1 (`DistortionWpnTrl.vsh` and `DistortionGeomVol.psh` under
    /// `Weapontrail.sta`) into the distortion mask when present.
    pub(crate) fn trail_material(
        &mut self,
        install: &paragon_assets::Index,
        definitions: &paragon_assets::Materials,
        assets: &mut VfxAssets,
        object: &str,
    ) -> Option<TrailMaterials> {
        let sprite = match self.material_object(
            install,
            definitions,
            assets,
            object,
            Some(Vec3::ONE),
            None,
            false,
            SoftFade::Scene,
        )? {
            VfxMaterial::Sprite { sprite, .. } => sprite,
            VfxMaterial::Distortion(_) | VfxMaterial::Mesh(..) => return None,
        };
        let distortion = self.trail_distortion(install, definitions, assets, object);
        Some(TrailMaterials { sprite, distortion })
    }

    /// Pass 1 of a weapon trail's material (`Weapontrail.mat`: `DistortionWpnTrl.vsh` + `DistortionGeomVol.psh`),
    /// sampling `mml_tDistortionVolume` (3D volume) and `mml_tDistortionModifiers` (2D).
    fn trail_distortion(
        &mut self,
        install: &paragon_assets::Index,
        definitions: &paragon_assets::Materials,
        assets: &mut VfxAssets,
        object: &str,
    ) -> Option<Handle<DaoDistortion>> {
        let object = object.to_ascii_lowercase();
        let key = format!("{object}/{}", definitions.detail());
        if let Some(found) = self.trail_distortions.get(&key) {
            return found.clone();
        }
        let made = load_mao_pass_at(install, definitions, &object, 1)
            .ok()
            .filter(|loaded| loaded.pixel == "distortiongeomvol.psh")
            .map(|loaded| {
                let (white_2d, white_3d) = self.blanks(&mut assets.images);
                let volume = loaded
                    .texture("mml_tDistortionVolume")
                    .and_then(|name| self.image(install, &mut assets.images, &name))
                    .unwrap_or(white_3d);
                let modifiers = loaded
                    .texture("mml_tDistortionModifiers")
                    .and_then(|name| self.image(install, &mut assets.images, &name))
                    .unwrap_or(white_2d);
                assets.distortions.add(DaoDistortion {
                    params: distortion_params(&loaded, Vec4::ZERO),
                    distortion: volume,
                    modifiers,
                    kind: DistortionKind::WeaponTrail,
                })
            });
        self.trail_distortions.insert(key, made.clone());
        made
    }

    /// Builds a screen-distortion pass (`DistortionGeom.psh`), shared by Pass 0 of `DADistortionMask.mat`, Pass 1 of
    /// two-pass `DistortionMaskDiffuse.mat` sprite emitters (`DistortionKind::Particle`), and Pass 1 of
    /// `DistortionMaskDiffuse.mat::VFXChunkyDistortionDiffuse` effect meshes (`DistortionKind::Geometry`).
    pub(super) fn distortion_pass(
        &mut self,
        install: &paragon_assets::Index,
        assets: &mut VfxAssets,
        object: &str,
        loaded: &LoadedMao,
        kind: DistortionKind,
        sheet: Option<Vec3>,
    ) -> Result<Handle<DaoDistortion>, String> {
        let normal = loaded
            .texture("mml_tDistortion")
            .ok_or_else(|| format!("{object}.mao has no distortion"))?;
        let distortion = self
            .image(install, &mut assets.images, &normal)
            .ok_or_else(|| format!("{object}.mao: {normal} missing"))?;
        let (white, _) = self.blanks(&mut assets.images);
        let modifiers = loaded
            .texture("mml_tDistortionModifiers")
            .and_then(|m| self.image(install, &mut assets.images, &m))
            .unwrap_or(white);
        let contact_sheet = match sheet {
            Some(sheet) => sheet.extend(if loaded.vertex.contains("_cs") { 1.0 } else { 0.0 }),
            None => Vec4::ZERO,
        };
        Ok(assets.distortions.add(DaoDistortion {
            params: distortion_params(loaded, contact_sheet),
            distortion,
            modifiers,
            kind,
        }))
    }

    /// Loads Pass 1 (`DistortionGeom.psh`) of a two-pass `DistortionMaskDiffuse.mat` object when present.
    pub(super) fn optional_pass1_distortion(
        &mut self,
        install: &paragon_assets::Index,
        definitions: &paragon_assets::Materials,
        assets: &mut VfxAssets,
        object: &str,
        kind: DistortionKind,
        sheet: Option<Vec3>,
    ) -> Option<Handle<DaoDistortion>> {
        load_mao_pass_at(install, definitions, object, 1)
            .ok()
            .filter(|pass1| pass1.pixel == "distortiongeom.psh")
            .and_then(|pass1| {
                self.distortion_pass(install, assets, object, &pass1, kind, sheet)
                    .map_err(|e| warn!("{e}"))
                    .ok()
            })
    }

    /// A material object's material, its `mml_vContactSheetParams` `sheet` (columns, rows, frames) where its node sets
    /// them (an emitter's, [`paragon_core::rendering::emitter::blueprint::Emitter::contact_sheet`]; a trail's is 1 by
    /// 1), and its material's own (1 by 1 where it has none) where `sheet` is None; its object given `tint` and its
    /// node's UseVariationTint as `use_variation_tint` ([`set_variation_tint`]).
    #[expect(clippy::too_many_arguments, reason = "material lookup parameters")]
    pub(crate) fn material_object(
        &mut self,
        install: &paragon_assets::Index,
        definitions: &paragon_assets::Materials,
        assets: &mut VfxAssets,
        object: &str,
        sheet: Option<Vec3>,
        tint: Option<Vec4>,
        use_variation_tint: bool,
        soft_fade: SoftFade,
    ) -> Option<VfxMaterial> {
        let object = object.to_ascii_lowercase();
        let key = format!(
            "{object}/{sheet:?}/{:?}/{}/{:?}",
            set_variation_tint(tint, use_variation_tint, None),
            definitions.detail(),
            soft_fade,
        );
        if let Some(found) = self.materials.get(&key) {
            return found.clone();
        }
        let made = (|| -> Result<VfxMaterial, String> {
            let loaded = load_mao_pass(install, definitions, &object)?;
            // The node's sheet, or the material's own value where the node sets none (0x00560C65 skips SetParameter).
            let sheet = sheet
                .or_else(|| loaded.vector("mml_vContactSheetParams").map(Vec4::truncate))
                .unwrap_or(Vec3::ONE);
            if loaded.pixel == "distortiongeom.psh" {
                // DADistortionMask.mat's Particle (DistortionVFX.vsh) and Particle_CS
                // (DistortionVFX_CS.vsh).
                return Ok(VfxMaterial::Distortion(self.distortion_pass(
                    install,
                    assets,
                    &object,
                    &loaded,
                    DistortionKind::Particle,
                    Some(sheet),
                )?));
            }
            // The pixel shader's family: vfx0.psh (Blend, Blend_Atm), vfx0_dba.psh / sm2_vfx0_dba.psh
            // (Blend_DBA, Blend_ContactSheet_DBA, Additive_DBA, Additive_ContactSheet_DBA), vfx0_addv.psh,
            // and their volume twins; the alternate decals draw with their first decal alone.
            let Some(shader) = sprite_shader(loaded.pixel.as_str()) else {
                return Err(format!(
                    "{object}.mao: {}'s {} is not ported",
                    loaded.semantic, loaded.pixel
                ));
            };
            let state = crate::render::material::pass_draw(definitions, &loaded.state);
            let user_colour = sanitize_authored_rgba(loaded.user_colour(tint, use_variation_tint));
            let read = self.load_mao_decal(install, &mut assets.images, &object, &loaded.mao)?;
            let (blank_2d, blank_3d) = self.blanks(&mut assets.images);
            let (decal, volume_decal) = if shader.volume {
                (blank_2d, read)
            } else {
                (read, blank_3d)
            };
            // The contact sheet's vertex shader takes (columns, rows, columns times rows) from
            // the emitter's blueprint where its flipbook has a type (0x00560CB7).
            let sheet_shader = loaded.vertex.contains("contactsheet") || loaded.vertex.contains("_cs");
            let depth_alpha_bias = if shader.depth_bias_alpha {
                loaded.float("mml_fDepthAlphaBias", 1.0)
            } else {
                1.0
            };
            let soft_fade = if loaded.semantic.to_ascii_lowercase().contains("splat") {
                SoftFade::Never
            } else {
                soft_fade
            };
            let params = DaoVfxParams {
                user_colour,
                contact_sheet: sheet.extend(if sheet_shader { 1.0 } else { 0.0 }),
                fog_scene: FogScene::Level.uniform(),
                misc: Vec4::new(
                    0.0,
                    shader.family.shader_code(),
                    if shader.volume { 1.0 } else { 0.0 },
                    // Alpha tested above 0 (the VolTex and _DBA families' states).
                    if state.alpha_test.is_some() { 1.0 } else { 0.0 },
                ),
                depth_alpha: Vec4::new(
                    depth_alpha_bias,
                    if shader.depth_bias_alpha { 1.0 } else { 0.0 },
                    soft_fade.shader_code(),
                    0.0,
                ),
            };
            // Two-pass `DistortionMaskDiffuse.mat` emitters (`VFX*DistortionDiffuse`): Pass 0 draws the sprite and
            // Pass 1 draws `DistortionVFX*.vsh` + `DistortionGeom.psh` into `DistortionMask`.
            let distortion = self.optional_pass1_distortion(
                install,
                definitions,
                assets,
                &object,
                DistortionKind::Particle,
                Some(sheet),
            );
            Ok(VfxMaterial::Sprite {
                sprite: assets.materials.add(DaoVfx {
                    params,
                    decal,
                    volume: volume_decal,
                    state,
                }),
                distortion,
            })
        })();
        let made = made.map_err(|e| warn!("{e}")).ok();
        self.materials.insert(key, made.clone());
        made
    }
}
