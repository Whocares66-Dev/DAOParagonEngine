//! A character's models from its template, by core's resolver (DAOLib #161, lib-agent:
//! `character::Resolve`, through the shim's `paragon_assets::Resolved`): the appearance's row of
//! apr_base, each equipped item's model through bitm_base's variation worksheets by its inventory
//! slot, the bare body where a slot is empty (naked_variation), what the chest leaves to the other
//! slots, the helmet and what it hides of the head, the neck, and the weapons with the nodes they
//! hang from and the back's push (DAOLib dev/CHARACTERS.md). This was Paragon's own stopgap reading
//! of the same until core read it. The head's own models are its morph's (the template's
//! HeadMorph), filtered here by what the helmet leaves.

use std::borrow::Cow;

use crate::scripting::install_data::InstallData;
use paragon_assets::{Index, Look, LookItem, Morph, Resolved};
use paragon_core::animation::character::{
    apply_heraldry, build_appearance_model_takes_head, build_appearance_model_takes_player_morph, cut_keeps,
    get_model_kind, hero_preset, load_slot_tints,
};
use paragon_core::rendering::model_node::{LodUndrawn, model_file_for_level};
use paragon_data::tables::Tables;
use paragon_formats::template::{AppearanceData, InventoryEntry, Template};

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
    /// The tint files `CAppearance::SetupHeadParts` (0x006BFCD0) reads, from the template's rows of the tint tables
    /// (core's Character::tints, DAOLib #172): the skin's, the hair's, the eyes', the tattoo's, the tattoo mask, the
    /// body's and the body tint mask; empty for none.
    pub head_tints: [String; 7],
    /// The body's and helmet's items' own tints by model: their material's row of materialtypes (lib-agent-2, from the
    /// exe: the item's MaterialType), its TintFile, or the item's tint override's where it has one. A weapon carries
    /// its own ([`WeaponPart::tint`]). The third is the appearance slot whose tint block it is (0 chest, 1 gloves, 2
    /// boots, 5 helmet), which names the one mesh of the model it tints
    /// (`paragon_core::animation::character::tinted_node`). A whole body has none: its body tint is its `mesh1` node's
    /// (`head_tints`).
    pub tints: Vec<(String, String, Option<usize>)>,
    /// The model names its holder draws nothing for at a level of detail (`AnimBase` +0x168, four lists by level,
    /// each 0x10 apart): [`LodUndrawn::add_lod_model_name`] fills them, [`lod_file`] asks them.
    pub lod_undrawn: LodUndrawn,
}

/// A weapon or shield and its two places: the node it hangs from sheathed and the one it is held
/// by drawn (weaponparts: Prop10 on the back, Prop01 in the hand). Its push off the body on each is
/// `paragon_core::animation::character::weapon_offset`, worked out where it is hung (level.rs `spawn_creature`).
#[derive(Clone, Debug)]
pub struct WeaponPart {
    pub model: String,
    pub sheathed: String,
    pub drawn: String,
    /// The appearance slot: 3 the main hand, 4 the off hand.
    pub slot: i32,
    /// Its tint file, as a body part's: its slot's (EquipWeaponModel 0x006A6940, through LoadSlotTints).
    pub tint: Option<String>,
    /// The heraldry's texture on it: the HeraldryFile of its item's heraldry row, none for a row with none, which
    /// leaves the material's own (core's `apply_heraldry`, ApplyHeraldry 0x006A1290; the map set by 0x00A675D0 on a
    /// weapon's every material).
    pub heraldry: Option<String>,
}

/// What a creature wears as its looks take it, from the item objects (CCCreature::OnItemEquipped 0x006C16E0 ->
/// CAppearance::SetSlotFromItem 0x00748DA0): the active set's and the armour, each with its base item, variation,
/// material and heraldry, where the template alone would lose what a save or a scaling gave it and ammunition the
/// engine made has no template.
pub fn worn_items(world: &paragon_core::world::World, creature: u32) -> Vec<LookItem> {
    let Some(o) = world.holdings(creature) else {
        return Vec::new();
    };
    let mut equipment = Vec::with_capacity(o.equipped.len());
    equipment.extend(o.equipped.iter().filter_map(|(slot, id)| {
        let object = world.get(*id)?;
        let item = world.item(*id)?;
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
    }));
    equipment
}

