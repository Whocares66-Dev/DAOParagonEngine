//! What an item asks of a creature, as the tooltip's lines say it: `GetItemRequirements` (GuiFSCommand 0x00715440, read in
//! Ghidra; gui-18, gui-19). A movie's fscommand is answered at once and the host has no script world, so what only a script can
//! answer (`MeetsItemPropertyCondition`, 0x006ACF60) is asked ahead while a screen is up ([`conditions`]), once for each creature,
//! item and restriction (the exe asks again at each call; the answers are kept until the screens close).
//!
//! Inferred: that a creature's equippable slots (creature +0xCB0, not read, which `HasEquippableSlotMatch` 0x0069F110 tests) take
//! every item Paragon offers it, so no line says `CANNOT_EQUIP_ON_CREATURE` here.

use crate::conversation::dialogue::Talks;
use crate::scripting::{ScriptCache, ScriptWorld};
use crate::ui::gui::SharedTree;
use crate::ui::tree::{ItemView, Member, Tree};
use crate::world::level::Install;
use bevy::prelude::*;
use daolib_sys::Index;

/// `bitm_base`, the base items.
const BASE_ITEMS: i32 = 6;
/// `properties` (0x62), for a property's name.
const PROPERTIES: i32 = 98;
/// `itemprps` (0x6B): the item properties.
const ITEM_PROPERTIES: i32 = 107;
/// `materialtypes` and `materialrules` (0x9F).
const MATERIAL_TYPES: i32 = 89;
const MATERIAL_RULES: i32 = 159;
/// "Requires", the head of a requirement's line (0x5213A, at 0x00715543).
const REQUIRES: u32 = 0x5213A;
/// `ITEM_PROPERTY_IGNORE_ITEM_REQUIREMENTS`, `globals` row 18 (`CCItem::IgnoresRequirements` 0x00755E50; 10000 in the shipped table,
/// DAOLib dev/script_commands/item_prop.md).
const IGNORE_REQUIREMENTS: i32 = 10_000;
/// Combat Magic: a strength requirement reads the magic that is the higher (`CCItem::GetRequirement` 0x00755270, 0x427F).
const COMBAT_MAGIC: i32 = 0x427F;
/// `itemprps.IPType` of a restriction ("Required: ...").
const RESTRICTION: i32 = 3;
/// The event a restriction's script is run on (0x46, 0x006AD05B).
const EVENT_RESTRICTION: i32 = 70;

/// The state `SetCanUseItem` writes (creature +0xC70; the script crate's table).
const CAN_USE_ITEM: &str = "can_use_item";

fn hashed(install: &Index, table: i32, row: i32, column: u32) -> Option<f64> {
    install.worksheet_cell_hashed(table, row, column).ok()?.number()
}

/// `IgnoreItemRequirements` (0x00713F00): the item carries the property (0x00755E50).
pub fn ignores(item: &ItemView) -> bool {
    item.properties.contains(&IGNORE_REQUIREMENTS)
}

/// `CCItem::GetRequirement` (0x00755270): the base item's `ReqProp<n>` and its value (hashes 0x4F10F824/0xE9CD3A6C for the first,
/// 0x643DABE7/0x67423D8F for the second), the value raised by the material's `materialrules` (0xA8DA350F), and strength read as
/// magic (property 4) where the creature has Combat Magic and its strength is below its magic.
fn requirement(install: &Index, item: &ItemView, index: usize, creature: Option<&Member>) -> (i32, f32) {
    let (property, value) = [(0x4F10_F824, 0xE9CD_3A6C), (0x643D_ABE7, 0x6742_3D8F)][index];
    let mut property = hashed(install, BASE_ITEMS, item.base_item, property).unwrap_or(0.0) as i32;
    let mut value = hashed(install, BASE_ITEMS, item.base_item, value).unwrap_or(0.0) as f32;
    let material = install
        .worksheet_cell(MATERIAL_TYPES, item.material, "Material")
        .ok()
        .and_then(|c| c.number())
        .unwrap_or(0.0) as i32;
    if material != 0 {
        value += hashed(install, MATERIAL_RULES, material, 0xA8DA_350F).unwrap_or(0.0) as f32;
    }
    if let Some(m) = creature
        && property == 1
        && m.abilities.contains(&COMBAT_MAGIC)
        && total(m, 1) < total(m, 4)
    {
        property = 4;
    }
    (property, value)
}

