//! An effect read once ([`EffectAsset`]): its row, its model's parts, its phases' clips with the channels they drive,
//! and each emitter's material; and the library of the effects and materials read (`EffectLibrary`).

use crate::render::material::{distortion::DaoDistortion, effects::DaoVfx, effects::DaoVfxMesh, effects::SoftFade};
use crate::render::vfx::materials::{VfxAssets, VfxMaterial};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_assets::{Effect, EffectRow};
use paragon_core::rendering::emitter::model_for_size;
use paragon_core::rendering::visual_effect::phases::PLAYED;
use std::sync::{Arc, OnceLock};

use paragon_core::animation::controllers::Channel;
use paragon_core::rendering::visual_effect::clip::PhaseClip;

/// An effect read once: its row, its model's parts, its phases' clips, each emitter's material.
#[cfg_attr(test, derive(Default))]
pub struct EffectAsset {
    pub(crate) row: EffectRow,
    /// Its row's Tint, on its nodes with UseVariationTint (0x00546700).
    pub(crate) tint: Option<Vec4>,
    pub(crate) effect: Effect,
    pub(crate) phases: [Option<PhaseClip>; 4],
    /// By item: an emitter's material, where its family is drawn.
    pub(crate) materials: Vec<Option<VfxMaterial>>,
    /// By item: its splat's material, for a physics emitter with a splat of some width (the batch's maker, 0x0056110C).
    pub(crate) splat_materials: Vec<Option<Handle<DaoVfx>>>,
    /// Its model's mesh nodes (`mshh`, [`EffectLibrary::effect_meshes`]): VFX shaders (`DaoVfxMesh`) and, in
    /// [`EffectMeshMode::All`], lit level surface materials (`DaoStatic` / `DaoCharacter` / `StandardMaterial`).
    pub(crate) meshes: Vec<EffectMesh>,
    /// Resolve once per asset so area teardown and campaign reload also release the decal.
    pub(crate) remote_decal: OnceLock<Handle<Image>>,
}

impl EffectAsset {
    /// Item `item`'s emitter blueprint, where it is an emitter.
    pub(crate) fn emitter(&self, item: usize) -> Option<&paragon_core::rendering::emitter::blueprint::Emitter> {
        self.effect.items.get(item)?.emitter.as_ref()
    }
}

/// The selected model ([`model_for_size`]), its first case-insensitive slot among the row's trimmed names (the key its
/// asset is kept by) and its scale.
fn sized_model(sizes: &[(String, f32)], size: f32) -> Option<(usize, &str, f32)> {
    let (name, ratio) = model_for_size(sizes, size)?;
    let slot = sizes
        .iter()
        .position(|(model, _)| paragon_core::trim(model, &paragon_core::SPACE_AND_TAB).eq_ignore_ascii_case(name))?;
    Some((slot, name, ratio))
}

/// Resolved Pass 0 (`DaoVfxMesh`) and optional Pass 1 (`DaoDistortion`) for a VFX mesh material object.
#[derive(Clone, Debug)]
pub(crate) struct VfxMeshMaterial {
    pub(crate) material: Handle<DaoVfxMesh>,
    pub(crate) distortion: Option<Handle<DaoDistortion>>,
    pub(crate) chunky_dd: bool,
}

/// How an effect model's mesh node (`mshh`) is shaded: either a VFX shader (`DaoVfxMesh`) or a lit level surface
/// material (`Static.mat`, `Prop.mat`, `Weapon.mat`, `Character.mat`, or `StandardMaterial`) built in
/// [`EffectMeshMode::All`], where no level mesh pass runs.
#[derive(Clone)]
pub(crate) enum EffectMeshMaterial {
    Vfx {
        material: Handle<DaoVfxMesh>,
        /// A VFX mesh node's colour at rest ([`NodeMesh::material_colour`]), which its material is drawn with: the
        /// node's +0x1D0, copied from its blueprint as `ObjectNodeMeshBlueprint::Instantiate` (0x0057D010) makes the
        /// node, and the value its clips' MaterialColor channel (tag 36) drives
        /// (`ObjectNodeVFXMesh::GetExportValue` 0x00559FC0). None for a plain mesh node, which no such channel reaches
        /// (`ObjectNode::GetExportValue` 0x0055DBE0 answers none above tag 27, 0x0055DBE9).
        material_colour: Option<[f32; 4]>,
        /// Optional Pass 1 screen-distortion pass (`DistortionMaskDiffuse.mat::VFXChunkyDistortionDiffuse`).
        distortion: Option<Handle<DaoDistortion>>,
        /// Whether this mesh uses `VFXChunkyDD` and participates in per-figure lighting (`fill_figures`).
        chunky_dd: bool,
    },
    Surface {
        material: crate::render::render_path::Vanilla,
        casts_shadow: bool,
    },
}