/// The looks of a creature a save keeps, as its save has it wearing it: its template's in the armour and the active
/// set's weapons of its equipment, each with its saved material (the appearance's slots are its items', 0x00748DA0);
/// none where it wears nothing or has no template. Anora in her disguise at den510 (`den400im_disguise`, in the save
/// alone).
pub fn saved_look(install: &Index, utc: &str, saved: &paragon_assets::save::SavedCreature) -> Option<Look> {
    let mut equipment = Vec::with_capacity(saved.equipment.len());
    equipment.extend(
        saved
            .equipment
            .iter()
            .filter(|item| !matches!(item.position[0] as i32, 0..=2) || item.position[1] as i32 == saved.equipment_set)
            .map(|item| LookItem {
                material: item.material,
                ..LookItem::of_template(item.position[0] as i32, item.template.clone())
            }),
    );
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
    let mut file = format!("{name}_0.mmh");
    if install.read(&file).is_ok() {
        file.truncate(name.len() + 2);
        return Some(file);
    }
    file.truncate(name.len());
    file.push_str(".mmh");
    install.read(&file).ok()?;
    file.truncate(name.len());
    Some(file)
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

/// The models a creature's template (`.utc`, no extension) is drawn with.
pub fn assemble(install: &Index, utc: &str) -> Result<CharacterParts, String> {
    let bytes = install
        .read(&format!("{utc}.utc"))
        .map_err(|e| loud(&e, format!("{utc}.utc: {e}")))?;
    let resolved = Resolved::resolve(install, &bytes).map_err(|e| loud(&e, format!("{utc}: {e}")))?;
    Ok(parts_of(install, resolved))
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
/// creature then has no look at all, never a quietly partial one (an item's .uti unread left a hero without his
/// armour).
fn loud(error: &paragon_assets::Error, message: String) -> String {
    if error.is_read_error() {
        bevy::log::error!("{message}");
    }
    message
}

/// The models a creature is drawn with from its template's fields as the scripts left them (the hero after character
/// creation). The appearance's slots are set from the worn items (`SetSlotFromItem`, as `OnItemEquipped` calls it,
/// 0x006C1801) and cleared as an item leaves (`ClearInventorySlot`, as `ClearUnmaskedSlots` calls it, 0x007CD1D7).
pub fn assemble_look(install: &Index, look: &Look) -> Result<CharacterParts, String> {
    let look = set_slot_from_item(install, look);
    let resolved = Resolved::resolve_look(install, &look).map_err(|e| loud(&e, format!("{:?}: {e}", look.as_ref())))?;
    Ok(parts_of(install, resolved))
}

/// The look with its body tint as the worn items leave it: a worn item whose template has a `BodyTintMask` gives the
/// creature its `BodyTint` and mask (`CAppearance::SetSlotFromItem` 0x00748DA0 at 0x00748E2C, fields +0x4B4 and +0x4B8
/// read from the item's GFF at 0x00B1BB00 and 0x00B1BAF4), and the creature's own return when it is taken off
/// (`ClearInventorySlot` 0x007489C0 at 0x00748A1B): here the look's own are kept for it and the items' put over them
/// (core's `body_tint_with_items`). An item that cannot be read has none.
fn set_slot_from_item<'a>(install: &Index, look: &'a Look) -> Cow<'a, Look> {
    let mut file = String::new();
    let tint = look
        .equipment
        .iter()
        .filter(|item| !item.template.is_empty())
        .filter_map(|item| {
            item.template.as_str().clone_into(&mut file);
            file.push_str(".uti");
            let bytes = install.read(&file).ok()?;
            let template = Template::parse(&bytes).ok()?.item();
            // A missing field has the initial value of zero. The last item with a mask in slot order wins.
            let mask = template.body_tint_mask().unwrap_or_default();
            (mask != 0).then(|| (item.slot, template.body_tint().unwrap_or_default(), mask))
        })
        .max_by_key(|&(slot, _, _)| slot);
    if let Some((_, body_tint, body_tint_mask)) = tint
        && (body_tint, body_tint_mask) != (look.body_tint, look.body_tint_mask)
    {
        Cow::Owned(Look {
            body_tint,
            body_tint_mask,
            ..look.clone()
        })
    } else {
        Cow::Borrowed(look)
    }
}

