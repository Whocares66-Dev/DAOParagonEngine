//! A character's models from its template, by core's resolver (DAOLib #161, lib-agent:
//! `character::Resolve`, through the shim's `daolib_sys::Resolved`): the appearance's row of
//! apr_base, each equipped item's model through bitm_base's variation worksheets by its inventory
//! slot, the bare body where a slot is empty (naked_variation), what the chest leaves to the other
//! slots, the helmet and what it hides of the head, the neck, and the weapons with the nodes they
//! hang from and the back's push (DAOLib dev/CHARACTERS.md). This was Paragon's own stopgap reading
//! of the same until core read it. The head's own models are its morph's (the template's
//! HeadMorph), filtered here by what the helmet leaves.

use daolib_sys::{CreatureInt, CreatureText, Index, Look, LookItem, Morph, Resolved};
use paragon_core::animation::character::hero_preset;

/// What a character is drawn with.
#[derive(Debug, Default)]
pub struct CharacterParts {
    /// Its row of apr_base: its speeds and animation sets.
    pub appearance: Option<i32>,
    /// 1 male, 2 female, 3 other: which of its animation trees it takes.
    pub gender: i32,
    /// The model whose bones drive the rest: the chest part for an assembled character, the whole
    /// model for a monster.
    pub skeleton: Option<String>,
    /// The other parts (gloves, boots, the helmet, the neck), skinned to the skeleton's bones by
    /// name.
    pub pieces: Vec<String>,
    /// Weapons and shields: each model, and where it hangs sheathed and is held drawn.
    pub weapons: Vec<WeaponPart>,
    /// The head's morph: its parts' models (those the helmet leaves) and vertices.
    pub head: Option<Morph>,
    /// A morph-less head's tint files by the slots a morph's are in (0 skin, 2 eyes, 3 hair), from
    /// the template's rows of the tint tables (core's Character::tints, DAOLib #172).
    pub head_tints: Vec<String>,
    /// The body's and helmet's items' own tints by model: their material's row of materialtypes (lib-agent-2,
    /// from the exe: the item's MaterialType), its TintFile, or the item's tint override's where it has one. A weapon
    /// carries its own ([`WeaponPart::tint`]). The third is the appearance slot whose tint block it is (0 chest, 1 gloves, 2 boots,
    /// 5 helmet), which names the one mesh of the model it tints (`paragon_core::animation::character::tinted_node`); none for
    /// a whole body's.
    pub tints: Vec<(String, String, Option<usize>)>,
    /// What could not be resolved, for the log.
    pub notes: Vec<String>,
    /// The model names its holder draws nothing for at a level of detail (`AnimBase` +0x168, four lists by level,
    /// each 0x10 apart): [`CharacterParts::add_lod_model_name`] fills them, [`lod_file`] asks them.
    pub lod_undrawn: LodUndrawn,
}

/// A model holder's names by the level of detail they are not drawn at (`AnimBase` +0x168: a `StringList` for each of
/// the four levels, `LEA EAX,[EAX+ECX+0x168]` at 0x00A67BF8 with the level `SHL 4`). Names are kept without their
/// file's level ("_0"), as the engine's part names are (`CAppearance::PartModelName` 0x0074AB40 cuts it).
#[derive(Clone, Debug, Default)]
pub struct LodUndrawn([Vec<String>; 4]);

impl LodUndrawn {
    /// Whether the level's list holds the name: `StringList::Contains` (0x004C5B30), which compares with case. A level
    /// past 3 has no list (`CMP ESI,0x3; JA` at 0x00A67BEC).
    fn contains(&self, name: &str, lod: usize) -> bool {
        self.0.get(lod).is_some_and(|names| names.iter().any(|n| n == name))
    }
}

/// The head model slots `BuildAppearanceModel` (0x006C0DE0) leaves undrawn at the lower levels: `PUSH 0x1` at
/// 0x006C11CF and `PUSH 0x5` at 0x006C11F9, the eyes and the lashes of `CAppearance::HeadModels` (0x0074B010).
pub const LOD_UNDRAWN_HEAD_SLOTS: [usize; 2] = [1, 5];

/// The levels of detail those slots are not drawn at: `PUSH 0x2` at 0x006C11CD and `PUSH 0x3` at 0x006C11E2.
pub const LOD_UNDRAWN_LEVELS: [usize; 2] = [2, 3];

impl CharacterParts {
    /// `AnimBase::AddLodModelName` (0x00A60B30): the name joins the level's list of names not drawn there, once
    /// (0x0054B380 pushes it where the list does not hold it).
    pub fn add_lod_model_name(&mut self, name: &str, lod: usize) {
        let name = name.strip_suffix("_0").unwrap_or(name);
        if !self.lod_undrawn.contains(name, lod) {
            self.lod_undrawn.0[lod].push(name.to_owned());
        }
    }

    /// A head part at its slot of the head's models (`CAppearance::HeadModels` 0x0074B010): the eyes and the lashes
    /// are not drawn at levels 2 and 3, as `BuildAppearanceModel` (0x006C0DE0) tells the holder for an appearance
    /// with a head of parts (model kinds 4 and 8) before it loads the models.
    pub fn head_part(&mut self, slot: usize, name: &str) {
        if LOD_UNDRAWN_HEAD_SLOTS.contains(&slot) {
            for lod in LOD_UNDRAWN_LEVELS {
                self.add_lod_model_name(name, lod);
            }
        }
    }
}

/// A weapon or shield and its two places: the node it hangs from sheathed and the one it is held
/// by drawn (weaponparts: Prop10 on the back, Prop01 in the hand), each with its push along the
/// creature's +y (0 but on the back's nodes).
#[derive(Clone, Debug)]
pub struct WeaponPart {
    pub model: String,
    pub sheathed: String,
    pub sheathed_push: f32,
    pub drawn: String,
    pub drawn_push: f32,
    /// The appearance slot: 3 the main hand, 4 the off hand.
    pub slot: i32,
    /// Its tint file, as a body part's: its slot's (EquipWeaponModel 0x006A6940, through LoadSlotTints).
    pub tint: Option<String>,
    /// The heraldry's texture on it: the HeraldryFile of its item's heraldry row, none for a row with none, which
    /// leaves the material's own (ApplyHeraldry 0x006A1290, the map set by 0x00A675D0 on a weapon's every material).
    pub heraldry: Option<String>,
}

/// What a creature wears as its looks take it, from the item objects (CCCreature::OnItemEquipped 0x006C16E0 ->
/// CAppearance::SetSlotFromItem 0x00748DA0): the active set's and the armour, each with its base item, variation, material
/// and heraldry, where the template alone would lose what a save or a scaling gave it and ammunition the engine made has no
/// template.
pub fn worn_items(world: &paragon_core::World, creature: u32) -> Vec<LookItem> {
    let Some(o) = world.get(creature) else {
        return Vec::new();
    };
    o.equipped
        .iter()
        .filter_map(|(slot, id)| {
            let object = world.get(*id)?;
            let item = object.item.as_ref()?;
            // An item whose template was not read (an add-in's, enciphered) has no base item or variation to draw: it
            // leaves its slot to the bare body, and a helmet that is not there hides no head (ItemData::no_template).
            if item.no_template {
                return None;
            }
            Some(LookItem {
                slot: *slot,
                template: object.resref.clone(),
                base_item: item.base_item,
                variation: item.variation,
                material: item.material,
                heraldry: item.heraldry,
            })
        })
        .collect()
}