/// An effect model's mesh node: the item it hangs from, its chunk, and its VFX or lit surface material.
#[derive(Clone)]
pub(crate) struct EffectMesh {
    pub(crate) item: usize,
    pub(crate) mesh: Handle<Mesh>,
    pub(crate) material: EffectMeshMaterial,
}

impl EffectMesh {
    /// A VFX mesh node's colour at rest (`None` for plain VFX meshes and lit surface meshes).
    pub(crate) fn material_colour(&self) -> Option<[f32; 4]> {
        match self.material {
            EffectMeshMaterial::Vfx { material_colour, .. } => material_colour,
            EffectMeshMaterial::Surface { .. } => None,
        }
    }
}

/// Which mesh nodes (`mshh`) [`EffectLibrary::build`] loads into [`EffectAsset::meshes`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum EffectMeshMode {
    /// Room-placed models whose meshes were already spawned by the level loader.
    None,
    /// Projectiles (`ModelEffect`) and bare cutscene models (`CutsceneEffect` without `crust_target`) where
    /// `spawn_meshes` ran with `skip_vfx_meshes = true` and skipped only meshes matching
    /// [`crate::render::vfx::materials::is_vfx_mesh_shader`].
    VfxOnly,
    /// `vfx_base` rows (`effect_tinted`) and crust cutscene models (`CutsceneEffect` with `crust_target`) where
    /// no level mesh pass ran, so every mesh node in the `.mmh` (VFX-shader and lit surface alike) is drawn here.
    All,
}

/// Every effect and VFX material read, by row and by material object.
#[derive(Resource, Default)]
pub struct EffectLibrary {
    pub(crate) materials: HashMap<String, Option<VfxMaterial>>,
    /// The effect meshes' materials, by material object, tint, external colour, and detail.
    pub(crate) mesh_materials: HashMap<String, Option<VfxMeshMaterial>>,
    /// Lit surface materials and shadow-group eligibility for effect meshes in [`EffectMeshMode::All`], by material
    /// object and detail level.
    pub(crate) surface_mesh_materials: HashMap<String, Option<(crate::render::render_path::Vanilla, bool)>>,
    /// Weapon trails' Pass 1 distortion materials (`Weapontrail.mat`), by material object and detail level.
    pub(crate) trail_distortions: HashMap<String, Option<Handle<DaoDistortion>>>,
    pub(crate) images: HashMap<String, Option<Handle<Image>>>,
    /// Textures decoded with color-slot sRGB flag and pass sampler for lit effect surface meshes (`EffectMeshMode::All`).
    pub(crate) surface_images: HashMap<(String, bool, crate::render::state::Sampler), Option<Handle<Image>>>,
    /// The model effects, by `(model in lower case, mesh_mode)`.
    models: HashMap<(String, EffectMeshMode), Option<Arc<EffectAsset>>>,
    /// Cutscene model effects, by `(model in lower case, crust)`.
    cutscene_models: HashMap<(String, bool), Option<Arc<EffectAsset>>>,
    /// The rows read, by ID.
    rows: HashMap<i64, Option<EffectRow>>,
    /// The rows' effects by row, model slot and tint.
    sized: HashMap<(i64, usize, Option<[u32; 4]>), Option<Arc<EffectAsset>>>,
    /// Colour-multiplied overlay clones of cached effects (e.g. crimson-tinted movement indicator beyond reach).
    tinted_overlays: HashMap<(i64, [u32; 4]), Arc<EffectAsset>>,
    /// Each appearance's PerSpace (apr_base), by its row.
    spaces: HashMap<i32, f32>,
    pub(crate) blanks: Option<(Handle<Image>, Handle<Image>)>,
    pub(crate) blank_cube: Option<Handle<Image>>,
}

/// Clones `handle` with `user_colour` multiplied by `multiplier`, promoting untinted `Reticle.psh` to
/// `ReticleTint.psh` so the multiplier takes effect.
fn multiply_vfx_mesh_colour(
    mesh_materials: &mut Assets<DaoVfxMesh>,
    handle: &Handle<DaoVfxMesh>,
    multiplier: Vec4,
) -> Handle<DaoVfxMesh> {
    let Some(mut cloned) = mesh_materials.get(handle).cloned() else {
        return handle.clone();
    };
    cloned.params.user_colour *= multiplier;
    if (cloned.params.family.y - DaoVfxMesh::FAMILY_RETICLE).abs() < 0.5 {
        cloned.params.family.y = DaoVfxMesh::FAMILY_RETICLE_TINT;
    }
    mesh_materials.add(cloned)
}