/// What a creature wears of `equipment` as the cut that bound it has it (`CreatureData::cut_worn`); none for an object
/// that is no creature (`creature` its creature part).
///
/// The state of a creature a cut's actor has bound: that actor's CutsceneActorInventory (DAOLib dev/CUTSCENES.md, "The
/// actors: binding and the end"), the slots it keeps on. A conversation's line cut takes off what its actor does not
/// keep, most often the helmet alone (55, 0x37), for the rest of the conversation: Actor::Bind (ClearUnmaskedSlots'
/// call at 0x007E3C29) gives the creature the appearance it was bound in (+0x7B8, which the bind's SnapshotAppearance
/// 0x0069F3A0 copied) less those slots, each cut's actor from that same appearance, and it stays when a cut ends; the
/// release (ReleaseLookAt 0x007F2800, in the conversation's end or a script's cut's) builds it from what it has
/// equipped (RebuildAppearanceFromEquipment 0x006C1BF0). None for a creature not bound, which wears everything.
pub fn worn_in_cut(creature: Option<&paragon_core::game::combat::CreatureData>, equipment: &mut Vec<LookItem>) {
    if let Some(inventory) = creature.and_then(|c| c.cut_worn) {
        equipment.retain(|item| cut_keeps(inventory, item.slot));
    }
}

/// The hero's looks as the script world has them: its appearance (the race's, Chargen_SelectRace)
/// and gender, its head (the one character creation's sliders made, else a loaded save's, else its
/// race and gender's first preset in chargenmorphcfg.xml, `<race><gender>_cps_p01.mop`, composed;
/// DAOLib dev/CHARGEN.md), and what it has equipped (each slot's item's template); none before a
/// race is chosen.
pub fn hero_look(world: &paragon_core::world::World) -> Option<Look> {
    let hero = world.hero();
    world.get(hero)?;
    let creature = world.creature(hero)?;
    let appearance = world.model_state(hero)?.appearance;
    (appearance > 0).then(|| Look {
        appearance,
        gender: paragon_core::world::creature::appearance::gender(Some(creature)),
        // The save's morph only in the hero's own appearance (core's `build_appearance_model_takes_player_morph`).
        head_morph: made_head()
            .or_else(|| {
                build_appearance_model_takes_player_morph(appearance, creature.original_appearance)
                    .then(embedded_morph)
                    .flatten()
            })
            .unwrap_or_else(|| hero_preset(Some(creature.identity.race), Some(creature.identity.gender))),
        hair_color: 0,
        skin_tint: 0,
        eyes_color: 0,
        body_tint: 0,
        body_tint_mask: 0,
        tattoo_tint: 0,
        tattoo: 0,
        head_rows: [1, 1, 1, 0xFF, 0xFF, 0xFF],
        equipment: {
            let mut equipment = worn_items(world, hero);
            worn_in_cut(Some(creature), &mut equipment);
            equipment
        },
    })
}

