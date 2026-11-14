//! An effect read once ([`EffectAsset`]): its row, its model's parts, its phases' clips with the channels they drive, and
//! each emitter's material; and the library of the effects and materials read (`EffectLibrary`).

use crate::render::material::{DaoVfx, DaoVfxMesh};
use crate::render::render_path::AreaLook;
use crate::render::vfx::materials::{VfxAssets, VfxMaterial};
use crate::render::vfx::playing::PHASES;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use daolib_sys::{Effect, EffectRow};
use paragon_core::emitter::get_row_priority;
use paragon_core::emitter::model_for_size;
use paragon_core::emitter::tag;
use std::sync::Arc;

use paragon_core::visual_effect::{Channel, PhaseClip};

/// An effect read once: its row, its model's parts, its phases' clips, each emitter's material.
pub struct EffectAsset {
    pub(crate) row: EffectRow,
    /// vfx_base's Priority (`CCVisualEffect::GetRowPriority` 0x007E9CA0, its column hash 0x76E5BBCB; 0 when missing).
    pub(crate) priority: i32,
    /// Its row's Tint, on its nodes with UseVariationTint (0x00546700).
    pub(crate) tint: Option<Vec4>,
    pub(crate) effect: Effect,
    /// By item: an emitter's blueprint as core's simulation reads it, made from the model's once here.
    pub(crate) emitters: Vec<Option<paragon_core::emitter::blueprint::Emitter>>,
    pub(crate) phases: [Option<PhaseClip>; 4],
    /// By item: an emitter's material, where its family is drawn.
    pub(crate) materials: Vec<Option<VfxMaterial>>,
    /// By item: its splat's material, for a physics emitter with a splat of some width (the batch's maker, 0x0056110C).
    pub(crate) splat_materials: Vec<Option<Handle<DaoVfx>>>,
    /// Its model's mesh nodes (`mshh`) whose material's family is drawn ([`EffectLibrary::effect_meshes`]).
    pub(crate) meshes: Vec<EffectMesh>,
}

impl EffectAsset {
    /// Item `item`'s emitter blueprint, where it is an emitter.
    pub(crate) fn emitter(&self, item: usize) -> Option<&paragon_core::emitter::blueprint::Emitter> {
        self.emitters.get(item).and_then(Option::as_ref)
    }
}

/// An effect model's mesh node: the item it hangs from, its chunk and its material.
pub(crate) struct EffectMesh {
    pub(crate) item: usize,
    pub(crate) mesh: Handle<Mesh>,
    pub(crate) material: Handle<DaoVfxMesh>,
    /// A VFX mesh node's colour at rest ([`NodeMesh::material_colour`]), which its material is drawn with: the node's +0x1D0,
    /// copied from its blueprint as `ObjectNodeMeshBlueprint::Instantiate` (0x0057D010) makes the node, and the value its
    /// clips' MaterialColor channel (tag 36) drives (`ObjectNodeVFXMesh::GetExportValue` 0x00559FC0). None for a plain mesh
    /// node, which no such channel reaches (`ObjectNode::GetExportValue` 0x0055DBE0 answers none above tag 27, 0x0055DBE9).
    pub(crate) material_colour: Option<[f32; 4]>,
}

/// Every effect and VFX material read, by row and by material object.
#[derive(Resource, Default)]
pub struct EffectLibrary {
    pub(crate) materials: HashMap<String, Option<VfxMaterial>>,
    /// The effect meshes' materials, by material object and tint ("object/tint").
    pub(crate) mesh_materials: HashMap<String, Option<Handle<DaoVfxMesh>>>,
    pub(crate) images: HashMap<String, Option<Handle<Image>>>,
    /// The model effects, by model in lower case.
    models: HashMap<String, Option<Arc<EffectAsset>>>,
    /// The rows read, by ID.
    rows: HashMap<i64, Option<EffectRow>>,
    /// The rows' effects by the model each loads, by row and model in lower case.
    sized: HashMap<(i64, String, Option<[u32; 4]>), Option<Arc<EffectAsset>>>,
    /// Each appearance's PerSpace (apr_base), by its row.
    spaces: HashMap<i32, f32>,
    pub(crate) blanks: Option<(Handle<Image>, Handle<Image>)>,
}