fn total(member: &Member, property: i32) -> f32 {
    member.attributes.get(&property).map_or(0.0, |a| a.1)
}

/// `CCCreature::MeetsItemRequirement` (0x006ACEB0): enforced only on a creature of its party's pool, which passes with a value
/// below 1e-6 or at least the requirement.
fn meets(total: f32, value: f32, in_pool: bool) -> bool {
    !in_pool || total < 1e-6 || value <= total
}

/// A requirement's line: "Requires" (0x5213A), ": " (0x00B16B50, narrow, widened by 0x004C4140), the value truncated (0x008E34F0), then
/// " " and the property's `NameStrID` (0xAFEA8EFB, format 0x00AF0CA4), or " ?(" and its `Label` (0x1F872A59, 0x00B16B48) and ")" for
/// a property with none.
fn requirement_line(requires: &str, value: f32, name: Result<&str, &str>) -> String {
    let value = value as i32;
    match name {
        Ok(name) => format!("{requires}: {value} {name}"),
        Err(label) => format!("{requires}: {value} ?({label})"),
    }
}

/// `GetItemRequirements`' answer, `<ok>;<text>;` for each line: the base item's requirements unless the item ignores them, then
/// each property of `IPType` 3, its text the row's `NameStrID` (0xB133F6F9) or "?(" `Label` (0xB49CA166) ")", its ok the
/// restriction's script, 1 with no creature (0x00715AB5). `None` for no such item is the empty answer.
pub fn answer(tree: &Tree, install: &Index, talks: &Talks, item: u32, creature: i64) -> Option<String> {
    let item = tree.item(item)?;
    let member = tree.members.iter().find(|m| i64::from(m.id) == creature);
    let in_pool = member.is_some_and(|m| tree.pool.iter().any(|(id, _)| *id == m.id));
    let mut out = String::new();
    if !ignores(item) {
        let requires = talks.string(REQUIRES).unwrap_or_default();
        // `CCItem::GetRequirementCount` (0x007531C0): none without a first, two with a second.
        let first = hashed(install, BASE_ITEMS, item.base_item, 0x4F10_F824).unwrap_or(0.0) as i32;
        let second = hashed(install, BASE_ITEMS, item.base_item, 0x643D_ABE7).unwrap_or(0.0) as i32;
        let count = match (first, second) {
            (0, _) => 0,
            (_, 0) => 1,
            _ => 2,
        };
        for index in 0..count {
            let (property, value) = requirement(install, item, index, member);
            if property == 0 {
                continue;
            }
            let ok = member.is_none_or(|m| meets(total(m, property), value, in_pool));
            let label = install
                .worksheet_cell_hashed(PROPERTIES, property, 0x1F87_2A59)
                .ok()
                .and_then(|c| c.text().map(str::to_owned))
                .unwrap_or_default();
            let name = hashed(install, PROPERTIES, property, 0xAFEA_8EFB).unwrap_or(0.0) as u32;
            let text = if name == 0 {
                requirement_line(&requires, value, Err(&label))
            } else {
                requirement_line(&requires, value, Ok(&talks.string(name).unwrap_or_default()))
            };
            out += &format!("{};{text};", u8::from(ok));
        }
    }
    for &property in &item.properties {
        if hashed(install, ITEM_PROPERTIES, property, 0x4FE5_E973).unwrap_or(0.0) as i32 != RESTRICTION {
            continue;
        }
        let name = hashed(install, ITEM_PROPERTIES, property, 0xB133_F6F9).unwrap_or(0.0) as u32;
        let text = if name != 0 {
            talks.string(name).unwrap_or_default()
        } else {
            let label = install
                .worksheet_cell_hashed(ITEM_PROPERTIES, property, 0xB49C_A166)
                .ok()
                .and_then(|c| c.text().map(str::to_owned))
                .unwrap_or_default();
            format!("?({label})")
        };
        let ok = member.is_none_or(|m| {
            tree.item_conditions
                .get(&(m.id, item.id, property))
                .copied()
                .unwrap_or(false)
        });
        out += &format!("{};{text};", u8::from(ok));
    }
    Some(out)
}