/// A creature template's looks as core reads them (character::TemplateOf: its `Appearance Data`, the head's
/// rows by the part list's struct ids), with `equipment` in place of its own: a party member drawn in what the
/// script world has it wearing (a saved game's, issue #20), not what its template starts it in.
pub fn template_look(install: &Index, utc: &str, equipment: Vec<LookItem>) -> Option<Look> {
    let bytes = install.read(&format!("{utc}.utc")).ok()?;
    let file = Template::parse(&bytes).ok()?;
    let creature = file.creature();
    let look = creature.appearance_data();
    let mut head_rows = [0xFFu8; 6];
    if let Some(look) = &look {
        for part in look.part_list() {
            if let Some(row) = head_rows.get_mut(part.id() as usize) {
                *row = part.part_variation().unwrap_or(0);
            }
        }
    }
    Some(Look {
        appearance: look
            .as_ref()
            .and_then(AppearanceData::appearance_type)
            .unwrap_or_default(),
        gender: i32::from(look.as_ref().and_then(AppearanceData::gender).unwrap_or_default()),
        head_morph: look.as_ref().and_then(AppearanceData::head_morph).unwrap_or_default(),
        hair_color: look.as_ref().and_then(AppearanceData::hair_color).unwrap_or_default(),
        skin_tint: look.as_ref().and_then(AppearanceData::skin_tint).unwrap_or_default(),
        eyes_color: look.as_ref().and_then(AppearanceData::eyes_color).unwrap_or_default(),
        body_tint: look.as_ref().and_then(AppearanceData::body_tint).unwrap_or_default(),
        body_tint_mask: look
            .as_ref()
            .and_then(AppearanceData::body_tint_mask)
            .unwrap_or_default(),
        tattoo_tint: look.as_ref().and_then(AppearanceData::tattoo_tint).unwrap_or_default(),
        tattoo: i32::from(look.as_ref().and_then(AppearanceData::tattoo).unwrap_or_default()),
        head_rows,
        equipment: {
            // When worn items are supplied, the template's item is only a fallback for an unreadable item in the
            // same slot. Empty resource names can be items the game made, such as ammunition.
            let mut equipment = equipment;
            if equipment.is_empty() {
                let started = creature.equip_item_list();
                equipment.reserve(started.len());
                equipment.extend(
                    started
                        .into_iter()
                        .filter_map(|entry| Some(LookItem::of_template(entry.id() as i32, entry.resource()?))),
                );
            } else {
                let mut started = None;
                let mut file = String::new();
                equipment.retain_mut(|item| {
                    if item.template.is_empty() {
                        return true;
                    }
                    item.template.as_str().clone_into(&mut file);
                    file.push_str(".uti");
                    if install.read(&file).is_ok() {
                        return true;
                    }
                    let entries = started.get_or_insert_with(|| creature.equip_item_list());
                    let fallback = entries
                        .iter()
                        .rev()
                        .filter(|entry| entry.id() as i32 == item.slot)
                        .find_map(InventoryEntry::resource);
                    if let Some(template) = fallback {
                        *item = LookItem::of_template(item.slot, template);
                        true
                    } else {
                        false
                    }
                });
            }
            // The last accepted entry for each slot wins, and the resolver receives slots in ascending order.
            equipment.reverse();
            equipment.sort_by_key(|item| item.slot);
            equipment.dedup_by_key(|item| item.slot);
            equipment
        },
    })
}

/// A text cell of a merged table, none where it is empty.
fn text_cell(install: &Index, table: i32, row: i32, column: &str) -> Option<String> {
    install
        .worksheet_cell(table, row, column)
        .ok()
        .and_then(|c| c.text().map(str::to_owned))
        .filter(|t| !t.is_empty())
}

