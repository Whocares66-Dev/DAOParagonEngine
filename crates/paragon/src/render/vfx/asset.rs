//! An effect read once ([`EffectAsset`]): its row, its model's parts, its phases' clips with the channels they drive, and
//! each emitter's material; and the library of the effects and materials read (`EffectLibrary`).

use crate::render::material::{DaoVfx, DaoVfxMesh};
use crate::render::render_path::AreaLook;
use crate::render::vfx::materials::{VfxAssets, VfxMaterial};
use crate::render::vfx::playing::PHASES;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use daolib_sys::{Effect, EffectRow};
use std::sync::Arc;

/// The engine's export tags (core's effect::Parameter) the clips drive.
pub(crate) mod tag {
    pub const ROTATION: u32 = 0;
    pub const TRANSLATION: u32 = 1;
    pub const GOB_ROTATION: u32 = 4;
    pub const GOB_TRANSLATION: u32 = 5;
    pub const LIFE: u32 = 6;
    pub const LIFE_RANGE: u32 = 7;
    pub const BIRTH_RATE: u32 = 8;
    pub const BIRTH_RATE_RANGE: u32 = 9;
    pub const INITIAL_SPEED: u32 = 10;
    pub const INITIAL_SPEED_RANGE: u32 = 11;
    pub const ACCELERATION: u32 = 12;
    pub const GRAVITY: u32 = 13;
    pub const ROTATION_SPEED: u32 = 14;
    pub const ROTATION_SPEED_RANGE: u32 = 15;
    pub const SPAWN_SPREAD_X: u32 = 16;
    pub const SPAWN_SPREAD_Y: u32 = 17;
    pub const MOVEMENT_SPREAD_X: u32 = 18;
    pub const MOVEMENT_SPREAD_Y: u32 = 19;
    pub const MOVEMENT_DELAY: u32 = 20;
    pub const SCALE_RANGE: u32 = 21;
    pub const TARGET_ATTRACTION: u32 = 22;
    pub const TARGET_RADIUS: u32 = 23;
    pub const COLOUR_MULTIPLIER: u32 = 28;
    pub const SCALE_X_MULTIPLIER: u32 = 29;
    pub const SCALE_Y_MULTIPLIER: u32 = 30;
    pub const LIGHT_COLOUR: u32 = 24;
    pub const LIGHT_RADIUS: u32 = 25;
    /// The node's own scale (node +0x110; GetExportValue 0x0055DBE0, DAOLib SCENE.md section 9).
    pub const SCALE: u32 = 27;
    pub const ROTATIONAL_ACCELERATION: u32 = 31;
    pub const WORLD_AXIS_ACCELERATION: u32 = 32;
    pub const REMOTE_TINT: u32 = 33;
    pub const REMOTE_FALLOFF: u32 = 34;
    pub const REMOTE_ALPHA: u32 = 35;
    pub const SPLAT_COLOUR_MULTIPLIER: u32 = 37;
    /// The bounding box's lower corner (`MinBBox`: 0x0055D80C).
    pub const MIN_BBOX: u32 = 2;
    /// The bounding box's upper corner (`MaxBBox`: 0x0055D823).
    pub const MAX_BBOX: u32 = 3;
    /// The GOB's scale (`GOBScale`: 0x0055D7F5).
    pub const GOB_SCALE: u32 = 26;
    /// A material's colour (`MaterialColor`: 0x0055DABE).
    pub const MATERIAL_COLOUR: u32 = 36;

