//! The effects' materials: an emitter's material made from its VFX material object (a sprite family's, the distortion's,
//! a mesh emitter's), an effect model's mesh materials, the pictures they bind, and the fog the area gives them.

use crate::render::material::{DaoDistortion, DaoDistortionParams, DaoVfx, DaoVfxMesh, DaoVfxMeshParams, DaoVfxParams};
use crate::render::render_path::AreaLook;
use crate::render::vfx::asset::{EffectLibrary, EffectMesh, node_mesh_files};
use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use daolib_sys::{Effect, Emitter};

/// An emitter's material: a sprite family's, or the distortion's.
#[derive(Clone, Debug)]
pub(crate) enum VfxMaterial {
    Sprite(Handle<DaoVfx>),
    Distortion(Handle<DaoDistortion>),
    /// A mesh emitter's: its model's chunks, drawn with the emitter's material ([`EffectLibrary::mesh_particle`]).
    Mesh(Vec<Handle<Mesh>>, Handle<DaoVfxMesh>),
}

impl EffectLibrary {
    /// An emitter's material: its material object (`<MMHMaterialObject>.mao`; the library, a
    /// `.mal`, only lists its objects' names), its definition's pass for its semantic, and the
    /// family that draws it, by the pass's shaders. None for a family not drawn yet.
    pub(crate) fn material(
        &mut self,
        install: &daolib_sys::Index,
        definitions: &daolib_sys::Materials,
        assets: &mut VfxAssets,
        look: &AreaLook,
        emitter: &Emitter,
        tint: Option<Vec4>,
    ) -> Option<VfxMaterial> {
        if !emitter.mesh_particle_model.is_empty() {
            return self.mesh_particle(install, definitions, assets, look, emitter);
        }
        self.material_object(
            install,
            definitions,
            assets,
            look,
            &emitter.material,
            (emitter.flipbook_columns, emitter.flipbook_rows),
            tint,
        )
    }

    /// A weapon trail's material (trails.rs): its node's material object, drawn by its first pass, of the sprite
    /// families (Weapontrail.mat's Pass 0: VFX0.vsh and VFX0.psh under DAEmtNorm2SC.sta, SRCALPHA and INVSRCALPHA);
    /// none where that pass is not one of them.
    pub(crate) fn trail_material(
        &mut self,
        install: &daolib_sys::Index,
        definitions: &daolib_sys::Materials,
        assets: &mut VfxAssets,
        look: &AreaLook,
        object: &str,
    ) -> Option<Handle<DaoVfx>> {
        match self.material_object(install, definitions, assets, look, object, (1, 1), None)? {
            VfxMaterial::Sprite(handle) => Some(handle),
            VfxMaterial::Distortion(_) | VfxMaterial::Mesh(..) => None,
        }
    }