fn parts_of(install: &Index, mut resolved: Resolved) -> CharacterParts {
    let mut parts = CharacterParts {
        appearance: Some(resolved.appearance),
        gender: resolved.gender,
        head_tints: std::mem::take(&mut resolved.tints),
        weapons: Vec::with_capacity(resolved.weapons.len()),
        ..CharacterParts::default()
    };
    let model = |name: &str| {
        let found = model_file(install, name);
        if found.is_none() && !name.is_empty() {
            bevy::log::info!("no model {name}");
        }
        found
    };
    if !resolved.parts {
        // One model, its head morph's parts over it where it has one and is a hybrid (h; the classroom's children); not
        // a head preset, the hero's, which is a humanoid's (the hero in a bear's shape). Its body tint (BodyTint's row
        // of body_tints) is its `mesh1` node's, given by the head's setup (core's `setup_head_parts`, 0x006BFCD0; the
        // giant spiders of the storage caves are tinted yellow-green by T3_GSP_B01 where their texture alone is brown):
        // no item's block is its (the list handed to ApplyMaterialOverrides is empty).
        parts.skeleton = model(&resolved.model);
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
    // Each item's slot: the body's are 0 to 2 in order (a chest clothing draws the chest alone), the helmet's 5
    // (BodyModels 0x0074B8D0).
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
        parts.skeleton = body.next().and_then(|chest| model(chest));
        for name in body.chain([&resolved.helmet]) {
            if let Some(found) = model(name) {
                parts.pieces.push(found);
            }
        }
    }
    // The neck, under the head, for both kinds: a body of parts (P) and a whole body with a head of parts (H, the
    // darkspawn: DAOLib #216, 0x006C0DE0); a creature of one model has none.
    if let Some(found) = model(&resolved.neck) {
        parts.pieces.push(found);
    }
    for mut weapon in std::mem::take(&mut resolved.weapons) {
        if let Some(found) = model(&weapon.model) {
            weapon.sheathed.make_ascii_lowercase();
            weapon.drawn.make_ascii_lowercase();
            parts.weapons.push(WeaponPart {
                model: found,
                sheathed: weapon.sheathed,
                drawn: weapon.drawn,
                slot: weapon.slot,
                tint: tint_of(weapon.material, weapon.tint_override),
                // The slot's heraldry byte: the item's low byte (`SetSlotFromItem` 0x00748DA0).
                heraldry: apply_heraldry(weapon.heraldry as u8, |table, row| {
                    text_cell(install, table, row, "HeraldryFile")
                }),
            });
        }
    }
    if parts.skeleton.is_none() && resolved.parts {
        bevy::log::info!("no chest part");
    }
    // A head of parts for a hybrid (h) and a humanoid of parts (p) alone; a creature of one model (s, w) is that model
    // and nothing over it (core's `build_appearance_model_takes_head`, 0x006C0DE0).
    let kind = get_model_kind(&InstallData::new(install, None), resolved.appearance);
    if !build_appearance_model_takes_head(kind) {
        return parts;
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
            if keep && let Some(found) = model(name) {
                parts.lod_undrawn.head_part(slot, &found);
                parts.pieces.push(found);
            }
        }
    }
    // The head morph: always for a body of parts; for a creature of one model, as before, unless the morph named is a
    // .mop (see the one-model branch above).
    if resolved.parts || !is_head_preset(&resolved.head_morph) {
        head_morph(install, &resolved, &mut parts);
    }
    parts
}

/// `GUIPaperdoll::ClearPlayerCharMorph` (0x007FEED0): the save's morph field for the hero (SavegamePlayerMorph, 16950)
/// made empty, which the appearance page does as it begins going forward (0x00739D20), so the head saved before is
/// forgotten and the sliders make it again. Only the save's field goes: the paper creature's own head is
/// [`reset_head`]'s.
#[cfg_attr(not(feature = "gui"), allow(dead_code))] // the creation screen's (ui/gui.rs)
pub fn clear_player_char_morph() {
    if let Ok(mut m) = EMBEDDED_MORPH.lock() {
        *m = None;
    }
}

/// `CAppearance::ResetHead` (0x0074BA60), on the paper creature's appearance (the appearance page's start, 0x00739E44):
/// its morph resource let go (the handle set to none, 0x0074BAA5), its morph name made empty (`SetMorphName(L"")`,
/// 0x0074BAC5) and its head parts' three variations (+0x1A8..+0x1AA) set to 1. The paper creature is the hero's figure,
/// whose morph name is the head the sliders made last ([`hero_look`]), so that head is let go; the figure's head rows
/// are always 1 for those three ([`hero_look`]'s `head_rows`), so the variations stand as the reset leaves them.
#[cfg_attr(not(feature = "gui"), allow(dead_code))] // the creation screen's (ui/gui.rs)
pub fn reset_head() {
    make_head(None);
}

