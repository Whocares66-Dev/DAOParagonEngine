//! The effects' materials: an emitter's material made from its VFX material object (a sprite family's, the
//! distortion's, a mesh emitter's), an effect model's mesh materials, the pictures they bind, and the fog the area
//! gives them.

use crate::render::frame_space::linearize_unclamped_if_hdr;
use crate::render::material::{
    distortion::DaoDistortion, distortion::DaoDistortionParams, effects::DaoVfx, effects::DaoVfxMesh,
    effects::DaoVfxMeshParams, effects::DaoVfxParams,
};
use crate::render::render_path::AreaLook;
use crate::render::vfx::asset::{EffectLibrary, EffectMesh, WHITE, node_meshes};
use crate::world::level::pictures::{decode_color_as_srgb, read_image};
use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_assets::{Effect, Emitter};

/// An emitter's material: a sprite family's, or the distortion's.
#[derive(Clone, Debug)]
pub(crate) enum VfxMaterial {
    Sprite(Handle<DaoVfx>),
    Distortion(Handle<DaoDistortion>),
    /// A mesh emitter's: its model's chunks, drawn with the emitter's material ([`EffectLibrary::mesh_particle`]).
    Mesh(Vec<Handle<Mesh>>, Handle<DaoVfxMesh>),
}

/// `GraphicsStructures::Object::SetVariationTint` (0x00546700) for one node of the object: what its material's
/// `mml_vUserColorMultiplier` (the name at 0x00AF7F00) is once the object is given `tint`. The exe keeps the tint on
/// the object (+0x2CC, 0x0054673F) and walks its renderable nodes (+0x5C, 0x00546773): a node whose blueprint answers
/// UseVariationTint (slot 10, CALL 0x005467CC: a mesh's byte +0x1AA, 0x0057CF00) and that has a material instance
/// (+0x150, 0x005467D8) has the parameter set to the tint (`SetParameter` 0x004F3F40, CALL 0x005467EA), in place of the
/// value its material gave it; any other node keeps `own`, its material's value. `None` for `tint` is an object never
/// given one (`VfxObject::SetTint` 0x007E9C70 is called only with a tint, 0x007EAA69 and 0x007EAA7F). With `own` None
/// the answer is the tint written, None where none is.
///
/// The nodes it reaches are by kind (the switch at 0x005467B0): a mesh (1), a sprite emitter (6, 0x00550030) and a
/// physics one (7), which are [`EffectLibrary::effect_meshes`] and [`EffectLibrary::material`]. A node of another kind
/// (a light, which multiplies the kept tint into its colour itself, 0x0053CD90) is not written.
///
/// Left:
/// - 0x005467B0, kinds 0x13 and 0x14, a mesh emitter (0x005832F0): the write goes to the node's own instance, which
///   its particles are not drawn with (their batch overrides the material by its name, 0x0058346E); they take the kept
///   tint in their colour at each draw (0x00583826, mesh_particles.rs).
/// - 0x005467B0, kind 0x15, a weapon trail (0x005B0EF0; its flag 0x0058C170): a trail is switched on only for a
///   projectile and a wielded weapon (trails.rs), objects that are given no tint.
/// - 0x00546759, 0x00546806: the name's temporary string. 0x00546773-0x0054678D: the node list's bounds guard and its
///   default (0x00C1EF60). 0x005467B7: the node's base from its renderable interface. 0x005467DC: SetParameter's third
///   argument, how a new provider is made. 0x00546711, 0x00546821: the cookie and the exception frame.
pub(crate) fn set_variation_tint(tint: Option<Vec4>, use_variation_tint: bool, own: Option<Vec4>) -> Option<Vec4> {
    match tint {
        Some(tint) if use_variation_tint => Some(tint),
        _ => own,
    }
}

