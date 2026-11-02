//! A character's models from its template, by core's resolver (DAOLib #161, lib-agent:
//! `character::Resolve`, through the shim's `daolib_sys::Resolved`): the appearance's row of
//! apr_base, each equipped item's model through bitm_base's variation worksheets by its inventory
//! slot, the bare body where a slot is empty (naked_variation), what the chest leaves to the other
//! slots, the helmet and what it hides of the head, the neck, and the weapons with the nodes they
//! hang from and the back's push (DAOLib dev/CHARACTERS.md). This was Paragon's own stopgap reading
//! of the same until core read it. The head's own models are its morph's (the template's
//! HeadMorph), filtered here by what the helmet leaves.

use daolib_sys::{CreatureInt, CreatureText, Index, Look, Morph, Resolved};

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
    /// The items' own tints by model: their material's row of materialtypes.gda (lib-agent-2,
    /// from the exe: the item's MaterialType, read from the .uti's Material), its TintFile, or
    /// the item's tint override's (tint_override.gda) where it has one.
    pub tints: Vec<(String, String)>,
    /// What could not be resolved, for the log.
    pub notes: Vec<String>,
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

/// The model file a part is drawn with at a level of detail (0 to 3), from the file it is drawn with at 0 (as
/// [`model_file`] found it): the engine's 0x00A67BE0 (read 2026-10-23), which tries `<name>_<k>.mmh` for each k of
/// the level's fallback order (g_modelLodOrder, 0x00B03B98: 0 1 2 3; 1 0 2 3; 2 1 0 3; 3 2 1 0) and takes the first
/// there, else `<name>.mmh`, else `<name>_0.mmh`. A part with no file of its own at that level (a sword's
/// `w_lsw_ls03a` has `_0` alone) is drawn with the one it has.
pub fn lod_file(install: &Index, at_lod0: &str, lod: usize) -> String {
    const ORDER: [[usize; 4]; 4] = [[0, 1, 2, 3], [1, 0, 2, 3], [2, 1, 0, 3], [3, 2, 1, 0]];
    let name = at_lod0.strip_suffix("_0").unwrap_or(at_lod0);
    ORDER[lod.min(3)]
        .iter()
        .map(|k| format!("{name}_{k}"))
        .find(|file| install.has(&format!("{file}.mmh")))
        .unwrap_or_else(|| at_lod0.to_owned())
}

/// The models a creature's template (`.utc`, no extension) is drawn with.
pub fn assemble(install: &Index, utc: &str) -> Result<CharacterParts, String> {
    let bytes = install
        .read(&format!("{utc}.utc"))
        .map_err(|e| format!("{utc}.utc: {e}"))?;
    let resolved = Resolved::resolve(install, &bytes).map_err(|e| format!("{utc}: {e}"))?;
    Ok(parts_of(install, &resolved))
}

/// The models a creature is drawn with from its template's fields as the scripts left them (the
/// hero after character creation).
pub fn assemble_look(install: &Index, look: &Look) -> Result<CharacterParts, String> {
    let resolved = Resolved::resolve_look(install, look).map_err(|e| format!("{look:?}: {e}"))?;
    Ok(parts_of(install, &resolved))
}

/// The state of a creature a cut's actor has bound: that actor's CutsceneActorInventory (DAOLib dev/CUTSCENES.md, "The
/// actors: binding and the end"), the slots it keeps on. A
/// conversation's line cut takes off what its actor does not keep, most often the helmet alone (55, 0x37), for the rest of
/// the conversation: Actor::Bind (ClearUnmaskedSlots' call at 0x007E3C29) gives the creature the appearance it was bound in (+0x7B8, which
/// the bind's SnapshotAppearance 0x0069F3A0 copied) less those slots, each cut's actor from that same appearance, and it stays when a cut ends;
/// the release (ReleaseLookAt 0x007F2800, in the conversation's end or a script's cut's) builds it from what it has equipped
/// (RebuildAppearanceFromEquipment 0x006C1BF0). None for a creature not bound, which wears everything.
pub const CUT_WORN: &str = "cut_worn";

