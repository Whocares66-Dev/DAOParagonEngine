//! What an item asks of a creature, as the tooltip's lines say it: `GetItemRequirements` (GuiFSCommand 0x00715440, read in
//! Ghidra; gui-18, gui-19). A movie's fscommand is answered at once and the host has no script world, so what only a script can
//! answer (`MeetsItemPropertyCondition`, 0x006ACF60) is asked ahead while a screen is up ([`conditions`]), once for each creature,
//! item and restriction (the exe asks again at each call; the answers are kept until the screens close).
//!
//! The rule itself is the script crate's (`items/can_use.rs`), which has what it infers.

use crate::conversation::dialogue::Talks;
use crate::scripting::install_data::InstallData;
use crate::scripting::{ScriptCache, ScriptWorld};
use crate::ui::gui::SharedTree;
use crate::ui::tree::{ItemView, Member, Tree};
use crate::world::level::Install;
use bevy::prelude::*;
use daolib_sys::Index;
use paragon_script::Data;

/// `properties` (0x62), for a property's name.
const PROPERTIES: i32 = 98;
/// `itemprps` (0x6B): the item properties.
const ITEM_PROPERTIES: i32 = 107;
/// "Requires", the head of a requirement's line (0x5213A, at 0x00715543).
const REQUIRES: u32 = 0x5213A;

fn hashed(install: &Index, table: i32, row: i32, column: u32) -> Option<f64> {
    install.worksheet_cell_hashed(table, row, column).ok()?.number()
}

/// `IgnoreItemRequirements` (0x00713F00): the item carries the property (0x00755E50).
pub fn ignores(item: &ItemView) -> bool {
    item.properties.contains(&paragon_script::IGNORE_REQUIREMENTS)
}

/// [`paragon_script::item_requirement`] of an item for a member, or for no one.
fn requirement(data: &dyn Data, item: &ItemView, index: usize, creature: Option<&Member>) -> (i32, f32) {
    match creature {
        Some(m) => {
            let has = |a: i32| m.abilities.contains(&a);
            let total = |p: i32| total(m, p);
            paragon_script::item_requirement(data, item.base_item, item.material, index, Some((&has, &total)))
        }
        None => paragon_script::item_requirement(data, item.base_item, item.material, index, None),
    }
}

fn total(member: &Member, property: i32) -> f32 {
    member.attributes.get(&property).map_or(0.0, |a| a.1)
}

/// `CreatureCanUseItem` (0x00715180 → `CCCreature::ForScript_CanUseItem` 0x006AE8B0), from what the screens hold: the script crate's
/// steps ([`paragon_script::Functions`]' `creature_can_use_item`), a restriction's script answered ahead by [`conditions`] (the
/// exe asks at each call; one not yet asked fails). False for no such item or creature.
pub fn can_use(tree: &Tree, install: &Index, talks: &Talks, item: u32, creature: i64) -> bool {
    let (Some(item), Some(member)) = (
        tree.item(item),
        tree.members.iter().find(|m| i64::from(m.id) == creature),
    ) else {
        return false;
    };
    if item.damaged || (paragon_script::has_item_ability(item.ability) && member.quickbar_locked_out) {
        return false;
    }
    let data = InstallData::new(install, Some(talks));
    let in_pool = tree.pool.iter().any(|(id, _)| *id == member.id);
    if !ignores(item) {
        for index in 0..paragon_script::requirement_count(&data, item.base_item) {
            let (property, value) = requirement(&data, item, index, Some(member));
            if !paragon_script::meets_requirement(total(member, property), value, in_pool) {
                return false;
            }
        }
    }
    item.properties.iter().all(|&property| {
        hashed(install, ITEM_PROPERTIES, property, 0x4FE5_E973).unwrap_or(0.0) as i32 != paragon_script::RESTRICTION
            || tree
                .item_conditions
                .get(&(member.id, item.id, property))
                .copied()
                .unwrap_or(false)
    })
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
        let data = InstallData::new(install, Some(talks));
        let requires = talks.string(REQUIRES).unwrap_or_default();
        for index in 0..paragon_script::requirement_count(&data, item.base_item) {
            let (property, value) = requirement(&data, item, index, member);
            if property == 0 {
                continue;
            }
            let ok = member.is_none_or(|m| paragon_script::meets_requirement(total(m, property), value, in_pool));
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
        if hashed(install, ITEM_PROPERTIES, property, 0x4FE5_E973).unwrap_or(0.0) as i32 != paragon_script::RESTRICTION
        {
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
    let wanted: Vec<(u32, u32, i32)> = {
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
                            != paragon_script::RESTRICTION
                    {
                        continue;
                    }
                    wanted.push((member.id, *item, property));
                }
            }
        }
        wanted
    };
    for (creature, item, property) in wanted {
        let ok = crate::scripting::with_functions(&mut world, &install.0, &mut cache, Some(&talks), |f| {
            paragon_script::item_restriction_answer(f, creature, item, property) == 1
        });
        tree.0
            .lock()
            .unwrap()
            .item_conditions
            .insert((creature, item, property), ok);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