/// The looks of a creature a save keeps, as its save has it wearing it: its template's in the armour and the active set's
/// weapons of its equipment, each with its saved material (the appearance's slots are its items', 0x00748DA0); none where
/// it wears nothing or has no template. Anora in her disguise at den510 (`den400im_disguise`, in the save alone).
pub fn saved_look(install: &Index, utc: &str, saved: &daolib_sys::save::SavedCreature) -> Option<Look> {
    let equipment: Vec<LookItem> = saved
        .equipment
        .iter()
        .filter(|item| !matches!(item.position[0] as i32, 0..=2) || item.position[1] as i32 == saved.equipment_set)
        .map(|item| LookItem {
            material: item.material,
            ..LookItem::of_template(item.position[0] as i32, item.template.clone())
        })
        .collect();
    (!equipment.is_empty())
        .then(|| template_look(install, utc, equipment))
        .flatten()
}

/// A model's file name for a resolved name: with the level of detail's "_0" where that file is
/// there, else as it is.
fn model_file(install: &Index, name: &str) -> Option<String> {
    if name.is_empty() {
        return None;
    }
    let lod = format!("{name}_0");
    if install.read(&format!("{lod}.mmh")).is_ok() {
        Some(lod)
    } else if install.read(&format!("{name}.mmh")).is_ok() {
        Some(name.to_owned())
    } else {
        None
    }
}

/// `AnimModelLods::ModelFileForLevel` (0x00A67BE0): the model file a part is drawn with at a level of detail (0 to
/// 3), from the file it is drawn with at 0 (as [`model_file`] found it; the engine is given the name without its
/// level). None, the engine's -1 with an empty file name, where the name is empty or the holder's list for the level
/// has it (`undrawn`: a head's eyes and lashes at 2 and 3). Else `<name>_<k>.mmh` is tried for each k of the level's
/// fallback order (g_modelLodOrder, 0x00B03B98: 0 1 2 3; 1 0 2 3; 2 1 0 3; 3 2 1 0) and the first there taken, else
/// `<name>` where `<name>.mmh` is there, else `<name>_0`: a part with no file of its own at that level (a sword's
/// `w_lsw_ls03a` has `_0` alone) is drawn with the one it has. The level the engine answers is the file's (0 for the
/// last two).
pub fn lod_file(install: &Index, undrawn: &LodUndrawn, at_lod0: &str, lod: usize) -> Option<String> {
    model_file_for_level(undrawn, at_lod0, lod, |file| install.has(file))
}

/// [`lod_file`]'s rule over what the resource manager has (`ECResMan::ResMan::HasResource` 0x004C5E40, asked each
/// `.mmh` name).
pub fn model_file_for_level(
    undrawn: &LodUndrawn,
    at_lod0: &str,
    lod: usize,
    has: impl Fn(&str) -> bool,
) -> Option<String> {
    const ORDER: [[usize; 4]; 4] = [[0, 1, 2, 3], [1, 0, 2, 3], [2, 1, 0, 3], [3, 2, 1, 0]];
    let name = at_lod0.strip_suffix("_0").unwrap_or(at_lod0);
    if name.is_empty() || undrawn.contains(name, lod) {
        return None;
    }
    let file = ORDER
        .get(lod)?
        .iter()
        .map(|k| format!("{name}_{k}"))
        .find(|file| has(&format!("{file}.mmh")))
        .unwrap_or_else(|| {
            if has(&format!("{name}.mmh")) {
                name.to_owned()
            } else {
                format!("{name}_0")
            }
        });
    Some(file)
}

/// The models a creature's template (`.utc`, no extension) is drawn with.
pub fn assemble(install: &Index, utc: &str) -> Result<CharacterParts, String> {
    let bytes = install
        .read(&format!("{utc}.utc"))
        .map_err(|e| loud(&e, format!("{utc}.utc: {e}")))?;
    let resolved = Resolved::resolve(install, &bytes).map_err(|e| loud(&e, format!("{utc}: {e}")))?;
    Ok(parts_of(install, &resolved))
}

/// Whether a creature's template is in the install, for a caller that assembles it if so. A template that is there
/// but could not be read (core's `ReadError`) is not absent: it is logged as an error and counts as present, so the
/// assembly that follows fails with it rather than the creature being drawn without its look.
pub fn has_template(install: &Index, utc: &str) -> bool {
    match install.read(&format!("{utc}.utc")) {
        Ok(_) => true,
        Err(e) if e.is_read_error() => {
            bevy::log::error!("{utc}.utc: {e}");
            true
        }
        Err(_) => false,
    }
}

/// The message of a failed assembly, logged as an error when it is a file that could not be read (`ReadError`): the
/// creature then has no look at all, never a quietly partial one (an item's .uti unread left a hero without his armour).
fn loud(error: &daolib_sys::Error, message: String) -> String {
    if error.is_read_error() {
        bevy::log::error!("{message}");
    }
    message
}

/// The models a creature is drawn with from its template's fields as the scripts left them (the
/// hero after character creation). The appearance's slots are set from the worn items (`SetSlotFromItem`, as `OnItemEquipped`
/// calls it, 0x006C1801) and cleared as an item leaves (`ClearInventorySlot`, as `ClearUnmaskedSlots` calls it, 0x007CD1D7).
pub fn assemble_look(install: &Index, look: &Look) -> Result<CharacterParts, String> {
    let look = &set_slot_from_item(install, look);
    let resolved = Resolved::resolve_look(install, look).map_err(|e| loud(&e, format!("{look:?}: {e}")))?;
    Ok(parts_of(install, &resolved))
}

/// The look with its body tint as the worn items leave it: a worn item whose template has a `BodyTintMask` gives the creature its
/// `BodyTint` and mask (`CAppearance::SetSlotFromItem` 0x00748DA0 at 0x00748E2C, fields +0x4B4 and +0x4B8 read from the item's
/// GFF at 0x00B1BB00 and 0x00B1BAF4), and the creature's own return when it is taken off (`ClearInventorySlot` 0x007489C0 at
/// 0x00748A1B): here the look's own are kept for it and the items' put over them (core's `body_tint_with_items`). An item
/// that cannot be read has none.
fn set_slot_from_item(install: &Index, look: &Look) -> Look {
    let mut slots: Vec<&LookItem> = look.equipment.iter().collect();
    slots.sort_by_key(|item| item.slot);
    let tints = slots
        .into_iter()
        .filter(|item| !item.template.is_empty())
        .filter_map(|item| {
            let file = daolib_sys::Gff3::parse(&install.read(&format!("{}.uti", item.template)).ok()?).ok()?;
            Some((file.int("BodyTint")? as i32, file.int("BodyTintMask")? as i32))
        });
    let (body_tint, body_tint_mask) =
        paragon_core::animation::character::body_tint_with_items((look.body_tint, look.body_tint_mask), tints);
    Look {
        body_tint,
        body_tint_mask,
        ..look.clone()
    }
}

