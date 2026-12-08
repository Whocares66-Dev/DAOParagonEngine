//! A creature's spawn: its figure assembled from its template and looks, its weapons, and what it was drawn with.

use crate::convert;
use crate::world::level::lights::ObjectLighting;
use crate::world::level::loader::Loader;
use crate::world::level::model_tree::{Assembly, lod_drawable, morph_node_parameters, spawn_model_tree};
use bevy::mesh::skinning::SkinnedMeshInverseBindposes;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_assets::Index;
use paragon_core::animation::character::tint_slot;
use paragon_core::rendering::model_node::{LodUndrawn, level_bit};
use paragon_core::world::area::{height_from_apr_base, size_from_apr_base};
use paragon_data::tables::Tables;

/// A creature's size as its appearance object keeps it (CAppearance +0x68):
/// `paragon_core::world::area::size_from_apr_base` (0x00748A40) of its apr_base row (the columns by their names'
/// hashes: CRC-32 of the UTF-16 names), its height the one its sizing stored where `height` gives it (core's
/// `appearance::height`), else the row's at `gender`.
pub fn appearance_size(install: &Index, appearance: i32, gender: i32, height: Option<f32>) -> f32 {
    let number = |column: &str| {
        install
            .table_number("apr_base.gda", appearance, column)
            .ok()
            .map(|v| v as f32)
    };
    let mut size = size_from_apr_base(number, gender);
    if let Some(height) = height {
        size.height = height;
    }
    size.size()
}

/// A creature's height as its appearance object keeps it (CAppearance +0x64, set by 0x007484E0 from 0x00748A40):
/// `height_from_apr_base` of its merged apr_ row.
pub fn appearance_height(install: &Index, appearance: i32, gender: i32) -> f32 {
    let number = |column: &str| {
        install
            .worksheet_cell(2, appearance, column)
            .ok()
            .and_then(|c| c.number())
            .map(|h| h as f32)
    };
    height_from_apr_base(number, gender)
}

/// What a creature was drawn with.
pub(super) struct Creature {
    /// Its figure's entity (`figure::FigureOf`): what holds entities of its parts is a component of it.
    pub(super) figure: Entity,
    /// Its models, the skeleton first.
    pub(super) models: Vec<String>,
    /// Its row of apr_base, when it is a template.
    pub(super) appearance: Option<i32>,
    /// 1 male, 2 female, 3 other.
    pub(super) gender: i32,
    pub(super) drawn: usize,
    /// Its skeleton's rest translations as posed (the face's the head's), for its clips.
    pub(super) rest: bevy::platform::collections::HashMap<String, Vec3>,
    /// Its animation scale (apr_base's ModelScaleX/Y/Z, core's `animation::character::model_scale`; `Vec3::ONE` where
    /// the row gives none or its head was not built): what its clips' translation keys are multiplied by
    /// (`anim::bevy_clip_scaled`).
    pub(super) animation_scale: Vec3,
    /// The model-space bind places of the nodes `CCCreature::EyesLocal` reads
    /// (`paragon_core::game_modes::staging::EYE_NODES`), by name in lower case.
    pub(super) bind: bevy::platform::collections::HashMap<String, Vec3>,
    /// The weapon set record its weapons make (`CCCombatData` +0x1C, `weapon_record`).
    pub(super) record: paragon_core::game::combat::combat_data::WeaponSet,
    /// The trees of its animation set as its model is built (`paragon_core::animation::trees::built_trees`), then the
    /// arrangements a draw, a sheathe and the combat trees put the list in (`arrangements`): the clips of the figure
    /// are made for each.
    pub(super) arrangements: Vec<paragon_core::animation::trees::TreeSet>,
    /// The bones its look-at turns (lookat.rs), by name in lower case.
    pub(super) look_bones: HashMap<String, Entity>,
    /// Its face's animation: the actor its head names and the bones that actor moves (face.rs).
    pub(super) face: Option<crate::creature::face::FaceRig>,
}

/// A weapon's holder and its two places: the node and push it hangs at sheathed, and drawn.
#[derive(Clone, Copy, Debug)]
pub struct Wielded {
    pub holder: Entity,
    /// The appearance slot it is in: 3 the main hand, 4 the off hand.
    pub slot: i32,
    pub sheathed: (Entity, Transform),
    pub drawn: Option<(Entity, Transform)>,
}