/// `GUIPaperdoll::CommitHeadMorph` (0x00803000), core's
/// [`paragon_core::game_modes::chargen::gui_paperdoll::commit_head_morph`] over the head the sliders made: `run_queued`
/// makes the head the sliders stand on where it is not made yet (the paperdoll's queued commands), the made head's
/// morph file is the paper model's head, and the save's morph field for the hero ([`EMBEDDED_MORPH`], always there)
/// takes it. The made head stays the figure's. True where a head was committed.
#[cfg_attr(not(feature = "gui"), allow(dead_code))] // the creation screen's (ui/gui.rs)
pub fn commit_head_morph(
    f: &mut paragon_core::scripting::commands::Functions<'_>,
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
    let committed = paragon_core::game_modes::chargen::gui_paperdoll::commit_head_morph(
        f,
        paper_creature,
        paper_head,
        Some(&mut saved),
        hero,
    );
    if committed && let Ok(mut m) = EMBEDDED_MORPH.lock() {
        *m = (!saved.is_empty()).then(|| (EMBEDDED_MORPH_NAME.to_owned(), saved));
    }
    committed
}

/// The save's morph field for the hero (SavegamePlayerMorph, 16950): the head morph a loaded save carries
/// (savegame.rs) or creation committed ([`commit_head_morph`]), under the name `hero_look` gives it.
// Process-wide exception: prepared::prepare_creature calls assemble/assemble_look on the
// preparation pool without World access, and morph_bytes must resolve the saved hero there.
// Keep this registry synchronized until preparation accepts an app-owned morph snapshot.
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

/// The head character creation's sliders made last (gui_appearance.rs), under its name, with its morph file: the
/// engine's editor registers each head it makes as an in-memory morph resource `Head_Morph<n>`, n a running count
/// (0x00802E60, DAOLib dev/CHARGEN.md), the paperdoll's figure is given it by that name, and the head is written as a
/// morph file into the hero's save field as the page is left ([`commit_head_morph`], 0x00803000), which a save keeps.
// Process-wide exception: the same preparation workers resolve composed head names through
// head_morph/made_head_morph, without World access. The counter shares this registry's lifetime.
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
fn morph_bytes(install: &Index, name: &str) -> Result<Vec<u8>, paragon_assets::Error> {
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
fn morph_file(name: &str) -> Cow<'_, str> {
    if name
        .as_bytes()
        .windows(4)
        .any(|part| part.eq_ignore_ascii_case(b".mor"))
    {
        Cow::Borrowed(name)
    } else {
        Cow::Owned(format!("{name}.mor"))
    }
}

fn is_head_preset(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("mop"))
}