/// The state of a creature a cut's actor has bound: that actor's CutsceneActorInventory (DAOLib dev/CUTSCENES.md, "The
/// actors: binding and the end"), the slots it keeps on. A
/// conversation's line cut takes off what its actor does not keep, most often the helmet alone (55, 0x37), for the rest of
/// the conversation: Actor::Bind (ClearUnmaskedSlots' call at 0x007E3C29) gives the creature the appearance it was bound in (+0x7B8, which
/// the bind's SnapshotAppearance 0x0069F3A0 copied) less those slots, each cut's actor from that same appearance, and it stays when a cut ends;
/// the release (ReleaseLookAt 0x007F2800, in the conversation's end or a script's cut's) builds it from what it has equipped
/// (RebuildAppearanceFromEquipment 0x006C1BF0). None for a creature not bound, which wears everything.
pub use paragon_core::animation::character::{CUT_WORN, cut_keeps};

/// What a creature wears of `equipment` as the cut that bound it has it (`CUT_WORN`).
pub fn worn_in_cut(o: &paragon_core::Object, equipment: &mut Vec<LookItem>) {
    if let Some(inventory) = o.state.get(CUT_WORN) {
        equipment.retain(|item| cut_keeps(*inventory, item.slot));
    }
}

/// The hero's looks as the script world has them: its appearance (the race's, Chargen_SelectRace)
/// and gender, its head (the one character creation's sliders made, else a loaded save's, else its
/// race and gender's first preset in chargenmorphcfg.xml, `<race><gender>_cps_p01.mop`, composed;
/// DAOLib dev/CHARGEN.md), and what it has equipped (each slot's item's template); none before a
/// race is chosen.
pub fn hero_look(world: &paragon_core::World) -> Option<Look> {
    let hero = world.get(world.hero())?;
    (hero.appearance > 0).then(|| Look {
        appearance: hero.appearance,
        gender: hero.state.get("gender").copied().unwrap_or(1),
        head_morph: made_head()
            .or_else(embedded_morph)
            .unwrap_or_else(|| hero_preset(hero.state.get("race").copied(), hero.state.get("gender").copied())),
        hair_color: 0,
        skin_tint: 0,
        eyes_color: 0,
        body_tint: 0,
        body_tint_mask: 0,
        tattoo_tint: 0,
        tattoo: 0,
        head_rows: [1, 1, 1, 0xFF, 0xFF, 0xFF],
        equipment: {
            let mut equipment = worn_items(world, world.hero());
            worn_in_cut(hero, &mut equipment);
            equipment
        },
    })
}

/// A creature template's looks as core reads them (character::TemplateOf: its `Appearance Data`, the head's
/// rows by the part list's struct ids), with `equipment` in place of its own: a party member drawn in what the
/// script world has it wearing (a saved game's, issue #20), not what its template starts it in.
pub fn template_look(install: &Index, utc: &str, equipment: Vec<LookItem>) -> Option<Look> {
    let file = daolib_sys::Creature::parse(&install.read(&format!("{utc}.utc")).ok()?).ok()?;
    let whole = |field: CreatureInt| file.int(field).unwrap_or(0) as i32;
    let mut head_rows = [0xFFu8; 6];
    for (part, variation) in file.parts() {
        if let Some(row) = head_rows.get_mut(part as usize) {
            *row = variation.unwrap_or(0) as u8;
        }
    }
    Some(Look {
        appearance: whole(CreatureInt::AppearanceType),
        gender: whole(CreatureInt::Gender),
        head_morph: file.text(CreatureText::HeadMorph).unwrap_or_default(),
        hair_color: whole(CreatureInt::HairColor),
        skin_tint: whole(CreatureInt::SkinTint),
        eyes_color: whole(CreatureInt::EyesColor),
        body_tint: whole(CreatureInt::BodyTint),
        body_tint_mask: whole(CreatureInt::BodyTintMask),
        tattoo_tint: whole(CreatureInt::TattooTint),
        tattoo: whole(CreatureInt::Tattoo),
        head_rows,
        equipment: {
            let started: std::collections::BTreeMap<i32, LookItem> = file
                .equipped()
                .into_iter()
                .filter_map(|e| Some((e.id as i32, LookItem::of_template(e.id as i32, e.template?))))
                .collect();
            // What it wears now, and nothing else: the appearance is rebuilt from the equipment alone
            // (RebuildAppearanceFromEquipment 0x006C1BF0, each slot SetSlotFromItem 0x00748DA0), so a slot the creature has
            // no item in is bare whatever its template starts it in (Daveth's offhand dagger, which took the appearance's
            // slot 4 from the quiver of his made ammunition, #423). Where the install cannot read an item (an add-in's
            // are enciphered) its slot's template item stands in. With no equipment given it is the template's own.
            if equipment.is_empty() {
                started.into_values().collect()
            } else {
                let mut worn = std::collections::BTreeMap::new();
                for item in equipment {
                    if item.template.is_empty() || install.read(&format!("{}.uti", item.template)).is_ok() {
                        worn.insert(item.slot, item);
                    } else if let Some(own) = started.get(&item.slot) {
                        worn.insert(item.slot, own.clone());
                    }
                }
                worn.into_values().collect()
            }
        },
    })
}

/// m2da_base's numbers of the tint override, material type and heraldry tables.
const TINT_OVERRIDE: i32 = 87;
const MATERIAL_TYPES: i32 = 89;
const HERALDRY: i32 = 99;

/// A text cell of a merged table, none where it is empty.
fn text_cell(install: &Index, table: i32, row: i32, column: &str) -> Option<String> {
    install
        .worksheet_cell(table, row, column)
        .ok()
        .and_then(|c| c.text().map(str::to_owned))
        .filter(|t| !t.is_empty())
}

/// `TintFile::LoadMaterialTypeTint` (0x00749AE0): the tint file an item's material type gives its slot, `file` being
/// a table's TintFile cell for a row. None for row 0 (0x00749AE4), else the cell of the row of materialtypes
/// ([`MATERIAL_TYPES`], pushed at 0x00749AF2), whatever its sign; none where the cell is empty
/// (`LoadFromGdaRowAndMerge` 0x007499B0 at 0x00749A17).
pub fn load_material_type_tint(row: i32, file: impl Fn(i32, i32) -> Option<String>) -> Option<String> {
    (row != 0)
        .then(|| file(MATERIAL_TYPES, row))
        .flatten()
        .filter(|f| !f.is_empty())
}

/// `TintFile::LoadTintOverride` (0x00749B10): the tint file an item's tint override gives its slot, `file` being a
/// table's TintFile cell for a row. None for row 0 (0x00749B14), else the cell of the row of tint_override
/// ([`TINT_OVERRIDE`], pushed at 0x00749B22), whatever its sign; none where the cell is empty
/// (`LoadFromGdaRowAndMerge` 0x007499B0 at 0x00749A17).
pub fn load_tint_override(row: i32, file: impl Fn(i32, i32) -> Option<String>) -> Option<String> {
    (row != 0)
        .then(|| file(TINT_OVERRIDE, row))
        .flatten()
        .filter(|f| !f.is_empty())
}