    /// A material object's material, for a sheet of `columns` by `rows` frames (an emitter's; a trail's is 1 by 1).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn material_object(
        &mut self,
        install: &daolib_sys::Index,
        definitions: &daolib_sys::Materials,
        assets: &mut VfxAssets,
        look: &AreaLook,
        object: &str,
        (flipbook_columns, flipbook_rows): (u32, u32),
        tint: Option<Vec4>,
    ) -> Option<VfxMaterial> {
        let object = object.to_ascii_lowercase();
        let key = format!(
            "{object}/{flipbook_columns}x{flipbook_rows}/{tint:?}/{}",
            definitions.detail()
        );
        if let Some(found) = self.materials.get(&key) {
            return found.clone();
        }
        let made = (|| -> Result<VfxMaterial, String> {
            let mao = install
                .read(&format!("{object}.mao"))
                .and_then(|b| daolib_sys::Mao::parse(&b))
                .map_err(|e| format!("{object}.mao: {e}"))?;
            let semantic = mao.semantic();
            let pass = definitions
                .pass(&mao.material(), &semantic)
                .map_err(|e| format!("{object}.mao's pass: {e}"))?;
            let pixel = crate::render::material::family_shader(&pass.pixel_shader.to_ascii_lowercase()).to_owned();
            let vertex = pass.vertex_shader.to_ascii_lowercase();
            let values = crate::render::material::parameter_values(&pass.parameters, &mao.parameters(), &[]);
            let parameter = |name: &str| values.get(&name.to_ascii_lowercase()).cloned();
            let texture_of = |slot: &str| {
                mao.textures()
                    .into_iter()
                    .find(|t| t.slot.eq_ignore_ascii_case(slot))
                    .map(|t| t.resource)
            };
            let (columns, rows) = (flipbook_columns.max(1) as f32, flipbook_rows.max(1) as f32);
            if pixel == "distortiongeom.psh" {
                // DADistortionMask.mat's Particle (DistortionVFX.vsh) and Particle_CS
                // (DistortionVFX_CS.vsh).
                let number = |name: &str, default: f32| {
                    parameter(name)
                        .and_then(|v| v.trim().trim_end_matches(['f', 'F']).parse::<f32>().ok())
                        .unwrap_or(default)
                };
                let normal = texture_of("mml_tDistortion").ok_or_else(|| format!("{object}.mao has no distortion"))?;
                let distortion = self
                    .image(install, &mut assets.images, &normal)
                    .ok_or_else(|| format!("{object}.mao: {normal} not read"))?;
                let (white, _) = self.blanks(&mut assets.images);
                let modifiers = texture_of("mml_tDistortionModifiers")
                    .and_then(|m| self.image(install, &mut assets.images, &m))
                    .unwrap_or(white);
                let sheet = vertex.contains("_cs");
                return Ok(VfxMaterial::Distortion(assets.distortions.add(DaoDistortion {
                    params: DaoDistortionParams {
                        params: Vec4::new(
                            number("mml_fdistortion_magnitude", 5.0),
                            number("mml_fdistortion_invert", 1.0),
                            number("mml_fdistortion_fade_distance", 50.0).max(1e-3),
                            number("mml_fdistortion_fade_multiplier", 0.0),
                        ),
                        contact_sheet: Vec4::new(columns, rows, columns * rows, if sheet { 1.0 } else { 0.0 }),
                    },
                    distortion,
                    modifiers,
                    geometry: false,
                })));
            }
            // The pixel shader's family: vfx0.psh (Blend, Blend_Atm, the _DBA's colour) or
            // vfx0_addv.psh; the alternate decals' drawn with their first decal alone.
            let (addv, volume) = match pixel.as_str() {
                "vfx0.psh" | "vfx0_atm.psh" | "vfx0_dba.psh" | "vfx0_alt.psh" | "sm2_vfx0.psh" => (false, false),
                "vfx0_addv.psh" | "vfx0_addv_alt.psh" => (true, false),
                "vfx0_volumetexture.psh" => (false, true),
                "vfx0_vt_addv.psh" => (true, true),
                other => return Err(format!("{object}.mao: {semantic}'s {other} is not ported")),
            };
            let state = crate::render::material::pass_draw(definitions, &pass.state);
            // The material's own multiplier, or the effect's tint on a UseVariationTint node
            // (SetTint, 0x00546700, writes the parameter).
            let user_colour = tint.unwrap_or_else(|| {
                parameter("mml_vUserColorMultiplier")
                    .and_then(|v| crate::render::material::vector(&v))
                    .unwrap_or(Vec4::ONE)
            });
            let texture = mao
                .textures()
                .into_iter()
                .find(|t| {
                    let slot = t.slot.to_ascii_lowercase();
                    slot == "mml_tdiffuse" || slot == "mml_tdecal"
                })
                .map(|t| t.resource)
                .ok_or_else(|| format!("{object}.mao has no decal"))?;
            let read = self
                .image(install, &mut assets.images, &texture)
                .ok_or_else(|| format!("{object}.mao: {texture} not read"))?;
            let (blank_2d, blank_3d) = self.blanks(&mut assets.images);
            let (decal, volume_decal) = if volume { (blank_2d, read) } else { (read, blank_3d) };
            // The contact sheet's vertex shader takes (columns, rows, columns times rows) from
            // the emitter's blueprint (0x00560CB7).
            let sheet = vertex.contains("contactsheet") || vertex.contains("_cs");
            let mut params = DaoVfxParams {
                user_colour,
                contact_sheet: Vec4::new(columns, rows, columns * rows, if sheet { 1.0 } else { 0.0 }),
                misc: Vec4::new(
                    0.0,
                    if addv {
                        1.0
                    } else if pixel == "sm2_vfx0.psh" {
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
    /// over the model's own): every chunk of the model's mesh. None for a model not read (fxp_spirit_spawn_p's stray "0").
    fn mesh_particle(
        &mut self,
        install: &daolib_sys::Index,
        definitions: &daolib_sys::Materials,
        assets: &mut VfxAssets,
        look: &AreaLook,
        emitter: &Emitter,
    ) -> Option<VfxMaterial> {
        let model = emitter.mesh_particle_model.trim().to_ascii_lowercase();
        let bytes = install.read(&format!("{model}.mmh")).ok()?;
        let parsed = daolib_sys::Model::parse(&bytes).ok()?;
        let mut file = parsed.mesh_file().trim().to_ascii_lowercase();
        if !file.ends_with(".msh") {
            file.push_str(".msh");
        }
        let mesh = install.read(&file).and_then(|b| daolib_sys::Mesh::parse(&b)).ok()?;
        let chunks: Vec<Handle<Mesh>> = (0..mesh.chunk_count())
            .filter_map(|c| crate::world::level::build_chunk(&mesh, c, false))
            .map(|(built, _, _)| assets.meshes.add(built))
            .collect();
        if chunks.is_empty() {
            return None;
        }
        let material = self.mesh_material(install, definitions, assets, look, &emitter.material, None)?;
        Some(VfxMaterial::Mesh(chunks, material))
    }

    /// The mesh nodes (`mshh`) of an effect's model, as any model's are read (its `.mmh`'s nodes and the chunks of its
    /// `.msh`), each hung from the effect's item of its name; those whose material's family is not drawn are left out.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn effect_meshes(
        &mut self,
        install: &daolib_sys::Index,
        definitions: &daolib_sys::Materials,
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
        let Ok(model) = daolib_sys::Model::parse(&bytes) else {
            return Vec::new();
        };
        let msh = |name: &str| {
            let mut name = name.trim().to_ascii_lowercase();
            if !name.ends_with(".msh") {
                name.push_str(".msh");
            }
            name
        };
        let mesh_file = msh(&model.mesh_file());
        // A VFX mesh node (MMHMeshIsVFXMesh) names the .msh its chunk is in (MMHNodeMeshName): the aimed ability's marks
        // (fxg_aoe_p's Indicator, in fx_l_plane.msh; #340), whose model's own .msh is empty.
        let own_files = node_mesh_files(&bytes);
        let mut files: HashMap<String, Option<daolib_sys::Mesh>> = HashMap::new();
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
            let name = own_files
                .get(&node.name.to_ascii_lowercase())
                .map_or_else(|| mesh_file.clone(), |f| msh(f));
            let chunks = files.entry(name.clone()).or_insert_with(|| {
                install
                    .read(&name)
                    .and_then(|b| daolib_sys::Mesh::parse(&b))
                    .map_err(|e| warn!("{file}: its meshes' {name} not read: {e}"))
                    .ok()
            });
            let Some(chunks) = chunks.as_ref() else { continue };
            let Some(chunk) =
                (0..chunks.chunk_count()).find(|&c| chunks.chunk_name(c).eq_ignore_ascii_case(&mesh.chunk))
            else {
                continue;
            };
            let Some((built, _, _)) = crate::world::level::build_chunk(chunks, chunk, false) else {
                continue;
            };
            // The effect's tint reaches only a mesh whose blueprint byte +0x1AA is set (UseVariationTint, slot 10 of the
            // node's blueprint, 0x0057CF00), SetVariationTint's test (0x005467C1..0x005467CC); the byte is false by default.
            let tint = tint.filter(|_| mesh.use_variation_tint);
            let Some(material) = self.mesh_material(install, definitions, assets, look, &mesh.material, tint) else {
                continue;
            };
            made.push(EffectMesh {
                item,
                mesh: assets.meshes.add(built),
                material,
            });
        }
        made
    }

    /// An effect mesh's material: its material object's pass, drawn where it is VFX.mat's Chunky family
    /// (VFXChunky0.psh) or GeneralGui.mat's reticles (Reticle.psh, ReticleTint.psh). The row's tint is not laid on
    /// it unless `tint` is given: SetVariationTint (0x00546700) writes the tint into mml_vUserColorMultiplier of a mesh
    /// node (kind 1) whose blueprint byte +0x1AA (slot 10, 0x0057CF00) is set, as an emitter's +0x2BC; the caller gives
    /// the tint only for a node with core's `MeshRef::use_variation_tint`.
    fn mesh_material(
        &mut self,
        install: &daolib_sys::Index,
        definitions: &daolib_sys::Materials,
        assets: &mut VfxAssets,
        look: &AreaLook,
        object: &str,
        tint: Option<Vec4>,
    ) -> Option<Handle<DaoVfxMesh>> {
        let object = object.to_ascii_lowercase();
        let key = format!("{object}/{tint:?}/{}", definitions.detail());
        if let Some(found) = self.mesh_materials.get(&key) {
            return found.clone();
        }
        let made = (|| -> Result<Handle<DaoVfxMesh>, String> {
            let mao = install
                .read(&format!("{object}.mao"))
                .and_then(|b| daolib_sys::Mao::parse(&b))
                .map_err(|e| format!("{object}.mao: {e}"))?;
            let semantic = mao.semantic();
            let pass = definitions
                .pass(&mao.material(), &semantic)
                .map_err(|e| format!("{object}.mao's pass: {e}"))?;
            let pixel = crate::render::material::family_shader(&pass.pixel_shader.to_ascii_lowercase()).to_owned();
            let values = crate::render::material::parameter_values(&pass.parameters, &mao.parameters(), &[]);
            let parameter = |name: &str| values.get(&name.to_ascii_lowercase()).cloned();
            let number = |name: &str, default: f32| {
                parameter(name)
                    .and_then(|v| v.trim().trim_end_matches(['f', 'F']).parse::<f32>().ok())
                    .unwrap_or(default)
            };
            let state = crate::render::material::pass_draw(definitions, &pass.state);
            let family = match pixel.as_str() {
                "vfxchunky0.psh" => 0.0,
                "reticle.psh" => 1.0,
                "reticletint.psh" => 2.0,
                other => {
                    return Err(format!(
                        "{object}.mao: {semantic}'s {other} is not ported for an effect's mesh"
                    ));
                }
            };
            // GeneralGui.mat's pass has no depth test (Reticle.sta), as drawn: the game draws its group (3dGUI) after the
            // world and before the characters, which cover the ring (draw_order.rs).
            let texture = mao
                .textures()
                .into_iter()
                .find(|t| {
                    let slot = t.slot.to_ascii_lowercase();
                    slot == "mml_tdiffuse" || slot == "mml_tdecal"
                })
                .map(|t| t.resource)
                .ok_or_else(|| format!("{object}.mao has no decal"))?;
            let decal = self
                .image(install, &mut assets.images, &texture)
                .ok_or_else(|| format!("{object}.mao: {texture} not read"))?;
            let user_colour = tint.unwrap_or_else(|| {
                parameter("mml_vUserColorMultiplier")
                    .and_then(|v| crate::render::material::vector(&v))
                    .unwrap_or(Vec4::ONE)
            });
            let mut fog = DaoVfxParams::default();
            fog_into(&mut fog, look);
            Ok(assets.mesh_materials.add(DaoVfxMesh {
                params: DaoVfxMeshParams {
                    user_colour,
                    external_colour: Vec4::ONE,
                    fog_colour: fog.fog_colour,
                    misc: Vec4::new(
                        fog.misc.x,
                        number("mml_fOpacityMultiplier", 1.0),
                        number("mml_fStartAlphaFresnel", 0.0),
                        number("mml_fEndAlphaFresnel", 1.0),
                    ),
                    family: Vec4::new(
                        number("mml_fInvertAlphaFresnel", 0.0),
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

    /// A white texel of each dimension, bound where a family samples the other.
    fn blanks(&mut self, images: &mut Assets<Image>) -> (Handle<Image>, Handle<Image>) {
        if let Some(made) = &self.blanks {
            return made.clone();
        }
        use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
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

    /// A texture bound as stored (the shader works in the game's gamma space), tiling.
    fn image(&mut self, install: &daolib_sys::Index, images: &mut Assets<Image>, name: &str) -> Option<Handle<Image>> {
        let mut file = name.to_ascii_lowercase();
        if !file.ends_with(".dds") {
            file.push_str(".dds");
        }
        if let Some(found) = self.images.get(&file) {
            return found.clone();
        }
        // As stored, for the game's shaders. A volume's frames loop through its depth, as the sampler's wrap loops them.
        let made = crate::world::level::read_image(install, &file, false)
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
        self.images.insert(file, made.clone());
        made
    }
}

/// The level's fog in a VFX material: mml_vFogParams as the level's shaders take it.
fn fog_into(params: &mut DaoVfxParams, look: &AreaLook) {
    match look.fog {
        Some((colour, intensity, cap)) => {
            params.fog_colour = colour.extend(intensity * intensity);
            params.misc.x = 1.0 - cap;
        }
        None => {
            params.fog_colour = Vec4::ZERO;
            params.misc.x = 0.0;
        }
    }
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
    // The fog in force: a cutscene's override over the area's (render_path.rs).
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
