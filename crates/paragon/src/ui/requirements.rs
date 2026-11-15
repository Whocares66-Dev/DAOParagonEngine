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
use crate::world::level::Install;
use bevy::prelude::*;
use daolib_sys::Index;
use paragon_core::gui_tree::{ItemView, Tree};

/// `IgnoreItemRequirements` (0x00713F00): the item carries the property (0x00755E50).
pub fn ignore_item_requirements(item: &ItemView) -> bool {
    item.properties.contains(&paragon_core::IGNORE_REQUIREMENTS)
}

/// `GetItemRequirements`' answer ([`paragon_core::get_item_requirements`], 0x00715440) for the tree's item and the creature
/// the id names (`GetCreatureById` 0x005D58C0, at 0x007155CB) among those the screens show: a party member, or the
/// screens' outsider (a follower of the pool the camp's arrows reached). The restrictions' scripts are answered from what
/// was asked ahead ([`ask_item_property_conditions`]). Any other creature of the world is not in the tree and is answered
/// as none: the movies ask for the creature whose screen is up.
pub fn answer(tree: &Tree, install: &Index, talks: &Talks, item: u32, creature: i64) -> String {
    let item = tree.item(item);
    let data = InstallData::new(install, Some(talks));
    let member = tree
        .members
        .iter()
        .chain(tree.outsider.as_ref())
        .find(|m| i64::from(m.id) == creature);
    let condition = |property: i32| {
        member.zip(item).is_some_and(|(m, i)| {
            tree.item_conditions
                .get(&(m.id, i.id, property))
                .copied()
                .unwrap_or(false)
        })
    };
    let creature = member.map(|m| paragon_core::RequirementsCreature {
        member: m,
        in_pool: tree.pool.iter().any(|(id, _)| *id == m.id),
        condition: &condition,
    });
    paragon_core::get_item_requirements(&data, item, creature)
}

/// Part of `CCCreature::MeetsItemPropertyCondition`: `MeetsItemPropertyCondition` (0x006ACF60) asked ahead for each member, the screens' outsider, and each item a screen shows that has a restriction: the
/// creature's +0xC70 cleared, the row's `ConditionScript` run on it at once with event 70 (object 0 the item, object 1 the creature,
/// int 0 the property), and only exactly 1 passes. What was asked is kept until no screen is up.
pub(crate) fn ask_item_property_conditions(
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
            .chain(
                t.members
                    .iter()
                    .chain(t.outsider.as_ref())
                    .flat_map(|m| m.equipment.values()),
            )
            .filter(|i| !i.restrictions.is_empty())
            .map(|i| (i.id, i.restrictions.clone()))
            .collect();
        let mut wanted = Vec::new();
        for member in t.members.iter().chain(t.outsider.as_ref()) {
            for (item, properties) in &items {
                for &property in properties {
                    if t.item_conditions.contains_key(&(member.id, *item, property)) {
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
            paragon_core::meets_item_property_condition(f, creature, item, property)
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

    /// 0x00755E50: the one property.
    #[test]
    fn an_item_with_the_property_ignores_requirements() {
        let item = |properties| ItemView {
            properties,
            ..ItemView::default()
        };
        assert!(ignore_item_requirements(&item(vec![6000, 10_000])));
        assert!(!ignore_item_requirements(&item(vec![6000])));
    }
}
