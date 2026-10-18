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
//! names where it is worn (WearR, WearL) and wielded (WieldR, WieldL) as a
//! number; wielded, 14 is Prop01 in the right hand, 15 Prop02 in the left and
//! 16 Prop03 on the left forearm (lib-agent: the clips animate exactly those);
//! worn, the number is taken for the prop of that number (a sword's 5 at the
//! hip, a shield's 8 on the back), lib-agent's guess, the exe's table unread.
//!
//! Not read yet: which slots hide which, what a body with no chest item wears,
//! the morph's own textures and parameters.

use daolib_sys::{Gff3, Index, Morph};

/// The kinds of armour, whose models take the race and gender prefix; any other model type is a
/// weapon's, prefixed `w_`.
const ARMOUR: [&str; 4] = ["arm", "glv", "boo", "hlm"];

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
    /// Weapons and shields: each model and the prop node it hangs from, sheathed.
    pub weapons: Vec<(String, String)>,
    /// The head's morph: its parts' models and vertices.
    pub head: Option<Morph>,
    /// What could not be resolved, for the log.
    pub notes: Vec<String>,
}

fn model_exists(install: &Index, name: &str) -> bool {
    install.read(&format!("{name}.mmh")).is_ok()
}

/// The prop node an item hangs from, sheathed: its base item's WearR, else WearL, taken for a prop
/// number (lib-agent's guess; the exe's table from the number to the node is not read).
fn worn_prop(install: &Index, base: i32) -> Option<String> {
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
        .map(|n| format!("prop{n:02}"))
}

/// One equipped item's model: (its name, whether it is armour, its base item).
fn item_model(install: &Index, prefix: &str, uti: &str) -> Result<(String, bool, i32), String> {
    let item = install
        .read(&format!("{uti}.uti"))
        .and_then(|b| Gff3::parse(&b))
        .map_err(|e| format!("{uti}.uti: {e}"))?;
    let base = item.int("BaseItem").ok_or_else(|| format!("{uti}: no BaseItem"))? as i32;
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
    let (kind, sub, var) = (text("ModelType"), text("ModelSubType"), text("ModelVariation"));
    let (Some(kind), Some(sub), Some(var)) = (kind, sub, var) else {
        return Err(format!("{uti}: worksheet {worksheet} row {variation} has no model"));
    };
    let armour = ARMOUR.contains(&kind.as_str());
    let name = if armour {
        format!("{prefix}_{kind}_{sub}{var}_0")
    } else {
        format!("w_{kind}_{sub}{var}_0")
    };
    if model_exists(install, &name) {
        Ok((name, armour, base))
    } else {
        Err(format!("{uti}: no model {name}"))
    }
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
    for i in 0..template.count("Equip_ItemList") {
        let Some(uti) = template.text(&format!("Equip_ItemList[{i}]/TemplateResRef")) else {
            continue;
        };
        match item_model(install, &prefix, &uti) {
            Ok((name, true, _)) if name.starts_with(&format!("{prefix}_arm_")) => parts.skeleton = Some(name),
            Ok((name, true, _)) => parts.pieces.push(name),
            Ok((name, false, base)) => match worn_prop(install, base) {
                Some(prop) => parts.weapons.push((name, prop)),
                None => parts
                    .notes
                    .push(format!("{name}: base item {base} names no worn place")),
            },
            Err(note) => parts.notes.push(note),
        }
    }
    if parts.skeleton.is_none() {
        parts.notes.push("no chest piece: the bare body is not read yet".into());
    }
    if let Some(morph) = template.text("Appearance Data/HeadMorph").filter(|m| !m.is_empty()) {
        match install.read(&morph).and_then(|b| Morph::parse(&b)) {
            Ok(m) => parts.head = Some(m),
            Err(e) => parts.notes.push(format!("{morph}: {e}")),
        }
    }
    Ok(parts)
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(parts.weapons.iter().any(|(w, _)| w == "w_lsw_ls03a_0"));
        assert!(parts.head.as_ref().is_some_and(|m| !m.parts.is_empty()));
    }
}
