//! Shared conversions for saved object lists and script state.

use super::effect_of;
use glam::Quat;
use paragon_core::game::{
    Game,
    items::saved::{self, Holding},
};
use paragon_core::world::World;
use paragon_core::world::state::script_variables::{Locals, SavedVar};
use paragon_formats::save::{SavedEffect, SavedItem, Var, VarValue};

pub fn turn_of(q: [f32; 4]) -> Quat {
    Quat::from_array(q).normalize()
}

/// Variables set over an object's (the template's, the area's): the save's win (`Locals::read_from_save`).
pub fn set_vars(over: &mut Locals, vars: &[Var]) {
    for v in vars {
        let value = match &v.value {
            VarValue::Int(i) => SavedVar::Int(*i),
            VarValue::Float(f) => SavedVar::Float(*f),
            VarValue::Text(t) => SavedVar::Text(t.clone()),
            VarValue::Object(o) => SavedVar::Object(*o),
            VarValue::Resource(r) => SavedVar::Resource(r.clone()),
        };
        over.read_from_save(&v.name, value);
    }
}

pub fn apply_script_state(world: &mut World, id: u32, vars: &[Var], event_script: &str) {
    if let Some(s) = world.script_state_mut(id) {
        set_vars(&mut s.locals, vars);
        s.restore_event_script(event_script);
    }
}

pub fn apply_effects(world: &mut World, id: u32, effects: &[SavedEffect], make_loaded: bool) {
    if let Some(listed) = world.effects_mut(id) {
        let list = listed.with_invalid_mut();
        list.clear();
        list.extend(effects.iter().map(effect_of));
        if make_loaded {
            paragon_core::game::effects::visuals::make_loaded(listed);
        }
    }
}

#[cfg(test)]
pub fn item_of(i: &SavedItem) -> saved::SavedItem {
    item_of_defaults(i, None)
}

/// Converts a saved item using its existing world item or `.uti` template as the default for any absent field,
/// matching `CCItem::LoadFromStruct` (0x00758340).
pub(in crate::save::savegame) fn item_of_in(game: &Game<'_>, i: &SavedItem) -> saved::SavedItem {
    let existing = i.id.filter(|&id| id != 0).and_then(|id| game.world.item(id));
    let from_template = if existing.is_some() {
        None
    } else {
        let base_resref = i.template.as_deref().unwrap_or("").to_ascii_lowercase();
        game.tables
            .item_template(&base_resref)
            .map(|t| paragon_core::game::items::ItemData::of(&t))
    };
    item_of_defaults(i, existing.or(from_template.as_ref()))
}

fn item_of_defaults(i: &SavedItem, base: Option<&paragon_core::game::items::ItemData>) -> saved::SavedItem {
    let mut locals = Locals::default();
    set_vars(&mut locals, &i.vars);
    saved::SavedItem {
        id: i.id.unwrap_or(0),
        resref: i.template.clone().unwrap_or_default(),
        tag: i.tag.clone().unwrap_or_default(),
        stack: i.stack.unwrap_or_else(|| base.map_or(1, |b| b.stack)),
        droppable: i.droppable.unwrap_or_else(|| base.is_some_and(|b| b.droppable)),
        damaged: i.damaged,
        irremovable: i.irremovable.unwrap_or_else(|| base.is_some_and(|b| b.irremovable)),
        indestructible: i
            .indestructible
            .unwrap_or_else(|| base.is_some_and(|b| b.indestructible)),
        stealable: i.stealable.unwrap_or_else(|| base.is_some_and(|b| b.stealable)),
        plot: i.plot.unwrap_or_else(|| base.is_some_and(|b| b.plot)),
        // Each as the save has it, absent apart from 0 (`CCItem::LoadFromStruct` 0x00758340 tests the fields' presence).
        material: i.material,
        ability: i.ability.unwrap_or_else(|| base.map_or(0, |b| b.ability)),
        has_property_lists: i.has_property_lists,
        value: i.cost.unwrap_or_else(|| base.map_or(0, |b| b.value)),
        base_cost: i.base_cost,
        subitems: i.subitems.clone(),
        locals,
        props: paragon_core::game::items::ItemProps {
            properties: i.properties.clone(),
            powers: i.powers.clone(),
            property_effects: i.property_effects.clone(),
            crafting_recipe: i
                .crafting_recipe
                .unwrap_or_else(|| base.map_or(0, |b| b.props.crafting_recipe)),
            infinite: i.infinite.unwrap_or_else(|| base.is_some_and(|b| b.props.infinite)),
            stacking_group: i
                .position
                .map_or_else(|| base.map_or(0.0, |b| b.props.stacking_group), |p| p[1]),
        },
        // The item loader's base (0x00758340 -> 0x00698ED0) reads SavegameEffectList back (0x0079F220 -> 0x00A64B10):
        // the effects made with their saved ids and put in the record (0x00A64900), not applied (#318).
        effects: i.effects.iter().map(effect_of).collect(),
        property_vfx: i.property_vfx.clone(),
        current_vfx: i.current_vfx,
        current_vfx_power: i.current_vfx_power,
        heraldry: i.heraldry,
    }
}

/// Inventory::Load (0x00740790) reads the same lists and limits for the party and for an NPC.
pub(in crate::save::savegame) fn load_inventory(
    game: &mut Game<'_>,
    owner: u32,
    backpack: Option<&[SavedItem]>,
    plot_items: Option<&[SavedItem]>,
    money: Option<i32>,
    max_items: Option<i32>,
    recipes: Option<&[i32]>,
) {
    let backpack: Option<Vec<_>> = backpack.map(|list| list.iter().map(|i| item_of_in(game, i)).collect());
    let plot_items: Option<Vec<_>> = plot_items.map(|list| list.iter().map(|i| item_of_in(game, i)).collect());
    saved::inventory_load(
        game,
        owner,
        &saved::SavedInventory {
            money: money.unwrap_or(0),
            max_items,
            recipes,
            backpack: backpack.as_deref(),
            plot_items: plot_items.as_deref(),
        },
    );
}

pub(super) fn restore_item(game: &mut Game<'_>, owner: u32, item: &SavedItem, holding: Holding) {
    let converted = item_of_in(game, item);
    saved::restore_item(game, owner, &converted, holding);
}