fn rgba_in_frame_space(colour: Vec4) -> Vec4 {
    linearize_unclamped_if_hdr(colour.truncate()).extend(colour.w)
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

    /// A weapon trail's material (trails.rs): its node's material object, drawn by its first pass, of the sprite
    /// families (Weapontrail.mat's Pass 0: VFX0.vsh and VFX0.psh under DAEmtNorm2SC.sta, SRCALPHA and INVSRCALPHA);
    /// none where that pass is not one of them.
    pub(crate) fn trail_material(
        &mut self,
        install: &paragon_assets::Index,
        definitions: &paragon_assets::Materials,
        assets: &mut VfxAssets,
        look: &AreaLook,
        object: &str,
    ) -> Option<Handle<DaoVfx>> {
        match self.material_object(install, definitions, assets, look, object, Some(Vec3::ONE), None, false)? {
            VfxMaterial::Sprite(handle) => Some(handle),
            VfxMaterial::Distortion(_) | VfxMaterial::Mesh(..) => None,
        }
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
                    params: DaoDistortionParams {
                        params: Vec4::new(
                            loaded.float("mml_fdistortion_magnitude", 5.0),
                            loaded.float("mml_fdistortion_invert", 1.0),
                            loaded.float("mml_fdistortion_fade_distance", 50.0).max(1e-3),
                            loaded.float("mml_fdistortion_fade_multiplier", 0.0),
                        ),
                        contact_sheet: sheet.extend(if sheet_shader { 1.0 } else { 0.0 }),
                    },
                    distortion,
                    modifiers,
                    geometry: false,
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

    /// A mesh emitter's look (0x00592C60 asks for "ChunkyParticle_" + its model; 0x00583420 lays the emitter's material
    /// over the model's own): every chunk of the model's mesh. None for a model that fails to load
    /// (fxp_spirit_spawn_p's stray "0").
    fn mesh_particle(
        &mut self,
        install: &paragon_assets::Index,
        definitions: &paragon_assets::Materials,
        assets: &mut VfxAssets,
        look: &AreaLook,
        emitter: &Emitter,
    ) -> Option<VfxMaterial> {
        let model = emitter.mesh_particle_model.trim().to_ascii_lowercase();
        let bytes = install.read(&format!("{model}.mmh")).ok()?;
        let parsed = paragon_assets::Model::parse(&bytes).ok()?;
        let file = ensure_ext(&parsed.mesh_file(), ".msh");
        let mesh = install.read(&file).and_then(|b| paragon_assets::Mesh::parse(&b)).ok()?;
        let chunks: Vec<Handle<Mesh>> = (0..mesh.chunk_count())
            .filter_map(|c| crate::world::level::mesh::build_chunk(&mesh, c, false))
            .map(|(built, _, _)| assets.meshes.add(built))
            .collect();
        if chunks.is_empty() {
            return None;
        }
        // Its particles' colour is written over each draw (`draw_mesh_particles`).
        let material = self.mesh_material(install, definitions, assets, look, &emitter.material, None, false, None)?;
        Some(VfxMaterial::Mesh(chunks, material))
    }

    /// The mesh nodes (`mshh`) of an effect's model, as any model's are read (its `.mmh`'s nodes and the chunks of its
    /// `.msh`), each hung from the effect's item of its name; those whose material's family is not drawn are left out.
    pub(crate) fn effect_meshes(
        &mut self,
        install: &paragon_assets::Index,
        definitions: &paragon_assets::Materials,
        assets: &mut VfxAssets,
        look: &AreaLook,
        effect: &Effect,
        file: &str,
        tint: Option<Vec4>,
    ) -> Vec<EffectMesh> {
        if !effect.items.iter().any(|i| i.kind == "mshh") {
            return Vec::new();
        }
        let Ok(bytes) = install.read(file) else {
            return Vec::new();
        };
        let Ok(model) = paragon_assets::Model::parse(&bytes) else {
            return Vec::new();
        };
        let mesh_file = ensure_ext(&model.mesh_file(), ".msh");
        // A VFX mesh node (MMHMeshIsVFXMesh) names the .msh its chunk is in (MMHNodeMeshName): the aimed ability's
        // marks (fxg_aoe_p's Indicator, in fx_l_plane.msh; #340), whose model's own .msh is empty.
        let own = node_meshes(&bytes);
        let mut files: HashMap<String, Option<paragon_assets::Mesh>> = HashMap::new();
        let mut made = Vec::new();
        for node in model.nodes() {
            let Some(mesh) = node.mesh.as_ref() else { continue };
            let Some(item) = effect
                .items
                .iter()
                .position(|i| i.kind == "mshh" && i.name.eq_ignore_ascii_case(&node.name))
            else {
                continue;
            };
            let fields = own.get(&node.name.to_ascii_lowercase());
            let name = fields
                .and_then(|f| f.file.as_deref())
                .map_or_else(|| mesh_file.clone(), |n| ensure_ext(n, ".msh"));
            let material_colour = fields.and_then(|f| f.material_colour);
            let chunks = files.entry(name.clone()).or_insert_with(|| {
                install
                    .read(&name)
                    .and_then(|b| paragon_assets::Mesh::parse(&b))
                    .map_err(|e| warn!("{file}: its meshes' {name} not read: {e}"))
                    .ok()
            });
            let Some(chunks) = chunks.as_ref() else { continue };
            let Some(chunk) =
                (0..chunks.chunk_count()).find(|&c| chunks.chunk_name(c).eq_ignore_ascii_case(&mesh.chunk))
            else {
                continue;
            };
            let Some((built, _, _)) = crate::world::level::mesh::build_chunk(chunks, chunk, false) else {
                continue;
            };
            // The effect's tint reaches only a mesh whose blueprint byte +0x1AA is set (UseVariationTint, slot 10 of
            // the node's blueprint, 0x0057CF00), SetVariationTint's test (0x005467C1..0x005467CC); the byte is false by
            // default.
            let flagged = mesh.use_variation_tint;
            let Some(material) = self.mesh_material(
                install,
                definitions,
                assets,
                look,
                &mesh.material,
                tint,
                flagged,
                material_colour,
            ) else {
                continue;
            };
            made.push(EffectMesh {
                item,
                mesh: assets.meshes.add(built),
                material,
                material_colour,
            });
        }
        made
    }

    /// An effect mesh's material: its material object's pass, drawn where it is VFX.mat's Chunky family
    /// (VFXChunky0.psh) or GeneralGui.mat's reticles (Reticle.psh, ReticleTint.psh). The row's tint is laid on it only
    /// with `use_variation_tint`: SetVariationTint (0x00546700, [`set_variation_tint`]) writes the tint into
    /// mml_vUserColorMultiplier of a mesh node (kind 1) whose blueprint byte +0x1AA (slot 10, 0x0057CF00) is set, as an
    /// emitter's +0x2BC; the caller gives the node's `MeshRef::use_variation_tint` of core. A VFX mesh node's colour
    /// (`material_colour`, its +0x1D0) is the submission's +0xD0 each draw (`ObjectNodeVFXMesh::RenderPasses`
    /// 0x0055AAD0, called on the node's +0x180 interface: its +0x50 is the node's +0x1D0), the shader's
    /// aur_vExternalColor (inferred, as for the mesh particles: DAOLib EFFECTS.md); a plain mesh node writes none, and
    /// is drawn with white.
    fn mesh_material(
        &mut self,
        install: &paragon_assets::Index,
        definitions: &paragon_assets::Materials,
        assets: &mut VfxAssets,
        look: &AreaLook,
        object: &str,
        tint: Option<Vec4>,
        use_variation_tint: bool,
        material_colour: Option<[f32; 4]>,
    ) -> Option<Handle<DaoVfxMesh>> {
        let object = object.to_ascii_lowercase();
        let external_colour = Vec4::from_array(material_colour.unwrap_or(WHITE));
        let key = format!(
            "{object}/{:?}/{external_colour:?}/{}",
            set_variation_tint(tint, use_variation_tint, None),
            definitions.detail()
        );
        if let Some(found) = self.mesh_materials.get(&key) {
            return found.clone();
        }
        let made = (|| -> Result<Handle<DaoVfxMesh>, String> {
            let loaded = load_mao_pass(install, definitions, &object)?;
            let state = crate::render::material::pass_draw(definitions, &loaded.state);
            let family = match loaded.pixel.as_str() {
                "vfxchunky0.psh" => 0.0,
                "reticle.psh" => 1.0,
                "reticletint.psh" => 2.0,
                other => {
                    return Err(format!(
                        "{object}.mao: {}'s {other} is not ported for an effect's mesh",
                        loaded.semantic
                    ));
                }
            };
            // GeneralGui.mat's pass has no depth test (Reticle.sta), as drawn: the game draws its group (3dGUI) after
            // the world and before the characters, which cover the ring (draw_order.rs).
            let decal = self.load_mao_decal(install, &mut assets.images, &object, &loaded.mao)?;
            let user_colour = rgba_in_frame_space(loaded.user_colour(tint, use_variation_tint));
            let (fog_colour, fog_cap) = fog_values(look);
            Ok(assets.mesh_materials.add(DaoVfxMesh {
                params: DaoVfxMeshParams {
                    user_colour,
                    external_colour: rgba_in_frame_space(external_colour),
                    fog_colour,
                    misc: Vec4::new(
                        fog_cap,
                        loaded.float("mml_fOpacityMultiplier", 1.0),
                        loaded.float("mml_fStartAlphaFresnel", 0.0),
                        loaded.float("mml_fEndAlphaFresnel", 1.0),
                    ),
                    family: Vec4::new(
                        loaded.float("mml_fInvertAlphaFresnel", 0.0),
                        family,
                        // Alpha tested above 0 (Reticle.sta).
                        if state.alpha_test.is_some() { 1.0 } else { 0.0 },
                        0.0,
                    ),
                },
                decal,
                state,
            }))
        })();
        let made = made.map_err(|e| warn!("{e}")).ok();
        self.mesh_materials.insert(key, made.clone());
        made
    }

    /// Reads the diffuse/decal texture referenced by `mao`'s `mml_tDiffuse` or `mml_tDecal` slot.
    fn load_mao_decal(
        &mut self,
        install: &paragon_assets::Index,
        images: &mut Assets<Image>,
        object: &str,
        mao: &paragon_assets::Mao,
    ) -> Result<Handle<Image>, String> {
        let texture = mao
            .textures()
            .into_iter()
            .find(|t| t.slot.eq_ignore_ascii_case("mml_tdiffuse") || t.slot.eq_ignore_ascii_case("mml_tdecal"))
            .map(|t| t.resource)
            .ok_or_else(|| format!("{object}.mao has no decal"))?;
        self.image(install, images, &texture, decode_color_as_srgb())
            .ok_or_else(|| format!("{object}.mao: {texture} not read"))
    }

    /// A white texel of each dimension, bound where a family samples the other.
    fn blanks(&mut self, images: &mut Assets<Image>) -> (Handle<Image>, Handle<Image>) {
        use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

        if let Some(made) = &self.blanks {
            return made.clone();
        }
        let mut blank = |dimension| {
            images.add(Image::new_fill(
                Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                dimension,
                &[255, 255, 255, 255],
                TextureFormat::Rgba8Unorm,
                RenderAssetUsages::RENDER_WORLD,
            ))
        };
        let made = (blank(TextureDimension::D2), blank(TextureDimension::D3));
        self.blanks = Some(made.clone());
        made
    }

    /// A tiling texture, with sRGB decoding for authored colour in the HDR frame.
    fn image(
        &mut self,
        install: &paragon_assets::Index,
        images: &mut Assets<Image>,
        name: &str,
        srgb: bool,
    ) -> Option<Handle<Image>> {
        let file = ensure_ext(name, ".dds");
        // A resource can be used as both a decal and distortion data.
        let key = if srgb { format!("srgb:{file}") } else { file.clone() };
        if let Some(found) = self.images.get(&key) {
            return found.clone();
        }
        // A volume's frames loop through its depth.
        let made = read_image(install, &file, srgb)
            .map(|mut image| {
                image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                    address_mode_u: ImageAddressMode::Repeat,
                    address_mode_v: ImageAddressMode::Repeat,
                    address_mode_w: ImageAddressMode::Repeat,
                    ..ImageSamplerDescriptor::linear()
                });
                image
            })
            .map(|image| images.add(image))
            .map_err(|e| warn!("{file}: {e}"))
            .ok();
        self.images.insert(key, made.clone());
        made
    }
}