impl EffectLibrary {
    /// Releases cached area VFX assets, materials, and images so strong Bevy asset handles do not accumulate across
    /// area transitions. Live `VisualEffect` entities keep their own `Arc<EffectAsset>` until they end.
    pub(crate) fn clear_area_assets(&mut self) {
        self.materials.clear();
        self.mesh_materials.clear();
        self.surface_mesh_materials.clear();
        self.trail_distortions.clear();
        self.images.clear();
        self.surface_images.clear();
        self.models.clear();
        self.cutscene_models.clear();
        self.sized.clear();
        self.tinted_overlays.clear();
    }

    /// Clears all cached VFX assets, materials, images, table rows, and appearance spaces (for mod reload).
    pub fn clear_all(&mut self) {
        self.clear_area_assets();
        self.rows.clear();
        self.spaces.clear();
    }

    /// A row's effect for an owner of a size (its PerSpace; 0 for anything but a creature), and
    /// the scale it is drawn at: the model of ModelName1 to 3 whose Size is nearest, scaled by
    /// size over Size ([`sized_model`]).
    pub(crate) fn effect(
        &mut self,
        install: &paragon_assets::Index,
        definitions: &paragon_assets::Materials,
        assets: &mut VfxAssets,
        id: i64,
        size: f32,
    ) -> Option<(Arc<EffectAsset>, f32)> {
        self.effect_tinted(install, definitions, assets, id, size, None) // LoadFromRow, CALL 0x0079DBF0
    }

    /// Loads `id` via [`Self::effect`] and returns a cached clone with every sprite and VFX mesh material's
    /// `user_colour` multiplied by `multiplier` (independent of `use_variation_tint`), so native VFX such as
    /// `MOVEMENT_INDICATOR` (row 30000) can be re-used directly in alternate hues (e.g. crimson beyond reach).
    pub(crate) fn effect_color_multiplied(
        &mut self,
        install: &paragon_assets::Index,
        definitions: &paragon_assets::Materials,
        assets: &mut VfxAssets,
        id: i64,
        size: f32,
        multiplier: Vec4,
    ) -> Option<(Arc<EffectAsset>, f32)> {
        let (base, ratio) = self.effect(install, definitions, assets, id, size)?;
        let key = (id, multiplier.to_array().map(f32::to_bits));
        if let Some(cached) = self.tinted_overlays.get(&key) {
            return Some((Arc::clone(cached), ratio));
        }
        let materials = base
            .materials
            .iter()
            .map(|mat| {
                mat.as_ref().map(|m| match m {
                    VfxMaterial::Sprite { sprite, distortion } => {
                        if let Some(mut cloned) = assets.materials.get(sprite).cloned() {
                            cloned.params.user_colour *= multiplier;
                            VfxMaterial::Sprite {
                                sprite: assets.materials.add(cloned),
                                distortion: distortion.clone(),
                            }
                        } else {
                            m.clone()
                        }
                    }
                    VfxMaterial::Mesh(chunks, handle) => VfxMaterial::Mesh(
                        chunks.clone(),
                        multiply_vfx_mesh_colour(&mut assets.mesh_materials, handle, multiplier),
                    ),
                    VfxMaterial::Distortion(_) => m.clone(),
                })
            })
            .collect();
        let meshes = base
            .meshes
            .iter()
            .map(|mesh| {
                let material = match &mesh.material {
                    EffectMeshMaterial::Vfx {
                        material,
                        material_colour,
                        distortion,
                        chunky_dd,
                    } => EffectMeshMaterial::Vfx {
                        material: multiply_vfx_mesh_colour(&mut assets.mesh_materials, material, multiplier),
                        material_colour: *material_colour,
                        distortion: distortion.clone(),
                        chunky_dd: *chunky_dd,
                    },
                    other => other.clone(),
                };
                EffectMesh {
                    item: mesh.item,
                    mesh: mesh.mesh.clone(),
                    material,
                }
            })
            .collect();
        let splat_materials = base
            .splat_materials
            .iter()
            .map(|mat| {
                mat.as_ref().map(|handle| {
                    if let Some(mut cloned) = assets.materials.get(handle).cloned() {
                        cloned.params.user_colour *= multiplier;
                        assets.materials.add(cloned)
                    } else {
                        handle.clone()
                    }
                })
            })
            .collect();
        let asset = Arc::new(EffectAsset {
            row: base.row.clone(),
            tint: Some(multiplier),
            effect: base.effect.clone(),
            phases: base.phases.clone(),
            materials,
            splat_materials,
            meshes,
            remote_decal: OnceLock::new(),
        });
        self.tinted_overlays.insert(key, Arc::clone(&asset));
        Some((asset, ratio))
    }

