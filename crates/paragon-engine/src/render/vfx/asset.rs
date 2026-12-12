//! An effect read once ([`EffectAsset`]): its row, its model's parts, its phases' clips with the channels they drive,
//! and each emitter's material; and the library of the effects and materials read (`EffectLibrary`).

use crate::render::material::{distortion::DaoDistortion, effects::DaoVfx, effects::DaoVfxMesh};
use crate::render::vfx::materials::{VfxAssets, VfxMaterial};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_assets::{Effect, EffectRow};
use paragon_core::rendering::emitter::{decal_file, tag};
use paragon_core::rendering::visual_effect::phases::PLAYED;
use std::borrow::Cow;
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
    /// By item: an emitter's blueprint as core's simulation reads it, made from the model's once here.
    pub(crate) emitters: Vec<Option<paragon_core::rendering::emitter::blueprint::Emitter>>,
    pub(crate) phases: [Option<PhaseClip>; 4],
    /// By item: an emitter's material, where its family is drawn.
    pub(crate) materials: Vec<Option<VfxMaterial>>,
    /// By item: its splat's material, for a physics emitter with a splat of some width (the batch's maker, 0x0056110C).
    pub(crate) splat_materials: Vec<Option<Handle<DaoVfx>>>,
    /// Its model's mesh nodes (`mshh`) whose material's family is drawn ([`EffectLibrary::effect_meshes`]).
    pub(crate) meshes: Vec<EffectMesh>,
    pub(crate) remote_decal_file: OnceLock<String>,
}

impl EffectAsset {
    /// Item `item`'s emitter blueprint, where it is an emitter.
    pub(crate) fn emitter(&self, item: usize) -> Option<&paragon_core::rendering::emitter::blueprint::Emitter> {
        self.emitters.get(item).and_then(Option::as_ref)
    }

    pub(crate) fn remote_decal_file(&self) -> &str {
        self.remote_decal_file
            .get_or_init(|| decal_file(&self.effect.remote_decal))
    }
}

/// The selected model's first case-insensitive slot and scale, using core's `model_for_size` selection rule.
fn sized_model(sizes: &[(String, f32)], size: f32) -> Option<(usize, &str, f32)> {
    let sizes = &sizes[..sizes.iter().take_while(|(name, _)| !name.is_empty()).count()];
    let first = sizes.first()?;
    let (name, chosen) = if size > 0.0 && first.1 > 0.0 && size > first.1 {
        match sizes.windows(2).find(|w| size <= w[1].1) {
            Some([below, above]) if above.1 - size < size - below.1 => above,
            Some([below, _]) => below,
            _ => sizes.last()?,
        }
    } else {
        first
    };
    let ratio = if size > 0.0 && *chosen > 0.0 {
        size / chosen
    } else {
        1.0
    };
    let name = paragon_core::trim(name, &paragon_core::SPACE_AND_TAB)?;
    let slot = sizes.iter().position(|(model, _)| {
        paragon_core::trim(model, &paragon_core::SPACE_AND_TAB).is_some_and(|m| m.eq_ignore_ascii_case(name))
    })?;
    Some((slot, name, ratio))
}

/// An effect model's mesh node: the item it hangs from, its chunk and its material.
pub(crate) struct EffectMesh {
    pub(crate) item: usize,
    pub(crate) mesh: Handle<Mesh>,
    pub(crate) material: Handle<DaoVfxMesh>,
    /// A VFX mesh node's colour at rest ([`NodeMesh::material_colour`]), which its material is drawn with: the node's
    /// +0x1D0, copied from its blueprint as `ObjectNodeMeshBlueprint::Instantiate` (0x0057D010) makes the node, and the
    /// value its clips' MaterialColor channel (tag 36) drives (`ObjectNodeVFXMesh::GetExportValue` 0x00559FC0). None
    /// for a plain mesh node, which no such channel reaches (`ObjectNode::GetExportValue` 0x0055DBE0 answers none above
    /// tag 27, 0x0055DBE9).
    pub(crate) material_colour: Option<[f32; 4]>,
}