/// The appearance slot of the main hand (`ActionDrawWeapon::Update`'s first `AttachSlot`, PUSH 0x3 at 0x007D1225).
pub const MAIN_HAND_SLOT: i32 = 3;

impl Wielded {
    /// Of a (main hand, off hand) pair, this weapon's: by its appearance slot, slot 3 the main hand's and slot 4 the
    /// off hand's (0x007D1225, 0x007D1239), whatever hand its drawn node is in (a bow in slot 3 is held in the left):
    /// `AttachSlot` hands `AttachWeaponToNode` the slot (PUSH EDX at 0x007CFE5E, CALL 0x007CFE5F), not a hand.
    pub fn of_hands(&self, (main, off): (bool, bool)) -> bool {
        if self.slot == MAIN_HAND_SLOT { main } else { off }
    }
}

/// The base item of the item in a slot of a creature's equipment (its `.uti`'s BaseItem).
fn base_item_of(install: &Index, equipment: &[paragon_assets::LookItem], slot: i32) -> Option<i32> {
    let item = equipment.iter().find(|i| i.slot == slot)?;
    let bytes = install.read(&format!("{}.uti", item.template)).ok()?;
    paragon_formats::template::Template::parse(&bytes)
        .ok()?
        .item()
        .base_item()
}

/// The weapon set record a figure's equipment makes, the creature's own rule (core's `WeaponSet::of_hands`,
/// `RefreshWeaponStyleTrees` 0x006B8D40): the figure is built from its look, whose items no creature of the rules may
/// hold yet, so the record is worked from the look's main and off hand (their templates' base items) rather than read
/// from a creature's combat data. None for a figure with no appearance row or one that is no combat humanoid, the
/// record a creature is made with.
fn weapon_record(
    install: &Index,
    appearance: Option<i32>,
    main: Option<i32>,
    offhand: Option<i32>,
) -> paragon_core::game::combat::combat_data::WeaponSet {
    let data = crate::scripting::install_data::InstallData::new(install, None);
    appearance
        .and_then(|a| paragon_core::game::combat::combat_data::WeaponSet::of_hands(&data, a, main, offhand))
        .unwrap_or(paragon_core::game::combat::combat_data::WeaponSet::None)
}

/// The trees of a creature's animation set as `BuildModel` builds it (`paragon_core::animation::trees::built_trees`),
/// for its appearance, gender and equipment, its weapons sheathed and the combat trees off, and the four arrangements
/// the list takes from there: the first is the built list, then the combat trees on and off with the weapons drawn and
/// sheathed.
fn built_arrangements(
    install: &Index,
    appearance: Option<i32>,
    gender: i32,
    main: Option<i32>,
    record: paragon_core::game::combat::combat_data::WeaponSet,
) -> Vec<paragon_core::animation::trees::TreeSet> {
    use paragon_core::animation::trees::{AppearanceTrees, WieldModel, WieldTrees, built_trees};
    let data = crate::scripting::install_data::InstallData::new(install, None);
    let a = AppearanceTrees::of(&data, appearance.unwrap_or(1));
    let main = main.map(|base| WieldModel::of(&data, base));
    let base = built_trees(
        &a,
        gender == 2,
        &crate::creature::trees::has_resource(install),
        false,
        &[],
        record,
        main.as_ref(),
    );
    let wield = WieldTrees::of(record, main.as_ref());
    let mut all = Vec::with_capacity(5);
    all.push(base);
    for (on, equip) in [(true, true), (true, false), (false, true), (false, false)] {
        let mut set = all[0].clone();
        set.set_combat_trees(on, &a, &[]);
        set.update_weapon_trees(equip, &a, &wield);
        all.push(set);
    }
    all
}

/// A creature template's equipment in its active weapon set (its Equip_ItemList: each entry's slot
/// its struct ID, its set its SetNumber, -1 for all): the slot and the item's `.uti` (its TemplateResRef, else its
/// InventoryRes, as `CCItem::LoadFromListEntry` 0x00753800 takes it).
fn template_equipment(install: &Index, utc: &str) -> Vec<paragon_assets::LookItem> {
    let Ok(file) = install.read(&format!("{utc}.utc")) else {
        return Vec::new();
    };
    let Ok(template) = paragon_formats::template::Template::parse(&file) else {
        return Vec::new();
    };
    let items = template.creature().equip_item_list();
    let mut equipment = Vec::with_capacity(items.len());
    equipment.extend(items.into_iter().filter_map(|entry| {
        if entry.set_number().unwrap_or(-1) > 0 {
            return None;
        }
        let item = entry.resource().filter(|name| !name.is_empty())?;
        Some(paragon_assets::LookItem::of_template(entry.id() as i32, item))
    }));
    equipment
}