    /// GraphicsStructures::GetExportValueId (0x0055D770): the tag an export's value name stands for, in any case; none
    /// (the exe's -1, 0x0055DAD9) for a name it does not know. Each name is tried in the exe's order, its tag the
    /// `MOV EAX` of its branch.
    pub fn get_export_value_id(name: &str) -> Option<u32> {
        const NAMES: [(&str, u32); 38] = [
            ("Rotation", ROTATION),                              // 0x0055D785
            ("Translation", TRANSLATION),                        // 0x0055D799
            ("Scale", SCALE),                                    // 0x0055D7B0
            ("GOBRotation", GOB_ROTATION),                       // 0x0055D7C7
            ("GOBTranslation", GOB_TRANSLATION),                 // 0x0055D7DE
            ("GOBScale", GOB_SCALE),                             // 0x0055D7F5
            ("MinBBox", MIN_BBOX),                               // 0x0055D80C
            ("MaxBBox", MAX_BBOX),                               // 0x0055D823
            ("Life", LIFE),                                      // 0x0055D83A
            ("LifeRange", LIFE_RANGE),                           // 0x0055D851
            ("Birthrate", BIRTH_RATE),                           // 0x0055D868
            ("BirthrateRange", BIRTH_RATE_RANGE),                // 0x0055D87F
            ("InitialSpeed", INITIAL_SPEED),                     // 0x0055D896
            ("InitialSpeedRange", INITIAL_SPEED_RANGE),          // 0x0055D8AD
            ("Acceleration", ACCELERATION),                      // 0x0055D8C4
            ("GravityMultiplier", GRAVITY),                      // 0x0055D8DB
            ("InitialRotationSpeed", ROTATION_SPEED),            // 0x0055D8F2
            ("InitialRotationSpeedRange", ROTATION_SPEED_RANGE), // 0x0055D909
            ("RotationalAcceleration", ROTATIONAL_ACCELERATION), // 0x0055D920
            ("SpawnSpreadX", SPAWN_SPREAD_X),                    // 0x0055D937
            ("SpawnSpreadY", SPAWN_SPREAD_Y),                    // 0x0055D94E
            ("MovementSpreadX", MOVEMENT_SPREAD_X),              // 0x0055D965
            ("MovementSpreadY", MOVEMENT_SPREAD_Y),              // 0x0055D97C
            ("InvMovementSpreadUpdateDelay", MOVEMENT_DELAY),    // 0x0055D993
            ("ScaleRange", SCALE_RANGE),                         // 0x0055D9AA
            ("TargetAttraction", TARGET_ATTRACTION),             // 0x0055D9C1
            ("TargetRadius", TARGET_RADIUS),                     // 0x0055D9D8
            ("AgeMapColorMultiplier", COLOUR_MULTIPLIER),        // 0x0055D9EF
            ("AgeMapScaleXMultiplier", SCALE_X_MULTIPLIER),      // 0x0055DA06
            ("AgeMapScaleYMultiplier", SCALE_Y_MULTIPLIER),      // 0x0055DA1D
            ("WorldAxisAcceleration", WORLD_AXIS_ACCELERATION),  // 0x0055DA34
            ("Color", LIGHT_COLOUR),                             // 0x0055DA4B
            ("Radius", LIGHT_RADIUS),                            // 0x0055DA62
            ("RemoteMaterialTintColor", REMOTE_TINT),            // 0x0055DA79
            ("RemoteMaterialFresnelFalloff", REMOTE_FALLOFF),    // 0x0055DA90
            ("RemoteMaterialAlpha", REMOTE_ALPHA),               // 0x0055DAA7
            ("MaterialColor", MATERIAL_COLOUR),                  // 0x0055DABE
            ("SplatColorMultiplier", SPLAT_COLOUR_MULTIPLIER),   // 0x0055DAD6: 0x26 - 1
        ];
        NAMES
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|&(_, id)| id)
    }
}

/// A phase's clip: its length, the channels bound to what they drive, its events' emitters.
pub(crate) struct PhaseClip {
    pub(crate) length: f32,
    /// As the file gives it: `GetStopMode` (0x007E9AD0) and FitDurationToVisual (0x0079FA70) count a clip of no length
    /// as none.
    pub(crate) seconds: f32,
    pub(crate) channels: Vec<Channel>,
    /// (seconds, the item of the emitter an event 16 names).
    /// Event 16's bursts: when, and which emitter (the item) or none for every burst emitter (an event with no text).
    pub(crate) events: Vec<(f32, Option<usize>)>,
}

impl PhaseClip {
    /// Time quantised to a 16-bit share of the clip's length, as its keys are.
    pub(crate) fn quantised(&self, time: f32) -> f32 {
        (time / self.length * 65535.0).floor() / 65535.0 * self.length
    }

