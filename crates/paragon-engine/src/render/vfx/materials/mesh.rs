//! Materials and model chunks for effect meshes and mesh particles.

use super::{VfxAssets, VfxMaterial, ensure_ext, mao::load_mao_pass, set_variation_tint};
use crate::render::frame_space::srgb_to_linear_rgba;
use crate::render::material::effects::{DaoVfxMesh, DaoVfxMeshParams};
use crate::render::material::scene_fog::FogScene;
use crate::render::state::AlphaTest;
use crate::render::vfx::asset::{EffectLibrary, EffectMesh, EffectMeshMode, WHITE, node_meshes};
use bevy::{platform::collections::HashMap, prelude::*};
use paragon_assets::{Effect, Emitter};

/// The `.msh` files one model's mesh nodes keep their chunks in, each read once: a model of several meshes names more
/// than one ([`paragon_assets::Model::mesh_files`]).
struct ModelMeshes<'a> {
    install: &'a paragon_assets::Index,
    /// The model's file, named where one of its mesh files fails to load.
    model: &'a str,
    read: HashMap<String, Option<paragon_assets::Mesh>>,
}

impl<'a> ModelMeshes<'a> {
    fn of(install: &'a paragon_assets::Index, model: &'a str) -> Self {
        Self {
            install,
            model,
            read: HashMap::new(),
        }
    }

    /// The chunk called `chunk`, in any case, of the mesh file `named` (with or without its `.msh`), built. None for an
    /// empty name, a file that fails to load (warned of once) or one that has no such chunk.
    fn chunk(&mut self, named: &str, chunk: &str) -> Option<Mesh> {
        if named.trim().is_empty() {
            return None;
        }
        let (install, model) = (self.install, self.model);
        let file = self
            .read
            .entry(ensure_ext(named, ".msh"))
            .or_insert_with_key(|name| {
                install
                    .read(name)
                    .and_then(|b| paragon_assets::Mesh::parse(&b))
                    .map_err(|e| warn!("{model}: its mesh file {name} failed to load: {e}"))
                    .ok()
            })
            .as_ref()?;
        let at = (0..file.chunk_count()).find(|&c| file.chunk_name(c).eq_ignore_ascii_case(chunk))?;
        crate::world::level::mesh::build_chunk(file, at, false).map(|(built, _, _)| built)
    }
}

impl EffectLibrary {
    /// A mesh emitter's look (0x00592C60 asks for "ChunkyParticle_" + its model; 0x00583420 lays the emitter's material
    /// over the model's own): the chunk of each of the model's mesh nodes, from the `.msh` the model gives that node
    /// ([`paragon_assets::Model::mesh_file_for`], where `VisitMeshNode` 0x0058C850 looks the chunk up), in the nodes'
    /// order. None for a model that fails to load (fxp_spirit_spawn_p's stray "0") or has no chunk to draw.
    pub(super) fn mesh_particle(
        &mut self,
        install: &paragon_assets::Index,
        definitions: &paragon_assets::Materials,
        assets: &mut VfxAssets,
        emitter: &Emitter,
    ) -> Option<VfxMaterial> {
        let model = format!("{}.mmh", emitter.mesh_particle_model.trim().to_ascii_lowercase());
        let bytes = install.read(&model).ok()?;
        let parsed = paragon_assets::Model::parse(&bytes).ok()?;
        let mut files = ModelMeshes::of(install, &model);
        let chunks: Vec<Handle<Mesh>> = parsed
            .nodes()
            .iter()
            .enumerate()
            .filter_map(|(node, n)| files.chunk(parsed.mesh_file_for(node)?, &n.mesh.as_ref()?.chunk))
            .map(|built| assets.meshes.add(built))
            .collect();
        if chunks.is_empty() {
            return None;
        }
        // Its particles' colour is written over each draw (`draw_mesh_particles`).
        let material = self.mesh_material(install, definitions, assets, &emitter.material, None, false, None)?;
        Some(VfxMaterial::Mesh(chunks, material))
    }

