//! Materials and model chunks for effect meshes and mesh particles.

use super::{
    VfxAssets, VfxMaterial, ensure_ext, fog::fog_values, mao::load_mao_pass, rgba_in_frame_space, set_variation_tint,
};
use crate::render::material::effects::{DaoVfxMesh, DaoVfxMeshParams};
use crate::render::render_path::AreaLook;
use crate::render::vfx::asset::{EffectLibrary, EffectMesh, WHITE, node_meshes};
use bevy::{platform::collections::HashMap, prelude::*};
use paragon_assets::{Effect, Emitter};

impl EffectLibrary {
    /// A mesh emitter's look (0x00592C60 asks for "ChunkyParticle_" + its model; 0x00583420 lays the emitter's material
    /// over the model's own): every chunk of the model's mesh. None for a model that fails to load
    /// (fxp_spirit_spawn_p's stray "0").
    pub(super) fn mesh_particle(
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
            let chunks = files.entry(name).or_insert_with_key(|name| {
                install
                    .read(name)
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
}