/// The head's morph: its parts' models (those the helmet leaves) and vertices.
fn head_morph(install: &Index, resolved: &Resolved, parts: &mut CharacterParts) {
    if !resolved.head_morph.is_empty() {
        // The head character creation made, by its name; a head preset (.mop, the hero's) is composed into its morph
        // (core's ComposeHead).
        let made = made_head_morph(&resolved.head_morph);
        let preset = is_head_preset(&resolved.head_morph);
        let read = match made {
            Some(made) => Ok(made),
            None if preset => install
                .read(&resolved.head_morph)
                .and_then(|bytes| Morph::compose(install, &bytes)),
            None => morph_bytes(install, &morph_file(&resolved.head_morph)).and_then(|bytes| Morph::parse(&bytes)),
        };
        match read {
            Ok(mut morph) => {
                // What the helmet leaves, by the morph's part slots: 0 the face, 1 the eyes, 2 the
                // hair, 3 the beard, 5 the lashes. A full-face helmet leaves the eyes alone, the
                // model made to sit inside it.
                let mut next_slot = 0;
                morph.parts.retain_mut(|part| {
                    let slot = next_slot;
                    next_slot += 1;
                    if part.is_empty() {
                        return false;
                    }
                    if resolved.full_face {
                        if slot != 1 {
                            return false;
                        }
                        if part.ends_with("_0") {
                            part.truncate(part.len() - 2);
                        }
                        part.make_ascii_lowercase();
                        let Some(eyes) = Resolved::full_face_eyes(part).and_then(|eyes| model_file(install, &eyes))
                        else {
                            return false;
                        };
                        *part = eyes;
                    } else if !match slot {
                        0 => resolved.face,
                        2 => resolved.hair,
                        3 => resolved.beard,
                        5 => resolved.lashes,
                        _ => true,
                    } {
                        return false;
                    }
                    parts.lod_undrawn.head_part(slot, part);
                    true
                });
                parts.head = Some(morph);
            }
            Err(e) => bevy::log::info!("{}: {e}", resolved.head_morph),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::game::items::{ItemData, ItemTemplate};
    use paragon_core::math::Vec3 as CoreVec3;
    use paragon_core::scripting::value::OBJECT_INVALID;
    use paragon_core::world::World;
    use paragon_core::world::state::object::ObjectType;

    /// A creature in an area with each `(slot, resref, data)` an item object it has equipped.
    fn wearing(items: impl IntoIterator<Item = (i32, &'static str, ItemData)>) -> (World, u32) {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), CoreVec3::ZERO);
        let creature = world.add(ObjectType::Creature, "c", "c", area, CoreVec3::ZERO);
        for (slot, resref, data) in items {
            let item = world.add(ObjectType::Item, resref, resref, OBJECT_INVALID, CoreVec3::ZERO);
            world.insert_part(item, data);
            world.holdings_mut(creature).unwrap().equipped.insert(slot, item);
        }
        (world, creature)
    }

    /// What is worn is the item objects': a save's material over the template's, and ammunition with no template at
    /// all.
    #[test]
    fn worn_items_are_the_item_objects() {
        let worn = [(1, "shield", 6, 2, 50, 47), (2, "", 27, 1, 0, 0)].map(
            |(slot, resref, base_item, variation, material, heraldry)| {
                let template = ItemTemplate {
                    base_item,
                    variation,
                    material,
                    heraldry,
                    ..ItemTemplate::default()
                };
                (slot, resref, ItemData::of(&template))
            },
        );
        let (world, creature) = wearing(worn);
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
    /// add-ins) is not drawn: it was drawn as base item 0 in its slot, the helmet hiding the head and the chest a bare
    /// body.
    #[test]
    fn an_item_without_a_template_is_not_worn() {
        let worn = [(1, "prm000im_helmdeep", true), (2, "gen_im_sword", false)].map(|(slot, resref, no_template)| {
            let mut data = ItemData::of(&ItemTemplate {
                base_item: 27,
                ..ItemTemplate::default()
            });
            data.no_template = no_template;
            (slot, resref, data)
        });
        let (world, creature) = wearing(worn);
        let worn = worn_items(&world, creature);
        assert_eq!(
            worn.iter().map(|i| i.template.as_str()).collect::<Vec<_>>(),
            ["gen_im_sword"]
        );
    }

    /// A loaded archer is drawn in what it wears and nothing of its template's beside: Daveth's template starts him
    /// with an offhand dagger, which would take the appearance's slot 4 from the quiver of the ammunition made for his
    /// bow (#423).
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

    /// The tests below share the one made head (MADE_HEAD): each holds this while it makes heads.
    static MADE_HEAD_TESTS: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// [`MADE_HEAD_TESTS`] held, whatever a test that panicked holding it left.
    fn hold_made_head() -> std::sync::MutexGuard<'static, ()> {
        MADE_HEAD_TESTS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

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
        let _held = hold_made_head();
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
        let _held = hold_made_head();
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
        let _held = hold_made_head();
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
        let _held = hold_made_head();
        make_head(Some(made("face_a")));
        let old = made_head().expect("a made head");
        make_head(Some(made("face_b")));
        let new = made_head().expect("a made head");
        assert_ne!(old, new);
        assert!(made_head_morph(&old).is_none());
        assert_eq!(made_head_morph(&new).map(|m| m.parts), Some(vec!["face_b".to_owned()]));
    }

    /// A world whose hero has a race's appearance, so it has looks.
    fn world_with_hero() -> World {
        let mut world = World::default();
        let hero = paragon_core::game::party::player::create_hero(&mut world, |_, _| true).expect("a hero");
        world.model_state_mut(hero).unwrap().appearance = 1;
        world
    }

    /// `CAppearance::ResetHead` 0x0074BAA5: the morph handle is set to none, so the head the sliders made is let go
    /// and its name draws nothing.
    #[test]
    fn reset_head_lets_the_made_head_go() {
        let _held = hold_made_head();
        make_head(Some(made("face_a")));
        let name = made_head().expect("a made head");
        reset_head();
        assert_eq!(made_head(), None);
        assert!(made_head_morph(&name).is_none());
    }

    /// 0x0074BAC5: `SetMorphName(L"")`. The hero's figure no longer takes its head morph from the head made before:
    /// with the save's field empty too and no race's preset to stand in (the hero here has no race), its morph name is
    /// empty.
    #[test]
    fn reset_head_empties_the_figures_morph_name() {
        let _held = hold_made_head();
        let world = world_with_hero();
        make_head(Some(made("face_a")));
        let name = made_head().expect("a made head");
        assert_eq!(hero_look(&world).expect("looks").head_morph, name);
        reset_head();
        clear_player_char_morph();
        let after = hero_look(&world).expect("looks").head_morph;
        assert_eq!(after, "");
    }

    /// 0x0074BADC to 0x0074BAE8: the head parts' three variations (+0x1A8, +0x1A9, +0x1AA) are 1 after the reset.
    #[test]
    fn reset_head_leaves_the_three_head_variations_at_1() {
        let _held = hold_made_head();
        let world = world_with_hero();
        make_head(Some(made("face_a")));
        reset_head();
        let rows = hero_look(&world).expect("looks").head_rows;
        assert_eq!(rows[..3], [1, 1, 1]);
    }

    /// ResetHead (0x0074BA60) is the paper creature's appearance alone; the save's morph field is
    /// ClearPlayerCharMorph's (0x007FEED0, called after it at 0x00739E4F), which in turn leaves the paper creature's
    /// head.
    #[test]
    fn reset_head_and_clear_player_char_morph_each_clear_their_own() {
        let _held = hold_made_head();
        embed_morph(b"saved".to_vec());
        make_head(Some(made("face_a")));
        reset_head();
        assert_eq!(hero_morph_bytes(), b"saved".to_vec());
        make_head(Some(made("face_b")));
        let name = made_head().expect("a made head");
        clear_player_char_morph();
        assert!(hero_morph_bytes().is_empty());
        assert_eq!(made_head(), Some(name));
    }

    /// `ClearPlayerCharMorph` 0x007FEF0E: `ResizeList(0)` on the save's morph field (0x4236) leaves it without a byte,
    /// so the head the save held is no longer the hero's to save.
    #[test]
    fn clear_player_char_morph_empties_the_saves_morph_field() {
        let _held = hold_made_head();
        embed_morph(b"saved".to_vec());
        assert_eq!(hero_morph_bytes(), b"saved".to_vec());
        clear_player_char_morph();
        assert!(hero_morph_bytes().is_empty());
    }

    /// The emptied field answers `HasSavedPlayerMorph` (0x007FEF20, `GetListCount` then `SETNZ` at 0x007FEF69) false,
    /// so the creation screen makes the paper creature again (`RebuildPaperCreature` 0x007356F0).
    #[test]
    fn clear_player_char_morph_leaves_no_saved_head() {
        use paragon_core::game_modes::chargen::gui_char_gen::{has_saved_player_morph, rebuild_paper_creature};
        let _held = hold_made_head();
        embed_morph(b"saved".to_vec());
        assert!(has_saved_player_morph(Some(hero_morph_bytes().as_slice())));
        clear_player_char_morph();
        assert!(!has_saved_player_morph(Some(hero_morph_bytes().as_slice())));
        assert!(rebuild_paper_creature(true, true, || has_saved_player_morph(Some(
            hero_morph_bytes().as_slice()
        ))));
    }

    /// 0x007FEEEC, 0x007FEF06: with nothing saved there is nothing to resize, and the field stays empty.
    #[test]
    fn clear_player_char_morph_on_an_empty_field_leaves_it_empty() {
        let _held = hold_made_head();
        embed_morph(Vec::new());
        clear_player_char_morph();
        assert!(hero_morph_bytes().is_empty());
    }

    #[test]
    fn full_face_eyes_named() {
        assert_eq!(Resolved::full_face_eyes("cn_eye_glka").as_deref(), Some("cn_eye_glk2a"));
    }
}