struct LoadedMao {
    mao: paragon_assets::Mao,
    semantic: String,
    pixel: String,
    vertex: String,
    state: String,
    values: HashMap<String, String>,
}

impl LoadedMao {
    fn texture(&self, slot: &str) -> Option<String> {
        self.mao
            .textures()
            .into_iter()
            .find(|t| t.slot.eq_ignore_ascii_case(slot))
            .map(|t| t.resource)
    }

    fn float(&self, name: &str, default: f32) -> f32 {
        self.values
            .get(&name.to_ascii_lowercase())
            .and_then(|v| v.trim().trim_end_matches(['f', 'F']).parse::<f32>().ok())
            .unwrap_or(default)
    }

    fn user_colour(&self, tint: Option<Vec4>, use_variation_tint: bool) -> Vec4 {
        let own = self
            .values
            .get("mml_vusercolormultiplier")
            .and_then(|v| crate::render::material::vector(v));
        set_variation_tint(tint, use_variation_tint, own).unwrap_or(Vec4::ONE)
    }
}

/// Reads `<object>.mao` and resolves its material definition pass, shader family names, and merged parameter values.
fn load_mao_pass(
    install: &paragon_assets::Index,
    definitions: &paragon_assets::Materials,
    object: &str,
) -> Result<LoadedMao, String> {
    let mao = install
        .read(&format!("{object}.mao"))
        .and_then(|b| paragon_assets::Mao::parse(&b))
        .map_err(|e| format!("{object}.mao: {e}"))?;
    let semantic = mao.semantic();
    let pass = definitions
        .pass(&mao.material(), &semantic)
        .map_err(|e| format!("{object}.mao's pass: {e}"))?;
    let values = crate::render::material::parameter_values(&pass.parameters, &mao.parameters(), &[]);
    Ok(LoadedMao {
        mao,
        semantic,
        pixel: paragon_core::rendering::material_instance::family_shader(&pass.pixel_shader.to_ascii_lowercase())
            .to_owned(),
        vertex: pass.vertex_shader.to_ascii_lowercase(),
        state: pass.state.clone(),
        values,
    })
}

