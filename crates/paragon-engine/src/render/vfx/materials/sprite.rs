//! Sprite and distortion material variants, including trails and user colour overrides.

use super::{
    VfxAssets, VfxMaterial,
    fog::fog_into,
    mao::{LoadedMao, load_mao_pass, load_mao_pass_at},
    rgba_in_frame_space, set_variation_tint,
};
use crate::render::material::{
    distortion::{DaoDistortion, DaoDistortionParams, DistortionKind},
    effects::{DaoVfx, DaoVfxParams},
};
use crate::render::render_path::AreaLook;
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

impl EffectLibrary {
    /// An emitter's material: its material object (`<MMHMaterialObject>.mao`; the library, a
    /// `.mal`, only lists its objects' names), its definition's pass for its semantic, and the
    /// family that draws it, by the pass's shaders. None for a family not drawn yet.
    pub(crate) fn material(
        &mut self,
        install: &paragon_assets::Index,
        definitions: &paragon_assets::Materials,
        assets: &mut VfxAssets,
        look: &AreaLook,
        emitter: &Emitter,
        mesh_emitter: bool,
        contact_sheet: Option<[f32; 4]>,
        tint: Option<Vec4>,
    ) -> Option<VfxMaterial> {
        if mesh_emitter {
            return self.mesh_particle(install, definitions, assets, look, emitter);
        }
        self.material_object(
            install,
            definitions,
            assets,
            look,
            &emitter.material,
            contact_sheet.map(|[columns, rows, frames, _]| Vec3::new(columns, rows, frames)),
            tint,
            emitter.use_variation_tint,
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
        let VfxMaterial::Sprite(base) = material else {
            return material.clone();
        };
        let key = format!("{:?}/user {:?}", base.id(), value.to_array().map(f32::to_bits));
        if let Some(Some(found)) = self.materials.get(&key) {
            return found.clone();
        }
        let Some(mut made) = assets.materials.get(base).cloned() else {
            return material.clone();
        };
        made.params.user_colour = rgba_in_frame_space(value);
        let made = VfxMaterial::Sprite(assets.materials.add(made));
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
        look: &AreaLook,
        object: &str,
    ) -> Option<TrailMaterials> {
        let sprite =
            match self.material_object(install, definitions, assets, look, object, Some(Vec3::ONE), None, false)? {
                VfxMaterial::Sprite(handle) => handle,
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
                    .and_then(|name| self.image(install, &mut assets.images, &name, false))
                    .unwrap_or(white_3d);
                let modifiers = loaded
                    .texture("mml_tDistortionModifiers")
                    .and_then(|name| self.image(install, &mut assets.images, &name, false))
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

    /// A material object's material, its `mml_vContactSheetParams` `sheet` (columns, rows, frames) where its node sets
    /// them (an emitter's, [`paragon_core::rendering::emitter::blueprint::Emitter::contact_sheet`]; a trail's is 1 by
    /// 1), and its material's own (1 by 1 where it has none) where `sheet` is None; its object given `tint` and its
    /// node's UseVariationTint as `use_variation_tint` ([`set_variation_tint`]).
    pub(crate) fn material_object(
        &mut self,
        install: &paragon_assets::Index,
        definitions: &paragon_assets::Materials,
        assets: &mut VfxAssets,
        look: &AreaLook,
        object: &str,
        sheet: Option<Vec3>,
        tint: Option<Vec4>,
        use_variation_tint: bool,
    ) -> Option<VfxMaterial> {
        let object = object.to_ascii_lowercase();
        let key = format!(
            "{object}/{sheet:?}/{:?}/{}",
            set_variation_tint(tint, use_variation_tint, None),
            definitions.detail()
        );
        if let Some(found) = self.materials.get(&key) {
            return found.clone();
        }
        let made = (|| -> Result<VfxMaterial, String> {
            let loaded = load_mao_pass(install, definitions, &object)?;
            // The node's sheet, or the material's own value where the node sets none (0x00560C65 skips SetParameter).
            let sheet = sheet
                .or_else(|| {
                    loaded
                        .values
                        .get("mml_vcontactsheetparams")
                        .and_then(|v| crate::render::material::vector(v))
                        .map(bevy::math::Vec4::truncate)
                })
                .unwrap_or(Vec3::ONE);
            if loaded.pixel == "distortiongeom.psh" {
                // DADistortionMask.mat's Particle (DistortionVFX.vsh) and Particle_CS
                // (DistortionVFX_CS.vsh).
                let normal = loaded
                    .texture("mml_tDistortion")
                    .ok_or_else(|| format!("{object}.mao has no distortion"))?;
                let distortion = self
                    .image(install, &mut assets.images, &normal, false)
                    .ok_or_else(|| format!("{object}.mao: {normal} not read"))?;
                let (white, _) = self.blanks(&mut assets.images);
                let modifiers = loaded
                    .texture("mml_tDistortionModifiers")
                    .and_then(|m| self.image(install, &mut assets.images, &m, false))
                    .unwrap_or(white);
                let sheet_shader = loaded.vertex.contains("_cs");
                return Ok(VfxMaterial::Distortion(assets.distortions.add(DaoDistortion {
                    params: distortion_params(&loaded, sheet.extend(if sheet_shader { 1.0 } else { 0.0 })),
                    distortion,
                    modifiers,
                    kind: DistortionKind::Particle,
                })));
            }
            // The pixel shader's family: vfx0.psh (Blend, Blend_Atm, the _DBA's colour) or
            // vfx0_addv.psh; the alternate decals' drawn with their first decal alone.
            let (addv, volume) = match loaded.pixel.as_str() {
                "vfx0.psh" | "vfx0_atm.psh" | "vfx0_dba.psh" | "vfx0_alt.psh" | "sm2_vfx0.psh" => (false, false),
                "vfx0_addv.psh" | "vfx0_addv_alt.psh" => (true, false),
                "vfx0_volumetexture.psh" => (false, true),
                "vfx0_vt_addv.psh" => (true, true),
                other => return Err(format!("{object}.mao: {}'s {other} is not ported", loaded.semantic)),
            };
            let state = crate::render::material::pass_draw(definitions, &loaded.state);
            let user_colour = rgba_in_frame_space(loaded.user_colour(tint, use_variation_tint));
            let read = self.load_mao_decal(install, &mut assets.images, &object, &loaded.mao)?;
            let (blank_2d, blank_3d) = self.blanks(&mut assets.images);
            let (decal, volume_decal) = if volume { (blank_2d, read) } else { (read, blank_3d) };
            // The contact sheet's vertex shader takes (columns, rows, columns times rows) from
            // the emitter's blueprint where its flipbook has a type (0x00560CB7).
            let sheet_shader = loaded.vertex.contains("contactsheet") || loaded.vertex.contains("_cs");
            let mut params = DaoVfxParams {
                user_colour,
                contact_sheet: sheet.extend(if sheet_shader { 1.0 } else { 0.0 }),
                misc: Vec4::new(
                    0.0,
                    if addv {
                        1.0
                    } else if loaded.pixel == "sm2_vfx0.psh" {
                        2.0
                    } else {
                        0.0
                    },
                    if volume { 1.0 } else { 0.0 },
                    // Alpha tested above 0 (the VolTex families' states).
                    if state.alpha_test.is_some() { 1.0 } else { 0.0 },
                ),
                ..default()
            };
            fog_into(&mut params, look);
            Ok(VfxMaterial::Sprite(assets.materials.add(DaoVfx {
                params,
                decal,
                volume: volume_decal,
                state,
            })))
        })();
        let made = made.map_err(|e| warn!("{e}")).ok();
        self.materials.insert(key, made.clone());
        made
    }
}