/// A creature's weapons, for drawing and sheathing them.
#[derive(Component, Clone, Debug)]
pub struct Weapons(pub Vec<Wielded>);

#[cfg(test)]
impl crate::creature::figure::Holds for Weapons {
    fn held(&self) -> Vec<Entity> {
        self.0
            .iter()
            .flat_map(|w| [w.holder, w.sheathed.0].into_iter().chain(w.drawn.map(|d| d.0)))
            .collect()
    }
}

/// The appearance a creature was drawn with (apr_base's row; 0 for a model alone).
#[derive(Component)]
pub struct DrawnAs(pub i32);

/// What a creature's animations are looked up by (core's anb::ClipOf over its appearance's trees), kept
/// for the clips its commands ask for after it is drawn (scripting/performer.rs's `fetch_clips`).
#[derive(Component, Clone, Copy)]
pub struct ClipTree {
    pub appearance: i32,
    pub gender: i32,
}

/// The model-space bind places of a creature's eye nodes and head, by name in lower case (the blueprint's matrices that
/// `CCCreature::EyesLocal` 0x006A1BF0 reads through the node's slot 0x24, `GetBindMatrices` 0x0055DD70), from the
/// nodes' rest.
#[derive(Component, Clone, Default)]
pub struct EyeBind(pub bevy::platform::collections::HashMap<String, Vec3>);

/// A creature's skeleton's rest translations as posed, by node in lower case: what a clip's
/// translation keys are deltas from, for clips made after it is drawn (a cutscene's); and its animation scale, which
/// those keys are multiplied by (`Creature::animation_scale`; `anim::bevy_clip_scaled`).
#[derive(Component, Clone)]
pub struct ClipRest(pub bevy::platform::collections::HashMap<String, Vec3>, pub Vec3);

/// The looks a creature is drawn from where they are not its template's alone: its appearance as the scripts set it,
/// where that is not its template's (a shape taken), else its template in what it wears now (a loaded game's: Anora in
/// her disguise; a scaled item's material): the appearance's slots are its items' whoever it is (0x006C16E0 ->
/// 0x00748DA0).
pub fn creature_look(install: &Index, world: &paragon_core::world::World, id: u32) -> Option<paragon_assets::Look> {
    let object = world.get(id)?;
    let creature = world.creature(id);
    let appearance = world.model_state(id).map_or(0, |m| m.appearance);
    if appearance > 0 {
        let template = install
            .read(&format!("{}.utc", object.resref))
            .and_then(|b| paragon_assets::Resolved::resolve(install, &b))
            .ok()
            .map(|r| r.appearance);
        if template != Some(appearance) {
            return Some(paragon_assets::Look {
                appearance,
                gender: paragon_core::world::creature::appearance::gender(creature),
                head_morph: String::new(),
                hair_color: 0,
                skin_tint: 0,
                eyes_color: 0,
                body_tint: 0,
                body_tint_mask: 0,
                tattoo_tint: 0,
                tattoo: 0,
                head_rows: [0xFF; 6],
                equipment: Vec::new(),
            });
        }
    }
    // Draw a creature in the equipment the save or cut gave it.
    if world.holdings(id).is_some_and(|h| !h.equipped.is_empty()) || creature.is_some_and(|c| c.cut_worn.is_some()) {
        let mut look = crate::creature::character::template_look(
            install,
            &object.resref,
            crate::creature::character::worn_items(world, id),
        )?;
        crate::creature::character::worn_in_cut(creature, &mut look.equipment);
        return Some(look);
    }
    None
}