    /// Its value for what a channel drives, where it keys that.
    pub(crate) fn value(&self, item: usize, parameter: u32, time: f32) -> Option<[f32; 4]> {
        self.channels
            .iter()
            .find(|c| c.item == item && c.parameter == parameter)
            .map(|c| c.sample(time))
    }
}

pub(crate) struct Channel {
    pub(crate) item: usize,
    pub(crate) parameter: u32,
    keys: Vec<(f32, [f32; 4])>,
}

impl Channel {
    /// The value at a time: linear between the keys, flat past the ends; rotations by nlerp's
    /// sibling, slerp (0x004CBC10 blends them so as rotations).
    fn sample(&self, t: f32) -> [f32; 4] {
        let keys = &self.keys;
        let Some(first) = keys.first() else { return [0.0; 4] };
        if t <= first.0 || keys.len() == 1 {
            return first.1;
        }
        let at = keys.partition_point(|k| k.0 <= t);
        if at >= keys.len() {
            return keys[keys.len() - 1].1;
        }
        let (a, b) = (keys[at - 1], keys[at]);
        let s = ((t - a.0) / (b.0 - a.0).max(1e-6)).clamp(0.0, 1.0);
        if matches!(self.parameter, tag::ROTATION | tag::GOB_ROTATION) {
            let q = Quat::from_array(a.1).slerp(Quat::from_array(b.1), s);
            return q.to_array();
        }
        std::array::from_fn(|i| a.1[i] + (b.1[i] - a.1[i]) * s)
    }
}

/// One step of the tree's weighted mean of a channel (0x00810E30: (acc W + v w) / (W + w); a rotation's by the running slerp,
/// 0x00811130).
pub(crate) fn blend_value(parameter: u32, acc: [f32; 4], v: [f32; 4], total: f32, w: f32) -> [f32; 4] {
    let s = w / (total + w);
    if matches!(parameter, tag::ROTATION | tag::GOB_ROTATION) {
        return Quat::from_array(acc).slerp(Quat::from_array(v), s).to_array();
    }
    std::array::from_fn(|i| acc[i] + (v[i] - acc[i]) * s)
}

/// An effect read once: its row, its model's parts, its phases' clips, each emitter's material.
pub struct EffectAsset {
    pub(crate) row: EffectRow,
    /// vfx_base's Priority (`CCVisualEffect::GetRowPriority` 0x007E9CA0, its column hash 0x76E5BBCB; 0 when missing).
    pub(crate) priority: i32,
    /// Its row's Tint, on its nodes with UseVariationTint (0x00546700).
    pub(crate) tint: Option<Vec4>,
    pub(crate) effect: Effect,
    pub(crate) phases: [Option<PhaseClip>; 4],
    /// By item: an emitter's material, where its family is drawn.
    pub(crate) materials: Vec<Option<VfxMaterial>>,
    /// By item: its splat's material, for a physics emitter with a splat of some width (the batch's maker, 0x0056110C).
    pub(crate) splat_materials: Vec<Option<Handle<DaoVfx>>>,
    /// Its model's mesh nodes (`mshh`) whose material's family is drawn ([`EffectLibrary::effect_meshes`]).
    pub(crate) meshes: Vec<EffectMesh>,
}

