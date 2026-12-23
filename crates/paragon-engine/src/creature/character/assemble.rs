use std::borrow::Cow;

use paragon_assets::{Index, Look, LookItem, Morph, Resolved};
use paragon_core::animation::character::{
    apply_heraldry, build_appearance_model_takes_head, get_model_kind, load_slot_tints,
};
use paragon_core::rendering::model_node::{LodUndrawn, model_file_for_level};
use paragon_core::tables::{apr_base, bitm_base};
use paragon_data::tables::Tables;
use paragon_formats::character::{
    INVENTORY_CHEST, INVENTORY_MAIN, INVENTORY_OFFHAND, WEAPON_PUSH_TOLERANCE, weapon_offset,
};

use super::morph::{EMBEDDED_MORPH_NAME, HeroMorphs};
use super::{CharacterParts, WeaponPart};
use crate::scripting::install_data::InstallData;

/// A model's file name for a resolved name: with the level of detail's "_0" where that file is
/// there, else as it is.
fn model_file(install: &Index, name: &str) -> Option<String> {
    if name.is_empty() {
        return None;
    }
    let mut file = format!("{name}_0.mmh");
    if install.has(&file) {
        file.truncate(name.len() + 2);
        return Some(file);
    }
    file.truncate(name.len());
    file.push_str(".mmh");
    if !install.has(&file) {
        return None;
    }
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

/// `CCItem::LoadModel` (`0x007539B0`): resolves an item's model from its variation `name`, falling back to
/// `bitm_base.DefaultModel` (`0xE7779C8C`) when `name` is empty or does not resolve in `install`.
pub(super) fn resolve_item_model(
    install: &Index,
    data: &dyn paragon_core::world::game::Data,
    name: &str,
    base_item: Option<i32>,
) -> Option<String> {
    if let Some(found) = model_file(install, name) {
        return Some(found);
    }
    if !name.is_empty() {
        bevy::log::info!("no model {name}");
    }
    let base_item = base_item.filter(|&id| id > 0)?;
    let fallback = bitm_base::default_model(data, base_item);
    if fallback.is_empty() {
        return None;
    }
    let fallback = fallback.to_ascii_lowercase();
    model_file(install, &fallback)
}

/// Appearance slot 3 is the main hand (`hand_bases[0]`), slot 4 is the off hand (`hand_bases[1]`, or the main-hand
/// launcher's `bitm_base.Ammo` when a quiver occupies slot 4 with no off-hand item).
fn weapon_base_item(
    data: &dyn paragon_core::world::game::Data,
    hand_bases: [Option<i32>; 2],
    slot: i32,
) -> Option<i32> {
    match slot {
        3 => hand_bases[0],
        4 => hand_bases[1].or_else(|| {
            hand_bases[0]
                .map(|main| bitm_base::ammo(data, main))
                .filter(|&ammo| ammo > 0)
        }),
        _ => None,
    }
}

/// A numeric cell of a merged table as `f32`, none where missing or non-numeric.
fn number_cell(install: &Index, table: i32, row: i32, column: &str) -> Option<f32> {
    install
        .worksheet_cell(table, row, column)
        .ok()?
        .number()
        .map(|n| n as f32)
}

/// `weaponparts.gda` (m2da_base 91): attachment bone name and offset flag for `bitm_base`'s `Wear*`/`Wield*` column.
fn weapon_attach_node(install: &Index, base_item: i32, column: &str) -> (String, bool) {
    const WEAPON_PARTS: i32 = 91;
    let id = number_cell(install, bitm_base::ID, base_item, column).map_or(0, |n| n as i32);
    let node = text_cell(install, WEAPON_PARTS, id, "AttachNode")
        .unwrap_or_default()
        .to_ascii_lowercase();
    let uses_offset = number_cell(install, WEAPON_PARTS, id, "WeaponOffset").is_some_and(|v| v != 0.0);
    (node, uses_offset)
}

/// Builds a [`WeaponPart`] from `bitm_base.DefaultModel` (`CCItem::LoadModel` `0x007539B0`) when an equipped hand
/// item had no variation model name in its variation worksheet.
fn fallback_weapon_part(
    install: &Index,
    data: &dyn paragon_core::world::game::Data,
    appearance: i32,
    gender: i32,
    chest_base: Option<i32>,
    slot: i32,
    base_item: i32,
    item: Option<&LookItem>,
) -> Option<WeaponPart> {
    let model = resolve_item_model(install, data, "", Some(base_item))?;
    let right = slot == 3;
    let (sheathed, sheathed_offset) = weapon_attach_node(install, base_item, if right { "WearR" } else { "WearL" });
    let (drawn, drawn_offset) = weapon_attach_node(install, base_item, if right { "WieldR" } else { "WieldL" });
    let mut push = weapon_offset(
        Some(sheathed_offset || drawn_offset),
        gender,
        number_cell(install, apr_base::ID, appearance, "WeaponOffset"),
        chest_base.and_then(|chest| number_cell(install, bitm_base::ID, chest, "WeaponOffset")),
        number_cell(install, bitm_base::ID, base_item, "WeaponOffset"),
    );
    if push.abs() <= WEAPON_PUSH_TOLERANCE {
        push = 0.0;
    }
    let material = item.map_or(0, |i| i.material);
    let heraldry = item.map_or(0, |i| i.heraldry.max(0));
    Some(WeaponPart {
        model,
        sheathed,
        drawn,
        sheathed_offset: if sheathed_offset { push } else { 0.0 },
        drawn_offset: if drawn_offset { push } else { 0.0 },
        slot,
        tint: load_slot_tints(material, 0, |table, row| text_cell(install, table, row, "TintFile")),
        heraldry: apply_heraldry(heraldry as u8, |table, row| {
            text_cell(install, table, row, "HeraldryFile")
        }),
        item: item.map_or_else(String::new, |i| i.template.to_ascii_lowercase()),
    })
}

/// The models a creature's template is drawn with.
pub fn assemble(install: &Index, utc: &str) -> Result<CharacterParts, String> {
    let file = paragon_core::world::area::creature_file(utc);
    let bytes = install.read(&file).map_err(|e| {
        let message = format!("{file}: {e}");
        if e.is_read_error() {
            bevy::log::error!("{message}");
        }
        message
    })?;
    let resolved = Resolved::resolve(install, &bytes).map_err(|e| resolution_error(format!("{file}: {e}")))?;
    Ok(parts_of(install, resolved, None, None))
}

/// Whether a creature's template is in the install, for a caller that assembles it if so. A template that is there
/// but could not be read (core's `ReadError`) is not absent: it is logged as an error and counts as present, so the
/// assembly that follows fails with it rather than the creature being drawn without its look.
pub fn has_template(install: &Index, utc: &str) -> bool {
    let file = paragon_core::world::area::creature_file(utc);
    match install.read(&file) {
        Ok(_) => true,
        Err(e) if e.is_read_error() => {
            bevy::log::error!("{file}: {e}");
            true
        }
        Err(_) => false,
    }
}

fn resolution_error(message: String) -> String {
    bevy::log::error!("{message}");
    message
}

/// The models a creature is drawn with from its template's fields as the scripts left them (the hero after character
/// creation). The appearance's slots are set from the worn items (`SetSlotFromItem`, as `OnItemEquipped` calls it,
/// 0x006C1801) and cleared as an item leaves (`ClearInventorySlot`, as `ClearUnmaskedSlots` calls it, 0x007CD1D7).
pub fn assemble_look(install: &Index, look: &Look, morphs: &HeroMorphs) -> Result<CharacterParts, String> {
    let resolved = Resolved::resolve_look(install, look)
        .map_err(|e| resolution_error(format!("appearance {}: {e}", look.appearance)))?;
    Ok(parts_of(
        install,
        resolved,
        Some(&look.equipment),
        look.player_form.then_some(morphs),
    ))
}

/// Resolves only the weapon/shield parts for `look` (for in-place weapon swaps on a live figure, without resolving
/// body parts or touching head morphs).
pub fn assemble_weapons(install: &Index, look: &Look) -> Result<Vec<WeaponPart>, String> {
    let mut resolved = Resolved::resolve_look(install, look)
        .map_err(|e| resolution_error(format!("appearance {}: {e}", look.appearance)))?;
    let data = InstallData::new(install, None);
    Ok(resolve_weapons(install, &data, &mut resolved, Some(&look.equipment)))
}

/// The tint file an item's material or tint override names, from the merged tables an add-in's rows are in.
fn slot_tint(install: &Index, material: i32, tint_override: i32) -> Option<String> {
    load_slot_tints(material, tint_override, |table, row| {
        text_cell(install, table, row, "TintFile")
    })
}

fn resolve_weapons(
    install: &Index,
    data: &InstallData<'_>,
    resolved: &mut Resolved,
    equipment: Option<&[LookItem]>,
) -> Vec<WeaponPart> {
    let mut weapons = Vec::with_capacity(resolved.weapons.len());
    let mut weapon_slots_seen = [false; 2];
    for mut weapon in std::mem::take(&mut resolved.weapons) {
        if weapon.slot == 3 {
            weapon_slots_seen[0] = true;
        } else if weapon.slot == 4 {
            weapon_slots_seen[1] = true;
        }
        let base_item = weapon_base_item(data, resolved.hand_bases, weapon.slot);
        if let Some(found) = resolve_item_model(install, data, &weapon.model, base_item) {
            weapon.sheathed.make_ascii_lowercase();
            weapon.drawn.make_ascii_lowercase();
            weapons.push(WeaponPart {
                model: found,
                sheathed: weapon.sheathed,
                drawn: weapon.drawn,
                sheathed_offset: weapon.sheathed_offset,
                drawn_offset: weapon.drawn_offset,
                slot: weapon.slot,
                tint: slot_tint(install, weapon.material, weapon.tint_override),
                // The slot's heraldry byte: the item's low byte (`SetSlotFromItem` 0x00748DA0).
                heraldry: apply_heraldry(weapon.heraldry as u8, |table, row| {
                    text_cell(install, table, row, "HeraldryFile")
                }),
                item: weapon.template,
            });
        }
    }
    let chest_base = equipment
        .and_then(|items| items.iter().find(|i| i.slot == INVENTORY_CHEST))
        .map(|i| i.base_item)
        .filter(|&id| id > 0);
    for (idx, (slot, inv_slot)) in [(3, INVENTORY_MAIN), (4, INVENTORY_OFFHAND)].into_iter().enumerate() {
        if weapon_slots_seen[idx] {
            continue;
        }
        let Some(base_item) = resolved.hand_bases[idx] else {
            continue;
        };
        let item = equipment.and_then(|items| items.iter().find(|i| i.slot == inv_slot));
        if let Some(fallback) = fallback_weapon_part(
            install,
            data,
            resolved.appearance,
            resolved.gender,
            chest_base,
            slot,
            base_item,
            item,
        ) {
            weapons.push(fallback);
        }
    }
    weapons
}

/// A text cell of a merged table, none where it is empty.
fn text_cell(install: &Index, table: i32, row: i32, column: &str) -> Option<String> {
    install
        .worksheet_cell(table, row, column)
        .ok()
        .and_then(|c| c.text().map(str::to_owned))
        .filter(|t| !t.is_empty())
}

/// `BuildAppearanceModel` (0x006C0DE0): the models a resolved creature is drawn with, built as the exe's switch on the
/// model kind builds them: a body of parts or one model, the neck, the weapons, and a head of parts for kinds h and p
/// alone (core's `build_appearance_model_takes_head`), its morph the saved one where the hero is in its own appearance
/// (core's `build_appearance_model_takes_player_morph`, read where the look is made, look.rs).
fn parts_of(
    install: &Index,
    mut resolved: Resolved,
    equipment: Option<&[LookItem]>,
    morphs: Option<&HeroMorphs>,
) -> CharacterParts {
    let data = InstallData::new(install, None);
    let mut parts = CharacterParts {
        appearance: Some(resolved.appearance),
        gender: resolved.gender,
        head_tints: std::mem::take(&mut resolved.tints),
        hand_bases: resolved.hand_bases,
        ..CharacterParts::default()
    };
    let model = |name: &str| {
        let found = model_file(install, name);
        if found.is_none() && !name.is_empty() {
            bevy::log::info!("no model {name}");
        }
        found
    };
    if resolved.parts {
        // Resolve each body part and the helmet once: collect both its model and its slot's item tint
        // (body slots 0..2 in order, helmet slot 5; BodyModels 0x0074B8D0; DAOLib #214 / issue #102).
        for (i, name) in resolved.body.iter().enumerate() {
            let Some(found) = model(name) else {
                continue;
            };
            if let Some(Some((material, tint_override))) = resolved.body_items.get(i)
                && let Some(tint) = slot_tint(install, *material, *tint_override)
            {
                parts.tints.push((found.clone(), tint, Some(i)));
            }
            if i == 0 {
                parts.skeleton = Some(found);
            } else {
                parts.pieces.push(found);
            }
        }
        if let Some(found) = model(&resolved.helmet) {
            if let Some((material, tint_override)) = resolved.helmet_item
                && let Some(tint) = slot_tint(install, material, tint_override)
            {
                parts.tints.push((found.clone(), tint, Some(5)));
            }
            parts.pieces.push(found);
        }
    } else {
        // One model, its head morph's parts over it where it has one and is a hybrid (h; the classroom's children); not
        // a head preset, the hero's, which is a humanoid's (the hero in a bear's shape). Its body tint (BodyTint's row
        // of body_tints) is its `mesh1` node's, given by the head's setup (core's `setup_head_parts`, 0x006BFCD0; the
        // giant spiders of the storage caves are tinted yellow-green by T3_GSP_B01 where their texture alone is brown):
        // no item's block is its (the list handed to ApplyMaterialOverrides is empty).
        parts.skeleton = model(&resolved.model);
    }
    // The neck, under the head, for both kinds: a body of parts (P) and a whole body with a head of parts (H, the
    // darkspawn: DAOLib #216, 0x006C0DE0); a creature of one model has none.
    if let Some(found) = model(&resolved.neck) {
        parts.pieces.push(found);
    }
    parts.weapons = resolve_weapons(install, &data, &mut resolved, equipment);
    if parts.skeleton.is_none() && resolved.parts {
        bevy::log::info!("no chest part");
    }
    // A head of parts for a hybrid (h) and a humanoid of parts (p) alone; a creature of one model (s, w) is that model
    // and nothing over it (core's `build_appearance_model_takes_head`, 0x006C0DE0).
    let kind = get_model_kind(&data, resolved.appearance);
    if !build_appearance_model_takes_head(kind) {
        return parts;
    }
    // The head morph: always for a body of parts; for a creature of one model, as before, unless the morph named is a
    // .mop (see the one-model branch above).
    if resolved.parts || !is_head_preset(&resolved.head_morph) {
        head_morph(install, &resolved, morphs, &mut parts);
    }
    // A creature without a head morph: its head's parts from its template (core's Head, from
    // the PartList), each the helmet leaves: face, eyes, hair, beard.
    if parts.head.is_none() {
        if resolved.full_face {
            parts.hidden_face = resolved.head_models.first().and_then(|face| model(face));
        }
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
    parts
}

/// The morph resource a HeadMorph names: the name as it is where it holds ".mor" anywhere (in any case), else the name
/// with ".mor" after it. The engine's morph load (0x0057A260, ID 8943, reached from the head's morph getter 0x0074A7C0
/// through 0x00555820) lowercases a copy of the name (0x004C3970), looks for ".mor" in it (std::wstring::find,
/// 0x004C0F70) and appends the global ".mor" (0x00C31D8C, built at 0x00ACF9E0) where it is not found. Some 680 of the
/// campaign's templates name their morph bare (camp_bodahn's `dm_camp_bodahn`, camp_sandal's `dm_camp_sandal`).
pub(super) fn morph_file(name: &str) -> Cow<'_, str> {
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
fn head_morph(install: &Index, resolved: &Resolved, morphs: Option<&HeroMorphs>, parts: &mut CharacterParts) {
    if !resolved.head_morph.is_empty() {
        // The head character creation made, by its name; a head preset (.mop, the hero's) is composed into its morph
        // (core's ComposeHead).
        let made = morphs.and_then(|m| m.made_head_morph(&resolved.head_morph));
        let preset = is_head_preset(&resolved.head_morph);
        let read = match made {
            Some(made) => Ok(made),
            None if preset => install
                .read(&resolved.head_morph)
                .and_then(|bytes| Morph::compose(install, &bytes)),
            None => {
                // BuildAppearanceModel (0x006C0DE0) checks the result of GetHeadMorph, not just
                // the name. A missing add-in or an editor-only name can leave a valid saved head.
                let saved = morphs.map(HeroMorphs::hero_morph_bytes).filter(|b| !b.is_empty());
                let named = || {
                    install
                        .read(&morph_file(&resolved.head_morph))
                        .and_then(|bytes| Morph::parse(&bytes))
                };
                match saved {
                    Some(bytes) if resolved.head_morph == EMBEDDED_MORPH_NAME => Morph::parse(bytes),
                    Some(bytes) => named().or_else(|_| Morph::parse(bytes)),
                    None => named(),
                }
            }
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
                        if slot == 0 {
                            parts.hidden_face = Some(std::mem::take(part));
                        }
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