    /// [`Self::effect`] for an effect that gives its visual a tint of its own (`CGameEffect::GetVisualParams`
    /// 0x0079F540: engine vector 3 with w = 1, when engine int 4 is set): `LoadFromRow` (0x007EA550) hands the params'
    /// tint to `VfxObject::SetTint` (CALL 0x007EAA6E) where it has one, else the row's own (CALL 0x007EAA84). The tint
    /// reaches the nodes with UseVariationTint as the row's does, so it is the asset's tint; an asset is made for each
    /// tint.
    pub(crate) fn effect_tinted(
        &mut self,
        install: &paragon_assets::Index,
        definitions: &paragon_assets::Materials,
        assets: &mut VfxAssets,
        id: i64,
        size: f32,
        tint: Option<Vec4>,
    ) -> Option<(Arc<EffectAsset>, f32)> {
        let row = self
            .rows
            .entry(id)
            .or_insert_with(|| {
                install
                    .effect_row(id)
                    .map_err(|e| warn!("visual effect {id}: {e}"))
                    .ok()
            })
            .as_ref()?;
        let (slot, model, ratio) = sized_model(&row.sizes, size)?;
        let key = (id, slot, tint.map(|t| t.to_array().map(f32::to_bits)));
        if let Some(found) = self.sized.get(&key) {
            return found.clone().map(|a| (a, ratio));
        }
        let model = model.to_ascii_lowercase();
        let row = row.clone();
        // CALL 0x007EA817, CALL 0x007EA986
        let made = self.build(install, definitions, assets, row, &model, tint, EffectMeshMode::All);
        if let Err(e) = &made {
            warn!("visual effect {id}: {e}");
        }
        let made = made.ok().map(Arc::new);
        self.sized.insert(key, made.clone());
        made.map(|a| (a, ratio))
    }

    /// A creature's size, its appearance's PerSpace (`CCCreature`'s slot 39, 0x006A21A0:
    /// `paragon_core::game::combat::attack::reach::per_space_of`).
    pub(crate) fn space_of(&mut self, install: &paragon_assets::Index, appearance: i32) -> f32 {
        *self.spaces.entry(appearance).or_insert_with(|| {
            let data = crate::scripting::install_data::InstallData::new(install, None);
            paragon_core::game::combat::attack::reach::per_space_of(&data, appearance)
        })
    }

    /// A creature's size where `appearance > 0`, else `0.0`.
    pub(crate) fn appearance_size(&mut self, install: &paragon_assets::Index, appearance: i32) -> f32 {
        if appearance > 0 {
            self.space_of(install, appearance)
        } else {
            0.0
        }
    }

    /// A model played as an effect, its tree the model's name (as a projectile's model's is).
    pub(crate) fn model_effect(
        &mut self,
        install: &paragon_assets::Index,
        definitions: &paragon_assets::Materials,
        assets: &mut VfxAssets,
        model: &str,
        mesh_mode: EffectMeshMode,
    ) -> Option<Arc<EffectAsset>> {
        let key = paragon_formats::ascii_lowercase(model.trim()).into_owned();
        if let Some(found) = self.models.get(&(key.clone(), mesh_mode)) {
            return found.clone();
        }
        let row = EffectRow {
            label: key.clone(),
            kind: "D".into(),
            tree: if install.read(&format!("{key}.anb")).is_ok() {
                key.clone()
            } else {
                String::new()
            },
            ..EffectRow::default()
        };
        // CALL 0x007EA817, CALL 0x007EA986
        let made = self.build(install, definitions, assets, row, &key, None, mesh_mode);
        if let Err(e) = &made {
            warn!("model effect {key}: {e}");
        }
        let made = made
            .ok()
            .filter(|asset| {
                asset
                    .effect
                    .items
                    .iter()
                    .any(|i| i.emitter.is_some() || i.light.is_some())
                    || !asset.meshes.is_empty()
                    || asset.phases.iter().any(Option::is_some)
                    || asset.effect.remote_material.is_some()
            })
            .map(Arc::new);
        self.models.insert((key, mesh_mode), made.clone());
        made
    }