impl EffectLibrary {
    /// A row's effect for an owner of a size (its PerSpace; 0 for anything but a creature), and
    /// the scale it is drawn at: the model of ModelName1 to 3 whose Size is nearest, scaled by
    /// size over Size ([`model_for_size`]).
    pub(crate) fn effect(
        &mut self,
        install: &daolib_sys::Index,
        definitions: &daolib_sys::Materials,
        assets: &mut VfxAssets,
        look: &AreaLook,
        id: i64,
        size: f32,
    ) -> Option<(Arc<EffectAsset>, f32)> {
        self.effect_tinted(install, definitions, assets, look, id, size, None) // LoadFromRow, CALL 0x0079DBF0
    }

    /// [`Self::effect`] for an effect that gives its visual a tint of its own (`CGameEffect::GetVisualParams` 0x0079F540: engine
    /// vector 3 with w = 1, when engine int 4 is set): `LoadFromRow` (0x007EA550) hands the params' tint to `VfxObject::SetTint`
    /// (CALL 0x007EAA6E) where it has one, else the row's own (CALL 0x007EAA84). The tint reaches the nodes with UseVariationTint
    /// as the row's does, so it is the asset's tint; an asset is made for each tint.
    pub(crate) fn effect_tinted(
        &mut self,
        install: &daolib_sys::Index,
        definitions: &daolib_sys::Materials,
        assets: &mut VfxAssets,
        look: &AreaLook,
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
            .clone()?;
        let (model, ratio) = model_for_size(&row.sizes, size)?;
        let key = (
            id,
            model.to_ascii_lowercase(),
            tint.map(|t| t.to_array().map(f32::to_bits)),
        );
        if let Some(found) = self.sized.get(&key) {
            return found.clone().map(|a| (a, ratio));
        }
        let made = self.build(install, definitions, assets, look, row, &model, tint); // CALL 0x007EA817, CALL 0x007EA986
        if let Err(e) = &made {
            warn!("visual effect {id}: {e}");
        }
        let made = made.ok().map(Arc::new);
        self.sized.insert(key, made.clone());
        made.map(|a| (a, ratio))
    }

    /// A creature's size, its appearance's PerSpace (`CCCreature`'s slot 39, 0x006A21A0: `paragon_core::per_space_of`).
    pub(crate) fn space_of(&mut self, install: &daolib_sys::Index, appearance: i32) -> f32 {
        *self.spaces.entry(appearance).or_insert_with(|| {
            let data = crate::scripting::install_data::InstallData::new(install, None);
            paragon_core::per_space_of(Some(&data), appearance)
        })
    }