/// Every effect and VFX material read, by row and by material object.
#[derive(Resource, Default)]
pub struct EffectLibrary {
    pub(crate) materials: HashMap<String, Option<VfxMaterial>>,
    /// The effect meshes' materials, by material object and tint ("object/tint").
    pub(crate) mesh_materials: HashMap<String, Option<Handle<DaoVfxMesh>>>,
    /// Weapon trails' Pass 1 distortion materials (`Weapontrail.mat`), by material object and detail level.
    pub(crate) trail_distortions: HashMap<String, Option<Handle<DaoDistortion>>>,
    pub(crate) images: HashMap<String, Option<Handle<Image>>>,
    /// The model effects, by model in lower case.
    models: HashMap<String, Option<Arc<EffectAsset>>>,
    /// Cutscene model effects, by `(model in lower case, crust)`.
    cutscene_models: HashMap<(String, bool), Option<Arc<EffectAsset>>>,
    /// The rows read, by ID.
    rows: HashMap<i64, Option<EffectRow>>,
    /// The rows' effects by row, model slot and tint.
    sized: HashMap<(i64, usize, Option<[u32; 4]>), Option<Arc<EffectAsset>>>,
    /// Each appearance's PerSpace (apr_base), by its row.
    spaces: HashMap<i32, f32>,
    pub(crate) blanks: Option<(Handle<Image>, Handle<Image>)>,
}

impl EffectLibrary {
    /// Releases cached area VFX assets, materials, and images so strong Bevy asset handles do not accumulate across
    /// area transitions. Live `VisualEffect` entities keep their own `Arc<EffectAsset>` until they end.
    pub(crate) fn clear_area_assets(&mut self) {
        self.materials.clear();
        self.mesh_materials.clear();
        self.trail_distortions.clear();
        self.images.clear();
        self.models.clear();
        self.cutscene_models.clear();
        self.sized.clear();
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
        let made = self.build(install, definitions, assets, row, &model, tint); // CALL 0x007EA817, CALL 0x007EA986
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
    ) -> Option<Arc<EffectAsset>> {
        let key = ascii_lowercase(model.trim());
        if let Some(found) = self.models.get(key.as_ref()) {
            return found.clone();
        }
        let row = EffectRow {
            label: key.as_ref().to_owned(),
            kind: "D".into(),
            tree: if install.read(&format!("{key}.anb")).is_ok() {
                key.as_ref().to_owned()
            } else {
                String::new()
            },
            ..EffectRow::default()
        };
        let made = self.build(install, definitions, assets, row, &key, None); // CALL 0x007EA817, CALL 0x007EA986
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
        self.models.insert(key.into_owned(), made.clone());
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
        let key = ascii_lowercase(model.trim()).into_owned();
        if let Some(found) = self.cutscene_models.get(&(key.clone(), crust)) {
            return found.clone();
        }
        let row = EffectRow {
            label: key.clone(),
            kind: "D".into(),
            crust,
            ..EffectRow::default()
        };
        let made = self.build(install, definitions, assets, row, &key, None);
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
    ) -> Result<EffectAsset, String> {
        let id = row.id;
        // Trimmed of spaces and tabs (0x007EA809); a model of only those (or none) makes the exe's `substr` throw.
        let Some(model) = paragon_core::trim(model, &paragon_core::SPACE_AND_TAB) else {
            return Err("its row names no model".into());
        };
        let mut file = String::new();
        let crust = row.crust;
        let read = |file: &str| install.read(file).and_then(|b| Effect::parse(&b));
        let effect = paragon_core::rendering::model_node::create_model_node(model, |name| {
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
        let mut emitters = crate::render::vfx::emitter::blueprints(&effect);
        // The emitter blueprint's post-load (0x00561E30) prepares each age map (`PrepareAgeMap` 0x00560620).
        for emitter in emitters.iter_mut().flatten() {
            paragon_core::rendering::emitter::fill::prepare_age_map(&mut emitter.age_map);
        }
        let materials = effect
            .items
            .iter()
            .zip(&emitters)
            .map(|(item, blueprint)| {
                let emitter = item.emitter.as_ref()?;
                let blueprint = blueprint.as_ref()?;
                let mesh = blueprint.node_kind() == paragon_core::rendering::emitter::blueprint::NodeKind::Mesh;
                self.material(
                    install,
                    definitions,
                    assets,
                    emitter,
                    mesh,
                    blueprint.contact_sheet(),
                    tint,
                )
            })
            .collect();
        let splat_materials = emitters
            .iter()
            .map(|blueprint| {
                let emitter = blueprint.as_ref().filter(|e| e.is_physics_emitter)?;
                let splat = emitter.made_splat()?;
                // A contact sheet's from the splat's flipbook, where it has a type; else its material's own.
                let sheet = splat
                    .contact_sheet()
                    .map(|[columns, rows, frames, _]| Vec3::new(columns, rows, frames));
                match self.material_object(install, definitions, assets, &splat.material, sheet, None, false, true)? {
                    VfxMaterial::Sprite(handle) => Some(handle),
                    _ => None,
                }
            })
            .collect();
        // A row's model only: a model played by its name (a room's placed model, whose meshes the level draws, or a
        // projectile's) keeps its emitters alone.
        let meshes = if id != 0 {
            self.effect_meshes(install, definitions, assets, &effect, &file, tint)
        } else {
            Vec::new()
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
            emitters,
            effect,
            phases,
            materials,
            splat_materials,
            meshes,
            remote_decal_file: OnceLock::new(),
        })
    }
}

fn ascii_lowercase(name: &str) -> Cow<'_, str> {
    if name.bytes().any(|byte| byte.is_ascii_uppercase()) {
        Cow::Owned(name.to_ascii_lowercase())
    } else {
        Cow::Borrowed(name)
    }
}