/// An effect model's mesh node: the item it hangs from, its chunk and its material.
pub(crate) struct EffectMesh {
    pub(crate) item: usize,
    pub(crate) mesh: Handle<Mesh>,
    pub(crate) material: Handle<DaoVfxMesh>,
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
    #[allow(clippy::too_many_arguments)]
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
        let materials = effect
            .items
            .iter()
            .map(|item| {
                let emitter = item.emitter.as_ref()?;
                self.material(install, definitions, assets, look, emitter, tint)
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
        .filter_map(|e| {
            // TriggerEmitterBurst (0x00549800): an empty name arms every burst emitter; a name, those it matches without
            // case, so an event naming no emitter arms none.
            if e.text.is_empty() {
                return Some((e.time as f32, None));
            }
            let item = effect
                .items
                .iter()
                .position(|i| i.emitter.is_some() && i.name.eq_ignore_ascii_case(&e.text))?;
            Some((e.time as f32, Some(item)))
        })
        .collect();
    Ok(PhaseClip {
        length: clip.length.max(1e-3),
        seconds: clip.length,
        channels,
        events,
    })
}

/// vfx_base's Tint as the row loader takes it (0x007E9EF2, 0x007EA5D5): `wcstoul(s, 0, 0)`, so
/// decimal, `0x` hex or `0` octal, read as 0xAARRGGBB and made (R, G, B, A) / 255; 0 for none.
fn tint_of(text: &str) -> Option<Vec4> {
    let s = text.trim();
    let value = if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u32::from_str_radix(hex, 16).ok()?
    } else if s.len() > 1 && s.starts_with('0') {
        u32::from_str_radix(&s[1..], 8).ok()?
    } else {
        s.parse::<u32>().ok()?
    };
    (value != 0).then(|| {
        let [a, r, g, b] = value.to_be_bytes();
        Vec4::new(f32::from(r), f32::from(g), f32::from(b), f32::from(a)) / 255.0
    })
}

/// m2da_base's Visual Effects, vfx_base (the table `GetRowPriority` asks `GdaStore::FindTable` for, 0x007E9CB0).
const VISUAL_EFFECTS: i32 = 8;

/// The hash of the name of vfx_base's Priority, the immediate the exe hands the table's getter (0x007E9CC8).
pub(crate) const PRIORITY_HASH: u32 = 0x76E5_BBCB;

/// `CCVisualEffect::GetRowPriority` (0x007E9CA0): vfx_base's Priority of the row with this ID, read by the table's int
/// getter by row ID and column hash (its slot +0x28, `CALL EDX` at 0x007E9CD0, the one `GETHASHEDM2DAINT` 0x00654700
/// calls); 0, the value the answer starts at (0x007E9CA6), where the install has no such table (`JZ` at 0x007E9CB9) or
/// the getter writes none (no such row or column).
///
/// Left: the exe reaches its table store through the global at 0x00C1D090 (0x007E9CA1), and `FindTable` (0x004DF580)
/// loads a table's worksheet on its first use (0x004DF5FC); here the tables are the host's `Data`. The getter's own
/// answer is dropped (nothing reads EAX after 0x007E9CD0), as `unwrap_or` drops it here.
pub(crate) fn get_row_priority(data: &dyn paragon_core::Data, row: u32) -> i32 {
    data.m2da_int_hashed(VISUAL_EFFECTS, PRIORITY_HASH as i32, row as i32)
        .unwrap_or(0)
}

/// The model of ModelName1 to 3 an owner of a size takes, and its scale (0x007EA550): the first
/// unless size and Size1 are both above 0; then the one whose Size is nearest (a tie the smaller,
/// one larger than all the last), scaled by size over its Size. ModelName2 and 3 count only with
/// Size1 above 0 (the row loader, 0x007E9E00).
fn model_for_size(sizes: &[(String, f32)], size: f32) -> Option<(String, f32)> {
    let (first, s0) = sizes.first()?;
    let mut chosen = (first.clone(), *s0);
    if size > 0.0 && *s0 > 0.0 && sizes.len() > 1 && size > *s0 {
        for i in 1..sizes.len() {
            let (name, s) = &sizes[i];
            if size <= *s {
                let (below, sb) = &sizes[i - 1];
                chosen = if s - size < size - sb {
                    (name.clone(), *s)
                } else {
                    (below.clone(), *sb)
                };
                break;
            }
            if i == sizes.len() - 1 {
                chosen = (name.clone(), *s);
            }
        }
    }
    let ratio = if size > 0.0 && chosen.1 > 0.0 {
        size / chosen.1
    } else {
        1.0
    };
    Some((chosen.0.trim().to_owned(), ratio))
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

/// The mesh nodes of a model hierarchy that name a .msh of their own (MMHNodeMeshName, 6307; a VFX mesh's), by node name
/// (MMHName, 6000) in lower case, walked through MMHChildren (6999). Read with core's generic GFF4 reader, as core's model
/// reader does not give the field.
pub(crate) fn node_mesh_files(bytes: &[u8]) -> HashMap<String, String> {
    const NAME: u32 = 6000;
    const NODE_MESH_NAME: u32 = 6307;
    const CHILDREN: u32 = 6999;
    let mut found = HashMap::new();
    let Ok(file) = daolib_sys::Gff4::parse(bytes) else {
        return found;
    };
    let mut stack: Vec<daolib_sys::Gff4Node<'_>> = file.root().into_iter().collect();
    while let Some(node) = stack.pop() {
        if let (Some(name), Some(mesh)) = (node.string(NAME), node.string(NODE_MESH_NAME))
            && !mesh.trim().is_empty()
        {
            found.insert(name.to_ascii_lowercase(), mesh);
        }
        stack.extend(node.list(CHILDREN));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rows_tint() {
        // Heal (90091) 4283203583 = 0xFF4C7FFF, light blue; War Cry 0xFFCC0000; none.
        let heal = tint_of("4283203583").unwrap();
        assert_eq!((heal * 255.0).round(), Vec4::new(76.0, 127.0, 255.0, 255.0));
        assert_eq!(tint_of("0xFFCC0000").unwrap(), Vec4::new(0.8, 0.0, 0.0, 1.0));
        assert_eq!(tint_of("0"), None);
        assert_eq!(tint_of(""), None);
    }

    #[test]
    fn a_model_by_its_owners_size() {
        let rings = [
            ("SR_PTY".to_owned(), 0.35),
            ("SR_PTY_M".to_owned(), 1.3),
            ("SR_PTY_L".to_owned(), 2.1),
        ];
        // lib-agent-2's worked cases: at 0.70 the small ring at twice; at 1.0 the medium at 0.77.
        let (m, r) = model_for_size(&rings, 0.7).unwrap();
        assert_eq!((m.as_str(), (r * 100.0).round()), ("SR_PTY", 200.0));
        let (m, r) = model_for_size(&rings, 1.0).unwrap();
        assert_eq!((m.as_str(), (r * 100.0).round()), ("SR_PTY_M", 77.0));
        assert_eq!(model_for_size(&rings, 9.0).unwrap().0, "SR_PTY_L");
        assert_eq!(model_for_size(&rings, 0.0).unwrap(), ("SR_PTY".to_owned(), 1.0));
        // One model, scaled all the same (the berserk crust on a giant spider).
        assert_eq!(
            model_for_size(&[("fxa_berserk_c".to_owned(), 0.35)], 0.7).unwrap().1,
            2.0
        );
        // Size1 0: the first alone, unscaled.
        assert_eq!(
            model_for_size(&[(" fxe_x".to_owned(), 0.0), ("b".to_owned(), 1.0)], 3.0).unwrap(),
            ("fxe_x".to_owned(), 1.0)
        );
    }

    /// The tree's weighted mean: a lone clip is itself whatever its weight; the fade moves between two.
    #[test]
    fn channels_blend_by_weight() {
        let v = blend_value(tag::BIRTH_RATE, [10.0, 0.0, 0.0, 0.0], [0.0; 4], 0.75, 0.25);
        assert!((v[0] - 7.5).abs() < 1e-5);
    }

    /// Tables of the test's own: each cell (table, column hash, row ID, value), read by the int getter by row ID and
    /// column hash. Any other table, column or row reads none, as a missing one does.
    struct Cells(Vec<(i32, u32, i32, i32)>);

    impl paragon_core::Data for Cells {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn m2da_int_hashed(&self, table: i32, column: i32, row: i32) -> Option<i32> {
            self.0
                .iter()
                .find(|c| (c.0, c.1, c.2) == (table, column as u32, row))
                .map(|c| c.3)
        }
    }

    /// A vfx_base of (row ID, Priority) rows.
    fn vfx_base(rows: &[(i32, i32)]) -> Cells {
        Cells(
            rows.iter()
                .map(|&(id, p)| (VISUAL_EFFECTS, PRIORITY_HASH, id, p))
                .collect(),
        )
    }

    /// 0x007E9CA0: a row's priority is its Priority cell in vfx_base (table 8, 0x007E9CB0) by the column hash 0x76E5BBCB
    /// (0x007E9CC8), as stored: a negative one and 0 too (0x007E9CD2).
    #[test]
    fn get_row_priority_0x007e9ca0_reads_the_rows_priority_cell() {
        assert_eq!(VISUAL_EFFECTS, 8);
        assert_eq!(PRIORITY_HASH, 0x76E5_BBCB);
        let table = vfx_base(&[(5, 30), (6, -4), (7, 0)]);
        assert_eq!(get_row_priority(&table, 5), 30);
        assert_eq!(get_row_priority(&table, 6), -4);
        assert_eq!(get_row_priority(&table, 7), 0);
    }

    /// 0x007E9CA0: the row is found by its ID (passed as it is, 0x007E9CC4), not its position: a table whose rows are
    /// 100 and 200 answers each its own and nothing at positions 0 and 1.
    #[test]
    fn get_row_priority_0x007e9ca0_finds_the_row_by_its_id_not_its_position() {
        let table = vfx_base(&[(100, 11), (200, 22)]);
        assert_eq!(get_row_priority(&table, 100), 11);
        assert_eq!(get_row_priority(&table, 200), 22);
        assert_eq!(get_row_priority(&table, 0), 0);
        assert_eq!(get_row_priority(&table, 1), 0);
    }

    /// 0x007E9CA0: a row ID the table has not gives 0, the value the answer starts at (0x007E9CA6).
    #[test]
    fn get_row_priority_0x007e9ca0_gives_0_for_a_row_the_table_has_not() {
        let table = vfx_base(&[(5, 30)]);
        assert_eq!(get_row_priority(&table, 9), 0);
        assert_eq!(get_row_priority(&table, u32::MAX), 0);
    }

    /// 0x007E9CA0: a vfx_base without the Priority column gives 0 (0x007E9CA6), whatever its row holds under another.
    #[test]
    fn get_row_priority_0x007e9ca0_gives_0_without_the_priority_column() {
        let table = Cells(vec![(VISUAL_EFFECTS, 0x1234, 5, 30)]);
        assert_eq!(get_row_priority(&table, 5), 0);
    }

    /// 0x007E9CA0: with no table 8 any row gives 0 (`JZ` at 0x007E9CB9); another table's cell under the same hash
    /// gives nothing.
    #[test]
    fn get_row_priority_0x007e9ca0_gives_0_without_the_table() {
        let other = Cells(vec![(9, PRIORITY_HASH, 5, 30)]);
        assert_eq!(get_row_priority(&other, 5), 0);
        assert_eq!(get_row_priority(&Cells(Vec::new()), 5), 0);
    }

    fn ids(names: &[&str]) -> Vec<Option<u32>> {
        names.iter().map(|n| tag::get_export_value_id(n)).collect()
    }

    #[test]
    fn export_ids_of_the_node_and_its_box() {
        assert_eq!(
            ids(&[
                "Rotation",
                "Translation",
                "Scale",
                "GOBRotation",
                "GOBTranslation",
                "GOBScale",
                "MinBBox",
                "MaxBBox"
            ]),
            [
                tag::ROTATION,
                tag::TRANSLATION,
                tag::SCALE,
                tag::GOB_ROTATION,
                tag::GOB_TRANSLATION,
                tag::GOB_SCALE,
                tag::MIN_BBOX,
                tag::MAX_BBOX
            ]
            .map(Some)
        );
        assert_eq!(
            ids(&["Rotation", "Scale", "GOBScale", "MaxBBox"]),
            [0, 27, 26, 3].map(Some)
        );
    }

    #[test]
    fn export_ids_of_life_birth_speed_and_rotation() {
        assert_eq!(
            ids(&[
                "Life",
                "LifeRange",
                "Birthrate",
                "BirthrateRange",
                "InitialSpeed",
                "InitialSpeedRange",
                "Acceleration",
                "GravityMultiplier",
                "InitialRotationSpeed",
                "InitialRotationSpeedRange",
                "RotationalAcceleration",
            ]),
            [
                tag::LIFE,
                tag::LIFE_RANGE,
                tag::BIRTH_RATE,
                tag::BIRTH_RATE_RANGE,
                tag::INITIAL_SPEED,
                tag::INITIAL_SPEED_RANGE,
                tag::ACCELERATION,
                tag::GRAVITY,
                tag::ROTATION_SPEED,
                tag::ROTATION_SPEED_RANGE,
                tag::ROTATIONAL_ACCELERATION,
            ]
            .map(Some)
        );
        assert_eq!(
            ids(&["Life", "InitialRotationSpeedRange", "RotationalAcceleration"]),
            [6, 15, 31].map(Some)
        );
    }

    #[test]
    fn export_ids_of_spread_scale_range_and_target() {
        assert_eq!(
            ids(&[
                "SpawnSpreadX",
                "SpawnSpreadY",
                "MovementSpreadX",
                "MovementSpreadY",
                "InvMovementSpreadUpdateDelay",
                "ScaleRange",
                "TargetAttraction",
                "TargetRadius",
            ]),
            [
                tag::SPAWN_SPREAD_X,
                tag::SPAWN_SPREAD_Y,
                tag::MOVEMENT_SPREAD_X,
                tag::MOVEMENT_SPREAD_Y,
                tag::MOVEMENT_DELAY,
                tag::SCALE_RANGE,
                tag::TARGET_ATTRACTION,
                tag::TARGET_RADIUS,
            ]
            .map(Some)
        );
        assert_eq!(ids(&["SpawnSpreadX", "TargetRadius"]), [16, 23].map(Some));
    }

    #[test]
    fn export_ids_of_age_map_world_axis_and_light() {
        assert_eq!(
            ids(&[
                "AgeMapColorMultiplier",
                "AgeMapScaleXMultiplier",
                "AgeMapScaleYMultiplier",
                "WorldAxisAcceleration",
                "Color",
                "Radius",
            ]),
            [
                tag::COLOUR_MULTIPLIER,
                tag::SCALE_X_MULTIPLIER,
                tag::SCALE_Y_MULTIPLIER,
                tag::WORLD_AXIS_ACCELERATION,
                tag::LIGHT_COLOUR,
                tag::LIGHT_RADIUS,
            ]
            .map(Some)
        );
        assert_eq!(
            ids(&["AgeMapColorMultiplier", "WorldAxisAcceleration", "Color", "Radius"]),
            [28, 32, 24, 25].map(Some)
        );
    }

    #[test]
    fn export_ids_of_materials_and_splats() {
        assert_eq!(
            ids(&[
                "RemoteMaterialTintColor",
                "RemoteMaterialFresnelFalloff",
                "RemoteMaterialAlpha",
                "MaterialColor",
                "SplatColorMultiplier",
            ]),
            [
                tag::REMOTE_TINT,
                tag::REMOTE_FALLOFF,
                tag::REMOTE_ALPHA,
                tag::MATERIAL_COLOUR,
                tag::SPLAT_COLOUR_MULTIPLIER,
            ]
            .map(Some)
        );
        assert_eq!(
            ids(&["RemoteMaterialTintColor", "MaterialColor", "SplatColorMultiplier"]),
            [33, 36, 37].map(Some)
        );
    }

    #[test]
    fn export_ids_ignore_case() {
        assert_eq!(
            tag::get_export_value_id("splatcolormultiplier"),
            Some(tag::SPLAT_COLOUR_MULTIPLIER)
        );
        assert_eq!(tag::get_export_value_id("ROTATION"), Some(tag::ROTATION));
        assert_eq!(tag::get_export_value_id("gobScale"), Some(tag::GOB_SCALE));
        assert_eq!(tag::get_export_value_id("minbbox"), Some(tag::MIN_BBOX));
    }

    #[test]
    fn export_ids_match_whole_names() {
        assert_eq!(
            ids(&["Rotations", "Rot", "ScaleRangeX", "Rotation ", " Scale"]),
            [None; 5]
        );
        // A longer name is its own, not the shorter one it begins with.
        assert_eq!(tag::get_export_value_id("ScaleRange"), Some(tag::SCALE_RANGE));
        assert_eq!(tag::get_export_value_id("GOBRotation"), Some(tag::GOB_ROTATION));
    }

    #[test]
    fn unknown_export_names_have_no_id() {
        assert_eq!(ids(&["", "Opacity", "Colour", "SplatColor"]), [None; 4]);
    }
}