/// `CAppearance::LoadSlotTints` (0x00749BE0): the tint file a slot's item is coloured with. The material's
/// ([`load_material_type_tint`]) first, then the override's ([`load_tint_override`]) over it;
/// both copy all of the colours (`TintBlock::CopyColors` 0x007481A0), so the override's file, where it has one, is the
/// one used. Cailan's armour is `tint_override_kcc`'s.
pub fn load_slot_tints(material: i32, tint_override: i32, file: impl Fn(i32, i32) -> Option<String>) -> Option<String> {
    load_tint_override(tint_override, &file).or_else(|| load_material_type_tint(material, &file))
}

fn parts_of(install: &Index, resolved: &Resolved) -> CharacterParts {
    let mut parts = CharacterParts {
        appearance: Some(resolved.appearance),
        gender: resolved.gender,
        head_tints: vec![
            resolved.tints[0].clone(),
            String::new(),
            resolved.tints[2].clone(),
            resolved.tints[1].clone(),
        ],
        ..CharacterParts::default()
    };
    let model = |name: &str, parts: &mut CharacterParts| {
        let found = model_file(install, name);
        if found.is_none() && !name.is_empty() {
            parts.notes.push(format!("no model {name}"));
        }
        found
    };
    if !resolved.parts {
        // One model, its head morph's parts over it where it has one (the classroom's children);
        // not a head preset, the hero's, which is a humanoid's (the hero in a bear's shape).
        parts.skeleton = model(&resolved.model, &mut parts);
        // Its body tint (BodyTint's row of body_tints, core's Character::tints[5]): the .tnt its model's materials
        // are coloured with, as an item's is a body part's (the giant spiders of the storage caves are tinted
        // yellow-green by T3_GSP_B01 where their texture alone is brown).
        if let Some(model) = &parts.skeleton
            && resolved.tints[5].to_ascii_lowercase().ends_with(".tnt")
        {
            parts.tints.push((model.clone(), resolved.tints[5].clone(), None));
        }
    }
    // The tint file an item's material or tint override names, from the merged tables an add-in's rows are in.
    let tint_of = |material: i32, tint_override: i32| -> Option<String> {
        load_slot_tints(material, tint_override, |table, row| {
            text_cell(install, table, row, "TintFile")
        })
    };
    // The helmet takes its item's tint as a body part does (DAOLib #214; issue #102: a templar sentinel's helmet
    // drew white without it).
    let helmet = (!resolved.helmet.is_empty()).then_some((&resolved.helmet, &resolved.helmet_item));
    // Each item's slot: the body's are 0 to 2 in order (a chest clothing draws the chest alone), the helmet's 5 (BodyModels 0x0074B8D0).
    for (slot, (name, item)) in resolved
        .body
        .iter()
        .zip(&resolved.body_items)
        .chain(helmet)
        .filter(|_| resolved.parts)
        .enumerate()
        .map(|(i, part)| (if i < resolved.body.len() { i } else { 5 }, part))
    {
        if let Some((material, tint_override)) = item
            && let (Some(found), Some(tint)) = (model_file(install, name), tint_of(*material, *tint_override))
        {
            parts.tints.push((found, tint, Some(slot)));
        }
    }
    if resolved.parts {
        let mut body = resolved.body.iter();
        parts.skeleton = body.next().and_then(|chest| model(chest, &mut parts));
        for name in body.chain([&resolved.helmet]) {
            if let Some(found) = model(name, &mut parts) {
                parts.pieces.push(found);
            }
        }
    }
    // The neck, under the head, for both kinds: a body of parts (P) and a whole body with a head of parts (H, the
    // darkspawn: DAOLib #216, 0x006C0DE0); a creature of one model has none.
    if let Some(found) = model(&resolved.neck, &mut parts) {
        parts.pieces.push(found);
    }
    for weapon in &resolved.weapons {
        if let Some(found) = model(&weapon.model, &mut parts) {
            parts.weapons.push(WeaponPart {
                model: found,
                sheathed: weapon.sheathed.to_ascii_lowercase(),
                sheathed_push: weapon.sheathed_offset,
                drawn: weapon.drawn.to_ascii_lowercase(),
                drawn_push: weapon.drawn_offset,
                slot: weapon.slot,
                tint: tint_of(weapon.material, weapon.tint_override),
                heraldry: (weapon.heraldry > 0)
                    .then(|| text_cell(install, HERALDRY, weapon.heraldry, "HeraldryFile"))
                    .flatten(),
            });
        }
    }
    if parts.skeleton.is_none() && resolved.parts {
        parts.notes.push("no chest part".into());
    }
    // A creature without a head morph: its head's parts from its template (core's Head, from
    // the PartList), each the helmet leaves: face, eyes, hair, beard.
    if resolved.head_morph.is_empty() {
        let kept = [
            resolved.face && !resolved.full_face,
            true,
            resolved.hair,
            resolved.beard,
        ];
        for (slot, (name, keep)) in resolved.head_models.iter().zip(kept).enumerate() {
            if keep && let Some(found) = model(name, &mut parts) {
                parts.head_part(slot, &found);
                parts.pieces.push(found);
            }
        }
    }
    // The head morph: always for a body of parts; for a creature of one model, as before, unless the morph named is a
    // .mop (see the one-model branch above).
    if resolved.parts || !resolved.head_morph.to_ascii_lowercase().ends_with(".mop") {
        head_morph(install, resolved, &mut parts);
    }
    parts
}

/// `GUIPaperdoll::ClearPlayerCharMorph` (0x007FEED0): the save's morph field for the hero (SavegamePlayerMorph, 16950) made
/// empty, which the appearance page does as it begins going forward (0x00739D20), so the head saved before is forgotten and
/// the sliders make it again. Both the head creation made and the one a save carried go.
#[cfg_attr(not(feature = "gui"), allow(dead_code))] // the creation screen's (ui/gui.rs)
pub fn clear_player_char_morph() {
    embed_morph(Vec::new());
}

/// `GUIPaperdoll::CommitHeadMorph` (0x00803000), core's [`paragon_core::chargen::commit_head_morph`] over the head
/// the sliders made: `run_queued` makes the head the sliders stand on where it is not made yet (the paperdoll's queued
/// commands), the made head's morph file is the paper model's head, and the save's morph field for the hero
/// ([`EMBEDDED_MORPH`], always there) takes it. The made head stays the figure's. True where a head was committed.
#[cfg_attr(not(feature = "gui"), allow(dead_code))] // the creation screen's (ui/gui.rs)
pub fn commit_head_morph(
    f: &mut paragon_core::Functions<'_>,
    paper_creature: bool,
    run_queued: impl FnOnce(),
    hero: Option<u32>,
) -> bool {
    let mut saved = Vec::new();
    let paper_head = || {
        run_queued();
        MADE_HEAD
            .lock()
            .ok()
            .and_then(|m| m.as_ref().map(|(_, _, file)| file.clone()))
    };
    let committed = paragon_core::chargen::commit_head_morph(f, paper_creature, paper_head, Some(&mut saved), hero);
    if committed && let Ok(mut m) = EMBEDDED_MORPH.lock() {
        *m = (!saved.is_empty()).then(|| (EMBEDDED_MORPH_NAME.to_owned(), saved));
    }
    committed
}

