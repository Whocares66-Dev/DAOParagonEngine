//! A character's models from its template, as lib-agent read the game's data
//! (2026-10-17, names checked against the archives; the exe's own building of
//! the names is not read yet). A stopgap here until core resolves a character's
//! parts itself (asked of lib-agent), as the walk grid was:
//!
//! - its appearance (`Appearance Data/Appearance_Type`) is a row of apr_base: a
//!   ModelType other than "P" is one model, its ModelName; "P" is assembled from
//!   parts, named with a prefix of the row's ModelRace and the template's gender
//!   (`hm`, `hf`, `em`, `df`, ...);
//! - each equipped item's template (.uti) has a BaseItem, whose row of bitm_base
//!   names a variation worksheet (an m2da table), whose row at the item's
//!   ModelVariation gives a type, subtype and variation: armour is
//!   `<prefix>_<type>_<subtype><variation>_0` (hm_arm_medd_0), a weapon
//!   `w_<type>_<subtype><variation>_0` (w_lsw_ls03a_0);
//! - the head is the template's HeadMorph: its parts are the head, hair, eyes
//!   and lashes models, and its mesh nodes' vertices are placed again.
//!
//! Weapons hang from the body's prop nodes: the base item's row of bitm_base
//! names where it is worn (WearR, WearL) and wielded (WieldR, WieldL) as a row
//! of weaponparts.gda, whose AttachNode is the node (lib-agent-2, from the
//! exe).
//!
//! Not read yet: which slots hide which, what a body with no chest item wears,
//! the morph's own textures and parameters.

use daolib_sys::{Gff3, Index, Morph};

/// Where an item goes, by its base item's EquippableSlots (bitm_base, a mask): 1 the main hand, 2
/// the off hand, 16 the chest, 32 the head, 64 the feet, 128 the hands; rings, amulets, belts and
/// ammunition draw nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Slot {
    Chest,
    Gloves,
    Boots,
    Helmet,
    Held,
}

impl Slot {
    fn of(mask: i32) -> Option<Self> {
        if mask & 16 != 0 {
            Some(Slot::Chest)
        } else if mask & 128 != 0 {
            Some(Slot::Gloves)
        } else if mask & 64 != 0 {
            Some(Slot::Boots)
        } else if mask & 32 != 0 {
            Some(Slot::Helmet)
        } else if mask & 3 != 0 {
            Some(Slot::Held)
        } else {
            None
        }
    }
}

/// What a character is drawn with.
#[derive(Debug, Default)]
pub struct CharacterParts {
    /// Its row of apr_base: its speeds and animation sets.
    pub appearance: Option<i32>,
    /// The model whose bones drive the rest: the chest piece for an assembled character, the whole
    /// model for a monster.
    pub skeleton: Option<String>,
    /// The other armour pieces, skinned to the skeleton's bones by name.
    pub pieces: Vec<String>,
    /// Weapons and shields, sheathed: each model, the node it hangs from, and its push along the
    /// creature's +y (0 but on the back's nodes).
    pub weapons: Vec<(String, String, f32)>,
    /// The head's morph: its parts' models and vertices.
    pub head: Option<Morph>,
    /// What could not be resolved, for the log.
    pub notes: Vec<String>,
}

fn model_exists(install: &Index, name: &str) -> bool {
    install.read(&format!("{name}.mmh")).is_ok()
}

/// The node an item hangs from, sheathed: its base item's WearR, else WearL (bitm_base), a row of
/// weaponparts.gda whose AttachNode names the body's node (lib-agent-2, from the exe, DAOLib
/// dev/CHARACTERS.md: 4 Prop05 at the hip, 11 Prop08 on the back, 14 to 16 the hands and
/// forearm). The exe takes WearR for the main hand's slot and WearL for the off hand's; the
/// template's list does not say the slot here, and a shield has only WearL. The back nodes'
/// WeaponOffset (a push along the creature's +y) is not applied yet.
fn worn_place(install: &Index, base: i32) -> Option<i32> {
    ["WearR", "WearL"]
        .iter()
        .filter_map(|column| {
            install
                .table_cell("bitm_base.gda", base, column)
                .ok()
                .and_then(|c| c.number())
        })
        .map(|n| n as i32)
        .find(|n| *n > 0)
}

fn attach_node(install: &Index, place: i32) -> Option<String> {
    install
        .table_cell("weaponparts.gda", place, "AttachNode")
        .ok()
        .and_then(|c| c.text().map(str::to_ascii_lowercase))
        .filter(|node| !node.is_empty())
}

fn number(install: &Index, table: &str, row: i32, column: &str) -> Option<f32> {
    install
        .table_cell(table, row, column)
        .ok()
        .and_then(|c| c.number())
        .map(|n| n as f32)
}