    /// The mesh nodes (`mshh`) of an effect's model, as any model's are read (its `.mmh`'s nodes and the chunks of its
    /// `.msh` files), each hung from the effect's item of its name; those whose material's family is not drawn are
    /// left out.
    pub(crate) fn effect_meshes(
        &mut self,
        (install, definitions): (&paragon_assets::Index, &paragon_assets::Materials),
        assets: &mut VfxAssets,
        effect: &Effect,
        file: &str,
        tint: Option<Vec4>,
        mesh_mode: EffectMeshMode,
    ) -> Vec<EffectMesh> {
        if mesh_mode == EffectMeshMode::None || !effect.items.iter().any(|i| i.kind == paragon_assets::NodeKind::Mesh) {
            return Vec::new();
        }
        let Ok(bytes) = install.read(file) else {
            return Vec::new();
        };
        let Ok(model) = paragon_assets::Model::parse(&bytes) else {
            return Vec::new();
        };
        // A VFX mesh node (MMHMeshIsVFXMesh) names the .msh its chunk is in (MMHNodeMeshName): the aimed ability's
        // marks (fxg_aoe_p's Indicator, in fx_l_plane.msh; #340), whose model's own .msh is empty. A node that names
        // none has the file the model gives it (`Model::mesh_file_for`: the first of the model's mesh files, its own
        // or its MMHModelMeshNameList's).
        let own = node_meshes(&bytes);
        let mut files = ModelMeshes::of(install, file);
        let mut made = Vec::new();
        for (index, node) in model.nodes().iter().enumerate() {
            let Some(mesh) = node.mesh.as_ref() else { continue };
            let Some(item) = effect
                .items
                .iter()
                .position(|i| i.kind == paragon_assets::NodeKind::Mesh && i.name.eq_ignore_ascii_case(&node.name))
            else {
                continue;
            };
            if mesh_mode == EffectMeshMode::VfxOnly && !mesh.is_vfx_mesh {
                let object = mesh.material.to_ascii_lowercase();
                let is_vfx_chunky = load_mao_pass(install, definitions, &object).is_ok_and(|loaded| {
                    loaded.mao.material().eq_ignore_ascii_case("vfx.mat") && loaded.pixel == "vfxchunky0.psh"
                });
                if !is_vfx_chunky {
                    continue;
                }
            }
            let fields = own.get(&node.name.to_ascii_lowercase());
            let material_colour = fields.and_then(|f| f.material_colour);
            let Some(named) = fields
                .and_then(|f| f.file.as_deref())
                .or_else(|| model.mesh_file_for(index))
            else {
                continue;
            };
            let Some(built) = files.chunk(named, &mesh.chunk) else {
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
    ///
    /// Left: a mesh node whose material object is of another family (Static.mat, Prop.mat, Weapon.mat, Character.mat:
    /// Entropy Root's roots, the catapult's rock, the metal shards) gets no material here and is not drawn by the
    /// effect. The exe makes every mesh node's material from its material object alone, whatever model carries the
    /// node (`ObjectNodeMesh::CreateMaterialInstance` 0x0055A050), so such a node is drawn by its own family's shader
    /// under the scene's lights, as the level's `DaoStatic` and `DaoCharacter` are; `DaoVfxMesh` has no lights, and
    /// [`EffectMesh`] carries no other material.
    fn mesh_material(
        &mut self,
        install: &paragon_assets::Index,
        definitions: &paragon_assets::Materials,
        assets: &mut VfxAssets,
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
            let user_colour = srgb_to_linear_rgba(loaded.user_colour(tint, use_variation_tint));
            // The pass state's alpha test: z 1 where it has one, y its reference over 255 (Reticle.sta's is 0).
            let alpha_test = AlphaTest::uniform(state.alpha_test);
            Ok(assets.mesh_materials.add(DaoVfxMesh {
                params: DaoVfxMeshParams {
                    user_colour,
                    external_colour: srgb_to_linear_rgba(external_colour),
                    fog_scene: FogScene::Level.uniform(),
                    misc: Vec4::new(
                        0.0,
                        loaded.float("mml_fOpacityMultiplier", 1.0),
                        loaded.float("mml_fStartAlphaFresnel", 0.0),
                        loaded.float("mml_fEndAlphaFresnel", 1.0),
                    ),
                    family: Vec4::new(
                        loaded.float("mml_fInvertAlphaFresnel", 0.0),
                        family,
                        alpha_test.z,
                        alpha_test.y,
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