/// The save's morph field for the hero (SavegamePlayerMorph, 16950): the head morph a loaded save carries
/// (savegame.rs) or creation committed ([`commit_head_morph`]), under the name `hero_look` gives it.
static EMBEDDED_MORPH: std::sync::Mutex<Option<(String, Vec<u8>)>> = std::sync::Mutex::new(None);

/// The name the saved hero's morph goes by.
pub const EMBEDDED_MORPH_NAME: &str = "savegame_hero.mor";

/// Keeps a morph file the save held for the hero, drawn as the game's morph resource of that name.
pub fn embed_morph(bytes: Vec<u8>) {
    make_head(None);
    if let Ok(mut m) = EMBEDDED_MORPH.lock() {
        *m = (!bytes.is_empty()).then(|| (EMBEDDED_MORPH_NAME.to_owned(), bytes));
    }
}

/// The head character creation's sliders made last (gui_appearance.rs), under its name, with its morph file: the engine's
/// editor registers each head it makes as an in-memory morph resource `Head_Morph<n>`, n a running count (0x00802E60,
/// DAOLib dev/CHARGEN.md), the paperdoll's figure is given it by that name, and the head is written as a morph file into
/// the hero's save field as the page is left ([`commit_head_morph`], 0x00803000), which a save keeps.
static MADE_HEAD: std::sync::Mutex<Option<(String, Morph, Vec<u8>)>> = std::sync::Mutex::new(None);

/// The stem of the name each head the sliders make is registered under (the wide string at 0x00B1BB38, pushed at
/// 0x00802EEE).
pub const COMPOSED_MORPH_STEM: &str = "Head_Morph";

/// `GUI::ComposeMorphTask::Execute` (0x00802E60): the name a head the sliders made is registered under, the stem and
/// the running count (`s_counter`, 0x00C3930C) in decimal, the count taken before it is raised (0x00802F05 to
/// 0x00802F0A): the first head is `Head_Morph0`, and each one after has the next number, none used twice.
pub fn compose_morph_name(count: &std::sync::atomic::AtomicU32) -> String {
    let n = count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("{COMPOSED_MORPH_STEM}{n}")
}

/// Keeps the head the sliders made and its morph file, under a new name ([`compose_morph_name`]); none lets it go (a
/// new game, a loaded save) and takes no number.
pub fn make_head(head: Option<(Morph, Vec<u8>)>) {
    static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    if let Ok(mut m) = MADE_HEAD.lock() {
        *m = head.map(|(morph, file)| (compose_morph_name(&COUNT), morph, file));
    }
}

/// The name the head the sliders made last is registered under, none where there is none.
pub fn made_head() -> Option<String> {
    MADE_HEAD.lock().ok()?.as_ref().map(|(n, _, _)| n.clone())
}

/// The head the sliders made, where `name` is its registered name in any case (the engine's morph load lowercases the
/// name, 0x004C3970): what a figure given that name draws.
pub fn made_head_morph(name: &str) -> Option<Morph> {
    MADE_HEAD
        .lock()
        .ok()?
        .as_ref()
        .filter(|(n, _, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, m, _)| m.clone())
}

/// The hero's morph file, to be saved (SavegamePlayerMorph, 16950): the head character creation committed
/// (`CommitHeadMorph` 0x00803000 is the field's writer; a head the sliders made and the page did not commit is not in
/// it), else the one the loaded save held; empty where there is none.
pub fn hero_morph_bytes() -> Vec<u8> {
    EMBEDDED_MORPH
        .lock()
        .ok()
        .and_then(|m| m.as_ref().map(|(_, b)| b.clone()))
        .unwrap_or_default()
}

fn embedded_morph() -> Option<String> {
    EMBEDDED_MORPH.lock().ok()?.as_ref().map(|(n, _)| n.clone())
}

/// A morph's file: the saved hero's embedded one, else the install's.
fn morph_bytes(install: &Index, name: &str) -> Result<Vec<u8>, daolib_sys::Error> {
    if let Ok(m) = EMBEDDED_MORPH.lock()
        && let Some((n, bytes)) = m.as_ref()
        && n.eq_ignore_ascii_case(name)
    {
        return Ok(bytes.clone());
    }
    install.read(name)
}

/// The morph resource a HeadMorph names: the name as it is where it holds ".mor" anywhere (in any case), else the name
/// with ".mor" after it. The engine's morph load (0x0057A260, ID 8943, reached from the head's morph getter 0x0074A7C0
/// through 0x00555820) lowercases a copy of the name (0x004C3970), looks for ".mor" in it (std::wstring::find,
/// 0x004C0F70) and appends the global ".mor" (0x00C31D8C, built at 0x00ACF9E0) where it is not found. Some 680 of the
/// campaign's templates name their morph bare (camp_bodahn's `dm_camp_bodahn`, camp_sandal's `dm_camp_sandal`).
fn morph_file(name: &str) -> String {
    if name.to_ascii_lowercase().contains(".mor") {
        name.to_owned()
    } else {
        format!("{name}.mor")
    }
}