    /// A cutscene actor's bare model (`.mmh`) loaded for VFX/light playback (`nemt` emitters, `nplt` lights,
    /// VFX meshes, remote material). Unlike [`Self::model_effect`], no `.anb` phase tree is loaded because a
    /// cutscene drives animations explicitly via `PlayAnimation` tracks; `crust` marks actors with `crust_target`.
    pub(crate) fn cutscene_effect(
        &mut self,
        install: &paragon_assets::Index,
        definitions: &paragon_assets::Materials,
        assets: &mut VfxAssets,
        model: &str,
        crust: bool,
    ) -> Option<Arc<EffectAsset>> {
        let key = paragon_formats::ascii_lowercase(model.trim()).into_owned();
        if let Some(found) = self.cutscene_models.get(&(key.clone(), crust)) {
            return found.clone();
        }
        let row = EffectRow {
            label: key.clone(),
            kind: "D".into(),
            crust,
            ..EffectRow::default()
        };
        let mesh_mode = if crust {
            EffectMeshMode::All
        } else {
            EffectMeshMode::VfxOnly
        };
        let made = self.build(install, definitions, assets, row, &key, None, mesh_mode);
        if let Err(e) = &made {
            warn!("cutscene effect {key}: {e}");
        }
        let made = made
            .ok()
            .filter(|asset| {
                asset
                    .effect
                    .items
                    .iter()
                    .any(|i| i.emitter.is_some() || i.light.is_some())
                    || !asset.meshes.is_empty()
                    || asset.effect.remote_material.is_some()
            })
            .map(Arc::new);
        self.cutscene_models.insert((key, crust), made.clone());
        made
    }

    /// An effect of a row with the model it loads (trimmed, as 0x004C3310 trims it; the name
    /// as given, then with `.mmh`, as 0x005275C0 retries).
    fn build(
        &mut self,
        install: &paragon_assets::Index,
        definitions: &paragon_assets::Materials,
        assets: &mut VfxAssets,
        row: EffectRow,
        model: &str,
        tint_override: Option<Vec4>,
        mesh_mode: EffectMeshMode,
    ) -> Result<EffectAsset, String> {
        let id = row.id;
        // Trimmed of spaces and tabs (0x007EA809); a model of only those is the empty name, which reads no file.
        let model = paragon_core::trim(model, &paragon_core::SPACE_AND_TAB);
        let mut file = String::new();
        let crust = row.crust;
        let read = |file: &str| install.read(file).and_then(|b| Effect::parse(&b));
        let mut effect = paragon_core::rendering::model_node::create_model_node(model, |name| {
            // Only a crust row's model is a crust object (`AnimBaseVFX::LoadModel`'s test at 0x00A67884): each attempt
            // asks the manager for the blueprint of the name cut before its `.mmh` (0x00579EB0), whose file is that
            // name with the extension added back (`LoadObjectBlueprint` 0x0057A6F0). Any other row's model is read by
            // the name as given.
            if crust {
                paragon_core::rendering::model_node::create_crust_object_direct(name, |blueprint| {
                    file = format!(
                        "{blueprint}{}",
                        paragon_core::rendering::model_node::CRUST_NAME_EXTENSION
                    );
                    read(&file)
                })
            } else {
                file = name.to_owned();
                read(name)
            }
        })
        .map_err(|e| format!("{file}: {e}"))?;
        let tree = format!("{}.anb", row.tree.trim().to_ascii_lowercase());
        let phases = PLAYED.map(|phase| {
            if row.tree.trim().is_empty() {
                return None;
            }
            let file = install.anim_clip_in_tree(&tree, phase.animation()?)?;
            phase_clip(install, &effect, &file)
                .map_err(|e| warn!("visual effect {id}: {file}: {e}"))
                .ok()
        });
        let tint = paragon_core::rendering::visual_effect::placement::tint(
            tint_override.map(|tint| tint.to_array()),
            &row.tint,
        )
        .map(Vec4::from_array); // 0x007EAA6E (the params' tint) before 0x007EAA84 (the row's)
        // FinishLoading (0x00561E30) prepares the model's age map once, before instancing.
        for emitter in effect.items.iter_mut().filter_map(|item| item.emitter.as_mut()) {
            paragon_core::rendering::emitter::fill::prepare_age_map(&mut emitter.age_map);
        }
        let materials = effect
            .items
            .iter()
            .map(|item| {
                let emitter = item.emitter.as_ref()?;
                let mesh = emitter.node_kind() == paragon_core::rendering::emitter::blueprint::NodeKind::Mesh;
                self.material(
                    install,
                    definitions,
                    assets,
                    emitter,
                    mesh,
                    crust,
                    emitter.contact_sheet(),
                    tint,
                )
            })
            .collect();
        let splat_materials = effect
            .items
            .iter()
            .map(|item| {
                let emitter = item.emitter.as_ref().filter(|e| e.is_physics_emitter)?;
                let splat = emitter.made_splat()?;
                // A contact sheet's from the splat's flipbook, where it has a type; else its material's own.
                let sheet = splat
                    .contact_sheet()
                    .map(|[columns, rows, frames, _]| Vec3::new(columns, rows, frames));
                match self.material_object(
                    install,
                    definitions,
                    assets,
                    &splat.material,
                    sheet,
                    None,
                    false,
                    SoftFade::Never,
                )? {
                    VfxMaterial::Sprite { sprite, .. } => Some(sprite),
                    _ => None,
                }
            })
            .collect();
        let meshes = if mesh_mode == EffectMeshMode::None {
            Vec::new()
        } else {
            self.effect_meshes((install, definitions), assets, &effect, &file, tint, mesh_mode)
        };
        debug!(
            "visual effect {id} {}: {model}, {} emitters, {} meshes, phases {:?}",
            row.label,
            effect.items.iter().filter(|i| i.emitter.is_some()).count(),
            meshes.len(),
            phases.each_ref().map(Option::is_some)
        );
        Ok(EffectAsset {
            row,
            tint,
            effect,
            phases,
            materials,
            splat_materials,
            meshes,
            remote_decal: OnceLock::new(),
        })
    }
}