/// How far a sheathed item on the back is pushed along the creature's +y (lib-agent-2, the exe at
/// 0x00a66b70): only where its weaponparts row's WeaponOffset is 1, the appearance's WeaponOffset
/// (a fifth of it for a woman) and the chest item's base item's (0.02 where there is none) and the
/// item's own base item's.
fn push(install: &Index, place: i32, appearance: i32, female: bool, chest: Option<i32>, base: i32) -> f32 {
    if number(install, "weaponparts.gda", place, "WeaponOffset") != Some(1.0) {
        return 0.0;
    }
    let body =
        number(install, "apr_base.gda", appearance, "WeaponOffset").unwrap_or(0.0) * if female { 0.2 } else { 1.0 };
    let chest = chest
        .and_then(|c| number(install, "bitm_base.gda", c, "WeaponOffset"))
        .unwrap_or(0.02);
    body + chest + number(install, "bitm_base.gda", base, "WeaponOffset").unwrap_or(0.0)
}

/// One equipped item's model.
struct ItemModel {
    name: String,
    slot: Slot,
    base: i32,
    /// A helmet's worksheet row's FullFace: no face, hair, beard or lashes under it.
    full_face: bool,
}

fn item_model(install: &Index, prefix: &str, uti: &str) -> Result<ItemModel, String> {
    let item = install
        .read(&format!("{uti}.uti"))
        .and_then(|b| Gff3::parse(&b))
        .map_err(|e| format!("{uti}.uti: {e}"))?;
    let base = item.int("BaseItem").ok_or_else(|| format!("{uti}: no BaseItem"))? as i32;
    let slot = number(install, "bitm_base.gda", base, "EquippableSlots")
        .and_then(|mask| Slot::of(mask as i32))
        .ok_or_else(|| format!("{uti}: base item {base} draws nothing"))?;
    let variation = item.int("ModelVariation").unwrap_or(0) as i32;
    let worksheet = install
        .table_cell("bitm_base.gda", base, "Variation_Worksheet")
        .ok()
        .and_then(|c| c.number())
        .ok_or_else(|| format!("{uti}: base item {base} names no variation worksheet"))? as i32;
    let text = |column: &str| {
        install
            .worksheet_cell(worksheet, variation, column)
            .ok()
            .and_then(|c| c.text().map(str::to_ascii_lowercase))
    };
    // A part's name (the exe at 0x00749200): its type, then "_" and its subtype if it has one,
    // then its variation; a worksheet row with no type is an empty slot.
    let kind = text("ModelType").filter(|k| !k.is_empty());
    let Some(kind) = kind else {
        return Err(format!("{uti}: worksheet {worksheet} row {variation} has no model"));
    };
    let sub = text("ModelSubType")
        .filter(|s| !s.is_empty())
        .map(|s| format!("_{s}"))
        .unwrap_or_default();
    let var = text("ModelVariation").unwrap_or_default();
    let full_face = install
        .worksheet_cell(worksheet, variation, "FullFace")
        .ok()
        .and_then(|c| c.number())
        == Some(1.0);
    let name = if slot == Slot::Held {
        format!("w_{kind}{sub}{var}_0")
    } else {
        format!("{prefix}_{kind}{sub}{var}_0")
    };
    if model_exists(install, &name) {
        Ok(ItemModel {
            name,
            slot,
            base,
            full_face,
        })
    } else {
        Err(format!("{uti}: no model {name}"))
    }
}

/// A bare slot's model: naked_variation.gda's row (0 the chest, 1 the gloves, 2 the boots), named
/// as armour is.
fn naked(install: &Index, prefix: &str, row: i32) -> Option<String> {
    let text = |column: &str| {
        install
            .table_cell("naked_variation.gda", row, column)
            .ok()
            .and_then(|c| c.text().map(str::to_ascii_lowercase))
    };
    let name = format!(
        "{prefix}_{}_{}{}_0",
        text("ModelType")?,
        text("ModelSubType")?,
        text("ModelVariation")?
    );
    model_exists(install, &name).then_some(name)
}

/// The eyes' model under a helmet that covers the face: "2" before the variation's last letter
/// (cn_eye_glka is cn_eye_glk2a), the model's "_0" kept.
fn covered_eyes(eyes: &str) -> String {
    let (stem, tail) = eyes
        .rsplit_once('_')
        .filter(|(_, tail)| !tail.is_empty() && tail.bytes().all(|b| b.is_ascii_digit()))
        .unwrap_or((eyes, ""));
    let split = stem.len().saturating_sub(1);
    let suffix = if tail.is_empty() {
        String::new()
    } else {
        format!("_{tail}")
    };
    format!("{}2{}{suffix}", &stem[..split], &stem[split..])
}