/// The head's morph: its parts' models (those the helmet leaves) and vertices.
fn head_morph(install: &Index, resolved: &Resolved, parts: &mut CharacterParts) {
    if !resolved.head_morph.is_empty() {
        // The head character creation made, by its name; a head preset (.mop, the hero's) is composed into its morph
        // (core's ComposeHead).
        let made = made_head_morph(&resolved.head_morph);
        let preset = resolved.head_morph.to_ascii_lowercase().ends_with(".mop");
        let file = if preset {
            resolved.head_morph.clone()
        } else {
            morph_file(&resolved.head_morph)
        };
        let read = match made {
            Some(made) => Ok(made),
            None => morph_bytes(install, &file).and_then(|b| {
                if preset {
                    Morph::compose(install, &b)
                } else {
                    Morph::parse(&b)
                }
            }),
        };
        match read {
            Ok(mut morph) => {
                // What the helmet leaves, by the morph's part slots: 0 the face, 1 the eyes, 2 the
                // hair, 3 the beard, 5 the lashes. A full-face helmet leaves the eyes alone, the
                // model made to sit inside it.
                let slots: Vec<(usize, String)> = morph
                    .parts
                    .iter()
                    .enumerate()
                    .filter_map(|(slot, part)| {
                        if part.is_empty() {
                            return None;
                        }
                        if resolved.full_face {
                            if slot != 1 {
                                return None;
                            }
                            let stem = part.strip_suffix("_0").unwrap_or(part);
                            return Resolved::full_face_eyes(&stem.to_ascii_lowercase())
                                .and_then(|eyes| model_file(install, &eyes))
                                .map(|eyes| (slot, eyes));
                        }
                        let kept = match slot {
                            0 => resolved.face,
                            2 => resolved.hair,
                            3 => resolved.beard,
                            5 => resolved.lashes,
                            _ => true,
                        };
                        kept.then(|| (slot, part.clone()))
                    })
                    .collect();
                for (slot, part) in &slots {
                    parts.head_part(*slot, part);
                }
                morph.parts = slots.into_iter().map(|(_, part)| part).collect();
                parts.head = Some(morph);
            }
            Err(e) => parts.notes.push(format!("{}: {e}", resolved.head_morph)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The file `model_file_for_level` answers with these `.mmh` files there and nothing on the holder's lists.
    fn level_file(there: &[&str], name: &str, lod: usize) -> Option<String> {
        model_file_for_level(&LodUndrawn::default(), name, lod, |file| there.contains(&file))
    }

    /// The lists of a holder told these names are not drawn at these levels.
    fn undrawn(names: &[(&str, usize)]) -> LodUndrawn {
        let mut parts = CharacterParts::default();
        for (name, lod) in names {
            parts.add_lod_model_name(name, *lod);
        }
        parts.lod_undrawn
    }

    /// 0x00A67C03: an empty name has no file, whatever is there.
    #[test]
    fn an_empty_name_has_no_file_at_any_level() {
        for lod in 0..4 {
            assert_eq!(level_file(&[".mmh", "_0.mmh", "_2.mmh", "_3.mmh"], "", lod), None);
        }
    }

    /// 0x00A67C14: a name on the level's list has no file there, its files being there or not.
    #[test]
    fn a_name_on_the_levels_list_has_no_file() {
        let lists = undrawn(&[("eyes", 2), ("eyes", 3)]);
        let has = |file: &str| ["eyes_0.mmh", "eyes_2.mmh", "eyes_3.mmh"].contains(&file);
        assert_eq!(model_file_for_level(&lists, "eyes", 2, has), None);
        assert_eq!(model_file_for_level(&lists, "eyes", 3, has), None);
        assert_eq!(model_file_for_level(&lists, "eyes", 3, |_| false), None);
    }

    /// The lists are one a level (+0x168 + level * 0x10): a name on another level's list is answered.
    #[test]
    fn a_list_refuses_at_its_own_level_only() {
        let lists = undrawn(&[("eyes", 2)]);
        let has = |file: &str| file == "eyes_0.mmh";
        assert_eq!(model_file_for_level(&lists, "eyes", 0, has).as_deref(), Some("eyes_0"));
        assert_eq!(model_file_for_level(&lists, "eyes", 3, has).as_deref(), Some("eyes_0"));
        assert_eq!(model_file_for_level(&lists, "eyes", 2, has), None);
    }

    /// `StringList::Contains` (0x004C5B30) compares whole names with case.
    #[test]
    fn a_list_matches_the_whole_name_with_case() {
        let lists = undrawn(&[("eyes", 2)]);
        let has = |file: &str| file.ends_with("_0.mmh");
        assert_eq!(model_file_for_level(&lists, "Eyes", 2, has).as_deref(), Some("Eyes_0"));
        assert_eq!(
            model_file_for_level(&lists, "eyesa", 2, has).as_deref(),
            Some("eyesa_0")
        );
        assert_eq!(model_file_for_level(&lists, "eye", 2, has).as_deref(), Some("eye_0"));
    }

    /// The loop at 0x00A67C33 over the level's row of g_modelLodOrder (0x00B03B98): the first file there in the row's order.
    #[test]
    fn the_first_file_of_the_levels_row_is_taken() {
        let rows = [[0, 1, 2, 3], [1, 0, 2, 3], [2, 1, 0, 3], [3, 2, 1, 0]];
        for (lod, row) in rows.iter().enumerate() {
            // With the row's first `gone` files missing, the next of the row is the one taken.
            for gone in 0..4 {
                let there: Vec<String> = row[gone..].iter().map(|k| format!("body_{k}.mmh")).collect();
                let there: Vec<&str> = there.iter().map(String::as_str).chain(["body.mmh"]).collect();
                assert_eq!(
                    level_file(&there, "body", lod),
                    Some(format!("body_{}", row[gone])),
                    "level {lod}, the row's first {gone} missing"
                );
            }
        }
    }

    /// 0x00A67C84: with no file of any level, the name alone where its file is there.
    #[test]
    fn the_bare_file_is_taken_where_no_levels_file_is_there() {
        for lod in 0..4 {
            assert_eq!(level_file(&["body.mmh"], "body", lod).as_deref(), Some("body"));
        }
    }

    /// 0x00A67CAB: with no file at all, the name with level 0's suffix.
    #[test]
    fn level_0s_name_is_answered_where_no_file_is_there() {
        for lod in 0..4 {
            assert_eq!(level_file(&[], "body", lod).as_deref(), Some("body_0"));
        }
    }

    /// 0x00A67CBB: the answer has no `.mmh`.
    #[test]
    fn the_answer_is_without_its_extension() {
        for there in [&["body_2.mmh"][..], &["body.mmh"], &[]] {
            let file = level_file(there, "body", 2).expect("a file");
            assert!(!file.ends_with(".mmh"), "{file}");
        }
    }

    /// The file a part is drawn with at 0, as Paragon passes it, is the engine's name with "_0": the other levels'
    /// files are the name's, and the lists hold names (`CAppearance::PartModelName` 0x0074AB40 cuts the level).
    #[test]
    fn level_0s_file_stands_for_its_name() {
        assert_eq!(
            level_file(&["body_0.mmh", "body_3.mmh"], "body_0", 3).as_deref(),
            Some("body_3")
        );
        let lists = undrawn(&[("eyes_0", 2)]);
        assert_eq!(model_file_for_level(&lists, "eyes_0", 2, |_| true), None);
        assert_eq!(model_file_for_level(&lists, "eyes", 2, |_| true), None);
    }

    /// `BuildAppearanceModel` (0x006C0DE0) lists the head's eyes and lashes (slots 1 and 5) at levels 2 and 3 and no
    /// other head part, so they alone lose their file there.
    #[test]
    fn a_heads_eyes_and_lashes_are_not_drawn_at_the_lower_levels() {
        assert_eq!((LOD_UNDRAWN_HEAD_SLOTS, LOD_UNDRAWN_LEVELS), ([1, 5], [2, 3]));
        let mut parts = CharacterParts::default();
        let names = ["face_0", "eyes_0", "hair_0", "beard_0", "", "lashes_0"];
        for (slot, name) in names.iter().enumerate() {
            parts.head_part(slot, name);
        }
        for (slot, name) in names.iter().enumerate().filter(|(_, n)| !n.is_empty()) {
            for lod in [0, 2, 3] {
                let file = model_file_for_level(&parts.lod_undrawn, name, lod, |_| true);
                let undrawn = LOD_UNDRAWN_HEAD_SLOTS.contains(&slot) && LOD_UNDRAWN_LEVELS.contains(&lod);
                assert_eq!(file.is_none(), undrawn, "{name} at {lod}");
            }
        }
    }

    /// What is worn is the item objects': a save's material over the template's, and ammunition with no template at all.
    #[test]
    fn worn_items_are_the_item_objects() {
        use paragon_core::{ItemData, ItemTemplate, OBJECT_INVALID, ObjectType, World};
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), [0.0; 3]);
        let creature = world.add(ObjectType::Creature, "c", "c", area, [0.0; 3]);
        for (slot, resref, base_item, variation, material, heraldry) in
            [(1, "shield", 6, 2, 50, 47), (2, "", 27, 1, 0, 0)]
        {
            let item = world.add(ObjectType::Item, resref, resref, OBJECT_INVALID, [0.0; 3]);
            world.get_mut(item).unwrap().item = Some(ItemData::of(&ItemTemplate {
                base_item,
                variation,
                material,
                heraldry,
                ..ItemTemplate::default()
            }));
            world.get_mut(creature).unwrap().equipped.insert(slot, item);
        }
        let worn = worn_items(&world, creature);
        assert_eq!(
            worn[0],
            LookItem {
                slot: 1,
                template: "shield".into(),
                base_item: 6,
                variation: 2,
                material: 50,
                heraldry: 47,
            }
        );
        assert_eq!(
            (worn[1].slot, worn[1].template.as_str(), worn[1].base_item),
            (2, "", 27)
        );
    }

    /// An add-in's item whose template was not read (issue #421: the hero's helmet, chest and boots of the promotional
    /// add-ins) is not drawn: it was drawn as base item 0 in its slot, the helmet hiding the head and the chest a bare body.
    #[test]
    fn an_item_without_a_template_is_not_worn() {
        use paragon_core::{ItemData, ItemTemplate, OBJECT_INVALID, ObjectType, World};
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), [0.0; 3]);
        let creature = world.add(ObjectType::Creature, "c", "c", area, [0.0; 3]);
        for (slot, resref, no_template) in [(1, "prm000im_helmdeep", true), (2, "gen_im_sword", false)] {
            let item = world.add(ObjectType::Item, resref, resref, OBJECT_INVALID, [0.0; 3]);
            let mut data = ItemData::of(&ItemTemplate {
                base_item: 27,
                ..ItemTemplate::default()
            });
            data.no_template = no_template;
            world.get_mut(item).unwrap().item = Some(data);
            world.get_mut(creature).unwrap().equipped.insert(slot, item);
        }
        let worn = worn_items(&world, creature);
        assert_eq!(
            worn.iter().map(|i| i.template.as_str()).collect::<Vec<_>>(),
            ["gen_im_sword"]
        );
    }

    /// A loaded archer is drawn in what it wears and nothing of its template's beside: Daveth's template starts him with an
    /// offhand dagger, which would take the appearance's slot 4 from the quiver of the ammunition made for his bow (#423).
    #[test]
    fn a_look_is_the_equipment_not_the_templates_beside_it() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let template = template_look(&install, "pre100cr_daveth", Vec::new()).expect("his template");
        assert!(
            template.equipment.iter().any(|i| i.slot == 1),
            "the template's own offhand"
        );
        let worn = vec![
            LookItem::of_template(0, "gen_im_wep_rng_lbw_lbw"),
            LookItem {
                base_item: 27,
                ..LookItem::of_template(2, "")
            },
        ];
        let look = template_look(&install, "pre100cr_daveth", worn).expect("his look");
        let slots: Vec<i32> = look.equipment.iter().map(|i| i.slot).collect();
        assert_eq!(slots, vec![0, 2]);
    }

    #[test]
    fn alistair() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let parts = assemble(&install, "gen00fl_alistair").expect("assembled");
        println!("{parts:#?}");
        // lib-agent's reading, checked against Alistair's files: the chest hm_arm_medd, the sword
        // w_lsw_ls03a sheathed on Prop10.
        assert_eq!(parts.skeleton.as_deref(), Some("hm_arm_medd_0"));
        assert!(
            parts
                .weapons
                .iter()
                .any(|w| w.model == "w_lsw_ls03a_0" && w.sheathed == "prop10")
        );
        assert!(parts.head.as_ref().is_some_and(|m| !m.parts.is_empty()));
    }

    #[test]
    fn bare_morph_names() {
        assert_eq!(morph_file("dm_camp_bodahn"), "dm_camp_bodahn.mor");
        assert_eq!(morph_file("hf_bhn100_oriana.mor"), "hf_bhn100_oriana.mor");
        assert_eq!(morph_file("HM_X.MOR"), "HM_X.MOR");
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let parts = assemble(&install, "camp_bodahn").expect("assembled");
        assert!(parts.head.as_ref().is_some_and(|m| !m.parts.is_empty()), "{parts:?}");
    }

    /// A table of TintFile cells: (table, row, file).
    fn tint_cells(cells: &[(i32, i32, &str)]) -> impl Fn(i32, i32) -> Option<String> {
        let cells: Vec<(i32, i32, String)> = cells.iter().map(|(t, r, f)| (*t, *r, f.to_string())).collect();
        move |table, row| {
            cells
                .iter()
                .find(|(t, r, _)| (*t, *r) == (table, row))
                .map(|(_, _, f)| f.clone())
        }
    }

    /// 0x00749AE4: a material row of 0 is not looked up, whatever row 0 of materialtypes holds.
    #[test]
    fn a_material_row_of_0_gives_no_tint() {
        let looked = std::cell::Cell::new(false);
        let file = |_: i32, _: i32| {
            looked.set(true);
            Some("t_row0.tnt".to_owned())
        };
        assert_eq!(load_material_type_tint(0, file), None);
        assert!(!looked.get(), "row 0 was looked up");
    }

    /// 0x00749AF2: any other row, a negative one too, is looked up in materialtypes and its file is the slot's.
    #[test]
    fn a_material_row_other_than_0_is_looked_up_in_materialtypes() {
        let file = tint_cells(&[
            (MATERIAL_TYPES, 5, "t_iron.tnt"),
            (MATERIAL_TYPES, -3, "t_neg.tnt"),
            (TINT_OVERRIDE, 5, "t_wrong.tnt"),
        ]);
        assert_eq!(load_material_type_tint(5, &file).as_deref(), Some("t_iron.tnt"));
        assert_eq!(load_material_type_tint(-3, &file).as_deref(), Some("t_neg.tnt"));
        assert_eq!(load_material_type_tint(6, &file), None);
    }

    /// 0x00749A17: a row whose cell is empty gives no tint.
    #[test]
    fn an_empty_material_cell_gives_no_tint() {
        let file = tint_cells(&[(MATERIAL_TYPES, 5, "")]);
        assert_eq!(load_material_type_tint(5, &file), None);
        assert_eq!(load_slot_tints(5, 0, &file), None);
    }

    /// LoadSlotTints (0x00749BE0) applies the material's tint first and the override's over it, each copying all colours
    /// (CopyColors 0x007481A0): the override's file wins where it has one, the material's stands where it has none.
    #[test]
    fn a_tint_override_replaces_the_materials_tint() {
        let file = tint_cells(&[
            (MATERIAL_TYPES, 5, "t_iron.tnt"),
            (TINT_OVERRIDE, 7, "t_kcc.tnt"),
            (TINT_OVERRIDE, 8, ""),
        ]);
        assert_eq!(load_slot_tints(5, 7, &file).as_deref(), Some("t_kcc.tnt"));
        assert_eq!(load_slot_tints(0, 7, &file).as_deref(), Some("t_kcc.tnt"));
        assert_eq!(load_slot_tints(5, 0, &file).as_deref(), Some("t_iron.tnt"));
        assert_eq!(load_slot_tints(5, 8, &file).as_deref(), Some("t_iron.tnt"));
        assert_eq!(load_slot_tints(5, 9, &file).as_deref(), Some("t_iron.tnt"));
        assert_eq!(load_slot_tints(0, 0, &file), None);
    }

    /// 0x00749B14: a tint-override row of 0 is not looked up, whatever row 0 of tint_override holds; the material's
    /// tint stands.
    #[test]
    fn a_tint_override_row_of_0_gives_no_tint() {
        let looked = std::cell::Cell::new(false);
        let file = |table: i32, row: i32| {
            if table == TINT_OVERRIDE {
                looked.set(true);
                return Some("t_row0.tnt".to_owned());
            }
            ((table, row) == (MATERIAL_TYPES, 5)).then(|| "t_iron.tnt".to_owned())
        };
        assert_eq!(load_tint_override(0, &file), None);
        assert_eq!(load_slot_tints(5, 0, &file).as_deref(), Some("t_iron.tnt"));
        assert!(!looked.get(), "row 0 was looked up");
    }

    /// 0x00749B22: any other row, a negative one too, is looked up in tint_override and its file is the slot's.
    #[test]
    fn a_tint_override_row_other_than_0_is_looked_up_in_tint_override() {
        let file = tint_cells(&[
            (TINT_OVERRIDE, 7, "t_kcc.tnt"),
            (TINT_OVERRIDE, -2, "t_neg.tnt"),
            (MATERIAL_TYPES, 7, "t_wrong.tnt"),
            (MATERIAL_TYPES, 5, "t_iron.tnt"),
        ]);
        assert_eq!(load_tint_override(7, &file).as_deref(), Some("t_kcc.tnt"));
        assert_eq!(load_tint_override(-2, &file).as_deref(), Some("t_neg.tnt"));
        assert_eq!(load_tint_override(8, &file), None);
        assert_eq!(load_slot_tints(5, -2, &file).as_deref(), Some("t_neg.tnt"));
    }

    /// 0x00749A17: an override row whose cell is empty or missing gives nothing, and the material's tint stands.
    #[test]
    fn an_empty_tint_override_cell_leaves_the_materials_tint() {
        let file = tint_cells(&[(TINT_OVERRIDE, 7, ""), (MATERIAL_TYPES, 5, "t_iron.tnt")]);
        assert_eq!(load_tint_override(7, &file), None);
        assert_eq!(load_tint_override(9, &file), None);
        assert_eq!(load_slot_tints(5, 7, &file).as_deref(), Some("t_iron.tnt"));
        assert_eq!(load_slot_tints(5, 9, &file).as_deref(), Some("t_iron.tnt"));
        assert_eq!(load_slot_tints(0, 7, &file), None);
    }

    /// The tests below share the one made head (MADE_HEAD): each holds this while it makes heads.
    static MADE_HEAD_TESTS: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// A head the sliders made, its one part named.
    fn made(part: &str) -> (Morph, Vec<u8>) {
        let morph = Morph {
            parts: vec![part.to_owned()],
            tints: Vec::new(),
            meshes: Vec::new(),
            bones: Vec::new(),
            parameters: Vec::new(),
        };
        (morph, part.as_bytes().to_vec())
    }

    /// 0x00B1BB38 and the stream at 0x00802F31: the stem, then the count in decimal, nothing between.
    #[test]
    fn a_made_head_is_named_head_morph_and_its_number() {
        assert_eq!(COMPOSED_MORPH_STEM, "Head_Morph");
        let count = std::sync::atomic::AtomicU32::new(12);
        assert_eq!(compose_morph_name(&count), "Head_Morph12");
        let _held = MADE_HEAD_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        make_head(Some(made("face_a")));
        let name = made_head().expect("a made head");
        let number = name.strip_prefix(COMPOSED_MORPH_STEM).expect("the stem");
        assert!(
            !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()),
            "{name}"
        );
    }

    /// 0x00802F05 to 0x00802F0A: the count is taken before it is raised, from 0, one a head; letting the head go takes
    /// no number.
    #[test]
    fn the_count_starts_at_0_and_no_number_is_used_twice() {
        let count = std::sync::atomic::AtomicU32::new(0);
        let names: Vec<String> = (0..3).map(|_| compose_morph_name(&count)).collect();
        assert_eq!(names, ["Head_Morph0", "Head_Morph1", "Head_Morph2"]);
        let _held = MADE_HEAD_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        make_head(Some(made("face_a")));
        let first = made_head().expect("a made head");
        make_head(None);
        assert_eq!(made_head(), None);
        make_head(Some(made("face_b")));
        let second = made_head().expect("a made head");
        let number = |n: &str| {
            n.strip_prefix(COMPOSED_MORPH_STEM)
                .and_then(|d| d.parse::<u32>().ok())
                .expect("a number")
        };
        assert_eq!(number(&second), number(&first) + 1, "{first} then {second}");
    }

    /// 0x00802F7F: the head is registered under its name with its parts, and a figure given that name, in any case
    /// (0x004C3970 lowercases it), draws it; another name does not.
    #[test]
    fn a_made_head_is_found_by_its_name_in_any_case() {
        let _held = MADE_HEAD_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        make_head(Some(made("face_a")));
        let name = made_head().expect("a made head");
        let parts = |n: &str| made_head_morph(n).map(|m| m.parts);
        assert_eq!(parts(&name), Some(vec!["face_a".to_owned()]));
        assert_eq!(parts(&name.to_ascii_lowercase()), Some(vec!["face_a".to_owned()]));
        assert_eq!(parts(&name.to_ascii_uppercase()), Some(vec!["face_a".to_owned()]));
        assert_eq!(parts(&format!("{name}9")), None);
    }

    /// 0x00802E96 and 0x00802FA7: a newer head takes the place of the one before; the old name draws nothing.
    #[test]
    fn a_newer_head_replaces_the_one_made_before() {
        let _held = MADE_HEAD_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        make_head(Some(made("face_a")));
        let old = made_head().expect("a made head");
        make_head(Some(made("face_b")));
        let new = made_head().expect("a made head");
        assert_ne!(old, new);
        assert!(made_head_morph(&old).is_none());
        assert_eq!(made_head_morph(&new).map(|m| m.parts), Some(vec!["face_b".to_owned()]));
    }

    #[test]
    fn full_face_eyes_named() {
        assert_eq!(Resolved::full_face_eyes("cn_eye_glka").as_deref(), Some("cn_eye_glk2a"));
    }
}