/// Whether a cut's actor's inventory byte keeps an inventory slot on (Actor::ClearUnmaskedSlots 0x007CD1C0): bit 1 MAIN, 2
/// OFFHAND and RANGEDAMMO, 4 CHEST, 8 HEAD, 0x10 BOOTS, 0x20 GLOVES (CAppearance::SlotOfInventorySlot 0x007480D0 has the
/// numbers); any other slot, the cloak's, stays.
pub fn cut_keeps(inventory: i32, slot: i32) -> bool {
    let bit = match slot {
        0 => 0x01,
        1 | 2 => 0x02,
        4 => 0x04,
        5 => 0x08,
        6 => 0x10,
        7 => 0x20,
        _ => return true,
    };
    inventory & bit != 0
}

/// What a creature wears of `equipment` as the cut that bound it has it (`CUT_WORN`).
pub fn worn_in_cut(o: &paragon_script::Object, equipment: &mut Vec<(i32, String)>) {
    if let Some(inventory) = o.state.get(CUT_WORN) {
        equipment.retain(|(slot, _)| cut_keeps(*inventory, *slot));
    }
}

/// The hero's looks as the script world has them: its appearance (the race's, Chargen_SelectRace)
/// and gender, its head (the one character creation's sliders made, else a loaded save's, else its
/// race and gender's first preset in chargenmorphcfg.xml, `<race><gender>_cps_p01.mop`, composed;
/// DAOLib dev/CHARGEN.md), and what it has equipped (each slot's item's template); none before a
/// race is chosen.
pub fn hero_look(world: &paragon_script::World) -> Option<Look> {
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
            let mut equipment = hero
                .equipped
                .iter()
                .filter_map(|(slot, item)| world.get(*item).map(|i| (*slot, i.resref.clone())))
                .collect();
            worn_in_cut(hero, &mut equipment);
            equipment
        },
    })
}

/// A creature template's looks as core reads them (character::TemplateOf: its `Appearance Data`, the head's
/// rows by the part list's struct ids), with `equipment` in place of its own: a party member drawn in what the
/// script world has it wearing (a saved game's, issue #20), not what its template starts it in.
pub fn template_look(install: &Index, utc: &str, equipment: Vec<(i32, String)>) -> Option<Look> {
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
            // What it wears now where the install can read the item (an add-in's items are enciphered), else
            // what its template starts it in, slot by slot.
            let mut worn: std::collections::BTreeMap<i32, String> = file
                .equipped()
                .into_iter()
                .filter_map(|e| Some((e.id as i32, e.template?)))
                .collect();
            for (slot, item) in equipment {
                if install.read(&format!("{item}.uti")).is_ok() {
                    worn.insert(slot, item);
                }
            }
            worn.into_iter().collect()
        },
    })
}