/// `MeetsItemPropertyCondition` (0x006ACF60) asked ahead for each member and each item a screen shows that has a restriction: the
/// creature's +0xC70 cleared, the row's `ConditionScript` run on it at once with event 70 (object 0 the item, object 1 the creature,
/// int 0 the property), and only exactly 1 passes. What was asked is kept until no screen is up.
pub(crate) fn conditions(
    tree: Res<SharedTree>,
    mut world: ResMut<ScriptWorld>,
    install: Res<Install>,
    mut cache: ResMut<ScriptCache>,
    talks: Res<Talks>,
) {
    let wanted: Vec<(u32, u32, i32, String)> = {
        let mut t = tree.0.lock().unwrap();
        if !t.any_screen() && t.container.is_none() {
            t.item_conditions.clear();
            return;
        }
        let items: Vec<(u32, Vec<i32>)> = t
            .backpack_items
            .iter()
            .chain(t.container.iter().flat_map(|c| c.items.iter()))
            .chain(t.store.iter().flat_map(|s| s.items.iter()))
            .chain(t.members.iter().flat_map(|m| m.equipment.values()))
            .filter(|i| !i.properties.is_empty())
            .map(|i| (i.id, i.properties.clone()))
            .collect();
        let mut wanted = Vec::new();
        for member in &t.members {
            for (item, properties) in &items {
                for &property in properties {
                    if t.item_conditions.contains_key(&(member.id, *item, property))
                        || hashed(&install.0, ITEM_PROPERTIES, property, 0x4FE5_E973).unwrap_or(0.0) as i32
                            != RESTRICTION
                    {
                        continue;
                    }
                    let script = install
                        .0
                        .worksheet_cell_hashed(ITEM_PROPERTIES, property, 0x7578_4CDE)
                        .ok()
                        .and_then(|c| c.text().map(str::to_owned))
                        .unwrap_or_default();
                    wanted.push((member.id, *item, property, script));
                }
            }
        }
        wanted
    };
    for (creature, item, property, script) in wanted {
        let ok = crate::scripting::with_functions(&mut world, &install.0, &mut cache, Some(&talks), |f| {
            run_condition(f, creature, item, property, &script)
        });
        tree.0
            .lock()
            .unwrap()
            .item_conditions
            .insert((creature, item, property), ok);
    }
}

fn run_condition(f: &mut paragon_script::Functions<'_>, creature: u32, item: u32, property: i32, script: &str) -> bool {
    if let Some(o) = f.world.get_mut(creature) {
        o.state.insert(CAN_USE_ITEM, 0);
    }
    let Some(script) = f.scripts.as_mut().and_then(|s| s.load(script)) else {
        return false;
    };
    let mut e = paragon_script::EventData::new(EVENT_RESTRICTION);
    e.creator = creature;
    e.target = creature;
    e.objects = vec![item, creature];
    e.ints = vec![property];
    if let Err(err) = paragon_script::run_event(f, &script, creature, e) {
        warn!("gui: an item's restriction: {err}");
    }
    f.world.get(creature).and_then(|o| o.state.get(CAN_USE_ITEM).copied()) == Some(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 0x006ACEB0: outside the pool it passes; a value below 1e-6 passes; else the value must reach the requirement.
    #[test]
    fn a_requirement_binds_only_the_pool() {
        assert!(meets(5.0, 12.0, false));
        assert!(meets(0.0, 12.0, true));
        assert!(!meets(11.9, 12.0, true));
        assert!(meets(12.0, 12.0, true));
    }

    /// The line as 0x00715440 joins it, the value truncated ("Requires: 25 strength" in the running game).
    #[test]
    fn a_requirements_line_has_the_engines_shape() {
        assert_eq!(
            requirement_line("Requires", 12.9, Ok("Strength")),
            "Requires: 12 Strength"
        );
        assert_eq!(requirement_line("Requires", 3.0, Err("Str")), "Requires: 3 ?(Str)");
    }

    /// 0x00755E50: the one property.
    #[test]
    fn an_item_with_the_property_ignores_requirements() {
        let item = |properties| ItemView {
            properties,
            ..ItemView::default()
        };
        assert!(ignores(&item(vec![6000, 10_000])));
        assert!(!ignores(&item(vec![6000])));
    }
}