    /// A model played as an effect, its tree the model's name (as a projectile's model's is).
    pub(crate) fn model_effect(
        &mut self,
        install: &daolib_sys::Index,
        definitions: &daolib_sys::Materials,
        assets: &mut VfxAssets,
        look: &AreaLook,
        model: &str,
    ) -> Option<Arc<EffectAsset>> {
        let key = model.trim().to_ascii_lowercase();
        if let Some(found) = self.models.get(&key) {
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
        let made = self.build(install, definitions, assets, look, row, &key, None); // CALL 0x007EA817, CALL 0x007EA986
        if let Err(e) = &made {
            warn!("model effect {key}: {e}");
        }
        let made = made.ok().map(Arc::new);
        self.models.insert(key, made.clone());
        made
    }

    /// An effect of a row with the model it loads (trimmed, as 0x004C3310 trims it; the name
    /// as given, then with `.mmh`, as 0x005275C0 retries).
    fn build(
        &mut self,
        install: &daolib_sys::Index,
        definitions: &daolib_sys::Materials,
        assets: &mut VfxAssets,
        look: &AreaLook,
        row: EffectRow,
        model: &str,
        tint_override: Option<Vec4>,
    ) -> Result<EffectAsset, String> {
        let id = row.id;
        // Trimmed of spaces and tabs (0x007EA809); a model of only those (or none) makes the exe's `substr` throw.
        let Some(model) = paragon_core::ec_string::trim(model, &paragon_core::ec_string::SPACE_AND_TAB) else {
            return Err("its row names no model".into());
        };
        let model = model.to_ascii_lowercase();
        let mut file = String::new();
        let crust = row.crust;
        let read = |file: &str| install.read(file).and_then(|b| Effect::parse(&b));
        let mut effect = paragon_core::model_node::create_model_node(&model, |name| {
            // Only a crust row's model is a crust object (`AnimBaseVFX::LoadModel`'s test at 0x00A67884): each attempt
            // asks the manager for the blueprint of the name cut before its `.mmh` (0x00579EB0), whose file is that
            // name with the extension added back (`LoadObjectBlueprint` 0x0057A6F0). Any other row's model is read by
            // the name as given.
            if crust {
                paragon_core::model_node::create_crust_object_direct(name, |blueprint| {
                    file = format!("{blueprint}{}", paragon_core::model_node::CRUST_NAME_EXTENSION);
                    read(&file)
                })
            } else {
                file = name.to_owned();
                read(name)
            }
        })
        .map_err(|e| format!("{file}: {e}"))?;
        halve_age_map_scales(&mut effect);
        let tree = format!("{}.anb", row.tree.trim().to_ascii_lowercase());
        let phases = PHASES.map(|animation| {
            if row.tree.trim().is_empty() {
                return None;
            }
            let file = install.anim_clip_in_tree(&tree, animation)?;
            phase_clip(install, &effect, &file)
                .map_err(|e| warn!("visual effect {id}: {file}: {e}"))
                .ok()
        });
        let tint = tint_override.or_else(|| tint_of(&row.tint)); // 0x007EAA6E (the params' tint) before 0x007EAA84 (the row's)
        let emitters = crate::render::vfx::emitter::blueprints(&effect);
        let materials = effect
            .items
            .iter()
            .zip(&emitters)
            .map(|(item, blueprint)| {
                let emitter = item.emitter.as_ref()?;
                let mesh = blueprint
                    .as_ref()
                    .is_some_and(paragon_core::emitter::sim::is_mesh_emitter);
                self.material(install, definitions, assets, look, emitter, mesh, tint)
            })
            .collect();
        let splat_materials = effect
            .items
            .iter()
            .map(|item| {
                let emitter = item.emitter.as_ref().filter(|e| e.is_physics_emitter)?;
                let splat = emitter.splat.as_ref()?;
                // A contact sheet's from the splat's flipbook, where it has a type; else its material's own.
                let sheet = paragon_core::emitter_update::create_physics_emitter(
                    splat.width,
                    splat.flipbook_type,
                    splat.flipbook_rows,
                    splat.flipbook_columns,
                )?
                .map(|[columns, rows, frames, _]| Vec3::new(columns, rows, frames));
                match self.material_object(install, definitions, assets, look, &splat.material, sheet, None, false)? {
                    VfxMaterial::Sprite(handle) => Some(handle),
                    _ => None,
                }
            })
            .collect();
        // A row's model only: a model played by its name (a room's placed model, whose meshes the level draws, or a
        // projectile's) keeps its emitters alone.
        let meshes = if id != 0 {
            self.effect_meshes(install, definitions, assets, look, &effect, &file, tint)
        } else {
            Vec::new()
        };
        info!(
            "visual effect {id} {}: {model}, {} emitters, {} meshes, phases {:?}",
            row.label,
            effect.items.iter().filter(|i| i.emitter.is_some()).count(),
            meshes.len(),
            phases.iter().map(Option::is_some).collect::<Vec<_>>()
        );
        // A model played by its name has no row (id 0, [`EffectLibrary::model_effect`]'s row): no priority.
        let priority = u32::try_from(id).ok().filter(|&id| id != 0).map_or(0, |id| {
            get_row_priority(&crate::scripting::install_data::InstallData::new(install, None), id)
        });
        Ok(EffectAsset {
            row,
            priority,
            tint,
            emitters,
            effect,
            phases,
            materials,
            splat_materials,
            meshes,
        })
    }
}

/// A phase's clip, its channels bound by the exports they name (a channel naming none is
/// ignored, as the engine ignores it), and its events (`<clip>.evt` beside it).
fn phase_clip(install: &daolib_sys::Index, effect: &Effect, file: &str) -> Result<PhaseClip, String> {
    let clip = install
        .read(file)
        .and_then(|b| daolib_sys::Clip::parse(&b))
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
        // The splat's colour multiplier is keyed by the pools' clips with no export of tag 37 in their models; the blueprint's
        // alpha (+0x26C) is 0 there (`FillSplats` 0x00540090 multiplies by it), so the channel is taken as bound by its
        // name, by which 0x0055D770 knows it: inferred.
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
        .and_then(|b| daolib_sys::clip_events(&b).ok())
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
    })
}