/// The first head preset of a race (1 dwarf, 2 elf, 3 human) and gender (1 male, 2 female); empty
/// for another.
fn hero_preset(race: Option<i32>, gender: Option<i32>) -> String {
    let race = match race {
        Some(1) => 'd',
        Some(2) => 'e',
        Some(3) => 'h',
        _ => return String::new(),
    };
    let gender = if gender == Some(2) { 'f' } else { 'm' };
    format!("{race}{gender}_cps_p01.mop")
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
            parts.tints.push((model.clone(), resolved.tints[5].clone()));
        }
    }
    // The tint file an item's material or tint override names.
    let tint_of = |material: i32, tint_override: i32| -> Option<String> {
        let file = |table: &str, row: i32| {
            install
                .table_cell(table, row, "TintFile")
                .ok()
                .and_then(|c| c.text().map(str::to_owned))
                .filter(|t| !t.is_empty())
        };
        (tint_override > 0)
            .then(|| file("tint_override.gda", tint_override))
            .flatten()
            .or_else(|| (material > 0).then(|| file("materialtypes.gda", material)).flatten())
    };
    // The helmet takes its item's tint as a body part does (DAOLib #214; issue #102: a templar sentinel's helmet
    // drew white without it).
    let helmet = (!resolved.helmet.is_empty()).then_some((&resolved.helmet, &resolved.helmet_item));
    for (name, item) in resolved
        .body
        .iter()
        .zip(&resolved.body_items)
        .chain(helmet)
        .filter(|_| resolved.parts)
    {
        if let Some((material, tint_override)) = item
            && let (Some(found), Some(tint)) = (model_file(install, name), tint_of(*material, *tint_override))
        {
            parts.tints.push((found, tint));
        }
    }
    for weapon in &resolved.weapons {
        if let (Some(found), Some(tint)) = (
            model_file(install, &weapon.model),
            tint_of(weapon.material, weapon.tint_override),
        ) {
            parts.tints.push((found, tint));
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
        for (name, keep) in resolved.head_models.iter().zip(kept) {
            if keep && let Some(found) = model(name, &mut parts) {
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

/// The hero's head morph a loaded save carries (savegame.rs), under the name `hero_look` gives it.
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
/// the hero (0x00803000), which a save keeps.
static MADE_HEAD: std::sync::Mutex<Option<(String, Morph, Vec<u8>)>> = std::sync::Mutex::new(None);

/// Keeps the head the sliders made and its morph file, under a new name; none lets it go (a new game, a loaded save).
pub fn make_head(head: Option<(Morph, Vec<u8>)>) {
    static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    if let Ok(mut m) = MADE_HEAD.lock() {
        *m = head.map(|(morph, file)| {
            let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            (format!("head_morph{n}"), morph, file)
        });
    }
}

fn made_head() -> Option<String> {
    MADE_HEAD.lock().ok()?.as_ref().map(|(n, _, _)| n.clone())
}

/// The hero's morph file, to be saved (SavegamePlayerMorph, 16950): the head character creation made, else the one the
/// loaded save held; empty where there is none.
pub fn hero_morph_bytes() -> Vec<u8> {
    if let Some(file) = MADE_HEAD
        .lock()
        .ok()
        .and_then(|m| m.as_ref().map(|(_, _, f)| f.clone()))
    {
        return file;
    }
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
        let made = MADE_HEAD.lock().ok().and_then(|m| {
            m.as_ref()
                .filter(|(n, _, _)| *n == resolved.head_morph)
                .map(|(_, m, _)| m.clone())
        });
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
                morph.parts = morph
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
                                .and_then(|eyes| model_file(install, &eyes));
                        }
                        let kept = match slot {
                            0 => resolved.face,
                            2 => resolved.hair,
                            3 => resolved.beard,
                            5 => resolved.lashes,
                            _ => true,
                        };
                        kept.then(|| part.clone())
                    })
                    .collect();
                parts.head = Some(morph);
            }
            Err(e) => parts.notes.push(format!("{}: {e}", resolved.head_morph)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The byte of the conversations' line cuts, 55 (0x37), takes the helmet alone off, and 255 nothing; a bit clear takes
    /// that slot off, and the cloak is no bit's (0x007CD1C0).
    #[test]
    fn a_cuts_inventory_byte_keeps_its_bits_slots_on() {
        for slot in [0, 1, 2, 4, 6, 7, 8] {
            assert!(cut_keeps(55, slot), "slot {slot}");
        }
        assert!(!cut_keeps(55, 5));
        assert!((0..10).all(|slot| cut_keeps(255, slot)));
        assert!(!cut_keeps(0xFD, 1) && !cut_keeps(0xFD, 2) && cut_keeps(0xFD, 0));
        assert!((0..10).all(|slot| cut_keeps(0, slot) == matches!(slot, 3 | 8 | 9)));
    }

    #[test]
    fn alistair() {
        let game = std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins");
        if !game.join("bin_ship").exists() {
            return;
        }
        let install = Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).expect("index");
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
        let game = std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins");
        if !game.join("bin_ship").exists() {
            return;
        }
        let install = Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).expect("index");
        let parts = assemble(&install, "camp_bodahn").expect("assembled");
        assert!(parts.head.as_ref().is_some_and(|m| !m.parts.is_empty()), "{parts:?}");
    }

    #[test]
    fn full_face_eyes_named() {
        assert_eq!(Resolved::full_face_eyes("cn_eye_glka").as_deref(), Some("cn_eye_glk2a"));
    }
}