fn ensure_ext(name: &str, ext: &str) -> String {
    let mut file = name.trim().to_ascii_lowercase();
    if !file.ends_with(ext) {
        file.push_str(ext);
    }
    file
}

fn fog_values(look: &AreaLook) -> (Vec4, f32) {
    if let Some((colour, intensity, cap)) = look.fog {
        (colour.extend(intensity * intensity), 1.0 - cap)
    } else {
        (Vec4::ZERO, 0.0)
    }
}

/// The level's fog in a VFX material: mml_vFogParams as the level's shaders take it.
fn fog_into(params: &mut DaoVfxParams, look: &AreaLook) {
    let (colour, cap) = fog_values(look);
    params.fog_colour = colour;
    params.misc.x = cap;
}

#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct VfxAssets<'w> {
    materials: ResMut<'w, Assets<DaoVfx>>,
    mesh_materials: ResMut<'w, Assets<DaoVfxMesh>>,
    distortions: ResMut<'w, Assets<DaoDistortion>>,
    images: ResMut<'w, Assets<Image>>,
    pub(crate) meshes: ResMut<'w, Assets<Mesh>>,
}

/// A new area's fog in every VFX material read.
pub(crate) fn fog_to_materials(
    look: Res<AreaLook>,
    over: Res<crate::render::render_path::FogOverride>,
    library: Res<EffectLibrary>,
    mut materials: ResMut<Assets<DaoVfx>>,
) {
    if !look.is_changed() && !over.is_changed() {
        return;
    }
    // The area and the cutscene supply fog in the frame's working space.
    let look = AreaLook {
        fog: look.fog_now(&over),
        ..*look
    };
    for material in library.materials.values().flatten() {
        let VfxMaterial::Sprite(handle) = material else {
            continue;
        };
        if let Some(mut m) = materials.get_mut(handle) {
            fog_into(&mut m.params, &look);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fixture: a tint an object is given.
    const TINT: Vec4 = Vec4::new(0.25, 0.5, 0.75, 0.5);
    /// Fixture: a material's own mml_vUserColorMultiplier.
    const OWN: Vec4 = Vec4::new(2.0, 3.0, 4.0, 1.0);

    #[test]
    fn material_colour_uses_frame_space_and_preserves_alpha() {
        use crate::render::frame_space::{srgb_to_linear_rgb, vanilla_gamma_enabled};

        let authored = Vec4::new(-0.25, 0.5, 2.0, -0.0);
        let expected = if vanilla_gamma_enabled() {
            authored
        } else {
            srgb_to_linear_rgb(authored.truncate()).extend(authored.w)
        };
        assert_eq!(
            rgba_in_frame_space(authored).to_array().map(f32::to_bits),
            expected.to_array().map(f32::to_bits)
        );
    }

    #[test]
    fn decal_and_distortion_can_sample_the_same_texture_in_different_spaces() {
        use bevy::render::render_resource::TextureFormat;

        let game = std::env::temp_dir().join(format!("paragon-vfx-texture-{}", std::process::id()));
        let folder = game.join("packages/core/override");
        std::fs::create_dir_all(&folder).unwrap();
        // A single BGR texel in a 24-bit DDS.
        let mut dds = [0u8; 131];
        dds[..4].copy_from_slice(b"DDS ");
        for (offset, value) in [(4, 124u32), (12, 1), (16, 1), (76, 32), (80, 64), (88, 24)] {
            dds[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        }
        dds[128..].copy_from_slice(&[64, 96, 128]);
        std::fs::write(folder.join("vfx_test.dds"), dds).unwrap();
        let install = paragon_assets::Index::build(&game, None, None).unwrap();
        let mut library = EffectLibrary::default();
        let mut images = Assets::default();
        let linear = library.image(&install, &mut images, "vfx_test", false);
        let srgb = library.image(&install, &mut images, "vfx_test", true);
        assert_eq!(
            library
                .image(&install, &mut images, "vfx_test", decode_color_as_srgb())
                .as_ref(),
            if decode_color_as_srgb() {
                srgb.as_ref()
            } else {
                linear.as_ref()
            }
        );
        std::fs::remove_dir_all(&game).unwrap();
        let linear = images.get(&linear.expect("linear texture")).unwrap();
        let srgb = images.get(&srgb.expect("sRGB texture")).unwrap();
        assert_eq!(linear.texture_descriptor.format, TextureFormat::Rgba8Unorm);
        assert_eq!(srgb.texture_descriptor.format, TextureFormat::Rgba8UnormSrgb);
        assert_eq!(linear.data, srgb.data);
        assert_eq!(srgb.data.as_deref(), Some([128, 96, 64, 255].as_slice()));
    }

    /// SetVariationTint 0x00546700: a node whose blueprint answers UseVariationTint (0x005467CC) has the parameter set
    /// to the tint, all four components (CALL 0x005467EA), in place of its material's own value.
    #[test]
    fn set_variation_tint_0x00546700_a_flagged_node_takes_the_tint_in_place_of_its_own() {
        assert_eq!(set_variation_tint(Some(TINT), true, Some(OWN)), Some(TINT));
    }

    /// SetVariationTint 0x00546700: a node whose blueprint does not answer UseVariationTint (JZ 0x005467D0) is not
    /// written, so it keeps its material's own value.
    #[test]
    fn set_variation_tint_0x00546700_an_unflagged_node_keeps_its_own() {
        assert_eq!(set_variation_tint(Some(TINT), false, Some(OWN)), Some(OWN));
    }

    /// SetVariationTint 0x00546700 is called only with a tint (0x007EAA69, 0x007EAA7F): on an object given none, no
    /// node is written, flagged or not.
    #[test]
    fn set_variation_tint_0x00546700_no_tint_writes_no_node() {
        assert_eq!(set_variation_tint(None, true, Some(OWN)), Some(OWN));
        assert_eq!(set_variation_tint(None, false, Some(OWN)), Some(OWN));
    }

    /// SetVariationTint 0x00546700: SetParameter adds the parameter where the material has none (0x004F3FAF), so a
    /// flagged node with no value of its own still takes the tint; with nothing written there is no value.
    #[test]
    fn set_variation_tint_0x00546700_a_material_with_no_multiplier_of_its_own() {
        assert_eq!(set_variation_tint(Some(TINT), true, None), Some(TINT));
        assert_eq!(set_variation_tint(Some(TINT), false, None), None);
        assert_eq!(set_variation_tint(None, true, None), None);
    }

    /// SetVariationTint 0x00546700 writes the tint itself, not a product with the material's value: a tint of zero
    /// leaves zero, and the material's value is no factor of it.
    #[test]
    fn set_variation_tint_0x00546700_the_tint_replaces_and_does_not_multiply() {
        assert_eq!(set_variation_tint(Some(Vec4::ZERO), true, Some(OWN)), Some(Vec4::ZERO));
        assert_ne!(set_variation_tint(Some(TINT), true, Some(OWN)), Some(TINT * OWN));
    }
}