/// vfx_base's Tint as the row loader takes it (core's `visual_effect::tint_of`), as the materials' colour.
fn tint_of(text: &str) -> Option<Vec4> {
    paragon_core::visual_effect::tint_of(text).map(Vec4::from_array)
}

/// The emitter blueprint's post-load (0x00561E30, ID 8425) walks its age map (0x00560620, ID 8402) and halves every
/// key's ScaleX and ScaleY (the double 0.5 at 0xAE70F8; lib-agent-2's reading, 2026-10-20), so a key is a half
/// extent by the time the fills read it: the corners P -/+ A -/+ B (0x00550BBB) on unit axes make a sprite's full
/// edge key x multiplier x size x S squared as the file gives the key, a ribbon's full width key y x multiplier x
/// size. elgara-agent's captures of the unmodified game agree (the Fade fire's FireTall 3.46 x 1.73 m and Glow 3.75
/// x 2.75 m, the tower candle's glow 0.19 x 0.15 m and ribbons 0.035 to 0.025 m). The post-load's second call
/// (0x00561E9F) halves the splat's own age map (+0x250) when its width (+0x210) is above 0; a splat's size is its width and
/// height, its map's scales unread, so that one is left.
fn halve_age_map_scales(effect: &mut Effect) {
    for emitter in effect.items.iter_mut().filter_map(|i| i.emitter.as_mut()) {
        for key in &mut emitter.age_map {
            key.scale_x *= 0.5;
            key.scale_y *= 0.5;
        }
    }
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
    // The fields' ids (DAOLib dev/gff4_fields.csv); the VFX mesh's two are those `ReadMeshBlueprint` asks for, 0x18BE and
    // 0x18BF.
    const NAME: u32 = 6000;
    const NODE_MESH_NAME: u32 = 6307;
    const IS_VFX_MESH: u32 = 6334;
    const MATERIAL_COLOUR: u32 = 6335;
    const CHILDREN: u32 = 6999;
    let mut found = HashMap::new();
    let Ok(file) = daolib_sys::Gff4::parse(bytes) else {
        return found;
    };
    let mut stack: Vec<daolib_sys::Gff4Node<'_>> = file.root().into_iter().collect();
    while let Some(node) = stack.pop() {
        if let Some(name) = node.string(NAME) {
            let mesh_file = node.string(NODE_MESH_NAME).filter(|mesh| !mesh.trim().is_empty());
            let material_colour = node.int(IS_VFX_MESH).is_some_and(|is| is != 0).then(|| {
                let read = node.floats(MATERIAL_COLOUR);
                <[f32; 4]>::try_from(read.as_slice()).unwrap_or(WHITE)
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
        stack.extend(node.list(CHILDREN));
    }
    found
}