/// The models a creature's template (`.utc`, no extension) is drawn with.
pub fn assemble(install: &Index, utc: &str) -> Result<CharacterParts, String> {
    let template = install
        .read(&format!("{utc}.utc"))
        .and_then(|b| Gff3::parse(&b))
        .map_err(|e| format!("{utc}.utc: {e}"))?;
    let appearance = template
        .int("Appearance Data/Appearance_Type")
        .ok_or("no Appearance_Type")? as i32;
    let row_text = |column: &str| {
        install
            .table_cell("apr_base.gda", appearance, column)
            .ok()
            .and_then(|c| c.text().map(str::to_ascii_lowercase))
    };
    let mut parts = CharacterParts {
        appearance: Some(appearance),
        ..CharacterParts::default()
    };
    if row_text("ModelType").as_deref() != Some("p") {
        parts.skeleton = row_text("ModelName");
        return Ok(parts);
    }
    let race = row_text("ModelRace").unwrap_or_else(|| "h".into());
    let gender = if template.int("Appearance Data/Gender") == Some(2) {
        "f"
    } else {
        "m"
    };
    let prefix = format!("{race}{gender}");
    let mut held: Vec<(String, i32)> = Vec::new();
    let mut pieces: Vec<(Slot, String)> = Vec::new();
    let mut chest = None;
    // A helmet, and whether it covers the face.
    let mut helmet: Option<bool> = None;
    for i in 0..template.count("Equip_ItemList") {
        let Some(uti) = template.text(&format!("Equip_ItemList[{i}]/TemplateResRef")) else {
            continue;
        };
        match item_model(install, &prefix, &uti) {
            Ok(item) => match item.slot {
                Slot::Chest => {
                    parts.skeleton = Some(item.name);
                    chest = Some(item.base);
                }
                Slot::Helmet => {
                    helmet = Some(item.full_face);
                    pieces.push((item.slot, item.name));
                }
                Slot::Gloves | Slot::Boots => pieces.push((item.slot, item.name)),
                Slot::Held => held.push((item.name, item.base)),
            },
            Err(note) => parts.notes.push(note),
        }
    }
    // What the chest leaves to the other slots (lib-agent-2, the exe's base items by number):
    // clothing (38) is drawn alone, the massive armour without boots (22) with its gloves.
    let (gloves, boots) = match chest {
        Some(38) => (false, false),
        Some(22) => (true, false),
        _ => (true, true),
    };
    pieces.retain(|(slot, _)| match slot {
        Slot::Gloves => gloves,
        Slot::Boots => boots,
        _ => true,
    });
    // An empty chest, gloves or boots slot is drawn bare: naked_variation.gda's row 0, 1 or 2.
    if parts.skeleton.is_none() {
        parts.skeleton = naked(install, &prefix, 0);
    }
    for (row, slot, drawn) in [(1, Slot::Gloves, gloves), (2, Slot::Boots, boots)] {
        if drawn
            && !pieces.iter().any(|(s, _)| *s == slot)
            && let Some(bare) = naked(install, &prefix, row)
        {
            pieces.push((slot, bare));
        }
    }
    parts.pieces = pieces.into_iter().map(|(_, name)| name).collect();
    for (name, base) in held {
        match worn_place(install, base).and_then(|place| attach_node(install, place).map(|node| (place, node))) {
            Some((place, node)) => {
                let push = push(install, place, appearance, gender == "f", chest, base);
                parts.weapons.push((name, node, push));
            }
            None => parts
                .notes
                .push(format!("{name}: base item {base} names no worn place")),
        }
    }
    if parts.skeleton.is_none() {
        parts
            .notes
            .push(format!("no chest piece, and no bare body for {prefix}"));
    }
    if let Some(morph) = template.text("Appearance Data/HeadMorph").filter(|m| !m.is_empty()) {
        match install.read(&morph).and_then(|b| Morph::parse(&b)) {
            Ok(mut m) => {
                // Under a helmet (lib-agent-2): any hides the hair; one that covers the face
                // leaves the eyes alone, from the model with "2" before its name's last letter.
                match helmet {
                    Some(true) => {
                        m.parts = m
                            .parts
                            .iter()
                            .filter(|p| p.to_ascii_lowercase().contains("_uem_"))
                            .map(|p| covered_eyes(p))
                            .filter(|p| model_exists(install, p))
                            .collect();
                    }
                    Some(false) => m.parts.retain(|p| !p.to_ascii_lowercase().contains("_har_")),
                    None => {}
                }
                parts.head = Some(m);
            }
            Err(e) => parts.notes.push(format!("{morph}: {e}")),
        }
    }
    Ok(parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covered_eyes_named() {
        assert_eq!(covered_eyes("cn_eye_glka"), "cn_eye_glk2a");
        assert_eq!(covered_eyes("hm_uem_basa_0"), "hm_uem_bas2a_0");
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
        // lib-agent's reading: the chest is hm_arm_medd_0, the sword w_lsw_ls03a_0.
        assert_eq!(parts.skeleton.as_deref(), Some("hm_arm_medd_0"));
        assert!(parts.weapons.iter().any(|(w, _, _)| w == "w_lsw_ls03a_0"));
        assert!(parts.head.as_ref().is_some_and(|m| !m.parts.is_empty()));
    }
}