/// Sentinel item index for blueprint-level exports (`Effect::exports`, remote-material tags 33/34/35 bound by
/// `ObjectBlueprint::BuildExportValues` 0x005665B0 rather than a node). Never indexes `Effect::items`.
const BLUEPRINT_ITEM: usize = usize::MAX;

/// What a clip's channel of `what` on `node` drives: either a node item exporting `<node>_<what>` (in any case,
/// including an emitter splat's tag 37 under `spla`, `ReadEmitterSplatParams` 0x005902D0) or, when the model has a
/// remote material (`Object::GetRemoteMaterialField` 0x00542A50), a blueprint-level remote-material export
/// (`ObjectBlueprint::BuildExportValues` 0x005665B0: tags 33/34/35); none for a channel naming no export, which the
/// engine ignores.
fn exported(effect: &Effect, node: &str, what: &str) -> Option<(usize, u32)> {
    let name = format!("{node}_{what}");
    effect
        .items
        .iter()
        .enumerate()
        .find_map(|(i, item)| {
            item.exports
                .iter()
                .find(|e| e.name.eq_ignore_ascii_case(&name))
                .map(|e| (i, e.parameter))
        })
        .or_else(|| {
            effect.remote_material.is_some().then(|| {
                effect
                    .exports
                    .iter()
                    .find(|e| e.name.eq_ignore_ascii_case(&name))
                    .map(|e| (BLUEPRINT_ITEM, e.parameter))
            })?
        })
}

/// A phase's clip, its channels bound by the exports they name ([`exported`]), and its events (`<clip>.evt` beside
/// it).
pub(crate) fn phase_clip(install: &paragon_assets::Index, effect: &Effect, file: &str) -> Result<PhaseClip, String> {
    let clip = install
        .read(file)
        .and_then(|b| paragon_assets::Clip::parse(&b))
        .map_err(|e| e.to_string())?;
    let mut channels = Vec::new();
    for channel in clip.channels {
        if let Some((item, parameter)) = exported(effect, &channel.node, &channel.what)
            && !channel.keys.is_empty()
        {
            channels.push(Channel {
                item,
                parameter,
                keys: channel.keys,
            });
        }
    }
    let stem = file.strip_suffix(".ani").unwrap_or(file);
    let events = install
        .read(&format!("{stem}.evt"))
        .ok()
        .and_then(|b| paragon_assets::clip_events(&b).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|e| e.id == 16)
        .map(|e| (e.time as f32, e.text))
        .collect();
    Ok(PhaseClip {
        length: clip.length.max(1e-3),
        seconds: clip.length,
        channels,
        events,
        sampling: paragon_core::animation::clip_set::Sampling::of(clip.additive, clip.is_override),
    })
}

/// What a model hierarchy's mesh node gives that core's model reader does not: read with core's generic GFF4 reader.
pub(crate) struct NodeMesh {
    /// The .msh it names of its own (MMHNodeMeshName; a VFX mesh's), where it names one.
    pub(crate) file: Option<String>,
    /// A VFX mesh's colour as `ReadMeshBlueprint` (0x00594D40) reads it: only where the node's MMHMeshIsVFXMesh byte is
    /// set (blueprint +0x1AC, the byte read at 0x005950D3), MMHMeshMaterialColor (blueprint +0x1B0, 0x0059516A to
    /// 0x00595185), [`WHITE`] where the node has none. None for a plain mesh node, which has no such value.
    pub(crate) material_colour: Option<[f32; 4]>,
}