/// A phase's clip, its channels bound by the exports they name (a channel naming none is
/// ignored, as the engine ignores it), and its events (`<clip>.evt` beside it).
pub(crate) fn phase_clip(install: &paragon_assets::Index, effect: &Effect, file: &str) -> Result<PhaseClip, String> {
    let clip = install
        .read(file)
        .and_then(|b| paragon_assets::Clip::parse(&b))
        .map_err(|e| e.to_string())?;
    let mut channels = Vec::new();
    for channel in clip.channels {
        let name = format!("{}_{}", channel.node, channel.what);
        let bound = effect.items.iter().enumerate().find_map(|(i, item)| {
            item.exports
                .iter()
                .find(|e| e.name.eq_ignore_ascii_case(&name))
                .map(|e| (i, e.parameter))
        });
        // The splat's colour multiplier is keyed by the pools' clips with no export of tag 37 in their models; the
        // blueprint's alpha (+0x26C) is 0 there (`FillSplats` 0x00540090 multiplies by it), so the channel is taken as
        // bound by its name, by which 0x0055D770 knows it: inferred.
        let bound = bound.or_else(|| {
            (tag::get_export_value_id(&channel.what) == Some(tag::SPLAT_COLOUR_MULTIPLIER))
                .then(|| {
                    effect
                        .items
                        .iter()
                        .position(|i| i.emitter.is_some() && i.name.eq_ignore_ascii_case(&channel.node))
                })
                .flatten()
                .map(|i| (i, tag::SPLAT_COLOUR_MULTIPLIER))
        });
        if let Some((item, parameter)) = bound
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
    use paragon_core::rendering::emitter::model_for_size;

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
        let no_sizes = [("small".to_owned(), 0.0), ("large".to_owned(), 2.0)];
        for models in [&sized[..], &no_sizes, &[(" \t".to_owned(), 1.0)][..], &[]] {
            for size in [f32::NAN, -1.0, 0.0, 0.5, 1.5, 2.0, 3.0, 4.0, 16.0] {
                assert_eq!(
                    sized_model(models, size).map(|(_, name, ratio)| (name.to_owned(), ratio)),
                    model_for_size(models, size),
                );
            }
        }
        assert_eq!(sized_model(&sized, 4.0), Some((1, "LARGE", 1.0)));
    }
}