/// Draw each distinct lower file once, assigning an unavailable variant's level to the base file.
fn draw_lower_lods(
    loader: &mut Loader,
    undrawn: &LodUndrawn,
    model: &str,
    base: std::ops::Range<usize>,
    lods: &mut Vec<(Entity, u8)>,
    mut draw: impl FnMut(&mut Loader, &str, &mut Vec<(Entity, u8)>),
) {
    let mut lower: [Option<(String, std::ops::Range<usize>)>; 2] = [None, None];
    for lod in [2, 3, 0] {
        let Some(file) = crate::creature::character::lod_file(loader.install, undrawn, model, lod) else {
            continue;
        };
        let meshes = if let Some((_, meshes)) = lower.iter().flatten().find(|(f, _)| *f == file) {
            meshes.clone()
        } else if lod != 0 && file != model && lod_drawable(loader, &file) {
            let start = lods.len();
            draw(loader, &file, lods);
            let meshes = start..lods.len();
            lower[lod - 2] = Some((file, meshes.clone()));
            meshes
        } else {
            base.clone()
        };
        for (_, levels) in &mut lods[meshes] {
            *levels |= level_bit(lod);
        }
    }
}

pub(super) fn spawn_creature(
    loader: &mut Loader,
    commands: &mut Commands,
    bindposes: &mut Assets<SkinnedMeshInverseBindposes>,
    parent: Entity,
    file: &str,
    look: Option<&paragon_assets::Look>,
    lighting: &ObjectLighting,
    animated_by: Option<Entity>,
) -> Creature {
    const CHEST: i32 = 4;

    let _phase = paragon_assets::profile::phase("spawn_creature (self)");
    let install = loader.install;
    // A creature's template (PARAGON_CHARACTER naming a .utc) is assembled from its parts; any
    // other name is one model.
    let mut assembly = Assembly::default();
    let mut appearance = None;
    // Whether the head's setup reached its tail (core's `HeadPartsSetup::built`), where the model is scaled.
    let mut head_built = false;
    let mut gender = 1;
    let mut weapons: Vec<crate::creature::character::WeaponPart> = Vec::new();
    let mut models = None;
    // How many of the models are the body's; the head's parts follow.
    let mut body = usize::MAX;
    // The names its holder draws nothing for at a level (the head's eyes and lashes at 2 and 3); a weapon's own holder
    // has none.
    let mut lod_undrawn = LodUndrawn::default();
    let no_undrawn = LodUndrawn::default();
    // Or, given its looks as the scripts left them, from those.
    let parts = match loader.prepared_parts(file, look) {
        Some(parts) => parts,
        None => match look {
            Some(look) => Some(crate::creature::character::assemble_look(install, look)),
            None => crate::creature::character::has_template(install, file).then(|| {
                let _phase = paragon_assets::profile::phase("character::assemble");
                crate::creature::character::assemble(install, file)
            }),
        },
    };
    if let Some(parts) = parts {
        match parts {
            Ok(parts) => {
                info!("{file}: {parts:?}");
                lod_undrawn = parts.lod_undrawn;
                for (mut model, tint, slot) in parts.tints {
                    if let Ok(read) = install.read(&tint).and_then(|b| convert::tint(&b)) {
                        model.make_ascii_lowercase();
                        if let Some(slot) = slot {
                            assembly.item_slots.insert(model.clone(), slot);
                        }
                        assembly.item_tints.insert(model, read);
                    }
                }
                appearance = parts.appearance;
                gender = parts.gender;
                weapons = parts.weapons;
                let head_parts = parts.head.as_ref().map_or(0, |head| head.parts.len());
                let mut parts_models =
                    Vec::with_capacity(usize::from(parts.skeleton.is_some()) + parts.pieces.len() + head_parts);
                parts_models.extend(parts.skeleton);
                parts_models.extend(parts.pieces);
                let read_tint = |file: &str| install.read(file).and_then(|b| convert::tint(&b)).ok();
                let skin_of = |name: &str| {
                    if name.is_empty() {
                        None
                    } else if name.contains('.') {
                        read_tint(name)
                    } else {
                        read_tint(&format!("{name}.tnt"))
                    }
                };
                assembly.morph_skin = parts.head.as_ref().and_then(|h| skin_of(h.tints.first()?));
                // The head's setup once the model is loaded (CAppearance::SetupHeadParts 0x006BFCD0): the tint files
                // of the template's rows, and what they are written on by the model's kind.
                {
                    use paragon_core::animation::character::{
                        HeadTintFiles, MODEL_KIND_S, MODEL_KIND_W, model_kind_of_row, setup_head_parts,
                    };
                    let [skin, hair, eyes, tattoo, tattoo_mask, body_tint, body_mask] = &parts.head_tints;
                    let colours = |name: &str| skin_of(name).map(|t| t.map(|v| v.to_array()));
                    let files = HeadTintFiles {
                        body: colours(body_tint),
                        skin: colours(skin),
                        eyes: colours(eyes),
                        hair: colours(hair),
                        tattoo: colours(tattoo),
                    };
                    let kind = appearance.map_or(0, |row| {
                        model_kind_of_row(row, || {
                            install
                                .worksheet_cell(2, row, "ModelType")
                                .ok()
                                .and_then(|c| c.text().map(str::to_owned))
                        })
                    });
                    // The one model's nodes, which a whole model's setup looks its body's mesh up in.
                    let body_nodes = if matches!(kind, MODEL_KIND_S | MODEL_KIND_W) {
                        parts_models
                            .first()
                            .and_then(|m| loader.model(m))
                            .map_or_default(|m| m.nodes())
                    } else {
                        Vec::new()
                    };
                    let setup = setup_head_parts(kind, parts.head.is_some(), &files, body_mask, tattoo_mask, |node| {
                        body_nodes.iter().any(|n| n.name.eq_ignore_ascii_case(node))
                    });
                    head_built = setup.built;
                    // Which nodes carry a part's block is BodyModels' (0x0074B7E0): where no file gave the body's block
                    // a skin, the parts are left with their own.
                    assembly.skin = setup
                        .parts_skin
                        .filter(|_| files.body.is_some() || files.skin.is_some())
                        .map(|block| block.map(Vec4::from_array));
                    assembly.morphless_head = setup.built && parts.head.is_none();
                    assembly.head_setup = setup;
                }
                if let Some(head) = parts.head {
                    // The morph's tints by the part they colour: by the part's name, as lib-agent read
                    // the slots (0 skin for the head, 2 eyes, 3 hair). The neck piece (apr_base's
                    // Neck_Model) is loaded and tinted as the head's, but its meshes are spawned
                    // hidden (`is_stump`).
                    let necks = parts_models
                        .iter()
                        .filter(|m| m.as_bytes().windows(5).any(|part| part.eq_ignore_ascii_case(b"_hed_")));
                    let mut file = String::new();
                    let mut slot_tint = |slot: usize| {
                        let name = head.tints.get(slot).filter(|t| !t.is_empty())?;
                        name.as_str().clone_into(&mut file);
                        file.push_str(".tnt");
                        read_tint(&file)
                    };
                    let mut lower = String::new();
                    for part in head.parts.iter().filter(|p| !p.is_empty()).chain(necks) {
                        part.as_str().clone_into(&mut lower);
                        lower.make_ascii_lowercase();
                        if let Some(tint) = tint_slot(&lower).and_then(&mut slot_tint) {
                            assembly.tints.insert(lower.clone(), tint);
                        }
                    }
                    // A tint slot with no file leaves the tattoo's four colours at the tint block's default white.
                    // The tattoo's tint block is block 6 itself (`ApplyTattooTintParameters` 0x006AB170 at 0x006BDB06,
                    // DAOLib dev/CHARACTERS.md, "The tattoo's block"): its +0x4C, +0x5C, +0x6C and +0x3C, the file's
                    // labels 14000, 14001, 14002 and 14006 (`TintFile::Load` 0x00749600), go into elements 1 to 4 of
                    // `mml_vTattooParameters`.
                    let white = paragon_core::animation::character::TINT_BLOCK_DEFAULT_COLOUR;
                    assembly.tattoo_colours = Some(slot_tint(6).map_or([white; 4], |t| {
                        paragon_core::animation::character::TATTOO_TINT_LABELS
                            .map(|label| convert::tint_label(&t, label).map_or(white, |v| v.to_array()))
                    }));
                    // Each facial-hair mesh's colour (`ApplyFacialHairColor` 0x006A0FA0): its block's +0x4C, the file's
                    // label 14000 (the tint's vector 2 here), white where the slot names no file; set over the morph's
                    // own.
                    for (node, slot) in paragon_core::animation::character::FACIAL_HAIR_SLOTS {
                        let colour = paragon_core::animation::character::apply_facial_hair_color(
                            slot_tint(slot).map(|t| t[2].to_array()),
                        );
                        assembly
                            .facial_hair
                            .insert(node.to_owned(), Vec4::from_array(colour).truncate());
                    }
                    assembly.offsets = head
                        .bones
                        .into_iter()
                        .map(|(mut name, at)| {
                            name.make_ascii_lowercase();
                            (name, Vec3::from_array(at))
                        })
                        .collect();
                    assembly.parameters = head
                        .parameters
                        .into_iter()
                        .map(|(mut name, p)| {
                            name.make_ascii_lowercase();
                            (name, morph_node_parameters(p))
                        })
                        .collect();
                    body = parts_models.len();
                    parts_models.extend(head.parts.into_iter().filter(|p| !p.is_empty()));
                    assembly.places = head
                        .meshes
                        .into_iter()
                        .map(|(mut name, places)| {
                            name.make_ascii_lowercase();
                            (name, places)
                        })
                        .collect();
                }
                models = Some(parts_models);
            }
            Err(e) => warn!("{file}: {e}"),
        }
    }
    // The models hang from a body node, which the tilt turns (tilt.rs): the creature's own
    // transform stays its place and facing.
    //
    // The appearance's ModelScaleX/Y/Z (apr_base) are the figure's animation scale, not a scale of this node or of any
    // other: CAppearance::ApplyModelScale 0x006A13C0 stores them on the model (Object::SetAnimationScaleVector
    // 0x0054F7C0) and the clips' translation keys are multiplied by them as they are sampled (core's
    // `clip_translation_scale`). The meshes, hook nodes, weapons and effects under the body are as their files have
    // them. SetupHeadParts calls it only where it reaches its tail (0x006BFCD0, core's `HeadPartsSetup::built`): the
    // model kinds h and p, and s and w with a `mesh1` node.
    let animation_scale = appearance
        .filter(|_| head_built)
        .and_then(|row| {
            paragon_core::animation::character::model_scale(|column| {
                install
                    .worksheet_cell(2, row, column)
                    .ok()
                    .and_then(|c| c.number())
                    .map(|n| n as f32)
            })
        })
        .map_or(Vec3::ONE, Vec3::from_array);
    let body_node = commands
        .spawn((
            Name::new("body"),
            Transform::default(),
            Visibility::default(),
            crate::creature::tilt::Body::default(),
            crate::creature::figure::FigureOf(parent),
            ChildOf(parent),
        ))
        .id();
    let models = models.unwrap_or_else(|| vec![file.to_owned()]);
    let mut drawn = 0;
    // Each mesh drawn and the levels of detail it is drawn at (model_lod.rs).
    let mut lods = Vec::with_capacity(models.len() + weapons.len());
    let mut model_key = String::new();
    let mut file_key = String::new();
    for (i, model) in models.iter().enumerate() {
        // Its physics file, for the effects whose particles are born on the creature (vfx.rs).
        commands.spawn((
            crate::creature::model_parts::PhysicsPart {
                model: model.clone(),
                scope: body_node,
                order: i as u32,
                item: false,
            },
            ChildOf(body_node),
        ));
        assembly.head_part = i >= body;
        drawn += spawn_model_tree(
            loader,
            commands,
            bindposes,
            body_node,
            model,
            lighting,
            animated_by,
            &mut assembly,
            i == 0,
        );
        let start = lods.len();
        lods.extend(assembly.meshes.drain(..).map(|mesh| (mesh, 0)));
        let base = start..lods.len();
        // The part's files at levels 2 and 3, each spawned as a part over the skeleton's bones, its meshes drawn at
        // the levels it serves. A head part's lower files take the morph as its level 0 file does, by mesh node name
        // (`Assembly::parameters`, `places`): in the engine a morph node's material parameters are set on the node at
        // every level (0x005696E0, from ObjectNodeMesh's slot 20, 0x0055B540), but its vertices only where their count
        // is the mesh's (0x0057D430: the node's count against the chunk's +0x4C), which a lower head's never is
        // (Morrigan's FaceM1: 2280 in hf_genfl_morrigan.mor, 594 in hf_uhm_basa_2), so a head further off has its
        // model's own shape and the morph's textures, tints and bone offsets. The lower file's face bones are the
        // level 0 head's: the engine loads the lower head anew with its own rest, taken here to be the level 0 head's
        // (inferred, #169).
        draw_lower_lods(loader, &lod_undrawn, model, base, &mut lods, |loader, file, lods| {
            model.as_str().clone_into(&mut model_key);
            model_key.make_ascii_lowercase();
            file.clone_into(&mut file_key);
            file_key.make_ascii_lowercase();
            if let Some(slot) = assembly.item_slots.get(model_key.as_str()).copied() {
                assembly.item_slots.insert(file_key.clone(), slot);
            }
            for tints in [&mut assembly.item_tints, &mut assembly.tints] {
                if let Some(tint) = tints.get(model_key.as_str()).copied() {
                    tints.insert(file_key.clone(), tint);
                }
            }
            assembly.head_part = false;
            assembly.lower_head = i >= body;
            drawn += spawn_model_tree(
                loader,
                commands,
                bindposes,
                body_node,
                file,
                lighting,
                animated_by,
                &mut assembly,
                false,
            );
            assembly.lower_head = false;
            lods.extend(assembly.meshes.drain(..).map(|mesh| (mesh, 0)));
        });
    }
    // The body's one Object: the skeleton's model with every other part merged into it, the head's among them (the head
    // base node is the Object's own, `Object::RegisterBoneNode` 0x00546D10), lit as one figure (render/lights.rs).
    if let Some(bounds) = loader.object_bounds(&models) {
        commands.entity(body_node).insert(crate::render::lights::FigureObject {
            bounds,
            root: assembly.root,
        });
    }
    // Weapons, sheathed: each model's tree under the body's prop node it hangs from.
    // Each weapon held by a holder under its sheathed node, and moved to its drawn node in combat
    // (scripting/commands.rs's `stance`).
    let mut wielded = Vec::with_capacity(weapons.len());
    let template_items;
    let equipment = if let Some(look) = look {
        look.equipment.as_slice()
    } else {
        template_items = template_equipment(install, file);
        &template_items
    };
    let main = base_item_of(install, equipment, 0);
    let offhand = appearance.and_then(|_| base_item_of(install, equipment, 1));
    // A table's cell as a number: apr_base 2, bitm_base 6 and weaponparts 91, as the exe numbers them.
    let cell = |table: i32, row: Option<i32>, column: &str| {
        install
            .worksheet_cell(table, row?, column)
            .ok()
            .and_then(|c| c.number())
    };
    // The base item in a slot of the equipment (0 the main hand, 1 the off hand, 4 the chest): the look's own where it
    // gives one, else its template's.
    let base_of = |slot: i32| {
        equipment
            .iter()
            .find(|i| i.slot == slot && i.base_item > 0)
            .map(|i| i.base_item)
            .or_else(|| match slot {
                0 => main,
                1 if appearance.is_some() => offhand,
                _ => base_item_of(install, equipment, slot),
            })
    };
    let chest_base = base_of(CHEST);
    let mut weapon_meshes = Vec::new();
    for weapon in weapons {
        // The push off the body on a node (`weapon_offset`): the node's row of weaponparts is its base item's Wear or
        // Wield cell of its hand, as AttachWeaponPart's callers read it (DAOLib dev/CHARACTERS.md, "Where a weapon
        // hangs").
        let weapon_base = base_of(weapon.slot - MAIN_HAND_SLOT);
        let offset = |table: i32, row: Option<i32>| cell(table, row, "WeaponOffset");
        let push_on = |column: &str| {
            let part = cell(6, weapon_base, column).map(|row| row as i32);
            paragon_core::animation::character::weapon_offset(
                offset(91, part).map(|flag| flag != 0.0),
                gender,
                offset(2, appearance).map(|v| v as f32),
                offset(6, chest_base).map(|v| v as f32),
                offset(6, weapon_base).map(|v| v as f32),
            )
        };
        let (wear, wield) = if weapon.slot == MAIN_HAND_SLOT {
            ("WearR", "WieldR")
        } else {
            ("WearL", "WieldL")
        };
        // A body without the node (the revenant's cn_bdy_reva_0 has no prop10 or prop11: its sword and shield are its
        // own RightSpawn and LeftSpawn meshes): AttachWeaponToNode (0x00A66B70) finds no node and attaches nothing, no
        // fallback, its callers going on (DAOLib dev/CHARACTERS.md, "A node the body lacks", 44788f4). Inferred
        // (#169): a weapon attached nowhere is not drawn.
        // The node and the push along the creature's +y, in the node's own frame, a translation only
        // (`attach_weapon_to_node`): the node's turn is its rest's in the model's space, where the creature's is none.
        let push = |node: &str, push: f32| {
            let bone = assembly.bones.get(node).copied();
            let turn = bone.map(|_| {
                let rest = assembly
                    .rest
                    .get(node)
                    .map_or(Quat::IDENTITY, |m| m.to_scale_rotation_translation().1);
                paragon_core::math::Quat::from_array(rest.to_array())
            });
            let at = paragon_core::animation::character::attach_weapon_to_node(
                turn,
                paragon_core::math::Quat::IDENTITY,
                push,
            )?;
            Some((bone?, Transform::from_translation(Vec3::from_array(at.to_array()))))
        };
        let Some((sheathed, at_sheathed)) = push(&weapon.sheathed, push_on(wear)) else {
            debug!(
                "{}: the body has no {}, so it is not attached",
                weapon.model, weapon.sheathed
            );
            continue;
        };
        let holder = commands
            .spawn((
                Name::new(format!("{} held", weapon.model)),
                at_sheathed,
                Visibility::default(),
                ChildOf(sheathed),
            ))
            .id();
        // Its tint and heraldry, its slot's (EquipWeaponModel 0x006A6940), at each of its models.
        let weapon_tint = weapon
            .tint
            .as_ref()
            .and_then(|tint| install.read(tint).and_then(|b| convert::tint(&b)).ok());
        commands.spawn((
            crate::creature::model_parts::PhysicsPart {
                model: weapon.model.clone(),
                scope: holder,
                order: 0,
                item: true,
            },
            ChildOf(holder),
        ));
        let mut draw = |loader: &mut Loader, commands: &mut Commands, file: &str, lods: &mut Vec<_>| {
            let mut own = Assembly {
                weapon_tint,
                heraldry: weapon.heraldry.as_deref(),
                meshes: std::mem::take(&mut weapon_meshes),
                ..Assembly::default()
            };
            drawn += spawn_model_tree(
                loader, commands, bindposes, holder, file, lighting, None, &mut own, true,
            );
            lods.extend(own.meshes.drain(..).map(|mesh| (mesh, 0)));
            weapon_meshes = own.meshes;
            own.root
        };
        let start = lods.len();
        let root = draw(loader, commands, &weapon.model, &mut lods);
        let base = start..lods.len();
        // A weapon is an Object of its own, attached to the body's node (`AttachWeaponToNode` 0x00A66B70), lit apart.
        if let Some(bounds) = loader.object_bounds(std::slice::from_ref(&weapon.model)) {
            commands
                .entity(holder)
                .insert(crate::render::lights::FigureObject { bounds, root });
        }
        // Its model changes with the body's (AnimBaseWield's slot 0x44, 0x00A669C0).
        draw_lower_lods(
            loader,
            &no_undrawn,
            &weapon.model,
            base,
            &mut lods,
            |loader, file, lods| {
                draw(loader, commands, file, lods);
            },
        );
        let drawn_at = push(&weapon.drawn, push_on(wield));
        wielded.push(Wielded {
            holder,
            slot: weapon.slot,
            sheathed: (sheathed, at_sheathed),
            drawn: drawn_at,
        });
    }
    let record = weapon_record(install, appearance, main, offhand);
    let arrangements = built_arrangements(install, appearance, gender, main, record);
    if !wielded.is_empty() {
        info!("{file}: fights in the weapon set record {record:?}");
        commands.entity(body_node).insert(Weapons(wielded));
    }
    // Drawn at level 0 until the first choice; the other levels' meshes hidden.
    for &(mesh, levels) in &lods {
        if levels & paragon_core::rendering::model_node::level_bit(0) == 0 {
            commands.entity(mesh).insert(Visibility::Hidden);
        }
    }
    commands
        .entity(body_node)
        .insert(crate::creature::model_lod::ModelLods::new(lods));
    let look_bones = crate::creature::lookat::BONES
        .iter()
        .filter_map(|n| assembly.bones.get(*n).map(|e| ((*n).to_owned(), *e)))
        .collect();
    assembly.bones.extend(assembly.face_bones);
    let face = crate::creature::face::rig(
        loader.install,
        &models,
        &assembly.bones,
        &assembly.parent_of,
        &assembly.written,
    );
    Creature {
        figure: body_node,
        models,
        appearance,
        gender,
        drawn,
        bind: paragon_core::game_modes::staging::EYE_NODES
            .iter()
            .filter_map(|name| Some((name.to_string(), assembly.rest.get(*name)?.w_axis.truncate())))
            .collect(),
        rest: assembly.translations,
        animation_scale,
        record,
        arrangements,
        look_bones,
        face,
    }
}