/// A VFX mesh's colour where its node gives none, and the blueprint's before it is read (`ReadMeshBlueprint`'s default
/// to `ReadVector4ById`, 0x00595140 to 0x0059515D, and `ObjectNodeMeshBlueprint`'s constructor 0x0057D7D0): opaque
/// white, so the mesh is drawn as its material alone.
pub(crate) const WHITE: [f32; 4] = [1.0; 4];

/// The mesh nodes of a model hierarchy by node name (MMHName) in lower case, walked through MMHChildren, with what each
/// gives of [`NodeMesh`]; a node that gives none of it is left out.
pub(crate) fn node_meshes(bytes: &[u8]) -> HashMap<String, NodeMesh> {
    // The fields' ids (DAOLib dev/gff4_fields.csv); the VFX mesh's two are those `ReadMeshBlueprint` asks for, 0x18BE
    // and 0x18BF.
    const NAME: u32 = 6000;
    const NODE_MESH_NAME: u32 = 6307;
    const IS_VFX_MESH: u32 = 6334;
    const MATERIAL_COLOUR: u32 = 6335;
    const CHILDREN: u32 = 6999;
    let mut found = HashMap::new();
    let Ok(file) = paragon_formats::gff4::File::parse(bytes) else {
        return found;
    };
    let mut stack: Vec<paragon_formats::gff4::Struct<'_>> = file.root().into_iter().collect();
    while let Some(node) = stack.pop() {
        if let Some(name) = node.string(NAME) {
            let mesh_file = node.string(NODE_MESH_NAME).filter(|mesh| !mesh.trim().is_empty());
            let material_colour = node.int(IS_VFX_MESH).is_some_and(|is| is != 0).then(|| {
                node.floats(MATERIAL_COLOUR)
                    .and_then(|read| <[f32; 4]>::try_from(&*read).ok())
                    .unwrap_or(WHITE)
            });
            if mesh_file.is_some() || material_colour.is_some() {
                found.insert(
                    name.to_ascii_lowercase(),
                    NodeMesh {
                        file: mesh_file,
                        material_colour,
                    },
                );
            }
        }
        stack.extend(node.structs(CHILDREN));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::sized_model;

    /// The asset of a row's model is kept by the first slot whose trimmed name is the chosen one, case aside: the
    /// chosen model and scale are `LoadFromRow`'s (0x007EA550, core's `model_for_size`).
    #[test]
    fn model_slots_preserve_model_choice_and_scale() {
        let sized = [
            (" small\t", 1.0),
            ("large", 2.0),
            ("LARGE", 4.0),
            ("", 8.0),
            ("ignored", 16.0),
        ]
        .map(|(name, size)| (name.to_owned(), size));
        assert_eq!(sized_model(&sized, 4.0), Some((1, "LARGE", 1.0)));
        assert_eq!(sized_model(&sized, 0.5), Some((0, "small", 0.5)));
        // A name of only spaces and tabs is the empty one (`ECString::Trim` 0x004C3310), kept by its own slot.
        assert_eq!(sized_model(&[(" \t".to_owned(), 1.0)], 1.0), Some((0, "", 1.0)));
        assert_eq!(sized_model(&[], 1.0), None);
    }

    /// A clip's channel drives the export it names, in any case: node exports (including a splat's tag 37 under
    /// `spla`: `ReadEmitterSplatParams` 0x005902D0) and blueprint-level remote-material exports when the model has a
    /// remote material (`ObjectBlueprint::BuildExportValues` 0x005665B0); a channel naming no export drives nothing,
    /// though an emitter of its node's name is there.
    #[test]
    fn a_channel_drives_only_the_export_it_names() {
        use super::{BLUEPRINT_ITEM, exported};
        use paragon_assets::{Effect, EffectExport, EffectItem, RemoteMaterial};
        use paragon_core::rendering::emitter::tag::{BIRTH_RATE, REMOTE_ALPHA, SPLAT_COLOUR_MULTIPLIER};

        let emitter_of = |name: &str, exports: &[(&str, u32)]| EffectItem {
            name: name.to_owned(),
            emitter: Some(paragon_assets::Emitter::default()),
            exports: exports
                .iter()
                .map(|&(name, parameter)| EffectExport {
                    name: name.to_owned(),
                    parameter,
                })
                .collect(),
            ..Default::default()
        };
        let mut effect = Effect {
            remote_material: Some(RemoteMaterial::default()),
            items: vec![
                EffectItem::default(),
                emitter_of(
                    "pool",
                    &[
                        ("pool_Birthrate", BIRTH_RATE),
                        ("pool_SplatColourMultiplier", SPLAT_COLOUR_MULTIPLIER),
                    ],
                ),
                emitter_of("bare", &[]),
            ],
            exports: vec![EffectExport {
                name: "gob_remotematerialalpha".to_owned(),
                parameter: REMOTE_ALPHA,
            }],
            ..Default::default()
        };
        assert_eq!(
            exported(&effect, "POOL", "splatcolourmultiplier"),
            Some((1, SPLAT_COLOUR_MULTIPLIER))
        );
        assert_eq!(exported(&effect, "pool", "Birthrate"), Some((1, BIRTH_RATE)));
        assert_eq!(exported(&effect, "bare", "SplatColourMultiplier"), None);
        assert_eq!(
            exported(&effect, "GOB", "RemoteMaterialAlpha"),
            Some((BLUEPRINT_ITEM, REMOTE_ALPHA))
        );
        // Without a remote material on the model (`Object::GetRemoteMaterialField` 0x00542A50), nothing binds.
        effect.remote_material = None;
        assert_eq!(exported(&effect, "GOB", "RemoteMaterialAlpha"), None);
    }

    /// Health Poultice / Regeneration (`fxa_regen_c.mmh`) keeps `gob_remotematerialalpha` as a blueprint-level export
    /// (`ReadExport` 0x0058F690); both its impact and cessation clips must bind it.
    #[test]
    fn installed_health_poultice_binds_remote_material_alpha() {
        use super::{BLUEPRINT_ITEM, phase_clip};
        use paragon_assets::Effect;
        use paragon_core::rendering::emitter::tag::REMOTE_ALPHA;

        let Some(install) = crate::test_support::install() else {
            return;
        };
        let bytes = install.read("fxa_regen_c.mmh").expect("fxa_regen_c.mmh");
        let effect = Effect::parse(&bytes).expect("parse fxa_regen_c.mmh");
        assert!(effect.remote_material.is_some());
        assert!(
            effect
                .exports
                .iter()
                .any(|e| e.name.eq_ignore_ascii_case("gob_remotematerialalpha") && e.parameter == REMOTE_ALPHA),
            "fxa_regen_c.mmh must retain gob_remotematerialalpha in Effect::exports"
        );
        for file in ["fxa_regen_c.impa.ani", "fxa_regen_c.cess.ani"] {
            let clip = phase_clip(&install, &effect, file).expect(file);
            assert!(
                clip.channels
                    .iter()
                    .any(|c| c.item == BLUEPRINT_ITEM && c.parameter == REMOTE_ALPHA),
                "{file} must bind gob_remotematerialalpha"
            );
        }
    }

    /// Stealth (`fxa_stealth_c.mmh`, row 90284) carries a dark gray `(0.2, 0.2, 0.2)` remote material with
    /// `White.dds` and `falloff = 5.0`, driven by `gob_remotematerialalpha` across impact, duration, and cessation.
    #[test]
    fn installed_stealth_binds_remote_material_alpha() {
        use super::{BLUEPRINT_ITEM, phase_clip};
        use paragon_assets::Effect;
        use paragon_core::rendering::emitter::tag::REMOTE_ALPHA;

        let Some(install) = crate::test_support::install() else {
            return;
        };
        let bytes = install.read("fxa_stealth_c.mmh").expect("fxa_stealth_c.mmh");
        let effect = Effect::parse(&bytes).expect("parse fxa_stealth_c.mmh");
        let remote = effect.remote_material.expect("fxa_stealth_c remote material");
        assert_eq!(remote.tint, [0.2, 0.2, 0.2, 1.0]);
        assert_eq!(remote.falloff, 5.0);
        assert!(!remote.invert);
        assert!(effect.remote_decal.eq_ignore_ascii_case("white.dds"));
        for file in [
            "fxa_stealth_c.impa.ani",
            "fxa_stealth_c.dura.ani",
            "fxa_stealth_c.cess.ani",
        ] {
            let clip = phase_clip(&install, &effect, file).expect(file);
            assert!(
                clip.channels
                    .iter()
                    .any(|c| c.item == BLUEPRINT_ITEM && c.parameter == REMOTE_ALPHA),
                "{file} must bind gob_remotematerialalpha"
            );
        }
    }
}
